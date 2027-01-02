//! Daemon do agent-vision: expõe o [`Manager`] via HTTP (REST) e WebSocket.
//!
//! Ele é o dono dos processos dos agents. A CLI `av` e o app Tauri são só clientes,
//! então fechar a UI não interrompe nada.

mod agent_cli;
mod benchmarks;
mod connections;
mod credentials;
mod bots;
mod chat_commands;
mod editor;
mod files;
/// Subir o daemon como processo próprio, para a CLI e o app.
pub mod autostart;
pub mod launch;
mod mcp;
mod mcp_client;
mod integrations;
pub mod logging;
/// A ligação com outros computadores (ADR 0129).
pub mod machines;
mod packages;
pub(crate) mod plugins;
/// Para quem hospeda o daemon (app e CLI) chamar no começo do `main`.
pub use av_core::memory::limit_allocator;
/// Para quem escreve plugins: o que o `av plugin` usa sem passar pelo daemon (conferir uma pasta...).
pub use plugins::dev as plugin_dev;
pub mod av_cli;
mod project_context;
mod remote_image;
mod routes;
pub(crate) mod sandbox;
mod scheduler;
pub(crate) mod scopes;
mod service;
mod service_assist;
mod assistant_tools;
mod direct_tools;
mod service_tools;
mod stdio_mcp;
mod shell_line;
mod terminal;
mod task_pulls;
pub mod token;
pub mod update;
mod tool_calls;
mod tool_sources;
mod origin;
mod presence;
mod problem_facts;
mod usage;
mod vault;
mod workflow_steps;
mod work_watch;

use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;

use av_core::Manager;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post, put};
use axum::Router;
use tower_http::cors::CorsLayer;

use crate::routes::error;
use crate::service::Services;
use crate::terminal::Terminals;

pub const DEFAULT_ADDR: &str = "127.0.0.1:7317";

/// Origens de navegador aceitas por padrão: dev server do Vite e o webview do Tauri.
const DEFAULT_ORIGINS: &[&str] = &[
    "http://localhost:1420",
    "http://127.0.0.1:1420",
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
];

/// Quem abriu este daemon (ADR 0112). O app encerra e troca só o que ele mesmo abriu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartedBy {
    /// `av daemon`, a CLI em segundo plano ou uma unidade do sistema.
    Cli,
    App,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub addr: SocketAddr,
    pub db_path: PathBuf,
    pub allowed_origins: Vec<String>,
    /// Servidores de onde tokens com escopo e plugins podem clonar (`AV_CLONE_HOSTS`); o mestre clona de qualquer um.
    pub clone_hosts: Vec<String>,
    /// Editor de "Abrir no editor" (`AV_EDITOR`, padrão `code`): programa e argumentos.
    pub editor: Vec<String>,
    /// Intervalo da indexação das sessões locais (`AV_SESSION_SCAN_SECS`, padrão 60; 0 desliga).
    pub session_scan_secs: u64,
    /// Intervalo do laço quente, que relê só as sessões mexidas há pouco (`AV_SESSION_WATCH_SECS`,
    /// padrão 3; 0 desliga).
    pub session_watch_secs: u64,
    /// Prazo entre o `SIGTERM` e o `SIGKILL` ao parar um serviço (`AV_SERVICE_STOP_SECS`, padrão 10).
    pub service_stop_secs: u64,
    /// Intervalo entre consultas de saúde de um serviço com `health_url` (`AV_SERVICE_HEALTH_SECS`,
    /// padrão 5; mínimo 1).
    pub service_health_secs: u64,
    /// Teto de serviços de tarefas (os da worktree delas) de pé ao mesmo tempo (`AV_TASK_SERVICES_MAX`, padrão 8).
    pub task_services_max: usize,
    pub limits: av_core::Limits,
    /// Token mestre da API (ver [`token`]). Vazio: o `serve` lê ou cria o arquivo `token` ao lado do
    /// banco. Nunca aparece em `GET /api/system`.
    pub token: String,
    /// Se `POST /api/shutdown` (`av daemon stop`) pode desligar este daemon. Falso quando ele tem dono:
    /// o daemon embutido no app e o `av daemon --exit-on-eof`, que termina com quem segura a entrada
    /// padrão dele. Desligá-los por fora deixaria o dono (a janela do app, por exemplo) sem daemon.
    pub api_shutdown: bool,
    pub started_by: StartedBy,
    /// Por quanto tempo o valor de uma credencial vinda de comando fica guardado (`AV_CREDENTIAL_TTL_SECS`,
    /// padrão 300).
    pub credential_ttl_secs: u64,
    /// Ociosidade até encerrar o processo de uma conexão stdio (`AV_STDIO_IDLE_SECS`, padrão 600).
    pub stdio_idle_secs: u64,
    /// Intervalo da vigia dos work items (`AV_WORK_WATCH_SECS`, padrão 300, mínimo 60; 0 desliga).
    pub work_watch_secs: u64,
    /// Intervalo da vigia de PRs dos bots (`AV_BOT_PR_WATCH_SECS`, padrão 300, mínimo 60; 0 desliga).
    pub bot_pr_watch_secs: u64,
    /// Intervalo da vigia dos pull requests das tarefas (`AV_TASK_PR_WATCH_SECS`, padrão 120; 0 desliga).
    pub task_pr_watch_secs: u64,
    /// Quantas vezes menos as vigias que só alimentam a tela leem sem ninguém olhando (`AV_IDLE_WATCH_FACTOR`, padrão 5; 1 não muda nada).
    pub idle_watch_factor: u32,
    /// Relógio dos agendamentos (`AV_SCHEDULES`, padrão ligado; `0` desliga).
    pub schedules: bool,
    /// Validade em horas do cache local de benchmarks (`AV_BENCHMARKS_TTL_HOURS`,
    /// padrão 24; 0 marca sempre como desatualizado).
    pub benchmarks_ttl_hours: u64,
    /// Onde as outras máquinas ligam (`AV_MACHINES_ADDR`): uma porta à parte, com TLS. `None`, o padrão: nada escuta.
    pub machines_addr: Option<SocketAddr>,
    /// Quanto a cópia das conversas de outras máquinas pode ocupar, em MB (`AV_REMOTE_CACHE_MB`, padrão 0, sem limite).
    pub remote_cache_mb: u64,
    /// O maior pacote de commits trocado com outra máquina, em MB, nos dois lados (`AV_REMOTE_CODE_MB`, padrão 200; 0 é sem limite).
    pub remote_code_mb: u64,
    #[doc(hidden)]
    pub machines_tuning: machines::Tuning,
    /// As CLIs dos agents. `None`: as do ambiente. Só os testes mudam.
    #[doc(hidden)]
    pub binaries: Option<std::collections::HashMap<av_core::AgentKind, PathBuf>>,
}

