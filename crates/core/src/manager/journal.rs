//! Diário (decisão 0014): gravação e leitura das entradas e montagem da evidência compacta. O modelo de
//! resumo é chamado pelo daemon; aqui não há rede.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::journal::{Evidence, JournalEntry, JournalFilter, JournalLevel, JournalTarget, TaskContext};
use crate::model::{BusMessage, Project, Task};
use crate::store::{StoreFilter, off_runtime};

/// Máximo de tarefas de um projeto num panorama.
const OVERVIEW_MAX_TASKS: usize = 200;

impl Manager {
    /// O projeto cadastrado de uma origem do diário.
    pub fn journal_project(&self, target: &JournalTarget) -> Result<Option<Project>> {
        match target {
            JournalTarget::Task { task_id } => {
                let task = self.get_task(*task_id)?;
                self.project_for(&task.spec.cwd)
            }
            JournalTarget::Session { agent, session_id } => match self.indexed_session(*agent, session_id)? {
                Some(session) => match session.cwd {
                    Some(cwd) => self.project_for_dir(&cwd),
                    None => Ok(None),
                },
                None => Ok(None),
            },
            JournalTarget::Project { project_id, .. } => match self.project(*project_id) {
                Ok(project) => Ok(Some(project)),
                Err(ManagerError::ProjectNotFound(_)) => Ok(None),
                Err(e) => Err(e),
            },
        }
    }

    /// Grava uma entrada, com o projeto da origem quando ela não traz.
    pub fn add_journal(&self, mut entry: JournalEntry) -> Result<JournalEntry> {
        if entry.project.is_none() {
            entry.project = self.journal_project(&entry.target).ok().flatten().map(|p| p.path);
        }
        off_runtime(|| self.inner.store.insert_journal(&entry))?;
        self.publish(BusMessage::JournalChanged { target: entry.target.key(), level: entry.level });
        Ok(entry)
    }

    pub fn journal(&self, filter: &JournalFilter) -> Result<Vec<JournalEntry>> {
        Ok(off_runtime(|| self.inner.store.journal(filter))?)
    }

    pub fn journal_entry(&self, id: Uuid) -> Result<JournalEntry> {
        off_runtime(|| self.inner.store.journal_entry(id))?
            .ok_or_else(|| ManagerError::Invalid(format!("entrada do diário {id} não encontrada")))
    }

    pub fn delete_journal(&self, id: Uuid) -> Result<()> {
        let entry = self.journal_entry(id)?;
        off_runtime(|| self.inner.store.delete_journal(id))?;
        self.publish(BusMessage::JournalChanged { target: entry.target.key(), level: entry.level });
        Ok(())
    }

    /// Apaga as falas com mais de `days` dias.
    pub fn prune_journal_speeches(&self, days: u32) -> Result<usize> {
        let before = Utc::now() - chrono::Duration::days(i64::from(days));
        Ok(off_runtime(|| self.inner.store.prune_journal_speeches(before))?)
    }

    /// A próxima versão de um nível numa origem.
    pub fn next_journal_version(&self, target: &JournalTarget, level: JournalLevel) -> Result<u32> {
        Ok(off_runtime(|| self.inner.store.journal_version(&target.key(), level))? + 1)
    }

    /// O resumo mais novo de uma origem.
    pub fn latest_summary(&self, target: &JournalTarget) -> Result<Option<JournalEntry>> {
        let filter = JournalFilter { level: Some(JournalLevel::Summary), target: Some(target.key()), limit: 1, ..Default::default() };
        Ok(self.journal(&filter)?.into_iter().next())
    }

    /// Evidência compacta de uma tarefa, só com os eventos depois de `after`.
    pub async fn task_evidence(&self, id: Uuid, after: u64) -> Result<(Task, Evidence)> {
        let task = self.get_task(id)?;
        let events = self.events(id, None)?;
        let subtasks = self.children(id)?;
        let speeches = self.journal(&JournalFilter {
            level: Some(JournalLevel::Speech),
            target: Some(JournalTarget::Task { task_id: id }.key()),
            limit: 1000,
            ..Default::default()
        })?;
        let diff_files: Vec<String> = match task.worktree.as_ref().filter(|w| w.state == crate::model::WorktreeState::Active) {
            Some(_) => self.task_review(id).await.map(|review| review.files.into_iter().map(|f| f.path).collect()).unwrap_or_default(),
            None => Vec::new(),
        };
        let evidence = crate::journal::task_evidence(
            &TaskContext { task: &task, events: &events, subtasks: &subtasks, diff_files: &diff_files, speeches: &speeches },
            after,
        );
        Ok((task, evidence))
    }

    /// As tarefas raiz de um projeto criadas no período, para o panorama (as subtarefas entram na
    /// evidência do pai).
    pub fn project_tasks_between(&self, project: &Project, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<Task>> {
        let filter = StoreFilter { within: Some(project.path.clone()), roots: Some(true), since: Some(from), ..Default::default() };
        let tasks = off_runtime(|| self.inner.store.list_tasks(OVERVIEW_MAX_TASKS, None, &filter))?;
        Ok(tasks.into_iter().filter(|t| t.created_at < to).collect())
    }

    /// Marca o projeto para recusar provedor externo no diário.
    pub fn set_project_local_summaries(&self, id: Uuid, local: bool) -> Result<Project> {
        let mut project = self.project(id)?;
        project.local_summaries = local;
        self.inner.store.update_project(&project)?;
        self.publish(BusMessage::ProjectsChanged);
        Ok(project)
    }

    /// A pasta de trabalho da CLI de resumo: dentro da pasta de dados, fora dos projetos.
    pub fn journal_cli_dir(&self) -> std::path::PathBuf {
        self.inner.worktrees.parent().map(|dir| dir.join("journal-cli")).unwrap_or_else(|| std::env::temp_dir().join("av-journal-cli"))
    }

}
