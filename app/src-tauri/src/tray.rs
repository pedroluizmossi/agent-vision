//! Fechar para a bandeja: a janela some e o app continua vivo, para reabrir na hora.
//!
//! - **Quem decide é a preferência `closeToTray` da interface**, desligada por padrão. Ela pede o ícone por [`tray_set`] ao abrir e
//!   ao mudar, com os textos no idioma dela, e no pedido de fechar chama [`tray_hide`] no lugar de `confirm_close`.
//! - **Sem ícone, nada se esconde**: no Linux o ícone é um StatusNotifierItem e precisa de uma bandeja que o mostre (o GNOME não tem
//!   uma sem extensão). [`tray_hide`] confere de novo, porque a barra pode ter saído depois, e a interface fecha como sempre.
//! - **Abrir o app de novo mostra a janela.** O CEF avisa a primeira instância, mas o `tauri-runtime-cef` não repassa o aviso: a
//!   segunda deixa um arquivo na pasta de dados ([`ask_to_show`]), que a primeira só procura enquanto está escondida.
//! - **O D-Bus daqui é bloqueante e roda fora do tokio** ([`on_thread`]): numa thread do runtime ele entra em pânico. O prazo é para uma
//!   barra travada não prender o fechamento.
//! - **"Sair" é que fecha o app**, e segue a escolha de fechar: se houver uma pergunta, a janela volta para ela.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::menu::{Menu, MenuEvent, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

const ID: &str = "agent-vision";
const SHOW: &str = "show";
const QUIT: &str = "quit";
const SHOW_FILE: &str = "show-window";
/// De quanto em quanto tempo a janela escondida procura o pedido de uma segunda abertura.
const LOOK: Duration = Duration::from_millis(250);

const BUS_LIMIT: Duration = Duration::from_secs(2);

static HIDDEN: AtomicBool = AtomicBool::new(false);

pub struct Tray {
    icon: Mutex<Option<TrayIcon>>,
    show_file: PathBuf,
}

impl Tray {
    pub fn new(data_dir: &Path) -> Self {
        Self { icon: Mutex::new(None), show_file: data_dir.join(SHOW_FILE) }
    }

    fn icon(&self) -> std::sync::MutexGuard<'_, Option<TrayIcon>> {
        self.icon.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// A segunda abertura pede que a primeira mostre a janela.
pub fn ask_to_show(data_dir: &Path) {
    if let Err(e) = std::fs::write(data_dir.join(SHOW_FILE), "") {
        tracing::warn!("não deu para pedir a janela ao app que já está aberto: {e}");
    }
}

/// Roda numa thread própria e espera até o prazo; `None` se ela não respondeu.
pub fn on_thread<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("bandeja-dbus".into()).spawn(move || { let _ = tx.send(run()); }).ok()?;
    rx.recv_timeout(BUS_LIMIT).ok()
}

/// Põe ou tira o ícone. Devolve se há um: `false` com `enabled` quer dizer que este sistema não tem bandeja.
#[tauri::command(async)]
pub fn tray_set(app: AppHandle, tray: tauri::State<'_, Tray>, enabled: bool, show: String, quit: String) -> Result<bool, String> {
    // Trocar o idioma refaz o menu.
    let old = tray.icon().take();
    let made = on_thread(move || {
        drop(old);
        (enabled && available()).then(|| build(&app, &show, &quit)).transpose()
    });
    let icon = made.ok_or("a bandeja não respondeu")?.map_err(|e| format!("não deu para pôr o ícone na bandeja: {e}"))?;
    let on = icon.is_some();
    *tray.icon() = icon;
    Ok(on)
}

fn build(app: &AppHandle, show_label: &str, quit_label: &str) -> tauri::Result<TrayIcon> {
    let menu = Menu::with_items(app, &[
        &MenuItem::with_id(app, SHOW, show_label, true, None::<&str>)?,
        &MenuItem::with_id(app, QUIT, quit_label, true, None::<&str>)?,
    ])?;
    TrayIconBuilder::with_id(ID)
        .icon(app.state::<crate::app_icon::AppIcon>().image())
        .title("agent-vision")
        .tooltip("agent-vision")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show(tray.app_handle());
            }
        })
        .build(app)
}

