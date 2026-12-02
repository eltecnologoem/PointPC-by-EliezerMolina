use crate::{
    inventario::{self, Dispositivo},
    mantenimiento,
    sistema::{self, Resultado},
};
use serde::Serialize;
use std::{
    io,
    mem::size_of,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Devices::{
        DeviceAndDriverInstallation::{
            HDEVINFO, SP_DEVINFO_DATA, SP_DRVINFO_DATA_V2_W, SP_DRVINFO_DETAIL_DATA_W,
            SPDIT_COMPATDRIVER, SetupDiBuildDriverInfoList, SetupDiCreateDeviceInfoList,
            SetupDiDestroyDeviceInfoList, SetupDiEnumDriverInfoW, SetupDiGetDevicePropertyW,
            SetupDiGetDriverInfoDetailW, SetupDiOpenDeviceInfoW, SetupGetInfPublishedNameW,
        },
        Properties::DEVPROP_TYPE_STRING,
    },
    Foundation::{DEVPROPKEY, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, ERROR_NOT_FOUND},
};

const FMTID_CONTROLADOR: windows_sys::core::GUID =
    windows_sys::core::GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29);
const IDENTIDAD_ACTIVA: DEVPROPKEY = DEVPROPKEY {
    fmtid: FMTID_CONTROLADOR,
    pid: 3,
};
// Identidad del respaldo que consulta DiRollbackDriver. La ausencia o un formato
// desconocido se trata sin inferir el respaldo a partir del orden de versiones.
const IDENTIDAD_RESPALDO: DEVPROPKEY = DEVPROPKEY {
    fmtid: FMTID_CONTROLADOR,
    pid: 4,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Opcion {
    pub inf: String,
    pub version: String,
    pub proveedor: String,
    pub respaldo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Respaldo {
    Confirmado,
    Ausente,
    SinVerificar,
}

#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    pub dispositivo: Dispositivo,
    pub respaldo: Respaldo,
    pub opciones: Vec<Opcion>,
}

pub(crate) struct DispositivoSetup {
    pub set: HDEVINFO,
    pub datos: SP_DEVINFO_DATA,
}

impl DispositivoSetup {
    pub fn abrir(instancia: &str) -> io::Result<Self> {
        let set = unsafe { SetupDiCreateDeviceInfoList(null(), null_mut()) };
        if set == -1 {
            return Err(io::Error::last_os_error());
        }
        let mut d = Self {
            set,
            datos: SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            },
        };
        let id = sistema::texto_w(instancia);
        comprobar(unsafe {
            SetupDiOpenDeviceInfoW(d.set, id.as_ptr(), null_mut(), 0, &mut d.datos)
        })?;
        Ok(d)
    }

    fn propiedad(&self, clave: &DEVPROPKEY) -> io::Result<Option<String>> {
        let mut tipo = 0;
        let mut requerido = 0;
        if unsafe {
            SetupDiGetDevicePropertyW(
                self.set,
                &self.datos,
                clave,
                &mut tipo,
                null_mut(),
                0,
                &mut requerido,
                0,
            )
        } != 0
        {
            return Ok(None);
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
            return Ok(None);
        }
        if error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32) {
            return Err(error);
        }
        if tipo != DEVPROP_TYPE_STRING || requerido == 0 || requerido > 8192 || requerido % 2 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Identidad del controlador inesperada.",
            ));
        }
        let mut buffer = vec![0u16; requerido as usize / 2];
        comprobar(unsafe {
            SetupDiGetDevicePropertyW(
                self.set,
                &self.datos,
                clave,
                &mut tipo,
                buffer.as_mut_ptr().cast(),
                requerido,
                null_mut(),
                0,
            )
        })?;
        if tipo != DEVPROP_TYPE_STRING {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Cambió el tipo de identidad del controlador.",
            ));
        }
        let texto = utf16(&buffer);
        Ok((!texto.is_empty()).then_some(texto))
    }

    pub fn controlador(&self, indice: u32) -> io::Result<Option<SP_DRVINFO_DATA_V2_W>> {
        let mut info = SP_DRVINFO_DATA_V2_W {
            cbSize: size_of::<SP_DRVINFO_DATA_V2_W>() as u32,
            ..Default::default()
        };
        if unsafe {
            SetupDiEnumDriverInfoW(self.set, &self.datos, SPDIT_COMPATDRIVER, indice, &mut info)
        } != 0
        {
            return Ok(Some(info));
        }
        let e = io::Error::last_os_error();
        if e.raw_os_error() == Some(ERROR_NO_MORE_ITEMS as i32) {
            Ok(None)
        } else {
            Err(e)
        }
    }

    pub fn opcion(&self, controlador: &SP_DRVINFO_DATA_V2_W) -> io::Result<Opcion> {
        let mut detalle = SP_DRVINFO_DETAIL_DATA_W {
            cbSize: size_of::<SP_DRVINFO_DETAIL_DATA_W>() as u32,
            ..Default::default()
        };
        let correcto = unsafe {
            SetupDiGetDriverInfoDetailW(
                self.set,
                &self.datos,
                controlador,
                &mut detalle,
                size_of::<SP_DRVINFO_DETAIL_DATA_W>() as u32,
                null_mut(),
            )
        };
        if correcto == 0 {
            let e = io::Error::last_os_error();
            // SetupAPI entrega los campos fijos aunque falte espacio para la lista de IDs.
            if e.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32) {
                return Err(e);
            }
        }
        let mut publicado = [0u16; 260];
        comprobar(unsafe {
            SetupGetInfPublishedNameW(
                detalle.InfFileName.as_ptr(),
                publicado.as_mut_ptr(),
                publicado.len() as u32,
                null_mut(),
            )
        })?;
        let ruta = utf16(&publicado);
        let inf = Path::new(&ruta)
            .file_name()
            .and_then(|p| p.to_str())
            .filter(|p| nombre_inf(p))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Windows devolvió un INF inválido.",
                )
            })?;
        let v = controlador.DriverVersion;
        let version = format!(
            "{}.{}.{}.{}",
            v >> 48,
            (v >> 32) & 0xffff,
            (v >> 16) & 0xffff,
            v & 0xffff
        );
        Ok(Opcion {
            inf: inf.to_ascii_lowercase(),
            version,
            proveedor: utf16(&controlador.ProviderName),
            respaldo: false,
        })
    }

    fn compatibles(&mut self) -> io::Result<Vec<Opcion>> {
        comprobar(unsafe {
            SetupDiBuildDriverInfoList(self.set, &mut self.datos, SPDIT_COMPATDRIVER)
        })?;
        let mut opciones = Vec::new();
        for n in 0.. {
            let Some(info) = self.controlador(n)? else {
                break;
            };
            if let Ok(opcion) = self.opcion(&info) {
                if !opciones.contains(&opcion) {
                    opciones.push(opcion);
                }
            }
        }
        Ok(opciones)
    }
}

