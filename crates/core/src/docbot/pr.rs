//! Leitura de um PR do GitHub pelo `gh` (ADR 0005: o core não tem rede, a CLI já tem o login).
//!
//! - O endereço vem do usuário: `parse_url` aceita só `github.com/<dono>/<repo>/pull/<n>` (com sufixos como
//!   `/files`) e a forma curta `dono/repo#n`; dono e repo seguem os caracteres que o GitHub aceita.
//! - O head SHA lido aqui é o commit que a análise fixa; todo o resto (diff, arquivos) é desse SHA.
//! - Título, corpo e diff são conteúdo de terceiros: vão para o prompt cercados (`report`).
//! - **O `gh` é o das integrações** ([`gh_program`]: `AV_GH_BIN`, senão o do `PATH`), aberto por
//!   `process::spawn` sem perguntas nem cor, com prazo ([`TIMEOUT`]) e teto na saída: o que passa do teto é
//!   cortado (o diff, marcado truncado) ou recusado (JSON), e o processo é encerrado com a árvore.
//! - Todo argumento que vai ao `gh` (dono, repo, branch, tag, SHA) é conferido antes: nada que comece com `-`
//!   nem saia dos caracteres esperados chega ao argv.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use super::PullRef;
use crate::process;

/// Prazo de cada chamada ao `gh`.
pub const TIMEOUT: Duration = Duration::from_secs(60);
/// Teto do diff do PR; o que passa fica de fora e o diff sai marcado truncado.
pub const DIFF_BYTES: usize = 400 * 1024;
/// Teto da resposta do `gh pr view` (com a lista de arquivos).
const VIEW_BYTES: usize = 4 * 1024 * 1024;
/// Teto das respostas pequenas (`--jq`).
const SMALL_BYTES: usize = 64 * 1024;
const STDERR_BYTES: usize = 16 * 1024;
const MAX_TITLE_CHARS: usize = 300;
const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_REF_CHARS: usize = 255;
/// Arquivos do PR guardados; o resto fica de fora.
pub const MAX_PULL_FILES: usize = 3000;
/// Releases consultadas por `release_containing`.
const MAX_RELEASES: usize = 20;

const VIEW_FIELDS: &str = "number,url,title,body,state,headRefOid,baseRefOid,baseRefName,headRefName,mergeCommit,files";

/// Estado de um PR no GitHub.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullState {
    Open,
    Merged,
    Closed,
}

/// Um arquivo alterado no PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullFile {
    pub path: String,
    pub additions: u32,
    pub deletions: u32,
}

/// O que a análise precisa de um PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullInfo {
    pub pull: PullRef,
    pub title: String,
    pub body: String,
    pub state: PullState,
    pub head_sha: String,
    pub base_sha: String,
    /// Branch de destino do PR (`main`).
    pub base_ref: String,
    pub head_ref: String,
    pub merge_sha: Option<String>,
    pub files: Vec<PullFile>,
}

// ------------------------------------------------------------------ endereço

/// Lê o endereço de um PR: `https://github.com/<dono>/<repo>/pull/<n>` (com ou sem esquema e `www.`, com
/// sufixos como `/files`, `?…` e `#…`) ou `dono/repo#n`. Outro host, outro caminho ou número inválido: erro.
pub fn parse_url(input: &str) -> Result<PullRef, String> {
    let text = input.trim();
    if text.is_empty() {
        return Err("informe o endereço do PR".into());
    }
    if text.len() > 500 {
        return Err("endereço longo demais".into());
    }
    let invalid = || format!("endereço de PR inválido: use https://github.com/<dono>/<repo>/pull/<número> ou dono/repo#número ({})", clip_chars(text, 80));
    let lower = text.to_ascii_lowercase();
    let is_url = lower.contains("://") || lower.starts_with("github.com/") || lower.starts_with("www.github.com/");
    if !is_url {
        let (repo, number) = text.split_once('#').ok_or_else(invalid)?;
        let (owner, repo) = repo.split_once('/').ok_or_else(invalid)?;
        return build_ref(owner, repo, number).ok_or_else(invalid);
    }
    let rest = ["https://", "http://"]
        .iter()
        .find_map(|scheme| lower.starts_with(scheme).then(|| &text[scheme.len()..]))
        .unwrap_or(if lower.contains("://") { "" } else { text });
    let (host, path) = rest.split_once('/').ok_or_else(invalid)?;
    let host = host.to_ascii_lowercase();
    if host != "github.com" && host != "www.github.com" {
        return Err(format!("só PRs do github.com são aceitos (veio {})", clip_chars(&host, 80)));
    }
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        [owner, repo, "pull", number, ..] => build_ref(owner, repo, number).ok_or_else(invalid),
        _ => Err(invalid()),
    }
}

