//! Daemon do agent-vision: expõe o [`Manager`] via HTTP (REST) e WebSocket.
//!
//! Ele é o dono dos processos dos agents. A CLI `av` e o app Tauri são só clientes,
//! então fechar a UI não interrompe nada.

#[cfg(unix)]
mod editor;
mod files;
mod mcp;
mod integrations;
mod terminal;
mod webhook;

use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;

use av_core::{AgentKind, BusMessage, Manager, ManagerError, PresetInput, TemplateInput, ProjectScope, TaskFilter, TaskSpec};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use tower_http::cors::CorsLayer;
use uuid::Uuid;

use crate::terminal::{Attach, Chunk, TerminalError, TerminalSpec, Terminals};

pub const DEFAULT_ADDR: &str = "127.0.0.1:7317";

/// Origens de navegador aceitas por padrão: dev server do Vite e o webview do Tauri.
const DEFAULT_ORIGINS: &[&str] = &[
    "http://localhost:1420",
    "http://127.0.0.1:1420",
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
];

#[derive(Debug, Clone)]
pub struct Config {
    pub addr: SocketAddr,
    pub db_path: PathBuf,
    pub allowed_origins: Vec<String>,
    /// Editor de "Abrir no editor" (`AV_EDITOR`, padrão `code`): programa e argumentos.
    pub editor: Vec<String>,
    /// Intervalo da indexação das sessões locais (`AV_SESSION_SCAN_SECS`, padrão 60; 0 desliga).
    pub session_scan_secs: u64,
    /// Intervalo do laço quente, que relê só as sessões mexidas há pouco (`AV_SESSION_WATCH_SECS`,
    /// padrão 3; 0 desliga).
    pub session_watch_secs: u64,
    pub limits: av_core::Limits,
}

/// Intervalo padrão da indexação das sessões locais.
const DEFAULT_SESSION_SCAN_SECS: u64 = 60;

/// Intervalo padrão do laço quente das sessões locais.
const DEFAULT_SESSION_WATCH_SECS: u64 = 3;

impl Config {
    /// Lê as variáveis de ambiente do daemon e os limites do Manager.
    pub fn from_env() -> anyhow::Result<Self> {
        let addr = std::env::var("AV_ADDR")
            .unwrap_or_else(|_| DEFAULT_ADDR.into())
            .parse()?;
        let db_path = std::env::var_os("AV_DB")
            .map(PathBuf::from)
            .unwrap_or_else(default_db_path);
        let mut allowed_origins: Vec<String> =
            DEFAULT_ORIGINS.iter().map(|s| s.to_string()).collect();
        if let Ok(extra) = std::env::var("AV_ALLOWED_ORIGINS") {
            allowed_origins.extend(
                extra
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            );
        }
        Ok(Self {
            addr,
            db_path,
            allowed_origins,
            editor: editor::editor_command(std::env::var("AV_EDITOR").ok()),
            session_scan_secs: std::env::var("AV_SESSION_SCAN_SECS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(DEFAULT_SESSION_SCAN_SECS),
            session_watch_secs: std::env::var("AV_SESSION_WATCH_SECS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(DEFAULT_SESSION_WATCH_SECS),
            limits: av_core::Limits::from_env(),
        })
    }
}

pub fn default_db_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("agent-vision")
        .join("agent-vision.db")
}

/// Sobe o daemon e atende até `shutdown` completar.
pub async fn serve(config: Config, shutdown: impl Future<Output = ()> + Send + 'static) -> anyhow::Result<()> {
    let manager = Manager::open_with_limits(&config.db_path, config.limits)?;
    let listener = tokio::net::TcpListener::bind(config.addr).await?;
    // Com `AV_ADDR` na porta 0 o sistema escolhe a porta; os agents precisam da verdadeira.
    manager.enable_orchestration(&format!("http://{}/mcp", listener.local_addr()?));
    webhook::spawn(manager.clone());
    spawn_auto_prune(manager.clone());
    spawn_session_scan(manager.clone(), config.session_scan_secs);
    spawn_session_watch(manager.clone(), config.session_watch_secs);
    match manager.resume_scheduled() {
        Ok(0) => {}
        Ok(n) => tracing::info!("{n} tarefa(s) agendada(s) voltaram a esperar o horário"),
        Err(e) => tracing::warn!("não deu para religar as tarefas agendadas: {e}"),
    }
    match manager.resume_interrupted() {
        0 => {}
        n => tracing::info!("{n} tarefa(s) interrompida(s) pelo reinício continuaram sozinhas"),
    }
    tracing::info!(
        addr = %config.addr,
        db = %config.db_path.display(),
        "agent-vision daemon ouvindo"
    );
    axum::serve(listener, router(manager, &config))
        .with_graceful_shutdown(shutdown)
        .await?;
    Ok(())
}

/// Indexa as sessões locais das CLIs ao subir e depois a cada `secs` segundos (0 desliga).
fn spawn_session_scan(manager: Manager, secs: u64) {
    if secs == 0 {
        return;
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(secs));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match manager.scan_sessions().await {
                Ok(report) if report.updated > 0 => tracing::debug!(?report, "sessões locais indexadas"),
                Ok(_) => {}
                Err(e) => tracing::warn!("falha ao indexar as sessões locais: {e}"),
            }
        }
    });
}

/// Laço quente: a cada `secs` segundos (0 desliga) relê as sessões locais mexidas há pouco que mudaram,
/// para a tela de uma sessão aberta acompanhar a conversa. Sessões novas chegam pela passada completa.
fn spawn_session_watch(manager: Manager, secs: u64) {
    if secs == 0 {
        return;
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(secs));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match manager.scan_hot_sessions().await {
                Ok(report) if report.updated > 0 => tracing::trace!(updated = report.updated, "sessões quentes relidas"),
                Ok(_) => {}
                Err(e) => tracing::warn!("falha ao reler as sessões locais recentes: {e}"),
            }
        }
    });
}

