//! Projetos clonados do Git (ADR 0047): clonar, buscar do remoto e apagar a pasta. O endereço, o espelho e o
//! uso do binário `git` estão em [`crate::git_remote`].
//!
//! # Regras
//!
//! - **Duas cópias:** o espelho (`<dados>/git/<id do projeto>.git`), onde o `git` fala com a rede, e a pasta do
//!   projeto, onde os agents trabalham e só a libgit2 mexe.
//! - **Nada pela metade:** o clone acontece numa pasta temporária ao lado do destino, e só o fim dela vira o
//!   projeto. Falha e cancelamento apagam as duas. O que uma queda do daemon deixar, a varredura da subida apaga.
//! - **Buscar nunca perde trabalho:** a branch atual só avança em fast-forward, sem mudanças locais e sem tarefa
//!   na pasta; o resto fica só em `origin/*`.
//! - **Apagar arquivos só do que o agent-vision clonou**, e nunca com trabalho que não está no remoto.

use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use serde::Deserialize;
use uuid::Uuid;

use super::{Manager, ManagerError, Result, blocking_op};
use crate::git;
use crate::git_remote::{self, Source};
use crate::jobs::{Job, JobHandle, JobSpec};
use crate::model::{BusMessage, Project, ProjectOrigin, TaskStatus};
use crate::paths;

/// `kind` dos jobs e o escopo da API que os mostra.
pub const CLONE_JOB: &str = "projects.clone";
pub const FETCH_JOB: &str = "projects.fetch";
pub const CLONE_SCOPE: &str = "projects:clone";
/// Prefixo da pasta temporária de um clone em andamento.
const PARTIAL: &str = ".av-clone-";
/// Idade mínima do que a varredura da subida apaga: outro daemon pode estar clonando agora.
const STALE: Duration = Duration::from_secs(24 * 60 * 60);

pub(super) struct CloneDirs {
    projects: PathBuf,
    mirrors: PathBuf,
}

impl Default for CloneDirs {
    fn default() -> Self {
        let root = std::env::temp_dir().join(format!("agent-vision-clones-{}", Uuid::new_v4()));
        Self { projects: root.join("projects"), mirrors: root.join("git") }
    }
}

/// O pedido de clone, depois de o endereço ser conferido.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CloneOptions {
    /// Nome da pasta e do projeto; sem ele, o do repositório.
    #[serde(default)]
    pub name: Option<String>,
    /// Branch em que a pasta começa; sem ela, a padrão do repositório.
    #[serde(default)]
    pub branch: Option<String>,
    /// Baixa só os commits recentes.
    #[serde(default)]
    pub recent: bool,
    /// Pasta (que já existe) onde criar a do projeto; sem ela, a dos projetos clonados.
    #[serde(default)]
    pub into: Option<String>,
}

/// Apaga a pasta ao sair de cena, a não ser que o trabalho dela tenha terminado.
struct Discard(Option<PathBuf>);

impl Discard {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Discard {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            remove_dir(&dir);
        }
    }
}

/// Apaga a pasta inteira, sem seguir links. No Windows, os objetos do git são só leitura.
fn remove_dir(dir: &Path) {
    if let Err(e) = try_remove_dir(dir) {
        tracing::warn!("não deu para apagar {}: {e}", dir.display());
    }
}

fn try_remove_dir(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        #[cfg(windows)]
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            clear_readonly(dir);
            std::fs::remove_dir_all(dir)
        }
        other => other,
    }
}

#[cfg(windows)]
fn clear_readonly(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            clear_readonly(&entry.path());
        } else if meta.permissions().readonly() {
            let mut permissions = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            let _ = std::fs::set_permissions(entry.path(), permissions);
        }
    }
}

impl Manager {
    /// Onde nascem os projetos clonados e onde ficam os espelhos. Apaga o que uma queda deixou pela metade.
    pub fn set_clone_dirs(&self, projects: PathBuf, mirrors: PathBuf) {
        self.sweep_clones(&projects, &mirrors);
        *self.inner.clone_dirs.write().unwrap() = CloneDirs { projects, mirrors };
    }

