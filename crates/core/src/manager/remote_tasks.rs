//! As tarefas que este central pediu a outras máquinas, para o daemon (`crate::remote`, ADR 0126). As regras da fila e da cópia estão em
//! `store/remote_tasks.rs`; a ligação é do daemon, que também sabe se ela está de pé (`RemoteTask::online`) e publica os avisos.
//!
//! **Tudo o que muda uma cópia avisa o motor de workflows** ([`Manager::remote_changed`], ADR 0130): a tarefa pode ser de um passo. Um método
//! novo que grave a cópia faz o mesmo, e é chamado sem trava na mão.

use std::collections::HashSet;

use chrono::Utc;
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::model::{BusMessage, Task, TaskEvent};
use crate::remote::{Catalog, MAX_TEXT, MachineCatalog, RemoteAction, RemoteSpec, RemoteTask, text_fits};
use crate::store::{RemoteActed, RemoteChanges, RemoteCursor, RemoteLag, RemoteOutcome, RemoteOutgoing, RemotePage, RemoteRefusal, RemoteSource};

/// O que o pedido ocupa fora o prompt.
const REST_MAX: usize = 64 * 1024;

type Asked<T> = Result<std::result::Result<T, RemoteRefusal>>;

fn json_len(value: &impl serde::Serialize) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |text| text.len())
}

pub(super) fn check_text(text: &str, what: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(ManagerError::Invalid(format!("{what} está vazio")));
    }
    if !text_fits(text) {
        return Err(ManagerError::Invalid(format!("{what} passa do limite de {} KiB para outra máquina", MAX_TEXT / 1024)));
    }
    Ok(())
}

