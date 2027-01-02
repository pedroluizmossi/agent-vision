//! As tarefas que este central pediu às máquinas (ADR 0126): a fila que sai, a cópia que volta e as ações que o usuário pede agora.
//!
//! # Regras
//!
//! - **O que se grava e em que condições é do core** (`av_core::store`, `remote_tasks`). Aqui ficam a ligação, os prazos e os avisos.
//! - **Quatro laços por ligação** ([`Machines::follow_tasks`]), que acabam com ela: a fila, um pedido de cada vez; a cópia; o catálogo, que pode demorar; e
//!   os commits dos workflows ([`super::code`]).
//! - **Aviso é dica** ([`Hints`]): diz o que consultar, nunca vira dado, e uma rajada dele se junta num só. Sem avisos, a consulta
//!   sai a cada `Tuning::poll`.
//! - **Quem grava também publica**, no mesmo bloco ([`Machines::record_remote`]): a ligação que cai no meio não deixa uma mudança gravada sem aviso.
//! - **Nada do que a máquina manda é confiável**: o que não se entende nunca vira perda ([`page`]: a cópia daquela tarefa fica como está), os textos e as listas têm teto, a tarefa perde
//!   os ids e os dados que só valem lá ([`localize`]), e nenhum caminho dela abre arquivo aqui.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use av_core::remote::{
    ActParams, Catalog, CreateParams, EventsParams, LinkPush, MachineCatalog, RemoteAction, RemoteReview, RemoteSpec, RemoteTask, SyncParams, TaskParams,
    code, method,
};
use av_core::store::{RemoteActed, RemoteChanges, RemoteLag, RemoteOutcome, RemoteOutgoing, RemotePage, RemoteRefusal, RemoteSource, RemoteSynced};
use av_core::{BusMessage, EventKind, Manager, ManagerError, Task, TaskEvent, TaskPartial};
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::time::Instant;
use uuid::Uuid;

use super::protocol::RpcError;
use super::{Machines, tidy};
use crate::routes::blocking;

/// Quanto se espera por uma consulta.
const READ: Duration = Duration::from_secs(30);
/// Por um pedido da fila: criar a worktree de um projeto grande demora.
const QUEUED: Duration = Duration::from_secs(60);
/// Por uma ação que o usuário está esperando: publicar roda os hooks e fala com o provedor.
const DIRECT: Duration = Duration::from_secs(5 * 60);
/// Quantas vezes ela sai, com a mesma referência.
const DIRECT_TRIES: u32 = 3;
/// Quanto o `DELETE` espera a máquina confirmar antes de responder.
const DELETE: Duration = Duration::from_secs(10);
/// Páginas de uma sincronização: um cursor que não acaba espera a próxima consulta.
const MAX_PAGES: usize = 10_000;
/// Avisos diferentes guardados; passou disso, uma consulta inteira os cobre.
const MAX_HINTS: usize = 256;
const MAX_PARTIAL: usize = 256 * 1024;
/// O catálogo é relido a cada tantas consultas, para o aviso que se perdeu.
const CATALOG_EVERY: u32 = 20;
/// Falhas internas da máquina até uma ação parar de ser repetida: ela segura as seguintes da mesma tarefa.
const MAX_TRIES: u32 = 5;
pub(super) const UNEXPECTED: &str = "a resposta da máquina não é a esperada; atualize o `av` dos dois lados";

/// Um pedido à máquina.
pub(super) struct Ask {
    pub(super) method: &'static str,
    pub(super) params: Value,
    pub(super) reply: oneshot::Sender<Result<Value, RpcError>>,
}

/// Por que um pedido ficou sem resultado.
#[derive(Debug)]
pub(super) enum Failed {
    /// A ligação acabou.
    Offline,
    Timeout,
    Refused(RpcError),
}

pub(super) async fn ask(link: &mpsc::Sender<Ask>, method: &'static str, params: Value, wait: Duration) -> Result<Value, Failed> {
    let (reply, answer) = oneshot::channel();
    let asked = async {
        link.send(Ask { method, params, reply }).await.map_err(|_| Failed::Offline)?;
        answer.await.map_err(|_| Failed::Offline)
    };
    tokio::time::timeout(wait, asked).await.map_err(|_| Failed::Timeout)??.map_err(Failed::Refused)
}

#[derive(Default)]
struct Pending {
    tasks: bool,
    /// Até onde a máquina disse que a conversa foi.
    events: HashMap<Uuid, u64>,
    /// Só a última de cada tarefa.
    partials: HashMap<Uuid, TaskPartial>,
}

/// O que as máquinas avisaram e ainda não foi consultado.
#[derive(Default)]
pub(super) struct Hints {
    pending: Mutex<Pending>,
    wake: Notify,
    catalog: Notify,
}

