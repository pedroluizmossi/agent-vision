//! Credenciais das conexões (decisão 0013): o daemon resolve a referência guardada
//! ([`av_core::connections::CredentialSource`]) na hora de usar.
//!
//! Regras:
//!
//! - **Variável:** lida do ambiente do daemon a cada uso; vazia ou ausente é erro.
//! - **Comando:** argv sem shell (`~/` no programa vira o `HOME`); no Windows o programa é procurado com o
//!   `PATHEXT` (`av_core::process::resolve_program`), rodado fora de qualquer sandbox, sem
//!   entrada, com prazo de [`COMMAND_TIMEOUT`] e saída até [`MAX_OUTPUT`] bytes. O valor é a saída sem os
//!   espaços das pontas. Fica em memória por `ttl` (`AV_CREDENTIAL_TTL_SECS`); quem recebe um 401/403 do
//!   servidor chama [`Credentials::invalidate`], e o próximo uso roda o comando de novo. **Uma execução por vez** de
//!   cada comando, que quem pede junto divide e que **termina mesmo se quem pediu desistir**: o catálogo espera menos que
//!   [`COMMAND_TIMEOUT`], e o pedido seguinte já acha o valor.
//! - **Cofre:** chaveiro nativo da instalação, sempre fora do runtime.
//! - **O valor nunca vai para log, mensagem de erro ou banco.** A mensagem de um comando que falhou leva
//!   o código de saída e só a primeira linha da saída de erro, cortada.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use av_core::connections::CredentialSource;
use futures_util::future::{BoxFuture, FutureExt, Shared};
use tokio::io::AsyncReadExt;

use crate::vault::Vault;
type EnvLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;
/// Os valores guardados e quando chegaram.
type Cache = Arc<Mutex<HashMap<CredentialSource, (Instant, String)>>>;
/// Um comando rodando, que todos os que o pedem esperam.
type Execution = Shared<BoxFuture<'static, Result<String, String>>>;

/// Prazo de um comando de credencial.
pub(crate) const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);
/// Teto da saída de um comando de credencial.
const MAX_OUTPUT: usize = 64 * 1024;
/// Quanto da saída de erro é lido antes de o pipe fechar.
const MAX_STDERR: u64 = 4 << 20;
/// Caracteres da saída de erro que entram na mensagem.
const MAX_ERROR_CHARS: usize = 200;
/// Validade padrão de um valor vindo de comando.
pub(crate) const DEFAULT_TTL_SECS: u64 = 300;

pub(crate) struct Credentials {
    ttl: Duration,
    env: EnvLookup,
    vault: Option<Arc<Vault>>,
    cache: Cache,
    running: Arc<Mutex<HashMap<CredentialSource, Execution>>>,
}

impl Credentials {
    pub(crate) fn new(ttl: Duration) -> Self {
        Self::with_env(ttl, Arc::new(|key: &str| std::env::var(key).ok()))
    }

    pub(crate) fn with_env(ttl: Duration, env: EnvLookup) -> Self {
        let vault = None;
        Self { ttl, env, vault, cache: Cache::default(), running: Arc::default() }
    }

    pub(crate) fn with_vault(mut self, vault: Arc<Vault>) -> Self {
        self.vault = Some(vault);
        self
    }

    /// O valor da credencial.
    pub(crate) async fn get(&self, source: &CredentialSource) -> Result<String, String> {
        match source {
            CredentialSource::Env { var } => (self.env)(var)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .ok_or_else(|| format!("a variável {var} não está definida no ambiente do daemon")),
            CredentialSource::Command { command } => self.execution(source, command).await,
            CredentialSource::Vault { name } => {
                if let Some(value) = self.cached(source) {
                    return Ok(value);
                }
                let (vault, name) = (self.vault.clone().ok_or("cofre não autorizado")?, name.clone());
                let secret = tokio::task::spawn_blocking(move || vault.get(&name).map(|s| s.expose().trim().to_owned()))
                    .await
                    .map_err(|_| "a leitura do cofre foi interrompida".to_owned())?
                    .map_err(|e| e.to_string())?;
                if secret.is_empty() {
                    return Err("o segredo do cofre está vazio".into());
                }
                self.remember(source, &secret);
                Ok(secret)
            }
        }
    }

