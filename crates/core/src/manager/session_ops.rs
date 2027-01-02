//! O que se pede à sessão da CLI fora de um turno (ADR 0059): ver os servidores MCP, perguntar em paralelo, voltar a uma
//! mensagem e ramificar. O protocolo de cada CLI é de [`crate::adapters::ops`]; quem tem o quê, de [`crate::features`].
//!
//! - **Tudo passa pelo processo vivo**: fechado, ele abre como em [`Manager::warm_session`]. A exceção é a pergunta paralela
//!   do Oh My Pi, um processo à parte numa cópia temporária da sessão.
//! - **A pergunta paralela nunca muda nada**: a cópia só lê, não entra no log da tarefa e não abre turno. Vale também com um
//!   turno em andamento. O uso dela não é contado: as CLIs não o informam à parte.
//! - **Voltar e ramificar só com a tarefa parada**, sob `claims` da conferência ao fim, como quem manda mensagem.
//! - **Voltar acha a mensagem ou recusa.** Sem certeza de qual é, nada muda. Os arquivos vão antes da conversa: se eles
//!   falharem, a conversa ainda está inteira.
//! - **Depois de voltar, o processo fecha.** O turno seguinte reabre a sessão já no ponto novo, sem estado velho do leitor.
//! - **A volta procura o texto composto** ([`crate::model::compose`]), que é o que a CLI guardou, e devolve a mensagem em partes.
//! - **O log não perde nada**: [`EventKind::Rewound`] diz de onde até onde a conversa saiu do contexto do agent.

use std::time::Duration;

use serde_json::Value;
use uuid::Uuid;

use super::live::{Close, LiveHandle};
use super::workspaces::SPACE_META;
use super::{Manager, ManagerError, Result, SubmitOptions};
use crate::adapters::ops::{self, CodexSide, McpServer, Target};
use crate::features::Feature;
use crate::model::{AgentKind, Autonomy, BusMessage, EventKind, MessagePart, Task, TaskEvent, TaskStatus, WarmOutcome, WorktreeState};
use crate::store::off_runtime;
use crate::turn_context::ContextGroup;

/// Prazo de um pedido que a CLI responde sem chamar o modelo.
const QUERY_TIMEOUT: Duration = Duration::from_secs(20);
/// Prazo de uma pergunta paralela, que chama o modelo.
const SIDE_TIMEOUT: Duration = Duration::from_secs(180);
/// Maior pergunta paralela, em caracteres.
const MAX_QUESTION: usize = 8_000;

/// O que voltar a uma mensagem faria.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RewindPreview {
    /// A mensagem, para escrevê-la de novo.
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<MessagePart>>")]
    pub parts: Vec<MessagePart>,
    /// Os arquivos que voltariam juntos. `None`: a CLI não volta arquivos.
    pub files: Option<Vec<String>>,
    /// Por que os arquivos não podem voltar, na CLI que os volta.
    pub files_error: Option<String>,
}

/// Uma mensagem a que dá para voltar, como está no log.
#[derive(Clone, Copy)]
struct Point<'a> {
    text: &'a str,
    parts: &'a [MessagePart],
    id: Option<&'a str>,
}

/// Uma mensagem no log: o `seq` e, se dá para voltar a ela, o que ela diz.
type Said<'a> = (u64, Option<Point<'a>>);

/// O texto escrito de uma mensagem e o que foi junto dele.
#[derive(Debug, Clone, PartialEq, serde::Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RewoundMessage {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<MessagePart>>")]
    pub parts: Vec<MessagePart>,
}

