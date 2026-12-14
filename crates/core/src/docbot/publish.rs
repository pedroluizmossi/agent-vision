//! Publicar a correção de uma lacuna: branch, commit e PR no GitHub do destino, sem `git push` (ADR 0033).
//!
//! Regras:
//! - **Sem o binário `git` e sem credencial no daemon** (ADR 0004 e 0005): o commit nasce pela API de dados do
//!   Git, pelo `gh api` já logado: um blob por arquivo alterado, uma tree sobre a do commit de partida, o commit e a
//!   ref `refs/heads/av/docs-<lacuna>`; depois `gh pr create`. Conteúdo vai em base64 pelo stdin
//!   (`--input -`), nunca no argv.
//! - **O que vai é o que a tarefa mudou** ([`changed_files`]): o diff da worktree contra o commit de onde ela
//!   partiu, lido com `git2`. Arquivo da pasta é lido sem seguir link ([`crate::nofollow`]); link simbólico,
//!   submódulo ou arquivo grande demais recusam a publicação inteira, com o motivo.
//! - **O commit parte do branch padrão do GitHub**, não do checkout local. Para não apagar mudança de outra
//!   pessoa, cada arquivo alterado precisa estar no GitHub igual ao commit de onde a worktree partiu (mesmo blob);
//!   senão a publicação é recusada ([`PublishError::Stale`]) e o usuário prepara de novo.
//! - **Só vai o que o vínculo deixa** ([`refused_files`]): quem chama confere os padrões de leitura; arquivo de CI,
//!   de build, script ou executável ([`sensitive_path`]) nunca vai, mesmo dentro deles.
//! - Publicar de novo a mesma lacuna reaproveita o branch (atualizado à força: é do bot) e, se o PR já existe, o
//!   endereço dele; mas só se o branch ainda estiver no commit da publicação anterior
//!   ([`PublishRequest::expected_head`]): commit de outra pessoa ali recusa.
//! - O corpo do PR ([`pull_body`]) cita o PR de origem e a lacuna; o texto do modelo e do destino vai em blocos de
//!   código, para não virar menção nem markup no GitHub.
//! - Todo argumento que vai ao `gh` (dono, repositório, branch, caminho, SHA) é conferido antes.

use std::io::Read;
use std::path::Path;

use anyhow::{Context, anyhow, bail};
use base64::Engine;
use git2::{Delta, DiffOptions, FileMode, Oid, Repository};
use serde_json::json;

use super::pr::{self, check_repo, clip_chars, run_gh_input, valid_ref_name, valid_sha};
use super::{Gap, PublishedPull, PublishedState, PullRef};
use crate::model::{TaskWorktree, WorktreeState};

/// Arquivos alterados numa publicação.
pub const MAX_FILES: usize = 100;
/// Tamanho de um arquivo publicado.
pub const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
/// Soma dos arquivos publicados.
pub const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;
/// Respostas pequenas do `gh` (`--jq`).
const SMALL_BYTES: usize = 64 * 1024;
/// Um arquivo lido do GitHub para conferir o "feito".
const FILE_BYTES: usize = 2 * 1024 * 1024;
const MAX_TITLE_CHARS: usize = 200;

