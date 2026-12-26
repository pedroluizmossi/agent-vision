//! Os arquivos que o PR da tarefa isolada publica, a partir do commit fixado na worktree (ADR 0038). Quem os leva ao
//! serviço é o provedor do repositório ([`crate::providers::pulls::publish`]).

use std::io::Read;
use std::path::Path;

use anyhow::{Context, anyhow};
use git2::{Delta, DiffOptions, FileMode, Oid, Repository};

use super::clip_chars;
use crate::model::{TaskWorktree, WorktreeState};

/// Arquivos alterados numa publicação.
pub const MAX_FILES: usize = 100;
/// Tamanho de um arquivo publicado.
pub const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
/// Soma dos arquivos publicados.
pub const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;

/// Um arquivo que a tarefa mudou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// Relativo à raiz do repositório, com `/`.
    pub path: String,
    /// O conteúdo novo; `None`: o arquivo foi apagado.
    pub content: Option<Vec<u8>>,
    pub executable: bool,
}

/// Por que a publicação não foi.
#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    /// A worktree tem o que não dá para publicar.
    #[error("{0}")]
    Stale(String),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl From<git2::Error> for PublishError {
    fn from(e: git2::Error) -> Self {
        Self::Other(e.into())
    }
}

/// Caminho relativo seguro: sem `/` no começo, sem `.`/`..`, sem `\` e sem partes vazias.
fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 1024
        && !path.contains(['\\', '\0'])
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// Os arquivos que a tarefa mudou em relação a `start`, o commit de onde ela parte (`git::start_point`). Worktree ativa: a pasta, com
/// arquivos novos e mudanças sem commit; mesclada: o commit mesclado. Descartada: erro.
pub fn changed_files(wt: &TaskWorktree, start: Oid) -> Result<Vec<ChangedFile>, PublishError> {
    let mut options = DiffOptions::new();
    options.include_untracked(true).recurse_untracked_dirs(true);
    let (repo, merged) = match wt.state {
        WorktreeState::Active => (Repository::open(&wt.path).context("abrir a worktree da tarefa")?, None),
        WorktreeState::Merged => {
            let commit = wt.commit.as_deref().ok_or_else(|| anyhow!("a tarefa foi mesclada sem registrar o commit"))?;
            (Repository::open(&wt.repo).context("abrir o repositório do destino")?, Some(Oid::from_str(commit).context("commit mesclado inválido")?))
        }
        WorktreeState::Discarded => return Err(PublishError::Stale("as mudanças desta edição foram descartadas".into())),
    };
    let old = repo.find_commit(start).context("o commit de partida da worktree sumiu")?.tree()?;
    let diff = match merged {
        Some(commit) => repo.diff_tree_to_tree(Some(&old), Some(&repo.find_commit(commit)?.tree()?), Some(&mut options))?,
        None => repo.diff_tree_to_workdir_with_index(Some(&old), Some(&mut options))?,
    };
    let root = (merged.is_none()).then(|| crate::nofollow::Dir::open(Path::new(&wt.path))).transpose().context("abrir a pasta da worktree")?;
    let mut files = Vec::new();
    let mut total = 0usize;
    for delta in diff.deltas() {
        let refuse = |path: &str, why: &str| PublishError::Stale(format!("{}: {why}", clip_chars(path, 200)));
        let path_of = |file: &git2::DiffFile<'_>| -> Result<String, PublishError> {
            let path = file.path().and_then(Path::to_str).ok_or_else(|| PublishError::Stale("caminho fora do UTF-8 na worktree".into()))?;
            let path = path.replace('\\', "/");
            if valid_path(&path) { Ok(path) } else { Err(refuse(&path, "caminho inválido")) }
        };
        match delta.status() {
            Delta::Unmodified | Delta::Ignored => continue,
            Delta::Unreadable | Delta::Conflicted => {
                return Err(refuse(&path_of(&delta.new_file()).unwrap_or_default(), "arquivo ilegível ou em conflito"));
            }
            Delta::Deleted => {
                let old = delta.old_file();
                files.push(ChangedFile { path: path_of(&old)?, content: None, executable: false });
                continue;
            }
            Delta::Renamed | Delta::Copied | Delta::Added | Delta::Modified | Delta::Untracked | Delta::Typechange => {}
        }
        let new = delta.new_file();
        let path = path_of(&new)?;
        if matches!(delta.status(), Delta::Renamed) {
            let old = delta.old_file();
            files.push(ChangedFile { path: path_of(&old)?, content: None, executable: false });
        }
        let executable = match new.mode() {
            FileMode::Blob => false,
            FileMode::BlobExecutable => true,
            FileMode::Link => return Err(refuse(&path, "links simbólicos não são publicados")),
            FileMode::Commit => return Err(refuse(&path, "submódulos não são publicados")),
            _ => return Err(refuse(&path, "tipo de arquivo que não dá para publicar")),
        };
        let content = match &root {
            Some(root) => read_nofollow(root, &path).map_err(|e| refuse(&path, &e))?,
            None => {
                let blob = repo.find_blob(new.id()).with_context(|| format!("ler {path} do commit mesclado"))?;
                if blob.size() > MAX_FILE_BYTES {
                    return Err(refuse(&path, &format!("passa de {} MiB", MAX_FILE_BYTES >> 20)));
                }
                blob.content().to_vec()
            }
        };
        total += content.len();
        if total > MAX_TOTAL_BYTES {
            return Err(PublishError::Stale(format!("as mudanças passam de {} MiB", MAX_TOTAL_BYTES >> 20)));
        }
        files.push(ChangedFile { path, content: Some(content), executable });
        if files.len() > MAX_FILES {
            return Err(PublishError::Stale(format!("a edição muda mais de {MAX_FILES} arquivos")));
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    Ok(files)
}

/// O arquivo `path` dentro de `root`, um nome por vez e sem seguir link.
fn read_nofollow(root: &crate::nofollow::Dir, path: &str) -> Result<Vec<u8>, String> {
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().ok_or("caminho vazio")?;
    let mut dir = root.try_clone().map_err(|e| e.to_string())?;
    for part in parts {
        dir = dir.open_dir(std::ffi::OsStr::new(part)).map_err(|e| format!("pasta ilegível ou link ({e})"))?;
    }
    let file = dir
        .open_regular(std::ffi::OsStr::new(name))
        .map_err(|e| e.to_string())?
        .ok_or("não é um arquivo comum (link simbólico?)")?;
    let mut content = Vec::new();
    file.take(MAX_FILE_BYTES as u64 + 1).read_to_end(&mut content).map_err(|e| e.to_string())?;
    if content.len() > MAX_FILE_BYTES {
        return Err(format!("passa de {} MiB", MAX_FILE_BYTES >> 20));
    }
    Ok(content)
}
