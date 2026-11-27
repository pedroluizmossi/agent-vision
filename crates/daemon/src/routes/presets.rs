//! Presets de agent e modelos de tarefa.

use av_core::{PresetInput, TemplateInput};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use super::{error, manager_error, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/presets", get(list_presets).post(create_preset))
        .route("/api/presets/{id}", put(update_preset).delete(delete_preset))
        .route("/api/presets/{id}/duplicate", post(duplicate_preset))
        .route("/api/templates", get(list_templates).post(create_template))
        .route("/api/templates/{id}", put(update_template).delete(delete_template))
        .route("/api/templates/{id}/run", post(run_template))
        .route("/api/templates/{id}/duplicate", post(duplicate_template))
}

async fn list_templates(State(s): State<AppState>) -> Response {
    respond(s.manager.templates())
}

async fn create_template(State(s): State<AppState>, Json(input): Json<TemplateInput>) -> Response {
    match s.manager.save_template(None, input) {
        Ok(template) => (StatusCode::CREATED, Json(template)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn update_template(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<TemplateInput>,
) -> Response {
    match s.manager.save_template(Some(id), input) {
        Ok(template) => Json(template).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn delete_template(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.delete_template(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn duplicate_template(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.duplicate_template(id) {
        Ok(template) => (StatusCode::CREATED, Json(template)).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize, Default)]
struct RunTemplateBody {
    project_id: Option<Uuid>,
    /// Valores das variáveis `{{nome}}` do prompt.
    #[serde(default)]
    vars: std::collections::HashMap<String, String>,
}

async fn run_template(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    body: axum::body::Bytes,
) -> Response {
    // Corpo opcional: vazio roda no projeto do modelo.
    let body = match body.is_empty() {
        true => RunTemplateBody::default(),
        false => match serde_json::from_slice::<RunTemplateBody>(&body) {
            Ok(b) => b,
            Err(e) => return error(StatusCode::BAD_REQUEST, &format!("corpo inválido: {e}")),
        },
    };
    match s.manager.run_template(id, body.project_id, &body.vars) {
        Ok(task) => (StatusCode::CREATED, Json(task)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn list_presets(State(s): State<AppState>) -> Response {
    respond(s.manager.presets())
}

async fn create_preset(State(s): State<AppState>, Json(input): Json<PresetInput>) -> Response {
    match s.manager.create_preset(input) {
        Ok(preset) => (StatusCode::CREATED, Json(preset)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn update_preset(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<PresetInput>,
) -> Response {
    respond(s.manager.update_preset(id, input))
}

async fn delete_preset(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.delete_preset(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn duplicate_preset(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.duplicate_preset(id) {
        Ok(preset) => (StatusCode::CREATED, Json(preset)).into_response(),
        Err(e) => manager_error(e),
    }
}
