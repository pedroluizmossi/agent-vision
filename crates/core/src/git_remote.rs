//! Clone de um projeto pela rede (ADR 0047): o endereço, o espelho e o binário `git`.
//!
//! O resto do core lê repositórios com a libgit2 ([`crate::git`]), porque os agents editam as pastas e o
//! binário `git` executa comandos da configuração do repositório. Ela foi compilada sem rede, e o login do
//! usuário (credential helpers, a CLI do provedor, chaves SSH) é do binário. **Este módulo é a única exceção**, com estas regras:
//!
//! - **O `git` só roda em dois lugares:** no espelho (um repositório `--bare` em `<dados>/git`, que nenhum
//!   agent recebe) e na pasta nova que ele mesmo acaba de criar a partir do espelho, antes de virar projeto.
//!   Nunca na pasta de um projeto cadastrado: ela é atualizada pela libgit2 ([`crate::git::pull_from_mirror`]).
//! - **O endereço não é confiável** ([`Source::parse`]): só `https`, `ssh` e `http` da própria máquina; sem
//!   senha dentro, sem opção disfarçada (`-…`) e sem os transportes que executam comandos (`ext::`). O usuário do
//!   `https` é descartado (o Azure DevOps põe a organização ali, e um token colado não pode ser gravado).
//! - **Nenhuma credencial passa por aqui:** o git usa o login que a máquina já tem. Nada pergunta: sem login, falha.
//! - **Sem submódulos, sem hooks e sem baixar arquivos do LFS**: cada um traria conteúdo de outro lugar.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::jobs::JobHandle;
use crate::manager::{ManagerError, Result};

/// Quantos commits de cada branch o clone parcial traz.
pub const RECENT_DEPTH: u32 = 50;
/// Sem nenhuma saída por este tempo, a operação falha (o git com `--progress` escreve o tempo todo).
const SILENCE: Duration = Duration::from_secs(300);
const TICK: Duration = Duration::from_millis(200);
/// O que sobra da saída de erro para explicar a falha.
const TAIL: usize = 4096;

/// De onde clonar, já conferido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// O endereço sem usuário nem senha no `https`.
    pub url: String,
    /// Em minúsculas e sem a porta: é o que a lista de servidores permitidos compara.
    pub host: String,
    /// O último pedaço do caminho, sem `.git`: o nome sugerido da pasta.
    pub name: String,
    /// Os transportes liberados para o git (`GIT_ALLOW_PROTOCOL`).
    protocols: &'static str,
}

fn invalid(message: impl Into<String>) -> ManagerError {
    ManagerError::Invalid(message.into())
}

