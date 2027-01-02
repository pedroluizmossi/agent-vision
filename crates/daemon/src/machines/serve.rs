//! O que esta máquina responde ao central e o que ela avisa sem ninguém pedir (ADR 0126).
//!
//! - **Só métodos de uma lista** ([`answer`]). Método novo que devolva caminho, prompt ou conteúdo muda o que a máquina revela: é decisão da
//!   fase dele, e não um acréscimo aqui. As conferências (o central, a tarefa, o projeto e a permissão) são do core, em cada pedido.
//! - **O que foi lido antes de uma liberação sair não sai depois dela** (`Manager::grants_epoch`): a leitura responde `busy`, e o aviso é
//!   jogado fora.
//! - **Aviso é só dica** ([`watch`]): vai no máximo um lote a cada [`GAP`], com uma entrada por tarefa. O canal leva um lote; enquanto a ligação
//!   não o toma, o barramento descarta o excesso, e a perda vira "há algo novo", que `tasks.sync` resolve. Nada cresce sem teto, e quem envia
//!   não espera quem lê o banco.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use av_core::manager::Refusal;
use av_core::remote::{self, LinkPush, code, method};
use av_core::{BusMessage, Manager, TaskPartial};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::{broadcast, mpsc};
use uuid::Uuid;

use super::os_name;
use super::protocol::{AgentStatus, MAX_MESSAGE, RpcError, Status};
use crate::routes::blocking;

#[cfg(test)]
mod tests;

/// Intervalo mínimo entre dois lotes de avisos.
const GAP: Duration = Duration::from_millis(250);
/// Tarefas com eventos novos num lote; acima disso, um aviso só vale por todas.
const MAX_TASKS: usize = 128;
/// Tarefas de que a vigia lembra se são do central.
const MAX_KNOWN: usize = 4096;
/// O que a resposta ocupa além do resultado.
const ENVELOPE: usize = 1024;

fn error(code: &str, message: impl Into<String>) -> RpcError {
    RpcError { code: code.into(), message: message.into() }
}

impl From<Refusal> for RpcError {
    fn from(refusal: Refusal) -> Self {
        error(refusal.code, refusal.message)
    }
}

fn params<T: DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params).map_err(|e| error(code::INVALID, format!("a máquina não entendeu o pedido: {e}")))
}

fn sent(value: impl Serialize) -> Result<Value, RpcError> {
    let value = serde_json::to_value(value).map_err(|_| error(code::INTERNAL, "a máquina não conseguiu montar a resposta"))?;
    // Acima do teto, o central derrubaria a ligação inteira.
    if serde_json::to_string(&value).map_or(usize::MAX, |json| json.len()) > MAX_MESSAGE - ENVELOPE {
        tracing::warn!("máquinas: uma resposta ao central passou do teto da ligação e não saiu");
        return Err(error(code::INTERNAL, "a resposta é grande demais para a ligação"));
    }
    Ok(value)
}

/// Atende um pedido de `central`.
pub(super) async fn answer(manager: &Manager, central: Uuid, uptime_secs: u64, method: &str, asked: Value) -> Result<Value, RpcError> {
    let epoch = manager.grants_epoch();
    let (answer, reads) = match method {
        "status" => (status(manager, uptime_secs).await, false),
        method::CATALOG => (sent(manager.inbox_catalog(central).await?), true),
        method::CREATE => (sent(manager.inbox_create(central, params(asked)?).await?), false),
        method::ACT => (sent(manager.inbox_act(central, params(asked)?).await?), false),
        method::REVIEW => {
            let asked: remote::TaskParams = params(asked)?;
            (sent(manager.inbox_review(central, asked.task_id).await?), true)
        }
        method::SYNC => {
            let asked: remote::SyncParams = params(asked)?;
            (sent(read(manager, move |m| m.inbox_sync(central, &asked)).await?), true)
        }
        // Os commits de um projeto (ADR 0128): só com a permissão `code`, conferida a cada pedaço.
        method::CODE_HAVE => {
            let asked: remote::CodeHaveParams = params(asked)?;
            (sent(read(manager, move |m| m.inbox_code_have(central, &asked)).await?), true)
        }
        method::CODE_PUT => {
            let asked: remote::CodePutParams = params(asked)?;
            (sent(read(manager, move |m| m.inbox_code_put(central, &asked)).await?), false)
        }
        method::CODE_PACK => {
            let asked: remote::CodePackParams = params(asked)?;
            (sent(read(manager, move |m| m.inbox_code_pack(central, &asked)).await?), true)
        }
        method::CODE_GET => {
            let asked: remote::CodeGetParams = params(asked)?;
            (sent(read(manager, move |m| m.inbox_code_get(central, &asked)).await?), true)
        }
        method::EVENTS => {
            let asked: remote::EventsParams = params(asked)?;
            (sent(read(manager, move |m| m.inbox_events(central, &asked)).await?), true)
        }
        _ => return Err(error(code::UNKNOWN_METHOD, "esta versão da máquina não conhece o pedido")),
    };
    if reads && manager.grants_epoch() != epoch {
        return Err(error(code::BUSY, "o que a máquina libera mudou no meio do pedido; repita"));
    }
    answer
}

async fn read<T: Send + 'static>(manager: &Manager, f: impl FnOnce(&Manager) -> Result<T, Refusal> + Send + 'static) -> Result<T, RpcError> {
    Ok(blocking(manager, move |m| Ok(f(m))).await.map_err(Refusal::from)??)
}

