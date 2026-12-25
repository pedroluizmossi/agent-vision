//! Os subagentes que a CLI de uma tarefa abriu, para o app mostrar ([`crate::sessions::subagents`]). O histórico diz se
//! cada um acabou; quem diz se o que não acabou ainda trabalha é a tarefa. **Nada aqui entra no uso nem no custo.**

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::model::{EventKind, Task, TaskStatus};
use crate::sessions::subagents::{self, CliSubagent, CliSubagentState, Found};

/// Quantas tarefas o cache lembra antes de recomeçar.
const MAX_TASKS: usize = 500;

/// Uma trava por tarefa: a leitura de disco de uma não atrasa os cartões das outras.
#[derive(Default)]
pub(super) struct SubagentCache {
    rollouts: subagents::Rollouts,
    tasks: Mutex<HashMap<Uuid, Arc<Mutex<TaskCache>>>>,
}

struct TaskCache {
    files: subagents::Cache,
    /// Até que evento o log foi lido e as sessões que a tarefa já usou (voltar a conversa troca a sessão).
    seen: u64,
    sessions: Vec<String>,
}

impl SubagentCache {
    fn of(&self, id: Uuid) -> Arc<Mutex<TaskCache>> {
        let mut tasks = self.tasks.lock().unwrap();
        if tasks.len() >= MAX_TASKS && !tasks.contains_key(&id) {
            tasks.clear();
        }
        let new = || TaskCache { files: subagents::Cache::new(self.rollouts.clone()), seen: 0, sessions: Vec::new() };
        tasks.entry(id).or_insert_with(|| Arc::new(Mutex::new(new()))).clone()
    }
}

impl Manager {
    /// Os subagentes da CLI nesta tarefa, na ordem em que começaram. Lê arquivos: no daemon, chame por `blocking`.
    pub fn cli_subagents(&self, id: Uuid) -> Result<Vec<CliSubagent>> {
        let task = self.get_task(id)?;
        Ok(self.found_subagents(&task)?.into_iter().map(|found| found.view).collect())
    }

    /// A conversa de um subagente da tarefa. O id só vale se estiver na lista dela: `None` nos outros.
    pub fn cli_subagent_conversation(&self, id: Uuid, subagent: &str) -> Result<Option<Vec<crate::sessions::ConversationEvent>>> {
        let task = self.get_task(id)?;
        let Some(found) = self.found_subagents(&task)?.into_iter().find(|found| found.view.id == subagent) else { return Ok(None) };
        crate::sessions::indexed_conversation(&found.path, task.spec.agent, subagent)
            .map(Some)
            .map_err(|e| ManagerError::Internal(anyhow::anyhow!("não foi possível ler a conversa do subagente: {e}")))
    }

    fn found_subagents(&self, task: &Task) -> Result<Vec<Found>> {
        let Some(homes) = self.homes() else { return Ok(Vec::new()) };
        let agent = task.spec.agent;
        let account = task.spec.account.as_deref().and_then(|a| self.claude_home_for(a));
        let cache = self.inner.cli_subagents.of(task.id);
        let mut cache = cache.lock().unwrap();
        let mut found: Vec<Found> = Vec::new();
        for session in self.task_sessions(task, &mut cache)? {
            for one in subagents::subagents(&homes, agent, &session, account.as_deref(), &mut cache.files) {
                if !found.iter().any(|f| f.view.id == one.view.id) {
                    found.push(one);
                }
            }
        }
        // O que não acabou só trabalha com o turno aberto, e se mexeu nele ou segue em segundo plano (a CLI abre um turno
        // quando o primeiro acaba, com os outros ainda trabalhando). O resto ficou pelo caminho num turno anterior.
        // Na fila não há turno: `started_at` ainda é o do anterior.
        let working = task.status == TaskStatus::Running;
        let mut background: Option<Vec<String>> = None;
        for one in found.iter_mut().filter(|f| f.view.state == CliSubagentState::Running) {
            let quiet = task.started_at.is_some_and(|turn| one.view.last_event_at < turn);
            if working && quiet && background.is_none() {
                background = Some(self.background_ids(task.id)?);
            }
            if !working || (quiet && !background.iter().flatten().any(|id| *id == one.view.id)) {
                one.view.state = CliSubagentState::Stopped;
            }
        }
        Ok(found)
    }

    /// Os ids do que a CLI disse ter em segundo plano por último.
    fn background_ids(&self, id: Uuid) -> Result<Vec<String>> {
        let last = self.inner.store.last_event_of_type(id, "background_tasks")?;
        Ok(match last.map(|event| event.kind) {
            Some(EventKind::BackgroundTasks { tasks }) => tasks.into_iter().map(|task| task.task_id).collect(),
            _ => Vec::new(),
        })
    }

    /// As sessões da CLI que a tarefa usou, da primeira à atual. Do log só são lidos os eventos novos.
    fn task_sessions(&self, task: &Task, cache: &mut TaskCache) -> Result<Vec<String>> {
        let last = self.inner.store.last_seq(task.id)?;
        if last > cache.seen {
            for session in self.inner.store.session_ids_after(task.id, cache.seen)? {
                if !cache.sessions.contains(&session) {
                    cache.sessions.push(session);
                }
            }
            cache.seen = last;
        }
        let mut all = cache.sessions.clone();
        all.extend(task.session_id.iter().filter(|s| !cache.sessions.contains(s)).cloned());
        Ok(all)
    }
}
