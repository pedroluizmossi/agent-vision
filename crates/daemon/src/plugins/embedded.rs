//! Os plugins oficiais compilados com o daemon (`av-official-plugins`, ADR 0071): GitHub e Azure DevOps.
//!
//! Falam o protocolo de qualquer plugin, por um canal em memória ([`start`]) no lugar da entrada e saída de um
//! processo. O que muda é a confiança: são código do próprio app, então já vêm ligados, sem aprovação nem sandbox, e
//! não dependem de Python nem de Node na máquina.
//!
//! - **O login fica aqui.** O plugin declara de onde ele vem ([`Auth`]), e o daemon o resolve, guarda só em memória e o
//!   põe no pedido HTTPS ([`super::http`]). O token nunca vai ao plugin, a log, a erro ou ao banco.
//! - **Os ids são reservados:** uma pasta com o mesmo id em `plugins/` é um plugin inválido.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use av_core::BinarySource;
use av_official_plugins::{Auth, Official, Scheme};
use serde_json::{Map, Value};
use tokio::io::DuplexStream;
use tokio_util::io::SyncIoBridge;

use super::manifest::{self, Manifest};

/// Memória do canal em cada sentido.
const PIPE_BYTES: usize = 256 * 1024;
/// Um token resolvido vale por este tempo; recusado, sai antes.
const TOKEN_TTL: Duration = Duration::from_secs(300);
/// O `gh` pode renovar a credencial no meio, e interrompê-lo pode perdê-la.
const TOKEN_TIMEOUT: Duration = Duration::from_secs(60);
const VERSION_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_OUTPUT: usize = 64 * 1024;
/// Comandos de um [`Auth::CommandPerLine`].
const MAX_LINES: usize = 20;

pub(crate) struct Embedded {
    pub official: &'static Official,
    pub manifest: Manifest,
}

static ALL: LazyLock<Vec<Embedded>> = LazyLock::new(|| {
    av_official_plugins::ALL.iter()
        .map(|official| Embedded { official, manifest: manifest::embedded(official.manifest, official.schema).expect("manifesto oficial válido") })
        .collect()
});

pub(crate) fn all() -> &'static [Embedded] {
    &ALL
}

/// Põe em vigor as regras de endereço dos oficiais, antes de o hospedeiro existir: um turno que termine logo na subida já
/// reconhece os links. O hospedeiro as troca pelas dele, com a configuração.
pub(crate) fn register_rules() {
    use av_core::providers::rules::{Registered, register};
    let rules = all().iter().filter_map(|e| e.manifest.provides.as_ref()).map(|p| Registered { provider: p.provider.clone(), rules: p.rules.clone() });
    register(rules.collect());
}

pub(crate) fn get(id: &str) -> Option<&'static Embedded> {
    ALL.iter().find(|e| e.manifest.id == id)
}

/// Sobe o plugin numa thread e devolve o lado do daemon: de onde ler e para onde escrever.
pub(crate) fn start(embedded: &'static Embedded) -> std::io::Result<(DuplexStream, DuplexStream, tokio::sync::oneshot::Receiver<()>)> {
    let runtime = tokio::runtime::Handle::current();
    let (host_in, plugin_out) = tokio::io::duplex(PIPE_BYTES);
    let (plugin_in, host_out) = tokio::io::duplex(PIPE_BYTES);
    let (done, ended) = tokio::sync::oneshot::channel();
    let id = &embedded.manifest.id;
    std::thread::Builder::new().name(format!("plugin-{id}")).spawn(move || {
        let input: Box<dyn BufRead + Send> = Box::new(BufReader::new(SyncIoBridge::new_with_handle(plugin_in, runtime.clone())));
        let output = Box::new(SyncIoBridge::new_with_handle(plugin_out, runtime));
        if let Err(e) = embedded.official.run(input, output) {
            tracing::warn!(plugin = %embedded.manifest.id, "o plugin oficial parou: {e}");
        }
        let _ = done.send(());
    })?;
    Ok((host_in, host_out, ended))
}

// ------------------------------------------------------------------- a CLI

/// O executável pedido e de onde veio o pedido: a variável da CLI ou o nome no PATH.
pub(crate) fn requested(official: &Official) -> (String, BinarySource) {
    match std::env::var(official.cli.env_var).ok().filter(|v| !v.trim().is_empty()) {
        Some(path) => (path, BinarySource::Env),
        None => (official.cli.binary.to_owned(), BinarySource::Path),
    }
}

pub(crate) fn program(official: &Official) -> Option<PathBuf> {
    which::which(requested(official).0).ok()
}

