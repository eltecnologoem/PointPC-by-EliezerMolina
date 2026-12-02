use crate::http;
use eframe::egui;
use serde::Deserialize;
use std::{
    fmt, io,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

const RUTA: &str = "/repos/eltecnologoem/PointPC-by-EliezerMolina/releases/latest";
pub const REPOSITORIO: &str = "https://github.com/eltecnologoem/PointPC-by-EliezerMolina";
const ZIP: &str = "PointPC-portable.zip";
const SHA256: &str = "PointPC-SHA256.txt";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Version(u32, u32, u32);

impl Version {
    fn leer(texto: &str) -> Option<Self> {
        let mut partes = texto.split('.');
        let numero = |parte: &str| {
            if !parte.bytes().all(|b| b.is_ascii_digit())
                || (parte.starts_with('0') && parte.len() > 1)
            {
                return None;
            }
            parte.parse().ok()
        };
        let mayor = numero(partes.next()?)?;
        let menor = numero(partes.next()?)?;
        let revision = partes.next().map_or(Some(0), numero)?;
        partes
            .next()
            .is_none()
            .then_some(Self(mayor, menor, revision))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0, self.1)?;
        if self.2 != 0 {
            write!(f, ".{}", self.2)?;
        }
        Ok(())
    }
}

fn version_actual() -> Version {
    Version::leer(env!("CARGO_PKG_VERSION")).expect("PointPC usa versiones estables de Cargo")
}

pub fn etiqueta_actual() -> String {
    format!("v{}", version_actual())
}

#[derive(Debug)]
pub struct Publicacion {
    pub etiqueta: String,
    pub descarga: String,
    pub huellas: String,
    pub notas: String,
}

#[derive(Deserialize)]
struct Lanzamiento {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Archivo>,
}

#[derive(Deserialize)]
struct Archivo {
    name: String,
    browser_download_url: String,
}

#[derive(Default)]
pub enum Estado {
    #[default]
    Pendiente,
    Consultando(Receiver<Estado>),
    Disponible(Publicacion),
    AlDia,
    SinPublicacion,
    Error,
}

impl Estado {
    pub fn consultar(&mut self, ctx: &egui::Context) {
        if matches!(self, Self::Consultando(_)) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let tarea = thread::Builder::new()
            .name("actualizaciones".into())
            .spawn(move || {
                let estado = match http::consultar_publicacion(
                    RUTA,
                    Instant::now() + Duration::from_secs(10),
                ) {
                    Ok(json) => evaluar(version_actual(), &json),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Self::SinPublicacion,
                    Err(_) => Self::Error,
                };
                let _ = tx.send(estado);
                ctx.request_repaint();
            });
        *self = if tarea.is_ok() {
            Self::Consultando(rx)
        } else {
            Self::Error
        };
    }

    pub fn recibir(&mut self) {
        if let Self::Consultando(rx) = self {
            match rx.try_recv() {
                Ok(estado) => *self = estado,
                Err(TryRecvError::Disconnected) => *self = Self::Error,
                Err(TryRecvError::Empty) => {}
            }
        }
    }
}

fn evaluar(actual: Version, json: &str) -> Estado {
    let Ok(lanzamiento) = serde_json::from_str::<Lanzamiento>(json) else {
        return Estado::Error;
    };
    if lanzamiento.draft || lanzamiento.prerelease {
        return Estado::SinPublicacion;
    }
    let etiqueta = lanzamiento.tag_name;
    let Some(version) = etiqueta.strip_prefix('v').and_then(Version::leer) else {
        return Estado::Error;
    };
    if version <= actual {
        return Estado::AlDia;
    }
    let base = format!("{REPOSITORIO}/releases/download/{etiqueta}");
    let descarga = format!("{base}/{ZIP}");
    let huellas = format!("{base}/{SHA256}");
    let existe = |nombre, url: &str| {
        lanzamiento
            .assets
            .iter()
            .any(|a| a.name == nombre && a.browser_download_url == url)
    };
    if !existe(ZIP, &descarga) || !existe(SHA256, &huellas) {
        return Estado::Error;
    }
    Estado::Disponible(Publicacion {
        notas: format!("{REPOSITORIO}/releases/tag/{etiqueta}"),
        etiqueta,
        descarga,
        huellas,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn publicacion(etiqueta: &str) -> Value {
        let base = format!("{REPOSITORIO}/releases/download/{etiqueta}");
        json!({
            "tag_name": etiqueta, "draft": false, "prerelease": false,
            "assets": [
                {"name": ZIP, "browser_download_url": format!("{base}/{ZIP}")},
                {"name": SHA256, "browser_download_url": format!("{base}/{SHA256}")}
            ]
        })
    }

    #[test]
    fn detecta_una_version_superior_y_ofrece_sus_urls_exactas() {
        let Estado::Disponible(p) = evaluar(Version(1, 9, 9), &publicacion("v1.10").to_string())
        else {
            panic!("Se esperaba una actualización a v1.10");
        };
        assert_eq!(p.etiqueta, "v1.10");
        assert_eq!(
            p.descarga,
            format!("{REPOSITORIO}/releases/download/v1.10/{ZIP}")
        );
        assert_eq!(
            p.huellas,
            format!("{REPOSITORIO}/releases/download/v1.10/{SHA256}")
        );
        assert_eq!(p.notas, format!("{REPOSITORIO}/releases/tag/v1.10"));
    }

    #[test]
    fn considera_v1_0_y_v1_0_0_equivalentes_e_ignora_versiones_anteriores() {
        for etiqueta in ["v1.0", "v1.0.0", "v0.12.99"] {
            assert!(matches!(
                evaluar(Version(1, 0, 0), &publicacion(etiqueta).to_string()),
                Estado::AlDia
            ));
        }
        assert_eq!(Version(1, 0, 0).to_string(), "1.0");
        assert_eq!(Version(1, 0, 1).to_string(), "1.0.1");
    }

    #[test]
    fn descarta_lanzamientos_incompletos_o_que_no_sean_estables() {
        for campo in ["draft", "prerelease"] {
            let mut datos = publicacion("v1.1");
            datos[campo] = json!(true);
            assert!(matches!(
                evaluar(Version(1, 0, 0), &datos.to_string()),
                Estado::SinPublicacion
            ));
        }
        let mut datos = publicacion("v1.1");
        datos["assets"].as_array_mut().unwrap().pop();
        assert!(matches!(
            evaluar(Version(1, 0, 0), &datos.to_string()),
            Estado::Error
        ));
    }

    #[test]
    fn rechaza_etiquetas_invalidas_y_urls_fuera_de_la_publicacion() {
        for etiqueta in ["v1.1-beta", "v1.1/../otra", "v1.+1", "v1.01", "v1.1.2.3"] {
            assert!(matches!(
                evaluar(Version(1, 0, 0), &publicacion(etiqueta).to_string()),
                Estado::Error
            ));
        }
        let mut datos = publicacion("v1.1");
        datos["assets"][0]["browser_download_url"] =
            json!("https://example.com/PointPC-portable.zip");
        assert!(matches!(
            evaluar(Version(1, 0, 0), &datos.to_string()),
            Estado::Error
        ));
    }
}
