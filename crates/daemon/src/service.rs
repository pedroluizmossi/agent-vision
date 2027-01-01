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
//!   `SIGKILL`. Vale também para o serviço que já saiu e deixou filhos no grupo: parar os alcança, e subir de
//!   novo os encerra antes. Processo que saiu do grupo de propósito (`setsid`) escapa. No Windows (ConPTY), o processo
//!   entra num Job Object logo depois de aberto (o que ele abrir antes disso escapa); o pedido de parada é
//!   um Ctrl+C escrito no PTY e, depois do prazo, `TerminateJobObject`. Largar a execução (a próxima
//!   partida a substitui) fecha o job e mata o que sobrou nele.
//! - **Cada start é um fluxo novo:** o scrollback começa vazio. Um WebSocket da execução anterior recebe
//!   `exit` quando ela termina; o cliente reconecta para seguir a nova.
//! - Toda mudança de estado chama `Manager::notify_services_changed` (`ServicesChanged` no barramento).
//! - Ao fim de uma preparação, o projeto também recebe um aviso para reler as sugestões de serviço.
//! - `stop_all` roda quando o daemon recebe o sinal de desligar (`crate::serve`).
//! - **Execução da tarefa** (ADR 0037): o mesmo serviço cadastrado sobe também na worktree de uma tarefa isolada
//!   ([`Services::start_for_task`]), ao lado da execução do projeto e das de outras tarefas. Cada execução tem a
//!   própria chave ([`run_id`]): a do projeto é o id do serviço, a da tarefa deriva do par. O que muda de uma para
//!   outra são as marcas de `av_core::service_vars` nos valores do ambiente e na URL de saúde: na tarefa, `{port}`
//!   é uma porta livre que o daemon escolhe e guarda para o par enquanto a worktree existir, e `{data}` é a pasta
//!   `task-<id>` em [`Inner::data_root`]. O comando continua sendo o do cadastro: nada da worktree vira comando.
//!   As marcas valem só nas variáveis do cadastro: o `env_file` é conteúdo do projeto e entra como está. **Serviço
//!   sem nenhuma marca não sobe para uma tarefa**: ele disputaria a porta e os dados da execução do projeto.
//!   A execução da tarefa para, e a pasta de dados dela some, quando a tarefa é encerrada ou apagada ou a worktree
//!   é mesclada ou descartada ([`Services::follow_tasks`]). Há um teto de execuções de tarefas de pé
//!   (`AV_TASK_SERVICES_MAX`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use av_core::process::Tree;
use av_core::service_profiles::{self, LogScanner};
use av_core::service_vars::{self, Var};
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

/// Teto padrão de execuções de tarefas de pé ao mesmo tempo (`AV_TASK_SERVICES_MAX`).
pub const DEFAULT_TASK_MAX: usize = 8;

/// A chave de uma execução ([`ServiceConfig::run_id`]).
pub fn run_id(service: Uuid, task: Option<Uuid>) -> Uuid {
    ServiceConfig::run_id(service, task)
}

/// A tarefa para a qual um serviço sobe, na worktree dela.
#[derive(Debug, Clone)]
pub struct TaskPlace {
    pub task: Uuid,
    /// Os serviços do projeto (nome e id), para a marca `{port.<nome>}`.
    pub siblings: Vec<(String, Uuid)>,
}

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
    /// O serviço cadastrado desta execução.
    service: Uuid,
    /// A tarefa, na execução de uma worktree; `None` é a do projeto.
    task: Option<Uuid>,
    /// A pasta em que ele roda.
    dir: PathBuf,
    /// A porta que o daemon deu pela marca `{port}`: vale enquanto o log não anuncia outra.
    assigned: Option<u16>,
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
            port: (*self.port.lock().unwrap()).or(self.assigned).filter(|_| alive),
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
    vault: std::sync::OnceLock<Arc<crate::vault::Vault>>,
    manager: Manager,
    stop_timeout: Duration,
    health_every: Duration,
    runs: Mutex<HashMap<Uuid, Arc<Run>>>,
    lifecycle: tokio::sync::RwLock<()>,
    /// Última preparação bem-sucedida de cada serviço neste daemon (para `every_start` desligado).
    prepared: Arc<Mutex<HashMap<Uuid, ServicePrepare>>>,
    /// Um start/stop/restart por serviço de cada vez.
    ops: Mutex<HashMap<Uuid, Arc<tokio::sync::Mutex<()>>>>,
    /// Onde ficam as pastas da marca `{data}`: `project-<id>` e `task-<id>`.
    data_root: PathBuf,
    /// Teto de execuções de tarefas de pé.
    task_max: usize,
    /// Uma execução de tarefa sobe de cada vez: o teto é conferido antes de ela entrar em `runs`.
    task_starts: tokio::sync::Mutex<()>,
    /// A porta dada a cada par (tarefa, serviço), até a worktree da tarefa acabar.
    ports: Mutex<HashMap<(Uuid, Uuid), u16>>,
}

/// Um [`Services`] que não o segura: ele guarda um `Manager`, e o que o `Manager` guarda não pode guardá-lo de volta.
#[derive(Clone)]
pub(crate) struct WeakServices(std::sync::Weak<Inner>);