impl Hints {
    pub(super) fn push(&self, push: LinkPush) {
        {
            let mut pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
            match push {
                LinkPush::Tasks => pending.tasks = true,
                LinkPush::Events { task_id, last_seq } => {
                    if pending.events.len() < MAX_HINTS || pending.events.contains_key(&task_id) {
                        let known = pending.events.entry(task_id).or_default();
                        *known = last_seq.max(*known);
                    } else {
                        pending.tasks = true;
                    }
                }
                LinkPush::Partial(partial) => {
                    if partial.text.len() <= MAX_PARTIAL && (pending.partials.len() < MAX_HINTS || pending.partials.contains_key(&partial.task_id)) {
                        pending.partials.insert(partial.task_id, partial);
                    }
                }
                LinkPush::Catalog => return self.catalog.notify_one(),
                LinkPush::Unknown => return,
            }
        }
        self.wake.notify_one();
    }

    fn take(&self) -> Pending {
        std::mem::take(&mut self.pending.lock().unwrap_or_else(|p| p.into_inner()))
    }
}

/// Uma ligação de pé, para os laços dela.
#[derive(Clone)]
pub(super) struct Session {
    pub(super) source: RemoteSource,
    pub(super) ask: mpsc::Sender<Ask>,
    pub(super) hints: Arc<Hints>,
    /// Há algo novo na fila.
    pub(super) outbox: Arc<Notify>,
}

/// O que um pedido da fila deu.
enum Sent {
    Settled,
    /// Fica na fila, para daqui a pouco.
    Later,
    Gone,
}

