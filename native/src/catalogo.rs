use crate::{
    http::CatalogoHttp,
    inventario::Dispositivo,
    ofertas::{Oferta, contenido_critico, version_del_titulo},
};
use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
    time::{Duration, Instant},
};

const ORIGEN: &str = "https://www.catalog.update.microsoft.com";
static IDS_ADMITIDOS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)^(?:PCI\\VEN_[0-9A-F]{4}&DEV_[0-9A-F]{4}&SUBSYS_[0-9A-F]{8}|USB\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4}(?:&MI_[0-9A-F]{2})?)$"
).expect("patrón de identificador de hardware")
});
static RESULTADOS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?is)goToDetails\("([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})"\);'[^>]*>\s*([^<]+)"#,
    )
    .expect("patrón de resultado del Catálogo")
});
static IDS_DECLARADOS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\bid="driverhwIDs"[^>]*>(.*?)\bid="driverupdateIDs""#)
        .expect("patrón de identificadores declarados")
});
static ETIQUETAS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").expect("patrón HTML"));

pub struct Buscador {
    http: CatalogoHttp,
    build: u32,
    cache: HashMap<String, Vec<Oferta>>,
    limite: Instant,
    pub incompleto: bool,
}

impl Buscador {
    pub fn abrir(build: u32) -> std::io::Result<Self> {
        Ok(Self {
            http: CatalogoHttp::abrir()?,
            build,
            cache: HashMap::new(),
            limite: Instant::now() + Duration::from_secs(50),
            incompleto: false,
        })
    }

    pub fn buscar(&mut self, dispositivo: &Dispositivo) -> Vec<Oferta> {
        let mut ids_consultados = HashSet::new();
        let mut ofertas = Vec::new();
        for hardware in dispositivo
            .ids_hardware
            .iter()
            .map(|id| id.to_ascii_uppercase())
            .filter(|id| IDS_ADMITIDOS.is_match(id) && ids_consultados.insert(id.clone()))
            .take(2)
        {
            if Instant::now() >= self.limite {
                self.incompleto = true;
                break;
            }
            if !self.cache.contains_key(&hardware) {
                let nuevas = self.buscar_id(&hardware);
                self.cache.insert(hardware.clone(), nuevas);
            }
            ofertas.extend(self.cache[&hardware].iter().cloned());
        }
        ofertas
    }

    fn buscar_id(&mut self, hardware: &str) -> Vec<Oferta> {
        let ruta = format!("/Search.aspx?q={}", codificar(hardware));
        let Ok(html) = self.http.consultar(&ruta, self.limite) else {
            self.incompleto = true;
            return Vec::new();
        };
        let mut ofertas = Vec::new();
        for candidata in RESULTADOS.captures_iter(&html).take(5) {
            let id = &candidata[1];
            let titulo = html_escape::decode_html_entities(candidata[2].trim());
            let detalle = format!("/ScopedViewInline.aspx?updateid={id}");
            match self.http.consultar(&detalle, self.limite) {
                Ok(html) => {
                    if let Some(oferta) = interpretar(&html, id, &titulo, hardware, self.build) {
                        ofertas.push(oferta);
                    }
                }
                Err(_) => self.incompleto = true,
            }
        }
        ofertas
    }
}

fn codificar(valor: &str) -> String {
    let mut consulta = String::new();
    for byte in valor.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            consulta.push(byte as char);
        } else {
            use std::fmt::Write as _;
            write!(&mut consulta, "%{byte:02X}").expect("escritura en una cadena");
        }
    }
    consulta
}

fn sin_html(valor: &str) -> String {
    html_escape::decode_html_entities(&ETIQUETAS.replace_all(valor, " "))
        .trim()
        .to_owned()
}

fn campo(html: &str, nombre: &str) -> Option<String> {
    let patron = format!(r#"(?is)<div\s+id="{nombre}"[^>]*>.*?</span>(.*?)</div>"#);
    let regex = Regex::new(&patron).ok()?;
    Some(sin_html(regex.captures(html)?.get(1)?.as_str()))
}

fn sistema_admitido(productos: &str, build: u32) -> bool {
    let productos = productos.to_ascii_lowercase();
    if build >= 22000 {
        productos.contains("windows 11")
            && (build >= 26200 || !productos.contains("25h2"))
            && (build >= 26100 || !productos.contains("24h2"))
            && (build >= 22621 || !(productos.contains("22h2") || productos.contains("23h2")))
    } else {
        build >= 19045 && productos.contains("windows 10")
    }
}

fn interpretar(html: &str, id: &str, titulo: &str, hardware: &str, build: u32) -> Option<Oferta> {
    if !campo(html, "archDiv")?.eq_ignore_ascii_case("AMD64")
        || !campo(html, "classificationDiv")?.eq_ignore_ascii_case("Drivers")
        || !sistema_admitido(&campo(html, "productsDiv")?, build)
        || contenido_critico("", titulo)
        || titulo
            .to_ascii_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|palabra| matches!(palabra, "raid" | "nvme"))
    {
        return None;
    }
    let bloque = IDS_DECLARADOS.captures(html)?;
    if !sin_html(&bloque[1])
        .split_whitespace()
        .any(|id| id.eq_ignore_ascii_case(hardware))
    {
        return None;
    }
    Some(Oferta {
        licencia: None,
        clave: format!("catalog-{id}"),
        fuente: "Catálogo Microsoft",
        titulo: titulo.to_owned(),
        version: Some(version_del_titulo(titulo)?.to_owned()),
        ids: vec![hardware.to_owned()],
        ficha: format!("{ORIGEN}/ScopedViewInline.aspx?updateid={id}"),
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn valida_identificadores_sistema_y_firmware() {
        let hardware = r"PCI\VEN_8086&DEV_7AA3&SUBSYS_86941043";
        let html = r#"<div id="archDiv"><span>Architecture:</span> AMD64</div>
            <div id="classificationDiv"><span>Classification:</span> Drivers</div>
            <div id="productsDiv"><span>Products:</span> Windows 10, version 1903 and later</div>
            <div id="driverhwIDs"><span>PCI\VEN_8086&amp;DEV_7AA3&amp;SUBSYS_86941043</span></div>
            <div id="driverupdateIDs">...</div>"#;
        let titulo = "Intel - System - 10.1.37.7";
        assert!(interpretar(html, "ejemplo", titulo, hardware, 19045).is_some());
        assert!(interpretar(html, "ejemplo", titulo, hardware, 26100).is_none());
        assert!(interpretar(html, "ejemplo", titulo, r"PCI\VEN_8086&DEV_7AA3", 19045).is_none());
        assert!(interpretar(html, "ejemplo", "OEM - Firmware - 2.0", hardware, 19045).is_none());
        assert_eq!(
            codificar(r"USB\VID_1234&PID_5678"),
            "USB%5CVID_1234%26PID_5678"
        );
    }
}
