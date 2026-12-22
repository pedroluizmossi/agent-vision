//! Projetos: cadastro, git, commits, pausa e índice de arquivos.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::jobs::accepted;
use super::services::{lifecycle, service_error};
use super::{ApiResult, BaseQuery, blocking, respond};
use crate::AppState;
use av_core::git_remote::Source;
use crate::project_context::ContextRequest;
use crate::scopes::Caller;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/workspaces", get(workspaces).post(create_workspace))
        .route("/api/workspaces/{id}", put(update_workspace).delete(delete_workspace))
        .route("/api/workspaces/{id}/chats", post(open_workspace_chat))
        .route("/api/projects/{id}/workspace-source", put(workspace_source))
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects/browse", get(browse_dirs))
        .route("/api/projects/discover", get(discover_projects))
        .route("/api/projects/clone", post(clone_project))
        .route("/api/projects/{id}/fetch", post(fetch_project))
        .route("/api/projects/{id}", put(update_project).delete(delete_project))
        .route("/api/projects/{id}/context", post(project_context))
        .route("/api/projects/{id}/git", get(project_git))
        .route("/api/projects/{id}/changes", get(project_changes))
        .route("/api/projects/{id}/commits", get(project_commits))
        .route("/api/projects/{id}/pause", post(pause_project))
        .route("/api/projects/{id}/check", put(project_check))
        .route("/api/projects/{id}/file-index", get(project_file_index))
        .route("/api/projects/{id}/base", get(project_file_base))
}

async fn workspaces(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.workspaces()).await)
}

async fn create_workspace(State(s): State<AppState>, caller: Caller, Json(body): Json<av_core::Workspace>) -> Response {
    save_workspace(s, caller, None, body).await
}

async fn update_workspace(
    State(s): State<AppState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(body): Json<av_core::Workspace>,
) -> Response {
    save_workspace(s, caller, Some(id), body).await
}

async fn save_workspace(s: AppState, caller: Caller, id: Option<Uuid>, mut body: av_core::Workspace) -> Response {
    if !caller.is_master() {
        let old = match id {
            Some(id) => match blocking(&s.manager, |m| m.workspaces()).await {
                Ok(list) => list.into_iter().find(|w| w.id == id).unwrap_or_default(),
                Err(e) => return super::manager_error(e),
            },
            None => av_core::Workspace::default(),
        };
        if old.revision != body.revision
            || old.projects != body.projects
            || old.connections != body.connections
            || old.skills != body.skills
            || old.shared_folders != body.shared_folders
        {
            return crate::scopes::forbidden("só o token mestre altera vínculos, ferramentas e pastas compartilhadas");
        }
        body.projects = old.projects;
    }
    // A exclusão de projeto segura o lado exclusivo até remover os serviços e o cadastro.
    lifecycle(s, false, move |s| async move {
        respond(blocking(&s.manager, move |m| m.save_workspace(id, body)).await)
    }).await
}

async fn delete_workspace(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.delete_workspace(id)).await)
}

/// Conversa no espaço (ADR 0056). Sem linha em `scopes.rs`: a conversa alcança as pastas de todos os projetos do
/// espaço, então só o token mestre a abre.
async fn open_workspace_chat(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<av_core::WorkspaceChatInput>,
) -> ApiResult {
    let task = blocking(&s.manager, move |m| m.open_workspace_chat(id, input)).await?;
    Ok((StatusCode::CREATED, Json(task)).into_response())
}

async fn workspace_source(State(s): State<AppState>, Path(id): Path<Uuid>, Json(source): Json<Option<Uuid>>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_workspace_source(id, source)).await)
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
}

async fn update_project(
    State(s): State<AppState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(body): Json<ProjectUpdate>,
) -> Response {
    let tools = body.connections.is_some() || body.skills.is_some();
    if let Some(denied) = super::tools_need_master(&caller, tools) {
        return denied;
    }
    let updated = s.manager.update_project(id, body.name, body.instructions, body.defaults);
    match updated {
        Ok(_) if tools => respond(s.manager.set_project_tools(id, body.connections, body.skills)),
        other => respond(other),
    }
}

#[derive(Deserialize)]
struct CloneBody {
    url: String,
    #[serde(flatten)]
    options: av_core::manager::CloneOptions,
}

/// Quem não é o mestre só fala com os servidores que o usuário liberou: o clone usa o login do git dele.
fn host_denied(s: &AppState, caller: &Caller, source: &Source) -> Option<Response> {
    (!caller.is_master() && !source.allowed_by(&s.system.clone_hosts)).then(|| {
        crate::scopes::forbidden(&format!("o servidor {} não está em AV_CLONE_HOSTS", source.host))
    })
}

