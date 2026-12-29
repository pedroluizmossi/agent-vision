//! Presets de agent e modelos de tarefa.

use av_core::{PresetInput, TemplateInput};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use super::tasks::{origin_meta, plugin_task_limits};
use super::{ApiResult, error, respond, tools_need_master};
use crate::AppState;
use crate::scopes::Caller;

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

async fn create_template(State(s): State<AppState>, Json(input): Json<TemplateInput>) -> ApiResult {
    let template = s.manager.save_template(None, input)?;
    Ok((StatusCode::CREATED, Json(template)).into_response())
}

async fn update_template(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<TemplateInput>,
) -> Response {
    respond(s.manager.save_template(Some(id), input))
}

async fn delete_template(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    s.manager.delete_template(id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn duplicate_template(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    let template = s.manager.duplicate_template(id)?;
    Ok((StatusCode::CREATED, Json(template)).into_response())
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
    caller: Caller,
    Path(id): Path<Uuid>,
    body: axum::body::Bytes,
) -> ApiResult {
    // Corpo opcional: vazio roda no projeto do modelo.
    // Só espaços ou `null` também contam como vazio (`curl -d ''`, um cliente que manda `null`).
    let body = match body.iter().all(u8::is_ascii_whitespace) {
        true => RunTemplateBody::default(),
        false => serde_json::from_slice::<Option<RunTemplateBody>>(&body)
            .map_err(|e| error(StatusCode::BAD_REQUEST, &format!("corpo inválido: {e}")))?
            .unwrap_or_default(),
    };
    // Plugin: o teto vale para a tarefa que o modelo monta, e ela leva a marca de origem.
    let options = av_core::SubmitOptions { meta: origin_meta(&caller).into_iter().collect(), from_user: caller.is_master(), ..Default::default() };
    let mut denied = None;
    let result = s.manager.run_template_with(id, body.project_id, &body.vars, options, |spec| {
        denied = plugin_task_limits(&s, &caller, spec.autonomy, &spec.cwd);
        match denied {
            Some(_) => Err(av_core::ManagerError::Invalid("recusado pelo teto do plugin".into())),
            None => Ok(()),
        }
    });
    if let Some(denied) = denied {
        return Err(denied.into());
    }
    Ok((StatusCode::CREATED, Json(result?)).into_response())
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
