//! Atalho opcional do ditado. O Windows exige registrar na thread que processa os eventos.
//! Só a janela principal recebe o gesto. A captura continua sob controle da conversa.
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use std::cell::RefCell;
use tauri::{AppHandle, Emitter, Manager};

thread_local! {
    static MANAGER: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
}

fn configure(app: AppHandle, enabled: bool) -> Result<(), String> {
    MANAGER.with_borrow_mut(|slot| {
        let key = HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space);
        if enabled && slot.is_none() {
            GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                if event.id == key.id() && event.state == HotKeyState::Pressed {
                    crate::tray::show(&app);
                    let _ = app.emit_to("main", "av://voice-toggle", ());
                }
            }));
            let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
            manager.register(key).map_err(|e| e.to_string())?;
            *slot = Some(manager);
        } else if !enabled && let Some(manager) = slot.take() {
            manager.unregister(key).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
}

#[tauri::command]
pub async fn voice_shortcut(app: AppHandle, enabled: bool) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(configure(handle, enabled));
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())?
}
