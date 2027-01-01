//! O ditado reconhecido por um provedor (capacidade `speech`, ADR 0117): `GET /api/speech`, um WebSocket por ditado.
//!
//! - **O contrato com o provedor é do core** ([`av_core::providers::speech`]). Aqui ficam o áudio, só em memória, e a vez de
//!   cada pedaço: o seguinte só sai quando o plugin respondeu ao anterior.
//! - **Fechar o socket é desistir**: o provedor é avisado e a gravação some.
//! - O reconhecimento que roda no app (TinyASR) não passa por aqui. Só o token mestre.

use std::time::Duration;

use av_core::integrations::{IntegrationError, ProjectRef};
use av_core::providers::speech::{MAX_BYTES, MAX_CHUNK, SECOND, Session, SpeechRequest};
use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::get;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::blocking;
use crate::AppState;

/// Quanto áudio junta antes de um pedido ao provedor que acompanha a fala.
const CHUNK: usize = SECOND / 2;
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_MESSAGE: usize = 256 * 1024;

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/speech", get(speech_ws))
}

async fn speech_ws(State(s): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.protocols([crate::WS_PROTOCOL]).max_message_size(MAX_MESSAGE).on_upgrade(move |mut socket| async move {
        let last = match dictate(&mut socket, &s).await {
            Ok(Some(done)) => done,
            Ok(None) => return,
            Err(e) => json!({ "type": "error", "message": e.to_string() }),
        };
        if send(&mut socket, last).await {
            let _ = socket.send(Message::Close(None)).await;
        }
    })
}

/// `false`: o app já fechou.
async fn send(socket: &mut WebSocket, message: Value) -> bool {
    socket.send(Message::Text(message.to_string().into())).await.is_ok()
}

/// A última mensagem do ditado, ou `None` se o usuário desistiu.
async fn dictate(socket: &mut WebSocket, s: &AppState) -> Result<Option<Value>, IntegrationError> {
    let Ok(Some(Ok(Message::Text(open)))) = tokio::time::timeout(OPEN_TIMEOUT, socket.recv()).await else { return Ok(None) };
    let request: SpeechRequest = serde_json::from_str(&open).map_err(|e| IntegrationError::Invalid(format!("pedido de ditado inválido: {e}")))?;
    let project: Option<ProjectRef> = match request.project {
        Some(id) => Some(blocking(&s.manager, move |m| m.project(id)).await.map_err(|e| IntegrationError::Invalid(e.to_string()))?.into()),
        None => None,
    };
    let providers = s.manager.providers();
    let session = Session::start(&providers, request, project.as_ref()).await?;
    let result = async {
        if !send(socket, json!({ "type": "ready" })).await {
            return Ok(None);
        }
        let Some((pcm, limit)) = record(socket, &session).await? else { return Ok(None) };
        let text = if pcm.is_empty() {
            String::new()
        } else {
            tokio::select! {
                text = session.finish(&pcm) => text?,
                () = closed(socket) => return Ok(None),
            }
        };
        Ok(Some(json!({ "type": "done", "text": text, "limit": limit })))
    }
    .await;
    if !matches!(result, Ok(Some(_))) {
        session.cancel().await;
    }
    result
}

/// Junta a gravação até o app dizer que acabou ou ela chegar ao teto (`true`), com a prévia de quem acompanha a fala.
async fn record(socket: &mut WebSocket, session: &Session<'_>) -> Result<Option<(Vec<u8>, bool)>, IntegrationError> {
    let mut pcm: Vec<u8> = Vec::new();
    let (mut sent, mut ended, mut heard) = (0, false, String::new());
    let mut call: Option<BoxFuture<'_, Result<Option<String>, IntegrationError>>> = None;
    loop {
        let waiting = pcm.len() - sent;
        if session.streaming && call.is_none() && waiting >= if ended { 1 } else { CHUNK } {
            let chunk = pcm[sent..sent + waiting.min(MAX_CHUNK)].to_vec();
            sent += chunk.len();
            call = Some(Box::pin(async move { session.audio(&chunk).await }));
        }
        if ended && call.is_none() {
            let limit = pcm.len() >= MAX_BYTES;
            return Ok(Some((pcm, limit)));
        }
        tokio::select! {
            reply = async { call.as_mut().expect("conferido antes").await }, if call.is_some() => {
                call = None;
                if let Some(text) = reply?.filter(|text| *text != heard) {
                    if !send(socket, json!({ "type": "partial", "text": text })).await {
                        return Ok(None);
                    }
                    heard = text;
                }
            }
            message = socket.recv() => match message {
                // Uma amostra tem dois bytes.
                Some(Ok(Message::Binary(audio))) if !ended => {
                    pcm.extend_from_slice(&audio[..audio.len() & !1]);
                    ended = pcm.len() >= MAX_BYTES;
                }
                Some(Ok(Message::Text(text))) => ended |= serde_json::from_str::<Value>(&text).is_ok_and(|m| m["type"] == "finish"),
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Ok(None),
                _ => {}
            },
        }
    }
}

async fn closed(socket: &mut WebSocket) {
    while !matches!(socket.recv().await, Some(Ok(Message::Close(_)) | Err(_)) | None) {}
}