/// As mensagens do usuário que ainda estão no contexto do agent, sem as desfeitas por uma volta, com o `seq` de cada uma.
/// Uma entrega de subtarefa também chega à CLI como mensagem, mas não é um ponto de volta (`None`).
fn standing(events: &[TaskEvent]) -> Vec<Said<'_>> {
    let mut found: Vec<Said> = Vec::new();
    // O pedido que abre um turno entra no log antes de o turno começar. Se o turno termina sem ter começado (cancelado na
    // espera ou com a CLI abrindo), ele não está na conversa dela.
    let (mut running, mut unsent) = (false, false);
    for e in events {
        match &e.kind {
            EventKind::Error { .. } | EventKind::Notice { .. } | EventKind::TurnNotes { .. } | EventKind::ChatCommand { .. } => continue,
            EventKind::Status { status: TaskStatus::Cancelled | TaskStatus::Failed, .. } if unsent => drop(found.pop()),
            EventKind::UserMessage { by_tool: true, .. } => continue,
            EventKind::UserMessage { text, parts, message_id, .. } => found.push((e.seq, Some(Point { text, parts, id: message_id.as_deref() }))),
            EventKind::Delivery { .. } | EventKind::Watched { .. } | EventKind::PanelRefused { .. } => found.push((e.seq, None)),
            EventKind::Rewound { to, .. } => found.retain(|(seq, _)| seq < to),
            _ => {}
        }
        if let EventKind::Status { status, .. } = e.kind {
            running = status == TaskStatus::Running;
        }
        unsent = !running && matches!(e.kind, EventKind::UserMessage { .. });
    }
    found
}

fn target(events: &[TaskEvent], seq: u64) -> Result<(Target, RewoundMessage)> {
    let list = standing(events);
    let at = list.iter().position(|(s, _)| *s == seq);
    let Some((at, point)) = at.and_then(|at| Some((at, list[at].1?))) else {
        return Err(ManagerError::Invalid("esta mensagem não está mais na conversa do agent".into()));
    };
    if at == 0 {
        return Err(ManagerError::Invalid("a primeira mensagem abre a conversa; para mudá-la, use Editar e reenviar".into()));
    }
    let target = Target {
        message_id: point.id.map(str::to_owned),
        // O que a CLI guardou, com o corte que a mensagem levou.
        text: crate::model::compose_sent(point.text, point.parts),
        later: list.len() - 1 - at,
        last_id: list.last().and_then(|(_, m)| *m).and_then(|m| m.id).map(str::to_owned),
    };
    Ok((target, RewoundMessage { text: point.text.to_owned(), parts: point.parts.to_vec() }))
}

fn refused(what: &str) -> impl FnOnce(String) -> ManagerError + '_ {
    move |reason| ManagerError::Invalid(format!("{what}: {reason}"))
}

/// Os servidores MCP do processo. Só nas CLIs que os contam ([`Feature::McpStatus`]).
pub(super) async fn mcp_of(handle: &LiveHandle) -> std::result::Result<Vec<McpServer>, String> {
    let (agent, thread) = (handle.agent(), handle.thread_id());
    let answer = handle.query(move |rid| ops::mcp_line(agent, rid, thread.as_deref()).unwrap_or_default(), QUERY_TIMEOUT).await?;
    Ok(ops::mcp_servers(agent, &answer))
}

/// Pergunta à CLI o que ocupa o contexto agora, sem esperar: o pedido vai na frente do que se mandar depois a ela, e a
/// resposta chega pela task. `None`: a CLI não informa (ou, na resposta, não respondeu no prazo ou já saiu). Ninguém espera
/// por ela, então o prazo é o dos outros pedidos: um curto só perderia a resposta de uma máquina ocupada.
pub(super) fn context_groups(handle: &LiveHandle) -> Option<tokio::task::JoinHandle<Option<Vec<ContextGroup>>>> {
    let agent = handle.agent();
    ops::context_line(agent, "")?;
    let answer = handle.query(move |rid| ops::context_line(agent, rid).unwrap_or_default(), QUERY_TIMEOUT);
    Some(tokio::spawn(async move {
        match answer.await {
            Ok(answer) => ops::context_groups(agent, &answer),
            Err(reason) => {
                tracing::debug!(agent = agent.as_str(), "a CLI não disse o que ocupa o contexto: {reason}");
                None
            }
        }
    }))
}

