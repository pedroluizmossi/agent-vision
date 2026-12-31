//! Os arquivos que o PR da tarefa isolada publica, a partir do commit fixado na worktree (ADR 0038). Quem os leva ao
//! serviço é o provedor do repositório ([`crate::providers::pulls::publish`]).

use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, anyhow};
use git2::{Delta, FileMode, Oid, Repository};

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

fn too_many() -> PublishError {
    PublishError::Stale(format!("a edição muda mais de {MAX_FILES} arquivos"))
}

/// Os arquivos que a tarefa mudou em relação a `start`, o commit de onde ela parte (`git::start_point`). Worktree ativa: a pasta, com
/// arquivos novos e mudanças sem commit; mesclada: o commit mesclado. Descartada: erro.
pub fn changed_files(wt: &TaskWorktree, start: Oid) -> Result<Vec<ChangedFile>, PublishError> {
    let mut options = crate::git::diff_options();
    options.include_untracked(true).recurse_untracked_dirs(true);
    let (repo, merged) = match wt.state {
        WorktreeState::Active => (crate::git::include::open_from(&wt.path, start).context("abrir a worktree da tarefa")?, None),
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
    // Na pasta, o que o sparse checkout deixou de fora falta sem ter sido apagado.
    let sparse = merged.is_none().then(|| crate::git::Sparse::new(&repo));
    let mut files = Vec::new();
    let mut total = 0usize;
    for delta in diff.deltas() {
        if sparse.as_ref().is_some_and(|sparse| sparse.hides(&delta)) {
            continue;
        }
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
        let content = if root.is_some() { as_stored(&repo, &path, content)? } else { content };
        files.push(ChangedFile { path, content: Some(content), executable });
        // Já para aqui: não lê o resto de uma edição que não vai sair.
        if files.len() > MAX_FILES {
            return Err(too_many());
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    // Os apagados pulam a conta do laço.
    if files.len() > MAX_FILES {
        return Err(too_many());
    }
    Ok(files)
}

/// O conteúdo da pasta como o git o guardaria: com `core.autocrlf` (o padrão do Git do Windows) ou `eol=crlf`, a pasta tem
/// CRLF e o repositório, LF. Publicar o CRLF mudaria o arquivo inteiro no PR.
fn as_stored(repo: &Repository, path: &str, content: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    if !content.contains(&b'\r') {
        return Ok(content);
    }
    let mut writer = repo.blob_writer(Some(Path::new(path)))?;
    writer.write_all(&content)?;
    let blob = repo.find_blob(writer.commit()?)?;
    Ok(blob.content().to_vec())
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

#[cfg(test)]
mod tests {
    use super::*;

    /// O teto de arquivos (ADR 0038) vale também para os apagados, que antes passavam sem conta.
    #[test]
    fn apagar_mais_arquivos_que_o_teto_recusa_a_publicacao() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::paths::canonicalize(dir.path()).unwrap().join("repo");
        let repo = Repository::init(&root).unwrap();
        let mut index = repo.index().unwrap();
        for i in 0..=MAX_FILES {
            let name = format!("{i}.txt");
            std::fs::write(root.join(&name), "x\n").unwrap();
            index.add_path(Path::new(&name)).unwrap();
        }
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
        let start = repo.commit(Some("HEAD"), &who, &who, "início", &tree, &[]).unwrap();

        let wt = crate::git::create_worktree(&root, &dir.path().join("wt"), "abcd1234").unwrap();
        for i in 0..=MAX_FILES {
            std::fs::remove_file(Path::new(&wt.path).join(format!("{i}.txt"))).unwrap();
        }
        let refused = changed_files(&wt, start).unwrap_err().to_string();
        assert!(refused.contains("mais de 100 arquivos"), "{refused}");
    }

    #[test]
    fn o_que_o_sparse_checkout_deixou_de_fora_nao_e_publicado_como_apagado() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::paths::canonicalize(dir.path()).unwrap().join("repo");
        let repo = Repository::init(&root).unwrap();
        let mut index = repo.index().unwrap();
        for name in ["dentro/x.txt", "fora/y.txt"] {
            std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
            std::fs::write(root.join(name), "x\n").unwrap();
            index.add_path(Path::new(name)).unwrap();
        }
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
        let start = repo.commit(Some("HEAD"), &who, &who, "início", &tree, &[]).unwrap();

        let wt = crate::git::create_worktree(&root, &dir.path().join("wt"), "abcd1234").unwrap();
        let sparse = std::process::Command::new("git").args(["-C", &wt.path, "sparse-checkout", "set", "--cone", "dentro"]).status().unwrap();
        assert!(sparse.success() && !Path::new(&wt.path).join("fora").exists());
        std::fs::write(Path::new(&wt.path).join("dentro/x.txt"), "mudou\n").unwrap();

        let files = changed_files(&wt, start).unwrap();
        assert_eq!(files.iter().map(|f| (f.path.as_str(), f.content.is_some())).collect::<Vec<_>>(), [("dentro/x.txt", true)]);
    }

    #[test]
    fn a_pasta_com_crlf_publica_o_conteudo_que_o_git_guarda() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::paths::canonicalize(dir.path()).unwrap().join("repo");
        let repo = Repository::init(&root).unwrap();
        repo.config().unwrap().set_bool("core.autocrlf", true).unwrap();
        std::fs::write(root.join("a.txt"), "um\ndois\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
        let start = repo.commit(Some("HEAD"), &who, &who, "início", &tree, &[]).unwrap();

        let wt = crate::git::create_worktree(&root, &dir.path().join("wt"), "abcd1234").unwrap();
        let file = Path::new(&wt.path).join("a.txt");
        assert_eq!(std::fs::read(&file).unwrap(), b"um\r\ndois\r\n", "a pasta tem CRLF");
        std::fs::write(&file, "um\r\nDOIS\r\n").unwrap();
        std::fs::write(Path::new(&wt.path).join("b.bin"), b"\0\r\n").unwrap();
        let files: Vec<_> = changed_files(&wt, start).unwrap().into_iter().map(|f| (f.path, f.content.unwrap())).collect();
        assert_eq!(files, [("a.txt".to_owned(), b"um\nDOIS\n".to_vec()), ("b.bin".to_owned(), b"\0\r\n".to_vec())]);
    }
}