/// Intervalo padrão da indexação das sessões locais.
const DEFAULT_SESSION_SCAN_SECS: u64 = 60;

/// Intervalo padrão do laço quente das sessões locais.
const DEFAULT_SESSION_WATCH_SECS: u64 = 3;

impl Config {
    /// Lê as variáveis de ambiente do daemon e os limites do Manager.
    pub fn from_env() -> anyhow::Result<Self> {
        let addr = std::env::var("AV_ADDR")
            .unwrap_or_else(|_| DEFAULT_ADDR.into())
            .parse()?;
        let db_path = token::client_db_path();
        let mut allowed_origins: Vec<String> =
            DEFAULT_ORIGINS.iter().map(|s| s.to_string()).collect();
        if let Ok(extra) = std::env::var("AV_ALLOWED_ORIGINS") {
            allowed_origins.extend(
                extra
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            );
        }
        Ok(Self {
            addr,
            db_path,
            allowed_origins,
            clone_hosts: std::env::var("AV_CLONE_HOSTS")
                .unwrap_or_default()
                .split(',')
                .map(|host| host.trim().to_ascii_lowercase())
                .filter(|host| !host.is_empty())
                .collect(),
            editor: editor::editor_command(std::env::var("AV_EDITOR").ok()),
            session_scan_secs: std::env::var("AV_SESSION_SCAN_SECS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(DEFAULT_SESSION_SCAN_SECS),
            session_watch_secs: std::env::var("AV_SESSION_WATCH_SECS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(DEFAULT_SESSION_WATCH_SECS),
            service_stop_secs: std::env::var("AV_SERVICE_STOP_SECS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(service::DEFAULT_STOP_SECS),
            service_health_secs: std::env::var("AV_SERVICE_HEALTH_SECS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .filter(|secs| *secs > 0)
                .unwrap_or(service::DEFAULT_HEALTH_SECS),
            task_services_max: std::env::var("AV_TASK_SERVICES_MAX")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .filter(|max| *max > 0)
                .unwrap_or(service::DEFAULT_TASK_MAX),
            limits: av_core::Limits::from_env(),
            token: String::new(),
            api_shutdown: true,
            started_by: StartedBy::Cli,
            credential_ttl_secs: std::env::var("AV_CREDENTIAL_TTL_SECS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(credentials::DEFAULT_TTL_SECS),
            stdio_idle_secs: std::env::var("AV_STDIO_IDLE_SECS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .filter(|secs| *secs > 0)
                .unwrap_or(stdio_mcp::DEFAULT_IDLE_SECS),
            work_watch_secs: work_watch::interval_from(std::env::var("AV_WORK_WATCH_SECS").ok().as_deref()),
            bot_pr_watch_secs: bots::watch_interval_from(std::env::var("AV_BOT_PR_WATCH_SECS").ok().as_deref()),
            task_pr_watch_secs: task_pulls::watch_interval_from(std::env::var("AV_TASK_PR_WATCH_SECS").ok().as_deref()),
            idle_watch_factor: presence::factor_from(std::env::var("AV_IDLE_WATCH_FACTOR").ok().as_deref()),
            schedules: scheduler::enabled_from(std::env::var("AV_SCHEDULES").ok().as_deref()),
            benchmarks_ttl_hours: std::env::var("AV_BENCHMARKS_TTL_HOURS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(benchmarks::DEFAULT_TTL_HOURS),
            machines_addr: machines_addr_from(std::env::var("AV_MACHINES_ADDR").ok().as_deref())?,
            remote_cache_mb: std::env::var("AV_REMOTE_CACHE_MB").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0),
            remote_code_mb: std::env::var("AV_REMOTE_CODE_MB").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(av_core::remote::DEFAULT_CODE_MB),
            machines_tuning: Default::default(),
            binaries: None,
        })
    }

    /// Configuração dos testes: banco em memória, sem laços de fundo e com um token fixo
    /// ([`TEST_TOKEN`]). Cada teste muda só o que importa com `..Config::for_tests()`.
    #[doc(hidden)]
    pub fn for_tests() -> Self {
        Self {
            addr: DEFAULT_ADDR.parse().expect("endereço padrão"),
            db_path: PathBuf::new(),
            allowed_origins: Vec::new(),
            clone_hosts: Vec::new(),
            editor: vec!["code".into()],
            session_scan_secs: 0,
            session_watch_secs: 0,
            service_stop_secs: service::DEFAULT_STOP_SECS,
            service_health_secs: service::DEFAULT_HEALTH_SECS,
            task_services_max: service::DEFAULT_TASK_MAX,
            limits: av_core::Limits::default(),
            token: TEST_TOKEN.into(),
            api_shutdown: true,
            started_by: StartedBy::Cli,
            credential_ttl_secs: credentials::DEFAULT_TTL_SECS,
            stdio_idle_secs: stdio_mcp::DEFAULT_IDLE_SECS,
            work_watch_secs: 0,
            bot_pr_watch_secs: 0,
            task_pr_watch_secs: 0,
            idle_watch_factor: presence::DEFAULT_FACTOR,
            schedules: false,
            benchmarks_ttl_hours: benchmarks::DEFAULT_TTL_HOURS,
            machines_addr: None,
            remote_cache_mb: 0,
            remote_code_mb: av_core::remote::DEFAULT_CODE_MB,
            machines_tuning: Default::default(),
            binaries: None,
        }
    }
}

/// Vazia é desligada. Um valor errado impede a subida, como o `AV_ADDR`: a porta aberta no lugar errado seria pior.
fn machines_addr_from(var: Option<&str>) -> anyhow::Result<Option<SocketAddr>> {
    match var.map(str::trim).filter(|v| !v.is_empty()) {
        Some(text) => Ok(Some(text.parse().map_err(|_| anyhow::anyhow!("AV_MACHINES_ADDR: use IP:porta (ex.: 0.0.0.0:7318), e não {text:?}"))?)),
        None => Ok(None),
    }
}

/// Token mestre de [`Config::for_tests`].
#[doc(hidden)]
pub const TEST_TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Subprotocolo dos WebSockets do daemon. O navegador não manda cabeçalho num WebSocket: o app pede
/// `av.v1` e `av.token.<token>` no `Sec-WebSocket-Protocol`, e o daemon responde com `av.v1` (sem
/// resposta o navegador derruba a conexão).
pub(crate) const WS_PROTOCOL: &str = "av.v1";

/// Prefixo do subprotocolo que leva o token mestre num pedido de WebSocket.
const WS_TOKEN_PREFIX: &str = "av.token.";

pub fn default_db_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("agent-vision")
        .join("agent-vision.db")
}

/// Cabeçalho com a versão do daemon em toda resposta. A CLI compara com a própria e avisa quando um
/// daemon antigo continua no ar depois de uma atualização.
pub const VERSION_HEADER: &str = "x-av-version";

/// Depois de parar serviços e tarefas, quanto o `serve` ainda espera as conexões abertas fecharem.
const SHUTDOWN_DRAIN: std::time::Duration = std::time::Duration::from_secs(2);
/// Quanto espera os WebSockets se despedirem.
const GOODBYE_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// Sobe o daemon e atende até `shutdown` completar.
pub async fn serve(config: Config, shutdown: impl Future<Output = ()> + Send + 'static) -> anyhow::Result<()> {
    // A porta antes do banco: abrir o banco marca como interrompido o que estava rodando, e isso só
    // pode acontecer num daemon que vai mesmo atender. Com a porta ocupada, nada é tocado; o banco
    // tem ainda a própria trava (`Store::open`), para dois daemons em portas diferentes.
    let listener = tokio::net::TcpListener::bind(config.addr)
        .await
        .map_err(|e| anyhow::anyhow!("não deu para ouvir em {}: {e}", config.addr))?;
    serve_on(listener, config, shutdown).await
}

/// O [`serve`] com a porta já aberta: um teste que procura uma livre não a solta no meio.
async fn serve_on(listener: tokio::net::TcpListener, mut config: Config, shutdown: impl Future<Output = ()> + Send + 'static) -> anyhow::Result<()> {
    // Com `AV_ADDR` na porta 0 o sistema escolhe a porta: daqui em diante (log, `/api/system`, hooks das sessões, MCP) vale a verdadeira.
    config.addr = listener.local_addr()?;
    let manager = match config.binaries.take() {
        Some(binaries) => Manager::open_as(&config.db_path, config.limits, binaries)?,
        None => Manager::open_with_limits(&config.db_path, config.limits)?,
    };
    // Antes de religar qualquer tarefa: uma CLI que sobreviveu à queda do daemon trabalharia na mesma pasta da que vai continuar.
    match manager.stop_leftovers().await {
        0 => {}
        n => tracing::warn!("{n} CLI(s) da execução anterior ainda rodavam e foram encerradas"),
    }
    if config.token.is_empty() {
        config.token = token::load_or_create(&config.db_path)?;
    }
    // Antes de religar o que ficou pela metade, para essas tarefas já entrarem no limite.
    let limited = manager.clone();
    if let Ok(Err(e)) = tokio::task::spawn_blocking(move || limited.apply_resource_limits()).await {
        tracing::warn!("o limite de CPU e memória não entrou: {e}");
    }
    // Antes da orquestração, que já grava o caminho do `av` para o Antigravity.
    let db = config.db_path.clone();
    if let Err(e) = tokio::task::spawn_blocking(move || av_cli::keep_bundled(&db)).await {
        tracing::warn!("a cópia do av do app parou no meio: {e}");
    }
    manager.enable_orchestration(&format!("http://{}/mcp", config.addr));
    // Antes de religar as interrompidas: elas entram como em andamento para o gatilho `task_failed`.
    let task_failures = bots::spawn_task_failures(manager.clone());
    spawn_auto_prune(manager.clone());
    spawn_history_retention(manager.clone());
    spawn_trim_changes(manager.clone());
    spawn_context_backfill(manager.clone());
    spawn_session_scan(manager.clone(), config.session_scan_secs);
    spawn_session_watch(manager.clone(), config.session_watch_secs);
    match manager.resume_scheduled() {
        Ok(0) => {}
        Ok(n) => tracing::info!("{n} tarefa(s) agendada(s) voltaram a esperar o horário"),
        Err(e) => tracing::warn!("não deu para religar as tarefas agendadas: {e}"),
    }
    plugins::embedded::register_rules();
    let continued = if manager.limits().resume_interrupted { manager.resume_interrupted() } else { 0 };
    if continued > 0 {
        tracing::info!("{continued} tarefa(s) interrompida(s) pelo reinício continuaram sozinhas");
    }
    manager.resume_deliveries();
    // Depois de religar as interrompidas: a que voltou a trabalhar não é um fim para quem a acompanha.
    let watches = tokio::spawn(manager.clone().run_watches());
    let limit_resumes = tokio::spawn(manager.clone().run_limit_resumes());
    let awake = tokio::spawn(manager.clone().run_awake(av_core::awake::system(), Default::default()));
    if let Err(e) = manager.resume_cleanups() {
        tracing::warn!("não deu para retomar a limpeza das worktrees encerradas: {e:#}");
    }
    tracing::info!(
        addr = %config.addr,
        db = %config.db_path.display(),
        "agent-vision daemon ouvindo"
    );
    let services = services_for(&manager, &config);
    let (app, plugin_hosts, api_stop, connections, state) =
        router_parts(manager.clone(), &config, services.clone(), plugins::host::HostOptions::default());
    // O serviço que uma tarefa subiu para quando ela é encerrada ou apagada (ADR 0032).
    let follow_tasks = services.follow_tasks();
    // Pastas de dados de serviços de tarefas que acabaram com o daemon parado.
    services.sweep_task_data();
    // Plugins ligados e aprovados sobem agora (os sob demanda, na primeira chamada de ferramenta).
    {
        let (registry, manager) = (state.plugins.clone(), state.manager.clone());
        let ready = tokio::task::spawn_blocking(move || registry.adopt_old_settings(&manager));
        if let Err(e) = ready.await {
            tracing::warn!("plugins: preparação interrompida: {e}");
        }
    }
    plugin_hosts.start();
    plugin_hosts.sync().await;
    // Depois dos plugins: um passo que chama uma ferramenta precisa do hospedeiro de pé.
    let workflows = manager.clone();
    match tokio::task::spawn_blocking(move || workflows.reconcile_workflows()).await {
        Ok(0) | Err(_) => {}
        Ok(n) => tracing::info!("{n} execução(ões) de workflow voltaram a andar"),
    }
    let machines = state.machines.clone();
    machines.start().await;
    let work_watch = work_watch::spawn(state.clone());
    let command_results = terminal::auto_send::spawn(manager.clone(), state.terminals.reports.clone());
    let command_news = terminal::watch::spawn(manager.clone(), state.terminals.clone());
    let bot_pr_watch = bots::spawn_watch(manager.clone(), config.bot_pr_watch_secs);
    let pull_watch = task_pulls::spawn_watch(manager.clone(), config.task_pr_watch_secs, state.presence.clone());
    let scheduler = scheduler::spawn(manager.clone(), config.schedules);
    let delivered = tokio::spawn(av_core::origin::scope(
        av_core::plugin_usage::UsageOrigin::Watch,
        manager.clone().run_delivered(UPKEEP_FIRST, DELIVERED_EVERY),
    ));
    let build_cleanup = spawn_build_cleanup(manager.clone());
    let stage = state.stage.clone();
    let work_sync = routes::work_sync::spawn(state);
    // Ao receber o sinal, para os serviços, os plugins e as CLIs das tarefas pelo grupo de processos
    // antes de fechar as conexões: nada do que o daemon abriu fica rodando sem ele.
    let (cleaned, mut clean) = tokio::sync::oneshot::channel::<()>();
    let shutdown = async move {
        // O sinal de quem subiu o daemon ou `POST /api/shutdown` (`av daemon stop`).
        let api = async {
            match &api_stop {
                Some(stop) => stop.notified().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = shutdown => {}
            _ = api => tracing::info!("desligamento pedido pela API"),
        }
        stage.send_replace(Stage::Stopping);
        machines.shutdown().await;
        work_sync.abort();
        let _ = work_sync.await;
        follow_tasks.abort();
        let _ = follow_tasks.await;
        for watch in [work_watch, bot_pr_watch, pull_watch, scheduler, Some(task_failures), Some(watches), Some(limit_resumes), Some(awake), Some(command_results), Some(command_news), Some(delivered), Some(build_cleanup)].into_iter().flatten() {
            watch.abort();
            let _ = watch.await;
        }
        tokio::join!(services.stop_all(), manager.shutdown(), plugin_hosts.shutdown(), connections.shutdown());
        machines.seal().await;
        plugin_hosts.clear_router();
        // Quem está ouvindo fica sabendo que a saída foi pedida; cada um solta o canal depois de se despedir.
        stage.send_replace(Stage::Leaving);
        let _ = tokio::time::timeout(GOODBYE_WAIT, stage.closed()).await;
        let _ = cleaned.send(());
    };
    tokio::select! {
        served = axum::serve(listener, app).with_graceful_shutdown(shutdown) => served?,
        // O axum espera as conexões fecharem, e um WebSocket aberto (o app) não fecha sozinho.
        _ = async {
            let _ = (&mut clean).await;
            tokio::time::sleep(SHUTDOWN_DRAIN).await;
        } => {}
    }
    Ok(())
}

/// Intervalo mínimo entre consultas periódicas de cota por comando (como `agy usage --json`) quando
/// nenhuma sessão daquele agent mudou.
const CLI_LIMITS_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Indexa as sessões locais das CLIs ao subir e depois a cada `secs` segundos (0 desliga).
/// Também atualiza os limites de plano das CLIs que só informam cota por comando (como o Antigravity):
/// na subida, quando uma sessão daquele agent mudou, ou a cada [`CLI_LIMITS_INTERVAL`].
fn spawn_session_scan(manager: Manager, secs: u64) {
    if secs == 0 {
        return;
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(secs));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last_cli_limits: std::collections::HashMap<av_core::AgentKind, std::time::Instant> = Default::default();
        loop {
            tick.tick().await;
            let changed_agents: std::collections::HashSet<av_core::AgentKind> = match manager.scan_sessions().await {
                Ok(report) => {
                    if report.updated > 0 {
                        tracing::debug!(?report, "sessões locais indexadas");
                    }
                    report.changed.iter().map(|s| s.agent).collect()
                }
                Err(e) => {
                    tracing::warn!("falha ao indexar as sessões locais: {e}");
                    Default::default()
                }
            };
            let now = std::time::Instant::now();
            for kind in av_core::AgentKind::ALL {
                if av_core::adapters::of(kind).usage_limits_args().is_none() {
                    continue;
                }
                let due = last_cli_limits.get(&kind).is_none_or(|at| now.saturating_duration_since(*at) >= CLI_LIMITS_INTERVAL);
                if due || changed_agents.contains(&kind) {
                    manager.refresh_cli_limits(kind).await;
                    last_cli_limits.insert(kind, std::time::Instant::now());
                }
            }
        }
    });
}

/// Laço quente: a cada `secs` segundos (0 desliga) relê as sessões locais mexidas há pouco que mudaram,
/// para a tela de uma sessão aberta acompanhar a conversa. Sessões novas chegam pela passada completa.
fn spawn_session_watch(manager: Manager, secs: u64) {
    if secs == 0 {
        return;
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(secs));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match manager.scan_hot_sessions().await {
                Ok(report) if report.updated > 0 => tracing::trace!(updated = report.updated, "sessões quentes relidas"),
                Ok(_) => {}
                Err(e) => tracing::warn!("falha ao reler as sessões locais recentes: {e}"),
            }
        }
    });
}

/// Com `AV_PRUNE_DAYS`, apaga as tarefas antigas ao subir e depois uma vez por dia (sem as que
/// aguardam revisão).
fn spawn_auto_prune(manager: Manager) {
    let Some(days) = manager.limits().prune_days else { return };
    tokio::spawn(async move {
        loop {
            let pruning = manager.clone();
            let pruned = tokio::task::spawn_blocking(move || pruning.prune(days, false, false)).await;
            match pruned.unwrap_or_else(|e| Err(av_core::ManagerError::Internal(anyhow::anyhow!("limpeza interrompida: {e}")))) {
                Ok(report) if report.tasks > 0 => {
                    tracing::info!("limpeza automática: {} tarefa(s) com mais de {days} dia(s) apagada(s)", report.tasks)
                }
                Ok(_) => {}
                Err(e) => tracing::warn!("limpeza automática falhou: {e}"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(24 * 60 * 60)).await;
        }
    });
}

/// Com a opção ligada, encurta o detalhe das tarefas antigas ao subir e depois uma vez por dia. A opção é lida a cada passada: ligar
/// ou desligar não pede reinício.
fn spawn_history_retention(manager: Manager) {
    tokio::spawn(async move {
        loop {
            let shortening = manager.clone();
            match tokio::task::spawn_blocking(move || shortening.apply_history_retention()).await {
                Ok(Ok(Some(report))) if report.tasks > 0 => {
                    tracing::info!("detalhe antigo: {} tarefa(s) encurtada(s), {} bytes devolvidos ao disco", report.tasks, report.freed_bytes)
                }
                Ok(Ok(_)) => {}
                Ok(Err(e)) => tracing::warn!("encurtar o detalhe antigo falhou: {e}"),
                Err(e) => tracing::warn!("encurtar o detalhe antigo foi interrompido: {e}"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(24 * 60 * 60)).await;
        }
    });
}

/// O contexto dos turnos de antes do histórico dele, refeito pelo log uma vez, com o daemon já atendendo.
fn spawn_context_backfill(manager: Manager) {
    tokio::task::spawn_blocking(move || {
        let started = std::time::Instant::now();
        match manager.backfill_turn_context() {
            Ok(0) => {}
            Ok(n) => tracing::info!("histórico de contexto: {n} turno(s) refeitos pelo log em {} ms", started.elapsed().as_millis()),
            Err(e) => tracing::warn!("histórico de contexto: o log antigo não foi lido: {e}"),
        }
    });
}

/// Quanto as passadas que apagam worktree e build esperam depois da subida: o que o daemon religa vem antes.
const UPKEEP_FIRST: std::time::Duration = std::time::Duration::from_secs(5 * 60);
const DELIVERED_EVERY: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Apaga o build das worktrees paradas, de hora em hora (`Manager::apply_build_cleanup`), e tira da revisão as subtarefas sem nenhuma
/// mudança (`Manager::release_unchanged`). Esvazia já na subida a lixeira que uma
/// limpeza interrompida deixou.
fn spawn_build_cleanup(manager: Manager) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let emptying = manager.clone();
        match tokio::task::spawn_blocking(move || emptying.empty_build_trash()).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!("a lixeira do build não esvaziou: {e}"),
            Err(e) => tracing::warn!("esvaziar a lixeira do build foi interrompido: {e}"),
        }
        tokio::time::sleep(UPKEEP_FIRST).await;
        loop {
            let cleaning = manager.clone();
            match tokio::task::spawn_blocking(move || cleaning.apply_build_cleanup()).await {
                Ok(Ok(Some(report))) if report.tasks > 0 => {
                    tracing::info!("build das worktrees paradas: {} tarefa(s), {} bytes", report.tasks, report.bytes)
                }
                Ok(Ok(_)) => {}
                Ok(Err(e)) => tracing::warn!("limpar o build das worktrees paradas falhou: {e}"),
                Err(e) => tracing::warn!("limpar o build das worktrees paradas foi interrompido: {e}"),
            }
            let releasing = manager.clone();
            match tokio::task::spawn_blocking(move || releasing.release_unchanged()).await {
                Ok(Ok(n)) if n > 0 => tracing::info!("{n} subtarefa(s) sem nenhuma mudança saíram da revisão"),
                Ok(Ok(_)) => {}
                Ok(Err(e)) => tracing::warn!("não deu para conferir as subtarefas sem mudanças: {e}"),
                Err(e) => tracing::warn!("conferir as subtarefas sem mudanças foi interrompido: {e}"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(60 * 60)).await;
        }
    })
}