impl Drop for DispositivoSetup {
    fn drop(&mut self) {
        unsafe { SetupDiDestroyDeviceInfoList(self.set) };
    }
}

fn comprobar(valor: i32) -> io::Result<()> {
    if valor != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn utf16(buffer: &[u16]) -> String {
    String::from_utf16_lossy(&buffer[..buffer.iter().position(|v| *v == 0).unwrap_or(buffer.len())])
}

pub fn nombre_inf(s: &str) -> bool {
    s.len() > 4
        && s.to_ascii_lowercase().ends_with(".inf")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn version(s: &str) -> Option<[u16; 4]> {
    let mut salida = [0; 4];
    let mut partes = s.split('.');
    for p in &mut salida {
        *p = partes.next()?.parse().ok()?;
    }
    partes.next().is_none().then_some(salida)
}

fn identidad(s: &str) -> Option<(&str, &str)> {
    let mut partes = s.splitn(5, ':');
    let inf = partes.next().filter(|s| nombre_inf(s))?;
    partes.next().filter(|s| !s.is_empty())?;
    partes.next().filter(|s| !s.is_empty())?;
    let ver = partes.next().filter(|s| version(s).is_some())?;
    partes.next().filter(|s| !s.is_empty())?;
    Some((inf, ver))
}

fn coincide(opcion: &Opcion, inf: &str, ver: &str) -> bool {
    opcion.inf.eq_ignore_ascii_case(inf) && opcion.version == ver
}

pub fn consultar(d: &Dispositivo) -> Resultado<Plan> {
    let lista = inventario::revisar(false)?;
    let actual = lista
        .dispositivos
        .into_iter()
        .find(|a| {
            a.instancia == d.instancia
                && a.inf == d.inf
                && a.version_instalada == d.version_instalada
                && mantenimiento::recuperable(a)
        })
        .ok_or("El controlador activo cambió. Vuelve a comprobar el dispositivo.")?;
    let inf = actual
        .inf
        .as_deref()
        .ok_or("Windows no informa el controlador activo.")?;
    let ver = actual
        .version_instalada
        .as_deref()
        .ok_or("Windows no informa la versión activa.")?;
    let v = version(ver).ok_or("Windows devolvió una versión activa desconocida.")?;
    let mut setup = DispositivoSetup::abrir(&actual.instancia)?;
    let respaldo_windows = match setup
        .propiedad(&IDENTIDAD_ACTIVA)
        .ok()
        .flatten()
        .as_deref()
        .and_then(identidad)
    {
        Some((a, b)) if inf.eq_ignore_ascii_case(a) && b == ver => {
            setup.propiedad(&IDENTIDAD_RESPALDO)
        }
        _ => Err(io::Error::other("Windows no confirmó la identidad activa.")),
    };
    let mut opciones: Vec<_> = setup
        .compatibles()?
        .into_iter()
        .filter(|o| !coincide(o, inf, ver))
        .collect();
    let respaldo = match respaldo_windows {
        Ok(None) => Respaldo::Ausente,
        Ok(Some(id)) => {
            if let Some(o) = identidad(&id)
                .and_then(|(inf, ver)| opciones.iter_mut().find(|o| coincide(o, inf, ver)))
            {
                o.respaldo = true;
                Respaldo::Confirmado
            } else {
                Respaldo::SinVerificar
            }
        }
        Err(_) => Respaldo::SinVerificar,
    };
    opciones.retain(|o| {
        o.respaldo
            || (version(&o.version).is_some_and(|p| p < v)
                && mantenimiento::localizar_version_almacen(&actual, &o.inf, &o.version).is_ok())
    });
    opciones.sort_by_key(|o| std::cmp::Reverse((o.respaldo, version(&o.version))));
    Ok(Plan {
        dispositivo: actual,
        respaldo,
        opciones,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn valida_la_identidad_de_respaldo() {
        assert_eq!(
            identidad(r"oem53.inf:abc123:Install_Wifi:24.40.0.4:PCI\VEN_8086"),
            Some(("oem53.inf", "24.40.0.4"))
        );
        assert!(identidad(r"..\oem53.inf:0:Install:24.40.0.4:PCI\VEN_8086").is_none());
        assert!(identidad("oem53.inf:0:Install:24.40.0.4").is_none());
    }
}
