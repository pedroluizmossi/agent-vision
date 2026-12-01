//! Sessões locais das CLIs (lista, busca, conversa, estatísticas, continuar) e a comunicação entre agents.

use av_core::{AgentKind, Manager, ManagerError, TaskSpec};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use super::{blocking, error, manager_error, project_paths, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/sessions", get(list_sessions))
        .route("/api/sessions/search", get(search_sessions))
        .route("/api/sessions/stats", get(sessions_stats))
        .route("/api/sessions/active", get(active_sessions))
        .route("/api/sessions/hook", post(session_hook).layer(axum::extract::DefaultBodyLimit::max(8192)))
        .route("/api/sessions/scan", post(scan_sessions))
        .route("/api/sessions/{agent}/{id}/stats", get(session_stats))
        .route("/api/sessions/{agent}/{id}/comms", get(session_comms))
        .route("/api/sessions/{agent}/{id}/info", get(session_info))
        .route("/api/tasks/{id}/comms", get(task_comms))
        .route("/api/comms/tree", get(comms_tree))
        .route("/api/comms/pending", get(comms_pending))
        .route("/api/sessions/{agent}/{id}", get(session_conversation))
        .route("/api/sessions/{agent}/{id}/continue", post(continue_session))
}

async fn list_sessions(State(s): State<AppState>) -> Response {
    let projects = match project_paths(&s) {
        Ok(projects) => projects,
        Err(err) => return manager_error(err),
    };
    let (reader, manager) = (s.sessions.clone(), s.manager.clone());
    let read = move || -> Result<_, ManagerError> {
        let mut list = reader.list(projects);
        list.set_task_ids(&manager.session_task_ids()?);
        Ok(list)
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(list)) => Json(list).into_response(),
        Ok(Err(err)) => manager_error(err),
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

#[derive(Deserialize)]
struct SessionSearchQuery {
    q: String,
    limit: Option<usize>,
}

/// Busca de texto nas sessões locais das CLIs (títulos e mensagens), só nos projetos cadastrados.
async fn search_sessions(State(s): State<AppState>, Query(q): Query<SessionSearchQuery>) -> Response {
    let projects = match project_paths(&s) {
        Ok(projects) => projects,
        Err(err) => return manager_error(err),
    };
    let reader = s.sessions.clone();
    let limit = q.limit.unwrap_or(30).min(200);
    match tokio::task::spawn_blocking(move || reader.search(projects, &q.q, limit)).await {
        Ok(hits) => Json(hits).into_response(),
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

/// Estatísticas das sessões locais já indexadas.
async fn sessions_stats(State(s): State<AppState>) -> Response {
    respond(s.manager.session_stats(None).await)
}

async fn session_stats(
    State(s): State<AppState>,
    Path((agent, id)): Path<(av_core::model::AgentKind, String)>,
) -> Response {
    match s.manager.session_stats(Some((agent, &id))).await {
        Ok(mut list) if !list.is_empty() => Json(list.remove(0)).into_response(),
        Ok(_) => error(StatusCode::NOT_FOUND, "sessão ainda não indexada"),
        Err(e) => manager_error(e),
    }
}

/// Pasta dentro de um dos projetos cadastrados (a mesma regra da leitura das sessões locais).
fn inside_projects(cwd: &str, projects: &[String]) -> bool {
    let cwd = cwd.trim_end_matches('/');
    projects
        .iter()
        .map(|p| p.trim_end_matches('/'))
        .filter(|p| !p.is_empty())
        .any(|root| cwd == root || cwd.strip_prefix(root).is_some_and(|rest| rest.starts_with('/')))
}

/// Sessão do índice cuja pasta (ou a da sessão mãe, se a filha não tiver) está num projeto
/// cadastrado. O índice não é limpo quando um projeto sai da lista; sem esta checagem, as rotas
/// que leem pelo índice abririam sessões de projetos removidos.
fn indexed_in_projects(
    manager: &Manager,
    agent: AgentKind,
    id: &str,
    projects: &[String],
) -> Result<Option<av_core::store::IndexedSession>, ManagerError> {
    let Some(found) = manager.indexed_session(agent, id)? else { return Ok(None) };
    let cwd = match (&found.cwd, &found.parent) {
        (Some(cwd), _) => Some(cwd.clone()),
        (None, Some(parent)) => manager.indexed_session(agent, parent)?.and_then(|p| p.cwd),
        (None, None) => None,
    };
    Ok(cwd.is_some_and(|cwd| inside_projects(&cwd, projects)).then_some(found))
}

/// Dados de uma sessão indexada no formato da lista (`GET /api/sessions`), com o pai: abre as sessões
/// filhas, que a lista não mostra.
async fn session_info(
    State(s): State<AppState>,
    Path((agent, id)): Path<(av_core::model::AgentKind, String)>,
) -> Response {
    let projects = match project_paths(&s) {
        Ok(projects) => projects,
        Err(err) => return manager_error(err),
    };
    let found = blocking(&s.manager, {
        let id = id.clone();
        move |m| indexed_in_projects(m, agent, &id, &projects)
    })
    .await;
    match found {
        Ok(Some(found)) => Json(serde_json::json!({
            "id": id,
            "agent": agent,
            "title": found.title,
            "cwd": found.cwd,
            "updated_at_ms": found.mtime * 1000,
            "archived": false,
            "parent": found.parent,
        }))
        .into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "sessão ainda não indexada"),
        Err(e) => manager_error(e),
    }
}

/// Quem criou a sessão, os subagentes dela e as mensagens trocadas com outras sessões.
async fn session_comms(
    State(s): State<AppState>,
    Path((agent, id)): Path<(av_core::model::AgentKind, String)>,
) -> Response {
    respond(blocking(&s.manager, move |m| m.session_comms(agent, &id)).await)
}

async fn task_comms(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.task_comms(id)).await)
}

