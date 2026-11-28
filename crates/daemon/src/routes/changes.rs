//! Feed durável de mudanças das tarefas (`GET /api/changes`), gravado pelo core na mesma transação que
//! a tarefa. É por ele que um sistema externo (e o webhook) acompanha as tarefas sem perder nada com o
//! cliente desconectado: guarda o cursor `next` e pede de novo a partir dele.

use axum::extract::{Query, State};
use axum::response::Response;
use axum::Router;
use axum::routing::get;
use serde::Deserialize;

use super::{blocking, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/changes", get(changes))
}

#[derive(Deserialize)]
struct ChangesQuery {
    /// Cursor: o `next` da página anterior (0 ou ausente: do começo do que está guardado).
    #[serde(default)]
    after: u64,
    /// Padrão 100, de 1 a 1000.
    limit: Option<usize>,
}

async fn changes(State(s): State<AppState>, Query(q): Query<ChangesQuery>) -> Response {
    let limit = q.limit.unwrap_or(100);
    respond(blocking(&s.manager, move |m| m.changes(q.after, limit)).await)
}
