//! O que há numa worktree, para saber se um pull request mesclado já levou tudo (`manager/delivered.rs`).
//!
//! # Regras
//!
//! - **Quem chama apaga a pasta e a branch com base nisto: o que não dá para ler é erro, nunca "não há nada".**
//! - Com squash, o commit da tarefa não entra na branch de destino. Por isso a comparação é com o commit de origem do pull request.
//! - **O arquivo ignorado também conta**, se está fora de uma pasta ignorada e não existe igual no projeto: um `.env` editado só existe ali.
//! - Sem a pasta, vale a ponta da branch da tarefa no repositório de origem.

use std::io::Read;
use std::path::Path;

use git2::{BranchType, ErrorCode, Oid, Repository, RepositoryState, Status};

use super::{GitError, Sparse, check_submodules, include, start_point, status_options};
use crate::model::TaskWorktree;

/// Marca do índice para o arquivo que o usuário mandou o git não conferir (`GIT_INDEX_ENTRY_VALID`).
const ASSUME_VALID: u16 = 0x8000;

/// O estado de uma worktree. Dois iguais: nada mudou entre uma leitura e a outra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Local {
    pub head: Oid,
    /// O commit de onde o trabalho parte (`start_point`).
    pub start: Oid,
    /// A ponta da branch da tarefa: ela sai com a worktree, mesmo que o HEAD esteja em outra.
    pub(crate) tip: Option<Oid>,
    /// As branches que um pull request deste trabalho pode ter: a do HEAD, a da tarefa e os upstreams delas.
    pub branches: Vec<String>,
    /// Arquivos fora de qualquer commit.
    pub files: usize,
}

/// O que um pull request mesclado tem do trabalho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cover {
    /// O último commit da worktree está nele.
    pub head: bool,
    /// Ele tem algum commit que a worktree fez.
    pub shares: bool,
}

