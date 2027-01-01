//! As tarefas que este central pediu a outras máquinas, para o daemon (`crate::remote`, ADR 0122). As regras da fila e da cópia estão em
//! `store/remote_tasks.rs`; a ligação é do daemon, que também sabe se ela está de pé (`RemoteTask::online`) e publica os avisos.

use std::collections::HashSet;

use chrono::Utc;
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::model::{BusMessage, Task, TaskEvent};
use crate::remote::{Catalog, MachineCatalog, RemoteAction, RemoteSpec, RemoteTask};
use crate::store::{RemoteActed, RemoteChanges, RemoteCursor, RemoteLag, RemoteOutcome, RemoteOutgoing, RemotePage, RemoteRefusal, RemoteSource};

/// Quanto um prompt ou uma mensagem ocupa no pedido, em JSON. Acima disso o pedido não caberia numa mensagem da ligação, e a derrubaria.
pub const REMOTE_TEXT_MAX: usize = 384 * 1024;
/// O que sobra do pedido, fora o prompt.
const REST_MAX: usize = 64 * 1024;

type Asked<T> = Result<std::result::Result<T, RemoteRefusal>>;

fn json_len(value: &impl serde::Serialize) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |text| text.len())
}

fn check_text(text: &str, what: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(ManagerError::Invalid(format!("{what} está vazio")));
    }
    if json_len(&text) > REMOTE_TEXT_MAX {
        return Err(ManagerError::Invalid(format!("{what} passa do limite de {} KiB para outra máquina", REMOTE_TEXT_MAX / 1024)));
    }
    Ok(())
}

impl Manager {
    /// Publica um aviso das máquinas ou das tarefas delas.
    pub fn notify_remote(&self, message: BusMessage) {
        self.publish(message);
    }

    pub fn remote_tasks(&self) -> Result<Vec<RemoteTask>> {
        Ok(self.inner.store.remote_tasks()?)
    }

    pub fn remote_task(&self, id: Uuid) -> Result<Option<RemoteTask>> {
        Ok(self.inner.store.remote_task(id)?)
    }

    pub fn remote_events(&self, id: Uuid, after: u64) -> Result<Option<Vec<TaskEvent>>> {
        Ok(self.inner.store.remote_events(id, after)?)
    }

    pub fn machine_catalog(&self, machine: Uuid) -> Result<Option<MachineCatalog>> {
        Ok(self.inner.store.machine_catalog(machine)?)
    }

    /// Grava o pedido, que sai quando a máquina estiver ligada. `false`: o mesmo pedido já existia.
    pub fn remote_submit(&self, id: Uuid, machine: Uuid, spec: &RemoteSpec) -> Asked<bool> {
        check_text(&spec.prompt, "o pedido")?;
        if json_len(&RemoteSpec { prompt: String::new(), ..spec.clone() }) > REST_MAX {
            return Err(ManagerError::Invalid("o título ou as escolhas do pedido são grandes demais".into()));
        }
        Ok(self.inner.store.remote_submit(id, machine, spec, Utc::now())?)
    }

    pub fn remote_act(&self, id: Uuid, action_id: Uuid, action: &RemoteAction) -> Asked<RemoteActed> {
        match action {
            RemoteAction::Message { text } => check_text(text, "a mensagem")?,
            other if json_len(other) > REMOTE_TEXT_MAX => return Err(ManagerError::Invalid("o pedido é grande demais para outra máquina".into())),
            _ => {}
        }
        Ok(self.inner.store.remote_act(id, action_id, action, Utc::now())?)
    }

    pub fn remote_target(&self, id: Uuid) -> Asked<(RemoteSource, Uuid)> {
        Ok(self.inner.store.remote_target(id)?)
    }

    pub fn remote_delete(&self, id: Uuid, force: bool) -> Asked<RemoteActed> {
        Ok(self.inner.store.remote_delete(id, force, Uuid::new_v4(), Utc::now())?)
    }

    pub fn remote_dismiss(&self, id: Uuid, action_id: Uuid) -> Asked<()> {
        Ok(self.inner.store.remote_dismiss(id, action_id)?)
    }

    /// O id da tarefa que ficou valendo: a mesma, ou a do envio novo.
    pub fn remote_resolve(&self, id: Uuid, resend: bool) -> Asked<Uuid> {
        Ok(self.inner.store.remote_resolve(id, resend.then(Uuid::new_v4), Utc::now())?)
    }

    pub fn remote_link_up(&self, source: RemoteSource) -> Result<Option<Vec<Uuid>>> {
        Ok(self.inner.store.remote_link_up(source)?)
    }

    pub fn remote_outgoing(&self, source: RemoteSource, skip: &HashSet<Uuid>) -> Result<Option<RemoteOutgoing>> {
        Ok(self.inner.store.remote_outgoing(source, skip)?)
    }

    pub fn remote_accepted(&self, source: RemoteSource, id: Uuid, task_id: Uuid, task: Option<&Task>) -> Result<bool> {
        Ok(self.inner.store.remote_accepted(source, id, task_id, task, Utc::now())?)
    }

    pub fn remote_rejected(&self, source: RemoteSource, id: Uuid, why: &str) -> Result<bool> {
        Ok(self.inner.store.remote_rejected(source, id, why)?)
    }

    pub fn remote_delayed(&self, source: RemoteSource, id: Uuid, why: &str) -> Result<bool> {
        Ok(self.inner.store.remote_delayed(source, id, why)?)
    }

    pub fn remote_settled(&self, source: RemoteSource, action_id: Uuid, outcome: &RemoteOutcome) -> Result<RemoteChanges> {
        Ok(self.inner.store.remote_settled(source, action_id, outcome, Utc::now())?)
    }

    pub fn remote_store_task(&self, source: RemoteSource, id: Uuid, task_id: Uuid, task: &Task) -> Result<bool> {
        Ok(self.inner.store.remote_store_task(source, id, task_id, task, Utc::now())?)
    }

    pub fn remote_cursor(&self, source: RemoteSource) -> Result<Option<RemoteCursor>> {
        Ok(self.inner.store.remote_cursor(source)?)
    }

    pub fn remote_synced(&self, source: RemoteSource, page: &RemotePage) -> Result<Option<RemoteChanges>> {
        Ok(self.inner.store.remote_synced(source, page, Utc::now())?)
    }

    pub fn remote_lagging(&self, source: RemoteSource, poll: bool) -> Result<Vec<RemoteLag>> {
        Ok(self.inner.store.remote_lagging(source, poll)?)
    }

    pub fn remote_by_task(&self, source: RemoteSource, task_id: Uuid) -> Result<Option<RemoteLag>> {
        Ok(self.inner.store.remote_by_task(source, task_id)?)
    }

    pub fn remote_append(&self, source: RemoteSource, lag: RemoteLag, events: Vec<TaskEvent>, more: bool, poll: bool) -> Result<Option<Vec<TaskEvent>>> {
        Ok(self.inner.store.remote_append(source, lag, events, more, poll)?)
    }

    pub fn set_machine_catalog(&self, source: RemoteSource, catalog: &Catalog) -> Result<Option<bool>> {
        Ok(self.inner.store.set_machine_catalog(source, catalog, Utc::now())?)
    }

    pub fn remote_trim(&self, limit: u64) -> Result<Vec<Uuid>> {
        Ok(self.inner.store.remote_trim(limit)?)
    }
}
