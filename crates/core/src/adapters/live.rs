//! Protocolo unificado de sessão viva para todos os agents suportados (Claude Code, Antigravity, Oh My Pi e
//! Codex).
//!
//! Cada CLI mantém um processo por tarefa entre turnos pelo seu protocolo nativo em stdio:
//! - **Claude Code**: `claude -p --input-format stream-json --output-format stream-json` (ADR 0028, controle
//!   bidirecional completo em [`super::claude::session`]).
//! - **Antigravity (`agy`)**: `--input-format stream-json --output-format stream-json` com stdin aberto (uma
//!   mensagem NDJSON por turno).
//! - **Oh My Pi (`omp`)**: `--mode rpc` com handshake `ready`, comando `prompt` e `abort`.
//! - **Codex (`codex`)**: `codex app-server` (JSON-RPC 2.0 sobre stdio com `initialize`, `thread/start` ou
//!   `thread/resume`, `turn/start`, `turn/steer` e `turn/interrupt`).
//!
//! O que muda de uma CLI para a outra no meio de um turno sai daqui ([`send_now`], [`wakes_after_background`],
//! [`leaves_commands`]): o `Runner` e o dono do processo não perguntam qual é o agent.

use std::path::PathBuf;

use crate::adapters::claude::session::{self, Control, Line, Reconcile};
use crate::adapters::codex::CodexLiveState;
use crate::adapters::{Invocation, ParseState, Turn, agy, claude, codex, omp};
use crate::model::{AgentKind, CacheTtl, TaskSpec};

/// Invocação para abrir o processo de sessão viva do `spec.agent` (sempre com `stdin` vazio e aberto).
pub(crate) fn invocation(
    spec: &TaskSpec,
    program: PathBuf,
    turn: &Turn,
    cache_ttl: Option<CacheTtl>,
) -> Invocation {
    match spec.agent {
        AgentKind::ClaudeCode => claude::with_cache_ttl(session::invocation(spec, program, turn), cache_ttl),
        AgentKind::Agy => agy::live_invocation(spec, program, turn),
        AgentKind::Omp => omp::live_invocation(spec, program, turn),
        AgentKind::Codex => codex::live_invocation(spec, program, turn),
    }
}

/// Decide se o processo vivo aberto com `current` pode atender `next` (com ou sem controles) ou precisa reabrir.
pub(crate) fn reconcile(agent: AgentKind, current: &Invocation, next: &Invocation) -> Reconcile {
    match agent {
        AgentKind::ClaudeCode => session::reconcile(current, next),
        AgentKind::Agy => agy::live_reconcile(current, next),
        AgentKind::Omp => omp::live_reconcile(current, next),
        AgentKind::Codex => codex::live_reconcile(current, next),
    }
}

/// Monta a linha NDJSON de entrada para iniciar um turno na sessão viva.
pub(crate) fn turn_message(
    agent: AgentKind,
    spec: &TaskSpec,
    turn: &Turn,
    uuid: &str,
    thread_id: Option<&str>,
) -> String {
    match agent {
        AgentKind::ClaudeCode => session::turn_message(turn, uuid),
        AgentKind::Agy => agy::live_turn_message(spec, turn),
        AgentKind::Omp => omp::live_turn_message(turn, uuid),
        AgentKind::Codex => codex::live_turn_message(spec, turn, thread_id.unwrap_or(""), &format!("turn-{uuid}")),
    }
}

/// Interpreta uma linha do stdout da sessão viva no formato nativo do `agent`.
pub(crate) fn read_line(
    agent: AgentKind,
    text: &str,
    state: &mut ParseState,
    codex_state: &mut CodexLiveState,
) -> Line {
    match agent {
        AgentKind::ClaudeCode => session::read_line(text, state),
        AgentKind::Agy => agy::read_live_line(text, state),
        AgentKind::Omp => omp::read_live_line(text, state),
        AgentKind::Codex => codex::read_live_line(text, state, codex_state),
    }
}

/// Linha para interromper um turno em andamento (ou `None` se a CLI não tiver controle de interrupção em stdio).
pub(crate) fn interrupt_line(
    agent: AgentKind,
    req_id: &str,
    codex_state: &CodexLiveState,
) -> Option<String> {
    match agent {
        AgentKind::ClaudeCode => Some(session::control(req_id, &Control::Interrupt)),
        AgentKind::Omp => Some(omp::live_abort(req_id)),
        AgentKind::Codex => codex_state
            .thread_id
            .as_deref()
            .zip(codex_state.turn_id.as_deref())
            .map(|(th, tu)| codex::live_interrupt(req_id, th, tu)),
        AgentKind::Agy => None,
    }
}