fn build_ref(owner: &str, repo: &str, number: &str) -> Option<PullRef> {
    if !valid_owner(owner) || !valid_repo(repo) {
        return None;
    }
    if number.is_empty() || number.len() > 10 || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number: u32 = number.parse().ok().filter(|n| *n > 0)?;
    Some(PullRef { owner: owner.to_owned(), repo: repo.to_owned(), number })
}

/// Dono no GitHub: letras, números e `-`, sem começar nem terminar com `-`, até 39.
fn valid_owner(owner: &str) -> bool {
    !owner.is_empty()
        && owner.len() <= 39
        && owner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !owner.starts_with('-')
        && !owner.ends_with('-')
}

/// Repositório no GitHub: letras, números, `-`, `_` e `.`, sem ser `.`/`..` nem começar com `-`, até 100.
fn valid_repo(repo: &str) -> bool {
    !matches!(repo, "" | "." | "..")
        && repo.len() <= 100
        && !repo.starts_with('-')
        && repo.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub(super) fn check_repo(owner: &str, repo: &str) -> anyhow::Result<()> {
    if valid_owner(owner) && valid_repo(repo) {
        Ok(())
    } else {
        bail!("repositório do GitHub inválido: {}/{}", clip_chars(owner, 40), clip_chars(repo, 100))
    }
}

/// SHA de commit em hexadecimal (abreviado ou inteiro), em minúsculas.
pub(super) fn valid_sha(sha: &str, min: usize) -> bool {
    (min..=64).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Nome de branch ou tag que pode ir num caminho da API: sem espaço, `..`, `-` no começo nem caracteres de URL.
pub(super) fn valid_ref_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_REF_CHARS
        && !name.starts_with(['-', '/'])
        && !name.ends_with('/')
        && !name.contains("..")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'+'))
}

// ------------------------------------------------------------------- o gh

/// O binário do `gh`, com a regra das integrações: `AV_GH_BIN`, senão `gh` no `PATH`. Sem achar, devolve o
/// nome como está, e a chamada falha com o erro de "não encontrado".
pub fn gh_program() -> PathBuf {
    let configured = std::env::var_os("AV_GH_BIN")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("gh"));
    which::which(&configured).unwrap_or(configured)
}

/// Lê o PR: `gh pr view <n> --repo o/r --json …`.
pub async fn fetch(gh: &Path, pull: &PullRef) -> anyhow::Result<PullInfo> {
    check_repo(&pull.owner, &pull.repo)?;
    let number = pull.number.to_string();
    let repo = format!("{}/{}", pull.owner, pull.repo);
    let (stdout, truncated) = run_gh(gh, &["pr", "view", &number, "--repo", &repo, "--json", VIEW_FIELDS], VIEW_BYTES).await?;
    if truncated {
        bail!("a resposta do gh sobre {} passou de {} MiB", pull.label(), VIEW_BYTES >> 20);
    }
    let json: Value = serde_json::from_slice(&stdout).context("resposta inesperada do gh pr view")?;
    parse_view(pull, &json)
}