/// Com `AV_PRUNE_DAYS`, apaga as tarefas antigas ao subir e depois uma vez por dia (sem as que
/// aguardam revisão).
fn spawn_auto_prune(manager: Manager) {
    let Some(days) = manager.limits().prune_days else { return };
    tokio::spawn(async move {
        loop {
            match manager.prune(days, false, false) {
                Ok(report) if report.tasks > 0 => {
                    tracing::info!("limpeza automática: {} tarefa(s) com mais de {days} dia(s) apagada(s)", report.tasks)
                }
                Ok(_) => {}
                Err(e) => tracing::warn!("limpeza automática falhou: {e}"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(24 * 60 * 60)).await;
        }
    });
}

#[derive(Clone)]
struct AppState {
    manager: Manager,
    terminals: Terminals,
    integrations: std::sync::Arc<av_core::integrations::Integrations>,
    allowed_origins: std::sync::Arc<Vec<String>>,
    check_host: bool,
    /// O que `GET /api/system` mostra e não muda enquanto o daemon roda.
    system: std::sync::Arc<SystemStatic>,
    sessions: std::sync::Arc<av_core::sessions::SessionReader>,
}

struct SystemStatic {
    editor: Vec<String>,
    session_scan_secs: u64,
    session_watch_secs: u64,
    addr: SocketAddr,
    db_path: PathBuf,
    started_at: chrono::DateTime<chrono::Utc>,
}

pub fn router(manager: Manager, config: &Config) -> Router {
    // O leitor de sessões segue as pastas do Manager (que mudam nas Configurações → Contas).
    let sessions = std::sync::Arc::new(av_core::sessions::SessionReader::shared(manager.session_homes_handle()));
    let state = AppState {
        integrations: manager.integrations(),
        manager,
        terminals: Terminals::default(),
        allowed_origins: std::sync::Arc::new(config.allowed_origins.clone()),
        check_host: config.addr.ip().is_loopback(),
        system: std::sync::Arc::new(SystemStatic {
            editor: config.editor.clone(),
            session_scan_secs: config.session_scan_secs,
            session_watch_secs: config.session_watch_secs,
            addr: config.addr,
            db_path: config.db_path.clone(),
            started_at: chrono::Utc::now(),
        }),
        sessions,
    };
    let origins: Vec<HeaderValue> = config
        .allowed_origins
        .iter()
        .filter_map(|o| o.parse().ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([header::CONTENT_TYPE]);

    let routes = Router::new();
    #[cfg(unix)]
    let routes = routes
        .route("/api/tasks/{id}/files", get(files::list))
        .route("/api/tasks/{id}/file", get(files::read).put(files::save))
        .route("/api/projects/{id}/files", get(files::project_list))
        .route("/api/projects/{id}/file", get(files::project_read).put(files::project_save));

    routes
        .route("/api/health", get(health))
        .route("/api/system", get(system))
        .route("/api/system/tools", get(system_tools))
        .route("/api/github/status", get(integrations::github_status))
        .route("/api/agents", get(agents))
        .route("/api/agents/{kind}/models", get(agent_models))
        .route("/api/agents/{kind}/version", get(agent_version))
        .route("/api/tasks", get(list_tasks).post(create_task))
        .route("/api/tasks/counts", get(task_counts))
        .route("/api/tasks/export.csv", get(export_tasks_csv))
        .route("/api/tasks/prune", post(prune_tasks))
        .route("/api/tasks/cancel-all", post(cancel_all))
        .route("/api/tasks/preview", post(preview_task))
        .route("/api/tasks/wait", post(wait_tasks))
        .route("/api/tasks/activity", get(task_activity))
        .route("/api/worktrees", get(worktrees))
        .route("/api/stats/usage", get(usage_stats))
        .route("/api/stats/tools", get(tool_stats))
        .route("/api/stats/hours", get(hour_stats))
        .route("/api/stats/top-tasks", get(top_task_stats))
        .route("/api/stats/presets", get(preset_stats))
        .route("/api/stats/estimate", get(estimate_stats))
        .route("/api/limits", get(usage_limits))
        .route("/api/search", get(search))
        .route("/api/tasks/{id}", get(get_task).delete(delete_task))
        .route("/api/tasks/{id}/annotate", post(annotate_task))
        .route("/api/tasks/{id}/promote", post(promote_chat))
        .route("/api/tasks/{id}/open-editor", post(editor::open_task))
        .route("/api/projects/{id}/open-editor", post(editor::open_project))
        .route("/api/labels", get(labels))
        .route("/api/tasks/{id}/source/comment", post(integrations::comment_on_source))
        .route("/api/tasks/{id}/events", get(task_events))
        .route("/api/tasks/{id}/export", get(export_task))
        .route("/api/tasks/{id}/tree", get(task_tree))
        .route("/api/tasks/{id}/cancel", post(cancel_task))
        .route("/api/tasks/{id}/start-now", post(start_now))
        .route("/api/tasks/{id}/retry", post(retry_task))
        .route("/api/tasks/{id}/messages", post(send_message))
        .route("/api/tasks/{id}/review", get(task_review))
        .route("/api/tasks/{id}/patch", get(task_patch))
        .route("/api/tasks/{id}/worktree/merge", post(merge_worktree))
        .route("/api/tasks/{id}/worktree/discard", post(discard_worktree))
        .route("/api/presets", get(list_presets).post(create_preset))
        .route("/api/presets/{id}", put(update_preset).delete(delete_preset))
        .route("/api/presets/{id}/duplicate", post(duplicate_preset))
        .route("/api/templates", get(list_templates).post(create_template))
        .route("/api/config/export", get(export_config))
        .route("/api/config/import", post(import_config))
        .route("/api/templates/{id}", put(update_template).delete(delete_template))
        .route("/api/templates/{id}/run", post(run_template))
        .route("/api/templates/{id}/duplicate", post(duplicate_template))
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects/{id}", put(update_project).delete(delete_project))
        .route("/api/projects/{id}/git", get(project_git))
        .route("/api/projects/{id}/changes", get(project_changes))
        .route("/api/projects/{id}/commits", get(project_commits))
        .route("/api/projects/{id}/pause", post(pause_project))
        .route("/api/projects/{id}/file-index", get(project_file_index))
        .route("/api/sessions", get(list_sessions))
        .route("/api/sessions/search", get(search_sessions))
        .route("/api/sessions/stats", get(sessions_stats))
        .route("/api/sessions/active", get(active_sessions))
        .route("/api/sessions/scan", post(scan_sessions))
        .route("/api/sessions/{agent}/{id}/stats", get(session_stats))
        .route("/api/sessions/{agent}/{id}/comms", get(session_comms))
        .route("/api/sessions/{agent}/{id}/info", get(session_info))
        .route("/api/tasks/{id}/comms", get(task_comms))
        .route("/api/comms/tree", get(comms_tree))
        .route("/api/comms/pending", get(comms_pending))
        .route("/api/sessions/{agent}/{id}", get(session_conversation))
        .route("/api/sessions/{agent}/{id}/continue", post(continue_session))
        .route("/api/projects/{id}/base", get(project_file_base))
        .route("/api/tasks/{id}/base", get(task_file_base))
        .route("/api/projects/{id}/integrations", get(integrations::project_sources))
        .route("/api/integrations", get(integrations::get_settings).post(integrations::save_settings))
        .route("/api/integrations/test", post(integrations::test_connection))
        .route("/api/webhook", get(webhook::get_settings).post(webhook::save_settings))
        .route("/api/prompts/favorites", get(favorite_prompts).put(set_favorite_prompts))
        .route("/api/label-rules", get(label_rules).put(set_label_rules))
        .route("/api/accounts/claude", get(claude_accounts).put(set_claude_accounts))
        .route("/api/accounts/claude/{account}/statusline", post(install_claude_statusline).delete(remove_claude_statusline))
        .route("/api/webhook/test", post(webhook::test))
        .route("/api/projects/{id}/work-items", get(integrations::work_items))
        .route("/api/projects/{id}/work-items/{item}", get(integrations::work_item))
        .route("/api/ws", get(ws_upgrade))
        .route("/mcp/{task}", post(mcp::post))
        .route("/api/terminals", get(list_terminals).post(create_terminal))
        .route("/api/terminals/{id}/close", post(close_terminal))
        .route("/api/terminals/{id}/ws", get(terminal_ws))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .layer(cors)
        .with_state(state)
}

/// O daemon dispara processos com acesso ao disco, então só aceita:
/// - `Host` local (bloqueia DNS rebinding) quando ouvindo em loopback;
/// - `Origin` ausente (CLI) ou numa lista conhecida (bloqueia sites quaisquer no navegador).
async fn guard(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    if state.check_host && !host_is_local(headers) {
        return error(StatusCode::FORBIDDEN, "host não permitido");
    }
    if let Some(origin) = headers.get(header::ORIGIN) {
        let ok = origin
            .to_str()
            .is_ok_and(|o| state.allowed_origins.iter().any(|a| a == o));
        if !ok {
            return error(StatusCode::FORBIDDEN, "origem não permitida");
        }
    }
    next.run(req).await
}

fn host_is_local(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|h| h.to_str().ok()) else {
        return true; // HTTP/1.0 sem Host: não vem de navegador.
    };
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.rsplit_once(':').map_or(host, |(h, _)| h),
    };
    matches!(name, "localhost" | "127.0.0.1" | "::1")
}

// ------------------------------------------------------------------ handlers

/// Barato o bastante para a CLI usar como "o daemon está no ar?" e para a aba Sistema reler.
async fn health(State(s): State<AppState>) -> Json<serde_json::Value> {
    let manager = s.manager.clone();
    let health = tokio::task::spawn_blocking(move || manager.health()).await.ok();
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": (chrono::Utc::now() - s.system.started_at).num_seconds().max(0),
        "tasks": health.as_ref().map(|h| json!({ "running": h.running, "queued": h.queued, "processes": h.processes })),
        "subscribers": health.as_ref().map(|h| h.subscribers),
        "bus_lagged": health.as_ref().map(|h| h.bus_lagged),
        "db_bytes": health.as_ref().and_then(|h| h.db_bytes),
        // Linhas de log das CLIs que nenhum parser reconheceu: formato novo, uso subcontado.
        "unknown_lines": health.as_ref().map(|h| h.formats.iter().map(|f| f.unknown_lines).sum::<u64>()),
        "formats": health.as_ref().map(|h| &h.formats),
        "terminals": s.terminals.list().len(),
    }))
}

/// Confere as ferramentas externas de verdade: `gh` e `az` (versão e login) e o editor.
async fn system_tools(State(s): State<AppState>) -> Json<serde_json::Value> {
    let integrations = s.integrations.check().await;
    let editor = s.system.editor.first().cloned().unwrap_or_default();
    let editor_path = which::which(&editor).ok().map(|p| p.display().to_string());
    Json(json!({
        "integrations": integrations,
        "editor": { "command": s.system.editor.join(" "), "path": editor_path },
    }))
}

/// Como este daemon está rodando: processo, armazenamento e orquestração. Só leitura.
async fn system(State(s): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "addr": s.system.addr.to_string(),
        "pid": std::process::id(),
        // `av` quando sobe por `av daemon`; o binário do app quando é o daemon embutido.
        "executable": std::env::current_exe().ok().map(|p| p.display().to_string()),
        "started_at": s.system.started_at.to_rfc3339(),
        "db_path": s.system.db_path.display().to_string(),
        "worktrees": s.manager.worktrees_dir().display().to_string(),
        "mcp_url": s.manager.orchestration_url(),
        "limits": s.manager.limits(),
        "editor": s.system.editor.join(" "),
        "session_scan_secs": s.system.session_scan_secs,
        "session_watch_secs": s.system.session_watch_secs,
        "claude_homes": s.manager.claude_homes(),
        "limits_dir": s.manager.limits_dir().map(|p| p.display().to_string()),
        "spent_last_day": s.manager.spent_last_day().ok(),
        "formats": s.manager.formats(),
    }))
}

async fn agents(State(s): State<AppState>) -> impl IntoResponse {
    Json(s.manager.agents())
}

#[derive(Deserialize)]
struct ModelsQuery {
    /// Ignora o cache e consulta a CLI de novo.
    #[serde(default)]
    refresh: bool,
    /// Só o que já está em cache, sem abrir a CLI (vazio se nada foi consultado).
    #[serde(default)]
    cached: bool,
}

#[derive(Deserialize)]
struct VersionQuery {
    #[serde(default)]
    refresh: bool,
}

