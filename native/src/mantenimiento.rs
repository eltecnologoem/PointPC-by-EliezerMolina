use crate::{
    inventario::{self, Dispositivo, Inventario},
    ofertas, paquetes,
    sistema::{self, Resultado},
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, c_void},
    fs,
    io::Write,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::{
    Win32::{
        Devices::DeviceAndDriverInstallation::{
            DiRollbackDriver, ROLLBACK_FLAG_NO_UI, SP_DEVINFO_DATA, SetupDiCreateDeviceInfoList,
            SetupDiDestroyDeviceInfoList, SetupDiOpenDeviceInfoW,
        },
        Foundation::SYSTEMTIME,
        NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2},
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::w,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Tipo {
    Dispositivo,
    Paquete,
    NombreDeRed,
    Protegido,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Residuo {
    pub tipo: Tipo,
    pub id: String,
    pub nombre: String,
    pub detalle: String,
    pub version: String,
    pub vinculos: Vec<String>,
    pub destino: String,
}

impl Residuo {
    pub fn automatico(&self) -> bool {
        match self.tipo {
            Tipo::Paquete => self.vinculos.is_empty(),
            Tipo::NombreDeRed => true,
            _ => false,
        }
    }
}

#[derive(Default, Serialize)]
pub struct Plan {
    pub elementos: Vec<Residuo>,
    pub avisos: Vec<String>,
    pub paquetes_revisados: usize,
}

struct Controlador {
    publicado: String,
    original: PathBuf,
    clase: String,
    proveedor: String,
    version: [u32; 4],
    critico: bool,
}

impl Controlador {
    fn version(&self) -> String {
        self.version
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(".")
    }

    fn nombre(&self) -> String {
        self.original
            .file_name()
            .unwrap_or(OsStr::new(&self.publicado))
            .to_string_lossy()
            .into_owned()
    }

    fn elegible(&self) -> bool {
        !self.critico
            && matches!(
                self.clase.to_ascii_lowercase().as_str(),
                "net"
                    | "bluetooth"
                    | "media"
                    | "display"
                    | "image"
                    | "camera"
                    | "printer"
                    | "system"
            )
    }
}

// DismApi.h usa empaquetado de un byte para el arreglo de DismGetDrivers.
#[repr(C, packed)]
struct PaqueteDism {
    publicado: *const u16,
    original: *const u16,
    inbox: i32,
    catalogo: *const u16,
    clase: *const u16,
    guid_clase: *const u16,
    descripcion: *const u16,
    critico: i32,
    firma: i32,
    proveedor: *const u16,
    fecha: SYSTEMTIME,
    version: [u32; 4],
}

const _: () = {
    assert!(std::mem::size_of::<PaqueteDism>() == 100);
    assert!(std::mem::offset_of!(PaqueteDism, proveedor) == 60);
    assert!(std::mem::offset_of!(PaqueteDism, version) == 84);
};

fn controlador_oem(nombre: &str) -> bool {
    nombre
        .to_ascii_lowercase()
        .strip_prefix("oem")
        .and_then(|s| s.strip_suffix(".inf"))
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

fn paquetes_oem() -> Resultado<Vec<Controlador>> {
    static DISM: Mutex<()> = Mutex::new(());
    let _guardia = DISM
        .lock()
        .map_err(|_| "El servicio de controladores quedó ocupado.")?;
    let modulo =
        unsafe { LoadLibraryExW(w!("DismApi.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if modulo.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    struct Modulo(windows_sys::Win32::Foundation::HMODULE);
    impl Drop for Modulo {
        fn drop(&mut self) {
            unsafe { windows_sys::Win32::Foundation::FreeLibrary(self.0) };
        }
    }
    let _modulo = Modulo(modulo);
    macro_rules! buscar {
        ($nombre:literal, $tipo:ty) => {{
            let funcion = unsafe { GetProcAddress(modulo, concat!($nombre, "\0").as_ptr()) }
                .ok_or(concat!("Falta la API ", $nombre, " de Windows."))?;
            unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $tipo>(funcion) }
        }};
    }
    type Cerrar = unsafe extern "system" fn(u32) -> i32;
    type Apagar = unsafe extern "system" fn() -> i32;
    type Borrar = unsafe extern "system" fn(*mut c_void) -> i32;
    let iniciar = buscar!(
        "DismInitialize",
        unsafe extern "system" fn(i32, *const u16, *const u16) -> i32
    );
    let abrir = buscar!(
        "DismOpenSession",
        unsafe extern "system" fn(*const u16, *const u16, *const u16, *mut u32) -> i32
    );
    let obtener = buscar!(
        "DismGetDrivers",
        unsafe extern "system" fn(u32, i32, *mut *mut PaqueteDism, *mut u32) -> i32
    );
    let cerrar = buscar!("DismCloseSession", Cerrar);
    let apagar = buscar!("DismShutdown", Apagar);
    let borrar = buscar!("DismDelete", Borrar);
    let comprobar = |codigo: i32| -> Resultado<()> {
        if codigo >= 0 {
            Ok(())
        } else {
            Err(format!("DISM devolvió 0x{:08X}.", codigo as u32).into())
        }
    };
    struct Sesion {
        id: Option<u32>,
        cerrar: Cerrar,
        apagar: Apagar,
    }
    impl Drop for Sesion {
        fn drop(&mut self) {
            unsafe {
                if let Some(id) = self.id {
                    (self.cerrar)(id);
                }
                (self.apagar)();
            }
        }
    }
    let trabajo = sistema::DirectorioSeguro::crear()?;
    let log = sistema::texto_w(trabajo.ruta().join("Dism.log"));
    comprobar(unsafe { iniciar(0, log.as_ptr(), null()) })?;
    let mut sesion = Sesion {
        id: None,
        cerrar,
        apagar,
    };
    let mut id = 0;
    comprobar(unsafe {
        abrir(
            w!("DISM_{53BFAE52-B167-4E2F-A258-0A37B57FF845}"),
            null(),
            null(),
            &mut id,
        )
    })?;
    sesion.id = Some(id);
    let mut filas = null_mut();
    let mut count = 0;
    comprobar(unsafe { obtener(id, 0, &mut filas, &mut count) })?;
    let mut resultado = Vec::new();
    if !filas.is_null() {
        if count <= 100_000 {
            for fila in unsafe { std::slice::from_raw_parts(filas, count as usize) } {
                let publicado = unsafe { sistema::desde_w(fila.publicado) };
                if fila.inbox == 0 && controlador_oem(&publicado) {
                    resultado.push(Controlador {
                        publicado,
                        original: PathBuf::from(unsafe { sistema::desde_w(fila.original) }),
                        clase: unsafe { sistema::desde_w(fila.clase) },
                        proveedor: unsafe { sistema::desde_w(fila.proveedor) },
                        version: fila.version,
                        critico: fila.critico != 0,
                    });
                }
            }
        }
        unsafe {
            borrar(filas.cast());
        }
    }
    drop(sesion);
    Ok(resultado)
}

fn referencias(inventario: &Inventario) -> HashMap<String, Vec<&Dispositivo>> {
    let mut mapa = HashMap::<String, Vec<_>>::new();
    for d in &inventario.dispositivos {
        if let Some(inf) = d.inf.as_deref().filter(|s| controlador_oem(s)) {
            mapa.entry(inf.to_ascii_lowercase()).or_default().push(d);
        }
    }
    mapa
}

fn ids_presentes(inventario: &Inventario) -> HashSet<String> {
    inventario
        .dispositivos
        .iter()
        .filter(|d| d.presente)
        .flat_map(|d| d.ids_hardware.iter().chain(&d.ids_compatibles))
        .map(|v| v.to_ascii_uppercase())
        .collect()
}

fn sin_coincidencias(ruta: &Path, presentes: &HashSet<String>) -> bool {
    if presentes.is_empty() {
        return false;
    }
    let Ok(texto) = paquetes::texto_inf(ruta) else {
        return false;
    };
    let texto = texto.to_ascii_uppercase();
    let tiene_modelos = texto.lines().any(|s| {
        let valor = s.split(';').next().unwrap_or("");
        valor.contains('=')
            && valor.split(',').skip(1).any(|token| {
                matches!(
                    token.trim().trim_matches('"').split_once('\\').map(|p| p.0),
                    Some("PCI" | "USB" | "HID" | "HDAUDIO" | "ACPI" | "BTHENUM")
                )
            })
    });
    tiene_modelos && !presentes.iter().any(|id| texto.contains(id))
}

fn nombre_base(nombre: &str) -> Option<&str> {
    let (base, numero) = nombre.rsplit_once(' ')?;
    if numero.is_empty() || numero.starts_with('0') || !numero.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    matches!(
        base.to_lowercase().as_str(),
        "wi-fi" | "wi‑fi" | "wifi" | "wi fi" | "ethernet" | "wlan" | "conexión de área local"
    )
    .then_some(base)
}

fn nombres_de_red() -> Resultado<Vec<Residuo>> {
    let mut tabla: *mut MIB_IF_TABLE2 = null_mut();
    let codigo = unsafe { GetIfTable2(&mut tabla) };
    if codigo != 0 || tabla.is_null() {
        return Err(format!("No se pudieron leer los adaptadores ({codigo}).").into());
    }
    struct Tabla(*mut MIB_IF_TABLE2);
    impl Drop for Tabla {
        fn drop(&mut self) {
            unsafe { FreeMibTable(self.0.cast()) }
        }
    }
    let _tabla = Tabla(tabla);
    let filas = unsafe {
        std::slice::from_raw_parts(
            (&raw const (*tabla).Table).cast::<_>(),
            (*tabla).NumEntries as usize,
        )
    };
    let nombres: Vec<_> = filas
        .iter()
        .map(
            |fila: &windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2| {
                let alias = String::from_utf16_lossy(&fila.Alias)
                    .trim_end_matches('\0')
                    .to_owned();
                (alias, fila)
            },
        )
        .collect();
    let mut ocupados: HashSet<_> = nombres
        .iter()
        .map(|(alias, _)| alias.to_lowercase())
        .collect();
    let mut salida = Vec::new();
    let mut orden: Vec<_> = nombres.iter().collect();
    orden.sort_by_key(|(alias, fila)| (fila.OperStatus != 1, alias));
    for (alias, fila) in orden {
        let Some(base) = nombre_base(alias) else {
            continue;
        };
        let hardware = fila.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
        if !hardware || !matches!(fila.Type, 6 | 71) || !ocupados.insert(base.to_lowercase()) {
            continue;
        }
        let g = fila.InterfaceGuid;
        salida.push(Residuo {
            tipo: Tipo::NombreDeRed,
            id: format!(
                "{:08x}-{:04x}-{:04x}-{:02x?}",
                g.data1, g.data2, g.data3, g.data4
            ),
            nombre: alias.clone(),
            detalle: format!("{alias} → {base}"),
            version: String::new(),
            vinculos: Vec::new(),
            destino: base.into(),
        });
    }
    Ok(salida)
}

pub fn revisar() -> Resultado<Plan> {
    let inventario = inventario::revisar(true)?;
    let referencias = referencias(&inventario);
    let presentes = ids_presentes(&inventario);
    let mut plan = Plan::default();
    let paquetes = match paquetes_oem() {
        Ok(lista) => lista,
        Err(e) => {
            plan.avisos
                .push(format!("Paquetes OEM pendientes de revisión. {e}"));
            Vec::new()
        }
    };
    plan.paquetes_revisados = paquetes.len();
    let mut removibles = HashSet::new();
    for d in inventario
        .dispositivos
        .iter()
        .filter(|d| ofertas::es_dispositivo_ausente(d))
    {
        let clase = d.clase.as_deref().unwrap_or("");
        let permitido = match clase {
            "Processor" => false,
            "System" => paquetes.iter().any(|p| {
                p.elegible()
                    && d.inf
                        .as_deref()
                        .is_some_and(|inf| inf.eq_ignore_ascii_case(&p.publicado))
            }),
            _ => true,
        };
        if permitido {
            removibles.insert(d.instancia.as_str());
        }
        plan.elementos.push(Residuo {
            tipo: if permitido {
                Tipo::Dispositivo
            } else {
                Tipo::Protegido
            },
            id: d.instancia.clone(),
            nombre: d.nombre.clone(),
            detalle: if permitido {
                "Dispositivo desconectado".into()
            } else {
                "Dispositivo protegido".into()
            },
            version: d.version_instalada.clone().unwrap_or_default(),
            vinculos: Vec::new(),
            destino: String::new(),
        });
    }
    for p in paquetes.iter().filter(|p| p.elegible()) {
        let refs = referencias
            .get(&p.publicado.to_ascii_lowercase())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if refs
            .iter()
            .any(|d| !removibles.contains(d.instancia.as_str()))
            || !sin_coincidencias(&p.original, &presentes)
        {
            continue;
        }
        let sucesor = paquetes
            .iter()
            .filter(|nuevo| {
                nuevo.version > p.version
                    && nuevo.nombre().eq_ignore_ascii_case(&p.nombre())
                    && nuevo.clase == p.clase
                    && nuevo.proveedor == p.proveedor
            })
            .max_by_key(|p| p.version);
        let detalle = if !refs.is_empty() {
            format!(
                "Selecciona también sus {} dispositivos desconectados",
                refs.len()
            )
        } else if let Some(nuevo) = sucesor {
            format!("Versión antigua {} → {}", p.version(), nuevo.version())
        } else {
            "Paquete sin referencias ni coincidencias actuales".into()
        };
        plan.elementos.push(Residuo {
            tipo: Tipo::Paquete,
            id: p.publicado.clone(),
            nombre: p.nombre(),
            detalle,
            version: p.version(),
            vinculos: refs.iter().map(|d| d.instancia.clone()).collect(),
            destino: format!("{}|{}", p.proveedor, p.clase),
        });
    }
    match nombres_de_red() {
        Ok(filas) => plan.elementos.extend(filas),
        Err(e) => plan.avisos.push(e.to_string()),
    }
    Ok(plan)
}

#[derive(Default)]
pub struct Limpieza {
    pub informe: PathBuf,
    pub aplicados: usize,
    pub omitidos: usize,
    pub reinicio: bool,
}

fn pnputil(argumentos: &[&OsStr], informe: &mut fs::File) -> Resultado<bool> {
    let salida = sistema::comando_sistema("pnputil.exe", argumentos)?;
    writeln!(informe, "{}", sistema::salida_comando(&salida))?;
    match salida.status.code() {
        Some(0) => Ok(false),
        Some(1641 | 3010) => Ok(true),
        codigo => Err(format!("Windows devolvió el código {}.", codigo.unwrap_or(-1)).into()),
    }
}

fn respaldar(origen: &Path, destino: &Path) -> Resultado<usize> {
    fs::create_dir(destino)?;
    let mut infs = 0;
    for item in fs::read_dir(origen)? {
        let item = item?;
        let tipo = item.file_type()?;
        let salida = destino.join(item.file_name());
        if tipo.is_dir() {
            infs += respaldar(&item.path(), &salida)?;
        } else if tipo.is_file() {
            std::io::copy(
                &mut fs::File::open(item.path())?,
                &mut fs::File::create_new(&salida)?,
            )?;
            if item
                .path()
                .extension()
                .and_then(OsStr::to_str)
                .is_some_and(|s| s.eq_ignore_ascii_case("inf"))
            {
                infs += 1;
            }
        } else {
            return Err("El respaldo contiene un enlace.".into());
        }
    }
    Ok(infs)
}

pub fn limpiar(
    elementos: &[Residuo],
    cancelar: &AtomicBool,
    mut avance: impl FnMut(u8, &str),
) -> Resultado<Limpieza> {
    let seguro = sistema::DirectorioSeguro::crear()?;
    let carpeta =
        sistema::descargas()?.join(format!("Mantenimiento-{}", &sistema::id_temporal()?[..12]));
    fs::create_dir(&carpeta)?;
    let informe = carpeta.join("Resultado.txt");
    let mut log = fs::File::create_new(&informe)?;
    let mut resultado = Limpieza {
        informe,
        ..Default::default()
    };
    let mut seleccion: Vec<_> = elementos
        .iter()
        .filter(|r| r.tipo != Tipo::Protegido)
        .collect();
    seleccion.sort_by_key(|r| match r.tipo {
        Tipo::Dispositivo => 0,
        Tipo::Paquete => 1,
        _ => 2,
    });
    for (i, elemento) in seleccion.iter().enumerate() {
        if cancelar.load(Ordering::Relaxed) || resultado.reinicio {
            break;
        }
        avance((100 * i / seleccion.len()) as u8, &elemento.nombre);
        let operacion = || -> Resultado<bool> {
            if elemento.tipo == Tipo::NombreDeRed {
                if !nombres_de_red()?.contains(elemento) {
                    return Err("El adaptador cambió o el nombre base ya está ocupado.".into());
                }
                let nombre = format!("name={}", elemento.nombre);
                let destino = format!("newname={}", elemento.destino);
                let args = ["interface", "set", "interface", &nombre, &destino].map(OsStr::new);
                let salida = sistema::comando_sistema("netsh.exe", &args)?;
                if !salida.status.success()
                    || !nombres_de_red()?.iter().all(|a| a.id != elemento.id)
                {
                    return Err("Windows conservó el nombre de red.".into());
                }
                return Ok(false);
            }
            let actual = revisar()?
                .elementos
                .into_iter()
                .find(|r| r.id == elemento.id && r.tipo == elemento.tipo)
                .ok_or("El elemento cambió o ahora está en uso.")?;
            if actual.nombre != elemento.nombre
                || actual.version != elemento.version
                || actual.destino != elemento.destino
            {
                return Err("El elemento cambió después de la revisión.".into());
            }
            if actual.tipo == Tipo::Dispositivo {
                return pnputil(
                    &[OsStr::new("/remove-device"), OsStr::new(&actual.id)],
                    &mut log,
                );
            }
            if !actual.vinculos.is_empty() {
                return Err("Todavía conserva dispositivos asociados.".into());
            }
            let respaldo = seguro.ruta().join(&actual.id);
            fs::create_dir(&respaldo)?;
            pnputil(
                &[
                    OsStr::new("/export-driver"),
                    OsStr::new(&actual.id),
                    respaldo.as_os_str(),
                ],
                &mut log,
            )?;
            if respaldar(&respaldo, &carpeta.join(format!("Respaldo-{}", actual.id)))? == 0 {
                return Err("Windows no pudo guardar un respaldo completo.".into());
            }
            pnputil(
                &[OsStr::new("/delete-driver"), OsStr::new(&actual.id)],
                &mut log,
            )
        };
        let mut operacion = operacion;
        let estado = match operacion() {
            Ok(reiniciar) => {
                resultado.aplicados += 1;
                resultado.reinicio |= reiniciar;
                if reiniciar {
                    "Reinicio pendiente".into()
                } else {
                    "Aplicado".into()
                }
            }
            Err(e) => {
                resultado.omitidos += 1;
                format!("Omitido · {e}")
            }
        };
        writeln!(log, "{} | {} | {estado}", elemento.nombre, elemento.id)?;
    }
    Ok(resultado)
}

pub fn recuperable(d: &Dispositivo) -> bool {
    d.presente
        && d.version_instalada.is_some()
        && d.inf.is_some()
        && !matches!(d.codigo_problema, Some(14 | 22 | 28 | 45) | None)
        && matches!(
            d.instancia.split_once('\\').map(|p| p.0),
            Some("PCI" | "USB" | "HID" | "HDAUDIO" | "ACPI" | "BTHENUM")
        )
        && matches!(
            d.clase.as_deref(),
            Some(
                "Net"
                    | "Bluetooth"
                    | "MEDIA"
                    | "Display"
                    | "HIDClass"
                    | "Mouse"
                    | "Keyboard"
                    | "Image"
                    | "Camera"
                    | "Printer"
                    | "System"
                    | "USB"
            )
        )
}

pub fn recuperar(d: &Dispositivo) -> Resultado<bool> {
    if !sistema::es_administrador() {
        return Err("Windows requiere permiso de administrador.".into());
    }
    let lista = inventario::revisar(false)?;
    let actual = lista
        .dispositivos
        .iter()
        .find(|a| {
            a.instancia == d.instancia
                && recuperable(a)
                && a.inf == d.inf
                && a.version_instalada == d.version_instalada
        })
        .ok_or("El controlador activo cambió. Vuelve a revisar.")?;
    if actual.clase.as_deref() == Some("System")
        && !paquetes_oem()?.iter().any(|p| {
            p.elegible()
                && actual
                    .inf
                    .as_deref()
                    .is_some_and(|inf| inf.eq_ignore_ascii_case(&p.publicado))
        })
    {
        return Err("Windows debe conservar este controlador del sistema.".into());
    }
    let set = unsafe { SetupDiCreateDeviceInfoList(null(), null_mut()) };
    if set == -1 {
        return Err(std::io::Error::last_os_error().into());
    }
    struct Set(isize);
    impl Drop for Set {
        fn drop(&mut self) {
            unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }
    let _set = Set(set);
    let id = sistema::texto_w(&actual.instancia);
    let mut datos = SP_DEVINFO_DATA {
        cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
        ..Default::default()
    };
    if unsafe { SetupDiOpenDeviceInfoW(set, id.as_ptr(), null_mut(), 0, &mut datos) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let mut reinicio = 0;
    if unsafe { DiRollbackDriver(set, &datos, null_mut(), ROLLBACK_FLAG_NO_UI, &mut reinicio) } == 0
    {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(259) {
            return Err("Windows no conserva una versión anterior para este dispositivo.".into());
        }
        return Err(error.into());
    }
    Ok(reinicio != 0)
}

pub fn reinstalar(
    seleccion: &[Dispositivo],
    cancelar: &AtomicBool,
    mut avance: impl FnMut(u8, &str),
) -> Resultado<(Vec<(String, String)>, bool)> {
    if !sistema::es_administrador() {
        return Err("Windows requiere permiso de administrador.".into());
    }
    let oem = paquetes_oem().unwrap_or_default();
    let mut estados = Vec::new();
    let mut reinicio = false;
    for (i, d) in seleccion.iter().enumerate() {
        if cancelar.load(Ordering::Relaxed) || reinicio {
            break;
        }
        avance((100 * i / seleccion.len()) as u8, &d.nombre);
        let estado = match reinstalar_uno(d, &oem) {
            Ok(v) => {
                reinicio |= v;
                if v {
                    "Reinicio pendiente".into()
                } else {
                    "Windows reinstaló el paquete".into()
                }
            }
            Err(e) => format!("Reinstalación pendiente · {e}"),
        };
        estados.push((d.instancia.clone(), estado));
    }
    Ok((estados, reinicio))
}

fn reinstalar_uno(d: &Dispositivo, oem: &[Controlador]) -> Resultado<bool> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        DI_ENUMSINGLEINF, DI_QUIETINSTALL, DIIDFLAG_NOFINISHINSTALLUI, DiInstallDevice,
        SP_DEVINSTALL_PARAMS_W, SP_DRVINFO_DATA_V2_W, SPDIT_COMPATDRIVER,
        SetupDiBuildDriverInfoList, SetupDiEnumDriverInfoW, SetupDiGetDeviceInstallParamsW,
        SetupDiSetDeviceInstallParamsW, SetupGetInfDriverStoreLocationW,
    };
    let actual = inventario::revisar(false)?
        .dispositivos
        .into_iter()
        .find(|a| {
            a.instancia == d.instancia
                && recuperable(a)
                && a.inf == d.inf
                && a.version_instalada == d.version_instalada
        })
        .ok_or("El controlador cambió después de la revisión.")?;
    let inf = actual
        .inf
        .as_deref()
        .ok_or("El dispositivo no tiene un INF activo.")?;
    if actual.clase.as_deref() == Some("System")
        && !oem
            .iter()
            .any(|p| p.elegible() && inf.eq_ignore_ascii_case(&p.publicado))
    {
        return Err("Windows debe conservar este controlador del sistema.".into());
    }
    if !inf.ends_with(".inf")
        || !inf
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err("Nombre INF inválido.".into());
    }
    let origen = sistema::texto_w(inf);
    let mut ruta = [0u16; 260];
    let ok = |valor: i32| -> Resultado<()> {
        if valor != 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error().into())
        }
    };
    ok(unsafe {
        SetupGetInfDriverStoreLocationW(
            origen.as_ptr(),
            null(),
            null(),
            ruta.as_mut_ptr(),
            ruta.len() as u32,
            null_mut(),
        )
    })?;
    let set = unsafe { SetupDiCreateDeviceInfoList(null(), null_mut()) };
    if set == -1 {
        return Err(std::io::Error::last_os_error().into());
    }
    struct Set(isize);
    impl Drop for Set {
        fn drop(&mut self) {
            unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }
    let _set = Set(set);
    let id = sistema::texto_w(&actual.instancia);
    let mut datos = SP_DEVINFO_DATA {
        cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
        ..Default::default()
    };
    ok(unsafe { SetupDiOpenDeviceInfoW(set, id.as_ptr(), null_mut(), 0, &mut datos) })?;
    let mut opciones = SP_DEVINSTALL_PARAMS_W {
        cbSize: std::mem::size_of::<SP_DEVINSTALL_PARAMS_W>() as u32,
        ..Default::default()
    };
    ok(unsafe { SetupDiGetDeviceInstallParamsW(set, &datos, &mut opciones) })?;
    opciones.Flags |= DI_ENUMSINGLEINF | DI_QUIETINSTALL;
    opciones.DriverPath = ruta;
    ok(unsafe { SetupDiSetDeviceInstallParamsW(set, &datos, &opciones) })?;
    ok(unsafe { SetupDiBuildDriverInfoList(set, &mut datos, SPDIT_COMPATDRIVER) })?;
    let mut controlador = SP_DRVINFO_DATA_V2_W {
        cbSize: std::mem::size_of::<SP_DRVINFO_DATA_V2_W>() as u32,
        ..Default::default()
    };
    ok(unsafe { SetupDiEnumDriverInfoW(set, &datos, SPDIT_COMPATDRIVER, 0, &mut controlador) })?;
    let mut reiniciar = 0;
    ok(unsafe {
        DiInstallDevice(
            null_mut(),
            set,
            &datos,
            &controlador,
            DIIDFLAG_NOFINISHINSTALLUI,
            &mut reiniciar,
        )
    })?;
    Ok(reiniciar != 0)
}

pub fn sugerencia(codigo: Option<u32>) -> Option<&'static str> {
    match codigo? {
        0 => None,
        10 | 31 => Some(
            "Busca un controlador compatible. Si empezó tras actualizar, recupera el anterior.",
        ),
        14 => Some("Reinicia el equipo y vuelve a revisar."),
        22 => Some("Si usas este dispositivo, actívalo en el Administrador de dispositivos."),
        28 => Some(
            "Busca el controlador. Si falta una coincidencia, consulta el soporte del fabricante con el ID.",
        ),
        32 => Some("Consulta al fabricante antes de cambiar los servicios del controlador."),
        43 => Some(
            "Si es externo, prueba otro puerto. Si empezó al actualizar, recupera el controlador anterior.",
        ),
        45 => {
            Some("Conecta el dispositivo si todavía lo usas. Si lo retiraste, revisa sus residuos.")
        }
        52 => Some("Usa un controlador oficial firmado y conserva la verificación de firmas."),
        _ => Some("Consulta el estado y los eventos en el Administrador de dispositivos."),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    #[test]
    fn detecta_alias_comunes_y_conserva_nombres_personalizados() {
        assert_eq!(nombre_base("Wi‑Fi 2"), Some("Wi‑Fi"));
        assert_eq!(nombre_base("Ethernet 3"), Some("Ethernet"));
        assert_eq!(nombre_base("Red de trabajo 2"), None);
        assert_eq!(nombre_base("Wi-Fi 02"), None);
    }

    #[test]
    fn exige_nombre_oem_publicado() {
        assert!(controlador_oem("OEM12.INF"));
        assert!(!controlador_oem("oem21/extra.inf"));
        assert!(!controlador_oem("oem.inf"));
    }
}