impl Source {
    pub fn parse(url: &str) -> Result<Source> {
        let url = url.trim();
        if url.is_empty() || url.len() > 2048 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(invalid("endereço do repositório inválido"));
        }
        // `transporte::endereço` executa um programa. Depois de `:`, `/` ou `@`, o `::` é de um IPv6, que `check_host` confere.
        let helper = url.split_once("::").is_some_and(|(before, _)| !before.contains([':', '/', '@']));
        if url.starts_with('-') || helper {
            return Err(invalid("endereço do repositório não permitido"));
        }
        let (scheme, rest) = match url.split_once("://") {
            Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
            // `git@github.com:dono/repo.git`, a forma curta do SSH.
            None => {
                let (authority, path) = url
                    .split_once("]:")
                    .filter(|(before, _)| before.contains("@["))
                    .map(|(before, path)| (&url[..before.len() + 1], path))
                    .or_else(|| url.split_once(':'))
                    .filter(|(authority, _)| !authority.contains(['/', '\\']) && authority.contains('@'))
                    .ok_or_else(|| invalid("use um endereço https:// ou ssh, como git@servidor:dono/repositório.git"))?;
                let host = ssh_host(authority)?;
                return Ok(Source { url: url.to_owned(), host, name: name_of(path)?, protocols: "ssh" });
            }
        };
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        match scheme.as_str() {
            "https" | "http" => {
                if path.contains(['?', '#']) {
                    return Err(invalid("o endereço do repositório não pode ter parâmetros"));
                }
                let host_port = match authority.rsplit_once('@') {
                    Some((user, _)) if user.contains(':') => {
                        return Err(invalid("tire a senha do endereço: o clone usa o login do git desta máquina"));
                    }
                    Some((_, host)) => host,
                    None => authority,
                };
                let host = check_host(host_port)?;
                let local = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]");
                if scheme == "http" && !local {
                    return Err(invalid("http sem criptografia só vale para esta máquina; use https"));
                }
                // Os dois de propósito: um `insteadOf` do usuário pode trocar https por ssh.
                let protocols = if scheme == "http" { "http" } else { "https:ssh" };
                Ok(Source { url: format!("{scheme}://{host_port}/{path}"), host, name: name_of(path)?, protocols })
            }
            "ssh" => {
                let host = ssh_host(authority)?;
                Ok(Source { url: format!("ssh://{rest}"), host, name: name_of(path)?, protocols: "ssh" })
            }
            _ => Err(invalid("só dá para clonar por https ou ssh")),
        }
    }

    /// Um repositório em disco, para os testes: [`Source::parse`] recusa `file://`.
    #[cfg(test)]
    pub(crate) fn local(path: &Path) -> Source {
        // No Windows, `C:\a` vira `file:///C:/a`.
        let path = path.display().to_string().replace('\\', "/");
        let url = format!("file://{}{path}", if path.starts_with('/') { "" } else { "/" });
        Source { url, host: String::new(), name: "origem".into(), protocols: "file" }
    }

    /// Se o servidor está na lista. Sem lista, nenhum está.
    pub fn allowed_by(&self, hosts: &[String]) -> bool {
        hosts.iter().any(|host| host.eq_ignore_ascii_case(&self.host))
    }
}

fn ssh_host(authority: &str) -> Result<String> {
    let host = match authority.rsplit_once('@') {
        Some((user, _)) if user.contains(':') => {
            return Err(invalid("tire a senha do endereço: o clone usa a chave SSH desta máquina"));
        }
        Some((user, _)) if user.is_empty() || user.starts_with('-') => return Err(invalid("usuário do endereço inválido")),
        Some((_, host)) => host,
        None => authority,
    };
    check_host(host)
}

/// O host sem a porta, em minúsculas.
fn check_host(authority: &str) -> Result<String> {
    let bad = || invalid("servidor do endereço inválido");
    let (host, port) = match authority.strip_prefix('[') {
        Some(v6) => {
            let (address, rest) = v6.split_once(']').ok_or_else(bad)?;
            address.parse::<std::net::Ipv6Addr>().map_err(|_| bad())?;
            (format!("[{address}]"), rest.strip_prefix(':').or(rest.is_empty().then_some("")).ok_or_else(bad)?)
        }
        None => {
            let (host, port) = authority.split_once(':').unwrap_or((authority, ""));
            let ok = !host.is_empty()
                && !host.starts_with(['-', '.'])
                && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
            if !ok {
                return Err(bad());
            }
            (host.to_owned(), port)
        }
    };
    if !port.is_empty() && port.parse::<u16>().is_err() {
        return Err(bad());
    }
    Ok(host.to_ascii_lowercase())
}

fn name_of(path: &str) -> Result<String> {
    let path = path.trim_matches('/');
    if path.is_empty() || path.starts_with('-') {
        return Err(invalid("falta o repositório no endereço"));
    }
    let last = path.rsplit('/').next().unwrap_or_default();
    let last = last.strip_suffix(".git").unwrap_or(last);
    // `%20` e afins viram `-`: o nome é só uma sugestão de pasta.
    let name: String = last
        .replace("%20", "-")
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '-' })
        .collect();
    let name = name.trim_matches(['.', '-']).to_owned();
    Ok(if name.is_empty() { "projeto".into() } else { name })
}

