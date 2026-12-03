use crate::{
    SUBTITULO, TITULO,
    actualizacion::{self, Estado as EstadoActualizacion},
    historial::{self, Historial, Intento},
    inventario::{self, Dispositivo, Inventario},
    mantenimiento::{self, Limpieza, Plan, Tipo},
    ofertas::{self, Propuesta},
    paquetes::{self, Instalacion, Paquete, Preparado},
    recuperacion::{self, Respaldo},
    reportes::{Fase, Motivo, Registro, Reporte},
    sistema::{self, Resultado},
};
use eframe::egui::{self, Button, Color32, Frame, RichText, Ui, Vec2};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

const FONDO: Color32 = Color32::from_rgb(18, 18, 21);
const TARJETA: Color32 = Color32::from_rgb(29, 29, 34);
const ROJO: Color32 = Color32::from_rgb(194, 19, 54);
const ACENTO: Color32 = Color32::from_rgb(255, 104, 125);
const TENUE: Color32 = Color32::from_rgb(183, 180, 192);
const TEXTO: Color32 = Color32::from_rgb(248, 245, 247);
const ICONOS: &str = include_str!("../../src/assets/Iconos.svg");
const LOGO: &[u8] = include_bytes!("../../src/assets/Logo-Eliezer-Molina.png");
const GUIA: &str = include_str!("../../src/assets/guia-pointpc.json");

pub enum InicioApp {
    Normal,
    Captura {
        archivo: PathBuf,
        revisar: bool,
        historial: Option<PathBuf>,
    },
    Optimizar(PathBuf),
    Recuperacion {
        instancia: String,
        captura: Option<PathBuf>,
    },
}

pub fn abrir(inicio: InicioApp, solo_revision: bool) -> Resultado<()> {
    let mut opciones = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 720.0])
            .with_min_inner_size([785.0, 580.0])
            .with_title(TITULO),
        ..Default::default()
    };
    opciones.wgpu_options.wgpu_setup =
        eframe::egui_wgpu::WgpuSetup::CreateNew(eframe::egui_wgpu::WgpuSetupCreateNew {
            instance_descriptor: eframe::wgpu::InstanceDescriptor {
                backends: eframe::wgpu::Backends::DX12,
                ..Default::default()
            },
            ..Default::default()
        });
    eframe::run_native(
        TITULO,
        opciones,
        Box::new(move |cc| {
            estilo(&cc.egui_ctx);
            let mut app = PointPc::nuevo(solo_revision);
            match inicio {
                InicioApp::Normal => {
                    app.reportes = Registro::abrir(sistema::ruta_reportes().ok());
                    app.comprobar_equipo(&cc.egui_ctx);
                    app.actualizacion.consultar(&cc.egui_ctx);
                }
                InicioApp::Captura {
                    archivo,
                    revisar,
                    historial,
                } => {
                    if let Some(ruta) = historial {
                        app.historial = Historial::cargar(&ruta)?;
                    }
                    app.prueba = Some(PruebaVentana {
                        archivo,
                        inicio: Instant::now(),
                        captura_pedida: false,
                    });
                    if revisar {
                        app.comprobar_equipo(&cc.egui_ctx);
                    }
                }
                InicioApp::Optimizar(archivo) => {
                    app.revisar(&cc.egui_ctx, true);
                    app.informe_vista_previa = Some(archivo);
                }
                InicioApp::Recuperacion { instancia, captura } => {
                    let inv = inventario::revisar(false)?;
                    let d = inv
                        .dispositivos
                        .iter()
                        .find(|d| d.instancia.eq_ignore_ascii_case(&instancia))
                        .cloned()
                        .ok_or_else(|| {
                            std::io::Error::other("El dispositivo ya no aparece en Windows.")
                        })?;
                    app.inventario = Some(inv);
                    app.mostrar_diagnostico(d.instancia.clone());
                    app.preparar_recuperacion(d, &cc.egui_ctx);
                    app.prueba = captura.map(|archivo| PruebaVentana {
                        archivo,
                        inicio: Instant::now(),
                        captura_pedida: false,
                    });
                }
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| format!("PointPC no pudo abrir la ventana. {e}").into())
}

fn estilo(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut visuales = egui::Visuals::dark();
    visuales.panel_fill = FONDO;
    visuales.window_fill = TARJETA;
    visuales.extreme_bg_color = FONDO;
    visuales.faint_bg_color = TARJETA;
    visuales.selection.bg_fill = ROJO;
    visuales.selection.stroke.color = TEXTO;
    visuales.override_text_color = Some(TEXTO);
    visuales.hyperlink_color = ACENTO;
    visuales.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(62, 59, 66);
    visuales.widgets.inactive.bg_fill = TARJETA;
    visuales.widgets.inactive.weak_bg_fill = TARJETA;
    visuales.widgets.inactive.bg_stroke.color = Color32::from_rgb(66, 62, 70);
    visuales.widgets.hovered.weak_bg_fill = Color32::from_rgb(63, 31, 41);
    visuales.widgets.active.weak_bg_fill = ROJO;
    ctx.set_visuals(visuales);
    ctx.style_mut(|estilo| {
        estilo.spacing.item_spacing = Vec2::new(10.0, 8.0);
        estilo.spacing.button_padding = Vec2::new(14.0, 8.0);
        estilo.spacing.interact_size.y = 32.0;
        estilo.animation_time = 0.16;
    });
}

fn icono(nombre: &str, tamano: f32) -> egui::Image<'static> {
    let grupo = ICONOS
        .split_once(&format!("<g id=\"{nombre}\">"))
        .and_then(|(_, resto)| resto.split_once("</g>"))
        .map_or("", |(path, _)| path);
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff3f5" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{grupo}</svg>"##
    );
    egui::Image::from_bytes(format!("bytes://pointpc-{nombre}.svg"), svg.into_bytes())
        .fit_to_exact_size(Vec2::splat(tamano))
}

fn boton(ui: &mut Ui, activo: bool, ico: &str, texto: &str, ayuda: &str, principal: bool) -> bool {
    let b = Button::image_and_text(icono(ico, 16.0), texto);
    let b = if principal { b.fill(ROJO) } else { b };
    ui.add_enabled(activo, b)
        .on_hover_text(ayuda)
        .on_disabled_hover_text(ayuda)
        .clicked()
}

enum Vista {
    Inicio,
    Controladores,
    Residuos,
    Optimizar,
    Diagnostico,
}
enum Terminado {
    Inventario(Inventario),
    Busqueda(ofertas::Resultado, Option<Plan>),
    Descarga(Vec<(String, Resultado<Preparado>)>),
    Instalacion(Vec<(String, Resultado<Instalacion>)>, Option<Inventario>),
    Plan(Plan),
    Limpieza(Limpieza, Plan),
    VistaRecuperacion(recuperacion::Plan),
    Recuperacion(Intento, Inventario, Option<String>),
}

enum Evento {
    Avance {
        clave: String,
        pct: u8,
        texto: String,
        global: u8,
    },
    Fin(Resultado<Terminado>),
}

struct Trabajo {
    canal: Receiver<Evento>,
    cancelar: Arc<AtomicBool>,
    hilo: std::thread::JoinHandle<()>,
}

struct PruebaVentana {
    archivo: PathBuf,
    inicio: Instant,
    captura_pedida: bool,
}

fn progreso(tx: &Sender<Evento>, clave: &str, pct: u8, texto: &str, i: usize, total: usize) {
    let _ = tx.send(Evento::Avance {
        clave: clave.into(),
        pct,
        texto: texto.into(),
        global: ((100 * i + usize::from(pct)) / total.max(1)) as u8,
    });
}

#[derive(Deserialize)]
struct Guia {
    titulo: String,
    parrafos: Vec<String>,
}

#[derive(Clone)]
enum Confirmar {
    Descarga(Vec<Paquete>),
    Instalar,
    Optimizar,
    Limpiar,
    Recuperar(recuperacion::Plan, usize),
    Reinstalar,
}

struct PointPc {
    informe_vista_previa: Option<PathBuf>,
    administrador: bool,
    vista: Vista,
    fase: Fase,
    trabajo: Option<Trabajo>,
    cerrar: bool,
    prueba: Option<PruebaVentana>,
    inventario: Option<Inventario>,
    ruta_historial: Option<PathBuf>,
    historial: Historial,
    diagnostico: Option<String>,
    plan: Option<Plan>,
    seleccion: HashSet<String>,
    seleccion_residuos: HashSet<String>,
    busqueda_para: HashSet<String>,
    propuestas: HashMap<String, Propuesta>,
    preparados: HashMap<String, Preparado>,
    completados: HashSet<String>,
    avances: HashMap<String, (u8, String)>,
    estados: HashMap<String, String>,
    global: Option<u8>,
    incluir: bool,
    automatico: bool,
    aplicar_optimizacion: bool,
    reinicio: bool,
    mensaje: String,
    detalle: Option<String>,
    confirmacion: Option<Confirmar>,
    guia: Option<Vec<Guia>>,
    mostrar_guia: bool,
    informe: Option<PathBuf>,
    ver_origen: bool,
    actualizacion: EstadoActualizacion,
    ver_actualizaciones: bool,
    reportes: Registro,
    reporte_abierto: Option<Reporte>,
    envio_reporte: Option<(String, Receiver<std::io::Result<String>>)>,
    error_envio_reporte: Option<&'static str>,
}

impl PointPc {
    fn nuevo(solo_revision: bool) -> Self {
        let administrador = !solo_revision && sistema::es_administrador();
        let ruta_historial = sistema::ruta_historial().ok();
        let historial = ruta_historial
            .as_deref()
            .map(Historial::cargar)
            .transpose()
            .unwrap_or_default()
            .unwrap_or_default();
        Self {
            informe_vista_previa: None,
            administrador,
            vista: Vista::Inicio,
            fase: Fase::Revision,
            trabajo: None,
            cerrar: false,
            prueba: None,
            inventario: None,
            ruta_historial,
            historial,
            diagnostico: None,
            plan: None,
            seleccion: HashSet::new(),
            seleccion_residuos: HashSet::new(),
            busqueda_para: HashSet::new(),
            propuestas: HashMap::new(),
            preparados: HashMap::new(),
            completados: HashSet::new(),
            avances: HashMap::new(),
            estados: HashMap::new(),
            global: None,
            incluir: false,
            automatico: true,
            aplicar_optimizacion: false,
            reinicio: false,
            mensaje: if administrador {
                String::new()
            } else {
                "Modo revisión · concede el permiso de Windows al abrir para aplicar cambios."
                    .into()
            },
            detalle: None,
            confirmacion: None,
            guia: serde_json::from_str(GUIA).ok(),
            mostrar_guia: false,
            informe: None,
            ver_origen: false,
            actualizacion: EstadoActualizacion::default(),
            ver_actualizaciones: false,
            reportes: Registro::default(),
            reporte_abierto: None,
            envio_reporte: None,
            error_envio_reporte: None,
        }
    }