/// Um arquivo que a tarefa mudou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// Relativo à raiz do repositório, com `/`.
    pub path: String,
    /// O conteúdo novo; `None`: o arquivo foi apagado.
    pub content: Option<Vec<u8>>,
    pub executable: bool,
    /// O blob do arquivo no commit de onde a worktree partiu; `None` se não existia.
    pub base_blob: Option<String>,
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
        let blob_of = |file: &git2::DiffFile<'_>| (!file.id().is_zero()).then(|| file.id().to_string());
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
                files.push(ChangedFile { path: path_of(&old)?, content: None, executable: false, base_blob: blob_of(&old) });
                continue;
            }
            Delta::Renamed | Delta::Copied | Delta::Added | Delta::Modified | Delta::Untracked | Delta::Typechange => {}
        }
        let new = delta.new_file();
        let path = path_of(&new)?;
        if matches!(delta.status(), Delta::Renamed) {
            let old = delta.old_file();
            files.push(ChangedFile { path: path_of(&old)?, content: None, executable: false, base_blob: blob_of(&old) });
        }
        let executable = match new.mode() {
            FileMode::Blob => false,
            FileMode::BlobExecutable => true,
            FileMode::Link => return Err(refuse(&path, "links simbólicos não são publicados")),
            FileMode::Commit => return Err(refuse(&path, "submódulos não são publicados")),
            _ => return Err(refuse(&path, "tipo de arquivo que não dá para publicar")),
        };
        let base_blob = match delta.status() {
            Delta::Added | Delta::Untracked | Delta::Renamed | Delta::Copied => None,
            _ => blob_of(&delta.old_file()),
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
        files.push(ChangedFile { path, content: Some(content), executable, base_blob });
        if files.len() > MAX_FILES {
            return Err(PublishError::Stale(format!("a edição muda mais de {MAX_FILES} arquivos")));
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    Ok(files)
}

/// Pastas da raiz que configuram CI, automação ou ferramentas: nunca publicadas.
const SENSITIVE_DIRS: [&str; 11] = [
    ".github", ".gitlab", ".circleci", ".buildkite", ".husky", ".devcontainer", ".vscode", ".azure-pipelines", ".git",
    ".githooks", ".config",
];
/// Arquivos (pelo nome, em qualquer pasta) que rodam no CI ou no build: nunca publicados.
const SENSITIVE_FILES: [&str; 22] = [
    ".gitlab-ci.yml", ".travis.yml", "azure-pipelines.yml", "bitbucket-pipelines.yml", ".drone.yml", "jenkinsfile",
    ".pre-commit-config.yaml", "makefile", "justfile", "taskfile.yml", "dockerfile", "docker-compose.yml",
    "package.json", "cargo.toml", "build.rs", ".gitattributes", ".gitmodules", ".envrc", "netlify.toml",
    "vercel.json", "codeowners", ".npmrc",
];
/// Extensões de script: nunca publicadas.
const SENSITIVE_EXTENSIONS: [&str; 7] = ["sh", "bash", "zsh", "ps1", "bat", "cmd", "exe"];

/// Um arquivo de CI, de build ou um script: a publicação recusa, mesmo que os padrões de leitura do vínculo o
/// alcancem (o PR no destino dispararia o CI com os segredos dele).
pub fn sensitive_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    let mut parts = lower.split('/');
    let first = parts.next().unwrap_or_default();
    let name = lower.rsplit('/').next().unwrap_or_default();
    let extension = name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or_default();
    (lower.contains('/') && SENSITIVE_DIRS.contains(&first))
        || SENSITIVE_FILES.contains(&name)
        || name.starts_with("dockerfile")
        || SENSITIVE_EXTENSIONS.contains(&extension)
}

