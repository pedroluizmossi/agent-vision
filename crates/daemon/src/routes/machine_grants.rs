//! O que esta máquina libera para o central dela (`/api/machine-grants`, ADR 0122). **Só o token mestre** (sem linha em `scopes::ROUTES`), e só
//! aqui: nada na ligação muda uma liberação.

use av_core::remote::{ProjectGrant, RemotePermission};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{ApiResult, blocking};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/machine-grants", get(list)).route("/api/machine-grants/{project}", put(share).delete(unshare))
}

fn refused(status: StatusCode, code: &str, error: &str) -> Response {
    (status, Json(json!({ "error": error, "code": code }))).into_response()
}

async fn list(State(s): State<AppState>) -> ApiResult {
    let (central, grants) = blocking(&s.manager, |m| m.machine_grants()).await?;
    Ok(Json(json!({ "central": central.map(|c| json!({ "id": c.id, "name": c.name })), "grants": grants })).into_response())
}

/// Os dois campos são obrigatórios: o que falta não pode virar uma liberação que ninguém pediu, nem tirar uma.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShareBody {
    permissions: Vec<RemotePermission>,
    full: bool,
}

async fn share(State(s): State<AppState>, Path(project): Path<Uuid>, Json(body): Json<ShareBody>) -> ApiResult {
    let grant = ProjectGrant { project_id: project, permissions: body.permissions, full: body.full };
    Ok(match blocking(&s.manager, move |m| m.set_machine_grant(grant)).await? {
        Some(grant) => Json(grant).into_response(),
        None => refused(StatusCode::CONFLICT, "not_joined", "esta máquina não está ligada a um central"),
    })
}

async fn unshare(State(s): State<AppState>, Path(project): Path<Uuid>) -> ApiResult {
    Ok(match blocking(&s.manager, move |m| m.remove_machine_grant(project)).await? {
        true => StatusCode::NO_CONTENT.into_response(),
        false => refused(StatusCode::NOT_FOUND, "not_shared", "este projeto não está liberado"),
    })
}
