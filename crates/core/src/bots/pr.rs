//! Execução limitada do gh e validação dos endereços de PR.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, bail};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use super::PullRef;
use crate::process;

/// Prazo de cada chamada ao `gh`.
pub const TIMEOUT: Duration = Duration::from_secs(60);
/// Teto das respostas pequenas (`--jq`).
const SMALL_BYTES: usize = 64 * 1024;
const STDERR_BYTES: usize = 16 * 1024;
const MAX_REF_CHARS: usize = 255;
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

pub(crate) fn build_ref(owner: &str, repo: &str, number: &str) -> Option<PullRef> {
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

pub(crate) fn check_repo(owner: &str, repo: &str) -> anyhow::Result<()> {
    if valid_owner(owner) && valid_repo(repo) {
        Ok(())
    } else {
        bail!("repositório do GitHub inválido: {}/{}", clip_chars(owner, 40), clip_chars(repo, 100))
    }
}

/// SHA de commit em hexadecimal (abreviado ou inteiro), em minúsculas.
pub(crate) fn valid_sha(sha: &str, min: usize) -> bool {
    (min..=64).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Nome de branch ou tag que pode ir num caminho da API: sem espaço, `..`, `-` no começo nem caracteres de URL.
pub(crate) fn valid_ref_name(name: &str) -> bool {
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


/// Roda o `gh` e devolve `(stdout até cap, passou do teto)`. Passou do teto: o processo é encerrado com a
/// árvore. Saída diferente de zero: erro com o stderr.
pub(super) async fn run_gh(gh: &Path, args: &[&str], cap: usize) -> anyhow::Result<(Vec<u8>, bool)> {
    run_gh_input(gh, args, None, cap).await
}

/// Como [`run_gh`], com `input` no stdin (o JSON de `gh api --input -` e o corpo de `--body-file -`).
pub(crate) async fn run_gh_input(gh: &Path, args: &[&str], input: Option<Vec<u8>>, cap: usize) -> anyhow::Result<(Vec<u8>, bool)> {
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

pub(crate) fn clip_chars(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((end, _)) => &text[..end],
        None => text,
    }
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

    fn fake_gh(body: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let gh = av_fake_cli::sh(&dir.path().join("gh"), body);
        (dir, gh)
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
}