    /// O valor guardado, ou a execução do comando que o traz: a que já está em andamento ou uma nova.
    fn execution(&self, source: &CredentialSource, command: &[String]) -> Execution {
        let mut all = self.running.lock().unwrap();
        if let Some(value) = self.cached(source) {
            return std::future::ready(Ok(value)).boxed().shared();
        }
        if let Some(running) = all.get(source) {
            return running.clone();
        }
        let (cache, running, key, command) = (self.cache.clone(), self.running.clone(), source.clone(), command.to_vec());
        let work = tokio::spawn(async move {
            let result = run(&command).await;
            if let Ok(value) = &result {
                cache.lock().unwrap().insert(key.clone(), (Instant::now(), value.clone()));
            }
            running.lock().unwrap().remove(&key);
            result
        });
        let started = async move { work.await.unwrap_or_else(|_| Err("o comando da credencial foi interrompido".to_owned())) }.boxed().shared();
        all.insert(source.clone(), started.clone());
        started
    }

    /// O valor guardado em memória, se ainda vale.
    fn cached(&self, source: &CredentialSource) -> Option<String> {
        let cache = self.cache.lock().unwrap();
        cache.get(source).filter(|(at, _)| at.elapsed() < self.ttl).map(|(_, value)| value.clone())
    }

    fn remember(&self, source: &CredentialSource, value: &str) {
        self.cache.lock().unwrap().insert(source.clone(), (Instant::now(), value.to_owned()));
    }

    /// Esquece o valor guardado (o servidor recusou).
    pub(crate) fn invalidate(&self, source: &CredentialSource) {
        self.cache.lock().unwrap().remove(source);
    }

    pub(crate) fn clear(&self) {
        self.cache.lock().unwrap().clear();
    }
}

fn program(raw: &str) -> std::path::PathBuf {
    let path = match (av_core::paths::strip_tilde(raw), av_core::paths::home()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => std::path::PathBuf::from(raw),
    };
    // No Windows, procurado com o `PATHEXT` (`op.exe`, `gh.cmd`...). O comando roda sem pasta própria.
    let cwd = std::env::current_dir().unwrap_or_default();
    av_core::process::resolve_program(&path, &cwd)
}

