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
//!   `thread/resume`, `turn/start` e `turn/interrupt`).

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

/// Se o agent aceita o controle `send_now` no meio de um turno (ADR 0030).
pub(crate) fn supports_send_now(agent: AgentKind) -> bool {
    agent == AgentKind::ClaudeCode
}