#[derive(Deserialize)]
struct CommsTreeQuery {
    agent: Option<av_core::model::AgentKind>,
    id: Option<String>,
    task: Option<Uuid>,
}

/// Árvore de comunicação de uma sessão (`?agent=&id=`) ou de uma tarefa (`?task=`).
async fn comms_tree(State(s): State<AppState>, Query(q): Query<CommsTreeQuery>) -> Response {
    use av_core::comms::NodeRef;
    let node = match (q.task, q.agent, q.id) {
        (Some(id), _, _) => NodeRef::Task { id },
        (None, Some(agent), Some(id)) => NodeRef::Session { agent, id },
        _ => return error(StatusCode::BAD_REQUEST, "informe task ou agent e id"),
    };
    respond(blocking(&s.manager, move |m| m.comms_tree(&node)).await)
}

#[derive(Deserialize)]
struct PendingQuery {
    /// Envios dos últimos N dias (padrão 7).
    days: Option<u32>,
}

/// Mensagens entre agents que saíram e não chegaram.
async fn comms_pending(State(s): State<AppState>, Query(q): Query<PendingQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.comms_pending(q.days.unwrap_or(7))).await)
}

/// Recebe apenas sinais locais. A rota exige o token mestre pela ausência na tabela de escopos.
async fn session_hook(State(s): State<AppState>, Json(signal): Json<av_core::cli_hooks::SessionSignal>) -> Response {
    match blocking(&s.manager, move |m| m.observe_session_hook(signal)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct ActiveQuery {
    /// Arquivo mexido nos últimos N minutos (padrão 5).
    minutes: Option<u32>,
}

async fn active_sessions(State(s): State<AppState>, Query(q): Query<ActiveQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.active_sessions(q.minutes.unwrap_or(5))).await)
}

/// Indexa as sessões locais agora, sem esperar a próxima passada, num job (`sessions.scan`, decisão
/// 0017): a primeira passada num histórico grande demora. O resultado é o `ScanReport`.
async fn scan_sessions(State(s): State<AppState>) -> Response {
    let manager = s.manager.clone();
    super::jobs::accepted(s.manager.start_job(av_core::jobs::JobSpec::new("sessions.scan", ""), move |_| async move {
        let report = manager.scan_sessions().await?;
        Ok(serde_json::to_value(report).ok())
    }))
}