/// O nome de uma pasta nova, vindo do cliente: um pedaço só de caminho, válido nos dois sistemas.
pub fn check_folder(name: &str) -> Result<()> {
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    let bad = name.is_empty()
        || name.chars().count() > 100
        || name.starts_with(['.', '-', ' '])
        || name.ends_with(['.', ' '])
        || name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        || reserved;
    if bad { Err(invalid(format!("nome de pasta inválido: {name}"))) } else { Ok(()) }
}

pub fn check_branch(branch: &str) -> Result<()> {
    if branch.starts_with('-') || !git2::Reference::is_valid_name(&format!("refs/heads/{branch}")) {
        return Err(invalid(format!("nome de branch inválido: {branch}")));
    }
    Ok(())
}

/// O que o provedor do endereço sabe do login.
#[derive(Debug, Default)]
pub(crate) struct Login {
    /// O `credential.helper` do provedor, usado como mais uma fonte de login.
    pub helper: Option<String>,
    /// Como entrar nele, para a mensagem de falta de acesso (``GitHub por https: `gh auth login` ``).
    pub hint: Option<String>,
}

/// Cria o espelho.
pub(crate) async fn mirror(
    job: &JobHandle,
    source: &Source,
    branch: Option<&str>,
    recent: bool,
    dir: &Path,
    login: &Login,
) -> Result<()> {
    let mut args: Vec<OsString> = ["clone", "--bare", "--template=", "--no-recurse-submodules", "--progress"].map(Into::into).into();
    if recent {
        args.push(format!("--depth={RECENT_DEPTH}").into());
        args.push("--no-single-branch".into());
    }
    if let Some(branch) = branch {
        args.push(format!("--branch={branch}").into());
    }
    args.extend(["--".into(), source.url.clone().into(), dir.into()]);
    let cwd = dir.parent().unwrap_or(Path::new("."));
    run(job, cwd, source.protocols, Some((&source.host, login)), args).await
}

/// Traz as novidades para o espelho. Sem `--depth`, mesmo no parcial: o limite do histórico não anda, e a
/// cópia do projeto não perde o elo com os commits que já tem.
pub(crate) async fn refresh(job: &JobHandle, source: &Source, dir: &Path, login: &Login) -> Result<()> {
    let args = ["fetch", "--prune", "--no-recurse-submodules", "--progress", "--", &source.url, "+refs/heads/*:refs/heads/*"];
    // `--git-dir` explícito: se a pasta do espelho sumiu, o git não procura um repositório nas pastas de cima.
    let mut full: Vec<OsString> = vec!["--git-dir".into(), dir.into()];
    full.extend(args.map(OsString::from));
    run(job, dir, source.protocols, Some((&source.host, login)), full).await
}

/// Cria a pasta do projeto a partir do espelho. O `origin` dela ainda aponta para o espelho.
pub(crate) async fn checkout(job: &JobHandle, mirror: &Path, branch: Option<&str>, dir: &Path) -> Result<()> {
    // `--no-local`: sem hardlinks para os objetos do espelho, e com o limite do histórico parcial copiado.
    let mut args: Vec<OsString> = ["clone", "--no-local", "--template=", "--no-recurse-submodules", "--progress"].map(Into::into).into();
    if let Some(branch) = branch {
        args.push(format!("--branch={branch}").into());
    }
    args.extend(["--".into(), mirror.into(), dir.into()]);
    run(job, dir.parent().unwrap_or(Path::new(".")), "file", None, args).await
}

