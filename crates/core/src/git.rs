//! Estado do git de um projeto, lido com libgit2.
//!
//! Não usamos o binário `git`: o `git status` executa comandos da configuração do repositório
//! (`core.fsmonitor`, filtros, hooks), e os agents editam essas pastas. A libgit2 só lê os dados.

use std::path::Path;

use chrono::{DateTime, TimeZone, Utc};
use git2::{BranchType, ErrorCode, Repository, StatusOptions};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommit {
    pub id: String,
    pub short_id: String,
    pub summary: String,
    pub author: String,
    pub time: DateTime<Utc>,
}

/// Lê o estado do repositório que contém `path`. `Ok(None)` se a pasta não estiver num repositório.
pub fn inspect(path: &Path) -> anyhow::Result<Option<GitInfo>> {
    let repo = match Repository::discover(path) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let root = repo
        .workdir()
        .unwrap_or_else(|| repo.path())
        .to_string_lossy()
        .trim_end_matches('/')
        .to_owned();

    let head = match repo.head() {
        Ok(head) => Some(head),
        Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => None,
        Err(e) => return Err(e.into()),
    };
    let branch = match &head {
        Some(head) if head.is_branch() => head.shorthand().map(str::to_owned),
        Some(_) => None,
        // Sem commits, o HEAD ainda aponta para o nome da branch.
        None => repo
            .find_reference("HEAD")
            .ok()
            .and_then(|r| r.symbolic_target().map(|t| t.trim_start_matches("refs/heads/").to_owned())),
    };
    let commit = head.as_ref().and_then(|h| h.peel_to_commit().ok());

    let (mut upstream, mut ahead, mut behind) = (None, 0, 0);
    if let (Some(name), Some(commit)) = (&branch, &commit)
        && let Ok(local) = repo.find_branch(name, BranchType::Local)
        && let Ok(remote) = local.upstream()
    {
        upstream = remote.name().ok().flatten().map(str::to_owned);
        if let Some(target) = remote.get().target() {
            (ahead, behind) = repo.graph_ahead_behind(commit.id(), target)?;
        }
    }

    let mut info = GitInfo {
        root,
        branch,
        head: commit.map(|c| GitCommit {
            id: c.id().to_string(),
            short_id: c.as_object().short_id().ok().and_then(|b| b.as_str().map(str::to_owned))
                .unwrap_or_else(|| c.id().to_string()[..7].to_owned()),
            summary: c.summary().unwrap_or_default().to_owned(),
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
        let mut options = StatusOptions::new();
        options
            .include_untracked(true)
            .recurse_untracked_dirs(false)
            .exclude_submodules(true)
            .include_ignored(false);
        for entry in repo.statuses(Some(&mut options))?.iter() {
            let s = entry.status();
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
        dir
    }

    #[test]
    fn fora_de_repositorio_retorna_none() {
        let dir = temp_dir("none");
        assert_eq!(inspect(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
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
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(origin_dir).unwrap();
    }
}
