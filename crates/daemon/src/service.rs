//! Execução dos serviços (a janela Serviços): o daemon roda o comando de uma [`ServiceConfig`] num
//! PTY ([`Pty`], a mesma peça dos terminais), guarda o log e deixa clientes acompanharem pelo WebSocket.
//!
//! # Regras
//!
//! - As rotas coordenam a leitura da configuração, o início e a exclusão em `lifecycle`.
//! - **No máximo um processo por configuração.** O estado é só da memória: depois de reiniciar o
//!   daemon todo serviço volta `stopped`. A configuração vem do banco (`Manager::service`).
//! - **Estados** ([`ServiceStatus`]): `stopped` (nunca rodou neste daemon, ou o usuário parou),
//!   `preparing` (rodando o comando de preparação), `starting`, `running`, `ready` (processo vivo e saúde respondendo 2xx), `stopping` (sinal enviado,
//!   esperando o grupo sair) e `exited` (saiu sozinho, com `exit_code`). `starting` vira `running`
//!   quando o processo segue vivo depois de [`STARTING_GRACE`]; se sair antes, vai direto para `exited`.
//! - **Saúde:** com `health_url`, uma tarefa consulta o endereço a cada `AV_SERVICE_HEALTH_SECS`
//!   enquanto há processo. 2xx leva `starting`/`running` a `ready`; outra resposta ou falha volta
//!   `ready` para `running`. Só host local: a URL é validada de novo antes de cada consulta
//!   ([`checked_health_url`]), o cliente não segue redirecionamento nem usa proxy, `localhost` resolve
//!   sempre para `127.0.0.1`, o timeout é curto ([`HEALTH_TIMEOUT`]) e o corpo é ignorado. O daemon
//!   nunca vira proxy de requisição para a rede.
//! - **Porta:** o leitor do PTY entrega cada pedaço da saída a um `av_core::service_profiles::LogScanner`
//!   (marcas dos perfis de linguagem, sem ANSI, linhas partidas juntadas). A porta achada fica no
//!   estado (`port`) enquanto há processo e cada mudança avisa o barramento. Os terminais comuns não
//!   têm observador.
//! - **Comando:** texto do shell do daemon (`av_core::shell`: `AV_SHELL`; sem ela, `$SHELL` no Unix e
//!   `pwsh`, `powershell` ou `cmd` no Windows), rodado como esse shell roda um comando carregando o perfil
//!   (PATH, sdkman, fnm...): `<shell> -lc "<comando>"` (POSIX, sempre no Unix) ou
//!   `<powershell> -NoLogo -EncodedCommand <base64>` (PowerShell). O cmd só tem linha crua
//!   (`cmd /s /c "<comando>"`), que o `portable-pty` não monta: vai pelo [`WINDOWS_RUNNER`].
//! - **Preparação** (`prepare`, o "Before launch" do IntelliJ): quando há e precisa rodar (a cada
//!   start com `every_start`; sem ele, enquanto não houver uma preparação bem-sucedida do mesmo comando
//!   e pasta desde que o daemon subiu), o processo do PTY é `/bin/sh -c` [`PREPARE_SCRIPT`]: um roteiro
//!   **fixo**, que recebe o shell, a pasta e os dois comandos como argumentos posicionais (nunca
//!   interpolados no texto do roteiro). Ele roda `$SHELL -lc "<preparação>"` num subshell na pasta da
//!   preparação; se ela falhar, sai com o código dela (o serviço fica `exited` e o principal não roda);
//!   se der certo, escreve a marca [`PREPARED_MARK`] (uma sequência OSC que o terminal ignora) com um
//!   código aleatório da execução e troca a si mesmo (`exec`) por `$SHELL -lc "<comando>"` na pasta do
//!   serviço. O daemon vê a marca na saída e passa de `preparing` para `starting`. Os comandos continuam
//!   sendo texto de shell do próprio usuário, rodados como sem a preparação; o roteiro só os encadeia,
//!   e pastas com espaço ou aspas chegam intactas por serem argumentos. Tudo no mesmo PTY (a saída da
//!   preparação aparece no log), com o mesmo ambiente e no mesmo grupo de processos, então parar
//!   durante a preparação para o serviço inteiro. `prepare` (rota própria) roda só a preparação e
//!   termina em `exited` com o código dela. Ambiente: o do daemon, mais `TERM`/`COLORTERM`, mais o `env_file` e por cima o `env` da
//!   configuração. Como o shell é de login, o perfil do usuário ainda pode sobrescrever uma variável.
//!   Com um shell POSIX no Windows (o `bash` do Git em `AV_SHELL`), o roteiro roda no próprio shell, sem
//!   `/bin/sh`.
//! - **Windows com PowerShell e preparação, ou com o cmd:** o processo do PTY é o PowerShell com o
//!   [`WINDOWS_RUNNER`], um roteiro **fixo** (vai por `-EncodedCommand`). Os dados (o shell, a linha de
//!   argumentos crua de cada passo, as pastas e o código da marca) chegam em JSON na variável [`RUN_ENV`],
//!   que o roteiro apaga antes de abrir os passos; nada do usuário vira texto do roteiro. Ele abre cada passo
//!   como processo filho no mesmo console (o PTY), espera, e faz o que o roteiro POSIX faz: sai com o código
//!   da preparação que falhou, escreve a mesma marca [`PREPARED_MARK`] e roda o principal, saindo com o
//!   código dele. Sem `exec` no Windows, o roteiro fica vivo como pai do principal; parar alcança os dois
//!   (Ctrl+C no console e, depois do prazo, o Job Object).
//! - **Pastas:** `cwd` e `env_file` são resolvidos dentro da pasta do projeto, canonicalizados
//!   (seguindo links) e recusados se escaparem dela.
//! - **Parada pela árvore de processos** (`av_core::process::Tree::adopt`). No Unix, o grupo: o
//!   `portable-pty` chama `setsid` no filho, então o PID do shell é o do grupo; os filhos dele (a JVM do
//!   `mvn spring-boot:run`) ficam no mesmo grupo, já que o shell não é interativo e não cria grupos por
//!   job. `stop` manda `SIGTERM` ao grupo e, se ainda houver processo depois de `AV_SERVICE_STOP_SECS`,
//!   `SIGKILL`. Processo que saiu do grupo de propósito (`setsid`) escapa. No Windows (ConPTY), o processo
//!   entra num Job Object logo depois de aberto (o que ele abrir antes disso escapa); o pedido de parada é
//!   um Ctrl+C escrito no PTY e, depois do prazo, `TerminateJobObject`. Largar a execução (a próxima
//!   partida a substitui) fecha o job e mata o que sobrou nele.
//! - **Cada start é um fluxo novo:** o scrollback começa vazio. Um WebSocket da execução anterior recebe
//!   `exit` quando ela termina; o cliente reconecta para seguir a nova.
//! - Toda mudança de estado chama `Manager::notify_services_changed` (`ServicesChanged` no barramento).
//! - Ao fim de uma preparação, o projeto também recebe um aviso para reler as sugestões de serviço.
//! - `stop_all` roda quando o daemon recebe o sinal de desligar (`crate::serve`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use av_core::process::Tree;
use av_core::service_profiles::{self, LogScanner};
use av_core::shell::{Shell, ShellKind};
use av_core::{Manager, ServiceConfig, ServicePrepare};
use chrono::{DateTime, Utc};
use portable_pty::CommandBuilder;
use serde::Serialize;
use uuid::Uuid;

