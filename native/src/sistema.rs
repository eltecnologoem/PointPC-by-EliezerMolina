use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{GetLastError, LocalFree},
        Security::{
            Cryptography::{
                BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, CERT_NAME_SIMPLE_DISPLAY_TYPE,
                CertGetNameStringW,
            },
            WinTrust::{
                WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO,
                WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY,
                WTD_UI_NONE, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData,
                WinVerifyTrust,
            },
        },
        System::{Com::CoTaskMemFree, SystemInformation::GetSystemDirectoryW},
        UI::{
            Shell::{
                FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_ProgramData, IsUserAnAdmin,
                SHGetKnownFolderPath, ShellExecuteW,
            },
            WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL},
        },
    },
    core::w,
};

pub type Resultado<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub const SITIO: &str = "https://eliezermolina.org/recursos/point-pc";
const SIN_CONSOLA: u32 = 0x0800_0000;

pub fn texto_w(valor: impl AsRef<OsStr>) -> Vec<u16> {
    valor.as_ref().encode_wide().chain([0]).collect()
}

pub unsafe fn desde_w(mut texto: *const u16) -> String {
    if texto.is_null() {
        return String::new();
    }
    let inicio = texto;
    unsafe {
        while *texto != 0 {
            texto = texto.add(1);
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(
            inicio,
            texto.offset_from(inicio) as usize,
        ))
    }
}

pub fn es_administrador() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

pub fn elevar() -> Resultado<()> {
    let exe = texto_w(std::env::current_exe()?);
    ejecutar_shell(w!("runas"), exe.as_ptr(), w!("--elevado"))
}

pub fn abrir_ruta(ruta: impl AsRef<OsStr>) -> Resultado<()> {
    let ruta = texto_w(ruta);
    ejecutar_shell(w!("open"), ruta.as_ptr(), null())
}

fn ejecutar_shell(verbo: *const u16, objeto: *const u16, argumentos: *const u16) -> Resultado<()> {
    let estado =
        unsafe { ShellExecuteW(null_mut(), verbo, objeto, argumentos, null(), SW_SHOWNORMAL) }
            as isize;
    if estado <= 32 {
        return Err(format!("Windows no pudo abrir la operación ({estado}).").into());
    }
    Ok(())
}

pub fn mostrar_error(error: &str) {
    let mensaje = texto_w(error);
    unsafe {
        MessageBoxW(
            null_mut(),
            mensaje.as_ptr(),
            w!("PointPC by EliezerMolina"),
            MB_OK | MB_ICONERROR,
        )
    };
}

fn directorio_conocido(id: &windows_sys::core::GUID) -> Resultado<PathBuf> {
    let mut ruta = null_mut();
    let codigo = unsafe { SHGetKnownFolderPath(id, 0, null_mut(), &mut ruta) };
    if codigo < 0 || ruta.is_null() {
        return Err(format!(
            "Windows no pudo localizar la carpeta (0x{:08X}).",
            codigo as u32
        )
        .into());
    }
    let path = unsafe {
        let mut end = ruta;
        while *end != 0 {
            end = end.add(1);
        }
        let path = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(
            ruta,
            end.offset_from(ruta) as usize,
        )));
        CoTaskMemFree(ruta.cast());
        path
    };
    Ok(path)
}

pub fn descargas() -> Resultado<PathBuf> {
    let ruta = directorio_conocido(&FOLDERID_Downloads)?.join("ControladoresListos");
    fs::create_dir_all(&ruta)?;
    Ok(ruta)
}

pub fn ruta_historial() -> Resultado<PathBuf> {
    Ok(directorio_conocido(&FOLDERID_LocalAppData)?
        .join("PointPC")
        .join("Historial"))
}

pub fn ruta_reportes() -> Resultado<PathBuf> {
    Ok(directorio_conocido(&FOLDERID_LocalAppData)?
        .join("PointPC")
        .join("Reportes"))
}

pub fn id_temporal() -> Resultado<String> {
    let mut bytes = [0u8; 16];
    let codigo = unsafe {
        BCryptGenRandom(
            null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if codigo < 0 {
        return Err("Windows no pudo crear un identificador único.".into());
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn archivo_sistema(nombre: &str) -> Resultado<PathBuf> {
    let mut buffer = [0u16; 32768];
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(io::Error::last_os_error().into());
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..len])).join(nombre))
}

