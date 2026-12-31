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

use serde_json::Value;

use crate::adapters::claude::session::{self, Control, Line, PermissionRequest, PermissionUpdate, Reconcile};
use crate::adapters::codex::CodexLiveState;
use crate::adapters::{Invocation, ParseState, Tuning, Turn, agy, codex, omp};
use crate::model::{AgentKind, CommandDetail, TaskSpec};

/// Invocação para abrir o processo de sessão viva do `spec.agent` (sempre com `stdin` vazio e aberto). `bridge`: o `av`, que
/// serve de ponte para o Antigravity; sem ele, essa CLI não tem sessão viva (`Manager::live_enabled`). `attachments`: a pasta
/// de anexos da tarefa, para a CLI que só libera pastas na abertura (o Claude Code).
pub(crate) fn invocation(
    spec: &TaskSpec,
    program: PathBuf,
    turn: &Turn,
    tuning: &Tuning,
    bridge: Option<&Path>,
    attachments: &Path,
) -> Invocation {
    let inv = match spec.agent {
        AgentKind::ClaudeCode => session::invocation(spec, program, turn, attachments),
        AgentKind::Agy => agy::live_invocation(spec, program, turn, bridge.unwrap_or(Path::new("av"))),
        AgentKind::Omp => omp::live_invocation(spec, program, turn),
        AgentKind::Codex => codex::live_invocation(spec, program, turn),
    };
    tuning.apply(spec.agent, inv, true)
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

/// A invocação que descreve o processo depois de `control` aceito ([`session::applied`]).
pub(crate) fn applied(agent: AgentKind, current: &Invocation, control: &Control) -> Invocation {
    let (AgentKind::Codex | AgentKind::Omp, Control::SetEffort(effort)) = (agent, control) else {
        return session::applied(current, std::slice::from_ref(control));
    };
    let (args, _) = split_effort(agent, &current.args);
    let mut args: Vec<String> = args.into_iter().map(str::to_owned).collect();
    args.extend(match agent {
        AgentKind::Codex => vec!["-c".to_owned(), format!("{CODEX_EFFORT}\"{effort}\"")],
        _ => vec![format!("{OMP_EFFORT}{effort}")],
    });
    Invocation { args, ..current.clone() }
}

const CODEX_EFFORT: &str = "model_reasoning_effort=";
const OMP_EFFORT: &str = "--thinking=";

/// Os argumentos sem o esforço, e o esforço.
fn split_effort(agent: AgentKind, args: &[String]) -> (Vec<&str>, Option<&str>) {
    let mut rest: Vec<&str> = Vec::with_capacity(args.len());
    let mut effort = None;
    let mut it = args.iter().map(String::as_str);
    while let Some(arg) = it.next() {
        match agent {
            AgentKind::Codex if arg.starts_with(CODEX_EFFORT) => {
                // O `-c` que o anunciou.
                rest.pop();
                effort = Some(arg[CODEX_EFFORT.len()..].trim_matches('"'));
            }
            AgentKind::Omp if arg.starts_with(OMP_EFFORT) => effort = Some(&arg[OMP_EFFORT.len()..]),
            AgentKind::Agy | AgentKind::ClaudeCode if arg == "--effort" => effort = it.next(),
            _ => rest.push(arg),
        }
    }
    (rest, effort)
}

/// [`reconcile`] nas CLIs em que só o esforço muda sem reabrir. `stable` tira o que o processo já tem em memória depois do
/// primeiro turno. Voltar ao padrão (sem esforço) reabre: nenhuma delas tem um pedido para isso.
pub(crate) fn reconcile_effort(agent: AgentKind, current: &Invocation, next: &Invocation, stable: impl Fn(&[&str]) -> Vec<String>) -> Reconcile {
    let ((a, before), (b, after)) = (split_effort(agent, &current.args), split_effort(agent, &next.args));
    if stable(&a) != stable(&b) || current.env != next.env || current.program != next.program {
        return Reconcile::Reopen;
    }
    match (before, after) {
        (x, y) if x == y => Reconcile::Keep(Vec::new()),
        (_, Some(effort)) => Reconcile::Keep(vec![Control::SetEffort(effort.to_owned())]),
        (_, None) => Reconcile::Reopen,
    }
}

/// Um comando de barra que a sessão aceita, sem a barra. O campo da conversa os oferece, e só um deles sai da mensagem como
/// comando: qualquer outro texto com `/` na frente é para o modelo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SlashCommand {
    pub name: String,
    /// O arquivo da skill, na CLI que o pede de volta (Codex).
    pub path: Option<String>,
    pub skill: bool,
    pub description: Option<String>,
}

/// Maior descrição guardada: ela aparece numa linha do menu, e a de uma skill pode ter parágrafos.
const MAX_DESCRIPTION: usize = 200;

