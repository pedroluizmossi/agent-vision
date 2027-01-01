//! Subir o daemon como um processo próprio, que segue rodando sem quem o abriu: a CLI (`av run`) e o app (ADR 0112).
//!
//! - **O log é o próprio daemon que grava** ([`logging`]). O stderr dele vai para outro arquivo ([`Stderr`]): o motivo de não ter subido e o
//!   que derruba o processo sem passar pelo log (estouro de pilha, falta de memória).
//! - **Quem abre espera a resposta** ([`start`]). Se o daemon sair antes, o erro traz esse motivo.
//! - **No Linux, o app o entrega ao systemd do usuário** ([`supervised`]): fora do cgroup do app, ele não cai junto, e volta sozinho
//!   depois de uma queda. Sem systemd, e na CLI, é um processo solto ([`detached`]). A CLI não usa o systemd porque ele encerra tudo no
//!   fim da última sessão, e uma tarefa pedida por SSH pararia com a conexão.

use std::fs::File;
use std::io;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::logging;

/// Quanto a CLI espera o daemon responder. Depois de uma queda, a subida leva até uns 6 s encerrando as CLIs que sobraram
/// (`Manager::stop_leftovers`).
pub const START_WAIT: Duration = Duration::from_secs(12);
/// Quantas vezes [`start`] o sobe de novo com o banco ainda travado pelo anterior.
const MAX_RESTARTS: u32 = 5;
/// Trecho do erro da trava do banco (`av_core::Store`); `daemon_restart_com_pedido_longo_aberto`, na CLI, confere.
const DB_BUSY: &str = "em uso por outro daemon";
const STDERR_MAX_BYTES: u64 = 1024 * 1024;

/// Por que o daemon não respondeu.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("{0:#}")]
    Open(#[from] anyhow::Error),
    #[error("o daemon não subiu: {0} (log: {log})", log = log_path().display())]
    Refused(String),
    /// Saiu sem dizer por quê.
    #[error("o daemon não respondeu; veja {log} e {0}", log = log_path().display())]
    Gone(String),
    /// Continua de pé, só que demorando mais do que se esperou.
    #[error("o daemon ainda não respondeu; veja {log}", log = log_path().display())]
    Slow,
}

impl StartError {
    /// Outro daemon está com o banco: mais um, mesmo dentro do app, esbarraria na mesma trava.
    pub fn db_busy(&self) -> bool {
        matches!(self, StartError::Refused(reason) if reason.contains(DB_BUSY))
    }
}

/// O log que o daemon grava.
pub fn log_path() -> PathBuf {
    logging::file_in(&logging::dir(), logging::DAEMON)
}

/// O stderr do daemon que vai abrir. Só gira aqui: o daemon no ar continua com o arquivo dele aberto.
pub struct Stderr {
    path: PathBuf,
    /// Onde começa o que este daemon escreve.
    start: u64,
}

impl Stderr {
    /// Prepara o arquivo para um daemon novo.
    pub fn open() -> io::Result<Self> {
        Self::open_in(&logging::dir())
    }

    /// Como [`Self::open`], na pasta de logs `dir`: a de um banco que não é o do ambiente.
    pub(crate) fn open_in(dir: &std::path::Path) -> io::Result<Self> {
        let path = logging::file_in(dir, "daemon-stderr");
        logging::rotate(&path, STDERR_MAX_BYTES, 2);
        // Já com o modo certo: o systemd criaria um que todos leem.
        let start = logging::open_append(&path)?.metadata()?.len();
        Ok(Self { path, start })
    }

    /// O último `erro: ...` que o daemon escreveu desde o [`Stderr::open`].
    fn error(&self) -> Option<String> {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(self.start)).ok()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        String::from_utf8_lossy(&bytes).lines().rev().find_map(|l| l.strip_prefix("erro: ")).map(str::to_owned)
    }
}

/// O daemon que acabou de abrir, para saber se ele saiu antes de responder.
pub enum Opened {
    #[cfg(not(windows))]
    Process(std::process::Child),
    #[cfg(windows)]
    Process(av_core::process::Detached),
    /// A unidade do systemd ([`supervised`]).
    #[cfg(target_os = "linux")]
    Unit(String),
}

