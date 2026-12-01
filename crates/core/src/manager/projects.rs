//! Projetos, estado do git e worktrees das tarefas isoladas.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;
use uuid::Uuid;

use crate::git::{self, TaskReview};
use crate::integrations::{self, Integrations, Remote};
use crate::model::{Autonomy, BusMessage, OpenWorktree, Project, Task, TaskWorktree, WorktreeCheck, WorktreeReport, WorktreeState};

use super::{Manager, ManagerError, ProjectRepoStatus, Result, blocking, blocking_op, expand_home};

/// Quantas worktrees [`Manager::worktree_checks`] confere por vez: cada uma lê a pasta inteira.
const MAX_CHECKS: usize = 50;

/// Enquanto vive, a tarefa está ocupada com a worktree.
pub(super) struct Merging<'a> {
    mgr: &'a Manager,
    id: Uuid,
}

impl Drop for Merging<'_> {
    fn drop(&mut self) {
        self.mgr.inner.merging.lock().unwrap().remove(&self.id);
    }
}

/// O projeto mais específico que contém a pasta.
pub(super) fn project_of<'a>(projects: &'a [Project], cwd: &str) -> Option<&'a Project> {
    projects
        .iter()
        .filter(|p| {
            let root = p.path.trim_end_matches('/');
            cwd == root || cwd.strip_prefix(root).is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|p| p.path.len())
}