/// Por que um pedido do usuário sobre uma tarefa remota falhou.
#[derive(Debug, thiserror::Error)]
pub(crate) enum RemoteError {
    #[error(transparent)]
    Refusal(#[from] RemoteRefusal),
    #[error("{0} está fora de contato; isto precisa dela ligada")]
    Offline(String),
    /// A ligação caiu com o pedido já entregue, e não voltou. Repetir com o mesmo id devolve o resultado do primeiro.
    #[error("a ligação com {0} caiu antes da resposta; o pedido pode ter sido feito: confira a tarefa antes de repetir")]
    Lost(String),
    #[error("{0} não respondeu a tempo; o pedido pode ter sido feito: confira a tarefa antes de repetir")]
    Timeout(String),
    #[error("{message}")]
    Machine { code: &'static str, message: String },
    #[error(transparent)]
    Manager(#[from] ManagerError),
}

/// O `code` da máquina, se é um dos que se conhece.
fn known_code(text: &str) -> &'static str {
    [code::DENIED, code::CONFLICT, code::GONE, code::NOT_FOUND, code::INVALID, code::BUSY, code::INTERNAL, code::UNKNOWN_METHOD, code::PUBLISH_WARN]
        .into_iter()
        .find(|known| *known == text)
        .unwrap_or("machine_refused")
}

pub(super) fn reason(error: &RpcError) -> String {
    if error.code == code::UNKNOWN_METHOD {
        return "o `av` da máquina é antigo demais para isto; atualize-o".into();
    }
    Some(tidy(&error.message, 300)).filter(|text| !text.is_empty()).unwrap_or_else(|| "a máquina recusou sem dizer o motivo".into())
}

fn refused(name: &str, error: &RpcError) -> RemoteError {
    RemoteError::Machine { code: known_code(&error.code), message: format!("{name} recusou: {}", reason(error)) }
}

fn id_of(value: &Value) -> Option<Uuid> {
    value.as_str()?.parse().ok()
}

/// A tarefa como fica aqui: com o id daqui e sem o que só vale na máquina, mesmo que ela o tenha mandado.
fn localize(mut value: Value, id: Uuid) -> Option<Box<Task>> {
    value.as_object_mut()?.insert("id".into(), json!(id));
    let mut task: Box<Task> = serde_json::from_value(value).ok()?;
    task.session_id = None;
    task.client_ref = None;
    (task.parent_id, task.root_id, task.retry_of) = (None, None, None);
    (task.spec.instructions, task.spec.source) = (None, None);
    task.meta.clear();
    Some(task)
}

/// Um evento que esta versão não conhece vira um aviso no lugar dele: pulá-lo deixaria uma lacuna, e recusar a página pararia a conversa.
/// `None`: ele não diz nem o `seq`.
fn event(mut value: Value, id: Uuid) -> Option<TaskEvent> {
    value.as_object_mut()?.insert("task_id".into(), json!(id));
    let (seq, ts) = (value["seq"].as_u64()?, value["ts"].clone());
    Some(serde_json::from_value(value).unwrap_or_else(|_| TaskEvent {
        task_id: id,
        seq,
        ts: serde_json::from_value(ts).unwrap_or_else(|_| chrono::Utc::now()),
        kind: EventKind::Notice { text: "um evento que esta versão do agent-vision não conhece; atualize o central".into() },
    }))
}

/// Uma página de `tasks.sync`. Só `task: null` é uma exclusão. A linha que não se entende deixa a cópia como está, achada pelo id da máquina
/// ou pela referência, e a que nem isso diz recusa a página inteira: numa fotografia nova, omiti-la apagaria a cópia.
fn page(asked: av_core::store::RemoteCursor, mut value: Value) -> Option<RemotePage> {
    let tasks = match value["tasks"].take() {
        Value::Array(tasks) => tasks,
        _ => return None,
    };
    let synced = |value: &mut Value| {
        let (task_id, client_ref, last_seq) = (id_of(&value["task_id"])?, id_of(&value["client_ref"])?, value["last_seq"].as_u64()?);
        let task = match value.get_mut("task")?.take() {
            Value::Null => None,
            task => Some(localize(task, client_ref)?),
        };
        Some(RemoteSynced { task_id, client_ref, task, last_seq, rev: value["rev"].as_u64() })
    };
    let withheld = match &value["withheld"] {
        Value::Null => Vec::new(),
        ids => ids.as_array()?.iter().map(id_of).collect::<Option<Vec<_>>>()?,
    };
    let (mut read, mut kept) = (Vec::new(), Vec::new());
    for mut value in tasks {
        if !value.is_object() {
            return None;
        }
        if let Some(synced) = synced(&mut value) {
            read.push(synced);
            continue;
        }
        tracing::warn!("máquinas: o estado de uma tarefa remota não foi entendido; atualize o `av` dos dois lados");
        let (task_id, client_ref) = (id_of(&value["task_id"]), id_of(&value["client_ref"]));
        if task_id.is_none() && client_ref.is_none() {
            return None;
        }
        kept.extend(task_id.into_iter().chain(client_ref));
    }
    Some(RemotePage {
        asked,
        tasks: read,
        withheld,
        kept,
        cursor: value["cursor"].as_str()?.to_owned(),
        more: value["more"].as_bool()?,
        reset: value["reset"].as_bool()?,
    })
}

/// O catálogo com teto em tudo.
fn tidied(mut catalog: Catalog) -> Catalog {
    let clean = |text: &mut String| *text = tidy(text, 200);
    catalog.projects.truncate(500);
    for project in &mut catalog.projects {
        clean(&mut project.name);
        project.permissions.sort();
        project.permissions.dedup();
    }
    catalog.agents.truncate(32);
    for agent in &mut catalog.agents {
        clean(&mut agent.label);
        agent.models.truncate(500);
        for model in &mut agent.models {
            clean(&mut model.id);
            clean(&mut model.label);
            model.efforts.truncate(32);
            model.efforts.iter_mut().for_each(clean);
        }
        agent.accounts.truncate(100);
        for account in &mut agent.accounts {
            clean(&mut account.id);
            clean(&mut account.label);
        }
    }
    catalog.presets.truncate(500);
    catalog.presets.iter_mut().for_each(|preset| clean(&mut preset.name));
    catalog
}

fn updated(ids: impl IntoIterator<Item = Uuid>) -> RemoteChanges {
    RemoteChanges { updated: ids.into_iter().collect(), deleted: Vec::new() }
}

// ------------------------------------------------------------------ gravar e publicar

impl Machines {
    fn with_link(&self, mut task: RemoteTask) -> RemoteTask {
        task.online = !task.detached && self.central.session(task.machine_id).is_some();
        task
    }

    /// Um de cada vez, relendo: o último aviso de uma tarefa é sempre o estado mais novo dela.
    fn announce_remote(&self, changes: &RemoteChanges) {
        let _one = self.announcing.lock().unwrap_or_else(|p| p.into_inner());
        for id in &changes.deleted {
            self.manager.notify_remote(BusMessage::RemoteTaskDeleted(*id));
        }
        let mut seen = HashSet::new();
        for id in changes.updated.iter().filter(|id| seen.insert(**id)) {
            match self.manager.remote_task(*id) {
                Ok(Some(task)) => self.manager.notify_remote(BusMessage::RemoteTaskUpdated(Box::new(self.with_link(task)))),
                Ok(None) => {}
                Err(e) => tracing::warn!("máquinas: uma tarefa remota não foi lida: {e:#}"),
            }
        }
    }

    /// O motor de workflows mexeu nestas tarefas (ADR 0130): conta às telas e acorda a fila de cada máquina. Chamado com a trava de uma execução
    /// na mão, então só lê e avisa.
    pub(super) fn workflow_asked(&self, ids: &[Uuid]) {
        self.announce_remote(&updated(ids.iter().copied()));
        for id in ids {
            if let Ok(Some(task)) = self.manager.remote_task(*id) {
                self.wake_queue(task.machine_id);
                // O motor também chama no prazo de um passo, para saber agora se ele ainda roda.
                if let Some(session) = self.central.session(task.machine_id) {
                    session.hints.push(LinkPush::Tasks);
                }
            }
        }
    }

    pub(super) fn machines_changed(&self) {
        self.manager.notify_remote(BusMessage::MachinesChanged);
    }

    /// Grava e publica o que mudou, até o fim mesmo se quem pediu desistir.
    async fn record_remote<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&Manager) -> Result<(T, RemoteChanges), ManagerError> + Send + 'static,
    ) -> Result<T, ManagerError> {
        let this = self.clone();
        blocking(&self.manager, move |m| {
            let (out, changes) = work(m)?;
            this.announce_remote(&changes);
            Ok(out)
        })
        .await
    }

