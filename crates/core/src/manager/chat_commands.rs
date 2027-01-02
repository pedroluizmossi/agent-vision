//! Lista e roda os comandos da conversa (ADR 0125). Os tipos estão em [`crate::chat_commands`]; quem separa o comando do texto e
//! atende os de plugin é o daemon (`chat_commands.rs`).
//!
//! - **Só o usuário roda um comando** (a rota confere o token mestre), numa conversa que fala com ele e está parada: quem trabalha
//!   no comando mexe na mesma pasta que o agent dela.
//! - **Nunca com mais acesso do que a conversa tem** ([`WorkflowOrigin::Chat`]).
//! - **Um comando por vez em cada conversa** ([`Manager::check_no_command`]), e nenhuma mensagem abre um turno enquanto um passo com
//!   acesso total trabalha ([`Manager::command_writing`]): os dois gravariam na mesma pasta. O passo seguinte espera o turno acabar, e a
//!   resposta da pessoa a um passo também ([`Manager::check_conversation_rests`]).
//! - **A execução trabalha onde a conversa trabalha**: numa isolada, na worktree dela ([`WorkflowRequest::base`]).
//! - **O registro na conversa vem antes de a execução abrir** ([`EventKind::ChatCommand`]): o log é do `Runner` com um turno aberto.
//!   O id da execução sai do `seq` dele.
//! - **O fim chega ao agent** por uma espera (ADR 0107). A resposta de um plugin vai com a mensagem seguinte do usuário
//!   ([`crate::turn_notes::TurnNote::CommandRan`]).

use std::collections::HashMap;

use chrono::Utc;
use uuid::Uuid;

use super::projects::project_of;
use super::workflows::{META_RUN, WorkflowOrigin, WorkflowRequest, run_id_of};
use super::{Manager, ManagerError, Result};
use crate::chat_commands::{BUILT_IN, ChatCommand, ChatCommandSource, CommandText, MAX_MESSAGES, MAX_OUTPUT, PREFIX, conversation};
use crate::model::{AgentKind, Autonomy, BusMessage, CommandDetail, EventKind, ProjectScope, Task, TaskEvent, TaskFilter, WorktreeState};
use crate::store::off_runtime;
use crate::turn_notes::NotedCommand;
use crate::workflows::interp::{Context, Ref};
use crate::workflows::{self, CommandSpec, Input, StepKind, Workflow, WorkflowRun, WorkflowRunStatus, WorkflowStepStatus};

/// Respostas de plugin que esperam a próxima mensagem do usuário.
const MAX_PENDING: usize = 5;
/// As conversas mais recentes olhadas atrás da lista de comandos da CLI.
const KNOWN_FROM: usize = 10;

/// O workflow que um comando roda.
#[derive(Debug, Clone)]
pub struct CommandWorkflow {
    pub name: String,
    /// O texto dele, se não está na biblioteca.
    pub source: Option<String>,
    /// A entrada que recebe o texto do comando e a que recebe o fim da conversa.
    pub input: Option<String>,
    pub conversation: Option<String>,
    /// O maior acesso de quem oferece o comando: o aprovado de um plugin.
    pub ceiling: Autonomy,
}

fn invalid(message: impl Into<String>) -> ManagerError {
    ManagerError::Invalid(message.into())
}

fn text_of(command: &CommandSpec, inputs: &[Input]) -> (CommandText, Option<String>) {
    let Some(input) = command.input.as_ref().and_then(|id| inputs.iter().find(|i| i.id == *id)) else { return (CommandText::None, None) };
    let text = if input.required && input.default.is_none() { CommandText::Required } else { CommandText::Optional };
    (text, input.prompt.clone())
}

fn built_in(workflow: Workflow) -> Option<ChatCommand> {
    let command = workflow.command.as_ref()?;
    let (text, hint) = text_of(command, &workflow.inputs);
    Some(ChatCommand {
        name: format!("{PREFIX}:{}", command.name),
        title: workflow.title.clone().unwrap_or_default(),
        description: workflow.description.clone(),
        text,
        hint,
        source: ChatCommandSource::App,
        access: workflow.max_permission().autonomy(),
        problem: None,
    })
}

