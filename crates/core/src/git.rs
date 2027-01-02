//! Estado do git de um projeto, lido com libgit2.
//!
//! Não usamos o binário `git` (a exceção é o espelho do clone, em [`crate::git_remote`]): o `git status` executa comandos da configuração do repositório
//! (`core.fsmonitor`, filtros, hooks), e os agents editam essas pastas. A libgit2 só lê os dados.
//!
//! Também cuida das worktrees das tarefas isoladas (`TaskSpec.isolated`; o agent roda em `Task::run_dir()`,
//! não em `spec.cwd`): `create_worktree` (branch `av/<id>`), `review` (diff contra o commit de partida, que sai sempre de [`start_point`]),
//! `patch` (o diff como `.patch`), `merge` (commit do que estiver solto + fast-forward ou commit de merge,
//! sem sobrescrever mudanças locais do projeto) e `remove_worktree`. A worktree de uma tarefa abre por [`include::open`], que
//! esconde os arquivos copiados pelo `.worktreeinclude`. `recent_commits` liga o histórico às
//! tarefas pelo `worktree.commit`, e `file_index` lista os arquivos para o `@arquivo` do Delegar.

pub(crate) mod delivered;
pub mod graph;
pub(crate) mod include;
pub mod pack;
mod start;
pub(crate) mod triage;

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use chrono::{DateTime, TimeZone, Utc};
use git2::build::CheckoutBuilder;
use git2::{
    BranchType, Delta, Diff, DiffOptions, ErrorCode, IndexAddOption, Oid, Patch, Repository,
    Signature, StatusOptions, Tree, WorktreeAddOptions, WorktreePruneOptions,
};
use serde::{Deserialize, Serialize};

pub(crate) use start::{mark_start, settle_start, start_point};

use crate::model::{TaskWorktree, WorktreeState};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct GitInfo {
    /// Raiz do repositório (pode ficar acima da pasta do projeto).
    pub root: String,
    /// Branch atual; `None` com HEAD destacado.
    pub branch: Option<String>,
    /// Último commit; `None` num repositório sem commits.
    pub head: Option<GitCommit>,
    /// Branch remota que a atual acompanha, como `origin/main`.
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub staged: usize,
    pub unstaged: usize,
    pub untracked: usize,
    pub conflicted: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct GitCommit {
    pub id: String,
    pub short_id: String,
    pub summary: String,
    pub author: String,
    pub time: DateTime<Utc>,
}

/// Lê o estado do repositório que contém `path`. `Ok(None)` se a pasta não estiver num repositório.
pub fn inspect(path: &Path) -> anyhow::Result<Option<GitInfo>> {
    // Não sobe até a pasta pessoal: um repositório de dotfiles em `~` faria qualquer projeto
    // fora de um repositório "estar" nele.
    let home = crate::paths::home();
    inspect_within(path, home.as_deref())
}

/// Onde uma pasta está: a raiz do repositório e a branch atual (`None` com o HEAD destacado).
pub(crate) struct Place {
    pub root: String,
    pub branch: Option<String>,
    /// A pasta do git que as worktrees do mesmo repositório dividem.
    pub common: std::path::PathBuf,
}

/// Só a raiz e a branch, sem ler o estado dos arquivos. `None` fora de um repositório.
pub(crate) fn place(path: &Path) -> Option<Place> {
    let repo = Repository::open_ext(path, git2::RepositoryOpenFlags::empty(), crate::paths::home().as_deref()).ok()?;
    let head = repo.head();
    let common = crate::paths::canonicalize(repo.commondir()).unwrap_or_else(|_| repo.commondir().to_owned());
    Some(Place { root: root_of(&repo), branch: branch_of(&repo, head.as_ref().ok()), common })
}

fn root_of(repo: &Repository) -> String {
    // No Windows o git devolve `C:/a/b/`: a raiz sai com o separador do sistema, como a pasta do projeto.
    let root = crate::paths::native(repo.workdir().unwrap_or_else(|| repo.path()));
    crate::paths::trim_end(&root.to_string_lossy()).to_owned()
}

fn branch_of(repo: &Repository, head: Option<&git2::Reference<'_>>) -> Option<String> {
    match head {
        Some(head) if head.is_branch() => head.shorthand().ok().map(str::to_owned),
        Some(_) => None,
        // Sem commits, o HEAD ainda aponta para o nome da branch.
        None => repo
            .find_reference("HEAD")
            .ok()
            .and_then(|r| r.symbolic_target().ok().flatten().map(|t| t.trim_start_matches("refs/heads/").to_owned())),
    }
}

/// Como [`inspect`], mas a busca pelo repositório não entra em `ceiling` nem acima dele.
pub fn inspect_within(path: &Path, ceiling: Option<&Path>) -> anyhow::Result<Option<GitInfo>> {
    inspect_status(path, ceiling, None)
}

/// Estado e caminhos da pasta para o contexto do chat, sem montar patches.
#[derive(Default)]
pub struct ChangedPaths {
    pub entries: Vec<(char, String)>,
    pub omitted: usize,
}

pub fn context_status(path: &Path, limit: usize) -> anyhow::Result<Option<(GitInfo, ChangedPaths)>> {
    let mut paths = ChangedPaths::default();
    let info = inspect_status(path, crate::paths::home().as_deref(), Some((&mut paths, limit)))?;
    Ok(info.map(|info| (info, paths)))
}

fn inspect_status(
    path: &Path,
    ceiling: Option<&Path>,
    mut paths: Option<(&mut ChangedPaths, usize)>,
) -> anyhow::Result<Option<GitInfo>> {
    let repo = match Repository::open_ext(path, git2::RepositoryOpenFlags::empty(), ceiling) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    include::hide_included(&repo)?;
    let root = root_of(&repo);

    let head = match repo.head() {
        Ok(head) => Some(head),
        Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => None,
        Err(e) => return Err(e.into()),
    };
    let branch = branch_of(&repo, head.as_ref());
    let commit = head.as_ref().and_then(|h| h.peel_to_commit().ok());

    let (mut upstream, mut ahead, mut behind) = (None, 0, 0);
    if let (Some(name), Some(commit)) = (&branch, &commit)
        && let Ok(local) = repo.find_branch(name, BranchType::Local)
        && let Ok(remote) = local.upstream()
    {
        upstream = remote.name().ok().map(str::to_owned);
        if let Some(target) = remote.get().target() {
            (ahead, behind) = repo.graph_ahead_behind(commit.id(), target)?;
        }
    }

    let mut info = GitInfo {
        root,
        branch,
        head: commit.map(|c| GitCommit {
            id: c.id().to_string(),
            short_id: c.as_object().short_id().ok().and_then(|b| b.as_str().ok().map(str::to_owned))
                .unwrap_or_else(|| c.id().to_string()[..7].to_owned()),
            summary: c.summary().ok().flatten().unwrap_or_default().to_owned(),
            author: c.author().name().unwrap_or_default().to_owned(),
            time: Utc.timestamp_opt(c.time().seconds(), 0).single().unwrap_or_default(),
        }),
        upstream,
        ahead,
        behind,
        staged: 0,
        unstaged: 0,
        untracked: 0,
        conflicted: 0,
    };

    if !repo.is_bare() {
        let mut prefix = String::new();
        if paths.is_some() {
            let root = crate::paths::canonicalize(repo.workdir().ok_or_else(|| anyhow::anyhow!("sem pasta de trabalho"))?)?;
            prefix = crate::paths::to_slash(crate::paths::canonicalize(path)?.strip_prefix(root)?);
            if !prefix.is_empty() {
                prefix.push('/');
            }
        }
        let sparse = Sparse::new(&repo);
        let mut options = status_options();
        options
            .include_untracked(true)
            .recurse_untracked_dirs(paths.is_some())
            .exclude_submodules(true)
            .include_ignored(false);
        for entry in repo.statuses(Some(&mut options))?.iter() {
            let s = sparse.status(&entry);
            if s.is_empty() {
                continue;
            }
            if let Some((changes, limit)) = paths.as_mut() {
                let name = String::from_utf8_lossy(entry.path_bytes());
                let Some(relative) = name.strip_prefix(&prefix) else { continue };
                if changes.entries.len() < *limit {
                    let mark = if s.is_conflicted() {
                        'U'
                    } else if s.is_wt_deleted() || s.is_index_deleted() {
                        'D'
                    } else if s.is_wt_new() || s.is_index_new() {
                        'A'
                    } else {
                        'M'
                    };
                    changes.entries.push((mark, relative.to_owned()));
                } else {
                    changes.omitted += 1;
                }
            }
            if s.is_conflicted() {
                info.conflicted += 1;
                continue;
            }
            if s.is_wt_new() {
                info.untracked += 1;
                continue;
            }
            if s.intersects(
                git2::Status::INDEX_NEW
                    | git2::Status::INDEX_MODIFIED
                    | git2::Status::INDEX_DELETED
                    | git2::Status::INDEX_RENAMED
                    | git2::Status::INDEX_TYPECHANGE,
            ) {
                info.staged += 1;
            }
            if s.intersects(
                git2::Status::WT_MODIFIED
                    | git2::Status::WT_DELETED
                    | git2::Status::WT_RENAMED
                    | git2::Status::WT_TYPECHANGE,
            ) {
                info.unstaged += 1;
            }
        }
    }
    Ok(Some(info))
}

/// Falha de uma operação de worktree. `Invalid` e `Conflict` são situações do repositório que o
/// usuário resolve; o resto é erro interno.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Conflict(String),
    /// A branch da tarefa não parte mais do commit em que a worktree nasceu, e o repositório não diz de qual ([`start_point`]).
    #[error(
        "a branch da tarefa não parte mais do commit em que a worktree nasceu, e não deu para saber de qual ela parte agora. \
         Com a worktree aberta, peça ao agent para rodar `git rebase --force-rebase <branch do projeto>`"
    )]
    StartUnknown,
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl From<git2::Error> for GitError {
    fn from(e: git2::Error) -> Self {
        GitError::Other(e.into())
    }
}

impl From<std::io::Error> for GitError {
    fn from(e: std::io::Error) -> Self {
        GitError::Other(e.into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct FileDiff {
    pub path: String,
    /// Caminho anterior, quando o arquivo foi renomeado.
    pub old_path: Option<String>,
    pub change: FileChange,
    pub additions: usize,
    pub deletions: usize,
    pub binary: bool,
    /// O patch passou de `MAX_PATCH` e foi cortado.
    pub truncated: bool,
    /// Diff unificado do arquivo; vazio para binários.
    pub patch: String,
}

/// O que a tarefa mudou em relação ao commit de onde partiu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskReview {
    pub files: Vec<FileDiff>,
    /// Arquivos além de `MAX_FILES`, que ficaram de fora.
    pub omitted: usize,
    pub additions: usize,
    pub deletions: usize,
    /// Branch atual do projeto, que recebe o merge; `None` com HEAD destacado.
    pub target_branch: Option<String>,
}

/// O que aconteceria se a worktree de uma tarefa fosse mesclada agora ([`merge_check`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct MergeCheck {
    /// Arquivos alterados, relativos à raiz do repositório (até `MAX_FILES`).
    pub paths: Vec<String>,
    /// Quantos são ao todo.
    pub files: usize,
    pub additions: usize,
    pub deletions: usize,
    /// Branch que recebe o merge; `None` com HEAD destacado.
    pub target_branch: Option<String>,
    /// Arquivos em conflito com a branch de destino.
    pub conflicts: Vec<String>,
    /// Arquivos com mudança local no projeto que o merge sobrescreveria.
    pub local_changes: Vec<String>,
}

const MAX_FILES: usize = 300;
const MAX_PATCH: usize = 256 * 1024;

/// Se dá para criar uma worktree a partir de `cwd`, sem criar nada.
pub fn check_worktree(cwd: &Path) -> Result<(), GitError> {
    check_worktree_from(cwd, None)
}

/// Como [`check_worktree`], para uma worktree que parte de `base`: uma branch ou um commit, pelo SHA inteiro.
pub fn check_worktree_from(cwd: &Path, base: Option<&str>) -> Result<(), GitError> {
    if let Some(base) = base {
        return base_commit(&repository(cwd)?.0, base).map(drop);
    }
    let (repo, _) = repository(cwd)?;
    head_commit(&repo).map(drop)
}

/// O repositório de `cwd` e a pasta de trabalho dele.
fn repository(cwd: &Path) -> Result<(Repository, std::path::PathBuf), GitError> {
    let repo = match Repository::discover(cwd) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => {
            return Err(GitError::Invalid(format!(
                "{} não está num repositório git; não dá para isolar a tarefa numa worktree",
                cwd.display()
            )));
        }
        Err(e) => return Err(e.into()),
    };
    let root = repo.workdir().ok_or_else(|| GitError::Invalid("o repositório não tem pasta de trabalho".into()))?;
    let root = crate::paths::canonicalize(root)?;
    Ok((repo, root))
}

/// O commit em que a pasta está.
pub fn head_sha(path: &Path) -> Option<String> {
    let repo = Repository::open(path).ok()?;
    head_commit(&repo).ok().map(|commit| commit.id().to_string())
}

fn head_commit(repo: &Repository) -> Result<git2::Commit<'_>, GitError> {
    repo.head().and_then(|h| h.peel_to_commit()).map_err(|_| {
        GitError::Invalid("o repositório ainda não tem commits; não há de onde criar a worktree".into())
    })
}

/// Uma branch de onde uma worktree pode partir ([`branches`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct GitBranch {
    /// Como se pede em `TaskSpec.base_branch`: `main`, ou `origin/x` se ela só existe no remoto.
    pub name: String,
    pub remote: bool,
    /// Quando foi o último commit dela.
    pub time: DateTime<Utc>,
}

/// Quantas branches [`branches`] devolve, das que mudaram por último.
const MAX_BRANCHES: usize = 300;

/// As branches do repositório de `path`, da que mudou por último para a mais antiga. Ficam de fora as das tarefas (`av/`) e a
/// remota que já tem uma local com o mesmo nome. `None` fora de um repositório.
pub fn branches(path: &Path) -> anyhow::Result<Option<Vec<GitBranch>>> {
    let Ok((repo, _)) = repository(path) else { return Ok(None) };
    let mut found = Vec::new();
    let mut local = HashSet::new();
    for (branch, kind) in repo.branches(Some(BranchType::Local))?.chain(repo.branches(Some(BranchType::Remote))?).flatten() {
        // Fora do UTF-8 não dá para pedir pelo nome.
        let Some(name) = branch.name().ok().map(str::to_owned) else { continue };
        let remote = kind == BranchType::Remote;
        let short = if remote { without_remote(&repo, &name) } else { name.clone() };
        if short.starts_with("av/") || remote && (short == "HEAD" || local.contains(&short)) {
            continue;
        }
        let Ok(commit) = branch.get().peel_to_commit() else { continue };
        let Some(time) = DateTime::from_timestamp(commit.time().seconds(), 0) else { continue };
        if !remote {
            local.insert(name.clone());
        }
        found.push(GitBranch { name, remote, time });
    }
    found.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.name.cmp(&b.name)));
    found.truncate(MAX_BRANCHES);
    Ok(Some(found))
}

/// `origin/x` sem o nome do remoto, que pode ter barras.
fn without_remote(repo: &Repository, name: &str) -> String {
    let remotes = repo.remotes().ok();
    let known = remotes.iter().flat_map(|list| list.iter()).filter_map(|remote| remote.ok())
        .filter_map(|remote| name.strip_prefix(remote)?.strip_prefix('/')).min_by_key(|rest| rest.len());
    known.or_else(|| name.split_once('/').map(|(_, rest)| rest)).unwrap_or(name).to_owned()
}

/// `text` é um SHA inteiro. Abreviado não vale: ele pode passar a ser de outro commit.
pub fn is_full_sha(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// O último commit da branch `name` e o nome local dela, para onde o trabalho volta. A local vale antes da remota. Com o SHA inteiro de um
/// commit, é ele, e o trabalho volta para a branch aberta na pasta, como sem base nenhuma.
fn base_commit<'r>(repo: &'r Repository, name: &str) -> Result<(git2::Commit<'r>, Option<String>), GitError> {
    if is_full_sha(name) {
        let missing = |_| GitError::Invalid(format!("o commit {name} não existe neste repositório; envie-o para cá ou escolha outro"));
        return Ok((Oid::from_str(name).and_then(|oid| repo.find_commit(oid)).map_err(missing)?, None));
    }
    if let Ok(branch) = repo.find_branch(name, BranchType::Local) {
        return Ok((branch.get().peel_to_commit()?, Some(name.to_owned())));
    }
    let branch = repo.find_branch(name, BranchType::Remote)
        .map_err(|_| GitError::Invalid(format!("a branch {name} não existe neste repositório; escolha outra para a worktree")))?;
    Ok((branch.get().peel_to_commit()?, Some(without_remote(repo, name))))
}

/// Cria a branch `av/<id>` no HEAD do repositório de `cwd` e a worktree `av-<id>` dela em `dest`.
/// Mudanças sem commit na pasta do projeto não vão junto.
pub fn create_worktree(cwd: &Path, dest: &Path, id: &str) -> Result<TaskWorktree, GitError> {
    create_worktree_from(cwd, dest, id, None)
}

/// Como [`create_worktree`], a partir de `base`, sem mexer na branch que a pasta do projeto tem aberta: outra branch ou um commit, pelo SHA
/// inteiro.
pub fn create_worktree_from(cwd: &Path, dest: &Path, id: &str, base: Option<&str>) -> Result<TaskWorktree, GitError> {
    let name = format!("av-{id}");
    let (repo, root) = repository(cwd)?;
    let (head, target) = match base {
        Some(base) => base_commit(&repo, base)?,
        None => (head_commit(&repo)?, None),
    };

    let branch_name = format!("av/{id}");
    let branch = repo.branch(&branch_name, &head, false)?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = WorktreeAddOptions::new();
    options.reference(Some(branch.get()));
    if let Err(e) = repo.worktree(&name, dest, Some(&options)) {
        let _ = repo.find_branch(&branch_name, BranchType::Local).and_then(|mut b| b.delete());
        return Err(e.into());
    }

    let dest = crate::paths::canonicalize(dest)?;
    let dir = match cwd.strip_prefix(&root) {
        Ok(rel) if !rel.as_os_str().is_empty() => dest.join(rel),
        _ => dest.to_owned(),
    };
    Ok(TaskWorktree {
        repo: root.display().to_string(),
        name,
        path: dest.display().to_string(),
        dir: dir.display().to_string(),
        branch: branch_name,
        target,
        base: head.id().to_string(),
        start: None,
        start_unknown: false,
        trail: Vec::new(),
        published: Vec::new(),
        commit: None,
        merged_at: None,
        turn_base_tree: None,
        state: WorktreeState::Active,
        cleanup_pending: false,
        delivery: None,
        unchanged: false,
    })
}

/// Opções de status que só leem. Sem isto, a libgit2 regrava o índice do repositório ao conferir a pasta e
/// disputa a trava dele com o git do agent ou do usuário.
fn status_options() -> StatusOptions {
    let mut options = StatusOptions::new();
    options.update_index(false);
    options
}

/// Os arquivos que um sparse checkout deixa fora da pasta (`skip-worktree` no índice). A libgit2 não olha a marca e os dá por
/// apagados.
pub(crate) struct Sparse<'r> {
    repo: &'r Repository,
    /// Só lido quando algum arquivo falta na pasta.
    paths: OnceCell<HashSet<Vec<u8>>>,
}

impl<'r> Sparse<'r> {
    /// `GIT_INDEX_ENTRY_SKIP_WORKTREE`.
    pub(crate) const SKIP_WORKTREE: u16 = 1 << 14;

    pub(crate) fn new(repo: &'r Repository) -> Self {
        Self { repo, paths: OnceCell::new() }
    }

    fn skips(&self, path: &[u8]) -> bool {
        let read = || -> Result<HashSet<Vec<u8>>, git2::Error> {
            Ok(self.repo.index()?.iter().filter(|entry| entry.flags_extended & Self::SKIP_WORKTREE != 0).map(|entry| entry.path).collect())
        };
        self.paths.get_or_init(|| read().unwrap_or_default()).contains(path)
    }

    /// A falta de `delta` é só do sparse checkout.
    pub(crate) fn hides(&self, delta: &git2::DiffDelta<'_>) -> bool {
        delta.status() == Delta::Deleted && delta.old_file().path_bytes().is_some_and(|path| self.skips(path))
    }

    /// O estado de `entry` sem a falta que é só do sparse checkout; vazio se não sobra nada.
    fn status(&self, entry: &git2::StatusEntry<'_>) -> git2::Status {
        let status = entry.status();
        if status.contains(git2::Status::WT_DELETED) && self.skips(entry.path_bytes()) {
            return status.difference(git2::Status::WT_DELETED);
        }
        status
    }
}

/// As entradas do índice que o sparse checkout deixa fora da pasta.
fn outside_sparse(index: &git2::Index) -> Vec<git2::IndexEntry> {
    index.iter().filter(|entry| entry.flags_extended & Sparse::SKIP_WORKTREE != 0).collect()
}