/// Troca o desenho do ícone que está na bandeja, se houver um.
pub fn set_image(app: &AppHandle, image: tauri::image::Image<'static>) {
    let Some(icon) = app.state::<Tray>().icon().clone() else { return };
    match on_thread(move || icon.set_icon(Some(image))) {
        Some(Ok(())) => {}
        Some(Err(e)) => tracing::warn!("não deu para trocar o ícone da bandeja: {e}"),
        None => tracing::warn!("a bandeja não respondeu à troca do ícone"),
    }
}

/// A escolha no menu do ícone. O `main.rs` a registra uma vez: o Tauri nunca tira o ouvinte de um ícone, e com um por ícone refeito (ao
/// trocar o idioma), um "Sair" viraria dois pedidos de fechar, e o segundo fecha sem perguntar.
pub fn menu_event(app: &AppHandle, event: MenuEvent) {
    match event.id().as_ref() {
        SHOW => show(app),
        QUIT => crate::ask_to_close(app, true),
        _ => {}
    }
}

/// Esconde a janela. `false`: não há ícone à vista, e a interface segue para o fechamento normal.
#[tauri::command(async)]
pub fn tray_hide(app: AppHandle, tray: tauri::State<'_, Tray>) -> Result<bool, String> {
    if tray.icon().is_none() || on_thread(available) != Some(true) {
        return Ok(false);
    }
    let window = app.get_window("main").ok_or("sem a janela do app")?;
    // Um pedido de antes não vale para agora.
    let _ = std::fs::remove_file(&tray.show_file);
    window.hide().map_err(|e| e.to_string())?;
    if !HIDDEN.swap(true, Ordering::Relaxed) {
        wait_for_show(app.clone(), tray.show_file.clone());
    }
    tracing::info!("janela fechada para a bandeja");
    Ok(true)
}

fn wait_for_show(app: AppHandle, file: PathBuf) {
    let wait = move || {
        while HIDDEN.load(Ordering::Relaxed) {
            if std::fs::remove_file(&file).is_ok() {
                show(&app);
                return;
            }
            std::thread::sleep(LOOK);
        }
    };
    if let Err(e) = std::thread::Builder::new().name("bandeja".into()).spawn(wait) {
        tracing::warn!("abrir o app de novo não vai mostrar a janela: {e}");
    }
}

/// A interface precisa da janela à vista para perguntar algo.
#[tauri::command]
pub fn show_window(app: AppHandle) {
    show(&app);
}

pub fn show(app: &AppHandle) {
    HIDDEN.store(false, Ordering::Relaxed);
    let Some(window) = app.get_window("main") else { return };
    for (what, done) in [("mostrar", window.show()), ("restaurar", window.unminimize()), ("focar", window.set_focus())] {
        if let Err(e) = done {
            tracing::warn!("não deu para {what} a janela: {e}");
        }
    }
}

/// Há quem mostre o ícone? O `ksni` o cria mesmo sem ninguém, e a janela sumiria sem deixar por onde voltar.
#[cfg(target_os = "linux")]
fn available() -> bool {
    let ask = || -> zbus::Result<bool> {
        let bus = zbus::blocking::Connection::session()?;
        let watcher = bus.call_method(
            Some("org.kde.StatusNotifierWatcher"),
            "/StatusNotifierWatcher",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.kde.StatusNotifierWatcher", "IsStatusNotifierHostRegistered"),
        )?;
        let body = watcher.body();
        let value: zbus::zvariant::Value<'_> = body.deserialize()?;
        Ok(bool::try_from(value)?)
    };
    ask().unwrap_or_else(|e| {
        tracing::info!("sem bandeja nesta sessão: {e}");
        false
    })
}

#[cfg(not(target_os = "linux"))]
fn available() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Os comandos rodam no tokio, e o D-Bus bloqueante entra em pânico ali. Com ou sem bandeja, a resposta tem de vir.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_pergunta_pela_bandeja_funciona_dentro_do_tokio() {
        assert!(tauri::async_runtime::block_on(async { on_thread(available) }).is_some());
    }

    #[test]
    fn a_segunda_abertura_deixa_o_pedido_onde_a_primeira_procura() {
        let dir = tempfile::tempdir().unwrap();
        ask_to_show(dir.path());
        assert!(Tray::new(dir.path()).show_file.exists());
    }
}