impl Manager {
    /// `agent` atende `feature` neste daemon.
    pub(super) fn has_feature(&self, agent: AgentKind, feature: Feature) -> bool {
        crate::features::support(agent, feature).support.works() && (!feature.needs_live() || self.live_enabled(agent))
    }

    fn need(&self, task: &Task, feature: Feature) -> Result<()> {
        if self.has_feature(task.spec.agent, feature) {
            return Ok(());
        }
        Err(ManagerError::Invalid(format!("o {} não oferece isto aqui: {}", task.spec.agent.label(), feature.title())))
    }

    /// O processo vivo da tarefa, aberto se preciso.
    async fn session_handle(&self, id: Uuid) -> Result<LiveHandle> {
        if let Some(handle) = self.live_handle(id) {
            return Ok(handle);
        }
        let reason = match self.warm_session(id).await? {
            WarmOutcome::NoSession => "a tarefa ainda não tem uma conversa aberta com a CLI",
            WarmOutcome::NoSlot => "há sessões demais abertas; feche uma ou espere",
            WarmOutcome::Busy => "a tarefa está abrindo a CLI; tente de novo em instantes",
            _ => "a CLI não abriu a sessão",
        };
        self.live_handle(id).ok_or_else(|| ManagerError::Invalid(reason.into()))
    }

    /// Os servidores MCP que a CLI da tarefa carregou, e quais não conectaram.
    pub async fn task_mcp(&self, id: Uuid) -> Result<Vec<McpServer>> {
        let task = off_runtime(|| self.get_task(id))?;
        self.need(&task, Feature::McpStatus)?;
        mcp_of(&self.session_handle(id).await?).await.map_err(refused("a CLI não disse o estado dos servidores"))
    }

    /// Responde `question` com o contexto da conversa, sem entrar nela nem parar o turno em andamento.
    pub async fn ask_aside(&self, id: Uuid, question: &str) -> Result<String> {
        let question = question.trim().to_owned();
        if question.is_empty() || question.chars().count() > MAX_QUESTION {
            return Err(ManagerError::Invalid(format!("a pergunta precisa ter de 1 a {MAX_QUESTION} caracteres")));
        }
        let task = off_runtime(|| self.get_task(id))?;
        self.need(&task, Feature::SideQuestion)?;
        let failed = refused("a pergunta não teve resposta");
        let answer = match task.spec.agent {
            AgentKind::Omp => self.aside_in_copy(&task, &question).await,
            AgentKind::Codex => self.aside_in_thread(&self.session_handle(id).await?, &question).await,
            agent => {
                let line = move |rid: &str| ops::side_line(agent, rid, &question).unwrap_or_default();
                let answer = self.session_handle(id).await?.query(line, SIDE_TIMEOUT).await;
                answer.and_then(|v| ops::side_answer(&v).ok_or_else(|| "a CLI respondeu vazio".into()))
            }
        };
        answer.map_err(failed)
    }

    /// Codex: uma cópia da thread, na mesma conexão, que não vai para o disco.
    async fn aside_in_thread(&self, handle: &LiveHandle, question: &str) -> std::result::Result<String, String> {
        let thread = handle.thread_id().ok_or("a conversa ainda não abriu")?;
        let copy = handle.query(move |rid| ops::codex_side_fork(rid, &thread), QUERY_TIMEOUT).await?;
        let copy = ops::codex_thread(&copy).ok_or("o Codex não disse a cópia que abriu")?;
        let mut events = handle.watch(copy.clone());
        let question = question.to_owned();
        handle.query(move |rid| ops::codex_side_turn(rid, &copy, &question), QUERY_TIMEOUT).await?;
        let read = async {
            let mut answer = None;
            while let Some(v) = events.recv().await {
                match ops::codex_side_event(&v) {
                    Some(CodexSide::Text(text)) => answer = Some(text),
                    Some(CodexSide::Done(outcome)) => return outcome.and_then(|()| answer.ok_or_else(|| "o Codex respondeu vazio".into())),
                    None => {}
                }
            }
            Err("o processo saiu antes de responder".into())
        };
        tokio::time::timeout(SIDE_TIMEOUT, read).await.unwrap_or_else(|_| Err(format!("sem resposta em {} s", SIDE_TIMEOUT.as_secs())))
    }