impl Manager {
    /// Arquivos do projeto para referenciar no prompt (`@arquivo`): caminhos relativos à pasta.
    pub async fn project_file_index(&self, id: Uuid) -> Result<(Vec<String>, bool)> {
        let project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ManagerError::ProjectNotFound(id))?;
        let path = PathBuf::from(project.path);
        tokio::task::spawn_blocking(move || git::file_index(&path))
            .await
            .map_err(anyhow::Error::from)?
            .map_err(ManagerError::Internal)
    }

    /// Commits recentes do projeto, cada um com a tarefa que o gerou (merge de worktree), se houver.
    /// `None` fora de um repositório git.
    pub async fn project_commits(&self, id: Uuid, limit: usize) -> Result<Option<Vec<crate::model::ProjectCommit>>> {
        let project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ManagerError::ProjectNotFound(id))?;
        let path = PathBuf::from(project.path);
        let commits = tokio::task::spawn_blocking(move || git::recent_commits(&path, limit))
            .await
            .map_err(anyhow::Error::from)??;
        let Some(commits) = commits else { return Ok(None) };
        let ids: Vec<String> = commits.iter().map(|c| c.id.clone()).collect();
        let tasks = crate::store::off_runtime(|| self.inner.store.tasks_by_merge_commit(&ids))?;
        Ok(Some(
            commits
                .into_iter()
                .map(|commit| {
                    let task = tasks.iter().find(|t| t.worktree.as_ref().and_then(|w| w.commit.as_deref()) == Some(&commit.id)).cloned();
                    crate::model::ProjectCommit { commit, task }
                })
                .collect(),
        ))
    }

    /// O projeto mais específico que contém a pasta.
    pub(super) fn project_for(&self, cwd: &str) -> Result<Option<Project>> {
        Ok(project_of(&self.projects()?, cwd).cloned())
    }

    /// Worktrees abertas (com tamanho) e pastas órfãs na pasta de worktrees do daemon.
    pub async fn worktree_report(&self) -> Result<WorktreeReport> {
        let tasks = crate::store::off_runtime(|| self.inner.store.tasks_with_open_worktree())?;
        let root = self.inner.worktrees.clone();
        let report = tokio::task::spawn_blocking(move || {
            let used: std::collections::HashSet<PathBuf> =
                tasks.iter().filter_map(|t| t.worktree.as_ref()).map(|w| PathBuf::from(&w.path)).collect();
            let open = tasks
                .into_iter()
                .map(|task| {
                    let path = task.worktree.as_ref().map(|w| PathBuf::from(&w.path));
                    let (size_bytes, size_partial) = match path.filter(|p| p.is_dir()) {
                        Some(p) => {
                            let (size, partial) = dir_size(&p, 200_000);
                            (Some(size), partial)
                        }
                        None => (None, false),
                    };
                    OpenWorktree { task, size_bytes, size_partial }
                })
                .collect();
            let mut orphans: Vec<String> = std::fs::read_dir(&root)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("av-")))
                .filter(|p| !used.contains(p))
                .map(|p| p.display().to_string())
                .collect();
            orphans.sort();
            WorktreeReport { open, orphans }
        })
        .await
        .map_err(anyhow::Error::from)?;
        Ok(report)
    }

    /// O que o merge de cada worktree aberta encontraria agora, das tarefas mais novas para as mais antigas.
    pub async fn worktree_checks(&self) -> Result<Vec<WorktreeCheck>> {
        let mut tasks = crate::store::off_runtime(|| self.inner.store.tasks_with_open_worktree())?;
        tasks.sort_by_key(|t| std::cmp::Reverse(t.created_at));
        tasks.truncate(MAX_CHECKS);
        blocking(move || {
            Ok::<_, git::GitError>(
                tasks
                    .into_iter()
                    .filter_map(|task| {
                        let wt = task.worktree?;
                        let (check, error) = match git::merge_check(&wt) {
                            Ok(check) => (Some(check), None),
                            Err(e) => (None, Some(e.to_string())),
                        };
                        Some(WorktreeCheck { task_id: task.id, repo: wt.repo, check, error })
                    })
                    .collect(),
            )
        })
        .await
    }

    /// O que a tarefa mudou na worktree dela.
    pub async fn task_review(&self, id: Uuid) -> Result<TaskReview> {
        let wt = self.worktree_of(&self.get_task(id)?)?;
        blocking(move || git::review(&wt)).await
    }

    /// O diff inteiro da worktree da tarefa, pronto para `git apply`.
    pub async fn task_patch(&self, id: Uuid) -> Result<String> {
        let wt = self.worktree_of(&self.get_task(id)?)?;
        blocking(move || git::patch(&wt)).await
    }

    /// Conteúdo de um arquivo no commit de onde a worktree da tarefa partiu.
    pub async fn task_file_base(&self, id: Uuid, path: String) -> Result<Option<String>> {
        let wt = self.worktree_of(&self.get_task(id)?)?;
        if wt.state != WorktreeState::Active {
            return Err(ManagerError::Invalid("a worktree da tarefa foi encerrada".into()));
        }
        blocking(move || git::base_text(Path::new(&wt.path), Some(&wt.base), &path)).await
    }

    /// Leva o trabalho da tarefa para a branch atual do projeto e remove a worktree.
    pub async fn merge_worktree(&self, id: Uuid) -> Result<Task> {
        self.with_worktree(id, |task, mut wt| {
            let summary = task.spec.prompt.lines().next().unwrap_or_default().trim().to_owned();
            let summary: String = summary.chars().take(72).collect();
            let commit = git::merge(&wt, &summary)?;
            wt.commit = Some(commit.to_string());
            wt.state = WorktreeState::Merged;
            git::remove_worktree(&wt)?;
            Ok(wt)
        })
        .await
    }

    /// Joga fora a worktree e a branch da tarefa.
    pub async fn discard_worktree(&self, id: Uuid) -> Result<Task> {
        self.with_worktree(id, |_, mut wt| {
            git::remove_worktree(&wt)?;
            wt.state = WorktreeState::Discarded;
            Ok(wt)
        })
        .await
    }

    /// Roda `action` sobre a worktree da tarefa, que fica ocupada até o resultado estar gravado. Tudo na mesma
    /// thread: se quem pediu desistir no meio, o git e a gravação terminam assim mesmo.
    pub(super) async fn with_worktree(
        &self,
        id: Uuid,
        action: impl FnOnce(&Task, TaskWorktree) -> std::result::Result<TaskWorktree, git::GitError> + Send + 'static,
    ) -> Result<Task> {
        let mgr = self.clone();
        blocking_op(move || {
            let (task, wt, busy) = mgr.claim_worktree(id)?;
            let done = match action(&task, wt) {
                Ok(wt) => mgr.close_worktree(task, wt),
                Err(e) => Err(e.into()),
            };
            drop(busy);
            // O que chegou enquanto ela estava ocupada.
            mgr.deliver(id);
            mgr.deliver_queued(id);
            done
        })
        .await
    }

    fn worktree_of(&self, task: &Task) -> Result<TaskWorktree> {
        task.worktree
            .clone()
            .ok_or_else(|| ManagerError::Invalid("a tarefa não rodou numa worktree".into()))
    }

    /// Tarefa que já terminou, com a worktree ainda de pé.
    pub(super) fn claim_worktree(&self, id: Uuid) -> Result<(Task, TaskWorktree, Merging<'_>)> {
        let _claim = self.inner.claims.lock(id);
        let task = self.get_task(id)?;
        if !task.status.is_idle() || self.engaged(id) {
            return Err(ManagerError::Busy(id));
        }
        if !task.status.is_settled() {
            return Err(ManagerError::Invalid(
                "a tarefa ainda tem entregas de subtarefas em aberto; a worktree só pode ser mesclada ou descartada quando ela terminar".into(),
            ));
        }
        let wt = self.worktree_of(&task)?;
        if wt.state != WorktreeState::Active {
            return Err(ManagerError::Invalid("a worktree desta tarefa já foi encerrada".into()));
        }
        self.inner.merging.lock().unwrap().insert(id);
        Ok((task, wt, Merging { mgr: self, id }))
    }

    /// A tarefa tem um turno aberto ou a worktree sendo mesclada: não dá para abrir um turno agora.
    pub(super) fn engaged(&self, id: Uuid) -> bool {
        self.inner.running.lock().unwrap().contains_key(&id) || self.inner.merging.lock().unwrap().contains(&id)
    }

    /// Grava a worktree mesclada ou descartada e, na mesma gravação, o estado: a tarefa em revisão conclui.
    fn close_worktree(&self, mut task: Task, wt: TaskWorktree) -> Result<Task> {
        task.worktree = Some(wt);
        task.status = task.settled_as(task.status);
        // A tarefa foi lida antes de uma operação de git demorada: o que o usuário anotou nesse meio
        // tempo fica.
        self.inner.store.save_task_state(&mut task)?;
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        Ok(self.inner.store.list_projects()?)
    }

    /// Serviço compartilhado com as rotas de integração do daemon.
    pub fn integrations(&self) -> Arc<Integrations> {
        self.inner.integrations.clone()
    }

    /// Consulta o GitHub só para os projetos cadastrados cujo remote foi reconhecido.
    pub async fn github_status(&self, force: bool) -> Result<Vec<ProjectRepoStatus>> {
        let github = self
            .inner
            .github
            .get_coalescing(
                (),
                force,
                |statuses| statuses.is_empty() || statuses.iter().any(|repo| repo.error.is_none()),
                || async {
                    let manager = self.clone();
                    // Leia os projetos dentro do carregamento. Após clear(), a consulta antiga fica
                    // separada da entrada usada pelas próximas chamadas.
                    let repos = tokio::task::spawn_blocking(move || {
                        let mut repos = Vec::new();
                        for project in manager.projects()? {
                            match integrations::detect(Path::new(&project.path)) {
                                Ok(Some(remote @ Remote::Github { .. })) => repos.push((project.id, remote)),
                                Ok(_) => {}
                                Err(e) => tracing::warn!("não deu para ler o remote de {}: {e}", project.path),
                            }
                        }
                        Ok::<_, ManagerError>(repos)
                    })
                    .await
                    .map_err(anyhow::Error::from)??;
                    Ok::<_, ManagerError>(self.inner.integrations.github_status(&repos).await)
                },
            )
            .await?;

        let manager = self.clone();
        let projects = tokio::task::spawn_blocking(move || manager.projects())
            .await
            .map_err(anyhow::Error::from)??;
        let mut github: HashMap<_, _> = github.into_iter().map(|repo| (repo.project_id, repo)).collect();
        let mut result = Vec::new();
        for project in projects {
            let Some(github) = github.remove(&project.id) else { continue };
            let git = match self.project_git(project.id).await {
                Ok(git) => git,
                // O projeto pode ter sido removido durante a consulta.
                Err(ManagerError::ProjectNotFound(_)) => continue,
                Err(e) => {
                    tracing::warn!("não deu para ler o git de {}: {e}", project.path);
                    None
                }
            };
            result.push(ProjectRepoStatus { project, git, github });
        }
        Ok(result)
    }

    /// Muda o nome e as instruções do projeto. As tarefas já criadas não mudam.
    pub fn update_project(
        &self,
        id: Uuid,
        name: Option<String>,
        instructions: Option<String>,
        defaults: Option<crate::model::ProjectDefaults>,
    ) -> Result<Project> {
        let mut project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ManagerError::ProjectNotFound(id))?;
        if let Some(name) = name.map(|n| n.trim().to_owned()) {
            if name.is_empty() {
                return Err(ManagerError::Invalid("o nome do projeto não pode ser vazio".into()));
            }
            project.name = name;
        }
        if let Some(text) = instructions {
            if text.chars().count() > 20_000 {
                return Err(ManagerError::Invalid("as instruções passam de 20 000 caracteres".into()));
            }
            project.instructions = text.trim().to_owned();
        }
        if let Some(defaults) = defaults {
            if let Some(id) = defaults.preset_id
                && !self.presets()?.iter().any(|p| p.id == id)
            {
                return Err(ManagerError::PresetNotFound(id));
            }
            // Autonomia total não vira padrão: tem de ser escolhida a cada envio.
            if defaults.autonomy == Some(Autonomy::Full) {
                return Err(ManagerError::Invalid("autonomia total não pode ser padrão do projeto".into()));
            }
            if defaults.max_daily_cost.is_some_and(|max| !max.is_finite() || max <= 0.0) {
                return Err(ManagerError::Invalid("o teto diário do projeto precisa ser maior que zero".into()));
            }
            project.defaults = defaults;
        }
        self.inner.store.update_project(&project)?;
        self.publish(BusMessage::ProjectsChanged);
        Ok(project)
    }

    /// Pausa ou retoma o projeto. Pausado, as tarefas novas do usuário esperam na fila.
    pub fn set_project_paused(&self, id: Uuid, paused: bool) -> Result<Project> {
        let mut project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ManagerError::ProjectNotFound(id))?;
        project.paused = paused;
        self.inner.store.update_project(&project)?;
        self.publish(BusMessage::ProjectsChanged);
        if !paused {
            // As entregas não abrem turno num projeto pausado.
            self.resume_deliveries();
        }
        Ok(project)
    }

    /// O projeto da tarefa (o mais específico) está pausado. Subtarefas não param: o pai as espera.
    pub(super) fn paused_for(&self, task: &Task) -> bool {
        task.parent_id.is_none()
            && self.projects().ok().and_then(|all| {
                all.into_iter()
                    .filter(|p| {
                        let root = p.path.trim_end_matches('/');
                        task.spec.cwd == root || task.spec.cwd.starts_with(&format!("{root}/"))
                    })
                    .max_by_key(|p| p.path.len())
            })
            .is_some_and(|p| p.paused)
    }

    /// Cadastra um diretório existente. O nome padrão é o da pasta.
    pub fn add_project(&self, path: &str, name: Option<String>) -> Result<Project> {
        let dir = expand_home(path);
        if path.is_empty() || !dir.is_dir() {
            return Err(ManagerError::Invalid(format!("diretório não existe: {}", dir.display())));
        }
        let dir = dir.canonicalize().map_err(anyhow::Error::from)?;
        let name = name
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| dir.display().to_string());
        let project = Project {
            id: Uuid::new_v4(),
            name,
            path: dir.display().to_string(),
            created_at: Utc::now(),
            instructions: String::new(),
            defaults: Default::default(),
            paused: false,
            connections: Vec::new(),
            skills: Vec::new(),
            local_summaries: false,
        };
        if !self.inner.store.insert_project(&project)? {
            return Err(ManagerError::Conflict(format!(
                "o projeto {} já foi adicionado",
                project.path
            )));
        }
        self.inner.github.clear();
        self.publish(BusMessage::ProjectsChanged);
        Ok(project)
    }

    /// Só tira o diretório da lista; as tarefas dele continuam guardadas.
    /// Remove o projeto e os serviços dele (o daemon para os que estiverem rodando).
    pub fn remove_project(&self, id: Uuid) -> Result<()> {
        let had_services = !self.inner.store.list_services(Some(id))?.is_empty();
        if !self.inner.store.delete_project(id)? {
            return Err(ManagerError::ProjectNotFound(id));
        }
        self.inner.github.clear();
        self.publish(BusMessage::ProjectsChanged);
        if had_services {
            self.publish(BusMessage::ServicesChanged);
        }
        Ok(())
    }

    /// Estado do git do projeto; `None` se a pasta não estiver num repositório.
    /// Pasta de um projeto cadastrado.
    pub fn project_path(&self, id: Uuid) -> Result<PathBuf> {
        self.projects()?
            .into_iter()
            .find(|p| p.id == id)
            .map(|p| PathBuf::from(p.path))
            .ok_or(ManagerError::ProjectNotFound(id))
    }

    /// O que mudou na pasta do projeto desde o HEAD; `None` fora de um repositório git.
    pub async fn project_changes(&self, id: Uuid) -> Result<Option<TaskReview>> {
        let path = self.project_path(id)?;
        blocking(move || git::working_changes(&path)).await
    }

    /// Conteúdo de um arquivo do projeto no HEAD, para o diff do editor.
    pub async fn project_file_base(&self, id: Uuid, path: String) -> Result<Option<String>> {
        let dir = self.project_path(id)?;
        blocking(move || git::base_text(&dir, None, &path)).await
    }

    pub async fn project_git(&self, id: Uuid) -> Result<Option<crate::GitInfo>> {
        let manager = self.clone();
        let path = tokio::task::spawn_blocking(move || manager.project_path(id))
            .await
            .map_err(anyhow::Error::from)??;
        self.inner
            .git
            .get(id, false, || async move {
                tokio::task::spawn_blocking(move || crate::git::inspect(&path))
                    .await
                    .map_err(anyhow::Error::from)?
                    .map_err(ManagerError::Internal)
            })
            .await
    }
}

/// Soma o tamanho dos arquivos sob `dir` sem seguir links; para depois de `limit` entradas.
fn dir_size(dir: &Path, limit: usize) -> (u64, bool) {
    let mut total = 0u64;
    let mut seen = 0usize;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > limit {
                return (total, true);
            }
            let Ok(meta) = entry.path().symlink_metadata() else { continue };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                total += meta.len();
            }
        }
    }
    (total, false)
}