async fn agent_version(
    State(s): State<AppState>,
    Path(kind): Path<AgentKind>,
    Query(q): Query<VersionQuery>,
) -> Response {
    match s.manager.agent_version(kind, q.refresh).await {
        Ok(version) => Json(json!({ "version": version })).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn agent_models(
    State(s): State<AppState>,
    Path(kind): Path<AgentKind>,
    Query(q): Query<ModelsQuery>,
) -> Response {
    if q.cached {
        return Json(s.manager.cached_models(kind)).into_response();
    }
    respond(s.manager.models(kind, q.refresh).await)
}

#[derive(Deserialize)]
struct ListQuery {
    limit: Option<usize>,
    /// Id da última tarefa da página anterior.
    before: Option<Uuid>,
}

/// Filtros comuns da lista e da contagem, validados em [`FilterQuery::parse`] para que um
/// valor inválido responda com o mesmo JSON de erro das outras rotas.
#[derive(Deserialize, Default)]
struct FilterQuery {
    /// Id de um projeto, ou `none` para as tarefas fora de todos os projetos.
    project: Option<String>,
    agent: Option<String>,
    status: Option<String>,
    /// `true`: só as que aguardam revisão; `false`: sem elas.
    review: Option<String>,
    q: Option<String>,
    /// Data RFC 3339: esconde as tarefas paradas que terminaram antes dela.
    since: Option<String>,
    /// Só tarefas com esta etiqueta.
    label: Option<String>,
    /// Chats do painel: `true` só eles, `all` junto com as tarefas. Sem o parâmetro, ficam de fora.
    chat: Option<String>,
    /// `true`: só as tarefas principais (sem pai); `false`: só as subtarefas.
    roots: Option<String>,
}

impl FilterQuery {
    fn parse(self) -> Result<TaskFilter, ManagerError> {
        let invalid = |what: &str, value: &str| ManagerError::Invalid(format!("{what} inválido: {value}"));
        let project = match self.project.as_deref().filter(|p| !p.is_empty()) {
            None => None,
            Some("none") => Some(ProjectScope::Outside),
            Some(id) => Some(ProjectScope::Project(id.parse().map_err(|_| invalid("projeto", id))?)),
        };
        let parse = |value: Option<String>| value.filter(|v| !v.is_empty());
        Ok(TaskFilter {
            project,
            agent: parse(self.agent).map(|a| a.parse()).transpose().map_err(ManagerError::Invalid)?,
            status: parse(self.status).map(|s| s.parse()).transpose().map_err(ManagerError::Invalid)?,
            review: parse(self.review)
                .map(|r| r.parse::<bool>().map_err(|_| invalid("review", &r)))
                .transpose()?,
            text: parse(self.q),
            since: parse(self.since)
                .map(|d| {
                    chrono::DateTime::parse_from_rfc3339(&d)
                        .map(|d| d.to_utc())
                        .map_err(|_| invalid("since", &d))
                })
                .transpose()?,
            label: parse(self.label),
            chat: match parse(self.chat).as_deref() {
                None | Some("false") => Some(false),
                Some("true") => Some(true),
                Some("all") => None,
                Some(other) => return Err(invalid("chat", other)),
            },
            roots: parse(self.roots)
                .map(|r| r.parse::<bool>().map_err(|_| invalid("roots", &r)))
                .transpose()?,
        })
    }
}

async fn list_tasks(
    State(s): State<AppState>,
    Query(q): Query<ListQuery>,
    Query(filter): Query<FilterQuery>,
) -> Response {
    let filter = match filter.parse() {
        Ok(f) => f,
        Err(e) => return manager_error(e),
    };
    let limit = q.limit.unwrap_or(200).min(1000);
    respond(blocking(&s.manager, move |m| m.list_tasks(limit, q.before, &filter)).await)
}

#[derive(Deserialize)]
struct CsvQuery {
    /// `;` (padrão do Excel em português) ou `,`.
    sep: Option<String>,
    limit: Option<usize>,
}

/// As tarefas do filtro (mais recentes primeiro, até 5000) em CSV, como anexo.
async fn export_tasks_csv(State(s): State<AppState>, Query(q): Query<CsvQuery>, Query(filter): Query<FilterQuery>) -> Response {
    let filter = match filter.parse() {
        Ok(f) => f,
        Err(e) => return manager_error(e),
    };
    let sep = match q.sep.as_deref() {
        None | Some(",") => ',',
        Some(";") => ';',
        Some(other) => return error(StatusCode::BAD_REQUEST, &format!("separador inválido: {other}")),
    };
    let limit = q.limit.unwrap_or(5000).min(5000);
    let tasks = match blocking(&s.manager, move |m| m.list_tasks(limit, None, &filter)).await {
        Ok(tasks) => tasks,
        Err(e) => return manager_error(e),
    };
    let body = format!("\u{feff}{}", av_core::export::tasks_csv(&tasks, sep));
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"agent-vision-tarefas.csv\"".to_owned()),
        ],
        body,
    )
        .into_response()
}

async fn task_counts(State(s): State<AppState>, Query(q): Query<FilterQuery>) -> Response {
    match q.parse() {
        Ok(filter) => respond(blocking(&s.manager, move |m| m.task_counts(&filter)).await),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct UsageQuery {
    /// Quantos dias, contando hoje (padrão 30, máximo 366).
    days: Option<u32>,
    /// Minutos do fuso do cliente em relação ao UTC (UTC-3 = -180).
    #[serde(default)]
    tz_offset: i32,
    /// `tasks` (padrão), `sessions` ou `all`; `GET /api/stats/usage` e `/hours` usam.
    #[serde(default)]
    source: Option<String>,
    /// Quantas linhas (`GET /api/stats/top-tasks`; padrão 5, máximo 50).
    limit: Option<usize>,
}

/// Quais origens a query pede: (tarefas, sessões); `None` numa origem desconhecida.
fn usage_sources(source: Option<&str>) -> Option<(bool, bool)> {
    match source.unwrap_or("tasks") {
        "tasks" => Some((true, false)),
        "sessions" => Some((false, true)),
        "all" => Some((true, true)),
        _ => None,
    }
}

fn unknown_source(source: Option<&str>) -> Response {
    error(StatusCode::BAD_REQUEST, &format!("origem desconhecida: {} (use tasks, sessions ou all)", source.unwrap_or_default()))
}

async fn hour_stats(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    let Some((tasks, sessions)) = usage_sources(q.source.as_deref()) else {
        return unknown_source(q.source.as_deref());
    };
    respond(blocking(&s.manager, move |m| m.hour_activity(q.days.unwrap_or(30), q.tz_offset, tasks, sessions)).await)
}

async fn top_task_stats(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.costliest_tasks(q.days.unwrap_or(30), q.tz_offset, q.limit.unwrap_or(5))).await)
}

async fn tool_stats(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    let Some((tasks, sessions)) = usage_sources(q.source.as_deref()) else {
        return unknown_source(q.source.as_deref());
    };
    respond(blocking(&s.manager, move |m| m.tool_usage(q.days.unwrap_or(30), tasks, sessions)).await)
}

async fn preset_stats(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.preset_usage(q.days.unwrap_or(30))).await)
}

async fn usage_stats(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    let days = q.days.unwrap_or(30);
    let Some((tasks, sessions)) = usage_sources(q.source.as_deref()) else {
        return unknown_source(q.source.as_deref());
    };
    let mut rows = Vec::new();
    if tasks {
        match blocking(&s.manager, move |m| m.usage(days, q.tz_offset)).await {
            Ok(list) => rows.extend(list),
            Err(e) => return manager_error(e),
        }
    }
    if sessions {
        match s.manager.session_usage(days, q.tz_offset).await {
            Ok(list) => rows.extend(list),
            Err(e) => return manager_error(e),
        }
    }
    Json(rows).into_response()
}

/// Parâmetros de `GET /api/stats/estimate`; vazios não filtram.
#[derive(Deserialize)]
struct EstimateParams {
    agent: Option<AgentKind>,
    model: Option<String>,
    preset_id: Option<Uuid>,
    project: Option<Uuid>,
}

/// Custo e duração típicos das tarefas parecidas já terminadas.
async fn estimate_stats(State(s): State<AppState>, Query(q): Query<EstimateParams>) -> Response {
    let query = av_core::manager::EstimateQuery { agent: q.agent, model: q.model, preset_id: q.preset_id, project: q.project };
    respond(blocking(&s.manager, move |m| m.estimate(&query)).await)
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    limit: Option<usize>,
    project: Option<Uuid>,
}

async fn search(State(s): State<AppState>, Query(q): Query<SearchQuery>) -> Response {
    match blocking(&s.manager, move |m| m.search(&q.q, q.limit.unwrap_or(50), q.project)).await {
        Ok(results) => Json(results).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize, Default)]
struct CancelAllBody {
    project: Option<Uuid>,
}

async fn cancel_all(State(s): State<AppState>, Json(body): Json<CancelAllBody>) -> Response {
    match s.manager.cancel_all(body.project) {
        Ok(cancelled) => Json(json!({ "cancelled": cancelled })).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn worktrees(State(s): State<AppState>) -> Response {
    respond(s.manager.worktree_report().await)
}

#[derive(Deserialize)]
struct PruneBody {
    days: u32,
    #[serde(default)]
    include_review: bool,
    #[serde(default)]
    dry_run: bool,
}

async fn prune_tasks(State(s): State<AppState>, Json(body): Json<PruneBody>) -> Response {
    match s.manager.prune(body.days, body.include_review, body.dry_run) {
        Ok(report) => Json(report).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct AnnotateBody {
    pinned: Option<bool>,
    notes: Option<String>,
    /// Substitui as etiquetas da tarefa.
    labels: Option<Vec<String>>,
}

/// Transforma um chat do painel numa tarefa comum (aparece no quadro e nas listas).
async fn promote_chat(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.promote_chat(id))
}

async fn annotate_task(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<AnnotateBody>) -> Response {
    respond(s.manager.annotate(id, body.pinned, body.notes, body.labels))
}

/// Etiquetas em uso, com quantas tarefas têm cada uma.
async fn labels(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.labels()).await)
}

#[derive(Deserialize)]
struct WaitBody {
    ids: Vec<Uuid>,
    /// Quanto segurar a resposta, em segundos (até 300).
    #[serde(default = "default_wait")]
    timeout_secs: u64,
}

fn default_wait() -> u64 {
    30
}

/// Espera as tarefas pararem (ou o prazo) e devolve o estado delas: o `av wait` repete até acabar.
async fn wait_tasks(State(s): State<AppState>, Json(body): Json<WaitBody>) -> Response {
    if body.ids.is_empty() || body.ids.len() > 100 {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "informe de 1 a 100 tarefas"}))).into_response();
    }
    let timeout = std::time::Duration::from_secs(body.timeout_secs.min(300));
    respond(s.manager.wait_tasks(&body.ids, timeout).await)
}