/// Roda a CLI sem perguntas nem cor. O erro não leva a saída padrão, que pode ter um token.
async fn cli(program: &PathBuf, args: &[&str], without_env: &[&str], timeout: Duration) -> Result<String, String> {
    let mut command = tokio::process::Command::new(program);
    av_core::process::no_window(&mut command);
    command.args(args).stdin(std::process::Stdio::null()).kill_on_drop(true);
    for (key, value) in [
        ("GH_PROMPT_DISABLED", "1"), ("GH_NO_UPDATE_NOTIFIER", "1"), ("NO_COLOR", "1"),
        ("AZURE_CORE_ONLY_SHOW_ERRORS", "true"), ("AZURE_CORE_NO_COLOR", "true"), ("AZURE_CORE_COLLECT_TELEMETRY", "false"),
    ] {
        command.env(key, value);
    }
    for key in without_env {
        command.env_remove(key);
    }
    let name = program.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let output = tokio::time::timeout(timeout, command.output())
        .await
        .map_err(|_| format!("o {name} não respondeu em {} s", timeout.as_secs()))?
        .map_err(|e| format!("não deu para abrir o {name}: {e}"))?;
    if output.status.success() && output.stdout.len() <= MAX_OUTPUT {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned());
    }
    let error = String::from_utf8_lossy(&output.stderr);
    let line = error.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("WARNING")).unwrap_or("sem detalhes");
    Err(format!("{name}: {}", line.chars().take(300).collect::<String>()))
}

pub(crate) async fn version(official: &Official) -> Option<String> {
    let text = cli(&program(official)?, official.cli.version_args, &[], VERSION_TIMEOUT).await.ok()?;
    // "gh version 2.63.0 (2024-11-27)" ou só o número.
    text.split_whitespace().find(|w| w.starts_with(|c: char| c.is_ascii_digit())).map(|v| v.chars().take(40).collect())
}

// ------------------------------------------------------------------ o login

/// O valor do cabeçalho `Authorization`. Não tem `Debug`: não vai para log por engano.
#[derive(Clone)]
pub(crate) struct Authorization(pub String);

