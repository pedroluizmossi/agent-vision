//! Daemon do agent-vision: expõe o [`Manager`] via HTTP (REST) e WebSocket.
//!
//! Ele é o dono dos processos dos agents. A CLI `av` e o app Tauri são só clientes,
//! então fechar a UI não interrompe nada.

mod terminal;

use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;

use av_core::{AgentKind, BusMessage, Manager, ManagerError, TaskSpec};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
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
}

impl Config {
    /// Lê `AV_ADDR`, `AV_DB` e `AV_ALLOWED_ORIGINS` (separadas por vírgula).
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
    let manager = Manager::open(&config.db_path)?;
    let listener = tokio::net::TcpListener::bind(config.addr).await?;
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

#[derive(Clone)]
struct AppState {
    manager: Manager,
    terminals: Terminals,
    allowed_origins: std::sync::Arc<Vec<String>>,
    check_host: bool,
}

pub fn router(manager: Manager, config: &Config) -> Router {
    let state = AppState {
        manager,
        terminals: Terminals::default(),
        allowed_origins: std::sync::Arc::new(config.allowed_origins.clone()),
        check_host: config.addr.ip().is_loopback(),
    };
    let origins: Vec<HeaderValue> = config
        .allowed_origins
        .iter()
        .filter_map(|o| o.parse().ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::POST, Method::DELETE])
        .allow_headers([header::CONTENT_TYPE]);

    Router::new()
        .route("/api/health", get(health))
        .route("/api/agents", get(agents))
        .route("/api/agents/{kind}/models", get(agent_models))
        .route("/api/tasks", get(list_tasks).post(create_task))
        .route("/api/tasks/counts", get(task_counts))
        .route("/api/tasks/{id}", get(get_task).delete(delete_task))
        .route("/api/tasks/{id}/events", get(task_events))
        .route("/api/tasks/{id}/cancel", post(cancel_task))
        .route("/api/tasks/{id}/retry", post(retry_task))
        .route("/api/tasks/{id}/messages", post(send_message))
        .route("/api/tasks/{id}/review", get(task_review))
        .route("/api/tasks/{id}/worktree/merge", post(merge_worktree))
        .route("/api/tasks/{id}/worktree/discard", post(discard_worktree))
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects/{id}", delete(delete_project))
        .route("/api/projects/{id}/git", get(project_git))
        .route("/api/ws", get(ws_upgrade))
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

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }))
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

async fn list_tasks(State(s): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    respond(s.manager.list_tasks(q.limit.unwrap_or(200).min(1000), q.before))
}

async fn task_counts(State(s): State<AppState>) -> Response {
    respond(s.manager.task_counts())
}

async fn delete_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.delete_task(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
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

async fn create_task(State(s): State<AppState>, Json(spec): Json<TaskSpec>) -> Response {
    match s.manager.submit(spec) {
        Ok(task) => (StatusCode::CREATED, Json(task)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn get_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.get_task(id))
}

#[derive(Deserialize)]
struct EventsQuery {
    after: Option<u64>,
}

async fn task_events(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<EventsQuery>,
) -> Response {
    respond(s.manager.events(id, q.after))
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

async fn merge_worktree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.merge_worktree(id).await)
}

async fn discard_worktree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.discard_worktree(id).await)
}

async fn ws_upgrade(State(s): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| stream_bus(socket, s.manager))
}

/// Repassa todo o barramento ao cliente. Se o cliente ficar para trás,
/// avisa com `{"kind":"resync"}` para que ele recarregue o estado via REST.
async fn stream_bus(mut socket: WebSocket, manager: Manager) {
    let mut rx = manager.subscribe();
    loop {
        tokio::select! {
            msg = rx.recv() => {
                let text = match msg {
                    Ok(m) => serde_json::to_string::<BusMessage>(&m).unwrap_or_default(),
                    Err(RecvError::Lagged(_)) => r#"{"kind":"resync"}"#.to_string(),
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

async fn create_terminal(State(s): State<AppState>, Json(spec): Json<TerminalSpec>) -> Response {
    let Some(program) = agent_program(&s.manager, spec.agent) else {
        return error(StatusCode::BAD_REQUEST, &format!("{} não encontrado no PATH", spec.agent.binary()));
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

fn respond<T: serde::Serialize>(r: Result<T, ManagerError>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => manager_error(e),
    }
}

fn manager_error(e: ManagerError) -> Response {
    let status = match &e {
        ManagerError::NotFound(_) | ManagerError::ProjectNotFound(_) => StatusCode::NOT_FOUND,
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

    #[tokio::test]
    async fn projects_and_task_routes() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config {
            addr: DEFAULT_ADDR.parse().unwrap(),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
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
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&app, Method::GET, &format!("{uri}/git"), None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NOT_FOUND);

        let (status, counts) = call(&app, Method::GET, "/api/tasks/counts", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(counts["completed"], 0);
        let missing = format!("/api/tasks/{}", Uuid::new_v4());
        assert_eq!(call(&app, Method::DELETE, &missing, None).await.0, StatusCode::NOT_FOUND);
        let page = format!("/api/tasks?before={}", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &page, None).await.0, StatusCode::NOT_FOUND);
    }
}
