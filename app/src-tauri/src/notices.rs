//! Tira da tela a notificação do sistema de uma pergunta já respondida. Quem mostra e ouve o clique é a interface, direto com o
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