    /// Oh My Pi: outro processo, só leitura, numa cópia do arquivo da sessão que some no fim. A pasta da CLI só é lida.
    async fn aside_in_copy(&self, task: &Task, question: &str) -> std::result::Result<String, String> {
        let session = task.session_id.clone().ok_or("a tarefa ainda não tem uma conversa aberta com a CLI")?;
        let homes = self.homes().ok_or("a pasta do Oh My Pi não foi achada")?;
        let program = self.program_for(task.spec.agent).map_err(|e| e.to_string())?;
        let mut spec = task.spec.clone();
        spec.cwd = task.run_dir().to_owned();
        spec.autonomy = Autonomy::ReadOnly;
        let agent = spec.agent;
        let (dir, copy) = tokio::task::spawn_blocking(move || {
            let file = crate::sessions::session_file(&homes, agent, &session, None).ok_or("o arquivo da sessão não foi achado")?;
            let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
            let copy = dir.path().join("sessao.jsonl");
            std::fs::copy(file, &copy).map_err(|e| e.to_string())?;
            Ok::<_, String>((dir, copy))
        })
        .await
        .map_err(|e| e.to_string())??;
        let inv = crate::adapters::omp::side_invocation(&spec, program, question, dir.path(), &copy);
        let mut child = crate::process::spawn_agent(&mut self.agent_command(&spec, &inv).map_err(|e| e.to_string())?).map_err(|e| crate::process::spawn_error(&inv.program, &e))?;
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        let run = async {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            if let Some(mut stdin) = stdin {
                stdin.write_all(inv.stdin.as_bytes()).await.map_err(|e| e.to_string())?;
            }
            let mut out = String::new();
            if let Some(stdout) = stdout {
                // O teto é contra uma CLI que não para de escrever.
                stdout.take(16 << 20).read_to_string(&mut out).await.map_err(|e| e.to_string())?;
            }
            let mut state = crate::adapters::ParseState::default();
            let last = out.lines().flat_map(|l| crate::adapters::parse_line(agent, l, &mut state)).filter_map(|e| match e {
                EventKind::Result { text, is_error, .. } => Some((text.unwrap_or_default(), is_error)),
                _ => None,
            });
            match last.last() {
                Some((text, false)) if !text.trim().is_empty() => Ok(text.trim().to_owned()),
                Some((text, true)) if !text.trim().is_empty() => Err(text),
                _ => Err("o Oh My Pi respondeu vazio".to_owned()),
            }
        };
        let answer = tokio::time::timeout(SIDE_TIMEOUT, run).await;
        child.terminate(super::runner::TERMINATE_GRACE).await;
        drop(dir);
        answer.unwrap_or_else(|_| Err(format!("sem resposta em {} s", SIDE_TIMEOUT.as_secs())))
    }

    /// A tarefa parada, com a conversa e a pasta de pé. Para quem já segura `claims` dela.
    fn at_rest(&self, id: Uuid) -> Result<Task> {
        let task = self.get_task(id)?;
        if !task.status.is_idle() || self.engaged(id) {
            return Err(ManagerError::Busy(id));
        }
        if task.worktree.as_ref().is_some_and(|w| w.state != WorktreeState::Active) {
            return Err(ManagerError::Invalid("a worktree desta tarefa já foi encerrada".into()));
        }
        Ok(task)
    }