impl Opened {
    /// O processo, quando ele é filho de quem o abriu.
    pub fn pid(&self) -> Option<u32> {
        match self {
            Opened::Process(child) => Some(child.id()),
            #[cfg(target_os = "linux")]
            Opened::Unit(_) => None,
        }
    }

    /// Quem o abriu pode ficar no ar (o app): sem isto, o daemon que sair vira zumbi.
    fn reap(self) {
        match self {
            #[cfg(not(windows))]
            Opened::Process(mut child) => drop(std::thread::spawn(move || child.wait())),
            // No Windows não há zumbi: basta soltar o handle.
            #[cfg(windows)]
            Opened::Process(process) => drop(process),
            #[cfg(target_os = "linux")]
            Opened::Unit(_) => {}
        }
    }

    async fn exited(&mut self) -> io::Result<bool> {
        match self {
            #[cfg(not(windows))]
            Opened::Process(child) => Ok(child.try_wait()?.is_some()),
            #[cfg(windows)]
            Opened::Process(process) => process.exited(),
            // Entre uma queda e a volta, ela fica em `activating`.
            #[cfg(target_os = "linux")]
            Opened::Unit(unit) => {
                let unit = unit.clone();
                let state = tokio::task::spawn_blocking(move || av_core::systemd::show(&unit, "ActiveState")).await;
                Ok(matches!(state, Ok(Ok(state)) if state == "inactive" || state == "failed"))
            }
        }
    }
}

/// Abre `cmd` solto de quem o chama: num grupo próprio, sem entrada nem saída, e com os erros em `stderr`.
pub fn detached(cmd: &mut Command, stderr: &Stderr) -> io::Result<Opened> {
    // O daemon não é da tarefa que por acaso o subiu: os terminais dele herdariam a marca.
    cmd.env_remove(av_core::adapters::TASK_ENV).env_remove(av_core::adapters::MCP_TOKEN_ENV);
    let stderr = logging::open_append(&stderr.path)?;
    #[cfg(not(windows))]
    {
        use std::process::Stdio;
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(stderr);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(cmd, 0);
        av_core::process::inherit_only_stdio(cmd);
        Ok(Opened::Process(cmd.spawn()?))
    }
    // Fechar o terminal, `Ctrl+C` nele ou o fim da sessão SSH não derrubam o daemon.
    #[cfg(windows)]
    Ok(Opened::Process(av_core::process::spawn_detached(cmd, &stderr)?))
}

/// Entrega `cmd` ao systemd do usuário, como a unidade temporária `unit`, com o ambiente que `cmd` teria. `stop`: quanto ele espera o
/// daemon sair por bem.
#[cfg(target_os = "linux")]
pub fn supervised(cmd: &Command, unit: &str, stop: Duration, stderr: &Stderr) -> Result<Opened, String> {
    // Já existe: a que acabou de receber o pedido de parar, ou a que o systemd está subindo de novo. O nome só serve de novo depois dela.
    if matches!(av_core::systemd::show(unit, "ActiveState")?.as_str(), "active" | "activating" | "deactivating" | "reloading") {
        return Ok(Opened::Unit(unit.to_owned()));
    }
    let env = environment(cmd);
    let mut run = Command::new("systemd-run");
    run.args(["--user", "--quiet", "--collect", "--service-type=exec", "--unit", unit, "--description", "agent-vision: daemon"]);
    for property in properties(stop, &stderr.path) {
        run.args(["-p", &property]);
    }
    // Só o nome: o valor vem do ambiente do `systemd-run`, e uma chave do usuário não aparece na linha de comando.
    for name in env.keys() {
        run.arg(format!("--setenv={name}"));
    }
    run.arg("--").arg(cmd.get_program()).args(cmd.get_args()).env_clear().envs(env);
    av_core::systemd::run(run)?;
    Ok(Opened::Unit(unit.to_owned()))
}

#[cfg(target_os = "linux")]
fn properties(stop: Duration, stderr: &Path) -> Vec<String> {
    let mut properties = keep_alive(stop);
    properties.push(format!("StandardError=append:{}", stderr.display()));
    properties
}

