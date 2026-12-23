//! Publicação do PR da tarefa isolada a partir do commit fixado na worktree (ADR 0038).

use std::io::Read;
use std::path::Path;

use anyhow::{Context, anyhow, bail};
use base64::Engine;
use git2::{Delta, DiffOptions, FileMode, Oid, Repository};
use serde_json::json;

use super::pr::{self, check_repo, clip_chars, run_gh_input, valid_ref_name, valid_sha};
use super::{PublishedPull, PublishedState, PullRef};
use crate::model::{TaskWorktree, WorktreeState};

/// Arquivos alterados numa publicação.
pub const MAX_FILES: usize = 100;
/// Tamanho de um arquivo publicado.
pub const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
/// Soma dos arquivos publicados.
pub const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;
/// Respostas pequenas do `gh` (`--jq`).
const SMALL_BYTES: usize = 64 * 1024;
const MAX_TITLE_CHARS: usize = 200;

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
    /// O destino mudou no GitHub desde que a edição começou, ou a worktree tem o que não dá para publicar.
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

/// Os arquivos que a tarefa mudou em relação ao commit de partida (`wt.base`). Worktree ativa: a pasta, com
/// arquivos novos e mudanças sem commit; mesclada: o commit mesclado. Descartada: erro.
pub fn changed_files(wt: &TaskWorktree) -> Result<Vec<ChangedFile>, PublishError> {
    let base = Oid::from_str(&wt.base).context("commit de partida inválido na worktree")?;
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
    let old = repo.find_commit(base).context("o commit de partida da worktree sumiu")?.tree()?;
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

/// O que publicar.
pub struct PublishRequest<'a> {
    pub owner: &'a str,
    pub repo: &'a str,
    /// O branch da tarefa.
    pub branch: &'a str,
    pub title: &'a str,
    pub message: &'a str,
    pub body: &'a str,
    pub files: &'a [ChangedFile],
    /// O commit que a publicação anterior pôs no branch. Se o branch já existe e está em outro commit, alguém
    /// empurrou ali: a publicação é recusada em vez de apagar o trabalho (sem a anterior, o branch é do bot).
    pub expected_head: Option<&'a str>,
    pub onto: Onto<'a>,
}

/// De onde o commit de uma publicação parte, quando não é do branch padrão.
pub struct Onto<'a> {
    /// O commit cuja tree os arquivos alteram: o de onde a worktree partiu. Precisa estar no GitHub.
    pub tree_of: &'a str,
    /// O pai do commit novo: o mesmo, na primeira publicação; depois, o commit publicado antes.
    pub parent: &'a str,
    /// Refaz o branch: ele passa a apontar para o commit novo mesmo sem descender do que está lá. Só com o pedido
    /// do usuário, que já viu o aviso: os commits que outra pessoa pôs no branch saem dele.
    pub rebuild: bool,
}

/// Uma linha só, sem controles, com teto.
fn one_line(text: &str, max: usize) -> String {
    let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    clip_chars(line.split_whitespace().collect::<Vec<_>>().join(" ").as_str(), max).to_owned()
}

/// `gh` com stdin opcional; a saída (aparada) como texto.
async fn gh_text(gh: &Path, args: &[&str], input: Option<Vec<u8>>) -> anyhow::Result<String> {
    let (stdout, truncated) = run_gh_input(gh, args, input, SMALL_BYTES).await?;
    if truncated {
        bail!("resposta grande demais do gh");
    }
    Ok(String::from_utf8_lossy(&stdout).trim().to_owned())
}

/// Um SHA de 40 dígitos na saída do `gh`.
fn sha_out(text: String, what: &str) -> anyhow::Result<String> {
    let sha = text.trim().to_ascii_lowercase();
    if valid_sha(&sha, 40) { Ok(sha) } else { bail!("o gh não devolveu o SHA de {what}") }
}

fn is_not_found(error: &anyhow::Error) -> bool {
    let text = format!("{error:#}");
    text.contains("HTTP 404") || text.contains("Not Found")
}

