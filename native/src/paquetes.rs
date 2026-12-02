use crate::{
    historial::{self, Intento},
    http::{self, CatalogoHttp},
    inventario,
    ofertas::{self, Propuesta},
    sistema::{self, DirectorioSeguro, Resultado},
    windows_update,
};
use regex::Regex;
use sha2::{Digest, Sha256, Sha512};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const INTEL_GFX: &str = "gfx_win_101.7092.exe";
const ASUS: &str = "asus-z690-d4-chipset-101377";
const WIFI: &str = "intel-wifi-2480";
const GFX: &str = "intel-graficos-7092";
const ASUS_SHA256: &str = "01fea73b076ac14a794e00d02f2b435f3f9ec4a8abd5849ff9dd8da8ea08cd69";

#[derive(Clone)]
pub struct Paquete {
    pub objetivos: Vec<Propuesta>,
}

impl Paquete {
    pub fn clave(&self) -> &str {
        &self.objetivos[0].oferta.clave
    }
    pub fn titulo(&self) -> &str {
        &self.objetivos[0].oferta.titulo
    }
}

pub fn agrupar(propuestas: impl IntoIterator<Item = Propuesta>) -> Vec<Paquete> {
    let mut mapa = BTreeMap::<String, Vec<Propuesta>>::new();
    for p in propuestas {
        mapa.entry(p.oferta.clave.clone()).or_default().push(p);
    }
    let mut lista: Vec<_> = mapa
        .into_values()
        .map(|objetivos| Paquete { objetivos })
        .collect();
    lista.sort_by_key(|p| match p.clave() {
        ASUS => 0,
        GFX => 2,
        _ => 1,
    });
    lista
}

#[derive(Clone)]
pub struct Preparado {
    pub paquete: Paquete,
    pub carpeta: PathBuf,
    _ubicacion: Arc<DirectorioSeguro>,
    archivos: Vec<(PathBuf, String)>,
    instalables: Vec<PathBuf>,
}

#[derive(Default)]
pub struct Instalacion {
    pub reinicio: bool,
    pub dispositivos: Vec<Intento>,
    pub aviso: Option<String>,
}

impl Instalacion {
    pub fn guardar_historial(&mut self, ruta: Option<&Path>) {
        if self.dispositivos.is_empty() {
            return;
        }
        let guardado = ruta
            .ok_or_else(|| "La carpeta del historial no está disponible".into())
            .and_then(|ruta| historial::guardar(ruta, &self.dispositivos));
        if let Err(e) = guardado {
            let aviso = self.aviso.get_or_insert_with(String::new);
            aviso.push_str(&format!(" No se guardó el historial. {e}"));
        }
    }
}

pub fn sha256(ruta: &Path) -> Resultado<String> {
    huella::<Sha256>(ruta)
}

fn huella<D: Digest>(ruta: &Path) -> Resultado<String> {
    let mut archivo = File::open(ruta)?;
    let mut hash = D::new();
    let mut bloque = [0; 65536];
    loop {
        let cantidad = archivo.read(&mut bloque)?;
        if cantidad == 0 {
            break;
        }
        hash.update(&bloque[..cantidad]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn catalogo_url(id: &str) -> Resultado<String> {
    if !windows_update::guid_valido(id) {
        return Err("Identidad del Catálogo inválida.".into());
    }
    let datos = format!(r#"[{{"size":0,"languages":"","uidInfo":"{id}","updateID":"{id}"}}]"#);
    let mut formulario = "updateIDs=".to_owned();
    for b in datos.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' {
            formulario.push(char::from(b));
        } else {
            formulario.push_str(&format!("%{b:02X}"));
        }
    }
    let texto = CatalogoHttp::abrir()?.texto(
        "/DownloadDialog.aspx",
        Some(formulario.as_bytes()),
        Instant::now() + Duration::from_secs(30),
    )?;
    url_cab(&texto)
}

fn url_cab(texto: &str) -> Resultado<String> {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r#"https?://(download\.windowsupdate\.com|catalog\.s\.download\.windowsupdate\.com)/[a-zA-Z0-9_./%-]+\.cab\b"#,
    ).unwrap()
    });
    let urls: BTreeSet<_> = URL
        .find_iter(texto)
        .filter(|m| texto[m.end()..].starts_with(['\'', '"']))
        .map(|m| m.as_str().replacen("http://", "https://", 1))
        .collect();
    if urls.len() != 1 {
        return Err("El Catálogo no devolvió un CAB oficial inequívoco.".into());
    }
    Ok(urls.into_iter().next().unwrap())
}

