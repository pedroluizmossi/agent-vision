//! Tira da tela a notificação do sistema de uma pergunta já respondida e diz se o corpo dela aceita marcação. Quem mostra e ouve o clique é a interface, direto com o
//! `tauri-plugin-notification` (`lib/system-notice.ts`).
//!
//! O `remove_active` do plugin, chamado pela página, roda numa thread do tokio e entra em pânico: o D-Bus dele é bloqueante. Por isso
//! este comando, com o mesmo cuidado da bandeja. No Windows o plugin não sabe tirar um aviso, e a chamada não faz nada.

use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

/// Espera o aviso sair, para o seguinte da mesma conversa, que tem o mesmo número, não sair junto.
#[tauri::command(async)]
pub fn close_notice(app: AppHandle, id: i32) -> Result<(), String> {
    crate::tray::on_thread(move || app.notification().remove_active(vec![id]))
        .ok_or("o servidor de notificações não respondeu")?
        .map_err(|e| e.to_string())
}

/// O servidor de notificações interpreta marcação no corpo? O plugin manda o texto como veio, e a interface escapa o do agent só se sim.
/// Sem resposta, vale o sim: um `&lt;` à vista é melhor que um link que o agent escreveu.
#[cfg(target_os = "linux")]
#[tauri::command(async)]
pub fn notice_markup() -> bool {
    let ask = || -> zbus::Result<bool> {
        let bus = zbus::blocking::Connection::session()?;
        let name = "org.freedesktop.Notifications";
        let answer = bus.call_method(Some(name), "/org/freedesktop/Notifications", Some(name), "GetCapabilities", &())?;
        Ok(answer.body().deserialize::<Vec<String>>()?.iter().any(|c| c == "body-markup"))
    };
    crate::tray::on_thread(ask).and_then(Result::ok).unwrap_or(true)
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub fn notice_markup() -> bool {
    false
}
