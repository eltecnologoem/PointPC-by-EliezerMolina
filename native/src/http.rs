use std::{
    ffi::c_void,
    io::{self, Write},
    mem::size_of,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use windows_sys::{
    Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_ESCAPE_DISABLE, WINHTTP_FLAG_SECURE,
        WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
        WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    },
    core::w,
};

const MAX_HTML: usize = 2 * 1024 * 1024;
const TIMEOUT_MS: i32 = 7_000;
const CATALOGO: &str = "www.catalog.update.microsoft.com";

struct Handle(*mut c_void);

impl Handle {
    fn abrir(handle: *mut c_void) -> io::Result<Self> {
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

pub struct CatalogoHttp {
    conexion: Handle,
    _sesion: Handle,
}

impl CatalogoHttp {
    pub fn abrir() -> io::Result<Self> {
        Self::conectar(CATALOGO)
    }

    fn conectar(host: &str) -> io::Result<Self> {
        let sesion = Handle::abrir(unsafe {
            WinHttpOpen(
                w!("PointPC/1.0"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            )
        })?;
        comprobar(unsafe {
            WinHttpSetTimeouts(sesion.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS)
        })?;
        let host: Vec<u16> = host.encode_utf16().chain([0]).collect();
        let conexion = Handle::abrir(unsafe { WinHttpConnect(sesion.0, host.as_ptr(), 443, 0) })?;
        Ok(Self {
            conexion,
            _sesion: sesion,
        })
    }

    pub fn consultar(&self, ruta: &str, limite: Instant) -> io::Result<String> {
        self.texto(ruta, None, limite)
    }

    pub fn texto(&self, ruta: &str, post: Option<&[u8]>, limite: Instant) -> io::Result<String> {
        self.respuesta(
            ruta,
            post.map(|datos| {
                (
                    w!("Content-Type: application/x-www-form-urlencoded\r\n"),
                    datos,
                )
            }),
            MAX_HTML as u64,
            limite,
        )
    }

    fn respuesta(
        &self,
        ruta: &str,
        post: Option<(*const u16, &[u8])>,
        maximo: u64,
        limite: Instant,
    ) -> io::Result<String> {
        if Instant::now() >= limite {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let req = self.solicitar(ruta, post)?;
        let mut cuerpo = Vec::new();
        leer(
            &req,
            &mut cuerpo,
            maximo,
            limite,
            &AtomicBool::new(false),
            |_| {},
        )?;
        String::from_utf8(cuerpo).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    fn solicitar(&self, ruta: &str, post: Option<(*const u16, &[u8])>) -> io::Result<Handle> {
        let ruta: Vec<u16> = ruta.encode_utf16().chain([0]).collect();
        let req = Handle::abrir(unsafe {
            WinHttpOpenRequest(
                self.conexion.0,
                if post.is_some() {
                    w!("POST")
                } else {
                    w!("GET")
                },
                ruta.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE,
            )
        })?;
        let redirect = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        comprobar(unsafe {
            WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&redirect as *const u32).cast(),
                size_of::<u32>() as u32,
            )
        })?;
        let (headers, longitud, cuerpo) = match post {
            Some((headers, datos)) => (headers, u32::MAX, datos),
            None => (null(), 0, &[][..]),
        };
        comprobar(unsafe {
            WinHttpSendRequest(
                req.0,
                headers,
                longitud,
                if cuerpo.is_empty() {
                    null()
                } else {
                    cuerpo.as_ptr().cast()
                },
                cuerpo.len() as u32,
                cuerpo.len() as u32,
                0,
            )
        })?;
        comprobar(unsafe { WinHttpReceiveResponse(req.0, null_mut()) })?;
        let mut codigo = 0u32;
        let mut bytes = size_of::<u32>() as u32;
        comprobar(unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut codigo as *mut u32).cast(),
                &mut bytes,
                null_mut(),
            )
        })?;
        if codigo != 200 {
            let clase = if codigo == 404 {
                io::ErrorKind::NotFound
            } else {
                io::ErrorKind::Other
            };
            return Err(io::Error::new(
                clase,
                format!("El servidor devolvió HTTP {codigo}."),
            ));
        }
        Ok(req)
    }
}