    /// Publica as tarefas que mudaram com a remoção de uma máquina.
    pub(super) async fn announce_tasks(self: &Arc<Self>, ids: Vec<Uuid>) {
        let _ = self.record_remote(move |_| Ok(((), updated(ids)))).await;
    }

    // ----------------------------------------------------------------------- os laços

    /// A máquina ligou: acerta o que ficou de outra entrada ou geração antes de qualquer pedido sair. `false`: ela já não vale.
    pub(super) async fn tasks_link_up(self: &Arc<Self>, source: RemoteSource) -> bool {
        let up = self.record_remote(move |m| {
            let changed = m.remote_link_up(source)?;
            Ok((changed.is_some(), updated(changed.unwrap_or_default())))
        });
        up.await.unwrap_or_else(|e| {
            tracing::error!("máquinas: a fila das tarefas remotas não foi lida: {e:#}");
            false
        })
    }

    /// Enquanto a ligação estiver de pé.
    pub(super) async fn follow_tasks(self: &Arc<Self>, session: Session) {
        tokio::join!(self.send_queue(&session), self.keep_copies(&session), self.keep_catalog(&session), self.keep_code(&session));
    }

    async fn send_queue(self: &Arc<Self>, s: &Session) {
        let source = s.source;
        let mut wait = self.tuning.retry_min;
        let mut tries: HashMap<Uuid, u32> = HashMap::new();
        loop {
            let (mut skip, mut failed) = (HashSet::new(), false);
            loop {
                let skipped = skip.clone();
                let next = self.record_remote(move |m| {
                    let next = m.remote_outgoing(source, &skipped)?;
                    let changed = next.iter().filter(|next| matches!(next, RemoteOutgoing::Create { .. })).map(RemoteOutgoing::id).collect::<Vec<_>>();
                    Ok((next, updated(changed)))
                });
                let next = match next.await {
                    Ok(Some(next)) => next,
                    Ok(None) => break,
                    Err(e) => {
                        tracing::error!("máquinas: a fila das tarefas remotas não foi lida: {e:#}");
                        failed = true;
                        break;
                    }
                };
                let id = next.id();
                match self.send_one(s, next, &mut tries).await {
                    Ok(Sent::Settled) => wait = self.tuning.retry_min,
                    Ok(Sent::Gone) => return,
                    Ok(Sent::Later) => {
                        skip.insert(id);
                    }
                    // Fica `sent`, e sai de novo com a mesma referência.
                    Err(e) => {
                        tracing::error!("máquinas: a resposta a um pedido não foi gravada: {e:#}");
                        skip.insert(id);
                    }
                }
            }
            if skip.is_empty() && !failed {
                s.outbox.notified().await;
                continue;
            }
            tokio::select! {
                _ = s.outbox.notified() => {}
                _ = tokio::time::sleep(wait) => wait = (wait * 2).min(self.tuning.retry_max),
            }
        }
    }