impl Manager {
    /// Os comandos do app e os dos workflows do usuário. Os de plugin são do daemon.
    pub fn chat_commands(&self) -> Result<Vec<ChatCommand>> {
        let mut out: Vec<ChatCommand> = BUILT_IN.iter().filter_map(|source| built_in(workflows::parse(source).ok()?)).collect();
        for info in self.workflows()? {
            let Some(command) = &info.command else { continue };
            let (text, hint) = text_of(command, &info.inputs);
            let mut mine = ChatCommand {
                name: format!("{PREFIX}:{}", command.name),
                title: info.title.clone().unwrap_or_else(|| info.name.clone()),
                description: info.description.clone(),
                text,
                hint,
                source: ChatCommandSource::Workflow { name: info.name.clone() },
                access: info.permission.autonomy(),
                problem: info.errors.first().map(|d| format!("o workflow {} tem erros: {d}", info.name)),
            };
            match out.iter_mut().find(|known| known.name == mine.name) {
                None => out.push(mine),
                Some(known) => {
                    if let ChatCommandSource::Workflow { name } = &known.source {
                        mine.problem = Some(format!("os workflows {name} e {} usam o mesmo comando: mude o de um deles", info.name));
                    }
                    *known = mine;
                }
            }
        }
        Ok(out)
    }

    /// Os comandos que a CLI `agent` disse ter neste projeto na conversa mais recente que os trouxe, para o menu antes de ela abrir. Vazio se
    /// nenhuma das últimas os trouxe: os de outro projeto não valem aqui.
    pub fn known_commands(&self, project: Uuid, agent: AgentKind) -> Result<Vec<CommandDetail>> {
        self.project(project)?;
        let filter = TaskFilter { project: Some(ProjectScope::Project(project)), agent: Some(agent), ..Default::default() };
        for task in self.list_tasks(KNOWN_FROM, None, &filter)? {
            let (names, details) = off_runtime(|| self.inner.store.said_commands(task.id))?;
            if !names.is_empty() {
                let mut known: HashMap<String, CommandDetail> = details.into_iter().map(|detail| (detail.name.clone(), detail)).collect();
                return Ok(names.into_iter().map(|name| known.remove(&name).unwrap_or(CommandDetail { name, skill: false, description: None })).collect());
            }
        }
        Ok(Vec::new())
    }

    /// Roda o comando `name` (`av:fix`) do app ou da biblioteca na conversa `id`. `chosen`: o acesso que o usuário escolheu junto, no
    /// lugar do da conversa. Devolve a conversa.
    pub fn run_chat_command(&self, id: Uuid, name: &str, text: &str, chosen: Option<Autonomy>) -> Result<Task> {
        let command = self.chat_commands()?.into_iter().find(|c| c.name == name).ok_or_else(|| invalid(format!("o comando `/{name}` não existe")))?;
        if let Some(problem) = command.problem {
            return Err(invalid(format!("`/{name}` não roda: {problem}")));
        }
        command.text.check(name, text).map_err(invalid)?;
        let (workflow, source) = match command.source {
            ChatCommandSource::Workflow { name } => (self.workflow_file(&name)?.source, None),
            _ => {
                let source = BUILT_IN.iter().find(|source| {
                    workflows::parse(source).ok().and_then(|w| w.command).is_some_and(|c| name.strip_prefix(PREFIX).and_then(|n| n.strip_prefix(':')) == Some(&c.name))
                });
                let source = (*source.ok_or_else(|| invalid("comando desconhecido"))?).to_owned();
                (source.clone(), Some(source))
            }
        };
        let workflow = workflows::parse(&workflow).map_err(|_| invalid("o workflow do comando mudou: tente de novo"))?;
        let CommandSpec { input, conversation, .. } = workflow.command.unwrap_or_default();
        self.run_command_workflow(id, name, text, CommandWorkflow { name: workflow.name, source, input, conversation, ceiling: Autonomy::Full }, chosen)
    }

    /// Roda `call` para o comando `name` na conversa `id`, até o menor acesso entre o dela (ou o `chosen`) e o de `call`.
    pub fn run_command_workflow(&self, id: Uuid, name: &str, text: &str, call: CommandWorkflow, chosen: Option<Autonomy>) -> Result<Task> {
        let task = self.commanded(id)?;
        let project = project_of(&self.projects()?, task.origin()).map(|p| p.id).ok_or_else(|| invalid("um comando só roda numa conversa de um projeto"))?;
        let mut inputs = HashMap::new();
        if let Some(input) = call.input {
            inputs.insert(input, text.to_owned());
        }
        if let Some(input) = &call.conversation {
            inputs.insert(input.clone(), self.said_lately(&task)?);
        }
        let origin = WorkflowOrigin::Chat(id, self.command_access(&task, chosen).min(call.ceiling));
        let mut request = WorkflowRequest { source: call.source, conversation: call.conversation, ..WorkflowRequest::new(project, call.name, inputs, origin) };
        request.base = task.worktree.as_ref().map(|_| id);
        // Antes de gravar na conversa: um comando recusado não deixa rastro.
        let _turn = self.command_turn(id);
        self.check_no_command(id)?;
        let title = self.check_run(&request)?;
        self.check_changes(&task, &request)?;
        let (seq, run) = self.log_command(id, |seq| {
            let run = run_id_of(&command_ref(id, seq));
            (EventKind::ChatCommand { command: name.to_owned(), text: text.to_owned(), title, run: Some(run), output: None, failed: false }, run)
        })?;
        self.user_spoke(id);
        let run = self.run_workflow(WorkflowRequest { client_ref: Some(command_ref(id, seq)), ..request }).inspect_err(|_| {
            tracing::warn!(task = %id, run = %run, "o comando `/{name}` ficou na conversa sem a execução");
        })?;
        // Sem vaga para outra espera, a execução segue, e o cartão da conversa a mostra.
        if let Err(e) = self.watch(id, &run.id.to_string(), None) {
            tracing::info!(task = %id, run = %run.id, "o fim do comando não volta ao agent: {e}");
        }
        self.get_task(id)
    }