/// O branch padrão do repositório no GitHub.
pub async fn default_branch(gh: &Path, owner: &str, repo: &str) -> anyhow::Result<String> {
    check_repo(owner, repo)?;
    let branch = gh_text(gh, &["api", &format!("repos/{owner}/{repo}"), "--jq", ".default_branch"], None).await?;
    if !valid_ref_name(&branch) {
        bail!("o gh não devolveu o branch padrão de {owner}/{repo}");
    }
    Ok(branch)
}

/// O PR citado num texto do `gh` (a saída do `pr create`, ou o erro de "já existe").
fn pull_in(text: &str, owner: &str, repo: &str) -> Option<PullRef> {
    text.split_whitespace()
        .filter(|word| word.contains("github.com/"))
        .filter_map(|word| pr::parse_url(word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '/' && c != ':' && c != '.')).ok())
        .find(|pull| pull.owner.eq_ignore_ascii_case(owner) && pull.repo.eq_ignore_ascii_case(repo))
}

/// Publica: confere os arquivos contra o branch padrão do GitHub, cria blobs, tree, commit e o branch, e abre o PR.
pub async fn publish(gh: &Path, request: &PublishRequest<'_>) -> Result<PublishedPull, PublishError> {
    publish_to(gh, None, request).await
}

/// Atualizar uma branch vinculada já atualiza o PR, mesmo se o destino não for o branch padrão.
pub(crate) async fn publish_to(gh: &Path, existing: Option<u32>, request: &PublishRequest<'_>) -> Result<PublishedPull, PublishError> {
    let (owner, repo) = (request.owner, request.repo);
    check_repo(owner, repo)?;
    if !valid_ref_name(request.branch) {
        return Err(anyhow!("branch inválido: {}", clip_chars(request.branch, 80)).into());
    }
    if request.files.is_empty() {
        return Err(PublishError::Stale("a edição não mudou nenhum arquivo".into()));
    }
    let api = |rest: &str| format!("repos/{owner}/{repo}/{rest}");
    let base_branch = default_branch(gh, owner, repo).await?;
    if existing.is_some() && request.branch == base_branch {
        return Err(PublishError::Stale("a publicação não pode mover o branch padrão do repositório".into()));
    }
    let onto = &request.onto;
    if !valid_sha(onto.tree_of, 40) || !valid_sha(onto.parent, 40) {
        return Err(anyhow!("commit de partida inválido").into());
    }
    let (head, tree_of) = (onto.parent.to_owned(), onto.tree_of.to_owned());
    let base_tree = match gh_text(gh, &["api", &api(&format!("git/commits/{tree_of}")), "--jq", ".tree.sha"], None).await {
        Ok(tree) => sha_out(tree, "tree")?,
        Err(e) if is_not_found(&e) => {
            return Err(PublishError::Stale(format!(
                "o commit de onde a tarefa partiu (@{}) não está em {owner}/{repo}: publique a branch do projeto no GitHub e tente de novo",
                clip_chars(&tree_of, 7)
            )));
        }
        Err(e) => return Err(e.into()),
    };

    let mut entries = Vec::with_capacity(request.files.len());
    for file in request.files {
        let sha = match &file.content {
            Some(content) => {
                let body = json!({ "content": base64::engine::general_purpose::STANDARD.encode(content), "encoding": "base64" });
                let sha = gh_text(gh, &["api", &api("git/blobs"), "--method", "POST", "--input", "-", "--jq", ".sha"], Some(serde_json::to_vec(&body).map_err(anyhow::Error::from)?)).await?;
                Some(sha_out(sha, &file.path)?)
            }
            None => None,
        };
        entries.push(json!({
            "path": file.path,
            "mode": if file.executable { "100755" } else { "100644" },
            "type": "blob",
            "sha": sha,
        }));
    }
    let tree_body = json!({ "base_tree": base_tree, "tree": entries });
    let tree = sha_out(gh_text(gh, &["api", &api("git/trees"), "--method", "POST", "--input", "-", "--jq", ".sha"], Some(serde_json::to_vec(&tree_body).map_err(anyhow::Error::from)?)).await?, "tree")?;
    let commit_body = json!({ "message": request.message, "tree": tree, "parents": [head] });
    let commit = sha_out(gh_text(gh, &["api", &api("git/commits"), "--method", "POST", "--input", "-", "--jq", ".sha"], Some(serde_json::to_vec(&commit_body).map_err(anyhow::Error::from)?)).await?, "commit")?;

    let ref_body = json!({ "ref": format!("refs/heads/{}", request.branch), "sha": commit });
    let created = gh_text(gh, &["api", &api("git/refs"), "--method", "POST", "--input", "-", "--jq", ".ref"], Some(serde_json::to_vec(&ref_body).map_err(anyhow::Error::from)?)).await;
    if let Err(e) = created {
        if !format!("{e:#}").contains("already exists") {
            return Err(e.into());
        }
        // O branch é do bot: passa a apontar para o commit novo, desde que ninguém tenha empurrado nele.
        let current = sha_out(
            gh_text(gh, &["api", &api(&format!("git/ref/heads/{}", request.branch)), "--jq", ".object.sha"], None).await?,
            request.branch,
        )?;
        if let Some(expected) = request.expected_head
            && !current.eq_ignore_ascii_case(expected)
        {
            return Err(PublishError::Stale(format!(
                "o branch {} de {owner}/{repo} tem commits que o bot não publicou (@{}): integre-os no PR do destino ou \
                 apague o branch antes de publicar de novo",
                request.branch,
                clip_chars(&current, 7)
            )));
        }
        // Sobre o commit publicado antes, o branch só avança; partindo do branch padrão, ele é refeito.
        let update = json!({ "sha": commit, "force": onto.rebuild });
        gh_text(gh, &["api", &api(&format!("git/refs/heads/{}", request.branch)), "--method", "PATCH", "--input", "-", "--jq", ".ref"], Some(serde_json::to_vec(&update).map_err(anyhow::Error::from)?)).await?;
    }

    if let Some(number) = existing {
        return Ok(PublishedPull {
            url: format!("https://github.com/{owner}/{repo}/pull/{number}"),
            number,
            branch: request.branch.to_owned(),
            state: PublishedState::Open,
            commit: Some(commit),
        });
    }
    let title = one_line(request.title, MAX_TITLE_CHARS);
    let pull = match gh_text(gh, &[
        "pr", "create",
        "--repo", &format!("{owner}/{repo}"),
        &format!("--head={}", request.branch),
        &format!("--base={base_branch}"),
        &format!("--title={title}"),
        "--body-file", "-",
    ], Some(request.body.as_bytes().to_vec())).await {
        Ok(out) => pull_in(&out, owner, repo).ok_or_else(|| anyhow!("o gh não devolveu o endereço do PR criado"))?,
        Err(e) => match pull_in(&format!("{e:#}"), owner, repo).filter(|_| format!("{e:#}").contains("already exists")) {
            Some(pull) => pull,
            None => return Err(e.into()),
        },
    };
    Ok(PublishedPull {
        url: pull.url(),
        number: pull.number,
        branch: request.branch.to_owned(),
        state: PublishedState::Open,
        commit: Some(commit),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acha_o_pr_na_saida_e_no_erro_do_gh() {
        let pull = pull_in("https://github.com/acme/docs/pull/7\n", "acme", "docs").unwrap();
        assert_eq!(pull.number, 7);
        let error = "gh: a pull request for branch \"av/docs-1\" into branch \"main\" already exists: https://github.com/Acme/docs/pull/9";
        assert_eq!(pull_in(error, "acme", "docs").unwrap().number, 9);
        assert!(pull_in("https://github.com/outro/docs/pull/9", "acme", "docs").is_none());
    }

}