/// Retenção do feed de mudanças (`Manager::trim_changes`) ao subir e depois a cada hora. Não depende
/// de `AV_PRUNE_DAYS`: o feed tem o próprio prazo.
fn spawn_trim_changes(manager: Manager) {
    tokio::spawn(async move {
        loop {
            let trimming = manager.clone();
            match tokio::task::spawn_blocking(move || trimming.trim_changes()).await {
                Ok(Ok(0)) => {}
                Ok(Ok(n)) => tracing::debug!("feed de mudanças: {n} linha(s) antiga(s) apagada(s)"),
                Ok(Err(e)) => tracing::warn!("retenção do feed de mudanças falhou: {e}"),
                Err(e) => tracing::warn!("retenção do feed de mudanças interrompida: {e}"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(60 * 60)).await;
        }
    });
}

#[derive(Clone)]
struct AppState {
    /// Benchmarks e preços de modelos (`benchmarks.rs`).
    benchmarks: std::sync::Arc<benchmarks::Benchmarks>,
    updates: std::sync::Arc<update::Updates>,
    /// A loja e os pacotes instalados (`packages/`).
    packages: std::sync::Arc<packages::Packages>,
    manager: Manager,
    terminals: Terminals,
    services: Services,
    integrations: std::sync::Arc<av_core::integrations::Integrations>,
    code: std::sync::Arc<routes::code::CodeCache>,
    /// Cliente e cache dos servidores MCP dos presets (`tool_sources.rs`).
    mcp_servers: std::sync::Arc<tool_sources::McpServers>,
    /// Conexões: servidores HTTP e stdio do usuário, credenciais (`connections.rs`).
    connections: std::sync::Arc<connections::Connections>,
    allowed_origins: std::sync::Arc<Vec<String>>,
    check_host: bool,
    addr: std::net::SocketAddr,
    /// Token mestre: o `guard` exige em toda rota, menos `/api/health`, `/api/preview-frame`, `/api/mcp-app-frame` e o MCP (que tem token por tarefa).
    token: std::sync::Arc<str>,
    /// Último uso de cada token com escopo, para gravar `last_used_at` no máximo uma vez por minuto.
    api_token_uses: std::sync::Arc<routes::tokens::Uses>,
    /// O que `GET /api/system` mostra e não muda enquanto o daemon roda.
    system: std::sync::Arc<SystemStatic>,
    sessions: std::sync::Arc<av_core::sessions::SessionReader>,
    /// Medição de memória e CPU sob demanda (`GET /api/usage`).
    usage: std::sync::Arc<usage::Usage>,
    /// Plugins: manifestos e estado (`routes/plugins.rs`).
    plugins: std::sync::Arc<plugins::Registry>,
    /// A última conferência das CLIs que guardam o login dos serviços (`problem_facts.rs`).
    tool_checks: std::sync::Arc<problem_facts::ToolChecks>,
    /// Hospedeiro dos plugins: processos, estado de execução, logs e ferramentas (`plugins/host.rs`).
    plugin_hosts: std::sync::Arc<plugins::host::Hosts>,
    /// Aviso que `POST /api/shutdown` dá ao `serve`. `None` quando [`Config::api_shutdown`] é falso.
    api_stop: Option<std::sync::Arc<tokio::sync::Notify>>,
    /// Em que ponto da saída o `serve` está.
    stage: std::sync::Arc<tokio::sync::watch::Sender<Stage>>,
    work_sync: std::sync::Arc<tokio::sync::Mutex<()>>,
    /// Vigia dos work items (`work_watch.rs`).
    work_watch: std::sync::Arc<work_watch::WorkWatch>,
    /// Quem está olhando o app (`presence.rs`).
    presence: std::sync::Arc<presence::Presence>,
    /// O cofre de segredos com o registro dos nomes (`vault.rs`, rotas em `routes/vault.rs`).
    vault: std::sync::Arc<vault::Vault>,
    /// A ligação com outros computadores (`machines/`).
    machines: std::sync::Arc<machines::Machines>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Serving,
    /// Encerrando os serviços e as tarefas. Ainda responde, e `GET /api/health` avisa: quem abre um daemon espera este sair.
    Stopping,
    /// Nada mais roda: os WebSockets se despedem ([`routes::ws`]).
    Leaving,
}

struct SystemStatic {
    clone_hosts: Vec<String>,
    editor: Vec<String>,
    session_scan_secs: u64,
    session_watch_secs: u64,
    service_stop_secs: u64,
    service_health_secs: u64,
    task_services_max: usize,
    credential_ttl_secs: u64,
    stdio_idle_secs: u64,
    bot_pr_watch_secs: u64,
    task_pr_watch_secs: u64,
    idle_watch_factor: u32,
    schedules: bool,
    machines_addr: Option<SocketAddr>,
    remote_cache_mb: u64,
    remote_code_mb: u64,
    addr: SocketAddr,
    db_path: PathBuf,
    started_at: chrono::DateTime<chrono::Utc>,
    started_by: StartedBy,
}

pub fn router(manager: Manager, config: &Config) -> Router {
    let services = services_for(&manager, config);
    router_parts(manager, config, services, plugins::host::HostOptions::default()).0
}

fn services_for(manager: &Manager, config: &Config) -> Services {
    Services::new(
        manager.clone(),
        std::time::Duration::from_secs(config.service_stop_secs),
        std::time::Duration::from_secs(config.service_health_secs.max(1)),
    )
    // As pastas de `{data}` ficam ao lado do banco; sem banco em arquivo (testes), na pasta temporária.
    .with_task_runs(
        config.db_path.parent().filter(|_| !config.db_path.as_os_str().is_empty()).map(|dir| dir.join("service-data")),
        config.task_services_max,
    )
}

/// O roteador e o hospedeiro dos plugins, que precisa do roteador pronto (a ponte repassa os pedidos do
/// plugin a ele): o `serve` sobe os plugins com [`plugins::host::Hosts::start`] e os encerra no fim; o
/// [`router`] dos testes não sobe nenhum. O terceiro valor é o aviso de `POST /api/shutdown`, que o
/// `serve` espera junto com o sinal de desligar.
pub(crate) fn router_parts(
    manager: Manager,
    config: &Config,
    services: Services,
    plugin_options: plugins::host::HostOptions,
) -> (
    Router,
    std::sync::Arc<plugins::host::Hosts>,
    Option<std::sync::Arc<tokio::sync::Notify>>,
    std::sync::Arc<connections::Connections>,
    AppState,
) {
    // O leitor de sessões segue as pastas do Manager (que mudam nas Configurações → Contas).
    let sessions = std::sync::Arc::new(av_core::sessions::SessionReader::shared(manager.session_homes_handle()));
    let registry = std::sync::Arc::new(plugins::Registry::new(plugins::registry::default_dir(&config.db_path)));
    // Log dos plugins ao lado do banco, fora da pasta de cada plugin (ele não apaga o próprio log).
    let plugin_logs = config.db_path.parent().filter(|_| !config.db_path.as_os_str().is_empty()).map(|d| d.join("plugin-logs"));
    let plugin_hosts = plugins::host::Hosts::new(registry.clone(), manager.clone(), plugin_logs, plugin_options);
    // Quem atende issues, pull requests, CI e o resto são os plugins: o core só conhece as capacidades.
    manager.providers().set_host(std::sync::Arc::new(plugins::providers::PluginProviders::new(&plugin_hosts)));
    // Os passos de workflow que rodam fora do core (a ferramenta de um plugin) passam pelo hospedeiro.
    manager.set_workflow_steps(workflow_steps::DaemonSteps::new(&plugin_hosts));
    let api_stop = config.api_shutdown.then(std::sync::Arc::default);
    let vault = std::sync::Arc::new(vault::Vault::system(&config.db_path).with_names(std::sync::Arc::new(manager.clone())));
    let mut connections = connections::Connections::new(
        std::time::Duration::from_secs(config.credential_ttl_secs),
        std::time::Duration::from_secs(config.stdio_idle_secs),
    );
    connections.credentials = connections.credentials.with_vault(vault.clone());
    let connections = std::sync::Arc::new(connections);
    plugin_hosts.vault.set(vault.clone()).ok();
    services.set_vault(vault.clone());
    let store_plugins = packages::Plugins { registry: registry.clone(), manager: manager.clone(), hosts: plugin_hosts.clone() };
    let store_library = packages::Library { manager: manager.clone(), connections: connections.clone() };
    let machines = machines::Machines::new(manager.clone(), vault.clone(), config);
    let state = AppState {
        machines,
        integrations: manager.integrations(),
        code: std::sync::Arc::default(),
        mcp_servers: std::sync::Arc::default(),
        connections: connections.clone(),
        manager,
        terminals: Terminals::default(),
        services,
        allowed_origins: std::sync::Arc::new(config.allowed_origins.clone()),
        check_host: config.addr.ip().is_loopback(),
        addr: config.addr,
        // Sem token (quem monta o router à mão), um aleatório que ninguém conhece: falha fechado.
        token: if config.token.is_empty() {
            tracing::warn!("router sem token mestre: a API vai recusar todo pedido");
            av_core::secret::random_token().into()
        } else {
            config.token.as_str().into()
        },
        api_token_uses: std::sync::Arc::default(),
        system: std::sync::Arc::new(SystemStatic {
            clone_hosts: config.clone_hosts.clone(),
            editor: config.editor.clone(),
            session_scan_secs: config.session_scan_secs,
            session_watch_secs: config.session_watch_secs,
            service_stop_secs: config.service_stop_secs,
            service_health_secs: config.service_health_secs,
            task_services_max: config.task_services_max,
            credential_ttl_secs: config.credential_ttl_secs,
            stdio_idle_secs: config.stdio_idle_secs,
            bot_pr_watch_secs: config.bot_pr_watch_secs,
            task_pr_watch_secs: config.task_pr_watch_secs,
            idle_watch_factor: config.idle_watch_factor,
            schedules: config.schedules,
            machines_addr: config.machines_addr,
            remote_cache_mb: config.remote_cache_mb,
            remote_code_mb: config.remote_code_mb,
            addr: config.addr,
            db_path: config.db_path.clone(),
            started_at: chrono::Utc::now(),
            started_by: config.started_by,
        }),
        sessions,
        benchmarks: std::sync::Arc::new(benchmarks::Benchmarks::new(&config.db_path, config.benchmarks_ttl_hours, vault.clone(), plugin_hosts.clone())),
        updates: update::Updates::from_env(&config.db_path),
        packages: packages::Packages::from_env(&config.db_path, store_plugins, store_library),
        usage: std::sync::Arc::default(),
        plugins: registry,
        tool_checks: std::sync::Arc::default(),
        plugin_hosts: plugin_hosts.clone(),
        api_stop: api_stop.clone(),
        stage: std::sync::Arc::default(),
        work_sync: std::sync::Arc::default(),
        work_watch: std::sync::Arc::new(work_watch::WorkWatch::new(config.work_watch_secs)),
        presence: presence::Presence::new(config.idle_watch_factor),
        vault,
    };
    // O assistente opera os serviços pelo core, e quem os roda é o daemon.
    state.manager.set_service_runner(std::sync::Arc::new(service_tools::UserServices(state.services.downgrade())));
    // Antes de apagar algo de uma worktree, o core pergunta se alguém roda nela.
    let (services, terminals) = (state.services.downgrade(), state.terminals.clone());
    state.manager.set_folder_watch(move |dir| {
        let real = av_core::paths::canonicalize(std::path::Path::new(dir)).map(|p| p.display().to_string()).unwrap_or_else(|_| dir.to_owned());
        [dir, &real].into_iter().any(|dir| terminals.runs_in(dir) || services.upgrade().is_none_or(|s| s.runs_in(dir)))
    });
    // Os fatos que faltam ao core para dizer o que não está bem.
    state.manager.set_problem_host(problem_facts::DaemonFacts::new(&state));
    let origins: Vec<HeaderValue> = config
        .allowed_origins
        .iter()
        .filter_map(|o| o.parse().ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]);

    let app = Router::new()
        .route("/api/tasks/{id}/file-image", get(files::image))
        .route("/api/tasks/{id}/files", get(files::list))
        .route("/api/tasks/{id}/file", get(files::read).put(files::save))
        .route("/api/projects/{id}/files", get(files::project_list))
        .route("/api/projects/{id}/file-image", get(files::project_image))
        .route("/api/projects/{id}/file", get(files::project_read).put(files::project_save))
        .route("/api/projects/{id}/search", post(files::search::project_search))
        .route("/api/projects/{id}/replace", post(files::search::project_replace))
        .route("/api/projects/{id}/entries", post(files::project_create).put(files::project_rename))
        .route("/api/projects/{id}/entries/trash", post(files::project_trash));

    let app = app
        .merge(routes::system::routes())
        .merge(routes::tasks::routes())
        .merge(routes::stats::routes())
        .merge(routes::settings::routes())
        .merge(routes::presets::routes())
        .merge(routes::preferences::routes())
        .merge(routes::app_settings::routes())
        .merge(routes::avatars::routes())
        .merge(routes::projects::routes())
        .merge(routes::sessions::routes())
        .merge(routes::terminals::routes())
        .merge(routes::services::routes())
        .merge(routes::assistant::routes())
        .merge(routes::ws::routes())
        .merge(routes::speech::routes())
        .merge(routes::jobs::routes())
        .merge(routes::mcp_apps::routes())
        .merge(routes::panels::routes())
        .merge(routes::code::routes())
        .merge(routes::work::routes())
        .merge(work_watch::routes())
        .merge(service_assist::routes())
        .merge(benchmarks::routes())
        .merge(update::routes())
        .merge(routes::changes::routes())
        .merge(routes::store::routes())
        .merge(routes::tokens::routes())
        .merge(routes::plugins::routes())
        .merge(routes::connections::routes())
        .merge(routes::vault::routes())
        .merge(routes::machine_grants::routes())
        .merge(routes::machines::routes())
        .merge(routes::remote_tasks::routes())
        .merge(routes::bots::routes())
        .merge(routes::schedules::routes())
        .merge(routes::workflows::routes())
        .merge(chat_commands::routes())
        // Handlers que moram nos próprios módulos (editor, integrações e MCP).
        .route("/api/providers", get(integrations::providers))
        .route("/api/providers/{id}/test", post(integrations::test_provider))
        .route("/api/repos/status", get(integrations::repo_status))
        .route("/api/tasks/{id}/open-editor", post(editor::open_task))
        .route("/api/projects/{id}/open-editor", post(editor::open_project))
        .route("/api/tasks/{id}/source", put(integrations::set_task_source).delete(integrations::clear_task_source))
        .route("/api/tasks/{id}/related", post(integrations::add_task_related).delete(integrations::remove_task_related))
        .route("/api/tasks/{id}/source/comment", post(integrations::comment_on_source))
        .route("/api/projects/{id}/integrations", get(integrations::project_sources))
        .route("/api/projects/{id}/work-items", get(integrations::work_items))
        .route("/api/projects/{id}/work-item-columns", get(integrations::work_item_columns))
        .route("/api/projects/{id}/work-items/{item}", get(integrations::work_item))
        .route("/api/projects/{id}/work-items/{item}/image", get(integrations::work_item_image))
        .route("/api/projects/{id}/work-items/{item}/states", get(integrations::work_item_states))
        .route("/api/projects/{id}/work-items/{item}/state", post(integrations::set_work_item_state))
        .route("/mcp/{task}", post(mcp::post))
        // As camadas vêm depois de todos os `merge`, para valerem em todas as rotas. No axum a camada
        // aplicada por último roda primeiro, e as duas rodam depois do roteamento (por rota): o pedido
        // passa por CORS → `guard` (resolve o `Caller`) → `scopes::enforce` (confere o escopo pelo
        // `MatchedPath`) → handler. O `route_layer` não vale para o 404 nem para o 405, que não
        // alcançam handler nenhum.
        .route_layer(middleware::from_fn(scopes::enforce))
        .layer(middleware::from_fn(origin::layer))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .layer(middleware::map_response(json_error))
        .layer(cors)
        // Por fora de tudo: vale também para o `401` do `guard` e para o `404`.
        .layer(middleware::map_response(version_header))
        .layer(middleware::from_fn(logging::requests::layer))
        .with_state(state.clone());
    plugin_hosts.set_router(app.clone());
    (app, plugin_hosts, api_stop, connections, state)
}

