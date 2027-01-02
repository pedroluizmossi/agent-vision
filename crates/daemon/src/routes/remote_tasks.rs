//! Tarefas em outras máquinas (`/api/remote-tasks`), do lado de quem pede (ADR 0126). **Só o token mestre** (sem linha em `scopes::ROUTES`):
//! pedir uma tarefa a outra máquina é agir nela. Os ids vêm do cliente: repetir um pedido com o mesmo id não o faz duas vezes.

use av_core::remote::{RemoteAction, RemoteSpec};
use av_core::store::RemoteRefusal;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{ApiResult, manager_error, to_the_end};
use crate::AppState;
use crate::machines::RemoteError;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/remote-tasks", get(list).post(submit))
        .route("/api/remote-tasks/{id}", get(show).delete(remove))
        .route("/api/remote-tasks/{id}/events", get(events))
        .route("/api/remote-tasks/{id}/actions", post(act))
        .route("/api/remote-tasks/{id}/actions/{action}", delete(dismiss))
        .route("/api/remote-tasks/{id}/resolve", post(resolve))
        .route("/api/remote-tasks/{id}/review", get(review))
}

pub(super) fn failed(e: RemoteError) -> Response {
    let (status, code) = match &e {
        RemoteError::Refusal(refusal) => {
            let status = match refusal {
                RemoteRefusal::NotFound | RemoteRefusal::MachineNotFound | RemoteRefusal::ActionNotFound => StatusCode::NOT_FOUND,
                _ => StatusCode::CONFLICT,
            };
            (status, refusal.code())
        }
        // O mesmo código: nos dois, o cliente repete com o mesmo id quando ela voltar.
        RemoteError::Offline(_) | RemoteError::Lost(_) => (StatusCode::CONFLICT, "offline"),
        RemoteError::Timeout(_) => (StatusCode::CONFLICT, "machine_timeout"),
        RemoteError::Machine { code, .. } => (StatusCode::CONFLICT, *code),
        RemoteError::Manager(_) => {
            let RemoteError::Manager(e) = e else { unreachable!() };
            return manager_error(e);
        }
    };
    (status, Json(json!({ "error": e.to_string(), "code": code }))).into_response()
}

fn answer<T: serde::Serialize>(result: Result<T, RemoteError>) -> Response {
    match result {
        Ok(value) => Json(value).into_response(),
        Err(e) => failed(e),
    }
}

async fn list(State(s): State<AppState>) -> ApiResult {
    Ok(Json(s.machines.remote_list().await?).into_response())
}

async fn show(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    answer(s.machines.remote_get(id).await)
}

#[derive(Deserialize)]
struct SubmitBody {
    id: Uuid,
    machine_id: Uuid,
    spec: RemoteSpec,
}

async fn submit(State(s): State<AppState>, Json(body): Json<SubmitBody>) -> Response {
    match s.machines.remote_submit(body.id, body.machine_id, body.spec).await {
        Ok((task, true)) => (StatusCode::CREATED, Json(task)).into_response(),
        Ok((task, false)) => Json(task).into_response(),
        Err(e) => failed(e),
    }
}

#[derive(Deserialize)]
struct EventsQuery {
    #[serde(default)]
    after: u64,
}

async fn events(State(s): State<AppState>, Path(id): Path<Uuid>, Query(query): Query<EventsQuery>) -> Response {
    answer(s.machines.remote_events(id, query.after).await)
}

#[derive(Deserialize)]
struct ActBody {
    id: Uuid,
    action: RemoteAction,
}

async fn act(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<ActBody>) -> ApiResult {
    // Até o fim mesmo se o cliente desistir: a máquina já pode ter mesclado ou publicado, e o resultado precisa entrar na cópia.
    Ok(answer(to_the_end(async move { s.machines.remote_act(id, body.id, body.action).await }).await?))
}

async fn dismiss(State(s): State<AppState>, Path((id, action)): Path<(Uuid, Uuid)>) -> Response {
    answer(s.machines.remote_dismiss(id, action).await)
}

#[derive(Deserialize)]
struct ResolveBody {
    resend: bool,
}

async fn resolve(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<ResolveBody>) -> Response {
    answer(s.machines.remote_resolve(id, body.resend).await)
}

async fn review(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    answer(s.machines.remote_review(id).await)
}

#[derive(Deserialize)]
struct RemoveQuery {
    #[serde(default)]
    force: bool,
}

async fn remove(State(s): State<AppState>, Path(id): Path<Uuid>, Query(query): Query<RemoveQuery>) -> Response {
    match s.machines.remote_delete(id, query.force).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => failed(e),
    }
}