/// Roda o comando e devolve a saída sem os espaços das pontas.
async fn run(command: &[String]) -> Result<String, String> {
    let Some((first, args)) = command.split_first() else { return Err("comando de credencial vazio".into()) };
    let program = program(first);
    let mut command = tokio::process::Command::new(&program);
    av_core::process::no_window(&mut command);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    // O executável recém-gravado pode estar "ocupado" (`ETXTBSY`): a mesma espera curta das CLIs dos plugins.
    let mut attempt = 0;
    let mut child = loop {
        match command.spawn() {
            Err(e) if crate::plugins::cli::text_busy(&e) && attempt < 5 => {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(10 << attempt)).await;
            }
            result => break result,
        }
    }
    .map_err(|e| format!("não deu para rodar o comando da credencial ({first}): {}", av_core::process::spawn_error(&program, &e)))?;
    let mut stdout = child.stdout.take().expect("stdout com pipe");
    let mut stderr = child.stderr.take().expect("stderr com pipe");
    let outcome = tokio::time::timeout(COMMAND_TIMEOUT, async {
        // Dono do pipe: ao passar do teto ele fecha, e o comando, que travaria escrevendo num pipe cheio
        // (sem fechar o stderr nem terminar), recebe EPIPE e sai. Senão o erro seria sempre o do prazo.
        let read_out = async move {
            let mut out = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = stdout.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                if out.len() + n > MAX_OUTPUT {
                    return (Err(()), out);
                }
                out.extend_from_slice(&buf[..n]);
            }
            (Ok(()), out)
        };
        let read_err = async move {
            let mut err = Vec::new();
            let _ = (&mut stderr).take(8192).read_to_end(&mut err).await;
            // O resto é lido e descartado: com o pipe fechado, um comando com muitos avisos morreria antes do valor. Até um
            // teto, senão o que nunca para de escrever só acabaria no prazo.
            let _ = tokio::io::copy(&mut (&mut stderr).take(MAX_STDERR), &mut tokio::io::sink()).await;
            err
        };
        let ((read, out), err) = tokio::join!(read_out, read_err);
        let status = child.wait().await;
        (read, status, out, err)
    })
    .await;
    let Ok((read, status, out, err)) = outcome else {
        return Err(format!("o comando da credencial ({first}) não terminou em {} s", COMMAND_TIMEOUT.as_secs()));
    };
    if read.is_err() {
        return Err(format!("o comando da credencial ({first}) imprimiu mais de {MAX_OUTPUT} bytes"));
    }
    let status = status.map_err(|e| format!("o comando da credencial ({first}) falhou: {e}"))?;
    if !status.success() {
        let first_line: String = String::from_utf8_lossy(&err).lines().next().unwrap_or_default().chars().take(MAX_ERROR_CHARS).collect();
        let code = status.code().map_or_else(|| "sinal".to_owned(), |c| c.to_string());
        return Err(match first_line.trim() {
            "" => format!("o comando da credencial ({first}) saiu com código {code}"),
            line => format!("o comando da credencial ({first}) saiu com código {code}: {line}"),
        });
    }
    let value = String::from_utf8(out).map_err(|_| format!("o comando da credencial ({first}) não imprimiu texto"))?;
    let value = value.trim().to_owned();
    if value.is_empty() {
        return Err(format!("o comando da credencial ({first}) não imprimiu nada"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um comando de credencial que roda `script` (sh POSIX) como programa próprio, em `dir`.
    fn sh(dir: &std::path::Path, script: &str) -> CredentialSource {
        let name = format!("credencial-{}", uuid::Uuid::new_v4());
        CredentialSource::Command { command: vec![av_fake_cli::sh(&dir.join(name), script).display().to_string()] }
    }

    #[tokio::test]
    async fn variavel_e_comando_com_cache() {
        let credentials = Credentials::with_env(Duration::from_secs(60), Arc::new(|k: &str| (k == "TOK").then(|| " abc \n".to_owned())));
        assert_eq!(credentials.get(&CredentialSource::Env { var: "TOK".into() }).await.unwrap(), "abc");
        let missing = credentials.get(&CredentialSource::Env { var: "FALTA".into() }).await.unwrap_err();
        assert!(missing.contains("FALTA"));

        let dir = tempfile::tempdir().unwrap();
        let counter = av_fake_cli::sh_path(&dir.path().join("n"));
        let script = format!("echo x >> '{counter}'; wc -l < '{counter}'");
        let source = sh(dir.path(), &script);
        assert_eq!(credentials.get(&source).await.unwrap(), "1");
        assert_eq!(credentials.get(&source).await.unwrap(), "1", "guardado: não roda de novo");
        credentials.invalidate(&source);
        assert_eq!(credentials.get(&source).await.unwrap(), "2");
    }

    #[tokio::test]
    async fn comando_lento_roda_uma_vez_e_termina_mesmo_se_quem_pediu_desiste() {
        let credentials = Credentials::with_env(Duration::from_secs(60), Arc::new(|_: &str| None));
        let dir = tempfile::tempdir().unwrap();
        let counter = av_fake_cli::sh_path(&dir.path().join("n"));
        let source = sh(dir.path(), &format!("echo x >> '{counter}'; sleep 1; wc -l < '{counter}'"));
        // O catálogo desiste antes de o comando acabar.
        assert!(tokio::time::timeout(Duration::from_millis(200), credentials.get(&source)).await.is_err());
        // Os dois que chegam durante a execução recebem o valor dela.
        let (one, two) = tokio::join!(credentials.get(&source), credentials.get(&source));
        assert_eq!((one.unwrap().as_str(), two.unwrap().as_str()), ("1", "1"));
        assert_eq!(credentials.get(&source).await.unwrap(), "1", "guardado: não roda de novo");
    }

    fn vault_source(name: &str) -> CredentialSource {
        CredentialSource::Vault { name: name.into() }
    }

    #[tokio::test]
    async fn cofre_resolve_com_cache_e_invalidacao() {
        use crate::vault::fake::FakeSecrets;

        let secrets = Arc::new(FakeSecrets::with("jira", " token-1 \n"));
        let env: EnvLookup = Arc::new(|_: &str| None);
        let credentials = Credentials::with_env(Duration::from_secs(60), env.clone()).with_vault(Arc::new(Vault::new(secrets.clone())));
        let source = vault_source("jira");
        assert_eq!(credentials.get(&source).await.unwrap(), "token-1", "sem os espaços das pontas");
        secrets.put("jira", "token-2");
        assert_eq!(credentials.get(&source).await.unwrap(), "token-1", "guardado: não lê o chaveiro de novo");
        assert_eq!(*secrets.reads.lock().unwrap(), 1);
        // O servidor recusou (401/403): o próximo uso lê de novo.
        credentials.invalidate(&source);
        assert_eq!(credentials.get(&source).await.unwrap(), "token-2");
        credentials.clear();
        assert_eq!(credentials.get(&source).await.unwrap(), "token-2");
        assert_eq!(*secrets.reads.lock().unwrap(), 3);

        let missing = credentials.get(&vault_source("outro")).await.unwrap_err();
        assert!(missing.contains("outro") && !missing.contains("token"), "{missing}");
        let invalid = credentials.get(&vault_source("1x")).await.unwrap_err();
        assert!(invalid.contains("inválido"), "{invalid}");
    }

    #[tokio::test]
    async fn cofre_com_ttl_zero_le_a_cada_uso() {
        use crate::vault::fake::FakeSecrets;

        let secrets = Arc::new(FakeSecrets::with("jira", "a"));
        let env: EnvLookup = Arc::new(|_: &str| None);
        let credentials = Credentials::with_env(Duration::ZERO, env.clone()).with_vault(Arc::new(Vault::new(secrets.clone())));
        credentials.get(&vault_source("jira")).await.unwrap();
        secrets.put("jira", "b");
        assert_eq!(credentials.get(&vault_source("jira")).await.unwrap(), "b");
    }

    #[tokio::test]
    async fn comando_que_falha_nao_vaza_a_saida() {
        let credentials = Credentials::new(Duration::from_secs(60));
        let dir = tempfile::tempdir().unwrap();
        let error = credentials.get(&sh(dir.path(), "echo segredo; echo 'sem login' >&2; exit 3")).await.unwrap_err();
        assert!(error.contains("código 3") && error.contains("sem login"), "{error}");
        assert!(!error.contains("segredo"));
        assert!(credentials.get(&sh(dir.path(), "true")).await.unwrap_err().contains("não imprimiu nada"));
        let missing = CredentialSource::Command { command: vec!["/nao/existe".into()] };
        assert!(credentials.get(&missing).await.is_err());
    }

    #[tokio::test]
    async fn saida_grande_demais_e_erro_de_tamanho_e_nao_de_prazo() {
        let credentials = Credentials::new(Duration::from_secs(60));
        let dir = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        // Escreve sem parar: com o pipe cheio, travaria até o prazo de 20 s.
        let error = credentials.get(&sh(dir.path(), "yes segredo")).await.unwrap_err();
        assert!(error.contains("imprimiu mais de"), "{error}");
        assert!(started.elapsed() < COMMAND_TIMEOUT, "esperou o prazo inteiro");
    }

    #[tokio::test]
    async fn stderr_grande_demais_nao_trava_ate_o_prazo() {
        let credentials = Credentials::new(Duration::from_secs(60));
        let dir = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        // Escreve mais que o buffer do pipe no stderr antes de sair: sem fechar o pipe depois dos 8 KB, travava 20 s.
        let error = credentials.get(&sh(dir.path(), "yes erro-gigante >&2; exit 2")).await.unwrap_err();
        assert!(error.contains("saiu com código"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(5), "travou esperando o stderr: {:?}", started.elapsed());
    }

    #[tokio::test]
    async fn comando_com_muitos_avisos_ainda_entrega_o_valor() {
        let dir = tempfile::tempdir().unwrap();
        let script = "i=0; while [ $i -lt 4000 ]; do echo \"aviso: o cache expirou\" >&2; i=$((i+1)); done; echo s3";
        let credentials = Credentials::with_env(Duration::from_secs(60), Arc::new(|_: &str| None));
        assert_eq!(credentials.get(&sh(dir.path(), script)).await.unwrap(), "s3");
    }
}