/// O que mantém o daemon de pé, também na unidade permanente ([`crate::autostart`]).
#[cfg(target_os = "linux")]
pub(crate) fn keep_alive(stop: Duration) -> Vec<String> {
    vec![
        // Volta depois de uma queda, e desiste do que cai sempre ao subir. Sair por bem (`av daemon stop`) não é queda.
        "Restart=on-failure".into(),
        "RestartSec=1".into(),
        "StartLimitIntervalSec=60".into(),
        "StartLimitBurst=5".into(),
        // O pedido de parar vai só ao daemon, que encerra o resto na ordem dele. O que sobrar dele, também numa queda, cai em seguida.
        "KillMode=mixed".into(),
        format!("TimeoutStopSec={}", stop.as_secs()),
        // O kernel encerrou um processo de uma tarefa por falta de memória: o padrão pararia o daemon inteiro.
        "OOMPolicy=continue".into(),
        "StandardOutput=null".into(),
    ]
}

/// O ambiente de `cmd`, menos o que é da unidade de quem o abre e o que o systemd não aceita.
#[cfg(target_os = "linux")]
fn environment(cmd: &Command) -> std::collections::BTreeMap<String, String> {
    const OWN: [&str; 9] = [
        "INVOCATION_ID", "JOURNAL_STREAM", "LISTEN_FDS", "LISTEN_PID", "MANAGERPID", "MANAGERPIDFDID", "NOTIFY_SOCKET", "SYSTEMD_EXEC_PID", "WATCHDOG_USEC",
    ];
    let mut env: std::collections::BTreeMap<String, String> =
        std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect();
    for (name, value) in cmd.get_envs() {
        let Some(name) = name.to_str() else { continue };
        match value.and_then(|v| v.to_str()) {
            Some(value) => env.insert(name.to_owned(), value.to_owned()),
            None => env.remove(name),
        };
    }
    env.retain(|name, value| {
        let valid = !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        valid
            && !value.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
            && !OWN.contains(&name.as_str())
            && !name.starts_with("MEMORY_PRESSURE_")
            && name != av_core::adapters::TASK_ENV
            && name != av_core::adapters::MCP_TOKEN_ENV
    });
    env
}

/// O que o daemon em `addr` diz de si; `None` se ele não responde.
pub(crate) async fn health(addr: &str) -> Option<serde_json::Value> {
    // Sem o proxy do ambiente: o daemon é desta máquina.
    let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(1)).build().ok()?;
    client.get(format!("http://{addr}/api/health")).send().await.ok()?.error_for_status().ok()?.json().await.ok()
}

