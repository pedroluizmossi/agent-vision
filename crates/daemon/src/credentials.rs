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
//!   servidor chama [`Credentials::invalidate`], e o próximo uso roda o comando de novo.
//! - **O valor nunca vai para log, mensagem de erro ou banco.** A mensagem de um comando que falhou leva
//!   o código de saída e só a primeira linha da saída de erro, cortada.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use av_core::connections::CredentialSource;
use tokio::io::AsyncReadExt;

/// Prazo de um comando de credencial.
pub(crate) const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);
/// Teto da saída de um comando de credencial.
const MAX_OUTPUT: usize = 64 * 1024;
/// Caracteres da saída de erro que entram na mensagem.
const MAX_ERROR_CHARS: usize = 200;
/// Validade padrão de um valor vindo de comando.
pub(crate) const DEFAULT_TTL_SECS: u64 = 300;

type EnvLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

pub(crate) struct Credentials {
    ttl: Duration,
    env: EnvLookup,
    cache: Mutex<HashMap<CredentialSource, (Instant, String)>>,
}

impl Credentials {
    pub(crate) fn new(ttl: Duration) -> Self {
        Self::with_env(ttl, Arc::new(|key: &str| std::env::var(key).ok()))
    }

    /// Com outra fonte de variáveis (os testes não mexem no ambiente do processo).
    pub(crate) fn with_env(ttl: Duration, env: EnvLookup) -> Self {
        Self { ttl, env, cache: Mutex::default() }
    }

    /// O valor da credencial.
    pub(crate) async fn get(&self, source: &CredentialSource) -> Result<String, String> {
        match source {
            CredentialSource::Env { var } => (self.env)(var)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .ok_or_else(|| format!("a variável {var} não está definida no ambiente do daemon")),
            CredentialSource::Command { command } => {
                if let Some((at, value)) = self.cache.lock().unwrap().get(source)
                    && at.elapsed() < self.ttl
                {
                    return Ok(value.clone());
                }
                let value = run(command).await?;
                self.cache.lock().unwrap().insert(source.clone(), (Instant::now(), value.clone()));
                Ok(value)
            }
        }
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
    // O executável recém-gravado pode estar "ocupado" (`ETXTBSY`): a mesma espera curta do ai-memory.
    let mut attempt = 0;
    let mut child = loop {
        match command.spawn() {
            Err(e) if crate::ai_memory::text_busy(&e) && attempt < 5 => {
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
        let mut err = Vec::new();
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
        let read_err = async {
            let _ = (&mut stderr).take(8192).read_to_end(&mut err).await;
        };
        let ((read, out), ()) = tokio::join!(read_out, read_err);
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
}
