// Esconde o console extra no Windows em builds de release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod links;

use std::net::TcpStream;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::{Emitter, WindowEvent};

/// O daemon roda dentro do app e termina junto com ele.
static EMBEDDED: AtomicBool = AtomicBool::new(false);
/// Último pedido de fechar que a UI ainda não respondeu.
static CLOSE_ASKED: Mutex<Option<Instant>> = Mutex::new(None);
/// Sem resposta da UI nesse tempo (webview travado), o segundo pedido fecha direto.
const CLOSE_GRACE: Duration = Duration::from_secs(3);

/// A UI recebeu o pedido de fechar: está viva, então o próximo pedido volta a perguntar.
#[tauri::command]
fn close_ack() {
    *CLOSE_ASKED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// A UI confirmou: não há o que perder, ou o usuário escolheu fechar mesmo assim.
#[tauri::command]
fn confirm_close(window: tauri::Window) -> Result<(), String> {
    window.destroy().map_err(|e| e.to_string())
}

/// WebKitGTK + Wayland derruba a janela com "Error 71 (Protocol error) dispatching to Wayland
/// display" quando o renderizador DMA-BUF esbarra na sincronização explícita do driver NVIDIA.
/// Com NVIDIA, desliga só a sincronização explícita e mantém o DMA-BUF (sem ele a janela parece
/// presa em ~60 quadros num monitor de 240 Hz). Nos outros drivers,
/// desliga o DMA-BUF como antes. O que o usuário já definiu no ambiente vale.
#[cfg(target_os = "linux")]
fn webkit_render_defaults() {
    let set_default = |key: &str| {
        if std::env::var_os(key).is_none() {
            // SAFETY: início do main, antes de qualquer outra thread existir.
            unsafe { std::env::set_var(key, "1") };
        }
    };
    if std::path::Path::new("/proc/driver/nvidia/version").exists() {
        set_default("__NV_DISABLE_EXPLICIT_SYNC");
    } else {
        set_default("WEBKIT_DISABLE_DMABUF_RENDERER");
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    webkit_render_defaults();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![links::open_url, close_ack, confirm_close])
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            let mut asked = CLOSE_ASKED.lock().unwrap_or_else(|e| e.into_inner());
            if asked.is_some_and(|at| at.elapsed() < CLOSE_GRACE) {
                return;
            }
            // A UI decide: rascunhos fora do armazenamento e tarefas do daemon embutido pedem confirmação.
            api.prevent_close();
            *asked = Some(Instant::now());
            let embedded = EMBEDDED.load(Ordering::Relaxed);
            if let Err(e) = window.emit("av://close-requested", serde_json::json!({ "embedded": embedded })) {
                tracing::warn!("não deu para avisar a UI do fechamento: {e}");
            }
        })
        .setup(|_app| {
            let config = av_daemon::Config::from_env()?;
            // Se já há um daemon (ex.: `av daemon`), a UI só se conecta a ele.
            // Caso contrário sobe um embutido, que vive enquanto o app estiver aberto.
            if TcpStream::connect_timeout(&config.addr, Duration::from_millis(300)).is_ok() {
                tracing::info!(addr = %config.addr, "usando daemon existente");
            } else {
                EMBEDDED.store(true, Ordering::Relaxed);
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