    fn iniciar(
        &mut self,
        fase: Fase,
        ctx: &egui::Context,
        operacion: impl FnOnce(&Sender<Evento>, &AtomicBool) -> Resultado<Terminado> + Send + 'static,
    ) {
        if self.trabajo.is_some() {
            return;
        }
        self.fase = fase;
        self.reportes.comenzar(fase);
        self.mensaje = fase.titulo().into();
        self.global = None;
        let (tx, canal) = mpsc::channel();
        let cancelar = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&cancelar);
        let ctx = ctx.clone();
        let hilo = std::thread::spawn(move || {
            let resultado = operacion(&tx, &signal);
            let _ = tx.send(Evento::Fin(resultado));
            ctx.request_repaint();
        });
        self.trabajo = Some(Trabajo {
            canal,
            cancelar,
            hilo,
        });
    }

    fn cancelar(&mut self) {
        if let Some(t) = &self.trabajo {
            t.cancelar.store(true, Ordering::Relaxed);
            self.mensaje = "Esperando a que termine la operación en curso…".into();
        }
    }

    fn comprobar_equipo(&mut self, ctx: &egui::Context) {
        self.iniciar(Fase::Revision, ctx, |_, _| {
            Ok(Terminado::Inventario(inventario::revisar(false)?))
        });
    }

    fn preparar_recuperacion(&mut self, d: Dispositivo, ctx: &egui::Context) {
        self.iniciar(Fase::ConsultaRecuperacion, ctx, move |_, _| {
            Ok(Terminado::VistaRecuperacion(recuperacion::consultar(&d)?))
        });
        self.mensaje = "Comprobando las versiones compatibles que Windows conserva…".into();
    }

    fn dispositivo_para_diagnostico(&self) -> Option<&Dispositivo> {
        self.inventario
            .iter()
            .flat_map(|inv| &inv.dispositivos)
            .filter(|d| self.historial.requiere_diagnostico(d))
            .min_by_key(|d| {
                (
                    !d.nombre.to_ascii_lowercase().contains("wi-fi"),
                    d.nombre.as_str(),
                    d.instancia.as_str(),
                )
            })
    }

    fn mostrar_diagnostico(&mut self, instancia: String) {
        self.seleccion.remove(&instancia);
        self.diagnostico = Some(instancia);
        self.vista = Vista::Diagnostico;
    }

    fn revisar(&mut self, ctx: &egui::Context, optimizar: bool) {
        self.vista = if optimizar {
            Vista::Optimizar
        } else {
            Vista::Controladores
        };
        self.inventario = None;
        self.plan = None;
        self.reinicio = false;
        self.propuestas.clear();
        self.seleccion.clear();
        self.seleccion_residuos.clear();
        self.busqueda_para.clear();
        self.preparados.clear();
        self.completados.clear();
        self.avances.clear();
        self.estados.clear();
        self.detalle = None;
        self.aplicar_optimizacion = false;
        self.incluir = optimizar;
        self.comprobar_equipo(ctx);
    }

    fn buscar(&mut self, ctx: &egui::Context) {
        let Some(mut inv) = self.inventario.clone() else {
            return;
        };
        let optimizar = matches!(self.vista, Vista::Optimizar);
        if !optimizar && self.seleccion.is_empty() {
            return;
        }
        let ids = self.seleccion.clone();
        if optimizar {
            inv.dispositivos.retain(ofertas::es_consultable);
        } else {
            inv.dispositivos.retain(|d| ids.contains(&d.instancia));
        }
        self.busqueda_para
            .extend(inv.dispositivos.iter().map(|d| d.instancia.clone()));
        self.iniciar(Fase::Busqueda, ctx, move |_, cancelar| {
            let resultado = if inv.dispositivos.iter().any(ofertas::es_consultable) {
                crate::revisar_en_linea(&inv, true, cancelar)
            } else {
                ofertas::Resultado {
                    dispositivos_consultables: 0,
                    propuestas: Vec::new(),
                    aviso: None,
                }
            };
            let plan = if optimizar && !cancelar.load(Ordering::Relaxed) {
                Some(mantenimiento::revisar().unwrap_or_else(|e| Plan {
                    avisos: vec![e.to_string()],
                    ..Default::default()
                }))
            } else {
                None
            };
            Ok(Terminado::Busqueda(resultado, plan))
        });
    }

    fn buscar_residuos(&mut self, ctx: &egui::Context) {
        self.vista = Vista::Residuos;
        self.plan = None;
        self.seleccion_residuos.clear();
        self.iniciar(Fase::Residuos, ctx, |_, _| {
            Ok(Terminado::Plan(mantenimiento::revisar()?))
        });
    }

    fn paquetes_seleccionados(&self) -> Vec<Paquete> {
        paquetes::agrupar(
            self.propuestas
                .values()
                .filter(|p| {
                    self.seleccion.contains(&p.instancia)
                        && !self.preparados.contains_key(&p.oferta.clave)
                })
                .cloned(),
        )
    }

    fn pedir_descarga(&mut self, ctx: &egui::Context) {
        let seleccion = self.paquetes_seleccionados();
        if seleccion.is_empty() || !self.administrador {
            return;
        }
        if seleccion
            .iter()
            .any(|p| p.objetivos[0].oferta.licencia.is_some())
        {
            self.confirmacion = Some(Confirmar::Descarga(seleccion));
        } else {
            self.descargar(ctx, seleccion, false);
        }
    }

    fn descargar(&mut self, ctx: &egui::Context, seleccion: Vec<Paquete>, aceptar: bool) {
        if seleccion.is_empty() {
            if self.aplicar_optimizacion {
                self.instalar(ctx);
            }
            return;
        }
        self.iniciar(Fase::Descarga, ctx, move |tx, cancelar| {
            let total = seleccion.len();
            let mut resultados = Vec::new();
            for (i, paquete) in seleccion.into_iter().enumerate() {
                if cancelar.load(Ordering::Relaxed) {
                    break;
                }
                let clave = paquete.clave().to_owned();
                let r = paquetes::preparar(paquete, aceptar, cancelar, |pct, texto| {
                    progreso(tx, &clave, pct, texto, i, total)
                });
                resultados.push((clave, r));
            }
            Ok(Terminado::Descarga(resultados))
        });
    }

    fn tiene_preparados(&self) -> bool {
        self.preparados.values().any(|p| {
            !self.completados.contains(p.paquete.clave())
                && p.paquete
                    .objetivos
                    .iter()
                    .any(|o| self.seleccion.contains(&o.instancia))
        })
    }

    fn instalar(&mut self, ctx: &egui::Context) {
        let mut seleccion: Vec<_> = self
            .preparados
            .values()
            .filter(|p| {
                !self.completados.contains(p.paquete.clave())
                    && p.paquete
                        .objetivos
                        .iter()
                        .any(|o| self.seleccion.contains(&o.instancia))
            })
            .cloned()
            .collect();
        if seleccion.is_empty() {
            if self.aplicar_optimizacion && !self.reinicio {
                self.limpiar(ctx);
            }
            return;
        }
        seleccion.sort_by_key(|p| match p.paquete.clave() {
            "asus-z690-d4-chipset-101377" => 0,
            "intel-graficos-7092" => 2,
            _ => 1,
        });
        let ruta_historial = self.ruta_historial.clone();
        self.iniciar(Fase::Instalacion, ctx, move |tx, cancelar| {
            let mut resultados = Vec::new();
            let total = seleccion.len();
            for (i, preparado) in seleccion.into_iter().enumerate() {
                if cancelar.load(Ordering::Relaxed) {
                    break;
                }
                let clave = preparado.paquete.clave().to_owned();
                let r = paquetes::instalar(&preparado, ruta_historial.as_deref(), |pct, texto| {
                    progreso(tx, &clave, pct, texto, i, total)
                });
                let reinicio = r.as_ref().is_ok_and(|r| r.reinicio);
                resultados.push((clave, r));
                if reinicio {
                    break;
                }
            }
            Ok(Terminado::Instalacion(
                resultados,
                inventario::revisar(false).ok(),
            ))
        });
    }

    fn limpiar(&mut self, ctx: &egui::Context) {
        let seleccion: Vec<_> = self
            .plan
            .iter()
            .flat_map(|p| &p.elementos)
            .filter(|r| self.seleccion_residuos.contains(&r.id) && r.tipo != Tipo::Protegido)
            .cloned()
            .collect();
        if seleccion.is_empty() {
            self.aplicar_optimizacion = false;
            return;
        }
        self.iniciar(Fase::Limpieza, ctx, move |tx, cancelar| {
            let r = mantenimiento::limpiar(&seleccion, cancelar, |pct, texto| {
                progreso(tx, "", pct, texto, 0, 1)
            })?;
            Ok(Terminado::Limpieza(
                r,
                mantenimiento::revisar().unwrap_or_default(),
            ))
        });
        self.mensaje = "Aplicando la limpieza autorizada".into();
    }

    fn resolver(&mut self, ctx: &egui::Context) {
        let Some(trabajo) = &self.trabajo else { return };
        let eventos: Vec<_> = trabajo.canal.try_iter().collect();
        for e in eventos {
            match e {
                Evento::Avance {
                    clave,
                    pct,
                    texto,
                    global,
                } => {
                    self.global = Some(global);
                    if clave.is_empty() {
                        self.mensaje = texto;
                    } else {
                        self.avances.insert(clave, (pct, texto));
                    }
                }
                Evento::Fin(resultado) => {
                    let trabajo = self.trabajo.take().expect("evento de trabajo");
                    let cancelado = trabajo.cancelar.load(Ordering::Relaxed);
                    let _ = trabajo.hilo.join();
                    self.reportes.terminar();
                    self.global = None;
                    self.terminado(resultado, ctx, cancelado);
                    if self.cerrar {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    return;
                }
            }
        }
        if self.trabajo.as_ref().is_some_and(|t| t.hilo.is_finished()) {
            // Un mensaje puede haber llegado entre el vaciado del canal y la comprobación.
            if let Some(t) = &self.trabajo {
                match t.canal.try_recv() {
                    Err(mpsc::TryRecvError::Disconnected) => {
                        let t = self.trabajo.take().unwrap();
                        let _ = t.hilo.join();
                        self.reportes
                            .guardar(Reporte::nuevo(self.fase, Motivo::Interrupcion));
                        self.reportes.terminar();
                        self.mensaje =
                            "La operación se interrumpió. Puedes volver a intentarla.".into();
                        self.global = None;
                        self.aplicar_optimizacion = false;
                        if self.cerrar {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    Ok(Evento::Fin(r)) => {
                        let t = self.trabajo.take().unwrap();
                        let cancelado = t.cancelar.load(Ordering::Relaxed);
                        let _ = t.hilo.join();
                        self.reportes.terminar();
                        self.global = None;
                        self.terminado(r, ctx, cancelado);
                        if self.cerrar {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    Ok(Evento::Avance { .. }) | Err(mpsc::TryRecvError::Empty) => {}
                }
            }
        }
    }

    fn reporte_de_paquete(
        &self,
        clave: &str,
        error: &(dyn std::error::Error + 'static),
    ) -> Reporte {
        let reporte = Reporte::nuevo(self.fase, Motivo::Fallo).error(error);
        let propuesta = self
            .preparados
            .get(clave)
            .and_then(|p| p.paquete.objetivos.first())
            .or_else(|| {
                self.propuestas
                    .values()
                    .filter(|p| p.oferta.clave == clave)
                    .min_by_key(|p| &p.instancia)
            });
        if let Some(p) = propuesta
            && let Some(d) = self
                .inventario
                .iter()
                .flat_map(|i| &i.dispositivos)
                .find(|d| d.instancia == p.instancia)
        {
            return reporte.dispositivo(d, p.oferta.version.as_deref());
        }
        reporte
    }

    fn reporte_de_intento(&self, intento: &Intento, inventario: Option<&Inventario>) -> Reporte {
        let reporte = Reporte::nuevo(self.fase, Motivo::Incidencia);
        if let Some(d) = inventario
            .or(self.inventario.as_ref())
            .iter()
            .flat_map(|i| &i.dispositivos)
            .find(|d| d.instancia == intento.instancia)
        {
            return reporte.dispositivo(d, None).intento(intento);
        }
        reporte.intento(intento)
    }

    fn reportar_dispositivo(&mut self, d: &Dispositivo) {
        let propuesta = self
            .propuestas
            .get(&d.instancia)
            .and_then(|p| p.oferta.version.as_deref());
        let mut reporte = Reporte::nuevo(Fase::Diagnostico, Motivo::Manual);
        if let Some(intento) = self.historial.ultimo(d) {
            reporte = reporte.intento(intento);
        }
        let reporte = reporte.dispositivo(d, propuesta);
        self.reportes.guardar(reporte.clone());
        self.reporte_abierto = Some(reporte);
        self.error_envio_reporte = None;
    }

    fn enviar_reporte(&mut self, ctx: &egui::Context) {
        let Some(reporte) = &mut self.reporte_abierto else {
            return;
        };
        if self.envio_reporte.is_some() || reporte.referencia().is_some() {
            return;
        }
        self.error_envio_reporte = None;
        if self.reportes.preparar_envio(reporte).is_err() {
            self.error_envio_reporte =
                Some("No pudimos guardar el envío pendiente. Puedes copiar el reporte.");
            return;
        }
        let Some(id) = reporte.identificador().map(str::to_owned) else {
            return;
        };
        let reporte = reporte.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let hilo = std::thread::Builder::new()
            .name("enviar-reporte".into())
            .spawn(move || {
                let _ = tx.send(reporte.enviar());
                ctx.request_repaint();
            });
        if hilo.is_err() {
            self.error_envio_reporte = Some("No se pudo iniciar el envío. Puedes reintentarlo.");
            return;
        }
        self.envio_reporte = Some((id, rx));
    }

    fn recibir_envio_reporte(&mut self) {
        let Some((_, canal)) = &self.envio_reporte else {
            return;
        };
        let resultado = match canal.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(std::io::ErrorKind::BrokenPipe.into()),
        };
        let (id, _) = self.envio_reporte.take().expect("envío activo");
        match resultado {
            Ok(referencia) => {
                self.reportes.confirmar_envio(&id);
                if let Some(reporte) = &mut self.reporte_abierto {
                    Registro::mostrar_confirmacion(reporte, &id);
                }
                self.mensaje = format!("Reporte recibido · {referencia}");
            }
            Err(_) => {
                self.error_envio_reporte = Some(
                    "Todavía no pudimos confirmar la recepción. Tu reporte quedó guardado. Puedes reintentar.",
                );
            }
        }
    }

    fn terminado(&mut self, resultado: Resultado<Terminado>, ctx: &egui::Context, cancelado: bool) {
        let r = match resultado {
            Ok(r) => r,
            Err(error) => {
                if !cancelado {
                    self.reportes
                        .guardar(Reporte::nuevo(self.fase, Motivo::Fallo).error(error.as_ref()));
                }
                self.mensaje = if cancelado {
                    "Operación cancelada.".into()
                } else {
                    error.to_string()
                };
                self.aplicar_optimizacion = false;
                return;
            }
        };
        if cancelado {
            self.aplicar_optimizacion = false;
            if matches!(r, Terminado::Busqueda(_, _)) {
                self.busqueda_para.clear();
            }
        }
        match r {
            Terminado::Inventario(inv) => {
                if matches!(self.vista, Vista::Inicio | Vista::Diagnostico) {
                    self.inventario = Some(inv);
                    self.mensaje = if self.administrador {
                        String::new()
                    } else {
                        "Modo revisión · concede el permiso de Windows al abrir para aplicar cambios.".into()
                    };
                    if !cancelado && matches!(self.vista, Vista::Inicio) {
                        if let Some(d) = self.dispositivo_para_diagnostico() {
                            self.mostrar_diagnostico(d.instancia.clone());
                        }
                    }
                    return;
                }
                let incidencias = inv
                    .dispositivos
                    .iter()
                    .filter(|d| d.codigo_problema.is_some_and(|c| c > 0))
                    .count();
                self.seleccion = inv
                    .dispositivos
                    .iter()
                    .filter(|d| {
                        ofertas::es_consultable(d)
                            && d.codigo_problema.is_some_and(|c| c > 0)
                            && !self.historial.requiere_diagnostico(d)
                    })
                    .map(|d| d.instancia.clone())
                    .collect();
                self.mensaje = format!(
                    "{incidencias} dispositivos con incidencias. Puedes elegir cuáles revisar."
                );
                self.inventario = Some(inv);
                if !cancelado && matches!(self.vista, Vista::Optimizar) {
                    self.buscar(ctx);
                }
            }
            Terminado::Busqueda(r, plan) => {
                if !cancelado && r.aviso.is_some() && r.propuestas.is_empty() {
                    self.reportes
                        .guardar(Reporte::nuevo(self.fase, Motivo::Incidencia));
                }
                let mut aviso_informe = None;
                if let (Some(plan), Some(archivo)) = (&plan, self.informe_vista_previa.take()) {
                    let recuperables: Vec<_> = self.inventario.iter().flat_map(|i| &i.dispositivos)
                        .filter(|d| mantenimiento::recuperable(d)
                            && r.propuestas.iter().any(|p| p.instancia == d.instancia))
                        .map(|d| serde_json::json!({"nombre": d.nombre, "version_actual": d.version_instalada}))
                        .collect();
                    let informe = serde_json::json!({
                        "administrador": self.administrador, "controladores": r,
                        "mantenimiento": plan, "recuperacion": recuperables
                    });
                    if let Err(e) = File::create_new(archivo)
                        .map_err(serde_json::Error::io)
                        .and_then(|f| serde_json::to_writer_pretty(f, &informe))
                    {
                        aviso_informe = Some(format!(" No se pudo guardar la vista previa. {e}"));
                    }
                }
                for p in r.propuestas {
                    self.propuestas.insert(p.instancia.clone(), p);
                }
                if let Some(plan) = plan {
                    self.seleccion = self.propuestas.keys().cloned().collect();
                    self.seleccion_residuos = plan
                        .elementos
                        .iter()
                        .filter(|r| r.automatico())
                        .map(|r| r.id.clone())
                        .collect();
                    self.plan = Some(plan);
                }
                self.mensaje = format!(
                    "{} dispositivos con propuesta. {}{}",
                    self.propuestas.len(),
                    r.aviso.unwrap_or_default(),
                    aviso_informe.unwrap_or_default()
                );
                if !cancelado && self.automatico && matches!(self.vista, Vista::Controladores) {
                    self.pedir_descarga(ctx);
                }
            }
            Terminado::Descarga(resultados) => {
                let mut fallidos = 0;
                let mut reporte = None;
                for (k, r) in resultados {
                    match r {
                        Ok(p) => {
                            self.preparados.insert(k, p);
                        }
                        Err(e) => {
                            fallidos += 1;
                            if !cancelado {
                                reporte
                                    .get_or_insert_with(|| self.reporte_de_paquete(&k, e.as_ref()));
                            }
                            self.avances
                                .insert(k, (0, format!("Error de descarga · {e}")));
                        }
                    }
                }
                if let Some(reporte) = reporte {
                    self.reportes.guardar(reporte);
                }
                self.mensaje = format!(
                    "{} paquetes verificados · {fallidos} descargas pendientes.",
                    self.preparados.len()
                );
                if self.aplicar_optimizacion && !cancelado && !self.preparados.is_empty() {
                    self.instalar(ctx);
                } else if self.aplicar_optimizacion && fallidos == 0 && !cancelado {
                    self.limpiar(ctx);
                } else {
                    self.aplicar_optimizacion = false;
                }
            }
            Terminado::Instalacion(resultados, inv) => {
                let mut fallidos = 0;
                let mut reporte = None;
                let mut revisar_diagnostico = HashSet::new();
                let mut avisos = Vec::new();
                for (k, r) in resultados {
                    match r {
                        Ok(r) => {
                            self.reinicio |= r.reinicio;
                            self.historial.incorporar(&r.dispositivos);
                            let mut pendientes = false;
                            for i in r.dispositivos {
                                self.estados.insert(i.instancia.clone(), i.estado());
                                if i.codigo_actual == Some(10) {
                                    revisar_diagnostico.insert(i.instancia.clone());
                                    if i.aplicado() && !i.reinicio {
                                        self.seleccion.remove(&i.instancia);
                                        if self
                                            .propuestas
                                            .get(&i.instancia)
                                            .is_some_and(|p| p.oferta.version == i.version_actual)
                                        {
                                            self.propuestas.remove(&i.instancia);
                                        }
                                    }
                                }
                                if i.resuelto() || i.reinicio {
                                    self.seleccion.remove(&i.instancia);
                                } else {
                                    pendientes = true;
                                    if !cancelado {
                                        reporte.get_or_insert_with(|| {
                                            self.reporte_de_intento(&i, inv.as_ref())
                                        });
                                    }
                                }
                            }
                            if !pendientes || r.reinicio {
                                self.completados.insert(k);
                            } else {
                                fallidos += 1;
                            }
                            if let Some(aviso) = r.aviso {
                                avisos.push(aviso);
                            }
                        }
                        Err(error) => {
                            fallidos += 1;
                            if !cancelado {
                                reporte.get_or_insert_with(|| {
                                    self.reporte_de_paquete(&k, error.as_ref())
                                });
                            }
                            self.avances
                                .insert(k, (0, format!("Error de instalación · {error}")));
                        }
                    }
                }
                if let Some(reporte) = reporte {
                    self.reportes.guardar(reporte);
                }
                self.inventario = inv.or(self.inventario.take());
                self.mensaje = if self.reinicio {
                    "Reinicio pendiente. Reinicia Windows y vuelve a revisar.".into()
                } else {
                    format!("Instalación comprobada. {fallidos} paquetes quedaron pendientes.")
                };
                if !avisos.is_empty() {
                    self.mensaje.push_str(&format!(" {}", avisos.join(" ")));
                }
                let requiere_diagnostico = !self.reinicio
                    && self
                        .inventario
                        .iter()
                        .flat_map(|inv| &inv.dispositivos)
                        .find(|d| {
                            revisar_diagnostico.contains(&d.instancia)
                                && self.historial.requiere_diagnostico(d)
                        })
                        .map(|d| d.instancia.clone())
                        .is_some_and(|id| {
                            self.mostrar_diagnostico(id);
                            true
                        });
                if self.aplicar_optimizacion
                    && !self.reinicio
                    && !cancelado
                    && !requiere_diagnostico
                {
                    self.limpiar(ctx);
                }
                self.aplicar_optimizacion = false;
            }
            Terminado::Plan(plan) => {
                self.mensaje = format!(
                    "{} elementos revisables · {} paquetes OEM examinados.",
                    plan.elementos.len(),
                    plan.paquetes_revisados
                );
                self.plan = Some(plan);
            }
            Terminado::Limpieza(r, plan) => {
                if !cancelado && r.omitidos > 0 {
                    self.reportes
                        .guardar(Reporte::nuevo(self.fase, Motivo::Incidencia));
                }
                self.mensaje = format!(
                    "{} cambios aplicados · {} omitidos. {}",
                    r.aplicados,
                    r.omitidos,
                    if r.reinicio {
                        "Reinicio pendiente."
                    } else {
                        "El informe incluye el resultado y los respaldos."
                    }
                );
                self.informe = Some(r.informe);
                self.plan = Some(plan);
                self.seleccion_residuos.clear();
                self.aplicar_optimizacion = false;
            }
            Terminado::VistaRecuperacion(plan) => {
                if !cancelado {
                    self.confirmacion = Some(Confirmar::Recuperar(plan, 0));
                    self.mensaje = "Vista previa de recuperación.".into();
                }
            }
            Terminado::Recuperacion(intento, inv, aviso) => {
                if !cancelado && !intento.reinicio && !intento.resuelto() {
                    let reporte = self.reporte_de_intento(&intento, Some(&inv));
                    self.reportes.guardar(reporte);
                }
                self.inventario = Some(inv);
                self.propuestas.clear();
                self.preparados.clear();
                self.busqueda_para.clear();
                self.completados.clear();
                self.estados.clear();
                self.reinicio |= intento.reinicio;
                self.estados
                    .insert(intento.instancia.clone(), intento.estado());
                self.mensaje = intento.estado();
                if let Some(aviso) = aviso {
                    self.mensaje.push_str(&format!(" {aviso}"));
                }
                self.historial.incorporar(&[intento]);
            }
        }
        if cancelado {
            self.mensaje = format!("Operación detenida. {}", self.mensaje);
        }
    }

    fn salir(&mut self, ctx: &egui::Context) {
        self.cerrar = true;
        if self.trabajo.is_some() {
            self.cancelar();
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn abrir_descargas(&mut self) {
        if let Err(e) = sistema::descargas().and_then(sistema::abrir_ruta) {
            self.mensaje = e.to_string();
        }
    }
}

impl eframe::App for PointPc {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.mostrar_guia = true;
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.trabajo.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.salir(ctx);
        }
        self.resolver(ctx);
        self.actualizacion.recibir();
        self.recibir_envio_reporte();
        if self.trabajo.is_some() || self.prueba.is_some() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        if let Some(prueba) = &mut self.prueba {
            if !prueba.captura_pedida
                && self.trabajo.is_none()
                && prueba.inicio.elapsed() > Duration::from_secs(2)
            {
                prueba.captura_pedida = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            let imagen = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(Arc::clone(image)),
                    _ => None,
                })
            });
            if let Some(imagen) = imagen {
                let [ancho, alto] = imagen.size;
                let rgba: Vec<_> = imagen.pixels.iter().flat_map(|c| c.to_array()).collect();
                let captura = prueba.archivo.with_extension("png");
                let resultado = image::save_buffer(
                    &captura,
                    &rgba,
                    ancho as u32,
                    alto as u32,
                    image::ColorType::Rgba8,
                );
                if let Ok(file) = File::create_new(&prueba.archivo) {
                    let d = self
                        .inventario
                        .iter()
                        .flat_map(|i| &i.dispositivos)
                        .find(|d| self.diagnostico.as_ref() == Some(&d.instancia));
                    let _ = serde_json::to_writer_pretty(
                        file,
                        &serde_json::json!({
                            "ventana": TITULO, "version": env!("CARGO_PKG_VERSION"), "captura": resultado.is_ok(), "ancho": ancho, "alto": alto,
                            "en_diagnostico": matches!(self.vista, Vista::Diagnostico),
                            "recuperacion": match &self.confirmacion {
                                Some(Confirmar::Recuperar(plan, indice)) => Some(serde_json::json!({
                                    "plan": plan, "seleccion": plan.opciones.get(*indice), "puede_aplicar": self.administrador
                                })),
                                _ => None
                            },
                            "diagnostico": d.map(|d| serde_json::json!({
                                "nombre": d.nombre, "codigo": d.codigo_problema, "version": d.version_instalada,
                                "seleccionado": self.seleccion.contains(&d.instancia),
                                "ultimo_intento": self.historial.ultimo(d)
                            }))
                        }),
                    );
                }
                self.prueba = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        egui::TopBottomPanel::top("marca")
            .frame(Frame::new().fill(FONDO).inner_margin(24.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(TITULO).size(31.0).strong());
                        ui.label(RichText::new(SUBTITULO).size(15.0).color(TENUE));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(150.0, 64.0),
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                let logo =
                                    egui::Image::from_bytes("bytes://logo-pointpc.png", LOGO)
                                        .fit_to_exact_size(Vec2::new(132.0, 40.0))
                                        .sense(egui::Sense::click());
                                if ui
                                    .add(logo)
                                    .on_hover_text("Sitio oficial de PointPC")
                                    .clicked()
                                {
                                    let _ = sistema::abrir_ruta(sistema::SITIO);
                                }
                                if ui
                                    .link(RichText::new("eliezermolina.org ↗").color(ACENTO))
                                    .on_hover_text("Abre la página oficial de PointPC.")
                                    .clicked()
                                {
                                    let _ = sistema::abrir_ruta(sistema::SITIO);
                                }
                            },
                        );
                    });
                });
            });
        egui::TopBottomPanel::bottom("estado")
            .frame(Frame::new().fill(TARJETA).inner_margin(17.0))
            .show(ctx, |ui| {
                if self.trabajo.is_some() {
                    if let Some(pct) = self.global {
                        ui.add(
                            egui::ProgressBar::new(f32::from(pct) / 100.0)
                                .fill(ROJO)
                                .show_percentage(),
                        );
                    } else {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().color(ACENTO));
                            ui.label(self.fase.titulo());
                        });
                    }
                }
                if !self.mensaje.is_empty() {
                    ui.label(&self.mensaje);
                }
                ui.horizontal_wrapped(|ui| {
                    if !matches!(self.vista, Vista::Inicio)
                        && boton(
                            ui,
                            self.trabajo.is_none(),
                            "home",
                            "Inicio",
                            "Vuelve a las acciones principales.",
                            false,
                        )
                    {
                        self.vista = Vista::Inicio;
                    }
                    if boton(
                        ui,
                        true,
                        "help",
                        "Manual",
                        "Consulta el manual integrado. También puedes pulsar F1.",
                        false,
                    ) {
                        self.mostrar_guia = true;
                    }
                    if boton(
                        ui,
                        true,
                        "folder",
                        "Descargas",
                        "Abre los controladores, informes y huellas SHA-256.",
                        false,
                    ) {
                        self.abrir_descargas();
                    }
                    if boton(
                        ui,
                        true,
                        "link",
                        "Verificar PointPC",
                        "Consulta la firma del EXE, su SHA-256 y el sitio oficial.",
                        false,
                    ) {
                        self.ver_origen = true;
                    }
                    if boton(
                        ui,
                        self.confirmacion.is_none() && !self.cerrar,
                        "report",
                        "Reportar problema",
                        if self.reportes.pendiente().is_some() {
                            "Abre el reporte que quedó pendiente de enviar."
                        } else if self.reportes.ultimo().is_some() {
                            "Abre la vista previa del último reporte guardado."
                        } else {
                            "Prepara un reporte privado que puedes enviar sin cuenta."
                        },
                        self.reportes.pendiente().is_some()
                            || self
                                .reportes
                                .ultimo()
                                .is_some_and(|r| r.motivo != Motivo::Manual),
                    ) {
                        let reporte = self
                            .reportes
                            .pendiente()
                            .or_else(|| self.reportes.ultimo())
                            .cloned()
                            .unwrap_or_else(|| {
                                let nuevo = Reporte::nuevo(Fase::General, Motivo::Manual);
                                self.reportes.guardar(nuevo.clone());
                                nuevo
                            });
                        self.reporte_abierto = Some(reporte);
                    }
                    let nueva = match &self.actualizacion {
                        EstadoActualizacion::Disponible(p) => {
                            Some(format!("{} disponible", p.etiqueta))
                        }
                        _ => None,
                    };
                    if boton(
                        ui,
                        true,
                        "download",
                        nueva.as_deref().unwrap_or("Actualizaciones"),
                        "Consulta si hay una versión nueva de PointPC y abre su descarga oficial.",
                        nueva.is_some(),
                    ) {
                        self.ver_actualizaciones = true;
                        if nueva.is_none() {
                            self.actualizacion.consultar(ctx);
                        }
                    }
                    if self.trabajo.is_some()
                        && boton(
                            ui,
                            !self.cerrar,
                            "stop",
                            "Detener",
                            "Detiene la operación en cuanto Windows termina la acción actual.",
                            false,
                        )
                    {
                        self.cancelar();
                    }
                    if boton(
                        ui,
                        !self.cerrar,
                        "exit",
                        "Salir",
                        "Cierra PointPC de forma ordenada.",
                        false,
                    ) {
                        self.salir(ctx);
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(Frame::new().fill(FONDO).inner_margin(22.0))
            .show(ctx, |ui| match self.vista {
                Vista::Inicio => self.inicio(ui, ctx),
                Vista::Controladores => self.controladores(ui, ctx, false),
                Vista::Optimizar => self.controladores(ui, ctx, true),
                Vista::Residuos => self.residuos(ui, ctx),
                Vista::Diagnostico => self.diagnostico(ui, ctx),
            });
        self.dialogos(ctx);
    }
}

impl PointPc {
    fn diagnostico(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.heading("Diagnóstico del dispositivo");
        let Some(inv) = &self.inventario else { return };
        let libre = self.trabajo.is_none() && self.confirmacion.is_none();
        let d = inv
            .dispositivos
            .iter()
            .find(|d| self.diagnostico.as_ref() == Some(&d.instancia))
            .cloned();
        if let Some(d) = &d {
            Frame::new()
                .fill(TARJETA)
                .corner_radius(12)
                .inner_margin(20)
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 42.0).max(100.0));
                    ui.label(RichText::new(&d.nombre).size(20.0).strong());
                    if let Some(codigo) = d.codigo_problema {
                        let texto = match codigo {
                            0 => "Windows informa que el dispositivo funciona.".into(),
                            10 => "Windows no pudo iniciar el dispositivo (código 10).".into(),
                            14 => "Windows pide reiniciar para completar el cambio (código 14)."
                                .into(),
                            _ => format!("Windows informa el código {codigo}."),
                        };
                        ui.label(texto);
                    }
                    ui.label(format!(
                        "Controlador activo · {}",
                        d.version_instalada.as_deref().unwrap_or("por confirmar")
                    ));
                    if let Some(i) = self.historial.ultimo(d) {
                        let anterior = i.version_anterior.as_deref().unwrap_or("—");
                        let detectada = i.version_actual.as_deref().unwrap_or("—");
                        ui.separator();
                        ui.strong("Último intento guardado");
                        ui.label(format!("De {anterior} a {detectada} · {}", i.estado()));
                        if let Some(error) = &i.error {
                            ui.label(RichText::new(error).color(TENUE));
                        }
                    }
                });
            if d.codigo_problema == Some(10) {
                ui.add_space(5.0);
                ui.label("La búsqueda excluye la versión que ya está activa. Si el problema empezó tras una actualización, Windows puede recuperar el controlador anterior cuando conserva un respaldo.");
            }
        } else {
            ui.label("El dispositivo ya no aparece en el inventario actual de Windows.");
        }
        ui.horizontal_wrapped(|ui| {
            if boton(
                ui,
                libre,
                "refresh",
                "Comprobar estado",
                "Vuelve a leer la versión y el estado del dispositivo.",
                true,
            ) {
                self.comprobar_equipo(ctx);
            }
            if boton(
                ui,
                libre,
                "scan",
                "Ver controladores",
                "Abre la revisión para buscar versiones nuevas y ver otros dispositivos.",
                false,
            ) {
                self.revisar(ctx, false);
            }
            if let Some(d) = &d {
                if boton(
                    ui,
                    libre,
                    "report",
                    "Reportar diagnóstico",
                    "Prepara un reporte con el código de Windows y las versiones del controlador.",
                    false,
                ) {
                    self.reportar_dispositivo(d);
                }
                if boton(
                    ui,
                    true,
                    "select",
                    "Copiar diagnóstico",
                    "Copia la versión, el código de Windows y los IDs de hardware.",
                    false,
                ) {
                    ctx.copy_text(format!(
                        "{}\nControlador: {}\nCódigo de Windows: {}\n{}",
                        d.nombre,
                        d.version_instalada.as_deref().unwrap_or("—"),
                        d.codigo_problema
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "—".into()),
                        d.ids_hardware.join("\n")
                    ));
                    self.mensaje = "Diagnóstico copiado.".into();
                }
                if boton(
                    ui,
                    libre && mantenimiento::recuperable(d) && !self.reinicio,
                    "refresh",
                    "Ver opciones de recuperación",
                    "Compara la versión activa con el respaldo y las versiones compatibles.",
                    false,
                ) {
                    self.preparar_recuperacion(d.clone(), ctx);
                }
            }
        });
    }

    fn inicio(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let libre = self.trabajo.is_none();
        ui.heading("¿Qué quieres hacer?");
        ui.add_space(10.0);
        ui.columns(2, |cols| {
            if tarjeta(&mut cols[0], "optimize", "Optimizar", "Revisa actualizaciones, incidencias y residuos. Confirma el plan antes de aplicar los cambios.", true) && libre {
                self.revisar(ctx, true);
            }
            if tarjeta(&mut cols[1], "scan", "Revisar controladores", "Encuentra los dispositivos con problemas y busca los controladores para tu equipo.", false) && libre {
                self.revisar(ctx, false);
            }
        });
        ui.add_space(12.0);
        ui.columns(2, |cols| {
            if tarjeta(&mut cols[0], "clean", "Buscar residuos", "Revisa dispositivos desconectados, paquetes antiguos y nombres de red con números al final.", false) && libre {
                self.buscar_residuos(ctx);
            }
            if tarjeta(&mut cols[1], "help", "Manual de uso", "Aprende a instalar, recuperar un controlador y comprobar que PointPC es genuino.", false) {
                self.mostrar_guia = true;
            }
        });
    }

    fn controladores(&mut self, ui: &mut Ui, ctx: &egui::Context, optimizar: bool) {
        let libre = self.trabajo.is_none() && self.confirmacion.is_none();
        ui.heading(if optimizar {
            "Optimizar el equipo"
        } else {
            "Revisar controladores"
        });
        if let Some(inv) = &self.inventario {
            let sistema = inv.compilacion_windows.map(|v| {
                format!(
                    "Windows {} · compilación {v}",
                    if v >= 22000 { 11 } else { 10 }
                )
            });
            ui.label(
                RichText::new(format!(
                    "{}  ·  {}",
                    inv.placa
                        .as_deref()
                        .or(inv.modelo.as_deref())
                        .unwrap_or("Equipo Windows"),
                    sistema.as_deref().unwrap_or("Windows")
                ))
                .color(TENUE),
            );
        }
        if let Some(d) = self.dispositivo_para_diagnostico() {
            let id = d.instancia.clone();
            if boton(
                ui,
                libre,
                "scan",
                "Abrir diagnóstico",
                &format!(
                    "Revisa por qué Windows sigue informando una incidencia en {}.",
                    d.nombre
                ),
                true,
            ) {
                self.mostrar_diagnostico(id);
                return;
            }
        }
        ui.horizontal_wrapped(|ui| {
            for (fase, s) in [
                (Fase::Revision, "Revisar"),
                (Fase::Busqueda, "Buscar"),
                (Fase::Descarga, "Descargar"),
                (Fase::Instalacion, "Instalar"),
            ] {
                let activa = self.fase == fase
                    || (fase == Fase::Instalacion && self.fase == Fase::Reinstalacion);
                let color = if activa { ACENTO } else { TENUE };
                ui.label(RichText::new(s).color(color).strong());
            }
        });
        if !optimizar {
            let dispositivos = self.visibles(false);
            let elegibles: Vec<_> = dispositivos
                .iter()
                .filter(|d| ofertas::es_consultable(d))
                .cloned()
                .collect();
            ui.horizontal_wrapped(|ui| {
                let mut todos = !elegibles.is_empty() && elegibles.iter().all(|d| self.seleccion.contains(&d.instancia));
                if ui.add_enabled(libre && !elegibles.is_empty(), egui::Checkbox::new(&mut todos, "Seleccionar todo"))
                    .on_hover_text("Marca o desmarca todos los dispositivos que se pueden buscar.").changed() {
                    self.seleccion = if todos { elegibles.iter().map(|d| d.instancia.clone()).collect() } else { HashSet::new() };
                }
                if boton(ui, libre && !dispositivos.is_empty(), "select", "Solo faltantes", "Selecciona únicamente los dispositivos sin controlador.", false) {
                    self.seleccion = elegibles.iter().filter(|d| d.codigo_problema == Some(28) || d.version_instalada.is_none())
                        .map(|d| d.instancia.clone()).collect();
                }
                if ui.add_enabled(libre && self.inventario.is_some(), egui::Checkbox::new(&mut self.incluir, "Incluir instalados"))
                    .on_hover_text("Muestra también dispositivos que funcionan para actualizarlos, reinstalarlos o recuperar su controlador.").changed()
                    && !self.incluir {
                    self.seleccion.retain(|id| dispositivos.iter().any(|d| &d.instancia == id && d.codigo_problema != Some(0)));
                }
                ui.add_enabled(libre, egui::Checkbox::new(&mut self.automatico, "Descargar tras buscar"))
                    .on_hover_text("Prepara las coincidencias automáticamente después de buscar.");
            });
        } else if self.plan.is_some() {
            ui.label("Revisa los controladores y la limpieza propuesta. Puedes cambiar la selección antes de aplicar.");
        }
        let limite = if optimizar {
            205.0
        } else {
            (ui.available_height() - 150.0).max(135.0)
        };
        self.tabla_controladores(ui, optimizar, libre, limite);
        if optimizar && self.plan.is_some() {
            ui.separator();
            ui.label(RichText::new("Residuos y nombres de red").strong());
            self.tabla_residuos(ui, libre, (ui.available_height() - 80.0).max(82.0));
        } else if !optimizar {
            self.herramientas(ui, ctx, libre);
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if boton(ui, libre, "refresh", "Volver a revisar", "Actualiza el inventario y vuelve a iniciar la revisión.", false) { self.revisar(ctx, optimizar); }
            if optimizar {
                let cambios = self.seleccion.iter().any(|id| self.propuestas.contains_key(id)) || !self.seleccion_residuos.is_empty();
                if boton(ui, libre && self.administrador && self.plan.is_some() && cambios && !self.reinicio,
                    "optimize", "Aplicar selección", "Confirma el plan que acabas de revisar y continúa automáticamente.", true) {
                    self.confirmacion = Some(Confirmar::Optimizar);
                }
            } else {
                let consulta = self.seleccion.iter().any(|id| !self.busqueda_para.contains(id));
                let descargas = !self.paquetes_seleccionados().is_empty();
                if boton(ui, libre && !self.seleccion.is_empty(), "search", "Buscar selección",
                    "Consulta los dispositivos seleccionados en Windows Update y fuentes oficiales.", consulta) { self.buscar(ctx); }
                if boton(ui, libre && self.administrador && descargas, "download",
                    if self.fase == Fase::Descarga { "Reintentar descarga" } else { "Descargar selección" },
                    "Guarda los paquetes verificados y sus huellas en Descargas.", !consulta && descargas) {
                    self.pedir_descarga(ctx);
                }
                if boton(ui, libre && self.administrador && self.tiene_preparados() && !self.reinicio, "install",
                    if matches!(self.fase, Fase::Instalacion | Fase::Reinstalacion) { "Reintentar instalación" } else { "Autorizar instalación" },
                    "Autoriza los paquetes preparados. Windows decide en qué dispositivos compatibles los aplica.", !consulta && !descargas) {
                    self.confirmacion = Some(Confirmar::Instalar);
                }
            }
        });
    }

    fn visibles(&self, optimizar: bool) -> Vec<Dispositivo> {
        let mut ds: Vec<_> = self
            .inventario
            .iter()
            .flat_map(|i| &i.dispositivos)
            .filter(|d| {
                if optimizar {
                    self.propuestas.contains_key(&d.instancia)
                        || d.codigo_problema.is_some_and(|c| c > 0)
                } else {
                    self.incluir
                        || d.codigo_problema.is_some_and(|c| c > 0)
                        || self.estados.contains_key(&d.instancia)
                }
            })
            .cloned()
            .collect();
        ds.sort_by_key(|d| {
            (
                d.codigo_problema == Some(0),
                d.nombre.to_lowercase(),
                d.instancia.clone(),
            )
        });
        ds
    }

    fn tabla_controladores(&mut self, ui: &mut Ui, optimizar: bool, libre: bool, altura: f32) {
        use egui_extras::{Column, TableBuilder};
        let dispositivos = self.visibles(optimizar);
        if dispositivos.is_empty() {
            ui.label(if self.inventario.is_none() { "El inventario aparecerá aquí." }
                else if optimizar { "Los cambios propuestos aparecerán aquí." }
                else { "Windows no informa incidencias. Marca «Incluir instalados» para buscar actualizaciones." });
            return;
        }
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .max_scroll_height(altura)
            .column(Column::exact(30.0))
            .column(Column::remainder().at_least(145.0))
            .column(Column::initial(153.0))
            .column(Column::initial(90.0))
            .column(Column::initial(114.0))
            .column(Column::initial(120.0))
            .column(Column::initial(105.0))
            .header(25.0, |mut h| {
                for titulo in [
                    "✓",
                    "Dispositivo",
                    "Estado",
                    "Instalada",
                    "Disponible",
                    "Fuente",
                    "Avance",
                ] {
                    h.col(|ui| {
                        ui.strong(titulo);
                    });
                }
            })
            .body(|b| {
                b.rows(31.0, dispositivos.len(), |mut fila| {
                    let d = &dispositivos[fila.index()];
                    let id = &d.instancia;
                    let propuesta = self.propuestas.get(id);
                    let elegible = if optimizar {
                        propuesta.is_some()
                    } else {
                        ofertas::es_consultable(d)
                    };
                    fila.col(|ui| {
                        let mut seleccionado = self.seleccion.contains(id);
                        if ui
                            .add_enabled(
                                libre && elegible,
                                egui::Checkbox::without_text(&mut seleccionado),
                            )
                            .on_hover_text("Incluye este dispositivo en la siguiente acción.")
                            .changed()
                        {
                            if seleccionado {
                                self.seleccion.insert(id.clone());
                            } else {
                                self.seleccion.remove(id);
                            }
                        }
                    });
                    fila.col(|ui| {
                        if ui
                            .selectable_label(self.detalle.as_ref() == Some(id), &d.nombre)
                            .on_hover_text(id)
                            .clicked()
                        {
                            self.detalle = Some(id.clone());
                        }
                    });
                    fila.col(|ui| {
                        let estado = self.estados.get(id).cloned().unwrap_or_else(|| {
                            match d.codigo_problema {
                                Some(0) if propuesta.is_some() => "Actualización disponible".into(),
                                Some(0) => "Funciona".into(),
                                Some(28) if optimizar && propuesta.is_some() => {
                                    "Instalar controlador".into()
                                }
                                Some(28) => "Falta controlador".into(),
                                Some(14) => "Reinicio pendiente".into(),
                                Some(10)
                                    if propuesta.is_none()
                                        && self.historial.requiere_diagnostico(d) =>
                                {
                                    "Diagnóstico · código 10".into()
                                }
                                Some(c) if optimizar && propuesta.is_some() => {
                                    format!("Corregir incidencia {c}")
                                }
                                Some(c) => format!("Incidencia {c}"),
                                None => "Estado por confirmar".into(),
                            }
                        });
                        ui.add(egui::Label::new(&estado).truncate())
                            .on_hover_text(&estado);
                    });
                    fila.col(|ui| {
                        ui.label(d.version_instalada.as_deref().unwrap_or("—"));
                    });
                    fila.col(|ui| {
                        let texto = propuesta
                            .map(|p| p.oferta.version.as_deref().unwrap_or("Compatible"))
                            .unwrap_or(if self.busqueda_para.contains(id) && libre {
                                "Sin coincidencia"
                            } else {
                                "—"
                            });
                        ui.label(texto);
                    });
                    fila.col(|ui| {
                        if let Some(p) = propuesta {
                            if ui
                                .link(p.oferta.fuente)
                                .on_hover_text("Abre la ficha oficial del controlador.")
                                .clicked()
                            {
                                let _ = sistema::abrir_ruta(&p.oferta.ficha);
                            }
                        }
                    });
                    fila.col(|ui| {
                        if let Some((pct, estado)) =
                            propuesta.and_then(|p| self.avances.get(&p.oferta.clave))
                        {
                            let mensaje = if estado.starts_with("Error") {
                                "Error".into()
                            } else {
                                format!("{pct}%")
                            };
                            ui.add(
                                egui::ProgressBar::new(f32::from(*pct) / 100.0)
                                    .fill(ROJO)
                                    .text(mensaje),
                            )
                            .on_hover_text(estado);
                        }
                    });
                })
            });
    }

    fn herramientas(&mut self, ui: &mut Ui, ctx: &egui::Context, libre: bool) {
        let dispositivo = self
            .inventario
            .iter()
            .flat_map(|i| &i.dispositivos)
            .find(|d| self.detalle.as_ref() == Some(&d.instancia))
            .cloned()
            .or_else(|| {
                self.visibles(false)
                    .into_iter()
                    .find(|d| d.codigo_problema.is_some_and(|c| c > 0))
            });
        if let Some(d) = &dispositivo {
            if let Some(texto) = mantenimiento::sugerencia(d.codigo_problema) {
                ui.label(RichText::new(texto).color(TENUE));
            }
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(d) = &dispositivo {
                if d.codigo_problema.is_some_and(|c| c > 0)
                    && boton(ui, libre, "report", "Reportar diagnóstico",
                        "Prepara un reporte del dispositivo seleccionado para revisar antes de abrir GitHub.", false) {
                    self.reportar_dispositivo(d);
                }
                if boton(ui, !d.ids_hardware.is_empty(), "select", "Copiar ID", "Copia los identificadores oficiales del dispositivo seleccionado.", false) {
                    ctx.copy_text(d.ids_hardware.join("\n")); self.mensaje = "ID de hardware copiado.".into();
                }
                if boton(ui, libre && mantenimiento::recuperable(d) && !self.reinicio, "refresh", "Ver opciones de recuperación",
                    "Compara la versión activa con el respaldo y las versiones compatibles.", false) {
                    self.preparar_recuperacion(d.clone(), ctx);
                }
            }
            let reinstalables = self.inventario.iter().flat_map(|i| &i.dispositivos).any(|d| self.seleccion.contains(&d.instancia)
                && d.inf.is_some() && mantenimiento::recuperable(d));
            if boton(ui, libre && self.administrador && reinstalables && !self.reinicio, "install", "Reinstalar selección",
                "Vuelve a aplicar los controladores seleccionados que Windows conserva en su almacén.", false) {
                self.confirmacion = Some(Confirmar::Reinstalar);
            }
            if self.inventario.is_some() {
                ui.menu_button("Soporte", |ui| {
                    if boton(ui, true, "link", "Fabricante del equipo", "Abre el sitio oficial de soporte del fabricante.", false) {
                        let url = soporte(self.inventario.as_ref().unwrap()); let _ = sistema::abrir_ruta(url); ui.close();
                    }
                    if boton(ui, true, "link", "Administrador de dispositivos", "Abre la herramienta de Windows para consultar incidencias.", false) {
                        if let Ok(ruta) = sistema::archivo_sistema("devmgmt.msc") { let _ = sistema::abrir_ruta(ruta); }
                        ui.close();
                    }
                }).response.on_hover_text("Abre las fuentes oficiales y las herramientas de diagnóstico de Windows.");
            }
        });
    }

    fn residuos(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.heading("Residuos de hardware");
        ui.label(
            "Marca los dispositivos que ya retiraste y los nombres de red que quieras corregir.",
        );
        let libre = self.trabajo.is_none() && self.confirmacion.is_none();
        self.tabla_residuos(ui, libre, (ui.available_height() - 70.0).max(100.0));
        ui.horizontal_wrapped(|ui| {
            if boton(
                ui,
                libre,
                "refresh",
                "Reanalizar",
                "Actualiza el inventario y vuelve a comprobar las referencias.",
                false,
            ) {
                self.buscar_residuos(ctx);
            }
            if boton(
                ui,
                self.informe.is_some(),
                "folder",
                "Ver informe",
                "Abre el resultado de la limpieza y la carpeta de respaldos.",
                false,
            ) {
                if let Some(ruta) = &self.informe {
                    let _ = sistema::abrir_ruta(ruta);
                }
            }
            if boton(
                ui,
                libre && self.administrador && !self.seleccion_residuos.is_empty(),
                "clean",
                "Limpiar selección",
                "Confirma los cambios marcados y respalda los paquetes que se retiren.",
                true,
            ) {
                self.confirmacion = Some(Confirmar::Limpiar);
            }
        });
    }

    fn tabla_residuos(&mut self, ui: &mut Ui, libre: bool, altura: f32) {
        let Some(plan) = &self.plan else {
            ui.label("Los resultados del análisis aparecerán aquí.");
            return;
        };
        for aviso in &plan.avisos {
            ui.label(RichText::new(aviso).color(TENUE));
        }
        if plan.elementos.is_empty() {
            ui.label("No hay elementos que cumplan las condiciones de limpieza.");
            return;
        }
        ui.horizontal(|ui| {
            if boton(
                ui,
                libre,
                "select",
                "Seleccionar todo",
                "Marca todos los elementos que admiten limpieza.",
                false,
            ) {
                self.seleccion_residuos = plan
                    .elementos
                    .iter()
                    .filter(|r| r.tipo != Tipo::Protegido)
                    .map(|r| r.id.clone())
                    .collect();
            }
            if boton(
                ui,
                libre,
                "close",
                "Quitar selección",
                "Desmarca todos los elementos.",
                false,
            ) {
                self.seleccion_residuos.clear();
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("residuos")
            .max_height(altura)
            .show(ui, |ui| {
                for r in &plan.elementos {
                    ui.horizontal_wrapped(|ui| {
                        let mut marcado = self.seleccion_residuos.contains(&r.id);
                        if ui
                            .add_enabled(
                                libre && r.tipo != Tipo::Protegido,
                                egui::Checkbox::new(&mut marcado, &r.nombre),
                            )
                            .on_hover_text(&r.detalle)
                            .changed()
                        {
                            if marcado {
                                self.seleccion_residuos.insert(r.id.clone());
                            } else {
                                self.seleccion_residuos.remove(&r.id);
                            }
                        }
                        ui.label(RichText::new(&r.detalle).color(TENUE));
                    });
                }
            });
    }

    fn mostrar_plan_recuperacion(
        &self,
        ui: &mut Ui,
        plan: &recuperacion::Plan,
        indice: &mut usize,
    ) -> egui::Id {
        ui.strong(&plan.dispositivo.nombre);
        ui.label(format!(
            "Versión activa · {} ({})",
            plan.dispositivo
                .version_instalada
                .as_deref()
                .unwrap_or("por confirmar"),
            plan.dispositivo.inf.as_deref().unwrap_or("—")
        ));
        ui.label(match plan.respaldo {
            Respaldo::Confirmado => "Windows confirmó un respaldo de reversión.",
            Respaldo::Ausente => "Windows no tiene un respaldo de reversión para este dispositivo.",
            Respaldo::SinVerificar => {
                "PointPC no pudo verificar un respaldo de reversión de Windows."
            }
        });
        if plan.opciones.is_empty() {
            return ui
                .label("Windows no mostró versiones que se puedan aplicar desde esta vista.")
                .id;
        }
        ui.separator();
        ui.strong("Versiones disponibles en el almacén de Windows");
        egui::ScrollArea::vertical()
            .max_height(165.0)
            .show(ui, |ui| {
                for (i, o) in plan.opciones.iter().enumerate() {
                    let origen = if o.respaldo {
                        "Respaldo de Windows"
                    } else {
                        "Paquete compatible"
                    };
                    ui.radio_value(indice, i, format!("{} ({}) · {origen}", o.version, o.inf));
                }
            });
        if let Some(opcion) = plan.opciones.get(*indice) {
            let actual = plan.dispositivo.version_instalada.as_deref().unwrap_or("—");
            ui.label(
                RichText::new(format!(
                    "Cambio propuesto · de {actual} a {}",
                    opcion.version
                ))
                .strong(),
            );
            if opcion.respaldo {
                ui.label("Windows puede retirar el paquete sustituido si ningún otro dispositivo lo usa.");
            }
        }
        if !self.administrador {
            ui.label(RichText::new("Vista de solo lectura. Windows pide permiso de administrador para aplicar una versión.").color(TENUE));
        }
        ui.label(RichText::new("El adaptador puede desconectarse durante el cambio. Windows indicará si hace falta reiniciar.").color(TENUE)).id
    }

    fn mostrar_actualizaciones(&mut self, ctx: &egui::Context) {
        egui::Window::new("Actualizaciones de PointPC")
            .open(&mut self.ver_actualizaciones)
            .default_width(455.0)
            .show(ctx, |ui| {
                ui.label(format!("Tu versión · {}", actualizacion::etiqueta_actual()));
                match &self.actualizacion {
                    EstadoActualizacion::Pendiente => {}
                    EstadoActualizacion::Consultando(_) => {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().color(ACENTO));
                            ui.label("Buscando la última versión publicada…");
                        });
                    }
                    EstadoActualizacion::AlDia => {
                        ui.label("Ya tienes la última versión publicada.");
                    }
                    EstadoActualizacion::SinPublicacion => {
                        ui.label("Todavía no hay una versión pública disponible en GitHub.");
                    }
                    EstadoActualizacion::Error => {
                        ui.label("No pudimos comprobar la última versión. Puedes reintentar.");
                    }
                    EstadoActualizacion::Disponible(p) => {
                        ui.heading(format!("PointPC {} está disponible", p.etiqueta));
                        ui.label("Descarga el ZIP, extráelo y abre el nuevo PointPC.exe.");
                        if boton(
                            ui,
                            true,
                            "download",
                            "Descargar ZIP",
                            "Abre la descarga oficial de esta versión en tu navegador.",
                            true,
                        ) && let Err(error) = sistema::abrir_ruta(&p.descarga)
                        {
                            self.mensaje = format!("No se pudo abrir la descarga. {error}");
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.hyperlink_to("Notas de la versión", &p.notas);
                            ui.hyperlink_to("Huellas SHA-256", &p.huellas);
                        });
                        return;
                    }
                }
                if boton(
                    ui,
                    !matches!(self.actualizacion, EstadoActualizacion::Consultando(_)),
                    "refresh",
                    "Volver a consultar",
                    "Comprueba de nuevo la última publicación oficial.",
                    false,
                ) {
                    self.actualizacion.consultar(ctx);
                }
            });
    }

    fn dialogos(&mut self, ctx: &egui::Context) {
        if let Some(reporte) = &self.reporte_abierto {
            let mut abierto = true;
            let mut enviar = false;
            let mut mostrar_pendiente = false;
            let otro_pendiente = self
                .reportes
                .pendiente()
                .filter(|p| p.identificador() != reporte.identificador());
            egui::Window::new("Vista previa del reporte")
                .open(&mut abierto)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(530.0)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("Revisa los datos que recibirá el equipo de PointPC. El reporte es privado y puedes enviarlo sin cuenta.");
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical().max_height(270.0).show(ui, |ui| {
                        egui::Grid::new("datos_reporte").spacing([16.0, 7.0]).striped(true).show(ui, |ui| {
                            for (etiqueta, valor) in reporte.datos() {
                                ui.label(RichText::new(etiqueta).color(TENUE));
                                ui.label(valor);
                                ui.end_row();
                            }
                        });
                    });
                    ui.add_space(8.0);
                    if let Some(referencia) = reporte.referencia() {
                        ui.strong("Reporte recibido. Gracias por ayudarnos.");
                        ui.add(egui::Label::new(RichText::new(referencia).monospace()).selectable(true))
                            .on_hover_text("Número de referencia del reporte.");
                    } else if self.envio_reporte.is_some() {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().color(ACENTO));
                            ui.label("Enviando reporte…");
                        });
                    } else if let Some(error) = self.error_envio_reporte {
                        ui.label(error);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if otro_pendiente.is_some() {
                            mostrar_pendiente = boton(ui, true, "report", "Ver reporte pendiente", "Abre el reporte que quedó guardado antes de completar el envío.", true);
                        } else if reporte.referencia().is_none() {
                            let reintentar = self.reportes.pendiente().is_some();
                            enviar = boton(ui, self.envio_reporte.is_none(), "report", if reintentar { "Reintentar envío" } else { "Enviar reporte" },
                                "Envía este resumen en privado al equipo de PointPC. No requiere una cuenta.", true);
                        }
                        if boton(ui, true, "select", "Copiar reporte", "Copia el título y el resumen para compartirlos por otro medio.", false) {
                            ctx.copy_text(format!("{}\n\n{}", reporte.titulo(), reporte.texto()));
                            self.mensaje = "Reporte copiado.".into();
                        }
                    });
                    ui.collapsing("Opciones avanzadas", |ui| {
                        if boton(ui, true, "link", "Abrir en GitHub", "Abre un Issue prellenado. GitHub requiere iniciar sesión y los Issues publicados son públicos.", false)
                            && sistema::abrir_ruta(reporte.enlace().as_str()).is_err()
                        {
                            self.mensaje = "Windows no pudo abrir GitHub. Puedes copiar el reporte.".into();
                        }
                    });
                });
            if mostrar_pendiente {
                self.reporte_abierto = otro_pendiente.cloned();
            } else if enviar {
                self.enviar_reporte(ctx);
            } else if !abierto {
                self.reporte_abierto = None;
            }
        }
        if self.ver_actualizaciones {
            self.mostrar_actualizaciones(ctx);
        }
        if self.mostrar_guia {
            egui::Window::new("Manual de PointPC")
                .open(&mut self.mostrar_guia)
                .default_width(630.0)
                .max_height(590.0)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if let Some(guia) = &self.guia {
                            for seccion in guia {
                                ui.collapsing(&seccion.titulo, |ui| {
                                    for p in &seccion.parrafos {
                                        ui.label(p);
                                    }
                                });
                            }
                        }
                        ui.hyperlink_to("Sitio oficial y descargas", sistema::SITIO);
                    })
                });
        }
        if self.ver_origen {
            egui::Window::new("Verificar PointPC")
                .open(&mut self.ver_origen)
                .default_width(545.0)
                .show(ctx, |ui| {
                    ui.label(format!("{TITULO} · {}", actualizacion::etiqueta_actual()));
                    if let Ok(exe) = std::env::current_exe() {
                        ui.label(match sistema::firma(&exe) {
                            Ok(firma) => format!("Firma comprobada por Windows · {firma}"),
                            Err(_) => {
                                "Este archivo no tiene una firma de editor reconocida por Windows."
                                    .into()
                            }
                        });
                        if let Ok(sha) = paquetes::sha256(&exe) {
                            ui.label("Compara el SHA-256 con el publicado en el sitio oficial.");
                            ui.monospace(&sha);
                            if boton(
                                ui,
                                true,
                                "select",
                                "Copiar SHA-256",
                                "Copia la huella digital de este ejecutable.",
                                false,
                            ) {
                                ctx.copy_text(sha);
                            }
                        }
                    }
                    ui.hyperlink_to("eliezermolina.org/recursos/point-pc", sistema::SITIO);
                });
        }
        let Some(accion) = self.confirmacion.clone() else {
            return;
        };
        let preparar = match &accion {
            Confirmar::Descarga(ps) => ps.clone(),
            Confirmar::Optimizar => self.paquetes_seleccionados(),
            _ => Vec::new(),
        };
        let titulo = match &accion {
            Confirmar::Descarga(_) => "Términos de los proveedores",
            Confirmar::Instalar => "Autorizar instalación",
            Confirmar::Optimizar => "Aplicar el plan de optimización",
            Confirmar::Limpiar => "Limpiar residuos seleccionados",
            Confirmar::Recuperar(_, _) => "Vista previa de recuperación",
            Confirmar::Reinstalar => "Reinstalar controladores seleccionados",
        };
        let mut aprobar = false;
        let mut cancelar = false;
        let mut opcion_recuperacion = match &accion {
            Confirmar::Recuperar(_, i) => *i,
            _ => 0,
        };
        let respuesta = egui::Modal::new(egui::Id::new("confirmar")).show(ctx, |ui| {
            ui.set_width(515.0);
            ui.heading(titulo);
            match &accion {
                Confirmar::Instalar => ui.label("Windows aplicará los paquetes preparados a los dispositivos compatibles. PointPC comprobará el estado al terminar.").id,
                Confirmar::Optimizar => ui.label(format!("{} controladores seleccionados y {} cambios de limpieza. PointPC aplicará el plan revisado.",
                    self.seleccion.iter().filter(|id| self.propuestas.contains_key(*id)).count(), self.seleccion_residuos.len())).id,
                Confirmar::Limpiar => ui.label(format!("PointPC volverá a comprobar los {} elementos seleccionados y guardará respaldo de los paquetes retirados.", self.seleccion_residuos.len())).id,
                Confirmar::Recuperar(plan, _) => self.mostrar_plan_recuperacion(ui, plan, &mut opcion_recuperacion),
                Confirmar::Reinstalar => ui.label("Windows volverá a aplicar los paquetes de los dispositivos seleccionados que conserva en su almacén.").id,
                Confirmar::Descarga(_) => ui.label("Revisa los términos. El botón de confirmación acepta los términos de estos paquetes y comienza la descarga.").id,
            };
            let licencias: Vec<_> = preparar.iter().filter(|p| p.objetivos[0].oferta.licencia.is_some()).collect();
            if !licencias.is_empty() {
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for p in &licencias {
                        ui.collapsing(p.titulo(), |ui| {
                            let oferta = &p.objetivos[0].oferta;
                            ui.hyperlink_to("Ver ficha oficial", &oferta.ficha);
                            ui.label(oferta.licencia.as_deref().unwrap_or_default());
                        });
                    }
                });
            }
            ui.horizontal(|ui| {
                cancelar = boton(ui, true, "close", "Cancelar", "Vuelve al resumen sin aplicar cambios.", false);
                let (texto, permitido) = if let Confirmar::Recuperar(plan, _) = &accion {
                    ("Aplicar esta versión", self.administrador && !self.reinicio && plan.opciones.get(opcion_recuperacion).is_some())
                } else if !licencias.is_empty() { ("Aceptar términos y continuar", true) } else { ("Confirmar", true) };
                aprobar = boton(ui, permitido, "select", texto, "Autoriza únicamente la selección mostrada.", true);
            });
        });
        if cancelar || respuesta.should_close() {
            self.confirmacion = None;
        } else if !aprobar {
            if let Some(Confirmar::Recuperar(_, indice)) = &mut self.confirmacion {
                *indice = opcion_recuperacion;
            }
        }
        if !aprobar {
            return;
        }
        self.confirmacion = None;
        match accion {
            Confirmar::Descarga(_) => self.descargar(ctx, preparar, true),
            Confirmar::Instalar => self.instalar(ctx),
            Confirmar::Optimizar => {
                self.aplicar_optimizacion = true;
                self.descargar(ctx, preparar, true);
            }
            Confirmar::Limpiar => self.limpiar(ctx),
            Confirmar::Recuperar(plan, _) => {
                let Some(opcion) = plan.opciones.get(opcion_recuperacion).cloned() else {
                    return;
                };
                let ruta = self.ruta_historial.clone();
                self.iniciar(Fase::Recuperacion, ctx, move |_, _| {
                    let reinicio = mantenimiento::recuperar(&plan, &opcion)?;
                    let inv = inventario::revisar(false)?;
                    let despues = inv
                        .dispositivos
                        .iter()
                        .find(|d| d.instancia == plan.dispositivo.instancia);
                    let verificado = despues.is_some_and(|d| {
                        d.version_instalada.as_deref() == Some(opcion.version.as_str())
                            && d.inf
                                .as_deref()
                                .is_some_and(|inf| inf.eq_ignore_ascii_case(&opcion.inf))
                    });
                    let aviso_version = (!reinicio && !verificado).then(|| {
                        "Windows no informó la versión elegida como activa después del cambio."
                            .to_owned()
                    });
                    let intento = Intento::observar(
                        &plan.dispositivo,
                        despues,
                        Some(&opcion.version),
                        reinicio,
                        aviso_version.as_deref(),
                    );
                    let aviso = ruta
                        .as_deref()
                        .and_then(|r| historial::guardar(r, std::slice::from_ref(&intento)).err())
                        .map(|e| format!("No se guardó el resultado de la recuperación. {e}"));
                    let avisos = [aviso_version, aviso]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>();
                    Ok(Terminado::Recuperacion(
                        intento,
                        inv,
                        (!avisos.is_empty()).then(|| avisos.join(" ")),
                    ))
                });
            }
            Confirmar::Reinstalar => {
                let ds: Vec<_> = self
                    .inventario
                    .iter()
                    .flat_map(|i| &i.dispositivos)
                    .filter(|d| {
                        self.seleccion.contains(&d.instancia) && mantenimiento::recuperable(d)
                    })
                    .cloned()
                    .collect();
                let ruta_historial = self.ruta_historial.clone();
                self.iniciar(Fase::Reinstalacion, ctx, move |tx, cancelar| {
                    let (estados, reinicio) =
                        mantenimiento::reinstalar(&ds, cancelar, |pct, texto| {
                            progreso(tx, "", pct, texto, 0, 1)
                        })?;
                    let inv = inventario::revisar(false);
                    let mut r = Instalacion {
                        reinicio,
                        ..Default::default()
                    };
                    for (id, estado) in estados {
                        let Some(antes) = ds.iter().find(|d| d.instancia == id) else {
                            continue;
                        };
                        let despues = inv
                            .as_ref()
                            .ok()
                            .and_then(|i| i.dispositivos.iter().find(|d| d.instancia == id));
                        let pendiente = estado.as_ref().is_ok_and(|r| *r);
                        let error = estado.err().map(|e| e.to_string()).or_else(|| {
                            inv.as_ref()
                                .err()
                                .map(|e| format!("No se pudo comprobar el dispositivo. {e}"))
                        });
                        let intento = Intento::observar(
                            antes,
                            despues,
                            antes.version_instalada.as_deref(),
                            pendiente,
                            error.as_deref(),
                        );
                        r.reinicio |= intento.reinicio;
                        r.dispositivos.push(intento);
                    }
                    r.guardar_historial(ruta_historial.as_deref());
                    Ok(Terminado::Instalacion(
                        vec![("reinstalacion".into(), Ok(r))],
                        inv.ok(),
                    ))
                });
            }
        }
    }
}

