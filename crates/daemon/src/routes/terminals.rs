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

/// De quanto em quanto tempo o trecho novo da sessão de um terminal vira conversa e custo da tarefa.
const TERMINAL_SYNC: std::time::Duration = std::time::Duration::from_secs(2);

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
    // Terminal de uma tarefa: agent, pasta, sessão e conta vêm da tarefa, não do cliente (ADR 0019).
    if let Some(task_id) = spec.task_id {
        let manager = s.manager.clone();
        let task = match tokio::task::spawn_blocking(move || manager.get_task(task_id)).await {
            Ok(Ok(task)) => task,
            Ok(Err(e)) => return manager_error(e),
            Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
        };
        spec.agent = Some(task.spec.agent);
        spec.cwd = task.run_dir().to_owned();
        spec.session_id.clone_from(&task.session_id);
        spec.config_dir = task.spec.account.as_deref().and_then(|a| s.manager.claude_home_for(a));
        return task_terminal(s, spec, task_id).await;
    }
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
    keep_code_mode(&s, &mut spec).await;
    spawn_response(s.terminals.clone(), program, spec, |_| {}).await
}

/// Sessão do Code Mode do Claude Code: a CLI recusa retomá-la com o modo desligado, e o ambiente do daemon
/// pode não ser o do terminal onde ela nasceu. A variável vai no ambiente e no `--settings`.
async fn keep_code_mode(s: &AppState, spec: &mut TerminalSpec) {
    let (Some(agent), Some(session)) = (spec.agent, spec.session_id.as_deref().map(str::trim).filter(|id| !id.is_empty())) else { return };
    let (manager, session, home) = (s.manager.clone(), session.to_owned(), spec.config_dir.clone());
    let on = tokio::task::spawn_blocking(move || manager.session_code_mode(agent, &session, home.as_deref())).await;
    if on.unwrap_or(false) {
        spec.extra_args.extend(["--settings".to_owned(), av_core::adapters::code_mode_settings(true)]);
        spec.extra_env.push((av_core::adapters::CODE_MODE_ENV.to_owned(), "1".to_owned()));
    }
}

/// Abre o terminal de uma tarefa com um turno dela: o MCP da tarefa, o token só no ambiente e, ao sair
/// o processo, o fim do turno (uso lido da sessão, declaração do item, fila e avisos). Sem turno possível
/// (item entregue, worktree encerrada), abre só a sessão.
async fn task_terminal(s: AppState, mut spec: TerminalSpec, task_id: Uuid) -> Response {
    let Some(agent) = spec.agent else { return error(StatusCode::BAD_REQUEST, "tarefa sem agent") };
    let Some(program) = agent_program(&s.manager, agent) else {
        return error(StatusCode::BAD_REQUEST, &format!("{} não encontrado no PATH", agent.binary()));
    };
    let manager = s.manager.clone();
    let turn = match tokio::task::spawn_blocking(move || manager.begin_terminal_turn(task_id)).await {
        Ok(Ok(turn)) => turn,
        Ok(Err(ManagerError::Busy(_))) => {
            return error(StatusCode::CONFLICT, "a tarefa está rodando: abra o terminal quando o turno terminar");
        }
        Ok(Err(e)) => return manager_error(e),
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let Some(turn) = turn else {
        spec.task_id = None;
        keep_code_mode(&s, &mut spec).await;
        return spawn_response(s.terminals.clone(), program, spec, |_| {}).await;
    };
    spec.extra_args = turn.args;
    spec.extra_env = turn.env;
    keep_code_mode(&s, &mut spec).await;
    // Cancelar a tarefa fecha o terminal; o fim do processo fecha o turno.
    let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (manager, handle, flag) = (s.manager.clone(), tokio::runtime::Handle::current(), cancelled.clone());
    let on_exit = move |code: i32| {
        let cancelled = flag.load(std::sync::atomic::Ordering::SeqCst);
        handle.spawn(async move { manager.end_terminal_turn(task_id, Some(code), cancelled).await });
    };
    let terminals = s.terminals.clone();
    let response = spawn_response(terminals.clone(), program, spec, on_exit).await;
    if !response.status().is_success() {
        // O processo nem abriu: o turno fecha sem uso.
        s.manager.end_terminal_turn(task_id, None, false).await;
        return response;
    }
    let opened = s.terminals.list().into_iter().find(|t| t.task_id == Some(task_id) && t.exit_code.is_none());
    if let Some(pid) = opened.and_then(|t| s.terminals.get(t.id)).and_then(|t| t.pty().pid()) {
        s.manager.set_terminal_pid(task_id, pid).await;
    }
    // A conversa e o custo acompanham o terminal enquanto ele está aberto.
    let manager = s.manager.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(TERMINAL_SYNC).await;
            if !manager.sync_terminal_turn(task_id).await { break }
        }
    });
    let mut cancel = turn.cancel;
    tokio::spawn(async move {
        if (&mut cancel).await.is_ok() {
            cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
            for info in terminals.list().into_iter().filter(|t| t.task_id == Some(task_id) && t.exit_code.is_none()) {
                terminals.close(info.id);
            }
        }
    });
    response
}

async fn spawn_response(terminals: terminal::Terminals, program: PathBuf, spec: TerminalSpec,
    on_exit: impl FnOnce(i32) + Send + 'static) -> Response {
    match tokio::task::spawn_blocking(move || terminals.spawn_with(program, spec, on_exit)).await {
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