    /// Pasta dos projetos clonados (`AV_PROJECTS`).
    pub fn clones_dir(&self) -> PathBuf {
        self.inner.clone_dirs.read().unwrap().projects.clone()
    }

    fn mirror_dir(&self, id: Uuid) -> PathBuf {
        self.inner.clone_dirs.read().unwrap().mirrors.join(format!("{id}.git"))
    }

    fn sweep_clones(&self, projects: &Path, mirrors: &Path) {
        let Ok(known) = self.projects() else { return };
        let entries = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten().collect::<Vec<_>>();
        let old = |entry: &std::fs::DirEntry| {
            entry.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age > STALE)
        };
        for entry in entries(mirrors) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".git").and_then(|id| Uuid::parse_str(id).ok());
            if id.is_some_and(|id| !known.iter().any(|p| p.id == id)) && old(&entry) {
                remove_dir(&entry.path());
            }
        }
        for entry in entries(projects) {
            if entry.file_name().to_string_lossy().starts_with(PARTIAL) && old(&entry) {
                remove_dir(&entry.path());
            }
        }
    }

    /// Clona `source` e cadastra o projeto, num job. O `result` do job traz `project_id` e `path`.
    pub fn clone_project(&self, source: Source, options: CloneOptions) -> Result<Job> {
        let text = |value: Option<String>| value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let name = text(options.name).unwrap_or_else(|| source.name.clone());
        git_remote::check_folder(&name)?;
        let branch = text(options.branch);
        if let Some(branch) = &branch {
            git_remote::check_branch(branch)?;
        }
        let parent = match text(options.into) {
            Some(into) => {
                let dir = paths::expand_home(&into);
                if !dir.is_absolute() || !dir.is_dir() {
                    return Err(ManagerError::Invalid(format!("a pasta de destino não existe: {}", dir.display())));
                }
                dir
            }
            None => {
                let dir = self.clones_dir();
                std::fs::create_dir_all(&dir).map_err(anyhow::Error::from)?;
                dir
            }
        };
        let parent = paths::canonicalize(&parent).map_err(anyhow::Error::from)?;
        let target = parent.join(&name);
        if target.symlink_metadata().is_ok() {
            return Err(ManagerError::Conflict(format!("já existe uma pasta em {}; escolha outro nome", target.display())));
        }
        let spec = JobSpec {
            scope: Some(CLONE_SCOPE.into()),
            ..JobSpec::new(CLONE_JOB, target.display().to_string()).subject(&name).cancellable()
        };
        let manager = self.clone();
        let recent = options.recent;
        Ok(self.start_job(spec, move |job| async move {
            let project = manager.run_clone(&job, source, branch, recent, name, target).await?;
            Ok(Some(serde_json::json!({ "project_id": project.id, "path": project.path })))
        }))
    }

    async fn run_clone(
        &self,
        job: &JobHandle,
        source: Source,
        branch: Option<String>,
        recent: bool,
        name: String,
        target: PathBuf,
    ) -> Result<Project> {
        let id = Uuid::new_v4();
        let mirror = self.mirror_dir(id);
        std::fs::create_dir_all(mirror.parent().expect("pasta dos espelhos")).map_err(anyhow::Error::from)?;
        let partial = target.with_file_name(format!("{PARTIAL}{id}"));
        let (keep_mirror, keep_partial) = (Discard(Some(mirror.clone())), Discard(Some(partial.clone())));

        let helper = self.inner.providers.git_helper(&source.host);
        git_remote::mirror(job, &source, branch.as_deref(), recent, &mirror, helper.as_deref()).await?;
        git_remote::checkout(job, &mirror, branch.as_deref(), &partial).await?;
        job.check_cancelled()?;

        let manager = self.clone();
        let project = blocking_op(move || {
            git::set_origin(&partial, &source.url)?;
            if target.symlink_metadata().is_ok() {
                return Err(ManagerError::Conflict(format!("já existe uma pasta em {}", target.display())));
            }
            std::fs::rename(&partial, &target).map_err(anyhow::Error::from)?;
            let origin = ProjectOrigin { url: source.url, recent, fetched_at: Utc::now() };
            manager.insert_project(id, &target, Some(name), Some(origin)).inspect_err(|_| remove_dir(&target))
        })
        .await?;
        keep_mirror.keep();
        keep_partial.keep();
        Ok(project)
    }

    /// Traz as novidades do remoto para um projeto clonado, num job. O `result` é um [`git::PullReport`].
    pub fn fetch_project(&self, id: Uuid) -> Result<Job> {
        let project = self.project(id)?;
        let origin = cloned(&project)?;
        self.start_fetch(&project, Source::parse(&origin.url)?)
    }

    fn start_fetch(&self, project: &Project, source: Source) -> Result<Job> {
        let id = project.id;
        let spec = JobSpec {
            scope: Some(CLONE_SCOPE.into()),
            ..JobSpec::new(FETCH_JOB, id.to_string()).subject(&project.name).cancellable()
        };
        let (manager, path) = (self.clone(), PathBuf::from(&project.path));
        Ok(self.start_job(spec, move |job| async move {
            let mirror = manager.mirror_dir(id);
            if !mirror.is_dir() {
                return Err(ManagerError::Invalid(
                    "a cópia que o agent-vision usa para falar com o remoto sumiu; atualize pelo git na pasta do projeto".into(),
                ));
            }
            let helper = manager.inner.providers.git_helper(&source.host);
            git_remote::refresh(&job, &source, &mirror, helper.as_deref()).await?;
            job.check_cancelled()?;
            let report = blocking_op(move || {
                let busy = manager.working_in(&path)?;
                let report = git::pull_from_mirror(&path, &mirror, busy)?;
                // Relido: o usuário pode ter mudado o projeto durante a busca.
                let mut project = manager.project(id)?;
                if let Some(origin) = &mut project.origin {
                    origin.fetched_at = Utc::now();
                }
                manager.inner.store.update_project(&project)?;
                manager.publish(BusMessage::ProjectsChanged);
                Ok(report)
            })
            .await?;
            Ok(Some(serde_json::to_value(report).map_err(anyhow::Error::from)?))
        }))
    }

    /// Se alguma tarefa trabalha direto nesta pasta (as isoladas têm a worktree delas).
    fn working_in(&self, path: &Path) -> Result<bool> {
        let running = self.inner.store.tasks_with_status(TaskStatus::Running)?;
        Ok(running.iter().any(|task| paths::is_within(task.run_dir(), &path.to_string_lossy())))
    }

    /// Confere se a pasta de um projeto pode ser apagada junto com ele (`remove_project_files`).
    pub fn check_project_files(&self, id: Uuid) -> Result<()> {
        let project = self.project(id)?;
        cloned(&project)?;
        let path = Path::new(&project.path);
        let refuse = |why: &str| {
            Err(ManagerError::Conflict(format!("a pasta não foi apagada: {why}. Resolva isso ou remova só o projeto da lista")))
        };
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(anyhow::Error::from(e).into()),
            Ok(meta) if !meta.is_dir() => return refuse("ela não é mais a pasta que foi clonada"),
            Ok(_) => {}
        }
        if self.projects()?.iter().any(|p| p.id != id && paths::is_within(&p.path, &project.path)) {
            return refuse("há outro projeto cadastrado dentro dela");
        }
        if self.working_in(path)? {
            return refuse("uma tarefa está trabalhando nela");
        }
        let open = self.inner.store.tasks_with_open_worktree()?;
        if open.iter().any(|t| t.worktree.as_ref().is_some_and(|w| paths::is_within(&w.repo, &project.path))) {
            return refuse("há worktrees de tarefas abertas");
        }
        match git::unsaved_work(path)? {
            Some(why) => refuse(why),
            None => Ok(()),
        }
    }

    /// Tira o projeto da lista e apaga a pasta que o agent-vision clonou.
    pub fn remove_project_files(&self, id: Uuid) -> Result<()> {
        self.check_project_files(id)?;
        let path = PathBuf::from(self.project(id)?.path);
        self.remove_project(id)?;
        try_remove_dir(&path)
            .map_err(|e| ManagerError::Internal(anyhow::anyhow!("o projeto saiu da lista, mas a pasta {} ficou: {e}", path.display())))
    }

    /// O espelho de um projeto que saiu da lista. Só o agent-vision o usa.
    pub(super) fn drop_mirror(&self, id: Uuid) {
        remove_dir(&self.mirror_dir(id));
    }
}