fn extraer_cab(cab: &Path, salida: &Path) -> Resultado<()> {
    fs::create_dir(salida)?;
    let salida_cmd = sistema::comando_sistema(
        "expand.exe",
        &[OsStr::new("-F:*"), cab.as_os_str(), salida.as_os_str()],
    )?;
    if !salida_cmd.status.success() {
        return Err("Windows no pudo extraer el controlador CAB.".into());
    }
    Ok(())
}

fn ruta_zip_valida(ruta: &Path) -> bool {
    ruta.components().all(|c| match c {
        Component::Normal(nombre) => nombre.to_str().is_some_and(|nombre| {
            !nombre.contains([':', '\\'])
                && !nombre.ends_with([' ', '.'])
                && !nombre.chars().any(char::is_control)
        }),
        _ => false,
    })
}

fn extraer_zip(archivo: &Path, destino: &Path, asus: bool) -> Resultado<()> {
    let mut zip = zip::ZipArchive::new(File::open(archivo)?)?;
    let mut extraidos = 0;
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entrada = zip.by_index(i)?;
        let ruta = entrada
            .enclosed_name()
            .filter(|p| ruta_zip_valida(p))
            .ok_or("El ZIP contiene una ruta inválida.")?;
        if entrada.is_dir() {
            continue;
        }
        if !entrada.is_file() {
            return Err("El ZIP contiene elementos no admitidos.".into());
        }
        let ruta = if asus {
            let Some(nombre) = ruta.file_name() else {
                continue;
            };
            if ruta.parent() != Some(Path::new("DriverFiles"))
                || !matches!(
                    nombre.to_str(),
                    Some("AlderLakePCH-SSystem.inf" | "AlderLakePCH-S.cat")
                )
            {
                continue;
            }
            destino.join(nombre)
        } else {
            destino.join(ruta)
        };
        total = total
            .checked_add(entrada.size())
            .ok_or("Tamaño de ZIP inválido.")?;
        if total > 1024 * 1024 * 1024 {
            return Err("El contenido del ZIP supera el límite previsto.".into());
        }
        fs::create_dir_all(ruta.parent().ok_or("Ruta inválida.")?)?;
        let esperado = entrada.size();
        if io::copy(
            &mut entrada.by_ref().take(esperado + 1),
            &mut File::create_new(ruta)?,
        )? != esperado
        {
            return Err("El contenido del ZIP quedó incompleto.".into());
        }
        extraidos += 1;
    }
    if asus && extraidos != 2 {
        return Err("El ZIP no contiene los dos archivos del chipset comprobado.".into());
    }
    Ok(())
}

fn extensiones(ruta: &Path, extension: &str) -> bool {
    ruta.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|s| s.eq_ignore_ascii_case(extension))
}

fn recorrer(
    base: &Path,
    actual: &Path,
    salida: &mut Vec<PathBuf>,
    profundidad: u8,
) -> Resultado<()> {
    if profundidad > 20 || salida.len() >= 20_000 {
        return Err("El paquete excede el número de archivos previsto.".into());
    }
    for entrada in fs::read_dir(actual)? {
        let entrada = entrada?;
        let tipo = entrada.file_type()?;
        if tipo.is_dir() {
            recorrer(base, &entrada.path(), salida, profundidad + 1)?;
        } else if tipo.is_file() {
            salida.push(entrada.path().strip_prefix(base)?.to_owned());
        } else {
            return Err("El paquete contiene un enlace no permitido.".into());
        }
    }
    Ok(())
}

pub fn texto_inf(ruta: &Path) -> Resultado<String> {
    let mut bytes = Vec::new();
    File::open(ruta)?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("Archivo INF demasiado grande.".into());
    }
    if let Some(datos) = bytes.strip_prefix(&[255, 254]) {
        let palabras: Vec<_> = datos
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        Ok(String::from_utf16(&palabras)?)
    } else {
        Ok(String::from_utf8_lossy(&bytes)
            .trim_start_matches('\u{feff}')
            .to_owned())
    }
}

fn verificar_inf(path: &Path, ids: &HashSet<String>) -> Resultado<bool> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SP_INF_SIGNER_INFO_V2_W, SetupVerifyInfFileW,
    };
    let texto = texto_inf(path)?;
    if !inf_admitido(&texto, ids) {
        return Ok(false);
    }
    let nombre = sistema::texto_w(path);
    let mut firmante = SP_INF_SIGNER_INFO_V2_W {
        cbSize: std::mem::size_of::<SP_INF_SIGNER_INFO_V2_W>() as u32,
        ..Default::default()
    };
    Ok(unsafe { SetupVerifyInfFileW(nombre.as_ptr(), std::ptr::null_mut(), &mut firmante) } != 0)
}