impl WeakServices {
    pub(crate) fn upgrade(&self) -> Option<Services> {
        self.0.upgrade().map(|inner| Services { inner })
    }
}

impl Services {
    pub(crate) fn downgrade(&self) -> WeakServices {
        WeakServices(Arc::downgrade(&self.inner))
    }

    pub(crate) fn set_vault(&self, vault: Arc<crate::vault::Vault>) { self.inner.vault.set(vault).ok(); }
    pub fn new(manager: Manager, stop_timeout: Duration, health_every: Duration) -> Self {
        Services {
            inner: Arc::new(Inner {
                vault: Default::default(),
                manager,
                stop_timeout,
                health_every: health_every.max(Duration::from_millis(100)),
                runs: Mutex::default(),
                lifecycle: tokio::sync::RwLock::default(),
                prepared: Arc::default(),
                ops: Mutex::default(),
                data_root: std::env::temp_dir().join("agent-vision-service-data"),
                task_max: DEFAULT_TASK_MAX,
                task_starts: Default::default(),
                ports: Mutex::default(),
            }),
        }
    }

    /// Onde ficam as pastas de `{data}` e quantas execuções de tarefas cabem de pé. Só antes de compartilhar.
    pub fn with_task_runs(mut self, data_root: Option<PathBuf>, task_max: usize) -> Self {
        let inner = Arc::get_mut(&mut self.inner).expect("configure os serviços antes de compartilhar");
        if let Some(root) = data_root {
            inner.data_root = root;
        }
        inner.task_max = task_max.max(1);
        self
    }

    /// A pasta de `{data}` do projeto ou da tarefa. Não cria.
    fn data_dir(&self, project: Uuid, task: Option<Uuid>) -> PathBuf {
        match task {
            Some(task) => self.inner.data_root.join(format!("task-{task}")),
            None => self.inner.data_root.join(format!("project-{project}")),
        }
    }

    /// A porta do par (tarefa, serviço): a já dada, ou uma livre agora.
    fn port_for(&self, task: Uuid, service: Uuid) -> Result<u16, String> {
        let mut ports = self.inner.ports.lock().unwrap();
        if let Some(port) = ports.get(&(task, service)) {
            return Ok(*port);
        }
        for _ in 0..20 {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("não deu para achar uma porta livre: {e}"))?;
            let port = listener.local_addr().map_err(|e| e.to_string())?.port();
            if !ports.values().any(|taken| *taken == port) {
                ports.insert((task, service), port);
                return Ok(port);
            }
        }
        Err("não deu para achar uma porta livre".into())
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

    /// Algum serviço com processo roda em `dir` ou abaixo.
    pub(crate) fn runs_in(&self, dir: &str) -> bool {
        self.inner.runs.lock().unwrap().values().any(|run| !run.finished() && av_core::paths::is_within(&run.dir.display().to_string(), dir))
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
        self.start_locked(config, project_dir, Mode::Full, by, None).await
    }

    /// Roda o serviço para a tarefa: `root` é a pasta do projeto dentro da worktree dela. `by` como em
    /// [`Self::start`].
    pub async fn start_for_task(&self, config: &ServiceConfig, root: &Path, place: &TaskPlace, by: Option<Uuid>) -> Result<ServiceState, ServiceError> {
        let lock = self.op_lock(run_id(config.id, Some(place.task)));
        let _guard = lock.lock().await;
        self.start_locked(config, root, Mode::Full, by, Some(place)).await
    }

    /// Para (se roda) e sobe de novo a execução da tarefa.
    pub async fn restart_for_task(&self, config: &ServiceConfig, root: &Path, place: &TaskPlace, by: Option<Uuid>) -> Result<ServiceState, ServiceError> {
        let key = run_id(config.id, Some(place.task));
        let lock = self.op_lock(key);
        let _guard = lock.lock().await;
        self.stop_for_replacement(key).await?;
        self.start_locked(config, root, Mode::Full, by, Some(place)).await
    }

    /// Roda só a preparação (termina em `exited` com o código dela). Recusa se já houver processo ou
    /// se o serviço não tiver preparação.
    pub async fn prepare(&self, config: &ServiceConfig, project_dir: &Path) -> Result<ServiceState, ServiceError> {
        let lock = self.op_lock(config.id);
        let _guard = lock.lock().await;
        self.start_locked(config, project_dir, Mode::PrepareOnly, None, None).await
    }

    /// Para (se roda) e sobe de novo, com scrollback novo. `by` como em [`Self::start`].
    pub async fn restart(&self, config: &ServiceConfig, project_dir: &Path, by: Option<Uuid>) -> Result<ServiceState, ServiceError> {
        let lock = self.op_lock(config.id);
        let _guard = lock.lock().await;
        self.stop_for_replacement(config.id).await?;
        self.start_locked(config, project_dir, Mode::Full, by, None).await
    }

