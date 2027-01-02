//! Sessões locais das CLIs (lista, busca, conversa, estatísticas, continuar, pastas sugeridas como projeto) e a
//! comunicação entre agents.

use av_core::{AgentKind, Manager, ManagerError, TaskSpec};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use av_core::sessions::inside_projects;

use super::{ApiResult, blocking, error, off_runtime, project_paths, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/sessions", get(list_sessions))
        .route("/api/sessions/search", get(search_sessions))
        .route("/api/sessions/stats", get(sessions_stats))
        .route("/api/sessions/active", get(active_sessions))
        .route("/api/sessions/hook", post(session_hook).layer(axum::extract::DefaultBodyLimit::max(8192)))
        .route("/api/sessions/scan", post(scan_sessions))
        .route("/api/sessions/folders", get(session_folders))
        .route("/api/sessions/{agent}/{id}/stats", get(session_stats))
        .route("/api/sessions/{agent}/{id}/comms", get(session_comms))
        .route("/api/sessions/{agent}/{id}/info", get(session_info))
        .route("/api/tasks/{id}/comms", get(task_comms))
        .route("/api/comms/tree", get(comms_tree))
        .route("/api/comms/pending", get(comms_pending))
        .route("/api/sessions/{agent}/{id}", get(session_conversation))
        .route("/api/sessions/{agent}/{id}/continue", post(continue_session))
}

async fn list_sessions(State(s): State<AppState>) -> ApiResult {
    let projects = project_paths(&s).await?;
    let reader = s.sessions.clone();
    let list = blocking(&s.manager, move |manager| {
        let mut list = reader.list(projects);
        list.set_task_ids(&manager.session_task_ids()?);
        Ok(list)
    })
    .await?;
    Ok(Json(list).into_response())
}

/// Pastas com sessões das CLIs que ainda não são projetos, para o assistente sugerir. Só caminho, CLIs e
/// data; olha fora dos projetos cadastrados, então é só do token mestre (fora de `scopes::ROUTES`).
async fn session_folders(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.session_folders()).await)
}

#[derive(Deserialize)]
struct SessionSearchQuery {
    project: Option<String>,
    q: String,
    limit: Option<usize>,
}

/// Busca de texto nas sessões locais das CLIs (títulos e mensagens), só nos projetos cadastrados.
async fn search_sessions(State(s): State<AppState>, Query(q): Query<SessionSearchQuery>) -> ApiResult {
    let projects = project_paths(&s).await?;
    let reader = s.sessions.clone();
    let limit = q.limit.unwrap_or(30).min(200);
    let scope = super::tasks::project_scope(q.project)?;
    let hits = blocking(&s.manager, move |manager| {
        Ok(match scope {
            Some(scope) => reader.search_in(projects, &q.q, limit, manager.scope_matcher(scope)?),
            None => reader.search(projects, &q.q, limit),
        })
    }).await?;
    Ok(Json(hits).into_response())
}

/// Estatísticas das sessões locais já indexadas.
async fn sessions_stats(State(s): State<AppState>) -> Response {
    respond(s.manager.session_stats(None).await)
}

