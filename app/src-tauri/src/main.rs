// Esconde o console extra no Windows em builds de release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_icon;
mod browser;
#[cfg(target_os = "linux")]
mod cef_poll;
mod daemon;
#[cfg(target_os = "linux")]
mod helpers;
mod links;
mod logs;
mod look;
mod memory;
#[cfg(target_os = "linux")]
mod monitor;
mod notices;
mod renderer;
mod startup;
mod tray;
mod update;

use std::process::ExitCode;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{Emitter, RunEvent, WindowEvent};

/// Controle do pedido de fechar pendente enquanto a UI decide se pede confirmação.
static CLOSE_GUARD: Mutex<CloseGuard> = Mutex::new(CloseGuard::new(CLOSE_GRACE));
/// Sem resposta da UI nesse tempo (webview travado), o segundo pedido fecha direto.
const CLOSE_GRACE: Duration = Duration::from_secs(3);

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

/// Pede à UI para fechar; ela confirma se há o que perder. `quit`: o "Sair" da bandeja, que não volta para ela.
/// Sem resposta ao pedido anterior (webview travado), fecha direto.
fn ask_to_close(app: &tauri::AppHandle, quit: bool) {
    use tauri::Manager;
    let Some(window) = app.get_window("main") else { return };
    if !CLOSE_GUARD.lock().unwrap_or_else(|e| e.into_inner()).should_intercept(Instant::now()) {
        let _ = window.destroy();
        return;
    }
    if let Err(e) = window.emit("av://close-requested", serde_json::json!({ "embedded": daemon::embedded(), "quit": quit })) {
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
    // Antes do CEF, que toma o processo para ele.
    if daemon::requested() {
        return daemon::run();
    }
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
    let config = match daemon::config() {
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
    let app_icon = app_icon::AppIcon::load(data_dir);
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
        .manage(app_icon)
        .invoke_handler(browser::only_ui(tauri::generate_handler![
            links::open_url, logs::ui_report, logs::open_logs, close_ack, confirm_close,
            daemon::daemon_token, daemon::daemon_embedded, daemon::daemon_preparing, daemon::daemon_start,
            look::set_window_color, look::page_ready, app_icon::set_app_icon, tray::tray_set, tray::tray_hide, tray::show_window,
            notices::close_notice,
            notices::notice_markup,
            memory::app_memory_breakdown,
            renderer::cef_renderer_status, renderer::set_cef_renderer,
            update::update_support, update::update_download, update::update_install,
            browser::browser_endpoint, browser::browser_tabs, browser::browser_place, browser::browser_raise, browser::browser_devtools, browser::browser_open,
            browser::browser_go, browser::browser_select, browser::browser_close
        ]))
        .on_web_content_process_terminate(logs::page_ended)
        .on_menu_event(tray::menu_event)
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            if !CLOSE_GUARD.lock().unwrap_or_else(|e| e.into_inner()).should_intercept(Instant::now()) {
                return;
            }
            // A UI decide: com algo rodando, ela pergunta se continua sem a janela ou se para.
            api.prevent_close();
            if let Err(e) = window.emit("av://close-requested", serde_json::json!({ "embedded": daemon::embedded(), "quit": false })) {
                tracing::warn!("não deu para avisar a UI do fechamento: {e}");
            }
        })
        .setup(move |app| {
            use tauri::Manager;
            #[cfg(target_os = "linux")]
            cef_poll::install();
            app.manage(daemon::Daemon(config.clone()));
            daemon::start(config);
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
    // O daemon só abre no `setup`, que roda depois daqui: não há o que parar.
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
            // O daemon do app segue rodando; só o embutido termina aqui.
            daemon::stop_embedded();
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
}