    async fn send_one(self: &Arc<Self>, s: &Session, next: RemoteOutgoing, tries: &mut HashMap<Uuid, u32>) -> Result<Sent, ManagerError> {
        let source = s.source;
        match next {
            RemoteOutgoing::Create { id, spec } => {
                let params = serde_json::to_value(CreateParams { client_ref: id, spec: *spec }).unwrap_or_default();
                let (why, retry) = match ask(&s.ask, method::CREATE, params, QUEUED).await {
                    Ok(mut value) => match (id_of(&value["task_id"]), value["task"].take()) {
                        (Some(_), Value::Null) => ("a tarefa foi apagada na máquina".into(), false),
                        (Some(task_id), task) => {
                            let (task, rev) = (localize(task, id), value["rev"].as_u64());
                            let accepted = move |m: &Manager| {
                                let task = task.as_deref().map(|task| (task, rev));
                                Ok(((), updated(m.remote_accepted(source, id, task_id, task)?.then_some(id))))
                            };
                            self.record_remote(accepted).await?;
                            s.hints.push(LinkPush::Events { task_id, last_seq: u64::MAX });
                            return Ok(Sent::Settled);
                        }
                        _ => (UNEXPECTED.to_owned(), true),
                    },
                    Err(Failed::Offline) => return Ok(Sent::Gone),
                    Err(Failed::Timeout) => ("a máquina não respondeu a tempo; o pedido será repetido".into(), true),
                    Err(Failed::Refused(e)) => (reason(&e), matches!(e.code.as_str(), code::BUSY | code::INTERNAL)),
                };
                self.record_remote(move |m| {
                    let changed = if retry { m.remote_delayed(source, id, &why)? } else { m.remote_rejected(source, id, &why)? };
                    Ok(((), updated(changed.then_some(id))))
                })
                .await?;
                Ok(if retry { Sent::Later } else { Sent::Settled })
            }
            RemoteOutgoing::Act { id, task_id, action_id, action } => {
                let params = serde_json::to_value(ActParams { task_id, action_id, action }).unwrap_or_default();
                let outcome = match ask(&s.ask, method::ACT, params, QUEUED).await {
                    Ok(mut value) => RemoteOutcome::Done {
                        task_id: id_of(&value["task_id"]).unwrap_or_default(),
                        task: localize(value["task"].take(), id),
                        rev: value["rev"].as_u64(),
                    },
                    Err(Failed::Offline) => return Ok(Sent::Gone),
                    Err(Failed::Timeout) => return Ok(Sent::Later),
                    Err(Failed::Refused(e)) if matches!(e.code.as_str(), code::GONE | code::NOT_FOUND) => RemoteOutcome::Gone(reason(&e)),
                    Err(Failed::Refused(e)) => {
                        let count = tries.entry(action_id).or_default();
                        *count += 1;
                        if e.code == code::INTERNAL && *count < MAX_TRIES {
                            return Ok(Sent::Later);
                        }
                        RemoteOutcome::Refused(reason(&e))
                    }
                };
                tries.remove(&action_id);
                self.record_remote(move |m| Ok(((), m.remote_settled(source, action_id, &outcome)?))).await?;
                s.hints.push(LinkPush::Tasks);
                Ok(Sent::Settled)
            }
        }
    }

