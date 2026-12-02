use crate::{
    catalogo,
    inventario::{Dispositivo, Inventario},
    windows_update::Busqueda,
};
use serde::Serialize;
use std::collections::HashSet;

const ASSET_WIFI: &str = include_str!("../../src/Intel-WiFi-2480-IDs.txt");
const ASUS: &str = "TUF GAMING Z690-PLUS WIFI D4";

#[derive(Debug, Clone, Serialize)]
pub struct Oferta {
    pub clave: String,
    pub fuente: &'static str,
    pub titulo: String,
    pub version: Option<String>,
    pub ids: Vec<String>,
    pub ficha: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub licencia: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Propuesta {
    pub dispositivo: String,
    pub instancia: String,
    pub codigo_problema: u32,
    pub version_instalada: Option<String>,
    pub oferta: Oferta,
}

#[derive(Debug, Serialize)]
pub struct Resultado {
    pub dispositivos_consultables: usize,
    pub propuestas: Vec<Propuesta>,
    pub aviso: Option<String>,
}

fn bus_fisico(instancia: &str) -> Option<&str> {
    instancia.split_once('\\').map(|(bus, _)| bus)
}

pub fn es_dispositivo_ausente(d: &Dispositivo) -> bool {
    if d.presente {
        return false;
    }
    let bus = bus_fisico(&d.instancia);
    match d.clase.as_deref() {
        Some("System" | "Processor") => matches!(bus, Some("PCI" | "ACPI")),
        Some(
            "Net" | "Bluetooth" | "MEDIA" | "Display" | "HIDClass" | "Mouse" | "Keyboard" | "Image"
            | "Camera" | "Printer",
        ) => matches!(bus, Some("PCI" | "USB" | "HID" | "BTHENUM" | "HDAUDIO")),
        _ => false,
    }
}

pub fn es_consultable(d: &Dispositivo) -> bool {
    let Some(codigo) = d.codigo_problema else {
        return false;
    };
    d.presente
        && !matches!(codigo, 14 | 22 | 45)
        && !contenido_critico(d.clase.as_deref().unwrap_or_default(), "")
        && !(d.ids_hardware.is_empty() && d.ids_compatibles.is_empty())
        && (codigo != 0
            || matches!(
                bus_fisico(&d.instancia),
                Some("PCI" | "USB" | "HID" | "HDAUDIO" | "ACPI" | "BTHENUM")
            ))
}

pub fn contenido_critico(clase: &str, titulo: &str) -> bool {
    let clase = clase.to_ascii_lowercase();
    matches!(
        clase.as_str(),
        "firmware"
            | "diskdrive"
            | "hdc"
            | "scsiadapter"
            | "storage"
            | "storagevolume"
            | "volume"
            | "processor"
            | "computer"
    ) || titulo.split(|c: char| !c.is_alphanumeric()).any(|parte| {
        matches!(
            parte.to_ascii_lowercase().as_str(),
            "bios" | "firmware" | "uefi"
        )
    })
}

fn version(valor: &str) -> Option<[u32; 4]> {
    let mut partes = valor.split('.');
    let mut valor = [0; 4];
    valor[0] = partes.next()?.parse().ok()?;
    valor[1] = partes.next()?.parse().ok()?;
    for parte in &mut valor[2..] {
        if let Some(siguiente) = partes.next() {
            *parte = siguiente.parse().ok()?;
        }
    }
    partes.next().is_none().then_some(valor)
}

pub fn version_del_titulo(titulo: &str) -> Option<&str> {
    let ultima = titulo.split_whitespace().next_back()?;
    let numero = ultima.trim_matches(['(', ')']);
    version(numero).map(|_| numero)
}

fn es_version_apropiada(dispositivo: &Dispositivo, candidata: Option<&str>) -> bool {
    let codigo = dispositivo
        .codigo_problema
        .expect("solo se comparan los dispositivos consultables");
    if codigo == 28 || (codigo != 0 && dispositivo.version_instalada.is_none()) {
        return true;
    }
    let instalada = dispositivo.version_instalada.as_deref().and_then(version);
    match (candidata.and_then(version), instalada) {
        (Some(propuesta), Some(instalada)) => {
            propuesta > instalada || (!matches!(codigo, 0 | 10) && propuesta == instalada)
        }
        _ => false,
    }
}

pub fn reintento_codigo_diez(d: &Dispositivo, propuesta: Option<&str>) -> bool {
    d.codigo_problema == Some(10)
        && d.version_instalada
            .as_deref()
            .and_then(version)
            .zip(propuesta.and_then(version))
            .is_some_and(|(actual, propuesta)| actual == propuesta)
}

fn detalle_oficial(
    clave: &str,
    fuente: &'static str,
    titulo: &str,
    version: &str,
    ids: Vec<String>,
    ficha: &str,
) -> Oferta {
    Oferta {
        clave: clave.to_owned(),
        fuente,
        titulo: titulo.to_owned(),
        version: Some(version.to_owned()),
        ids,
        ficha: ficha.to_owned(),
        licencia: None,
    }
}

fn id_chipset_asus(id: &str) -> bool {
    [
        r"PCI\VEN_8086&DEV_7AA3&SUBSYS_86941043",
        r"PCI\VEN_8086&DEV_7AA4&SUBSYS_86941043",
    ]
    .iter()
    .filter_map(|prefijo| id.strip_prefix(prefijo))
    .any(|resto| {
        resto.is_empty()
            || resto.strip_prefix("&REV_").is_some_and(|revision| {
                revision.len() == 2 && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    })
}

fn oferta_verificada(
    d: &Dispositivo,
    inventario: &Inventario,
    ids: &[String],
    wifi: &HashSet<String>,
) -> Option<Oferta> {
    let build = inventario.compilacion_windows?;
    if inventario.arquitectura != "x86_64" {
        return None;
    }
    if build >= 19041 && inventario.placa.as_deref() == Some(ASUS) && d.codigo_problema == Some(28)
    {
        if let Some(id) = ids.iter().find(|id| id_chipset_asus(id)) {
            return Some(detalle_oficial(
                "asus-z690-d4-chipset-101377",
                "ASUS",
                "Intel Chipset para ASUS TUF GAMING Z690-PLUS WIFI D4",
                "10.1.37.7",
                vec![id.clone()],
                "https://www.asus.com/uk/supportonly/tuf%20gaming%20z690-plus%20wifi%20d4/helpdesk_download/",
            ));
        }
    }
    if build < 19045 {
        return None;
    }
    if ids.iter().any(|id| id == r"PCI\VEN_8086&DEV_9A68") {
        let oferta = detalle_oficial(
            "intel-graficos-7092",
            "Intel",
            "Gráficos Intel",
            "32.0.101.7092",
            vec![r"PCI\VEN_8086&DEV_9A68".into()],
            "https://www.intel.com/content/www/us/en/download/864990/929468/intel-11th-14th-gen-processor-graphics-windows.html",
        );
        if es_version_apropiada(d, oferta.version.as_deref()) {
            return Some(oferta);
        }
    }
    if let Some(id) = ids.iter().find(|id| wifi.contains(*id)) {
        let oferta = detalle_oficial(
            "intel-wifi-2480",
            "Intel",
            "Controlador Intel Wi-Fi",
            "24.80.0.2",
            vec![id.clone()],
            "https://www.intel.com/content/www/us/en/download/18231/intel-proset-wireless-software-and-wi-fi-drivers-for-it-administrators.html",
        );
        if es_version_apropiada(d, oferta.version.as_deref()) {
            return Some(oferta);
        }
    }
    None
}

pub fn revisar(
    inventario: &Inventario,
    busqueda: windows::core::Result<Busqueda>,
    consultar_catalogo: bool,
) -> Resultado {
    let (candidatas, mut aviso) = match busqueda {
        Ok(busqueda) => (busqueda.ofertas, busqueda.aviso),
        Err(error) => (Vec::new(), Some(format!("Windows Update: {error}"))),
    };
    let catalogo = if consultar_catalogo && inventario.arquitectura == "x86_64" {
        inventario
            .compilacion_windows
            .filter(|&build| build >= 19045)
            .map(catalogo::Buscador::abrir)
    } else {
        None
    };
    let (mut catalogo, catalogo_no_disponible) = match catalogo {
        Some(Ok(catalogo)) => (Some(catalogo), false),
        Some(Err(_)) => (None, true),
        None => (None, false),
    };
    let wifi: HashSet<_> = ASSET_WIFI
        .lines()
        .map(|id| id.trim().to_ascii_uppercase())
        .collect();
    let mut dispositivos_consultables = 0;
    let mut propuestas = Vec::new();
    for dispositivo in inventario.dispositivos.iter().filter(|d| es_consultable(d)) {
        dispositivos_consultables += 1;
        let ids: Vec<_> = dispositivo
            .ids_hardware
            .iter()
            .chain(&dispositivo.ids_compatibles)
            .map(|id| id.to_ascii_uppercase())
            .collect();
        let candidata = ids.iter().find_map(|id| {
            candidatas
                .iter()
                .filter(|o| {
                    o.ids
                        .iter()
                        .any(|declarado| declarado.eq_ignore_ascii_case(id))
                })
                .filter(|o| es_version_apropiada(dispositivo, o.version.as_deref()))
                .max_by_key(|o| o.version.as_deref().and_then(version))
        });
        let Some(oferta) = candidata
            .cloned()
            .or_else(|| oferta_verificada(dispositivo, inventario, &ids, &wifi))
            .or_else(|| {
                catalogo
                    .as_mut()?
                    .buscar(dispositivo)
                    .into_iter()
                    .filter(|o| es_version_apropiada(dispositivo, o.version.as_deref()))
                    .max_by_key(|o| o.version.as_deref().and_then(version))
            })
        else {
            continue;
        };
        propuestas.push(Propuesta {
            dispositivo: dispositivo.nombre.clone(),
            instancia: dispositivo.instancia.clone(),
            codigo_problema: dispositivo.codigo_problema.unwrap(),
            version_instalada: dispositivo.version_instalada.clone(),
            oferta,
        });
    }
    if catalogo_no_disponible
        || catalogo
            .as_ref()
            .is_some_and(|buscador| buscador.incompleto)
    {
        let nota = "La consulta al Catálogo de Microsoft fue parcial.";
        aviso = Some(match aviso {
            Some(previo) => format!("{previo} {nota}"),
            None => nota.into(),
        });
    }
    Resultado {
        dispositivos_consultables,
        propuestas,
        aviso,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn interpreta_solo_versiones_al_final_del_titulo() {
        assert_eq!(
            version_del_titulo("Intel - System - 10.1.37.7"),
            Some("10.1.37.7")
        );
        assert_eq!(
            version_del_titulo("Intel - Net (24.80.0.2)"),
            Some("24.80.0.2")
        );
        assert_eq!(version_del_titulo("Microsoft Windows 10"), None);
        assert_eq!(version_del_titulo("Intel 24.80.0.2 public beta"), None);
    }

    #[test]
    fn limita_el_chipset_asus_a_los_subsistemas_confirmados() {
        assert!(id_chipset_asus(
            r"PCI\VEN_8086&DEV_7AA3&SUBSYS_86941043&REV_11"
        ));
        assert!(id_chipset_asus(r"PCI\VEN_8086&DEV_7AA4&SUBSYS_86941043"));
        assert!(!id_chipset_asus(r"PCI\VEN_8086&DEV_7AA3"));
        assert!(!id_chipset_asus(
            r"PCI\VEN_8086&DEV_7AA3&SUBSYS_86941043&CC_1001"
        ));
    }

    #[test]
    fn protege_firmware_y_almacenamiento() {
        assert!(contenido_critico("System", "Intel – UEFI – 1.0"));
        assert!(contenido_critico("DiskDrive", "Paquete 1.0"));
        assert!(!contenido_critico("Net", "Intel Wi-Fi 24.80.0.2"));
    }

    #[test]
    fn codigo_diez_descarta_la_version_activa_y_admite_una_posterior() {
        let mut d = Dispositivo {
            nombre: "Adaptador de prueba".into(),
            instancia: r"PCI\Test\1".into(),
            clase: Some("Net".into()),
            presente: true,
            codigo_problema: Some(10),
            version_instalada: Some("24.80.0.2".into()),
            inf: Some("oem16.inf".into()),
            ids_hardware: Vec::new(),
            ids_compatibles: Vec::new(),
        };
        assert!(!es_version_apropiada(&d, Some("24.80.0.2")));
        assert!(reintento_codigo_diez(&d, Some("24.80.0.2")));
        assert!(es_version_apropiada(&d, Some("24.80.0.3")));
        assert!(!reintento_codigo_diez(&d, Some("24.80.0.3")));
        d.codigo_problema = Some(28);
        d.version_instalada = None;
        assert!(es_version_apropiada(&d, Some("24.80.0.2")));
    }
}
