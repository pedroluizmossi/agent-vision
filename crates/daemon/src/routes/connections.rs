//! Conexões, skills e o MCP do terminal (decisão 0013).
//!
//! **Tudo aqui é só do token mestre** (nenhuma linha na tabela de escopos), menos
//! `GET /api/tasks/{id}/tools`: uma conexão roda um comando como o usuário, uma skill vira instrução de
//! agent, ligar uma CLI escreve na configuração dela e o `/api/hub/mcp` entrega ferramentas com as
//! credenciais do usuário.

use av_core::connections::ConnectionInput;
use av_core::skills::SkillFlags;
use av_core::AgentKind;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use super::{blocking, error, manager_error, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/connections", get(list).post(create))
        .route("/api/connections/test", post(test))
        .route("/api/connections/import", get(import_candidates))
        .route("/api/connections/usage", get(usage))
        .route("/api/connections/{name}", axum::routing::put(update).delete(delete))
        .route("/api/skills", get(list_skills).post(create_skill))
        .route("/api/skills/import", get(skill_candidates).post(import_skill))
        .route("/api/skills/{name}", get(get_skill).put(update_skill).delete(delete_skill))
        .route("/api/hub/mcp", post(crate::mcp::hub))
        .route("/api/hub/status", get(crate::mcp::hub_status))
        .route("/api/hub/clis", get(cli_links))
        .route("/api/hub/clis/{agent}", post(link_cli).delete(unlink_cli))
        .route("/api/tasks/{id}/tools", get(crate::mcp::task_tools))
}

async fn list(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.connections()).await)
}

async fn create(State(s): State<AppState>, Json(input): Json<ConnectionInput>) -> Response {
    match blocking(&s.manager, move |m| m.save_connection(None, input)).await {
        Ok(connection) => (StatusCode::CREATED, Json(connection)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn update(State(s): State<AppState>, Path(name): Path<String>, Json(input): Json<ConnectionInput>) -> Response {
    let previous = name.clone();
    match blocking(&s.manager, move |m| m.save_connection(Some(&previous), input)).await {
        Ok(connection) => {
            // O processo stdio e os catálogos guardados eram da definição anterior.
            s.connections.forget(&name).await;
            Json(connection).into_response()
        }
        Err(e) => manager_error(e),
    }
}

async fn delete(State(s): State<AppState>, Path(name): Path<String>) -> Response {
    let target = name.clone();
    match blocking(&s.manager, move |m| m.delete_connection(&target)).await {
        Ok(()) => {
            s.connections.forget(&name).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => manager_error(e),
    }
}

async fn test(State(s): State<AppState>, Json(input): Json<ConnectionInput>) -> Response {
    Json(s.connections.test(input).await).into_response()
}

async fn import_candidates(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.connection_candidates()).await)
}

#[derive(Deserialize, Default)]
struct UsageQuery {
    days: Option<u32>,
}

async fn usage(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    let days = q.days.unwrap_or(7);
    match blocking(&s.manager, move |m| m.connection_tool_usage(days)).await {
        Ok(usage) => Json(json!({ "days": days, "usage": usage, "running": s.connections.running() })).into_response(),
        Err(e) => manager_error(e),
    }
}

// ------------------------------------------------------------------- skills

async fn list_skills(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.skills()).await)
}

#[derive(Deserialize)]
struct SkillBody {
    name: String,
    content: String,
    #[serde(default)]
    everywhere: bool,
    #[serde(default)]
    terminal: bool,
}

async fn create_skill(State(s): State<AppState>, Json(body): Json<SkillBody>) -> Response {
    let result = blocking(&s.manager, move |m| {
        if m.skill_library().exists(body.name.trim()) {
            return Err(av_core::ManagerError::Conflict(format!("já existe uma skill chamada {}", body.name.trim())));
        }
        m.save_skill(&body.name, Some(&body.content), Some(SkillFlags { everywhere: body.everywhere, terminal: body.terminal }))
    })
    .await;
    match result {
        Ok(skill) => (StatusCode::CREATED, Json(skill)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn get_skill(State(s): State<AppState>, Path(name): Path<String>) -> Response {
    match blocking(&s.manager, move |m| Ok((m.skill(&name)?, m.skill_content(&name)?))).await {
        Ok((skill, content)) => Json(json!({ "skill": skill, "content": content })).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct SkillUpdate {
    content: Option<String>,
    everywhere: Option<bool>,
    terminal: Option<bool>,
}

async fn update_skill(State(s): State<AppState>, Path(name): Path<String>, Json(body): Json<SkillUpdate>) -> Response {
    respond(
        blocking(&s.manager, move |m| {
            let current = m.skill(&name)?;
            let flags = (body.everywhere.is_some() || body.terminal.is_some()).then(|| SkillFlags {
                everywhere: body.everywhere.unwrap_or(current.everywhere),
                terminal: body.terminal.unwrap_or(current.terminal),
            });
            m.save_skill(&name, body.content.as_deref(), flags)
        })
        .await,
    )
}

async fn delete_skill(State(s): State<AppState>, Path(name): Path<String>) -> Response {
    match blocking(&s.manager, move |m| m.delete_skill(&name)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn skill_candidates(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| Ok(m.skill_candidates())).await)
}

#[derive(Deserialize)]
struct ImportSkill {
    origin: String,
    name: String,
}

async fn import_skill(State(s): State<AppState>, Json(body): Json<ImportSkill>) -> Response {
    match blocking(&s.manager, move |m| m.import_skill(&body.origin, &body.name)).await {
        Ok(skill) => (StatusCode::CREATED, Json(skill)).into_response(),
        Err(e) => manager_error(e),
    }
}

// ---------------------------------------------------------------- terminal

async fn cli_links(State(s): State<AppState>) -> Response {
    match blocking(&s.manager, |m| m.cli_links()).await {
        Ok(links) => Json(json!({ "av": av_binary().map(|p| p.display().to_string()), "clis": links })).into_response(),
        Err(e) => manager_error(e),
    }
}

/// O `av` que as CLIs vão abrir: o próprio executável quando o daemon é o `av daemon`; senão o `av` do PATH.
fn av_binary() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if exe.file_name().is_some_and(|n| n == "av") {
        return Some(exe);
    }
    which::which("av").ok()
}

async fn set_link(s: AppState, agent: String, on: bool) -> Response {
    let Ok(agent) = agent.parse::<AgentKind>() else {
        return error(StatusCode::NOT_FOUND, "agent desconhecido");
    };
    let Some(av) = av_binary() else {
        return error(StatusCode::BAD_REQUEST, "a CLI `av` não foi encontrada no PATH do daemon; instale-a para ligar as CLIs");
    };
    match blocking(&s.manager, move |m| m.set_cli_link(agent, on, &av)).await {
        Ok(links) => Json(json!({ "av": av_binary().map(|p| p.display().to_string()), "clis": links })).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn link_cli(State(s): State<AppState>, Path(agent): Path<String>) -> Response {
    set_link(s, agent, true).await
}

async fn unlink_cli(State(s): State<AppState>, Path(agent): Path<String>) -> Response {
    set_link(s, agent, false).await
}