use crate::terminal::{self, Pty};

/// Quanto o processo precisa seguir vivo para `starting` virar `running`.
pub const STARTING_GRACE: Duration = Duration::from_secs(1);

/// Prazo padrão entre o `SIGTERM` e o `SIGKILL` (`AV_SERVICE_STOP_SECS`).
pub const DEFAULT_STOP_SECS: u64 = 10;

/// Intervalo padrão entre consultas de saúde (`AV_SERVICE_HEALTH_SECS`).
pub const DEFAULT_HEALTH_SECS: u64 = 5;

/// Quanto uma consulta de saúde pode levar.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);

/// Roteiro do processo com preparação (ver as regras no topo). Argumentos: `$1` shell, `$2` pasta da
/// preparação, `$3` comando de preparação, `$4` código da marca, `$5` comando principal (vazio: só
/// prepara).
pub const PREPARE_SCRIPT: &str = r#"shell=$1; dir=$2; prepare=$3; mark=$4; main=$5
(cd -- "$dir" && exec "$shell" -lc "$prepare") || exit $?
[ -n "$main" ] || exit 0
printf ']777;av-prepared;%s' "$mark"
exec "$shell" -lc "$main""#;

/// Começo da marca que o roteiro escreve quando a preparação dá certo (seguido do código e de `BEL`).
pub const PREPARED_MARK: &str = "]777;av-prepared;";

/// Roteiro do Windows (PowerShell, compatível com o 5.1), para o que o shell não roda direto: a preparação
/// no PowerShell e qualquer comando no cmd (ver as regras no topo). Texto fixo: os dados chegam em JSON na
/// variável [`RUN_ENV`], que ele apaga antes de abrir os passos. Cada passo é o shell do daemon com a linha
/// de argumentos crua (`av_core::shell::Shell::command_line`) na pasta dele, no mesmo console (o PTY).
pub const WINDOWS_RUNNER: &str = r#"$ErrorActionPreference = 'Stop'
$run = $env:AV_SERVICE_RUN | ConvertFrom-Json
Remove-Item -LiteralPath Env:AV_SERVICE_RUN
function Invoke-AvStep($step) {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $run.shell
    $info.Arguments = $step.line
    $info.WorkingDirectory = $step.dir
    $info.UseShellExecute = $false
    $process = [System.Diagnostics.Process]::Start($info)
    $process.WaitForExit()
    return $process.ExitCode
}
if ($run.prepare) {
    $code = Invoke-AvStep $run.prepare
    if ($code -ne 0) { exit $code }
    if (-not $run.main) { exit 0 }
    [Console]::Out.Write([string][char]27 + ']777;av-prepared;' + $run.mark + [char]7)
    [Console]::Out.Flush()
}
exit (Invoke-AvStep $run.main)
"#;