impl SlashCommand {
    pub(crate) fn named(name: impl Into<String>) -> Self {
        Self { name: name.into(), path: None, skill: false, description: None }
    }

    /// Com a descrição da CLI, numa linha só.
    pub(crate) fn described(self, description: &serde_json::Value) -> Self {
        let words = description.as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        let mut text: String = words.chars().take(MAX_DESCRIPTION).collect();
        if text.len() < words.len() {
            text.push('…');
        }
        Self { description: Some(text).filter(|t| !t.is_empty()), ..self }
    }

    pub(crate) fn detail(&self) -> CommandDetail {
        CommandDetail { name: self.name.clone(), skill: self.skill, description: self.description.clone() }
    }
}

/// O nome e o resto de um texto que começa como um comando (`/compact foco`), e não como um caminho (`/home/x`).
pub fn split_command(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start().strip_prefix('/')?;
    let (name, rest) = text.split_at(text.find(char::is_whitespace).unwrap_or(text.len()));
    let valid = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | ':' | '.' | '-'));
    valid.then(|| (name, rest.trim()))
}

/// O comando de `known` que abre `text`, com o resto do texto.
pub(crate) fn command_of<'a, 't>(known: &'a [SlashCommand], text: &'t str) -> Option<(&'a SlashCommand, &'t str)> {
    let (name, rest) = split_command(text)?;
    Some((known.iter().find(|c| c.name == name)?, rest))
}

/// A CLI diz os nomes no começo de cada turno (`init`): do que ela contou na abertura, só valem as descrições.
pub(crate) fn names_every_turn(agent: AgentKind) -> bool {
    agent == AgentKind::ClaudeCode
}

/// O id do pedido da lista de comandos.
pub(crate) const COMMANDS_ID: &str = "av-commands";

/// O pedido da lista de comandos, na CLI que não a manda sozinha.
pub(crate) fn commands_line(agent: AgentKind, cwd: &str) -> Option<String> {
    match agent {
        AgentKind::Codex => Some(codex::live_skills_line(COMMANDS_ID, cwd)),
        AgentKind::Omp => Some(omp::live_commands_line(COMMANDS_ID)),
        // O Claude Code a manda no `init` de cada turno, e a ponte do Antigravity, ao abrir.
        AgentKind::ClaudeCode | AgentKind::Agy => None,
    }
}