    /// As últimas `lines` linhas da saída da execução atual (ou da última), sem as sequências do terminal. `None`:
    /// o serviço não rodou desde que o daemon subiu.
    pub fn tail(&self, id: Uuid, lines: usize) -> Option<String> {
        let all = service_profiles::plain_lines(&self.pty(id)?.scrollback());
        Some(all[all.len().saturating_sub(lines)..].join("\n"))
    }

    /// Para os serviços que a tarefa `task` subiu e que o usuário não assumiu depois (ADR 0032). Devolve os ids.
    pub async fn stop_started_by(&self, task: Uuid) -> Vec<Uuid> {
        let ids: Vec<Uuid> = {
            let runs = self.inner.runs.lock().unwrap();
            runs.iter().filter(|(_, run)| run.started_by == Some(task) && run.task.is_none() && !run.finished()).map(|(id, _)| *id).collect()
        };
        for id in &ids {
            self.stop(*id).await;
        }
        ids
    }

    /// Para as execuções da tarefa `task` (as da worktree dela) e solta as portas e a pasta de dados dela. Devolve
    /// os ids dos serviços parados.
    pub async fn stop_task_runs(&self, task: Uuid) -> Vec<Uuid> {
        let found: Vec<(Uuid, Uuid, bool)> = {
            let runs = self.inner.runs.lock().unwrap();
            runs.iter().filter(|(_, run)| run.task == Some(task)).map(|(key, run)| (*key, run.service, !run.finished())).collect()
        };
        let mut stopped = Vec::new();
        for (key, service, alive) in found {
            self.stop(key).await;
            self.forget_run(key);
            if alive {
                stopped.push(service);
            }
        }
        self.inner.ports.lock().unwrap().retain(|(owner, _), _| *owner != task);
        let dir = self.data_dir(Uuid::nil(), Some(task));
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(e) = std::fs::remove_dir_all(&dir)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!("pasta de dados dos serviços da tarefa {task} não saiu: {e}");
            }
        })
        .await;
        stopped
    }

    fn forget_run(&self, key: Uuid) {
        self.inner.runs.lock().unwrap().remove(&key);
        self.inner.prepared.lock().unwrap().remove(&key);
        self.inner.ops.lock().unwrap().remove(&key);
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
        let keys: Vec<Uuid> = {
            let runs = self.inner.runs.lock().unwrap();
            runs.iter().filter(|(_, run)| run.service == id).map(|(key, _)| *key).collect()
        };
        for key in keys.into_iter().chain([id]) {
            self.forget_run(key);
        }
        self.inner.ports.lock().unwrap().retain(|(_, service), _| *service != id);
    }

    /// A exclusão só pode esquecer o processo depois de o PTY e o grupo encerrarem.
    pub async fn stop_for_delete(&self, id: Uuid) -> Result<(), ServiceError> {
        // As execuções das tarefas vão junto: a configuração some para todas.
        let keys: Vec<Uuid> = {
            let runs = self.inner.runs.lock().unwrap();
            runs.iter().filter(|(key, run)| run.service == id && **key != id).map(|(key, _)| *key).collect()
        };
        for key in keys {
            let lock = self.op_lock(key);
            let _guard = lock.lock().await;
            self.stop_for_replacement(key).await?;
        }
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
                // (tarefa, encerrada): a encerrada perde também o que subiu na pasta do projeto; a que só ficou sem
                // worktree perde as execuções da worktree.
                let ended: Vec<(Uuid, bool)> = match bus.recv().await {
                    Ok(BusMessage::TaskUpdated(task)) if task.closed_at.is_some() => vec![(task.id, true)],
                    Ok(BusMessage::TaskUpdated(task)) if !worktree_open(&task) && services.has_task_runs(task.id) => vec![(task.id, false)],
                    Ok(BusMessage::TaskDeleted(id)) => vec![(id, true)],
                    Ok(_) => continue,
                    Err(RecvError::Lagged(_)) => services.owners_gone().await,
                    Err(RecvError::Closed) => return,
                };
                for (task, closed) in ended {
                    services.stop_for_task(task, closed).await;
                }
            }
        })
    }

    /// A tarefa tem execução (ou porta guardada) na worktree dela.
    fn has_task_runs(&self, task: Uuid) -> bool {
        self.inner.runs.lock().unwrap().values().any(|r| r.task == Some(task))
            || self.inner.ports.lock().unwrap().keys().any(|(owner, _)| *owner == task)
    }

    /// As tarefas com serviço de pé que já foram encerradas ou apagadas, ou que ficaram sem worktree.
    async fn owners_gone(&self) -> Vec<(Uuid, bool)> {
        let owners: Vec<Uuid> = {
            let runs = self.inner.runs.lock().unwrap();
            let mut owners: Vec<Uuid> = runs.values().filter(|r| !r.finished()).filter_map(|r| r.started_by).collect();
            owners.extend(runs.values().filter_map(|r| r.task));
            owners.extend(self.inner.ports.lock().unwrap().keys().map(|(task, _)| *task));
            owners.sort();
            owners.dedup();
            owners
        };
        let manager = self.inner.manager.clone();
        tokio::task::spawn_blocking(move || {
            owners
                .into_iter()
                .filter_map(|id| match manager.get_task(id) {
                    Err(_) => Some((id, true)),
                    Ok(task) if task.closed_at.is_some() => Some((id, true)),
                    Ok(task) if !worktree_open(&task) => Some((id, false)),
                    Ok(_) => None,
                })
                .collect()
        })
        .await
        .unwrap_or_default()
    }

    /// Apaga as pastas `task-<id>` de tarefas que não existem mais ou ficaram sem worktree (sobras de um daemon
    /// anterior, que não viu o fim delas).
    pub fn sweep_task_data(&self) -> tokio::task::JoinHandle<()> {
        let (root, manager) = (self.inner.data_root.clone(), self.inner.manager.clone());
        tokio::task::spawn_blocking(move || {
            let Ok(entries) = std::fs::read_dir(&root) else { return };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(task) = name.to_str().and_then(|n| n.strip_prefix("task-")).and_then(|id| id.parse::<Uuid>().ok()) else { continue };
                let gone = match manager.get_task(task) {
                    Ok(task) => task.closed_at.is_some() || !worktree_open(&task),
                    Err(av_core::ManagerError::NotFound(_)) => true,
                    Err(_) => false,
                };
                if gone && let Err(e) = std::fs::remove_dir_all(entry.path()) {
                    tracing::warn!("pasta de dados dos serviços da tarefa {task} não saiu: {e}");
                }
            }
        })
    }

    async fn stop_for_task(&self, task: Uuid, closed: bool) {
        let stopped = {
            let _guard = self.lifecycle().read().await;
            let mut stopped = if closed { self.stop_started_by(task).await } else { Vec::new() };
            stopped.extend(self.stop_task_runs(task).await);
            stopped
        };
        if stopped.is_empty() {
            return;
        }
        let manager = self.inner.manager.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let names: Vec<String> =
                stopped.iter().filter_map(|id| manager.service(*id).ok()).map(|c| c.input.name).collect();
            tracing::info!(%task, "serviços parados com a tarefa que os subiu: {}", names.join(", "));
            let text = if closed {
                format!("serviço parado com o fim da conversa que o subiu: {}", names.join(", "))
            } else {
                format!("serviço da worktree parado com o fim dela: {}", names.join(", "))
            };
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

    async fn start_locked(&self, config: &ServiceConfig, project_dir: &Path, mode: Mode, by: Option<Uuid>, place: Option<&TaskPlace>) -> Result<ServiceState, ServiceError> {
        let task = place.map(|p| p.task);
        // A chave da execução: daqui em diante é ela que guarda o processo, a preparação feita e o rótulo do PTY.
        let key = run_id(config.id, task);
        if self.run(key).is_some_and(|run| !run.finished()) {
            return Err(ServiceError::Conflict(format!("o serviço {} já está rodando", config.input.name)));
        }
        // A execução anterior saiu e deixou processos no grupo dela: a nova não sobe ao lado deles.
        if self.run(key).is_some_and(|run| group_alive(&run)) && !self.stop_locked(key).await {
            return Err(ServiceError::Conflict(format!("o que o serviço {} deixou rodando não parou", config.input.name)));
        }
        let _slot = match task {
            Some(_) => Some(self.inner.task_starts.lock().await),
            None => None,
        };
        if task.is_some() {
            let up = self.inner.runs.lock().unwrap().values().filter(|r| r.task.is_some() && !r.finished()).count();
            if up >= self.inner.task_max {
                return Err(ServiceError::Conflict(format!(
                    "já há {up} serviços de tarefas de pé (o teto é {}, AV_TASK_SERVICES_MAX): pare um antes de subir outro",
                    self.inner.task_max
                )));
            }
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
                if prepare.every_start || self.inner.prepared.lock().unwrap().get(&key) != Some(prepare) =>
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
        let mut protected = Vec::new();
        let mut env = Vec::new();
        if let Some(file) = &config.input.env_file {
            let path = inside_project(project_dir, file)?;
            let text = tokio::task::spawn_blocking(move || read_env_file(&path))
                .await
                .map_err(|_| ServiceError::Invalid(format!("a leitura de {file} foi interrompida")))?
                .map_err(|e| ServiceError::Invalid(format!("não deu para ler {file}: {e}")))?;
            env = parse_env_file(&text).map_err(ServiceError::Invalid)?;
        }
        // Sem marca nenhuma, a execução da tarefa usaria a porta e os dados da execução do projeto.
        if task.is_some() {
            let marked = config.input.env.iter().any(|(_, value)| service_vars::has_vars(value))
                || config.input.health_url.as_deref().is_some_and(service_vars::has_vars);
            if !marked {
                return Err(ServiceError::Invalid(format!(
                    "o serviço {} não tem marcas no cadastro: na worktree ele disputaria a porta e os dados da pasta do \
                     projeto. Para rodar também nas tarefas, o usuário põe a porta numa variável com {{port:<número>}} e \
                     os dados em {{data}}",
                    config.input.name
                )));
            }
        }

        // As marcas (`av_core::service_vars`): na pasta do projeto, a porta escrita na marca; na tarefa, uma livre.
        let data = self.data_dir(config.project_id, task);
        let data_text = data.to_string_lossy().into_owned();
        let (mut assigned, mut uses_data) = (None, false);
        let mut resolve = |var: Var<'_>| -> Result<String, String> {
            match (var, place) {
                (Var::Data, _) => {
                    uses_data = true;
                    Ok(data_text.clone())
                }
                (Var::Port { service: None, .. }, Some(place)) => {
                    let port = self.port_for(place.task, config.id)?;
                    assigned = Some(port);
                    Ok(port.to_string())
                }
                (Var::Port { service: Some(name), .. }, Some(place)) => {
                    let other = place.siblings.iter().find(|(sibling, _)| sibling.eq_ignore_ascii_case(name));
                    let (_, id) = other.ok_or_else(|| format!("a marca {{port.{name}}} cita um serviço que o projeto não tem"))?;
                    Ok(self.port_for(place.task, *id)?.to_string())
                }
                (Var::Port { service, default: Some(port) }, None) => {
                    // A porta deste serviço, escrita no cadastro: aparece no estado mesmo sem o log a anunciar.
                    if service.is_none() {
                        assigned = Some(port);
                    }
                    Ok(port.to_string())
                }
                (var @ Var::Port { default: None, .. }, None) => {
                    Err(format!("a marca {} não diz a porta na pasta do projeto: escreva a porta depois de `:`", render(&var)))
                }
            }
        };
        // Só nas variáveis do cadastro: o arquivo de variáveis é conteúdo do projeto e entra como está.
        for (name, value) in &config.input.env {
            let value = service_vars::expand(value, &mut resolve).map_err(|e| ServiceError::Invalid(format!("variável {name}: {e}")))?;
            env.push((name.clone(), value));
        }
        if let Some(bindings) = &config.input.vault_env {
            if task.is_some() || by.is_some() {
                return Err(ServiceError::Invalid("serviço com credencial do cofre só pode ser iniciado pelo usuário na pasta do projeto".into()));
            }
            let vault = self.inner.vault.get().ok_or_else(|| ServiceError::Invalid("cofre indisponível".into()))?.clone();
            let bindings = bindings.clone();
            let values = tokio::task::spawn_blocking(move || {
                bindings.into_iter().map(|(key, name)| vault.get(&name).map(|secret| (key, secret)))
                    .collect::<Result<Vec<_>, _>>()
            }).await.map_err(|_| ServiceError::Invalid("leitura do cofre interrompida".into()))?
                .map_err(|e| ServiceError::Invalid(e.to_string()))?;
            for (key, secret) in values {
                env.push((key, secret.expose().to_owned()));
                protected.push(secret);
            }
        }
        let health_url = match config.input.health_url.as_deref().filter(|_| mode == Mode::Full) {
            Some(url) => Some(service_vars::expand(url, &mut resolve).map_err(|e| ServiceError::Invalid(format!("endereço de saúde: {e}")))?),
            None => None,
        };
        if uses_data {
            std::fs::create_dir_all(&data).map_err(|e| ServiceError::Invalid(format!("não deu para criar a pasta de dados do serviço: {e}")))?;
        }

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
        crate::terminal::pty_restored_env(&mut cmd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        for (key, value) in env {
            cmd.env(key, value);
        }

        let phase = Arc::new(Mutex::new(if prepare.is_some() { Phase::Preparing } else { Phase::Starting }));
        // A marca pode ter anunciado o fim antes da saída. Falha ou interrupção também pode deixar arquivos.
        let preparing = Arc::new(AtomicBool::new(prepare.is_some()));
        let project_id = config.project_id;
        let service_id = config.id;
        let on_exit = {
            let phase = phase.clone();
            let preparing = preparing.clone();
            let manager = self.inner.manager.clone();
            let prepared = self.inner.prepared.clone();
            let done = prepare.clone().filter(|_| mode == Mode::PrepareOnly).map(|p| (key, p));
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
                // As transições (para plugins e bots) são as do serviço do projeto; a execução de uma tarefa não as dispara.
                if task.is_none() {
                    manager.service_transition(project_id, service_id, if stopped { "stopped" } else { "exited" }, Some(code));
                }
                // Quem pediu `service_watch` espera pela execução (a do projeto ou a da tarefa); preparar à parte não é queda.
                if !stopped && mode == Mode::Full {
                    manager.service_fell(key, code);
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
            let (phase, prepared, id) = (phase.clone(), self.inner.prepared.clone(), key);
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
        let label = format!("svc-{key}");
        let pty = tokio::task::spawn_blocking(move || Pty::spawn_observed(cmd, COLS, ROWS, &label, on_exit, Some(observe), protected))
            .await
            .map_err(|e| anyhow::anyhow!("falha ao abrir o serviço: {e}"))??;
        let tree = pty.pid().and_then(|pid| {
            Tree::adopt(pid).inspect_err(|e| tracing::warn!("serviço {}: sem a árvore de processos ({e}); parar alcança só o processo do PTY", config.id)).ok()
        });
        let run = Arc::new(Run { pty, tree, started_at: Utc::now(), started_by: by, phase, port, service: config.id, task, dir: cwd, assigned });
        self.inner.runs.lock().unwrap().insert(key, run.clone());
        let state = run.state();
        if task.is_none() {
            self.inner.manager.service_transition(project_id, service_id, "started", None);
        }

        if let Some(url) = health_url {
            tokio::spawn(watch_health(project_id, service_id, run.clone(), url, self.inner.health_every, self.inner.manager.clone()));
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
            if !matches!(*phase, Phase::Stopped(_) | Phase::Exited(_)) {
                *phase = Phase::Stopping;
            } else if !group_alive(&run) {
                return true;
            }
            // Já saiu e deixou processos no grupo: eles param, e o estado continua o de quem saiu.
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

/// A marca de porta como o usuário a escreveu, para a mensagem de erro.
fn render(var: &Var<'_>) -> String {
    match var {
        Var::Data => "{data}".into(),
        Var::Port { service, default } => {
            let name = service.map(|n| format!(".{n}")).unwrap_or_default();
            let port = default.map(|p| format!(":{p}")).unwrap_or_default();
            format!("{{port{name}{port}}}")
        }
    }
}

/// A tarefa ainda tem a worktree própria de pé.
pub(crate) fn worktree_open(task: &av_core::Task) -> bool {
    task.worktree.as_ref().is_some_and(|wt| wt.state == av_core::WorktreeState::Active)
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
async fn watch_health(project: Uuid, service: Uuid, run: Arc<Run>, url: String, every: Duration, manager: Manager) {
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
            if run.task.is_none() {
                manager.service_transition(project, service, if healthy { "ready" } else { "unhealthy" }, None);
            }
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
        // Pelo PTY, que sabe se o número do grupo ainda é o deste serviço.
        #[cfg(unix)]
        Some(_) => run.pty.signal_group(force),
        #[cfg(windows)]
        Some(tree) if force => tree.kill(),
        #[cfg(windows)]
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
    #[cfg(unix)]
    return run.tree.is_some() && run.pty.group_alive();
    #[cfg(windows)]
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

/// O maior `env_file` lido.
const ENV_FILE_MAX: u64 = 1 << 20;

/// O texto do `env_file`. É conteúdo do projeto, que um agent mexe: só um arquivo comum (uma fila prenderia a leitura) e
/// até [`ENV_FILE_MAX`]. Bloqueia.
fn read_env_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let invalid = |why: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, why.to_owned());
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return Err(invalid("caminho inválido")) };
    let file = av_core::nofollow::Dir::open(dir)?.open_regular(name)?.ok_or_else(|| invalid("não é um arquivo comum"))?;
    let mut text = String::new();
    if file.take(ENV_FILE_MAX + 1).read_to_string(&mut text)? as u64 > ENV_FILE_MAX {
        return Err(invalid("o arquivo é grande demais"));
    }
    Ok(text)
}

/// Lê um `.env` simples: `NOME=valor` por linha, `export ` opcional, linhas em branco e `#` ignoradas,
/// aspas simples ou duplas em volta do valor removidas (sem escapes nem interpolação).
fn parse_env_file(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut vars = Vec::new();
    // O BOM que alguns editores do Windows põem no começo não é parte do primeiro nome.
    for (n, line) in text.strip_prefix('\u{feff}').unwrap_or(text).lines().enumerate() {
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
        assert_eq!(parse_env_file("\u{feff}PORT=3000\r\n").unwrap(), [("PORT".to_owned(), "3000".to_owned())]);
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
    fn chave_da_execucao_da_tarefa_nao_repete_a_do_projeto() {
        let (service, a, b) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(run_id(service, None), service);
        assert_ne!(run_id(service, Some(a)), service);
        assert_ne!(run_id(service, Some(a)), run_id(service, Some(b)));
        assert_eq!(run_id(service, Some(a)), run_id(service, Some(a)));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cofre_servico_recebe_valor_mas_pty_mascara() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap();
        let services = Services::new(manager, Duration::from_secs(1), Duration::from_secs(1));
        let vault = Arc::new(crate::vault::Vault::system(dir.path()));
        vault.set("jira", "exemplo-oculto").unwrap();
        services.set_vault(vault);
        let config = ServiceConfig {
            id: Uuid::new_v4(),
            project_id: Uuid::new_v4(),
            input: av_core::ServiceInput {
                name: "API".into(),
                command: "echo recebido=$CHAVE".into(),
                vault_env: Some([("CHAVE".into(), "jira".into())].into()),
                ..Default::default()
            },
            created_at: Utc::now(), updated_at: Utc::now(),
        };
        assert!(services.start(&config, dir.path(), Some(Uuid::new_v4())).await.is_err());
        services.start(&config, dir.path(), None).await.unwrap();
        for _ in 0..100 {
            let log = services.tail(config.id, 10).unwrap_or_default();
            assert!(!log.contains("exemplo-oculto"));
            if log.contains("recebido=***") { return; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("serviço não recebeu a credencial");
    }

    // O comando do serviço é sh POSIX.
    #[cfg(unix)]
    #[tokio::test]
    async fn servico_sobe_para_a_tarefa_ao_lado_do_projeto_com_porta_e_dados_proprios() {
        let dirs = tempfile::tempdir().unwrap();
        let (project_dir, worktree, data) = (dirs.path().join("projeto"), dirs.path().join("av-1"), dirs.path().join("dados"));
        std::fs::create_dir_all(&project_dir).unwrap();
        std::fs::create_dir_all(&worktree).unwrap();
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap();
        let services = Services::new(manager, Duration::from_secs(1), Duration::from_secs(1)).with_task_runs(Some(data.clone()), 1);
        let now = Utc::now();
        let (web, project) = (Uuid::new_v4(), Uuid::new_v4());
        let config = ServiceConfig {
            id: Uuid::new_v4(),
            project_id: project,
            input: av_core::ServiceInput {
                name: "API".into(),
                command: "echo \"p=$PORT o=$OTHER d=$DATA em=$(basename \"$PWD\")\"; sleep 30".into(),
                env: [("PORT", "{port:1111}"), ("OTHER", "{port.web:2222}"), ("DATA", "{data}/x.db")].map(|(k, v)| (k.to_owned(), v.to_owned())).into(),
                ..Default::default()
            },
            created_at: now,
            updated_at: now,
        };
        let log = |key: Uuid, text: &'static str| {
            let services = services.clone();
            async move {
                for _ in 0..100 {
                    if let Some(log) = services.tail(key, 50).filter(|log| log.contains(text)) {
                        return log;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                panic!("o log não chegou a {text}");
            }
        };

        // Na pasta do projeto valem as portas escritas nas marcas.
        services.start(&config, &project_dir, None).await.unwrap();
        let out = log(config.id, "em=projeto").await;
        assert!(out.contains("p=1111 o=2222"), "{out}");
        assert_eq!(services.state(config.id).port, Some(1111), "a porta do cadastro aparece no estado");
        assert!(out.contains(&format!("d={}/x.db", data.join(format!("project-{project}")).display())), "{out}");

        // Para a tarefa, o daemon dá as portas e a pasta de dados, e a execução do projeto continua de pé.
        let task = Uuid::new_v4();
        let place = TaskPlace { task, siblings: vec![("Web".into(), web), ("API".into(), config.id)] };
        let state = services.start_for_task(&config, &worktree, &place, None).await.unwrap();
        let key = run_id(config.id, Some(task));
        let port = state.port.expect("a porta dada aparece no estado");
        let other = services.port_for(task, web).unwrap();
        assert!(port != 1111 && other != 2222 && port != other);
        let out = log(key, "em=av-1").await;
        assert!(out.contains(&format!("p={port} o={other}")), "{out}");
        let task_data = data.join(format!("task-{task}"));
        assert!(out.contains(&format!("d={}/x.db", task_data.display())) && task_data.is_dir(), "{out}");
        assert!(services.state(config.id).alive() && services.state(key).alive());
        // Reiniciar mantém a porta do par.
        assert_eq!(services.restart_for_task(&config, &worktree, &place, None).await.unwrap().port, Some(port));

        // O teto é das execuções de tarefas.
        let another = TaskPlace { task: Uuid::new_v4(), siblings: place.siblings.clone() };
        let refused = services.start_for_task(&config, &worktree, &another, None).await.unwrap_err();
        assert!(matches!(&refused, ServiceError::Conflict(msg) if msg.contains("AV_TASK_SERVICES_MAX")), "{refused}");

        // Fim da worktree: a execução da tarefa para, a pasta de dados some e a do projeto segue.
        assert_eq!(services.stop_task_runs(task).await, vec![config.id]);
        assert!(!services.state(key).alive() && !task_data.exists() && !services.has_task_runs(task));
        assert!(services.state(config.id).alive());
        services.stop_all().await;

        // Marca sem porta não sobe na pasta do projeto, e serviço citado precisa existir.
        let mut bare = config.clone();
        bare.id = Uuid::new_v4();
        bare.input.env = [("PORT".to_owned(), "{port}".to_owned())].into();
        let refused = services.start(&bare, &project_dir, None).await.unwrap_err();
        assert!(matches!(&refused, ServiceError::Invalid(msg) if msg.contains("PORT") && msg.contains("{port}")), "{refused}");
        bare.input.env = [("X".to_owned(), "{port.fila}".to_owned())].into();
        let refused = services.start_for_task(&bare, &worktree, &place, None).await.unwrap_err();
        assert!(matches!(&refused, ServiceError::Invalid(msg) if msg.contains("{port.fila}")), "{refused}");

        // Sem marca nenhuma, o serviço não sobe para a tarefa: disputaria a porta e os dados do projeto.
        bare.input.env = [("PORT".to_owned(), "8080".to_owned())].into();
        let refused = services.start_for_task(&bare, &worktree, &place, None).await.unwrap_err();
        assert!(matches!(&refused, ServiceError::Invalid(msg) if msg.contains("não tem marcas")), "{refused}");

        // O arquivo de variáveis é conteúdo do projeto: o que parece marca ali entra como está.
        std::fs::write(project_dir.join(".env"), "TPL=a{port}b{data}\n").unwrap();
        bare.input.env_file = Some(".env".into());
        bare.input.command = "echo \"t=$TPL p=$PORT\"; sleep 30".into();
        services.start(&bare, &project_dir, None).await.unwrap();
        let out = log(bare.id, "t=").await;
        assert!(out.contains("t=a{port}b{data} p=8080"), "{out}");
        services.stop_all().await;
    }

    // O comando do serviço é sh POSIX.
    #[cfg(unix)]
    #[tokio::test]
    async fn teto_de_servicos_de_tarefas_vale_para_pedidos_ao_mesmo_tempo() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap();
        let services = Services::new(manager, Duration::from_secs(1), Duration::from_secs(1)).with_task_runs(Some(dir.path().join("dados")), 1);
        let service = |name: &str| ServiceConfig {
            id: Uuid::new_v4(),
            project_id: Uuid::new_v4(),
            input: av_core::ServiceInput {
                name: name.into(),
                command: "sleep 30".into(),
                env: [("PORT".to_owned(), "{port:1111}".to_owned())].into(),
                ..Default::default()
            },
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let (api, web) = (service("API"), service("Web"));
        let place = || TaskPlace { task: Uuid::new_v4(), siblings: Vec::new() };
        let (first, second) = (place(), place());
        let (a, b) = tokio::join!(
            services.start_for_task(&api, dir.path(), &first, None),
            services.start_for_task(&web, dir.path(), &second, None),
        );
        let up = [a, b].into_iter().filter(Result::is_ok).count();
        let root = av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
        assert!(services.runs_in(&root) && !services.runs_in(&format!("{root}/outra")));
        services.stop_all().await;
        assert_eq!(up, 1, "o teto é um serviço de tarefa de pé");
        assert!(!services.runs_in(&root));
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

    #[cfg(unix)]
    fn plain(command: &str) -> ServiceConfig {
        ServiceConfig {
            id: Uuid::new_v4(), project_id: Uuid::new_v4(),
            input: av_core::ServiceInput { name: "API".into(), command: command.into(), ..Default::default() },
            created_at: Utc::now(), updated_at: Utc::now(),
        }
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn env_file_que_nao_e_arquivo_comum_e_recusado_sem_prender_o_daemon() {
        let dir = tempfile::tempdir().unwrap();
        let services = Services::new(Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap(), Duration::from_secs(1), Duration::from_secs(1));
        let mut config = plain("true");
        config.input.env_file = Some(".env".into());
        assert!(std::process::Command::new("mkfifo").arg(dir.path().join(".env")).status().unwrap().success());
        let start = async {
            let _guard = services.lifecycle().read().await;
            services.start(&config, dir.path(), None).await
        };
        // Uma ponta de escrita solta a leitura presa no fim, para o teste não travar ao falhar.
        let result = tokio::time::timeout(Duration::from_secs(3), start).await;
        assert!(result.expect("a leitura do env_file prendeu o daemon").is_err());
        tokio::time::timeout(Duration::from_secs(3), services.stop_all()).await.expect("o desligamento ficou preso");
        std::fs::remove_file(dir.path().join(".env")).unwrap();
        std::fs::write(dir.path().join(".env"), vec![b'#'; 3 << 20]).unwrap();
        assert!(services.start(&config, dir.path(), None).await.unwrap_err().to_string().contains("grande"));
    }

    /// O pid que o comando do serviço grava em `file`.
    #[cfg(unix)]
    async fn pid_in(file: &Path) -> i32 {
        for _ in 0..100 {
            if let Some(pid) = std::fs::read_to_string(file).ok().and_then(|t| t.trim().parse().ok()) {
                return pid;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("o filho não abriu");
    }

    #[cfg(target_os = "linux")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parar_e_reiniciar_alcancam_o_filho_do_servico_que_ja_saiu() {
        let dir = tempfile::tempdir().unwrap();
        let services = Services::new(Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap(), Duration::from_secs(1), Duration::from_secs(1));
        let config = plain("nohup sleep 47 > /dev/null 2>&1 & echo $! > pid.tmp; mv pid.tmp pid; sleep 0.3");
        let alive = |pid: i32| std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "));
        let exited = |services: Services| async move {
            for _ in 0..100 {
                if services.state(config.id).status == ServiceStatus::Exited { return; }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("o serviço não saiu");
        };
        services.start(&config, dir.path(), None).await.unwrap();
        exited(services.clone()).await;
        let first = pid_in(&dir.path().join("pid")).await;
        assert!(alive(first), "o filho segue no grupo do serviço que saiu");
        std::fs::remove_file(dir.path().join("pid")).unwrap();
        // Subir de novo não deixa dois.
        services.start(&config, dir.path(), None).await.unwrap();
        let second = pid_in(&dir.path().join("pid")).await;
        assert!(!alive(first), "a execução anterior ficou ao lado da nova");
        exited(services.clone()).await;
        services.stop(config.id).await;
        assert!(!alive(second), "parar o serviço não alcançou o filho");
    }
}