async fn start_now(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.start_now(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn delete_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.delete_task(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

/// Presets e modelos num JSON portátil (referências por nome e caminho).
async fn export_config(State(s): State<AppState>) -> Response {
    respond(av_core::bundle::export(&s.manager))
}

async fn import_config(State(s): State<AppState>, Json(bundle): Json<av_core::bundle::Bundle>) -> Response {
    respond(av_core::bundle::import(&s.manager, bundle))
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
}

async fn update_project(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<ProjectUpdate>) -> Response {
    respond(s.manager.update_project(id, body.name, body.instructions, body.defaults))
}

async fn create_project(State(s): State<AppState>, Json(body): Json<ProjectBody>) -> Response {
    match s.manager.add_project(&body.path, body.name) {
        Ok(project) => (StatusCode::CREATED, Json(project)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn delete_project(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.remove_project(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn project_git(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.project_git(id).await)
}

#[derive(Deserialize)]
struct BaseQuery {
    path: String,
}

async fn project_file_base(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<BaseQuery>,
) -> Response {
    respond(s.manager.project_file_base(id, q.path).await)
}

async fn task_file_base(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<BaseQuery>) -> Response {
    respond(s.manager.task_file_base(id, q.path).await)
}

/// Pastas dos projetos cadastrados: só sessões dentro delas são lidas.
fn project_paths(s: &AppState) -> Result<Vec<String>, ManagerError> {
    Ok(s.manager.projects()?.into_iter().map(|p| p.path).collect())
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

#[derive(Deserialize)]
struct ActiveQuery {
    /// Arquivo mexido nos últimos N minutos (padrão 5).
    minutes: Option<u32>,
}

async fn active_sessions(State(s): State<AppState>, Query(q): Query<ActiveQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.active_sessions(q.minutes.unwrap_or(5))).await)
}

/// Indexa as sessões locais agora, sem esperar a próxima passada.
async fn scan_sessions(State(s): State<AppState>) -> Response {
    respond(s.manager.scan_sessions().await)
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
    Path((agent, id)): Path<(av_core::model::AgentKind, String)>,
    Json(body): Json<ContinueBody>,
) -> Response {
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
        preset_id: None,
        instructions: None,
        delegates_to: None,
        max_cost_usd: None,
        after: None,
        start_at: None,
        repeat_daily: false,
        auto_retry: 0,
        review_with: None,
        criteria: Vec::new(),
        timeout_secs: None,
        chat: body.chat,
        account,
    };
    match s.manager.continue_session(spec, id) {
        Ok(task) => (StatusCode::CREATED, Json(task)).into_response(),
        Err(e) => manager_error(e),
    }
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

async fn task_activity(State(s): State<AppState>) -> Json<Vec<av_core::TaskActivity>> {
    Json(s.manager.activity())
}

/// Últimos limites de uso dos planos por assinatura, por agent.
async fn usage_limits(State(s): State<AppState>) -> Json<Vec<av_core::AgentLimits>> {
    Json(s.manager.usage_limits())
}

async fn label_rules(State(s): State<AppState>) -> Response {
    respond(s.manager.label_rules())
}

async fn set_label_rules(State(s): State<AppState>, Json(list): Json<Vec<av_core::LabelRule>>) -> Response {
    respond(s.manager.set_label_rules(list))
}

async fn claude_accounts(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| Ok(m.claude_accounts())).await)
}

/// Troca as pastas das contas do Claude Code e relê as sessões em segundo plano.
async fn set_claude_accounts(State(s): State<AppState>, Json(input): Json<av_core::model::ClaudeAccountsSetting>) -> Response {
    let result = blocking(&s.manager, move |m| m.set_claude_accounts(input)).await;
    if result.is_ok() {
        let manager = s.manager.clone();
        tokio::spawn(async move {
            if let Err(e) = manager.scan_sessions().await {
                tracing::warn!("falha ao reler as sessões depois de trocar as contas: {e:#}");
            }
        });
    }
    respond(result)
}

/// Põe o repasse dos limites no statusline da conta (escreve no `settings.json` dela).
async fn install_claude_statusline(State(s): State<AppState>, Path(account): Path<String>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_claude_statusline(&account, true)).await)
}

/// Volta o statusline da conta ao que era.
async fn remove_claude_statusline(State(s): State<AppState>, Path(account): Path<String>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_claude_statusline(&account, false)).await)
}

async fn favorite_prompts(State(s): State<AppState>) -> Response {
    respond(s.manager.favorite_prompts())
}

async fn set_favorite_prompts(State(s): State<AppState>, Json(list): Json<Vec<String>>) -> Response {
    respond(s.manager.set_favorite_prompts(list))
}

async fn preview_task(State(s): State<AppState>, Json(spec): Json<TaskSpec>) -> Response {
    respond(s.manager.preview(spec))
}

async fn create_task(State(s): State<AppState>, Json(spec): Json<TaskSpec>) -> Response {
    match s.manager.submit(spec) {
        Ok(task) => (StatusCode::CREATED, Json(task)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn get_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.get_task(id))
}

/// A tarefa do usuário e todas as subtarefas delegadas a partir dela.
async fn task_tree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.tree(id))
}

#[derive(Deserialize)]
struct EventsQuery {
    after: Option<u64>,
    /// Só os últimos N eventos (ignora `after`).
    tail: Option<usize>,
}

#[derive(Deserialize)]
struct ExportQuery {
    #[serde(default = "yes")]
    tools: bool,
    #[serde(default)]
    thinking: bool,
}

fn yes() -> bool {
    true
}

/// A conversa em Markdown, como anexo `tarefa-<id curto>.md`.
async fn export_task(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<ExportQuery>) -> Response {
    let task = match s.manager.get_task(id) {
        Ok(task) => task,
        Err(e) => return manager_error(e),
    };
    let events = match s.manager.events(id, None) {
        Ok(events) => events,
        Err(e) => return manager_error(e),
    };
    let options = av_core::export::ExportOptions { tools: q.tools, thinking: q.thinking };
    let body = av_core::export::task_markdown(&task, &events, options);
    let name = format!("attachment; filename=\"tarefa-{}.md\"", &id.simple().to_string()[..8]);
    (
        [
            (axum::http::header::CONTENT_TYPE, "text/markdown; charset=utf-8".to_owned()),
            (axum::http::header::CONTENT_DISPOSITION, name),
        ],
        body,
    )
        .into_response()
}

async fn task_events(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<EventsQuery>,
) -> Response {
    match q.tail {
        Some(n) => respond(blocking(&s.manager, move |m| m.tail_events(id, n.min(1000))).await),
        None => respond(blocking(&s.manager, move |m| m.events(id, q.after)).await),
    }
}

async fn cancel_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.cancel(id) {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn retry_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.retry(id) {
        Ok(task) => (StatusCode::CREATED, Json(task)).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct MessageBody {
    text: String,
}

async fn send_message(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<MessageBody>,
) -> Response {
    match s.manager.send_message(id, body.text) {
        Ok(task) => (StatusCode::ACCEPTED, Json(task)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn task_review(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.task_review(id).await)
}

/// O diff da worktree como anexo `tarefa-<id curto>.patch`, para `git apply`.
async fn task_patch(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.task_patch(id).await {
        Ok(body) => (
            [
                (axum::http::header::CONTENT_TYPE, "text/x-diff; charset=utf-8".to_owned()),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"tarefa-{}.patch\"", &id.simple().to_string()[..8]),
                ),
            ],
            body,
        )
            .into_response(),
        Err(e) => manager_error(e),
    }
}

async fn merge_worktree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.merge_worktree(id).await)
}

async fn discard_worktree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.discard_worktree(id).await)
}

async fn ws_upgrade(State(s): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| stream_bus(socket, s.manager))
}

/// Aviso de mensagens perdidas: o cliente relê listas e contagens e, das tarefas ativas, busca
/// só os eventos depois do último que tem (`seqs` traz até onde cada uma já foi gravada).
async fn resync_message(manager: &Manager, missed: u64) -> String {
    manager.note_bus_lag(missed);
    let mgr = manager.clone();
    let seqs = tokio::task::spawn_blocking(move || mgr.active_seqs()).await.unwrap_or_default();
    json!({ "kind": "resync", "data": { "seqs": seqs } }).to_string()
}

/// Repassa todo o barramento ao cliente. Se o cliente ficar para trás, avisa com
/// `{"kind":"resync"}` (ver [`resync_message`]).
async fn stream_bus(mut socket: WebSocket, manager: Manager) {
    let mut rx = manager.subscribe();
    loop {
        tokio::select! {
            msg = rx.recv() => {
                let text = match msg {
                    Ok(m) => serde_json::to_string::<BusMessage>(&m).unwrap_or_default(),
                    Err(RecvError::Lagged(missed)) => resync_message(&manager, missed).await,
                    Err(RecvError::Closed) => break,
                };
                if socket.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {} // pings são respondidos pelo axum; o resto é ignorado.
            },
        }
    }
}

async fn list_terminals(State(s): State<AppState>) -> Response {
    Json(s.terminals.list()).into_response()
}

