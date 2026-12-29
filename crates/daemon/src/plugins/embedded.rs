//! Os plugins oficiais compilados com o daemon (`av-official-plugins`, ADRs 0071 e 0074): GitHub, Azure DevOps, ai-memory, Code
//! Index, webhook, Artificial Analysis e Navegador.
//!
//! Falam o protocolo de qualquer plugin, por um canal em memória ([`start`]) no lugar da entrada e saída de um
//! processo. O que muda é a confiança: são código do próprio app, então já vêm ligados, sem aprovação nem sandbox, e
//! não dependem de Python nem de Node na máquina.
//!
//! - **O login fica aqui.** O plugin declara de onde ele vem ([`Auth`]), e o daemon o resolve, guarda só em memória e o
//!   põe no pedido HTTPS ([`super::http`]). O token nunca vai ao plugin, a log, a erro ou ao banco.
//! - **Os ids são reservados:** uma pasta com o mesmo id em `plugins/` é um plugin inválido.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use av_core::BinarySource;
use av_official_plugins::{Auth, Cli, Official, Scheme};
use serde_json::{Map, Value};
use tokio::io::DuplexStream;
use tokio_util::io::SyncIoBridge;

use super::manifest::{self, Manifest};
use crate::vault::Vault;

/// Memória do canal em cada sentido.
const PIPE_BYTES: usize = 256 * 1024;
/// Um token resolvido vale por este tempo; recusado, sai antes.
const TOKEN_TTL: Duration = Duration::from_secs(300);
/// Por quanto tempo a falta de um login que sirva é lembrada. Testar a conexão a esquece.
const FAILURE_TTL: Duration = Duration::from_secs(20);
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
pub(crate) fn requested(cli: &Cli) -> (String, BinarySource) {
    match std::env::var(cli.env_var).ok().filter(|v| !v.trim().is_empty()) {
        Some(path) => (path, BinarySource::Env),
        None => (cli.binary.to_owned(), BinarySource::Path),
    }
}

/// `None`: não está instalada, ou o serviço não tem CLI.
pub(crate) fn program(official: &Official) -> Option<PathBuf> {
    which::which(requested(official.cli.as_ref()?).0).ok()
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
    let text = cli(&program(official)?, official.cli?.version_args, &[], VERSION_TIMEOUT).await.ok()?;
    // "gh version 2.63.0 (2024-11-27)" ou só o número.
    text.split_whitespace().find(|w| w.starts_with(|c: char| c.is_ascii_digit())).map(|v| v.chars().take(40).collect())
}

// ------------------------------------------------------------------ o login

/// O cabeçalho em que o login entra num domínio.
pub(crate) fn header(official: &Official, host: &str, config: &Map<String, Value>) -> &'static str {
    (official.auth)(host, config).iter().find_map(|auth| match auth {
        Auth::Key { header } => Some(*header),
        _ => None,
    }).unwrap_or("authorization")
}

/// O valor do cabeçalho `Authorization`. Não tem `Debug`: não vai para log por engano.
#[derive(Clone)]
pub(crate) struct Authorization(pub String);

/// Plugin e conta ([`Official::account`]).
type Key = (String, String);

/// Um login resolvido e de onde ele veio.
struct Found {
    at: Instant,
    auth: Authorization,
    source: Auth,
}

/// O que um pedido já tentou: as recusas do serviço e as fontes que faltam. A lista é montada uma vez por pedido.
#[derive(Default)]
pub(crate) struct Tries {
    refused: Vec<Authorization>,
    left: Option<VecDeque<Auth>>,
}

impl Tries {
    /// O serviço recusou este login.
    pub(crate) fn refuse(&mut self, auth: Authorization) {
        self.refused.push(auth);
    }

    pub(crate) fn count(&self) -> usize {
        self.refused.len()
    }

    fn usable(&self, auth: &Authorization) -> bool {
        !self.refused.iter().any(|known| known.0 == auth.0)
    }
}