/// Devolve ao índice o que o `update_all` tirou só por estar fora do sparse checkout: falta na pasta sem ter sido apagado.
fn keep_outside(repo: &Repository, index: &mut git2::Index, outside: Vec<git2::IndexEntry>) -> Result<(), git2::Error> {
    let root = repo.workdir().unwrap_or(Path::new(""));
    for entry in outside {
        if root.join(&*String::from_utf8_lossy(&entry.path)).symlink_metadata().is_err() {
            index.add(&entry)?;
        }
    }
    Ok(())
}

/// A pasta de `repo` tem alguma mudança das que `options` procura.
fn has_changes(repo: &Repository, options: &mut StatusOptions) -> Result<bool, git2::Error> {
    let sparse = Sparse::new(repo);
    let statuses = repo.statuses(Some(options))?;
    Ok(statuses.iter().any(|entry| !sparse.status(&entry).is_empty()))
}

/// Opções de diff que só leem, pelo mesmo motivo de [`status_options`].
pub(crate) fn diff_options() -> DiffOptions {
    let mut options = DiffOptions::new();
    options.update_index(false);
    options
}

/// Opções de diff que trazem os arquivos novos (com o conteúdo) e as pastas novas inteiras.
fn untracked_options() -> DiffOptions {
    let mut options = diff_options();
    options.include_untracked(true).recurse_untracked_dirs(true).show_untracked_content(true);
    options
}

/// Branch em que o HEAD de `repo` está; `None` com o HEAD solto ou sem commits.
fn branch_name(repo: &Repository) -> Option<String> {
    repo.head().ok().filter(|h| h.is_branch()).and_then(|h| h.shorthand().ok().map(str::to_owned))
}

/// Diff da tarefa conforme o estado da worktree, entregue a `use_diff`: ativa, do commit de partida
/// até a pasta (com arquivos novos e mudanças sem commit); mesclada, até o commit mesclado, no
/// repositório de origem (`source`, aberto aqui se não vier).
fn task_diff<T>(
    wt: &TaskWorktree,
    source: Option<&Repository>,
    use_diff: impl FnOnce(git2::Diff<'_>, &dyn Fn(&git2::DiffDelta<'_>) -> bool) -> Result<T, GitError>,
) -> Result<T, GitError> {
    let base = start_point(wt)?;
    match wt.state {
        WorktreeState::Active => {
            let repo = include::open_from(&wt.path, base)?;
            let tree = repo.find_commit(base)?.tree()?;
            let sparse = Sparse::new(&repo);
            use_diff(repo.diff_tree_to_workdir_with_index(Some(&tree), Some(&mut untracked_options()))?, &|delta| {
                sparse.hides(delta)
            })
        }
        WorktreeState::Merged => {
            let commit = wt.commit.as_deref().ok_or_else(|| {
                GitError::Invalid("a tarefa foi mesclada sem registrar o commit".into())
            })?;
            let opened;
            let source = match source {
                Some(source) => source,
                None => {
                    opened = Repository::open(&wt.repo)?;
                    &opened
                }
            };
            let old = source.find_commit(base)?.tree()?;
            let new = source.find_commit(Oid::from_str(commit)?)?.tree()?;
            use_diff(source.diff_tree_to_tree(Some(&old), Some(&new), None)?, &|_| false)
        }
        WorktreeState::Discarded => Err(GitError::Invalid(
            "as mudanças desta tarefa foram descartadas".into(),
        )),
    }
}

pub(crate) fn contains_commit(path: &str, commit: &str) -> Result<bool, GitError> {
    let repo = Repository::open(path)?;
    let head = repo.head()?.peel_to_commit()?.id();
    let id = Oid::from_str(commit)?;
    Ok(head == id || repo.graph_descendant_of(head, id)?)
}

/// O assunto do commit da tarefa, quando ela fez um só desde `start`. Um merge não conta: o assunto dele não descreve a
/// mudança.
pub(crate) fn only_commit_subject(path: &str, start: Oid) -> Result<Option<String>, GitError> {
    let repo = Repository::open(path)?;
    let mut walk = repo.revwalk()?;
    walk.push_head()?;
    walk.hide(start)?;
    let commits = walk.take(2).collect::<Result<Vec<_>, _>>()?;
    let [only] = commits.as_slice() else { return Ok(None) };
    let commit = repo.find_commit(*only)?;
    Ok((commit.parent_count() == 1).then(|| commit.summary().ok().flatten().map(str::to_owned)).flatten())
}

/// Diff entre o commit de partida e o estado atual da worktree (com arquivos novos e mudanças
/// sem commit). Depois do merge, compara com o commit mesclado.
pub fn review(wt: &TaskWorktree) -> Result<TaskReview, GitError> {
    let source = Repository::open(&wt.repo)?;
    let target_branch = target_name(&source, wt);
    task_diff(wt, Some(&source), |diff, skip| summarize_except(diff, target_branch, skip))
}

/// Fotografa o estado atual da worktree (incluindo edições sem commit e arquivos novos) numa árvore anônima no
/// ODB do git, sem mexer no índice nem no HEAD. Serve como base para o diff do próximo turno.
pub fn snapshot_tree(wt: &TaskWorktree) -> Result<String, GitError> {
    let start = start_point(wt).or_else(|_| Oid::from_str(&wt.base))?;
    Ok(current_tree(&include::open_from(&wt.path, start)?, start)?.to_string())
}

/// Árvore com o conteúdo atual da pasta de `repo` (arquivos novos inclusive), montada num índice só em memória. Um
/// repositório dentro da pasta entra como o commit em que está, como num submódulo. `start`: o commit de onde a tarefa parte.
fn current_tree(repo: &Repository, start: Oid) -> Result<Oid, GitError> {
    let mut index = repo.index()?;
    let outside = outside_sparse(&index);
    if index.has_conflicts() {
        // Um merge pela metade não vira árvore: vale o que está na pasta.
        include::read_head(repo, &mut index, start)?;
    }
    let nested = nested_repositories(repo)?;
    index.add_all(["*"], IndexAddOption::DEFAULT, Some(&mut |path: &Path, _: &[u8]| {
        i32::from(nested.iter().any(|dir| path == Path::new(dir)))
    }))?;
    index.update_all(["*"], None)?;
    keep_outside(repo, &mut index, outside)?;
    for dir in &nested {
        let head = Repository::open(repo.workdir().unwrap_or(Path::new("")).join(dir))
            .and_then(|inner| Ok(inner.head()?.peel_to_commit()?.id()));
        // Sem commits (ou ilegível): um id qualquer, só para a pasta aparecer.
        let id = head.or_else(|_| Oid::hash_object(git2::ObjectType::Blob, b""))?;
        index.add(&git2::IndexEntry {
            ctime: git2::IndexTime::new(0, 0),
            mtime: git2::IndexTime::new(0, 0),
            dev: 0,
            ino: 0,
            mode: 0o160000,
            uid: 0,
            gid: 0,
            file_size: 0,
            id,
            flags: 0,
            flags_extended: 0,
            path: dir.trim_end_matches('/').as_bytes().to_vec(),
        })?;
    }
    Ok(index.write_tree()?)
}

/// Repositórios git criados dentro da pasta de `repo` sem serem submódulos dele, com a barra no fim.
fn nested_repositories(repo: &Repository) -> Result<Vec<String>, GitError> {
    let root = repo.workdir().unwrap_or(Path::new(""));
    let mut options = status_options();
    options.include_untracked(true).recurse_untracked_dirs(true).include_ignored(false).no_refresh(true);
    Ok(repo
        .statuses(Some(&mut options))?
        .iter()
        .filter_map(|status| status.path().ok().map(str::to_owned))
        // Com as pastas novas abertas arquivo a arquivo, só um repositório ainda aparece como pasta.
        .filter(|path| path.ends_with('/') && root.join(path).join(".git").exists())
        .collect())
}

/// Índice de `repo` com tudo o que está solto na pasta, ainda só em memória. O git não guarda o conteúdo de um
/// repositório dentro de outro: recusa, dizendo onde ele está.
fn stage_all(repo: &Repository) -> Result<git2::Index, GitError> {
    let nested = nested_repositories(repo)?;
    if !nested.is_empty() {
        return Err(GitError::Invalid(format!(
            "há um repositório git dentro da worktree da tarefa: {}. Apague a pasta .git dele para levar os arquivos, ou ponha a pasta no .gitignore para deixá-la de fora",
            nested.join(", ")
        )));
    }
    let mut index = repo.index()?;
    let outside = outside_sparse(&index);
    index.add_all(["*"], IndexAddOption::DEFAULT, None)?;
    // `add_all` não tira do índice o que foi apagado da pasta.
    index.update_all(["*"], None)?;
    keep_outside(repo, &mut index, outside)?;
    Ok(index)
}

/// Diff entre a árvore fotografada no início do último turno e o estado atual da worktree. Se a branch passou a partir
/// de outro commit no meio do turno, a foto vai antes para a base nova, senão o que mudou entre as bases apareceria como
/// trabalho do turno.
pub fn review_since(wt: &TaskWorktree, tree_oid: &str) -> Result<TaskReview, GitError> {
    let source = Repository::open(&wt.repo)?;
    let target_branch = target_name(&source, wt);
    let start = start_point(wt)?;
    let before = Oid::from_str(wt.start.as_deref().unwrap_or(&wt.base))?;
    let repo = include::open_from(&wt.path, start)?;
    // Árvore contra árvore: um arquivo novo que já estava na foto não está no índice, e a comparação com a pasta o
    // daria como apagado. A árvore atual fica só na memória.
    let odb = repo.odb()?;
    let _memory = odb.add_new_mempack_backend(1000)?;
    let mut tree = repo.find_tree(Oid::from_str(tree_oid)?)?;
    if start != before {
        let (old, new) = (repo.find_commit(before)?.tree()?, repo.find_commit(start)?.tree()?);
        // Onde os dois lados mexeram, foi neste turno que a tarefa resolveu a diferença: a base nova vale como o antes.
        let mut options = git2::MergeOptions::new();
        options.file_favor(git2::FileFavor::Theirs);
        let mut moved = repo.merge_trees(&old, &tree, &new, Some(&options))?;
        // Um lado apagou o que o outro mudou: também aqui vale a base nova.
        let conflicts: Vec<_> = moved.conflicts()?.filter_map(|c| c.ok()).collect();
        for conflict in conflicts {
            let sides = [&conflict.ancestor, &conflict.our, &conflict.their].into_iter().flatten();
            for path in sides.map(|entry| &entry.path).collect::<std::collections::BTreeSet<_>>() {
                moved.conflict_remove(Path::new(&*String::from_utf8_lossy(path)))?;
            }
            if let Some(mut entry) = conflict.their {
                // Os bits 12 e 13 são o estágio do conflito; zero é o arquivo resolvido.
                entry.flags &= !0x3000;
                moved.add(&entry)?;
            }
        }
        tree = repo.find_tree(moved.write_tree_to(&repo)?)?;
    }
    let now = repo.find_tree(current_tree(&repo, start)?)?;
    summarize(repo.diff_tree_to_tree(Some(&tree), Some(&now), None)?, target_branch)
}

/// O diff inteiro da tarefa em formato unificado (`git apply`), sem cortes: para baixar ou aplicar
/// noutro lugar. Em bytes, porque o arquivo pode não ser UTF-8, e o patch só aplica com o conteúdo original.
/// Arquivos binários aparecem só com o cabeçalho.
pub fn patch(wt: &TaskWorktree) -> Result<Vec<u8>, GitError> {
    let mut out = Vec::new();
    task_diff(wt, None, |diff, skip| {
        diff.print(git2::DiffFormat::Patch, |delta, _, line| {
            if skip(&delta) {
                return true;
            }
            if matches!(line.origin(), '+' | '-' | ' ') {
                out.push(line.origin() as u8);
            }
            out.extend_from_slice(line.content());
            true
        })?;
        Ok(())
    })?;
    Ok(out)
}

/// Mudanças da pasta do projeto em relação ao HEAD (índice, pasta e arquivos novos), com caminhos
/// relativos a `path`. `None` se a pasta não estiver num repositório git.
pub fn working_changes(path: &Path) -> Result<Option<TaskReview>, GitError> {
    let repo = match Repository::discover(path) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    include::hide_included(&repo)?;
    let Some(workdir) = repo.workdir() else {
        return Ok(None);
    };
    let prefix = path
        .canonicalize()?
        .strip_prefix(workdir.canonicalize()?)
        .map(crate::paths::to_slash)
        .unwrap_or_default();
    let target_branch = branch_name(&repo);
    // Repositório sem commits: tudo aparece como novo.
    let tree = repo.head().and_then(|h| h.peel_to_tree()).ok();
    let mut options = untracked_options();
    if !prefix.is_empty() {
        options.pathspec(format!("{prefix}/"))?.disable_pathspec_match(true);
    }
    let diff = repo.diff_tree_to_workdir_with_index(tree.as_ref(), Some(&mut options))?;
    let sparse = Sparse::new(&repo);
    let mut review = summarize_except(diff, target_branch, |delta| sparse.hides(delta))?;
    if !prefix.is_empty() {
        let strip = |p: &mut String| {
            if let Some(rest) = p.strip_prefix(&format!("{prefix}/")) {
                *p = rest.to_owned();
            }
        };
        for file in &mut review.files {
            strip(&mut file.path);
            if let Some(old) = &mut file.old_path {
                strip(old);
            }
        }
    }
    Ok(Some(review))
}

/// Conteúdo de `rel` (relativo a `dir`) no commit `commit`, ou no HEAD se `None`. `None` quando o
/// arquivo não existia lá. Só texto UTF-8 de até 256 KiB, como o editor de arquivos.
pub fn base_text(dir: &Path, commit: Option<&str>, rel: &str) -> Result<Option<String>, GitError> {
    let rel_path = Path::new(rel);
    if rel.is_empty() || !rel_path.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return Err(GitError::Invalid("caminho de arquivo inválido".into()));
    }
    let repo = match Repository::discover(dir) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let Some(workdir) = repo.workdir() else {
        return Ok(None);
    };
    let prefix = dir
        .canonicalize()?
        .strip_prefix(workdir.canonicalize()?)
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let tree = match commit {
        Some(id) => repo.find_commit(Oid::from_str(id)?)?.tree()?,
        None => match repo.head().and_then(|h| h.peel_to_tree()) {
            Ok(tree) => tree,
            Err(_) => return Ok(None),
        },
    };
    let entry = match tree.get_path(&prefix.join(rel_path)) {
        Ok(entry) => entry,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let blob = entry
        .to_object(&repo)?
        .into_blob()
        .map_err(|_| GitError::Invalid("o caminho não é um arquivo".into()))?;
    if blob.is_binary() || blob.size() > 256 * 1024 {
        return Err(GitError::Invalid("apenas arquivos de texto UTF-8 de até 256 KiB podem ser abertos".into()));
    }
    String::from_utf8(blob.content().to_vec())
        .map(Some)
        .map_err(|_| GitError::Invalid("apenas arquivos de texto UTF-8 de até 256 KiB podem ser abertos".into()))
}

fn summarize(diff: Diff<'_>, target_branch: Option<String>) -> Result<TaskReview, GitError> {
    summarize_except(diff, target_branch, |_| false)
}

