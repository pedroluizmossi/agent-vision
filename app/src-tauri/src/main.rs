// Esconde o console extra no Windows em builds de release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod links;
#[cfg(windows)]
mod wsl;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::{Emitter, RunEvent, WindowEvent};

/// O app subiu o daemon (embutido no Unix, no WSL no Windows), que termina junto com ele.
static EMBEDDED: AtomicBool = AtomicBool::new(false);
/// Controle do pedido de fechar pendente enquanto a UI decide se pede confirmação.
static CLOSE_GUARD: Mutex<CloseGuard> = Mutex::new(CloseGuard::new(CLOSE_GRACE));
/// Sem resposta da UI nesse tempo (webview travado), o segundo pedido fecha direto.
const CLOSE_GRACE: Duration = Duration::from_secs(3);
/// Folga, além de `AV_SERVICE_STOP_SECS`, para o daemon embutido terminar ao fechar o app.
/// Cobre o prazo das CLIs das tarefas (5 s) e o das conexões abertas (2 s) no `serve`.
const SHUTDOWN_EXTRA: Duration = Duration::from_secs(8);

/// Decide se um pedido de fechamento da janela deve ser interceptado para a UI confirmar.
/// Se a UI não confirmar recebimento (`ack`) dentro do prazo de graça, um segundo pedido fecha
/// direto para não prender o usuário com o webview travado.
struct CloseGuard {
    asked_at: Option<Instant>,
    grace: Duration,
}

impl CloseGuard {
    const fn new(grace: Duration) -> Self {
        Self { asked_at: None, grace }
    }

    /// Devolve `true` se deve interceptar e avisar a UI; `false` se deve deixar fechar direto.
    fn should_intercept(&mut self, now: Instant) -> bool {
        if self.asked_at.is_some_and(|at| now.saturating_duration_since(at) < self.grace) {
            return false;
        }
        self.asked_at = Some(now);
        true
    }

    /// A UI respondeu ao pedido: limpa o prazo para o próximo pedido voltar a perguntar.
    fn ack(&mut self) {
        self.asked_at = None;
    }
}

/// O daemon que o app subiu.
enum OwnDaemon {
    /// Unix: o `serve` no próprio processo; o sinal de desligar e o aviso de que ele terminou.
    #[cfg(unix)]
    Embedded { stop: tokio::sync::oneshot::Sender<()>, done: std::sync::mpsc::Receiver<()>, wait: Duration },
    /// Windows: `av daemon --exit-on-eof` no WSL, pelo `wsl.exe` ([`wsl`]).
    #[cfg(windows)]
    Wsl { child: std::process::Child, wait: Duration },
}

impl OwnDaemon {
    /// Desliga o daemon que o app subiu pelo caminho normal do `serve`, que para os serviços
    /// pelo grupo de processos (`SIGTERM`, `SIGKILL` depois do prazo). Sem isso, os processos dos
    /// serviços ficariam órfãos. Espera no máximo o prazo de parada mais uma folga: um cliente que
    /// segura uma conexão aberta não pode prender o fechamento.
    fn stop(self) {
        match self {
            #[cfg(unix)]
            OwnDaemon::Embedded { stop, done, wait } => {
                // O `serve` já terminou (falhou ao subir): não há o que parar.
                if stop.send(()).is_err() {
                    return;
                }
                tracing::info!("parando o daemon embutido e os serviços");
                if done.recv_timeout(wait).is_err() {
                    tracing::warn!("o daemon embutido não terminou em {wait:?}; fechando assim mesmo");
                }
            }
            #[cfg(windows)]
            OwnDaemon::Wsl { child, wait } => {
                tracing::info!("parando o daemon do WSL e os serviços");
                wsl::stop(child, wait);
            }
        }
    }
}

static OWN_DAEMON: Mutex<Option<OwnDaemon>> = Mutex::new(None);

/// Token mestre da API do daemon, lido (ou criado) no `setup` antes de o daemon embutido subir.
struct DaemonToken(String);

/// A UI pede o token para falar com o daemon (cabeçalho `Authorization` e subprotocolo dos
/// WebSockets). Só a janela do app chama comandos do Tauri.
#[tauri::command]
fn daemon_token(token: tauri::State<'_, DaemonToken>) -> String {
    token.0.clone()
}

/// A UI pergunta se o daemon é o que o app subiu (embutido no Unix, no WSL no Windows): as tarefas
/// dele param quando o app fecha, e a UI avisa antes da hora de fechar. O `setup` decide isso antes de
/// a janela carregar, então a resposta não muda durante a vida do app.
#[tauri::command]
fn daemon_embedded() -> bool {
    EMBEDDED.load(Ordering::Relaxed)
}

fn stop_own_daemon() {
    if let Some(daemon) = OWN_DAEMON.lock().unwrap_or_else(|e| e.into_inner()).take() {
        daemon.stop();
    }
}

/// Unix: usa um daemon já rodando (ex.: `av daemon`) ou sobe um embutido, que vive enquanto o app
/// estiver aberto. Devolve o token mestre.
#[cfg(unix)]
fn start_daemon(_app: &tauri::App) -> anyhow::Result<String> {
    use std::net::TcpStream;
    let mut config = av_daemon::Config::from_env()?;
    // Síncrono, antes do daemon embutido: ele e a UI usam o mesmo token, sem corrida com o
    // `serve` criando o arquivo. Com um daemon já rodando, é o arquivo que ele criou.
    config.token = av_daemon::token::load_or_create(&config.db_path)?;
    let token = config.token.clone();
    if TcpStream::connect_timeout(&config.addr, Duration::from_millis(300)).is_ok() {
        tracing::info!(addr = %config.addr, "usando daemon existente");
        return Ok(token);
    }
    EMBEDDED.store(true, Ordering::Relaxed);
    // Quem desliga o embutido é o app: `av daemon stop` deixaria a janela sem daemon.
    config.api_shutdown = false;
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let (finished, done) = std::sync::mpsc::channel();
    let wait = Duration::from_secs(config.service_stop_secs) + SHUTDOWN_EXTRA;
    *OWN_DAEMON.lock().unwrap_or_else(|e| e.into_inner()) = Some(OwnDaemon::Embedded { stop, done, wait });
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
    Ok(token)
}