/// Os logins resolvidos, só em memória.
#[derive(Default)]
pub(crate) struct Logins {
    /// Por plugin e conta ([`Official::account`]).
    cache: Mutex<HashMap<(String, String), (Instant, Authorization)>>,
    /// Um comando por vez em cada plugin: pedidos simultâneos esperam o mesmo token, e um `az` lento não segura o `gh`.
    resolving: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Logins {
    fn cached(&self, key: &(String, String)) -> Option<Authorization> {
        self.cache.lock().unwrap().get(key).filter(|(at, _)| at.elapsed() < TOKEN_TTL).map(|(_, auth)| auth.clone())
    }

    /// O login do plugin para um endereço. `None`: o plugin não alcança esse domínio. `refused`: os que o serviço já recusou
    /// neste pedido, que ficam de fora.
    pub(crate) async fn get(
        &self,
        embedded: &Embedded,
        (host, path): (&str, &str),
        config: &Map<String, Value>,
        refused: &[Authorization],
    ) -> Option<Result<Authorization, String>> {
        let sources = (embedded.official.auth)(host, config);
        if sources.is_empty() {
            return None;
        }
        let key = (embedded.manifest.id.clone(), (embedded.official.account)(host, path));
        let usable = |auth: &Authorization| !refused.iter().any(|known| known.0 == auth.0);
        if let Some(auth) = self.cached(&key).filter(usable) {
            return Some(Ok(auth));
        }
        let resolving = self.resolving.lock().unwrap().entry(key.0.clone()).or_default().clone();
        let _one = resolving.lock().await;
        if let Some(auth) = self.cached(&key).filter(usable) {
            return Some(Ok(auth));
        }
        let mut problem = String::new();
        for source in sources {
            // Uma lista de comandos vira um de cada vez: o primeiro login que serve basta.
            let commands = match &source {
                Auth::CommandPerLine { list, args, scheme } => match run(embedded.official, list, &[]).await {
                    Ok(lines) => per_line(&lines, args, *scheme),
                    Err(e) => {
                        problem = e;
                        continue;
                    }
                },
                other => vec![other.clone()],
            };
            for command in commands {
                match resolve(embedded.official, &command).await {
                    Ok(Some(auth)) if usable(&auth) => {
                        self.cache.lock().unwrap().insert(key, (Instant::now(), auth.clone()));
                        return Some(Ok(auth));
                    }
                    Ok(_) => {}
                    Err(e) => problem = e,
                }
            }
        }
        let cli = &embedded.official.cli;
        Some(Err(format!("sem login para {host}: rode `{}` ({problem})", cli.login)))
    }

    /// Os logins guardados de um plugin saem: o usuário pode ter trocado de conta na CLI.
    pub(crate) fn forget(&self, plugin: &str) {
        self.cache.lock().unwrap().retain(|(id, _), _| id != plugin);
    }
}

/// Os comandos de um [`Auth::CommandPerLine`], sem repetir linha. Só entra o que é um identificador simples.
fn per_line(lines: &str, args: &[String], scheme: Scheme) -> Vec<Auth> {
    let mut seen = Vec::new();
    for line in lines.lines().map(str::trim) {
        let plain = !line.is_empty() && !line.starts_with('-') && line.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'));
        if plain && !seen.contains(&line) && seen.len() < MAX_LINES {
            seen.push(line);
        }
    }
    seen.iter().map(|line| Auth::Command { args: args.iter().map(|a| a.replace("{line}", line)).collect(), scheme, without_env: &[] }).collect()
}

/// Roda a CLI do plugin numa tarefa própria: quem pediu pode desistir, e o `gh` interrompido no meio de uma renovação perde
/// o login.
async fn run(official: &'static Official, args: &[String], without_env: &'static [&'static str]) -> Result<String, String> {
    let program = program(official).ok_or_else(|| {
        format!("`{}` não foi encontrado no PATH do daemon; instale o {} ou defina {}", requested(official).0, official.cli.binary, official.cli.env_var)
    })?;
    let args = args.to_vec();
    let running = tokio::spawn(async move {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        cli(&program, &args, without_env, TOKEN_TIMEOUT).await
    });
    let out = running.await.map_err(|_| "a CLI foi interrompida".to_owned())?;
    // O `gh auth token` só existe desde a 2.17.
    out.map_err(|e| if e.contains("unknown command") { format!("{e}; atualize o {}", official.cli.binary) } else { e })
}

async fn resolve(official: &'static Official, source: &Auth) -> Result<Option<Authorization>, String> {
    let (token, scheme) = match source {
        Auth::Env { var, scheme } => (std::env::var(var).unwrap_or_default().trim().to_owned(), scheme),
        Auth::Command { args, scheme, without_env } => (run(official, args, without_env).await?, scheme),
        Auth::CommandPerLine { .. } => return Ok(None),
    };
    if token.is_empty() {
        return Ok(None);
    }
    if token.len() > 16 * 1024 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("a CLI devolveu um token fora do formato".into());
    }
    Ok(Some(Authorization(match scheme {
        Scheme::Bearer => format!("Bearer {token}"),
        Scheme::Basic => super::http::basic("", &token),
    })))
}

/// O `credential.helper` do git para um host, com o caminho da CLI entre aspas simples.
pub(crate) fn git_helper(embedded: &Embedded, host: &str, config: &Map<String, Value>) -> Option<String> {
    let helper = (embedded.official.git_helper)(host, config)?;
    let program = program(embedded.official)?;
    let program = program.to_string_lossy().replace('\\', "/").replace('\'', r"'\''");
    // O git roda isto no shell dele, também no Windows.
    let unset = if helper.without_env.is_empty() { String::new() } else { format!("unset {}; ", helper.without_env.join(" ")) };
    Some(format!("!{unset}'{program}' {}", helper.args))
}

/// Os hosts do GitHub Enterprise que o `gh` já conhece, para a primeira configuração do plugin: antes dele, o daemon os
/// lia daqui a cada consulta. Só os nomes: o login fica no arquivo do `gh`.
pub(crate) fn enterprise_hosts() -> Vec<String> {
    let env = |var: &str| std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = env("GH_CONFIG_DIR")
        .or_else(|| env("XDG_CONFIG_HOME").map(|p| p.join("gh")))
        .or_else(|| if cfg!(windows) { env("APPDATA").map(|p| p.join("GitHub CLI")) } else { None })
        .or_else(|| av_core::paths::home().map(|p| p.join(".config/gh")));
    // Um caminho relativo pode cair dentro de um projeto.
    let file = dir.filter(|p| p.is_absolute()).map(|p| p.join("hosts.yml"));
    let text = file.filter(|p| p.metadata().is_ok_and(|m| m.is_file() && m.len() <= 1024 * 1024)).and_then(|p| std::fs::read_to_string(p).ok());
    hosts_in(&text.unwrap_or_default(), std::env::var("GH_HOST").ok().as_deref())
}

/// No formato do `gh`, cada host é uma chave simples na primeira coluna.
fn hosts_in(yaml: &str, explicit: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = yaml.lines().filter(|l| !l.starts_with(char::is_whitespace)).filter_map(|l| l.trim_end().strip_suffix(':')).chain(explicit)
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty() && h != "github.com" && !h.ends_with(".ghe.com") && h.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')))
        .collect();
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_os_nomes_dos_hosts_enterprise_saem_da_config_do_gh() {
        let yaml = "github.com:\n    users:\n        ana:\n    oauth_token: segredo:\ngit.empresa.com:\n    user: ana\nintranet:\n    user: ana\ntenant.ghe.com:\n";
        assert_eq!(hosts_in(yaml, Some("Outro.empresa.com")), ["git.empresa.com", "intranet", "outro.empresa.com"]);
        assert!(hosts_in("", None).is_empty());
    }

    #[test]
    fn um_comando_por_tenant_sem_repetir_nem_aceitar_opcao() {
        let args = ["token".to_owned(), "--tenant".into(), "{line}".into()];
        let made = per_line("aaaa-1\n bbbb-2 \naaaa-1\n--ajuda\na b\n\n", &args, Scheme::Bearer);
        let last: Vec<_> = made.iter().map(|auth| match auth {
            Auth::Command { args, .. } => args.last().unwrap().as_str(),
            _ => "",
        }).collect();
        assert_eq!(last, ["aaaa-1", "bbbb-2"]);
    }

    /// O `az` tem o login no tenant errado e no certo: recusado o primeiro, vale o segundo, e ele fica guardado.
    #[cfg(unix)]
    #[tokio::test]
    async fn login_recusado_passa_ao_do_tenant_seguinte() {
        let answers = r#"case "$*" in *"account list"*) printf 'um\ndois\n' ;; *"--tenant um"*) echo tok_um ;; *"--tenant dois"*) echo tok_dois ;; *) echo tok_um ;; esac"#;
        let tmp = tempfile::tempdir().unwrap();
        let cli = av_fake_cli::sh(&tmp.path().join("az"), answers);
        static OFFICIAL: std::sync::OnceLock<Official> = std::sync::OnceLock::new();
        let azure = get("azure-devops").unwrap();
        let official = OFFICIAL.get_or_init(|| {
            let binary: &'static str = Box::leak(cli.to_string_lossy().into_owned().into_boxed_str());
            let mut official = *azure.official;
            (official.cli.binary, official.cli.env_var) = (binary, "AV_TESTE_SEM_AZ");
            official
        });
        let azure = Embedded { official, manifest: azure.manifest.clone() };
        let logins = Logins::default();
        let ask = async |path: &str, refused: &[Authorization]| logins.get(&azure, ("dev.azure.com", path), &Map::new(), refused).await.unwrap().map(|a| a.0);
        assert_eq!(ask("/Org/_apis", &[]).await.unwrap(), "Bearer tok_um");
        let first = [Authorization("Bearer tok_um".into())];
        assert_eq!(ask("/Org/_apis", &first).await.unwrap(), "Bearer tok_dois");
        assert_eq!(ask("/org/outra", &[]).await.unwrap(), "Bearer tok_dois", "a organização lembra o login que serviu");
        assert_eq!(ask("/outra/_apis", &[]).await.unwrap(), "Bearer tok_um", "cada organização tem o seu");
        let both = [first[0].clone(), Authorization("Bearer tok_dois".into())];
        assert!(ask("/org/_apis", &both).await.unwrap_err().contains("az login"));
    }

    #[test]
    fn o_git_nao_leva_os_tokens_do_github_com_a_outro_host() {
        let github = get("github").unwrap();
        if program(github.official).is_none() {
            return;
        }
        let helper = |host: &str| git_helper(github, host, &Map::new()).unwrap();
        assert!(!helper("github.com").contains("unset"), "{}", helper("github.com"));
        assert!(helper("acme.ghe.com").starts_with("!unset GH_TOKEN GITHUB_TOKEN "), "{}", helper("acme.ghe.com"));
    }

    #[test]
    fn os_oficiais_tem_manifesto_valido_e_ids_reservados() {
        let ids: Vec<&str> = all().iter().map(|e| e.manifest.id.as_str()).collect();
        assert_eq!(ids, ["github", "azure-devops"]);
        for e in all() {
            let provides = e.manifest.provides.as_ref().unwrap();
            assert!(!provides.capabilities.is_empty() && !provides.rules.remotes.is_empty(), "{}", e.manifest.id);
        }
    }
}