/// Os logins resolvidos, só em memória.
#[derive(Default)]
pub(crate) struct Logins {
    /// O vencido fica: a fonte dele é a primeira a ser tentada, sem procurar o tenant de novo.
    found: Mutex<HashMap<Key, Found>>,
    /// Contas em que nenhuma fonte serviu há pouco, com o motivo: cada pedido seguinte abriria a CLI à toa.
    failed: Mutex<HashMap<Key, (Instant, String)>>,
    /// Um comando por vez em cada plugin: pedidos simultâneos esperam o mesmo token, e um `az` lento não segura o `gh`.
    resolving: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Logins {
    fn cached(&self, key: &Key, tries: &Tries) -> Option<Authorization> {
        let found = self.found.lock().unwrap();
        found.get(key).filter(|f| f.at.elapsed() < TOKEN_TTL && tries.usable(&f.auth)).map(|f| f.auth.clone())
    }

    fn failure(&self, key: &Key) -> Option<String> {
        self.failed.lock().unwrap().get(key).filter(|(at, _)| at.elapsed() < FAILURE_TTL).map(|(_, why)| why.clone())
    }

    /// O login do plugin para um endereço. `None`: o plugin não alcança esse domínio. Depois de uma recusa
    /// ([`Tries::refuse`]), a chamada seguinte dá o próximo.
    pub(crate) async fn get(
        &self,
        embedded: &Embedded,
        (host, path): (&str, &str),
        config: &Map<String, Value>,
        vault: Option<&Arc<Vault>>,
        tries: &mut Tries,
    ) -> Option<Result<Authorization, String>> {
        let sources = (embedded.official.auth)(host, config);
        if sources.is_empty() {
            return None;
        }
        let key = (embedded.manifest.id.clone(), (embedded.official.account)(host, path));
        if let Some(auth) = self.cached(&key, tries) {
            return Some(Ok(auth));
        }
        let resolving = self.resolving.lock().unwrap().entry(key.0.clone()).or_default().clone();
        let _one = resolving.lock().await;
        if let Some(auth) = self.cached(&key, tries) {
            return Some(Ok(auth));
        }
        if tries.left.is_none()
            && let Some(why) = self.failure(&key)
        {
            return Some(Err(why));
        }
        let left = tries.left.get_or_insert_with(|| {
            let last = self.found.lock().unwrap().get(&key).map(|f| f.source.clone());
            let others = sources.into_iter().filter(|source| Some(source) != last.as_ref()).collect::<Vec<_>>();
            last.into_iter().chain(others).collect()
        });
        let mut problem = String::new();
        while let Some(source) = left.pop_front() {
            if let Auth::CommandPerLine { list, args, scheme } = &source {
                // Vira um comando de cada vez: o primeiro login que serve basta.
                match run(embedded.official, list, &[]).await {
                    Ok(lines) => per_line(&lines, args, *scheme).into_iter().rev().for_each(|command| left.push_front(command)),
                    Err(e) => problem = e,
                }
                continue;
            }
            match resolve(embedded.official, &source, vault).await {
                Ok(Some(auth)) if !tries.refused.iter().any(|known| known.0 == auth.0) => {
                    self.failed.lock().unwrap().remove(&key);
                    self.found.lock().unwrap().insert(key, Found { at: Instant::now(), auth: auth.clone(), source });
                    return Some(Ok(auth));
                }
                Ok(_) => {}
                Err(e) => problem = e,
            }
        }
        if problem.is_empty() {
            problem = "o serviço recusou o login".into();
        }
        let why = match embedded.official.cli {
            Some(cli) => format!("sem login para {host}: rode `{}` ({problem})", cli.login),
            None => format!("falta a chave de {}: cadastre-a em Configurações → Benchmarks", embedded.manifest.name),
        };
        self.failed.lock().unwrap().insert(key, (Instant::now(), why.clone()));
        Some(Err(why))
    }

    /// Os logins guardados de um plugin saem: o usuário pode ter trocado de conta na CLI.
    pub(crate) fn forget(&self, plugin: &str) {
        self.found.lock().unwrap().retain(|(id, _), _| id != plugin);
        self.failed.lock().unwrap().retain(|(id, _), _| id != plugin);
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
    let known = official.cli.as_ref().ok_or("este serviço não tem CLI")?;
    let program = program(official).ok_or_else(|| {
        format!("`{}` não foi encontrado no PATH do daemon; instale o {} ou defina {}", requested(known).0, known.binary, known.env_var)
    })?;
    let args = args.to_vec();
    let running = tokio::spawn(async move {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        cli(&program, &args, without_env, TOKEN_TIMEOUT).await
    });
    let out = running.await.map_err(|_| "a CLI foi interrompida".to_owned())?;
    // O `gh auth token` só existe desde a 2.17.
    out.map_err(|e| if e.contains("unknown command") { format!("{e}; atualize o {}", known.binary) } else { e })
}

async fn resolve(official: &'static Official, source: &Auth, vault: Option<&Arc<Vault>>) -> Result<Option<Authorization>, String> {
    let (token, scheme) = match source {
        Auth::Key { .. } => {
            let (Some(name), Some(vault)) = (official.key, vault.cloned()) else { return Ok(None) };
            let found = tokio::task::spawn_blocking(move || vault.host_key(name)).await.map_err(|e| e.to_string())?;
            return Ok(found.map_err(|e| e.to_string())?.map(|key| Authorization(key.expose().to_owned())));
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use av_core::providers::Capability;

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
        let answers = r#"echo x >> "$(dirname "$0")/log"; case "$*" in *"account list"*) printf 'um\ndois\n' ;; *"--tenant um"*) echo tok_um ;; *"--tenant dois"*) echo tok_dois ;; *) echo tok_um ;; esac"#;
        let tmp = tempfile::tempdir().unwrap();
        let cli = av_fake_cli::sh(&tmp.path().join("az"), answers);
        static OFFICIAL: std::sync::OnceLock<Official> = std::sync::OnceLock::new();
        let azure = get("azure-devops").unwrap();
        let official = OFFICIAL.get_or_init(|| {
            let binary: &'static str = Box::leak(cli.to_string_lossy().into_owned().into_boxed_str());
            let mut official = *azure.official;
            official.cli = official.cli.map(|cli| Cli { binary, env_var: "AV_TESTE_SEM_AZ", ..cli });
            official
        });
        let azure = Embedded { official, manifest: azure.manifest.clone() };
        let logins = Logins::default();
        // Recusa os logins de `bad`, como o serviço faria, e devolve o primeiro que sobra.
        let ask = async |path: &str, bad: &[&str]| {
            let mut tries = Tries::default();
            loop {
                match logins.get(&azure, ("dev.azure.com", path), &Map::new(), None, &mut tries).await.unwrap() {
                    Ok(auth) if bad.contains(&auth.0.as_str()) => tries.refuse(auth),
                    other => return other.map(|auth| auth.0),
                }
            }
        };
        let calls = || std::fs::read_to_string(tmp.path().join("log")).unwrap_or_default().lines().count();
        let (um, dois) = ("Bearer tok_um", "Bearer tok_dois");
        assert_eq!(ask("/Org/_apis", &[um]).await.unwrap(), dois);
        assert_eq!(calls(), 4, "o padrão, a lista e um comando por tenant, sem repetir");
        assert_eq!(ask("/org/outra", &[um]).await.unwrap(), dois, "a organização lembra o login que serviu");
        assert_eq!(calls(), 4);
        // Vencido, começa pela fonte que serviu.
        logins.found.lock().unwrap().values_mut().for_each(|f| f.at = Instant::now().checked_sub(TOKEN_TTL).unwrap());
        assert_eq!(ask("/org/outra", &[um]).await.unwrap(), dois);
        assert_eq!(calls(), 5);
        assert_eq!(ask("/outra/_apis", &[]).await.unwrap(), um, "cada organização tem o seu");
        // Nenhum serve: o motivo é lembrado, sem abrir a CLI a cada pedido, até o usuário testar de novo.
        assert!(ask("/nada/_apis", &[um, dois]).await.unwrap_err().contains("az login"));
        let before = calls();
        assert!(ask("/nada/_apis", &[um, dois]).await.is_err());
        assert_eq!(calls(), before);
        logins.forget("azure-devops");
        assert!(ask("/nada/_apis", &[um, dois]).await.is_err());
        assert!(calls() > before);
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
    fn remotes_curtos_do_azure_e_o_ssh_do_github_pela_443_sao_reconhecidos() {
        register_rules();
        let read = |url: &str| av_core::providers::rules::parse_remote(url).map(|r| (r.host, r.owner, r.repo, r.url));
        let found = |host: &str, owner: &str, url: &str| Some((host.to_owned(), owner.to_owned(), "App".to_owned(), url.to_owned()));
        assert_eq!(read("https://org@dev.azure.com/org/_git/App"), found("dev.azure.com", "org/App", "https://dev.azure.com/org/App/_workitems"));
        // Sem a regra própria, o projeto seria `DefaultCollection`.
        for url in ["https://org.visualstudio.com/_git/App", "https://org.visualstudio.com/DefaultCollection/_git/App"] {
            assert_eq!(read(url), found("org.visualstudio.com", "App", "https://org.visualstudio.com/App/_workitems"), "{url}");
        }
        assert_eq!(read("ssh://git@ssh.github.com:443/dono/App.git"), found("github.com", "dono", "https://github.com/dono/App"));
    }

    #[test]
    fn os_oficiais_tem_manifesto_valido_e_ids_reservados() {
        let ids: Vec<&str> = all().iter().map(|e| e.manifest.id.as_str()).collect();
        assert_eq!(ids, ["github", "azure-devops", "ai-memory", "code-index", "webhook", "artificial-analysis", "browser"]);
        for e in all() {
            if let Some(provides) = e.manifest.provides.as_ref() {
                let place = !provides.rules.remotes.is_empty() || e.official.server.is_some() || e.official.key.is_some();
                let reached = e.manifest.contributes.tools || e.manifest.contributes.events || provides.capabilities.contains(&Capability::Models);
                assert!(!provides.capabilities.is_empty() && place && reached, "{}", e.manifest.id);
            } else {
                assert!(e.manifest.contributes.tools || !e.manifest.contributes.actions.is_empty(), "{}", e.manifest.id);
            }
        }
    }
}