async fn create_terminal(State(s): State<AppState>, Json(mut spec): Json<TerminalSpec>) -> Response {
    // Sessão do Claude Code de outra conta: o `--resume` só acha a sessão na pasta dela.
    if spec.agent == Some(AgentKind::ClaudeCode)
        && let Some(id) = spec.session_id.clone().filter(|id| !id.trim().is_empty())
    {
        let projects = match project_paths(&s) {
            Ok(projects) => projects,
            Err(err) => return manager_error(err),
        };
        let reader = s.sessions.clone();
        let account = tokio::task::spawn_blocking(move || reader.session_place(projects, AgentKind::ClaudeCode, id.trim()))
            .await
            .ok()
            .flatten()
            .and_then(|(_, account)| account);
        spec.config_dir = account.and_then(|a| s.manager.claude_home_for(&a));
    }
    let program = match spec.agent {
        Some(agent) => match agent_program(&s.manager, agent) {
            Some(program) => program,
            None => return error(StatusCode::BAD_REQUEST, &format!("{} não encontrado no PATH", agent.binary())),
        },
        // Um shell solto roda qualquer comando: só em pastas que o daemon conhece.
        None => {
            match known_dir(&s.manager, &spec.cwd) {
                Ok(true) => {}
                Ok(false) => {
                    return error(StatusCode::FORBIDDEN, "o terminal só abre em pastas de projetos ou de tarefas");
                }
                Err(e) => return manager_error(e),
            }
            terminal::shell_program()
        }
    };
    let terminals = s.terminals.clone();
    match tokio::task::spawn_blocking(move || terminals.spawn(program, spec)).await {
        Ok(Ok(info)) => (StatusCode::CREATED, Json(info)).into_response(),
        Ok(Err(TerminalError::Invalid(msg))) => error(StatusCode::BAD_REQUEST, &msg),
        Ok(Err(TerminalError::Internal(err))) => {
            tracing::error!("falha ao abrir terminal: {err:#}");
            error(StatusCode::INTERNAL_SERVER_ERROR, &format!("falha ao abrir terminal: {err}"))
        }
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

/// A pasta é de um projeto cadastrado (ou está dentro de um) ou de uma worktree de tarefa.
fn known_dir(manager: &Manager, cwd: &str) -> Result<bool, ManagerError> {
    let Ok(dir) = std::fs::canonicalize(cwd) else { return Ok(false) };
    let worktrees = std::fs::canonicalize(manager.worktrees_dir()).ok();
    Ok(worktrees.is_some_and(|w| dir.starts_with(w))
        || manager.projects()?.iter().any(|p| dir.starts_with(&p.path)))
}

fn agent_program(manager: &Manager, kind: AgentKind) -> Option<PathBuf> {
    manager
        .agents()
        .into_iter()
        .find(|a| a.kind == kind)
        .and_then(|a| a.path)
        .map(PathBuf::from)
}

async fn close_terminal(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    if s.terminals.close(id) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        error(StatusCode::NOT_FOUND, "terminal não encontrado")
    }
}

async fn terminal_ws(State(s): State<AppState>, Path(id): Path<Uuid>, ws: WebSocketUpgrade) -> Response {
    match s.terminals.get(id) {
        Some(term) => ws.on_upgrade(move |socket| pipe_terminal(socket, term)),
        None => error(StatusCode::NOT_FOUND, "terminal não encontrado"),
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum TerminalControl {
    Resize { cols: u16, rows: u16 },
}

/// Binário nos dois sentidos é o fluxo do PTY. Texto é controle:
/// o cliente manda `{"type":"resize"}`; o daemon avisa `{"type":"exit","code":N}`.
/// Se o cliente ficar para trás, o socket fecha e ele reconecta pelo scrollback.
async fn pipe_terminal(mut socket: WebSocket, term: std::sync::Arc<terminal::Terminal>) {
    let exit_message = |code: i32| Message::Text(json!({ "type": "exit", "code": code }).to_string().into());
    let mut rx = match term.attach() {
        Attach::Exited(scrollback, code) => {
            let _ = socket.send(Message::Binary(scrollback.into())).await;
            let _ = socket.send(exit_message(code)).await;
            return;
        }
        Attach::Running(scrollback, rx) => {
            if !scrollback.is_empty() && socket.send(Message::Binary(scrollback.into())).await.is_err() {
                return;
            }
            rx
        }
    };
    loop {
        tokio::select! {
            chunk = rx.recv() => match chunk {
                Ok(Chunk::Data(bytes)) => {
                    if socket.send(Message::Binary(bytes)).await.is_err() {
                        break;
                    }
                }
                Ok(Chunk::Exit(code)) => {
                    let _ = socket.send(exit_message(code)).await;
                    break;
                }
                Err(RecvError::Lagged(_)) | Err(RecvError::Closed) => break,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Binary(data))) => {
                    let term = term.clone();
                    let written = tokio::task::spawn_blocking(move || term.write(&data)).await;
                    if !matches!(written, Ok(Ok(()))) {
                        break;
                    }
                }
                Some(Ok(Message::Text(text))) => match serde_json::from_str(&text) {
                    Ok(TerminalControl::Resize { cols, rows }) => {
                        if let Err(err) = term.resize(cols, rows) {
                            tracing::warn!("resize do terminal falhou: {err:#}");
                        }
                    }
                    Err(err) => tracing::debug!("controle de terminal inválido: {err}"),
                },
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            },
        }
    }
}

// ------------------------------------------------------------------- helpers

/// Roda uma consulta do SQLite (síncrona) fora das threads do runtime: uma busca ou um relatório
/// longo não pode segurar o WebSocket e as outras rotas.
async fn blocking<T: Send + 'static>(
    manager: &Manager,
    f: impl FnOnce(&Manager) -> Result<T, ManagerError> + Send + 'static,
) -> Result<T, ManagerError> {
    let manager = manager.clone();
    tokio::task::spawn_blocking(move || f(&manager))
        .await
        .unwrap_or_else(|e| Err(ManagerError::Internal(anyhow::anyhow!("consulta interrompida: {e}"))))
}

fn respond<T: serde::Serialize>(r: Result<T, ManagerError>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => manager_error(e),
    }
}