/// Monta o [`PullInfo`] da saída do `gh pr view --json …`. Título e corpo com teto; SHAs conferidos; arquivos
/// até [`MAX_PULL_FILES`].
pub fn parse_view(pull: &PullRef, json: &Value) -> anyhow::Result<PullInfo> {
    let obj = json.as_object().ok_or_else(|| anyhow!("resposta inesperada do gh: não é um objeto"))?;
    if let Some(number) = obj.get("number").and_then(Value::as_u64)
        && number != u64::from(pull.number)
    {
        bail!("o gh devolveu o PR #{number} em vez de {}", pull.label());
    }
    let text = |key: &str| obj.get(key).and_then(Value::as_str).unwrap_or_default();
    let state = match text("state") {
        "OPEN" => PullState::Open,
        "MERGED" => PullState::Merged,
        "CLOSED" => PullState::Closed,
        other => bail!("estado de PR desconhecido: {}", clip_chars(other, 40)),
    };
    let sha = |key: &str| -> anyhow::Result<String> {
        let value = text(key);
        if valid_sha(value, 40) {
            Ok(value.to_ascii_lowercase())
        } else {
            bail!("o gh não devolveu um SHA válido em {key}")
        }
    };
    let merge_sha = obj
        .get("mergeCommit")
        .and_then(|commit| commit.get("oid"))
        .and_then(Value::as_str)
        .filter(|oid| valid_sha(oid, 40))
        .map(str::to_ascii_lowercase);
    let files = obj
        .get("files")
        .and_then(Value::as_array)
        .map(|files| {
            files
                .iter()
                .filter_map(|file| {
                    let path = file.get("path").and_then(Value::as_str)?;
                    if path.is_empty() || path.len() > 1024 || path.contains('\0') {
                        return None;
                    }
                    let count = |key: &str| {
                        file.get(key).and_then(Value::as_u64).map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX))
                    };
                    Some(PullFile { path: path.to_owned(), additions: count("additions"), deletions: count("deletions") })
                })
                .take(MAX_PULL_FILES)
                .collect()
        })
        .unwrap_or_default();
    Ok(PullInfo {
        pull: pull.clone(),
        title: clip_chars(text("title"), MAX_TITLE_CHARS).to_owned(),
        body: clip_bytes(text("body"), MAX_BODY_BYTES).to_owned(),
        state,
        head_sha: sha("headRefOid")?,
        base_sha: sha("baseRefOid")?,
        base_ref: clip_chars(text("baseRefName"), MAX_REF_CHARS).to_owned(),
        head_ref: clip_chars(text("headRefName"), MAX_REF_CHARS).to_owned(),
        merge_sha,
        files,
    })
}

/// O diff do PR (`gh pr diff <n> --repo o/r`), até [`DIFF_BYTES`], cortado no fim de uma linha. Devolve
/// `(diff, truncado)`.
pub async fn diff(gh: &Path, pull: &PullRef) -> anyhow::Result<(String, bool)> {
    check_repo(&pull.owner, &pull.repo)?;
    let number = pull.number.to_string();
    let repo = format!("{}/{}", pull.owner, pull.repo);
    let (mut stdout, truncated) = run_gh(gh, &["pr", "diff", &number, "--repo", &repo], DIFF_BYTES).await?;
    if truncated && let Some(end) = stdout.iter().rposition(|&b| b == b'\n') {
        stdout.truncate(end + 1);
    }
    Ok((String::from_utf8_lossy(&stdout).into_owned(), truncated))
}

/// O SHA do branch no GitHub: `gh api repos/{o}/{r}/commits/{branch} --jq .sha`.
pub async fn remote_head(gh: &Path, owner: &str, repo: &str, branch: &str) -> anyhow::Result<String> {
    check_repo(owner, repo)?;
    if !valid_ref_name(branch) {
        bail!("nome de branch inválido: {}", clip_chars(branch, 80));
    }
    let path = format!("repos/{owner}/{repo}/commits/{branch}");
    let (stdout, _) = run_gh(gh, &["api", &path, "--jq", ".sha"], SMALL_BYTES).await?;
    let sha = String::from_utf8_lossy(&stdout).trim().to_ascii_lowercase();
    if !valid_sha(&sha, 40) {
        bail!("o gh não devolveu um SHA para {owner}/{repo}@{}", clip_chars(branch, 80));
    }
    Ok(sha)
}

/// A release mais antiga que contém o commit, entre as últimas [`MAX_RELEASES`] publicadas (sem rascunhos
/// nem pré-releases). Vai da mais nova para a mais velha (`gh api repos/{o}/{r}/compare/{sha}...{tag}` com
/// status `ahead` ou `identical`) e para na primeira que não contém: as releases seguem o histórico, então
/// a busca custa uma chamada a mais que as releases com o commit. `None` se nem a mais nova o contém.
pub async fn release_containing(gh: &Path, owner: &str, repo: &str, sha: &str) -> anyhow::Result<Option<String>> {
    check_repo(owner, repo)?;
    if !valid_sha(sha, 7) {
        bail!("SHA inválido: {}", clip_chars(sha, 80));
    }
    let releases = format!("repos/{owner}/{repo}/releases?per_page={MAX_RELEASES}");
    let jq = "[.[] | select(.draft | not) | select(.prerelease | not) | .tag_name]";
    let (stdout, truncated) = run_gh(gh, &["api", &releases, "--jq", jq], SMALL_BYTES).await?;
    if truncated {
        bail!("a lista de releases de {owner}/{repo} veio grande demais");
    }
    let tags: Vec<String> = serde_json::from_slice(&stdout).context("resposta inesperada do gh sobre as releases")?;
    let mut found = None;
    for tag in tags.into_iter().filter(|tag| valid_ref_name(tag)).take(MAX_RELEASES) {
        let compare = format!("repos/{owner}/{repo}/compare/{sha}...{tag}");
        let (stdout, _) = run_gh(gh, &["api", &compare, "--jq", ".status"], SMALL_BYTES).await?;
        match String::from_utf8_lossy(&stdout).trim() {
            "ahead" | "identical" => found = Some(tag),
            _ => break,
        }
    }
    Ok(found)
}