    /// Onde a mensagem está na conversa da CLI.
    async fn locate(&self, agent: AgentKind, handle: &LiveHandle, target: &Target) -> Result<Value> {
        let missing = "a CLI não reconhece esta mensagem como um ponto de volta";
        let thread = handle.thread_id();
        let listed = match ops::locate_line(agent, "", thread.as_deref()) {
            None => Value::Null,
            Some(_) => handle
                .query(move |rid| ops::locate_line(agent, rid, thread.as_deref()).unwrap_or_default(), QUERY_TIMEOUT)
                .await
                .map_err(refused("a CLI não listou a conversa"))?,
        };
        ops::locate(agent, &listed, target).ok_or_else(|| ManagerError::Invalid(missing.into()))
    }

    /// O que voltar à mensagem `seq` do log faria, sem mudar nada.
    pub async fn rewind_preview(&self, id: Uuid, seq: u64) -> Result<RewindPreview> {
        let task = off_runtime(|| self.get_task(id))?;
        self.need(&task, Feature::RewindConversation)?;
        let (target, said) = target(&off_runtime(|| self.inner.store.events(id, None))?, seq)?;
        let agent = task.spec.agent;
        let handle = self.session_handle(id).await?;
        let at = self.locate(agent, &handle, &target).await?;
        let mut preview = RewindPreview { text: said.text, parts: said.parts, files: None, files_error: None };
        if self.has_feature(agent, Feature::RewindFiles) && ops::rewind_preview_line(agent, "", &at).is_some() {
            let outcome = handle.query(move |rid| ops::rewind_preview_line(agent, rid, &at).unwrap_or_default(), QUERY_TIMEOUT).await;
            match outcome.and_then(|v| ops::rewind_files(&v)) {
                Ok(files) => preview.files = Some(files),
                Err(e) => preview.files_error = Some(e),
            }
        }
        Ok(preview)
    }

    /// Tira da conversa a mensagem `seq` e tudo o que veio depois e, com `files`, volta os arquivos que a CLI mudou desde
    /// ela. Devolve a mensagem. Termina mesmo se quem pediu desistir: a CLI já pode ter voltado.
    pub async fn rewind(&self, id: Uuid, seq: u64, files: bool) -> Result<RewoundMessage> {
        let mgr = self.clone();
        super::detached(async move { mgr.rewind_now(id, seq, files).await }).await
    }

    async fn rewind_now(&self, id: Uuid, seq: u64, files: bool) -> Result<RewoundMessage> {
        let task = off_runtime(|| self.get_task(id))?;
        self.need(&task, Feature::RewindConversation)?;
        if files {
            self.need(&task, Feature::RewindFiles)?;
        }
        // Um pedido que não vale é recusado sem abrir a CLI. Ela abre antes da trava, que `warm_session` também pega.
        target(&off_runtime(|| self.inner.store.events(id, None))?, seq)?;
        self.session_handle(id).await?;
        let _claim = self.inner.claims.lock(id);
        let mut task = off_runtime(|| self.at_rest(id))?;
        if files {
            self.check_not_writing(id)?;
        }
        if !task.queue.is_empty() {
            return Err(ManagerError::Invalid("há mensagens na fila desta conversa; tire-as antes de voltar".into()));
        }
        let events = off_runtime(|| self.inner.store.events(id, None))?;
        let (target, said) = target(&events, seq)?;
        let agent = task.spec.agent;
        let gone = || ManagerError::Invalid("a sessão da CLI fechou; tente de novo".into());
        let busy = self.live_occupy(id).ok_or_else(gone)?;
        let outcome = self.rewind_in(agent, &busy.handle, &target, files).await;
        drop(busy);
        // Também quando falha: a CLI pode ter voltado e a resposta não ter chegado, e reabrir mostra como ela ficou.
        self.close_live(id, Close::Rewound);
        let (changed, session) = outcome?;
        off_runtime(|| {
            let marks = task.marks.clone();
            task.marks.forget_told(&events[events.partition_point(|e| e.seq < seq)..]);
            // A volta depois do limite continuaria um pedido que saiu da conversa.
            let unscheduled = task.limit_resume.take().is_some();
            let moved = session.is_some();
            task.session_id = session.or(task.session_id.take());
            if moved || unscheduled || task.marks != marks {
                self.inner.store.save_task_state(&mut task)?;
                self.publish(BusMessage::TaskUpdated(task.clone()));
            }
            let store = &self.inner.store;
            let event = TaskEvent { task_id: id, seq: store.last_seq(id)? + 1, ts: chrono::Utc::now(), kind: EventKind::Rewound { to: seq, files: changed } };
            store.append_event(&event)?;
            self.publish(BusMessage::TaskEvent(event));
            anyhow::Ok(())
        })?;
        Ok(said)
    }