fn manager_error(e: ManagerError) -> Response {
    let status = match &e {
        ManagerError::NotFound(_)
        | ManagerError::ProjectNotFound(_)
        | ManagerError::PresetNotFound(_)
        | ManagerError::TemplateNotFound(_) => {
            StatusCode::NOT_FOUND
        }
        ManagerError::Invalid(_) => StatusCode::BAD_REQUEST,
        ManagerError::NotRunning(_) | ManagerError::Busy(_) | ManagerError::Conflict(_) => {
            StatusCode::CONFLICT
        }
        ManagerError::Internal(err) => {
            tracing::error!("erro interno: {err:#}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    error(status, &e.to_string())
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_hosts() {
        let check = |h: &str| {
            let mut m = HeaderMap::new();
            m.insert(header::HOST, h.parse().unwrap());
            host_is_local(&m)
        };
        assert!(check("localhost:7317"));
        assert!(check("127.0.0.1:7317"));
        assert!(check("[::1]:7317"));
        assert!(check("localhost"));
        assert!(!check("evil.example:7317"));
        assert!(!check("localhost.evil.example"));
    }

    async fn call(app: &Router, method: Method, uri: &str, body: Option<serde_json::Value>) -> (StatusCode, serde_json::Value) {
        use tower::ServiceExt;
        let req = axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json")
            .body(axum::body::Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    #[cfg(unix)]
    fn github_status_app(dir: &std::path::Path, script: &str) -> (Router, Manager) {
        use av_core::integrations::{Integrations, Provider};
        use std::os::unix::fs::PermissionsExt;

        let gh = dir.join("gh");
        std::fs::write(&gh, format!("#!/bin/sh\n[ \"$1 $2\" = 'api graphql' ] || exit 1\n{script}")).unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let integrations = Integrations::with_binaries([(Provider::Github, gh)].into());
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            editor: vec!["code".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            limits: av_core::Limits { github_status_secs: 42, ..av_core::Limits::default() },
        };
        let manager = Manager::with_integrations(av_core::Store::in_memory().unwrap(), config.limits, integrations).unwrap();
        (router(manager.clone(), &config), manager)
    }

    #[cfg(unix)]
    fn repo_com_remote(path: PathBuf, remote: &str) -> PathBuf {
        std::fs::create_dir(&path).unwrap();
        for args in [&["init", "--quiet"][..], &["remote", "add", "origin", remote]] {
            let output = std::process::Command::new("git").args(args).current_dir(&path).output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        }
        path
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn github_status_filtra_projetos_e_atualiza_o_cache() {
        use tower::ServiceExt;

        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("gh.log");
        let script = format!(
            "echo consulta >> '{}'\ncat <<'JSON'\n{}\nJSON\n",
            log.display(),
            json!({ "data": {
                "viewer": { "login": "alguem" },
                "r0": { "defaultBranchRef": { "name": "main", "target": { "statusCheckRollup": { "state": "SUCCESS" } } },
                        "pullRequests": { "totalCount": 3 }, "issues": { "totalCount": 0 } },
                "r0_mine": { "issueCount": 0 },
                "r0_failing": { "issueCount": 0 },
                "r0_review": { "issueCount": 0 },
                "r1": null
            } })
        );
        let (app, manager) = github_status_app(dir.path(), &script);
        let sem_remote = dir.path().join("sem-remote");
        std::fs::create_dir(&sem_remote).unwrap();
        manager.add_project(sem_remote.to_str().unwrap(), None).unwrap();
        let azure = repo_com_remote(dir.path().join("azure"), "https://dev.azure.com/org/projeto/_git/repo");
        manager.add_project(azure.to_str().unwrap(), None).unwrap();
        let consultas = || std::fs::read_to_string(&log).unwrap_or_default().lines().count();
        let rota = "/api/github/status";
        let refresh = "/api/github/status?refresh=true";
        assert_eq!(call(&app, Method::GET, rota, None).await, (StatusCode::OK, json!([])));
        assert_eq!(consultas(), 0);

        let projeto = repo_com_remote(dir.path().join("primeiro"), "https://github.com/org/primeiro.git");
        let primeiro = manager.add_project(projeto.to_str().unwrap(), None).unwrap();
        let outro = repo_com_remote(dir.path().join("outro"), "https://github.com/org/outro.git");
        for (header, value) in [(header::HOST, "example.com"), (header::ORIGIN, "https://example.com")] {
            let req = Request::builder().uri(rota).header(header, value).body(axum::body::Body::empty()).unwrap();
            assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);
        }
        assert_eq!(consultas(), 0);

        let (status, body) = call(&app, Method::GET, rota, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert_eq!(body[0]["project"]["id"], json!(primeiro.id));
        assert_eq!(body[0]["git"]["root"], primeiro.path);
        assert_eq!(body[0]["github"]["repo"], "org/primeiro");
        assert_eq!(body[0]["github"]["project_id"], json!(primeiro.id));
        assert_eq!(body[0]["github"]["ci"], "success");
        assert_eq!(body[0]["github"]["open_prs"], 3);
        assert_eq!(call(&app, Method::GET, rota, None).await, (status, body.clone()));
        assert_eq!(consultas(), 1);

        let (a, b) = tokio::join!(call(&app, Method::GET, refresh, None), call(&app, Method::GET, refresh, None));
        assert_eq!(a, (status, body));
        assert_eq!(b, a);
        assert_eq!(consultas(), 2);

        let segundo = manager.add_project(outro.to_str().unwrap(), None).unwrap();
        let (_, body) = call(&app, Method::GET, rota, None).await;
        let projetos = body.as_array().unwrap();
        assert_eq!(projetos.len(), 2);
        assert!(projetos.iter().any(|p| p["project"]["id"] == json!(segundo.id)));
        assert_eq!(projetos.iter().filter(|p| p["github"]["error"].is_string()).count(), 1);
        assert_eq!(call(&app, Method::GET, rota, None).await, (StatusCode::OK, body));
        assert_eq!(consultas(), 3);
        manager.remove_project(primeiro.id).unwrap();
        let (_, body) = call(&app, Method::GET, rota, None).await;
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert_eq!(body[0]["project"]["id"], json!(segundo.id));
        assert_eq!(consultas(), 4);

        let (status, system) = call(&app, Method::GET, "/api/system", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(system["limits"]["github_status_secs"], 42);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn github_status_recupera_de_falha_geral_sem_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let (app, manager) = github_status_app(dir.path(), r#"
if [ ! -f "$0.consultado" ]; then
    touch "$0.consultado"
    echo 'gh auth login' >&2
    exit 1
fi
cat <<'JSON'
{"data":{
    "viewer":{"login":"alguem"},
    "r0":{"pullRequests":{"totalCount":3},"issues":{"totalCount":0}},
    "r0_mine":{"issueCount":0},
    "r0_failing":{"issueCount":0},
    "r0_review":{"issueCount":0}
}}
JSON
"#);
        let projeto = repo_com_remote(dir.path().join("projeto"), "https://github.com/org/projeto.git");
        manager.add_project(projeto.to_str().unwrap(), None).unwrap();
        let rota = "/api/github/status";

        let (status, body) = call(&app, Method::GET, rota, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert!(body[0]["github"]["error"].is_string());

        let (status, body) = call(&app, Method::GET, rota, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert!(body[0]["github"]["error"].is_null());
        assert_eq!(body[0]["github"]["open_prs"], 3);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn abrir_no_editor_usa_o_editor_configurado_e_so_pastas_conhecidas() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("av-editor-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("args.txt");
        let script = dir.join("editor.sh");
        std::fs::write(&script, format!("#!/bin/sh\nprintf '%s ' \"$@\" > {}\n", log.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            editor: vec![script.display().to_string(), "-n".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            limits: av_core::Limits::default(),
        };
        let app = router(manager, &config);
        let project_dir = dir.canonicalize().unwrap().display().to_string();
        let (_, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project_dir }))).await;
        let uri = format!("/api/projects/{}/open-editor", project["id"].as_str().unwrap());
        let (status, body) = call(&app, Method::POST, &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let mut written = String::new();
        for _ in 0..50 {
            written = std::fs::read_to_string(&log).unwrap_or_default();
            if !written.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(written.trim(), format!("-n {project_dir}"));
        let unknown = format!("/api/projects/{}/open-editor", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &unknown, None).await.0, StatusCode::NOT_FOUND);
        let (_, system) = call(&app, Method::GET, "/api/system", None).await;
        assert!(system["editor"].as_str().unwrap().ends_with("editor.sh -n"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn limpeza_automatica_apaga_as_tarefas_antigas_ao_subir() {
        let store = av_core::Store::in_memory().unwrap();
        let old: av_core::Task = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "antiga", "cwd": "/tmp", "status": "completed",
            "created_at": "2020-01-01T00:00:00Z", "started_at": null, "finished_at": "2020-01-01T00:00:00Z",
            "exit_code": 0, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null
        }))
        .unwrap();
        store.save_task(&old).unwrap();
        let limits = av_core::Limits { prune_days: Some(30), ..av_core::Limits::default() };
        let manager = Manager::with_limits(store, Default::default(), limits).unwrap();
        spawn_auto_prune(manager.clone());
        for _ in 0..50 {
            if manager.get_task(old.id).is_err() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(manager.get_task(old.id).is_err(), "a tarefa antiga deveria ter sido apagada");
    }

    #[tokio::test]
    async fn rotas_de_busca_uso_modelos_limpeza_e_exportacao() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            editor: vec!["code".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            limits: av_core::Limits::default(),
        };
        let app = router(manager, &config);
        assert_eq!(call(&app, Method::GET, "/api/search?q=login", None).await, (StatusCode::OK, json!([])));
        // Sem projetos cadastrados, a busca nas sessões locais nem lê o histórico.
        assert_eq!(call(&app, Method::GET, "/api/sessions/search?q=login&limit=5", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/sessions/search", None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::GET, "/api/stats/usage?days=7&tz_offset=-180", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/limits", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/usage?source=all", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/usage?source=x", None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::GET, "/api/sessions/stats", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/sessions/active?minutes=5", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::POST, "/api/sessions/scan", None).await, (StatusCode::OK, json!({ "files": 0, "updated": 0 })));
        assert_eq!(call(&app, Method::GET, "/api/sessions/codex/x/stats", None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::GET, "/api/templates", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/tools?days=7", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/tools?days=7&source=all", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/tools?source=x", None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::GET, "/api/stats/hours?days=7&source=all", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/hours?source=x", None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::GET, "/api/stats/top-tasks?days=30&limit=3", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/presets?days=30", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/tasks/export.csv?sep=;", None).await.0, StatusCode::OK);
        assert_eq!(call(&app, Method::GET, "/api/tasks/export.csv?sep=x", None).await.0, StatusCode::BAD_REQUEST);
        let (status, body) = call(&app, Method::GET, "/api/stats/estimate?agent=codex&model=gpt-5", None).await;
        assert_eq!((status, &body["basis"], &body["samples"]), (StatusCode::OK, &json!("agent"), &json!(0)));
        assert_eq!(call(&app, Method::GET, "/api/stats/estimate", None).await.0, StatusCode::BAD_REQUEST);
        let (status, body) = call(&app, Method::POST, "/api/templates", Some(json!({ "name": "", "agent": "codex", "prompt": "x" }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        let (status, report) = call(&app, Method::POST, "/api/tasks/prune", Some(json!({ "days": 30, "dry_run": true }))).await;
        assert_eq!((status, report["tasks"].clone()), (StatusCode::OK, json!(0)));
        let unknown = format!("/api/tasks/{}/export", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &unknown, None).await.0, StatusCode::NOT_FOUND);
        let (status, _) = call(&app, Method::POST, "/api/sessions/codex/nao-existe/continue", Some(json!({ "prompt": "oi" }))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::POST, "/api/tasks/wait", Some(json!({ "ids": [] }))).await.0, StatusCode::BAD_REQUEST);
        let wait = json!({ "ids": [Uuid::new_v4()], "timeout_secs": 1 });
        assert_eq!(call(&app, Method::POST, "/api/tasks/wait", Some(wait)).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::GET, "/api/tasks/activity", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/prompts/favorites", None).await, (StatusCode::OK, json!([])));
        let saved = call(&app, Method::PUT, "/api/prompts/favorites", Some(json!([" revise o PR ", "Revise  o pr", "", "rode os testes"]))).await;
        assert_eq!(saved, (StatusCode::OK, json!(["revise o PR", "rode os testes"])));
        assert_eq!(call(&app, Method::GET, "/api/prompts/favorites", None).await.1, json!(["revise o PR", "rode os testes"]));
        let patch = format!("/api/tasks/{}/patch", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &patch, None).await.0, StatusCode::NOT_FOUND);
        let start = format!("/api/tasks/{}/start-now", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &start, None).await.0, StatusCode::NOT_FOUND);
        let index = format!("/api/projects/{}/file-index", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &index, None).await.0, StatusCode::NOT_FOUND);
        let annotate = format!("/api/tasks/{}/annotate", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &annotate, Some(json!({ "pinned": true }))).await.0, StatusCode::NOT_FOUND);
        let (status, report) = call(&app, Method::GET, "/api/worktrees", None).await;
        assert_eq!((status, report["open"].clone()), (StatusCode::OK, json!([])));
        let comment = format!("/api/tasks/{}/source/comment", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &comment, Some(json!({ "body": "oi" }))).await.0, StatusCode::NOT_FOUND);
        let (status, bundle) = call(&app, Method::GET, "/api/config/export", None).await;
        assert_eq!((status, bundle["version"].clone()), (StatusCode::OK, json!(1)));
        let (status, report) = call(&app, Method::POST, "/api/config/import", Some(bundle)).await;
        assert_eq!(status, StatusCode::OK, "{report}");
        let (status, _) = call(&app, Method::POST, "/api/config/import", Some(json!({ "version": 9 }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let run = format!("/api/templates/{}/run", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &run, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn duplicar_preset_e_modelo_pela_api() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            editor: vec!["code".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            limits: av_core::Limits::default(),
        };
        let app = router(manager, &config);
        let body = json!({ "name": "Poeta", "agent": "codex", "instructions": "Em versos." });
        let (_, preset) = call(&app, Method::POST, "/api/presets", Some(body)).await;
        let uri = format!("/api/presets/{}/duplicate", preset["id"].as_str().unwrap());
        let (status, copy) = call(&app, Method::POST, &uri, None).await;
        assert_eq!(status, StatusCode::CREATED, "{copy}");
        assert_eq!((&copy["name"], &copy["instructions"]), (&json!("Poeta (cópia)"), &json!("Em versos.")));
        assert_ne!(copy["id"], preset["id"]);
        assert_eq!(call(&app, Method::POST, &uri, None).await.1["name"], "Poeta (cópia 2)");
        let missing = format!("/api/presets/{}/duplicate", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &missing, None).await.0, StatusCode::NOT_FOUND);

        let body = json!({ "name": "Rodar testes", "agent": "codex", "prompt": "rode os testes" });
        let (_, template) = call(&app, Method::POST, "/api/templates", Some(body)).await;
        let uri = format!("/api/templates/{}/duplicate", template["id"].as_str().unwrap());
        let (status, copy) = call(&app, Method::POST, &uri, None).await;
        assert_eq!(status, StatusCode::CREATED, "{copy}");
        assert_eq!((&copy["name"], &copy["prompt"]), (&json!("Rodar testes (cópia)"), &json!("rode os testes")));
        let missing = format!("/api/templates/{}/duplicate", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &missing, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn projects_and_task_routes() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            editor: vec!["code".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            limits: av_core::Limits::default(),
        };
        let app = router(manager, &config);
        let dir = std::env::temp_dir().canonicalize().unwrap().display().to_string();

        let (status, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": dir }))).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(project["path"], dir);
        let (status, _) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": dir }))).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let (_, list) = call(&app, Method::GET, "/api/projects", None).await;
        assert_eq!(list.as_array().unwrap().len(), 1);
        let uri = format!("/api/projects/{}", project["id"].as_str().unwrap());
        let (status, git) = call(&app, Method::GET, &format!("{uri}/git"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(git.is_null() || git["root"].is_string());
        // A pasta temporária não tem remote; sem board configurado, nenhuma fonte de itens.
        let (status, sources) = call(&app, Method::GET, &format!("{uri}/integrations"), None).await;
        assert_eq!((status, sources), (StatusCode::OK, json!([])));
        let (status, body) = call(&app, Method::GET, &format!("{uri}/work-items?provider=github&q=x"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body["error"].as_str().unwrap().contains("GitHub"), "{body}");
        let unknown = format!("/api/projects/{}/work-items?provider=github", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &unknown, None).await.0, StatusCode::NOT_FOUND);

        // Configuração das integrações: padrão, salva normalizada, inválida recusada.
        let (status, current) = call(&app, Method::GET, "/api/integrations", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(current["settings"]["github"]["enabled"], true);
        assert_eq!(current["clis"].as_array().unwrap().len(), 2);
        let board = json!({
            "github": { "enabled": true, "assigned_to_me": true },
            "azure_devops": {
                "enabled": true, "organization": "senior-sistemas", "project": "Pesquisa e Arquitetura",
                "team": "PTFCTZ", "backlog": "requirements", "assigned_to_me": false, "current_sprint": true
            }
        });
        let (status, saved) = call(&app, Method::POST, "/api/integrations", Some(board)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["azure_devops"]["organization"], "https://dev.azure.com/senior-sistemas");
        let (_, current) = call(&app, Method::GET, "/api/integrations", None).await;
        assert_eq!(current["settings"], saved);
        // Com o board salvo, o Azure DevOps vale para qualquer projeto.
        let (_, sources) = call(&app, Method::GET, &format!("{uri}/integrations"), None).await;
        assert_eq!(sources[0]["provider"], "azure_devops");
        assert_eq!(sources[0]["label"], "senior-sistemas/Pesquisa e Arquitetura/PTFCTZ");
        let bad = json!({ "azure_devops": { "organization": "acme" } });
        assert_eq!(call(&app, Method::POST, "/api/integrations", Some(bad)).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&app, Method::GET, &format!("{uri}/git"), None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NOT_FOUND);

        let (status, counts) = call(&app, Method::GET, "/api/tasks/counts", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(counts["completed"], 0);
        assert_eq!(counts["review"], 0);

        // Filtros do quadro: válidos respondem, inválidos dão 400 e projeto desconhecido 404.
        let filtered = "/api/tasks?limit=5&project=none&agent=codex&status=completed&review=false&q=x&since=2026-01-01T00:00:00Z";
        let (status, list) = call(&app, Method::GET, filtered, None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list, json!([]));
        assert_eq!(call(&app, Method::GET, "/api/tasks/counts?project=none&q=x", None).await.0, StatusCode::OK);
        for bad in ["agent=gpt", "status=parada", "review=talvez", "since=ontem", "project=abc"] {
            let (status, body) = call(&app, Method::GET, &format!("/api/tasks?{bad}"), None).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
            assert!(body["error"].is_string());
        }
        let unknown = format!("/api/tasks/counts?project={}", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &unknown, None).await.0, StatusCode::NOT_FOUND);
        let missing = format!("/api/tasks/{}", Uuid::new_v4());
        assert_eq!(call(&app, Method::DELETE, &missing, None).await.0, StatusCode::NOT_FOUND);
        let page = format!("/api/tasks?before={}", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &page, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn filtro_roots_conta_so_as_tarefas_principais() {
        let store = av_core::Store::in_memory().unwrap();
        let task = |parent: Option<Uuid>| {
            let id = Uuid::new_v4();
            serde_json::from_value::<av_core::Task>(json!({
                "id": id, "agent": "claude_code", "prompt": "p", "cwd": "/proj", "status": "completed",
                "created_at": chrono::Utc::now().to_rfc3339(), "started_at": null, "finished_at": null, "exit_code": 0,
                "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
                "parent_id": parent, "root_id": parent.unwrap_or(id)
            }))
            .unwrap()
        };
        let root = task(None);
        store.save_task(&root).unwrap();
        store.save_task(&task(Some(root.id))).unwrap();
        store.save_task(&task(Some(root.id))).unwrap();
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            editor: vec!["code".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            limits: av_core::Limits::default(),
        };
        let app = router(Manager::new(store).unwrap(), &config);
        let completed = |uri: &'static str| {
            let app = app.clone();
            async move { call(&app, Method::GET, uri, None).await.1["completed"].clone() }
        };
        assert_eq!(completed("/api/tasks/counts").await, 3);
        assert_eq!(completed("/api/tasks/counts?roots=true").await, 1);
        assert_eq!(completed("/api/tasks/counts?roots=false").await, 2);
        let (_, list) = call(&app, Method::GET, "/api/tasks?roots=true", None).await;
        assert_eq!(list.as_array().unwrap().iter().map(|t| t["id"].clone()).collect::<Vec<_>>(), [json!(root.id)]);
        assert_eq!(call(&app, Method::GET, "/api/tasks/counts?roots=talvez", None).await.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn chats_ficam_fora_da_lista_e_o_shell_so_abre_em_pastas_conhecidas() {
        let project = std::env::temp_dir().join(format!("av-painel-{}", Uuid::new_v4()));
        std::fs::create_dir_all(project.join("sub")).unwrap();
        let project = project.canonicalize().unwrap();
        let store = av_core::Store::in_memory().unwrap();
        let mut chat = serde_json::from_value::<av_core::Task>(json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "oi", "cwd": project, "status": "completed",
            "created_at": chrono::Utc::now().to_rfc3339(), "started_at": null, "finished_at": null, "exit_code": 0,
            "session_id": null, "cost_usd": null, "summary": null, "retry_of": null, "chat": true
        }))
        .unwrap();
        store.save_task(&chat).unwrap();
        let manager = Manager::new(store).unwrap();
        manager.add_project(project.to_str().unwrap(), None).unwrap();
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            editor: vec!["code".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            limits: av_core::Limits::default(),
        };
        let app = router(manager, &config);
        let ids = |body: &serde_json::Value| body.as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        let (_, list) = call(&app, Method::GET, "/api/tasks", None).await;
        assert!(ids(&list).is_empty());
        let (_, counts) = call(&app, Method::GET, "/api/tasks/counts", None).await;
        assert_eq!(counts["completed"], 0);
        let (_, chats) = call(&app, Method::GET, "/api/tasks?chat=true", None).await;
        assert_eq!(ids(&chats), vec![chat.id.to_string()]);
        assert_eq!(call(&app, Method::GET, "/api/tasks?chat=talvez", None).await.0, StatusCode::BAD_REQUEST);

        let (status, promoted) = call(&app, Method::POST, &format!("/api/tasks/{}/promote", chat.id), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(promoted.get("chat").is_none());
        let (_, list) = call(&app, Method::GET, "/api/tasks", None).await;
        chat.spec.chat = false;
        assert_eq!(ids(&list), vec![chat.id.to_string()]);

        let shell = |cwd: &std::path::Path| Some(json!({ "agent": null, "cwd": cwd, "session_id": null, "cols": 80, "rows": 24 }));
        let (status, _) = call(&app, Method::POST, "/api/terminals", shell(&std::env::temp_dir())).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, info) = call(&app, Method::POST, "/api/terminals", shell(&project.join("sub"))).await;
        assert_eq!(status, StatusCode::CREATED, "{info}");
        assert!(info["agent"].is_null());
        let id = info["id"].as_str().unwrap();
        assert_eq!(call(&app, Method::POST, &format!("/api/terminals/{id}/close"), None).await.0, StatusCode::NO_CONTENT);
        std::fs::remove_dir_all(project).ok();
    }

    #[tokio::test]
    async fn health_traz_tarefas_ouvintes_e_tamanho_do_banco() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            editor: vec!["code".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            limits: av_core::Limits::default(),
        };
        let app = router(manager.clone(), &config);
        let _listening = manager.subscribe();
        manager.note_bus_lag(3);
        let mut tally = av_core::formats::Tally::default();
        tally.line(Some("token_usage_v2".into()), &[]);
        tally.line(None, &[]);
        manager.note_formats(AgentKind::Codex, av_core::formats::FormatSource::Session, tally);
        let (status, body) = call(&app, Method::GET, "/api/health", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["ok"], true);
        assert_eq!(body["tasks"]["running"], 0);
        assert_eq!(body["tasks"]["queued"], 0);
        assert_eq!(body["subscribers"], 1);
        assert_eq!(body["bus_lagged"], 3);
        assert!(body["db_bytes"].as_u64().unwrap() > 0);
        assert!(body["uptime_secs"].is_number());
        assert_eq!(body["terminals"], 0);
        assert_eq!(body["unknown_lines"], 1);
        assert_eq!(body["formats"][0]["agent"], "codex");
        assert_eq!(body["formats"][0]["source"], "session");
        assert_eq!(body["formats"][0]["lines"], 2);
        assert_eq!(body["formats"][0]["unknown_types"][0]["name"], "token_usage_v2");
        let (_, system) = call(&app, Method::GET, "/api/system", None).await;
        assert_eq!(system["formats"][0]["unknown_lines"], 1);
    }

    #[tokio::test]
    async fn mcp_responde_o_handshake_e_lista_as_ferramentas() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            editor: vec!["code".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            limits: av_core::Limits::default(),
        };
        let app = router(manager, &config);
        let uri = format!("/mcp/{}", Uuid::new_v4());
        let rpc = |id: u32, method: &str, params: serde_json::Value| {
            Some(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
        };

        let init = rpc(1, "initialize", json!({ "protocolVersion": "2025-03-26", "capabilities": {} }));
        let (status, body) = call(&app, Method::POST, &uri, init).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["id"], 1);
        assert_eq!(body["result"]["protocolVersion"], "2025-03-26");
        assert!(body["result"]["capabilities"]["tools"].is_object());

        // Notificação não tem resposta.
        let note = Some(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        assert_eq!(call(&app, Method::POST, &uri, note).await.0, StatusCode::ACCEPTED);

        let (_, body) = call(&app, Method::POST, &uri, rpc(2, "tools/list", json!({}))).await;
        let names: Vec<&str> =
            body["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"delegate") && names.contains(&"wait") && names.contains(&"merge"));
        assert_eq!(body["result"]["tools"][1]["inputSchema"]["type"], "object");

        // Erro de ferramenta volta como resultado, para o agent ler; método estranho é erro RPC.
        let delegate = rpc(3, "tools/call", json!({ "name": "delegate", "arguments": { "agent": "claude", "prompt": "x" } }));
        let (status, body) = call(&app, Method::POST, &uri, delegate).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["isError"], true);
        assert!(body["result"]["content"][0]["text"].as_str().unwrap().contains("tarefa não encontrada"));
        let (_, body) = call(&app, Method::POST, &uri, rpc(4, "resources/list", json!({}))).await;
        assert_eq!(body["error"]["code"], -32601);

        let (status, system) = call(&app, Method::GET, "/api/system", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(system["addr"], DEFAULT_ADDR);
        assert_eq!(system["limits"]["max_depth"], 2);
        assert!(system["limits"]["max_running"].is_null());
        assert!(system["limits"]["prune_days"].is_null());
        assert!(system["pid"].is_number() && system["worktrees"].is_string());
        assert!(system["mcp_url"].is_null(), "só `serve` liga a orquestração");
        assert_eq!((&system["session_scan_secs"], &system["session_watch_secs"]), (&json!(0), &json!(0)));

        // Presets: já vêm alguns prontos; criar, editar e apagar pela API.
        let (_, presets) = call(&app, Method::GET, "/api/presets", None).await;
        assert!(presets.as_array().unwrap().iter().any(|p| p["name"] == "Tech lead"));
        let body = json!({ "name": "Poeta", "agent": "codex", "instructions": "Em versos." });
        let (status, preset) = call(&app, Method::POST, "/api/presets", Some(body.clone())).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!((&preset["autonomy"], &preset["delegates_to"]), (&json!("edit"), &json!([])));
        assert_eq!(call(&app, Method::POST, "/api/presets", Some(body)).await.0, StatusCode::CONFLICT);
        let uri = format!("/api/presets/{}", preset["id"].as_str().unwrap());
        let edited = json!({ "name": "Poeta", "agent": "omp", "max_cost_usd": 2.5 });
        let (status, preset) = call(&app, Method::PUT, &uri, Some(edited.clone())).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!((&preset["agent"], &preset["max_cost_usd"]), (&json!("omp"), &json!(2.5)));
        let bad = json!({ "name": "claude", "agent": "omp" });
        assert_eq!(call(&app, Method::PUT, &uri, Some(bad)).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&app, Method::PUT, &uri, Some(edited)).await.0, StatusCode::NOT_FOUND);

        let tree = format!("/api/tasks/{}/tree", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &tree, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn etiquetas_contam_e_filtram_a_lista() {
        let store = av_core::Store::in_memory().unwrap();
        for (i, labels) in [json!(["bug", "sprint-12"]), json!(["bug"]), json!([])].into_iter().enumerate() {
            let task: av_core::Task = serde_json::from_value(json!({
                "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/proj",
                "status": "completed", "created_at": format!("2026-11-24T10:0{i}:00Z"),
                "started_at": null, "finished_at": null, "exit_code": 0, "session_id": null,
                "cost_usd": null, "summary": null, "retry_of": null, "labels": labels,
            }))
            .unwrap();
            store.save_task(&task).unwrap();
        }
        let manager = Manager::new(store).unwrap();
        let config = Config { addr: DEFAULT_ADDR.parse().unwrap(), db_path: PathBuf::new(), allowed_origins: Vec::new(), editor: vec!["code".into()], session_scan_secs: 0, session_watch_secs: 0, limits: av_core::Limits::default() };
        let app = router(manager, &config);
        let (status, labels) = call(&app, Method::GET, "/api/labels", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(labels, json!([{ "label": "bug", "count": 2 }, { "label": "sprint-12", "count": 1 }]));
        let (_, list) = call(&app, Method::GET, "/api/tasks?label=Sprint-12", None).await;
        assert_eq!(list.as_array().map(Vec::len), Some(1));
        let (_, counts) = call(&app, Method::GET, "/api/tasks/counts?label=bug", None).await;
        assert_eq!(counts["completed"], json!(2));
        let (status, _) = call(&app, Method::GET, "/api/tasks?label=a/b", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn rotas_de_comunicacao_entre_agents() {
        use av_core::comms::CommsEvent;
        let store = av_core::Store::in_memory().unwrap();
        let (root, child) = (Uuid::new_v4(), Uuid::new_v4());
        for (id, parent, prompt) in [(root, None, "Coordene a revisão"), (child, Some(root), "Revise o módulo de custo\nmais detalhes")] {
            let task: av_core::Task = serde_json::from_value(json!({
                "id": id, "agent": "claude_code", "prompt": prompt, "cwd": "/proj",
                "status": "completed", "created_at": "2026-11-24T10:00:00Z",
                "started_at": null, "finished_at": null, "exit_code": 0, "session_id": null,
                "cost_usd": null, "summary": null, "retry_of": null,
                "parent_id": parent, "root_id": parent.map(|_| root),
            }))
            .unwrap();
            store.save_task(&task).unwrap();
        }
        let at = chrono::Utc::now();
        let file = av_core::store::SessionFile { path: "/s.jsonl".into(), size: 1, mtime: 1, offset: 1, state: Default::default(), skipped: false, parent: None, root: None };
        let sent = CommsEvent::Sent { key: Some("m1".into()), to: "b".into(), body: Some("oi".into()), failed: false, encrypted: false, at };
        let lost = CommsEvent::Sent { key: Some("m2".into()), to: "c".into(), body: Some("alô".into()), failed: false, encrypted: false, at };
        let got = CommsEvent::Received { key: Some("m1".into()), from: Some("a".into()), from_session: None, handback: false, body: Some("oi".into()), delivered_at: at, read_at: Some(at), delivery: None, encrypted: false };
        let claude = av_core::model::AgentKind::ClaudeCode;
        let project = std::env::temp_dir();
        let project = project.to_str().unwrap();
        store.save_session_chunk(claude, "a", Some(project), Some("Sessão A"), &file, false, &Default::default(), &[sent, lost]).unwrap();
        // Sessão indexada de uma pasta que não é (mais) projeto cadastrado.
        store.save_session_chunk(claude, "fora", Some("/sem-projeto"), Some("Fora"), &file, false, &Default::default(), &[]).unwrap();
        // Chegou e ainda não foi lida: também é pendente.
        let unread = CommsEvent::Received { key: Some("m3".into()), from: Some("c".into()), from_session: None, handback: false, body: Some("ei".into()), delivered_at: at, read_at: None, delivery: Some("d3".into()), encrypted: false };
        store.save_session_chunk(claude, "b", None, None, &file, false, &Default::default(), &[got, unread]).unwrap();
        let config = Config { addr: DEFAULT_ADDR.parse().unwrap(), db_path: PathBuf::new(), allowed_origins: Vec::new(), editor: vec!["code".into()], session_scan_secs: 0, session_watch_secs: 0, limits: av_core::Limits::default() };
        let manager = Manager::new(store).unwrap();
        manager.add_project(project, None).unwrap();
        let app = router(manager, &config);

        let (status, view) = call(&app, Method::GET, &format!("/api/tasks/{child}/comms"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(view["parents"][0]["parent"], json!({ "kind": "task", "id": root }));
        assert_eq!(view["parents"][0]["label"], json!("Revise o módulo de custo"));
        let (_, tree) = call(&app, Method::GET, &format!("/api/comms/tree?task={child}"), None).await;
        assert_eq!(tree["nodes"].as_array().map(Vec::len), Some(2));
        assert_eq!(tree["root"]["id"], json!(root));

        let (_, view) = call(&app, Method::GET, "/api/sessions/claude_code/a/comms", None).await;
        let statuses: Vec<_> = view["messages"].as_array().unwrap().iter().map(|m| (m["id"].clone(), m["status"].clone(), m["to"]["id"].clone())).collect();
        assert!(statuses.contains(&(json!("m1"), json!("read"), json!("b"))), "{statuses:?}");
        let (_, pending) = call(&app, Method::GET, "/api/comms/pending", None).await;
        let mut pending: Vec<_> = pending.as_array().unwrap().iter().map(|m| (m["id"].clone(), m["status"].clone(), m["to"]["id"].clone())).collect();
        pending.sort_by_key(|p| p.0.to_string());
        assert_eq!(pending, [(json!("m2"), json!("sent"), json!(null)), (json!("m3"), json!("delivered"), json!("b"))]);
        let (_, tree) = call(&app, Method::GET, "/api/comms/tree?agent=claude_code&id=a", None).await;
        assert_eq!(tree["nodes"][0]["label"], json!("Sessão A"));

        // Sessões indexadas abrem pelo índice, inclusive as que a lista não mostra.
        let (status, info) = call(&app, Method::GET, "/api/sessions/claude_code/a/info", None).await;
        assert_eq!((status, &info["title"], &info["parent"]), (StatusCode::OK, &json!("Sessão A"), &json!(null)));
        assert_eq!(call(&app, Method::GET, "/api/sessions/claude_code/nenhuma/info", None).await.0, StatusCode::NOT_FOUND);
        // Fora dos projetos cadastrados, o índice não abre a sessão.
        assert_eq!(call(&app, Method::GET, "/api/sessions/claude_code/fora/info", None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::GET, "/api/sessions/claude_code/fora", None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::GET, "/api/comms/tree", None).await.0, StatusCode::BAD_REQUEST);
        let missing = format!("/api/tasks/{}/comms", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &missing, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn rotas_das_regras_de_etiqueta() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            editor: vec!["code".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            limits: av_core::Limits::default(),
        };
        let app = router(manager, &config);
        assert_eq!(call(&app, Method::GET, "/api/label-rules", None).await, (StatusCode::OK, json!([])));
        let rules = json!([{ "label": "Testes", "prompt_contains": " teste ", "agent": "codex" }]);
        let saved = call(&app, Method::PUT, "/api/label-rules", Some(rules)).await;
        let expected = json!([{ "label": "testes", "prompt_contains": "teste", "agent": "codex" }]);
        assert_eq!(saved, (StatusCode::OK, expected.clone()));
        assert_eq!(call(&app, Method::GET, "/api/label-rules", None).await, (StatusCode::OK, expected));
        // Regra sem condição é recusada com a mensagem do daemon.
        let (status, body) = call(&app, Method::PUT, "/api/label-rules", Some(json!([{ "label": "x" }]))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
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