pub fn comando_sistema(nombre: &str, args: &[&OsStr]) -> Resultado<Output> {
    Ok(Command::new(archivo_sistema(nombre)?)
        .args(args)
        .creation_flags(SIN_CONSOLA)
        .stdin(Stdio::null())
        .output()?)
}

pub fn salida_comando(out: &Output) -> String {
    let salida = String::from_utf8_lossy(&out.stdout);
    let error = String::from_utf8_lossy(&out.stderr);
    format!("{salida}{error}")
}

pub fn ejecutar_instalador(programa: &Path) -> Resultado<i32> {
    let estado = Command::new(programa)
        .current_dir(programa.parent().ok_or("Ruta del instalador inválida.")?)
        .stdin(Stdio::null())
        .status()?;
    estado
        .code()
        .ok_or_else(|| "El instalador no devolvió un código de salida.".into())
}

pub fn firma(ruta: &Path) -> Resultado<String> {
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let archivo = texto_w(ruta);
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: archivo.as_ptr(),
        ..Default::default()
    };
    let mut datos = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    datos.Anonymous.pFile = &mut info;
    let hwnd = (-1isize) as *mut _;
    let status =
        unsafe { WinVerifyTrust(hwnd, &mut action, (&mut datos as *mut WINTRUST_DATA).cast()) };
    let firmante = if status == 0 {
        unsafe {
            let prov = WTHelperProvDataFromStateData(datos.hWVTStateData);
            if prov.is_null() {
                String::new()
            } else {
                let signer = WTHelperGetProvSignerFromChain(prov, 0, 0, 0);
                if signer.is_null()
                    || (*signer).csCertChain == 0
                    || (*signer).pasCertChain.is_null()
                {
                    String::new()
                } else {
                    let cert = (*(*signer).pasCertChain).pCert;
                    let len = CertGetNameStringW(
                        cert,
                        CERT_NAME_SIMPLE_DISPLAY_TYPE,
                        0,
                        null(),
                        null_mut(),
                        0,
                    );
                    let mut name = vec![0u16; len as usize];
                    if len > 1 {
                        CertGetNameStringW(
                            cert,
                            CERT_NAME_SIMPLE_DISPLAY_TYPE,
                            0,
                            null(),
                            name.as_mut_ptr(),
                            len,
                        );
                    }
                    String::from_utf16_lossy(&name)
                        .trim_end_matches('\0')
                        .to_owned()
                }
            }
        }
    } else {
        String::new()
    };
    datos.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe { WinVerifyTrust(hwnd, &mut action, (&mut datos as *mut WINTRUST_DATA).cast()) };
    if status != 0 {
        return Err(format!("Windows no verificó la firma (0x{:08X}).", status as u32).into());
    }
    Ok(firmante)
}

pub struct DirectorioSeguro(PathBuf);

impl DirectorioSeguro {
    pub fn crear() -> Resultado<Self> {
        use windows_sys::Win32::{
            Security::{
                Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
                SECURITY_ATTRIBUTES,
            },
            Storage::FileSystem::CreateDirectoryW,
        };
        if !es_administrador() {
            return Err("Abre PointPC y concede el permiso de administrador.".into());
        }
        let ruta =
            directorio_conocido(&FOLDERID_ProgramData)?.join(format!("PointPC-{}", id_temporal()?));
        let mut descriptor = null_mut();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("O:BAG:SYD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)"),
                1,
                &mut descriptor,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let atributos = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let wide = texto_w(&ruta);
        let creado = unsafe { CreateDirectoryW(wide.as_ptr(), &atributos) };
        let err = unsafe { GetLastError() };
        unsafe {
            LocalFree(descriptor);
        }
        if creado == 0 {
            return Err(io::Error::from_raw_os_error(err as i32).into());
        }
        Ok(Self(ruta))
    }

    pub fn ruta(&self) -> &Path {
        &self.0
    }
}

impl Drop for DirectorioSeguro {
    fn drop(&mut self) {
        // La ruta se genera localmente, bajo ProgramData, con una ACL privada.
        let _ = fs::remove_dir_all(&self.0);
    }
}
