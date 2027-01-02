//! A atualização pelo próprio app (ADR 0062), com o `tauri-plugin-updater`. Quem avisa da versão nova é o daemon
//! (`GET /api/update`); aqui se baixa e instala, e só a pedido da UI.
//!
//! - A assinatura e a versão assinada são conferidas pelo plugin ao baixar **e** ao instalar (`requireSignedVersion`).
//! - O pacote (até uns 210 MB) espera num arquivo temporário, e não na memória, porque pode ficar horas ali até as tarefas
//!   acabarem.
//! - O canal (ADR 0078) é relido a cada download, do mesmo arquivo que o daemon grava.
//! - As permissões do plugin não vão para a janela (`capabilities/`): a UI só alcança os três comandos daqui.
//! - No Windows o instalador fecha o app sozinho, e o executável do daemon é o mesmo: a UI pede ao daemon para parar antes
//!   (`updater.install`), e o embutido para aqui. Senão os arquivos ficariam em uso.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
#[cfg(target_os = "linux")]
use tauri::Manager;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// O pacote baixado, esperando a instalação.
#[derive(Default)]
pub struct Pending {
    ready: Mutex<Option<(Update, tempfile::NamedTempFile)>>,
    /// Um download ou uma instalação de cada vez.
    busy: tokio::sync::Mutex<()>,
}

/// Este app sabe se atualizar? Só o instalado por um dos pacotes; o compilado à mão, não.
#[derive(Serialize)]
pub struct Support {
    version: String,
    /// `appimage`, `deb`, `rpm`, `nsis` ou `msi`; nulo quando a pessoa precisa atualizar por fora.
    package: Option<&'static str>,
    /// A instalação pede a senha de administrador.
    asks_password: bool,
}

fn package(app: &AppHandle<impl tauri::Runtime>) -> Option<&'static str> {
    use tauri::utils::config::BundleType;
    match tauri::utils::platform::bundle_type()? {
        // Extraído ou rodado sem o AppImage: não há arquivo para trocar.
        #[cfg(target_os = "linux")]
        BundleType::AppImage => app.env().appimage.is_some().then_some("appimage"),
        BundleType::Deb => Some("deb"),
        BundleType::Rpm => Some("rpm"),
        BundleType::Nsis => Some("nsis"),
        BundleType::Msi => Some("msi"),
        _ => {
            let _ = app;
            None
        }
    }
}

#[tauri::command]
pub fn update_support(app: AppHandle<impl tauri::Runtime>) -> Support {
    let package = package(&app);
    Support {
        version: app.package_info().version.to_string(),
        package,
        asks_password: matches!(package, Some("deb" | "rpm")),
    }
}

#[derive(Clone, Serialize)]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
}

/// Baixa e confere a versão mais recente. Devolve qual é, ou nulo se não há nada mais novo que este app.
#[tauri::command]
pub async fn update_download(app: AppHandle<impl tauri::Runtime>, pending: State<'_, Pending>) -> Result<Option<String>, String> {
    let _one = pending.busy.try_lock().map_err(|_| "já há uma atualização em andamento".to_owned())?;
    // O beta só sai como AppImage e `-setup.exe`: um app instalado de outro jeito segue na estável.
    let channel = match package(&app) {
        None => return Err("este app não foi instalado por um pacote do agent-vision".into()),
        Some("appimage" | "nsis") => av_daemon::update::read_channel(&av_daemon::token::client_db_path()),
        Some(_) => av_core::update::UpdateChannel::Stable,
    };
    let Some(url) = av_core::update::manifest_url(channel) else { return Err("a atualização está desligada (AV_UPDATE_URL=0)".into()) };
    let url = url.parse().map_err(|_| "endereço de atualização inválido".to_owned())?;
    let handle = app.clone();
    let updater = app
        .updater_builder()
        .endpoints(vec![url])
        .map_err(|e| e.to_string())?
        .timeout(Duration::from_secs(30))
        // Só no Windows, logo antes de o instalador tomar o lugar do app.
        .on_before_exit(move || {
            crate::daemon::stop_embedded();
            handle.cleanup_before_exit();
        })
        .build()
        .map_err(|e| e.to_string())?;
    let Some(update) = updater.check().await.map_err(|e| e.to_string())? else { return Ok(None) };
    let downloaded = AtomicU64::new(0);
    let shown = AtomicU64::new(0);
    let bytes = update
        .download(
            |chunk, total| {
                let done = downloaded.fetch_add(chunk as u64, Ordering::Relaxed) + chunk as u64;
                // Um aviso por MB: a UI não precisa de um por pedaço.
                if done >> 20 != shown.swap(done >> 20, Ordering::Relaxed) || Some(done) == total {
                    let _ = app.emit("av://update-progress", Progress { downloaded: done, total });
                }
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    let file = tauri::async_runtime::spawn_blocking(move || -> std::io::Result<_> {
        let mut file = tempfile::Builder::new().prefix("agent-vision-update-").tempfile()?;
        std::io::Write::write_all(&mut file, &bytes)?;
        Ok(file)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("não deu para guardar o pacote: {e}"))?;
    let version = update.version.clone();
    *pending.ready.lock().unwrap_or_else(|e| e.into_inner()) = Some((update, file));
    Ok(Some(version))
}

/// Instala o que foi baixado e reabre o app. Com erro (senha cancelada, pasta sem permissão), o app segue aberto e o pacote,
/// guardado para tentar de novo.
#[tauri::command]
pub async fn update_install(app: AppHandle<impl tauri::Runtime>, pending: State<'_, Pending>) -> Result<(), String> {
    let _one = pending.busy.try_lock().map_err(|_| "já há uma atualização em andamento".to_owned())?;
    let taken = pending.ready.lock().unwrap_or_else(|e| e.into_inner()).take();
    let (update, file) = taken.ok_or_else(|| "nenhuma atualização foi baixada".to_owned())?;
    let (outcome, update, file) = tauri::async_runtime::spawn_blocking(move || {
        let outcome = std::fs::read(file.path()).map_err(|e| e.to_string()).and_then(|bytes| update.install(bytes).map_err(|e| e.to_string()));
        (outcome, update, file)
    })
    .await
    .map_err(|e| e.to_string())?;
    if let Err(reason) = outcome {
        *pending.ready.lock().unwrap_or_else(|e| e.into_inner()) = Some((update, file));
        // No Windows o daemon embutido já pode ter parado: sem ele a janela não serve para nada.
        #[cfg(windows)]
        if crate::daemon::embedded() {
            app.request_restart();
        }
        return Err(reason);
    }
    drop(file);
    tracing::info!("atualizado para a {}; reabrindo", update.version);
    // Passa pelo `RunEvent::Exit`, que para o daemon embutido antes de o app novo subir o dele.
    app.request_restart();
    Ok(())
}
