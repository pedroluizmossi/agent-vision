//! Presets de agent.

use av_core::PresetInput;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use uuid::Uuid;

use super::{ApiResult, respond, tools_need_master};
use crate::AppState;
use crate::scopes::Caller;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/presets", get(list_presets).post(create_preset))
        .route("/api/presets/{id}", put(update_preset).delete(delete_preset))
        .route("/api/presets/{id}/duplicate", post(duplicate_preset))
}

async fn list_presets(State(s): State<AppState>) -> Response {
    respond(s.manager.presets())
}

async fn create_preset(
    State(s): State<AppState>,
    caller: Caller,
    Json(input): Json<PresetInput>,
) -> ApiResult {
    // `mcp_servers` (formato antigo) vira conexão na gravação: conta como escolher uma.
    let touches = !input.connections.is_empty() || !input.skills.is_empty() || !input.mcp_servers.is_empty();
    if let Some(denied) = tools_need_master(&caller, touches) {
        return Err(denied.into());
    }
    let preset = s.manager.create_preset(input)?;
    Ok((StatusCode::CREATED, Json(preset)).into_response())
}

async fn update_preset(
    State(s): State<AppState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(input): Json<PresetInput>,
) -> ApiResult {
    if !caller.is_master() {
        // Fora do mestre, o preset pode mudar à vontade, menos as conexões e skills que já tem.
        let current = s.manager.presets()?.into_iter().find(|p| p.id == id);
        let touches = !input.mcp_servers.is_empty()
            || current.is_some_and(|p| p.connections != input.connections || p.skills != input.skills);
        if let Some(denied) = tools_need_master(&caller, touches) {
            return Err(denied.into());
        }
    }
    Ok(respond(s.manager.update_preset(id, input)))
}

async fn delete_preset(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    s.manager.delete_preset(id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn duplicate_preset(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    let preset = s.manager.duplicate_preset(id)?;
    Ok((StatusCode::CREATED, Json(preset)).into_response())
}