async fn run(job: &JobHandle, cwd: &Path, protocols: &str, login: Option<(&str, &Login)>, args: Vec<OsString>) -> Result<()> {
    job.check_cancelled()?;
    let git = which::which("git").map_err(|_| invalid("o git não está instalado (ou não está no PATH do daemon)"))?;
    let mut cmd = Command::new(&git);
    cmd.current_dir(cwd);
    for (key, _) in std::env::vars_os() {
        // Um `GIT_DIR` herdado levaria o git para outro repositório.
        if let Some(name) = key.to_str()
            && matches!(name, "GIT_DIR" | "GIT_WORK_TREE" | "GIT_INDEX_FILE" | "GIT_COMMON_DIR" | "GIT_NAMESPACE" | "GIT_OBJECT_DIRECTORY")
        {
            cmd.env_remove(name);
        }
    }
    for config in ["core.hooksPath=/dev/null", "core.fsmonitor=false", "submodule.recurse=false", "gc.auto=0", "maintenance.auto=false"] {
        cmd.args(["-c", config]);
    }
    if let Some((host, Login { helper: Some(helper), .. })) = login {
        // Entra depois dos helpers do usuário: o git só pergunta a este se os outros não souberem.
        cmd.args(["-c", &format!("credential.https://{host}.helper={helper}")]);
    }
    cmd.args(args)
        .env("LC_ALL", "C")
        .env("GIT_ALLOW_PROTOCOL", protocols)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if std::env::var_os("GIT_SSH_COMMAND").is_none() && !has_ssh_command() {
        cmd.env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes");
    }
    let mut child = crate::process::spawn(&mut cmd).map_err(|e| invalid(format!("não deu para abrir o git: {e}")))?;
    let mut stderr = child.stderr.take().expect("stderr com pipe");
    let mut progress = Progress::default();
    let mut buffer = [0u8; 4096];
    let mut last = tokio::time::Instant::now();
    loop {
        tokio::select! {
            read = stderr.read(&mut buffer) => match read {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    last = tokio::time::Instant::now();
                    if let Some(percent) = progress.feed(&buffer[..n]) {
                        job.progress(percent, 100, None);
                    }
                }
            },
            () = tokio::time::sleep(TICK) => {}
        }
        let silent = last.elapsed() > SILENCE;
        if job.is_cancelled() || silent {
            child.terminate(Duration::from_secs(2)).await;
            job.check_cancelled()?;
            return Err(invalid("o servidor parou de responder"));
        }
    }
    let status = child.wait().await.map_err(anyhow::Error::from)?;
    job.check_cancelled()?;
    if status.success() { Ok(()) } else { Err(invalid(explain(&progress.tail(), login.and_then(|(_, login)| login.hint.as_deref())))) }
}

/// Se a configuração do usuário já escolhe o comando do SSH (uma chave própria): aí ele fica como está.
fn has_ssh_command() -> bool {
    git2::Config::open_default().and_then(|config| config.get_string("core.sshCommand")).is_ok()
}

/// Lê o andamento que o git escreve (`Receiving objects:  45% (9/20)`, linhas separadas por `\r`).
#[derive(Default)]
struct Progress {
    line: Vec<u8>,
    /// A linha que acabou de terminar em `\r`: se vier um `\n`, era o fim dela (o ssh escreve `\r\n`).
    returned: Option<String>,
    tail: Vec<u8>,
    percent: u32,
}

impl Progress {
    /// O andamento total, se mudou. Baixar vale 80%; montar os deltas e gravar os arquivos, o resto.
    fn feed(&mut self, bytes: &[u8]) -> Option<u32> {
        let before = self.percent;
        for &byte in bytes {
            let returned = self.returned.take();
            if byte != b'\r' && byte != b'\n' {
                if self.line.len() < TAIL {
                    self.line.push(byte);
                }
                continue;
            }
            let line = String::from_utf8_lossy(&self.line).into_owned();
            if byte == b'\n' {
                let ended = returned.filter(|_| line.is_empty()).unwrap_or_else(|| line.clone());
                self.tail.extend_from_slice(ended.as_bytes());
                self.tail.push(b'\n');
                let extra = self.tail.len().saturating_sub(TAIL);
                self.tail.drain(..extra);
            }
            self.line.clear();
            let part = |from: u32, span: u32| {
                let number = line.split('%').next()?.rsplit(' ').next()?.parse::<u32>().ok()?;
                Some(from + number.min(100) * span / 100)
            };
            let percent = if line.starts_with("Receiving objects:") {
                part(0, 80)
            } else if line.starts_with("Resolving deltas:") {
                part(80, 15)
            } else if line.starts_with("Updating files:") {
                part(95, 5)
            } else {
                None
            };
            self.percent = self.percent.max(percent.unwrap_or(0));
            if byte == b'\r' {
                self.returned = Some(line);
            }
        }
        (self.percent != before).then_some(self.percent)
    }

