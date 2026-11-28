//! Consulta e manutenção das tarefas gravadas: leitura, anotações, exclusão e esperas.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use chrono::Utc;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::git;
use crate::model::{BusMessage, ProjectScope, PruneReport, Task, TaskEvent, TaskFilter, WorktreeState};
use crate::store::StoreFilter;

use super::{Manager, ManagerError, Result};

impl Manager {
    /// Mais recentes primeiro. `before` é o id da última tarefa da página anterior.
    pub fn list_tasks(&self, limit: usize, before: Option<Uuid>, filter: &TaskFilter) -> Result<Vec<Task>> {
        let filter = self.store_filter(filter)?;
        let cursor = before.map(|id| self.get_task(id)).transpose()?;
        Ok(self.inner.store.list_tasks(limit, cursor.as_ref(), &filter)?)
    }

    /// Os últimos `n` eventos da tarefa, para mostrar o que ela está fazendo agora.
    pub fn tail_events(&self, id: Uuid, n: usize) -> Result<Vec<TaskEvent>> {
        self.get_task(id)?;
        Ok(self.inner.store.tail_events(id, n)?)
    }

    /// Traduz o projeto do filtro em pastas, do mesmo jeito que o app atribui uma tarefa
    /// ao projeto mais específico que contém o `cwd`.
    pub(super) fn store_filter(&self, filter: &TaskFilter) -> Result<StoreFilter> {
        let (within, exclude) = match filter.project {
            None => (None, Vec::new()),
            Some(scope) => {
                let projects = self.projects()?;
                match scope {
                    ProjectScope::Outside => (None, projects.into_iter().map(|p| p.path).collect()),
                    ProjectScope::Project(id) => {
                        let root = projects
                            .iter()
                            .find(|p| p.id == id)
                            .ok_or(ManagerError::ProjectNotFound(id))?
                            .path
                            .clone();
                        let nested = projects
                            .into_iter()
                            .map(|p| p.path)
                            .filter(|path| path != &root && Path::new(path).starts_with(&root))
                            .collect();
                        (Some(root), nested)
                    }
                }
            }
        };
        Ok(StoreFilter {
            within,
            exclude,
            agent: filter.agent,
            status: filter.status,
            review: filter.review,
            text: filter.text.clone(),
            since: filter.since,
            label: filter
                .label
                .as_deref()
                .map(crate::model::normalize_label)
                .transpose()
                .map_err(ManagerError::Invalid)?
                .flatten(),
            chat: filter.chat,
            roots: filter.roots,
            source: filter.source.as_ref().map(|s| (s.provider.as_str().to_owned(), s.ids.clone())),
        })
    }

    /// Apaga uma tarefa parada, as subtarefas dela e todo o histórico.
    pub fn delete_task(&self, id: Uuid) -> Result<()> {
        let task = self.get_task(id)?;
        let mut doomed = self.descendants(&task)?;
        doomed.push(task);
        {
            let running = self.inner.running.lock().unwrap();
            if let Some(busy) = doomed.iter().find(|t| !t.status.is_terminal() || running.contains_key(&t.id)) {
                return Err(ManagerError::Busy(busy.id));
            }
        }
        for task in doomed {
            // O que não foi mesclado vai embora junto com a tarefa.
            if let Some(wt) = task.worktree.as_ref().filter(|w| w.state == WorktreeState::Active) {
                git::remove_worktree(wt)?;
            }
            if !self.inner.store.delete_task(task.id)? && task.id == id {
                return Err(ManagerError::NotFound(id));
            }
            self.publish(BusMessage::TaskDeleted(task.id));
        }
        Ok(())
    }

    /// Apaga as tarefas do usuário encerradas há mais de `days` dias, com subtarefas, eventos e
    /// worktrees. Com `dry_run`, só conta.
    pub fn prune(&self, days: u32, include_review: bool, dry_run: bool) -> Result<PruneReport> {
        if days == 0 {
            return Err(ManagerError::Invalid("informe pelo menos 1 dia".into()));
        }
        let before = Utc::now() - chrono::Duration::days(i64::from(days));
        let mut report = PruneReport { dry_run, ..PruneReport::default() };
        for task in self.inner.store.prune_candidates(before, include_review)? {
            let below = self.descendants(&task)?;
            if dry_run {
                report.tasks += 1;
                report.subtasks += below.len();
                continue;
            }
            match self.delete_task(task.id) {
                Ok(()) => {
                    report.tasks += 1;
                    report.subtasks += below.len();
                }
                Err(ManagerError::Busy(_)) => report.skipped += 1,
                Err(e) => return Err(e),
            }
        }
        // Sem isto o arquivo do banco nunca encolhe: o SQLite só reaproveita o espaço.
        if report.tasks > 0 {
            match self.inner.store.compact() {
                Ok(freed) => tracing::info!("limpeza: o banco devolveu {freed} bytes ao disco"),
                Err(e) => tracing::warn!("a limpeza apagou as tarefas, mas não deu para compactar o banco: {e:#}"),
            }
        }
        Ok(report)
    }

