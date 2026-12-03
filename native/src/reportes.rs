use crate::{
    actualizacion::REPOSITORIO,
    historial::Intento,
    http,
    inventario::{self, Dispositivo},
    sistema,
};
use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;

const ULTIMO: &str = "ultimo.json";
const PENDIENTE: &str = "pendiente.json";
const PREFIJO: &str = "en-curso-";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum Fase {
    Inicio,
    Revision,
    Busqueda,
    Descarga,
    Instalacion,
    Reinstalacion,
    Residuos,
    Limpieza,
    ConsultaRecuperacion,
    Recuperacion,
    Diagnostico,
    General,
}

impl Fase {
    pub fn titulo(self) -> &'static str {
        match self {
            Self::Inicio => "Abriendo PointPC",
            Self::Revision => "Revisando el equipo",
            Self::Busqueda => "Buscando en fuentes oficiales",
            Self::Descarga => "Descargando y verificando",
            Self::Instalacion => "Instalando controladores",
            Self::Reinstalacion => "Reinstalando controladores",
            Self::Residuos => "Revisando residuos de hardware",
            Self::Limpieza => "Limpiando residuos",
            Self::ConsultaRecuperacion => "Consultando versiones para recuperar",
            Self::Recuperacion => "Recuperando el controlador",
            Self::Diagnostico => "Diagnóstico del dispositivo",
            Self::General => "Uso de PointPC",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum Motivo {
    Fallo,
    Interrupcion,
    Incidencia,
    Manual,
}

impl Motivo {
    fn descripcion(self) -> &'static str {
        match self {
            Self::Fallo => "La operación devolvió un error.",
            Self::Interrupcion => "La operación quedó interrumpida.",
            Self::Incidencia => "La operación dejó un resultado pendiente o incompleto.",
            Self::Manual => "Reporte iniciado por el usuario.",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
enum Codigo {
    Windows(i32),
    Hresult(u32),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
enum Modelo {
    Pci(u16, u16),
    Usb(u16, u16),
}

impl Modelo {
    fn desde_id(id: &str) -> Option<Self> {
        let (bus, campos) = id.split_once('\\')?;
        let campos = campos.to_ascii_uppercase();
        let mut campos = campos.split('&');
        let numero = |valor: &str, prefijo| {
            let hex = valor.strip_prefix(prefijo)?;
            if hex.len() != 4 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            u16::from_str_radix(hex, 16).ok()
        };
        let fabricante = campos.next()?;
        let producto = campos.next()?;
        match bus.to_ascii_uppercase().as_str() {
            "PCI" => Some(Self::Pci(
                numero(fabricante, "VEN_")?,
                numero(producto, "DEV_")?,
            )),
            "USB" => Some(Self::Usb(
                numero(fabricante, "VID_")?,
                numero(producto, "PID_")?,
            )),
            _ => None,
        }
    }
}

impl fmt::Display for Modelo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pci(v, d) => write!(f, r"PCI\VEN_{v:04X}&DEV_{d:04X}"),
            Self::Usb(v, d) => write!(f, r"USB\VID_{v:04X}&PID_{d:04X}"),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Reporte {
    instante: u128,
    version: String,
    windows: Option<u32>,
    pub fase: Fase,
    pub motivo: Motivo,
    codigo: Option<Codigo>,
    modelo: Option<Modelo>,
    codigo_dispositivo: Option<u32>,
    anterior: Option<String>,
    propuesta: Option<String>,
    actual: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identificador: Option<String>,
    #[serde(default)]
    recibido: bool,
}

fn version_numerica(valor: &str) -> Option<&str> {
    let partes = valor.split('.');
    let cantidad = partes.clone().count();
    ((2..=4).contains(&cantidad)
        && partes
            .into_iter()
            .all(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit())))
    .then_some(valor)
}

impl Reporte {
    pub fn nuevo(fase: Fase, motivo: Motivo) -> Self {
        Self {
            instante: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            version: env!("CARGO_PKG_VERSION").into(),
            windows: inventario::compilacion_windows(),
            fase,
            motivo,
            codigo: None,
            modelo: None,
            codigo_dispositivo: None,
            anterior: None,
            propuesta: None,
            actual: None,
            identificador: sistema::id_temporal().ok(),
            recibido: false,
        }
    }

    pub fn error(mut self, error: &(dyn Error + 'static)) -> Self {
        let mut origen = Some(error);
        for e in std::iter::from_fn(|| {
            let actual = origen?;
            origen = actual.source();
            Some(actual)
        })
        .take(8)
        {
            self.codigo = e
                .downcast_ref::<io::Error>()
                .and_then(io::Error::raw_os_error)
                .map(Codigo::Windows)
                .or_else(|| {
                    e.downcast_ref::<windows_core::Error>()
                        .map(|e| Codigo::Hresult(e.code().0 as u32))
                });
            if self.codigo.is_some() {
                break;
            }
        }
        self
    }

    pub fn dispositivo(mut self, d: &Dispositivo, propuesta: Option<&str>) -> Self {
        self.modelo = d.ids_hardware.iter().find_map(|id| Modelo::desde_id(id));
        self.codigo_dispositivo = d.codigo_problema.filter(|c| *c != 0);
        self.actual = d
            .version_instalada
            .as_deref()
            .and_then(version_numerica)
            .map(str::to_owned);
        if let Some(version) = propuesta.and_then(version_numerica) {
            self.propuesta = Some(version.to_owned());
        }
        self
    }

    pub fn intento(mut self, i: &Intento) -> Self {
        self.anterior = i
            .version_anterior
            .as_deref()
            .and_then(version_numerica)
            .map(str::to_owned);
        self.propuesta = i
            .version_propuesta
            .as_deref()
            .and_then(version_numerica)
            .map(str::to_owned);
        self.actual = i
            .version_actual
            .as_deref()
            .and_then(version_numerica)
            .map(str::to_owned)
            .or(self.actual);
        if let Some(codigo) = i.codigo_actual {
            self.codigo_dispositivo = (codigo != 0).then_some(codigo);
        }
        self
    }

    pub fn titulo(&self) -> String {
        format!("PointPC · {}", self.fase.titulo())
    }

    pub fn datos(&self) -> Vec<(&'static str, String)> {
        let version = version_numerica(&self.version).unwrap_or("Sin identificar");
        let mut datos = vec![
            ("Versión de PointPC", version.to_owned()),
            ("Operación", self.fase.titulo().to_owned()),
            ("Resultado", self.motivo.descripcion().to_owned()),
        ];
        if let Some(build) = self.windows {
            datos.push(("Windows", format!("Compilación {build}")));
        }
        if let Some(codigo) = &self.codigo {
            datos.push(match codigo {
                Codigo::Windows(c) => ("Error de Windows", c.to_string()),
                Codigo::Hresult(c) => ("HRESULT", format!("0x{c:08X}")),
            });
        }
        if let Some(modelo) = &self.modelo {
            datos.push(("Modelo de hardware", modelo.to_string()));
        }
        if let Some(codigo) = self.codigo_dispositivo {
            datos.push(("Código del dispositivo", codigo.to_string()));
        }
        for (etiqueta, valor) in [
            ("Controlador anterior", &self.anterior),
            ("Controlador propuesto", &self.propuesta),
            ("Controlador activo", &self.actual),
        ] {
            if let Some(version) = valor.as_deref().and_then(version_numerica) {
                datos.push((etiqueta, version.to_owned()));
            }
        }
        datos
    }

    pub fn texto(&self) -> String {
        use std::fmt::Write as _;
        let mut texto = String::from("### Información de diagnóstico\n\n");
        for (etiqueta, valor) in self.datos() {
            let _ = writeln!(texto, "- {etiqueta} · {valor}");
        }
        texto.push_str("\n### ¿Qué estabas haciendo?\n\n");
        texto
    }

    pub fn enlace(&self) -> Url {
        let mut url =
            Url::parse(&format!("{REPOSITORIO}/issues/new")).expect("URL fija de PointPC");
        url.query_pairs_mut()
            .append_pair("title", &self.titulo())
            .append_pair("body", &self.texto());
        url
    }

    pub fn referencia(&self) -> Option<String> {
        self.recibido
            .then(|| referencia(self.identificador()))
            .flatten()
    }

    pub fn identificador(&self) -> Option<&str> {
        self.identificador.as_deref().filter(|&id| id_valido(id))
    }

    pub fn enviar(&self) -> io::Result<String> {
        let id = self.identificador().ok_or(io::ErrorKind::InvalidInput)?;
        let cuerpo = self.solicitud(id)?;
        let cuerpo_respuesta =
            http::enviar_reporte(&cuerpo, Instant::now() + Duration::from_secs(12))?;
        #[derive(Deserialize)]
        struct Acuse {
            referencia: String,
        }
        let acuse: Acuse = serde_json::from_str(&cuerpo_respuesta)?;
        if Some(acuse.referencia.as_str()) != referencia(Some(id)).as_deref() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(acuse.referencia)
    }

    fn solicitud(&self, id: &str) -> io::Result<Vec<u8>> {
        Ok(serde_json::to_vec(&serde_json::json!({
            "esquema": 1,
            "id": id,
            "version": version_numerica(&self.version).unwrap_or(env!("CARGO_PKG_VERSION")),
            "windows": self.windows,
            "fase": self.fase,
            "motivo": self.motivo,
            "codigo": self.codigo,
            "modelo": self.modelo.as_ref().map(ToString::to_string),
            "codigo_dispositivo": self.codigo_dispositivo,
            "anterior": self.anterior.as_deref().and_then(version_numerica),
            "propuesta": self.propuesta.as_deref().and_then(version_numerica),
            "actual": self.actual.as_deref().and_then(version_numerica),
        }))?)
    }

    fn guardar_en(&self, ruta: &Path) -> sistema::Resultado<()> {
        self.escribir(ruta, ULTIMO)
    }

    fn escribir(&self, ruta: &Path, nombre: &str) -> sistema::Resultado<()> {
        fs::create_dir_all(ruta)?;
        let temporal = ruta.join(format!("{}.tmp", sistema::id_temporal()?));
        let mut archivo = File::create_new(&temporal)?;
        let resultado = (|| -> sistema::Resultado<()> {
            serde_json::to_writer(&mut archivo, self)?;
            archivo.sync_all()?;
            Ok(())
        })();
        drop(archivo);
        let resultado =
            resultado.and_then(|()| fs::rename(&temporal, ruta.join(nombre)).map_err(Into::into));
        if resultado.is_err() {
            let _ = fs::remove_file(temporal);
        }
        resultado
    }
}

fn id_valido(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn referencia(id: Option<&str>) -> Option<String> {
    Some(format!("PPC-{}", id?.to_ascii_uppercase()))
}

struct EnCurso {
    ruta: PathBuf,
    archivo: Option<File>,
}

impl Drop for EnCurso {
    fn drop(&mut self) {
        drop(self.archivo.take());
        if !std::thread::panicking() {
            let _ = fs::remove_file(&self.ruta);
        }
    }
}

#[derive(Default)]
pub struct Registro {
    ruta: Option<PathBuf>,
    ultimo: Option<Reporte>,
    pendiente: Option<Reporte>,
    en_curso: Option<EnCurso>,
}

impl Registro {
    pub fn abrir(ruta: Option<PathBuf>) -> Self {
        let ultimo = ruta.as_deref().and_then(recuperar);
        let pendiente = ruta
            .as_deref()
            .and_then(|r| File::open(r.join(PENDIENTE)).ok())
            .as_ref()
            .and_then(leer)
            .filter(|r| r.identificador().is_some() && r.referencia().is_none());
        Self {
            ruta,
            ultimo,
            pendiente,
            en_curso: None,
        }
    }

    pub fn ultimo(&self) -> Option<&Reporte> {
        self.ultimo.as_ref()
    }

    pub fn pendiente(&self) -> Option<&Reporte> {
        self.pendiente.as_ref()
    }

    pub fn preparar_envio(&mut self, reporte: &mut Reporte) -> sistema::Resultado<()> {
        if self
            .pendiente
            .as_ref()
            .is_some_and(|p| p.identificador() != reporte.identificador())
        {
            return Err("Hay un reporte pendiente. Ábrelo para reintentar el envío.".into());
        }
        if reporte.identificador().is_none() {
            reporte.identificador = Some(sistema::id_temporal()?);
        }
        if let Some(ruta) = &self.ruta {
            reporte.escribir(ruta, PENDIENTE)?;
        }
        self.pendiente = Some(reporte.clone());
        Ok(())
    }

    pub fn confirmar_envio(&mut self, id: &str) {
        let Some(pendiente) = self
            .pendiente
            .as_ref()
            .filter(|p| p.identificador() == Some(id))
        else {
            return;
        };
        let mut recibido = pendiente.clone();
        recibido.recibido = true;
        let guardar_acuse = self
            .ultimo
            .as_ref()
            .is_none_or(|r| match r.identificador() {
                Some(anterior) => anterior == id,
                None => r.instante == recibido.instante,
            });
        if guardar_acuse {
            self.ultimo = Some(recibido.clone());
        }
        if let Some(ruta) = &self.ruta
            && (!guardar_acuse || recibido.guardar_en(ruta).is_ok())
            && recibido.escribir(ruta, PENDIENTE).is_ok()
        {
            let _ = fs::remove_file(ruta.join(PENDIENTE));
        }
        self.pendiente = None;
    }

    pub fn mostrar_confirmacion(reporte: &mut Reporte, id: &str) {
        if reporte.identificador() == Some(id) {
            reporte.recibido = true;
        }
    }

    pub fn guardar(&mut self, reporte: Reporte) {
        if let Some(ruta) = &self.ruta {
            let _ = reporte.guardar_en(ruta);
        }
        self.ultimo = Some(reporte);
    }

    pub fn comenzar(&mut self, fase: Fase) {
        let Some(ruta) = &self.ruta else { return };
        self.en_curso = abrir_marca(ruta, &Reporte::nuevo(fase, Motivo::Interrupcion)).ok();
    }

    pub fn terminar(&mut self) {
        self.en_curso = None;
    }
}

fn abrir_marca(ruta: &Path, reporte: &Reporte) -> sistema::Resultado<EnCurso> {
    fs::create_dir_all(ruta)?;
    let ruta = ruta.join(format!("{PREFIJO}{}.json", sistema::id_temporal()?));
    let archivo = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&ruta)?;
    let mut marca = EnCurso {
        ruta,
        archivo: Some(archivo),
    };
    if let Some(archivo) = &mut marca.archivo {
        serde_json::to_writer(&mut *archivo, reporte)?;
        archivo.sync_all()?;
    }
    Ok(marca)
}

fn leer(archivo: &File) -> Option<Reporte> {
    if archivo.metadata().ok()?.len() > 8_192 {
        return None;
    }
    serde_json::from_reader(archivo.take(8_192)).ok()
}

fn recuperar(ruta: &Path) -> Option<Reporte> {
    let anterior = File::open(ruta.join(ULTIMO)).ok().as_ref().and_then(leer);
    let mut huerfanos = Vec::new();
    for entrada in fs::read_dir(ruta).ok().into_iter().flatten().flatten() {
        let nombre = entrada.file_name();
        let es_marca = nombre
            .to_str()
            .and_then(|n| n.strip_prefix(PREFIJO))
            .and_then(|n| n.strip_suffix(".json"))
            .is_some_and(|n| n.len() == 32 && n.bytes().all(|b| b.is_ascii_hexdigit()));
        if !es_marca || !entrada.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let ruta = entrada.path();
        // La sesión activa mantiene el archivo abierto en modo exclusivo.
        if let Ok(archivo) = OpenOptions::new().read(true).share_mode(0).open(&ruta) {
            let reporte = leer(&archivo).filter(|r| r.motivo == Motivo::Interrupcion);
            huerfanos.push((ruta, archivo, reporte));
        }
    }
    let interrumpido = huerfanos
        .iter()
        .filter_map(|(_, _, reporte)| reporte.as_ref())
        .max_by_key(|r| r.instante);
    let nuevo = interrumpido.filter(|r| anterior.as_ref().is_none_or(|a| a.instante < r.instante));
    let eliminar = nuevo.is_none_or(|r| r.guardar_en(ruta).is_ok());
    let ultimo = nuevo.cloned().or(anterior);
    for (ruta, archivo, _) in huerfanos {
        drop(archivo);
        if eliminar {
            let _ = fs::remove_file(ruta);
        }
    }
    ultimo
}

pub fn guardar_fallo_de_inicio(e: &(dyn Error + 'static)) {
    if let Ok(ruta) = sistema::ruta_reportes() {
        let _ = Reporte::nuevo(Fase::Inicio, Motivo::Fallo)
            .error(e)
            .guardar_en(&ruta);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn prepara_un_issue_del_wifi_con_campos_permitidos() {
        let d = Dispositivo {
            nombre: "Wi-Fi de Alicia".into(),
            instancia: r"PCI\VEN_8086&DEV_43F0\SERIAL123".into(),
            clase: Some("Net".into()),
            presente: true,
            codigo_problema: Some(10),
            version_instalada: Some("24.80.0.2".into()),
            inf: Some("oem42.inf".into()),
            ids_hardware: vec![r"PCI\VEN_8086&DEV_43F0&SUBSYS_12345678\SERIAL123".into()],
            ids_compatibles: Vec::new(),
        };
        let i = Intento {
            instante: 1,
            instancia: d.instancia.clone(),
            version_anterior: Some("23.60.1.2".into()),
            version_propuesta: Some("24.80.0.2".into()),
            version_actual: d.version_instalada.clone(),
            inf_actual: d.inf.clone(),
            codigo_anterior: Some(10),
            codigo_actual: Some(10),
            reinicio: false,
            error: Some(r"C:\Users\Alicia\Descargas\Controlador.zip".into()),
        };
        let error = io::Error::from_raw_os_error(5);
        let reporte = Reporte::nuevo(Fase::Instalacion, Motivo::Incidencia)
            .dispositivo(&d, None)
            .intento(&i)
            .error(&error);
        let texto = reporte.texto();
        assert!(texto.contains(r"PCI\VEN_8086&DEV_43F0"));
        assert!(texto.contains("Código del dispositivo · 10"));
        assert!(texto.contains("Controlador anterior · 23.60.1.2"));
        assert!(texto.contains("Controlador activo · 24.80.0.2"));
        assert!(texto.contains("Error de Windows · 5"));
        for dato_privado in ["Alicia", "SERIAL123", "SYS_12345678", "oem42.inf"] {
            assert!(!texto.contains(dato_privado));
            assert!(
                !serde_json::to_string(&reporte)
                    .unwrap()
                    .contains(dato_privado)
            );
        }
        let enlace = reporte.enlace();
        assert_eq!(enlace.host_str(), Some("github.com"));
        assert_eq!(
            enlace.path(),
            "/eltecnologoem/PointPC-by-EliezerMolina/issues/new"
        );
        assert!(enlace.as_str().len() < 1700);
        let campos: std::collections::HashMap<_, _> = enlace.query_pairs().collect();
        assert_eq!(campos["body"], texto);
        assert_eq!(campos["title"], reporte.titulo());
    }

    #[test]
    fn conserva_el_envio_pendiente_y_la_referencia_despues_de_reabrir() -> sistema::Resultado<()> {
        let ruta = std::env::temp_dir().join(format!("pointpc-envio-{}", sistema::id_temporal()?));
        let mut registro = Registro::abrir(Some(ruta.clone()));
        let mut reporte = Reporte::nuevo(Fase::Instalacion, Motivo::Fallo);
        registro.guardar(reporte.clone());
        registro.preparar_envio(&mut reporte)?;
        let id = reporte.identificador().unwrap().to_owned();
        let cuerpo: serde_json::Value = serde_json::from_slice(&reporte.solicitud(&id)?)?;
        assert_eq!(cuerpo["id"], id);
        assert_eq!(cuerpo["esquema"], 1);
        for dato_local in [
            "instante",
            "identificador",
            "recibido",
            "correo",
            "instancia",
        ] {
            assert!(cuerpo.get(dato_local).is_none());
        }

        let mut reabierto = Registro::abrir(Some(ruta.clone()));
        assert_eq!(
            reabierto.pendiente().unwrap().identificador(),
            Some(id.as_str())
        );
        assert_eq!(reabierto.pendiente().unwrap().referencia(), None);
        let mut otro = Reporte::nuevo(Fase::Revision, Motivo::Fallo);
        assert!(reabierto.preparar_envio(&mut otro).is_err());
        reabierto.confirmar_envio(&id);
        let confirmado = Registro::abrir(Some(ruta.clone()));
        assert!(confirmado.pendiente().is_none());
        assert_eq!(
            confirmado.ultimo().unwrap().referencia(),
            Some(format!("PPC-{}", id.to_ascii_uppercase()))
        );
        fs::remove_file(ruta.join(ULTIMO))?;
        fs::remove_dir(&ruta)?;
        Ok(())
    }

    #[test]
    fn recupera_un_fallo_o_una_interrupcion_sin_confundir_otra_sesion_activa()
    -> sistema::Resultado<()> {
        let ruta =
            std::env::temp_dir().join(format!("pointpc-reportes-{}", sistema::id_temporal()?));
        let mut registro = Registro::abrir(Some(ruta.clone()));
        registro.guardar(Reporte::nuevo(Fase::Instalacion, Motivo::Fallo));
        registro.guardar(Reporte::nuevo(Fase::Limpieza, Motivo::Incidencia));
        registro.comenzar(Fase::Limpieza);
        assert_eq!(
            Registro::abrir(Some(ruta.clone())).ultimo().unwrap().fase,
            Fase::Limpieza
        );
        registro.terminar();
        let otro = Registro::abrir(Some(ruta.clone()));
        assert_eq!(otro.ultimo().unwrap().motivo, Motivo::Incidencia);
        let mut reporte = Reporte::nuevo(Fase::Descarga, Motivo::Interrupcion);
        reporte.instante += 1;
        let mut marca = abrir_marca(&ruta, &reporte)?;
        assert_eq!(
            Registro::abrir(Some(ruta.clone())).ultimo().unwrap().fase,
            Fase::Limpieza
        );
        // Cerrar el descriptor sin ejecutar Drop reproduce la marca que deja el proceso interrumpido.
        drop(marca.archivo.take());
        std::mem::forget(marca);
        let recuperado = Registro::abrir(Some(ruta.clone()));
        assert_eq!(recuperado.ultimo().unwrap().fase, Fase::Descarga);
        assert_eq!(recuperado.ultimo().unwrap().motivo, Motivo::Interrupcion);
        assert_eq!(fs::read_dir(&ruta)?.count(), 1);
        fs::remove_file(ruta.join(ULTIMO))?;
        fs::remove_dir(&ruta)?;
        Ok(())
    }
}
