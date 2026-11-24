// Esconde o console extra no Windows em builds de release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod links;
mod sessions;

use std::net::TcpStream;
use std::time::Duration;

fn main() {
    // WebKitGTK + Wayland (principalmente com NVIDIA) derruba a janela com
    // "Error 71 (Protocol error) dispatching to Wayland display" quando usa o
    // renderizador DMA-BUF. Desliga por padrão; quem quiser pode sobrescrever.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: início do main, antes de qualquer outra thread existir.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(sessions::SessionFiles::default())
        .invoke_handler(tauri::generate_handler![
            sessions::list_sessions,
            sessions::read_session_conversation,
            links::open_url
        ])
        .setup(|_app| {
            let config = av_daemon::Config::from_env()?;
            // Se já há um daemon (ex.: `av daemon`), a UI só se conecta a ele.
            // Caso contrário sobe um embutido, que vive enquanto o app estiver aberto.
            if TcpStream::connect_timeout(&config.addr, Duration::from_millis(300)).is_ok() {
                tracing::info!(addr = %config.addr, "usando daemon existente");
            } else {
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = av_daemon::serve(config, std::future::pending()).await {
                        tracing::error!("daemon embutido falhou: {e:#}");
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o agent-vision");
}
