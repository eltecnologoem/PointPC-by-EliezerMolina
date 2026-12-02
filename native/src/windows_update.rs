use crate::{ofertas::Oferta, sistema::Resultado};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::{
    Win32::System::{
        Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
        UpdateAgent::{
            IDownloadCompletedCallback, IDownloadCompletedCallback_Impl,
            IDownloadCompletedCallbackArgs, IDownloadJob, IDownloadProgressChangedCallback,
            IDownloadProgressChangedCallback_Impl, IDownloadProgressChangedCallbackArgs,
            ISearchCompletedCallback, ISearchCompletedCallback_Impl, ISearchCompletedCallbackArgs,
            ISearchJob, ISearchResult, IUpdate, IUpdateCollection, IUpdateSearcher, IUpdateSession,
            IWindowsDriverUpdate, IWindowsDriverUpdate4, UpdateCollection, UpdateSession,
            orcSucceeded,
        },
        Variant::VARIANT,
    },
    core::{BSTR, HRESULT, IUnknown, Interface, Ref, Result, implement},
};

#[implement(
    ISearchCompletedCallback,
    IDownloadProgressChangedCallback,
    IDownloadCompletedCallback
)]
struct Notificar;

impl ISearchCompletedCallback_Impl for Notificar_Impl {
    fn Invoke(&self, _: Ref<ISearchJob>, _: Ref<ISearchCompletedCallbackArgs>) -> Result<()> {
        Ok(())
    }
}

impl IDownloadProgressChangedCallback_Impl for Notificar_Impl {
    fn Invoke(
        &self,
        _: Ref<IDownloadJob>,
        _: Ref<IDownloadProgressChangedCallbackArgs>,
    ) -> Result<()> {
        Ok(())
    }
}

impl IDownloadCompletedCallback_Impl for Notificar_Impl {
    fn Invoke(&self, _: Ref<IDownloadJob>, _: Ref<IDownloadCompletedCallbackArgs>) -> Result<()> {
        Ok(())
    }
}

// COM debe cerrarse en el mismo hilo y después de soltar todas sus interfaces.
struct SesionCom;