async fn clone_project(State(s): State<AppState>, caller: Caller, Json(body): Json<CloneBody>) -> ApiResult {
    let source = Source::parse(&body.url)?;
    if let Some(denied) = host_denied(&s, &caller, &source) {
        return Ok(denied);
    }
    if body.options.into.as_deref().is_some_and(|into| !into.trim().is_empty()) && !caller.is_master() {
        return Ok(crate::scopes::forbidden("só o token mestre escolhe a pasta de destino"));
    }
    Ok(accepted(s.manager.clone_project(source, body.options)?))
}

async fn fetch_project(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult {
    if let Some(origin) = s.manager.project(id)?.origin
        && let Some(denied) = host_denied(&s, &caller, &Source::parse(&origin.url)?)
    {
        return Ok(denied);
    }
    Ok(accepted(s.manager.fetch_project(id)?))
}

async fn create_project(State(s): State<AppState>, Json(body): Json<ProjectBody>) -> ApiResult {
    let project = s.manager.add_project(&body.path, body.name)?;
    Ok((StatusCode::CREATED, Json(project)).into_response())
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

/// Projetos dentro de uma pasta, para cadastrar vários de uma vez. Só o token mestre, como a listagem acima.
#[derive(Deserialize)]
struct DiscoverQuery {
    path: String,
}

async fn discover_projects(State(s): State<AppState>, Query(q): Query<DiscoverQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.discover_projects(&q.path)).await)
}

#[derive(Deserialize)]
struct DeleteQuery {
    /// Apaga também a pasta, se foi o agent-vision que a clonou e nada nela falta no remoto.
    #[serde(default)]
    files: bool,
}

async fn delete_project(
    State(s): State<AppState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Query(DeleteQuery { files }): Query<DeleteQuery>,
) -> Response {
    if files && !caller.is_master() {
        return crate::scopes::forbidden("só o token mestre apaga a pasta de um projeto");
    }
    lifecycle(s, true, move |s| async move {
        if !caller.is_master() {
            match blocking(&s.manager, move |m| m.workspaces()).await {
                Ok(list) if list.iter().any(|w| w.projects.contains(&id)) =>
                    return crate::scopes::forbidden("só o token mestre pode desvincular projetos"),
                Err(e) => return super::manager_error(e),
                _ => {}
            }
        }
        let deleted: ApiResult = async {
            // Antes de parar os serviços: uma recusa deixa tudo como estava.
            if files {
                blocking(&s.manager, move |m| m.check_project_files(id)).await?;
            }
            let configs = blocking(&s.manager, move |m| m.services(Some(id))).await?;
            let stopped = futures_util::future::join_all(
                configs.iter().map(|config| s.services.stop_for_delete(config.id)),
            )
            .await;
            if let Some(e) = stopped.into_iter().find_map(Result::err) {
                return Err(service_error(e).into());
            }
            blocking(&s.manager, move |m| if files { m.remove_project_files(id) } else { m.remove_project(id) }).await?;
            for config in configs {
                s.services.forget(config.id);
            }
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        .await;
        deleted.into_response()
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

async fn project_file_index(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<serde_json::Value>> {
    let (files, truncated) = s.manager.project_file_index(id).await?;
    Ok(Json(json!({ "files": files, "truncated": truncated })))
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

#[derive(Deserialize)]
struct CheckBody {
    /// `cargo`, `python`, `go`, `node` ou `custom`; `null` desliga.
    check: Option<String>,
    /// O comando, quando `check` é `custom`.
    #[serde(default)]
    command: Option<String>,
}

/// A suíte que o daemon roda antes de aceitar a entrega de uma tarefa planejada. Sem linha em `scopes.rs`:
/// a suíte executa código do projeto, então só o token mestre a escolhe.
async fn project_check(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<CheckBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_project_check(id, body.check, body.command)).await)
}

async fn pause_project(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<PauseBody>) -> Response {
    respond(s.manager.set_project_paused(id, body.paused))
}

async fn project_changes(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.project_changes(id).await)
}

/// Texto das referências `@tarefa` e `@git` para o pedido (`crate::project_context`). Sem linha em
/// `scopes.rs`: só o token mestre lê outras tarefas e a pasta por aqui.
async fn project_context(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<ContextRequest>,
) -> Response {
    let items = blocking(&s.manager, move |m| crate::project_context::resolve(m, id, &body)).await;
    respond(items.map(|items| json!({ "items": items })))
}
