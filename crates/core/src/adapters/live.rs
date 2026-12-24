//! Protocolo unificado de sessão viva para todos os agents suportados (Claude Code, Antigravity, Oh My Pi e
//! Codex).
//!
//! Cada CLI mantém um processo por tarefa entre turnos pelo seu protocolo nativo em stdio:
//! - **Claude Code**: `claude -p --input-format stream-json --output-format stream-json` (ADR 0028, controle
//!   bidirecional completo em [`super::claude::session`]).
//! - **Antigravity (`agy`)**: a ponte `av agy-hub` (ADR 0057), que sobe um `agy --hub` e fala NDJSON com o daemon.
//! - **Oh My Pi (`omp`)**: `--mode rpc` com handshake `ready`, comando `prompt` e `abort`.
//! - **Codex (`codex`)**: `codex app-server` (JSON-RPC 2.0 sobre stdio com `initialize`, `thread/start` ou
//!   `thread/resume`, `turn/start`, `turn/steer` e `turn/interrupt`).
//!
//! O que muda de uma CLI para a outra no meio de um turno sai daqui ([`send_now`], [`wakes_after_background`],
//! [`leaves_commands`]): o `Runner` e o dono do processo não perguntam qual é o agent.

use std::path::{Path, PathBuf};

use crate::adapters::claude::session::{self, Control, Line, Reconcile};
use crate::adapters::codex::CodexLiveState;
use crate::adapters::{Invocation, ParseState, Turn, agy, claude, codex, omp};
use crate::model::{AgentKind, CacheTtl, TaskSpec};

/// Invocação para abrir o processo de sessão viva do `spec.agent` (sempre com `stdin` vazio e aberto). `bridge`: o `av`, que
/// serve de ponte para o Antigravity; sem ele, essa CLI não tem sessão viva (`Manager::live_enabled`).
pub(crate) fn invocation(
    spec: &TaskSpec,
    program: PathBuf,
    turn: &Turn,
    cache_ttl: Option<CacheTtl>,
    bridge: Option<&Path>,
) -> Invocation {
    match spec.agent {
        AgentKind::ClaudeCode => claude::with_cache_ttl(session::invocation(spec, program, turn), cache_ttl),
        AgentKind::Agy => agy::live_invocation(spec, program, turn, bridge.unwrap_or(Path::new("av"))),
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
        AgentKind::Agy => agy::live_turn_message(spec, turn, uuid),
        AgentKind::Omp => omp::live_turn_message(turn, uuid),
        AgentKind::Codex => codex::live_turn_message(spec, turn, thread_id.unwrap_or(""), uuid),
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
        AgentKind::Agy => Some(agy::live_interrupt(req_id)),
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
}

pub(crate) fn send_now(agent: AgentKind) -> SendNow {
    match agent {
        AgentKind::ClaudeCode => SendNow::Interrupt,
        AgentKind::Codex | AgentKind::Omp | AgentKind::Agy => SendNow::Steer,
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
        AgentKind::Agy => Some(agy::live_steer(turn, uuid)),
        AgentKind::ClaudeCode => None,
    }
}

/// A linha de um controle, na CLI que o conhece.
pub(crate) fn control_line(agent: AgentKind, id: &str, control: &Control, codex_state: &CodexLiveState) -> Option<String> {
    match (agent, control) {
        (_, Control::Interrupt) => interrupt_line(agent, id, codex_state),
        (AgentKind::ClaudeCode, _) => Some(session::control(id, control)),
        (AgentKind::Codex, Control::StopTask(item)) => codex::live_stop_command(id, codex_state, item),
        (AgentKind::Agy, Control::StopTask(task)) => Some(agy::live_stop_task(id, task)),
        _ => None,
    }
}

/// A CLI abre um turno quando um comando em segundo plano acaba. Nas outras, acabou o último, acabou o trabalho.
pub(crate) fn wakes_after_background(agent: AgentKind) -> bool {
    matches!(agent, AgentKind::ClaudeCode | AgentKind::Agy)
}

/// Interromper o turno pode deixar um comando rodando: quem cancela pede o fim dele à parte ([`stop_commands`]).
pub(crate) fn leaves_commands(agent: AgentKind) -> bool {
    matches!(agent, AgentKind::Codex | AgentKind::Omp | AgentKind::Agy)
}

/// Encerrar os comandos em segundo plano pode deixar um subagent trabalhando, com o turno da CLI já fechado: quem encerra a
/// espera pede o fim de tudo ([`stop_commands`]).
pub(crate) fn leaves_subagents(agent: AgentKind) -> bool {
    agent == AgentKind::Agy
}

/// Uma mensagem do meio do turno que a CLI aceitou fica na fila dela até ser lida, mesmo com o turno acabado: ela abre o
/// seguinte sozinha. Nas outras, quem manda de novo é o daemon.
pub(crate) fn keeps_queue(agent: AgentKind) -> bool {
    matches!(agent, AgentKind::Omp | AgentKind::Agy)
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
        // Também sem turno aberto na CLI: a ponte para a conversa, os comandos e os subagents, e só então responde.
        AgentKind::Agy => StopCommands::Line(agy::live_interrupt(id)),
        AgentKind::ClaudeCode | AgentKind::Omp => StopCommands::Nothing,
    }
}

#[cfg(test)]
mod last_message_tests {
    use super::*;
    use crate::model::EventKind;

    /// O `ParseState` dura o processo inteiro: a resposta de um turno não pode virar o resultado do seguinte.
    #[test]
    fn turno_sem_texto_nao_mostra_a_resposta_do_anterior() {
        let cases: [(AgentKind, &[&str], &[&str]); 3] = [
            (AgentKind::Agy, &[
                r#"{"event":"step_update","step_update":{"step_index":0,"step_type":"agent_response","state":"DONE","text":"resposta do turno 1"}}"#,
                r#"{"event":"result","result":{"status":"SUCCESS","response":"resposta do turno 1"}}"#,
            ], &[r#"{"event":"result","result":{"status":"CANCELLED"}}"#]),
            (AgentKind::Codex, &[
                r#"{"method":"item/completed","params":{"item":{"type":"agentMessage","text":"resposta do turno 1"}}}"#,
                r#"{"method":"turn/completed","params":{"turn":{"id":"t1","status":"failed","error":{"message":"limite"}}}}"#,
            ], &[r#"{"method":"turn/completed","params":{"turn":{"id":"t2","status":"interrupted"}}}"#]),
            (AgentKind::Omp, &[
                r#"{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"resposta do turno 1"}]}}"#,
                r#"{"type":"agent_end","messages":[{"role":"assistant","stopReason":"error","errorMessage":"limite"}],"isTerminal":true}"#,
            ], &[r#"{"type":"agent_start"}"#, r#"{"type":"agent_end","messages":[{"role":"assistant","stopReason":"aborted"}],"isTerminal":true}"#]),
        ];
        for (agent, first, second) in cases {
            let (mut state, mut codex) = (ParseState::default(), CodexLiveState::default());
            let mut results = |lines: &[&str]| -> Vec<Option<String>> {
                lines.iter().flat_map(|line| read_line(agent, line, &mut state, &mut codex).events)
                    .filter_map(|e| match e { EventKind::Result { text, .. } => Some(text), _ => None })
                    .collect()
            };
            assert_eq!(results(first).len(), 1, "{agent:?}");
            assert_eq!(results(second), [None], "{agent:?}");
        }
    }
}
