//! Projetos: cadastro, git, commits, pausa e índice de arquivos.

use axum::Extension;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::services::{lifecycle, service_error};
use super::{BaseQuery, blocking, manager_error, respond};
use crate::AppState;
use crate::scopes::Caller;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects/browse", get(browse_dirs))
        .route("/api/projects/{id}", put(update_project).delete(delete_project))
        .route("/api/projects/{id}/git", get(project_git))
        .route("/api/projects/{id}/changes", get(project_changes))
        .route("/api/projects/{id}/commits", get(project_commits))
        .route("/api/projects/{id}/pause", post(pause_project))
        .route("/api/projects/{id}/file-index", get(project_file_index))
        .route("/api/projects/{id}/base", get(project_file_base))
}

async fn list_projects(State(s): State<AppState>) -> Response {
    respond(s.manager.projects())
}

#[derive(Deserialize)]
struct ProjectBody {
    path: String,
    name: Option<String>,
}

#[derive(Deserialize)]
struct ProjectUpdate {
    name: Option<String>,
    instructions: Option<String>,
    defaults: Option<av_core::ProjectDefaults>,
    /// Conexões e skills que o projeto entrega às tarefas e ao terminal (decisão 0013).
    connections: Option<Vec<String>>,
    skills: Option<Vec<String>>,
    /// Recusa provedor externo no diário (decisão 0014). Só o token mestre muda: afrouxar deixa o
    /// conteúdo do projeto sair da máquina.
    local_summaries: Option<bool>,
}

async fn update_project(
    State(s): State<AppState>,
    caller: Option<Extension<Caller>>,
    Path(id): Path<Uuid>,
    Json(body): Json<ProjectUpdate>,
) -> Response {
    let caller = caller.map_or(Caller::Master, |Extension(c)| c);
    let tools = body.connections.is_some() || body.skills.is_some();
    if let Some(denied) = super::tools_need_master(&caller, tools || body.local_summaries.is_some()) {
        return denied;
    }
    let mut updated = s.manager.update_project(id, body.name, body.instructions, body.defaults);
    if let (Ok(_), Some(local)) = (&updated, body.local_summaries) {
        updated = s.manager.set_project_local_summaries(id, local);
    }
    match updated {
        Ok(_) if tools => respond(s.manager.set_project_tools(id, body.connections, body.skills)),
        other => respond(other),
    }
}

async fn create_project(State(s): State<AppState>, Json(body): Json<ProjectBody>) -> Response {
    match s.manager.add_project(&body.path, body.name) {
        Ok(project) => (StatusCode::CREATED, Json(project)).into_response(),
        Err(e) => manager_error(e),
    }
}

/// Subpastas do host para escolher o caminho de um projeto novo no navegador. Sem linha em `scopes.rs`:
/// só o token mestre lista pastas (ver `manager/browse.rs`).
#[derive(Deserialize)]
struct BrowseQuery {
    path: Option<String>,
}

async fn browse_dirs(State(s): State<AppState>, Query(q): Query<BrowseQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.browse_dirs(q.path.as_deref())).await)
}

async fn delete_project(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    lifecycle(s, true, move |s| async move {
        let configs = match blocking(&s.manager, move |m| m.services(Some(id))).await {
            Ok(configs) => configs,
            Err(e) => return manager_error(e),
        };
        let stopped = futures_util::future::join_all(
            configs.iter().map(|config| s.services.stop_for_delete(config.id)),
        )
        .await;
        if let Some(e) = stopped.into_iter().find_map(Result::err) {
            return service_error(e);
        }
        match blocking(&s.manager, move |m| m.remove_project(id)).await {
            Ok(()) => {
                for config in configs {
                    s.services.forget(config.id);
                }
                StatusCode::NO_CONTENT.into_response()
            }
            Err(e) => manager_error(e),
        }
    })
    .await
}

async fn project_git(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.project_git(id).await)
}

async fn project_file_base(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<BaseQuery>,
) -> Response {
    respond(s.manager.project_file_base(id, q.path).await)
}

async fn project_file_index(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.project_file_index(id).await {
        Ok((files, truncated)) => Json(json!({ "files": files, "truncated": truncated })).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct CommitsQuery {
    limit: Option<usize>,
}

async fn project_commits(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<CommitsQuery>) -> Response {
    respond(s.manager.project_commits(id, q.limit.unwrap_or(30)).await)
}

#[derive(Deserialize)]
struct PauseBody {
    paused: bool,
}

async fn pause_project(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<PauseBody>) -> Response {
    respond(s.manager.set_project_paused(id, body.paused))
}

async fn project_changes(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.project_changes(id).await)
}