/// Linha de encerramento gracioso antes de fechar o stdin (quando a CLI tem uma).
pub(crate) fn end_session_line(agent: AgentKind, req_id: &str) -> Option<String> {
    match agent {
        AgentKind::ClaudeCode => Some(session::control(req_id, &Control::EndSession)),
        AgentKind::Agy | AgentKind::Omp | AgentKind::Codex => None,
    }
}

/// Como a CLI recebe uma mensagem no meio de um turno (o "enviar agora", ADR 0030).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SendNow {
    /// A mensagem comum, seguida de [`Control::SendNow`].
    Interrupt,
    /// Um pedido próprio ([`steer_message`]), que a CLI aceita ou recusa ([`session::Frame::Steer`]) e depois confirma
    /// que leu ([`session::Frame::SteerRead`]).
    Steer,
    /// Não recebe: a mensagem abre o turno seguinte. O `stream-json` do Antigravity só lê a próxima linha depois do
    /// `result`, também com `queuedMessages: "send-immediately"` no `--settings` (conferido com o 1.6.2).
    AtTurnEnd,
}

pub(crate) fn send_now(agent: AgentKind) -> SendNow {
    match agent {
        AgentKind::ClaudeCode => SendNow::Interrupt,
        AgentKind::Codex | AgentKind::Omp => SendNow::Steer,
        AgentKind::Agy => SendNow::AtTurnEnd,
    }
}

const STEER_PREFIX: &str = "steer-";

/// O id do pedido que leva a mensagem `uuid` ao turno em andamento.
pub(crate) fn steer_id(uuid: &str) -> String {
    format!("{STEER_PREFIX}{uuid}")
}

/// A mensagem do pedido `id`, se ele é de [`steer_id`].
pub(crate) fn steered(id: &str) -> Option<String> {
    id.strip_prefix(STEER_PREFIX).map(str::to_owned)
}

/// A linha que põe a mensagem `uuid` no turno em andamento ([`SendNow::Steer`]). `None`: a CLI ainda não disse qual é o
/// turno, ou não recebe assim.
pub(crate) fn steer_message(agent: AgentKind, turn: &Turn, uuid: &str, thread_id: Option<&str>, turn_id: Option<&str>) -> Option<String> {
    match agent {
        AgentKind::Codex => Some(codex::live_steer(turn, uuid, thread_id?, turn_id?)),
        AgentKind::Omp => Some(omp::live_steer(turn, uuid)),
        AgentKind::ClaudeCode | AgentKind::Agy => None,
    }
}

/// A linha de um controle, na CLI que o conhece.
pub(crate) fn control_line(agent: AgentKind, id: &str, control: &Control, codex_state: &CodexLiveState) -> Option<String> {
    match (agent, control) {
        (_, Control::Interrupt) => interrupt_line(agent, id, codex_state),
        (AgentKind::ClaudeCode, _) => Some(session::control(id, control)),
        (AgentKind::Codex, Control::StopTask(item)) => codex::live_stop_command(id, codex_state, item),
        _ => None,
    }
}

/// A CLI abre um turno quando um comando em segundo plano acaba. Nas outras, acabou o último, acabou o trabalho.
pub(crate) fn wakes_after_background(agent: AgentKind) -> bool {
    agent == AgentKind::ClaudeCode
}

/// Interromper o turno pode deixar um comando rodando: quem cancela pede o fim dele à parte ([`stop_commands`]).
pub(crate) fn leaves_commands(agent: AgentKind) -> bool {
    matches!(agent, AgentKind::Codex | AgentKind::Omp)
}

/// Uma mensagem do meio do turno que a CLI aceitou fica na fila dela até ser lida, mesmo com o turno acabado: ela abre o
/// seguinte sozinha. Nas outras, quem manda de novo é o daemon.
pub(crate) fn keeps_queue(agent: AgentKind) -> bool {
    agent == AgentKind::Omp
}

/// Como encerrar os comandos que o turno interrompido deixou rodando ([`leaves_commands`]).
pub(crate) enum StopCommands {
    /// Não ficou nenhum.
    Nothing,
    /// Esta linha os encerra, e a CLI responde.
    Line(String),
    /// A CLI não tem um pedido para isso: só encerrando o processo dela.
    Kill,
}

pub(crate) fn stop_commands(agent: AgentKind, id: &str, state: &ParseState, codex_state: &CodexLiveState) -> StopCommands {
    match agent {
        AgentKind::Codex => codex::live_stop_commands(id, codex_state).map_or(StopCommands::Kill, StopCommands::Line),
        // O `abort` encerra o comando em primeiro plano; o que passou para o segundo segue (conferido com o 19.8.6).
        AgentKind::Omp if !state.jobs.is_empty() => StopCommands::Kill,
        AgentKind::ClaudeCode | AgentKind::Agy | AgentKind::Omp => StopCommands::Nothing,
    }
}
