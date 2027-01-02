//! Projetos, estado do git e worktrees das tarefas isoladas.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use uuid::Uuid;

use crate::git::{self, TaskReview};
use crate::integrations::Integrations;
use crate::providers::{self, Capability, Providers};
use crate::model::{BusMessage, EventKind, MergedPull, OpenWorktree, Project, Task, TaskEvent, TaskStatus, TaskWorktree, WorktreeCheck, WorktreeReport, WorktreeState};

use super::remote_inbox::Allowed;
use super::{Manager, ManagerError, ProjectRepoStatus, Result, blocking, blocking_op};
use crate::paths::expand_home;

/// Quantas worktrees [`Manager::worktree_checks`] confere por vez: cada uma lê a pasta inteira.
const MAX_CHECKS: usize = 50;

/// Espera antes de tentar de novo a limpeza de uma worktree encerrada; dobra a cada falha.
const CLEANUP_FIRST_WAIT: Duration = Duration::from_secs(2);
const CLEANUP_MAX_WAIT: Duration = Duration::from_secs(600);

/// Remove a worktree que acabou de ser mesclada ou descartada. O trabalho já está onde devia: a pasta ou a branch que
/// não sair vira uma pendência ([`TaskWorktree::cleanup_pending`]), não uma falha do merge.
pub(super) fn cleaned(mut wt: TaskWorktree) -> TaskWorktree {
    if let Err(e) = git::remove_worktree(&wt) {
        tracing::warn!(worktree = %wt.path, "a worktree foi encerrada, mas ainda não saiu; o daemon tenta de novo: {e}");
        wt.cleanup_pending = true;
    }
    wt
}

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
        .filter(|p| crate::paths::is_within(cwd, &p.path))
        .max_by_key(|p| p.path.len())
}

impl Manager {
    /// Arquivos do projeto para referenciar no prompt (`@arquivo`): caminhos relativos à pasta.
    pub async fn project_file_index(&self, id: Uuid) -> Result<(Vec<String>, bool)> {
        let project = self.project(id)?;
        let path = PathBuf::from(project.path);
        tokio::task::spawn_blocking(move || git::file_index(&path))
            .await
            .map_err(anyhow::Error::from)?
            .map_err(ManagerError::Internal)
    }

    /// Estado do git de cada arquivo mudado do projeto, sem o diff. `None` fora de um repositório.
    pub async fn project_file_status(&self, id: Uuid) -> Result<Option<(Vec<git::FileStatus>, bool)>> {
        let path = self.project_path(id)?;
        tokio::task::spawn_blocking(move || git::file_status(&path))
            .await
            .map_err(anyhow::Error::from)?
            .map_err(ManagerError::Internal)
    }

    /// O histórico do projeto como grafo. `known`: o resumo que o cliente já tem. `None` fora de um repositório.
    pub async fn project_history(
        &self,
        id: Uuid,
        scope: git::graph::Scope,
        limit: usize,
        known: Option<String>,
    ) -> Result<Option<git::graph::History>> {
        let path = self.project_path(id)?;
        tokio::task::spawn_blocking(move || git::graph::history(&path, scope, limit, known.as_deref()))
            .await
            .map_err(anyhow::Error::from)?
            .map_err(ManagerError::Internal)
    }

    /// A mensagem de um commit do projeto e os nomes dos arquivos que ele mudou. `None` fora de um repositório.
    pub async fn project_commit(&self, id: Uuid, commit: String) -> Result<Option<git::graph::CommitDetail>> {
        let path = self.project_path(id)?;
        Ok(tokio::task::spawn_blocking(move || git::graph::commit_detail(&path, &commit)).await.map_err(anyhow::Error::from)??)
    }