/// Teto do texto de uma recusa do axum: ela é uma frase.
const MAX_REFUSAL: usize = 4 * 1024;

/// As recusas que o axum responde em texto puro (parâmetro, corpo ou tamanho inválidos) saem no JSON das outras.
async fn json_error(resp: Response) -> Response {
    let content = resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok());
    if !resp.status().is_client_error() || !content.is_some_and(|v| v.starts_with("text/plain")) {
        return resp;
    }
    let status = resp.status();
    let text = axum::body::to_bytes(resp.into_body(), MAX_REFUSAL).await.ok().map(|b| String::from_utf8_lossy(&b).trim().to_owned());
    error(status, text.as_deref().filter(|t| !t.is_empty()).unwrap_or("pedido inválido"))
}

async fn version_header(mut resp: Response) -> Response {
    resp.headers_mut().insert(VERSION_HEADER, HeaderValue::from_static(env!("CARGO_PKG_VERSION")));
    resp
}

/// O daemon dispara processos com acesso ao disco, então só aceita:
/// - `Host` local (bloqueia DNS rebinding) quando ouvindo em loopback;
/// - `Origin` ausente (CLI) ou numa lista conhecida (bloqueia sites quaisquer no navegador);
/// - credencial (`Authorization: Bearer`, ou o subprotocolo `av.token.<token>` num pedido de
///   WebSocket) em toda rota, menos `GET /api/health`, `GET /api/preview-frame` e `GET /api/mcp-app-frame`: o token mestre ([`scopes::Caller::Master`]) ou
///   um token com escopo ([`scopes::Caller::External`]), que vira a extensão [`scopes::Caller`] do
///   pedido para [`scopes::enforce`] conferir a rota; em `/mcp/{task}`, só o token daquela tarefa, e
///   os outros são recusados ali.
///
/// **Identidade posta por dentro do processo:** um pedido que já chega com a extensão
/// [`scopes::Caller::Plugin`] é aceito com ela. Extensões não vêm da rede: o hyper monta cada pedido
/// recebido com as extensões vazias, e nenhum cabeçalho vira extensão. Só o código do daemon que chama
/// o roteador direto (o hospedeiro de plugins, que repassa o pedido do plugin pelo canal stdio) pode
/// pô-la. Qualquer outra variante já presente é descartada e a credencial é conferida como sempre.
async fn guard(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let headers = req.headers();
    if state.check_host && !host_is_local(headers) {
        return error(StatusCode::FORBIDDEN, "host não permitido");
    }
    if let Some(origin) = headers.get(header::ORIGIN) {
        let ok = origin
            .to_str()
            .is_ok_and(|o| state.allowed_origins.iter().any(|a| a == o));
        if !ok {
            return error(StatusCode::FORBIDDEN, "origem não permitida");
        }
    }
    // O preflight do CORS não leva credencial (a camada do CORS responde antes; isto é só reforço).
    if req.method() == Method::OPTIONS {
        return next.run(req).await;
    }
    let path = req.uri().path();
    if let Some(task) = path.strip_prefix("/mcp/") {
        let ok = task.parse::<uuid::Uuid>().is_ok_and(|id| {
            bearer(req.headers()).is_some_and(|token| state.manager.task_token_matches(id, token))
        });
        if !ok {
            return unauthorized();
        }
        req.extensions_mut().remove::<scopes::Caller>();
        return next.run(req).await;
    }
    if matches!(req.extensions().get::<scopes::Caller>(), Some(scopes::Caller::Plugin { .. })) {
        return next.run(req).await;
    }
    // A saúde e as páginas fixas dos iframes isolados (`routes/panels.rs` e `routes/mcp_apps.rs`), que não têm nada do daemon.
    let open = matches!(path, "/api/health" | "/api/preview-frame" | "/api/mcp-app-frame") && req.method() == Method::GET;
    req.extensions_mut().remove::<scopes::Caller>();
    match caller_from(&state, req.headers()) {
        Some(caller) => {
            req.extensions_mut().insert(caller);
        }
        None if open => {}
        None => return unauthorized(),
    }
    next.run(req).await
}