/// Variável com os dados do [`WINDOWS_RUNNER`].
pub const RUN_ENV: &str = "AV_SERVICE_RUN";

/// O processo do [`WINDOWS_RUNNER`]: o PowerShell do daemon (com o cmd, o `pwsh`/`powershell` do `PATH`)
/// com o roteiro fixo, e os passos (o comando da preparação na pasta dela e o principal na do serviço) na
/// variável [`RUN_ENV`].
fn windows_runner(shell: &Shell, prepare: Option<(&str, &Path)>, main: Option<&str>, cwd: &Path, mark: &str) -> Result<CommandBuilder, ServiceError> {
    let powershell = match shell.kind {
        ShellKind::PowerShell => Some(shell.program.clone()),
        _ => which::which("pwsh").or_else(|_| which::which("powershell")).ok(),
    };
    let Some(powershell) = powershell else {
        return Err(ServiceError::Invalid("o serviço precisa do PowerShell (pwsh ou powershell) para rodar no Windows com o cmd".into()));
    };
    let step = |command: &str, dir: &Path| serde_json::json!({ "line": shell.command_line(command), "dir": dir });
    let run = serde_json::json!({
        "shell": shell.program,
        "prepare": prepare.map(|(command, dir)| step(command, dir)),
        "main": main.map(|command| step(command, cwd)),
        "mark": mark,
    });
    let mut cmd = CommandBuilder::new(powershell);
    cmd.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand"]);
    cmd.arg(av_core::shell::encode_powershell(WINDOWS_RUNNER));
    cmd.env(RUN_ENV, run.to_string());
    Ok(cmd)
}

/// Tamanho inicial do PTY; o cliente ajusta com `resize` pelo WebSocket.
const COLS: u16 = 160;
const ROWS: u16 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceStatus {
    Stopped,
    Preparing,
    Starting,
    Running,
    Ready,
    Stopping,
    Exited,
}

/// Estado de execução que vai junto da configuração nas respostas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServiceState {
    pub status: ServiceStatus,
    /// Código de saída da última execução (`exited`, ou `stopped` depois de parar). Morte por sinal
    /// aparece como 1 (o `portable-pty` não distingue).
    pub exit_code: Option<i32>,
    /// PID (e grupo de processos) enquanto há processo: `preparing`, `starting`, `running`, `ready` ou
    /// `stopping`.
    pub pid: Option<u32>,
    /// Porta que o serviço anunciou no log (pelos perfis de linguagem), enquanto há processo.
    pub port: Option<u16>,
    /// Início da última execução neste daemon.
    pub started_at: Option<DateTime<Utc>>,
    /// A tarefa que subiu a última execução pelas ferramentas MCP (ADR 0032); `None` se foi o usuário.
    pub started_by: Option<Uuid>,
}

impl ServiceState {
    fn stopped() -> Self {
        ServiceState { status: ServiceStatus::Stopped, exit_code: None, pid: None, port: None, started_at: None, started_by: None }
    }

    /// Há processo: da preparação até o fim da parada.
    pub fn alive(&self) -> bool {
        self.pid.is_some() || matches!(self.status, ServiceStatus::Preparing | ServiceStatus::Starting | ServiceStatus::Stopping)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Preparing,
    Starting,
    Running,
    Ready,
    Stopping,
    Stopped(i32),
    Exited(i32),
}

/// Uma execução: o processo no PTY e a fase dele.
struct Run {
    pty: Arc<Pty>,
    /// A árvore de processos do serviço ([`av_core::process::Tree::adopt`]); sem ela, só o processo do PTY.
    tree: Option<Tree>,
    started_at: DateTime<Utc>,
    started_by: Option<Uuid>,
    phase: Arc<Mutex<Phase>>,
    port: Arc<Mutex<Option<u16>>>,
}

impl Run {
    fn state(&self) -> ServiceState {
        let phase = *self.phase.lock().unwrap();
        let (status, exit_code) = match phase {
            Phase::Preparing => (ServiceStatus::Preparing, None),
            Phase::Starting => (ServiceStatus::Starting, None),
            Phase::Running => (ServiceStatus::Running, None),
            Phase::Ready => (ServiceStatus::Ready, None),
            Phase::Stopping => (ServiceStatus::Stopping, None),
            Phase::Stopped(code) => (ServiceStatus::Stopped, Some(code)),
            Phase::Exited(code) => (ServiceStatus::Exited, Some(code)),
        };
        let alive = exit_code.is_none();
        ServiceState {
            status,
            exit_code,
            pid: self.pty.pid().filter(|_| alive),
            port: (*self.port.lock().unwrap()).filter(|_| alive),
            started_at: Some(self.started_at),
            started_by: self.started_by,
        }
    }