    async fn keep_copies(self: &Arc<Self>, s: &Session) {
        let mut next = Instant::now();
        loop {
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(next) => {}
                _ = s.hints.wake.notified() => {}
            }
            let poll = Instant::now() >= next;
            if poll {
                next = Instant::now() + self.tuning.poll;
            }
            match self.copy_once(s, s.hints.take(), poll).await {
                Ok(()) => {}
                Err(CopyError::Link(Failed::Offline)) => return,
                Err(CopyError::Link(Failed::Timeout)) => tracing::debug!("máquinas: uma consulta às tarefas remotas passou do prazo"),
                Err(CopyError::Link(Failed::Refused(e))) => tracing::debug!("máquinas: a máquina recusou uma consulta às tarefas: {}", reason(&e)),
                Err(CopyError::Manager(e)) => tracing::error!("máquinas: a cópia das tarefas remotas não foi gravada: {e:#}"),
            }
        }
    }

    async fn copy_once(self: &Arc<Self>, s: &Session, pending: Pending, poll: bool) -> Result<(), CopyError> {
        let source = s.source;
        if poll || pending.tasks {
            self.sync_tasks(s).await?;
        }
        // A tarefa que acaba de assentar já pode ser cortada, mesmo sem evento novo.
        let mut grew = poll || pending.tasks;
        for (task_id, last_seq) in pending.events {
            let found = blocking(&self.manager, move |m| m.remote_by_task(source, task_id)).await?;
            if let Some(lag) = found.filter(|lag| lag.last_seq < last_seq) {
                grew |= self.copy_events(s, lag, false).await?;
            }
        }
        for lag in blocking(&self.manager, move |m| m.remote_lagging(source, poll)).await? {
            grew |= self.copy_events(s, lag, poll).await?;
        }
        for (task_id, mut partial) in pending.partials {
            if let Some(lag) = blocking(&self.manager, move |m| m.remote_by_task(source, task_id)).await? {
                partial.task_id = lag.id;
                self.manager.notify_remote(BusMessage::RemoteTaskPartial(partial));
            }
        }
        if grew {
            self.trim_copies().await;
        }
        Ok(())
    }

    /// Corta as conversas antigas que passam de `AV_REMOTE_CACHE_MB`.
    pub(super) async fn trim_copies(self: &Arc<Self>) {
        let Some(limit) = self.cache_limit else { return };
        if let Err(e) = self.record_remote(move |m| Ok(((), updated(m.remote_trim(limit)?)))).await {
            tracing::warn!("máquinas: a cópia das tarefas remotas não foi cortada: {e:#}");
        }
    }

    async fn sync_tasks(self: &Arc<Self>, s: &Session) -> Result<(), CopyError> {
        let source = s.source;
        for _ in 0..MAX_PAGES {
            let Some(asked) = blocking(&self.manager, move |m| m.remote_cursor(source)).await? else { return Ok(()) };
            let before = asked.cursor.clone();
            let value = ask(&s.ask, method::SYNC, serde_json::to_value(SyncParams { cursor: before.clone() }).unwrap_or_default(), READ).await?;
            let Some(page) = page(asked, value) else {
                tracing::warn!("máquinas: {UNEXPECTED}");
                return Ok(());
            };
            let more = page.more && before.as_ref() != Some(&page.cursor);
            let applied = self.record_remote(move |m| {
                let changes = m.remote_synced(source, &page)?;
                Ok((changes.is_some(), changes.unwrap_or_default()))
            });
            if !applied.await? || !more {
                break;
            }
        }
        // As de outra entrada que a máquina reconheceu voltam a ter fila.
        s.outbox.notify_one();
        Ok(())
    }

    /// Copia a conversa até o fim. `true`: entrou algo.
    async fn copy_events(self: &Arc<Self>, s: &Session, mut lag: RemoteLag, poll: bool) -> Result<bool, CopyError> {
        let (source, mut grew) = (s.source, false);
        loop {
            let params = serde_json::to_value(EventsParams { task_id: lag.task_id, after: lag.last_seq }).unwrap_or_default();
            let (events, more) = match ask(&s.ask, method::EVENTS, params, READ).await {
                Ok(mut value) => {
                    let Value::Array(events) = value["events"].take() else {
                        tracing::warn!("máquinas: {UNEXPECTED}");
                        return Ok(grew);
                    };
                    // Sem o lugar de um, não dá para saber o que falta: nada entra, e a próxima consulta pede de novo do mesmo ponto.
                    let Some(events) = events.into_iter().map(|value| event(value, lag.id)).collect::<Option<Vec<_>>>() else {
                        tracing::warn!("máquinas: {UNEXPECTED}");
                        return Ok(grew);
                    };
                    (events, value["more"] == true)
                }
                // Uma conversa que a máquina não mostra não pode parar as outras.
                Err(Failed::Refused(e)) => {
                    tracing::debug!("máquinas: a conversa de uma tarefa remota não veio: {}", reason(&e));
                    return Ok(grew);
                }
                Err(e) => return Err(e.into()),
            };
            let this = self.clone();
            let stored = blocking(&self.manager, move |m| {
                let Some(events) = m.remote_append(source, lag, events, more, poll)? else { return Ok(None) };
                let last = events.last().map(|event| event.seq);
                if last.is_some() {
                    this.manager.notify_remote(BusMessage::RemoteTaskEvents { id: lag.id, events });
                }
                Ok(last)
            });
            let Some(last) = stored.await? else { return Ok(grew) };
            (grew, lag.last_seq) = (true, last);
            if !more {
                return Ok(grew);
            }
        }
    }

    async fn keep_catalog(self: &Arc<Self>, s: &Session) {
        let source = s.source;
        loop {
            match ask(&s.ask, method::CATALOG, json!({}), QUEUED).await.map(serde_json::from_value::<Catalog>) {
                Ok(Ok(catalog)) => {
                    let this = self.clone();
                    let kept = blocking(&self.manager, move |m| {
                        if m.set_machine_catalog(source, &tidied(catalog))? == Some(true) {
                            this.machines_changed();
                        }
                        Ok(())
                    });
                    if let Err(e) = kept.await {
                        tracing::error!("máquinas: o catálogo de uma máquina não foi gravado: {e:#}");
                    }
                }
                Ok(Err(_)) => tracing::warn!("máquinas: o catálogo de uma máquina não foi entendido; atualize o `av` dos dois lados"),
                Err(Failed::Offline) => return,
                Err(Failed::Timeout) => tracing::debug!("máquinas: o catálogo não veio a tempo"),
                Err(Failed::Refused(e)) => tracing::debug!("máquinas: o catálogo não veio: {}", reason(&e)),
            }
            tokio::select! {
                _ = s.hints.catalog.notified() => {}
                _ = tokio::time::sleep(self.tuning.poll * CATALOG_EVERY) => {}
            }
        }
    }

    // --------------------------------------------------------------- o que o usuário pede

    pub(crate) async fn remote_list(&self) -> Result<Vec<RemoteTask>, ManagerError> {
        Ok(blocking(&self.manager, |m| m.remote_tasks()).await?.into_iter().map(|task| self.with_link(task)).collect())
    }

    pub(crate) async fn remote_get(&self, id: Uuid) -> Result<RemoteTask, RemoteError> {
        let task = blocking(&self.manager, move |m| m.remote_task(id)).await?;
        Ok(self.with_link(task.ok_or(RemoteRefusal::NotFound)?))
    }

    pub(crate) async fn remote_events(&self, id: Uuid, after: u64) -> Result<Vec<TaskEvent>, RemoteError> {
        Ok(blocking(&self.manager, move |m| m.remote_events(id, after)).await?.ok_or(RemoteRefusal::NotFound)?)
    }

    /// `None`: a máquina existe, mas o catálogo dela nunca veio.
    pub(crate) async fn machine_catalog(&self, id: Uuid) -> Result<Option<MachineCatalog>, RemoteError> {
        let (known, catalog) = blocking(&self.manager, move |m| Ok((m.machine(id)?.is_some(), m.machine_catalog(id)?))).await?;
        if !known {
            return Err(RemoteRefusal::MachineNotFound.into());
        }
        Ok(catalog.map(|catalog| MachineCatalog { online: self.central.session(id).is_some(), ..catalog }))
    }

    fn wake_queue(&self, machine: Uuid) {
        if let Some(session) = self.central.session(machine) {
            session.outbox.notify_one();
        }
    }

    /// `true`: o pedido é novo.
    pub(crate) async fn remote_submit(self: &Arc<Self>, id: Uuid, machine: Uuid, spec: RemoteSpec) -> Result<(RemoteTask, bool), RemoteError> {
        let submitted = self.record_remote(move |m| {
            let submitted = m.remote_submit(id, machine, &spec)?;
            Ok((submitted, updated((submitted == Ok(true)).then_some(id))))
        });
        let created = submitted.await??;
        self.wake_queue(machine);
        Ok((self.remote_get(id).await?, created))
    }

    pub(crate) async fn remote_act(self: &Arc<Self>, id: Uuid, action_id: Uuid, action: RemoteAction) -> Result<RemoteTask, RemoteError> {
        let before = self.remote_get(id).await?;
        let asked = action.clone();
        let acted = self.record_remote(move |m| {
            let acted = m.remote_act(id, action_id, &asked)?;
            let changes = match acted {
                Ok(RemoteActed::Done | RemoteActed::Queued) => updated([id]),
                Ok(RemoteActed::Deleted) => RemoteChanges { updated: Vec::new(), deleted: vec![id] },
                _ => RemoteChanges::default(),
            };
            Ok((acted, changes))
        });
        match acted.await?? {
            RemoteActed::Done => {}
            RemoteActed::Queued => self.wake_queue(before.machine_id),
            RemoteActed::Deleted => return Ok(before),
            RemoteActed::Direct { source, task_id } => {
                let params = serde_json::to_value(ActParams { task_id, action_id, action }).unwrap_or_default();
                let (session, mut value) = self.act_now(&before.machine_name, source, params).await?;
                if let (Some(there), Some(task)) = (id_of(&value["task_id"]), localize(value["task"].take(), id)) {
                    let rev = value["rev"].as_u64();
                    self.record_remote(move |m| Ok(((), updated(m.remote_store_task(source, id, there, &task, rev)?.then_some(id))))).await?;
                }
                session.hints.push(LinkPush::Tasks);
            }
        }
        self.remote_get(id).await
    }

    fn session_of(&self, source: RemoteSource) -> Option<Session> {
        self.central.session(source.machine).filter(|session| session.source == source)
    }

    /// Uma ação que o usuário está esperando. Fora do ar, falha na hora. Com a resposta perdida, sai de novo com a mesma referência, que a máquina
    /// reconhece, e só para a mesma entrada e geração: publicar e mesclar não acontecem duas vezes.
    async fn act_now(&self, name: &str, source: RemoteSource, params: Value) -> Result<(Session, Value), RemoteError> {
        let mut session = self.session_of(source).ok_or_else(|| RemoteError::Offline(name.to_owned()))?;
        for _ in 0..DIRECT_TRIES {
            match ask(&session.ask, method::ACT, params.clone(), DIRECT).await {
                Ok(value) => return Ok((session, value)),
                Err(Failed::Refused(e)) => return Err(refused(name, &e)),
                Err(Failed::Offline | Failed::Timeout) => {}
            }
            let back = async {
                loop {
                    // A que acabou ainda pode estar no mapa por um instante.
                    if let Some(session) = self.session_of(source).filter(|session| !session.ask.is_closed()) {
                        return session;
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            };
            session = tokio::time::timeout(self.tuning.lost, back).await.map_err(|_| RemoteError::Lost(name.to_owned()))?;
        }
        Err(RemoteError::Timeout(name.to_owned()))
    }

    pub(crate) async fn remote_dismiss(self: &Arc<Self>, id: Uuid, action_id: Uuid) -> Result<RemoteTask, RemoteError> {
        let dismissed = self.record_remote(move |m| {
            let dismissed = m.remote_dismiss(id, action_id)?;
            Ok((dismissed, updated(dismissed.is_ok().then_some(id))))
        });
        dismissed.await??;
        let task = self.remote_get(id).await?;
        // A que ela segurava pode sair.
        self.wake_queue(task.machine_id);
        Ok(task)
    }

    pub(crate) async fn remote_resolve(self: &Arc<Self>, id: Uuid, resend: bool) -> Result<RemoteTask, RemoteError> {
        let resolved = self.record_remote(move |m| {
            let resolved = m.remote_resolve(id, resend)?;
            Ok((resolved, updated(resolved.into_iter().flat_map(|now| [id, now]))))
        });
        let task = self.remote_get(resolved.await??).await?;
        self.wake_queue(task.machine_id);
        Ok(task)
    }

    pub(crate) async fn remote_review(&self, id: Uuid) -> Result<RemoteReview, RemoteError> {
        let task = self.remote_get(id).await?;
        let (source, task_id) = blocking(&self.manager, move |m| m.remote_target(id)).await??;
        let params = serde_json::to_value(TaskParams { task_id }).unwrap_or_default();
        let name = task.machine_name;
        let session = self.session_of(source).ok_or_else(|| RemoteError::Offline(name.clone()))?;
        let value = ask(&session.ask, method::REVIEW, params, QUEUED).await.map_err(|e| match e {
            Failed::Offline => RemoteError::Offline(name.clone()),
            Failed::Timeout => RemoteError::Timeout(name.clone()),
            Failed::Refused(e) => refused(&name, &e),
        })?;
        serde_json::from_value(value).map_err(|_| RemoteError::Machine { code: "machine_refused", message: UNEXPECTED.into() })
    }

    /// Com a máquina ligada, espera um pouco a confirmação dela, para a recusa chegar a quem pediu. Fora do ar, o pedido fica na fila, e a
    /// cópia sai quando ela confirmar.
    pub(crate) async fn remote_delete(self: &Arc<Self>, id: Uuid, force: bool) -> Result<(), RemoteError> {
        let before = self.remote_get(id).await?;
        // Antes do pedido, para a confirmação não passar sem ser vista.
        let mut bus = self.manager.subscribe();
        let deleted = self.record_remote(move |m| {
            let acted = m.remote_delete(id, force)?;
            let changes = match acted {
                Ok(RemoteActed::Deleted) => RemoteChanges { updated: Vec::new(), deleted: vec![id] },
                _ => updated(acted.is_ok().then_some(id)),
            };
            Ok((acted, changes))
        });
        if deleted.await?? != RemoteActed::Queued || self.central.session(before.machine_id).is_none() {
            return Ok(());
        }
        self.wake_queue(before.machine_id);
        let settled = async {
            loop {
                let task = match bus.recv().await {
                    Ok(BusMessage::RemoteTaskDeleted(gone)) if gone == id => return Ok(()),
                    Ok(BusMessage::RemoteTaskUpdated(task)) if task.id == id => *task,
                    Ok(_) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => match self.remote_get(id).await {
                        Ok(task) => task,
                        Err(RemoteError::Refusal(RemoteRefusal::NotFound)) => return Ok(()),
                        Err(e) => return Err(e),
                    },
                    Err(_) => return Ok(()),
                };
                if let Some(why) = task.pending.iter().find(|p| p.action == RemoteAction::Delete).and_then(|p| p.error.clone()) {
                    return Err(RemoteError::Machine { code: "machine_refused", message: format!("{} não apagou a tarefa: {why}", task.machine_name) });
                }
            }
        };
        tokio::time::timeout(DELETE, settled).await.unwrap_or(Ok(()))
    }
}

enum CopyError {
    Link(Failed),
    Manager(ManagerError),
}

impl From<Failed> for CopyError {
    fn from(e: Failed) -> Self {
        Self::Link(e)
    }
}

impl From<ManagerError> for CopyError {
    fn from(e: ManagerError) -> Self {
        Self::Manager(e)
    }
}

#[cfg(test)]
mod pair;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod workflow;