/// A identidade da primeira credencial válida do pedido: o token mestre ou um token com escopo.
fn caller_from(state: &AppState, headers: &HeaderMap) -> Option<scopes::Caller> {
    credentials(headers).find_map(|token| {
        if av_core::secret::constant_time_eq(token, &state.token) {
            Some(scopes::Caller::Master)
        } else {
            routes::tokens::resolve(state, token)
        }
    })
}

pub(crate) fn unauthorized() -> Response {
    use axum::response::IntoResponse;
    let body = serde_json::json!({ "error": "credencial ausente ou inválida", "code": "unauthorized" });
    (StatusCode::UNAUTHORIZED, axum::Json(body)).into_response()
}

/// O token de `Authorization: Bearer <token>`.
fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.trim().split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

/// Os tokens que o pedido apresenta: o `Bearer` e, num pedido de WebSocket, os subprotocolos
/// `av.token.<token>`.
fn credentials(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    let upgrade = headers
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    let protocols = headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter(move |_| upgrade)
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|p| p.trim().strip_prefix(WS_TOKEN_PREFIX));
    bearer(headers).into_iter().chain(protocols)
}

fn host_is_local(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|h| h.to_str().ok()) else {
        return true; // HTTP/1.0 sem Host: não vem de navegador.
    };
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.rsplit_once(':').map_or(host, |(h, _)| h),
    };
    matches!(name, "localhost" | "127.0.0.1" | "::1")
}

#[cfg(test)]
mod tests;