fn inf_admitido(texto: &str, ids: &HashSet<String>) -> bool {
    let mut seccion = "";
    let mut modelos = false;
    for linea in texto.lines() {
        let valor = linea.split(';').next().unwrap_or("").trim();
        if let Some(nombre) = valor.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            seccion = nombre;
        } else if let Some((clave, entrada)) = valor.split_once('=') {
            if seccion.eq_ignore_ascii_case("Version")
                && clave.trim().eq_ignore_ascii_case("Class")
                && ofertas::contenido_critico(entrada.trim_matches([' ', '"']), "")
            {
                return false;
            }
            if seccion.to_ascii_lowercase().contains(".ntamd64")
                && entrada
                    .split(',')
                    .skip(1)
                    .any(|id| ids.contains(&id.trim_matches([' ', '\t', '"']).to_ascii_uppercase()))
            {
                modelos = true;
            }
        }
    }
    modelos
}

pub fn preparar(
    paquete: Paquete,
    aceptar: bool,
    cancelar: &AtomicBool,
    mut avance: impl FnMut(u8, &str),
) -> Resultado<Preparado> {
    let lugar = Arc::new(DirectorioSeguro::crear()?);
    let base = lugar.ruta();
    let clave = paquete.clave();
    let oferta = &paquete.objetivos[0].oferta;
    let mut origen = oferta.ficha.clone();
    let mut huella_publicada = None;
    avance(0, "Descargando");
    if clave.starts_with("wu-") {
        windows_update::descargar(oferta, base, aceptar, cancelar, |p| {
            avance(p - p / 10, "Descargando")
        })?;
        let mut archivos = Vec::new();
        recorrer(base, base, &mut archivos, 0)?;
        for (i, cab) in archivos
            .iter()
            .filter(|p| extensiones(p, "cab"))
            .enumerate()
        {
            extraer_cab(&base.join(cab), &base.join(format!("extraido-{i}")))?;
        }
    } else if let Some(id) = clave.strip_prefix("catalog-") {
        origen = catalogo_url(id)?;
        let cab = base.join("controlador-microsoft.cab");
        http::descargar(
            &origen,
            File::create_new(&cab)?,
            Instant::now() + Duration::from_secs(900),
            cancelar,
            |p| avance(p - p / 10, "Descargando"),
        )?;
        extraer_cab(&cab, &base.join("controlador"))?;
    } else {
        let (host, ruta, nombre, esperado) = match clave {
            ASUS => (
                "dlcdnets.asus.com",
                "/pub/ASUS/mb/03CHIPSET/",
                "DRV_Chipset_Intel_ARL_TP_W11_64_V101203148688_20260209R.zip",
                ASUS_SHA256,
            ),
            WIFI => (
                "downloadmirror.intel.com",
                "/930341/",
                "WiFi-24.80.0-Driver64-Win10-Win11.zip",
                "f21b10f08bfd29b6c89784b1648eda9486c41b0bc29f6c8ffd9a80f37605654d06fed15aa86d362286ce85b6bf36aae9f74eddeb9984a98aa7504f8eba8525e6",
            ),
            GFX => (
                "downloadmirror.intel.com",
                "/929468/",
                INTEL_GFX,
                "35a863fc2ace37e267a1602eb992e54f909dbce6122b7224ad500301bbdb2389c38741800ffc4e389d91e1444bc96c2e26ee4283c97c4a7c7060064724385b9d",
            ),
            _ => return Err("Fuente de controladores desconocida.".into()),
        };
        origen = format!("https://{host}{ruta}{nombre}");
        let archivo = base.join(nombre);
        http::descargar(
            &origen,
            File::create_new(&archivo)?,
            Instant::now() + Duration::from_secs(900),
            cancelar,
            |p| avance(p - p / 10, "Descargando"),
        )?;
        let actual = if clave == ASUS {
            sha256(&archivo)?
        } else {
            huella::<Sha512>(&archivo)?
        };
        if actual != esperado {
            return Err("La huella difiere de la publicada por el fabricante.".into());
        }
        huella_publicada = Some(esperado);
        if clave != GFX {
            extraer_zip(&archivo, &base.join("controlador"), clave == ASUS)?;
        }
    }
    if cancelar.load(Ordering::Relaxed) {
        return Err("Descarga cancelada.".into());
    }
    avance(92, "Comprobando firma y contenido");
    let mut contenido = Vec::new();
    recorrer(base, base, &mut contenido, 0)?;
    let instalables = if clave == GFX {
        if sistema::firma(&base.join(INTEL_GFX))? != "Intel Corporation" {
            return Err("El instalador de gráficos no lleva la firma esperada de Intel.".into());
        }
        vec![PathBuf::from(INTEL_GFX)]
    } else {
        let ids = paquete
            .objetivos
            .iter()
            .flat_map(|p| &p.oferta.ids)
            .map(|s| s.to_ascii_uppercase())
            .collect();
        let mut lista = Vec::new();
        for ruta in contenido.iter().filter(|p| extensiones(p, "inf")) {
            if verificar_inf(&base.join(ruta), &ids)? {
                lista.push(ruta.clone());
            }
        }
        if lista.is_empty() {
            return Err("No se encontró un INF firmado que confirme el ID seleccionado.".into());
        }
        lista
    };
    let carpeta = sistema::descargas()?.join(format!("{clave}-{}", &sistema::id_temporal()?[..12]));
    avance(97, "Guardando archivos y huellas");
    fs::create_dir(&carpeta)?;
    let mut archivos = Vec::new();
    let mut hashes = File::create_new(carpeta.join("SHA256.txt"))?;
    for ruta in contenido {
        let hash = sha256(&base.join(&ruta))?;
        let copia = carpeta.join(&ruta);
        fs::create_dir_all(copia.parent().ok_or("Ruta de descarga inválida.")?)?;
        io::copy(
            &mut File::open(base.join(&ruta))?,
            &mut File::create_new(&copia)?,
        )?;
        writeln!(hashes, "{hash}  {}", ruta.display())?;
        archivos.push((ruta, hash));
    }
    writeln!(
        File::create_new(carpeta.join("Origen.txt"))?,
        "{}\nFicha: {}\nDescarga: {origen}\nVersión: {}\n{}",
        oferta.fuente,
        oferta.ficha,
        oferta.version.as_deref().unwrap_or("por detectar"),
        huella_publicada
            .map(|h| format!("Huella publicada: {h}"))
            .unwrap_or_default()
    )?;
    avance(100, "Listo para instalar");
    Ok(Preparado {
        paquete,
        carpeta,
        _ubicacion: lugar,
        archivos,
        instalables,
    })
}