pub fn consultar_publicacion(ruta: &str, limite: Instant) -> io::Result<String> {
    CatalogoHttp::conectar("api.github.com")?.consultar(ruta, limite)
}

pub fn enviar_reporte(datos: &[u8], limite: Instant) -> io::Result<String> {
    CatalogoHttp::conectar("eliezermolina.org")?.respuesta(
        "/api/point-pc/reportes",
        Some((w!("Content-Type: application/json\r\n"), datos)),
        1024,
        limite,
    )
}

pub fn descargar(
    url: &str,
    archivo: impl Write,
    limite: Instant,
    cancelar: &AtomicBool,
    avance: impl FnMut(u8),
) -> io::Result<()> {
    let (host, ruta) =
        origen(url).ok_or_else(|| io::Error::other("Origen de descarga no permitido."))?;
    let conexion = CatalogoHttp::conectar(host)?;
    let req = conexion.solicitar(ruta, None)?;
    leer(
        &req,
        archivo,
        2 * 1024 * 1024 * 1024,
        limite,
        cancelar,
        avance,
    )
}

fn origen(url: &str) -> Option<(&str, &str)> {
    let url = url.strip_prefix("https://")?;
    let inicio = url.find('/')?;
    let (host, ruta) = url.split_at(inicio);
    (matches!(
        host,
        "downloadmirror.intel.com"
            | "dlcdnets.asus.com"
            | "download.windowsupdate.com"
            | "catalog.s.download.windowsupdate.com"
    ) && ruta.is_ascii()
        && !ruta.bytes().any(|b| b.is_ascii_control() || b == b'\\'))
    .then_some((host, ruta))
}

fn leer(
    req: &Handle,
    mut cuerpo: impl Write,
    max: u64,
    limite: Instant,
    cancelar: &AtomicBool,
    mut avance: impl FnMut(u8),
) -> io::Result<()> {
    use windows_sys::Win32::Networking::WinHttp::WINHTTP_QUERY_CONTENT_LENGTH;
    let mut longitud = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    let _ = unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut longitud as *mut u32).cast(),
            &mut bytes,
            null_mut(),
        )
    };
    if u64::from(longitud) > max {
        return Err(io::Error::other("La descarga excede el tamaño previsto."));
    }
    let mut total = 0;
    let mut previo = 0;
    let mut buffer = [0u8; 65536];
    loop {
        if Instant::now() >= limite {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if cancelar.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut leidos = 0;
        comprobar(unsafe {
            WinHttpReadData(
                req.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut leidos,
            )
        })?;
        if leidos == 0 {
            break;
        }
        total += u64::from(leidos);
        if total > max {
            return Err(io::Error::other("La descarga excede el tamaño previsto."));
        }
        cuerpo.write_all(&buffer[..leidos as usize])?;
        if longitud != 0 {
            let actual = (total * 100 / u64::from(longitud)).min(100) as u8;
            if previo != actual {
                avance(actual);
                previo = actual;
            }
        }
    }
    if longitud != 0 && total != u64::from(longitud) {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "La descarga quedó incompleta.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::origen;

    #[test]
    fn restringe_los_hosts_de_descarga() {
        assert!(origen("https://downloadmirror.intel.com/a.zip").is_some());
        for url in [
            "http://downloadmirror.intel.com/a",
            "https://downloadmirror.intel.com.ejemplo.org/a",
            "https://downloadmirror.intel.com@ejemplo.org/a",
            "https://downloadmirror.intel.com/a\\b",
        ] {
            assert!(origen(url).is_none(), "{url}");
        }
    }
}

fn comprobar(respuesta: i32) -> io::Result<()> {
    if respuesta == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
