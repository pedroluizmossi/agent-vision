// Esconde o console extra no Windows em builds de release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
#[cfg(target_os = "linux")]
mod cef_poll;
#[cfg(target_os = "linux")]
mod helpers;
mod links;
mod logs;
mod look;
mod memory;
#[cfg(target_os = "linux")]
mod monitor;
mod renderer;
mod startup;
mod tray;
mod update;

use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::{Emitter, RunEvent, WindowEvent};

/// O app subiu o daemon embutido, que termina junto com ele.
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

/// O daemon que o app subiu: o `serve` no próprio processo, o sinal de desligar e o aviso de que ele
/// terminou.
struct OwnDaemon {
    stop: tokio::sync::oneshot::Sender<()>,
    done: std::sync::mpsc::Receiver<()>,
    wait: Duration,
}

impl OwnDaemon {
    /// Desliga o daemon que o app subiu pelo caminho normal do `serve`, que para os serviços e as CLIs
    /// das tarefas pela árvore de processos (no Unix, o grupo: `SIGTERM`, `SIGKILL` depois do prazo; no
    /// Windows, o Job Object). Sem isso, os processos dos serviços ficariam órfãos. Espera no máximo o
    /// prazo de parada mais uma folga: um cliente que segura uma conexão aberta não pode prender o
    /// fechamento.
    fn stop(self) {
        let OwnDaemon { stop, done, wait } = self;
        // O `serve` já terminou (falhou ao subir): não há o que parar.
        if stop.send(()).is_err() {
            return;
        }
        tracing::info!("parando o daemon embutido e os serviços");
        if done.recv_timeout(wait).is_err() {
            tracing::warn!("o daemon embutido não terminou em {wait:?}; fechando assim mesmo");
        }
    }
}

static OWN_DAEMON: Mutex<Option<OwnDaemon>> = Mutex::new(None);

/// Token mestre da API do daemon, lido (ou criado) antes de o daemon embutido subir.
struct DaemonToken(String);

/// A UI pede o token para falar com o daemon (cabeçalho `Authorization` e subprotocolo dos
/// WebSockets). Só a janela do app chama comandos do Tauri.
#[tauri::command]
fn daemon_token(token: tauri::State<'_, DaemonToken>) -> String {
    token.0.clone()
}

/// A UI pergunta se o daemon é o que o app subiu (o embutido): as tarefas dele param quando o app
/// fecha, e a UI avisa antes da hora de fechar. O `setup` decide isso antes de a janela carregar,
/// então a resposta não muda durante a vida do app.
#[tauri::command]
fn daemon_embedded() -> bool {
    EMBEDDED.load(Ordering::Relaxed)
}

fn stop_own_daemon() {
    if let Some(daemon) = OWN_DAEMON.lock().unwrap_or_else(|e| e.into_inner()).take() {
        daemon.stop();
    }
}

/// Lê a configuração do daemon e o token mestre. Fica fora do `setup`, onde um erro vira um panic do Tauri com o CEF
/// já no ar.
fn daemon_config() -> anyhow::Result<av_daemon::Config> {
    let mut config = av_daemon::Config::from_env()?;
    // Síncrono, antes do daemon embutido: ele e a UI usam o mesmo token, sem corrida com o
    // `serve` criando o arquivo. Com um daemon já rodando, é o arquivo que ele criou.
    config.token = av_daemon::token::load_or_create(&config.db_path)?;
    Ok(config)
}