async fn session_stats(
    State(s): State<AppState>,
    Path((agent, id)): Path<(av_core::model::AgentKind, String)>,
) -> ApiResult {
    let mut list = s.manager.session_stats(Some((agent, &id))).await?;
    if list.is_empty() {
        return Err(error(StatusCode::NOT_FOUND, "sessão ainda não indexada").into());
    }
    Ok(Json(list.remove(0)).into_response())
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
) -> ApiResult {
    let projects = project_paths(&s).await?;
    let reader = s.sessions.clone();
    let found = blocking(&s.manager, {
        let id = id.clone();
        move |m| {
            let Some(mut found) = indexed_in_projects(m, agent, &id, &projects)? else {
                return Ok(None);
            };
            let desktop = if agent == AgentKind::ClaudeCode && found.parent.is_none() {
                reader.desktop_for_indexed(&id, &mut found, &projects)
            } else {
                None
            };
            Ok(Some((found, desktop)))
        }
    })
    .await?;
    let Some((found, desktop)) = found else {
        return Err(error(StatusCode::NOT_FOUND, "sessão ainda não indexada").into());
    };
    let mut info = serde_json::json!({
        "id": id,
        "agent": agent,
        "title": found.title,
        "cwd": found.cwd,
        "updated_at_ms": found.mtime * 1000,
        "archived": desktop.as_ref().is_some_and(|d| d.archived),
        "parent": found.parent,
    });
    if let Some(desktop) = desktop {
        info["desktop"] = serde_json::json!(desktop);
    }
    Ok(Json(info).into_response())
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
async fn session_hook(State(s): State<AppState>, Json(signal): Json<av_core::cli_hooks::SessionSignal>) -> ApiResult<StatusCode> {
    blocking(&s.manager, move |m| m.observe_session_hook(signal)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ActiveQuery {
    /// Arquivo mexido nos últimos N minutos (padrão 5).
    minutes: Option<u32>,
}

async fn active_sessions(State(s): State<AppState>, Query(q): Query<ActiveQuery>) -> Response {
    let reader = s.sessions.clone();
    respond(
        blocking(&s.manager, move |m| {
            let mut sessions = m.active_sessions(q.minutes.unwrap_or(5))?;
            let projects: Vec<_> = m.projects()?.into_iter().map(|p| p.path).collect();
            reader.label_active(&mut sessions, &projects);
            Ok(sessions)
        })
        .await,
    )
}

/// Indexa as sessões locais agora, sem esperar a próxima passada, num job (`sessions.scan`, decisão
/// 0017): a primeira passada num histórico grande demora. O resultado é o `ScanReport`.
async fn scan_sessions(State(s): State<AppState>) -> Response {
    let manager = s.manager.clone();
    super::jobs::accepted(s.manager.start_job(av_core::jobs::JobSpec::new("sessions.scan", ""), move |_| async move {
        let report = manager.scan_sessions().await?;
        manager.refresh_all_cli_limits().await;
        Ok(serde_json::to_value(report).ok())
    }))
}

async fn session_conversation(
    State(s): State<AppState>,
    Path((agent, id)): Path<(av_core::model::AgentKind, String)>,
) -> ApiResult {
    let projects = project_paths(&s).await?;
    let reader = s.sessions.clone();
    // Sessão filha (fora da lista): o arquivo vem do índice do daemon, nunca do cliente.
    let read = move |m: &Manager| match reader.conversation(projects.clone(), agent, &id) {
        Ok(Some(mut events)) => {
            m.origins_of_task_session(&id, &mut events)?;
            Ok(Ok(Some(events)))
        }
        Ok(None) => Ok(match indexed_in_projects(m, agent, &id, &projects)? {
            Some(found) => av_core::sessions::indexed_conversation(std::path::Path::new(&found.path), agent, &id).map(Some),
            None => Ok(None),
        }),
        listed => Ok(listed),
    };
    Ok(match blocking(&s.manager, read).await? {
        Ok(Some(events)) => Json(events).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "sessão não encontrada no histórico local"),
        Err(err) => error(StatusCode::FORBIDDEN, &format!("não foi possível ler a sessão: {err}")),
    })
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
    /// Outra CLI (ADR 0049): a conversa segue nela, com o histórico da sessão nas instruções, em vez de retomar a
    /// sessão. A mesma CLI da sessão, ou nada, retoma como antes.
    #[serde(default)]
    to: Option<AgentKind>,
    /// Arquivos da mensagem, de `POST /api/attachments`. Como no envio de uma tarefa, só com o token mestre.
    #[serde(default)]
    attachments: Vec<String>,
    #[serde(default)]
    parts: Vec<av_core::model::MessagePart>,
}

/// Continua uma sessão local da CLI como tarefa (ou chat) do daemon, na pasta da sessão e com o nome dela. A tarefa
/// guarda de onde veio em `meta` (`handoff.agent`, `handoff.session`).
async fn continue_session(
    State(s): State<AppState>,
    caller: crate::scopes::Caller,
    Path((agent, id)): Path<(av_core::model::AgentKind, String)>,
    Json(mut body): Json<ContinueBody>,
) -> ApiResult {
    body.parts = caller.accept_parts(body.parts)?;
    if !body.attachments.is_empty() && !caller.is_master() {
        return Err(crate::scopes::forbidden("só o token mestre anexa arquivos").into());
    }
    let projects = project_paths(&s).await?;
    let reader = s.sessions.clone();
    let session = id.clone();
    // A sessão continua na pasta e na conta (Claude Code) em que nasceu.
    let Some(place) = off_runtime(move || reader.session_place(projects, agent, &session)).await? else {
        return Err(error(StatusCode::NOT_FOUND, "sessão não encontrada nos projetos cadastrados").into());
    };
    if let Some(to) = body.to.filter(|to| *to != agent) {
        return hand_off(s, caller, agent, id, to, place, body).await;
    }
    let spec = TaskSpec {
        base_branch: None,
        shared_dirs: Vec::new(),
        panels: false,
        agent,
        prompt: body.prompt,
        cwd: place.cwd,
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
        after: None,
        start_at: None,
        repeat_daily: false,
        auto_retry: 0,
        review_with: None,
        review_of: None,
        criteria: Vec::new(),
        timeout_secs: None,
        chat: body.chat,
        chat_kind: Default::default(),
        mcp_servers: Vec::new(),
        plugin_tools: Vec::new(),
        connections: None,
        skills: None,
        account: place.account,
        chosen_by: None,
        parts: body.parts,
    };
    if let Some(denied) = super::tasks::plugin_task_limits(&s, &caller, spec.autonomy, &spec.cwd).await {
        return Err(denied.into());
    }
    let meta = origin(&caller, agent, &id);
    let options = av_core::SubmitOptions { meta, attachments: body.attachments, from_user: caller.is_master(), origin: caller.origin(), plugin: caller.plugin(), ..Default::default() };
    let manager = s.manager.clone();
    let task = blocking(&manager, move |m| {
        let task = m.continue_session_with(spec, id, options)?;
        Ok(named(m, task, place.title))
    })
    .await?;
    Ok((StatusCode::CREATED, Json(task)).into_response())
}

/// O `meta` de quem continua uma sessão: quem pediu e a sessão de onde a conversa veio.
fn origin(caller: &crate::scopes::Caller, agent: AgentKind, id: &str) -> std::collections::BTreeMap<String, String> {
    let mut meta: std::collections::BTreeMap<String, String> = super::tasks::origin_meta(caller).into_iter().collect();
    meta.insert("handoff.agent".into(), agent.as_str().into());
    meta.insert("handoff.session".into(), id.into());
    meta
}

/// O nome da sessão na conversa nova. Ela já está rodando aqui: um nome que não serve não pode virar erro do pedido,
/// que quem chamou repetiria, abrindo outra conversa na mesma sessão.
fn named(manager: &Manager, task: av_core::Task, title: Option<String>) -> av_core::Task {
    let Some(title) = title.as_deref().and_then(short_title) else { return task };
    match manager.rename_task(task.id, Some(title)) {
        Ok(named) => named,
        Err(e) => {
            tracing::warn!(task = %task.id, "a conversa ficou sem o nome da sessão: {e}");
            task
        }
    }
}

/// O título da sessão é o começo do primeiro pedido e pode passar do limite do nome de uma tarefa.
fn short_title(title: &str) -> Option<String> {
    let title = title.trim();
    if title.chars().count() <= av_core::MAX_TITLE_CHARS {
        return (!title.is_empty()).then(|| title.to_owned());
    }
    let cut: String = title.chars().take(av_core::MAX_TITLE_CHARS - 1).collect();
    Some(format!("{}…", cut.trim_end()))
}

/// Uma tarefa nova em `to`, na pasta da sessão, com o histórico dela nas instruções ([`av_core::handoff`]).
async fn hand_off(
    s: AppState,
    caller: crate::scopes::Caller,
    from: AgentKind,
    id: String,
    to: AgentKind,
    place: av_core::sessions::SessionPlace,
    body: ContinueBody,
) -> ApiResult {
    let projects = project_paths(&s).await?;
    let reader = s.sessions.clone();
    let session = id.clone();
    let read = move || reader.conversation(projects, from, &session);
    let events: Vec<_> = match off_runtime(read).await? {
        Ok(Some(events)) => events.iter().map(|e| e.kind().clone()).collect(),
        Ok(None) => return Err(error(StatusCode::NOT_FOUND, "sessão não encontrada no histórico local").into()),
        Err(err) => return Err(error(StatusCode::FORBIDDEN, &format!("não foi possível ler a sessão: {err}")).into()),
    };
    let instructions = av_core::handoff::handoff_instructions(from, place.title.as_deref(), &events);
    let spec = TaskSpec {
        base_branch: None,
        shared_dirs: Vec::new(),
        panels: false,
        agent: to,
        prompt: body.prompt,
        cwd: place.cwd,
        role: body.role.filter(|r| !r.trim().is_empty()),
        model: body.model,
        effort: body.effort,
        autonomy: body.autonomy,
        isolated: false,
        source: None,
        related: Vec::new(),
        preset_id: None,
        instructions: Some(instructions),
        delegates_to: None,
        after: None,
        start_at: None,
        repeat_daily: false,
        auto_retry: 0,
        review_with: None,
        review_of: None,
        criteria: Vec::new(),
        timeout_secs: None,
        chat: body.chat,
        chat_kind: Default::default(),
        mcp_servers: Vec::new(),
        plugin_tools: Vec::new(),
        connections: None,
        skills: None,
        // Ida para o Claude Code: a conta sai do projeto e dos padrões, como em qualquer envio.
        account: None,
        chosen_by: None,
        parts: body.parts,
    };
    if let Some(denied) = super::tasks::plugin_task_limits(&s, &caller, spec.autonomy, &spec.cwd).await {
        return Err(denied.into());
    }
    let meta = origin(&caller, from, &id);
    let options = av_core::SubmitOptions { meta, attachments: body.attachments, from_user: caller.is_master(), origin: caller.origin(), plugin: caller.plugin(), ..Default::default() };
    let manager = s.manager.clone();
    let task = blocking(&manager, move |m| {
        let (task, _) = m.submit_with(spec, options)?;
        m.cancel_session_resume(from, &id);
        Ok(named(m, task, place.title))
    })
    .await?;
    Ok((StatusCode::CREATED, Json(task)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titulo_longo_da_sessao_cabe_no_nome_da_tarefa() {
        let max = av_core::MAX_TITLE_CHARS;
        assert_eq!(short_title(" Ajustar o login ").as_deref(), Some("Ajustar o login"));
        assert_eq!(short_title(&"é".repeat(max)), Some("é".repeat(max)));
        assert_eq!(short_title(&"é".repeat(max + 1)), Some(format!("{}…", "é".repeat(max - 1))));
        assert_eq!(short_title("  "), None);
    }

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