/// Como [`summarize`], sem os arquivos que `skip` aceita.
fn summarize_except(
    mut diff: Diff<'_>,
    target_branch: Option<String>,
    skip: impl Fn(&git2::DiffDelta<'_>) -> bool,
) -> Result<TaskReview, GitError> {
    diff.find_similar(None)?;
    let shown: Vec<usize> = (0..diff.deltas().len()).filter(|index| diff.get_delta(*index).is_some_and(|delta| !skip(&delta))).collect();
    let mut review = TaskReview {
        files: Vec::new(),
        omitted: shown.len().saturating_sub(MAX_FILES),
        additions: 0,
        deletions: 0,
        target_branch,
    };
    for index in shown.into_iter().take(MAX_FILES) {
        let delta = diff.get_delta(index).expect("índice dentro do diff");
        let path_of = |file: git2::DiffFile<'_>| file.path().map(|p| p.to_string_lossy().into_owned());
        let change = match delta.status() {
            Delta::Added | Delta::Untracked | Delta::Copied => FileChange::Added,
            Delta::Deleted => FileChange::Deleted,
            Delta::Renamed => FileChange::Renamed,
            _ => FileChange::Modified,
        };
        let new_path = path_of(delta.new_file());
        let old_path = path_of(delta.old_file());
        let mut file = FileDiff {
            path: new_path.clone().or_else(|| old_path.clone()).unwrap_or_default(),
            old_path: old_path.filter(|old| change == FileChange::Renamed && Some(old) != new_path.as_ref()),
            change,
            additions: 0,
            deletions: 0,
            binary: delta.flags().is_binary(),
            truncated: false,
            patch: String::new(),
        };
        if let Some(mut patch) = Patch::from_diff(&diff, index)? {
            let (_, additions, deletions) = patch.line_stats()?;
            file.additions = additions;
            file.deletions = deletions;
            file.binary = patch.delta().flags().is_binary();
            if !file.binary {
                let text = patch.to_buf()?;
                let mut text = String::from_utf8_lossy(&text).into_owned();
                if text.len() > MAX_PATCH {
                    let mut cut = MAX_PATCH;
                    while !text.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    text.truncate(cut);
                    file.truncated = true;
                }
                file.patch = text;
            }
        }
        review.additions += file.additions;
        review.deletions += file.deletions;
        review.files.push(file);
    }
    Ok(review)
}

/// Identidade da árvore que seria integrada, sem escrever no índice nem no banco do projeto.
pub(crate) fn snapshot(path: &str) -> Result<String, GitError> {
    let repo = include::open(path)?;
    let odb = repo.odb()?;
    let _memory = odb.add_new_mempack_backend(1000)?;
    if repo.index()?.has_conflicts() { return Err(GitError::Conflict("há conflitos na worktree".into())); }
    let mut index = stage_all(&repo)?;
    Ok(format!("{}:{}", head_commit(&repo)?.id(), index.write_tree()?))
}

/// Os arquivos em conflito de `index`, sem repetir.
fn conflict_paths(index: &git2::Index) -> Result<Vec<String>, GitError> {
    let mut paths: Vec<String> = index
        .conflicts()?
        .filter_map(|c| c.ok())
        .filter_map(|c| c.our.or(c.their).or(c.ancestor))
        .map(|entry| String::from_utf8_lossy(&entry.path).into_owned())
        .collect();
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// Recusa o que o agent deixou pela metade na pasta. O `add_all` daria o conflito por resolvido, com as marcas dele no arquivo, e no
/// meio de um rebase o HEAD ainda não tem todos os commits da tarefa.
fn check_finished(repo: &Repository) -> Result<(), GitError> {
    use git2::RepositoryState as State;
    let paths = conflict_paths(&repo.index()?)?;
    if !paths.is_empty() {
        return Err(GitError::Conflict(format!(
            "há conflitos não resolvidos na worktree da tarefa: {}. Continue a tarefa pedindo ao agent para resolvê-los",
            paths.join(", ")
        )));
    }
    if matches!(repo.state(), State::Rebase | State::RebaseInteractive | State::RebaseMerge | State::ApplyMailbox | State::ApplyMailboxOrRebase) {
        return Err(GitError::Conflict(
            "há um rebase pela metade na worktree da tarefa. Continue a tarefa pedindo ao agent para terminá-lo ou desfazê-lo (`git rebase --abort`)".into(),
        ));
    }
    Ok(())
}

/// Recusa perder o que só existe dentro de um submódulo da worktree: o repositório dele sai junto com ela. `base` é o commit
/// em que ela nasceu.
fn check_submodules(repo: &Repository, base: &str, project: &Repository) -> Result<(), GitError> {
    let start = Oid::from_str(base).and_then(|id| repo.find_commit(id)).and_then(|commit| commit.tree()).ok();
    for module in repo.submodules()? {
        // Sem inicializar, a pasta dele está vazia.
        let Ok(inner) = module.open() else { continue };
        let path = crate::paths::to_slash(module.path());
        let mut options = status_options();
        options.include_untracked(true).include_ignored(false);
        if has_changes(&inner, &mut options)? {
            return Err(GitError::Invalid(format!(
                "há mudanças sem commit dentro do submódulo {path} da worktree, que se perderiam com ela. Continue a tarefa pedindo ao agent para fazer o commit e o push delas, ou desfazê-las"
            )));
        }
        let Ok(head) = inner.head().and_then(|head| head.peel_to_commit()).map(|commit| commit.id()) else { continue };
        let known = start.as_ref().and_then(|tree| tree.get_path(module.path()).ok()).is_some_and(|entry| entry.id() == head)
            || project.find_submodule(&path).and_then(|module| module.open()).is_ok_and(|theirs| theirs.find_commit(head).is_ok())
            || on_remote(&inner, head)?;
        if !known {
            return Err(GitError::Invalid(format!(
                "o submódulo {path} está num commit que só existe na worktree da tarefa e se perderia com ela. Envie-o (`git push` dentro de {path}) antes de mesclar"
            )));
        }
    }
    Ok(())
}

/// Alguma branch de um remoto de `repo` já tem `commit`.
fn on_remote(repo: &Repository, commit: Oid) -> Result<bool, git2::Error> {
    for reference in repo.references_glob("refs/remotes/*")? {
        let Ok(tip) = reference.and_then(|reference| reference.peel_to_commit()).map(|commit| commit.id()) else { continue };
        if tip == commit || repo.graph_descendant_of(tip, commit)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Se a worktree pode sair com o trabalho dela em `project`.
fn check_ready(repo: &Repository, wt: &TaskWorktree, project: &Repository) -> Result<(), GitError> {
    check_finished(repo)?;
    check_branch_kept(repo, wt, project)?;
    include::check_commits(repo, wt)?;
    check_submodules(repo, &wt.base, project)
}

/// Os commits da branch da tarefa precisam estar no que vai ser mesclado, ou já no projeto: a limpeza apaga a branch, e
/// uma worktree deixada em outro lugar (HEAD destacado, outra branch) os perderia.
fn check_branch_kept(repo: &Repository, wt: &TaskWorktree, project: &Repository) -> Result<(), GitError> {
    check_branch_in(repo, wt, receiver(project, wt)?.head.peel_to_commit()?.id())
}

/// O mesmo, com `into` sendo a ponta da branch que vai receber o trabalho.
fn check_branch_in(repo: &Repository, wt: &TaskWorktree, into: Oid) -> Result<(), GitError> {
    let Ok(branch) = repo.find_branch(&wt.branch, BranchType::Local) else { return Ok(()) };
    let tip = branch.get().peel_to_commit()?.id();
    let holds = |other: Oid| Ok::<_, git2::Error>(other == tip || repo.graph_descendant_of(other, tip)?);
    if holds(repo.head()?.peel_to_commit()?.id())? || holds(into)? {
        return Ok(());
    }
    Err(GitError::Conflict(format!(
        "a worktree da tarefa saiu da branch {0}, e os commits dela ficariam de fora. Continue a tarefa pedindo ao agent para voltar a ela ou trazer os commits (ou apagar a branch, se não valem mais)",
        wt.branch
    )))
}

/// Os outros pais de um `git merge` que o agent resolveu e não commitou.
fn merge_heads(repo: &Repository) -> Result<Vec<git2::Commit<'_>>, GitError> {
    if repo.state() != git2::RepositoryState::Merge {
        return Ok(Vec::new());
    }
    let heads = std::fs::read_to_string(repo.path().join("MERGE_HEAD"))?;
    heads.lines().map(|line| Ok(repo.find_commit(Oid::from_str(line.trim())?)?)).collect()
}

/// Grava num commit tudo o que estiver solto na worktree. Devolve o HEAD da branch da tarefa.
fn commit_all(repo: &Repository, message: &str, expected: Option<&str>) -> Result<Oid, GitError> {
    write_commit(repo, message, expected, Some("HEAD"))
}

/// O commit com tudo o que está solto em `repo`, ou o HEAD se não há nada. Sem `target`, só o objeto: o índice e a branch ficam
/// como estão.
fn write_commit(repo: &Repository, message: &str, expected: Option<&str>, target: Option<&str>) -> Result<Oid, GitError> {
    check_finished(repo)?;
    let mut index = stage_all(repo)?;
    let tree_id = index.write_tree()?;
    let head = repo.head()?.peel_to_commit()?;
    if expected.is_some_and(|key| key != format!("{}:{tree_id}", head.id())) {
        return Err(GitError::Conflict("o código mudou desde a verificação".into()));
    }
    let merging = merge_heads(repo)?;
    if target.is_some() {
        index.write()?;
    }
    if head.tree_id() == tree_id && merging.is_empty() {
        return Ok(head.id());
    }
    let tree = repo.find_tree(tree_id)?;
    let author = signature(repo)?;
    let parents: Vec<&git2::Commit<'_>> = std::iter::once(&head).chain(&merging).collect();
    let id = repo.commit(target, &author, &author, message, &tree, &parents)?;
    if target.is_some() && !merging.is_empty() {
        repo.cleanup_state()?;
    }
    Ok(id)
}

/// O merge da worktree `repo` na branch que a recebe em `project`, só em memória: o commit do projeto e o índice que sairia, com os
/// conflitos. A partir daqui, tudo o que se grava por `repo` fica na memória.
fn rehearse<'r>(repo: &'r Repository, wt: &TaskWorktree, project: &Repository) -> Result<(git2::Commit<'r>, git2::Index), GitError> {
    let odb = repo.odb()?;
    // Prioridade acima da dos objetos em disco.
    odb.add_new_mempack_backend(1000)?;
    let ours = repo.find_commit(receiver(project, wt)?.head.peel_to_commit()?.id())?;
    let theirs = repo.find_commit(write_commit(repo, "", None, None)?)?;
    let merged = repo.merge_commits(&ours, &theirs, None)?;
    Ok((ours, merged))
}

fn signature(repo: &Repository) -> Result<Signature<'static>, GitError> {
    match repo.signature() {
        Ok(s) => Ok(s),
        Err(_) => Ok(Signature::now("agent-vision", "agent-vision@localhost")?),
    }
}

/// Leva o trabalho da tarefa para a branch que o recebe ([`receiver`]): grava um commit com o que estiver
/// solto na worktree, faz fast-forward ou um commit de merge e, se ela é a aberta no projeto, atualiza a pasta dele.
/// Não mexe em nada se houver conflito ou se mudanças locais do projeto fossem sobrescritas.
/// Devolve o commit da tarefa. Não remove a worktree.
pub fn merge(wt: &TaskWorktree, summary: &str) -> Result<Oid, GitError> {
    merge_checked(wt, summary, None)
}

pub(crate) fn merge_checked(wt: &TaskWorktree, summary: &str, expected: Option<&str>) -> Result<Oid, GitError> {
    with_writer(Path::new(&wt.repo), || merge_alone(wt, summary, expected))
}

fn merge_alone(wt: &TaskWorktree, summary: &str, expected: Option<&str>) -> Result<Oid, GitError> {
    let conflict = |branch: &str, paths: &str| {
        format!(
            "conflito ao mesclar em {branch}: {paths}. Continue a tarefa pedindo ao agent para atualizar a branch, ou resolva pelo terminal"
        )
    };
    let project = Repository::open(&wt.repo)?;
    let into = receiver(&project, wt)?;
    into.check(&project)?;
    let branch = into.name();
    {
        // A recusa sai antes de o que está solto virar commit na branch da tarefa.
        let repo = include::open(&wt.path)?;
        check_ready(&repo, wt, &project)?;
        let paths = conflict_paths(&rehearse(&repo, wt, &project)?.1)?;
        if !paths.is_empty() {
            return Err(GitError::Conflict(conflict(&branch, &paths.join(", "))));
        }
    }
    let theirs_id = commit_all(&include::open(&wt.path)?, summary, expected)?;
    // Sem saber de onde a branch parte, o merge ainda vale: quem o confere é o git, pelo histórico.
    if start_point(wt).map_or_else(|_| theirs_id.to_string() == wt.base, |start| theirs_id == start) {
        return Err(GitError::Invalid("a tarefa não alterou nenhum arquivo; não há o que mesclar".into()));
    }

    // O ensaio demora num repositório grande, e a branch aberta pode ter trocado: o aceite valia para a outra.
    let into = receiver(&project, wt)?;
    into.check(&project)?;
    if into.name() != branch {
        return Err(GitError::Conflict(format!("a branch aberta no projeto mudou de {branch} para {} durante o merge; confira e mescle de novo", into.name())));
    }
    merge_commit(&project, &into, theirs_id, &wt.branch, summary, conflict)?;
    Ok(theirs_id)
}

/// Uma escrita por vez nas branches de um repositório, com as worktrees dele: dois merges juntos partiriam da mesma ponta.
/// Quem escreve por fora (o usuário, um agent) não passa por aqui: dele cuida o [`move_branch`].
fn with_writer<T>(path: &Path, write: impl FnOnce() -> T) -> T {
    static WRITERS: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = LazyLock::new(Mutex::default);
    let common = Repository::open(path).map(|repo| repo.commondir().to_path_buf()).unwrap_or_else(|_| path.to_path_buf());
    let common = crate::paths::canonicalize(&common).unwrap_or(common);
    let writer = WRITERS.lock().unwrap_or_else(|e| e.into_inner()).entry(common).or_default().clone();
    let _turn = writer.lock().unwrap_or_else(|e| e.into_inner());
    write()
}

/// O commit de partida, se a worktree não mudou nada: `expected` (de [`snapshot`]) é ele com a própria árvore, a pasta
/// continua assim e o destino já o tem. Sem saber a base, ou com ela fora do destino, `None`: quem decide é o merge.
pub(crate) fn unchanged(wt: &TaskWorktree, expected: &str) -> Result<Option<Oid>, GitError> {
    let Ok(start) = start_point(wt) else { return Ok(None) };
    let repo = include::open(&wt.path)?;
    check_ready(&repo, wt, &Repository::open(&wt.repo)?)?;
    let tree = repo.find_commit(start)?.tree_id();
    let same = expected == format!("{start}:{tree}") && snapshot(&wt.path)? == expected;
    let project = Repository::open(&wt.repo)?;
    let into = receiver(&project, wt)?.head.peel_to_commit()?.id();
    Ok((same && (into == start || project.graph_descendant_of(into, start)?)).then_some(start))
}

/// Grava num commit da branch da worktree o que está solto nela.
pub(crate) fn commit_work(wt: &TaskWorktree, message: &str) -> Result<(), GitError> {
    let repo = include::open(&wt.path)?;
    include::check_commits(&repo, wt)?;
    commit_all(&repo, message, None).map(drop)
}

/// Leva o trabalho de uma worktree para outra do mesmo repositório, sem mexer na pasta do projeto: o que está solto em
/// `from` vira um commit, que entra na branch de `into` como no [`merge`]. De uma worktree já mesclada, vale o commit que
/// ficou no repositório. `into` precisa estar sem nada solto ([`commit_work`]).
pub(crate) fn carry(from: &TaskWorktree, into: &TaskWorktree, summary: &str) -> Result<(), GitError> {
    with_writer(Path::new(&into.path), || carry_alone(from, into, summary))
}

fn carry_alone(from: &TaskWorktree, into: &TaskWorktree, summary: &str) -> Result<(), GitError> {
    let theirs = match (from.state, &from.commit) {
        (WorktreeState::Active, _) => {
            let repo = include::open(&from.path)?;
            include::check_commits(&repo, from)?;
            let target = Repository::open(&into.path)?;
            check_branch_in(&repo, from, target.head()?.peel_to_commit()?.id())?;
            // Do submódulo só viaja o ponteiro: o commit e o que está solto dentro dele ficam na origem.
            check_submodules(&repo, &from.base, &target).map_err(|e| match e {
                GitError::Invalid(why) => GitError::Conflict(why),
                other => other,
            })?;
            commit_all(&repo, summary, None)?
        }
        (WorktreeState::Merged, Some(commit)) => Oid::from_str(commit)?,
        _ => return Err(GitError::Invalid("as mudanças desta tarefa foram descartadas".into())),
    };
    let repo = Repository::open(&into.path)?;
    merge_commit(&repo, &Receiver { head: branch_head(&repo)?, in_folder: true }, theirs, &from.branch, summary, |_, paths| format!("conflito em {paths}"))
}

/// O commit aberto na pasta, pelo SHA inteiro.
pub(crate) fn head_of(path: &Path) -> Result<String, GitError> {
    let (repo, _) = repository(path)?;
    Ok(head_commit(&repo)?.id().to_string())
}

/// Há mudanças sem commit na pasta, também em arquivos novos.
pub(crate) fn dirty(path: &Path) -> Result<bool, GitError> {
    let (repo, _) = repository(path)?;
    let mut options = status_options();
    options.include_untracked(true).include_ignored(false).no_refresh(true);
    Ok(has_changes(&repo, &mut options)?)
}

/// O commit existe no repositório de `path`.
pub(crate) fn has_commit(path: &Path, commit: &str) -> bool {
    Repository::discover(path).is_ok_and(|repo| Oid::from_str(commit).is_ok_and(|id| repo.find_commit(id).is_ok()))
}

/// A worktree continua exatamente no commit `base`, sem nada solto.
pub(crate) fn still_at(wt: &TaskWorktree, base: &str) -> Result<bool, GitError> {
    let base = Oid::from_str(base)?;
    let repo = include::open_from(&wt.path, base)?;
    let mut options = status_options();
    options.include_untracked(true).include_ignored(false).no_refresh(true);
    Ok(!has_changes(&repo, &mut options)? && repo.head()?.peel_to_commit()?.id() == base)
}

/// Põe a branch e a pasta da worktree no commit `tip`, feito em outra máquina a partir de `base` e já gravado neste repositório. Só por
/// fast-forward, menos quando a worktree está em `known`, o último commit que veio de lá: a máquina pode ter reescrito o que entregou antes.
/// Repetir com o mesmo `tip` não faz nada.
pub(crate) fn advance(wt: &TaskWorktree, base: &str, known: Option<&str>, tip: &str) -> Result<(), GitError> {
    with_writer(Path::new(&wt.path), || {
        let repo = Repository::open(&wt.path)?;
        let (base, to) = (Oid::from_str(base)?, Oid::from_str(tip)?);
        let target = repo.find_commit(to).map_err(|_| GitError::Invalid(format!("o commit {tip} não chegou a este repositório")))?;
        if to != base && !repo.graph_descendant_of(to, base)? {
            return Err(GitError::Invalid("o trabalho que voltou não parte do commit enviado".into()));
        }
        let moved = || GitError::Conflict(format!("a worktree daqui saiu da branch {} ou ganhou commits por fora", wt.branch));
        // Outro git pode segurar a branch por um instante.
        for _ in 0..10 {
            let head = branch_head(&repo)?;
            let ours = head.peel_to_commit()?;
            if ours.id() == to {
                return Ok(());
            }
            let follows = repo.graph_descendant_of(to, ours.id())? || known == Some(ours.id().to_string().as_str());
            if !follows || branch_name(&repo).as_deref() != Some(&wt.branch) {
                return Err(moved());
            }
            let done = move_branch(&repo, head.name()?, ours.id(), to, "agent-vision: trabalho de outra máquina", || {
                checkout(&repo, &ours.tree()?, &target.tree()?)?
                    .map_err(|what| {
                        let files = loose_in_the_way(&repo, &ours, &target).ok().filter(|files| !files.is_empty());
                        GitError::Conflict(format!(
                            "a worktree daqui ({}) tem mudanças locais no lugar do que voltou: {}. Guarde-as noutro lugar ou desfaça-as, e mande refazer",
                            wt.path,
                            files.map_or(what, |files| listed(&files))
                        ))
                    })
            })?;
            if done {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Err(moved())
    })
}

/// Os arquivos soltos na pasta de `repo` que mudam entre os dois commits.
fn loose_in_the_way(repo: &Repository, ours: &git2::Commit<'_>, target: &git2::Commit<'_>) -> Result<Vec<String>, GitError> {
    let mut options = status_options();
    options.include_untracked(true).recurse_untracked_dirs(true).include_ignored(true).recurse_ignored_dirs(true).no_refresh(true);
    let statuses = repo.statuses(Some(&mut options))?;
    let loose: HashSet<Vec<u8>> = statuses.iter().filter(|entry| !entry.status().is_empty()).map(|entry| entry.path_bytes().to_vec()).collect();
    let diff = repo.diff_tree_to_tree(Some(&ours.tree()?), Some(&target.tree()?), None)?;
    let paths = diff.deltas().filter_map(|delta| delta.new_file().path_bytes().or(delta.old_file().path_bytes()));
    Ok(paths.filter(|path| loose.contains(*path)).map(|path| String::from_utf8_lossy(path).into_owned()).collect())
}

/// Os primeiros nomes de uma lista de arquivos, para uma mensagem.
fn listed(files: &[String]) -> String {
    const SHOWN: usize = 5;
    let shown = files.iter().take(SHOWN).map(String::as_str).collect::<Vec<_>>().join(", ");
    if files.len() > SHOWN { format!("{shown} e mais {}", files.len() - SHOWN) } else { shown }
}

/// O que saiu de uma worktree e ficou guardado num commit ([`set_aside`]).
pub(crate) struct Aside {
    pub(crate) commit: String,
    /// Os arquivos, para uma mensagem.
    pub(crate) files: String,
}

/// Tira da worktree o que está solto nela, se ela ainda está como em `expected` ([`snapshot`]). Antes, tudo vai para um commit em
/// `refs/agent-vision/revisao/`, que não vence como as entregas. `None`: a pasta mudou, ou não há nada que dê para guardar inteiro.
pub(crate) fn set_aside(wt: &TaskWorktree, expected: &str, message: &str) -> Result<Option<Aside>, GitError> {
    with_writer(Path::new(&wt.path), || {
        if snapshot(&wt.path)? != expected {
            return Ok(None);
        }
        let kept = write_commit(&include::open(&wt.path)?, message, Some(expected), None)?;
        // Aberto de novo: o índice do outro ficou com tudo em memória.
        let repo = Repository::open(&wt.path)?;
        let (head, kept) = (head_commit(&repo)?, repo.find_commit(kept)?);
        if kept.id() == head.id() {
            return Ok(None);
        }
        let root = repo.workdir().ok_or_else(|| GitError::Invalid("a worktree não tem uma pasta".into()))?.to_path_buf();
        let diff = repo.diff_tree_to_tree(Some(&head.tree()?), Some(&kept.tree()?), None)?;
        let (mut files, mut added, mut changed) = (Vec::new(), Vec::new(), Vec::new());
        for delta in diff.deltas() {
            // Do submódulo, o commit só guarda a referência.
            if [delta.old_file().mode(), delta.new_file().mode()].contains(&git2::FileMode::Commit) {
                return Ok(None);
            }
            let Some(path) = delta.new_file().path().or(delta.old_file().path()) else { return Ok(None) };
            files.push(crate::paths::to_slash(path));
            if delta.status() == Delta::Added { added.push(path.to_path_buf()) } else { changed.push(path.to_path_buf()) }
        }
        let name = format!("{}revisao/{}", pack::REFS, kept.id());
        repo.reference(&name, kept.id(), true, "agent-vision: o que a revisão deixou solto")?;
        let mut index = repo.index()?;
        if index.has_conflicts() || index.write_tree()? != head.tree_id() {
            index.read_tree(&head.tree()?)?;
            index.write()?;
        }
        for path in added {
            std::fs::remove_file(root.join(&path)).map_err(anyhow::Error::from)?;
            // As pastas que só existiam por ele.
            for dir in path.ancestors().skip(1).take_while(|dir| !dir.as_os_str().is_empty()) {
                if std::fs::remove_dir(root.join(dir)).is_err() {
                    break;
                }
            }
        }
        if !changed.is_empty() {
            let mut options = CheckoutBuilder::new();
            options.force().disable_pathspec_match(true);
            for path in changed {
                options.path(path)?;
            }
            repo.checkout_tree(head.as_object(), Some(&mut options))?;
        }
        Ok(Some(Aside { commit: kept.id().to_string(), files: listed(&files) }))
    })
}

/// O commit `new` é `old` ou continua a partir dele.
pub(crate) fn follows(path: &str, old: &str, new: &str) -> Result<bool, GitError> {
    let repo = Repository::open(path)?;
    let (old, new) = (Oid::from_str(old)?, Oid::from_str(new)?);
    Ok(old == new || repo.graph_descendant_of(new, old)?)
}

/// Se `into` já tem todo o trabalho de `from`: nada solto na pasta, e o último commit dela está na branch de `into`.
pub(crate) fn contains_work(into: &TaskWorktree, from: &TaskWorktree) -> Result<Option<Oid>, GitError> {
    let repo = include::open(&from.path)?;
    let mut options = status_options();
    options.include_untracked(true).include_ignored(false).no_refresh(true);
    if has_changes(&repo, &mut options)? {
        return Ok(None);
    }
    check_ready(&repo, from, &Repository::open(&into.path)?)?;
    let head = repo.head()?.peel_to_commit()?.id();
    Ok(contains_commit(&into.path, &head.to_string())?.then_some(head))
}

/// Se a worktree não tem trabalho próprio: nada solto na pasta, e o último commit ainda é o de onde ela partiu.
pub(crate) fn untouched(wt: &TaskWorktree) -> Result<bool, GitError> {
    let start = start_point(wt)?;
    let repo = include::open_from(&wt.path, start)?;
    let mut options = status_options();
    options.include_untracked(true).include_ignored(false).no_refresh(true);
    Ok(!has_changes(&repo, &mut options)? && repo.head()?.peel_to_commit()?.id() == start)
}

/// A branch em que `repo` está, que recebe o merge.
fn branch_head(repo: &Repository) -> Result<git2::Reference<'_>, GitError> {
    let head = repo.head()?;
    if !head.is_branch() || head.name().is_err() {
        return Err(GitError::Invalid("o projeto está com o HEAD destacado; faça checkout de uma branch antes de mesclar".into()));
    }
    Ok(head)
}

/// A branch que recebe o trabalho de uma tarefa ([`receiver`]).
pub(crate) struct Receiver<'r> {
    pub(crate) head: git2::Reference<'r>,
    /// Ela é a aberta na pasta do projeto, que o merge atualiza. Senão, só a branch anda.
    in_folder: bool,
}

impl Receiver<'_> {
    fn name(&self) -> String {
        self.head.shorthand().unwrap_or_default().to_owned()
    }

    /// Recusa mover uma branch por baixo de outra pasta que a tem aberta: os arquivos de lá ficariam como mudanças locais.
    fn check(&self, project: &Repository) -> Result<(), GitError> {
        if self.in_folder {
            return branch_head(project).map(drop);
        }
        let name = self.name();
        let mut trees: Vec<std::path::PathBuf> = Repository::open(project.commondir()).ok()
            .and_then(|main| main.workdir().map(Path::to_path_buf)).into_iter().collect();
        for tree in project.worktrees()?.iter().filter_map(|tree| tree.ok()) {
            trees.extend(project.find_worktree(tree).ok().map(|tree| tree.path().to_path_buf()));
        }
        let holds = |tree: &&std::path::PathBuf| Repository::open(tree).is_ok_and(|repo| branch_name(&repo).as_deref() == Some(&*name));
        match trees.iter().find(holds) {
            Some(tree) => Err(GitError::Invalid(format!(
                "a branch {name} está aberta em outra pasta ({}); troque a branch de lá antes de mesclar, ou abra um pull request",
                tree.display()
            ))),
            None => Ok(()),
        }
    }
}