/// Espera sair o daemon que já recebeu o pedido de parar, por até `limit`: ele ainda responde enquanto encerra o que abriu, e quem se
/// ligasse a ele ficaria sem daemon em seguida.
pub async fn until_stopped(addr: &str, limit: Duration) {
    let start = Instant::now();
    while start.elapsed() < limit && health(addr).await.is_some_and(|health| health["stopping"] == true) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Abre o daemon com `open` e espera ele responder em `addr`, por até `wait` enquanto ele estiver de pé.
pub async fn start(addr: &str, stderr: &Stderr, wait: Duration, mut open: impl FnMut() -> anyhow::Result<Opened>) -> Result<(), StartError> {
    let mut daemon = open()?;
    let start = Instant::now();
    let mut restarts = 0;
    while start.elapsed() < wait {
        // O que demora é conferido menos vezes: perguntar ao systemd abre um processo.
        let pause = if start.elapsed() < Duration::from_secs(5) { 100 } else { 500 };
        tokio::time::sleep(Duration::from_millis(pause)).await;
        if health(addr).await.is_some() {
            daemon.reap();
            return Ok(());
        }
        if !daemon.exited().await.map_err(anyhow::Error::from)? {
            continue;
        }
        // O anterior solta a porta antes da trava do banco: ele ainda espera, por uns 2 s, um pedido longo aberto (`av wait`). E a
        // unidade que saiu sem erro era a dele, que acabou de terminar.
        let reason = stderr.error();
        if restarts < MAX_RESTARTS && reason.as_ref().is_none_or(|e| e.contains(DB_BUSY)) {
            restarts += 1;
            tokio::time::sleep(Duration::from_millis(500)).await;
            daemon = open()?;
        } else if tokio::net::TcpStream::connect(addr).await.is_err() {
            return Err(match reason {
                Some(reason) => StartError::Refused(reason),
                None => StartError::Gone(stderr.path.display().to_string()),
            });
        }
    }
    daemon.reap();
    Err(StartError::Slow)
}

/// O pedido para o daemon parar que vem do sistema: `Ctrl+C` e, no Unix, `SIGTERM` (systemd, `kill`) e `SIGHUP` (o terminal
/// fechou). Nos três o `serve` para os serviços e as CLIs das tarefas antes de sair.
pub async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let (Ok(mut term), Ok(mut hup)) = (signal(SignalKind::terminate()), signal(SignalKind::hangup())) else {
            let _ = tokio::signal::ctrl_c().await;
            return;
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
            _ = hup.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motivo_do_daemon_que_nao_subiu_vem_do_fim_do_stderr() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("daemon-stderr.log");
        std::fs::write(&path, "erro: antigo\n").unwrap();
        let stderr = Stderr { start: std::fs::metadata(&path).unwrap().len(), path: path.clone() };
        assert_eq!(stderr.error(), None, "o erro de uma subida anterior não conta");
        std::fs::write(&path, "erro: antigo\nsubindo\nerro: endereço inválido\n").unwrap();
        assert_eq!(stderr.error().as_deref(), Some("endereço inválido"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn o_daemon_que_demora_e_o_banco_ocupado_nao_sao_um_daemon_que_nao_abre() {
        let dir = tempfile::tempdir().unwrap();
        let stderr = Stderr { path: dir.path().join("daemon-stderr.log"), start: 0 };
        let addr = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
        let run = async |wait, script: &str| {
            start(&addr, &stderr, wait, || Ok(detached(Command::new("sh").args(["-c", script]), &stderr)?)).await.unwrap_err()
        };
        assert!(matches!(run(Duration::from_millis(300), "exec sleep 1").await, StartError::Slow));
        let refused = run(Duration::from_secs(20), "echo 'erro: sem espaço no disco' >&2; exit 1").await;
        assert!(matches!(&refused, StartError::Refused(reason) if reason == "sem espaço no disco") && !refused.db_busy(), "{refused}");
        let busy = run(Duration::from_secs(20), &format!("echo 'erro: o banco já está {DB_BUSY}' >&2; exit 1")).await;
        assert!(busy.db_busy(), "{busy}");
    }

    /// Com o systemd de quem roda o teste, numa unidade só dele; sem um, pula.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_unidade_volta_depois_de_uma_queda_e_termina_quando_sai_por_bem() {
        if !av_core::systemd::available() {
            eprintln!("pulado: sem systemd do usuário");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let stderr = Stderr { path: dir.path().join("daemon-stderr.log"), start: 0 };
        let unit = format!("av-teste-{}", uuid::Uuid::new_v4());
        // Num arquivo: nos argumentos do comando, o systemd troca os `$`.
        let script = dir.path().join("daemon.sh");
        std::fs::write(&script, "echo \"$AV_TESTE_LAUNCH\" >&2; [ -e \"$0.caiu\" ] && exit 0; : > \"$0.caiu\"; kill -9 $$\n").unwrap();
        let mut cmd = Command::new("sh");
        cmd.arg(&script).env("AV_TESTE_LAUNCH", "um valor");
        supervised(&cmd, &unit, Duration::from_secs(5), &stderr).map(|_| ()).unwrap();
        let start = Instant::now();
        while av_core::systemd::show(&unit, "ActiveState").unwrap() != "inactive" {
            assert!(start.elapsed() < Duration::from_secs(20), "a unidade não terminou");
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(std::fs::read_to_string(&stderr.path).unwrap(), "um valor\num valor\n", "subiu de novo uma vez, com o mesmo ambiente");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn o_ambiente_da_unidade_e_o_do_comando_sem_o_que_e_de_outra_unidade() {
        let mut cmd = Command::new("true");
        cmd.env("AV_TESTE_LAUNCH", "um valor").env("NOTIFY_SOCKET", "/run/x").env("BASH_FUNC_x%%", "() { :; }").env("AV_TESTE_CONTROLE", "a\u{1b}b");
        cmd.env(av_core::adapters::TASK_ENV, "1").env_remove("PATH");
        let env = environment(&cmd);
        assert_eq!(env.get("AV_TESTE_LAUNCH").map(String::as_str), Some("um valor"));
        for gone in ["NOTIFY_SOCKET", "BASH_FUNC_x%%", "AV_TESTE_CONTROLE", av_core::adapters::TASK_ENV, "PATH"] {
            assert!(!env.contains_key(gone), "{gone}");
        }
    }
}