/// Usa um daemon já rodando (ex.: `av daemon`) ou sobe um embutido, que vive enquanto o app estiver
/// aberto. Devolve o token mestre.
fn start_daemon(mut config: av_daemon::Config) -> String {
    use std::net::TcpStream;
    let token = config.token.clone();
    if TcpStream::connect_timeout(&config.addr, Duration::from_millis(300)).is_ok() {
        tracing::info!(addr = %config.addr, "usando daemon existente");
        return token;
    }
    EMBEDDED.store(true, Ordering::Relaxed);
    // Quem desliga o embutido é o app: `av daemon stop` deixaria a janela sem daemon.
    config.api_shutdown = false;
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let (finished, done) = std::sync::mpsc::channel();
    let wait = Duration::from_secs(config.service_stop_secs) + SHUTDOWN_EXTRA;
    *OWN_DAEMON.lock().unwrap_or_else(|e| e.into_inner()) = Some(OwnDaemon { stop, done, wait });
    // Pilha: o `serve` roda numa task do runtime do Tauri, nunca na thread principal (no Windows, 1 MiB).
    // O `spawn` guarda o futuro no heap, e as threads do tokio têm 2 MiB em todo sistema, como no Linux.
    // O `av` precisa de `/STACK` (`crates/cli/build.rs`) porque o `#[tokio::main]` roda o futuro do
    // `main`, com o `serve` dentro, na pilha da thread principal; aqui isso não acontece.
    tauri::async_runtime::spawn(async move {
        // Só desliga com o sinal; o `Sender` fica guardado até a saída do app.
        let shutdown = async move {
            if stopped.await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        if let Err(e) = av_daemon::serve(config, shutdown).await {
            startup::daemon_failed(&e);
        }
        let _ = finished.send(());
    });
    token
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

/// O daemon embutido ainda copia o banco antes de atender (troca de versão): a interface diz o que está esperando.
#[tauri::command]
fn daemon_preparing() -> bool {
    av_core::store::copying()
}

/// Pede à UI para fechar; ela confirma se há o que perder. `quit`: o "Sair" da bandeja, que não volta para ela.
/// Sem resposta ao pedido anterior (webview travado), fecha direto.
fn ask_to_close(app: &tauri::AppHandle, quit: bool) {
    use tauri::Manager;
    let Some(window) = app.get_window("main") else { return };
    if !CLOSE_GUARD.lock().unwrap_or_else(|e| e.into_inner()).should_intercept(Instant::now()) {
        let _ = window.destroy();
        return;
    }
    let embedded = EMBEDDED.load(Ordering::Relaxed);
    if let Err(e) = window.emit("av://close-requested", serde_json::json!({ "embedded": embedded, "quit": quit })) {
        tracing::warn!("não deu para avisar a UI do fechamento: {e}");
    }
}

/// Define `prgname` e `RESOURCE_NAME` antes do GTK4/X11 abrir a janela. O `tauri-runtime-cef` cria
/// o `GtkEventLoop` sem `application_id`, deixando `WM_CLASS` vazio e quebrando o vínculo com o
/// `.desktop` (`StartupWMClass=agent-vision-app`) em barras e docks no Hyprland/Wayland.
///
/// Antes, guarda o `RESOURCE_NAME` e o `GDK_BACKEND` (que o `tauri-runtime-cef` troca por `x11` ao subir) como
/// vieram: os terminais, serviços, agents e o editor que o daemon embutido abre recebem esses valores, e não o
/// `WM_CLASS` do app nem o X11 forçado (`av_core::process::restore_for_children`).
#[cfg(target_os = "linux")]
fn set_linux_app_id() {
    av_core::process::restore_for_children(
        ["RESOURCE_NAME", "GDK_BACKEND"].map(|key| (key.into(), std::env::var_os(key))).into(),
    );
    unsafe extern "C" {
        fn g_set_prgname(prgname: *const std::ffi::c_char);
        fn g_set_application_name(application_name: *const std::ffi::c_char);
    }
    if std::env::var_os("RESOURCE_NAME").is_none() {
        // SAFETY: início do main, antes de qualquer outra thread existir.
        unsafe { std::env::set_var("RESOURCE_NAME", "agent-vision-app") };
    }
    // SAFETY: strings estáticas terminadas em NUL, chamadas antes de o GTK iniciar.
    unsafe {
        g_set_prgname(c"agent-vision-app".as_ptr());
        g_set_application_name(c"agent-vision".as_ptr());
    }
}

/// O Chromium trata o daemon (`127.0.0.1`) como "outros apps e serviços neste dispositivo" e pergunta antes de a
/// UI falar com ele: sem o clique, uma instalação nova ficava em "conectando…". Só o acesso ao próprio
/// computador é liberado; a rede local continua perguntando, e a CSP limita a UI ao endereço do daemon.
fn cef(renderer: &renderer::RendererState) -> tauri_runtime_cef::Cef {
    use tauri_runtime_cef::cef::{ContentSettingTypes, ContentSettingValues};
    let cef = tauri_runtime_cef::Cef::default()
        .log_file(logs::cef_file())
        .default_content_setting(ContentSettingTypes::LOOPBACK_NETWORK, ContentSettingValues::ALLOW);
    renderer.apply(cef)
}

/// A origem da UI empacotada, no Linux e no Windows (sem `useHttpsScheme` no `tauri.conf.json`).
const APP_ORIGIN: &str = "http://tauri.localhost";

/// Quem clicou em "Bloquear" no pedido das versões antigas ficou com a resposta guardada, que vale mais que o
/// padrão de [`cef`], e o app não oferece onde desfazê-la. Libera de novo, só para a origem do app.
fn allow_loopback(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use tauri_runtime_cef::cef::*;
    window.with_webview(|webview| {
        let context = webview
            .downcast_ref::<tauri_runtime_cef::Webview>()
            .and_then(|webview| webview.browser().host())
            .and_then(|host| host.request_context());
        let Some(context) = context else {
            tracing::warn!("sem acesso às permissões da janela");
            return;
        };
        let origin = CefString::from(APP_ORIGIN);
        context.set_content_setting(
            Some(&origin),
            None,
            ContentSettingTypes::LOOPBACK_NETWORK,
            ContentSettingValues::ALLOW,
        );
    })
}

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    helpers::die_with_the_app();
    run()
}

/// Num processo auxiliar do CEF, a macro faz o trabalho dele e não chega aqui.
#[tauri_runtime_cef::cef_entry_point]
fn run() -> ExitCode {
    // Primeiro de tudo: só vale para as threads que nascem depois, e o daemon embutido abre várias.
    av_daemon::limit_allocator();
    #[cfg(target_os = "linux")]
    set_linux_app_id();

    av_daemon::logging::init(av_daemon::logging::APP);

    #[cfg(target_os = "linux")]
    let display = match startup::check_display() {
        Ok(display) => display,
        Err(problem) => return startup::fail(&problem, None),
    };
    let config = match daemon_config() {
        Ok(config) => config,
        Err(e) => {
            return startup::fail("A configuração do daemon não pôde ser lida.", Some(&e));
        }
    };

    let data_dir = config.db_path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let renderer = renderer::RendererState::load(data_dir);
    #[cfg(target_os = "linux")]
    if renderer.follows_fastest_monitor() {
        monitor::prefer_fastest();
    }

    let look = look::Look::new(data_dir);
    let window_color = look.color();
    let tray = tray::Tray::new(data_dir);
    let data_dir = data_dir.to_owned();

    let app = tauri::Builder::default()
        .runtime(cef(&renderer))
        // Antes dos outros: guarda o que eles trocam.
        .plugin(browser::keep_natives())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(browser::Browser::default())
        .manage(update::Pending::default())
        .manage(renderer)
        .manage(look)
        .manage(tray)
        .invoke_handler(browser::only_ui(tauri::generate_handler![
            links::open_url, logs::ui_report, logs::open_logs, close_ack, confirm_close, daemon_token, daemon_embedded, daemon_preparing,
            look::set_window_color, look::page_ready, tray::tray_set, tray::tray_hide, tray::show_window,
            memory::app_memory_breakdown,
            renderer::cef_renderer_status, renderer::set_cef_renderer,
            update::update_support, update::update_download, update::update_install,
            browser::browser_endpoint, browser::browser_tabs, browser::browser_place, browser::browser_raise, browser::browser_devtools, browser::browser_open,
            browser::browser_go, browser::browser_select, browser::browser_close
        ]))
        .on_web_content_process_terminate(logs::page_ended)
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            if !CLOSE_GUARD.lock().unwrap_or_else(|e| e.into_inner()).should_intercept(Instant::now()) {
                return;
            }
            // A UI decide: tarefas e serviços do daemon embutido pedem confirmação.
            api.prevent_close();
            let embedded = EMBEDDED.load(Ordering::Relaxed);
            if let Err(e) = window.emit("av://close-requested", serde_json::json!({ "embedded": embedded, "quit": false })) {
                tracing::warn!("não deu para avisar a UI do fechamento: {e}");
            }
        })
        .setup(move |app| {
            use tauri::Manager;
            #[cfg(target_os = "linux")]
            cef_poll::install();
            let token = start_daemon(config);
            app.manage(DaemonToken(token));
            if let Err(e) = allow_loopback(&logs::ui_window(app, window_color)?) {
                tracing::warn!("não deu para liberar o acesso da janela ao daemon: {e}");
            }
            logs::watch_usage();
            Ok(())
        })
        .build(tauri::generate_context!());
    // O GTK já abriu a conexão dele.
    #[cfg(target_os = "linux")]
    drop(display);
    // O daemon embutido só sobe no `setup`, que roda depois daqui: não há o que parar.
    let app = match app {
        Ok(app) => app,
        Err(e) if startup::already_open(&e) => {
            tracing::info!("o app já está aberto");
            tray::ask_to_show(&data_dir);
            return ExitCode::SUCCESS;
        }
        Err(e) => return startup::fail("A interface não iniciou.", Some(&e)),
    };
    app.run(|_app, event| {
        if let RunEvent::Exit = event {
            logs::closing();
            stop_own_daemon();
            #[cfg(target_os = "linux")]
            monitor::restore();
        }
    });
    ExitCode::SUCCESS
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

    #[test]
    fn stop_daemon_embutido_envia_sinal_e_aguarda_termino() {
        let (stop, mut stopped) = tokio::sync::oneshot::channel();
        let (finished, done) = std::sync::mpsc::channel();
        let daemon = OwnDaemon { stop, done, wait: Duration::from_secs(1) };

        let handle = std::thread::spawn(move || daemon.stop());
        // Aguarda o sinal de desligar chegar e sinaliza término limpo.
        while stopped.try_recv().is_err() {
            std::thread::sleep(Duration::from_millis(5));
        }
        finished.send(()).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn stop_daemon_embutido_nao_trava_quando_ja_encerrou_ou_da_timeout() {
        // Caso 1: `serve` já terminou (receiver descartado) — retorna imediatamente.
        let (stop, stopped) = tokio::sync::oneshot::channel();
        drop(stopped);
        let (_finished, done) = std::sync::mpsc::channel();
        let start = Instant::now();
        OwnDaemon { stop, done, wait: Duration::from_secs(5) }.stop();
        assert!(start.elapsed() < Duration::from_secs(1));

        // Caso 2: `serve` recebe o sinal mas não termina dentro do prazo — respeita o timeout.
        let (stop, _stopped) = tokio::sync::oneshot::channel();
        let (_finished, done) = std::sync::mpsc::channel();
        let start = Instant::now();
        OwnDaemon { stop, done, wait: Duration::from_millis(50) }.stop();
        assert!(start.elapsed() >= Duration::from_millis(40));
        assert!(start.elapsed() < Duration::from_secs(1));
    }
}
