//! Daemon do agent-vision: expõe o [`Manager`] via HTTP (REST) e WebSocket.
//!
//! Ele é o dono dos processos dos agents. A CLI `av` e o app Tauri são só clientes,
//! então fechar a UI não interrompe nada.

use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;

use av_core::{BusMessage, Manager, ManagerError, TaskSpec};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use tower_http::cors::CorsLayer;
use uuid::Uuid;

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
    allowed_origins: std::sync::Arc<Vec<String>>,
    check_host: bool,
}

pub fn router(manager: Manager, config: &Config) -> Router {
    let state = AppState {
        manager,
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
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE]);

    Router::new()
        .route("/api/health", get(health))
        .route("/api/agents", get(agents))
        .route("/api/tasks", get(list_tasks).post(create_task))
        .route("/api/tasks/{id}", get(get_task))
        .route("/api/tasks/{id}/events", get(task_events))
        .route("/api/tasks/{id}/cancel", post(cancel_task))
        .route("/api/tasks/{id}/retry", post(retry_task))
        .route("/api/tasks/{id}/messages", post(send_message))
        .route("/api/ws", get(ws_upgrade))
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
struct ListQuery {
    limit: Option<usize>,
}

async fn list_tasks(State(s): State<AppState>, Query(q): Query<ListQuery>) -> Response {
    respond(s.manager.list_tasks(q.limit.unwrap_or(200).min(1000)))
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

// ------------------------------------------------------------------- helpers

fn respond<T: serde::Serialize>(r: Result<T, ManagerError>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => manager_error(e),
    }
}

fn manager_error(e: ManagerError) -> Response {
    let status = match &e {
        ManagerError::NotFound(_) => StatusCode::NOT_FOUND,
        ManagerError::Invalid(_) => StatusCode::BAD_REQUEST,
        ManagerError::NotRunning(_) | ManagerError::Busy(_) => StatusCode::CONFLICT,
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
}
