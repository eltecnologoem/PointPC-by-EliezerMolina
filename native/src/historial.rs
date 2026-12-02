use crate::{
    inventario::Dispositivo,
    sistema::{self, Resultado},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Intento {
    pub instante: u128,
    pub instancia: String,
    pub version_anterior: Option<String>,
    pub version_propuesta: Option<String>,
    pub version_actual: Option<String>,
    pub inf_actual: Option<String>,
    pub codigo_anterior: Option<u32>,
    pub codigo_actual: Option<u32>,
    pub reinicio: bool,
    pub error: Option<String>,
}

impl Intento {
    pub fn observar(
        antes: &Dispositivo,
        despues: Option<&Dispositivo>,
        version_propuesta: Option<&str>,
        reinicio: bool,
        error: Option<&str>,
    ) -> Self {
        Self {
            instante: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            instancia: antes.instancia.clone(),
            version_anterior: antes.version_instalada.clone(),
            version_propuesta: version_propuesta.map(str::to_owned),
            version_actual: despues.and_then(|d| d.version_instalada.clone()),
            inf_actual: despues.and_then(|d| d.inf.clone()),
            codigo_anterior: antes.codigo_problema,
            codigo_actual: despues.and_then(|d| d.codigo_problema),
            reinicio: reinicio || despues.is_some_and(|d| d.codigo_problema == Some(14)),
            error: error.map(str::to_owned),
        }
    }

    pub fn aplicado(&self) -> bool {
        self.version_actual.is_some()
            && (self.version_actual != self.version_anterior
                || (self.error.is_none() && self.version_actual == self.version_propuesta))
    }

    pub fn resuelto(&self) -> bool {
        self.codigo_actual == Some(0)
            && (self.version_propuesta.is_none() || self.aplicado())
            && self.error.is_none()
    }

    pub fn estado(&self) -> String {
        if self.reinicio {
            return "Reinicio pendiente".into();
        }
        match self.codigo_actual {
            Some(0) if self.resuelto() => format!(
                "Instalado · {}",
                self.version_actual.as_deref().unwrap_or("—")
            ),
            Some(0) if self.error.is_none() => "Windows conservó el controlador actual".into(),
            Some(codigo) if codigo != 0 && self.aplicado() => {
                format!("Controlador instalado · persiste el código {codigo}")
            }
            Some(codigo) if codigo != 0 => format!("Persiste el código {codigo}"),
            _ => self
                .error
                .clone()
                .unwrap_or_else(|| "Estado del dispositivo pendiente de comprobar".into()),
        }
    }
}

#[derive(Default)]
pub struct Historial(HashMap<String, Intento>);

impl Historial {
    pub fn cargar(ruta: &Path) -> io::Result<Self> {
        let entradas = match fs::read_dir(ruta) {
            Ok(entradas) => entradas,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let mut historial = Self::default();
        for entrada in entradas.flatten() {
            let nombre = entrada.file_name();
            let Some(id) = nombre.to_str().and_then(|s| s.strip_suffix(".json")) else {
                continue;
            };
            if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            if !entrada.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let Ok(archivo) = File::open(entrada.path()) else {
                continue;
            };
            // Un resultado incompleto o de otro formato no bloquea el inicio de PointPC.
            if let Ok(intentos) =
                serde_json::from_reader::<_, Vec<Intento>>(archivo.take(1024 * 1024))
            {
                historial.incorporar(&intentos);
            }
        }
        Ok(historial)
    }

    pub fn incorporar(&mut self, intentos: &[Intento]) {
        for i in intentos {
            let clave = i.instancia.to_ascii_uppercase();
            if self
                .0
                .get(&clave)
                .is_none_or(|actual| i.instante >= actual.instante)
            {
                self.0.insert(clave, i.clone());
            }
        }
    }

    pub fn ultimo(&self, d: &Dispositivo) -> Option<&Intento> {
        self.0.get(&d.instancia.to_ascii_uppercase())
    }

    pub fn requiere_diagnostico(&self, d: &Dispositivo) -> bool {
        if !d.presente || d.codigo_problema != Some(10) || d.version_instalada.is_none() {
            return false;
        }
        let fallo_registrado = self.ultimo(d).is_some_and(|i| {
            i.codigo_actual == Some(10)
                && i.version_actual == d.version_instalada
                && i.inf_actual == d.inf
                && !i.reinicio
        });
        fallo_registrado
            || (d.clase.as_deref() == Some("Net")
                && matches!(d.instancia.split('\\').next(), Some("PCI" | "USB")))
    }
}

pub fn guardar(ruta: &Path, intentos: &[Intento]) -> Resultado<()> {
    if intentos.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(ruta)?;
    let id = sistema::id_temporal()?;
    let incompleto = ruta.join(format!("{id}.tmp"));
    let publicado = ruta.join(format!("{id}.json"));
    let archivo = File::create_new(&incompleto)?;
    let guardar = || -> Resultado<()> {
        serde_json::to_writer(&archivo, intentos)?;
        archivo.sync_all()?;
        drop(archivo);
        fs::rename(&incompleto, publicado)?;
        Ok(())
    };
    let resultado = guardar();
    if resultado.is_err() {
        let _ = fs::remove_file(incompleto);
    }
    resultado
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn conserva_el_resultado_y_consulta_el_estado_vigente() -> Resultado<()> {
        let antes = Dispositivo {
            nombre: "Adaptador de prueba".into(),
            instancia: r"PCI\Test\1".into(),
            clase: Some("Net".into()),
            presente: true,
            codigo_problema: Some(10),
            version_instalada: Some("24.40.0.4".into()),
            inf: Some("oem53.inf".into()),
            ids_hardware: Vec::new(),
            ids_compatibles: Vec::new(),
        };
        let mut despues = antes.clone();
        despues.version_instalada = Some("24.80.0.2".into());
        despues.inf = Some("oem16.inf".into());
        let intento = Intento::observar(&antes, Some(&despues), Some("24.80.0.2"), false, None);
        let ruta = std::env::temp_dir().join(format!("PointPC-prueba-{}", sistema::id_temporal()?));
        fs::create_dir(&ruta)?;
        let guardado = guardar(&ruta, &[intento]);
        let reabierto = Historial::cargar(&ruta);
        for archivo in fs::read_dir(&ruta)? {
            fs::remove_file(archivo?.path())?;
        }
        fs::remove_dir(&ruta)?;
        guardado?;
        let reabierto = reabierto?;
        let encontrado = reabierto
            .ultimo(&despues)
            .ok_or("Falta el intento persistido")?;
        assert_eq!(encontrado.version_anterior.as_deref(), Some("24.40.0.4"));
        assert_eq!(encontrado.version_actual.as_deref(), Some("24.80.0.2"));
        assert!(encontrado.aplicado());
        assert!(!encontrado.resuelto());
        assert!(reabierto.requiere_diagnostico(&despues));
        despues.codigo_problema = Some(0);
        assert!(!reabierto.requiere_diagnostico(&despues));
        Ok(())
    }
}