/// Roda o `gh` e devolve `(stdout até cap, passou do teto)`. Passou do teto: o processo é encerrado com a
/// árvore. Saída diferente de zero: erro com o stderr.
pub(super) async fn run_gh(gh: &Path, args: &[&str], cap: usize) -> anyhow::Result<(Vec<u8>, bool)> {
    run_gh_input(gh, args, None, cap).await
}

/// Como [`run_gh`], com `input` no stdin (o JSON de `gh api --input -` e o corpo de `--body-file -`).
pub(super) async fn run_gh_input(gh: &Path, args: &[&str], input: Option<Vec<u8>>, cap: usize) -> anyhow::Result<(Vec<u8>, bool)> {
    let mut command = Command::new(gh);
    command
        .args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GH_PAGER", "")
        .env("NO_COLOR", "1");
    let mut child = match process::spawn(&mut command) {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            bail!("o gh não foi encontrado ({}); instale o GitHub CLI ou defina AV_GH_BIN", gh.display())
        }
        Err(e) => bail!("falha ao executar o gh: {}", process::spawn_error(gh, &e)),
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    // A escrita corre ao lado da leitura: um stdin grande não trava contra um stdout cheio.
    let writer = child.stdin.take().zip(input).map(|(mut stdin, input)| {
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            // O gh pode fechar o stdin antes (erro de argumento): o erro dele é o que vale.
            let _ = stdin.write_all(&input).await;
            let _ = stdin.shutdown().await;
        })
    });
    let work = async {
        let errors = tokio::spawn(read_capped(stderr, STDERR_BYTES, true));
        let (out, over) = read_capped(stdout, cap, false).await?;
        if over {
            child.terminate(Duration::from_millis(500)).await;
        }
        let status = child.wait().await?;
        if let Some(writer) = writer {
            let _ = writer.await;
        }
        let (err, _) = errors.await.map_err(std::io::Error::other)??;
        Ok::<_, std::io::Error>((out, over, status, err))
    };
    let (stdout, over, status, stderr) = match tokio::time::timeout(TIMEOUT, work).await {
        Ok(result) => result.context("falha ao ler a saída do gh")?,
        Err(_) => {
            child.terminate(Duration::from_millis(500)).await;
            bail!("o gh não respondeu em {}s", TIMEOUT.as_secs());
        }
    };
    if !over && !status.success() {
        let message: String = String::from_utf8_lossy(&stderr)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let message = if message.is_empty() { format!("terminou com {status}") } else { message };
        bail!("gh: {}", clip_chars(&message, 500));
    }
    Ok((stdout, over))
}

/// Lê até `cap` bytes. `drain`: o resto é lido e descartado (o processo não trava escrevendo); sem ele, a
/// leitura para no teto e devolve `true` se passou.
async fn read_capped<R: AsyncRead + Unpin>(reader: Option<R>, cap: usize, drain: bool) -> std::io::Result<(Vec<u8>, bool)> {
    let Some(mut reader) = reader else { return Ok((Vec::new(), false)) };
    let mut buf = Vec::new();
    (&mut reader).take(cap as u64 + 1).read_to_end(&mut buf).await?;
    let over = buf.len() > cap;
    buf.truncate(cap);
    if over && drain {
        tokio::io::copy(&mut reader, &mut tokio::io::sink()).await?;
    }
    Ok((buf, over))
}

