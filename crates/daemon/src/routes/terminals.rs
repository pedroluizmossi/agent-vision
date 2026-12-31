//! Rotas dos terminais (PTY em `crate::terminal`): abrir, fechar e o WebSocket de cada um.

use std::path::PathBuf;

use av_core::{AgentKind, Manager, ManagerError};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use super::{ApiResult, blocking, error, off_runtime, project_paths};
use crate::AppState;
use crate::terminal::{self, Attach, Chunk, RunRequest, TerminalError, TerminalSpec};

/// De quanto em quanto tempo o trecho novo da sessão de um terminal vira conversa e custo da tarefa.
const TERMINAL_SYNC: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/terminals", get(list_terminals).post(create_terminal))
        .route("/api/terminals/run", post(run_command))
        .route("/api/tasks/{id}/commands", get(list_reports))
        .route("/api/tasks/{id}/commands/{command}", delete(dismiss_report).put(send_report))
        .route("/api/tasks/{id}/commands/{command}/stop", post(stop_command))
        .route("/api/terminals/{id}/close", post(close_terminal))
        .route("/api/terminals/{id}/ws", get(terminal_ws))
}

async fn list_terminals(State(s): State<AppState>) -> Response {
    Json(s.terminals.list()).into_response()
}

async fn create_terminal(State(s): State<AppState>, Json(mut spec): Json<TerminalSpec>) -> ApiResult {
    // Terminal de uma tarefa: agent, pasta, sessão e conta vêm da tarefa, não do cliente (ADR 0019).
    if let Some(task_id) = spec.task_id {
        let task = blocking(&s.manager, move |m| m.get_task(task_id)).await?;
        spec.agent = Some(task.spec.agent);
        spec.cwd = task.run_dir().to_owned();
        spec.session_id.clone_from(&task.session_id);
        spec.config_dir = s.manager.account_home(&task.spec)?;
        // Numa task própria: o turno aberto por `begin_terminal_turn` só fecha quando o PTY existe (ou falha).
        // Se o cliente desistir do pedido no meio, a tarefa não pode ficar "rodando" até o daemon reiniciar.
        return tokio::spawn(task_terminal(s, spec, task_id))
            .await
            .unwrap_or_else(|e| Err(error(StatusCode::INTERNAL_SERVER_ERROR, &format!("falha ao abrir o terminal: {e}")).into()));
    }
    // Sessão do Claude Code de outra conta: o `--resume` só acha a sessão na pasta dela.
    if spec.agent == Some(AgentKind::ClaudeCode)
        && let Some(id) = spec.session_id.clone().filter(|id| !id.trim().is_empty())
    {
        let projects = project_paths(&s).await?;
        let reader = s.sessions.clone();
        let account = off_runtime(move || reader.session_place(projects, AgentKind::ClaudeCode, id.trim()))
            .await
            .ok()
            .flatten()
            .and_then(|place| place.account);
        spec.config_dir = account.and_then(|a| s.manager.claude_home_for(&a));
    }
    let program = match spec.agent {
        Some(agent) => agent_program(&s.manager, agent)
            .await?
            .ok_or_else(|| error(StatusCode::BAD_REQUEST, &format!("{} não encontrado no PATH", agent.binary())))?,
        // Um shell solto roda qualquer comando: só em pastas que o daemon conhece.
        None => {
            if !known_dir(&s, &spec.cwd).await? {
                return Err(error(StatusCode::FORBIDDEN, "o terminal só abre em pastas de projetos ou de tarefas").into());
            }
            terminal::shell_program()
        }
    };
    keep_code_mode(&s, &mut spec).await;
    spawn_response(s.terminals.clone(), program, spec, |_| {}).await
}

/// "Executar" da conversa (ADR 0068): roda o comando num shell livre que já está nesta pasta (200) ou num novo (201).
async fn run_command(State(s): State<AppState>, Json(request): Json<RunRequest>) -> ApiResult {
    if !known_dir(&s, &request.cwd).await? {
        return Err(error(StatusCode::FORBIDDEN, "o terminal só abre em pastas de projetos ou de tarefas").into());
    }
    if let Some(task) = request.report.as_ref().map(|report| report.task_id) {
        blocking(&s.manager, move |m| m.get_task(task)).await?;
    }
    let terminals = s.terminals.clone();
    match off_runtime(move || terminals.run(request)).await? {
        Ok((info, opened)) => Ok((if opened { StatusCode::CREATED } else { StatusCode::OK }, Json(info)).into_response()),
        Err(failed) => Err(terminal_error(failed)),
    }
}

/// Os comandos executados pela conversa, com o resultado até aqui. Os que o agent já recebeu vêm com `sent`.
async fn list_reports(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    let terminals = s.terminals.clone();
    Ok(Json(off_runtime(move || terminals.commands(id)).await?).into_response())
}

#[derive(Deserialize)]
struct SendReport {
    send: bool,
}

/// O usuário decide se o agent recebe este: `true` manda assim que puder, `false` segura.
async fn send_report(State(s): State<AppState>, Path((id, command)): Path<(Uuid, Uuid)>, Json(body): Json<SendReport>) -> Response {
    if s.terminals.reports.set_send(id, command, body.send) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        error(StatusCode::NOT_FOUND, "o comando não está mais esperando")
    }
}

