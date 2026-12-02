#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actualizacion;
mod app;
mod catalogo;
mod historial;
mod http;
mod inventario;
mod mantenimiento;
mod ofertas;
mod paquetes;
mod recuperacion;
mod reportes;
mod sistema;
mod windows_update;

use app::InicioApp;
use sistema::Resultado;
use std::{ffi::OsStr, fs::File, io, path::Path, process::ExitCode, sync::atomic::AtomicBool};

const TITULO: &str = "PointPC by EliezerMolina";
const SUBTITULO: &str = "Encuentra e instala los controladores que le faltan a tu PC";

fn revisar_en_linea(
    inventario: &inventario::Inventario,
    en_linea: bool,
    cancelar: &AtomicBool,
) -> ofertas::Resultado {
    let mut wu = windows_update::buscar_cancelable(en_linea, cancelar);
    if en_linea && wu.is_err() && !cancelar.load(std::sync::atomic::Ordering::Relaxed) {
        wu = windows_update::buscar_cancelable(false, cancelar).map(|mut datos| {
            datos.aviso = Some("Windows Update en línea no respondió. Se consultó su caché y las fuentes oficiales.".into());
            datos
        });
    }
    ofertas::revisar(
        inventario,
        wu,
        en_linea && !cancelar.load(std::sync::atomic::Ordering::Relaxed),
    )
}

fn ejecutar() -> Resultado<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => {
            if !sistema::es_administrador() && sistema::elevar().is_ok() {
                return Ok(());
            }
            app::abrir(InicioApp::Normal, false)
        }
        [a] if a == "--elevado" || a == "--solo-revision" => {
            app::abrir(InicioApp::Normal, a == "--solo-revision")
        }
        [a, archivo] if a == "--prueba-ventana" => app::abrir(
            InicioApp::Captura {
                archivo: Path::new(archivo).to_owned(),
                revisar: false,
                historial: None,
            },
            true,
        ),
        [a, archivo] if a == "--prueba-diagnostico" => app::abrir(
            InicioApp::Captura {
                archivo: Path::new(archivo).to_owned(),
                revisar: true,
                historial: None,
            },
            true,
        ),
        [a, archivo, historial] if a == "--prueba-diagnostico" => app::abrir(
            InicioApp::Captura {
                archivo: Path::new(archivo).to_owned(),
                revisar: true,
                historial: Some(Path::new(historial).to_owned()),
            },
            true,
        ),
        [a, archivo] if a == "--vista-previa" => {
            app::abrir(InicioApp::Optimizar(Path::new(archivo).to_owned()), false)
        }
        [a, id] if a == "--vista-recuperacion" => app::abrir(
            InicioApp::Recuperacion {
                instancia: id
                    .to_str()
                    .ok_or("Identificador de Windows inválido.")?
                    .to_owned(),
                captura: None,
            },
            true,
        ),
        [a, archivo, id] if a == "--prueba-vista-recuperacion" => app::abrir(
            InicioApp::Recuperacion {
                instancia: id
                    .to_str()
                    .ok_or("Identificador de Windows inválido.")?
                    .to_owned(),
                captura: Some(Path::new(archivo).to_owned()),
            },
            true,
        ),
        [a, archivo] if a == "--prueba-inventario" => {
            let inventario = inventario::revisar(false)?;
            serde_json::to_writer_pretty(File::create_new(archivo)?, &inventario)?;
            Ok(())
        }
        [a, archivo, modo] if a == "--prueba-plan" => {
            let inventario = inventario::revisar(false)?;
            let ofertas = revisar_en_linea(
                &inventario,
                modo != OsStr::new("sin-conexion"),
                &AtomicBool::new(false),
            );
            let mantenimiento = mantenimiento::revisar()?;
            serde_json::to_writer_pretty(
                File::create_new(archivo)?,
                &(inventario, ofertas, mantenimiento),
            )?;
            Ok(())
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Opción desconocida. Abre PointPC con doble clic.",
        )
        .into()),
    }
}

fn main() -> ExitCode {
    unsafe {
        use windows_sys::Win32::System::LibraryLoader::{
            LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
        };
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
    let resultado = std::panic::catch_unwind(ejecutar).unwrap_or_else(|info| {
        let mensaje = info
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| info.downcast_ref::<&str>().copied())
            .unwrap_or("Fallo inesperado");
        Err(format!("PointPC se interrumpió. {mensaje}").into())
    });
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if std::env::args_os()
                .nth(1)
                .is_none_or(|a| a == "--elevado" || a == "--solo-revision")
            {
                reportes::guardar_fallo_de_inicio(e.as_ref());
                sistema::mostrar_error(&e.to_string());
            } else {
                eprintln!("PointPC: {e}");
            }
            ExitCode::FAILURE
        }
    }
}
