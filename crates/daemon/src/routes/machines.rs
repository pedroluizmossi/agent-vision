//! Outras máquinas (`/api/machines`): os dois lados da ligação de `crate::machines`, para a CLI. **Só o token mestre** (sem linha em
//! `scopes::ROUTES`): um convite põe outro computador no central, e o `join` entrega esta máquina a ele. O convite sai só na resposta de
//! quem o pediu e chega só no corpo do pedido, nunca na URL.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{ApiResult, manager_error};
use crate::AppState;
use crate::machines::{AskError, InviteError, JoinError};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/machines", get(overview))
        .route("/api/machines/invites", post(invite))
        .route("/api/machines/central", post(join).delete(leave))
        .route("/api/machines/{id}", delete(remove))
        .route("/api/machines/{id}/status", get(status))
        .route("/api/machines/{id}/catalog", get(catalog))
}

fn refused(status: StatusCode, code: &str, error: &impl std::fmt::Display) -> Response {
    (status, Json(json!({ "error": error.to_string(), "code": code }))).into_response()
}

async fn overview(State(s): State<AppState>) -> ApiResult {
    Ok(Json(s.machines.overview().await?).into_response())
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct InviteBody {
    addr: Option<String>,
}

async fn invite(State(s): State<AppState>, Json(body): Json<InviteBody>) -> Response {
    match s.machines.invite(body.addr.as_deref()).await {
        Ok(invite) => (StatusCode::CREATED, Json(invite)).into_response(),
        Err(InviteError::Manager(e)) => manager_error(e),
        Err(e) => {
            let (status, code) = match &e {
                InviteError::BadAddr => (StatusCode::BAD_REQUEST, "bad_addr"),
                InviteError::AddrNeeded(_) => (StatusCode::BAD_REQUEST, "addr_needed"),
                InviteError::Off => (StatusCode::CONFLICT, "machines_off"),
                _ => (StatusCode::CONFLICT, "not_listening"),
            };
            refused(status, code, &e)
        }
    }
}

/// Sem `Debug`: o texto leva o código.
#[derive(Deserialize)]
struct JoinBody {
    invite: String,
}

fn join_error(e: JoinError) -> Response {
    let (status, code) = match &e {
        JoinError::Invite(_) => (StatusCode::BAD_REQUEST, "bad_invite"),
        JoinError::Already(_) => (StatusCode::CONFLICT, "already_joined"),
        JoinError::Own => (StatusCode::CONFLICT, "own_invite"),
        JoinError::Secret(_) | JoinError::Leave(_) => (StatusCode::CONFLICT, "secret_unavailable"),
        JoinError::Central(_) => (StatusCode::CONFLICT, "central_refused"),
        JoinError::Manager(_) => {
            let JoinError::Manager(e) = e else { unreachable!() };
            return manager_error(e);
        }
    };
    refused(status, code, &e)
}

async fn join(State(s): State<AppState>, Json(body): Json<JoinBody>) -> ApiResult {
    // Até o fim mesmo se a CLI desistir: no meio, o convite já foi gasto e o token ainda não foi guardado.
    let machines = s.machines.clone();
    let joined = super::to_the_end(async move { machines.join(&body.invite).await }).await?;
    Ok(match joined {
        Ok(central) => Json(central).into_response(),
        Err(e) => join_error(e),
    })
}

async fn leave(State(s): State<AppState>) -> ApiResult {
    // Até o fim, como o `join`: no meio, o token já saiu e o banco ainda aponta para o central.
    let machines = s.machines.clone();
    let left = super::to_the_end(async move { machines.leave().await }).await?;
    Ok(match left {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => refused(StatusCode::NOT_FOUND, "not_joined", &"esta máquina não está ligada a um central"),
        Err(e) => join_error(e),
    })
}

async fn remove(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    Ok(match s.machines.remove(id).await? {
        true => StatusCode::NO_CONTENT.into_response(),
        false => refused(StatusCode::NOT_FOUND, "machine_not_found", &AskError::NotFound),
    })
}

/// O que dá para pedir à máquina: o último catálogo recebido, também com ela fora do ar.
async fn catalog(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.machines.machine_catalog(id).await {
        Ok(Some(catalog)) => Json(catalog).into_response(),
        Ok(None) => refused(StatusCode::NOT_FOUND, "catalog_not_found", &"a máquina ainda não disse o que libera; espere ela ligar"),
        Err(e) => super::remote_tasks::failed(e),
    }
}

async fn status(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.machines.machine_status(id).await {
        Ok(status) => Json(status).into_response(),
        Err(AskError::Manager(e)) => manager_error(e),
        Err(e) => {
            let (status, code) = match &e {
                AskError::NotFound => (StatusCode::NOT_FOUND, "machine_not_found"),
                AskError::Offline { .. } => (StatusCode::CONFLICT, "machine_offline"),
                AskError::Timeout(_) => (StatusCode::CONFLICT, "machine_timeout"),
                _ => (StatusCode::CONFLICT, "machine_refused"),
            };
            refused(status, code, &e)
        }
    }
}