pub(super) fn clip_chars(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

fn clip_bytes(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(owner: &str, repo: &str, number: u32) -> PullRef {
        PullRef { owner: owner.into(), repo: repo.into(), number }
    }

    #[test]
    fn aceita_enderecos_de_pr_com_sufixos_e_forma_curta() {
        let api = pull("acme", "api", 42);
        for url in [
            "https://github.com/acme/api/pull/42",
            "https://github.com/acme/api/pull/42/",
            "https://github.com/acme/api/pull/42/files",
            "https://github.com/acme/api/pull/42/commits/abc123",
            "https://github.com/acme/api/pull/42#issuecomment-1",
            "https://github.com/acme/api/pull/42?w=1",
            "http://www.github.com/acme/api/pull/42",
            "HTTPS://GitHub.com/acme/api/pull/42",
            "github.com/acme/api/pull/42",
            "  acme/api#42  ",
        ] {
            assert_eq!(parse_url(url), Ok(api.clone()), "{url}");
        }
        assert_eq!(parse_url("my-org/repo.name_x#7"), Ok(pull("my-org", "repo.name_x", 7)));
    }

    #[test]
    fn recusa_enderecos_que_nao_sao_pr_do_github() {
        for url in [
            "",
            "https://gitlab.com/acme/api/pull/42",
            "https://github.com.evil.test/acme/api/pull/42",
            "https://github.com/acme/api/issues/42",
            "https://github.com/acme/api/pull/",
            "https://github.com/acme/api/pull/0",
            "https://github.com/acme/api/pull/-1",
            "https://github.com/acme/api/pull/99999999999",
            "https://github.com/ac me/api/pull/1",
            "https://github.com/-acme/api/pull/1",
            "https://github.com/acme/../pull/1",
            "ftp://github.com/acme/api/pull/1",
            "acme/api",
            "acme#3",
            "acme/api#x",
            "acme/--repo#3",
        ] {
            assert!(parse_url(url).is_err(), "{url}");
        }
        assert!(parse_url(&"a".repeat(600)).is_err());
    }

    fn fixture() -> Value {
        serde_json::from_str(include_str!("fixtures/gh-pr-view.json")).unwrap()
    }

    #[test]
    fn le_a_saida_real_do_gh_pr_view() {
        let pull = pull("cli", "cli", 1);
        let info = parse_view(&pull, &fixture()).unwrap();
        assert_eq!(info.pull, pull);
        assert_eq!(info.title, "interactive pr list");
        assert!(info.body.starts_with("this PR implements"));
        assert_eq!(info.state, PullState::Merged);
        assert_eq!(info.head_sha, "e9a3253762e768badaa1d4a5b3d267416d1e42f4");
        assert_eq!(info.base_sha, "8ebaf1d3aaf3eef03b349d20338c83157b0bcfd7");
        assert_eq!((info.base_ref.as_str(), info.head_ref.as_str()), ("prototype", "gh-pr"));
        assert_eq!(info.merge_sha.as_deref(), Some("441a1c97ddb4a0ded078649174ec2e44aca42dde"));
        assert_eq!(info.files, vec![PullFile { path: "command/pr.go".into(), additions: 82, deletions: 0 }]);
    }

    #[test]
    fn pr_aberto_sem_merge_e_saidas_invalidas() {
        let pull = pull("cli", "cli", 1);
        let mut json = fixture();
        json["state"] = "OPEN".into();
        json["mergeCommit"] = Value::Null;
        json["body"] = "é".repeat(MAX_BODY_BYTES).into();
        json["title"] = "t".repeat(1000).into();
        let info = parse_view(&pull, &json).unwrap();
        assert_eq!((info.state, info.merge_sha), (PullState::Open, None));
        assert!(info.body.len() <= MAX_BODY_BYTES);
        assert_eq!(info.title.chars().count(), MAX_TITLE_CHARS);

        let mut other = fixture();
        other["number"] = 2.into();
        assert!(parse_view(&pull, &other).is_err());
        let mut bad_sha = fixture();
        bad_sha["headRefOid"] = "--exec".into();
        assert!(parse_view(&pull, &bad_sha).is_err());
        let mut bad_state = fixture();
        bad_state["state"] = "DRAFT".into();
        assert!(parse_view(&pull, &bad_state).is_err());
        assert!(parse_view(&pull, &Value::Array(vec![])).is_err());
    }

    fn fake_gh(body: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let gh = av_fake_cli::sh(&dir.path().join("gh"), body);
        (dir, gh)
    }

    #[tokio::test]
    async fn fetch_chama_o_gh_pr_view_com_os_campos() {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/docbot/fixtures/gh-pr-view.json");
        let (_dir, gh) = fake_gh(&format!(
            r#"[ "$*" = "pr view 1 --repo cli/cli --json {VIEW_FIELDS}" ] || {{ echo "argumentos: $*" >&2; exit 2; }}
[ "$GH_PROMPT_DISABLED" = 1 ] && [ "$GH_HOST" = github.com ] || exit 3
cat '{}'"#,
            av_fake_cli::sh_path(&fixture)
        ));
        let info = fetch(&gh, &pull("cli", "cli", 1)).await.unwrap();
        assert_eq!(info.head_sha, "e9a3253762e768badaa1d4a5b3d267416d1e42f4");
    }

    #[tokio::test]
    async fn erro_do_gh_sai_legivel() {
        let (_dir, gh) = fake_gh("echo 'GraphQL: Could not resolve to a PullRequest' >&2; exit 1");
        let err = fetch(&gh, &pull("acme", "api", 9)).await.unwrap_err().to_string();
        assert!(err.contains("Could not resolve"), "{err}");
        let missing = fetch(Path::new("/nao/existe/gh"), &pull("acme", "api", 9)).await.unwrap_err().to_string();
        assert!(missing.contains("AV_GH_BIN"), "{missing}");
        let invalid = fetch(&gh, &pull("--acme", "api", 9)).await.unwrap_err().to_string();
        assert!(invalid.contains("inválido"), "{invalid}");
    }

    #[tokio::test]
    async fn diff_com_teto_corta_no_fim_da_linha_e_encerra_o_gh() {
        let (_dir, gh) = fake_gh(
            r#"[ "$*" = "pr diff 42 --repo acme/api" ] || exit 2
printf 'diff --git a/x b/x\n+um\n'"#,
        );
        let (text, truncated) = diff(&gh, &pull("acme", "api", 42)).await.unwrap();
        assert_eq!((text.as_str(), truncated), ("diff --git a/x b/x\n+um\n", false));

        // Saída sem fim: o teto corta e o processo é encerrado antes do prazo.
        let (_dir, gh) = fake_gh("while :; do echo '+linha de um diff que nunca acaba'; done");
        let started = std::time::Instant::now();
        let (text, truncated) = diff(&gh, &pull("acme", "api", 42)).await.unwrap();
        assert!(truncated);
        assert!(text.len() <= DIFF_BYTES && text.ends_with('\n'));
        assert!(started.elapsed() < TIMEOUT);
    }

    #[tokio::test]
    async fn remote_head_le_o_sha_do_branch() {
        let sha = "a".repeat(40);
        let (_dir, gh) = fake_gh(&format!(
            r#"[ "$*" = "api repos/acme/docs/commits/main --jq .sha" ] || exit 2
echo {sha}"#
        ));
        assert_eq!(remote_head(&gh, "acme", "docs", "main").await.unwrap(), sha);
        assert!(remote_head(&gh, "acme", "docs", "--help").await.is_err());
        assert!(remote_head(&gh, "acme", "docs", "a/../b").await.is_err());
        let (_dir, gh) = fake_gh("echo nada");
        assert!(remote_head(&gh, "acme", "docs", "main").await.is_err());
    }

    #[tokio::test]
    async fn release_mais_antiga_que_contem_o_commit() {
        let sha = "b".repeat(40);
        let script = format!(
            r#"case "$2" in
  'repos/acme/api/releases?per_page=20') echo '["v3","v2","v1"]' ;;
  repos/acme/api/compare/{sha}...v3) echo ahead ;;
  repos/acme/api/compare/{sha}...v2) echo identical ;;
  repos/acme/api/compare/{sha}...v1) echo behind ;;
  *) echo "inesperado: $*" >&2; exit 2 ;;
esac"#
        );
        let (_dir, gh) = fake_gh(&script);
        assert_eq!(release_containing(&gh, "acme", "api", &sha).await.unwrap().as_deref(), Some("v2"));

        let (_dir, gh) = fake_gh(
            r#"case "$2" in
  'repos/acme/api/releases?per_page=20') echo '["v3","v2"]' ;;
  *compare*v3) echo behind ;;
  *) echo "não devia perguntar: $*" >&2; exit 2 ;;
esac"#,
        );
        assert_eq!(release_containing(&gh, "acme", "api", &sha).await.unwrap(), None);
        assert!(release_containing(&gh, "acme", "api", "zz").await.is_err());
    }
}