/// O estado de agora. `None`: a pasta e a branch já saíram.
pub(crate) fn read(wt: &TaskWorktree) -> Result<Option<Local>, GitError> {
    let project = Repository::open(&wt.repo)?;
    let own_tip = |repo: &Repository| match repo.find_branch(&wt.branch, BranchType::Local) {
        Ok(branch) => Ok(Some(branch.get().peel_to_commit()?.id())),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    if !Path::new(&wt.path).try_exists()? {
        // O disco das worktrees pode só não estar montado.
        if !Path::new(&wt.path).parent().is_some_and(Path::is_dir) {
            return Err(GitError::Invalid("a pasta das worktrees não está acessível".into()));
        }
        let Some(head) = own_tip(&project)? else { return Ok(None) };
        let start = Oid::from_str(wt.trail.last().map_or(&wt.base, |mark| &mark.start))?;
        return Ok(Some(Local { head, start, tip: Some(head), branches: branches(&project, wt, None)?, files: 0 }));
    }
    let start = start_point(wt)?;
    let repo = include::open_from(&wt.path, start)?;
    if repo.state() != RepositoryState::Clean {
        return Err(GitError::Invalid("há uma operação do git pela metade na worktree".into()));
    }
    check_submodules(&repo, &wt.base, &project)?;
    let head = repo.head()?;
    let current = head.is_branch().then(|| head.shorthand().ok().map(str::to_owned)).flatten();
    Ok(Some(Local {
        head: head.peel_to_commit()?.id(),
        start,
        tip: own_tip(&repo)?,
        branches: branches(&repo, wt, current)?,
        files: loose(&repo, wt)?,
    }))
}

/// As principais e a de destino ficam de fora: um pull request que sai delas não é deste trabalho.
fn branches(repo: &Repository, wt: &TaskWorktree, current: Option<String>) -> Result<Vec<String>, GitError> {
    let config = repo.config()?;
    let mut found: Vec<String> = Vec::new();
    for name in current.into_iter().chain([wt.branch.clone()]) {
        let upstream = config.get_string(&format!("branch.{name}.merge")).ok();
        found.push(name);
        found.extend(upstream.and_then(|full| full.strip_prefix("refs/heads/").map(str::to_owned)));
    }
    found.retain(|name| !matches!(name.as_str(), "main" | "master") && Some(name) != wt.target.as_ref());
    found.sort();
    found.dedup();
    Ok(found)
}

/// Quantos arquivos da pasta nenhum commit tem.
fn loose(repo: &Repository, wt: &TaskWorktree) -> Result<usize, GitError> {
    let (seen, hidden) = loose_files(repo, wt)?;
    Ok(seen + hidden.len())
}

/// O que nenhum commit tem: quantos arquivos o git mostra como mudados e os nomes dos que ele não mostra (os ignorados e os que o
/// usuário mandou não conferir). Estes últimos não entram num patch.
pub(super) fn loose_files(repo: &Repository, wt: &TaskWorktree) -> Result<(usize, Vec<String>), GitError> {
    let mut options = status_options();
    options.include_untracked(true).recurse_untracked_dirs(true).include_ignored(true).recurse_ignored_dirs(false).no_refresh(true);
    let sparse = Sparse::new(repo);
    let (mut count, mut hidden) = (0, Vec::new());
    let name = |path: &[u8]| String::from_utf8_lossy(path).into_owned();
    for entry in repo.statuses(Some(&mut options))?.iter() {
        let status = sparse.status(&entry);
        if status != Status::IGNORED {
            count += usize::from(!status.is_empty());
        } else if ignored_is_loose(wt, entry.path_bytes()) {
            hidden.push(name(entry.path_bytes()));
        }
    }
    // O git não confere estes, e a mudança neles não aparece acima.
    for entry in repo.index()?.iter() {
        if entry.flags & ASSUME_VALID == 0 && entry.flags_extended & Sparse::SKIP_WORKTREE == 0 {
            continue;
        }
        let Ok(path) = std::str::from_utf8(&entry.path) else {
            hidden.push(name(&entry.path));
            continue;
        };
        let path = Path::new(&wt.path).join(path);
        if path.symlink_metadata().is_ok() && Oid::hash_file(git2::ObjectType::Blob, &path).ok() != Some(entry.id) {
            hidden.push(name(&entry.path));
        }
    }
    Ok((count, hidden))
}

/// Um arquivo ignorado que só existe assim na worktree. O que não dá para comparar conta.
fn ignored_is_loose(wt: &TaskWorktree, path: &[u8]) -> bool {
    let Ok(path) = std::str::from_utf8(path) else { return true };
    // A pasta ignorada inteira (`node_modules/`) é do ambiente, não do trabalho.
    if path.ends_with('/') || path.ends_with(".tsbuildinfo") || path.ends_with(".log") {
        return false;
    }
    !same_file(&Path::new(&wt.path).join(path), &Path::new(&wt.repo).join(path)).unwrap_or(false)
}

fn same_file(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (kind, other) = (a.symlink_metadata()?, b.symlink_metadata()?);
    if kind.is_symlink() && other.is_symlink() {
        return Ok(std::fs::read_link(a)? == std::fs::read_link(b)?);
    }
    if !kind.is_file() || !other.is_file() || kind.len() != other.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut left, mut right) = (vec![0; 64 * 1024], vec![0; 64 * 1024]);
    loop {
        let read = a.read(&mut left)?;
        if read == 0 {
            return Ok(b.read(&mut right)? == 0);
        }
        b.read_exact(&mut right[..read])?;
        if left[..read] != right[..read] {
            return Ok(false);
        }
    }
}

/// O repositório da worktree ou, sem a pasta, o de origem.
fn open(wt: &TaskWorktree) -> Result<Repository, git2::Error> {
    Repository::open(if Path::new(&wt.path).is_dir() { &wt.path } else { &wt.repo })
}

/// O que o commit de origem `pull` tem do trabalho. `None`: ele não está no repositório local, e não há como saber.
pub(crate) fn cover(wt: &TaskWorktree, local: &Local, pull: Oid) -> Result<Option<Cover>, GitError> {
    if pull == local.head {
        return Ok(Some(Cover { head: true, shares: true }));
    }
    let repo = open(wt)?;
    if let Err(e) = repo.find_commit(pull) {
        return if e.code() == ErrorCode::NotFound { Ok(None) } else { Err(e.into()) };
    }
    let meet = match repo.merge_base(local.head, pull) {
        Ok(meet) => meet,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(Some(Cover { head: false, shares: false })),
        Err(e) => return Err(e.into()),
    };
    let before = meet == local.start || repo.graph_descendant_of(local.start, meet)?;
    Ok(Some(Cover { head: meet == local.head, shares: !before }))
}

/// Quantos commits da worktree e da branch dela não estão em nenhum dos `pulls`.
pub(crate) fn outside(wt: &TaskWorktree, local: &Local, pulls: &[Oid]) -> Result<usize, GitError> {
    let repo = open(wt)?;
    let mut walk = repo.revwalk()?;
    walk.push(local.head)?;
    if let Some(tip) = local.tip {
        walk.push(tip)?;
    }
    walk.hide(local.start)?;
    for pull in pulls.iter().filter(|pull| repo.find_commit(**pull).is_ok()) {
        walk.hide(*pull)?;
    }
    let mut count = 0;
    for commit in walk {
        commit?;
        count += 1;
    }
    Ok(count)
}
