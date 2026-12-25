//! Rotas do estilo próprio do app (ADR 0067, `av_core::appearance`).
//!
//! **Nenhuma tem linha na tabela de escopos: só o token mestre.** São elas que gravam o CSS e respondem à prévia que o
//! assistente mostrou.
//!
//! - `GET /api/appearance` devolve o CSS em vigor, o arquivo e a prévia; `PUT` (`{css}`) grava, e vazio tira o estilo.
//! - `POST /api/appearance/undo` volta à versão anterior.
//! - `POST /api/appearance/draft/{id}` (`{keep}`) mantém ou descarta a prévia que estava na tela.

use axum::extract::{Path, State};
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use super::{blocking, respond};
use crate::AppState;

/// De quanto em quanto tempo o arquivo é olhado, para a edição à mão aparecer sem recarregar.
const WATCH: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/appearance", get(read).put(save))
        .route("/api/appearance/undo", post(undo))
        .route("/api/appearance/draft/{id}", post(answer))
}

/// Olha o arquivo de tempos em tempos, até o daemon sair.
pub(crate) fn watch(manager: av_core::Manager) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(WATCH);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let _ = blocking(&manager, |m| {
                m.poll_appearance();
                Ok(())
            })
            .await;
        }
    })
}

async fn read(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| Ok(m.appearance())).await)
}

#[derive(Deserialize)]
struct SaveBody {
    css: String,
}

async fn save(State(s): State<AppState>, Json(body): Json<SaveBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.save_appearance(&body.css)).await)
}

async fn undo(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.undo_appearance()).await)
}

#[derive(Deserialize)]
struct AnswerBody {
    keep: bool,
}

async fn answer(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<AnswerBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.answer_appearance(id, body.keep)).await)
}
