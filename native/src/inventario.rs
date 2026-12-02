use serde::Serialize;
use std::{
    collections::HashSet,
    io,
    mem::{size_of, size_of_val},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Devices::{
        DeviceAndDriverInstallation::{
            CM_Get_DevNode_Status, DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA,
            SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
            SetupDiGetDeviceInstanceIdW, SetupDiGetDevicePropertyW,
        },
        Properties::{
            DEVPKEY_Device_Class, DEVPKEY_Device_CompatibleIds, DEVPKEY_Device_DeviceDesc,
            DEVPKEY_Device_DriverInfPath, DEVPKEY_Device_DriverVersion,
            DEVPKEY_Device_FriendlyName, DEVPKEY_Device_HardwareIds, DEVPROP_TYPE_STRING,
            DEVPROP_TYPE_STRING_LIST,
        },
    },
    Foundation::{DEVPROPKEY, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
    System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
};

#[derive(Debug, Clone, Serialize)]
pub struct Dispositivo {
    pub nombre: String,
    pub instancia: String,
    pub clase: Option<String>,
    pub presente: bool,
    pub codigo_problema: Option<u32>,
    pub version_instalada: Option<String>,
    pub inf: Option<String>,
    pub ids_hardware: Vec<String>,
    pub ids_compatibles: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Inventario {
    pub fabricante: Option<String>,
    pub modelo: Option<String>,
    pub placa: Option<String>,
    pub compilacion_windows: Option<u32>,
    pub arquitectura: &'static str,
    pub dispositivos: Vec<Dispositivo>,
}

struct Conjunto(HDEVINFO);

impl Conjunto {
    fn abrir(solo_presentes: bool) -> io::Result<Self> {
        let flags = DIGCF_ALLCLASSES | if solo_presentes { DIGCF_PRESENT } else { 0 };
        let handle = unsafe { SetupDiGetClassDevsW(null(), null(), null_mut(), flags) };
        if handle == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(handle))
    }

    fn recorrer(
        &self,
        mut obtener: impl FnMut(&SP_DEVINFO_DATA) -> io::Result<()>,
    ) -> io::Result<()> {
        for index in 0.. {
            let mut data = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if unsafe { SetupDiEnumDeviceInfo(self.0, index, &mut data) } == 0 {
                let error = io::Error::last_os_error();
                return match error.raw_os_error() {
                    Some(code) if code == ERROR_NO_MORE_ITEMS as i32 => Ok(()),
                    _ => Err(error),
                };
            }
            obtener(&data)?;
        }
        unreachable!("el índice de SetupAPI está acotado por el número de dispositivos")
    }

    fn id(&self, data: &SP_DEVINFO_DATA) -> io::Result<String> {
        let mut buffer = [0u16; 200];
        let mut required = 0;
        if unsafe {
            SetupDiGetDeviceInstanceIdW(
                self.0,
                data,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut required,
            )
        } != 0
        {
            return Ok(utf16(&buffer));
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32) || required == 0 {
            return Err(error);
        }
        let mut buffer = vec![0u16; required as usize];
        if unsafe {
            SetupDiGetDeviceInstanceIdW(
                self.0,
                data,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(utf16(&buffer))
    }

    fn propiedad(&self, data: &SP_DEVINFO_DATA, llave: &DEVPROPKEY, tipo: u32) -> Option<Vec<u16>> {
        let mut formato = 0;
        let mut requerido = 0;
        unsafe {
            SetupDiGetDevicePropertyW(
                self.0,
                data,
                llave,
                &mut formato,
                null_mut(),
                0,
                &mut requerido,
                0,
            )
        };
        if io::Error::last_os_error().raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32)
            || requerido == 0
            || requerido % 2 != 0
        {
            return None;
        }
        let mut buffer = vec![0u16; requerido as usize / 2];
        let obtenido = unsafe {
            SetupDiGetDevicePropertyW(
                self.0,
                data,
                llave,
                &mut formato,
                buffer.as_mut_ptr().cast(),
                requerido,
                null_mut(),
                0,
            )
        };
        (obtenido != 0 && formato == tipo).then_some(buffer)
    }

    fn texto(&self, data: &SP_DEVINFO_DATA, llave: &DEVPROPKEY) -> Option<String> {
        let buffer = self.propiedad(data, llave, DEVPROP_TYPE_STRING)?;
        let valor = utf16(&buffer);
        (!valor.is_empty()).then_some(valor)
    }

    fn lista(&self, data: &SP_DEVINFO_DATA, llave: &DEVPROPKEY) -> Vec<String> {
        self.propiedad(data, llave, DEVPROP_TYPE_STRING_LIST)
            .map(|buffer| decodificar_lista(&buffer))
            .unwrap_or_default()
    }

    fn dispositivo(
        &self,
        data: &SP_DEVINFO_DATA,
        instancia: String,
        presente: bool,
    ) -> Dispositivo {
        let mut estado = 0;
        let mut codigo = 0;
        let resultado = unsafe { CM_Get_DevNode_Status(&mut estado, &mut codigo, data.DevInst, 0) };
        Dispositivo {
            nombre: self
                .texto(data, &DEVPKEY_Device_FriendlyName)
                .or_else(|| self.texto(data, &DEVPKEY_Device_DeviceDesc))
                .unwrap_or_else(|| instancia.clone()),
            instancia,
            clase: self.texto(data, &DEVPKEY_Device_Class),
            presente,
            codigo_problema: (resultado == 0).then_some(codigo),
            version_instalada: self.texto(data, &DEVPKEY_Device_DriverVersion),
            inf: self.texto(data, &DEVPKEY_Device_DriverInfPath),
            ids_hardware: self.lista(data, &DEVPKEY_Device_HardwareIds),
            ids_compatibles: self.lista(data, &DEVPKEY_Device_CompatibleIds),
        }
    }
}

impl Drop for Conjunto {
    fn drop(&mut self) {
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn utf16(buffer: &[u16]) -> String {
    let hasta = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..hasta])
}

fn decodificar_lista(buffer: &[u16]) -> Vec<String> {
    buffer
        .split(|&c| c == 0)
        .take_while(|item| !item.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn registro(ruta: &str, valor: &str) -> Option<String> {
    let ruta: Vec<u16> = ruta.encode_utf16().chain([0]).collect();
    let valor: Vec<u16> = valor.encode_utf16().chain([0]).collect();
    let mut buffer = [0u16; 512];
    let mut bytes = size_of_val(&buffer) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            ruta.as_ptr(),
            valor.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let valor = utf16(&buffer).trim().to_string();
    (!valor.is_empty()).then_some(valor)
}

pub fn compilacion_windows() -> Option<u32> {
    registro(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    )?
    .parse()
    .ok()
}

pub fn revisar(incluir_ausentes: bool) -> io::Result<Inventario> {
    let activos = Conjunto::abrir(true)?;
    let mut presentes = Vec::new();
    activos.recorrer(|data| {
        presentes.push(activos.dispositivo(data, activos.id(data)?, true));
        Ok(())
    })?;
    if incluir_ausentes {
        let ids: HashSet<_> = presentes
            .iter()
            .map(|d| d.instancia.to_ascii_uppercase())
            .collect();
        let todos = Conjunto::abrir(false)?;
        todos.recorrer(|data| {
            let id = todos.id(data)?;
            if !ids.contains(&id.to_ascii_uppercase()) {
                presentes.push(todos.dispositivo(data, id, false));
            }
            Ok(())
        })?;
    }
    presentes.sort_by_key(|d| (!d.presente, d.nombre.to_lowercase()));
    let bios = r"HARDWARE\DESCRIPTION\System\BIOS";
    Ok(Inventario {
        fabricante: registro(bios, "SystemManufacturer"),
        modelo: registro(bios, "SystemProductName"),
        placa: registro(bios, "BaseBoardProduct"),
        compilacion_windows: compilacion_windows(),
        arquitectura: std::env::consts::ARCH,
        dispositivos: presentes,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn interpreta_ids_de_windows_en_utf16() {
        let buffer: Vec<u16> = "PCI\\VEN_8086&DEV_7AA3\0USB\\VID_1234&PID_5678\0\0"
            .encode_utf16()
            .collect();
        assert_eq!(
            decodificar_lista(&buffer),
            [r"PCI\VEN_8086&DEV_7AA3", r"USB\VID_1234&PID_5678"]
        );
        assert!(decodificar_lista(&[0, 0]).is_empty());
    }
}
