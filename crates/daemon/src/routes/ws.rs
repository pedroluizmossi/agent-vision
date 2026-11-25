//! WebSocket do barramento (`/api/ws`): repassa as `BusMessage` do `Manager` ao cliente.

use av_core::{BusMessage, Manager};
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::Router;
use axum::routing::get;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/ws", get(ws_upgrade))
}

async fn ws_upgrade(State(s): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| stream_bus(socket, s.manager))
}

/// Aviso de mensagens perdidas: o cliente relê listas e contagens e, das tarefas ativas, busca
/// só os eventos depois do último que tem (`seqs` traz até onde cada uma já foi gravada).
async fn resync_message(manager: &Manager, missed: u64) -> String {
    manager.note_bus_lag(missed);
    let mgr = manager.clone();
    let seqs = tokio::task::spawn_blocking(move || mgr.active_seqs()).await.unwrap_or_default();
    json!({ "kind": "resync", "data": { "seqs": seqs } }).to_string()
}

/// Repassa todo o barramento ao cliente. Se o cliente ficar para trás, avisa com
/// `{"kind":"resync"}` (ver [`resync_message`]).
async fn stream_bus(mut socket: WebSocket, manager: Manager) {
    let mut rx = manager.subscribe();
    loop {
        tokio::select! {
            msg = rx.recv() => {
                let text = match msg {
                    Ok(m) => serde_json::to_string::<BusMessage>(&m).unwrap_or_default(),
                    Err(RecvError::Lagged(missed)) => resync_message(&manager, missed).await,
                    Err(RecvError::Closed) => break,
                };
                if socket.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {} // pings são respondidos pelo axum; o resto é ignorado.
            },
        }
    }
}