    /// Último `seq` gravado de cada tarefa com `Runner` vivo, para um cliente que perdeu mensagens
    /// do barramento buscar só os eventos que faltam.
    pub fn active_seqs(&self) -> HashMap<Uuid, u64> {
        let ids: Vec<Uuid> = self.inner.running.lock().unwrap().keys().copied().collect();
        ids.into_iter()
            .filter_map(|id| Some((id, self.inner.store.last_seq(id).ok()?)))
            .collect()
    }

    /// Último `seq` gravado de cada uma destas tarefas (as que não existem ficam em 0).
    pub fn last_seqs(&self, ids: &[Uuid]) -> HashMap<Uuid, u64> {
        ids.iter().filter_map(|id| Some((*id, self.inner.store.last_seq(*id).ok()?))).collect()
    }

    /// Fixa/desafixa, anota e etiqueta a tarefa. Vale com ela rodando ou parada. `labels`
    /// substitui a lista inteira, normalizada por [`crate::model::normalize_labels`].
    pub fn annotate(
        &self,
        id: Uuid,
        pinned: Option<bool>,
        notes: Option<String>,
        labels: Option<Vec<String>>,
    ) -> Result<Task> {
        if let Some(notes) = &notes
            && notes.chars().count() > 20_000
        {
            return Err(ManagerError::Invalid("as anotações passam de 20 000 caracteres".into()));
        }
        let labels = labels
            .map(|labels| crate::model::normalize_labels(&labels).map_err(ManagerError::Invalid))
            .transpose()?;
        // Lê e grava na mesma transação: o `Runner` pode estar gravando o andamento desta tarefa.
        let (task, _) = self
            .inner
            .store
            .update_task(id, |task| {
                if let Some(labels) = labels {
                    task.labels = labels;
                }
                if let Some(pinned) = pinned {
                    task.pinned = pinned;
                }
                if let Some(notes) = notes {
                    task.notes = notes.trim_end().to_owned();
                }
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Tira a conversa do painel e a põe no quadro e nas listas como uma tarefa comum.
    pub fn promote_chat(&self, id: Uuid) -> Result<Task> {
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| std::mem::take(&mut task.spec.chat))?
            .ok_or(ManagerError::NotFound(id))?;
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }

    /// Espera as tarefas pararem, até `timeout`. Devolve o estado delas no fim da espera.
    pub async fn wait_tasks(&self, ids: &[Uuid], timeout: Duration) -> Result<Vec<Task>> {
        // Assina antes de ler para não perder a mudança de status no intervalo.
        let mut bus = self.subscribe();
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let tasks = ids.iter().map(|id| self.get_task(*id)).collect::<Result<Vec<_>>>()?;
            if tasks.iter().all(|t| t.status.is_terminal()) {
                return Ok(tasks);
            }
            loop {
                match tokio::time::timeout_at(deadline, bus.recv()).await {
                    Err(_) | Ok(Err(broadcast::error::RecvError::Closed)) => return Ok(tasks),
                    Ok(Ok(BusMessage::TaskUpdated(t))) if ids.contains(&t.id) && t.status.is_terminal() => break,
                    Ok(Ok(BusMessage::TaskDeleted(id))) if ids.contains(&id) => break,
                    // Ficou para trás no barramento: relê tudo.
                    Ok(Err(broadcast::error::RecvError::Lagged(_))) => break,
                    Ok(Ok(_)) => {}
                }
            }
        }
    }

    pub fn get_task(&self, id: Uuid) -> Result<Task> {
        self.inner
            .store
            .get_task(id)?
            .ok_or(ManagerError::NotFound(id))
    }

    pub fn events(&self, id: Uuid, after: Option<u64>) -> Result<Vec<TaskEvent>> {
        self.get_task(id)?;
        Ok(self.inner.store.events(id, after)?)
    }

    /// Hora do último evento de cada tarefa com a CLI aberta agora.
    pub fn activity(&self) -> Vec<crate::model::TaskActivity> {
        let mut list: Vec<_> = self
            .inner
            .activity
            .lock()
            .unwrap()
            .iter()
            .map(|(id, at)| crate::model::TaskActivity { id: *id, last_event_at: *at })
            .collect();
        list.sort_by_key(|a| a.last_event_at);
        list
    }
}