fn cloned(project: &Project) -> Result<&ProjectOrigin> {
    project.origin.as_ref().ok_or_else(|| ManagerError::Invalid("este projeto não foi clonado pelo agent-vision".into()))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::process::Command;

    use super::*;
    use crate::Store;
    use crate::git::{PullKept, PullReport};
    use crate::jobs::JobStatus;

    struct Lab {
        dir: tempfile::TempDir,
        mgr: Manager,
    }

    impl Lab {
        fn new() -> Lab {
            let dir = tempfile::tempdir().unwrap();
            let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::new()).unwrap();
            mgr.set_clone_dirs(dir.path().join("projetos"), dir.path().join("git"));
            let lab = Lab { dir, mgr };
            std::fs::create_dir(lab.remote()).unwrap();
            git(&lab.remote(), &["init", "-q", "-b", "main"]);
            for n in 1..=3 {
                lab.push(&format!("v{n}"));
            }
            lab
        }

        fn remote(&self) -> PathBuf {
            self.dir.path().join("remoto")
        }

        fn source(&self) -> Source {
            Source::local(&self.remote())
        }

        /// Um commit novo no remoto.
        fn push(&self, text: &str) {
            std::fs::write(self.remote().join("a.txt"), text).unwrap();
            git(&self.remote(), &["add", "."]);
            git(&self.remote(), &["commit", "-qm", text]);
        }

        async fn wait(&self, job: Job) -> Job {
            for _ in 0..1000 {
                let now = self.mgr.job(job.id).unwrap();
                if now.status != JobStatus::Running {
                    return now;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("o job não terminou");
        }

        async fn clone(&self, options: CloneOptions) -> Project {
            let job = self.wait(self.mgr.clone_project(self.source(), options).unwrap()).await;
            assert_eq!(job.status, JobStatus::Done, "{:?}", job.error);
            let id = job.result.unwrap()["project_id"].as_str().unwrap().parse().unwrap();
            self.mgr.project(id).unwrap()
        }

        async fn fetch(&self, project: &Project) -> PullReport {
            let job = self.wait(self.mgr.start_fetch(project, self.source()).unwrap()).await;
            assert_eq!(job.status, JobStatus::Done, "{:?}", job.error);
            serde_json::from_value(job.result.unwrap()).unwrap()
        }

        fn leftovers(&self) -> Vec<PathBuf> {
            ["projetos", "git"]
                .iter()
                .flat_map(|d| std::fs::read_dir(self.dir.path().join(d)).into_iter().flatten().flatten())
                .map(|e| e.path())
                .collect()
        }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn read(project: &Project) -> String {
        std::fs::read_to_string(Path::new(&project.path).join("a.txt")).unwrap()
    }

    #[tokio::test]
    async fn clona_cadastra_e_aponta_o_origin_para_o_remoto() {
        let lab = Lab::new();
        let project = lab.clone(CloneOptions { name: Some("meu app".into()), ..Default::default() }).await;
        let dir = Path::new(&project.path);
        assert_eq!(project.name, "meu app");
        assert!(dir.ends_with("projetos/meu app"));
        assert_eq!(read(&project), "v3");
        assert_eq!(git(dir, &["remote", "get-url", "origin"]), lab.source().url);
        assert_eq!(git(dir, &["rev-list", "--count", "HEAD"]), "3");
        assert!(!project.origin.unwrap().recent);
        assert_eq!(lab.leftovers().len(), 2, "só o projeto e o espelho dele");
    }

    #[tokio::test]
    async fn buscar_avanca_a_branch_e_traz_branches_e_tags() {
        let lab = Lab::new();
        git(&lab.remote(), &["branch", "velha"]);
        let project = lab.clone(CloneOptions::default()).await;
        let dir = Path::new(&project.path);
        assert_eq!(lab.fetch(&project).await, PullReport { branch: Some("main".into()), updated: false, kept: None, ahead: 0, behind: 0 });

        lab.push("v4");
        git(&lab.remote(), &["tag", "-a", "v4", "-m", "v4"]);
        git(&lab.remote(), &["branch", "-m", "velha", "nova"]);
        let report = lab.fetch(&project).await;
        assert!(report.updated && report.kept.is_none(), "{report:?}");
        assert_eq!(read(&project), "v4");
        assert_eq!(git(dir, &["status", "--porcelain"]), "");
        assert_eq!(git(dir, &["tag"]), "v4");
        let branches = git(dir, &["branch", "-r", "--format=%(refname:short)"]);
        assert!(branches.contains("origin/nova") && !branches.contains("origin/velha"), "{branches}");
        assert!(lab.mgr.project(project.id).unwrap().origin.unwrap().fetched_at > project.origin.unwrap().fetched_at);
    }

    #[tokio::test]
    async fn buscar_nao_toca_em_trabalho_local() {
        let lab = Lab::new();
        let project = lab.clone(CloneOptions::default()).await;
        let dir = Path::new(&project.path);
        lab.push("v4");

        std::fs::write(dir.join("a.txt"), "meu").unwrap();
        let report = lab.fetch(&project).await;
        assert_eq!((report.updated, report.kept, report.behind), (false, Some(PullKept::LocalChanges), 1));
        assert_eq!(read(&project), "meu");

        git(dir, &["commit", "-qam", "meu"]);
        let report = lab.fetch(&project).await;
        assert_eq!((report.kept, report.ahead, report.behind), (Some(PullKept::Diverged), 1, 1));
        assert_eq!(read(&project), "meu");

        git(dir, &["reset", "-q", "--hard", "HEAD~1"]);
        std::fs::write(lab.remote().join("b.txt"), "do remoto").unwrap();
        lab.push("v5");
        std::fs::write(dir.join("b.txt"), "solto").unwrap();
        let report = lab.fetch(&project).await;
        assert_eq!((report.updated, report.kept), (false, Some(PullKept::LocalChanges)), "arquivo não rastreado no caminho");
        assert_eq!((read(&project).as_str(), std::fs::read_to_string(dir.join("b.txt")).unwrap().as_str()), ("v3", "solto"));

        std::fs::remove_file(dir.join("b.txt")).unwrap();
        let mirror = lab.mgr.mirror_dir(project.id);
        assert_eq!(git::pull_from_mirror(dir, &mirror, true).unwrap().kept, Some(PullKept::Busy));
        git(dir, &["checkout", "-q", "-b", "so-minha"]);
        assert_eq!(lab.fetch(&project).await.kept, Some(PullKept::NoUpstream));
    }

    #[tokio::test]
    async fn o_historico_parcial_continua_inteiro_depois_de_buscar() {
        let lab = Lab::new();
        for n in 0..git_remote::RECENT_DEPTH {
            lab.push(&format!("c{n}"));
        }
        let project = lab.clone(CloneOptions { recent: true, ..Default::default() }).await;
        let dir = Path::new(&project.path);
        assert_eq!(git(dir, &["rev-list", "--count", "HEAD"]), git_remote::RECENT_DEPTH.to_string());
        assert_eq!(git::unsaved_work(dir).unwrap(), None);
        for n in 1..=2 {
            lab.push(&format!("novo {n}"));
            assert!(lab.fetch(&project).await.updated);
            git(dir, &["fsck", "--connectivity-only"]);
            assert_eq!(git(dir, &["rev-list", "--count", "HEAD"]), (git_remote::RECENT_DEPTH + n).to_string());
        }
        assert_eq!(git::recent_commits(dir, 100).unwrap().unwrap().len() as u32, git_remote::RECENT_DEPTH + 2);
        assert_eq!(git::unsaved_work(dir).unwrap(), None);
    }

    #[tokio::test]
    async fn falha_e_cancelamento_nao_deixam_nada() {
        let lab = Lab::new();
        let job = lab.mgr.clone_project(lab.source(), CloneOptions { branch: Some("nenhuma".into()), ..Default::default() }).unwrap();
        let job = lab.wait(job).await;
        assert_eq!(job.status, JobStatus::Failed);
        assert_eq!(job.error.as_deref(), Some("a branch pedida não existe no repositório"));

        let job = lab.mgr.clone_project(lab.source(), CloneOptions::default()).unwrap();
        lab.mgr.cancel_job(job.id).unwrap();
        assert_eq!(lab.wait(job).await.status, JobStatus::Cancelled);
        assert_eq!(lab.leftovers(), Vec::<PathBuf>::new());
        assert!(lab.mgr.projects().unwrap().is_empty());
    }

    #[tokio::test]
    async fn destino_ocupado_ou_invalido_e_recusado_antes_do_job() {
        let lab = Lab::new();
        std::fs::create_dir_all(lab.dir.path().join("projetos/origem")).unwrap();
        let refused = |options| lab.mgr.clone_project(lab.source(), options).unwrap_err();
        assert!(matches!(refused(CloneOptions::default()), ManagerError::Conflict(_)));
        for options in [
            CloneOptions { name: Some("../fora".into()), ..Default::default() },
            CloneOptions { branch: Some("--upload-pack=x".into()), ..Default::default() },
            CloneOptions { into: Some("/nao/existe".into()), ..Default::default() },
        ] {
            assert!(matches!(refused(options), ManagerError::Invalid(_)));
        }
        assert!(lab.mgr.jobs().is_empty());
    }

    #[tokio::test]
    async fn apagar_a_pasta_so_sem_trabalho_por_enviar() {
        let lab = Lab::new();
        let project = lab.clone(CloneOptions::default()).await;
        let dir = Path::new(&project.path);
        let refused = |why: &str| {
            let error = lab.mgr.remove_project_files(project.id).unwrap_err().to_string();
            assert!(error.contains(why), "{error}");
            assert!(dir.is_dir() && lab.mgr.project(project.id).is_ok());
        };
        std::fs::write(dir.join("novo.txt"), "x").unwrap();
        refused("não commitadas");
        git(dir, &["add", "."]);
        git(dir, &["stash", "-q"]);
        refused("stash");
        git(dir, &["stash", "drop", "-q"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", "meu"]);
        refused("não foram enviados");
        git(dir, &["reset", "-q", "--hard", "HEAD~1"]);
        std::fs::create_dir(dir.join("sub")).unwrap();
        let inner = lab.mgr.add_project(&dir.join("sub").to_string_lossy(), None).unwrap();
        refused("outro projeto");
        lab.mgr.remove_project(inner.id).unwrap();

        lab.mgr.remove_project_files(project.id).unwrap();
        assert!(!dir.exists());
        assert_eq!(lab.leftovers(), Vec::<PathBuf>::new());

        let own = lab.mgr.add_project(&lab.remote().to_string_lossy(), None).unwrap();
        assert!(matches!(lab.mgr.remove_project_files(own.id), Err(ManagerError::Invalid(_))));
        assert!(matches!(lab.mgr.fetch_project(own.id), Err(ManagerError::Invalid(_))));
        lab.mgr.remove_project(own.id).unwrap();
        assert!(lab.remote().is_dir());
    }
}