    /// Commits recentes do projeto, cada um com a tarefa que o gerou (merge de worktree), se houver.
    /// `None` fora de um repositório git.
    pub async fn project_commits(&self, id: Uuid, limit: usize) -> Result<Option<Vec<crate::model::ProjectCommit>>> {
        let project = self.project(id)?;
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
                    // A entrega sem alterações guarda o commit de onde partiu, que não é dela.
                    let made = |t: &&Task| t.worktree.as_ref().is_some_and(|w| w.commit.as_ref() == Some(&commit.id) && w.start != w.commit);
                    let task = tasks.iter().find(made).cloned();
                    crate::model::ProjectCommit { commit, task }
                })
                .collect(),
        ))
    }

    /// Um projeto cadastrado, pelo id.
    pub fn project(&self, id: Uuid) -> Result<Project> {
        self.projects()?.into_iter().find(|p| p.id == id).ok_or(ManagerError::ProjectNotFound(id))
    }

    /// O projeto mais específico que contém a pasta.
    pub(super) fn project_for(&self, cwd: &str) -> Result<Option<Project>> {
        let origin = self.origin_dir(cwd)?;
        project_of(&self.projects()?, origin.as_deref().unwrap_or(cwd))
            .cloned()
            .map(|p| self.effective_project(p))
            .transpose()
    }

    /// Worktrees abertas (com tamanho) e pastas órfãs na pasta de worktrees do daemon.
    pub async fn worktree_report(&self) -> Result<WorktreeReport> {
        let tasks = crate::store::off_runtime(|| self.inner.store.tasks_with_open_worktree())?;
        // A pasta encerrada que ainda não saiu é do daemon, que tenta de novo: não é órfã.
        let leaving = crate::store::off_runtime(|| self.inner.store.tasks_with_pending_cleanup())?;
        let root = self.inner.worktrees.clone();
        let report = tokio::task::spawn_blocking(move || {
            let used: std::collections::HashSet<PathBuf> =
                tasks.iter().chain(&leaving).filter_map(|t| t.worktree.as_ref()).map(|w| PathBuf::from(&w.path)).collect();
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
                    .filter_map(|mut task| {
                        task.note_pull();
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

    /// O que a tarefa mudou na worktree dela (tudo desde a base, ou só o último turno com `last_turn`).
    pub async fn task_review(&self, id: Uuid) -> Result<TaskReview> {
        self.task_review_scope(id, false).await
    }

    pub async fn task_review_scope(&self, id: Uuid, last_turn: bool) -> Result<TaskReview> {
        let wt = self.worktree_of(&self.get_task(id)?)?;
        blocking(move || {
            if last_turn && wt.state == WorktreeState::Active && let Some(tree) = wt.turn_base_tree.as_deref() {
                return git::review_since(&wt, tree);
            }
            git::review(&wt)
        })
        .await
    }

    /// O diff inteiro da worktree da tarefa, pronto para `git apply`.
    pub async fn task_patch(&self, id: Uuid) -> Result<Vec<u8>> {
        let wt = self.worktree_of(&self.get_task(id)?)?;
        blocking(move || git::patch(&wt)).await
    }

    /// Conteúdo de um arquivo no commit de onde a worktree da tarefa parte agora, o mesmo do diff.
    pub async fn task_file_base(&self, id: Uuid, path: String) -> Result<Option<String>> {
        let wt = self.worktree_of(&self.get_task(id)?)?;
        if wt.state != WorktreeState::Active {
            return Err(ManagerError::Invalid("a worktree da tarefa foi encerrada".into()));
        }
        blocking(move || {
            let start = git::start_point(&wt)?.to_string();
            git::base_text(Path::new(&wt.path), Some(&start), &path)
        })
        .await
    }

    /// Leva o trabalho da tarefa para a branch escolhida no envio, ou a atual do projeto, e remove a worktree.
    pub async fn merge_worktree(&self, id: Uuid) -> Result<Task> {
        self.merge_worktree_if(id, super::remote_inbox::always()).await
    }

    /// [`Manager::merge_worktree`], se `allowed` ainda deixar logo antes de o projeto mudar.
    pub(super) async fn merge_worktree_if(&self, id: Uuid, allowed: Allowed) -> Result<Task> {
        if self.inner.task_gate.get().is_some() {
            let manager = self.clone();
            blocking_op(move || manager.check_gate(&manager.get_task(id)?.spec, None, Some(id))).await?;
        }
        let manager = self.clone();
        self.with_worktree(id, move |task, mut wt| {
            manager.check_no_later(task.id).map_err(|e| git::GitError::Conflict(e.to_string()))?;
            let expected = manager.plan_merge_stamp(task).map_err(|e| git::GitError::Invalid(e.to_string()))?;
            let summary = task.spec.prompt.lines().next().unwrap_or_default().trim().to_owned();
            let summary: String = summary.chars().take(72).collect();
            // Antes de a worktree sair, e o histórico dela junto.
            git::settle_start(&mut wt);
            // Só a entrega de um plano isolado tem carimbo: sem mudanças, ela já está integrada. Fora dele, o merge recusa.
            let unchanged = match &expected {
                Some(key) => git::unchanged(&wt, key)?,
                None => None,
            };
            allowed().map_err(|e| git::GitError::Invalid(e.to_string()))?;
            let commit = match unchanged {
                Some(start) => start,
                None => git::merge_checked(&wt, &summary, expected.as_deref())?,
            };
            wt.commit = Some(commit.to_string());
            wt.state = WorktreeState::Merged;
            Ok(cleaned(wt))
        })
        .await
    }

    /// Encerra a worktree da tarefa `id` como mesclada se a da tarefa `into` já tem todo o trabalho dela (os passos de um
    /// workflow que terminou, `manager/workflows/folders.rs`).
    pub(super) async fn absorb_worktree(&self, id: Uuid, into: Uuid) -> Result<Task> {
        let into = crate::store::off_runtime(|| self.get_task(into)).and_then(|task| self.worktree_of(&task))?;
        let manager = self.clone();
        self.with_worktree(id, move |_, mut wt| {
            manager.check_no_later(id).map_err(|e| git::GitError::Conflict(e.to_string()))?;
            let commit = git::contains_work(&into, &wt)?
                .ok_or_else(|| git::GitError::Invalid("a worktree tem trabalho que a outra não tem".into()))?;
            git::settle_start(&mut wt);
            wt.commit = Some(commit.to_string());
            wt.state = WorktreeState::Merged;
            Ok(cleaned(wt))
        })
        .await
    }

    /// Joga fora a worktree e a branch da tarefa. A entrega sem mudanças de um plano isolado, que o merge aceitaria,
    /// encerra como integrada: não há trabalho a perder, e a descartada prenderia o item do plano.
    pub async fn discard_worktree(&self, id: Uuid) -> Result<Task> {
        self.discard_worktree_if(id, super::remote_inbox::always()).await
    }

    /// [`Manager::discard_worktree`], se `allowed` ainda deixar com a worktree já ocupada.
    pub(super) async fn discard_worktree_if(&self, id: Uuid, allowed: Allowed) -> Result<Task> {
        let manager = self.clone();
        self.with_worktree(id, move |task, wt| {
            allowed().map_err(|e| git::GitError::Invalid(e.to_string()))?;
            Ok(manager.discarded(task, wt))
        })
        .await
    }

    /// O corpo de [`Self::discard_worktree`], com a worktree já ocupada.
    pub(super) fn discarded(&self, task: &Task, mut wt: TaskWorktree) -> TaskWorktree {
        let unchanged = self.plan_merge_stamp(task).ok().flatten()
            .and_then(|key| git::unchanged(&wt, &key).ok().flatten());
        if let Some(start) = unchanged {
            git::settle_start(&mut wt);
            wt.commit = Some(start.to_string());
            wt.state = WorktreeState::Merged;
        } else {
            wt.state = WorktreeState::Discarded;
        }
        cleaned(wt)
    }

    /// Roda `action` sobre a worktree da tarefa, que fica ocupada até o resultado estar gravado. Tudo na mesma
    /// thread: se quem pediu desistir no meio, o git e a gravação terminam assim mesmo.
    pub(super) async fn with_worktree(
        &self,
        id: Uuid,
        action: impl FnOnce(&Task, TaskWorktree) -> std::result::Result<TaskWorktree, git::GitError> + Send + 'static,
    ) -> Result<Task> {
        let mgr = self.clone();
        blocking_op(move || mgr.close_with(id, None, action)).await
    }

    /// O corpo de [`Self::with_worktree`]. `pull`: o pull request mesclado que a encerra.
    pub(super) fn close_with(
        &self,
        id: Uuid,
        pull: Option<MergedPull>,
        action: impl FnOnce(&Task, TaskWorktree) -> std::result::Result<TaskWorktree, git::GitError>,
    ) -> Result<Task> {
        let (task, wt, busy) = self.claim_worktree(id)?;
        let done = match action(&task, wt) {
            Ok(wt) => self.close_worktree(task, wt, pull),
            Err(e) => Err(e.into()),
        };
        drop(busy);
        // O que chegou enquanto ela estava ocupada.
        self.deliver(id);
        self.deliver_queued(id);
        done
    }

    pub(super) fn worktree_of(&self, task: &Task) -> Result<TaskWorktree> {
        let mut task = task.clone();
        // O PR publicado antes de os commits dele serem guardados.
        task.note_pull();
        task.worktree
            .ok_or_else(|| ManagerError::Invalid("a tarefa não rodou numa worktree".into()))
    }

    /// Tarefa que já terminou, com a worktree ainda de pé, para quem a remove (mesclar, descartar).
    pub(super) fn claim_worktree(&self, id: Uuid) -> Result<(Task, TaskWorktree, Merging<'_>)> {
        let claimed = self.hold_worktree(id)?;
        // A revisão (`TaskSpec::review_of`: a automática ou a pedida por `review`) roda dentro desta worktree e não
        // abre entrega nela, então a tarefa revisada assenta com o revisor ainda trabalhando. Conferido com o
        // `Merging` já de pé, sem trava na mão: a pasta não sai debaixo da CLI dele.
        if self.inner.store.has_open_review_of(id)? {
            return Err(ManagerError::Invalid(
                "um revisor ainda roda nesta worktree; espere ele terminar ou cancele-o antes de mesclar ou descartar".into(),
            ));
        }
        self.check_no_step(id)?;
        // A worktree de uma subtarefa parte desta e é mesclada nela: sem esta, o que só existe lá ficaria sem para onde ir.
        for other in self.inner.store.tasks_with_open_worktree()? {
            let Some(based) = other.worktree.as_ref().filter(|w| other.id != id && crate::paths::is_within(&w.repo, &claimed.1.path))
            else {
                continue;
            };
            // Sem conseguir conferir, conta como trabalho pendente: descartar a de lá sempre dá. A que não mudou nada não
            // tem o que perder, mesmo que o commit de onde partiu tenha sido reescrito aqui.
            if git::contains_work(&claimed.1, based).ok().flatten().is_none() && !git::untouched(based).unwrap_or(false) {
                return Err(ManagerError::Invalid(format!(
                    "a tarefa {} tem uma worktree criada a partir desta, com mudanças por mesclar; mescle ou descarte a dela antes",
                    &other.id.simple().to_string()[..8]
                )));
            }
        }
        // Quem trabalha nesta pasta sem ser o dono: um ramo da conversa, uma subtarefa que o usuário retomou.
        // O que espera subtarefas volta a rodar nela quando as entregas chegam.
        for status in [TaskStatus::Queued, TaskStatus::Running, TaskStatus::Waiting, TaskStatus::Blocked] {
            let active = self.inner.store.tasks_with_status(status)?;
            if let Some(other) = active.iter().find(|t| t.id != id && crate::paths::is_within(t.run_dir(), &claimed.1.path)) {
                return Err(ManagerError::Invalid(format!(
                    "a tarefa {} ainda trabalha nesta worktree; espere ela parar ou cancele-a antes de mesclar ou descartar",
                    &other.id.simple().to_string()[..8]
                )));
            }
        }
        // A worktree vai embora: os processos vivos que rodam nela (ADR 0028) fecham antes, o da tarefa e os de quem a
        // revisou.
        self.close_live(id, super::live::Close::Worktree);
        self.close_live_within(&claimed.1.path);
        Ok(claimed)
    }

    /// Como [`Self::claim_worktree`], para quem ocupa a worktree e a deixa de pé (a publicação do pull request,
    /// ADR 0038): a sessão viva da tarefa continua aberta, e nenhum turno abre enquanto o `Merging` vive.
    pub(super) fn hold_worktree(&self, id: Uuid) -> Result<(Task, TaskWorktree, Merging<'_>)> {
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
    fn close_worktree(&self, mut task: Task, wt: TaskWorktree, pull: Option<MergedPull>) -> Result<Task> {
        let merged_at = (wt.state == WorktreeState::Merged).then(Utc::now);
        task.worktree = Some(TaskWorktree { delivery: None, unchanged: false, merged_at, ..wt });
        task.status = task.settled_as(task.status);
        // A tarefa foi lida antes de uma operação de git demorada: o que o usuário anotou nesse meio
        // tempo fica.
        self.inner.store.save_task_state(&mut task)?;
        // A worktree já saiu: um log que não grava não desfaz isso.
        if let Err(e) = self.log_worktree_closed(&task, pull) {
            tracing::warn!(task = %task.id, "falha ao gravar o fim da worktree no log: {e}");
        }
        if task.worktree.as_ref().is_some_and(|w| w.state == WorktreeState::Merged)
            && let Err(e) = self.accept_merged(&task) {
            tracing::warn!(task = %task.id, "merge concluído, aceite pendente: {e}");
        }
        self.publish(BusMessage::TaskUpdated(task.clone()));
        if task.worktree.as_ref().is_some_and(|w| w.cleanup_pending) {
            self.schedule_cleanup(task.id);
        }
        Ok(task)
    }

    /// O `Merging` de quem chama segura os turnos, e `claims`, quem grava com a tarefa parada (`notice_idle`).
    fn log_worktree_closed(&self, task: &Task, pull: Option<MergedPull>) -> Result<()> {
        let Some(wt) = &task.worktree else { return Ok(()) };
        let _claim = self.inner.claims.lock(task.id);
        let commit = wt.commit.clone().filter(|_| wt.state == WorktreeState::Merged && pull.is_none());
        let kind = EventKind::WorktreeClosed { state: wt.state, commit, pull };
        let event = TaskEvent { task_id: task.id, seq: self.inner.store.last_seq(task.id)? + 1, ts: Utc::now(), kind };
        self.inner.store.append_event(&event)?;
        self.publish(BusMessage::TaskEvent(event));
        Ok(())
    }

    /// Volta a tentar as limpezas de worktree que ficaram pendentes. Chamado na subida do daemon.
    pub fn resume_cleanups(&self) -> Result<()> {
        for task in self.inner.store.tasks_with_pending_cleanup()? {
            self.schedule_cleanup(task.id);
        }
        Ok(())
    }

    /// Tenta de novo remover a worktree encerrada da tarefa, com esperas cada vez maiores, até ela sair.
    fn schedule_cleanup(&self, id: Uuid) {
        let inner = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            let mut wait = CLEANUP_FIRST_WAIT;
            loop {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(CLEANUP_MAX_WAIT);
                let Some(manager) = inner.upgrade().map(|inner| Manager { inner }) else { return };
                if manager.stopping() {
                    return;
                }
                match blocking_op(move || manager.clean_worktree(id)).await {
                    Ok(()) | Err(ManagerError::NotFound(_)) => return,
                    Err(e) => tracing::debug!(task = %id, "a worktree encerrada ainda não saiu: {e}"),
                }
            }
        });
    }

    /// Remove o que sobrou da worktree encerrada da tarefa.
    fn clean_worktree(&self, id: Uuid) -> Result<()> {
        let _claim = self.inner.claims.lock(id);
        let mut task = self.get_task(id)?;
        let Some(wt) = task.worktree.as_mut().filter(|w| w.cleanup_pending) else { return Ok(()) };
        self.close_live_within(&wt.path);
        git::remove_worktree(wt)?;
        wt.cleanup_pending = false;
        self.inner.store.save_task_state(&mut task)?;
        self.publish(BusMessage::TaskUpdated(task));
        Ok(())
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        Ok(self.inner.store.list_projects()?)
    }

    /// Serviço compartilhado com as rotas de integração do daemon.
    pub fn integrations(&self) -> Arc<Integrations> {
        self.inner.integrations.clone()
    }

    /// Quem atende cada capacidade. O daemon registra os plugins com [`Providers::set_host`].
    pub fn providers(&self) -> Arc<Providers> {
        self.inner.providers.clone()
    }

    /// A configuração ou a lista dos provedores mudou: o que foi guardado deles não vale mais.
    pub fn providers_changed(&self) {
        self.inner.integrations.forget();
        self.inner.repos.clear();
    }

    /// O resumo do repositório dos projetos cujo provedor, ligado, sabe dizer.
    pub async fn repo_status(&self, force: bool) -> Result<Vec<ProjectRepoStatus>> {
        let found = self
            .inner
            .repos
            .get_coalescing(
                (),
                force,
                |statuses| statuses.is_empty() || statuses.iter().any(|repo| repo.error.is_none()),
                || async {
                    let manager = self.clone();
                    let offering: Vec<_> = self.inner.providers.with(Capability::RepoStatus).into_iter().map(|p| p.id).collect();
                    // Leia os projetos dentro do carregamento. Após clear(), a consulta antiga fica
                    // separada da entrada usada pelas próximas chamadas.
                    let repos = tokio::task::spawn_blocking(move || {
                        let mut repos = Vec::new();
                        for project in manager.projects()? {
                            match providers::detect(Path::new(&project.path)) {
                                Ok(Some(remote)) if offering.contains(&remote.provider) && manager.inner.providers.serves(&remote.provider, project.id) => repos.push((project.id, remote)),
                                Ok(_) => {}
                                Err(e) => tracing::warn!("não deu para ler o remote de {}: {e}", project.path),
                            }
                        }
                        Ok::<_, ManagerError>(repos)
                    })
                    .await
                    .map_err(anyhow::Error::from)??;
                    Ok::<_, ManagerError>(providers::pulls::status(&self.inner.providers, &repos).await)
                },
            )
            .await?;

        let manager = self.clone();
        let projects = tokio::task::spawn_blocking(move || manager.projects())
            .await
            .map_err(anyhow::Error::from)??;
        let mut found: HashMap<_, _> = found.into_iter().map(|repo| (repo.project_id, repo)).collect();
        let mut result = Vec::new();
        for project in projects {
            let Some(remote) = found.remove(&project.id) else { continue };
            let git = match self.project_git(project.id).await {
                Ok(git) => git,
                // O projeto pode ter sido removido durante a consulta.
                Err(ManagerError::ProjectNotFound(_)) => continue,
                Err(e) => {
                    tracing::warn!("não deu para ler o git de {}: {e}", project.path);
                    None
                }
            };
            result.push(ProjectRepoStatus { project, git, remote });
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
        let mut project = self.project(id)?;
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
            // O que já estava gravado passa: um preset apagado não impede de mudar o resto.
            if let Some(id) = defaults.preset_id.filter(|id| project.defaults.preset_id != Some(*id))
                && !self.presets()?.iter().any(|p| p.id == id)
            {
                return Err(ManagerError::PresetNotFound(id));
            }
            if defaults.account != project.defaults.account {
                self.check_account(defaults.account.as_deref())?;
            }
            project.defaults = defaults;
        }
        self.inner.store.update_project(&project)?;
        self.publish(BusMessage::ProjectsChanged);
        Ok(project)
    }

    /// Pausa ou retoma o projeto. Pausado, as tarefas novas do usuário esperam na fila.
    pub fn set_project_paused(&self, id: Uuid, paused: bool) -> Result<Project> {
        let mut project = self.project(id)?;
        project.paused = paused;
        self.inner.store.update_project(&project)?;
        self.publish(BusMessage::ProjectsChanged);
        if !paused {
            // As entregas não abrem turno num projeto pausado.
            self.resume_deliveries();
        }
        Ok(project)
    }

    /// Uma subtarefa comum segue o pai. A de um plano respeita a pausa do projeto do item,
    /// inclusive se a coordenadora estiver em outra worktree.
    pub(super) fn paused_for(&self, task: &Task) -> bool {
        if self.plan_paused(task) { return true; }
        if task.parent_id.is_none() {
            return self.project_for(task.origin()).map_or(true, |p| p.is_some_and(|p| p.paused));
        }
        let project = self.inner.store.read_work(|conn| {
            use crate::store::work as db;
            let Some(id) = db::execution_item_id(conn, task.id)? else { return Ok(None) };
            Ok(db::get(conn, id)?.map(|item| item.project_id))
        });
        match project {
            Ok(None) => false,
            Ok(Some(id)) => self.project(id).map_or(true, |p| p.paused),
            Err(_) => true,
        }
    }

    /// Cadastra um diretório existente. O nome padrão é o da pasta.
    pub fn add_project(&self, path: &str, name: Option<String>) -> Result<Project> {
        let dir = expand_home(path);
        if path.is_empty() || !dir.is_dir() {
            return Err(ManagerError::Invalid(format!("diretório não existe: {}", dir.display())));
        }
        self.insert_project(Uuid::new_v4(), &dir, name, None)
    }

    /// Grava o projeto de uma pasta que existe, com o id já escolhido.
    pub(super) fn insert_project(
        &self,
        id: Uuid,
        dir: &Path,
        name: Option<String>,
        origin: Option<crate::model::ProjectOrigin>,
    ) -> Result<Project> {
        let dir = crate::paths::canonicalize(dir).map_err(anyhow::Error::from)?;
        let name = name
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| dir.display().to_string());
        let project = Project {
            id,
            name,
            path: dir.display().to_string(),
            created_at: Utc::now(),
            instructions: String::new(),
            defaults: Default::default(),
            paused: false,
            connections: Vec::new(),
            skills: Vec::new(),
            check: None,
            check_command: None,
            origin,
        };
        if !self.inner.store.insert_project(&project)? {
            return Err(ManagerError::Conflict(format!(
                "o projeto {} já foi adicionado",
                project.path
            )));
        }
        self.inner.repos.clear();
        self.publish(BusMessage::ProjectsChanged);
        Ok(project)
    }

    /// Só tira o diretório da lista; as tarefas dele continuam guardadas.
    /// Remove o projeto e os serviços dele (o daemon para os que estiverem rodando).
    pub fn remove_project(&self, id: Uuid) -> Result<()> {
        let services = self.inner.store.list_services(Some(id))?;
        let shared = self.inner.store.machine_grants()?.iter().any(|grant| grant.project_id == id);
        if !self.inner.store.delete_project(id)? {
            return Err(ManagerError::ProjectNotFound(id));
        }
        self.drop_mirror(id);
        self.inner.repos.clear();
        self.drop_from_bots(None, Some(id));
        self.drop_from_schedules(super::schedules::DeletedTarget::Project(id));
        if shared {
            self.grants_changed();
        }
        self.publish(BusMessage::ProjectsChanged);
        if !services.is_empty() {
            for service in &services {
                self.service_deleted(service.id);
            }
            self.publish(BusMessage::ServicesChanged);
        }
        Ok(())
    }

    /// Pasta de um projeto cadastrado.
    pub fn project_path(&self, id: Uuid) -> Result<PathBuf> {
        Ok(PathBuf::from(self.project(id)?.path))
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

    /// Estado do git do projeto; `None` se a pasta não estiver num repositório.
    /// As branches de onde uma worktree do projeto pode partir; `None` fora de um repositório.
    pub async fn project_branches(&self, id: Uuid) -> Result<Option<Vec<crate::git::GitBranch>>> {
        let manager = self.clone();
        tokio::task::spawn_blocking(move || Ok(crate::git::branches(&manager.project_path(id)?)?))
            .await
            .map_err(anyhow::Error::from)?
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
pub(super) fn dir_size(dir: &Path, limit: usize) -> (u64, bool) {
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