async fn session_conversation(
    State(s): State<AppState>,
    Path((agent, id)): Path<(av_core::model::AgentKind, String)>,
) -> Response {
    let projects = match project_paths(&s) {
        Ok(projects) => projects,
        Err(err) => return manager_error(err),
    };
    let reader = s.sessions.clone();
    let manager = s.manager.clone();
    // Sessão filha (fora da lista): o arquivo vem do índice do daemon, nunca do cliente.
    let read = move || match reader.conversation(projects.clone(), agent, &id)? {
        Some(events) => Ok(Some(events)),
        None => match indexed_in_projects(&manager, agent, &id, &projects).ok().flatten() {
            Some(found) => av_core::sessions::indexed_conversation(std::path::Path::new(&found.path), agent, &id).map(Some),
            None => Ok(None),
        },
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(Some(events))) => Json(events).into_response(),
        Ok(Ok(None)) => error(StatusCode::NOT_FOUND, "sessão não encontrada no histórico local"),
        Ok(Err(err)) => error(StatusCode::FORBIDDEN, &format!("não foi possível ler a sessão: {err}")),
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

#[derive(Deserialize)]
struct ContinueBody {
    prompt: String,
    #[serde(default)]
    autonomy: av_core::Autonomy,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
    #[serde(default)]
    role: Option<String>,
    /// Continua como chat do painel em vez de tarefa do quadro.
    #[serde(default)]
    chat: bool,
}

/// Continua uma sessão local da CLI como tarefa (ou chat do painel) do daemon, na pasta da sessão.
async fn continue_session(
    State(s): State<AppState>,
    caller: Option<axum::extract::Extension<crate::scopes::Caller>>,
    Path((agent, id)): Path<(av_core::model::AgentKind, String)>,
    Json(body): Json<ContinueBody>,
) -> Response {
    let caller = caller.map_or(crate::scopes::Caller::Master, |axum::extract::Extension(c)| c);
    let projects = match project_paths(&s) {
        Ok(projects) => projects,
        Err(err) => return manager_error(err),
    };
    let reader = s.sessions.clone();
    let session = id.clone();
    // A sessão continua na pasta e na conta (Claude Code) em que nasceu.
    let (cwd, account) = match tokio::task::spawn_blocking(move || reader.session_place(projects, agent, &session)).await {
        Ok(Some(place)) => place,
        Ok(None) => return error(StatusCode::NOT_FOUND, "sessão não encontrada nos projetos cadastrados"),
        Err(err) => return error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    };
    let spec = TaskSpec {
        agent,
        prompt: body.prompt,
        cwd,
        role: body.role.filter(|r| !r.trim().is_empty()),
        model: body.model.filter(|m| !m.trim().is_empty()),
        effort: body.effort,
        autonomy: body.autonomy,
        isolated: false,
        source: None,
        related: Vec::new(),
        preset_id: None,
        instructions: None,
        delegates_to: None,
        max_cost_usd: None,
        after: None,
        start_at: None,
        repeat_daily: false,
        auto_retry: 0,
        review_with: None,
        review_of: None,
        criteria: Vec::new(),
        timeout_secs: None,
        chat: body.chat,
        code_index: false,
        ai_memory: false,
        mcp_servers: Vec::new(),
        plugin_tools: Vec::new(),
        connections: None,
        skills: None,
        account,
    };
    if let Some(denied) = super::tasks::plugin_task_limits(&s, &caller, spec.autonomy, &spec.cwd) {
        return denied;
    }
    let options = av_core::SubmitOptions { meta: super::tasks::origin_meta(&caller).into_iter().collect(), ..Default::default() };
    match s.manager.continue_session_with(spec, id, options) {
        Ok(task) => (StatusCode::CREATED, Json(task)).into_response(),
        Err(e) => manager_error(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessao_do_indice_so_vale_dentro_de_um_projeto() {
        let projects = vec!["/home/u/proj/".to_owned(), String::new()];
        assert!(inside_projects("/home/u/proj", &projects));
        assert!(inside_projects("/home/u/proj/sub/", &projects));
        assert!(!inside_projects("/home/u/projeto", &projects));
        assert!(!inside_projects("/home/u", &projects));
        assert!(!inside_projects("/outro", &[]));
    }
}
