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
use super::{error, ApiResult, BaseQuery, blocking, respond};
use crate::AppState;
use av_core::git::graph::Scope;
use av_core::git_remote::Source;
use crate::project_context::ContextRequest;
use crate::scopes::Caller;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/workspaces", get(workspaces).post(create_workspace))
        .route("/api/workspaces/{id}", put(update_workspace).delete(delete_workspace))
        .route("/api/workspaces/import", post(import_workspace))
        .route("/api/workspaces/{id}/export", post(export_workspace))
        .route("/api/workspaces/{id}/chats", post(open_workspace_chat))
        .route("/api/projects/{id}/workspace-source", put(workspace_source))
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects/browse", get(browse_dirs))
        .route("/api/projects/discover", get(discover_projects))
        .route("/api/projects/clone", post(clone_project))
        .route("/api/projects/{id}/fetch", post(fetch_project))
        .route("/api/projects/{id}", put(update_project).delete(delete_project))
        .route("/api/projects/{id}/context", post(project_context))
        .route("/api/projects/{id}/context-items", get(context_items))
        .route("/api/projects/{id}/commands", get(known_commands))
        .route("/api/projects/{id}/git", get(project_git))
        .route("/api/projects/{id}/branches", get(project_branches))
        .route("/api/projects/{id}/pulls", get(project_pulls))
        .route("/api/projects/{id}/pulls/{number}", get(project_pull))
        .route("/api/projects/{id}/changes", get(project_changes))
        .route("/api/projects/{id}/commits", get(project_commits))
        .route("/api/projects/{id}/commits/{commit}", get(project_commit))
        .route("/api/projects/{id}/history", get(project_history))
        .route("/api/projects/{id}/pause", post(pause_project))
        .route("/api/projects/{id}/check", put(project_check))
        .route("/api/projects/{id}/file-index", get(project_file_index))
        .route("/api/projects/{id}/file-status", get(project_file_status))
        .route("/api/projects/{id}/base", get(project_file_base))
}

#[derive(Deserialize)]
struct PullsQuery {
    /// `open` (o padrão) ou `merged`.
    #[serde(default)]
    state: Option<String>,
}

/// Os pull requests do repositório do projeto, pelo provedor dele, sem os checks.
async fn project_pulls(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<PullsQuery>) -> Response {
    let merged = match q.state.as_deref() {
        None | Some("open") => false,
        Some("merged") => true,
        Some(_) => return error(StatusCode::BAD_REQUEST, "`state` precisa ser `open` ou `merged`"),
    };
    let found = s.manager.project_pulls(id, merged).await;
    respond(found.map(|list| serde_json::json!({ "pulls": list.iter().map(|p| p.to_value()).collect::<Vec<_>>() })))
}

/// Um pull request do repositório do projeto, com os checks do último commit.
async fn project_pull(State(s): State<AppState>, Path((id, number)): Path<(Uuid, u32)>) -> Response {
    respond(s.manager.project_pull(id, number).await.map(|pull| serde_json::json!({ "pull": pull.to_value() })))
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

#[derive(Deserialize)]
struct WorkspaceFile {
    path: String,
    #[serde(default)]
    overwrite: bool,
}

/// O `.code-workspace` do VS Code. Sem linha em `scopes.rs`, aqui e no exportar: leem e gravam no disco do usuário.
async fn import_workspace(State(s): State<AppState>, Json(body): Json<WorkspaceFile>) -> Response {
    lifecycle(s, false, move |s| async move {
        respond(blocking(&s.manager, move |m| m.import_code_workspace(&body.path)).await)
    }).await
}

async fn export_workspace(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<WorkspaceFile>) -> ApiResult {
    let path = blocking(&s.manager, move |m| m.export_code_workspace(id, &body.path, body.overwrite)).await?;
    Ok(Json(serde_json::json!({ "path": path })).into_response())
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
    respond(blocking(&s.manager, |m| m.projects()).await)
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
    respond(blocking(&s.manager, move |m| {
        // Antes de gravar o resto: uma lista recusada não pode deixar a mudança pela metade.
        let invalid = av_core::ManagerError::Invalid;
        body.connections.as_deref().map(|list| av_core::connections::validate_names(list, "conexões do projeto")).transpose().map_err(invalid)?;
        body.skills.as_deref().map(|list| av_core::skills::validate_names(list, "skills do projeto")).transpose().map_err(invalid)?;
        let updated = m.update_project(id, body.name, body.instructions, body.defaults)?;
        if tools { m.set_project_tools(id, body.connections, body.skills) } else { Ok(updated) }
    }).await)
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
    let project = blocking(&s.manager, move |m| m.add_project(&body.path, body.name)).await?;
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
    if let Some(refused) = q.check() {
        return refused;
    }
    respond(s.manager.project_file_base(id, q.path).await)
}

/// As branches de onde uma worktree pode partir; `null` fora de um repositório.
async fn project_branches(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.project_branches(id).await)
}

async fn project_file_index(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<serde_json::Value>> {
    let (files, truncated) = s.manager.project_file_index(id).await?;
    Ok(Json(json!({ "files": files, "truncated": truncated })))
}

/// Que arquivos mudaram desde o HEAD, sem o diff. `git: false` fora de um repositório.
async fn project_file_status(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<serde_json::Value>> {
    let status = s.manager.project_file_status(id).await?;
    let git = status.is_some();
    let (files, truncated) = status.unwrap_or_default();
    Ok(Json(json!({ "git": git, "files": files, "truncated": truncated })))
}

#[derive(Deserialize)]
struct CommitsQuery {
    limit: Option<usize>,
}

async fn project_commits(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<CommitsQuery>) -> Response {
    respond(s.manager.project_commits(id, q.limit.unwrap_or(30)).await)
}

#[derive(Deserialize)]
struct HistoryQuery {
    limit: Option<usize>,
    #[serde(default)]
    all: bool,
    /// O `tips` da última resposta: se nada mudou, ela volta sem os commits.
    known: Option<String>,
}

async fn project_history(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<HistoryQuery>) -> Response {
    let scope = if q.all { Scope::All } else { Scope::Current };
    respond(s.manager.project_history(id, scope, q.limit.unwrap_or(100), q.known).await)
}

async fn project_commit(State(s): State<AppState>, Path((id, commit)): Path<(Uuid, String)>) -> Response {
    respond(s.manager.project_commit(id, commit).await)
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
    respond(blocking(&s.manager, move |m| m.set_project_paused(id, body.paused)).await)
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
) -> ApiResult {
    let fetched = crate::project_context::fetch(&s, id, &body).await?;
    let items = blocking(&s.manager, move |m| crate::project_context::resolve(m, id, &body, &fetched)).await?;
    Ok(Json(json!({ "items": items })).into_response())
}

#[derive(Deserialize)]
struct CommandsQuery {
    agent: av_core::AgentKind,
}

/// Os comandos de barra que a CLI disse ter neste projeto, para o campo de um chat que ainda não abriu.
async fn known_commands(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<CommandsQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.known_commands(id, q.agent)).await.map(|commands| json!({ "commands": commands })))
}

#[derive(Deserialize)]
struct ContextItemsQuery {
    provider: av_core::integrations::ProviderId,
    #[serde(default)]
    q: String,
}

/// O que um plugin com `context_items` oferece ao `@`. Sem linha em `scopes.rs`, como a leitura do contexto.
async fn context_items(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<ContextItemsQuery>) -> Response {
    respond(s.manager.context_items(id, &q.provider, &q.q).await.map(|items| json!({ "items": items })))
}