    /// A vez de abrir uma execução na pasta da conversa: dois pedidos juntos não passam os dois pela conferência.
    pub(super) fn command_turn(&self, id: Uuid) -> impl Drop + use<'_> {
        self.inner.claims.lock(run_id_of(&format!("chat-command:{id}")))
    }

    /// Recusa outra execução na conversa enquanto uma está aberta.
    pub(super) fn check_no_command(&self, id: Uuid) -> Result<()> {
        match off_runtime(|| self.inner.store.open_runs_of(id))?.first() {
            None => Ok(()),
            Some(run) if run.status == WorkflowRunStatus::WaitingHuman => {
                Err(ManagerError::Conflict(format!("`{}` espera a sua resposta nesta conversa: responda ou cancele a execução antes de rodar outra", run.label())))
            }
            Some(run) => Err(ManagerError::Conflict(format!("`{}` ainda roda nesta conversa: espere ou cancele a execução antes de rodar outra", run.label()))),
        }
    }

    /// O nome do comando que está mudando a pasta da conversa agora. Um passo só de leitura não conta, nem um parado esperando a
    /// pessoa. O Assistente também abre execuções, mas não trabalha na pasta delas.
    pub(super) fn command_writing(&self, id: Uuid) -> Result<Option<String>> {
        if !self.get_task(id)?.spec.chat_kind.is_panel() {
            return Ok(None);
        }
        for run in off_runtime(|| self.inner.store.open_runs_of(id))? {
            let steps = off_runtime(|| self.inner.store.workflow_steps(run.id))?;
            for step in steps.iter().filter(|step| step.status == WorkflowStepStatus::Running && step.ask.is_none()) {
                // A pergunta do agent do passo fica na linha até o turno da resposta acabar.
                if step.question.is_some_and(|task| self.get_task(task).is_ok_and(|task| task.status.is_idle())) {
                    continue;
                }
                let writes = match step.task {
                    Some(task) => self.get_task(task).is_ok_and(|task| task.spec.autonomy == Autonomy::Full),
                    None => is_command_step(&run.source, &step.step),
                };
                if writes {
                    return Ok(Some(run.label().to_owned()));
                }
            }
        }
        Ok(None)
    }

    /// [`Manager::command_writing`] como recusa.
    pub(super) fn check_not_writing(&self, id: Uuid) -> Result<()> {
        match self.command_writing(id)? {
            None => Ok(()),
            Some(name) => Err(ManagerError::Conflict(format!("`{name}` está mudando os arquivos desta conversa: espere o passo acabar ou cancele a execução"))),
        }
    }

    /// O contrário de [`Manager::check_not_writing`]: com o agent da conversa trabalhando, a pessoa não faz o comando `run` seguir.
    pub(super) fn check_conversation_rests(&self, run: &WorkflowRun) -> Result<()> {
        let Some(id) = run.base.or(run.origin_id) else { return Ok(()) };
        // Num agendamento ou num bot, o id não é de uma tarefa.
        let Some(task) = off_runtime(|| self.inner.store.get_task(id))? else { return Ok(()) };
        if task.spec.chat_kind.is_panel() && (!task.status.is_idle() || self.engaged(id)) {
            return Err(ManagerError::Conflict("o agent da conversa está trabalhando na mesma pasta: espere ele terminar para o comando seguir".into()));
        }
        Ok(())
    }

    /// Um comando do app que trabalha sobre o diff não gasta um agent sem nenhum.
    fn check_changes(&self, task: &Task, request: &WorkflowRequest) -> Result<()> {
        if !request.source.as_ref().is_some_and(|source| source.contains("{{ git.diff }}")) {
            return Ok(());
        }
        let mut ctx = Context::new("", task.run_dir());
        ctx.worktree = task.worktree.clone();
        let diff = ctx.value(&Ref::GitDiff).map_err(invalid)?;
        if diff.as_str().is_none_or(|diff| diff.trim().is_empty()) {
            return Err(invalid("não há mudanças nesta conversa para o comando olhar"));
        }
        Ok(())
    }

    /// A conversa `id`, se ela pode rodar um comando agora.
    pub fn commanded(&self, id: Uuid) -> Result<Task> {
        let task = self.get_task(id)?;
        let talks = task.parent_id.is_none() && task.spec.review_of.is_none() && task.spec.chat_kind.is_panel() && !task.meta.contains_key(META_RUN);
        if !talks {
            return Err(invalid("só uma conversa sua roda comandos do agent-vision"));
        }
        if task.worktree.as_ref().is_some_and(|wt| wt.state != WorktreeState::Active) {
            return Err(ManagerError::Conflict("a worktree desta conversa foi encerrada".into()));
        }
        if !task.status.is_idle() || self.engaged(id) {
            return Err(ManagerError::Conflict("espere o agent terminar para rodar o comando: os dois trabalhariam na mesma pasta".into()));
        }
        Ok(task)
    }

    /// O acesso que um comando tem nesta conversa. A orquestração direta sem plano aprovado só lê.
    pub fn command_access(&self, task: &Task, chosen: Option<Autonomy>) -> Autonomy {
        if self.awaiting_plan(task) { Autonomy::ReadOnly } else { chosen.unwrap_or(task.spec.autonomy) }
    }

    /// Guarda na conversa a resposta de um plugin a um comando. `false`: há um turno aberto, e o log é dele; tente depois.
    pub fn command_answered(&self, id: Uuid, name: &str, title: &str, text: &str, answer: std::result::Result<&str, &str>) -> Result<bool> {
        let output = crate::redaction::clip(answer.unwrap_or_else(|e| e).trim(), MAX_OUTPUT);
        let failed = answer.is_err();
        let kind = EventKind::ChatCommand { command: name.to_owned(), text: text.to_owned(), title: title.to_owned(), run: None, output: Some(output.clone()), failed };
        match self.log_command(id, |_| (kind, ())) {
            Err(ManagerError::Conflict(_)) => return Ok(false),
            other => other?,
        };
        let noted = NotedCommand { command: name.to_owned(), output, failed };
        off_runtime(|| self.inner.store.update_task(id, |task| {
            task.marks.commands.push(noted);
            let extra = task.marks.commands.len().saturating_sub(MAX_PENDING);
            task.marks.commands.drain(..extra);
            true
        }))?;
        Ok(true)
    }

    /// Grava o evento que `make` monta para o `seq` que ele recebe, numa conversa sem turno.
    fn log_command<T>(&self, id: Uuid, make: impl FnOnce(u64) -> (EventKind, T)) -> Result<(u64, T)> {
        let _claim = self.inner.claims.lock(id);
        let task = self.get_task(id)?;
        if !task.status.is_idle() || self.engaged(id) {
            return Err(ManagerError::Conflict("a conversa começou outro turno: tente de novo quando ele terminar".into()));
        }
        let seq = self.inner.store.last_seq(id)? + 1;
        let (kind, out) = make(seq);
        let event = TaskEvent { task_id: id, seq, ts: Utc::now(), kind };
        self.inner.store.append_event(&event)?;
        self.publish(BusMessage::TaskEvent(event));
        Ok((seq, out))
    }

    fn said_lately(&self, task: &Task) -> Result<String> {
        let events = self.inner.store.tail_messages(task.id, MAX_MESSAGES)?;
        Ok(conversation(events.into_iter().filter_map(|event| match event.kind {
            EventKind::UserMessage { text, parts, author, .. } => Some((author.map_or_else(|| "Usuário".into(), |a| a.label()), crate::model::compose(&text, &parts))),
            EventKind::Message { text } => Some((task.spec.agent.label().to_owned(), text)),
            _ => None,
        }).collect::<Vec<_>>().into_iter()))
    }
}

/// O passo `key` roda um programa na pasta (`type: command`).
fn is_command_step(source: &str, key: &str) -> bool {
    let id = key.split('[').next().unwrap_or_default();
    workflows::parse(source).ok().and_then(|w| Some(matches!(w.step(id)?.kind, StepKind::Command(_)))).unwrap_or(false)
}

fn command_ref(task: Uuid, seq: u64) -> String {
    format!("chat-command:{task}:{seq}")
}