    /// Os passos na CLI: os arquivos que voltaram e a sessão nova, na CLI em que voltar cria uma.
    async fn rewind_in(&self, agent: AgentKind, handle: &LiveHandle, target: &Target, files: bool) -> Result<(Vec<String>, Option<String>)> {
        let at = self.locate(agent, handle, target).await?;
        let mut changed = Vec::new();
        if files {
            let failed = "os arquivos não voltaram, e a conversa ficou como estava";
            let ask = at.clone();
            let preview = handle.query(move |rid| ops::rewind_preview_line(agent, rid, &ask).unwrap_or_default(), QUERY_TIMEOUT).await;
            changed = preview.and_then(|v| ops::rewind_files(&v)).map_err(refused(failed))?;
            if ops::rewind_files_line(agent, "", &at).is_some() {
                let ask = at.clone();
                let done = handle.query(move |rid| ops::rewind_files_line(agent, rid, &ask).unwrap_or_default(), QUERY_TIMEOUT).await;
                done.and_then(|v| ops::rewind_files(&v)).map_err(refused(failed))?;
            }
        }
        let (thread, target) = (handle.thread_id(), target.clone());
        let done = handle
            .query(move |rid| ops::rewind_line(agent, rid, thread.as_deref(), &at, &target, files).unwrap_or_default(), QUERY_TIMEOUT)
            .await;
        done.and_then(|v| ops::rewound(agent, &v)).map_err(refused("a conversa não voltou"))?;
        let session = if agent == AgentKind::Omp { Some(self.omp_session(handle).await?) } else { None };
        Ok((changed, session))
    }

    /// A sessão em que o processo do Oh My Pi está agora.
    async fn omp_session(&self, handle: &LiveHandle) -> Result<String> {
        let state = handle.query(ops::omp_state_line, QUERY_TIMEOUT).await.map_err(refused("o Oh My Pi não disse a sessão nova"))?;
        ops::forked(AgentKind::Omp, &state).ok_or_else(|| ManagerError::Invalid("o Oh My Pi não disse a sessão nova".into()))
    }

    /// Abre uma tarefa com uma cópia da conversa de `id` e `prompt` como a mensagem seguinte. A original fica como está. As
    /// duas usam a mesma pasta. Termina mesmo se quem pediu desistir.
    pub async fn fork_task(&self, id: Uuid, prompt: String) -> Result<Task> {
        self.fork_task_with(id, prompt, Vec::new(), SubmitOptions::default()).await
    }

    /// [`Manager::fork_task`] com o que vai junto da mensagem. De `asked` só vale quem pediu (`from_user`, `origin`, `plugin`).
    pub async fn fork_task_with(&self, id: Uuid, prompt: String, parts: Vec<MessagePart>, asked: SubmitOptions) -> Result<Task> {
        let mgr = self.clone();
        super::detached(async move { mgr.fork_now(id, prompt, parts, asked).await }).await
    }