async fn status(manager: &Manager, uptime_secs: u64) -> Result<Value, RpcError> {
    let status = blocking(manager, move |m| {
        Ok(Status {
            version: env!("CARGO_PKG_VERSION").into(),
            os: os_name(),
            uptime_secs,
            agents: m
                .agents()
                .into_iter()
                .map(|agent| AgentStatus { kind: agent.kind.as_str().into(), label: agent.label, installed: agent.path.is_some() })
                .collect(),
            tasks: m.all_task_counts()?,
        })
    })
    .await;
    match status {
        Ok(status) => sent(status),
        Err(e) => {
            tracing::warn!("máquinas: o status pedido pelo central falhou: {e:#}");
            Err(error(code::INTERNAL, "a máquina não conseguiu ler o próprio estado"))
        }
    }
}

/// Avisos que saem juntos.
pub(super) struct Batch {
    pushes: Vec<LinkPush>,
    epoch: u64,
}

impl Batch {
    /// O que ainda pode sair: se uma liberação mudou depois da conferência, só o aviso de que algo mudou.
    pub(super) fn allowed(self, manager: &Manager) -> Vec<LinkPush> {
        if manager.grants_epoch() == self.epoch { self.pushes } else { vec![LinkPush::Catalog, LinkPush::Tasks] }
    }
}

/// O que mudou desde o último lote.
#[derive(Default)]
struct Pending {
    tasks: bool,
    catalog: bool,
    events: BTreeMap<Uuid, u64>,
    partials: BTreeMap<Uuid, TaskPartial>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        !self.tasks && !self.catalog && self.events.is_empty() && self.partials.is_empty()
    }

    /// Perdeu-se a conta: tudo o que houver sai em `tasks.sync`.
    fn lost(&mut self) {
        *self = Self { tasks: true, catalog: true, ..Self::default() };
    }

    fn note(&mut self, message: BusMessage) {
        match message {
            BusMessage::TaskUpdated(_) | BusMessage::TaskDeleted(_) => self.tasks = true,
            BusMessage::TaskEvent(event) => {
                // O evento gravado toma o lugar do pedaço.
                self.partials.remove(&event.task_id);
                let last = self.events.entry(event.task_id).or_default();
                *last = event.seq.max(*last);
            }
            // Um pedaço que não cabe espera a resposta inteira.
            BusMessage::TaskPartial(partial) if remote::text_fits(&partial.text) => {
                self.partials.insert(partial.task_id, partial);
            }
            _ => {}
        }
        if self.events.len() + self.partials.len() > MAX_TASKS {
            self.events.clear();
            self.partials.clear();
            self.tasks = true;
        }
    }
}

/// De que tarefa a mensagem fala, se é algo que o central acompanha.
fn task_of(message: &BusMessage) -> Option<Uuid> {
    match message {
        BusMessage::TaskUpdated(task) => Some(task.id),
        BusMessage::TaskDeleted(id) => Some(*id),
        BusMessage::TaskEvent(event) => Some(event.task_id),
        BusMessage::TaskPartial(partial) => Some(partial.task_id),
        _ => None,
    }
}

/// Junta o que o barramento conta das tarefas de `central` e entrega em lotes. Acaba quando a ligação larga `out`.
pub(super) async fn watch(manager: Manager, central: Uuid, mut bus: broadcast::Receiver<BusMessage>, out: mpsc::Sender<Batch>) {
    let mut pending = Pending::default();
    // Uma tarefa não muda de dono: a resposta vale enquanto ela existe.
    let mut known: HashMap<Uuid, bool> = HashMap::new();
    let mut next = tokio::time::Instant::now();
    loop {
        tokio::select! {
            _ = out.closed() => return,
            message = bus.recv() => match message {
                Ok(BusMessage::MachinesChanged) => (pending.catalog, pending.tasks) = (true, true),
                Ok(BusMessage::ProjectsChanged | BusMessage::PresetsChanged) => pending.catalog = true,
                Ok(message) => {
                    let Some(task) = task_of(&message) else { continue };
                    let ours = match known.get(&task) {
                        Some(ours) => *ours,
                        None => {
                            let Ok(ours) = blocking(&manager, move |m| m.inbox_owns(central, task)).await else { continue };
                            if known.len() >= MAX_KNOWN {
                                known.clear();
                            }
                            known.insert(task, ours);
                            ours
                        }
                    };
                    if ours {
                        pending.note(message);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => pending.lost(),
                Err(broadcast::error::RecvError::Closed) => return,
            },
            _ = tokio::time::sleep_until(next), if !pending.is_empty() => {
                let Some(batch) = batch(&manager, central, std::mem::take(&mut pending)).await else { continue };
                if out.send(batch).await.is_err() {
                    return;
                }
                next = tokio::time::Instant::now() + GAP;
            }
        }
    }
}

async fn batch(manager: &Manager, central: Uuid, pending: Pending) -> Option<Batch> {
    let epoch = manager.grants_epoch();
    let tasks: Vec<Uuid> = pending.events.keys().chain(pending.partials.keys()).copied().collect();
    let shared = blocking(manager, move |m| m.inbox_shared(central, tasks)).await.unwrap_or_default();
    let mut pushes = Vec::new();
    if pending.catalog {
        pushes.push(LinkPush::Catalog);
    }
    if pending.tasks {
        pushes.push(LinkPush::Tasks);
    }
    let events = pending.events.into_iter().filter(|(task, _)| shared.contains(task));
    pushes.extend(events.map(|(task_id, last_seq)| LinkPush::Events { task_id, last_seq }));
    pushes.extend(pending.partials.into_values().filter(|partial| shared.contains(&partial.task_id)).map(LinkPush::Partial));
    (!pushes.is_empty()).then_some(Batch { pushes, epoch })
}
