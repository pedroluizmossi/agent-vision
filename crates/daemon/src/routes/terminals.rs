//! Rotas dos terminais (PTY em `crate::terminal`): abrir, fechar e o WebSocket de cada um.

use std::path::PathBuf;

use av_core::{AgentKind, Manager, ManagerError};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use super::{error, manager_error, project_paths};
use crate::AppState;
use crate::terminal::{self, Attach, Chunk, TerminalError, TerminalSpec};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/terminals", get(list_terminals).post(create_terminal))
        .route("/api/terminals/{id}/close", post(close_terminal))
        .route("/api/terminals/{id}/ws", get(terminal_ws))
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
        Some(term) => ws.protocols([crate::WS_PROTOCOL]).on_upgrade(move |socket| pipe_pty(socket, term.pty())),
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
/// Também serve o WebSocket dos serviços (`routes::services`), com o mesmo protocolo.
pub(super) async fn pipe_pty(mut socket: WebSocket, term: std::sync::Arc<terminal::Pty>) {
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