    async fn fork_now(&self, id: Uuid, prompt: String, parts: Vec<MessagePart>, asked: SubmitOptions) -> Result<Task> {
        let task = off_runtime(|| self.get_task(id))?;
        self.need(&task, Feature::ForkConversation)?;
        if crate::model::is_blank(&prompt, &parts) {
            return Err(ManagerError::Invalid("escreva a mensagem que abre o novo ramo".into()));
        }
        if task.parent_id.is_some() || crate::assistant::is_conversation(&task) || crate::direct::is_direct(&task) {
            return Err(ManagerError::Invalid("só uma tarefa ou conversa sua pode ser ramificada".into()));
        }
        // Antes de copiar a sessão na CLI: um pedido que não vale não deixa uma cópia para trás.
        let mut spec = task.spec.clone();
        off_runtime(|| self.renew_spec(&mut spec))?;
        let shared_dirs = off_runtime(|| self.space_dirs(&task))?;
        let agent = task.spec.agent;
        let copies = agent != AgentKind::ClaudeCode;
        if copies {
            self.session_handle(id).await?;
        }
        let (session, task) = {
            let _claim = self.inner.claims.lock(id);
            let task = off_runtime(|| self.at_rest(id))?;
            let original = task.session_id.clone().ok_or_else(|| ManagerError::Invalid("a tarefa ainda não tem uma conversa com a CLI".into()))?;
            let session = if copies {
                let gone = || ManagerError::Invalid("a sessão da CLI fechou; tente de novo".into());
                let busy = self.live_occupy(id).ok_or_else(gone)?;
                let copy = self.copy_session(agent, &busy.handle).await;
                drop(busy);
                // O do Oh My Pi passou para a cópia, e o do Codex a segura aberta para escrita: a tarefa nova só a abre com
                // este fechado. A original reabre pelo id dela. O do Antigravity não mudou, e fica: reaberta, a conversa que já
                // rodou um comando recebe do hub um aviso de reinício, e o agent o responde sozinho (conferido com o 1.6.3).
                if agent != AgentKind::Agy {
                    self.close_live(id, Close::Rewound);
                }
                copy?
            } else {
                original
            };
            (session, task)
        };
        spec.cwd = task.run_dir().to_owned();
        (spec.prompt, spec.parts) = (prompt, parts);
        spec.isolated = false;
        (spec.after, spec.start_at, spec.repeat_daily, spec.auto_retry) = (None, None, false, 0);
        (spec.review_of, spec.review_with, spec.source) = (None, None, None);
        spec.related.clear();
        spec.criteria.clear();
        let mut meta = std::collections::BTreeMap::from([(FORK_META.to_owned(), id.to_string())]);
        meta.extend(task.meta.get_key_value(SPACE_META).map(|(key, space)| (key.clone(), space.clone())));
        let SubmitOptions { from_user, origin, plugin, .. } = asked;
        let options = SubmitOptions { meta, shared_dirs, fork: !copies, settled: true, from_user, origin, plugin, ..Default::default() };
        off_runtime(|| self.submit_inner_with(spec, None, None, Some(session), options))
    }

    async fn copy_session(&self, agent: AgentKind, handle: &LiveHandle) -> Result<String> {
        let failed = "a conversa não foi copiada";
        if agent == AgentKind::Omp {
            let listed = handle.query(ops::omp_entries_line, QUERY_TIMEOUT).await.map_err(refused(failed))?;
            let leaf = ops::omp_leaf(&listed).ok_or_else(|| ManagerError::Invalid(format!("{failed}: ela está vazia")))?;
            let done = handle.query(move |rid| ops::omp_fork_line(rid, &leaf), QUERY_TIMEOUT).await;
            done.and_then(|v| ops::rewound(agent, &v)).map_err(refused(failed))?;
            return self.omp_session(handle).await;
        }
        let thread = handle.thread_id();
        let copy = handle.query(move |rid| ops::fork_line(agent, rid, thread.as_deref()).unwrap_or_default(), QUERY_TIMEOUT).await.map_err(refused(failed))?;
        ops::forked(agent, &copy).ok_or_else(|| ManagerError::Invalid(format!("{failed}: a CLI não disse o id da cópia")))
    }
}

/// De que tarefa esta conversa é uma cópia, na `meta`.
pub const FORK_META: &str = "fork.task";