/// Os caminhos que a publicação não envia, com o motivo: fora do que `allowed` aceita (os padrões de leitura do
/// vínculo), de CI/build/script ([`sensitive_path`]) ou executável.
pub fn refused_files(files: &[ChangedFile], allowed: &dyn Fn(&str) -> bool) -> Vec<String> {
    files
        .iter()
        .filter_map(|file| {
            let why = if sensitive_path(&file.path) {
                "arquivo de CI, de build ou script"
            } else if file.executable {
                "executável"
            } else if !allowed(&file.path) {
                "fora dos padrões de leitura do vínculo"
            } else {
                return None;
            };
            Some(format!("{} ({why})", clip_chars(&file.path, 200)))
        })
        .collect()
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
    /// O branch novo, `av/docs-<lacuna>`.
    pub branch: &'a str,
    pub title: &'a str,
    pub message: &'a str,
    pub body: &'a str,
    pub files: &'a [ChangedFile],
    /// O commit que a publicação anterior pôs no branch. Se o branch já existe e está em outro commit, alguém
    /// empurrou ali: a publicação é recusada em vez de apagar o trabalho (sem a anterior, o branch é do bot).
    pub expected_head: Option<&'a str>,
    /// `None`: o commit parte do branch padrão do GitHub, e cada arquivo precisa estar lá como no commit de onde
    /// a worktree partiu (a regra do bot de documentação). `Some`: o commit parte de onde quem chama diz
    /// ([`Onto`]), sem essa conferência (o PR de uma tarefa, ADR 0038).
    pub onto: Option<Onto<'a>>,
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

/// O branch de publicação de uma lacuna.
pub fn branch_for(gap: &Gap) -> String {
    format!("av/docs-{}", &gap.id.simple().to_string()[..8])
}

/// Percent-encoding de uma parte de caminho da API (o que não é `A-Za-z0-9-._~` vira `%XX`).
fn encode_segment(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for byte in part.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn encode_path(path: &str) -> String {
    path.split('/').map(encode_segment).collect::<Vec<_>>().join("/")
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

/// O blob de `path` no commit `rev` do GitHub; `None` se o arquivo não existe ali.
async fn remote_blob(gh: &Path, owner: &str, repo: &str, rev: &str, path: &str) -> anyhow::Result<Option<String>> {
    let api = format!("repos/{owner}/{repo}/contents/{}?ref={rev}", encode_path(path));
    match gh_text(gh, &["api", &api, "--jq", ".sha"], None).await {
        Ok(sha) => Ok(Some(sha_out(sha, path)?)),
        Err(e) if is_not_found(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// As linhas de `path` no branch `branch` do GitHub, para conferir o "feito"; `None` se o arquivo não existe.
pub async fn remote_file(gh: &Path, owner: &str, repo: &str, branch: &str, path: &str) -> anyhow::Result<Option<Vec<String>>> {
    check_repo(owner, repo)?;
    if !valid_ref_name(branch) || !valid_path(path) {
        bail!("branch ou caminho inválido");
    }
    let api = format!("repos/{owner}/{repo}/contents/{}?ref={branch}", encode_path(path));
    match run_gh_input(gh, &["api", &api, "--header", "Accept: application/vnd.github.raw+json"], None, FILE_BYTES).await {
        Ok((_, true)) => bail!("{path} passa de {} MiB", FILE_BYTES >> 20),
        Ok((stdout, false)) => Ok(Some(String::from_utf8_lossy(&stdout).lines().map(str::to_owned).collect())),
        Err(e) if is_not_found(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// O estado de um PR publicado: `gh pr view <n> --repo o/r --json state --jq .state`.
pub async fn pull_state(gh: &Path, owner: &str, repo: &str, number: u32) -> anyhow::Result<PublishedState> {
    check_repo(owner, repo)?;
    let state = gh_text(gh, &["pr", "view", &number.to_string(), "--repo", &format!("{owner}/{repo}"), "--json", "state", "--jq", ".state"], None).await?;
    Ok(match state.as_str() {
        "OPEN" => PublishedState::Open,
        "MERGED" => PublishedState::Merged,
        "CLOSED" => PublishedState::Closed,
        other => bail!("estado de PR desconhecido: {}", clip_chars(other, 40)),
    })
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
    let (head, tree_of) = match &request.onto {
        Some(onto) => {
            if !valid_sha(onto.tree_of, 40) || !valid_sha(onto.parent, 40) {
                return Err(anyhow!("commit de partida inválido").into());
            }
            (onto.parent.to_owned(), onto.tree_of.to_owned())
        }
        None => {
            let head = pr::remote_head(gh, owner, repo, &base_branch).await?;
            (head.clone(), head)
        }
    };
    let base_tree = match gh_text(gh, &["api", &api(&format!("git/commits/{tree_of}")), "--jq", ".tree.sha"], None).await {
        Ok(tree) => sha_out(tree, "tree")?,
        Err(e) if request.onto.is_some() && is_not_found(&e) => {
            return Err(PublishError::Stale(format!(
                "o commit de onde a tarefa partiu (@{}) não está em {owner}/{repo}: publique a branch do projeto no GitHub e tente de novo",
                clip_chars(&tree_of, 7)
            )));
        }
        Err(e) => return Err(e.into()),
    };

    // Nada de apagar o que mudou no GitHub depois que a edição partiu.
    for file in request.files.iter().filter(|_| request.onto.is_none()) {
        let remote = remote_blob(gh, owner, repo, &head, &file.path).await?;
        if remote != file.base_blob {
            return Err(PublishError::Stale(format!(
                "{} mudou em {owner}/{repo}@{base_branch} desde que a edição começou: atualize o checkout do destino e \
                 prepare a edição de novo",
                clip_chars(&file.path, 200)
            )));
        }
    }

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
        let update = json!({ "sha": commit, "force": request.onto.as_ref().is_none_or(|onto| onto.rebuild) });
        gh_text(gh, &["api", &api(&format!("git/refs/heads/{}", request.branch)), "--method", "PATCH", "--input", "-", "--jq", ".ref"], Some(serde_json::to_vec(&update).map_err(anyhow::Error::from)?)).await?;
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

/// Bloco de código com cerca maior que qualquer sequência de crases do texto.
fn code_block(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}text\n{}\n{fence}\n", text.trim_end())
}

/// O corpo do PR no destino: o PR de origem, a lacuna (onde, a citação, o porquê) e o aviso de revisão.
pub fn pull_body(bot_name: &str, source: &PullRef, source_title: &str, gap: &Gap) -> String {
    let lines = if gap.start_line == gap.end_line { gap.start_line.to_string() } else { format!("{}-{}", gap.start_line, gap.end_line) };
    let mut out = format!(
        "Correção de documentação aberta pelo bot **{}** do agent-vision a partir de {} ({}).\n\n\
         **Lacuna:** `{}:{lines}` (commit `{}` do destino)\n\n**Trecho que ficou errado:**\n\n{}\n**Por quê:**\n\n{}",
        one_line(bot_name, 80),
        source.url(),
        one_line(source_title, 200),
        one_line(&gap.path, 300),
        clip_chars(&gap.target_sha, 12),
        code_block(&gap.quote),
        code_block(&gap.why),
    );
    if gap.derived {
        out.push_str("\nA passagem não cita o valor antigo, mas depende dele.\n");
    }
    out.push_str("\nO bot não faz merge: revise antes de mesclar.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caminho_da_api_escapa_cada_parte() {
        assert_eq!(encode_path("content/auth/tokens.md"), "content/auth/tokens.md");
        assert_eq!(encode_path("docs/guia rápido/a&b.md"), "docs/guia%20r%C3%A1pido/a%26b.md");
        assert!(!valid_path("../fora.md"));
        assert!(!valid_path("/abs.md"));
        assert!(!valid_path("a//b.md"));
        assert!(valid_path("a/b.md"));
    }

    #[test]
    fn publicacao_recusa_ci_scripts_e_o_que_o_vinculo_nao_le() {
        let file = |path: &str, executable: bool| ChangedFile { path: path.into(), content: Some(vec![]), executable, base_blob: None };
        let docs = |path: &str| path.starts_with("content/") || path.starts_with(".github/");
        let files = [
            file("content/auth/tokens.md", false),
            file(".github/workflows/ci.yml", false),
            file("content/deploy.sh", false),
            file("content/tool.md", true),
            file("src/lib.rs", false),
            file("content/Makefile", false),
        ];
        let refused = refused_files(&files, &docs);
        assert_eq!(refused.len(), 5, "{refused:?}");
        assert!(refused[0].starts_with(".github/workflows/ci.yml (arquivo de CI"));
        assert!(refused.iter().any(|r| r.starts_with("src/lib.rs (fora dos padrões")));
        assert!(refused.iter().any(|r| r.starts_with("content/tool.md (executável")));
        assert!(!sensitive_path("content/github/guia.md"));
        assert!(!sensitive_path(".github.md"));
        assert!(sensitive_path("Dockerfile.dev"));
    }

    #[test]
    fn acha_o_pr_na_saida_e_no_erro_do_gh() {
        let pull = pull_in("https://github.com/acme/docs/pull/7\n", "acme", "docs").unwrap();
        assert_eq!(pull.number, 7);
        let error = "gh: a pull request for branch \"av/docs-1\" into branch \"main\" already exists: https://github.com/Acme/docs/pull/9";
        assert_eq!(pull_in(error, "acme", "docs").unwrap().number, 9);
        assert!(pull_in("https://github.com/outro/docs/pull/9", "acme", "docs").is_none());
    }

    #[test]
    fn corpo_cerca_o_texto_do_modelo_em_bloco_de_codigo() {
        let gap: Gap = serde_json::from_value(json!({
            "id": "00000000-0000-0000-0000-000000000001", "request_id": "00000000-0000-0000-0000-000000000002",
            "bot_id": "00000000-0000-0000-0000-000000000003",
            "link": { "id": "00000000-0000-0000-0000-000000000004", "from_project": "00000000-0000-0000-0000-000000000005",
                      "to_project": "00000000-0000-0000-0000-000000000006" },
            "target_project": "00000000-0000-0000-0000-000000000006", "path": "content/auth/tokens.md",
            "start_line": 3, "end_line": 3, "quote": "válido por 24 horas ``` @alguem", "subject": "TTL", "fingerprint": "x",
            "why": "@time contradiz", "state": "ready", "first_analysis": "00000000-0000-0000-0000-000000000007",
            "last_analysis": "00000000-0000-0000-0000-000000000007", "last_sha": "abc", "target_sha": "a17e0c4a17e0c4",
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"
        })).unwrap();
        let pull = PullRef { owner: "acme".into(), repo: "api".into(), number: 42 };
        let body = pull_body("Documentação", &pull, "Token de 1 h", &gap);
        assert!(body.contains("https://github.com/acme/api/pull/42"));
        assert!(body.contains("`content/auth/tokens.md:3`"));
        assert!(body.contains("````text\nválido por 24 horas ``` @alguem\n````"), "{body}");
        assert!(body.contains("```text\n@time contradiz\n```"));
        assert_eq!(branch_for(&gap), "av/docs-00000000");
    }
}