/// Windows: o daemon roda no WSL2 ([`wsl`]). Sem o token (WSL ou `av` ausentes), a UI abre sem
/// daemon e o motivo fica no log.
#[cfg(windows)]
fn start_daemon(app: &tauri::App) -> anyhow::Result<String> {
    use tauri::Manager;
    let wsl = wsl::Wsl::from_env();
    let log = app.path().app_log_dir()?.join("daemon-wsl.log");
    let token = match wsl.token() {
        Ok(token) => token,
        Err(e) => {
            tracing::error!("{e:#}");
            if let Some(dir) = log.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&log, format!("{e:#}\n"));
            return Ok(String::new());
        }
    };
    if let Some(child) = wsl.start(&log)? {
        EMBEDDED.store(true, Ordering::Relaxed);
        let wait = Duration::from_secs(wsl::STOP_SECS) + SHUTDOWN_EXTRA;
        *OWN_DAEMON.lock().unwrap_or_else(|e| e.into_inner()) = Some(OwnDaemon::Wsl { child, wait });
    }
    Ok(token)
}

/// A UI recebeu o pedido de fechar: está viva, então o próximo pedido volta a perguntar.
#[tauri::command]
fn close_ack() {
    CLOSE_GUARD.lock().unwrap_or_else(|e| e.into_inner()).ack();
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
        .invoke_handler(tauri::generate_handler![links::open_url, close_ack, confirm_close, daemon_token, daemon_embedded])
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            if !CLOSE_GUARD.lock().unwrap_or_else(|e| e.into_inner()).should_intercept(Instant::now()) {
                return;
            }
            // A UI decide: rascunhos fora do armazenamento e tarefas do daemon embutido pedem confirmação.
            api.prevent_close();
            let embedded = EMBEDDED.load(Ordering::Relaxed);
            if let Err(e) = window.emit("av://close-requested", serde_json::json!({ "embedded": embedded })) {
                tracing::warn!("não deu para avisar a UI do fechamento: {e}");
            }
        })
        .setup(|app| {
            use tauri::Manager;
            let token = start_daemon(app)?;
            app.manage(DaemonToken(token));
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("erro ao iniciar o agent-vision")
        .run(|_app, event| {
            if let RunEvent::Exit = event {
                stop_own_daemon();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_guard_intercepta_e_libera_na_janela_de_graca() {
        let mut guard = CloseGuard::new(Duration::from_secs(3));
        let t0 = Instant::now();

        // Primeiro pedido: intercepta e pergunta à UI.
        assert!(guard.should_intercept(t0));
        // Segundo pedido sem ack dentro dos 3s (webview travado): deixa fechar direto.
        assert!(!guard.should_intercept(t0 + Duration::from_secs(1)));
        // Passado o prazo de graça, volta a interceptar.
        assert!(guard.should_intercept(t0 + Duration::from_secs(4)));
    }

    #[test]
    fn close_guard_ack_reseta_para_perguntar_novamente() {
        let mut guard = CloseGuard::new(Duration::from_secs(3));
        let t0 = Instant::now();

        assert!(guard.should_intercept(t0));
        guard.ack();
        assert!(guard.should_intercept(t0 + Duration::from_millis(200)));
    }

    #[cfg(unix)]
    #[test]
    fn stop_daemon_embutido_envia_sinal_e_aguarda_termino() {
        let (stop, mut stopped) = tokio::sync::oneshot::channel();
        let (finished, done) = std::sync::mpsc::channel();
        let daemon = OwnDaemon::Embedded { stop, done, wait: Duration::from_secs(1) };

        let handle = std::thread::spawn(move || daemon.stop());
        // Aguarda o sinal de desligar chegar e sinaliza término limpo.
        while stopped.try_recv().is_err() {
            std::thread::sleep(Duration::from_millis(5));
        }
        finished.send(()).unwrap();
        handle.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn stop_daemon_embutido_nao_trava_quando_ja_encerrou_ou_da_timeout() {
        // Caso 1: `serve` já terminou (receiver descartado) — retorna imediatamente.
        let (stop, stopped) = tokio::sync::oneshot::channel();
        drop(stopped);
        let (_finished, done) = std::sync::mpsc::channel();
        let start = Instant::now();
        OwnDaemon::Embedded { stop, done, wait: Duration::from_secs(5) }.stop();
        assert!(start.elapsed() < Duration::from_secs(1));

        // Caso 2: `serve` recebe o sinal mas não termina dentro do prazo — respeita o timeout.
        let (stop, _stopped) = tokio::sync::oneshot::channel();
        let (_finished, done) = std::sync::mpsc::channel();
        let start = Instant::now();
        OwnDaemon::Embedded { stop, done, wait: Duration::from_millis(50) }.stop();
        assert!(start.elapsed() >= Duration::from_millis(40));
        assert!(start.elapsed() < Duration::from_secs(1));
    }
}