    fn finished(&self) -> bool {
        matches!(*self.phase.lock().unwrap(), Phase::Stopped(_) | Phase::Exited(_))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Conflict(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

#[derive(Clone)]
pub struct Services {
    inner: Arc<Inner>,
}

struct Inner {
    manager: Manager,
    stop_timeout: Duration,
    health_every: Duration,
    runs: Mutex<HashMap<Uuid, Arc<Run>>>,
    lifecycle: tokio::sync::RwLock<()>,
    /// Última preparação bem-sucedida de cada serviço neste daemon (para `every_start` desligado).
    prepared: Arc<Mutex<HashMap<Uuid, ServicePrepare>>>,
    /// Um start/stop/restart por serviço de cada vez.
    ops: Mutex<HashMap<Uuid, Arc<tokio::sync::Mutex<()>>>>,
}

impl Services {
    pub fn new(manager: Manager, stop_timeout: Duration, health_every: Duration) -> Self {
        Services {
            inner: Arc::new(Inner {
                manager,
                stop_timeout,
                health_every: health_every.max(Duration::from_millis(100)),
                runs: Mutex::default(),
                lifecycle: tokio::sync::RwLock::default(),
                prepared: Arc::default(),
                ops: Mutex::default(),
            }),
        }
    }

    pub fn state(&self, id: Uuid) -> ServiceState {
        self.run(id).map_or_else(ServiceState::stopped, |run| run.state())
    }

    /// O PTY da execução atual (ou da última), para o WebSocket.
    pub fn pty(&self, id: Uuid) -> Option<Arc<Pty>> {
        self.run(id).map(|run| run.pty.clone())
    }

    /// Quantos serviços têm processo agora.
    pub fn running(&self) -> usize {
        self.inner.runs.lock().unwrap().values().filter(|r| !r.finished()).count()
    }

    /// `(id, PID)` dos serviços com processo; o PID é também o grupo (para `crate::usage`).
    pub fn processes(&self) -> Vec<(Uuid, u32)> {
        let runs = self.inner.runs.lock().unwrap();
        runs.iter().filter_map(|(id, run)| run.state().pid.map(|pid| (*id, pid))).collect()
    }

    fn run(&self, id: Uuid) -> Option<Arc<Run>> {
        self.inner.runs.lock().unwrap().get(&id).cloned()
    }

    fn op_lock(&self, id: Uuid) -> Arc<tokio::sync::Mutex<()>> {
        self.inner.ops.lock().unwrap().entry(id).or_default().clone()
    }

    /// Roda o serviço na pasta do projeto. Recusa se já houver processo. `by`: a tarefa que pediu pelas ferramentas
    /// MCP (ADR 0032); `None` é o usuário.
    pub async fn start(&self, config: &ServiceConfig, project_dir: &Path, by: Option<Uuid>) -> Result<ServiceState, ServiceError> {
        let lock = self.op_lock(config.id);
        let _guard = lock.lock().await;
        self.start_locked(config, project_dir, Mode::Full, by).await
    }

    /// Roda só a preparação (termina em `exited` com o código dela). Recusa se já houver processo ou
    /// se o serviço não tiver preparação.
    pub async fn prepare(&self, config: &ServiceConfig, project_dir: &Path) -> Result<ServiceState, ServiceError> {
        let lock = self.op_lock(config.id);
        let _guard = lock.lock().await;
        self.start_locked(config, project_dir, Mode::PrepareOnly, None).await
    }

    /// Para (se roda) e sobe de novo, com scrollback novo. `by` como em [`Self::start`].
    pub async fn restart(&self, config: &ServiceConfig, project_dir: &Path, by: Option<Uuid>) -> Result<ServiceState, ServiceError> {
        let lock = self.op_lock(config.id);
        let _guard = lock.lock().await;
        self.stop_for_replacement(config.id).await?;
        self.start_locked(config, project_dir, Mode::Full, by).await
    }

    /// As últimas `lines` linhas da saída da execução atual (ou da última), sem as sequências do terminal. `None`:
    /// o serviço não rodou desde que o daemon subiu.
    pub fn tail(&self, id: Uuid, lines: usize) -> Option<String> {
        let bytes = match self.pty(id)?.attach() {
            terminal::Attach::Running(bytes, _) | terminal::Attach::Exited(bytes, _) => bytes,
        };
        let all = service_profiles::plain_lines(&bytes);
        Some(all[all.len().saturating_sub(lines)..].join("\n"))
    }

    /// Para os serviços que a tarefa `task` subiu e que o usuário não assumiu depois (ADR 0032). Devolve os ids.
    pub async fn stop_started_by(&self, task: Uuid) -> Vec<Uuid> {
        let ids: Vec<Uuid> = {
            let runs = self.inner.runs.lock().unwrap();
            runs.iter().filter(|(_, run)| run.started_by == Some(task) && !run.finished()).map(|(id, _)| *id).collect()
        };
        for id in &ids {
            self.stop(*id).await;
        }
        ids
    }

    /// Para o processo pelo grupo. Sem processo, não faz nada.
    pub async fn stop(&self, id: Uuid) -> ServiceState {
        let lock = self.op_lock(id);
        let _guard = lock.lock().await;
        self.stop_locked(id).await;
        self.state(id)
    }

    pub(crate) fn lifecycle(&self) -> &tokio::sync::RwLock<()> {
        &self.inner.lifecycle
    }

    /// Chamado sob o lock exclusivo, depois de parar e apagar a configuração.
    pub fn forget(&self, id: Uuid) {
        self.inner.runs.lock().unwrap().remove(&id);
        self.inner.prepared.lock().unwrap().remove(&id);
        self.inner.ops.lock().unwrap().remove(&id);
    }

    /// A exclusão só pode esquecer o processo depois de o PTY e o grupo encerrarem.
    pub async fn stop_for_delete(&self, id: Uuid) -> Result<(), ServiceError> {
        let lock = self.op_lock(id);
        let _guard = lock.lock().await;
        self.stop_for_replacement(id).await
    }

    async fn stop_for_replacement(&self, id: Uuid) -> Result<(), ServiceError> {
        if self.stop_locked(id).await {
            Ok(())
        } else {
            Err(ServiceError::Conflict("o grupo de processos do serviço ainda está encerrando".into()))
        }
    }

    /// Segue o barramento e para os serviços de uma tarefa encerrada ou apagada ([`Self::stop_started_by`]). Perdido
    /// um pedaço do barramento, confere cada tarefa que ainda tem serviço de pé.
    pub fn follow_tasks(&self) -> tokio::task::JoinHandle<()> {
        use av_core::BusMessage;
        use tokio::sync::broadcast::error::RecvError;
        let services = self.clone();
        let mut bus = self.inner.manager.subscribe();
        tokio::spawn(async move {
            loop {
                let ended: Vec<Uuid> = match bus.recv().await {
                    Ok(BusMessage::TaskUpdated(task)) if task.closed_at.is_some() => vec![task.id],
                    Ok(BusMessage::TaskDeleted(id)) => vec![id],
                    Ok(_) => continue,
                    Err(RecvError::Lagged(_)) => services.owners_gone().await,
                    Err(RecvError::Closed) => return,
                };
                for task in ended {
                    services.stop_for_task(task).await;
                }
            }
        })
    }

    /// As tarefas com serviço de pé que já foram encerradas ou apagadas.
    async fn owners_gone(&self) -> Vec<Uuid> {
        let owners: Vec<Uuid> = {
            let runs = self.inner.runs.lock().unwrap();
            runs.values().filter(|r| !r.finished()).filter_map(|r| r.started_by).collect()
        };
        let manager = self.inner.manager.clone();
        tokio::task::spawn_blocking(move || {
            owners.into_iter().filter(|id| manager.get_task(*id).map_or(true, |t| t.closed_at.is_some())).collect()
        })
        .await
        .unwrap_or_default()
    }

    async fn stop_for_task(&self, task: Uuid) {
        let stopped = {
            let _guard = self.lifecycle().read().await;
            self.stop_started_by(task).await
        };
        if stopped.is_empty() {
            return;
        }
        let manager = self.inner.manager.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let names: Vec<String> =
                stopped.iter().filter_map(|id| manager.service(*id).ok()).map(|c| c.input.name).collect();
            tracing::info!(%task, "serviços parados com a tarefa que os subiu: {}", names.join(", "));
            let text = format!("serviço parado com o fim da conversa que o subiu: {}", names.join(", "));
            if let Err(e) = manager.notice_idle(task, text) {
                tracing::debug!(%task, "aviso do serviço parado fora do log: {e}");
            }
        })
        .await;
    }

    /// Para todos os serviços (desligamento do daemon).
    pub async fn stop_all(&self) {
        let _guard = self.lifecycle().write().await;
        let ids: Vec<Uuid> = self.inner.runs.lock().unwrap().keys().copied().collect();
        futures_util::future::join_all(ids.into_iter().map(|id| self.stop(id))).await;
    }

    async fn start_locked(&self, config: &ServiceConfig, project_dir: &Path, mode: Mode, by: Option<Uuid>) -> Result<ServiceState, ServiceError> {
        if self.run(config.id).is_some_and(|run| !run.finished()) {
            return Err(ServiceError::Conflict(format!("o serviço {} já está rodando", config.input.name)));
        }
        let cwd = inside_project(project_dir, &config.input.cwd)?;
        if !cwd.is_dir() {
            return Err(ServiceError::Invalid(format!("a pasta do serviço não é uma pasta: {}", config.input.cwd)));
        }
        let prepare = match (mode, &config.input.prepare) {
            (Mode::PrepareOnly, None) => {
                return Err(ServiceError::Invalid(format!("o serviço {} não tem preparação", config.input.name)));
            }
            (Mode::PrepareOnly, Some(prepare)) => Some(prepare.clone()),
            (Mode::Full, Some(prepare))
                if prepare.every_start || self.inner.prepared.lock().unwrap().get(&config.id) != Some(prepare) =>
            {
                Some(prepare.clone())
            }
            (Mode::Full, _) => None,
        };
        let prepare_dir = match &prepare {
            Some(prepare) => {
                let dir = inside_project(project_dir, &prepare.cwd)?;
                if !dir.is_dir() {
                    return Err(ServiceError::Invalid(format!("a pasta da preparação não é uma pasta: {}", prepare.cwd)));
                }
                Some(dir)
            }
            None => None,
        };
        let mut env = Vec::new();
        if let Some(file) = &config.input.env_file {
            let path = inside_project(project_dir, file)?;
            let text = std::fs::read_to_string(&path)
                .map_err(|e| ServiceError::Invalid(format!("não deu para ler {file}: {e}")))?;
            env = parse_env_file(&text).map_err(ServiceError::Invalid)?;
        }
        env.extend(config.input.env.iter().map(|(k, v)| (k.clone(), v.clone())));

        // Código aleatório da marca: a saída do serviço não tem como adivinhá-lo.
        let mark = Uuid::new_v4().simple().to_string();
        let shell = Shell::current();
        let prepare_step = prepare.as_ref().zip(prepare_dir.as_deref());
        let main = (mode == Mode::Full).then_some(config.input.command.as_str());
        let mut cmd = match (shell.kind, prepare_step) {
            (ShellKind::Posix, Some((prepare, dir))) => {
                // No Windows (o `bash` do Git em `AV_SHELL`) não há `/bin/sh`: o próprio shell roda o roteiro.
                let mut cmd = CommandBuilder::new(if cfg!(windows) { shell.program.clone() } else { PathBuf::from("/bin/sh") });
                cmd.arg("-c");
                cmd.arg(PREPARE_SCRIPT);
                cmd.arg("sh");
                cmd.arg(&shell.program);
                cmd.arg(dir);
                cmd.arg(&prepare.command);
                cmd.arg(&mark);
                cmd.arg(main.unwrap_or_default());
                cmd
            }
            (ShellKind::PowerShell, None) | (ShellKind::Posix, None) => {
                let mut cmd = CommandBuilder::new(&shell.program);
                cmd.args(shell.command_argv(&config.input.command).unwrap_or_default());
                cmd
            }
            (_, prepare_step) => windows_runner(shell, prepare_step.map(|(p, dir)| (p.command.as_str(), dir)), main, &cwd, &mark)?,
        };
        cmd.cwd(&cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        for (key, value) in env {
            cmd.env(key, value);
        }

        let phase = Arc::new(Mutex::new(if prepare.is_some() { Phase::Preparing } else { Phase::Starting }));
        // A marca pode ter anunciado o fim antes da saída. Falha ou interrupção também pode deixar arquivos.
        let preparing = Arc::new(AtomicBool::new(prepare.is_some()));
        let project_id = config.project_id;
        let on_exit = {
            let phase = phase.clone();
            let preparing = preparing.clone();
            let manager = self.inner.manager.clone();
            let prepared = self.inner.prepared.clone();
            let done = prepare.clone().filter(|_| mode == Mode::PrepareOnly).map(|p| (config.id, p));
            move |code: i32| {
                let stopped = {
                    let mut phase = phase.lock().unwrap();
                    let stopped = *phase == Phase::Stopping;
                    *phase = if stopped { Phase::Stopped(code) } else { Phase::Exited(code) };
                    stopped
                };
                if let Some((id, prepare)) = done.filter(|_| code == 0 && !stopped) {
                    prepared.lock().unwrap().insert(id, prepare);
                }
                if preparing.swap(false, Ordering::Relaxed) {
                    manager.notify_service_suggestions_changed(project_id);
                }
                manager.notify_services_changed();
            }
        };
        // A porta pelo log: o scanner é barato e roda no leitor do PTY, fora do lock do scrollback.
        let port = Arc::new(Mutex::new(None));
        let observe: terminal::Observer = {
            let port = port.clone();
            let manager = self.inner.manager.clone();
            let mut scanner = LogScanner::new(service_profiles::port_markers());
            // Com preparação e comando principal, a marca do roteiro tira o serviço de `preparing`.
            let mut marker = prepare
                .clone()
                .filter(|_| mode == Mode::Full)
                .map(|p| (MarkWatch::new(format!("{PREPARED_MARK}{mark}\x07").into_bytes()), p));
            let (phase, prepared, id) = (phase.clone(), self.inner.prepared.clone(), config.id);
            Box::new(move |bytes: &[u8]| {
                if let Some((watch, prepare)) = &mut marker
                    && watch.feed(bytes)
                {
                    let moved = {
                        let mut phase = phase.lock().unwrap();
                        let preparing = *phase == Phase::Preparing;
                        if preparing {
                            *phase = Phase::Starting;
                        }
                        preparing
                    };
                    prepared.lock().unwrap().insert(id, prepare.clone());
                    marker = None;
                    if preparing.swap(false, Ordering::Relaxed) {
                        manager.notify_service_suggestions_changed(project_id);
                    }
                    if moved {
                        manager.notify_services_changed();
                    }
                }
                if let Some(found) = scanner.feed(bytes) {
                    let changed = port.lock().unwrap().replace(found) != Some(found);
                    if changed {
                        manager.notify_services_changed();
                    }
                }
            })
        };
        let label = format!("svc-{}", config.id);
        let pty = tokio::task::spawn_blocking(move || Pty::spawn_observed(cmd, COLS, ROWS, &label, on_exit, Some(observe)))
            .await
            .map_err(|e| anyhow::anyhow!("falha ao abrir o serviço: {e}"))??;
        let tree = pty.pid().and_then(|pid| {
            Tree::adopt(pid).inspect_err(|e| tracing::warn!("serviço {}: sem a árvore de processos ({e}); parar alcança só o processo do PTY", config.id)).ok()
        });
        let run = Arc::new(Run { pty, tree, started_at: Utc::now(), started_by: by, phase, port });
        self.inner.runs.lock().unwrap().insert(config.id, run.clone());
        let state = run.state();

        if let Some(url) = config.input.health_url.clone().filter(|_| mode == Mode::Full) {
            tokio::spawn(watch_health(run.clone(), url, self.inner.health_every, self.inner.manager.clone()));
        }

        let manager = self.inner.manager.clone();
        tokio::spawn(async move {
            // A carência de `starting` conta a partir do fim da preparação.
            while *run.phase.lock().unwrap() == Phase::Preparing {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            tokio::time::sleep(STARTING_GRACE).await;
            let promoted = {
                let mut phase = run.phase.lock().unwrap();
                let starting = *phase == Phase::Starting;
                if starting {
                    *phase = Phase::Running;
                }
                starting
            };
            if promoted {
                manager.notify_services_changed();
            }
        });
        self.inner.manager.notify_services_changed();
        Ok(state)
    }

    async fn stop_locked(&self, id: Uuid) -> bool {
        let Some(run) = self.run(id) else { return true };
        {
            let mut phase = run.phase.lock().unwrap();
            if matches!(*phase, Phase::Stopped(_) | Phase::Exited(_)) {
                return true;
            }
            *phase = Phase::Stopping;
        }
        self.inner.manager.notify_services_changed();
        terminate(&run, false);
        let deadline = tokio::time::Instant::now() + self.inner.stop_timeout;
        while !(run.finished() && !group_alive(&run)) {
            if tokio::time::Instant::now() >= deadline {
                tracing::warn!("serviço {id} não parou com o pedido de parada; encerrando à força");
                terminate(&run, true);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // Depois de forçar, espera o fim da árvore e o leitor esvaziar.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !(run.finished() && !group_alive(&run)) {
            if tokio::time::Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Preparação (se precisar) e o comando principal.
    Full,
    /// Só a preparação.
    PrepareOnly,
}

/// Procura uma sequência de bytes na saída, mesmo partida entre leituras do PTY.
struct MarkWatch {
    pattern: Vec<u8>,
    tail: Vec<u8>,
}

impl MarkWatch {
    fn new(pattern: Vec<u8>) -> Self {
        MarkWatch { pattern, tail: Vec::new() }
    }

    fn feed(&mut self, bytes: &[u8]) -> bool {
        self.tail.extend_from_slice(bytes);
        if self.tail.windows(self.pattern.len()).any(|w| w == self.pattern.as_slice()) {
            self.tail.clear();
            return true;
        }
        let keep = self.pattern.len().saturating_sub(1);
        if self.tail.len() > keep {
            self.tail.drain(..self.tail.len() - keep);
        }
        false
    }
}

/// Consulta a saúde enquanto a execução tem processo e move `running` ↔ `ready`.
async fn watch_health(run: Arc<Run>, url: String, every: Duration, manager: Manager) {
    let client = match health_client() {
        Ok(client) => client,
        Err(e) => {
            tracing::warn!("cliente da checagem de saúde: {e:#}");
            return;
        }
    };
    while !run.finished() {
        let phase = *run.phase.lock().unwrap();
        if !matches!(phase, Phase::Starting | Phase::Running | Phase::Ready) {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        }
        let healthy = probe(&client, &url).await;
        let changed = {
            let mut phase = run.phase.lock().unwrap();
            let next = match (*phase, healthy) {
                (Phase::Starting | Phase::Running, true) => Some(Phase::Ready),
                (Phase::Ready, false) => Some(Phase::Running),
                _ => None,
            };
            if let Some(next) = next {
                *phase = next;
            }
            next.is_some()
        };
        if changed {
            manager.notify_services_changed();
        }
        tokio::time::sleep(every).await;
    }
}

/// Cliente só para saúde local: sem redirecionamento, sem proxy e com `localhost` fixo em `127.0.0.1`.
fn health_client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .resolve("localhost", std::net::SocketAddr::from(([127, 0, 0, 1], 0)))
        .timeout(HEALTH_TIMEOUT)
        .connect_timeout(HEALTH_TIMEOUT)
        .build()?)
}

/// A URL de saúde conferida de novo antes de consultar: a regra do core (host local, sem
/// credenciais) e o host já interpretado pelo parser que o cliente usa.
pub(crate) fn checked_health_url(raw: &str) -> Option<reqwest::Url> {
    let raw = service_profiles::local_health_url(raw).ok()?;
    let url = reqwest::Url::parse(&raw).ok()?;
    let local = matches!(url.host_str()?, "localhost" | "127.0.0.1" | "[::1]");
    let ok = local
        && matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none();
    ok.then_some(url)
}

/// 2xx dentro do prazo; o corpo não é lido.
async fn probe(client: &reqwest::Client, raw: &str) -> bool {
    let Some(url) = checked_health_url(raw) else { return false };
    match client.get(url).send().await {
        Ok(response) => response.status().is_success(),
        Err(_) => false,
    }
}

/// Pede para a árvore do serviço sair ou, com `force`, encerra à força. No Unix, `SIGTERM` (ou `SIGKILL`)
/// ao grupo; no Windows, um Ctrl+C escrito no PTY (o ConPTY o entrega aos processos do console) ou
/// `TerminateJobObject`. Sem árvore, só o processo do PTY.
fn terminate(run: &Run, force: bool) {
    match &run.tree {
        Some(tree) if force => tree.kill(),
        Some(tree) => {
            if !tree.ask_to_stop() {
                let _ = run.pty.write(b"\x03");
            }
        }
        None => run.pty.kill(),
    }
}

/// Ainda há processo na árvore?
fn group_alive(run: &Run) -> bool {
    run.tree.as_ref().is_some_and(Tree::alive)
}

/// `rel` dentro da pasta do projeto, canonicalizado; recusa o que escapa dela (inclusive por link).
fn inside_project(project_dir: &Path, rel: &str) -> Result<PathBuf, ServiceError> {
    // Sem a forma estendida do Windows (`\\?\`): a pasta vai para o shell, e o cmd não abre nela.
    let root = av_core::paths::canonicalize(project_dir)
        .map_err(|_| ServiceError::Invalid(format!("a pasta do projeto não existe: {}", project_dir.display())))?;
    let rel = Path::new(rel);
    if rel.is_absolute() {
        return Err(ServiceError::Invalid("o caminho precisa ser relativo ao projeto".into()));
    }
    let path = av_core::paths::canonicalize(root.join(rel))
        .map_err(|_| ServiceError::Invalid(format!("não existe no projeto: {}", rel.display())))?;
    if !path.starts_with(&root) {
        return Err(ServiceError::Invalid(format!("{} fica fora da pasta do projeto", rel.display())));
    }
    Ok(path)
}

/// Lê um `.env` simples: `NOME=valor` por linha, `export ` opcional, linhas em branco e `#` ignoradas,
/// aspas simples ou duplas em volta do valor removidas (sem escapes nem interpolação).
fn parse_env_file(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut vars = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map_or(line, str::trim_start);
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("linha {} do arquivo de ambiente sem `=`", n + 1));
        };
        let key = key.trim();
        let valid = key.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid {
            return Err(format!("linha {} do arquivo de ambiente: nome inválido", n + 1));
        }
        let value = value.trim();
        let unquoted = ['"', '\'']
            .iter()
            .find_map(|q| value.strip_prefix(*q).and_then(|v| v.strip_suffix(*q)))
            .filter(|_| value.len() >= 2)
            .unwrap_or(value);
        vars.push((key.to_owned(), unquoted.to_owned()));
    }
    Ok(vars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arquivo_de_ambiente_simples() {
        let text = "# comentário\n\nA=1\nexport B = \"dois  \"\nC='três'\nD=\"\nE=x=y\n";
        let vars = parse_env_file(text).unwrap();
        let expected = [("A", "1"), ("B", "dois  "), ("C", "três"), ("D", "\""), ("E", "x=y")];
        assert_eq!(vars, expected.map(|(k, v)| (k.to_owned(), v.to_owned())));
        assert!(parse_env_file("SEM_IGUAL").unwrap_err().contains("linha 1"));
        assert!(parse_env_file("\n1A=x").unwrap_err().contains("linha 2"));
    }

    #[test]
    fn marca_da_preparacao_achada_mesmo_partida_entre_leituras() {
        let mut watch = MarkWatch::new(format!("{PREPARED_MARK}abc\x07").into_bytes());
        assert!(!watch.feed(b"log da preparacao\r\n\x1b]777;av-pre"));
        assert!(!watch.feed(b"pared;ab"));
        assert!(watch.feed(b"c\x07principal"));
        // Código errado não conta.
        let mut watch = MarkWatch::new(format!("{PREPARED_MARK}abc\x07").into_bytes());
        assert!(!watch.feed(format!("{PREPARED_MARK}abd\x07").as_bytes()));
    }

    #[test]
    fn saude_conferida_de_novo_antes_de_consultar() {
        assert!(checked_health_url("http://localhost:8080/actuator/health").is_some());
        assert!(checked_health_url("http://127.0.0.1/x").is_some());
        assert!(checked_health_url("https://[::1]:8443/").is_some());
        for bad in ["http://exemplo.com/", "http://127.0.0.2/", "http://a@localhost/", "file:///etc/passwd", "localhost:80"] {
            assert!(checked_health_url(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn caminho_precisa_ficar_dentro_do_projeto() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("projeto");
        std::fs::create_dir_all(project.join("api")).unwrap();
        let root = av_core::paths::canonicalize(&project).unwrap();
        assert_eq!(inside_project(&project, "").unwrap(), root);
        assert_eq!(inside_project(&project, "api").unwrap(), root.join("api"));
        assert!(inside_project(&project, "..").is_err());
        assert!(inside_project(&project, "/tmp").is_err());
        assert!(inside_project(&project, "nao-existe").is_err());
        if av_fake_cli::symlink(dir.path(), &project.join("fora")) {
            assert!(inside_project(&project, "fora").is_err());
        }
    }
}
