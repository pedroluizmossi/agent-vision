// Esconde o console extra no Windows em builds de release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod links;

use std::net::TcpStream;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tauri::{Emitter, RunEvent, WindowEvent};
use tokio::sync::oneshot;

/// O daemon roda dentro do app e termina junto com ele.
static EMBEDDED: AtomicBool = AtomicBool::new(false);
/// Último pedido de fechar que a UI ainda não respondeu.
static CLOSE_ASKED: Mutex<Option<Instant>> = Mutex::new(None);
/// Sem resposta da UI nesse tempo (webview travado), o segundo pedido fecha direto.
const CLOSE_GRACE: Duration = Duration::from_secs(3);
/// Folga, além de `AV_SERVICE_STOP_SECS`, para o daemon embutido terminar ao fechar o app.
/// Cobre o prazo das CLIs das tarefas (5 s) e o das conexões abertas (2 s) no `serve`.
const SHUTDOWN_EXTRA: Duration = Duration::from_secs(8);

/// O daemon embutido: o sinal de desligar o `serve` e o aviso de que ele terminou.
struct EmbeddedDaemon {
    stop: oneshot::Sender<()>,
    done: mpsc::Receiver<()>,
    wait: Duration,
}

static EMBEDDED_DAEMON: Mutex<Option<EmbeddedDaemon>> = Mutex::new(None);

/// Token mestre da API do daemon, lido (ou criado) no `setup` antes de o daemon embutido subir.
struct DaemonToken(String);

/// A UI pede o token para falar com o daemon (cabeçalho `Authorization` e subprotocolo dos
/// WebSockets). Só a janela do app chama comandos do Tauri.
#[tauri::command]
fn daemon_token(token: tauri::State<'_, DaemonToken>) -> String {
    token.0.clone()
}

/// Ao sair do app, desliga o daemon embutido pelo caminho normal do `serve`, que para os serviços
/// pelo grupo de processos (`SIGTERM`, `SIGKILL` depois do prazo). Sem isso, os processos dos
/// serviços ficariam órfãos. Espera no máximo o prazo de parada mais uma folga: um cliente que
/// segura uma conexão aberta não pode prender o fechamento.
fn stop_embedded_daemon() {
    let Some(daemon) = EMBEDDED_DAEMON.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    // O `serve` já terminou (falhou ao subir): não há o que parar.
    if daemon.stop.send(()).is_err() {
        return;
    }
    tracing::info!("parando o daemon embutido e os serviços");
    if daemon.done.recv_timeout(daemon.wait).is_err() {
        tracing::warn!("o daemon embutido não terminou em {:?}; fechando assim mesmo", daemon.wait);
    }
}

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
        .invoke_handler(tauri::generate_handler![links::open_url, close_ack, confirm_close, daemon_token])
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
        .setup(|app| {
            use tauri::Manager;
            let mut config = av_daemon::Config::from_env()?;
            // Síncrono, antes do daemon embutido: ele e a UI usam o mesmo token, sem corrida com o
            // `serve` criando o arquivo. Com um daemon já rodando, é o arquivo que ele criou.
            config.token = av_daemon::token::load_or_create(&config.db_path)?;
            app.manage(DaemonToken(config.token.clone()));
            // Se já há um daemon (ex.: `av daemon`), a UI só se conecta a ele.
            // Caso contrário sobe um embutido, que vive enquanto o app estiver aberto.
            if TcpStream::connect_timeout(&config.addr, Duration::from_millis(300)).is_ok() {
                tracing::info!(addr = %config.addr, "usando daemon existente");
            } else {
                EMBEDDED.store(true, Ordering::Relaxed);
                let (stop, stopped) = oneshot::channel();
                let (finished, done) = mpsc::channel();
                let wait = Duration::from_secs(config.service_stop_secs) + SHUTDOWN_EXTRA;
                *EMBEDDED_DAEMON.lock().unwrap_or_else(|e| e.into_inner()) = Some(EmbeddedDaemon { stop, done, wait });
                tauri::async_runtime::spawn(async move {
                    // Só desliga com o sinal; o `Sender` fica guardado até a saída do app.
                    let shutdown = async move {
                        if stopped.await.is_err() {
                            std::future::pending::<()>().await;
                        }
                    };
                    if let Err(e) = av_daemon::serve(config, shutdown).await {
                        tracing::error!("daemon embutido falhou: {e:#}");
                    }
                    let _ = finished.send(());
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("erro ao iniciar o agent-vision")
        .run(|_app, event| {
            if let RunEvent::Exit = event {
                stop_embedded_daemon();
            }
        });
}