/// O pedido cabe na ligação.
pub(super) fn check_spec(spec: &RemoteSpec) -> Result<()> {
    check_text(&spec.prompt, "o pedido")?;
    if json_len(&RemoteSpec { prompt: String::new(), ..spec.clone() }) > REST_MAX {
        return Err(ManagerError::Invalid("o título ou as escolhas do pedido são grandes demais".into()));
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
        check_spec(spec)?;
        Ok(self.inner.store.remote_submit(id, machine, spec, Utc::now())?)
    }

    pub fn remote_act(&self, id: Uuid, action_id: Uuid, action: &RemoteAction) -> Asked<RemoteActed> {
        match action {
            RemoteAction::Message { text } => check_text(text, "a mensagem")?,
            other if json_len(other) > MAX_TEXT => return Err(ManagerError::Invalid("o pedido é grande demais para outra máquina".into())),
            _ => {}
        }
        let mut sent = None;
        if let RemoteAction::Message { text } = action
            && let Some((run, step)) = self.inner.store.step_of_remote(id)?
        {
            // Quem revisa o passo precisa saber do que a pessoa pediu. A trava da execução vem antes da mensagem.
            let _claim = self.inner.claims.lock(run);
            let known = self.inner.store.remote_action_done(action_id)?.is_some();
            let acted = self.inner.store.remote_act(id, action_id, action, Utc::now())?;
            if acted == Ok(RemoteActed::Queued)
                && !known
                && let Some(row) = self.row_following(run, &step, id)?
            {
                self.remember_asked(row, text)?;
            }
            sent = Some(acted);
        }
        let acted = match sent {
            Some(acted) => acted,
            None => self.inner.store.remote_act(id, action_id, action, Utc::now())?,
        };
        self.remote_changed(&[id]);
        Ok(acted)
    }

    pub fn remote_target(&self, id: Uuid) -> Asked<(RemoteSource, Uuid)> {
        Ok(self.inner.store.remote_target(id)?)
    }

    pub fn remote_delete(&self, id: Uuid, force: bool) -> Asked<RemoteActed> {
        let acted = self.inner.store.remote_delete(id, force, Uuid::new_v4(), Utc::now())?;
        self.remote_changed(&[id]);
        Ok(acted)
    }

    pub fn remote_dismiss(&self, id: Uuid, action_id: Uuid) -> Asked<()> {
        let dismissed = self.inner.store.remote_dismiss(id, action_id)?;
        self.remote_changed(&[id]);
        Ok(dismissed)
    }

    /// O id da tarefa que ficou valendo: a mesma, ou a do envio novo.
    pub fn remote_resolve(&self, id: Uuid, resend: bool) -> Asked<Uuid> {
        let new = resend.then(Uuid::new_v4);
        let resolved = {
            let step = self.inner.store.step_of_remote(id)?;
            let _claim = step.as_ref().map(|(run, _)| self.inner.claims.lock(*run));
            // O passo segue o envio novo: a linha muda na mesma transação.
            let row = match (&step, new) {
                // A pergunta aberta fica: quem a fecha, e religa o prazo, é o gancho.
                (Some((run, step)), Some(new)) => self.row_following(*run, step, id)?.map(|mut row| {
                    if let Some(remote) = &mut row.remote {
                        (remote.task, remote.waiting) = (Some(new), None);
                    }
                    row
                }),
                _ => None,
            };
            self.inner.store.remote_resolve(id, new, row.as_ref(), Utc::now())?
        };
        let ids: Vec<Uuid> = std::iter::once(id).chain(new).collect();
        self.remote_changed(&ids);
        Ok(resolved)
    }

    pub fn remote_link_up(&self, source: RemoteSource) -> Result<Option<Vec<Uuid>>> {
        let changed = self.inner.store.remote_link_up(source)?;
        self.remote_changed(changed.as_deref().unwrap_or_default());
        Ok(changed)
    }

    pub fn remote_outgoing(&self, source: RemoteSource, skip: &HashSet<Uuid>) -> Result<Option<RemoteOutgoing>> {
        Ok(self.inner.store.remote_outgoing(source, skip)?)
    }

    pub fn remote_accepted(&self, source: RemoteSource, id: Uuid, task_id: Uuid, task: Option<(&Task, Option<u64>)>) -> Result<bool> {
        let changed = self.inner.store.remote_accepted(source, id, task_id, task, Utc::now())?;
        if changed {
            self.remote_changed(&[id]);
        }
        Ok(changed)
    }

    pub fn remote_rejected(&self, source: RemoteSource, id: Uuid, why: &str) -> Result<bool> {
        let changed = self.inner.store.remote_rejected(source, id, why)?;
        if changed {
            self.remote_changed(&[id]);
        }
        Ok(changed)
    }

    pub fn remote_delayed(&self, source: RemoteSource, id: Uuid, why: &str) -> Result<bool> {
        let changed = self.inner.store.remote_delayed(source, id, why)?;
        if changed {
            self.remote_changed(&[id]);
        }
        Ok(changed)
    }

    pub fn remote_settled(&self, source: RemoteSource, action_id: Uuid, outcome: &RemoteOutcome) -> Result<RemoteChanges> {
        let changes = self.inner.store.remote_settled(source, action_id, outcome, Utc::now())?;
        self.remote_changed(&changes.all());
        Ok(changes)
    }

    pub fn remote_store_task(&self, source: RemoteSource, id: Uuid, task_id: Uuid, task: &Task, rev: Option<u64>) -> Result<bool> {
        let changed = self.inner.store.remote_store_task(source, id, task_id, task, rev, Utc::now())?;
        if changed {
            self.remote_changed(&[id]);
        }
        Ok(changed)
    }

    pub fn remote_cursor(&self, source: RemoteSource) -> Result<Option<RemoteCursor>> {
        Ok(self.inner.store.remote_cursor(source)?)
    }

    pub fn remote_synced(&self, source: RemoteSource, page: &RemotePage) -> Result<Option<RemoteChanges>> {
        let changes = self.inner.store.remote_synced(source, page, Utc::now())?;
        if let Some(changes) = &changes {
            self.remote_changed(&changes.all());
            self.check_overdue(source.machine);
        }
        Ok(changes)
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