/// Ctrl+C num comando da conversa que ainda roda.
async fn stop_command(State(s): State<AppState>, Path((id, command)): Path<(Uuid, Uuid)>) -> ApiResult {
    let terminals = s.terminals.clone();
    if off_runtime(move || terminals.stop_command(id, command)).await? {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Err(error(StatusCode::CONFLICT, "o comando não está rodando").into())
    }
}

/// O usuário não quer que o agent receba este.
async fn dismiss_report(State(s): State<AppState>, Path((id, command)): Path<(Uuid, Uuid)>) -> Response {
    if s.terminals.reports.dismiss(id, command) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        error(StatusCode::NOT_FOUND, "o comando não está mais esperando")
    }
}

/// Sessão do Code Mode do Claude Code: a CLI recusa retomá-la com o modo desligado, e o ambiente do daemon
/// pode não ser o do terminal onde ela nasceu. A variável vai no ambiente e no `--settings`.
async fn keep_code_mode(s: &AppState, spec: &mut TerminalSpec) {
    let (Some(agent), Some(session)) = (spec.agent, spec.session_id.as_deref().map(str::trim).filter(|id| !id.is_empty())) else { return };
    let (manager, session, home) = (s.manager.clone(), session.to_owned(), spec.config_dir.clone());
    let on = off_runtime(move || manager.session_code_mode(agent, &session, home.as_deref())).await;
    if on.unwrap_or(false) {
        spec.extra_args.extend(["--settings".to_owned(), av_core::adapters::code_mode_settings(true)]);
        spec.extra_env.push((av_core::adapters::CODE_MODE_ENV.to_owned(), "1".to_owned()));
    }
}

/// Abre o terminal de uma tarefa com um turno dela: o MCP da tarefa, o token só no ambiente e, ao sair
/// o processo, o fim do turno (uso lido da sessão, declaração do item, fila e avisos). Sem turno possível
/// (item entregue, worktree encerrada), abre só a sessão.
async fn task_terminal(s: AppState, mut spec: TerminalSpec, task_id: Uuid) -> ApiResult {
    let Some(agent) = spec.agent else { return Err(error(StatusCode::BAD_REQUEST, "tarefa sem agent").into()) };
    let Some(program) = agent_program(&s.manager, agent).await? else {
        return Err(error(StatusCode::BAD_REQUEST, &format!("{} não encontrado no PATH", agent.binary())).into());
    };
    let turn = match blocking(&s.manager, move |m| m.begin_terminal_turn(task_id)).await {
        Err(ManagerError::Busy(_)) => {
            return Err(error(StatusCode::CONFLICT, "a tarefa está rodando: abra o terminal quando o turno terminar").into());
        }
        turn => turn?,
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
    let response = match spawn_response(terminals.clone(), program, spec, on_exit).await {
        Ok(response) => response,
        Err(failed) => {
            // O processo nem abriu: o turno fecha sem uso.
            s.manager.end_terminal_turn(task_id, None, false).await;
            return Err(failed);
        }
    };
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
    Ok(response)
}

async fn spawn_response(terminals: terminal::Terminals, program: PathBuf, spec: TerminalSpec,
    on_exit: impl FnOnce(i32) + Send + 'static) -> ApiResult {
    match off_runtime(move || terminals.spawn_with(program, spec, on_exit)).await? {
        Ok(info) => Ok((StatusCode::CREATED, Json(info)).into_response()),
        Err(failed) => Err(terminal_error(failed)),
    }
}

fn terminal_error(failed: TerminalError) -> super::ApiError {
    match failed {
        TerminalError::Invalid(msg) => error(StatusCode::BAD_REQUEST, &msg).into(),
        TerminalError::Internal(err) => {
            tracing::error!("falha ao abrir terminal: {err:#}");
            error(StatusCode::INTERNAL_SERVER_ERROR, &format!("falha ao abrir terminal: {err}")).into()
        }
    }
}

/// A pasta é de um projeto cadastrado (ou está dentro de um), de uma worktree de tarefa ou das conversas do assistente.
async fn known_dir(s: &AppState, cwd: &str) -> Result<bool, ManagerError> {
    let (cwd, assistant) = (cwd.to_owned(), super::assistant::assistant_dir(&s.system.db_path));
    blocking(&s.manager, move |manager| {
        // Caminho canônico sem a forma estendida do Windows, como o da pasta do projeto (`av_core::paths`).
        let Ok(dir) = av_core::paths::canonicalize(&cwd) else { return Ok(false) };
        let own = [manager.worktrees_dir().to_path_buf(), assistant];
        Ok(own.iter().filter_map(|root| av_core::paths::canonicalize(root).ok()).any(|root| av_core::paths::path_within(&dir, &root))
            || manager.projects()?.iter().any(|p| av_core::paths::path_within(&dir, std::path::Path::new(&p.path))))
    })
    .await
}

/// O programa da CLI, procurado no `PATH`.
async fn agent_program(manager: &Manager, kind: AgentKind) -> Result<Option<PathBuf>, ManagerError> {
    blocking(manager, move |m| Ok(m.agents().into_iter().find(|a| a.kind == kind).and_then(|a| a.path).map(PathBuf::from))).await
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
        Some(term) => {
            term.shown();
            ws.protocols([crate::WS_PROTOCOL]).on_upgrade(move |socket| pipe_pty(socket, term.pty()))
        }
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
                    let written = off_runtime(move || term.write(&data)).await;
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