/// A branch que recebe o trabalho de `wt`: a escolhida no envio ou, sem ela, a aberta no projeto.
pub(crate) fn receiver<'r>(project: &'r Repository, wt: &TaskWorktree) -> Result<Receiver<'r>, GitError> {
    match wt.target.as_deref().filter(|target| branch_name(project).as_deref() != Some(target)) {
        None => Ok(Receiver { head: project.head()?, in_folder: true }),
        Some(target) => {
            let branch = project.find_branch(target, BranchType::Local).map_err(|_| GitError::Invalid(format!(
                "a branch {target}, de onde a tarefa partiu, não existe neste computador; crie-a antes de mesclar, ou abra um pull request"
            )))?;
            Ok(Receiver { head: branch.into_reference(), in_folder: false })
        }
    }
}

/// O nome da branch que recebe `wt`; `None` com o HEAD do projeto solto.
fn target_name(project: &Repository, wt: &TaskWorktree) -> Option<String> {
    wt.target.clone().or_else(|| branch_name(project))
}

/// Põe o commit `theirs_id` na branch `into`, por fast-forward ou por um commit de merge, e atualiza a pasta que a tem aberta.
/// `conflict` escreve o erro a partir da branch e dos arquivos.
fn merge_commit(
    repo: &Repository,
    into: &Receiver<'_>,
    theirs_id: Oid,
    from: &str,
    summary: &str,
    conflict: impl Fn(&str, &str) -> String,
) -> Result<(), GitError> {
    // Um commit feito por fora durante o merge muda a ponta: refaz a conta em cima dela.
    const TRIES: u32 = 10;
    for _ in 0..TRIES {
        if try_merge_commit(repo, into, theirs_id, from, summary, &conflict)? {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err(GitError::Conflict(format!("a branch {} está recebendo outros commits agora; tente mesclar de novo em instantes", into.name())))
}

/// Uma tentativa de [`merge_commit`]. `false`: a branch andou ou está ocupada por outro git, e nada mudou.
fn try_merge_commit(
    repo: &Repository,
    into: &Receiver<'_>,
    theirs_id: Oid,
    from: &str,
    summary: &str,
    conflict: &impl Fn(&str, &str) -> String,
) -> Result<bool, GitError> {
    let head_ref = into.head.name()?.to_owned();
    let branch = into.name();
    let ours = repo.find_reference(&head_ref)?.peel_to_commit()?;
    let theirs = repo.find_commit(theirs_id)?;

    let target = if ours.id() == theirs_id || repo.graph_descendant_of(ours.id(), theirs_id)? {
        // O trabalho já está na branch.
        ours.id()
    } else if repo.graph_descendant_of(theirs_id, ours.id())? {
        theirs_id
    } else {
        let mut index = repo.merge_commits(&ours, &theirs, None)?;
        let paths = conflict_paths(&index)?;
        if !paths.is_empty() {
            return Err(GitError::Conflict(conflict(&branch, &paths.join(", "))));
        }
        let tree = repo.find_tree(index.write_tree_to(repo)?)?;
        let author = signature(repo)?;
        let message = format!("Merge da branch '{from}'\n\n{summary}");
        repo.commit(None, &author, &author, &message, &tree, &[&ours, &theirs])?
    };

    if target == ours.id() {
        return Ok(true);
    }
    move_branch(repo, &head_ref, ours.id(), target, &format!("agent-vision: merge de {from}"), || {
        if !into.in_folder {
            return Ok(());
        }
        checkout(repo, &ours.tree()?, &repo.find_commit(target)?.tree()?)?.map_err(|what| {
            GitError::Conflict(format!(
                "o projeto tem mudanças locais em arquivos que a tarefa alterou; faça commit ou guarde-as antes de mesclar ({what})"
            ))
        })
    })
}

/// Move a branch `name` de `from` para `to`, com `folder` atualizando a pasta antes. A referência fica travada do começo ao fim:
/// nenhum git grava nela no meio. `false`: ela já não está em `from`, ou outro git a segura, e nada mudou.
fn move_branch(repo: &Repository, name: &str, from: Oid, to: Oid, why: &str, folder: impl FnOnce() -> Result<(), GitError>) -> Result<bool, GitError> {
    let mut change = repo.transaction()?;
    match change.lock_ref(name) {
        Ok(()) => {}
        Err(e) if e.code() == ErrorCode::Locked => return Ok(false),
        Err(e) => return Err(e.into()),
    }
    if repo.refname_to_id(name)? != from {
        return Ok(false);
    }
    folder()?;
    change.set_target(name, to, Some(&signature(repo)?), why)?;
    change.commit()?;
    Ok(true)
}

/// Leva a pasta de `repo` da árvore `ours` (a do HEAD) para `target`, sem sobrescrever nada que só exista na pasta.
/// `Err` de dentro: o que impediu, com a pasta como estava.
fn checkout(repo: &Repository, ours: &Tree<'_>, target: &Tree<'_>) -> Result<Result<(), String>, git2::Error> {
    let diff = repo.diff_tree_to_tree(Some(ours), Some(target), None)?;
    let blocked = untracked_in_the_way(repo, ours, &diff);
    if !blocked.is_empty() {
        return Ok(Err(blocked.join(", ")));
    }
    // O que o sparse checkout deixa fora da pasta muda só no índice: para a libgit2, a falta dele é uma mudança local e
    // recusaria o merge. Com mudança no índice, é local mesmo.
    let sparse = Sparse::new(repo);
    let root = repo.workdir().unwrap_or(Path::new(""));
    let index = repo.index()?;
    let (outside, inside): (Vec<Vec<u8>>, Vec<Vec<u8>>) =
        diff.deltas().filter_map(|delta| delta.new_file().path_bytes().map(<[u8]>::to_vec)).partition(|path| {
            let name = String::from_utf8_lossy(path);
            let file = Path::new(&*name);
            sparse.skips(path)
                && root.join(file).symlink_metadata().is_err()
                && index.get_path(file, 0).map(|entry| entry.id) == ours.get_path(file).ok().map(|entry| entry.id())
        });
    if outside.is_empty() || !inside.is_empty() {
        // `safe` sozinho protege o arquivo novo, mas troca o ignorado. A conferência acima já o recusa; o
        // `overwrite_ignored` cobre o que surgir entre ela e aqui.
        let mut options = CheckoutBuilder::new();
        options.safe().overwrite_ignored(false);
        if !outside.is_empty() {
            options.disable_pathspec_match(true);
            for path in inside {
                options.path(path)?;
            }
        }
        match repo.checkout_tree(target.as_object(), Some(&mut options)) {
            Ok(()) => {}
            Err(e) if e.code() == ErrorCode::Conflict => return Ok(Err(e.message().to_owned())),
            Err(e) => return Err(e),
        }
    }
    if !outside.is_empty() {
        let mut index = repo.index()?;
        for path in outside {
            let name = String::from_utf8_lossy(&path).into_owned();
            let Some(mut entry) = index.get_path(Path::new(&name), 0) else { continue };
            match target.get_path(Path::new(&name)) {
                Ok(new) => {
                    (entry.id, entry.mode) = (new.id(), new.filemode() as u32);
                    index.add(&entry)?;
                }
                Err(_) => index.remove_path(Path::new(&name))?,
            }
        }
        index.write()?;
    }
    Ok(Ok(()))
}

/// O que está na pasta de `repo` sem estar em `ours` (arquivo novo ou ignorado), no lugar de algo que `diff` escreveria.
fn untracked_in_the_way(repo: &Repository, ours: &Tree<'_>, diff: &Diff<'_>) -> Vec<String> {
    let Some(root) = repo.workdir() else { return Vec::new() };
    let tracked = |path: &Path| ours.get_path(path).is_ok_and(|entry| entry.kind() != Some(git2::ObjectType::Tree));
    let mut found = std::collections::BTreeSet::new();
    for delta in diff.deltas().filter(|d| d.status() != Delta::Deleted) {
        let file = delta.new_file();
        let Some(path) = file.path().filter(|_| file.mode() != git2::FileMode::Commit) else { continue };
        if tracked(path) {
            continue;
        }
        // Da raiz até o arquivo: a primeira coisa que não é pasta ocupa o lugar.
        let mut at = std::path::PathBuf::new();
        for part in path.components() {
            at.push(part);
            match std::fs::symlink_metadata(root.join(&at)) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => {
                    if !tracked(&at) {
                        found.insert(crate::paths::to_slash(&at));
                    }
                    break;
                }
                Err(_) => break,
            }
        }
        if at == path && root.join(path).symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
            // Uma pasta no lugar do arquivo: só atrapalha o que ela tem de não rastreado.
            let mut pending = vec![path.to_owned()];
            while let Some(dir) = pending.pop() {
                for entry in std::fs::read_dir(root.join(&dir)).into_iter().flatten().flatten() {
                    let inner = dir.join(entry.file_name());
                    if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                        pending.push(inner);
                    } else if !tracked(&inner) {
                        found.insert(crate::paths::to_slash(&inner));
                    }
                }
            }
        }
    }
    found.into_iter().collect()
}

/// Simula o [`merge`] sem gravar nada ([`rehearse`]): o índice, as branches e as pastas ficam como estão. O que o merge recusa
/// antes de comparar as branches ([`check_ready`]) é erro aqui também.
pub fn merge_check(wt: &TaskWorktree) -> Result<MergeCheck, GitError> {
    let (repo, project) = (include::open(&wt.path)?, Repository::open(&wt.repo)?);
    check_ready(&repo, wt, &project)?;
    let review = review(wt)?;
    let mut check = MergeCheck {
        files: review.files.len() + review.omitted,
        additions: review.additions,
        deletions: review.deletions,
        target_branch: review.target_branch,
        // O renomeado disputa os dois nomes.
        paths: review.files.into_iter().flat_map(|f| f.old_path.into_iter().chain([f.path])).collect(),
        conflicts: Vec::new(),
        local_changes: Vec::new(),
    };
    if check.files == 0 || check.target_branch.is_none() {
        return Ok(check);
    }

    let into = receiver(&project, wt)?;
    into.check(&project)?;
    let (ours, mut merged) = rehearse(&repo, wt, &project)?;
    check.conflicts = conflict_paths(&merged)?;
    if !check.conflicts.is_empty() {
        return Ok(check);
    }
    // Sem a pasta do projeto no caminho, nada nela impede o merge.
    if !into.in_folder {
        return Ok(check);
    }

    let ours = ours.tree()?;
    let target = repo.find_tree(merged.write_tree_to(&repo)?)?;
    let diff = repo.diff_tree_to_tree(Some(&ours), Some(&target), None)?;
    let touched: std::collections::HashSet<_> = diff
        .deltas()
        .flat_map(|d| [d.old_file().path().map(Path::to_path_buf), d.new_file().path().map(Path::to_path_buf)])
        .flatten()
        .collect();
    let mut options = status_options();
    options.include_untracked(true).recurse_untracked_dirs(true).include_ignored(false).no_refresh(true);
    let sparse = Sparse::new(&project);
    for status in project.statuses(Some(&mut options))?.iter() {
        if let Ok(path) = status.path()
            && touched.contains(Path::new(path))
            && !sparse.status(&status).is_empty()
        {
            check.local_changes.push(path.to_owned());
        }
    }
    // O status não traz o arquivo ignorado, que o merge também não pode trocar.
    check.local_changes.extend(untracked_in_the_way(&project, &ours, &diff));
    check.local_changes.sort();
    check.local_changes.dedup();
    Ok(check)
}

/// Apaga a worktree e a branch da tarefa. O que não foi mesclado se perde.
///
/// A pasta sai antes do registro dela no repositório (o `prune` da libgit2 faz o contrário): se ela estiver presa (no
/// Windows, basta um processo com ela como pasta atual), o registro fica e a chamada pode ser repetida.
pub fn remove_worktree(wt: &TaskWorktree) -> Result<(), GitError> {
    let repo = Repository::open(&wt.repo).ok();
    let tree = repo.as_ref().and_then(|repo| repo.find_worktree(&wt.name).ok());
    let dir = Path::new(&wt.path);
    // Só apaga a pasta se ela for mesmo uma worktree ligada: o `.git` é um arquivo ou, se uma tentativa anterior já o
    // levou, o repositório ainda a registra neste caminho.
    let registered = tree.as_ref().is_some_and(|tree| crate::paths::same(&tree.path().display().to_string(), &wt.path));
    if dir.is_dir() && (dir.join(".git").is_file() || registered) {
        std::fs::remove_dir_all(dir)?;
    }
    if let Some(repo) = &repo {
        if let Some(tree) = tree {
            let mut options = WorktreePruneOptions::new();
            options.valid(true).locked(true).working_tree(true);
            tree.prune(Some(&mut options))?;
        }
        if let Ok(mut branch) = repo.find_branch(&wt.branch, BranchType::Local) {
            branch.delete()?;
        }
    }
    Ok(())
}

/// Limite de caminhos no índice de arquivos de um projeto.
pub const FILE_INDEX_LIMIT: usize = 50_000;

/// Arquivos de `path` relativos a ele, para referenciar no prompt (`@arquivo`). Num repositório,
/// os rastreados e os novos que o `.gitignore` não esconde; fora dele, uma varredura limitada que
/// pula pastas ocultas e de dependências. A segunda parte diz se a lista foi cortada.
pub fn file_index(path: &Path) -> anyhow::Result<(Vec<String>, bool)> {
    let path = path.canonicalize()?;
    let repo = match Repository::discover(&path) {
        Ok(repo) => Some(repo),
        Err(e) if e.code() == ErrorCode::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let Some(repo) = repo.filter(|r| r.workdir().is_some()) else {
        return Ok(walk_files(&path));
    };
    include::hide_included(&repo)?;
    let workdir = repo.workdir().expect("filtrado acima").canonicalize()?;
    let prefix = path
        .strip_prefix(&workdir)
        .map(crate::paths::to_slash)
        .unwrap_or_default();
    let prefix = if prefix.is_empty() { String::new() } else { format!("{prefix}/") };
    let mut files = std::collections::BTreeSet::new();
    let index = repo.index()?;
    for entry in index.iter() {
        if let Ok(p) = std::str::from_utf8(&entry.path)
            && let Some(rel) = p.strip_prefix(&prefix)
        {
            files.insert(rel.to_owned());
        }
    }
    let mut options = status_options();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .exclude_submodules(true)
        // Só interessa o que há na pasta: sem isto, a libgit2 também compara o índice com a árvore do último commit.
        .show(git2::StatusShow::Workdir);
    if !prefix.is_empty() {
        // O nome da pasta vale como está escrito: `[`, `*` e `?` nele não são curingas.
        options.pathspec(&prefix)?.disable_pathspec_match(true);
    }
    for status in repo.statuses(Some(&mut options))?.iter() {
        if status.status().contains(git2::Status::WT_NEW)
            && let Some(rel) = status.path().ok().and_then(|p| p.strip_prefix(&prefix))
        {
            files.insert(rel.to_owned());
        }
        if status.status().contains(git2::Status::WT_DELETED)
            && let Some(rel) = status.path().ok().and_then(|p| p.strip_prefix(&prefix))
        {
            files.remove(rel);
        }
    }
    let truncated = files.len() > FILE_INDEX_LIMIT;
    Ok((files.into_iter().take(FILE_INDEX_LIMIT).collect(), truncated))
}

/// Estado de cada arquivo mudado da pasta desde o HEAD, com caminhos relativos a ela. Sem o texto das mudanças: é o que
/// uma árvore de arquivos pinta, e custa um `git status`. `None` fora de um repositório git; o `bool` diz se a lista foi cortada.
pub fn file_status(path: &Path) -> anyhow::Result<Option<(Vec<FileStatus>, bool)>> {
    let path = path.canonicalize()?;
    let repo = match Repository::discover(&path) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    include::hide_included(&repo)?;
    let Some(workdir) = repo.workdir() else { return Ok(None) };
    let prefix = path.strip_prefix(workdir.canonicalize()?).map(crate::paths::to_slash).unwrap_or_default();
    let prefix = if prefix.is_empty() { prefix } else { format!("{prefix}/") };
    let mut options = status_options();
    options.include_untracked(true).recurse_untracked_dirs(true).include_ignored(false).exclude_submodules(true);
    if !prefix.is_empty() {
        options.pathspec(&prefix)?.disable_pathspec_match(true);
    }
    let sparse = Sparse::new(&repo);
    let mut files = Vec::new();
    for entry in repo.statuses(Some(&mut options))?.iter() {
        use git2::Status;
        let status = entry.status();
        let Some(rel) = entry.path().ok().and_then(|p| p.strip_prefix(&prefix)) else { continue };
        let state = if status.contains(Status::CONFLICTED) {
            "conflicted"
        } else if status.intersects(Status::WT_DELETED | Status::INDEX_DELETED) {
            if sparse.skips(entry.path_bytes()) {
                continue;
            }
            "deleted"
        } else if status.contains(Status::WT_NEW) {
            "untracked"
        } else if status.contains(Status::INDEX_NEW) {
            "added"
        } else {
            "modified"
        };
        if files.len() == FILE_INDEX_LIMIT {
            return Ok(Some((files, true)));
        }
        files.push(FileStatus { path: rel.to_owned(), status: state });
    }
    Ok(Some((files, false)))
}

/// Um arquivo de [`file_status`]. `status`: `modified`, `added`, `untracked`, `deleted` ou `conflicted`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FileStatus {
    pub path: String,
    pub status: &'static str,
}

fn walk_files(root: &Path) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && depth < 12 && !crate::service_profiles::is_generated_dir(&name) {
                stack.push((entry.path(), depth + 1));
            } else if kind.is_file()
                && let Ok(rel) = entry.path().strip_prefix(root)
            {
                if out.len() == FILE_INDEX_LIMIT {
                    out.sort();
                    return (out, true);
                }
                out.push(crate::paths::to_slash(rel));
            }
        }
    }
    out.sort();
    (out, false)
}

/// Commits recentes da branch atual (do HEAD para trás), sem merges repetidos.
pub fn recent_commits(path: &Path, limit: usize) -> anyhow::Result<Option<Vec<GitCommit>>> {
    let repo = match Repository::discover(path) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut walk = repo.revwalk()?;
    if walk.push_head().is_err() {
        // Repositório sem commits.
        return Ok(Some(Vec::new()));
    }
    walk.set_sorting(git2::Sort::TIME)?;
    let mut out = Vec::new();
    for oid in walk.take(limit.clamp(1, 200)) {
        let c = repo.find_commit(oid?)?;
        out.push(GitCommit {
            id: c.id().to_string(),
            short_id: c.as_object().short_id().ok().and_then(|b| b.as_str().ok().map(str::to_owned))
                .unwrap_or_else(|| c.id().to_string()[..7].to_owned()),
            summary: c.summary().ok().flatten().unwrap_or_default().to_owned(),
            author: c.author().name().unwrap_or_default().to_owned(),
            time: Utc.timestamp_opt(c.time().seconds(), 0).single().unwrap_or_default(),
        });
    }
    Ok(Some(out))
}

/// Distância entre o HEAD da pasta e um commit conhecido por outra ferramenta (ex.: o que um
/// índice de código indexou).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CommitDistance {
    /// HEAD local, abreviado.
    pub head: String,
    /// Commits do HEAD que o outro commit não tem.
    pub ahead: usize,
    /// Commits do outro que o HEAD não tem.
    pub behind: usize,
}