    fn tail(&self) -> String {
        format!("{}{}", String::from_utf8_lossy(&self.tail), String::from_utf8_lossy(&self.line))
    }
}

/// O motivo da falha numa frase. O texto do servidor não é confiável: sai curto e sem segredos.
fn explain(stderr: &str, hint: Option<&str>) -> String {
    let text = stderr.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
    if has(&["host key verification failed"]) {
        return "o servidor SSH ainda não é conhecido por esta máquina: conecte a ele uma vez pelo terminal".into();
    }
    if has(&["could not read username", "could not read password", "authentication failed", "permission denied (", "terminal prompts disabled"]) {
        let hint = hint.map(|hint| format!(" ({hint})")).unwrap_or_default();
        return format!("sem acesso ao repositório: confira o login do git ou a chave SSH desta máquina{hint}");
    }
    if has(&["repository not found", "does not exist", "not found"]) && !has(&["remote branch"]) {
        return "repositório não encontrado, ou sem acesso a ele com o login desta máquina".into();
    }
    if has(&["remote branch"]) {
        return "a branch pedida não existe no repositório".into();
    }
    if has(&["could not resolve host", "could not connect", "connection refused", "connection timed out", "network is unreachable"]) {
        return "não deu para falar com o servidor do repositório".into();
    }
    let line = stderr.lines().rev().find(|l| l.starts_with("fatal:") || l.starts_with("error:")).unwrap_or("o git falhou");
    crate::redaction::redact(line).chars().take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aceita_os_enderecos_comuns() {
        for (url, saved, host, name) in [
            ("https://github.com/dono/repo.git", "https://github.com/dono/repo.git", "github.com", "repo"),
            (" https://GitHub.com/dono/repo/ ", "https://GitHub.com/dono/repo/", "github.com", "repo"),
            ("https://org@dev.azure.com/org/Meu%20Projeto/_git/app", "https://dev.azure.com/org/Meu%20Projeto/_git/app", "dev.azure.com", "app"),
            ("https://git.empresa.com:8443/a/b", "https://git.empresa.com:8443/a/b", "git.empresa.com", "b"),
            ("git@github.com:dono/repo.git", "git@github.com:dono/repo.git", "github.com", "repo"),
            ("ssh://git@servidor:22/dono/repo", "ssh://git@servidor:22/dono/repo", "servidor", "repo"),
            ("http://localhost:3000/a/b.git", "http://localhost:3000/a/b.git", "localhost", "b"),
            ("http://[::1]:3000/dono/repo.git", "http://[::1]:3000/dono/repo.git", "[::1]", "repo"),
            ("https://[2001:DB8::10]/dono/repo.git", "https://[2001:DB8::10]/dono/repo.git", "[2001:db8::10]", "repo"),
            ("ssh://git@[2001:db8::10]/dono/repo.git", "ssh://git@[2001:db8::10]/dono/repo.git", "[2001:db8::10]", "repo"),
            ("git@[2001:db8::10]:dono/repo.git", "git@[2001:db8::10]:dono/repo.git", "[2001:db8::10]", "repo"),
        ] {
            let source = Source::parse(url).unwrap_or_else(|e| panic!("{url}: {e}"));
            assert_eq!((source.url.as_str(), source.host.as_str(), source.name.as_str()), (saved, host, name), "{url}");
        }
    }

    #[test]
    fn recusa_o_que_executa_vaza_ou_e_local() {
        for url in [
            "", "-uhttps://x/y", "ext::sh -c id", "ext::sh", "file:///etc", "/home/eu/repo", "../repo", "C:/repo", "C:\\repo",
            "git://github.com/a/b", "http://github.com/a/b", "https://eu:senha@github.com/a/b", "ssh://eu:senha@github.com/a/b",
            "ssh://-oProxyCommand=id/a", "git@-oProxyCommand=id:a/b", "-oX@host:a/b", "https://github.com", "https://github.com/",
            "https://github.com/a/b?x=1", "https://host:porta/a", "https://github.com/a b", "https://[::1/a", "ssh://git@host/-x",
            "ext::ssh://git@[::1]/a", "ext::git@[::1]:a/b", "::x", "http://[2001:db8::10]/a/b", "git@[ext::sh]:a/b", "git@[::1]a:b/c",
            "https://::1/a/b",
        ] {
            assert!(Source::parse(url).is_err(), "deveria recusar {url:?}");
        }
    }

    #[test]
    fn um_token_colado_como_usuario_nao_fica_no_endereco() {
        let source = Source::parse("https://ghp_segredo@github.com/a/b").unwrap();
        assert_eq!(source.url, "https://github.com/a/b");
    }

    #[test]
    fn a_lista_de_servidores_compara_o_nome_inteiro() {
        let source = Source::parse("https://github.com/a/b").unwrap();
        assert!(source.allowed_by(&["GitHub.com".into()]));
        assert!(!source.allowed_by(&["hub.com".into(), "github.com.br".into()]));
        assert!(!source.allowed_by(&[]));
    }

    #[test]
    fn nomes_de_pasta_e_de_branch() {
        for ok in ["app", "meu app", "a.b", "ação"] {
            assert!(check_folder(ok).is_ok(), "{ok}");
        }
        for bad in ["", ".", "..", ".git", "a/b", "a\\b", "-x", "nul", "COM1.txt", "a:b", "a ", "a\n"] {
            assert!(check_folder(bad).is_err(), "{bad:?}");
        }
        assert!(check_branch("feat/x").is_ok());
        for bad in ["", "-x", "a..b", "a b", "x.lock"] {
            assert!(check_branch(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn le_o_andamento_partido_em_pedacos() {
        let mut progress = Progress::default();
        assert_eq!(progress.feed(b"Cloning into bare repository 'x'...\nReceiving obj"), None);
        assert_eq!(progress.feed(b"ects:  50% (1/2)\r"), Some(40));
        assert_eq!(progress.feed(b"Receiving objects: 100% (2/2), done.\nResolving deltas: 100% (1/1), done.\n"), Some(95));
        assert_eq!(progress.feed(b"Receiving objects:  10% (1/2)\r"), None, "não anda para trás");
        assert!(progress.tail().contains("Cloning into"));
    }

    #[test]
    fn guarda_a_linha_que_termina_como_no_ssh() {
        let mut progress = Progress::default();
        progress.feed(b"git@host: Permission denied (publickey).\r");
        progress.feed(b"\nfatal: Could not read from remote repository.\n");
        assert_eq!(progress.tail(), "git@host: Permission denied (publickey).\nfatal: Could not read from remote repository.\n");
        assert!(explain(&progress.tail(), None).contains("sem acesso"));
    }

    #[test]
    fn explica_as_falhas_comuns() {
        let explain = |stderr| explain(stderr, None);
        let no_login = "fatal: could not read Username for 'https://git.empresa.com': terminal prompts disabled";
        assert_eq!(explain(no_login), "sem acesso ao repositório: confira o login do git ou a chave SSH desta máquina");
        assert!(super::explain(no_login, Some("Forja por https: `forja login`")).ends_with("desta máquina (Forja por https: `forja login`)"));
        assert!(explain("fatal: Remote branch x not found in upstream origin").contains("branch"));
        assert!(explain("remote: Repository not found.\nfatal: repository 'x' not found").contains("não encontrado"));
        assert_eq!(explain("aviso\nfatal: outra coisa"), "fatal: outra coisa");
    }
}