#[cfg(test)]
mod tests {
    use super::*;

    fn events(kinds: Vec<EventKind>) -> Vec<TaskEvent> {
        kinds.into_iter().enumerate().map(|(i, kind)| TaskEvent { task_id: Uuid::nil(), seq: i as u64, ts: chrono::Utc::now(), kind }).collect()
    }

    fn said(text: &str, message_id: Option<&str>, by_tool: bool) -> EventKind {
        serde_json::from_value(serde_json::json!({ "type": "user_message", "text": text, "message_id": message_id, "by_tool": by_tool })).unwrap()
    }

    fn says(id: &str) -> EventKind {
        said(id, Some(id), false)
    }

    #[test]
    fn mensagem_desfeita_sai_da_conta_e_a_primeira_nao_e_ponto_de_volta() {
        let log = events(vec![
            says("a"), says("b"), says("c"),
            EventKind::Rewound { to: 1, files: Vec::new() },
            says("d"), EventKind::Delivery { items: Vec::new(), notes: Vec::new() }, says("e"),
        ]);
        let d = target(&log, 4).unwrap().0;
        assert_eq!((d.text.as_str(), d.later, d.last_id.as_deref()), ("d", 2, Some("e")));
        for gone in [0, 1, 2, 5, 99] {
            assert!(target(&log, gone).is_err(), "{gone}");
        }
    }

    /// A CLI guardou a mensagem como a recebeu: com a referência cortada.
    #[test]
    fn voltar_procura_a_referencia_encurtada_como_ela_foi() {
        let parts = serde_json::json!([{ "type": "reference", "kind": "git", "label": "", "text": "x".repeat(2000), "shortened": 2000 }]);
        let cut = serde_json::from_value(serde_json::json!({ "type": "user_message", "text": "veja", "parts": parts })).unwrap();
        let found = target(&events(vec![says("a"), cut]), 1).unwrap().0.text;
        assert!(found.contains("encurtado: o texto inteiro tem 2000 caracteres") && !found.contains(&"x".repeat(1501)), "{found}");
    }

    /// No Antigravity e no Oh My Pi, o que desempata dois textos iguais é quantas mensagens vieram depois.
    #[test]
    fn resposta_lida_por_ferramenta_nao_desloca_a_mensagem_repetida() {
        let text = |text: &str, by_tool| said(text, None, by_tool);
        let log = events(vec![text("começa", false), text("continue", false), text("continue", false), text("a porta é 80", true)]);
        let listed = serde_json::json!({ "messages": [{ "text": "começa", "step": 0 }, { "text": "continue", "step": 1 }, { "text": "continue", "step": 2 }] });
        for (seq, step) in [(1, 1), (2, 2)] {
            assert_eq!(ops::locate(AgentKind::Agy, &listed, &target(&log, seq).unwrap().0), Some(step.into()), "{seq}");
        }
        assert!(target(&log, 3).is_err(), "não é um ponto de volta");
    }

    #[test]
    fn mensagem_que_nao_chegou_a_cli_nao_conta() {
        use crate::model::TaskStatus::{Cancelled, Completed, Running};
        let status = |status| EventKind::Status { status, cancelled_by: None };
        // A primeira foi cancelada antes de o turno começar: a seguinte é a que abre a conversa da CLI.
        let log = events(vec![says("a"), status(Cancelled), says("b"), status(Running)]);
        assert!(target(&log, 2).is_err());
        // A que foi cancelada no meio da conversa não conta; a mandada no meio de um turno chegou.
        let log = events(vec![
            says("a"), status(Running), status(Completed),
            says("b"), status(Running), says("no meio"), status(Cancelled),
            says("cancelada"), status(Cancelled),
            says("d"), status(Running),
        ]);
        let b = target(&log, 3).unwrap().0;
        assert_eq!((b.later, b.last_id.as_deref()), (2, Some("d")));
    }
}