pub fn instalar(
    preparado: &Preparado,
    ruta_historial: Option<&Path>,
    mut avance: impl FnMut(u8, &str),
) -> Resultado<Instalacion> {
    let base = preparado._ubicacion.ruta();
    let antes = inventario::revisar(false)?;
    let objetivos: Vec<_> = preparado
        .paquete
        .objetivos
        .iter()
        .filter_map(|p| {
            let d = antes
                .dispositivos
                .iter()
                .find(|d| d.instancia == p.instancia)?;
            (!ofertas::contenido_critico(d.clase.as_deref().unwrap_or(""), "")
                && !ofertas::reintento_codigo_diez(d, p.oferta.version.as_deref()))
            .then_some((p, d))
        })
        .collect();
    if objetivos.is_empty() {
        return Err("Vuelve a revisar el equipo. PointPC excluye la versión activa cuando persiste el código 10.".into());
    }
    for (i, (path, hash)) in preparado.archivos.iter().enumerate() {
        if sha256(&base.join(path))? != *hash {
            return Err(format!("Cambió el archivo {}.", path.display()).into());
        }
        avance(
            (20 * (i + 1) / preparado.archivos.len()) as u8,
            "Comprobando huellas",
        );
    }
    let mut resultado = Instalacion::default();
    let mut log = File::create_new(
        preparado
            .carpeta
            .join(format!("Instalacion-{}.txt", &sistema::id_temporal()?[..8])),
    )?;
    let mut aplicar = || -> Resultado<()> {
        for (i, ruta) in preparado.instalables.iter().enumerate() {
            let pct = (20 + 79 * i / preparado.instalables.len()) as u8;
            let ruta = base.join(ruta);
            let codigo = if extensiones(&ruta, "exe") {
                if sistema::firma(&ruta)? != "Intel Corporation" {
                    return Err("Firma Intel inválida.".into());
                }
                avance(pct, "Esperando al instalador de Intel");
                sistema::ejecutar_instalador(&ruta)?
            } else {
                avance(pct, "Instalando con Windows");
                let salida = sistema::comando_sistema(
                    "pnputil.exe",
                    &[
                        OsStr::new("/add-driver"),
                        ruta.as_os_str(),
                        OsStr::new("/install"),
                    ],
                )?;
                let _ = writeln!(log, "{}", sistema::salida_comando(&salida));
                salida.status.code().unwrap_or(-1)
            };
            let _ = writeln!(log, "Resultado: {codigo}");
            if !matches!(codigo, 0 | 1641 | 3010) {
                return Err(format!(
                    "Windows devolvió el código {codigo}. Consulta el informe de instalación."
                )
                .into());
            }
            resultado.reinicio |= codigo != 0;
        }
        Ok(())
    };
    let error = aplicar().err().map(|e| e.to_string());
    let despues = inventario::revisar(false);
    let error = error.or_else(|| {
        despues
            .as_ref()
            .err()
            .map(|e| format!("No se pudo comprobar el dispositivo. {e}"))
    });
    for (p, d) in objetivos {
        let actual = despues
            .as_ref()
            .ok()
            .and_then(|inv| inv.dispositivos.iter().find(|d| d.instancia == p.instancia));
        let intento = Intento::observar(
            d,
            actual,
            p.oferta.version.as_deref(),
            resultado.reinicio,
            error.as_deref(),
        );
        resultado.reinicio |= intento.reinicio;
        let _ = writeln!(log, "{} · {}", p.dispositivo, intento.estado());
        resultado.dispositivos.push(intento);
    }
    if let Some(error) = &error {
        let _ = writeln!(log, "{error}");
    }
    resultado.aviso = error;
    resultado.guardar_historial(ruta_historial);
    avance(100, "Comprobación completada");
    Ok(resultado)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    #[test]
    fn url_cab_rechaza_host_impostor_y_resultados_multiples() {
        assert!(url_cab("'http://download.windowsupdate.com/a.cab'").is_ok());
        assert!(url_cab("'https://download.windowsupdate.com.ejemplo.org/a.cab'").is_err());
        assert!(url_cab("'https://download.windowsupdate.com/a.cab' 'https://download.windowsupdate.com/b.cab'").is_err());
    }
    #[test]
    fn exige_id_en_modelo_amd64_y_excluye_firmware() {
        let ids = HashSet::from([r"PCI\VEN_1234&DEV_ABCD".to_owned()]);
        let modelo = "[Intel.NTamd64.10.0]\n%Desc%=Inst,PCI\\VEN_1234&DEV_ABCD";
        assert!(inf_admitido(modelo, &ids));
        assert!(!inf_admitido(&modelo.replace("amd64", "arm64"), &ids));
        assert!(!inf_admitido(
            &format!("[Version]\nClass=Firmware\n{modelo}"),
            &ids
        ));
    }

    #[test]
    #[ignore = "requiere el ZIP oficial de ASUS en POINTPC_PRUEBA_ASUS_ZIP"]
    fn verifica_chipset_asus_real() -> Resultado<()> {
        let archivo = PathBuf::from(
            std::env::var_os("POINTPC_PRUEBA_ASUS_ZIP").ok_or("Falta el ZIP oficial de ASUS.")?,
        );
        assert_eq!(sha256(&archivo)?, ASUS_SHA256);
        let temporal = std::env::temp_dir().join(format!("PointPC-QA-{}", sistema::id_temporal()?));
        fs::create_dir(&temporal)?;
        let result = (|| -> Resultado<()> {
            extraer_zip(&archivo, &temporal, true)?;
            let inf = temporal.join("AlderLakePCH-SSystem.inf");
            let ids = HashSet::from([
                r"PCI\VEN_8086&DEV_7AA3".to_owned(),
                r"PCI\VEN_8086&DEV_7AA4".to_owned(),
            ]);
            assert!(verificar_inf(&inf, &ids)?);
            assert!(!verificar_inf(
                &inf,
                &HashSet::from([r"PCI\VEN_F00D&DEV_BEEF".to_owned()])
            )?);
            let mut archivo = fs::OpenOptions::new().append(true).open(&inf)?;
            archivo.write_all(b"\r\n; PointPC QA: contenido alterado\r\n")?;
            drop(archivo);
            assert!(!verificar_inf(&inf, &ids)?);
            Ok(())
        })();
        fs::remove_dir_all(&temporal)?;
        result
    }

    #[test]
    #[ignore = "consulta los servidores reales del Catálogo de Microsoft"]
    fn consulta_dialogo_real_del_catalogo() -> Resultado<()> {
        let url = catalogo_url("1f93f761-4751-4c6d-b49b-4ff622ea462e")?;
        let mut cab = Vec::new();
        http::descargar(
            &url,
            &mut cab,
            Instant::now() + Duration::from_secs(30),
            &AtomicBool::new(false),
            |_| {},
        )?;
        assert!(cab.starts_with(b"MSCF"));
        assert_eq!(cab.len(), 5_023_281);
        Ok(())
    }
}