/// Compara o HEAD do repositório de `path` com `commit` (hash completo ou abreviado, só hexadecimal:
/// o valor vem de fora e não pode virar uma expressão do `revparse`). `Ok(None)` fora de um
/// repositório, sem commits ou quando o commit não existe no clone local (falta um `fetch`).
pub fn distance_to(path: &Path, commit: &str) -> anyhow::Result<Option<CommitDistance>> {
    let commit = commit.trim();
    if !(4..=40).contains(&commit.len()) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    let repo = match Repository::discover(path) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let Some(head) = repo.head().ok().and_then(|h| h.peel_to_commit().ok()) else {
        return Ok(None);
    };
    let other = match repo.revparse_single(commit).and_then(|o| o.peel_to_commit()) {
        Ok(other) => other,
        Err(e) if matches!(e.code(), ErrorCode::NotFound | ErrorCode::Ambiguous) => return Ok(None),
        Err(e) if e.class() == git2::ErrorClass::Object => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let (ahead, behind) = repo.graph_ahead_behind(head.id(), other.id())?;
    let head = head.as_object().short_id().ok().and_then(|b| b.as_str().ok().map(str::to_owned))
        .unwrap_or_else(|| head.id().to_string()[..7].to_owned());
    Ok(Some(CommitDistance { head, ahead, behind }))
}

/// O que a atualização de um projeto clonado pelo agent-vision fez ([`pull_from_mirror`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullReport {
    /// Branch atual do projeto; `None` com HEAD destacado.
    pub branch: Option<String>,
    /// A branch atual andou até a do remoto.
    pub updated: bool,
    /// Por que a branch atual ficou onde estava, com novidades à espera.
    pub kept: Option<PullKept>,
    /// Commits locais que o remoto não tem e do remoto que faltam aqui, depois da atualização.
    pub ahead: usize,
    pub behind: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PullKept {
    /// Há mudanças locais não commitadas.
    LocalChanges,
    /// A branch tem commits que o remoto não tem.
    Diverged,
    /// HEAD destacado ou branch sem par no remoto.
    NoUpstream,
    /// Uma tarefa trabalha na pasta do projeto.
    Busy,
}

/// Troca o `origin` da pasta recém-clonada, do espelho para o endereço de verdade.
pub(crate) fn set_origin(path: &Path, url: &str) -> anyhow::Result<()> {
    Repository::open(path)?.remote_set_url("origin", url)?;
    Ok(())
}

/// Leva as novidades do espelho para o projeto: atualiza `origin/*` e as tags e, se der para avançar sem
/// perder nada, a branch atual e os arquivos. Mudança local, commit local e worktree de tarefa ficam como
/// estão. `busy`: há uma tarefa na pasta, e os arquivos não são tocados.
pub(crate) fn pull_from_mirror(path: &Path, mirror: &Path, busy: bool) -> anyhow::Result<PullReport> {
    with_writer(path, || pull_alone(path, mirror, busy))
}

fn pull_alone(path: &Path, mirror: &Path, busy: bool) -> anyhow::Result<PullReport> {
    let repo = Repository::open(path)?;
    let mut options = git2::FetchOptions::new();
    options.prune(git2::FetchPrune::On).download_tags(git2::AutotagOption::All).update_fetchhead(false);
    let fetched = repo
        .remote_anonymous(&mirror.to_string_lossy())?
        .fetch(&["+refs/heads/*:refs/remotes/origin/*"], Some(&mut options), None);
    // Mesmo com erro no meio: a libgit2 pode já ter apagado o limite do histórico.
    keep_shallow(&repo, mirror)?;
    fetched?;
    drop(repo);

    // Reaberto: o repositório lê o limite do histórico ao abrir.
    let repo = Repository::open(path)?;
    let mut report = PullReport { branch: None, updated: false, kept: None, ahead: 0, behind: 0 };
    let head = match repo.head() {
        Ok(head) => head,
        Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => {
            report.kept = Some(PullKept::NoUpstream);
            return Ok(report);
        }
        Err(e) => return Err(e.into()),
    };
    report.branch = head.is_branch().then(|| head.shorthand().ok().map(str::to_owned)).flatten();
    let local = head.peel_to_commit()?.id();
    let remote = report.branch.as_ref().and_then(|name| repo.refname_to_id(&format!("refs/remotes/origin/{name}")).ok());
    let Some(remote) = remote else {
        report.kept = Some(PullKept::NoUpstream);
        return Ok(report);
    };
    (report.ahead, report.behind) = repo.graph_ahead_behind(local, remote)?;
    if report.behind == 0 {
        return Ok(report);
    }
    let mut status = status_options();
    status.include_untracked(false).include_ignored(false).exclude_submodules(true);
    report.kept = if busy {
        Some(PullKept::Busy)
    } else if report.ahead > 0 {
        Some(PullKept::Diverged)
    } else if has_changes(&repo, &mut status)? {
        Some(PullKept::LocalChanges)
    } else {
        None
    };
    if report.kept.is_some() {
        return Ok(report);
    }
    // Um arquivo não rastreado ou ignorado no lugar de um que chega é conflito, e nada é gravado.
    if checkout(&repo, &head.peel_to_tree()?, &repo.find_commit(remote)?.tree()?)?.is_err() {
        report.kept = Some(PullKept::LocalChanges);
        return Ok(report);
    }
    let mut head = head;
    head.set_target(remote, "agent-vision: atualização do remoto")?;
    report.updated = true;
    report.behind = 0;
    Ok(report)
}

/// Regrava o limite do histórico parcial (`.git/shallow`), que a libgit2 apaga ao buscar de um repositório
/// local: sem ele, o projeto aponta para commits que não tem. Só entram os do espelho que continuam sem os pais aqui.
fn keep_shallow(repo: &Repository, mirror: &Path) -> anyhow::Result<()> {
    let limits = match std::fs::read_to_string(mirror.join("shallow")) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let odb = repo.odb()?;
    let mut lines = String::new();
    for id in limits.lines().filter_map(|line| Oid::from_str(line.trim()).ok()) {
        // Direto do objeto: `find_commit().parents()` já esconderia os pais que faltam.
        let Ok(object) = odb.read(id) else { continue };
        let text = String::from_utf8_lossy(object.data());
        let missing = text
            .lines()
            .take_while(|line| !line.is_empty())
            .filter_map(|line| line.strip_prefix("parent "))
            .filter_map(|parent| Oid::from_str(parent).ok())
            .any(|parent| !odb.exists(parent));
        if missing {
            lines.push_str(&format!("{id}\n"));
        }
    }
    if lines.is_empty() {
        return Ok(());
    }
    let temporary = repo.commondir().join(format!("shallow.av-{}", uuid::Uuid::new_v4().simple()));
    std::fs::write(&temporary, lines)?;
    std::fs::rename(&temporary, repo.commondir().join("shallow"))?;
    Ok(())
}

/// O que se perderia ao apagar a pasta: mudanças não commitadas (e arquivos novos), stash ou commits que
/// nenhuma branch do remoto tem. `None`: nada.
pub(crate) fn unsaved_work(path: &Path) -> anyhow::Result<Option<&'static str>> {
    let mut repo = Repository::open(path)?;
    let mut status = status_options();
    status.include_untracked(true).include_ignored(false);
    if has_changes(&repo, &mut status)? {
        return Ok(Some("há mudanças não commitadas"));
    }
    let mut stashed = false;
    repo.stash_foreach(|_, _, _| {
        stashed = true;
        false
    })?;
    if stashed {
        return Ok(Some("há mudanças guardadas no stash"));
    }
    let mut walk = repo.revwalk()?;
    walk.push_glob("refs/heads/*")?;
    if repo.head().is_ok() {
        walk.push_head()?;
    }
    walk.hide_glob("refs/remotes/*")?;
    Ok(walk.next().is_some().then_some("há commits que não foram enviados"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::Signature;
    use std::fs;

    fn commit(repo: &Repository, file: &str, body: &str, message: &str) -> git2::Oid {
        let dir = repo.workdir().unwrap();
        fs::write(dir.join(file), body).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new(file)).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = Signature::now("Teste", "teste@example.com").unwrap();
        let parents: Vec<_> = repo.head().ok().and_then(|h| h.peel_to_commit().ok()).into_iter().collect();
        let parents: Vec<_> = parents.iter().collect();
        repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parents).unwrap()
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("av-git-{name}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        // No Windows a pasta temporária pode vir com nome curto (`RUNNER~1`); o git devolve o longo.
        crate::paths::canonicalize(&dir).unwrap()
    }

    #[test]
    fn a_varredura_fora_do_git_pula_as_pastas_geradas_e_mostra_bin() {
        let dir = temp_dir("varredura");
        for file in ["bin/rodar.sh", "obj/modelo.txt", "src/a.rs", "scripts/build", "sub/out", "venv/b.py", "out/c.js", "target/d", "sub/vendor/e.go"] {
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }
        // Um arquivo com nome de pasta gerada (`scripts/build`) é código do usuário.
        assert_eq!(file_index(&dir).unwrap().0, ["bin/rodar.sh", "obj/modelo.txt", "scripts/build", "src/a.rs", "sub/out"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn distancia_entre_o_head_e_um_commit_de_fora() {
        let dir = temp_dir("distance");
        let repo = Repository::init(&dir).unwrap();
        let first = commit(&repo, "a.txt", "1", "primeiro");
        commit(&repo, "a.txt", "2", "segundo");
        commit(&repo, "a.txt", "3", "terceiro");
        let short = &first.to_string()[..7];
        let d = distance_to(&dir, short).unwrap().unwrap();
        assert_eq!((d.ahead, d.behind), (2, 0));
        assert_eq!(d.head.len(), 7);
        assert_eq!(distance_to(&dir, &first.to_string()).unwrap().unwrap().ahead, 2);
        // Commit que o clone não tem, ou texto que não é hash: sem resposta, sem erro.
        assert_eq!(distance_to(&dir, "0123456789abcdef0123456789abcdef01234567").unwrap(), None);
        assert_eq!(distance_to(&dir, "HEAD~1").unwrap(), None);
        assert_eq!(distance_to(&dir, "").unwrap(), None);
        let outside = temp_dir("distance-outside");
        assert_eq!(distance_to(&outside, short).unwrap(), None);
    }

    #[test]
    fn ler_o_estado_e_o_diff_nao_regrava_o_indice() {
        let dir = temp_dir("read-only-index");
        let repo = Repository::init(&dir).unwrap();
        commit(&repo, "a.txt", "1", "primeiro");
        // Mesmo conteúdo com outra data: é quando a libgit2 atualizaria o índice por conta própria.
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::File::options().write(true).open(dir.join("a.txt")).unwrap().set_modified(old).unwrap();
        let index = || fs::read(repo.path().join("index")).unwrap();
        let before = index();
        inspect_within(&dir, None).unwrap().unwrap();
        assert_eq!(index(), before, "status");
        let tree = repo.head().unwrap().peel_to_tree().unwrap();
        let diff = repo.diff_tree_to_workdir_with_index(Some(&tree), Some(&mut untracked_options())).unwrap();
        assert_eq!(diff.deltas().len(), 0);
        assert_eq!(index(), before, "diff");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn estado_dos_arquivos_relativo_a_pasta_do_projeto() {
        let dir = temp_dir("file-status");
        let repo = Repository::init(&dir).unwrap();
        fs::create_dir_all(dir.join("app/src")).unwrap();
        for file in ["app/muda.txt", "app/some.txt", "app/igual.txt", "fora.txt"] {
            commit(&repo, file, "1", file);
        }
        fs::write(dir.join("app/muda.txt"), "2").unwrap();
        fs::write(dir.join("fora.txt"), "2").unwrap();
        fs::remove_file(dir.join("app/some.txt")).unwrap();
        fs::write(dir.join("app/src/novo.txt"), "").unwrap();
        fs::write(dir.join("app/no-indice.txt"), "").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("app/no-indice.txt")).unwrap();
        index.write().unwrap();
        let state = |path: &Path| {
            let (files, truncated) = file_status(path).unwrap().unwrap();
            assert!(!truncated);
            files.into_iter().map(|f| (f.path, f.status)).collect::<std::collections::BTreeMap<_, _>>()
        };
        let expected = [("muda.txt", "modified"), ("no-indice.txt", "added"), ("some.txt", "deleted"), ("src/novo.txt", "untracked")];
        assert_eq!(state(&dir.join("app")), expected.map(|(p, s)| (p.to_owned(), s)).into());
        assert_eq!(state(&dir).get("fora.txt"), Some(&"modified"));
        let outside = temp_dir("file-status-outside");
        assert!(file_status(&outside).unwrap().is_none());
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn nao_procura_repositorio_acima_do_limite() {
        let outer = temp_dir("ceiling");
        Repository::init(&outer).unwrap();
        let project = outer.join("pessoal").join("projeto");
        fs::create_dir_all(&project).unwrap();
        assert!(inspect_within(&project, None).unwrap().is_some());
        assert_eq!(inspect_within(&project, Some(&outer)).unwrap(), None);
        // A própria pasta limite ainda pode ser o projeto.
        assert!(inspect_within(&outer, Some(&outer)).unwrap().is_some());
        fs::remove_dir_all(outer).unwrap();
    }

    #[test]
    fn fora_de_repositorio_retorna_none() {
        let dir = temp_dir("none");
        assert_eq!(inspect(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mudancas_do_projeto_ficam_dentro_da_pasta_e_relativas_a_ela() {
        let dir = temp_dir("changes");
        let repo = Repository::init(&dir).unwrap();
        fs::create_dir_all(dir.join("app")).unwrap();
        commit(&repo, "app/a.txt", "1\n", "primeiro");
        commit(&repo, "fora.txt", "1\n", "segundo");
        fs::write(dir.join("app/a.txt"), "2\n").unwrap();
        fs::write(dir.join("app/novo.txt"), "x\n").unwrap();
        fs::write(dir.join("fora.txt"), "2\n").unwrap();

        let (_, paths) = context_status(&dir.join("app"), 1).unwrap().unwrap();
        assert_eq!(paths.entries, [('M', "a.txt".to_owned())]);
        assert_eq!(paths.omitted, 1);
        let todas = working_changes(&dir).unwrap().unwrap();
        assert_eq!(todas.files.len(), 3);
        let app = working_changes(&dir.join("app")).unwrap().unwrap();
        let mut caminhos: Vec<_> = app.files.iter().map(|f| (f.path.as_str(), f.change)).collect();
        caminhos.sort_by_key(|(p, _)| *p);
        assert_eq!(caminhos, [("a.txt", FileChange::Modified), ("novo.txt", FileChange::Added)]);
        assert_eq!(base_text(&dir.join("app"), None, "a.txt").unwrap().as_deref(), Some("1\n"));
        assert_eq!(base_text(&dir.join("app"), None, "novo.txt").unwrap(), None);
        assert!(base_text(&dir.join("app"), None, "../fora.txt").is_err());
        fs::remove_dir_all(&dir).unwrap();

        let solta = temp_dir("changes-none");
        assert_eq!(base_text(&solta, None, "a.txt").unwrap(), None);
        assert_eq!(working_changes(&solta).unwrap(), None);
        fs::remove_dir_all(solta).unwrap();
    }

    #[test]
    fn repositorio_sem_commits_mostra_a_branch() {
        let dir = temp_dir("unborn");
        let repo = Repository::init(&dir).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        fs::write(dir.join("novo.txt"), "x").unwrap();
        let info = inspect(&dir).unwrap().unwrap();
        assert_eq!(info.branch.as_deref(), Some("main"));
        assert_eq!(info.head, None);
        assert_eq!(info.untracked, 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn conta_mudancas_e_distancia_do_upstream() {
        let origin_dir = temp_dir("origin");
        let origin = Repository::init(&origin_dir).unwrap();
        origin.set_head("refs/heads/main").unwrap();
        commit(&origin, "a.txt", "1", "primeiro");

        let dir = temp_dir("clone");
        let repo = Repository::clone(origin_dir.to_str().unwrap(), &dir).unwrap();
        commit(&origin, "a.txt", "2", "no remoto");
        repo.find_remote("origin").unwrap().fetch(&["main"], None, None).unwrap();
        commit(&repo, "b.txt", "local", "local 1");
        commit(&repo, "c.txt", "local", "local 2");

        fs::write(dir.join("a.txt"), "editado").unwrap();
        fs::write(dir.join("d.txt"), "novo").unwrap();
        let mut index = repo.index().unwrap();
        fs::write(dir.join("b.txt"), "preparado").unwrap();
        index.add_path(Path::new("b.txt")).unwrap();
        index.write().unwrap();

        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let info = inspect(&sub).unwrap().unwrap();
        assert_eq!(info.root, dir.to_string_lossy().trim_end_matches('/'));
        assert_eq!(info.branch.as_deref(), Some("main"));
        assert_eq!(info.upstream.as_deref(), Some("origin/main"));
        assert_eq!((info.ahead, info.behind), (2, 1));
        assert_eq!(info.head.as_ref().unwrap().summary, "local 2");
        assert_eq!((info.staged, info.unstaged, info.untracked), (1, 1, 1));
        // No Windows, a pasta de um repositório aberto (o libgit2 segura os packs) não se apaga.
        drop((index, repo, origin));
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(origin_dir).unwrap();
    }

    fn repo_with_commit(name: &str) -> (std::path::PathBuf, Repository) {
        let dir = crate::paths::canonicalize(temp_dir(name)).unwrap();
        let repo = Repository::init(&dir).unwrap();
        // Checkout igual em todo sistema: sem isto, o `core.autocrlf=true` global do Git do Windows (que o libgit2
        // lê) poria CRLF nos arquivos que o merge escreve.
        repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        commit(&repo, "a.txt", "um\ndois\n", "primeiro");
        (dir, repo)
    }

    fn worktree(dir: &Path, id: &str) -> TaskWorktree {
        let wt = create_worktree(dir, &temp_dir("wt").join(id), id).unwrap();
        assert_eq!(wt.dir, wt.path);
        wt
    }

    #[test]
    fn worktree_isola_as_mudancas_e_o_review_mostra_o_diff() {
        let (dir, repo) = repo_with_commit("wt-review");
        fs::create_dir_all(dir.join("sub")).unwrap();
        let wt = create_worktree(&dir.join("sub"), &temp_dir("wt").join("av-1"), "1");
        // `sub` não tem arquivo rastreado, então não existe na worktree; a pasta do agent é criada à parte.
        let wt = wt.unwrap();
        assert_eq!((wt.name.as_str(), wt.branch.as_str()), ("av-1", "av/1"));
        assert!(Path::new(&wt.dir).ends_with("av-1/sub"), "{}", wt.dir);
        assert_eq!(wt.base, repo.head().unwrap().target().unwrap().to_string());

        let root = Path::new(&wt.path);
        fs::write(root.join("a.txt"), "um\ntrês\n").unwrap();
        fs::write(root.join("novo.txt"), "novo\n").unwrap();
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "um\ndois\n");

        let review = review(&wt).unwrap();
        assert_eq!(review.target_branch.as_deref(), Some("main"));
        assert_eq!((review.additions, review.deletions), (2, 1));
        let novo = review.files.iter().find(|f| f.path == "novo.txt").unwrap();
        assert_eq!(novo.change, FileChange::Added);
        let a = review.files.iter().find(|f| f.path == "a.txt").unwrap();
        assert_eq!(a.change, FileChange::Modified);
        assert!(a.patch.contains("-dois") && a.patch.contains("+três"));

        remove_worktree(&wt).unwrap();
        assert!(!root.exists());
        assert!(repo.find_branch("av/1", BranchType::Local).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Um repositório em `main` com a branch `versao`, que tem um commit só dela.
    fn repo_with_version(name: &str) -> (std::path::PathBuf, Repository) {
        let (dir, repo) = repo_with_commit(name);
        {
            let first = repo.head().unwrap().peel_to_commit().unwrap();
            repo.branch("versao", &first, false).unwrap();
            repo.set_head("refs/heads/versao").unwrap();
            commit(&repo, "versao.txt", "2\n", "só da versão");
            repo.set_head("refs/heads/main").unwrap();
            repo.checkout_head(Some(CheckoutBuilder::new().force().remove_untracked(true))).unwrap();
        }
        (dir, repo)
    }

    fn worktree_from(dir: &Path, id: &str, base: &str) -> TaskWorktree {
        create_worktree_from(dir, &temp_dir("wt").join(id), id, Some(base)).unwrap()
    }

    #[test]
    fn worktree_de_outra_branch_volta_para_ela_sem_mexer_na_pasta() {
        let (dir, repo) = repo_with_version("wt-base");
        let tip = |name: &str| repo.find_branch(name, BranchType::Local).unwrap().get().target().unwrap();
        let main = tip("main");
        let wt = worktree_from(&dir, "base1", "versao");
        assert_eq!((wt.base.as_str(), wt.target.as_deref()), (tip("versao").to_string().as_str(), Some("versao")));
        fs::write(Path::new(&wt.path).join("b.txt"), "b\n").unwrap();
        // No caminho do merge, se ele fosse na pasta do projeto.
        fs::write(dir.join("b.txt"), "meu\n").unwrap();

        let seen = review(&wt).unwrap();
        assert_eq!(seen.target_branch.as_deref(), Some("versao"));
        assert_eq!(seen.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["b.txt"], "o commit da versão não é da tarefa");
        let check = merge_check(&wt).unwrap();
        assert_eq!((check.conflicts.len(), check.local_changes.len()), (0, 0));

        let done = merge(&wt, "b").unwrap();
        assert_eq!((tip("versao"), tip("main")), (done, main));
        assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "meu\n");
        assert!(!dir.join("versao.txt").exists());
        remove_worktree(&wt).unwrap();
    }

    #[test]
    fn a_branch_de_destino_aberta_no_projeto_atualiza_a_pasta_e_em_outra_pasta_recusa() {
        let (dir, repo) = repo_with_version("wt-base-aberta");
        let wt = worktree_from(&dir, "base2", "versao");
        fs::write(Path::new(&wt.path).join("b.txt"), "b\n").unwrap();

        let other = temp_dir("wt").join("outra");
        let branch = repo.find_branch("versao", BranchType::Local).unwrap();
        let mut options = WorktreeAddOptions::new();
        options.reference(Some(branch.get()));
        let tree = repo.worktree("outra", &other, Some(&options)).unwrap();
        for refused in [merge_check(&wt).map(drop), merge(&wt, "b").map(drop)] {
            assert!(matches!(&refused, Err(GitError::Invalid(why)) if why.contains("aberta em outra pasta")), "{refused:?}");
        }
        assert!(Repository::open(&wt.path).unwrap().head().unwrap().target().unwrap().to_string() == wt.base, "nada virou commit");

        fs::remove_dir_all(&other).unwrap();
        tree.prune(None).unwrap();
        repo.set_head("refs/heads/versao").unwrap();
        repo.checkout_head(Some(CheckoutBuilder::new().force())).unwrap();
        merge(&wt, "b").unwrap();
        assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "b\n");
    }

    #[test]
    fn lista_as_branches_e_parte_da_remota() {
        let (origin_dir, origin) = repo_with_version("branches-origem");
        let dir = temp_dir("branches");
        let repo = Repository::clone(origin_dir.to_str().unwrap(), &dir).unwrap();
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("av/12345678", &head, false).unwrap();
        let mut names: Vec<_> = branches(&dir).unwrap().unwrap().into_iter().map(|b| (b.name, b.remote)).collect();
        names.sort();
        assert_eq!(names, [("main".to_owned(), false), ("origin/versao".to_owned(), true)]);
        assert_eq!(branches(&temp_dir("sem-git")).unwrap(), None);

        let wt = worktree_from(&dir, "base3", "origin/versao");
        let tip = origin.find_branch("versao", BranchType::Local).unwrap().get().target().unwrap();
        assert_eq!((wt.base, wt.target.as_deref()), (tip.to_string(), Some("versao")));
        let missing = create_worktree_from(&dir, &temp_dir("wt").join("x"), "x", Some("sumiu"));
        assert!(matches!(missing, Err(GitError::Invalid(why)) if why.contains("sumiu")));
    }

    #[test]
    fn rebase_na_branch_que_so_existe_no_remoto_nao_traz_o_trabalho_dos_outros() {
        let (origin_dir, origin) = repo_with_version("so-no-remoto");
        let dir = temp_dir("so-no-remoto-clone");
        // O clone não herda o `core.autocrlf` do repositório de teste, e o do Git do Windows mudaria os arquivos da versão.
        Repository::clone(origin_dir.to_str().unwrap(), &dir).unwrap().config().unwrap().set_bool("core.autocrlf", false).unwrap();
        let wt = worktree_from(&dir, "base4", "origin/versao");
        save(&wt, "b.txt", "b\n");
        git(&origin_dir.display().to_string(), &["checkout", "-q", "versao"]);
        commit(&origin, "dos-outros.txt", "x\n", "de outra pessoa");
        git(&wt.path, &["fetch", "-q"]);
        git(&wt.path, &["rebase", "-q", "origin/versao"]);
        let seen = review(&wt).unwrap();
        assert_eq!(seen.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["b.txt"]);
    }

    #[test]
    fn merge_faz_fast_forward_e_atualiza_a_pasta_do_projeto() {
        let (dir, repo) = repo_with_commit("wt-ff");
        let mut wt = worktree(&dir, "av-2");
        fs::write(Path::new(&wt.path).join("a.txt"), "um\ntrês\n").unwrap();
        fs::remove_file(Path::new(&wt.path).join("a.txt")).unwrap();
        fs::write(Path::new(&wt.path).join("b.txt"), "b\n").unwrap();
        // Mudança local do projeto em outro arquivo sobrevive ao merge.
        fs::write(dir.join("local.txt"), "meu\n").unwrap();

        let commit_id = merge(&wt, "troca a por b").unwrap();
        assert_eq!(repo.head().unwrap().target().unwrap(), commit_id);
        assert!(!dir.join("a.txt").exists());
        assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "b\n");
        assert_eq!(fs::read_to_string(dir.join("local.txt")).unwrap(), "meu\n");
        assert_eq!(repo.head().unwrap().peel_to_commit().unwrap().summary().unwrap(), Some("troca a por b"));

        remove_worktree(&wt).unwrap();
        wt.state = WorktreeState::Merged;
        wt.commit = Some(commit_id.to_string());
        let after = review(&wt).unwrap();
        assert_eq!(after.files.len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn remover_a_worktree_de_novo_leva_o_que_a_falha_deixou() {
        let (dir, repo) = repo_with_commit("wt-limpeza");
        let wt = worktree(&dir, "ab12cd34");
        // A falha no meio leva o conteúdo, com o `.git`, e deixa a pasta presa.
        fs::remove_dir_all(&wt.path).unwrap();
        fs::create_dir_all(Path::new(&wt.path).join("sobra")).unwrap();
        remove_worktree(&wt).unwrap();
        assert!(!Path::new(&wt.path).exists());
        assert!(repo.find_worktree(&wt.name).is_err() && repo.find_branch(&wt.branch, BranchType::Local).is_err());
        // Sem registro no repositório, uma pasta qualquer naquele caminho não é nossa.
        fs::create_dir_all(&wt.path).unwrap();
        remove_worktree(&wt).unwrap();
        assert!(Path::new(&wt.path).exists());
        fs::remove_dir_all(&wt.path).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn merge_com_historico_divergente_cria_commit_de_merge() {
        let (dir, repo) = repo_with_commit("wt-merge");
        let wt = worktree(&dir, "av-3");
        fs::write(Path::new(&wt.path).join("b.txt"), "da tarefa\n").unwrap();
        commit(&repo, "c.txt", "do projeto\n", "segundo");

        let theirs = merge(&wt, "adiciona b").unwrap();
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.parent_count(), 2);
        assert_eq!(head.parent_id(1).unwrap(), theirs);
        assert!(dir.join("b.txt").exists() && dir.join("c.txt").exists());
        assert_eq!(inspect(&dir).unwrap().unwrap().unstaged, 0);
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn merge_recusa_conflito_e_mudanca_local_sem_alterar_o_projeto() {
        let (dir, repo) = repo_with_commit("wt-conflict");
        let wt = worktree(&dir, "av-4");
        fs::write(Path::new(&wt.path).join("a.txt"), "da tarefa\n").unwrap();

        // Mudança local sem commit no mesmo arquivo.
        fs::write(dir.join("a.txt"), "local\n").unwrap();
        let before = repo.head().unwrap().target().unwrap();
        assert!(matches!(merge(&wt, "muda a"), Err(GitError::Conflict(_))));
        assert_eq!(repo.head().unwrap().target().unwrap(), before);
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "local\n");

        // Commit divergente no mesmo trecho.
        commit(&repo, "a.txt", "do projeto\n", "segundo");
        let before = repo.head().unwrap().target().unwrap();
        let err = merge(&wt, "muda a").unwrap_err();
        assert!(matches!(&err, GitError::Conflict(m) if m.contains("a.txt")), "{err}");
        assert_eq!(repo.head().unwrap().target().unwrap(), before);
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "do projeto\n");
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn merge_check_preve_o_merge_sem_gravar_nada() {
        let (dir, repo) = repo_with_commit("wt-check");
        let wt = worktree(&dir, "av-5");
        let root = Path::new(&wt.path);
        assert_eq!(merge_check(&wt).unwrap().files, 0);

        fs::write(root.join("a.txt"), "da tarefa\n").unwrap();
        fs::write(root.join("novo.txt"), "novo\n").unwrap();
        let count = |repo: &Repository| {
            let mut n = 0;
            repo.odb().unwrap().foreach(|_| { n += 1; true }).unwrap();
            n
        };
        let index_path = Repository::open(root).unwrap().path().join("index");
        let before = (count(&Repository::open(&dir).unwrap()), fs::read(&index_path).unwrap(), repo.head().unwrap().target());
        let clean = merge_check(&wt).unwrap();
        assert_eq!((clean.files, clean.additions, clean.deletions), (2, 2, 2));
        assert_eq!(clean.target_branch.as_deref(), Some("main"));
        assert!(clean.conflicts.is_empty() && clean.local_changes.is_empty());
        let after = (count(&Repository::open(&dir).unwrap()), fs::read(&index_path).unwrap(), repo.head().unwrap().target());
        assert_eq!(before, after, "a simulação não grava objeto, índice nem branch");

        // Mudança local em arquivo que o merge tocaria; em outro arquivo, não atrapalha.
        fs::write(dir.join("a.txt"), "local\n").unwrap();
        fs::write(dir.join("outro.txt"), "meu\n").unwrap();
        assert_eq!(merge_check(&wt).unwrap().local_changes, ["a.txt"]);
        assert!(matches!(merge(&wt, "muda a"), Err(GitError::Conflict(_))));

        // Commit divergente no mesmo trecho.
        commit(&repo, "a.txt", "do projeto\n", "segundo");
        let check = merge_check(&wt).unwrap();
        assert_eq!(check.conflicts, ["a.txt"]);
        assert!(matches!(merge(&wt, "muda a"), Err(GitError::Conflict(_))));
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    /// O HEAD da worktree e o do projeto, que uma recusa não muda.
    fn heads(wt: &TaskWorktree) -> [Oid; 2] {
        [&wt.path, &wt.repo].map(|path| Repository::open(path).unwrap().head().unwrap().peel_to_commit().unwrap().id())
    }

    #[test]
    fn conflito_e_rebase_pela_metade_sao_recusados_sem_gravar_nada() {
        for rebase in [false, true] {
            let (dir, repo) = repo_with_commit("pela-metade");
            let wt = worktree(&dir, "pela-metade");
            let file = Path::new(&wt.path).join("a.txt");
            if rebase {
                save(&wt, "a.txt", "da tarefa\n");
                save(&wt, "depois.txt", "o segundo commit\n");
                commit(&repo, "a.txt", "do projeto\n", "a main andou");
                git_para(&wt.path, &["rebase", "main"]);
            } else {
                // O projeto não andou: sem a conferência, seria um fast-forward com as marcas do conflito.
                fs::write(&file, "guardado\n").unwrap();
                git(&wt.path, &["stash", "-q"]);
                save(&wt, "a.txt", "da tarefa\n");
                git_para(&wt.path, &["stash", "pop"]);
            }
            let refused = |what: &str| {
                let before = heads(&wt);
                for err in [merge_check(&wt).unwrap_err(), merge(&wt, "muda a").unwrap_err()] {
                    assert!(matches!(&err, GitError::Conflict(m) if m.contains(what)), "{err}");
                }
                assert_eq!(heads(&wt), before);
            };
            refused("não resolvidos na worktree da tarefa: a.txt");
            assert!(Repository::open(&wt.path).unwrap().index().unwrap().has_conflicts(), "a recusa não marca o conflito como resolvido");
            if rebase {
                // Resolvido, mas sem o `rebase --continue`: o segundo commit ainda não está no HEAD.
                fs::write(&file, "resolvido\n").unwrap();
                git(&wt.path, &["add", "-A"]);
                refused("rebase pela metade");
                let start = start_point(&wt).unwrap();
                assert!(unchanged(&wt, &format!("{start}:{}", repo.find_commit(start).unwrap().tree_id())).is_err());
                git(&wt.path, &["rebase", "--continue"]);
                assert!(merge_check(&wt).unwrap().conflicts.is_empty());
                merge(&wt, "muda a").unwrap();
                assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "resolvido\n");
                assert!(dir.join("depois.txt").exists());
            }
            // Descartar não depende de o agent ter terminado.
            remove_worktree(&wt).unwrap();
            assert!(!Path::new(&wt.path).exists());
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn merge_resolvido_sem_commit_leva_os_dois_pais() {
        let (dir, repo) = repo_with_commit("merge-solto");
        let wt = worktree(&dir, "merge-solto");
        save(&wt, "a.txt", "da tarefa\n");
        let main = commit(&repo, "a.txt", "do projeto\n", "a main andou");
        git_para(&wt.path, &["merge", "main"]);
        fs::write(Path::new(&wt.path).join("a.txt"), "dos dois\n").unwrap();
        git(&wt.path, &["add", "-A"]);
        assert!(merge_check(&wt).unwrap().conflicts.is_empty());

        // A main andou de novo no mesmo trecho: a recusa deixa o merge do agent como estava.
        let again = commit(&repo, "a.txt", "do projeto, outra vez\n", "de novo");
        let before = heads(&wt);
        assert_eq!(merge_check(&wt).unwrap().conflicts, ["a.txt"]);
        assert!(matches!(merge(&wt, "muda a"), Err(GitError::Conflict(_))));
        assert_eq!(heads(&wt), before);
        assert_eq!(Repository::open(&wt.path).unwrap().state(), git2::RepositoryState::Merge);

        git(&dir.display().to_string(), &["reset", "-q", "--hard", &main.to_string()]);
        assert_ne!(again, main);
        let done = merge(&wt, "muda a").unwrap();
        let parents: Vec<_> = repo.find_commit(done).unwrap().parent_ids().collect();
        assert_eq!(parents, [before[0], main]);
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "dos dois\n");
        assert_eq!(Repository::open(&wt.path).unwrap().state(), git2::RepositoryState::Clean);
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn trabalho_que_so_existe_no_submodulo_da_worktree_segura_o_merge() {
        let (lib, _) = repo_with_commit("submodulo-lib");
        let (dir, _) = repo_with_commit("submodulo");
        let project = dir.display().to_string();
        git(&project, &["submodule", "add", "-q", &lib.display().to_string(), "lib"]);
        git(&project, &["commit", "-q", "-m", "submódulo"]);

        // Sem inicializar, e inicializado sem mexer, nada muda.
        for init in [false, true] {
            let wt = worktree(&dir, &format!("submodulo-{init}"));
            if init {
                git(&wt.path, &["submodule", "update", "-q", "--init"]);
            }
            fs::write(Path::new(&wt.path).join(format!("{init}.txt")), "x\n").unwrap();
            merge_check(&wt).unwrap();
            merge(&wt, "x").unwrap();
            remove_worktree(&wt).unwrap();
        }

        let wt = worktree(&dir, "submodulo");
        git(&wt.path, &["submodule", "update", "-q", "--init"]);
        fs::write(Path::new(&wt.path).join("b.txt"), "b\n").unwrap();
        let inner = format!("{}/lib", wt.path);
        fs::write(Path::new(&inner).join("a.txt"), "da tarefa\n").unwrap();
        let refused = |what: &str| {
            let before = heads(&wt);
            for err in [merge_check(&wt).unwrap_err(), merge(&wt, "lib").unwrap_err()] {
                assert!(matches!(&err, GitError::Invalid(m) if m.contains(what) && m.contains("lib")), "{err}");
            }
            assert_eq!(heads(&wt), before);
        };
        refused("há mudanças sem commit dentro do submódulo");
        git(&inner, &["commit", "-q", "-a", "-m", "muda a"]);
        refused("só existe na worktree");
        // Com o submódulo do projeto fora do lugar, quem diz são as branches do remoto.
        fs::remove_dir_all(dir.join("lib")).unwrap();
        fs::create_dir(dir.join("lib")).unwrap();
        refused("só existe na worktree");
        git(&inner, &["push", "-q", "origin", "HEAD:refs/heads/da-tarefa"]);
        merge_check(&wt).unwrap();
        merge(&wt, "lib").unwrap();
        remove_worktree(&wt).unwrap();
        for dir in [dir, lib] {
            fs::remove_dir_all(dir).unwrap();
        }
    }

    /// A junção de passos em paralelo leva só o ponteiro do submódulo: o commit que ele aponta ficaria para trás.
    #[test]
    fn juntar_nao_leva_o_ponteiro_de_um_commit_que_so_existe_no_submodulo_de_origem() {
        let (lib, _) = repo_with_commit("juntar-lib");
        let (dir, _) = repo_with_commit("juntar-submodulo");
        let project = dir.display().to_string();
        git(&project, &["submodule", "add", "-q", &lib.display().to_string(), "lib"]);
        git(&project, &["commit", "-q", "-m", "submódulo"]);
        let from = worktree(&dir, "juntar-de");
        let into = worktree(&dir, "juntar-para");
        git(&from.path, &["submodule", "update", "-q", "--init"]);
        let inner = format!("{}/lib", from.path);
        fs::write(Path::new(&inner).join("a.txt"), "do passo\n").unwrap();
        let before = heads(&into);
        let refused = |what: &str| {
            let err = carry(&from, &into, "passo").unwrap_err();
            assert!(matches!(&err, GitError::Conflict(m) if m.contains(what) && m.contains("lib")), "{err}");
            assert_eq!(heads(&into), before);
        };
        refused("há mudanças sem commit dentro do submódulo");
        git(&inner, &["commit", "-q", "-a", "-m", "muda a"]);
        refused("só existe na worktree");
        // Enviado, o commit está ao alcance de quem vem depois.
        git(&inner, &["push", "-q", "origin", "HEAD:refs/heads/do-passo"]);
        carry(&from, &into, "passo").unwrap();
        for wt in [from, into] {
            remove_worktree(&wt).unwrap();
        }
        for dir in [dir, lib] {
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn arquivo_fora_do_sparse_checkout_nao_e_mudanca_e_o_apagado_de_verdade_e() {
        let (dir, repo) = repo_with_commit("esparso");
        for folder in ["dentro", "fora"] {
            fs::create_dir(dir.join(folder)).unwrap();
            fs::write(dir.join(folder).join("x.txt"), format!("{folder}\n")).unwrap();
        }
        let path = dir.display().to_string();
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-q", "-m", "pastas"]);
        let mirror = temp_dir("esparso-espelho");
        let remote = Repository::clone(&path, &mirror).unwrap();
        git(&path, &["sparse-checkout", "set", "--cone", "dentro"]);
        assert!(!dir.join("fora/x.txt").exists());

        let info = inspect(&dir).unwrap().unwrap();
        assert_eq!((info.staged, info.unstaged, info.untracked), (0, 0, 0));
        assert_eq!(mudancas(&working_changes(&dir).unwrap().unwrap()), []);
        assert_ne!(unsaved_work(&dir).unwrap(), Some("há mudanças não commitadas"));
        commit(&remote, "a.txt", "do remoto\n", "novidade");
        let report = pull_from_mirror(&dir, &mirror, false).unwrap();
        assert_eq!((report.updated, report.kept), (true, None));
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "do remoto\n");
        assert!(!dir.join("fora/x.txt").exists());

        fs::remove_file(dir.join("dentro/x.txt")).unwrap();
        assert_eq!(inspect(&dir).unwrap().unwrap().unstaged, 1);
        assert_eq!(mudancas(&working_changes(&dir).unwrap().unwrap()), [("dentro/x.txt", FileChange::Deleted)]);
        assert_eq!(unsaved_work(&dir).unwrap(), Some("há mudanças não commitadas"));
        drop(repo);
        for dir in [dir, mirror] {
            fs::remove_dir_all(dir).unwrap();
        }
    }

    /// Um projeto com as pastas `dentro` e `fora`, cada uma com `x.txt`.
    fn duas_pastas(name: &str) -> (std::path::PathBuf, Repository) {
        let (dir, repo) = repo_with_commit(name);
        for folder in ["dentro", "fora"] {
            fs::create_dir(dir.join(folder)).unwrap();
            fs::write(dir.join(folder).join("x.txt"), format!("{folder}\n")).unwrap();
        }
        fs::write(dir.join("fora/y.txt"), "y\n").unwrap();
        let path = dir.display().to_string();
        git(&path, &["add", "-A"]);
        git(&path, &["commit", "-q", "-m", "pastas"]);
        (dir, repo)
    }

    fn saida(dir: &str, args: &[&str]) -> String {
        String::from_utf8_lossy(&run_git(dir, args).stdout).into_owned()
    }

    #[test]
    fn mescla_o_que_a_tarefa_mudou_fora_do_sparse_checkout_do_projeto() {
        let (dir, repo) = duas_pastas("esparso-mescla");
        let path = dir.display().to_string();
        git(&path, &["sparse-checkout", "set", "--cone", "dentro"]);
        let wt = create_worktree(&dir, &temp_dir("wt").join("sm1"), "sm1").unwrap();
        fs::write(Path::new(&wt.path).join("fora/x.txt"), "mudou fora\n").unwrap();
        fs::write(Path::new(&wt.path).join("dentro/x.txt"), "mudou dentro\n").unwrap();
        fs::remove_file(Path::new(&wt.path).join("fora/y.txt")).unwrap();

        assert_eq!(merge_check(&wt).unwrap().local_changes, Vec::<String>::new());
        merge(&wt, "nas duas pastas").unwrap();

        assert_eq!(fs::read_to_string(dir.join("dentro/x.txt")).unwrap(), "mudou dentro\n");
        assert!(!dir.join("fora").exists(), "o que está fora do sparse checkout continua fora da pasta");
        assert_eq!(saida(&path, &["show", "HEAD:fora/x.txt"]), "mudou fora\n");
        assert_eq!(saida(&path, &["ls-files", "-v", "fora"]), "S fora/x.txt\n");
        assert_eq!(saida(&path, &["status", "--porcelain"]), "");
        remove_worktree(&wt).unwrap();
        drop(repo);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sparse_checkout_na_worktree_da_tarefa_nao_apaga_o_resto_do_projeto() {
        let (dir, repo) = duas_pastas("esparso-tarefa");
        let path = dir.display().to_string();
        let wt = create_worktree(&dir, &temp_dir("wt").join("sm2"), "sm2").unwrap();
        // O agent encolhe a própria worktree para trabalhar numa pasta só.
        git(&wt.path, &["sparse-checkout", "set", "--cone", "dentro"]);
        assert!(!Path::new(&wt.path).join("fora").exists());
        fs::write(Path::new(&wt.path).join("dentro/x.txt"), "mudou dentro\n").unwrap();

        assert_eq!(paths(&review(&wt).unwrap()), ["dentro/x.txt"]);
        assert!(!String::from_utf8_lossy(&patch(&wt).unwrap()).contains("fora/"));
        let before = snapshot_tree(&wt).unwrap();
        assert_eq!(paths(&review_since(&wt, &before).unwrap()), Vec::<&str>::new());
        merge(&wt, "só dentro").unwrap();

        assert_eq!(fs::read_to_string(dir.join("fora/x.txt")).unwrap(), "fora\n");
        assert_eq!(fs::read_to_string(dir.join("fora/y.txt")).unwrap(), "y\n");
        assert_eq!(fs::read_to_string(dir.join("dentro/x.txt")).unwrap(), "mudou dentro\n");
        assert_eq!(saida(&path, &["ls-tree", "-r", "--name-only", "HEAD", "fora"]), "fora/x.txt\nfora/y.txt\n");
        remove_worktree(&wt).unwrap();
        drop(repo);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pasta_com_colchetes_no_nome_lista_os_arquivos_novos() {
        let (dir, _repo) = repo_with_commit("colchetes");
        let folder = dir.join("rotas [1]");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("nova.ts"), "x\n").unwrap();
        assert_eq!(file_index(&folder).unwrap().0, ["nova.ts"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mesclar_nao_perde_os_commits_da_branch_que_a_worktree_deixou_para_tras() {
        let (dir, repo) = repo_with_commit("fora-da-branch");
        let wt = worktree(&dir, "fb1");
        fs::write(Path::new(&wt.path).join("a.txt"), "do agent\n").unwrap();
        git(&wt.path, &["commit", "-qam", "do agent"]);
        // O agent volta ao commit de partida para conferir algo e encerra o turno ali.
        git(&wt.path, &["checkout", "-q", "--detach", &wt.base]);
        fs::write(Path::new(&wt.path).join("b.txt"), "solto\n").unwrap();

        let error = merge(&wt, "tarefa").unwrap_err().to_string();
        assert!(error.contains("av/fb1"), "{error}");
        assert!(merge_check(&wt).is_err());

        assert!(!dir.join("b.txt").exists(), "a recusa não mescla nada");
        git(&wt.path, &["checkout", "-q", "av/fb1"]);
        merge(&wt, "tarefa").unwrap();
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "do agent\n");
        remove_worktree(&wt).unwrap();
        drop(repo);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn juntar_passos_nao_deixa_para_tras_os_commits_da_branch() {
        let (dir, _) = repo_with_commit("juntar-fora");
        let (from, into) = (worktree(&dir, "jf1"), worktree(&dir, "jf2"));
        fs::write(Path::new(&from.path).join("a.txt"), "do passo\n").unwrap();
        git(&from.path, &["commit", "-qam", "do passo"]);
        git(&from.path, &["checkout", "-q", "--detach", &from.base]);
        fs::write(Path::new(&from.path).join("b.txt"), "solto\n").unwrap();

        let error = carry(&from, &into, "passo").unwrap_err();
        assert!(matches!(&error, GitError::Conflict(why) if why.contains("av/jf1")), "{error}");
        assert!(!Path::new(&into.path).join("b.txt").exists());

        git(&from.path, &["checkout", "-q", "av/jf1"]);
        carry(&from, &into, "passo").unwrap();
        assert_eq!(fs::read_to_string(Path::new(&into.path).join("a.txt")).unwrap(), "do passo\n");
        assert!(Path::new(&into.path).join("b.txt").exists());
        for wt in [from, into] {
            remove_worktree(&wt).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn merges_ao_mesmo_tempo_nao_apagam_um_ao_outro() {
        let (dir, repo) = repo_with_commit("juntos");
        let trees: Vec<_> = (0..4).map(|n| worktree(&dir, &format!("jt{n}"))).collect();
        for wt in &trees {
            fs::write(Path::new(&wt.path).join(format!("{}.txt", wt.name)), "da tarefa\n").unwrap();
        }
        let start = std::sync::Barrier::new(trees.len());
        std::thread::scope(|scope| {
            for wt in &trees {
                scope.spawn(|| {
                    start.wait();
                    merge(wt, &wt.name).unwrap();
                });
            }
        });
        let tree = repo.head().unwrap().peel_to_tree().unwrap();
        for wt in &trees {
            let file = format!("{}.txt", wt.name);
            assert!(tree.get_name(&file).is_some() && dir.join(&file).exists(), "{file} sumiu");
            remove_worktree(wt).unwrap();
        }
        assert_eq!(inspect(&dir).unwrap().unwrap().unstaged, 0);
        fs::remove_dir_all(dir).unwrap();
    }

    /// O usuário commita na pasta do projeto enquanto o merge ensaia: o commit dele fica.
    #[test]
    fn commit_feito_durante_o_merge_continua_na_branch() {
        let (dir, repo) = repo_with_commit("no-meio");
        let wt = worktree(&dir, "nm1");
        fs::write(Path::new(&wt.path).join("b.txt"), "da tarefa\n").unwrap();
        let theirs = commit_all(&include::open(&wt.path).unwrap(), "tarefa", None).unwrap();
        // O destino lido antes do commit, como no começo do merge.
        let into = receiver(&repo, &wt).unwrap();
        let mine = commit(&repo, "meu.txt", "meu\n", "do usuário");
        merge_commit(&repo, &into, theirs, &wt.branch, "tarefa", |_, paths| paths.to_owned()).unwrap();
        let head = repo.refname_to_id("HEAD").unwrap();
        assert!(repo.graph_descendant_of(head, mine).unwrap() && repo.graph_descendant_of(head, theirs).unwrap());
        assert!(dir.join("meu.txt").exists() && dir.join("b.txt").exists());

        // Se ele chega depois da conta, a referência não sai do lugar, e a pasta também não.
        let moved = move_branch(&repo, "refs/heads/main", mine, theirs, "velho", || panic!("a pasta não muda")).unwrap();
        assert!(!moved && repo.refname_to_id("HEAD").unwrap() == head);
        // Com ela travada, outro git não grava no meio.
        let next = repo.find_commit(head).unwrap();
        let sig = signature(&repo).unwrap();
        let made = repo.commit(None, &sig, &sig, "novo", &next.tree().unwrap(), &[&next]).unwrap();
        let other = Repository::open(&dir).unwrap();
        assert!(move_branch(&repo, "refs/heads/main", head, made, "trava", || {
            assert!(other.reference("refs/heads/main", mine, true, "por fora").is_err());
            Ok(())
        }).unwrap());
        assert_eq!(repo.refname_to_id("HEAD").unwrap(), made);
        let log = repo.reflog("HEAD").unwrap();
        assert_eq!(log.get(0).unwrap().message().unwrap(), Some("trava"), "o histórico do HEAD também conta a mudança");
        drop(into);
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn worktree_exige_repositorio_com_commits() {
        let dir = temp_dir("wt-none");
        assert!(matches!(create_worktree(&dir, &dir.join("x"), "av-5"), Err(GitError::Invalid(_))));
        Repository::init(&dir).unwrap();
        assert!(matches!(create_worktree(&dir, &temp_dir("wt").join("av-5"), "av-5"), Err(GitError::Invalid(_))));
        fs::remove_dir_all(dir).unwrap();
    }

    /// O projeto ignora `config.json` e tem o dele; a worktree tira a regra e cria outro.
    fn ignorado_no_caminho(name: &str, project: &str, task: &str) -> (std::path::PathBuf, Repository, TaskWorktree) {
        let (dir, repo) = repo_with_commit(name);
        commit(&repo, ".gitignore", "config*\n", "ignora");
        let wt = worktree(&dir, name);
        for (root, file, body) in [(dir.as_path(), project, "SEGREDO LOCAL\n"), (Path::new(&wt.path), task, "{}\n")] {
            fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            fs::write(root.join(file), body).unwrap();
        }
        fs::write(Path::new(&wt.path).join(".gitignore"), "outro\n").unwrap();
        fs::write(Path::new(&wt.path).join("a.txt"), "da tarefa\n").unwrap();
        (dir, repo, wt)
    }

    #[test]
    fn merge_recusa_sobrescrever_arquivo_ignorado_do_projeto() {
        // O mesmo caminho, um arquivo no lugar de uma pasta e uma pasta no lugar de um arquivo.
        for (n, (project, task)) in
            [("config.json", "config.json"), ("config", "config/a.json"), ("config/b.json", "config")].into_iter().enumerate()
        {
            let (dir, repo, wt) = ignorado_no_caminho(&format!("wt-ignored-{n}"), project, task);
            let before = repo.head().unwrap().target().unwrap();
            assert_eq!(merge_check(&wt).unwrap().local_changes, [project]);
            let err = merge(&wt, "cria a configuração").unwrap_err();
            assert!(matches!(&err, GitError::Conflict(m) if m.contains(project)), "{err}");
            assert_eq!(fs::read_to_string(dir.join(project)).unwrap(), "SEGREDO LOCAL\n");
            assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "um\ndois\n", "nada foi tocado");
            assert_eq!(repo.head().unwrap().target().unwrap(), before);
            // Tirado do caminho, o merge passa.
            fs::remove_file(dir.join(project)).unwrap();
            assert!(merge_check(&wt).unwrap().local_changes.is_empty());
            merge(&wt, "cria a configuração").unwrap();
            assert_eq!(fs::read_to_string(dir.join(task)).unwrap(), "{}\n");
            remove_worktree(&wt).unwrap();
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn atualizar_do_espelho_nao_sobrescreve_arquivo_ignorado() {
        let (dir, repo) = repo_with_commit("pull-ignored");
        commit(&repo, ".gitignore", "config.json\n", "ignora");
        let mirror = temp_dir("pull-ignored-mirror");
        let remote = Repository::clone(dir.to_str().unwrap(), &mirror).unwrap();
        commit(&remote, ".gitignore", "outro\n", "libera");
        commit(&remote, "config.json", "{}\n", "configuração");
        fs::write(dir.join("config.json"), "SEGREDO LOCAL\n").unwrap();
        let before = repo.head().unwrap().target().unwrap();
        let report = pull_from_mirror(&dir, &mirror, false).unwrap();
        assert_eq!((report.updated, report.kept), (false, Some(PullKept::LocalChanges)));
        assert_eq!(fs::read_to_string(dir.join("config.json")).unwrap(), "SEGREDO LOCAL\n");
        assert_eq!(fs::read_to_string(dir.join(".gitignore")).unwrap(), "config.json\n");
        assert_eq!(repo.head().unwrap().target().unwrap(), before);
        for dir in [dir, mirror] {
            fs::remove_dir_all(dir).unwrap();
        }
    }

    fn mudancas(review: &TaskReview) -> Vec<(&str, FileChange)> {
        review.files.iter().map(|f| (f.path.as_str(), f.change)).collect()
    }

    #[test]
    fn diff_do_turno_nao_apaga_o_arquivo_novo_do_turno_anterior() {
        let (dir, _) = repo_with_commit("turno-novo");
        let wt = worktree(&dir, "turno-novo");
        let root = Path::new(&wt.path);
        fs::write(root.join("novo.txt"), "um\n").unwrap();
        let foto = snapshot_tree(&wt).unwrap();
        fs::write(root.join("a.txt"), "outro\n").unwrap();
        assert_eq!(mudancas(&review_since(&wt, &foto).unwrap()), [("a.txt", FileChange::Modified)]);
        fs::write(root.join("novo.txt"), "um\ndois\n").unwrap();
        let review = review_since(&wt, &foto).unwrap();
        assert_eq!(mudancas(&review), [("a.txt", FileChange::Modified), ("novo.txt", FileChange::Modified)]);
        assert_eq!((review.files[1].additions, review.files[1].deletions), (1, 0));
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn foto_do_turno_guarda_o_modo_do_executavel() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, _) = repo_with_commit("turno-modo");
        let wt = worktree(&dir, "turno-modo");
        let file = Path::new(&wt.path).join("run.sh");
        fs::write(&file, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        let foto = snapshot_tree(&wt).unwrap();
        assert_eq!(mudancas(&review_since(&wt, &foto).unwrap()), []);
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn foto_do_turno_aceita_arquivo_que_virou_pasta_e_repositorio_dentro_dela() {
        let (dir, _) = repo_with_commit("turno-pasta");
        let wt = worktree(&dir, "turno-pasta");
        let root = Path::new(&wt.path);
        fs::remove_file(root.join("a.txt")).unwrap();
        fs::create_dir(root.join("a.txt")).unwrap();
        fs::write(root.join("a.txt/b.txt"), "b\n").unwrap();
        let foto = snapshot_tree(&wt).unwrap();
        assert_eq!(mudancas(&review_since(&wt, &foto).unwrap()), []);
        let lib = Repository::init(root.join("lib")).unwrap();
        fs::write(root.join("lib/x.txt"), "x\n").unwrap();
        assert_eq!(mudancas(&review_since(&wt, &foto).unwrap()), [("lib", FileChange::Added)]);
        commit(&lib, "x.txt", "x\n", "x");
        let foto = snapshot_tree(&wt).unwrap();
        assert_eq!(mudancas(&review_since(&wt, &foto).unwrap()), []);
        drop(lib);
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn repositorio_dentro_da_worktree_e_recusado_com_o_caminho() {
        for commits in [false, true] {
            let (dir, repo) = repo_with_commit("aninhado");
            let wt = worktree(&dir, "aninhado");
            let lib = Path::new(&wt.path).join("lib");
            let inner = Repository::init(&lib).unwrap();
            fs::write(lib.join("x.txt"), "x\n").unwrap();
            if commits {
                commit(&inner, "x.txt", "x\n", "x");
            }
            drop(inner);
            let before = repo.head().unwrap().target().unwrap();
            for err in [merge_check(&wt).unwrap_err(), merge(&wt, "lib").unwrap_err(), snapshot(&wt.path).unwrap_err()] {
                assert!(matches!(&err, GitError::Invalid(m) if m.contains("lib/") && m.contains(".git")), "{err}");
            }
            assert_eq!(repo.head().unwrap().target().unwrap(), before);
            fs::remove_dir_all(lib.join(".git")).unwrap();
            merge(&wt, "lib").unwrap();
            assert_eq!(fs::read_to_string(dir.join("lib/x.txt")).unwrap(), "x\n");
            remove_worktree(&wt).unwrap();
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn patch_de_arquivo_fora_de_utf8_ainda_aplica() {
        let (dir, repo) = repo_with_commit("patch-latin1");
        fs::write(dir.join("l.txt"), b"a\xe7\xe3o\num\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("l.txt")).unwrap();
        index.write().unwrap();
        commit(&repo, "b.txt", "b\n", "latin1");
        let wt = worktree(&dir, "patch-latin1");
        fs::write(Path::new(&wt.path).join("l.txt"), b"a\xe7\xe3o\ndois\n").unwrap();
        let diff = Diff::from_buffer(&patch(&wt).unwrap()).unwrap();
        repo.apply(&diff, git2::ApplyLocation::WorkDir, None).unwrap();
        assert_eq!(fs::read(dir.join("l.txt")).unwrap(), b"a\xe7\xe3o\ndois\n");
        drop(diff);
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    /// O `git` de verdade, como o agent usa: as mensagens do reflog são as dele.
    fn git(dir: &str, args: &[&str]) {
        let out = run_git(dir, args);
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// O `git` que para num conflito.
    fn git_para(dir: &str, args: &[&str]) {
        assert!(!run_git(dir, args).status.success(), "git {args:?} não parou");
    }

    fn run_git(dir: &str, args: &[&str]) -> std::process::Output {
        std::process::Command::new("git")
            .current_dir(dir)
            .args(["-c", "user.name=Teste", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(["-c", "core.editor=true", "-c", "rebase.autoStash=false", "-c", "pull.rebase=false", "-c", "protocol.file.allow=always"])
            .args(args)
            .env("GIT_SEQUENCE_EDITOR", "true")
            .output()
            .unwrap()
    }

    /// Grava `file` na worktree e faz o commit.
    fn save(wt: &TaskWorktree, file: &str, body: &str) {
        fs::write(Path::new(&wt.path).join(file), body).unwrap();
        git(&wt.path, &["add", "-A"]);
        git(&wt.path, &["commit", "-q", "-m", file]);
    }

    fn paths(review: &TaskReview) -> Vec<&str> {
        review.files.iter().map(|f| f.path.as_str()).collect()
    }

    /// O projeto numa branch com um commit próprio, um commit atrás da `main`, e uma worktree que nasceu dela.
    fn projeto_atras_da_main(name: &str) -> (std::path::PathBuf, TaskWorktree, String) {
        let (dir, repo) = repo_with_commit(name);
        let first = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("pessoal", &first, false).unwrap();
        let main = commit(&repo, "a.txt", "um\ndois\nda main\n", "a main andou").to_string();
        git(&dir.display().to_string(), &["checkout", "-q", "pessoal"]);
        commit(&repo, "pessoal.txt", "só desta branch\n", "commit pessoal");
        let wt = worktree(&dir, name);
        (dir, wt, main)
    }

    #[test]
    fn diff_segue_a_base_quando_a_worktree_vai_para_outro_commit() {
        let (dir, mut wt, main) = projeto_atras_da_main("base-reset");
        git(&wt.path, &["reset", "-q", "--hard", "main"]);
        assert!(paths(&review(&wt).unwrap()).is_empty(), "a tarefa ainda não mudou nada");
        assert!(matches!(merge(&wt, "nada"), Err(GitError::Invalid(_))), "não há o que mesclar");

        save(&wt, "tarefa.txt", "da tarefa\n");
        // A entrega de uma subtarefa entra na branch pelo merge do app.
        let sub = create_worktree(Path::new(&wt.path), &temp_dir("wt").join("base-sub"), "base-sub").unwrap();
        save(&sub, "entrega.txt", "da subtarefa\n");
        merge(&sub, "entrega").unwrap();
        fs::write(Path::new(&wt.path).join("solto.txt"), "sem commit\n").unwrap();

        let esperado = ["entrega.txt", "solto.txt", "tarefa.txt"];
        assert_eq!(paths(&review(&wt).unwrap()), esperado);
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
        let texto = String::from_utf8(patch(&wt).unwrap()).unwrap();
        assert!(!texto.contains("pessoal.txt") && !texto.contains("da main"), "{texto}");
        let start = start_point(&wt).unwrap().to_string();
        assert_eq!(base_text(Path::new(&wt.path), Some(&start), "a.txt").unwrap().as_deref(), Some("um\ndois\nda main\n"));
        let mut arquivos: Vec<_> = crate::bots::publish::changed_files(&wt, start_point(&wt).unwrap()).unwrap().into_iter().map(|f| f.path).collect();
        arquivos.sort();
        assert_eq!(arquivos, esperado);

        // Mesclada, vale a base gravada ao mesclar; sem ela, não há como saber.
        wt.start = Some(start);
        wt.commit = Some(merge(&wt, "tarefa").unwrap().to_string());
        wt.state = WorktreeState::Merged;
        remove_worktree(&sub).unwrap();
        remove_worktree(&wt).unwrap();
        assert_eq!(paths(&review(&wt).unwrap()), esperado);
        wt.start = None;
        assert!(matches!(review(&wt), Err(GitError::StartUnknown)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn diff_segue_o_rebase_para_uma_base_mais_nova_e_volta_com_ele_desfeito() {
        let (dir, repo) = repo_with_commit("base-rebase");
        let wt = worktree(&dir, "base-rebase");
        save(&wt, "um.txt", "1\n");
        save(&wt, "dois.txt", "2\n");
        let main = commit(&repo, "a.txt", "outro\n", "a main andou").to_string();
        // A base antiga continua no histórico: só o reflog conta que ela mudou.
        git(&wt.path, &["rebase", "-q", "main"]);
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
        assert_eq!(paths(&review(&wt).unwrap()), ["dois.txt", "um.txt"]);
        // Reordenar e desfazer os próprios commits não troca a base.
        git(&wt.path, &["rebase", "-q", "-i", "--force-rebase", "HEAD~1"]);
        git(&wt.path, &["reset", "-q", "--hard", "HEAD~1"]);
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
        assert_eq!(paths(&review(&wt).unwrap()), ["um.txt"]);
        // Volta para antes do rebase.
        git(&wt.path, &["reset", "-q", "--hard", "av/base-rebase@{4}"]);
        assert!(!contains_commit(&wt.path, &main).unwrap());
        assert_eq!(start_point(&wt).unwrap().to_string(), wt.base);
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn fast_forward_antes_do_primeiro_commit_troca_a_base_e_o_de_um_ajudante_nao() {
        let (dir, repo) = repo_with_commit("base-ff");
        let wt = worktree(&dir, "base-ff");
        let main = commit(&repo, "a.txt", "outro\n", "a main andou").to_string();
        git(&wt.path, &["merge", "-q", "--ff-only", "main"]);
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
        // Um subagente trabalhou noutra branch, e a tarefa a trouxe.
        git(&wt.path, &["checkout", "-q", "-b", "ajudante"]);
        save(&wt, "ajuda.txt", "x\n");
        git(&wt.path, &["checkout", "-q", "av/base-ff"]);
        git(&wt.path, &["merge", "-q", "--ff-only", "ajudante"]);
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
        assert_eq!(paths(&review(&wt).unwrap()), ["ajuda.txt"]);
        // O `update-ref` não diz para que serve: a base fica, e o diff mostra a mais.
        commit(&repo, "b.txt", "b\n", "a main andou de novo");
        git(&wt.path, &["update-ref", "refs/heads/av/base-ff", "main"]);
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sem_troca_de_base_o_diff_continua_contra_o_commit_em_que_a_worktree_nasceu() {
        let (dir, repo) = repo_with_commit("base-igual");
        let wt = worktree(&dir, "base-igual");
        // Reescrever o commit de partida: o diff continua sendo o que a tarefa mudou.
        fs::write(Path::new(&wt.path).join("emenda.txt"), "e\n").unwrap();
        git(&wt.path, &["add", "-A"]);
        git(&wt.path, &["commit", "-q", "--amend", "-m", "emendado"]);
        assert_eq!(start_point(&wt).unwrap().to_string(), wt.base);
        assert_eq!(paths(&review(&wt).unwrap()), ["emenda.txt"]);
        git(&wt.path, &["reset", "-q", "--hard", &wt.base]);

        save(&wt, "um.txt", "1\n");
        save(&wt, "dois.txt", "2\n");
        git(&wt.path, &["reset", "-q", "--soft", "HEAD~2"]);
        git(&wt.path, &["commit", "-q", "-m", "um commit só"]);
        // Trazer a main por um merge não muda de onde a branch partiu.
        commit(&repo, "b.txt", "b\n", "a main andou");
        git(&wt.path, &["merge", "-q", "--no-edit", "main"]);
        assert_eq!(start_point(&wt).unwrap().to_string(), wt.base);
        // O trabalho integrado à mão no projeto não some do diff.
        git(&dir.display().to_string(), &["merge", "-q", "--ff-only", "av/base-igual"]);
        assert_eq!(paths(&review(&wt).unwrap()), ["b.txt", "dois.txt", "um.txt"]);
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sem_reflog_a_base_so_vale_se_o_historico_nao_deixa_duvida() {
        let (dir, wt, main) = projeto_atras_da_main("base-duvida");
        git(&wt.path, &["reset", "-q", "--hard", "main"]);
        let log = Repository::open(&wt.path).unwrap().path().join("logs").join("HEAD");
        fs::remove_file(&log).unwrap();
        save(&wt, "tarefa.txt", "t\n");
        fs::remove_file(&log).unwrap();
        // Outra branch se separa mais adiante do que a `main`: não dá para saber qual delas é a base.
        git(&wt.path, &["branch", "outra", "HEAD"]);
        assert!(matches!(review(&wt), Err(GitError::StartUnknown)));
        assert!(matches!(merge_check(&wt), Err(GitError::StartUnknown)));
        git(&wt.path, &["branch", "-q", "-D", "outra"]);
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
        assert_eq!(paths(&review(&wt).unwrap()), ["tarefa.txt"]);
        // E com tudo já integrado, o diff vazio esconderia o trabalho.
        git(&dir.display().to_string(), &["checkout", "-q", "main"]);
        git(&dir.display().to_string(), &["merge", "-q", "--ff-only", "av/base-duvida"]);
        assert!(matches!(review(&wt), Err(GitError::StartUnknown)));
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn diff_do_turno_ignora_o_que_so_separa_as_duas_bases() {
        let (dir, repo) = repo_with_commit("turno-base");
        let mut wt = worktree(&dir, "turno-base");
        save(&wt, "antes.txt", "do turno anterior\n");
        let foto = snapshot_tree(&wt).unwrap();
        wt.start = Some(start_point(&wt).unwrap().to_string());
        commit(&repo, "a.txt", "outro\n", "a main andou");
        git(&wt.path, &["rebase", "-q", "main"]);
        save(&wt, "agora.txt", "deste turno\n");
        assert_eq!(paths(&review_since(&wt, &foto).unwrap()), ["agora.txt"]);
        remove_worktree(&wt).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    /// Projeto com a `main` num remoto e uma worktree que nasceu dela.
    fn com_remoto(name: &str) -> (std::path::PathBuf, Repository, String, TaskWorktree) {
        let (dir, repo) = repo_with_commit(name);
        let remote = temp_dir("remoto").display().to_string();
        git(&remote, &["init", "-q", "--bare", "-b", "main"]);
        git(&dir.display().to_string(), &["remote", "add", "origin", &remote]);
        git(&dir.display().to_string(), &["push", "-q", "origin", "main"]);
        let wt = worktree(&dir, name);
        (dir, repo, remote, wt)
    }

    /// Outra pessoa (ou o CI) grava um commit na branch do remoto.
    fn commit_no_remoto(remote: &str, branch: &str, file: &str) {
        let clone = temp_dir("clone").display().to_string();
        git(&clone, &["clone", "-q", "-b", branch, remote, "."]);
        fs::write(Path::new(&clone).join(file), "de fora\n").unwrap();
        git(&clone, &["add", "-A"]);
        git(&clone, &["commit", "-q", "-m", file]);
        git(&clone, &["push", "-q", "origin", branch]);
        fs::remove_dir_all(clone).unwrap();
    }

    fn assert_diff(wt: &TaskWorktree, expected: &[&str]) {
        assert_eq!(paths(&review(wt).unwrap()), expected);
    }

    #[test]
    fn pull_rebase_da_branch_publicada_nao_esconde_o_que_ja_estava_nela() {
        let (_dir, _repo, remote, wt) = com_remoto("propria-pull");
        save(&wt, "w1.txt", "1\n");
        save(&wt, "w2.txt", "2\n");
        git(&wt.path, &["push", "-q", "-u", "origin", &wt.branch]);
        commit_no_remoto(&remote, &wt.branch, "ci.txt");
        save(&wt, "w3.txt", "3\n");
        git(&wt.path, &["pull", "-q", "--rebase"]);
        assert_diff(&wt, &["ci.txt", "w1.txt", "w2.txt", "w3.txt"]);
    }

    #[test]
    fn reset_para_a_branch_publicada_nao_deixa_o_diff_vazio() {
        let (_dir, _repo, remote, wt) = com_remoto("propria-reset");
        save(&wt, "w1.txt", "1\n");
        git(&wt.path, &["push", "-q", "-u", "origin", &wt.branch]);
        commit_no_remoto(&remote, &wt.branch, "ci.txt");
        save(&wt, "w2.txt", "2\n");
        git(&wt.path, &["fetch", "-q"]);
        git(&wt.path, &["reset", "-q", "--hard", &format!("origin/{}", wt.branch)]);
        assert_diff(&wt, &["ci.txt", "w1.txt"]);
        merge(&wt, "trabalho").unwrap();
    }

    #[test]
    fn branch_com_nome_proprio_segue_a_mesma_regra() {
        let (_dir, _repo, remote, wt) = com_remoto("nome-proprio");
        git(&wt.path, &["checkout", "-q", "-b", "minha"]);
        save(&wt, "w1.txt", "1\n");
        git(&wt.path, &["push", "-q", "-u", "origin", "minha"]);
        commit_no_remoto(&remote, "minha", "ci.txt");
        save(&wt, "w2.txt", "2\n");
        git(&wt.path, &["pull", "-q", "--rebase"]);
        assert_diff(&wt, &["ci.txt", "w1.txt", "w2.txt"]);
    }

    /// A worktree que um subagente da CLI abre a partir de `from`, com um commit dele.
    fn ajudante(wt: &TaskWorktree, from: &str) -> TaskWorktree {
        let path = temp_dir("ajudante").join("wt").display().to_string();
        git(&wt.path, &["worktree", "add", "-q", "-b", "worktree-agent-x", &path, from]);
        let helper = TaskWorktree { path, branch: "worktree-agent-x".into(), ..wt.clone() };
        save(&helper, "h1.txt", "h\n");
        helper
    }

    #[test]
    fn reset_para_a_branch_de_um_subagente_mostra_o_trabalho_dele() {
        let (_dir, _repo, _remote, wt) = com_remoto("ajudante-reset");
        save(&wt, "w1.txt", "1\n");
        ajudante(&wt, "HEAD");
        git(&wt.path, &["reset", "-q", "--hard", "worktree-agent-x"]);
        assert_diff(&wt, &["h1.txt", "w1.txt"]);
        merge(&wt, "trabalho").unwrap();
    }

    #[test]
    fn rebase_sobre_a_branch_de_um_subagente_da_mesma_base_mostra_o_trabalho_dele() {
        let (_dir, _repo, _remote, wt) = com_remoto("ajudante-rebase");
        ajudante(&wt, "HEAD");
        save(&wt, "w1.txt", "1\n");
        git(&wt.path, &["rebase", "-q", "worktree-agent-x"]);
        assert_diff(&wt, &["h1.txt", "w1.txt"]);
    }

    #[test]
    fn rebase_sobre_um_subagente_aberto_da_main_mais_nova_parte_dela() {
        let (_dir, repo, _remote, wt) = com_remoto("ajudante-novo");
        save(&wt, "w1.txt", "1\n");
        let main = commit(&repo, "b.txt", "b\n", "a main andou").to_string();
        ajudante(&wt, "main");
        git(&wt.path, &["rebase", "-q", "worktree-agent-x"]);
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
        assert_diff(&wt, &["h1.txt", "w1.txt"]);
    }

    #[test]
    fn reset_para_a_branch_do_pull_request_publicada_pela_api_mostra_o_trabalho() {
        let (dir, repo, _remote, wt) = com_remoto("api-reset");
        save(&wt, "w1.txt", "1\n");
        // A API monta um commit só, sobre o ponto de partida, com a árvore da worktree.
        let tree = repo.find_commit(Repository::open(&wt.path).unwrap().head().unwrap().target().unwrap()).unwrap().tree().unwrap();
        let base = repo.find_commit(Oid::from_str(&wt.base).unwrap()).unwrap();
        let sig = Signature::now("GitHub", "api@example.com").unwrap();
        let published = repo.commit(None, &sig, &sig, "publicado", &tree, &[&base]).unwrap();
        git(&dir.display().to_string(), &["push", "-q", "origin", &format!("{published}:refs/heads/agent-vision/tarefa")]);
        git(&wt.path, &["fetch", "-q"]);
        git(&wt.path, &["reset", "-q", "--hard", "origin/agent-vision/tarefa"]);
        assert_diff(&wt, &["w1.txt"]);

        // Também quando a tarefa já partia de outra base ao voltar para ela.
        commit(&repo, "b.txt", "b\n", "a main andou");
        git(&wt.path, &["reset", "-q", "--hard", "main"]);
        save(&wt, "w2.txt", "2\n");
        git(&wt.path, &["reset", "-q", "--hard", "origin/agent-vision/tarefa"]);
        assert_diff(&wt, &["w1.txt"]);
    }

    #[test]
    fn entrega_trazida_por_reset_continua_no_diff_com_a_subtarefa_encerrada() {
        let (dir, _repo) = repo_with_commit("fixa-av");
        let mut wt = worktree(&dir, "fixa-av");
        let sub = worktree(&dir, "fixa-sub");
        save(&sub, "entrega.txt", "e\n");
        git(&wt.path, &["reset", "-q", "--hard", &sub.branch]);
        mark_start(&mut wt).unwrap();
        remove_worktree(&sub).unwrap();
        assert_diff(&wt, &["entrega.txt"]);
    }

    #[test]
    fn trabalho_do_ajudante_integrado_a_mao_depois_do_turno_continua_no_diff() {
        let (dir, _repo) = repo_with_commit("fixa-ff");
        let mut wt = worktree(&dir, "fixa-ff");
        ajudante(&wt, "HEAD");
        git(&wt.path, &["merge", "-q", "--ff-only", "worktree-agent-x"]);
        mark_start(&mut wt).unwrap();
        git(&dir.display().to_string(), &["merge", "-q", "--ff-only", "worktree-agent-x"]);
        assert_diff(&wt, &["h1.txt"]);
    }

    #[test]
    fn base_decidida_num_turno_nao_muda_quando_o_projeto_troca_de_branch() {
        for step in [["reset", "-q", "--hard", "dev"], ["merge", "-q", "--ff-only", "dev"]] {
            let (dir, repo) = repo_with_commit("fixa-dev");
            let project = dir.display().to_string();
            let mut wt = worktree(&dir, "fixa-dev");
            git(&project, &["checkout", "-q", "-b", "dev"]);
            let dev = commit(&repo, "dev.txt", "d\n", "a dev andou").to_string();
            git(&wt.path, &step);
            save(&wt, "w1.txt", "1\n");
            mark_start(&mut wt).unwrap();
            git(&project, &["checkout", "-q", "main"]);
            git(&project, &["branch", "-q", "-D", "dev"]);
            assert_eq!(start_point(&wt).unwrap().to_string(), dev, "{step:?}");
            // As linhas novas do reflog seguem dali, e desfazer volta ao que valia antes.
            save(&wt, "w2.txt", "2\n");
            assert_diff(&wt, &["w1.txt", "w2.txt"]);
            let before = wt.trail.len();
            mark_start(&mut wt).unwrap();
            assert_eq!(wt.trail.len(), before, "a mesma linha guarda um ponto só");
            git(&wt.path, &["reset", "-q", "--hard", &wt.base]);
            assert_eq!(start_point(&wt).unwrap().to_string(), wt.base);
        }
    }

    #[test]
    fn rebase_apagado_do_reflog_vira_duvida() {
        let (dir, repo) = repo_with_commit("sem-linha");
        let mut wt = worktree(&dir, "sem-linha");
        save(&wt, "w1.txt", "1\n");
        let sem_ponto = wt.clone();
        mark_start(&mut wt).unwrap();
        let main = commit(&repo, "b.txt", "b\n", "a main andou").to_string();
        git(&wt.path, &["rebase", "-q", "main"]);
        let mut depois = wt.clone();
        mark_start(&mut depois).unwrap();
        git(&wt.path, &["reflog", "expire", "--expire=now", "--all"]);
        assert!(matches!(review(&sem_ponto), Err(GitError::StartUnknown)));
        assert!(matches!(review(&wt), Err(GitError::StartUnknown)), "o ponto guardado é de antes do rebase");
        assert_eq!(start_point(&depois).unwrap().to_string(), main, "conferida antes de o reflog sair");
        // Uma linha nova por cima não apaga a dúvida.
        save(&wt, "w2.txt", "2\n");
        assert!(matches!(review(&sem_ponto), Err(GitError::StartUnknown)));
        assert_diff(&depois, &["w1.txt", "w2.txt"]);
    }

    #[test]
    fn rebase_que_o_reflog_nunca_registrou_vira_duvida() {
        let (dir, repo) = repo_with_commit("sem-log");
        let wt = worktree(&dir, "sem-log");
        repo.config().unwrap().set_bool("core.logAllRefUpdates", false).unwrap();
        save(&wt, "w1.txt", "1\n");
        assert_diff(&wt, &["w1.txt"]);
        let log = Repository::open(&wt.path).unwrap().path().join("logs").join("HEAD");
        let _ = fs::remove_file(&log);
        commit(&repo, "b.txt", "b\n", "a main andou");
        git(&wt.path, &["rebase", "-q", "main"]);
        assert!(matches!(review(&wt), Err(GitError::StartUnknown)));
    }

    #[test]
    fn diff_do_turno_segue_quando_a_base_nova_apagou_um_arquivo_da_tarefa() {
        let (dir, repo) = repo_with_commit("turno-apagado");
        let mut wt = worktree(&dir, "turno-apagado");
        save(&wt, "a.txt", "da tarefa\n");
        let foto = snapshot_tree(&wt).unwrap();
        wt.start = Some(start_point(&wt).unwrap().to_string());
        let project = dir.display().to_string();
        git(&project, &["rm", "-q", "a.txt"]);
        git(&project, &["commit", "-q", "-m", "a main apagou"]);
        drop(repo);
        git(&wt.path, &["reset", "-q", "--hard", "main"]);
        save(&wt, "agora.txt", "deste turno\n");
        assert_eq!(paths(&review_since(&wt, &foto).unwrap()), ["agora.txt"]);
    }

    #[test]
    fn projeto_na_branch_da_tarefa_nao_a_torna_base() {
        // O usuário abre a branch publicada na pasta do projeto para testar, e depois volta à `main`.
        let (dir, _repo, remote, mut wt) = com_remoto("projeto-teste");
        let project = dir.display().to_string();
        save(&wt, "w1.txt", "1\n");
        git(&wt.path, &["push", "-q", "-u", "origin", &wt.branch]);
        commit_no_remoto(&remote, &wt.branch, "ci.txt");
        git(&project, &["fetch", "-q"]);
        let published = format!("origin/{}", wt.branch);
        git(&project, &["checkout", "-q", "-b", "teste", &published]);
        git(&wt.path, &["reset", "-q", "--hard", &published]);
        assert_diff(&wt, &["ci.txt", "w1.txt"]);
        mark_start(&mut wt).unwrap();
        git(&project, &["checkout", "-q", "main"]);
        assert_diff(&wt, &["ci.txt", "w1.txt"]);
        merge(&wt, "trabalho").unwrap();
    }

    #[test]
    fn projeto_com_o_head_solto_na_branch_da_tarefa_nao_a_torna_base() {
        let (dir, _repo, remote, mut wt) = com_remoto("projeto-solto");
        let project = dir.display().to_string();
        save(&wt, "w1.txt", "1\n");
        git(&wt.path, &["push", "-q", "-u", "origin", &wt.branch]);
        commit_no_remoto(&remote, &wt.branch, "ci.txt");
        save(&wt, "w2.txt", "2\n");
        git(&project, &["fetch", "-q"]);
        git(&project, &["checkout", "-q", "--detach", &format!("origin/{}", wt.branch)]);
        git(&wt.path, &["pull", "-q", "--rebase"]);
        assert_diff(&wt, &["ci.txt", "w1.txt", "w2.txt"]);
        mark_start(&mut wt).unwrap();
        git(&project, &["checkout", "-q", "main"]);
        assert_diff(&wt, &["ci.txt", "w1.txt", "w2.txt"]);
    }

    #[test]
    fn main_do_remoto_e_base_tambem_com_a_worktree_na_main() {
        let (dir, repo, _remote, wt) = com_remoto("worktree-main");
        let project = dir.display().to_string();
        let main = commit(&repo, "b.txt", "b\n", "a main andou").to_string();
        git(&project, &["push", "-q", "origin", "main"]);
        git(&project, &["checkout", "-q", "-b", "outra", &wt.base]);
        git(&wt.path, &["checkout", "-q", "main"]);
        save(&wt, "w1.txt", "1\n");
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
        assert_diff(&wt, &["w1.txt"]);
    }

    #[test]
    fn data_antiga_no_commit_nao_tira_a_linha_do_reflog() {
        let (dir, repo) = repo_with_commit("data-antiga");
        let mut wt = worktree(&dir, "data-antiga");
        mark_start(&mut wt).unwrap();
        let main = commit(&repo, "b.txt", "b\n", "a main andou").to_string();
        let out = std::process::Command::new("git").current_dir(&wt.path).args(["reset", "-q", "--hard", "main"])
            .env("GIT_COMMITTER_DATE", "2001-01-01T00:00:00Z").output().unwrap();
        assert!(out.status.success());
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
    }

    #[test]
    fn aviso_continua_depois_de_mesclar_e_o_rebase_forcado_o_resolve() {
        let (dir, repo) = repo_with_commit("aviso");
        let mut wt = worktree(&dir, "aviso");
        save(&wt, "w1.txt", "1\n");
        let main = commit(&repo, "b.txt", "b\n", "a main andou").to_string();
        git(&wt.path, &["rebase", "-q", "main"]);
        git(&wt.path, &["reflog", "expire", "--expire=now", "--all"]);
        assert!(matches!(review(&wt), Err(GitError::StartUnknown)));
        // A mesma situação, mesclada como está.
        let mut merged = wt.clone();
        settle_start(&mut merged);
        merged.commit = Some(Repository::open(&wt.path).unwrap().head().unwrap().target().unwrap().to_string());
        merged.state = WorktreeState::Merged;
        assert!(matches!(review(&merged), Err(GitError::StartUnknown)));
        // O que o aviso pede: sem o `--force-rebase` o git não registra nada, porque a branch já está ali.
        git(&wt.path, &["rebase", "-q", "main"]);
        assert!(matches!(review(&wt), Err(GitError::StartUnknown)));
        git(&wt.path, &["rebase", "-q", "--force-rebase", "main"]);
        assert_eq!(start_point(&wt).unwrap().to_string(), main);
        assert_diff(&wt, &["w1.txt"]);
        settle_start(&mut wt);
        assert_eq!((wt.start.as_deref(), wt.start_unknown), (Some(main.as_str()), false));
    }
}