fn tarjeta(ui: &mut Ui, ico: &str, titulo: &str, descripcion: &str, principal: bool) -> bool {
    let ancho = ui.available_width();
    let marco = Frame::new()
        .fill(if principal {
            Color32::from_rgb(52, 22, 31)
        } else {
            TARJETA
        })
        .corner_radius(12)
        .inner_margin(19)
        .stroke(egui::Stroke::new(
            1.0_f32,
            if principal {
                ROJO
            } else {
                Color32::from_gray(63)
            },
        ));
    let respuesta = marco
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new((ancho - 41.0).max(100.0), 125.0));
            ui.add(icono(ico, 33.0));
            ui.label(RichText::new(titulo).size(21.0).strong());
            ui.label(RichText::new(descripcion).size(14.0).color(TENUE));
        })
        .response;
    ui.interact(respuesta.rect, ui.id().with(titulo), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(descripcion)
        .clicked()
}

fn soporte(inv: &Inventario) -> &'static str {
    let marca = inv
        .fabricante
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if marca.contains("blackview")
        && inv
            .modelo
            .as_deref()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .contains("mp200")
    {
        "https://support.blackview.hk/product/mp200i5-11400h"
    } else if marca.contains("blackview") {
        "https://support.blackview.hk/"
    } else if marca.contains("dell") {
        "https://www.dell.com/support/home/"
    } else if marca.contains("lenovo") {
        "https://pcsupport.lenovo.com/"
    } else if marca.contains("asus") {
        "https://www.asus.com/support/download-center/"
    } else if marca.contains("acer") {
        "https://www.acer.com/support/drivers-and-manuals"
    } else if marca == "hp" || marca.contains("hewlett") {
        "https://support.hp.com/drivers"
    } else {
        "https://www.catalog.update.microsoft.com/"
    }
}