impl SesionCom {
    fn abrir() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for SesionCom {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub struct Busqueda {
    pub ofertas: Vec<Oferta>,
    pub aviso: Option<String>,
}

pub fn buscar_cancelable(en_linea: bool, cancelar: &AtomicBool) -> Result<Busqueda> {
    let _com = SesionCom::abrir()?;
    // Las interfaces sin inicializar y sus argumentos se construyen dentro de la sesión COM.
    unsafe {
        let sesion = sesion()?;
        let buscador = sesion.CreateUpdateSearcher()?;
        buscador.SetOnline(en_linea.into())?;
        let resultado = buscar_con(
            &buscador,
            "IsInstalled=0 and Type='Driver' and IsHidden=0",
            cancelar,
        )?;
        let actualizaciones = resultado.Updates()?;
        let mut ofertas = Vec::new();
        let mut omitidas = 0;
        for indice in 0..actualizaciones.Count()? {
            let actualizacion = actualizaciones.get_Item(indice)?;
            match convertir(&actualizacion) {
                Ok(Some(oferta)) => ofertas.push(oferta),
                Ok(None) => {}
                Err(_) => omitidas += 1,
            }
        }
        let aviso = if resultado.ResultCode()? != orcSucceeded {
            Some("Windows Update devolvió resultados parciales.".into())
        } else if omitidas != 0 {
            Some(format!(
                "Windows Update devolvió {omitidas} entradas de controlador incompletas."
            ))
        } else {
            None
        };
        Ok(Busqueda { ofertas, aviso })
    }
}

unsafe fn sesion() -> Result<IUpdateSession> {
    unsafe {
        let sesion: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_ALL)?;
        sesion.SetClientApplicationID(&BSTR::from("PointPC by EliezerMolina"))?;
        Ok(sesion)
    }
}

unsafe fn buscar_con(
    buscador: &IUpdateSearcher,
    consulta: &str,
    cancelar: &AtomicBool,
) -> Result<ISearchResult> {
    unsafe {
        let notificar: ISearchCompletedCallback = Notificar.into();
        let job = buscador.BeginSearch(
            &BSTR::from(consulta),
            &notificar.cast::<IUnknown>()?,
            &VARIANT::default(),
        )?;
        let limite = Instant::now() + Duration::from_secs(150);
        let cancelada = || {
            windows::core::Error::new(
                HRESULT(0x800704c7u32 as i32),
                "Búsqueda cancelada o vencida",
            )
        };
        let mut abortada = None;
        while job.IsCompleted()?.0 == 0 {
            if abortada.is_some_and(|hasta| Instant::now() > hasta) {
                return Err(cancelada());
            }
            if abortada.is_none() && (cancelar.load(Ordering::Relaxed) || Instant::now() > limite) {
                job.RequestAbort()?;
                abortada = Some(Instant::now() + Duration::from_secs(10));
            }
            std::thread::sleep(Duration::from_millis(125));
        }
        let resultado = buscador.EndSearch(&job);
        let _ = job.CleanUp();
        if abortada.is_some() {
            return Err(cancelada());
        }
        resultado
    }
}

pub fn guid_valido(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

pub fn descargar(
    oferta: &Oferta,
    destino: &Path,
    aceptar: bool,
    cancelar: &AtomicBool,
    mut avance: impl FnMut(u8),
) -> Resultado<()> {
    let (id, revision) = oferta
        .clave
        .strip_prefix("wu-")
        .and_then(|s| s.rsplit_once('-'))
        .filter(|(id, _)| guid_valido(id))
        .ok_or("Identidad de Windows Update inválida.")?;
    let revision = revision.parse::<u32>()?;
    let _com = SesionCom::abrir()?;
    unsafe {
        let sesion = sesion()?;
        let buscador = sesion.CreateUpdateSearcher()?;
        buscador.SetOnline(false.into())?;
        let resultado = buscar_con(
            &buscador,
            &format!("UpdateID='{id}' and RevisionNumber={revision} and Type='Driver'"),
            cancelar,
        )?;
        let lista = resultado.Updates()?;
        if lista.Count()? != 1 {
            return Err("Windows Update ya no ofrece la misma revisión. Vuelve a buscar.".into());
        }
        let update = lista.get_Item(0)?;
        if update.EulaAccepted()?.0 == 0 {
            let licencia = update.EulaText()?.to_string();
            if !aceptar || oferta.licencia.as_deref() != Some(licencia.as_str()) {
                return Err("Los términos cambiaron o falta aceptarlos. Vuelve a buscar.".into());
            }
            update.AcceptEula()?;
        }
        if update.IsDownloaded()?.0 == 0 {
            let grupo: IUpdateCollection = CoCreateInstance(&UpdateCollection, None, CLSCTX_ALL)?;
            grupo.Add(&update)?;
            let dl = sesion.CreateUpdateDownloader()?;
            dl.SetUpdates(&grupo)?;
            let progreso: IDownloadProgressChangedCallback = Notificar.into();
            let finalizado: IDownloadCompletedCallback = Notificar.into();
            let job = dl.BeginDownload(
                &progreso.cast::<IUnknown>()?,
                &finalizado.cast::<IUnknown>()?,
                &VARIANT::default(),
            )?;
            let limite = Instant::now() + Duration::from_secs(900);
            let mut previo = 0;
            let mut abortada = None;
            while job.IsCompleted()?.0 == 0 {
                if abortada.is_some_and(|hasta| Instant::now() > hasta) {
                    return Err("Descarga cancelada o vencida.".into());
                }
                if abortada.is_none()
                    && (cancelar.load(Ordering::Relaxed) || Instant::now() > limite)
                {
                    job.RequestAbort()?;
                    abortada = Some(Instant::now() + Duration::from_secs(10));
                }
                if let Ok(pct) = job.GetProgress().and_then(|p| p.PercentComplete()) {
                    let pct = pct.clamp(0, 100) as u8;
                    if pct != previo {
                        avance(pct);
                        previo = pct;
                    }
                }
                std::thread::sleep(Duration::from_millis(125));
            }
            let resultado = dl.EndDownload(&job);
            let _ = job.CleanUp();
            if abortada.is_some() {
                return Err("Descarga cancelada o vencida.".into());
            }
            let detalle = resultado?.GetUpdateResult(0)?;
            if detalle.ResultCode()? != orcSucceeded || update.IsDownloaded()?.0 == 0 {
                return Err(format!(
                    "Windows Update no descargó el paquete (0x{:08X}).",
                    detalle.HResult()? as u32
                )
                .into());
            }
        }
        copiar(&update, destino, 0)?;
        avance(100);
    }
    Ok(())
}

unsafe fn copiar(update: &IUpdate, destino: &Path, profundidad: u8) -> Resultado<()> {
    if profundidad > 5 {
        return Err("El paquete de Windows Update excede la profundidad prevista.".into());
    }
    unsafe {
        let sub = update.BundledUpdates()?;
        if sub.Count()? == 0 {
            let ruta = destino.to_str().ok_or("Ruta de caché inválida.")?;
            update.CopyFromCache(&BSTR::from(ruta), true.into())?;
        } else {
            for i in 0..sub.Count()? {
                let hija = destino.join(format!("parte-{i}"));
                fs::create_dir(&hija)?;
                copiar(&sub.get_Item(i)?, &hija, profundidad + 1)?;
            }
        }
    }
    Ok(())
}

unsafe fn convertir(actualizacion: &IUpdate) -> Result<Option<Oferta>> {
    unsafe {
        let titulo = actualizacion.Title()?.to_string();
        let controlador = actualizacion.cast::<IWindowsDriverUpdate>()?;
        let clase = controlador.DriverClass()?.to_string();
        if crate::ofertas::contenido_critico(&clase, &titulo) {
            return Ok(None);
        }
        let id_hardware = controlador.DriverHardwareID()?.to_string();
        let mut ids = vec![id_hardware];
        if let Ok(ext) = actualizacion.cast::<IWindowsDriverUpdate4>() {
            if let Ok(entradas) = ext.WindowsDriverUpdateEntries() {
                for index in 0..entradas.Count()? {
                    let entrada = entradas.get_Item(index)?;
                    if !crate::ofertas::contenido_critico(&entrada.DriverClass()?.to_string(), "") {
                        ids.push(entrada.DriverHardwareID()?.to_string());
                    }
                }
            }
        }
        ids.retain(|id| !id.is_empty());
        ids.sort_unstable_by_key(|id| id.to_ascii_uppercase());
        ids.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        if ids.is_empty() {
            return Ok(None);
        }
        let identidad = actualizacion.Identity()?;
        let id = identidad.UpdateID()?.to_string();
        let revision = identidad.RevisionNumber()?;
        Ok(Some(Oferta {
            licencia: if actualizacion.EulaAccepted()?.0 == 0 {
                Some(actualizacion.EulaText()?.to_string())
            } else {
                None
            },
            clave: format!("wu-{id}-{revision}"),
            version: crate::ofertas::version_del_titulo(&titulo).map(str::to_owned),
            titulo,
            fuente: "Windows Update",
            ids,
            ficha: format!(
                "https://www.catalog.update.microsoft.com/ScopedViewInline.aspx?updateid={id}"
            ),
        }))
    }
}