/// Monta a linha NDJSON de entrada para iniciar um turno na sessão viva. `commands`: os que a sessão aceita. No Claude Code e
/// na ponte do Antigravity, quem reconhece o comando é o outro lado.
pub(crate) fn turn_message(
    agent: AgentKind,
    spec: &TaskSpec,
    turn: &Turn,
    uuid: &str,
    thread_id: Option<&str>,
    commands: &[SlashCommand],
) -> String {
    match agent {
        AgentKind::ClaudeCode => session::turn_message(turn, uuid),
        AgentKind::Agy => agy::live_turn_message(spec, turn, uuid),
        AgentKind::Omp => omp::live_turn_message(spec, turn, uuid, commands),
        AgentKind::Codex => codex::live_turn_message(spec, turn, thread_id.unwrap_or(""), uuid, commands),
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

/// O processo aberto com esta invocação manda ao host as perguntas do agent, porque há quem responda (ADR 0030).
pub(crate) fn asks(agent: AgentKind, inv: &Invocation) -> bool {
    let flag = match agent {
        AgentKind::ClaudeCode => session::PROMPT_TOOL_FLAG,
        AgentKind::Agy => agy::ASK_FLAG,
        AgentKind::Codex => codex::ASK_ARG,
        AgentKind::Omp => return false,
    };
    inv.args.iter().any(|a| a == flag)
}

/// A linha que aceita um pedido da CLI. `input`: o do pedido, com as respostas numa pergunta.
pub(crate) fn allow_line(agent: AgentKind, request_id: &str, input: &Value, updates: &[PermissionUpdate], codex_state: &CodexLiveState) -> String {
    match agent {
        AgentKind::Codex => codex::live_answer(codex_state, request_id, input),
        _ => session::allow(request_id, input, updates),
    }
}

/// A linha que nega um pedido. `message` vai ao modelo na CLI que aceita um motivo; `written` é o que o usuário escreveu no
/// lugar de escolher, na que só aceita respostas (Codex).
pub(crate) fn deny_line(agent: AgentKind, request: &PermissionRequest, message: &str, written: Option<&str>, codex_state: &CodexLiveState) -> String {
    match agent {
        AgentKind::Codex => codex::live_skip(codex_state, request, written),
        _ => session::deny(&request.request_id, message),
    }
}

/// A linha que recusa um pedido que o host não atende ([`session::Frame::Unsupported`]).
pub(crate) fn refuse_line(agent: AgentKind, request_id: &str, subtype: &str, message: &str, codex_state: &CodexLiveState) -> String {
    match agent {
        AgentKind::Codex => codex::live_refuse(codex_state, request_id, message),
        _ => session::refuse(request_id, subtype, message),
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
        (AgentKind::Codex, Control::SetEffort(effort)) => codex::live_set_effort(id, codex_state, effort),
        (AgentKind::Omp, Control::SetEffort(effort)) => Some(omp::live_set_effort(id, effort)),
        (AgentKind::Agy, Control::SetEffort(effort)) => Some(agy::live_set_effort(id, effort)),
        _ => None,
    }
}

/// Como passar para o segundo plano o comando que segura o turno, para o agent voltar a responder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToBackground {
    /// Um pedido próprio ([`Control::Background`]), sem mensagem.
    Control,
    /// Só uma mensagem no meio do turno ([`SendNow::Steer`]) solta o comando ([`BACKGROUND_MESSAGE`]).
    Message,
    /// A CLI não tem um pedido, e nenhum comando a segura por mais que alguns segundos.
    Alone,
}

pub(crate) fn to_background(agent: AgentKind) -> ToBackground {
    match agent {
        AgentKind::ClaudeCode => ToBackground::Control,
        AgentKind::Codex | AgentKind::Omp => ToBackground::Message,
        AgentKind::Agy => ToBackground::Alone,
    }
}

/// A mensagem que solta o comando em [`ToBackground::Message`]. Sem o pedido de encerrar o turno, o modelo volta a esperar o
/// comando (conferido com o Codex 0.179.0 e o Oh My Pi 19.8.6).
pub(crate) const BACKGROUND_MESSAGE: &str = "Deixe o comando em andamento rodando em segundo plano: não espere por ele, não o \
    encerre e não o rode de novo. Se houver mais o que fazer sem o resultado dele, siga; senão, encerre o turno agora dizendo \
    em uma frase o que ficou rodando.";

/// A CLI abre um turno quando um comando em segundo plano acaba. Nas outras, acabou o último, acabou o trabalho.
pub(crate) fn wakes_after_background(agent: AgentKind) -> bool {
    matches!(agent, AgentKind::ClaudeCode | AgentKind::Agy)
}

/// A CLI espera o comando em segundo plano com o turno aberto, sem fechar a resposta que já deu. As outras a fecham com um
/// `Result` antes.
pub(crate) fn rests_mid_turn(agent: AgentKind) -> bool {
    agent == AgentKind::Omp
}

/// O que uma subtarefa sabe do comando que ela deixa vivo: ele segura a entrega a quem a delegou (ADR 0113). O Antigravity
/// solta sozinho o comando demorado, então ali o pedido é esperar por ele.
pub(crate) fn subtask_commands_guide(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::Agy => {
            "Um comando ainda rodando segura a entrega da sua resposta, e a sua CLI solta sozinha em segundo plano o que passa de 10 \
             segundos: não termine antes dele. Não vigie o CI nem deixe um servidor ligado: termine dizendo o que falta conferir."
        }
        _ => {
            "Um comando deixado em segundo plano segura a entrega da sua resposta até acabar. Não vigie o CI nem deixe um servidor \
             ligado: termine dizendo o que falta conferir."
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_esforco_muda_sem_reabrir_em_toda_cli() {
        for agent in [AgentKind::Codex, AgentKind::Omp, AgentKind::Agy, AgentKind::ClaudeCode] {
            let inv = |effort: Option<&str>, model: Option<&str>| {
                let spec: TaskSpec = serde_json::from_value(serde_json::json!({
                    "agent": agent, "prompt": "p", "cwd": "/tmp", "autonomy": "full", "effort": effort, "model": model,
                }))
                .unwrap();
                invocation(&spec, "cli".into(), &Turn::first(&spec), &Tuning::default(), None, Path::new("/anexos"))
            };
            let high = Control::SetEffort("high".into());
            for from in [None, Some("low")] {
                let open = inv(from, None);
                assert_eq!(reconcile(agent, &open, &inv(Some("high"), None)), Reconcile::Keep(vec![high.clone()]), "{agent:?}");
                let now = applied(agent, &open, &high);
                assert_eq!(reconcile(agent, &now, &inv(Some("high"), None)), Reconcile::Keep(Vec::new()), "{agent:?}");
                assert_eq!(reconcile(agent, &now, &inv(None, None)), Reconcile::Reopen, "{agent:?}");
            }
            if agent != AgentKind::ClaudeCode {
                assert_eq!(reconcile(agent, &inv(None, None), &inv(Some("high"), Some("outro"))), Reconcile::Reopen, "{agent:?}");
            }
        }
    }
}
