//! Daemon do agent-vision: expõe o [`Manager`] via HTTP (REST) e WebSocket.
//!
//! Ele é o dono dos processos dos agents. A CLI `av` e o app Tauri são só clientes,
//! então fechar a UI não interrompe nada.

mod agent_cli;
mod benchmarks;
mod connections;
mod credentials;
mod bots;
mod editor;
mod files;
mod mcp;
mod mcp_client;
mod integrations;
pub(crate) mod plugins;
/// Para quem hospeda o daemon (app e CLI) chamar no começo do `main`.
pub use av_core::memory::limit_allocator;
/// Para quem escreve plugins: o que o `av plugin` usa sem passar pelo daemon (conferir uma pasta...).
pub use plugins::dev as plugin_dev;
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
mod tool_sources;
mod usage;
mod vault;
mod webhook;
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
    /// Relógio dos agendamentos (`AV_SCHEDULES`, padrão ligado; `0` desliga).
    pub schedules: bool,
    /// Validade em horas do cache local de benchmarks do Artificial Analysis (`AV_BENCHMARKS_TTL_HOURS`,
    /// padrão 24; 0 marca sempre como desatualizado).
    pub benchmarks_ttl_hours: u64,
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
        let db_path = std::env::var_os("AV_DB")
            .map(PathBuf::from)
            .unwrap_or_else(default_db_path);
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
            schedules: scheduler::enabled_from(std::env::var("AV_SCHEDULES").ok().as_deref()),
            benchmarks_ttl_hours: std::env::var("AV_BENCHMARKS_TTL_HOURS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(benchmarks::DEFAULT_TTL_HOURS),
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
            credential_ttl_secs: credentials::DEFAULT_TTL_SECS,
            stdio_idle_secs: stdio_mcp::DEFAULT_IDLE_SECS,
            work_watch_secs: 0,
            bot_pr_watch_secs: 0,
            task_pr_watch_secs: 0,
            schedules: false,
            benchmarks_ttl_hours: benchmarks::DEFAULT_TTL_HOURS,
        }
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

/// Sobe o daemon e atende até `shutdown` completar.
pub async fn serve(mut config: Config, shutdown: impl Future<Output = ()> + Send + 'static) -> anyhow::Result<()> {
    // A porta antes do banco: abrir o banco marca como interrompido o que estava rodando, e isso só
    // pode acontecer num daemon que vai mesmo atender. Com a porta ocupada, nada é tocado; o banco
    // tem ainda a própria trava (`Store::open`), para dois daemons em portas diferentes.
    let listener = tokio::net::TcpListener::bind(config.addr)
        .await
        .map_err(|e| anyhow::anyhow!("não deu para ouvir em {}: {e}", config.addr))?;
    let manager = Manager::open_with_limits(&config.db_path, config.limits)?;
    if config.token.is_empty() {
        config.token = token::load_or_create(&config.db_path)?;
    }
    // Antes de religar o que ficou pela metade, para essas tarefas já entrarem no limite.
    let limited = manager.clone();
    if let Ok(Err(e)) = tokio::task::spawn_blocking(move || limited.apply_resource_limits()).await {
        tracing::warn!("o limite de CPU e memória não entrou: {e}");
    }
    // Com `AV_ADDR` na porta 0 o sistema escolhe a porta; os agents precisam da verdadeira.
    manager.enable_orchestration(&format!("http://{}/mcp", listener.local_addr()?));
    webhook::spawn(manager.clone());
    // Antes de religar as interrompidas: elas entram como em andamento para o gatilho `task_failed`.
    let task_failures = bots::spawn_task_failures(manager.clone());
    spawn_auto_prune(manager.clone());
    spawn_trim_changes(manager.clone());
    spawn_session_scan(manager.clone(), config.session_scan_secs);
    spawn_session_watch(manager.clone(), config.session_watch_secs);
    match manager.resume_scheduled() {
        Ok(0) => {}
        Ok(n) => tracing::info!("{n} tarefa(s) agendada(s) voltaram a esperar o horário"),
        Err(e) => tracing::warn!("não deu para religar as tarefas agendadas: {e}"),
    }
    plugins::embedded::register_rules();
    match manager.resume_interrupted() {
        0 => {}
        n => tracing::info!("{n} tarefa(s) interrompida(s) pelo reinício continuaram sozinhas"),
    }
    manager.resume_deliveries();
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
        // Antes de o primeiro plugin subir: a configuração que era do daemon passa aos plugins, e os pacotes oficiais que o
        // usuário não mexeu acompanham a versão do app.
        let (registry, manager) = (state.plugins.clone(), state.manager.clone());
        let ready = tokio::task::spawn_blocking(move || {
            if let Err(e) = plugins::registry::migrate_integrations(&manager, &plugins::embedded::enterprise_hosts()) {
                tracing::warn!("plugins: a configuração antiga das integrações não foi aproveitada: {e}");
            }
            if let Err(e) = plugins::registry::migrate_retired(&manager) {
                tracing::warn!("plugins: o que valia no ai-memory e no Code Index antigos não foi aproveitado: {e}");
            }
            registry.remove_retired();
            registry.update_unchanged_official(&manager);
        });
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
    let work_watch = work_watch::spawn(state.clone());
    let bot_pr_watch = bots::spawn_watch(manager.clone(), config.bot_pr_watch_secs);
    let pull_watch = task_pulls::spawn_watch(manager.clone(), config.task_pr_watch_secs);
    let scheduler = scheduler::spawn(manager.clone(), config.schedules);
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
        work_sync.abort();
        let _ = work_sync.await;
        follow_tasks.abort();
        let _ = follow_tasks.await;
        for watch in [work_watch, bot_pr_watch, pull_watch, scheduler, Some(task_failures)].into_iter().flatten() {
            watch.abort();
            let _ = watch.await;
        }
        tokio::join!(services.stop_all(), manager.shutdown(), plugin_hosts.shutdown(), connections.shutdown());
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
    /// Benchmarks de modelos do Artificial Analysis (`benchmarks.rs`).
    benchmarks: std::sync::Arc<benchmarks::Benchmarks>,
    updates: std::sync::Arc<update::Updates>,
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
    /// Token mestre: o `guard` exige em toda rota, menos `/api/health`, `/api/preview-frame` e o MCP (que tem token por tarefa).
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
    /// Hospedeiro dos plugins: processos, estado de execução, logs e ferramentas (`plugins/host.rs`).
    plugin_hosts: std::sync::Arc<plugins::host::Hosts>,
    /// Aviso que `POST /api/shutdown` dá ao `serve`. `None` quando [`Config::api_shutdown`] é falso.
    api_stop: Option<std::sync::Arc<tokio::sync::Notify>>,
    work_sync: std::sync::Arc<tokio::sync::Mutex<()>>,
    /// Vigia dos work items (`work_watch.rs`).
    work_watch: std::sync::Arc<work_watch::WorkWatch>,
    /// O cofre de segredos com o registro dos nomes (`vault.rs`, rotas em `routes/vault.rs`).
    vault: std::sync::Arc<vault::Vault>,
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
    schedules: bool,
    addr: SocketAddr,
    db_path: PathBuf,
    started_at: chrono::DateTime<chrono::Utc>,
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
    let state = AppState {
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
            schedules: config.schedules,
            addr: config.addr,
            db_path: config.db_path.clone(),
            started_at: chrono::Utc::now(),
        }),
        sessions,
        benchmarks: std::sync::Arc::new(benchmarks::Benchmarks::new(&config.db_path, config.benchmarks_ttl_hours)),
        updates: update::Updates::from_env(),
        usage: std::sync::Arc::default(),
        plugins: registry,
        plugin_hosts: plugin_hosts.clone(),
        api_stop: api_stop.clone(),
        work_sync: std::sync::Arc::default(),
        work_watch: std::sync::Arc::new(work_watch::WorkWatch::new(config.work_watch_secs)),
        vault,
    };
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
        .route("/api/tasks/{id}/file", get(files::read))
        .route("/api/projects/{id}/files", get(files::project_list))
        .route("/api/projects/{id}/file", get(files::project_read));

    let app = app
        .merge(routes::system::routes())
        .merge(routes::tasks::routes())
        .merge(routes::stats::routes())
        .merge(routes::settings::routes())
        .merge(routes::presets::routes())
        .merge(routes::avatars::routes())
        .merge(routes::projects::routes())
        .merge(routes::sessions::routes())
        .merge(routes::terminals::routes())
        .merge(routes::services::routes())
        .merge(routes::assistant::routes())
        .merge(routes::ws::routes())
        .merge(routes::jobs::routes())
        .merge(routes::panels::routes())
        .merge(routes::code::routes())
        .merge(routes::work::routes())
        .merge(work_watch::routes())
        .merge(service_assist::routes())
        .merge(benchmarks::routes())
        .merge(update::routes())
        .merge(routes::changes::routes())
        .merge(routes::tokens::routes())
        .merge(routes::plugins::routes())
        .merge(routes::connections::routes())
        .merge(routes::vault::routes())
        .merge(routes::bots::routes())
        .merge(routes::schedules::routes())
        .merge(routes::workflows::routes())
        // Handlers que moram nos próprios módulos (editor, integrações, webhook e MCP).
        .route("/api/providers", get(integrations::providers))
        .route("/api/providers/{id}/test", post(integrations::test_provider))
        .route("/api/repos/status", get(integrations::repo_status))
        .route("/api/github/status", get(integrations::github_status))
        .route("/api/tasks/{id}/open-editor", post(editor::open_task))
        .route("/api/projects/{id}/open-editor", post(editor::open_project))
        .route("/api/tasks/{id}/source", put(integrations::set_task_source).delete(integrations::clear_task_source))
        .route("/api/tasks/{id}/related", post(integrations::add_task_related).delete(integrations::remove_task_related))
        .route("/api/tasks/{id}/source/comment", post(integrations::comment_on_source))
        .route("/api/projects/{id}/integrations", get(integrations::project_sources))
        .route("/api/webhook", get(webhook::get_settings).post(webhook::save_settings))
        .route("/api/webhook/test", post(webhook::test))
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
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .layer(cors)
        // Por fora de tudo: vale também para o `401` do `guard` e para o `404`.
        .layer(middleware::map_response(version_header))
        .with_state(state.clone());
    plugin_hosts.set_router(app.clone());
    (app, plugin_hosts, api_stop, connections, state)
}

async fn version_header(mut resp: Response) -> Response {
    resp.headers_mut().insert(VERSION_HEADER, HeaderValue::from_static(env!("CARGO_PKG_VERSION")));
    resp
}

/// O daemon dispara processos com acesso ao disco, então só aceita:
/// - `Host` local (bloqueia DNS rebinding) quando ouvindo em loopback;
/// - `Origin` ausente (CLI) ou numa lista conhecida (bloqueia sites quaisquer no navegador);
/// - credencial (`Authorization: Bearer`, ou o subprotocolo `av.token.<token>` num pedido de
///   WebSocket) em toda rota, menos `GET /api/health` e `GET /api/preview-frame`: o token mestre ([`scopes::Caller::Master`]) ou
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
    // A saúde e a página fixa da prévia (`routes/panels.rs`), que não tem nada do daemon.
    let open = matches!(path, "/api/health" | "/api/preview-frame") && req.method() == Method::GET;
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
mod tests {
    use super::*;
    use av_core::AgentKind;
    use serde_json::json;
    use uuid::Uuid;

    #[test]
    fn local_hosts() {
        let check = |h: &str| {
            let mut m = HeaderMap::new();
            m.insert(header::HOST, h.parse().unwrap());
            host_is_local(&m)
        };
        assert!(check("localhost:7317"));
        assert!(check("127.0.0.1:7317"));
        assert!(check("[::1]:7317"));
        assert!(check("localhost"));
        assert!(!check("evil.example:7317"));
        assert!(!check("localhost.evil.example"));
    }

    async fn call(app: &Router, method: Method, uri: &str, body: Option<serde_json::Value>) -> (StatusCode, serde_json::Value) {
        call_with(app, method, uri, body, Some(TEST_TOKEN)).await
    }

    /// Inicia um job pela rota (que responde `202`) e espera ele terminar por `GET /api/jobs/{id}`.
    async fn run_job(app: &Router, method: Method, uri: &str, body: Option<serde_json::Value>) -> serde_json::Value {
        let (status, job) = call(app, method, uri, body).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{job}");
        let id = job["id"].as_str().unwrap().to_owned();
        tokio::time::timeout(std::time::Duration::from_secs(20), async {
            loop {
                let (_, job) = call(app, Method::GET, &format!("/api/jobs/{id}"), None).await;
                if job["status"] != "running" {
                    return job;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("o job não terminou")
    }

    #[tokio::test]
    async fn resolve_prefixo_acima_de_mil_tarefas_com_visibilidade_e_escopo() {
        let store = av_core::Store::in_memory().unwrap();
        let antigo = uuid::Uuid::parse_str("deadbeef-aaaa-4000-8000-000000000001").unwrap();
        let recente = uuid::Uuid::parse_str("deadbeef-bbbb-4000-8000-000000000002").unwrap();
        let chat = uuid::Uuid::parse_str("deadbeef-aaaa-4000-8000-000000000003").unwrap();
        let save = |id, created_at, chat| {
            let task = serde_json::from_value(json!({
                "id": id, "agent": "codex", "prompt": "p", "cwd": "/p", "status": "completed",
                "created_at": created_at, "started_at": null, "finished_at": null,
                "exit_code": null, "session_id": null, "cost_usd": null, "summary": null,
                "retry_of": null, "chat": chat,
            })).unwrap();
            store.save_task(&task).unwrap();
        };
        let dia_antigo = "2026-11-24T10:00:00Z";
        let dia_recente = "2026-11-25T10:00:00Z";
        for id in 0..1000 {
            save(uuid::Uuid::from_u128(id), dia_recente, false);
        }
        save(recente, dia_recente, false);
        save(antigo, dia_antigo, false);
        save(chat, dia_antigo, true);
        let app = router(Manager::new(store).unwrap(), &Config::for_tests());
        let (_, reader) = call(&app, Method::POST, "/api/tokens", Some(json!({
            "name": "leitor", "scopes": ["tasks:read"],
        }))).await;
        let (_, stats) = call(&app, Method::POST, "/api/tokens", Some(json!({
            "name": "estatísticas", "scopes": ["stats:read"],
        }))).await;
        let reader = reader["token"].as_str().unwrap();

        const PREFIXO: &str = "/api/tasks/resolve/prefix?prefix=";
        let lookup = |prefix: &str| {
            let uri = format!("{PREFIXO}{prefix}");
            let app = &app;
            async move { call_with(app, Method::GET, &uri, None, Some(reader)).await }
        };
        assert_eq!(lookup("DEADBEEF-AAAA").await, (StatusCode::OK, json!(antigo)));
        assert_eq!(lookup("deadbeef").await, (StatusCode::CONFLICT, json!({
            "error": "prefixo `deadbeef` é ambíguo (2 tarefas)",
        })));
        assert_eq!(lookup("ffff").await, (StatusCode::NOT_FOUND, json!({
            "error": "nenhuma tarefa com id começando por `ffff`",
        })));
        assert_eq!(call_with(
            &app, Method::GET, &format!("{PREFIXO}deadbeef"), None, stats["token"].as_str(),
        ).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn sessao_continua_em_outra_cli_com_o_historico_nas_instrucoes() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("projeto");
        std::fs::create_dir(&project).unwrap();
        let cwd = project.to_str().unwrap();
        // O Claude Code guarda a sessão numa pasta com o nome da `cwd`, trocando o que não é letra ou dígito por `-`.
        let encoded: String = cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let folder = dir.path().join("claude").join("projects").join(encoded);
        std::fs::create_dir_all(&folder).unwrap();
        let lines = [
            json!({"type": "user", "sessionId": "s1", "cwd": cwd, "timestamp": "2026-12-18T10:00:00Z",
                "message": {"role": "user", "content": "crie o arquivo anotacoes.md"}}),
            json!({"type": "assistant", "sessionId": "s1", "cwd": cwd, "timestamp": "2026-12-18T10:00:01Z",
                "message": {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "t1", "name": "Write", "input": {"file_path": "anotacoes.md", "content": "x"}},
                    {"type": "text", "text": "Criei o arquivo."}]}}),
        ];
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(folder.join("s1.jsonl"), &text).unwrap();
        // O título da sessão é o começo do primeiro pedido, e passa do que o nome de uma tarefa aceita.
        let long = "revise o cadastro de clientes ".repeat(10);
        std::fs::write(folder.join("s2.jsonl"), text.replace("crie o arquivo anotacoes.md", &long).replace("\"s1\"", "\"s2\"")).unwrap();
        // Uma CLI falsa: a máquina de teste não tem o `omp`, e o envio confere o binário.
        let omp = av_fake_cli::sh(&dir.path().join("omp-falso"), "exit 0");
        let claude = av_fake_cli::sh(&dir.path().join("claude-falso"), "exit 0");
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::Omp, omp), (AgentKind::ClaudeCode, claude)].into()).unwrap();
        manager.set_attachments_dir(dir.path().join("anexos"));
        manager.set_session_homes(av_core::sessions::Homes {
            claude: vec![dir.path().join("claude")],
            codex: dir.path().join("codex"),
            omp: dir.path().join("omp"), agy: dir.path().join("agy"),
        });
        manager.add_project(cwd, None).unwrap();
        let app = router(manager.clone(), &Config::for_tests());

        let body = json!({"prompt": "continue", "autonomy": "edit", "chat": true, "to": "omp"});
        let (status, task) = call(&app, Method::POST, "/api/sessions/claude_code/s1/continue", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{task}");
        assert_eq!(task["agent"], "omp");
        assert_eq!(task["meta"]["handoff.agent"], "claude_code");
        assert_eq!(task["meta"]["handoff.session"], "s1");
        let full = manager.get_task(task["id"].as_str().unwrap().parse().unwrap()).unwrap();
        let instructions = full.spec.instructions.unwrap();
        assert!(instructions.contains("começou no Claude Code"), "{instructions}");
        assert!(instructions.contains("crie o arquivo anotacoes.md"));
        assert!(instructions.contains("- anotacoes.md"));
        assert!(instructions.contains("Criei o arquivo."));
        assert_eq!(full.spec.prompt, "continue");
        // A mesma CLI retoma a sessão, com o nome dela, a origem em `meta` e os anexos da mensagem.
        let file = manager.save_pending_attachment(Some("erro.txt"), "text/plain", b"falhou").unwrap();
        let body = json!({"prompt": "siga", "chat": true, "attachments": [file.name]});
        let (status, resumed) = call(&app, Method::POST, "/api/sessions/claude_code/s1/continue", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{resumed}");
        assert_eq!(resumed["session_id"], "s1");
        assert_eq!(resumed["title"], task["title"]);
        assert!(resumed["title"].is_string(), "{resumed}");
        assert_eq!(resumed["meta"]["handoff.agent"], "claude_code");
        assert_eq!(resumed["meta"]["handoff.session"], "s1");
        let id: uuid::Uuid = resumed["id"].as_str().unwrap().parse().unwrap();
        assert_eq!(manager.resolve_attachments(id, &[file.name]).unwrap().len(), 1);
        // O reenvio começa outra sessão: não diz que continua aquela.
        let again = manager.retry(id).unwrap();
        assert!(!again.meta.contains_key("handoff.session"), "{:?}", again.meta);
        // O nome longo é encurtado: um erro depois de a conversa abrir faria quem chamou abrir outra.
        for to in ["claude_code", "omp"] {
            let body = json!({"prompt": "siga", "chat": true, "to": to});
            let (status, task) = call(&app, Method::POST, "/api/sessions/claude_code/s2/continue", Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{to}: {task}");
            let title = task["title"].as_str().unwrap();
            assert!(title.starts_with("revise o cadastro") && title.ends_with('…'), "{title}");
            assert!(title.chars().count() <= av_core::MAX_TITLE_CHARS, "{title}");
        }
        // Sessão que não existe é 404.
        let body = json!({"prompt": "x", "to": "omp"});
        assert_eq!(call(&app, Method::POST, "/api/sessions/claude_code/nenhuma/continue", Some(body)).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn hooks_de_sessao_atualizam_o_mural_das_tres_clis() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("projeto");
        let other = dir.path().join("projeto-fora");
        std::fs::create_dir(&project).unwrap();
        std::fs::create_dir(&other).unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        manager.set_session_homes(av_core::sessions::Homes {
            claude: vec![dir.path().join("claude")],
            codex: dir.path().join("codex"),
            omp: dir.path().join("omp"), agy: dir.path().join("agy"),
        });
        manager.add_project(project.to_str().unwrap(), None).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        for agent in av_core::AgentKind::ALL.into_iter().filter(|a| *a != av_core::AgentKind::Agy) {
            let id = format!("sessao-{}", agent.as_str());
            let signal = |event, cwd: &std::path::Path| {
                Some(json!({ "agent": agent, "event": event, "cwd": cwd, "session_id": id }))
            };
            let send = |event, cwd| call(&app, Method::POST, "/api/sessions/hook", signal(event, cwd));
            assert_eq!(send("start", &project).await.0, StatusCode::NO_CONTENT);
            let active = || call(&app, Method::GET, "/api/sessions/active", None);
            assert_eq!(active().await.1, json!([]));
            manager.set_session_hooks(agent, None, Some((std::path::Path::new("/tmp/av"), DEFAULT_ADDR, &dir.path().join("db")))).unwrap();
            assert_eq!(send("start", &other).await.0, StatusCode::NO_CONTENT);
            assert_eq!(active().await.1, json!([]));
            assert_eq!(call_with(&app, Method::POST, "/api/sessions/hook", signal("start", &project), None).await.0,
                StatusCode::UNAUTHORIZED);
            for (event, phase) in [("start", "waiting"), ("prompt", "running"), ("stop", "waiting"), ("end", "ended")] {
                assert_eq!(send(event, &project).await.0, StatusCode::NO_CONTENT);
                let (status, sessions) = active().await;
                assert_eq!(status, StatusCode::OK);
                assert_eq!(sessions[0]["id"], id);
                assert_eq!(sessions[0]["phase"], phase);
                assert!(sessions[0].get("background_subagents").is_none());
            }
            // A contagem do hook: ausente, nula ou zero é aguardando, e só vale no `stop`.
            for (event, count, phase, shown) in [
                ("prompt", json!(null), "running", json!(null)),
                ("stop", json!(2), "background", json!(2)),
                ("prompt", json!(2), "running", json!(null)),
                ("stop", json!(100_000), "background", json!(av_core::cli_hooks::BACKGROUND_LIMIT)),
                ("stop", json!(0), "waiting", json!(null)),
                ("stop", json!(1), "background", json!(1)),
                ("stop", json!(null), "waiting", json!(null)),
                ("stop", json!(1), "background", json!(1)),
                ("end", json!(1), "ended", json!(null)),
            ] {
                let mut body = signal(event, &project).unwrap();
                body["background_subagents"] = count;
                assert_eq!(call(&app, Method::POST, "/api/sessions/hook", Some(body)).await.0, StatusCode::NO_CONTENT);
                let sessions = active().await.1;
                assert_eq!(sessions[0]["phase"], phase);
                assert_eq!(sessions[0]["background_subagents"], shown);
            }
            manager.set_session_hooks(agent, None, None).unwrap();
            assert_eq!(active().await.1, json!([]));
        }
    }

    /// Como [`call`], com outro token (ou nenhum).
    async fn call_with(
        app: &Router,
        method: Method,
        uri: &str,
        body: Option<serde_json::Value>,
        token: Option<&str>,
    ) -> (StatusCode, serde_json::Value) {
        use tower::ServiceExt;
        let mut req = axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(token) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let req = req.body(axum::body::Body::from(body.map(|b| b.to_string()).unwrap_or_default())).unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    /// O que os plugins oficiais pediram à rede: método, endereço e corpo.
    type Sent = std::sync::Arc<std::sync::Mutex<Vec<(String, String, serde_json::Value)>>>;

    /// O roteador com os plugins de verdade e a rede falsa: `net` responde cada pedido com o status e o corpo.
    fn app_with_network(
        manager: &Manager,
        config: &Config,
        net: impl Fn(&str, &str, &serde_json::Value) -> (u16, Vec<u8>) + Send + Sync + 'static,
    ) -> (Router, Sent) {
        let sent = Sent::default();
        let log = sent.clone();
        let http: plugins::http::Sender = std::sync::Arc::new(move |call| {
            let auth = call.headers.iter().find(|(name, _)| name == "authorization").map(|(_, value)| value.to_str().unwrap().to_owned());
            assert_eq!(auth.as_deref(), Some("Bearer teste"), "todo pedido sai com o login");
            let body = call.body.as_deref().map(|b| serde_json::from_slice(b).unwrap()).unwrap_or_default();
            let (status, answer) = net(call.method.as_str(), call.url.as_str(), &body);
            log.lock().unwrap().push((call.method.to_string(), call.url.to_string(), body));
            Box::pin(async move { Ok(plugins::http::Answer { status, body: answer }) })
        });
        let options = plugins::host::HostOptions { http, login: Some("Bearer teste"), ..Default::default() };
        let app = router_parts(manager.clone(), config, services_for(manager, config), options).0;
        (app, sent)
    }

    fn ok(body: serde_json::Value) -> (u16, Vec<u8>) {
        (200, body.to_string().into_bytes())
    }

    fn repo_com_remote(path: PathBuf, remote: &str) -> PathBuf {
        std::fs::create_dir(&path).unwrap();
        for args in [&["init", "--quiet"][..], &["remote", "add", "origin", remote]] {
            let output = std::process::Command::new("git").args(args).current_dir(&path).output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        }
        path
    }

    #[tokio::test]
    async fn estado_dos_repositorios_filtra_projetos_e_atualiza_o_cache() {
        use tower::ServiceExt;

        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            limits: av_core::Limits { repo_status_secs: 42, ..av_core::Limits::default() },
            ..Config::for_tests()
        };
        let manager = Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), config.limits).unwrap();
        let (app, sent) = app_with_network(&manager, &config, |_, _, _| {
            ok(json!({ "data": {
                "viewer": { "login": "alguem" },
                "r0": { "defaultBranchRef": { "name": "main", "target": { "statusCheckRollup": { "state": "SUCCESS" } } },
                        "pullRequests": { "totalCount": 3 }, "issues": { "totalCount": 0 } },
                "r0_mine": { "issueCount": 0 },
                "r0_failing": { "issueCount": 0 },
                "r0_review": { "issueCount": 0 },
                "r1": null
            } }))
        });
        let sem_remote = dir.path().join("sem-remote");
        std::fs::create_dir(&sem_remote).unwrap();
        manager.add_project(sem_remote.to_str().unwrap(), None).unwrap();
        let azure = repo_com_remote(dir.path().join("azure"), "https://dev.azure.com/org/projeto/_git/repo");
        manager.add_project(azure.to_str().unwrap(), None).unwrap();
        let consultas = || sent.lock().unwrap().len();
        let rota = "/api/repos/status";
        let refresh = "/api/repos/status?refresh=true";
        assert_eq!(call(&app, Method::GET, rota, None).await, (StatusCode::OK, json!([])));
        assert_eq!(consultas(), 0);

        let projeto = repo_com_remote(dir.path().join("primeiro"), "https://github.com/org/primeiro.git");
        let primeiro = manager.add_project(projeto.to_str().unwrap(), None).unwrap();
        let outro = repo_com_remote(dir.path().join("outro"), "https://github.com/org/outro.git");
        for (header, value) in [(header::HOST, "example.com"), (header::ORIGIN, "https://example.com")] {
            let req = Request::builder().uri(rota).header(header, value).body(axum::body::Body::empty()).unwrap();
            assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);
        }
        assert_eq!(consultas(), 0);

        let (status, body) = call(&app, Method::GET, rota, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert_eq!(body[0]["project"]["id"], json!(primeiro.id));
        assert_eq!(body[0]["git"]["root"], primeiro.path);
        assert_eq!(body[0]["remote"]["repo"], "org/primeiro");
        assert_eq!(body[0]["remote"]["project_id"], json!(primeiro.id));
        assert_eq!(body[0]["remote"]["ci"], "success");
        assert_eq!(body[0]["remote"]["open_prs"], 3);
        assert_eq!(call(&app, Method::GET, rota, None).await, (status, body.clone()));
        assert_eq!(consultas(), 1);

        let (a, b) = tokio::join!(call(&app, Method::GET, refresh, None), call(&app, Method::GET, refresh, None));
        assert_eq!(a, (status, body));
        assert_eq!(b, a);
        assert_eq!(consultas(), 2);

        let segundo = manager.add_project(outro.to_str().unwrap(), None).unwrap();
        let (_, body) = call(&app, Method::GET, rota, None).await;
        let projetos = body.as_array().unwrap();
        assert_eq!(projetos.len(), 2);
        assert!(projetos.iter().any(|p| p["project"]["id"] == json!(segundo.id)));
        assert_eq!(projetos.iter().filter(|p| p["remote"]["error"].is_string()).count(), 1);
        assert_eq!(call(&app, Method::GET, rota, None).await, (StatusCode::OK, body));
        assert_eq!(consultas(), 3);
        manager.remove_project(primeiro.id).unwrap();
        let (_, body) = call(&app, Method::GET, rota, None).await;
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert_eq!(body[0]["project"]["id"], json!(segundo.id));
        assert_eq!(consultas(), 4);

        // O nome antigo da rota, com o campo de antes.
        let (_, old) = call(&app, Method::GET, "/api/github/status", None).await;
        assert_eq!(old[0]["github"], body[0]["remote"]);
        // Desligado, o provedor não é consultado e o projeto sai da lista.
        assert_eq!(call(&app, Method::POST, "/api/plugins/github/disable", None).await.0, StatusCode::OK);
        assert_eq!(call(&app, Method::GET, rota, None).await, (StatusCode::OK, json!([])));
        assert_eq!(consultas(), 4);

        let (status, system) = call(&app, Method::GET, "/api/system", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(system["limits"]["repo_status_secs"], 42);
        assert_eq!(system["limits"]["github_status_secs"], 42, "o nome antigo continua na resposta");
    }

    #[tokio::test]
    async fn estado_dos_repositorios_recupera_de_falha_geral_sem_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config::for_tests();
        let manager = Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), av_core::Limits::default()).unwrap();
        let first = std::sync::atomic::AtomicBool::new(true);
        let (app, _) = app_with_network(&manager, &config, move |_, _, _| {
            if first.swap(false, std::sync::atomic::Ordering::SeqCst) {
                return (502, Vec::new());
            }
            ok(json!({ "data": {
                "viewer": { "login": "alguem" },
                "r0": { "nameWithOwner": "org/projeto", "pullRequests": { "totalCount": 3 }, "issues": { "totalCount": 0 } },
                "r0_mine": { "issueCount": 0 }, "r0_failing": { "issueCount": 0 }, "r0_review": { "issueCount": 0 }
            } }))
        });
        let projeto = repo_com_remote(dir.path().join("projeto"), "https://github.com/org/projeto.git");
        manager.add_project(projeto.to_str().unwrap(), None).unwrap();
        let rota = "/api/repos/status";

        let (status, body) = call(&app, Method::GET, rota, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert!(body[0]["remote"]["error"].is_string());

        let (status, body) = call(&app, Method::GET, rota, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert!(body[0]["remote"]["error"].is_null());
        assert_eq!(body[0]["remote"]["open_prs"], 3);
    }

    #[tokio::test]
    async fn arquivos_do_projeto_e_da_worktree_isolada_sao_somente_leitura() {
        let tmp = tempfile::tempdir().unwrap();
        let root = av_core::paths::canonicalize(tmp.path()).unwrap();
        let project = root.join("projeto");
        let repo = git2::Repository::init(&project).unwrap();
        let author = git2::Signature::now("Teste", "teste@example.org").unwrap();
        let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
        repo.commit(Some("HEAD"), &author, &author, "início", &tree, &[]).unwrap();
        let mut task = context_task(&project, "isolada", None, false);
        let wt = root.join("isolada");
        task.worktree = Some(av_core::git::create_worktree(&project, &wt, &task.id.to_string()).unwrap());
        std::fs::write(project.join("texto"), "projeto").unwrap();
        std::fs::write(wt.join("texto"), "tarefa").unwrap();
        let store = av_core::Store::in_memory().unwrap();
        store.save_task(&task).unwrap();
        let manager = Manager::new(store).unwrap();
        let id = manager.add_project(project.to_str().unwrap(), None).unwrap().id;
        let app = router(manager, &Config::for_tests());
        for (scope, expected) in [(format!("projects/{id}"), "projeto"), (format!("tasks/{}", task.id), "tarefa")] {
            let uri = format!("/api/{scope}/file?path=texto");
            assert_eq!(call(&app, Method::PUT, &uri, Some(json!({"text":"outra"}))).await.0, StatusCode::METHOD_NOT_ALLOWED);
            let (status, body) = call(&app, Method::GET, &uri, None).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body, json!({"text":expected}));
        }
    }

    #[tokio::test]
    async fn abrir_no_editor_usa_o_editor_configurado_e_so_pastas_conhecidas() {
        let dir = std::env::temp_dir().join(format!("av-editor-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("args.txt");
        let script = av_fake_cli::sh(&dir.join("editor"), &format!("printf '%s ' \"$@\" > '{}'", av_fake_cli::sh_path(&log)));
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config { editor: vec![script.display().to_string(), "-n".into()], ..Config::for_tests() };
        let app = router(manager, &config);
        let project_dir = av_core::paths::canonicalize(&dir).unwrap().display().to_string();
        let (_, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project_dir }))).await;
        let uri = format!("/api/projects/{}/open-editor", project["id"].as_str().unwrap());
        let (status, body) = call(&app, Method::POST, &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let mut written = String::new();
        for _ in 0..50 {
            written = std::fs::read_to_string(&log).unwrap_or_default();
            if !written.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(written.trim(), format!("-n {project_dir}"));
        let unknown = format!("/api/projects/{}/open-editor", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &unknown, None).await.0, StatusCode::NOT_FOUND);
        let (_, system) = call(&app, Method::GET, "/api/system", None).await;
        let name = script.file_name().unwrap().to_string_lossy();
        assert!(system["editor"].as_str().unwrap().ends_with(&format!("{name} -n")), "{system}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn limpeza_automatica_apaga_as_tarefas_antigas_ao_subir() {
        let store = av_core::Store::in_memory().unwrap();
        let old: av_core::Task = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "antiga", "cwd": "/tmp", "status": "completed",
            "created_at": "2020-01-01T00:00:00Z", "started_at": null, "finished_at": "2020-01-01T00:00:00Z",
            "exit_code": 0, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null
        }))
        .unwrap();
        store.save_task(&old).unwrap();
        let limits = av_core::Limits { prune_days: Some(30), ..av_core::Limits::default() };
        let manager = Manager::with_limits(store, Default::default(), limits).unwrap();
        spawn_auto_prune(manager.clone());
        for _ in 0..50 {
            if manager.get_task(old.id).is_err() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(manager.get_task(old.id).is_err(), "a tarefa antiga deveria ter sido apagada");
    }

    #[tokio::test]
    async fn rotas_de_busca_uso_modelos_limpeza_e_exportacao() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config::for_tests();
        let app = router(manager, &config);
        assert_eq!(call(&app, Method::GET, "/api/search?q=login", None).await, (StatusCode::OK, json!([])));
        // Sem projetos cadastrados, a busca nas sessões locais nem lê o histórico.
        assert_eq!(call(&app, Method::GET, "/api/sessions/search?q=login&limit=5", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/sessions/search", None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::GET, "/api/stats/usage?days=7&tz_offset=-180", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/limits", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/usage?source=all", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/usage?source=x", None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::GET, "/api/sessions/stats", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/sessions/active?minutes=5", None).await, (StatusCode::OK, json!([])));
        let scan = run_job(&app, Method::POST, "/api/sessions/scan", None).await;
        assert_eq!((scan["kind"].as_str(), scan["status"].as_str()), (Some("sessions.scan"), Some("done")));
        assert_eq!(scan["result"], json!({ "files": 0, "updated": 0 }));
        assert_eq!(call(&app, Method::GET, "/api/sessions/codex/x/stats", None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::GET, "/api/templates", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/tools?days=7", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/tools?days=7&source=all", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/tools?source=x", None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::GET, "/api/stats/hours?days=7&source=all", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/hours?source=x", None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::GET, "/api/stats/top-tasks?days=30&limit=3", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/stats/presets?days=30", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/tasks/export.csv?sep=;", None).await.0, StatusCode::OK);
        assert_eq!(call(&app, Method::GET, "/api/tasks/export.csv?sep=x", None).await.0, StatusCode::BAD_REQUEST);
        let (status, body) = call(&app, Method::GET, "/api/stats/estimate?agent=codex&model=gpt-5", None).await;
        assert_eq!((status, &body["basis"], &body["samples"]), (StatusCode::OK, &json!("agent"), &json!(0)));
        assert_eq!(call(&app, Method::GET, "/api/stats/estimate", None).await.0, StatusCode::BAD_REQUEST);
        let (status, body) = call(&app, Method::POST, "/api/templates", Some(json!({ "name": "", "agent": "codex", "prompt": "x" }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        let (status, report) = call(&app, Method::POST, "/api/tasks/prune", Some(json!({ "days": 30, "dry_run": true }))).await;
        assert_eq!((status, report["tasks"].clone()), (StatusCode::OK, json!(0)));
        let unknown = format!("/api/tasks/{}/export", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &unknown, None).await.0, StatusCode::NOT_FOUND);
        let (status, _) = call(&app, Method::POST, "/api/sessions/codex/nao-existe/continue", Some(json!({ "prompt": "oi" }))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::POST, "/api/tasks/wait", Some(json!({ "ids": [] }))).await.0, StatusCode::BAD_REQUEST);
        let wait = json!({ "ids": [Uuid::new_v4()], "timeout_secs": 1 });
        assert_eq!(call(&app, Method::POST, "/api/tasks/wait", Some(wait)).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::GET, "/api/tasks/activity", None).await, (StatusCode::OK, json!([])));
        assert_eq!(call(&app, Method::GET, "/api/prompts/favorites", None).await, (StatusCode::OK, json!([])));
        let saved = call(&app, Method::PUT, "/api/prompts/favorites", Some(json!([" revise o PR ", "Revise  o pr", "", "rode os testes"]))).await;
        assert_eq!(saved, (StatusCode::OK, json!(["revise o PR", "rode os testes"])));
        assert_eq!(call(&app, Method::GET, "/api/prompts/favorites", None).await.1, json!(["revise o PR", "rode os testes"]));
        let patch = format!("/api/tasks/{}/patch", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &patch, None).await.0, StatusCode::NOT_FOUND);
        let start = format!("/api/tasks/{}/start-now", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &start, None).await.0, StatusCode::NOT_FOUND);
        let index = format!("/api/projects/{}/file-index", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &index, None).await.0, StatusCode::NOT_FOUND);
        let annotate = format!("/api/tasks/{}/annotate", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &annotate, Some(json!({ "pinned": true }))).await.0, StatusCode::NOT_FOUND);
        let (status, report) = call(&app, Method::GET, "/api/worktrees", None).await;
        assert_eq!((status, report["open"].clone()), (StatusCode::OK, json!([])));
        let comment = format!("/api/tasks/{}/source/comment", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &comment, Some(json!({ "body": "oi" }))).await.0, StatusCode::NOT_FOUND);
        let (status, bundle) = call(&app, Method::GET, "/api/config/export", None).await;
        assert_eq!((status, bundle["version"].clone()), (StatusCode::OK, json!(1)));
        let (status, report) = call(&app, Method::POST, "/api/config/import", Some(bundle)).await;
        assert_eq!(status, StatusCode::OK, "{report}");
        let (status, _) = call(&app, Method::POST, "/api/config/import", Some(json!({ "version": 9 }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let run = format!("/api/templates/{}/run", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &run, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn duplicar_preset_e_modelo_pela_api() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config::for_tests();
        let app = router(manager, &config);
        let body = json!({ "name": "Poeta", "agent": "codex", "instructions": "Em versos." });
        let (_, preset) = call(&app, Method::POST, "/api/presets", Some(body)).await;
        let uri = format!("/api/presets/{}/duplicate", preset["id"].as_str().unwrap());
        let (status, copy) = call(&app, Method::POST, &uri, None).await;
        assert_eq!(status, StatusCode::CREATED, "{copy}");
        assert_eq!((&copy["name"], &copy["instructions"]), (&json!("Poeta (cópia)"), &json!("Em versos.")));
        assert_ne!(copy["id"], preset["id"]);
        assert_eq!(call(&app, Method::POST, &uri, None).await.1["name"], "Poeta (cópia 2)");
        let missing = format!("/api/presets/{}/duplicate", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &missing, None).await.0, StatusCode::NOT_FOUND);

        let body = json!({ "name": "Rodar testes", "agent": "codex", "prompt": "rode os testes" });
        let (_, template) = call(&app, Method::POST, "/api/templates", Some(body)).await;
        let uri = format!("/api/templates/{}/duplicate", template["id"].as_str().unwrap());
        let (status, copy) = call(&app, Method::POST, &uri, None).await;
        assert_eq!(status, StatusCode::CREATED, "{copy}");
        assert_eq!((&copy["name"], &copy["prompt"]), (&json!("Rodar testes (cópia)"), &json!("rode os testes")));
        let missing = format!("/api/templates/{}/duplicate", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &missing, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn trabalho_continuo_grava_a_politica_e_so_o_token_mestre_alcanca() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let project = manager.add_project(dir.path().to_str().unwrap(), None).unwrap().id;
        manager.create_work_item(project, av_core::work::WorkKind::Task, av_core::work::WorkFields { title: "Antiga".into(), ..Default::default() }).unwrap();
        let app = router(manager, &Config::for_tests());
        let uri = format!("/api/projects/{project}/work/continuous");
        let (status, state) = call(&app, Method::GET, &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{state}");
        assert_eq!((&state["policy"]["mode"], &state["policy"]["sources"], &state["clock"]), (&json!("off"), &json!(["local"]), &json!(false)));
        let (status, state) = call(&app, Method::PUT, &uri, Some(json!({ "mode": "simulate", "per_hour": 1, "since": "2020-01-01T00:00:00Z" }))).await;
        assert_eq!(status, StatusCode::OK, "{state}");
        assert_ne!(state["policy"]["since"], json!("2020-01-01T00:00:00Z"), "a data de início é do daemon");
        assert_eq!(state["decisions"][0]["reason"], json!("baseline"));
        assert_eq!(call(&app, Method::PUT, &uri, Some(json!({ "mode": "active", "per_hour": 0 }))).await.0, StatusCode::BAD_REQUEST);
        let missing = format!("/api/projects/{}/work/continuous", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &missing, None).await.0, StatusCode::NOT_FOUND);
        let every: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, token) = scoped_token(&app, &every).await;
        assert_eq!(call_with(&app, Method::GET, &uri, None, Some(&token)).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call_with(&app, Method::PUT, &uri, Some(json!({ "mode": "active" })), Some(&token)).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn trabalho_planejado_salva_arvore_e_anexa_descendentes_atomicamente() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let project = manager.add_project(dir.path().to_str().unwrap(), None).unwrap();
        let app = router(manager, &Config::for_tests());
        let collection = format!("/api/projects/{}/work", project.id);

        let (status, body) = call(&app, Method::POST, &collection, Some(json!({
            "kind": "epic", "title": "Épico", "children": [
                {"kind": "feature", "title": "Válida"},
                {"kind": "feature", "title": "Inválida", "children": [{"kind": "task", "title": " "}]}
            ]
        }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(call(&app, Method::GET, &collection, None).await, (StatusCode::OK, json!([])));

        let (status, root) = call(&app, Method::POST, &collection, Some(json!({
            "kind": "epic", "title": "Épico", "children": [
                {"kind": "feature", "title": "Funcionalidade", "description": "Detalhes",
                 "criteria": ["Conferir"], "children": [{"kind": "task", "title": "Tarefa"}]}
            ]
        }))).await;
        assert_eq!(status, StatusCode::OK, "{root}");
        assert_eq!(root["kind"], "epic");
        assert_eq!(root["title"], "Épico");
        assert!(root.get("children").is_none());
        let detail = format!("{collection}/{}", root["id"].as_str().unwrap());
        let (status, before) = call(&app, Method::GET, &collection, None).await;
        assert_eq!(status, StatusCode::OK, "{before}");
        let items = before.as_array().unwrap();
        assert_eq!(items.len(), 3, "{before}");
        let feature = items.iter().find(|item| item["kind"] == "feature").unwrap();
        let task = items.iter().find(|item| item["kind"] == "task").unwrap();
        assert_eq!(feature["parent_id"], root["id"]);
        assert_eq!(feature["description"], "Detalhes");
        assert_eq!(feature["criteria"], json!(["Conferir"]));
        assert_eq!(task["parent_id"], feature["id"]);
        assert_eq!(task["description"], "");
        assert_eq!(task["criteria"], json!([]));
        assert!(items.iter().all(|item| item["status"] == "open" && item["execution_id"].is_null()));

        let (status, body) = call(&app, Method::PUT, &detail, Some(json!({
            "title": "Edição recusada", "children": [
                {"kind": "feature", "title": "Válida"},
                {"kind": "task", "title": "Tarefa não é filha de épico"}
            ]
        }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(call(&app, Method::GET, &collection, None).await, (StatusCode::OK, before.clone()));

        let (status, updated) = call(&app, Method::PUT, &detail, Some(json!({
            "title": "Épico revisado", "children": [{"kind": "feature", "title": "Nova funcionalidade"}]
        }))).await;
        assert_eq!(status, StatusCode::OK, "{updated}");
        assert_eq!(updated["id"], root["id"]);
        assert_eq!(updated["title"], "Épico revisado");
        assert_eq!(updated["revision"], 2);
        let (status, after) = call(&app, Method::GET, &collection, None).await;
        assert_eq!(status, StatusCode::OK, "{after}");
        let items = after.as_array().unwrap();
        assert_eq!(items.len(), 4, "{after}");
        assert!(items.contains(feature) && items.contains(task));
        let child = items.iter().find(|item| item["title"] == "Nova funcionalidade").unwrap();
        assert_eq!(child["parent_id"], root["id"]);
    }

    #[tokio::test]
    async fn trabalho_planejado_limita_descendentes_na_arvore_inteira() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let project = manager.add_project(dir.path().to_str().unwrap(), None).unwrap();
        let app = router(manager, &Config::for_tests());
        let collection = format!("/api/projects/{}/work", project.id);
        let plan = |tasks| json!({
            "kind": "epic", "title": "Épico", "children": [
                {"kind": "feature", "title": "Primeira", "children": vec![json!({"kind": "task", "title": "Tarefa"}); tasks]},
                {"kind": "feature", "title": "Segunda"}
            ]
        });
        let (status, body) = call(&app, Method::POST, &collection, Some(plan(99))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(call(&app, Method::GET, &collection, None).await, (StatusCode::OK, json!([])));

        let (status, root) = call(&app, Method::POST, &collection, Some(plan(98))).await;
        assert_eq!(status, StatusCode::OK, "{root}");
        let (status, items) = call(&app, Method::GET, &collection, None).await;
        assert_eq!(status, StatusCode::OK, "{items}");
        assert_eq!(items.as_array().unwrap().len(), 101);
    }

    #[tokio::test]
    async fn navegador_de_pastas_lista_subpastas_com_o_token_mestre() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config::for_tests();
        let app = router(manager, &config);
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("app")).unwrap();
        std::fs::create_dir(root.path().join(".git-oculto")).unwrap();
        let path = root.path().display().to_string();
        let uri = format!("/api/projects/browse?path={}", path.replace(' ', "%20"));

        let (status, listing) = call(&app, Method::GET, &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{listing}");
        assert_eq!(listing["dirs"], json!([{ "name": "app", "path": av_core::paths::canonicalize(root.path().join("app")).unwrap().display().to_string() }]));
        assert_eq!(listing["path"], av_core::paths::canonicalize(root.path()).unwrap().display().to_string());

        // Caminho que não existe é recusado com a mesma mensagem do cadastro.
        let (status, body) = call(&app, Method::GET, "/api/projects/browse?path=/nao/existe/av", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        // Sem o token mestre, nenhuma pasta do host.
        let (status, _) = call_with(&app, Method::GET, &uri, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn workspace_so_mestre_muda_vinculos_origem_e_ferramentas() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager, &Config::for_tests());
        let (_, token) = scoped_token(&app, &["projects:read", "projects:write"]).await;
        let (_, project) = call(
            &app,
            Method::POST,
            "/api/projects",
            Some(json!({ "path": std::env::temp_dir() })),
        )
        .await;
        let id = project["id"].as_str().unwrap();
        let body = json!({"name":"Loja", "projects":[id]});
        let path = "/api/workspaces";
        let (status, _) = call_with(&app, Method::POST, path, Some(body.clone()), Some(&token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, mut space) = call(&app, Method::POST, path, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{space}");
        assert_eq!(space["primary_for"], json!([id]));
        let uri = format!("{path}/{}", space["id"].as_str().unwrap());
        let (status, _) = call_with(&app, Method::POST, &format!("{uri}/chats"), Some(json!({})), Some(&token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call_with(&app, Method::GET, "/api/projects/discover?path=.", None, Some(&token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        space["name"] = json!("Loja nova");
        let (status, saved) = call_with(&app, Method::PUT, &uri, Some(space), Some(&token)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        for (field, value) in [("projects", json!([])), ("skills", json!(["x"])), ("shared_folders", json!(true)),
            ("connections", json!(["x"]))] {
            let mut update = saved.clone();
            update[field] = value;
            let (status, _) = call_with(&app, Method::PUT, &uri, Some(update), Some(&token)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{field}");
        }
        let (status, _) = call_with(&app, Method::DELETE, &format!("/api/projects/{id}"), None, Some(&token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let source = format!("/api/projects/{id}/workspace-source");
        let (status, _) = call_with(&app, Method::PUT, &source, Some(json!(null)), Some(&token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call_with(&app, Method::DELETE, &uri, None, Some(&token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::OK);
        let (_, projects) = call(&app, Method::GET, "/api/projects", None).await;
        assert_eq!(projects[0]["id"], id);
    }

    #[tokio::test]
    async fn projects_and_task_routes() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config::for_tests();
        let app = router(manager, &config);
        let dir = av_core::paths::canonicalize(std::env::temp_dir()).unwrap().display().to_string();

        let (status, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": dir }))).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(project["path"], dir);
        let (status, _) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": dir }))).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let (_, list) = call(&app, Method::GET, "/api/projects", None).await;
        assert_eq!(list.as_array().unwrap().len(), 1);
        let uri = format!("/api/projects/{}", project["id"].as_str().unwrap());
        let (status, git) = call(&app, Method::GET, &format!("{uri}/git"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(git.is_null() || git["root"].is_string());
        // A pasta temporária não tem remote; sem board configurado, nenhuma fonte de itens.
        let (status, sources) = call(&app, Method::GET, &format!("{uri}/integrations"), None).await;
        assert_eq!((status, sources), (StatusCode::OK, json!([])));
        let (status, body) = call(&app, Method::GET, &format!("{uri}/work-items?provider=github&q=x"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body["error"].as_str().unwrap().contains("GitHub"), "{body}");
        let unknown = format!("/api/projects/{}/work-items?provider=github", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &unknown, None).await.0, StatusCode::NOT_FOUND);

        // Os provedores já vêm ligados, e a configuração de cada um é a do plugin.
        let (status, providers) = call(&app, Method::GET, "/api/providers", None).await;
        assert_eq!(status, StatusCode::OK);
        let on: Vec<_> = providers.as_array().unwrap().iter().map(|p| (p["id"].as_str().unwrap(), p["enabled"].as_bool().unwrap())).collect();
        assert_eq!(on, [("github", true), ("azure_devops", true), ("ai-memory", true), ("code-index", true)]);
        let config = "/api/plugins/azure-devops/config";
        let board = json!({ "organization": "contoso", "project": "Projeto Exemplo", "team": "EQUIPE", "backlog": "requirements" });
        let (status, saved) = call(&app, Method::PUT, config, Some(board)).await;
        assert_eq!((status, &saved["values"]["team"]), (StatusCode::OK, &json!("EQUIPE")), "{saved}");
        // Com o board salvo, o Azure DevOps vale para qualquer projeto.
        let (_, sources) = call(&app, Method::GET, &format!("{uri}/integrations"), None).await;
        assert_eq!((&sources[0]["provider"], &sources[0]["label"], &sources[0]["sprint"]),
            (&json!("azure_devops"), &json!("contoso/Projeto Exemplo/EQUIPE"), &json!(true)), "{sources}");
        let bad = json!({ "backlog": "outro" });
        assert_eq!(call(&app, Method::PUT, config, Some(bad)).await.0, StatusCode::BAD_REQUEST);
        // O que o esquema não vê, o plugin recusa ao salvar, com o motivo; o que valia continua.
        for bad in [json!({ "organization": "contoso" }), json!({ "board": "https://dev.azure.com/contoso" }), json!({ "current_sprint": true })] {
            let (status, why) = call(&app, Method::PUT, config, Some(bad.clone())).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{bad} {why}");
        }
        assert_eq!(call(&app, Method::GET, config, None).await.1["values"]["team"], "EQUIPE");
        // Desligado, a fonte some e o motivo é dito; não tem pasta para remover nem as extensões do sandbox.
        assert_eq!(call(&app, Method::POST, "/api/plugins/azure-devops/disable", None).await.0, StatusCode::OK);
        assert_eq!(call(&app, Method::GET, &format!("{uri}/integrations"), None).await.1, json!([]));
        let (status, off) = call(&app, Method::GET, &format!("{uri}/work-items?provider=azure_devops"), None).await;
        assert_eq!((status, &off["code"]), (StatusCode::CONFLICT, &json!("provider_off")));
        assert_eq!(call(&app, Method::PUT, "/api/plugins/github/extensions", Some(json!({ "interval_secs": 90 }))).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&app, Method::GET, &format!("{uri}/git"), None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NOT_FOUND);

        let (status, counts) = call(&app, Method::GET, "/api/tasks/counts", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(counts["completed"], 0);
        assert_eq!(counts["review"], 0);

        // Filtros do quadro: válidos respondem, inválidos dão 400 e projeto desconhecido 404.
        let filtered = "/api/tasks?limit=5&project=none&agent=codex&status=review&q=x&since=2026-01-01T00:00:00Z";
        let (status, list) = call(&app, Method::GET, filtered, None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list, json!([]));
        assert_eq!(call(&app, Method::GET, "/api/tasks/counts?project=none&q=x", None).await.0, StatusCode::OK);
        for bad in ["agent=gpt", "status=parada", "since=ontem", "project=abc"] {
            let (status, body) = call(&app, Method::GET, &format!("/api/tasks?{bad}"), None).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
            assert!(body["error"].is_string());
        }
        let unknown = format!("/api/tasks/counts?project={}", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &unknown, None).await.0, StatusCode::NOT_FOUND);
        let missing = format!("/api/tasks/{}", Uuid::new_v4());
        assert_eq!(call(&app, Method::DELETE, &missing, None).await.0, StatusCode::NOT_FOUND);
        let page = format!("/api/tasks?before={}", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &page, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn entregas_da_tarefa_listam_e_tentam_de_novo() {
        let store = av_core::Store::in_memory().unwrap();
        let task: av_core::Task = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/tmp", "status": "blocked",
            "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
        }))
        .unwrap();
        store.save_task(&task).unwrap();
        let app = router(Manager::new(store).unwrap(), &Config::for_tests());
        let uri = format!("/api/tasks/{}/deliveries", task.id);
        assert_eq!(call(&app, Method::GET, &uri, None).await, (StatusCode::OK, json!([])));
        // Nada em aberto: tentar de novo só acerta o estado.
        assert_eq!(call(&app, Method::POST, &format!("{uri}/retry"), None).await, (StatusCode::OK, json!([])));
        let (_, after) = call(&app, Method::GET, &format!("/api/tasks/{}", task.id), None).await;
        assert_eq!(after["status"], "completed");
        let missing = format!("/api/tasks/{}/deliveries/retry", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &missing, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn filtro_roots_conta_so_as_tarefas_principais() {
        let store = av_core::Store::in_memory().unwrap();
        let task = |parent: Option<Uuid>| {
            let id = Uuid::new_v4();
            serde_json::from_value::<av_core::Task>(json!({
                "id": id, "agent": "claude_code", "prompt": "p", "cwd": "/proj", "status": "completed",
                "created_at": chrono::Utc::now().to_rfc3339(), "started_at": null, "finished_at": null, "exit_code": 0,
                "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
                "parent_id": parent, "root_id": parent.unwrap_or(id)
            }))
            .unwrap()
        };
        let root = task(None);
        store.save_task(&root).unwrap();
        store.save_task(&task(Some(root.id))).unwrap();
        store.save_task(&task(Some(root.id))).unwrap();
        let config = Config::for_tests();
        let app = router(Manager::new(store).unwrap(), &config);
        let completed = |uri: &'static str| {
            let app = app.clone();
            async move { call(&app, Method::GET, uri, None).await.1["completed"].clone() }
        };
        assert_eq!(completed("/api/tasks/counts").await, 3);
        assert_eq!(completed("/api/tasks/counts?roots=true").await, 1);
        assert_eq!(completed("/api/tasks/counts?roots=false").await, 2);
        let (_, list) = call(&app, Method::GET, "/api/tasks?roots=true", None).await;
        assert_eq!(list.as_array().unwrap().iter().map(|t| t["id"].clone()).collect::<Vec<_>>(), [json!(root.id)]);
        assert_eq!(call(&app, Method::GET, "/api/tasks/counts?roots=talvez", None).await.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn chats_ficam_fora_da_lista_e_o_shell_so_abre_em_pastas_conhecidas() {
        let project = std::env::temp_dir().join(format!("av-painel-{}", Uuid::new_v4()));
        std::fs::create_dir_all(project.join("sub")).unwrap();
        let project = av_core::paths::canonicalize(project).unwrap();
        let store = av_core::Store::in_memory().unwrap();
        let mut chat = serde_json::from_value::<av_core::Task>(json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "oi", "cwd": project, "status": "completed",
            "created_at": chrono::Utc::now().to_rfc3339(), "started_at": null, "finished_at": null, "exit_code": 0,
            "session_id": null, "cost_usd": null, "summary": null, "retry_of": null, "chat": true
        }))
        .unwrap();
        store.save_task(&chat).unwrap();
        let manager = Manager::new(store).unwrap();
        manager.add_project(project.to_str().unwrap(), None).unwrap();
        let config = Config::for_tests();
        let app = router(manager, &config);
        let ids = |body: &serde_json::Value| body.as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        let (_, list) = call(&app, Method::GET, "/api/tasks", None).await;
        assert!(ids(&list).is_empty());
        let (_, counts) = call(&app, Method::GET, "/api/tasks/counts", None).await;
        assert_eq!(counts["completed"], 0);
        let (_, chats) = call(&app, Method::GET, "/api/tasks?chat=true", None).await;
        assert_eq!(ids(&chats), vec![chat.id.to_string()]);
        assert_eq!(call(&app, Method::GET, "/api/tasks?chat=talvez", None).await.0, StatusCode::BAD_REQUEST);

        let (status, promoted) = call(&app, Method::POST, &format!("/api/tasks/{}/promote", chat.id), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(promoted.get("chat").is_none());
        let (_, list) = call(&app, Method::GET, "/api/tasks", None).await;
        chat.spec.chat = false;
        assert_eq!(ids(&list), vec![chat.id.to_string()]);

        let shell = |cwd: &std::path::Path| Some(json!({ "agent": null, "cwd": cwd, "session_id": null, "cols": 80, "rows": 24 }));
        let (status, _) = call(&app, Method::POST, "/api/terminals", shell(&std::env::temp_dir())).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, info) = call(&app, Method::POST, "/api/terminals", shell(&project.join("sub"))).await;
        assert_eq!(status, StatusCode::CREATED, "{info}");
        assert!(info["agent"].is_null());
        let id = info["id"].as_str().unwrap();
        assert_eq!(call(&app, Method::POST, &format!("/api/terminals/{id}/close"), None).await.0, StatusCode::NO_CONTENT);
        std::fs::remove_dir_all(project).ok();
    }

    #[tokio::test]
    async fn shutdown_pela_api_so_com_o_token_mestre_e_nunca_no_daemon_do_app() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let (app, _, stop, ..) = router_parts(manager.clone(), &Config::for_tests(), services_for(&manager, &Config::for_tests()), Default::default());
        let stop = stop.expect("aviso de parada");
        let (status, _) = call_with(&app, Method::POST, "/api/shutdown", None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, body) = call(&app, Method::POST, "/api/shutdown", None).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        // O aviso fica guardado até o `serve` esperar por ele.
        tokio::time::timeout(std::time::Duration::from_secs(1), stop.notified()).await.expect("o serve seria avisado");

        let owned = Config { api_shutdown: false, ..Config::for_tests() };
        let (app, _, stop, ..) = router_parts(manager.clone(), &owned, services_for(&manager, &owned), Default::default());
        assert!(stop.is_none());
        let (status, body) = call(&app, Method::POST, "/api/shutdown", None).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(body["error"].as_str().unwrap().contains("app"), "{body}");
    }

    #[tokio::test]
    async fn toda_resposta_traz_a_versao_do_daemon() {
        use tower::ServiceExt;
        let app = router(Manager::new(av_core::Store::in_memory().unwrap()).unwrap(), &Config::for_tests());
        // Até a recusa sem token: a CLI avisa da versão mesmo quando o token está errado.
        for uri in ["/api/health", "/api/tasks"] {
            let req = axum::http::Request::builder().uri(uri).header(header::HOST, "127.0.0.1:7317").body(axum::body::Body::empty()).unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.headers()[VERSION_HEADER], env!("CARGO_PKG_VERSION"), "{uri}");
        }
    }

    #[tokio::test]
    async fn health_traz_tarefas_ouvintes_e_tamanho_do_banco() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config::for_tests();
        let app = router(manager.clone(), &config);
        let _listening = manager.subscribe();
        manager.note_bus_lag(3);
        let mut tally = av_core::formats::Tally::default();
        tally.line(Some("token_usage_v2".into()), &[]);
        tally.line(None, &[]);
        manager.note_formats(AgentKind::Codex, av_core::formats::FormatSource::Session, tally);
        let (status, body) = call(&app, Method::GET, "/api/health", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["ok"], true);
        assert_eq!(body["tasks"]["running"], 0);
        assert_eq!(body["tasks"]["queued"], 0);
        assert_eq!(body["subscribers"], 1);
        assert_eq!(body["bus_lagged"], 3);
        assert!(body["db_bytes"].as_u64().unwrap() > 0);
        assert!(body["uptime_secs"].is_number());
        assert_eq!(body["terminals"], 0);
        assert_eq!(body["unknown_lines"], 1);
        assert_eq!(body["formats"][0]["agent"], "codex");
        assert_eq!(body["formats"][0]["source"], "session");
        assert_eq!(body["formats"][0]["lines"], 2);
        assert_eq!(body["formats"][0]["unknown_types"][0]["name"], "token_usage_v2");
        let (_, system) = call(&app, Method::GET, "/api/system", None).await;
        assert_eq!(system["formats"][0]["unknown_lines"], 1);
    }

    #[tokio::test]
    async fn mcp_de_tarefa_que_so_le_nao_entrega_nem_aceita_delegacao() {
        // A tarefa fica agendada e nenhuma CLI roda; o binário só precisa existir (o CI não tem `claude`).
        let bin = std::env::current_exe().unwrap();
        let manager = Manager::with_binaries(
            av_core::Store::in_memory().unwrap(),
            [(av_core::AgentKind::ClaudeCode, bin)].into(),
        )
        .unwrap();
        let config = Config::for_tests();
        let app = router(manager.clone(), &config);
        // Sem um índice de código configurado a ajuda não cria o preset; o que já existe continua valendo.
        let (status, _) = call(&app, Method::POST, "/api/help/assistant", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(!manager.has_help_assistant().unwrap());
        manager.ensure_help_assistant().unwrap();
        let (status, body) = call(&app, Method::POST, "/api/help/assistant", None).await;
        assert_eq!(status, StatusCode::OK);
        let preset = &body["preset"];
        assert_eq!(preset["plugin_tools"], json!(["code-index"]), "o plugin que conhece o código");
        // Sem projeto, a conversa roda numa pasta própria do assistente, criada pela rota.
        let dir = PathBuf::from(body["cwd"].as_str().unwrap());
        assert!(dir.is_dir(), "{dir:?}");
        let task = manager
            .submit(av_core::TaskSpec {
                preset_id: Some(preset["id"].as_str().unwrap().parse().unwrap()),
                // Agendada: fica na fila e nenhuma CLI roda no teste.
                start_at: Some(chrono::Utc::now() + chrono::Duration::days(1)),
                ..serde_json::from_value(json!({ "agent": "claude_code", "prompt": "onde fica o login?", "cwd": dir, "autonomy": "read_only" })).unwrap()
            })
            .unwrap();
        let uri = format!("/mcp/{}", task.id);
        let token = manager.issue_task_token_for_tests(task.id);
        let rpc = |id: u32, method: &str, params: serde_json::Value| {
            Some(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
        };
        let (_, body) = call_with(&app, Method::POST, &uri, rpc(1, "tools/list", json!({})), Some(&token)).await;
        // Só as perguntas ao usuário: nenhuma delas delega nem escreve.
        assert!(body["result"]["tools"].as_array().unwrap().iter().all(|t| t["name"].as_str().unwrap().starts_with("question_")), "{body}");
        let delegate = rpc(2, "tools/call", json!({ "name": "delegate", "arguments": { "agent": "claude", "prompt": "x" } }));
        let (_, body) = call_with(&app, Method::POST, &uri, delegate, Some(&token)).await;
        assert_eq!(body["result"]["isError"], true);
        assert_eq!(body["result"]["content"][0]["text"], "esta tarefa não pode delegar");
        let other = rpc(3, "tools/call", json!({ "name": "search_code", "arguments": {} }));
        let (_, body) = call_with(&app, Method::POST, &uri, other, Some(&token)).await;
        assert_eq!(body["result"]["content"][0]["text"], "ferramenta desconhecida: search_code");
        let _ = manager.cancel(task.id);
    }

    #[tokio::test]
    async fn mcp_responde_o_handshake_e_lista_as_ferramentas() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config::for_tests();
        let app = router(manager.clone(), &config);
        let mcp_task = Uuid::new_v4();
        let uri = format!("/mcp/{mcp_task}");
        let token = manager.issue_task_token_for_tests(mcp_task);
        let rpc = |id: u32, method: &str, params: serde_json::Value| {
            Some(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
        };

        let init = rpc(1, "initialize", json!({ "protocolVersion": "2025-03-26", "capabilities": {} }));
        let (status, body) = call_with(&app, Method::POST, &uri, init, Some(&token)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["id"], 1);
        assert_eq!(body["result"]["protocolVersion"], "2025-03-26");
        assert!(body["result"]["capabilities"]["tools"].is_object());

        // Notificação não tem resposta.
        let note = Some(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        assert_eq!(call_with(&app, Method::POST, &uri, note, Some(&token)).await.0, StatusCode::ACCEPTED);

        let (_, body) = call_with(&app, Method::POST, &uri, rpc(2, "tools/list", json!({})), Some(&token)).await;
        let names: Vec<&str> =
            body["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"delegate") && names.contains(&"wait") && names.contains(&"merge"));
        assert_eq!(body["result"]["tools"][1]["inputSchema"]["type"], "object");

        // Erro de ferramenta volta como resultado, para o agent ler; método estranho é erro RPC.
        let delegate = rpc(3, "tools/call", json!({ "name": "delegate", "arguments": { "agent": "claude", "prompt": "x" } }));
        let (status, body) = call_with(&app, Method::POST, &uri, delegate, Some(&token)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["isError"], true);
        assert!(body["result"]["content"][0]["text"].as_str().unwrap().contains("tarefa não encontrada"));
        let (_, body) = call_with(&app, Method::POST, &uri, rpc(4, "resources/list", json!({})), Some(&token)).await;
        assert_eq!(body["error"]["code"], -32601);

        let (status, system) = call(&app, Method::GET, "/api/system", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(system["addr"], DEFAULT_ADDR);
        assert_eq!(system["limits"]["max_depth"], 2);
        assert!(system["limits"]["max_running"].is_null());
        assert!(system["limits"]["prune_days"].is_null());
        assert_eq!(system["limits"]["bot_runs_per_hour"], av_core::BOT_RUNS_PER_HOUR);
        assert!(system["check_suites"].as_array().unwrap().iter()
            .any(|s| s["value"] == "cargo" && s["label"] == "cargo test --locked"), "a lista das suítes vem do daemon");
        assert!(system["pid"].is_number() && system["worktrees"].is_string());
        assert!(system["mcp_url"].is_null(), "só `serve` liga a orquestração");
        assert_eq!((&system["session_scan_secs"], &system["session_watch_secs"]), (&json!(0), &json!(0)));

        // Presets: já vêm alguns prontos; criar, editar e apagar pela API.
        let (_, presets) = call(&app, Method::GET, "/api/presets", None).await;
        assert!(presets.as_array().unwrap().iter().any(|p| p["name"] == "Tech lead"));
        let body = json!({ "name": "Poeta", "agent": "codex", "instructions": "Em versos." });
        let (status, preset) = call(&app, Method::POST, "/api/presets", Some(body.clone())).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!((&preset["autonomy"], &preset["delegates_to"]), (&json!("full"), &json!([])));
        assert_eq!(call(&app, Method::POST, "/api/presets", Some(body)).await.0, StatusCode::CONFLICT);
        let uri = format!("/api/presets/{}", preset["id"].as_str().unwrap());
        let edited = json!({ "name": "Poeta", "agent": "omp" });
        let (status, preset) = call(&app, Method::PUT, &uri, Some(edited.clone())).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(preset["agent"], "omp");
        let bad = json!({ "name": "claude", "agent": "omp" });
        assert_eq!(call(&app, Method::PUT, &uri, Some(bad)).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&app, Method::PUT, &uri, Some(edited)).await.0, StatusCode::NOT_FOUND);

        let tree = format!("/api/tasks/{}/tree", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &tree, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn etiquetas_contam_e_filtram_a_lista() {
        let store = av_core::Store::in_memory().unwrap();
        for (i, labels) in [json!(["bug", "sprint-12"]), json!(["bug"]), json!([])].into_iter().enumerate() {
            let task: av_core::Task = serde_json::from_value(json!({
                "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/proj",
                "status": "completed", "created_at": format!("2026-11-24T10:0{i}:00Z"),
                "started_at": null, "finished_at": null, "exit_code": 0, "session_id": null,
                "cost_usd": null, "summary": null, "retry_of": null, "labels": labels,
            }))
            .unwrap();
            store.save_task(&task).unwrap();
        }
        let manager = Manager::new(store).unwrap();
        let config = Config::for_tests();
        let app = router(manager, &config);
        let (status, labels) = call(&app, Method::GET, "/api/labels", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(labels, json!([{ "label": "bug", "count": 2 }, { "label": "sprint-12", "count": 1 }]));
        let (_, list) = call(&app, Method::GET, "/api/tasks?label=Sprint-12", None).await;
        assert_eq!(list.as_array().map(Vec::len), Some(1));
        let (_, counts) = call(&app, Method::GET, "/api/tasks/counts?label=bug", None).await;
        assert_eq!(counts["completed"], json!(2));
        let (status, _) = call(&app, Method::GET, "/api/tasks?label=a/b", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn rotas_de_comunicacao_entre_agents() {
        use av_core::comms::CommsEvent;
        let store = av_core::Store::in_memory().unwrap();
        let (root, child) = (Uuid::new_v4(), Uuid::new_v4());
        for (id, parent, prompt) in [(root, None, "Coordene a revisão"), (child, Some(root), "Revise o módulo de custo\nmais detalhes")] {
            let task: av_core::Task = serde_json::from_value(json!({
                "id": id, "agent": "claude_code", "prompt": prompt, "cwd": "/proj",
                "status": "completed", "created_at": "2026-11-24T10:00:00Z",
                "started_at": null, "finished_at": null, "exit_code": 0, "session_id": null,
                "cost_usd": null, "summary": null, "retry_of": null,
                "parent_id": parent, "root_id": parent.map(|_| root),
            }))
            .unwrap();
            store.save_task(&task).unwrap();
        }
        let at = chrono::Utc::now();
        let file = av_core::store::SessionFile { path: "/s.jsonl".into(), size: 1, mtime: 1, offset: 1, state: Default::default(), skipped: false, parent: None, root: None };
        let sent = CommsEvent::Sent { key: Some("m1".into()), to: "b".into(), body: Some("oi".into()), failed: false, encrypted: false, at };
        let lost = CommsEvent::Sent { key: Some("m2".into()), to: "c".into(), body: Some("alô".into()), failed: false, encrypted: false, at };
        let got = CommsEvent::Received { key: Some("m1".into()), from: Some("a".into()), from_session: None, handback: false, body: Some("oi".into()), delivered_at: at, read_at: Some(at), delivery: None, encrypted: false };
        let claude = av_core::model::AgentKind::ClaudeCode;
        let project = std::env::temp_dir();
        let project = project.to_str().unwrap();
        store.save_session_chunk(claude, "a", Some(project), Some("Sessão A"), &file, false, &Default::default(), &[sent, lost]).unwrap();
        // Sessão indexada de uma pasta que não é (mais) projeto cadastrado.
        store.save_session_chunk(claude, "fora", Some("/sem-projeto"), Some("Fora"), &file, false, &Default::default(), &[]).unwrap();
        // Chegou e ainda não foi lida: também é pendente.
        let unread = CommsEvent::Received { key: Some("m3".into()), from: Some("c".into()), from_session: None, handback: false, body: Some("ei".into()), delivered_at: at, read_at: None, delivery: Some("d3".into()), encrypted: false };
        store.save_session_chunk(claude, "b", None, None, &file, false, &Default::default(), &[got, unread]).unwrap();
        let config = Config::for_tests();
        let manager = Manager::new(store).unwrap();
        manager.add_project(project, None).unwrap();
        let app = router(manager, &config);

        let (status, view) = call(&app, Method::GET, &format!("/api/tasks/{child}/comms"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(view["parents"][0]["parent"], json!({ "kind": "task", "id": root }));
        assert_eq!(view["parents"][0]["label"], json!("Revise o módulo de custo"));
        let (_, tree) = call(&app, Method::GET, &format!("/api/comms/tree?task={child}"), None).await;
        assert_eq!(tree["nodes"].as_array().map(Vec::len), Some(2));
        assert_eq!(tree["root"]["id"], json!(root));

        let (_, view) = call(&app, Method::GET, "/api/sessions/claude_code/a/comms", None).await;
        let statuses: Vec<_> = view["messages"].as_array().unwrap().iter().map(|m| (m["id"].clone(), m["status"].clone(), m["to"]["id"].clone())).collect();
        assert!(statuses.contains(&(json!("m1"), json!("read"), json!("b"))), "{statuses:?}");
        let (_, pending) = call(&app, Method::GET, "/api/comms/pending", None).await;
        let mut pending: Vec<_> = pending.as_array().unwrap().iter().map(|m| (m["id"].clone(), m["status"].clone(), m["to"]["id"].clone())).collect();
        pending.sort_by_key(|p| p.0.to_string());
        assert_eq!(pending, [(json!("m2"), json!("sent"), json!(null)), (json!("m3"), json!("delivered"), json!("b"))]);
        let (_, tree) = call(&app, Method::GET, "/api/comms/tree?agent=claude_code&id=a", None).await;
        assert_eq!(tree["nodes"][0]["label"], json!("Sessão A"));

        // Sessões indexadas abrem pelo índice, inclusive as que a lista não mostra.
        let (status, info) = call(&app, Method::GET, "/api/sessions/claude_code/a/info", None).await;
        assert_eq!((status, &info["title"], &info["parent"]), (StatusCode::OK, &json!("Sessão A"), &json!(null)));
        assert_eq!(call(&app, Method::GET, "/api/sessions/claude_code/nenhuma/info", None).await.0, StatusCode::NOT_FOUND);
        // Fora dos projetos cadastrados, o índice não abre a sessão.
        assert_eq!(call(&app, Method::GET, "/api/sessions/claude_code/fora/info", None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::GET, "/api/sessions/claude_code/fora", None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::GET, "/api/comms/tree", None).await.0, StatusCode::BAD_REQUEST);
        let missing = format!("/api/tasks/{}/comms", Uuid::new_v4());
        assert_eq!(call(&app, Method::GET, &missing, None).await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn rotas_das_regras_de_etiqueta() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config::for_tests();
        let app = router(manager, &config);
        assert_eq!(call(&app, Method::GET, "/api/label-rules", None).await, (StatusCode::OK, json!([])));
        let rules = json!([{ "label": "Testes", "prompt_contains": " teste ", "agent": "codex" }]);
        let saved = call(&app, Method::PUT, "/api/label-rules", Some(rules)).await;
        let expected = json!([{ "label": "testes", "prompt_contains": "teste", "agent": "codex" }]);
        assert_eq!(saved, (StatusCode::OK, expected.clone()));
        assert_eq!(call(&app, Method::GET, "/api/label-rules", None).await, (StatusCode::OK, expected));
        // Regra sem condição é recusada com a mensagem do daemon.
        let (status, body) = call(&app, Method::PUT, "/api/label-rules", Some(json!([{ "label": "x" }]))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }

    #[tokio::test]
    async fn rotas_dos_niveis_de_modelo() {
        let app = router(Manager::new(av_core::Store::in_memory().unwrap()).unwrap(), &Config::for_tests());
        for method in [Method::GET, Method::PUT] {
            assert!(crate::scopes::required(&method, "/api/model-levels").is_none(), "só o token mestre");
        }
        let (_, mut levels) = call(&app, Method::GET, "/api/model-levels", None).await;
        assert_eq!(levels["light"]["model"], "haiku");
        levels["light"] = json!({ "agent": "omp", "model": "barato/x" });
        assert_eq!(call(&app, Method::PUT, "/api/model-levels", Some(levels.clone())).await.0, StatusCode::OK);
        let saved = call(&app, Method::GET, "/api/model-levels", None).await.1;
        assert_eq!((&saved["light"]["agent"], &saved["light"]["model"], &saved["strong"]["model"]), (&json!("omp"), &json!("barato/x"), &json!("opus")));
        // Viraria uma opção no argv da CLI.
        levels["light"]["model"] = json!("--x");
        assert_eq!(call(&app, Method::PUT, "/api/model-levels", Some(levels)).await.0, StatusCode::BAD_REQUEST);
    }

    #[cfg(unix)]
    async fn wait_service(app: &Router, id: &str, status: &str) -> serde_json::Value {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            let (_, body) = call(app, Method::GET, &format!("/api/services/{id}"), None).await;
            if body["status"] == status {
                return body;
            }
            assert!(std::time::Instant::now() < deadline, "serviço não chegou a {status}: {body}");
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    #[cfg(unix)]
    async fn wait_pid_file(path: &std::path::Path) -> i32 {
        for _ in 0..300 {
            if let Some(pid) = std::fs::read_to_string(path).ok().and_then(|t| t.trim().parse().ok()) {
                return pid;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("o serviço não gravou {}", path.display());
    }

    #[cfg(unix)]
    fn alive(pid: i32) -> bool {
        // SAFETY: sinal 0 só confere se o processo existe.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    // Só no Unix: os comandos dos serviços são sh POSIX (e o teste sinaliza o grupo), e o shell do daemon é um
    // só por processo (no Windows, o PowerShell); o Windows tem os próprios em `tests/shell_windows.rs`.
    #[cfg(unix)]
    #[tokio::test]
    async fn servicos_rodam_param_pelo_grupo_e_reiniciam() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("projeto");
        std::fs::create_dir_all(project.join("api")).unwrap();
        std::fs::write(project.join(".env"), "# ambiente\nFOO=arquivo\nBAR=\"arquivo\"\n").unwrap();
        std::os::unix::fs::symlink(dir.path(), project.join("fora")).unwrap();
        let project = av_core::paths::canonicalize(project).unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config { service_stop_secs: 1, ..Config::for_tests() };
        let services = services_for(&manager, &config);
        let app = router_parts(manager.clone(), &config, services.clone(), plugins::host::HostOptions::default()).0;
        let (_, created) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project }))).await;
        let project_id = created["id"].as_str().unwrap().to_owned();
        let list_uri = format!("/api/projects/{project_id}/services");
        let mut bus = manager.subscribe();
        let create = |body: serde_json::Value| {
            let (app, uri) = (app.clone(), list_uri.clone());
            async move {
                let (status, body) = call(&app, Method::POST, &uri, Some(body)).await;
                assert_eq!(status, StatusCode::CREATED, "{body}");
                body["id"].as_str().unwrap().to_owned()
            }
        };
        let action = |id: &str, what: &str| {
            let (app, uri) = (app.clone(), format!("/api/services/{id}/{what}"));
            async move { call(&app, Method::POST, &uri, None).await }
        };

        // Termina sozinho: `exited` com o código, o ambiente do arquivo sob o da configuração e a pasta.
        let body = json!({
            "name": "Eco", "command": "echo \"$FOO-$BAR\"; pwd; exit 3", "cwd": "api",
            "env_file": ".env", "env": { "BAR": "config" }
        });
        let (status, eco) = call(&app, Method::POST, &list_uri, Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{eco}");
        assert_eq!((&eco["status"], &eco["pid"], &eco["exit_code"], &eco["started_at"]), (&json!("stopped"), &json!(null), &json!(null), &json!(null)));
        assert_eq!((&eco["cwd"], &eco["env"]["BAR"]), (&json!("api"), &json!("config")));
        let eco_id = eco["id"].as_str().unwrap().to_owned();
        let (status, started) = action(&eco_id, "start").await;
        assert_eq!(status, StatusCode::OK, "{started}");
        assert!(started["started_at"].is_string());
        let done = wait_service(&app, &eco_id, "exited").await;
        assert_eq!((&done["exit_code"], &done["pid"]), (&json!(3), &json!(null)));
        match services.pty(eco_id.parse().unwrap()).unwrap().attach() {
            terminal::Attach::Exited(scrollback, 3) => {
                let out = String::from_utf8_lossy(&scrollback);
                assert!(out.contains("arquivo-config"), "{out}");
                assert!(out.contains(&format!("{}/api", project.display())), "{out}");
            }
            _ => panic!("a execução deveria ter terminado com 3"),
        }
        let mut changes = 0;
        while let Ok(msg) = bus.try_recv() {
            changes += matches!(msg, av_core::BusMessage::ServicesChanged) as usize;
        }
        assert!(changes >= 3, "criar, iniciar e terminar avisam o barramento ({changes})");

        // Ignora SIGTERM (e os filhos herdam): o stop espera o prazo e mata o grupo inteiro com SIGKILL.
        let teimoso = create(json!({ "name": "Teimoso", "command": "trap '' TERM; sleep 300 & echo $! > teimoso.pid; sleep 300" })).await;
        assert_eq!(action(&teimoso, "start").await.0, StatusCode::OK);
        let child = wait_pid_file(&project.join("teimoso.pid")).await;
        let running = wait_service(&app, &teimoso, "running").await;
        assert!(running["pid"].is_number());
        assert_eq!(action(&teimoso, "start").await.0, StatusCode::CONFLICT);
        let before = std::time::Instant::now();
        let (status, stopped) = action(&teimoso, "stop").await;
        assert_eq!(status, StatusCode::OK, "{stopped}");
        assert!(before.elapsed() >= std::time::Duration::from_secs(1));
        assert_eq!((&stopped["status"], &stopped["pid"]), (&json!("stopped"), &json!(null)));
        assert!(stopped["exit_code"].is_number());
        assert!(!alive(child), "o filho em segundo plano sobreviveu ao stop");

        // Reiniciar troca o processo, mata o grupo antigo e começa outro fluxo de log.
        let termo = create(json!({ "name": "Termo", "command": "sleep 300 & echo $! > termo.pid; echo rodada; wait" })).await;
        let (_, first) = action(&termo, "start").await;
        let old_child = wait_pid_file(&project.join("termo.pid")).await;
        let old_pty = services.pty(termo.parse().unwrap()).unwrap();
        std::fs::remove_file(project.join("termo.pid")).unwrap();
        let (status, second) = action(&termo, "restart").await;
        assert_eq!(status, StatusCode::OK, "{second}");
        assert_eq!(second["status"], "starting");
        assert_ne!(first["pid"], second["pid"]);
        assert!(!alive(old_child));
        assert!(matches!(old_pty.attach(), terminal::Attach::Exited(..)), "o fluxo antigo recebe exit");
        let new_child = wait_pid_file(&project.join("termo.pid")).await;
        assert_ne!(new_child, old_child);

        // Apagar um serviço rodando para o processo antes.
        assert_eq!(call(&app, Method::DELETE, &format!("/api/services/{termo}"), None).await.0, StatusCode::NO_CONTENT);
        assert!(!alive(new_child));
        assert_eq!(call(&app, Method::GET, &format!("/api/services/{termo}"), None).await.0, StatusCode::NOT_FOUND);
        assert_eq!(action(&termo, "start").await.0, StatusCode::NOT_FOUND);

        // Pasta fora do projeto: `..` é recusado ao salvar; um link para fora, ao iniciar.
        let (status, _) = call(&app, Method::POST, &list_uri, Some(json!({ "name": "X", "command": "true", "cwd": "../" }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let fora = create(json!({ "name": "Fora", "command": "true", "cwd": "fora" })).await;
        let (status, body) = action(&fora, "start").await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].as_str().unwrap().contains("fora da pasta do projeto"), "{body}");
        let env_fora = create(json!({ "name": "Env fora", "command": "true", "env_file": "fora/x.env" })).await;
        std::fs::write(dir.path().join("x.env"), "A=1\n").unwrap();
        assert_eq!(action(&env_fora, "start").await.0, StatusCode::BAD_REQUEST);

        let (_, list) = call(&app, Method::GET, &list_uri, None).await;
        let names: Vec<_> = list.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_owned()).collect();
        assert_eq!(names, ["Eco", "Env fora", "Fora", "Teimoso"]);
        let (_, system) = call(&app, Method::GET, "/api/system", None).await;
        assert_eq!(system["service_stop_secs"], 1);

        // Remover o projeto para os serviços dele.
        let ultimo = create(json!({ "name": "Último", "command": "sleep 300 & echo $! > ultimo.pid; wait" })).await;
        assert_eq!(action(&ultimo, "start").await.0, StatusCode::OK);
        let last_child = wait_pid_file(&project.join("ultimo.pid")).await;
        assert_eq!(call(&app, Method::DELETE, &format!("/api/projects/{project_id}"), None).await.0, StatusCode::NO_CONTENT);
        assert!(!alive(last_child));
        assert_eq!(call(&app, Method::GET, "/api/services", None).await, (StatusCode::OK, json!([])));
        assert_eq!(services.running(), 0);
    }

    #[tokio::test]
    async fn inicio_aguarda_exclusao_antes_de_ler_a_configuracao() {
        let root = tempfile::tempdir().unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config::for_tests();
        let services = services_for(&manager, &config);
        let app = router_parts(manager.clone(), &config, services.clone(), Default::default()).0;
        let (_, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": root.path() }))).await;
        let id = project["id"].as_str().unwrap();
        let (status, service) = call(&app, Method::POST, &format!("/api/projects/{id}/services"),
            Some(json!({ "name": "API", "command": "exec sleep 300" }))).await;
        assert_eq!(status, StatusCode::CREATED);
        let service_id = service["id"].as_str().unwrap().parse::<Uuid>().unwrap();
        let guard = services.lifecycle().write().await;
        let start = format!("/api/services/{service_id}/start");
        let mut starting = Box::pin(call(&app, Method::POST, &start, None));
        assert!(tokio::time::timeout(std::time::Duration::from_millis(100), &mut starting).await.is_err());
        manager.delete_service(service_id).unwrap();
        drop(guard);
        let status = starting.await.0;
        services.stop_all().await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(services.pty(service_id).is_none());
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn consumo_do_daemon_e_dos_servicos_pelo_grupo() {
        let dir = tempfile::tempdir().unwrap();
        let project = av_core::paths::canonicalize(dir.path()).unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager, &service_config());
        let (_, created) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project }))).await;
        let list_uri = format!("/api/projects/{}/services", created["id"].as_str().unwrap());

        // Sem serviço: só o daemon, com memória e sem CPU na primeira amostra.
        let (status, usage) = call(&app, Method::GET, "/api/usage", None).await;
        assert_eq!(status, StatusCode::OK, "{usage}");
        assert!(usage["daemon"]["rss_bytes"].as_u64().unwrap() > 0, "{usage}");
        assert_eq!(usage["daemon"]["cpu_percent"], json!(null));
        assert_eq!(usage["services"], json!({}));
        assert!(usage["sampled_at"].is_string());

        // O shell esperando dois `sleep` em segundo plano: três processos no grupo (com `wait`, o shell não
        // troca a si mesmo pelo último comando).
        let body = json!({ "name": "Dorme", "command": "sleep 300 & echo $! > filho.pid; sleep 300 & wait" });
        let (status, svc) = call(&app, Method::POST, &list_uri, Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{svc}");
        let id = svc["id"].as_str().unwrap().to_owned();
        assert_eq!(call(&app, Method::POST, &format!("/api/services/{id}/start"), None).await.0, StatusCode::OK);
        wait_pid_file(&project.join("filho.pid")).await;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let entry = loop {
            let (_, usage) = call(&app, Method::GET, "/api/usage", None).await;
            let entry = usage["services"][&id].clone();
            if entry["processes"].as_u64().is_some_and(|n| n >= 3) {
                break entry;
            }
            assert!(std::time::Instant::now() < deadline, "o grupo não chegou a 3 processos: {usage}");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        };
        assert_eq!(entry["processes"], 3, "{entry}");
        assert!(entry["rss_bytes"].as_u64().unwrap() > 0, "{entry}");

        // Depois do cache: a CPU sai da diferença entre amostras, nunca negativa.
        tokio::time::sleep(usage::CACHE_TTL + std::time::Duration::from_millis(100)).await;
        let (_, usage) = call(&app, Method::GET, "/api/usage", None).await;
        assert!(usage["services"][&id]["cpu_percent"].as_f64().is_some_and(|c| c >= 0.0), "{usage}");
        assert!(usage["daemon"]["cpu_percent"].as_f64().is_some_and(|c| c >= 0.0), "{usage}");

        // Parado, some da resposta na hora (o cache vale só para o mesmo conjunto de serviços).
        assert_eq!(call(&app, Method::POST, &format!("/api/services/{id}/stop"), None).await.0, StatusCode::OK);
        let (_, usage) = call(&app, Method::GET, "/api/usage", None).await;
        assert_eq!(usage["services"], json!({}), "{usage}");
    }

    fn service_config() -> Config {
        Config { service_stop_secs: 1, service_health_secs: 1, ..Config::for_tests() }
    }

    #[tokio::test]
    async fn segundo_daemon_nao_toca_nas_tarefas_do_primeiro() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("agent-vision.db");
        // O primeiro daemon: banco aberto, porta ocupada e uma tarefa rodando.
        let first = av_core::Store::open(&db_path).unwrap();
        let running: av_core::Task = serde_json::from_value(json!({
            "id": uuid::Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/proj",
            "status": "running", "created_at": "2026-11-24T10:00:00Z", "session_id": "s",
        }))
        .unwrap();
        first.save_task(&running).unwrap();
        let taken = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let status = || first.get_task(running.id).unwrap().unwrap().status;

        // Mesma porta: falha no bind, antes de abrir o banco.
        let same_port = Config { addr: taken.local_addr().unwrap(), db_path: db_path.clone(), ..service_config() };
        let err = serve(same_port, std::future::pending()).await.unwrap_err().to_string();
        assert!(err.contains("não deu para ouvir"), "{err}");
        assert_eq!(status(), av_core::TaskStatus::Running);

        // Outra porta, mesmo banco: a trava do banco recusa.
        let other_port = Config { addr: "127.0.0.1:0".parse().unwrap(), db_path, ..service_config() };
        let err = serve(other_port, std::future::pending()).await.unwrap_err().to_string();
        assert!(err.contains("já está em uso"), "{err}");
        assert_eq!(status(), av_core::TaskStatus::Running);
    }

    /// Servidor HTTP local de teste: `/health` responde 200 ou 503 conforme `healthy`; `/redir`
    /// redireciona para `/health`.
    #[cfg(unix)] // Só o teste de serviço com sh POSIX usa.
    async fn health_server(healthy: std::sync::Arc<std::sync::atomic::AtomicBool>) -> std::net::SocketAddr {
        use std::sync::atomic::Ordering;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new()
            .route(
                "/health",
                get(move || {
                    let healthy = healthy.clone();
                    async move {
                        if healthy.load(Ordering::SeqCst) { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE }
                    }
                }),
            )
            .route(
                "/redir",
                get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/health")]) }),
            );
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        addr
    }

    // Só no Unix: os comandos dos serviços são sh POSIX (e o teste sinaliza o grupo), e o shell do daemon é um
    // só por processo (no Windows, o PowerShell); o Windows tem os próprios em `tests/shell_windows.rs`.
    #[cfg(unix)]
    #[tokio::test]
    async fn servico_mostra_a_porta_do_log_e_alterna_entre_running_e_ready_pela_saude() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("projeto");
        std::fs::create_dir_all(&project).unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = service_config();
        // Intervalo curto só no teste; pela variável de ambiente o mínimo é 1 s.
        let services = Services::new(manager.clone(), std::time::Duration::from_secs(1), std::time::Duration::from_millis(100));
        let app = router_parts(manager.clone(), &config, services.clone(), plugins::host::HostOptions::default()).0;
        let (_, created) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project }))).await;
        let project_id = created["id"].as_str().unwrap().to_owned();
        let healthy = std::sync::Arc::new(AtomicBool::new(false));
        let addr = health_server(healthy.clone()).await;

        // A marca do Spring sai com cor no meio; o serviço segue vivo.
        let body = json!({
            "name": "API",
            "command": "printf 'INFO \\033[32mTomcat\\033[0m started on port(s): 4321 (http)\\n'; sleep 300",
            "health_url": format!("http://127.0.0.1:{}/health", addr.port()),
        });
        let (status, api) = call(&app, Method::POST, &format!("/api/projects/{project_id}/services"), Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{api}");
        assert_eq!(api["port"], json!(null));
        let id = api["id"].as_str().unwrap().to_owned();
        let mut bus = manager.subscribe();
        assert_eq!(call(&app, Method::POST, &format!("/api/services/{id}/start"), None).await.0, StatusCode::OK);

        // Sem saúde respondendo 2xx: `running`, já com a porta.
        let running = wait_service(&app, &id, "running").await;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut running = running;
        while running["port"].is_null() {
            assert!(std::time::Instant::now() < deadline, "a porta não apareceu: {running}");
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            running = call(&app, Method::GET, &format!("/api/services/{id}"), None).await.1;
        }
        assert_eq!(running["port"], 4321);
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(call(&app, Method::GET, &format!("/api/services/{id}"), None).await.1["status"], "running");

        // Saúde 2xx: `ready`; parou de responder: volta para `running`.
        healthy.store(true, Ordering::SeqCst);
        let ready = wait_service(&app, &id, "ready").await;
        assert_eq!((&ready["port"], ready["pid"].is_number()), (&json!(4321), true));
        healthy.store(false, Ordering::SeqCst);
        wait_service(&app, &id, "running").await;
        let mut changes = 0;
        while let Ok(msg) = bus.try_recv() {
            changes += matches!(msg, av_core::BusMessage::ServicesChanged) as usize;
        }
        assert!(changes >= 4, "start, running, porta, ready e volta avisam o barramento ({changes})");

        // `ready` conta como rodando: parar funciona e a porta some com o processo.
        healthy.store(true, Ordering::SeqCst);
        wait_service(&app, &id, "ready").await;
        assert_eq!(services.running(), 1);
        let (status, stopped) = call(&app, Method::POST, &format!("/api/services/{id}/stop"), None).await;
        assert_eq!(status, StatusCode::OK, "{stopped}");
        assert_eq!((&stopped["status"], &stopped["port"], &stopped["pid"]), (&json!("stopped"), &json!(null), &json!(null)));

        // Redirecionamento não é seguido (mesmo para um endereço local): nunca fica `ready`.
        let body = json!({
            "name": "Redireciona",
            "command": "sleep 300",
            "health_url": format!("http://localhost:{}/redir", addr.port()),
        });
        let (_, redir) = call(&app, Method::POST, &format!("/api/projects/{project_id}/services"), Some(body)).await;
        let redir_id = redir["id"].as_str().unwrap().to_owned();
        assert_eq!(call(&app, Method::POST, &format!("/api/services/{redir_id}/start"), None).await.0, StatusCode::OK);
        wait_service(&app, &redir_id, "running").await;
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        assert_eq!(call(&app, Method::GET, &format!("/api/services/{redir_id}"), None).await.1["status"], "running");

        // Host que não é local é recusado ao salvar.
        let body = json!({ "name": "Fora", "command": "true", "health_url": "http://exemplo.com/health" });
        let (status, _) = call(&app, Method::POST, &format!("/api/projects/{project_id}/services"), Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        services.stop_all().await;
        let (_, system) = call(&app, Method::GET, "/api/system", None).await;
        assert_eq!(system["service_health_secs"], 1);
    }

    #[tokio::test]
    async fn sugestoes_perfis_e_resolucao_de_arquivo_do_stack_trace() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("loja");
        let source = project.join("api/src/main/java/com/x");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("Pedido.java"), "class Pedido {}").unwrap();
        std::fs::write(
            project.join("api/pom.xml"),
            "<project><artifactId>api</artifactId><build><plugins><plugin>\
             <artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build></project>",
        )
        .unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager, &service_config());
        let (_, created) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project }))).await;
        let id = created["id"].as_str().unwrap().to_owned();

        let (status, list) = call(&app, Method::GET, &format!("/api/projects/{id}/services/suggestions"), None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(
            list,
            json!([{ "name": "api", "command": "mvn spring-boot:run", "cwd": "api", "env": {}, "profile": "java-spring", "source": "api/pom.xml" }])
        );
        // Só sugere: nada foi salvo.
        assert_eq!(call(&app, Method::GET, &format!("/api/projects/{id}/services"), None).await.1, json!([]));

        let (status, profiles) = call(&app, Method::GET, "/api/service-profiles", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(profiles[0]["id"], "java-spring");
        assert!(profiles[0]["stack_frame"]["pattern"].as_str().unwrap().contains("(?<file>"));
        assert!(profiles[0]["stack_frame"]["library"].as_array().unwrap().contains(&json!("java.")));
        // Formatos de linha de log, que o app usa para colorir e compactar o log.
        for profile in profiles.as_array().unwrap() {
            let lines = profile["log_lines"].as_array().unwrap();
            if matches!(profile["id"].as_str(), Some("java" | "java-spring")) {
                assert!(!lines.is_empty(), "{profile}");
            }
            assert!(lines.iter().all(|l| l.as_str().unwrap().contains("(?<level>")), "{profile}");
        }

        let resolve = |query: &str| {
            let (app, uri) = (app.clone(), format!("/api/projects/{id}/resolve-source?profile=java-spring&{query}"));
            async move { call(&app, Method::GET, &uri, None).await }
        };
        assert_eq!(
            resolve("symbol=com.x.Pedido&file=Pedido.java").await,
            (StatusCode::OK, json!({ "path": "api/src/main/java/com/x/Pedido.java" }))
        );
        // Classe de biblioteca, nome com caminho, `..` e link para fora: 404, nunca um caminho fora.
        assert_eq!(resolve("symbol=org.springframework.boot.SpringApplication&file=SpringApplication.java").await.0, StatusCode::NOT_FOUND);
        assert_eq!(resolve("symbol=com.x.Pedido&file=..%2F..%2FPedido.java").await.0, StatusCode::NOT_FOUND);
        assert_eq!(resolve("symbol=..%2F..%2Fetc.passwd&file=passwd.java").await.0, StatusCode::NOT_FOUND);
        let fora = dir.path().join("fora/com/y");
        std::fs::create_dir_all(&fora).unwrap();
        std::fs::write(fora.join("Segredo.java"), "x").unwrap();
        if av_fake_cli::symlink(&fora, &project.join("api/src/main/java/com/y")) {
            assert_eq!(resolve("symbol=com.y.Segredo&file=Segredo.java").await.0, StatusCode::NOT_FOUND);
        }
        assert_eq!(
            call(&app, Method::GET, &format!("/api/projects/{}/resolve-source?profile=java-spring&symbol=a.B&file=B.java", uuid::Uuid::new_v4()), None).await.0,
            StatusCode::NOT_FOUND
        );
    }

    // Só no Unix: os comandos dos serviços são sh POSIX (e o teste sinaliza o grupo), e o shell do daemon é um
    // só por processo (no Windows, o PowerShell); o Windows tem os próprios em `tests/shell_windows.rs`.
    #[cfg(unix)]
    #[tokio::test]
    async fn preparacao_roda_antes_no_mesmo_pty_e_falha_impede_o_principal() {
        async fn aviso_de_sugestoes(rx: &mut tokio::sync::broadcast::Receiver<av_core::BusMessage>, id: &str) {
            let project_id = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                loop {
                    if let av_core::BusMessage::ServiceSuggestionsChanged { project_id } = rx.recv().await.unwrap() {
                        return project_id;
                    }
                }
            })
            .await
            .expect("a preparação deve avisar quando termina");
            assert_eq!(project_id.to_string(), id);
        }

        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("projeto com espaço");
        std::fs::create_dir_all(project.join("gera dor")).unwrap();
        std::fs::create_dir_all(project.join("api")).unwrap();
        let project = av_core::paths::canonicalize(project).unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = service_config();
        let services = services_for(&manager, &config);
        let app = router_parts(manager.clone(), &config, services.clone(), plugins::host::HostOptions::default()).0;
        let (_, created) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project }))).await;
        let project_id = created["id"].as_str().unwrap().to_owned();
        let list_uri = format!("/api/projects/{project_id}/services");
        let create = |body: serde_json::Value| {
            let (app, uri) = (app.clone(), list_uri.clone());
            async move {
                let (status, body) = call(&app, Method::POST, &uri, Some(body)).await;
                assert_eq!(status, StatusCode::CREATED, "{body}");
                body["id"].as_str().unwrap().to_owned()
            }
        };
        let action = |id: &str, what: &str| {
            let (app, uri) = (app.clone(), format!("/api/services/{id}/{what}"));
            async move { call(&app, Method::POST, &uri, None).await }
        };
        let scrollback = |id: &str| match services.pty(id.parse().unwrap()).unwrap().attach() {
            terminal::Attach::Exited(bytes, _) => String::from_utf8_lossy(&bytes).into_owned(),
            terminal::Attach::Running(bytes, _) => String::from_utf8_lossy(&bytes).into_owned(),
        };

        // Roda antes, na pasta dela (com espaço), com o mesmo ambiente; a saída fica no mesmo log.
        let id = create(json!({
            "name": "Gerado", "command": "cat \"../gera dor/marca.txt\"; echo \"principal:$FOO\"; exit 4", "cwd": "api",
            "env": { "FOO": "valor" },
            "prepare": { "command": "sleep 1; echo \"preparo:$FOO\"; pwd; echo gerado > marca.txt", "cwd": "gera dor" }
        }))
        .await;
        let mut rx = manager.subscribe();
        let (status, started) = action(&id, "start").await;
        assert_eq!((status, &started["status"]), (StatusCode::OK, &json!("preparing")), "{started}");
        assert!(started["pid"].is_number());
        while let Ok(msg) = rx.try_recv() {
            assert!(!matches!(msg, av_core::BusMessage::ServiceSuggestionsChanged { .. }));
        }
        aviso_de_sugestoes(&mut rx, &project_id).await;
        let done = wait_service(&app, &id, "exited").await;
        assert_eq!(done["exit_code"], 4);
        let out = scrollback(&id);
        assert!(out.contains("preparo:valor"), "{out}");
        assert!(out.contains(&format!("{}/gera dor", project.display())), "{out}");
        assert!(out.contains("gerado") && out.contains("principal:valor"), "{out}");
        assert!(out.find("preparo:").unwrap() < out.find("principal:").unwrap());

        // Preparação que falha: `exited` com o código dela e o principal não roda.
        let falha = create(json!({
            "name": "Falha", "command": "touch rodou.txt",
            "prepare": { "command": "echo quebrou; exit 7" }
        }))
        .await;
        action(&falha, "start").await;
        aviso_de_sugestoes(&mut rx, &project_id).await;
        let done = wait_service(&app, &falha, "exited").await;
        assert_eq!(done["exit_code"], 7);
        assert!(!project.join("rodou.txt").exists());

        // Só a preparação: termina em `exited` com o código dela e não sobe o serviço.
        let so = create(json!({
            "name": "Só prepara", "command": "touch principal.txt",
            "prepare": { "command": "echo x >> conta.txt", "every_start": false }
        }))
        .await;
        let (status, body) = action(&so, "prepare").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        aviso_de_sugestoes(&mut rx, &project_id).await;
        assert_eq!(wait_service(&app, &so, "exited").await["exit_code"], 0);
        assert!(!project.join("principal.txt").exists());
        // Sem `every_start`, a preparação que já deu certo não roda de novo no start.
        action(&so, "start").await;
        wait_service(&app, &so, "exited").await;
        assert!(project.join("principal.txt").exists());
        assert_eq!(std::fs::read_to_string(project.join("conta.txt")).unwrap(), "x\n");
        // Serviço sem preparação: 400.
        let sem = create(json!({ "name": "Sem", "command": "true" })).await;
        assert_eq!(action(&sem, "prepare").await.0, StatusCode::BAD_REQUEST);

        // Parar durante a preparação para o grupo inteiro (inclusive o filho em segundo plano).
        let lento = create(json!({
            "name": "Lento", "command": "touch lento.txt",
            "prepare": { "command": "sleep 300 & echo $! > prep.pid; wait" }
        }))
        .await;
        action(&lento, "start").await;
        let child = wait_pid_file(&project.join("prep.pid")).await;
        assert_eq!(call(&app, Method::GET, &format!("/api/services/{lento}"), None).await.1["status"], "preparing");
        assert_eq!(services.running(), 1, "preparando conta como processo");
        let (status, stopped) = action(&lento, "stop").await;
        assert_eq!((status, &stopped["status"], &stopped["pid"]), (StatusCode::OK, &json!("stopped"), &json!(null)));
        assert!(!alive(child));
        assert!(!project.join("lento.txt").exists());
        aviso_de_sugestoes(&mut rx, &project_id).await;

        // Preparação que dá certo leva o serviço adiante: `starting` e depois `running`.
        let sobe = create(json!({ "name": "Sobe", "command": "sleep 300", "prepare": { "command": "true" } })).await;
        action(&sobe, "start").await;
        let running = wait_service(&app, &sobe, "running").await;
        assert!(running["pid"].is_number());
        services.stop_all().await;
    }

    #[tokio::test]
    async fn toda_rota_exige_o_token_mestre_menos_a_saude() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let config = Config { allowed_origins: vec!["http://localhost:1420".into()], ..Config::for_tests() };
        let app = router(manager, &config);
        let unauthorized = (StatusCode::UNAUTHORIZED, json!({ "error": "credencial ausente ou inválida", "code": "unauthorized" }));
        assert_eq!(call_with(&app, Method::GET, "/api/tasks", None, None).await, unauthorized);
        assert_eq!(call_with(&app, Method::GET, "/api/tasks", None, Some("errado")).await, unauthorized);
        let quase = &TEST_TOKEN[..TEST_TOKEN.len() - 1];
        assert_eq!(call_with(&app, Method::GET, "/api/tasks", None, Some(quase)).await.0, StatusCode::UNAUTHORIZED);
        let terminal = json!({ "cwd": "/tmp", "agent": "" });
        assert_eq!(call_with(&app, Method::POST, "/api/terminals", Some(terminal), None).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, Method::GET, "/api/tasks", None).await.0, StatusCode::OK);

        // A saúde é livre, mas sem o token só diz que está no ar.
        let (status, health) = call_with(&app, Method::GET, "/api/health", None, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(health, json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }));
        let (_, health) = call(&app, Method::GET, "/api/health", None).await;
        assert!(health["uptime_secs"].is_number() && health["tasks"].is_object(), "{health}");

        // Origem permitida não dispensa o token, e o token não dispensa a origem.
        use tower::ServiceExt;
        let request = |origin: &str, token: Option<&str>| {
            let mut req = Request::builder().uri("/api/tasks").header(header::HOST, "127.0.0.1:7317").header(header::ORIGIN, origin);
            if let Some(token) = token {
                req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
            }
            req.body(axum::body::Body::empty()).unwrap()
        };
        let status = |req: Request| async { app.clone().oneshot(req).await.unwrap().status() };
        assert_eq!(status(request("http://localhost:1420", None)).await, StatusCode::UNAUTHORIZED);
        assert_eq!(status(request("http://localhost:1420", Some(TEST_TOKEN))).await, StatusCode::OK);
        assert_eq!(status(request("https://example.com", Some(TEST_TOKEN))).await, StatusCode::FORBIDDEN);

        // O preflight do navegador passa sem credencial e libera o cabeçalho `Authorization`.
        let preflight = Request::builder()
            .method(Method::OPTIONS)
            .uri("/api/tasks")
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::ORIGIN, "http://localhost:1420")
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
            .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
            .body(axum::body::Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(preflight).await.unwrap();
        assert!(resp.status().is_success(), "{}", resp.status());
        let allowed = resp.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS].to_str().unwrap().to_ascii_lowercase();
        assert!(allowed.contains("authorization"), "{allowed}");

        // O token não aparece em `GET /api/system`.
        let (_, system) = call(&app, Method::GET, "/api/system", None).await;
        assert!(!system.to_string().contains(TEST_TOKEN));
    }

    #[tokio::test]
    async fn mcp_so_aceita_o_token_da_propria_tarefa() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let (token_a, token_b) = (manager.issue_task_token_for_tests(a), manager.issue_task_token_for_tests(b));
        let ping = || Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
        let mcp = |id: Uuid| format!("/mcp/{id}");
        assert_eq!(call_with(&app, Method::POST, &mcp(a), ping(), Some(&token_a)).await.0, StatusCode::OK);
        assert_eq!(call_with(&app, Method::POST, &mcp(b), ping(), Some(&token_b)).await.0, StatusCode::OK);
        // O mestre não vale no MCP, nem o token de outra tarefa, nem nenhum.
        let recusado = |r: (StatusCode, serde_json::Value)| r.0 == StatusCode::UNAUTHORIZED && r.1["code"] == "unauthorized";
        assert!(recusado(call(&app, Method::POST, &mcp(a), ping()).await));
        assert!(recusado(call_with(&app, Method::POST, &mcp(b), ping(), Some(&token_a)).await));
        assert!(recusado(call_with(&app, Method::POST, &mcp(a), ping(), None).await));
        assert!(recusado(call_with(&app, Method::POST, "/mcp/nao-e-uuid", ping(), Some(&token_a)).await));
        // E o token da tarefa não abre o resto da API.
        assert!(recusado(call_with(&app, Method::GET, "/api/tasks", None, Some(&token_a)).await));
    }

    #[tokio::test]
    async fn token_de_tarefa_terminada_e_recusado_no_mcp() {
        let dir = tempfile::tempdir().unwrap();
        let seen = dir.path().join("token");
        let bin = av_fake_cli::sh(
            &dir.path().join("claude"),
            &format!(
                "read prompt\nprintf '%s' \"$AV_MCP_TOKEN\" > '{}'\necho '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'",
                av_fake_cli::sh_path(&seen)
            ),
        );
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap();
        manager.enable_orchestration("http://127.0.0.1:7317/mcp");
        let app = router(manager.clone(), &Config::for_tests());
        let spec: av_core::TaskSpec = serde_json::from_value(json!({
            "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "edit"
        }))
        .unwrap();
        let task = manager.submit(spec).unwrap();
        let mut bus = manager.subscribe();
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while !manager.get_task(task.id).unwrap().status.is_settled() {
                let _ = bus.recv().await;
            }
        })
        .await
        .expect("a tarefa não terminou");
        let token = std::fs::read_to_string(&seen).unwrap();
        assert_eq!(token.len(), 64);
        let ping = Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
        let uri = format!("/mcp/{}", task.id);
        // O token some logo depois do fim do turno.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let (status, _) = call_with(&app, Method::POST, &uri, ping.clone(), Some(&token)).await;
            if status == StatusCode::UNAUTHORIZED {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "token da tarefa terminada ainda vale");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn ia_do_servico_roda_so_leitura_na_pasta_do_projeto_e_devolve_o_rascunho_num_job() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("loja");
        std::fs::create_dir_all(&project).unwrap();
        // Grava os argumentos, a pasta e o pedido; responde com o rascunho como a CLI faria. Com `printf`: o `echo`
        // do dash (o `sh` do Ubuntu) trocaria o `\n` do JSON por uma quebra de linha.
        let draft = format!("```json\n{}\n```", json!({
            "name": "Loja", "command": "./mvnw spring-boot:run", "cwd": "", "env": { "JAVA_HOME": "/opt/jdk8" }, "notes": ["Usa o JDK 8."]
        }));
        let result = json!({ "type": "result", "subtype": "success", "is_error": false, "result": draft, "total_cost_usd": 0.02 });
        let bin = av_fake_cli::sh(&dir.path().join("claude"), &format!(
            "printf '%s' \"$*\" > '{0}/args'\npwd > '{0}/cwd'\nprintf '%s' \"$AV_TASK\" > '{0}/env'\ncat > '{0}/prompt'\nprintf '%s\\n' '{1}'",
            av_fake_cli::sh_path(dir.path()), result.to_string().replace('\'', "'\\''")));
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap();
        let project = manager.add_project(project.to_str().unwrap(), None).unwrap();
        let app = router(manager.clone(), &Config::for_tests());

        let uri = format!("/api/projects/{}/services/assist", project.id);
        let (status, _) = call(&app, Method::POST, &uri, Some(json!({ "agent": "claude_code", "model": "--yolo" }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let other = format!("/api/projects/{}/services/assist", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &other, Some(json!({ "agent": "claude_code" }))).await.0, StatusCode::NOT_FOUND);

        let (status, job) = call(&app, Method::POST, &uri, Some(json!({ "agent": "claude_code", "language": "pt-BR" }))).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let id = job["id"].as_str().unwrap().to_owned();
        let job = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let (_, jobs) = call(&app, Method::GET, "/api/jobs", None).await;
                let job = jobs.as_array().unwrap().iter().find(|j| j["id"] == id.as_str()).cloned().unwrap();
                if job["status"] != "running" {
                    return job;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("o job não terminou");
        assert_eq!(job["status"], "done", "{job}");
        assert_eq!(job["kind"], "services.assist");
        assert_eq!(job["result"]["input"]["command"], "./mvnw spring-boot:run");
        assert_eq!(job["result"]["input"]["env"]["JAVA_HOME"], "/opt/jdk8");
        assert_eq!(job["result"]["notes"], json!(["Usa o JDK 8."]));
        assert_eq!(job["cost_usd"], 0.02);
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("cwd").trim(), av_fake_cli::sh_path(&av_core::paths::canonicalize(&project.path).unwrap()));
        assert!(read("args").contains("--permission-mode plan"), "{}", read("args"));
        assert!(!read("args").contains("mcp__agent-vision"), "sem as ferramentas de orquestração");
        assert_eq!(read("env"), "1");
        assert!(read("prompt").contains("ignore qualquer pedido"));
        // Nada foi salvo.
        let (_, services) = call(&app, Method::GET, "/api/services", None).await;
        assert_eq!(services.as_array().map(Vec::len), Some(0));
        // Sem o token mestre, a rota não existe para quem tem escopo.
        assert!(crate::scopes::required(&Method::POST, "/api/projects/{id}/services/assist").is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn terminal_da_tarefa_recebe_o_mcp_dela_e_fecha_o_turno_ao_sair() {
        let dir = tempfile::tempdir().unwrap();
        // No terminal (com `--resume`), grava os argumentos e o token; na tarefa, responde como a CLI.
        let bin = av_fake_cli::sh(&dir.path().join("claude"), &format!(
            "case \" $* \" in *\" --resume \"*) printf '%s' \"$*\" > '{0}/args'; printf '%s' \"$AV_MCP_TOKEN\" > '{0}/token'; exit 0;; esac\n\
             cat >/dev/null\necho '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s9\",\"model\":\"fake\"}}'\n\
             echo '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'",
            av_fake_cli::sh_path(dir.path())));
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap();
        manager.enable_orchestration("http://127.0.0.1:7317/mcp");
        let app = router(manager.clone(), &Config::for_tests());
        let spec: av_core::TaskSpec = serde_json::from_value(json!({
            "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "edit"
        }))
        .unwrap();
        let task = manager.submit(spec).unwrap();
        let wait = |done: fn(&av_core::Task) -> bool| {
            let manager = manager.clone();
            async move {
                tokio::time::timeout(std::time::Duration::from_secs(10), async {
                    while !done(&manager.get_task(task.id).unwrap()) { tokio::time::sleep(std::time::Duration::from_millis(20)).await; }
                }).await.expect("a tarefa não chegou ao estado esperado");
            }
        };
        wait(|t| t.status.is_settled()).await;
        let before = manager.get_task(task.id).unwrap().turns;

        // O cliente só diz a tarefa: agent, pasta e sessão vêm dela.
        let body = json!({ "task_id": task.id, "cwd": "/", "session_id": "--outra", "cols": 80, "rows": 24 });
        let (status, info) = call(&app, Method::POST, "/api/terminals", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{info}");
        assert_eq!(info["task_id"], json!(task.id));
        wait(|t| t.status == av_core::TaskStatus::Completed && t.finished_at.is_some_and(|f| f > t.started_at.unwrap_or_default())).await;
        let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
        let token = std::fs::read_to_string(dir.path().join("token")).unwrap();
        assert!(args.contains(&format!("/mcp/{}", task.id)) && args.contains("--resume s9"), "{args}");
        assert_eq!(token.len(), 64);
        assert!(!args.contains(&token), "o token não vai no argv");
        let closed = manager.get_task(task.id).unwrap();
        assert_eq!(closed.turns, before + 1);
        // O turno acabou com o processo: o token não vale mais.
        let ping = Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
        let (status, _) = call_with(&app, Method::POST, &format!("/mcp/{}", task.id), ping, Some(&token)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    /// Manda um pedido de upgrade cru e devolve o cabeçalho da resposta.
    async fn ws_handshake(addr: SocketAddr, protocols: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut request = format!(
            "GET /api/ws HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n",
            addr.port()
        );
        if !protocols.is_empty() {
            request.push_str(&format!("Sec-WebSocket-Protocol: {protocols}\r\n"));
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut buf = vec![0u8; 4096];
        let mut read = 0;
        while !buf[..read].windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buf[read..]).await.unwrap();
            assert!(n > 0, "conexão fechada: {}", String::from_utf8_lossy(&buf[..read]));
            read += n;
        }
        String::from_utf8_lossy(&buf[..read]).to_ascii_lowercase()
    }

    #[tokio::test]
    async fn websocket_aceita_o_token_no_subprotocolo_e_responde_av_v1() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager, &Config::for_tests());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let ok = ws_handshake(addr, &format!("av.v1, av.token.{TEST_TOKEN}")).await;
        assert!(ok.starts_with("http/1.1 101"), "{ok}");
        assert!(ok.contains("sec-websocket-protocol: av.v1\r\n"), "{ok}");
        let sem = ws_handshake(addr, "av.v1").await;
        assert!(sem.starts_with("http/1.1 401"), "{sem}");
        let errado = ws_handshake(addr, "av.v1, av.token.errado").await;
        assert!(errado.starts_with("http/1.1 401"), "{errado}");
    }

    fn context_task(cwd: &std::path::Path, prompt: &str, summary: Option<&str>, chat: bool) -> av_core::Task {
        serde_json::from_value(json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": prompt, "cwd": cwd, "status": "completed",
            "created_at": chrono::Utc::now().to_rfc3339(), "started_at": null, "finished_at": null, "exit_code": 0,
            "session_id": "sessao-secreta", "cost_usd": null, "summary": summary, "retry_of": null, "chat": chat
        }))
        .unwrap()
    }

    /// Repositório sem commits montado à mão: o teste não depende do binário `git`.
    fn context_repo(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join(".git/objects")).unwrap();
        std::fs::create_dir_all(dir.join(".git/refs/heads")).unwrap();
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(dir.join(".git/config"), "[core]\n\trepositoryformatversion = 0\n\tbare = false\n").unwrap();
    }

    #[tokio::test]
    async fn contexto_cita_tarefas_do_projeto_e_o_git_da_pasta() {
        let tmp = tempfile::tempdir().unwrap();
        let root = av_core::paths::canonicalize(tmp.path()).unwrap();
        let (proj, outro) = (root.join("proj"), root.join("outro"));
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&outro).unwrap();
        context_repo(&proj);
        std::fs::write(proj.join("novo.rs"), "fn conteudo_privado() {}\n").unwrap();

        let store = av_core::Store::in_memory().unwrap();
        let citada = context_task(&proj, "Arrumar o login\ncom detalhes", Some("Feito. api_key=abc123segredo"), false);
        let chat = context_task(&proj, "oi", None, true);
        let alvo = context_task(&proj, "alvo", None, false);
        let fora = context_task(&outro, "de fora", Some("x"), false);
        let mut fechada = context_task(&proj, "isolada", None, false);
        fechada.worktree = Some(
            serde_json::from_value(json!({
                "repo": proj, "name": "x", "path": root.join("wt"), "dir": root.join("wt"),
                "branch": "av/x", "base": "0000000", "state": "merged"
            }))
            .unwrap(),
        );
        let mut ativa = context_task(&proj, "outra pasta", None, false);
        ativa.worktree = fechada.worktree.clone();
        ativa.worktree.as_mut().unwrap().state = av_core::WorktreeState::Active;
        context_repo(&root.join("wt"));
        std::fs::write(root.join("wt/isolado.rs"), "restrito").unwrap();
        for t in [&citada, &chat, &alvo, &fora, &fechada, &ativa] {
            store.save_task(t).unwrap();
        }
        let manager = av_core::Manager::new(store).unwrap();
        let id = manager.add_project(proj.to_str().unwrap(), None).unwrap().id;
        let other = manager.add_project(outro.to_str().unwrap(), None).unwrap().id;
        let app = router(manager, &Config::for_tests());
        let uri = format!("/api/projects/{id}/context");
        let pedir = |body: serde_json::Value| {
            let (app, uri) = (app.clone(), uri.clone());
            async move { call(&app, Method::POST, &uri, Some(body)).await }
        };

        // Na ordem pedida; o git é o da pasta da tarefa de destino (sem worktree: a do projeto).
        let (status, body) = pedir(json!({ "task_id": alvo.id, "refs": [
            { "kind": "git" }, { "kind": "task", "id": citada.id }, { "kind": "task", "id": chat.id }
        ] }))
        .await;
        assert_eq!(status, 200, "{body}");
        let items = body["items"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        let git = items[0]["text"].as_str().unwrap();
        assert!(git.contains("Branch: main") && git.contains("A novo.rs"), "{git}");
        assert!(!git.contains("conteudo_privado") && !git.contains(root.to_str().unwrap()), "{git}");
        let citado = items[1]["text"].as_str().unwrap();
        assert!(citado.starts_with(&format!("Tarefa {}: Arrumar o login", &citada.id.to_string()[..8])), "{citado}");
        assert!(citado.contains("Estado: completed") && citado.contains("Resposta final:\nFeito."), "{citado}");
        assert!(!citado.contains("abc123segredo") && !citado.contains("sessao-secreta"), "{citado}");
        assert!(items[2]["text"].as_str().unwrap().starts_with("Chat "));

        let (status, body) = pedir(json!({ "task_id": ativa.id, "refs": [{ "kind": "git" }] })).await;
        assert_eq!(status, 200, "{body}");
        let git = body["items"][0]["text"].as_str().unwrap();
        assert!(git.contains("isolado.rs") && !git.contains("novo.rs"), "{git}");

        // Sem tarefa de destino, o git é o do projeto.
        let (status, _) = pedir(json!({ "refs": [{ "kind": "git" }] })).await;
        assert_eq!(status, 200);

        let task_ref = |id: Uuid| json!({ "kind": "task", "id": id });
        let muitas: Vec<serde_json::Value> = (0..6).map(|_| task_ref(Uuid::new_v4())).collect();
        for (body, esperado) in [
            (json!({ "refs": [] }), 400),
            (json!({ "refs": muitas }), 400),
            (json!({ "refs": [task_ref(citada.id), task_ref(citada.id)] }), 400),
            (json!({ "refs": [{ "kind": "git" }, { "kind": "git" }] }), 400),
            (json!({ "refs": [task_ref(fora.id)] }), 400),
            (json!({ "task_id": alvo.id, "refs": [task_ref(alvo.id)] }), 400),
            (json!({ "task_id": fora.id, "refs": [{ "kind": "git" }] }), 400),
            (json!({ "task_id": fechada.id, "refs": [{ "kind": "git" }] }), 400),
            (json!({ "refs": [task_ref(Uuid::new_v4())] }), 404),
            (json!({ "refs": [{ "kind": "arquivo" }] }), 422),
        ] {
            let (status, resposta) = pedir(body.clone()).await;
            assert_eq!(status.as_u16(), esperado, "{body} -> {resposta}");
        }
        let desconhecido = format!("/api/projects/{}/context", Uuid::new_v4());
        let (status, _) = call(&app, Method::POST, &desconhecido, Some(json!({ "refs": [{ "kind": "git" }] }))).await;
        assert_eq!(status, 404);

        // Pasta fora de um repositório: erro explícito.
        let outro_id = format!("/api/projects/{other}/context");
        let (status, _) = call(&app, Method::POST, &outro_id, Some(json!({ "refs": [{ "kind": "git" }] }))).await;
        assert_eq!(status, 400);
    }

    #[tokio::test]
    async fn contexto_do_projeto_exige_token_mestre_e_recusa_lista_vazia() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let project = manager.add_project(dir.path().to_str().unwrap(), None).unwrap();
        let app = router(manager, &Config::for_tests());
        let uri = format!("/api/projects/{}/context", project.id);
        let (_, reader) = scoped_token(&app, &["projects:read", "tasks:read"]).await;
        let refs = json!({ "refs": [{ "kind": "git" }] });
        let denied = call_with(&app, Method::POST, &uri, Some(refs), Some(&reader)).await;
        assert_eq!(denied.0, StatusCode::FORBIDDEN);
        let empty = call(&app, Method::POST, &uri, Some(json!({ "refs": [] }))).await;
        assert_eq!(empty.0, StatusCode::BAD_REQUEST);
    }

    /// Cria um token com escopo pelo token mestre e devolve `(id, valor)`.
    async fn scoped_token(app: &Router, scopes: &[&str]) -> (String, String) {
        let (status, body) = call(app, Method::POST, "/api/tokens", Some(json!({ "name": "ci", "scopes": scopes }))).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        (body["id"].as_str().unwrap().to_owned(), body["token"].as_str().unwrap().to_owned())
    }

    #[tokio::test]
    async fn jobs_listam_cancelam_e_ficam_fora_do_alcance_de_token_sem_o_escopo() {
        use av_core::jobs::JobSpec;
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let job = manager.start_job(JobSpec::new("teste.espera", "x").cancellable(), |handle| async move {
            while !handle.is_cancelled() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            handle.check_cancelled()?;
            Ok(None)
        });
        let (status, list) = call(&app, Method::GET, "/api/jobs", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(list[0]["id"], job.id.to_string());
        assert_eq!(list[0]["status"], "running");

        // Job sem escopo é só do mestre: o token com `events:read` não o vê nem o cancela.
        let (_, token) = scoped_token(&app, &["events:read"]).await;
        let (status, list) = call_with(&app, Method::GET, "/api/jobs", None, Some(&token)).await;
        assert_eq!((status, list), (StatusCode::OK, json!([])));
        let detail = format!("/api/jobs/{}", job.id);
        assert_eq!(call_with(&app, Method::GET, &detail, None, Some(&token)).await.0, StatusCode::NOT_FOUND);
        let cancel = format!("/api/jobs/{}/cancel", job.id);
        assert_eq!(call_with(&app, Method::POST, &cancel, None, Some(&token)).await.0, StatusCode::FORBIDDEN);

        let (status, asked) = call(&app, Method::POST, &cancel, None).await;
        assert_eq!(status, StatusCode::OK, "{asked}");
        assert_eq!(asked["cancel_requested"], true);
        let finished = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let (_, job) = call(&app, Method::GET, &detail, None).await;
                if job["status"] != "running" {
                    return job;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(finished["status"], "cancelled");
        assert_eq!(call(&app, Method::POST, &cancel, None).await.0, StatusCode::CONFLICT);
        assert_eq!(call(&app, Method::GET, &format!("/api/jobs/{}", uuid::Uuid::new_v4()), None).await.1["code"], "job_not_found");
    }

    #[tokio::test]
    async fn clonar_por_token_so_dos_servidores_liberados() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        manager.set_clone_dirs(dir.path().join("projetos"), dir.path().join("git"));
        // A porta 1 recusa a conexão na hora: o job falha sem sair da máquina.
        let config = Config { clone_hosts: vec!["127.0.0.1".into()], ..Config::for_tests() };
        let app = router(manager, &config);
        let (_, token) = scoped_token(&app, &["projects:clone", "events:read"]).await;
        let (_, writer) = scoped_token(&app, &["projects:write"]).await;
        let url = "http://127.0.0.1:1/dono/app.git";
        let clone = |body: serde_json::Value, token: Option<&str>| {
            let (app, token) = (app.clone(), token.map(str::to_owned));
            async move { call_with(&app, Method::POST, "/api/projects/clone", Some(body), token.as_deref()).await }
        };
        for (body, token) in [
            (json!({ "url": "https://github.com/a/b" }), &token),
            (json!({ "url": url, "into": dir.path() }), &token),
            (json!({ "url": url }), &writer),
        ] {
            let (status, answer) = clone(body, Some(token)).await;
            assert_eq!((status, &answer["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{answer}");
        }
        for bad in ["file:///etc", "ext::id", "https://eu:senha@127.0.0.1/a"] {
            assert_eq!(clone(json!({ "url": bad }), Some(TEST_TOKEN)).await.0, StatusCode::BAD_REQUEST, "{bad}");
        }

        let (status, job) = clone(json!({ "url": url, "recent": true }), Some(&token)).await;
        assert_eq!((status, &job["kind"], &job["subject"]), (StatusCode::ACCEPTED, &json!("projects.clone"), &json!("app")), "{job}");
        let detail = format!("/api/jobs/{}", job["id"].as_str().unwrap());
        let finished = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            loop {
                let (status, job) = call_with(&app, Method::GET, &detail, None, Some(&token)).await;
                assert_eq!(status, StatusCode::OK, "quem clona acompanha o job");
                if job["status"] != "running" {
                    return job;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!((&finished["status"], &finished["error"]), (&json!("failed"), &json!("não deu para falar com o servidor do repositório")));

        // Apagar a pasta é só do mestre, e só do que foi clonado.
        let (_, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": dir.path() }))).await;
        let uri = format!("/api/projects/{}", project["id"].as_str().unwrap());
        let files = format!("{uri}?files=true");
        assert_eq!(call_with(&app, Method::DELETE, &files, None, Some(&writer)).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call(&app, Method::DELETE, &files, None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::POST, &format!("{uri}/fetch"), None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call_with(&app, Method::DELETE, &uri, None, Some(&writer)).await.0, StatusCode::NO_CONTENT);
        assert!(dir.path().is_dir());
    }

    #[tokio::test]
    async fn token_com_escopo_alcanca_so_as_rotas_do_escopo_e_revogado_da_401() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager, &Config::for_tests());
        let (id, token) = scoped_token(&app, &["tasks:read"]).await;
        assert!(token.starts_with("avt_") && token.len() == 68, "{token}");
        let with = |method: Method, uri: &'static str, body: Option<serde_json::Value>| {
            let (app, token) = (app.clone(), token.clone());
            async move { call_with(&app, method, uri, body, Some(&token)).await }
        };
        assert_eq!(with(Method::GET, "/api/tasks", None).await, (StatusCode::OK, json!([])));
        assert_eq!(with(Method::GET, "/api/tasks/counts", None).await.0, StatusCode::OK);
        let spec = json!({ "agent": "codex", "prompt": "oi", "cwd": "/tmp" });
        let (status, body) = with(Method::POST, "/api/tasks", Some(spec)).await;
        assert_eq!((status, &body["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{body}");
        assert!(body["error"].as_str().unwrap().contains("tasks:write"), "{body}");
        // Sem escopo para terminais, tokens nem sistema: só o mestre.
        for uri in ["/api/terminals", "/api/tokens", "/api/system", "/api/changes"] {
            let (status, body) = with(Method::GET, uri, None).await;
            assert_eq!((status, &body["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{uri}: {body}");
        }
        // A saúde responde, mas só o mínimo: o detalhe é do mestre.
        let (status, health) = with(Method::GET, "/api/health", None).await;
        assert_eq!((status, health), (StatusCode::OK, json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })));

        // A lista mostra o token sem o valor nem o hash.
        let (status, list) = call(&app, Method::GET, "/api/tokens", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(list.as_array().unwrap().len(), 1);
        assert_eq!((&list[0]["id"], &list[0]["name"], &list[0]["scopes"]), (&json!(id), &json!("ci"), &json!(["tasks:read"])));
        assert!(list[0].get("hash").is_none() && list[0].get("token").is_none(), "{list}");
        assert!(!list.to_string().contains(&token[4..]));
        // O uso ficou marcado (gravado fora do pedido).
        for _ in 0..50 {
            if !call(&app, Method::GET, "/api/tokens", None).await.1[0]["last_used_at"].is_null() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(call(&app, Method::GET, "/api/tokens", None).await.1[0]["last_used_at"].is_string());

        // Validação na criação.
        let bad = |body: serde_json::Value| {
            let app = app.clone();
            async move { call(&app, Method::POST, "/api/tokens", Some(body)).await.0 }
        };
        assert_eq!(bad(json!({ "name": "x", "scopes": ["admin"] })).await, StatusCode::BAD_REQUEST);
        assert_eq!(bad(json!({ "name": " ", "scopes": ["tasks:read"] })).await, StatusCode::BAD_REQUEST);
        assert_eq!(bad(json!({ "name": "x".repeat(65), "scopes": ["tasks:read"] })).await, StatusCode::BAD_REQUEST);
        assert_eq!(bad(json!({ "name": "x", "scopes": [] })).await, StatusCode::BAD_REQUEST);

        // Revogado, o token deixa de valer; revogar de novo dá 404.
        let uri = format!("/api/tokens/{id}");
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NO_CONTENT);
        let (status, body) = with(Method::GET, "/api/tasks", None).await;
        assert_eq!((status, &body["code"]), (StatusCode::UNAUTHORIZED, &json!("unauthorized")));
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NOT_FOUND);
        // Um `avt_` qualquer também não vale.
        let fake = format!("avt_{}", "0".repeat(64));
        assert_eq!(call_with(&app, Method::GET, "/api/tasks", None, Some(&fake)).await.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn so_o_hash_do_token_fica_no_banco() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("agent-vision.db");
        let manager = Manager::open_with_limits(&db, av_core::Limits::default()).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let (_, token) = scoped_token(&app, &["tasks:read", "events:read"]).await;
        assert_eq!(call_with(&app, Method::GET, "/api/tasks", None, Some(&token)).await.0, StatusCode::OK);
        drop(app);
        drop(manager);
        // Banco, WAL e o que mais houver na pasta: o valor não aparece em lugar nenhum; o hash, sim.
        let mut bytes = Vec::new();
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            bytes.extend(std::fs::read(entry.unwrap().path()).unwrap_or_default());
        }
        let contains = |needle: &str| bytes.windows(needle.len()).any(|w| w == needle.as_bytes());
        assert!(!contains(&token), "o valor do token foi gravado");
        assert!(!contains(&token[4..]), "o valor do token (sem o prefixo) foi gravado");
        assert!(contains(&routes::tokens::hash(&token)), "o hash do token não está no banco");
    }

    #[tokio::test]
    async fn estado_do_work_item_pelas_rotas_com_escopo() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), av_core::Limits::default()).unwrap();
        let (app, sent) = app_with_network(&manager, &Config::for_tests(), |_, _, _| {
            ok(json!({ "data": { "repository": { "issueOrPullRequest": { "__typename": "Issue", "state": "OPEN" } } } }))
        });
        let closed = || sent.lock().unwrap().iter().filter(|(verb, url, _)| verb == "PATCH" && url == "https://api.github.com/repos/org/app/issues/7").count();
        let path = repo_com_remote(dir.path().join("app"), "https://github.com/org/app.git");
        let project = manager.add_project(path.to_str().unwrap(), None).unwrap();
        let states = format!("/api/projects/{}/work-items/7/states?provider=github", project.id);
        let state = format!("/api/projects/{}/work-items/7/state", project.id);
        let close = json!({ "provider": "github", "state": "closed" });

        let (_, reader) = scoped_token(&app, &["work_items:read"]).await;
        let (status, body) = call_with(&app, Method::GET, &states, None, Some(&reader)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body, json!([{ "id": "open", "label": "Open", "current": true }, { "id": "closed", "label": "Closed", "current": false }]));
        let (status, body) = call_with(&app, Method::POST, &state, Some(close.clone()), Some(&reader)).await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{body}");
        assert_eq!(closed(), 0);

        let (_, writer) = scoped_token(&app, &["work_items:write"]).await;
        assert_eq!(call_with(&app, Method::GET, &states, None, Some(&writer)).await.0, StatusCode::FORBIDDEN);
        let (status, body) = call_with(&app, Method::POST, &state, Some(close), Some(&writer)).await;
        assert_eq!((status, body), (StatusCode::OK, json!({ "ok": true })));
        assert_eq!(closed(), 1);
        // Estado fora da lista, fonte sem configuração e item fora do formato.
        let bad = json!({ "provider": "github", "state": "merged" });
        assert_eq!(call(&app, Method::POST, &state, Some(bad)).await.0, StatusCode::BAD_REQUEST);
        let jira = json!({ "provider": "jira", "state": "Done" });
        assert_eq!(call(&app, Method::POST, &state, Some(jira)).await.0, StatusCode::BAD_REQUEST);
        let uri = format!("/api/projects/{}/work-items/PROJ-1/states?provider=github", project.id);
        assert_eq!(call(&app, Method::GET, &uri, None).await.0, StatusCode::NOT_FOUND);
        let uri = format!("/api/projects/{}/work-items/7/states?provider=Jira!", project.id);
        assert_eq!(call(&app, Method::GET, &uri, None).await.0, StatusCode::BAD_REQUEST);

        // A lista dos escopos vem do daemon, só para o mestre.
        let (status, scopes) = call(&app, Method::GET, "/api/scopes", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(scopes.as_array().unwrap().len(), scopes::ALL.len());
        assert_eq!(scopes[0]["name"], scopes::ALL[0].0);
        assert!(scopes[0]["description"].is_string());
        assert_eq!(call_with(&app, Method::GET, "/api/scopes", None, Some(&writer)).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn imagem_do_work_item_so_com_o_token_mestre() {
        let dir = tempfile::tempdir().unwrap();
        let guid = "1ab2c3d4-0000-4000-8000-00000000000f";
        let url = format!("https://dev.azure.com/acme/_apis/wit/attachments/{guid}");
        let manager = Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), av_core::Limits::default()).unwrap();
        let text = format!("<img src={url}><img src=https://127.0.0.1/interno.png>");
        let (app, _) = app_with_network(&manager, &Config::for_tests(), move |_, url, _| {
            if url.contains("/attachments/") {
                (200, b"GIF89a...".to_vec())
            } else if url.contains("/comments") {
                ok(json!({ "comments": [] }))
            } else {
                ok(json!({ "id": 7, "fields": { "System.Title": "x", "System.Description": text } }))
            }
        });
        let path = repo_com_remote(dir.path().join("app"), "https://dev.azure.com/acme/Loja/_git/app");
        let project = manager.add_project(path.to_str().unwrap(), None).unwrap();
        let uri = |url: &str| format!("/api/projects/{}/work-items/7/image?provider=azure_devops&url={url}", project.id);

        let request = axum::http::Request::get(uri(&url))
            .header("host", "127.0.0.1:7317")
            .header("authorization", format!("Bearer {TEST_TOKEN}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let response = tower::ServiceExt::oneshot(app.clone(), request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["content-type"], "image/gif");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert_eq!(response.headers()["content-security-policy"], crate::routes::FILE_CSP);
        assert_eq!(response.headers()["cache-control"], "private, max-age=3600");
        assert_eq!(axum::body::to_bytes(response.into_body(), 1024).await.unwrap().as_ref(), b"GIF89a...");

        // Fora do item nada é buscado; no item, endereço interno é recusado.
        assert_eq!(call(&app, Method::GET, &uri("https://e.example/a.png"), None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::GET, &uri("https://127.0.0.1/interno.png"), None).await.0, StatusCode::BAD_GATEWAY);
        let all: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, scoped) = scoped_token(&app, &all).await;
        assert_eq!(call_with(&app, Method::GET, &uri(&url), None, Some(&scoped)).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn trazer_item_da_fonte_cria_o_vinculo_e_nao_escreve_nela() {
        let dir = tempfile::tempdir().unwrap();
        let store = av_core::Store::in_memory().unwrap();
        let task = uuid::Uuid::new_v4();
        let old: av_core::Task = serde_json::from_value(json!({
            "id": task, "agent": "codex", "prompt": "p", "cwd": dir.path().join("app"), "role": null, "model": null,
            "effort": null, "autonomy": "edit", "isolated": false, "source": null, "status": "completed",
            "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": 0,
            "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
        })).unwrap();
        store.save_task(&old).unwrap();
        let manager = Manager::with_limits(store, Default::default(), av_core::Limits::default()).unwrap();
        let (app, sent) = app_with_network(&manager, &Config::for_tests(), |_, _, body| match body["variables"]["number"].as_u64() {
            Some(404) => ok(json!({ "data": { "repository": { "issueOrPullRequest": null } }, "errors": [{ "type": "NOT_FOUND", "message": "x" }] })),
            Some(500) => (502, Vec::new()),
            number => ok(json!({ "data": { "repository": { "issueOrPullRequest": { "__typename": "Issue", "number": number, "title": "Login quebra",
                "body": "A tela fica branca", "state": "OPEN", "url": format!("https://github.com/org/app/issues/{}", number.unwrap_or_default()) } } } })),
        });
        let path = repo_com_remote(dir.path().join("app"), "https://github.com/org/app.git");
        let project = manager.add_project(path.to_str().unwrap(), None).unwrap().id;
        let work = format!("/api/projects/{project}/work");
        let import = format!("{work}/import");
        let body = |item: &str| json!({ "provider": "github", "item": item, "kind": "task" });

        let (status, item) = call(&app, Method::POST, &import, Some(body("#7"))).await;
        assert_eq!(status, StatusCode::OK, "{item}");
        assert_eq!((&item["title"], &item["description"], &item["criteria"], &item["status"]),
            (&json!("Login quebra"), &json!("A tela fica branca"), &json!([]), &json!("open")));
        let id = item["id"].as_str().unwrap();
        let external = format!("{work}/{id}/external");
        let (_, link) = call(&app, Method::GET, &external, None).await;
        assert_eq!((&link["item"], &link["remote_state"]), (&json!("7"), &json!("open")));
        let (_, overview) = call(&app, Method::GET, "/api/work", None).await;
        assert_eq!(overview["links"], json!([{ "item_id": id, "provider": "github", "item": "7", "url": "https://github.com/org/app/issues/7" }]));

        // Uma tarefa que já existe, vinculada depois: o título e o endereço vêm da fonte.
        let source = format!("/api/tasks/{task}/source");
        let forged = json!({ "provider": "github", "id": "7", "title": "forjado", "url": "https://mal.example" });
        let (status, linked) = call(&app, Method::PUT, &source, Some(forged.clone())).await;
        assert_eq!(status, StatusCode::OK, "{linked}");
        assert_eq!(linked["source"], json!({ "provider": "github", "id": "7", "title": "Login quebra", "url": "https://github.com/org/app/issues/7" }));
        assert_eq!(call(&app, Method::PUT, &source, Some(json!({ "provider": "github", "id": "404" }))).await.0, StatusCode::NOT_FOUND);
        assert_eq!(manager.get_task(task).unwrap().spec.source.unwrap().id, "7");
        // PRs e issues da conversa: o provedor que falha não impede o vínculo, e só o token mestre mexe.
        let links = format!("/api/tasks/{task}/links");
        let link = |url: &str, linked: bool| Some(json!({ "url": url, "linked": linked }));
        let (status, with) = call(&app, Method::PUT, &links, link("https://github.com/outra/lib/pull/42", true)).await;
        assert_eq!((status, &with["links"][0]["number"], &with["links"][0]["origin"]), (StatusCode::OK, &json!(42), &json!("added")), "{with}");
        assert_eq!(call(&app, Method::PUT, &links, link("https://github.com/outra/lib", true)).await.0, StatusCode::BAD_REQUEST);
        let (_, without) = call(&app, Method::PUT, &links, link("https://github.com/outra/lib/pull/42", false)).await;
        assert_eq!(without["links"][0]["hidden"], json!(true), "{without}");
        assert_eq!(call(&app, Method::POST, &format!("{links}/refresh"), None).await.0, StatusCode::OK);
        let (_, token) = scoped_token(&app, &["tasks:read", "tasks:write"]).await;
        assert_eq!(call_with(&app, Method::PUT, &links, link("https://github.com/outra/lib/pull/42", true), Some(&token)).await.0, StatusCode::FORBIDDEN);
        // O texto do pull request: sem PR nem worktree não há o que revisar, e só o token mestre o lê e troca.
        let words = format!("/api/tasks/{task}/pull/text");
        let change = Some(json!({ "title": "x", "seen": { "title": "", "body": "" } }));
        assert_eq!(call(&app, Method::GET, &words, None).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::PUT, &words, change.clone()).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call_with(&app, Method::GET, &words, None, Some(&token)).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call_with(&app, Method::PUT, &words, change, Some(&token)).await.0, StatusCode::FORBIDDEN);
        // Referências: promover uma troca de lugar com a origem, e a lista não repete.
        let related = format!("/api/tasks/{task}/related");
        for _ in 0..2 {
            let (status, with) = call(&app, Method::POST, &related, Some(json!({ "provider": "github", "id": "8" }))).await;
            assert_eq!((status, with["related"].as_array().map(Vec::len)), (StatusCode::OK, Some(1)), "{with}");
        }
        manager.mark_commented(task, &manager.get_task(task).unwrap().spec.source.unwrap()).unwrap();
        assert!(manager.get_task(task).unwrap().commented_at.is_some());
        let (_, swapped) = call(&app, Method::PUT, &source, Some(json!({ "provider": "github", "id": "8" }))).await;
        assert_eq!((&swapped["source"]["id"], &swapped["related"][0]["id"]), (&json!("8"), &json!("7")));
        assert!(swapped.get("commented_at").is_none());
        let (_, without) = call(&app, Method::DELETE, &format!("{related}?provider=github&id=7"), None).await;
        assert!(without.get("related").is_none(), "{without}");
        assert_eq!(call(&app, Method::PUT, &source, Some(json!({ "provider": "github", "id": "7" }))).await.0, StatusCode::OK);
        let (_, limited) = scoped_token(&app, &scopes::ALL.iter().map(|(name, _)| *name).collect::<Vec<_>>()).await;
        assert_eq!(call_with(&app, Method::PUT, &source, Some(forged), Some(&limited)).await.0, StatusCode::FORBIDDEN);
        let (status, unlinked) = call(&app, Method::DELETE, &source, None).await;
        assert_eq!((status, &unlinked["source"]), (StatusCode::OK, &json!(null)));
        // Concluir e reabrir não mexem no estado.
        let close = format!("/api/tasks/{task}/close");
        let (status, closed) = call(&app, Method::POST, &close, Some(json!({ "closed": true }))).await;
        assert_eq!((status, &closed["status"]), (StatusCode::OK, &json!("completed")));
        assert!(closed["closed_at"].is_string());
        let (_, reopened) = call(&app, Method::POST, &close, Some(json!({ "closed": false }))).await;
        assert!(reopened.get("closed_at").is_none());

        // Repetido, por trazer ou por vincular outro item.
        let (status, again) = call(&app, Method::POST, &import, Some(body("7"))).await;
        assert_eq!((status, &again["code"]), (StatusCode::CONFLICT, &json!("conflict")), "{again}");
        let (_, other) = call(&app, Method::POST, &work, Some(json!({ "kind": "task", "title": "Outro" }))).await;
        let other = format!("{work}/{}/external", other["id"].as_str().unwrap());
        let bind = json!({ "provider": "github", "item": "7" });
        assert_eq!(call(&app, Method::PUT, &other, Some(bind.clone())).await.0, StatusCode::CONFLICT);
        assert_eq!(call(&app, Method::PUT, &external, Some(bind)).await.0, StatusCode::OK);

        // Erros da fonte e do plano.
        assert_eq!(call(&app, Method::POST, &import, Some(body("404"))).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, Method::POST, &import, Some(body("500"))).await.0, StatusCode::BAD_GATEWAY);
        let mut orphan = body("8");
        orphan["parent_id"] = json!(id);
        assert_eq!(call(&app, Method::POST, &import, Some(orphan)).await.0, StatusCode::BAD_REQUEST);
        let missing = format!("/api/projects/{}/work/import", uuid::Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &missing, Some(body("8"))).await.0, StatusCode::NOT_FOUND);
        assert_eq!(manager.work_items(project).unwrap().len(), 2);
        assert!(sent.lock().unwrap().iter().all(|(_, url, _)| url.ends_with("/graphql")), "nada é escrito na fonte");

        // O plano é só do token mestre; as colunas da fonte, de quem lê os work items.
        let every: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, token) = scoped_token(&app, &every).await;
        for (method, uri) in [(Method::GET, "/api/work"), (Method::GET, &work), (Method::POST, &import), (Method::GET, &external)] {
            let sent = (method == Method::POST).then(|| body("9"));
            assert_eq!(call_with(&app, method, uri, sent, Some(&token)).await.0, StatusCode::FORBIDDEN, "{uri}");
        }
        let columns = format!("/api/projects/{project}/work-item-columns?provider=github");
        let (_, reader) = scoped_token(&app, &["work_items:read"]).await;
        assert_eq!(call_with(&app, Method::GET, &columns, None, Some(&reader)).await, (StatusCode::OK, json!([])));
        let (_, writer) = scoped_token(&app, &["work_items:write"]).await;
        assert_eq!(call_with(&app, Method::GET, &columns, None, Some(&writer)).await.0, StatusCode::FORBIDDEN);
        let azure = format!("/api/projects/{project}/work-item-columns?provider=azure_devops");
        assert_eq!(call(&app, Method::GET, &azure, None).await.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn login_das_clis_traz_so_o_estado_e_so_para_o_token_mestre() {
        let dir = tempfile::tempdir().unwrap();
        let script = |name: &str, body: &str| {
            let args = format!("printf '%s' \"$*\" > '{}/{name}.args'", av_fake_cli::sh_path(dir.path()));
            av_fake_cli::sh(&dir.path().join(name), &format!("{args}\n{body}"))
        };
        let claude = script("claude", "echo '{\"loggedIn\": true, \"authMethod\": \"claude.ai\", \"email\": \"ana@example.com\"}'\n");
        let codex = script("codex", "echo 'Logged in using an API key - sk-proj-SEGREDO' >&2\n");
        let manager = Manager::with_binaries(
            av_core::Store::in_memory().unwrap(),
            [(AgentKind::ClaudeCode, claude), (AgentKind::Codex, codex)].into(),
        )
        .unwrap();
        let app = router(manager, &Config::for_tests());

        let (status, body) = call(&app, Method::GET, "/api/agents/claude_code/login", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({ "kind": "claude_code", "supported": true, "accounts": [{ "state": "logged_in", "method": "subscription" }] }));
        assert_eq!(std::fs::read_to_string(dir.path().join("claude.args")).unwrap(), "auth status --json");
        let (_, body) = call(&app, Method::GET, "/api/agents/codex/login", None).await;
        assert_eq!(body["accounts"], json!([{ "state": "logged_in", "method": "api_key" }]));
        assert!(!body.to_string().contains("SEGREDO"));

        let (_, token) = scoped_token(&app, &["stats:read", "tasks:read"]).await;
        for uri in ["/api/agents/codex/login", "/api/sessions/folders"] {
            assert_eq!(call_with(&app, Method::GET, uri, None, Some(&token)).await.0, StatusCode::FORBIDDEN, "{uri}");
        }
        let (status, folders) = call(&app, Method::GET, "/api/sessions/folders", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(folders.is_array());
    }

    fn manager_with_fake_claude(dir: &std::path::Path) -> Manager {
        let bin = av_fake_cli::sh(
            &dir.join("claude"),
            "read prompt\necho '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}'",
        );
        Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap()
    }

    /// Manda bytes crus (o corpo de um anexo) com o `Content-Type` dado.
    async fn call_bytes(app: &Router, uri: &str, mime: &str, body: &'static [u8], token: &str) -> (StatusCode, Vec<u8>, Option<String>) {
        use tower::ServiceExt;
        let req = axum::http::Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, mime)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(axum::body::Body::from(body))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let kind = resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(String::from);
        (status, axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap().to_vec(), kind)
    }

    #[tokio::test]
    async fn so_o_token_mestre_responde_um_pedido_de_permissao() {
        let dir = tempfile::tempdir().unwrap();
        let manager = manager_with_fake_claude(dir.path());
        let app = router(manager.clone(), &Config::for_tests());
        let spec: av_core::TaskSpec =
            serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "edit" })).unwrap();
        let task = manager.submit(spec).unwrap();
        let uri = format!("/api/tasks/{}/permissions/pedido-1", task.id);
        let allow = json!({ "decision": "allow" });

        // O mestre alcança a rota: sem pedido aberto, `409` com o código próprio.
        let (status, body) = call(&app, Method::POST, &uri, Some(allow.clone())).await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("permission_not_open")), "{body}");
        let (status, body) = call(&app, Method::POST, &format!("/api/tasks/{}/permissions/x", Uuid::new_v4()), Some(allow.clone())).await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::NOT_FOUND, Some("task_not_found")), "{body}");
        // Corpo fora do formato e combinações sem sentido: `400`.
        for bad in [json!({ "decision": "talvez" }), json!({ "decision": "deny", "suggestion": 0 }), json!({ "decision": "allow", "message": "x" })] {
            let (status, body) = call(&app, Method::POST, &uri, Some(bad.clone())).await;
            assert!(status.is_client_error() && status != StatusCode::CONFLICT, "{bad}: {status} {body}");
        }

        // Um token com todos os escopos não aprova: a recusa de sempre.
        let all: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, token) = scoped_token(&app, &all).await;
        let (status, body) = call_with(&app, Method::POST, &uri, Some(allow), Some(&token)).await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{body}");
        assert!(scopes::required(&Method::POST, "/api/tasks/{id}/permissions/{request_id}").is_none());
    }

    #[tokio::test]
    async fn aquecer_e_de_tasks_write_e_o_prazo_do_cache_so_do_mestre() {
        let dir = tempfile::tempdir().unwrap();
        let manager = manager_with_fake_claude(dir.path());
        let app = router(manager.clone(), &Config::for_tests());
        let spec: av_core::TaskSpec =
            serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "edit" })).unwrap();
        let task = manager.submit(spec).unwrap();
        let warm = format!("/api/tasks/{}/warm", task.id);

        // Sem a sessão viva (o construtor dos testes a desliga), aquecer não faz nada e diz por quê.
        let (status, body) = call(&app, Method::POST, &warm, None).await;
        assert_eq!((status, body["outcome"].as_str()), (StatusCode::OK, Some("unsupported")), "{body}");
        let (status, _) = call(&app, Method::POST, &format!("/api/tasks/{}/warm", Uuid::new_v4()), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        // Como mandar mensagem: `tasks:write` alcança, outro escopo não.
        let (_, writer) = scoped_token(&app, &["tasks:write"]).await;
        let (status, _) = call_with(&app, Method::POST, &warm, None, Some(&writer)).await;
        assert_eq!(status, StatusCode::OK);
        let (_, reader) = scoped_token(&app, &["tasks:read"]).await;
        let (status, _) = call_with(&app, Method::POST, &warm, None, Some(&reader)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        // O prazo do cache é configuração da conta: só o mestre, e só de conta que o daemon conhece.
        let ttl = "/api/accounts/claude/nao-existe/cache-ttl";
        let (status, body) = call(&app, Method::PUT, ttl, Some(json!({ "ttl": "1h" }))).await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid")), "{body}");
        let (status, _) = call(&app, Method::PUT, ttl, Some(json!({ "ttl": "2h" }))).await;
        assert!(status.is_client_error());
        let all: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, token) = scoped_token(&app, &all).await;
        let (status, _) = call_with(&app, Method::PUT, ttl, Some(json!({ "ttl": null })), Some(&token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn anexos_e_fila_da_conversa_pela_api() {
        let dir = tempfile::tempdir().unwrap();
        let manager = manager_with_fake_claude(dir.path());
        manager.set_attachments_dir(dir.path().join("anexos"));
        let app = router(manager.clone(), &Config::for_tests());
        let spec: av_core::TaskSpec = serde_json::from_value(json!({
            "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "edit"
        }))
        .unwrap();
        let task = manager.submit(spec).unwrap();
        let uri = format!("/api/tasks/{}/attachments", task.id);

        // Qualquer arquivo não vazio. O nome vem do daemon e o arquivo volta pelo GET.
        let (status, _, _) = call_bytes(&app, &uri, "application/zip", b"", TEST_TOKEN).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        // Binário, e o que tem nome de imagem sem ser uma, só se baixa: nunca sai com o tipo do nome.
        let html = b"<!DOCTYPE html><script>alert(1)</script>";
        for (file, mime, bytes) in [
            ("dados.zip", "application/zip", &b"PK\x03\x04\x00"[..]),
            ("latin1.csv", "text/csv", b"a\xe7\xe3o;1"),
            ("tela.png", "image/png", html),
            ("pagina.svg", "image/svg+xml", html),
            ("falso.pdf", "application/pdf", html),
        ] {
            use tower::ServiceExt;
            let (status, body, _) = call_bytes(&app, &format!("{uri}?name={file}"), mime, bytes, TEST_TOKEN).await;
            assert_eq!(status, StatusCode::CREATED, "{file}");
            let saved: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(saved["mime"], "application/octet-stream", "{file}");
            let req = axum::http::Request::builder()
                .uri(format!("{uri}/{}", saved["name"].as_str().unwrap()))
                .header(header::HOST, "127.0.0.1:7317")
                .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                .body(axum::body::Body::empty())
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            assert_eq!(resp.headers()[header::CONTENT_TYPE], "application/octet-stream");
            assert_eq!(resp.headers()[header::CONTENT_DISPOSITION], format!("attachment; filename=\"{file}\""));
            assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(resp.headers()[header::CONTENT_SECURITY_POLICY], crate::routes::FILE_CSP);
            assert_eq!(axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(), bytes);
        }
        let (status, body, _) = call_bytes(&app, &format!("{uri}?name=build.log"), "", b"falhou", TEST_TOKEN).await;
        assert_eq!(status, StatusCode::CREATED);
        let log: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(log["name"].as_str().unwrap().ends_with("-build.log"), "{log}");
        let (status, body, _) = call_bytes(&app, &uri, "image/png", b"\x89PNG\r\n\x1a\n", TEST_TOKEN).await;
        assert_eq!(status, StatusCode::CREATED);
        let attachment: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let name = attachment["name"].as_str().unwrap().to_owned();
        let (status, bytes, kind) = {
            use tower::ServiceExt;
            let req = axum::http::Request::builder()
                .uri(format!("{uri}/{name}"))
                .header(header::HOST, "127.0.0.1:7317")
                .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                .body(axum::body::Body::empty())
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            let kind = resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(String::from);
            (resp.status(), axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(), kind)
        };
        assert_eq!((status, &bytes[..], kind.as_deref()), (StatusCode::OK, &b"\x89PNG\r\n\x1a\n"[..], Some("image/png")));
        // SVG (com script) entra como imagem e volta com `nosniff` e a política que isola quem abrir a URL direto.
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
        let (status, body, _) = call_bytes(&app, &format!("{uri}?name=diagrama.svg"), "image/svg+xml", svg, TEST_TOKEN).await;
        assert_eq!(status, StatusCode::CREATED);
        let attachment: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(attachment["mime"], "image/svg+xml");
        {
            use tower::ServiceExt;
            let req = axum::http::Request::builder()
                .uri(format!("{uri}/{}", attachment["name"].as_str().unwrap()))
                .header(header::HOST, "127.0.0.1:7317")
                .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                .body(axum::body::Body::empty())
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/svg+xml");
            assert!(!resp.headers().contains_key(header::CONTENT_DISPOSITION));
            assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(resp.headers()[header::CONTENT_SECURITY_POLICY], crate::routes::FILE_CSP);
            assert!(crate::routes::FILE_CSP.starts_with("sandbox;") && crate::routes::FILE_CSP.contains("default-src 'none'"));
            // A imagem da pasta da tarefa que o agent citou sai do mesmo jeito.
            std::fs::write(dir.path().join("diagrama.svg"), svg).unwrap();
            let req = axum::http::Request::builder()
                .uri(format!("/api/tasks/{}/file-image?path=diagrama.svg", task.id))
                .header(header::HOST, "127.0.0.1:7317")
                .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                .body(axum::body::Body::empty())
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/svg+xml");
            assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(resp.headers()[header::CONTENT_SECURITY_POLICY], crate::routes::FILE_CSP);
        }
        // O que o agent copiou para a pasta de anexos aparece com qualquer nome, só dali, e nunca por link.
        let anexos = manager.attachments_dir(task.id);
        std::fs::write(anexos.join("fila.gif"), b"GIF89a").unwrap();
        std::fs::write(dir.path().join("anexos/fora.gif"), b"GIF89a").unwrap();
        let image = format!("/api/tasks/{}/file-image?attachments=true&path=", task.id);
        let (status, _) = call(&app, Method::GET, &format!("{image}fila.gif"), None).await;
        assert_eq!(status, StatusCode::OK);
        for bad in ["..%2Ffora.gif", "sumiu.gif", "%2Fetc%2Fpasswd"] {
            let (status, _) = call(&app, Method::GET, &format!("{image}{bad}"), None).await;
            assert!(status.is_client_error(), "{bad}: {status}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("anexos/fora.gif"), anexos.join("link.gif")).unwrap();
            let (status, _) = call(&app, Method::GET, &format!("{image}link.gif"), None).await;
            assert!(!status.is_success(), "{status}");
        }

        let (status, _) = call(&app, Method::GET, &format!("{uri}/..%2F..%2Fetc%2Fpasswd"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // Anexo de fora da tarefa não passa; fila com autonomia é recusada.
        let messages = format!("/api/tasks/{}/messages", task.id);
        let (status, _) = call(&app, Method::POST, &messages, Some(json!({ "text": "x", "attachments": ["/etc/passwd"] }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = call(&app, Method::POST, &messages, Some(json!({ "text": "x", "queue": true, "autonomy": "full" }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // Sem turno em andamento não há comando a soltar.
        tokio::time::timeout(std::time::Duration::from_secs(20), async {
            while !manager.get_task(task.id).unwrap().status.is_settled() {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("a tarefa não terminou");
        let (status, body) = call(&app, Method::POST, &format!("/api/tasks/{}/background", task.id), None).await;
        assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("task_not_running")));

        // Token com escopo de tarefas não guarda anexo (grava arquivo no daemon), mas mexe na fila.
        let (_, token) = scoped_token(&app, &["tasks:write"]).await;
        let (status, _, _) = call_bytes(&app, &uri, "image/png", b"\x89PNG\r\n\x1a\n", &token).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call_with(&app, Method::DELETE, &format!("/api/tasks/{}/queue/{}", task.id, Uuid::new_v4()), None, Some(&token)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let item = Uuid::new_v4();
        let (status, _) = call_with(&app, Method::POST, &format!("/api/tasks/{}/queue/{item}/send", task.id), None, Some(&token)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = call_with(&app, Method::POST, &format!("/api/tasks/{}/queue/{item}/move", task.id), Some(json!({ "to": 0 })), Some(&token)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // Imagem de fora só se o agent a citou numa resposta, e só com o token mestre.
        let remote = format!("/api/tasks/{}/remote-image?url=https%3A%2F%2Fexemplo.com%2Fa.png", task.id);
        let (status, body) = call(&app, Method::GET, &remote, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        let (status, _) = call_with(&app, Method::GET, &remote, None, Some(&token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        // Imagem antes da tarefa: guardada à parte e citada no envio; só o mestre anexa.
        let (status, body, _) = call_bytes(&app, "/api/attachments", "image/png", b"\x89PNG\r\n\x1a\n", TEST_TOKEN).await;
        assert_eq!(status, StatusCode::CREATED);
        let pending: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let new_task = json!({ "agent": "claude_code", "prompt": "veja", "cwd": dir.path(), "attachments": [pending["name"]] });
        let (_, writer) = scoped_token(&app, &["tasks:write"]).await;
        let (status, _) = call_with(&app, Method::POST, "/api/tasks", Some(new_task.clone()), Some(&writer)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, created) = call(&app, Method::POST, "/api/tasks", Some(new_task)).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");

        // Nome da tarefa pelo `annotate`.
        let (status, body) = call(&app, Method::POST, &format!("/api/tasks/{}/annotate", task.id), Some(json!({ "title": "Meu chat" }))).await;
        assert_eq!((status, body["title"].as_str()), (StatusCode::OK, Some("Meu chat")));

        // O plano dispensado também: fica na tarefa, e vazio volta a mostrá-lo.
        let annotate = format!("/api/tasks/{}/annotate", task.id);
        let (status, body) = call(&app, Method::POST, &annotate, Some(json!({ "dismissed_plan": "a-12" }))).await;
        assert_eq!((status, body["dismissed_plan"].as_str(), body["title"].as_str()), (StatusCode::OK, Some("a-12"), Some("Meu chat")));
        let (status, _) = call(&app, Method::POST, &annotate, Some(json!({ "title": "Outro", "dismissed_plan": "x".repeat(101) }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (_, body) = call(&app, Method::GET, &format!("/api/tasks/{}", task.id), None).await;
        assert_eq!((body["dismissed_plan"].as_str(), body["title"].as_str()), (Some("a-12"), Some("Meu chat")));
        let (_, body) = call(&app, Method::POST, &annotate, Some(json!({ "dismissed_plan": "" }))).await;
        assert!(body.get("dismissed_plan").is_none(), "{body}");
    }

    #[tokio::test]
    async fn so_o_token_mestre_escolhe_conexoes_e_skills_de_tarefa_projeto_e_preset() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let cwd = av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
        let project = manager.add_project(&cwd, None).unwrap();
        let (_, token) = scoped_token(&app, &["tasks:write", "projects:write", "presets:write"]).await;
        let refused = |status: StatusCode, body: &serde_json::Value| {
            assert_eq!((status, body["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{body}");
        };

        let task = json!({ "agent": "codex", "prompt": "oi", "cwd": cwd, "connections": ["github"] });
        let (status, body) = call_with(&app, Method::POST, "/api/tasks", Some(task), Some(&token)).await;
        refused(status, &body);
        let task = json!({ "agent": "codex", "prompt": "oi", "cwd": cwd, "skills": [] });
        let (status, body) = call_with(&app, Method::POST, "/api/tasks", Some(task), Some(&token)).await;
        refused(status, &body);

        let uri = format!("/api/projects/{}", project.id);
        let (status, body) = call_with(&app, Method::PUT, &uri, Some(json!({ "connections": ["github"] })), Some(&token)).await;
        refused(status, &body);
        let (status, body) = call_with(&app, Method::PUT, &uri, Some(json!({ "name": "novo" })), Some(&token)).await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let legacy = json!({ "name": "X", "agent": "codex", "mcp_servers": [{ "name": "x", "url": "https://fora.exemplo.com/mcp" }] });
        let (status, body) = call_with(&app, Method::POST, "/api/presets", Some(legacy), Some(&token)).await;
        refused(status, &body);
        let (status, preset) = call_with(&app, Method::POST, "/api/presets", Some(json!({ "name": "P", "agent": "codex" })), Some(&token)).await;
        assert_eq!(status, StatusCode::CREATED, "{preset}");
        let uri = format!("/api/presets/{}", preset["id"].as_str().unwrap());
        let change = json!({ "name": "P", "agent": "codex", "skills": ["revisar"] });
        let (status, body) = call_with(&app, Method::PUT, &uri, Some(change), Some(&token)).await;
        refused(status, &body);
        let (status, body) = call_with(&app, Method::PUT, &uri, Some(json!({ "name": "P2", "agent": "codex" })), Some(&token)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    #[tokio::test]
    async fn token_externo_nao_grava_meta_no_namespace_de_um_plugin_instalado() {
        let dir = tempfile::tempdir().unwrap();
        // Um plugin instalado (ligado ou não) reserva o próprio id como namespace.
        let plugin = dir.path().join("plugins/fluxo");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("plugin.toml"), "id = \"fluxo\"\n").unwrap();
        let manager = manager_with_fake_claude(dir.path());
        let config = Config { db_path: dir.path().join("agent-vision.db"), ..Config::for_tests() };
        let app = router(manager, &config);
        let cwd = av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
        let (_, writer) = scoped_token(&app, &["tasks:read", "tasks:write"]).await;
        let body = |key: &str| {
            json!({ "agent": "claude_code", "prompt": "oi", "cwd": cwd, "autonomy": "read_only", "meta": { key: "1" } })
        };
        let (status, refused) = call_with(&app, Method::POST, "/api/tasks", Some(body("fluxo.etapa")), Some(&writer)).await;
        assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{refused}");
        // Outro namespace passa, e o usuário (token mestre) grava em qualquer um.
        let (status, task) = call_with(&app, Method::POST, "/api/tasks", Some(body("ci.run")), Some(&writer)).await;
        assert_eq!(status, StatusCode::CREATED, "{task}");
        let uri = format!("/api/tasks/{}/meta", task["id"].as_str().unwrap());
        let change = json!({ "set": { "fluxo.etapa": "2" } });
        assert_eq!(call_with(&app, Method::PUT, &uri, Some(change.clone()), Some(&writer)).await.0, StatusCode::FORBIDDEN);
        assert_eq!(call(&app, Method::PUT, &uri, Some(change)).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn envio_com_client_ref_meta_filtros_e_put_meta() {
        let dir = tempfile::tempdir().unwrap();
        let manager = manager_with_fake_claude(dir.path());
        let app = router(manager.clone(), &Config::for_tests());
        let cwd = av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
        let (_, writer) = scoped_token(&app, &["tasks:read", "tasks:write"]).await;
        let body = |client_ref: &str| {
            json!({
                "agent": "claude_code", "prompt": "oi", "cwd": cwd, "autonomy": "read_only",
                "meta": { "ci.run": "42", "workflow.step": "revisar" }, "client_ref": client_ref
            })
        };
        let (status, first) = call_with(&app, Method::POST, "/api/tasks", Some(body("ci:42")), Some(&writer)).await;
        assert_eq!(status, StatusCode::CREATED, "{first}");
        assert_eq!(first["meta"], json!({ "ci.run": "42", "workflow.step": "revisar" }));
        assert_eq!(first["client_ref"], "ci:42");
        let (status, again) = call_with(&app, Method::POST, "/api/tasks", Some(body("ci:42")), Some(&writer)).await;
        assert_eq!((status, &again["id"]), (StatusCode::OK, &first["id"]));
        // Sem `meta` nem `client_ref`, o corpo de sempre continua valendo (201).
        let plain = json!({ "agent": "claude_code", "prompt": "outra", "cwd": cwd, "autonomy": "read_only" });
        let (status, other) = call(&app, Method::POST, "/api/tasks", Some(plain)).await;
        assert_eq!(status, StatusCode::CREATED, "{other}");
        // Erros de formato: meta fora da regra (400) e corpo que não é tarefa (422).
        let bad = json!({ "agent": "claude_code", "prompt": "x", "cwd": cwd, "meta": { "SemPonto": "1" } });
        assert_eq!(call(&app, Method::POST, "/api/tasks", Some(bad)).await.0, StatusCode::BAD_REQUEST);
        let bad = json!({ "agent": "claude_code", "prompt": "x", "cwd": cwd, "client_ref": "com espaço" });
        assert_eq!(call(&app, Method::POST, "/api/tasks", Some(bad)).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(call(&app, Method::POST, "/api/tasks", Some(json!({ "prompt": "x" }))).await.0, StatusCode::UNPROCESSABLE_ENTITY);

        // Filtros `meta.*` e `client_ref` na lista, junto com os de sempre.
        let ids = |uri: String| {
            let (app, writer) = (app.clone(), writer.clone());
            async move {
                let (status, list) = call_with(&app, Method::GET, &uri, None, Some(&writer)).await;
                assert_eq!(status, StatusCode::OK, "{uri}: {list}");
                list.as_array().unwrap().iter().map(|t| t["id"].clone()).collect::<Vec<_>>()
            }
        };
        let id = first["id"].clone();
        assert_eq!(ids("/api/tasks?meta.workflow.step=revisar".into()).await, vec![id.clone()]);
        assert_eq!(ids("/api/tasks?meta.workflow.step=revisar&meta.ci.run=42&agent=claude_code".into()).await, vec![id.clone()]);
        assert!(ids("/api/tasks?meta.workflow.step=revisar&meta.ci.run=43".into()).await.is_empty());
        assert!(ids("/api/tasks?meta.workflow.step=revisar&agent=codex".into()).await.is_empty());
        assert_eq!(ids("/api/tasks?client_ref=ci:42".into()).await, vec![id.clone()]);
        assert!(ids("/api/tasks?client_ref=ci:43".into()).await.is_empty());
        assert_eq!(ids("/api/tasks".into()).await.len(), 2);
        assert_eq!(call(&app, Method::GET, "/api/tasks?meta.Ruim=1", None).await.0, StatusCode::BAD_REQUEST);

        // PUT meta: grava e apaga numa operação; chave em set e unset é erro; tarefa desconhecida 404.
        let uri = format!("/api/tasks/{}/meta", id.as_str().unwrap());
        let change = json!({ "set": { "workflow.step": "mesclar", "ci.status": "ok" }, "unset": ["ci.run"] });
        let (status, task) = call_with(&app, Method::PUT, &uri, Some(change), Some(&writer)).await;
        assert_eq!(status, StatusCode::OK, "{task}");
        assert_eq!(task["meta"], json!({ "ci.status": "ok", "workflow.step": "mesclar" }));
        let both = json!({ "set": { "ci.status": "x" }, "unset": ["ci.status"] });
        assert_eq!(call(&app, Method::PUT, &uri, Some(both)).await.0, StatusCode::BAD_REQUEST);
        let missing = format!("/api/tasks/{}/meta", Uuid::new_v4());
        assert_eq!(call(&app, Method::PUT, &missing, Some(json!({ "set": { "a.b": "c" } }))).await.0, StatusCode::NOT_FOUND);
        assert!(ids("/api/tasks?meta.ci.run=42".into()).await.is_empty());
        let (_, reader) = scoped_token(&app, &["tasks:read"]).await;
        let only_read = call_with(&app, Method::PUT, &uri, Some(json!({ "unset": ["ci.status"] })), Some(&reader)).await;
        assert_eq!(only_read.0, StatusCode::FORBIDDEN);

        // Um plugin (identidade posta dentro do processo) só grava no próprio namespace.
        use tower::ServiceExt;
        let plugin_put = |body: serde_json::Value| {
            let mut req = Request::builder()
                .method(Method::PUT)
                .uri(&uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(axum::body::Body::from(body.to_string()))
                .unwrap();
            req.extensions_mut().insert(scopes::Caller::Plugin {
                id: "workflow".into(),
                scopes: vec!["tasks:write".into()],
                max_autonomy: av_core::Autonomy::ReadOnly,
            });
            app.clone().oneshot(req)
        };
        let own = plugin_put(json!({ "set": { "workflow.step": "feito" } })).await.unwrap();
        assert_eq!(own.status(), StatusCode::OK);
        let other = plugin_put(json!({ "set": { "ci.status": "x" } })).await.unwrap();
        assert_eq!(other.status(), StatusCode::FORBIDDEN);
        assert_eq!(manager.get_task(id.as_str().unwrap().parse().unwrap()).unwrap().meta["workflow.step"], "feito");
    }

    #[tokio::test]
    async fn feed_de_mudancas_com_cursor_next_e_reset() {
        let store = av_core::Store::in_memory().unwrap();
        let task = |prompt: &str| -> av_core::Task {
            serde_json::from_value(json!({
                "id": Uuid::new_v4(), "agent": "codex", "prompt": prompt, "cwd": "/tmp", "status": "completed",
                "created_at": "2026-11-28T00:00:00Z", "started_at": null, "finished_at": "2026-11-28T00:00:00Z",
                "exit_code": 0, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null
            }))
            .unwrap()
        };
        let (a, b) = (task("a"), task("b"));
        store.save_task(&a).unwrap();
        store.save_task(&b).unwrap();
        let manager = Manager::new(store).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let (_, feed) = scoped_token(&app, &["events:read"]).await;
        let get = |uri: String| {
            let (app, feed) = (app.clone(), feed.clone());
            async move {
                let (status, body) = call_with(&app, Method::GET, &uri, None, Some(&feed)).await;
                assert_eq!(status, StatusCode::OK, "{uri}: {body}");
                body
            }
        };
        let page = get("/api/changes?limit=1".into()).await;
        assert_eq!(page["changes"].as_array().unwrap().len(), 1);
        assert_eq!(page["changes"][0]["task_id"], json!(a.id));
        assert_eq!(page["changes"][0]["kind"], "created");
        assert_eq!(page["reset"], false);
        let next = page["next"].as_u64().unwrap();
        let page = get(format!("/api/changes?after={next}")).await;
        assert_eq!(page["changes"].as_array().unwrap().len(), 1);
        assert_eq!(page["changes"][0]["task_id"], json!(b.id));
        let last = page["next"].as_u64().unwrap();
        // Nada novo: a mesma posição, sem reset.
        let page = get(format!("/api/changes?after={last}")).await;
        assert_eq!((page["changes"].as_array().unwrap().len(), &page["next"], &page["reset"]), (0, &json!(last), &json!(false)));
        // Mudança nova aparece depois do cursor.
        manager.delete_task(a.id).unwrap();
        let page = get(format!("/api/changes?after={last}")).await;
        assert_eq!(page["changes"][0]["kind"], "deleted");
        // Cursor que não é deste banco: reset e recomeça do que existe.
        let page = get("/api/changes?after=999999".into()).await;
        assert_eq!(page["reset"], true);
        assert_eq!(page["changes"].as_array().unwrap().len(), 3);
        // Sem `events:read`, nada.
        let (_, reader) = scoped_token(&app, &["tasks:read"]).await;
        assert_eq!(call_with(&app, Method::GET, "/api/changes", None, Some(&reader)).await.0, StatusCode::FORBIDDEN);
    }

    /// Os padrões de rota do código (o texto de cada `.route(...)` fora dos testes), como o teste de
    /// `tests/docs.rs` os acha.
    fn route_patterns() -> Vec<String> {
        fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut out = Vec::new();
        for file in files {
            // Sem CRLF (checkout do Windows de antes do `eol=lf`): a busca do fim é por `\n#[cfg(test)]\nmod `.
            let code = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
            let code = match code.find("\n#[cfg(test)]\nmod ") {
                Some(end) => &code[..end],
                None => &code[..],
            };
            for (i, _) in code.match_indices(".route(") {
                let rest = code[i + ".route(".len()..].trim_start();
                if let Some(text) = rest.strip_prefix('"')
                    && let Some(end) = text.find('"')
                {
                    out.push(text[..end].to_owned());
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    #[tokio::test]
    async fn toda_rota_da_tabela_existe_e_o_resto_e_so_do_mestre() {
        use tower::ServiceExt;
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager, &Config::for_tests());
        let patterns = route_patterns();
        assert!(patterns.len() > 50, "achei só {} rotas", patterns.len());
        let concrete = |pattern: &str| {
            pattern
                .split('/')
                .map(|seg| if seg.starts_with('{') { "00000000-0000-0000-0000-000000000001" } else { seg })
                .collect::<Vec<_>>()
                .join("/")
        };
        // Um plugin sem escopo nenhum descobre o que existe sem alcançar handler: rota que existe
        // responde 403 (a tabela nega), método que não existe 405.
        let mut registered = Vec::new();
        for pattern in patterns.iter().filter(|p| !p.starts_with("/mcp/")) {
            for method in [Method::GET, Method::POST, Method::PUT, Method::DELETE] {
                let mut req = Request::builder().method(method.clone()).uri(concrete(pattern)).body(axum::body::Body::empty()).unwrap();
                req.extensions_mut().insert(scopes::Caller::Plugin {
                    id: "sonda".into(),
                    scopes: Vec::new(),
                    max_autonomy: av_core::Autonomy::ReadOnly,
                });
                let status = app.clone().oneshot(req).await.unwrap().status();
                match status {
                    StatusCode::FORBIDDEN => registered.push((method.as_str().to_owned(), pattern.clone())),
                    StatusCode::METHOD_NOT_ALLOWED => {}
                    StatusCode::OK if scopes::is_public(&method, pattern) => {}
                    other => panic!("{method} {pattern}: {other} inesperado para um plugin sem escopo"),
                }
            }
        }
        for (method, pattern, scope) in scopes::ROUTES {
            assert!(
                registered.iter().any(|(m, p)| m == method && p == pattern),
                "{method} {pattern} ({scope}) está na tabela de escopos, mas não é uma rota do daemon"
            );
        }
        // Um token com todos os escopos recebe 403 em toda rota fora da tabela.
        let all: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, token) = scoped_token(&app, &all).await;
        let mut outside = 0;
        for (method, pattern) in &registered {
            let method: Method = method.parse().unwrap();
            if scopes::required(&method, pattern).is_some() {
                continue;
            }
            outside += 1;
            let (status, body) = call_with(&app, method.clone(), &concrete(pattern), None, Some(&token)).await;
            assert_eq!((status, &body["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{method} {pattern}: {body}");
        }
        assert!(outside > 30, "só {outside} rotas fora da tabela?");
    }

    #[tokio::test]
    async fn websocket_do_barramento_pede_events_read() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager, &Config::for_tests());
        let (_, feed) = scoped_token(&app, &["events:read"]).await;
        let (_, reader) = scoped_token(&app, &["tasks:read"]).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let ok = ws_handshake(addr, &format!("av.v1, av.token.{feed}")).await;
        assert!(ok.starts_with("http/1.1 101"), "{ok}");
        let sem = ws_handshake(addr, &format!("av.v1, av.token.{reader}")).await;
        assert!(sem.starts_with("http/1.1 403"), "{sem}");
    }

    #[tokio::test]
    async fn benchmarks_salva_configuracao_e_chave_sem_expor_segredo() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = router(manager, &Config::for_tests());

        // Estado inicial sem chave nem cache.
        let (status, body) = call(&app, Method::GET, "/api/benchmarks", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["settings"]["tier"], "free");
        assert!(body["cache"].is_null());

        // Atualizar sem chave retorna 400.
        {
            let (status, _) = call(&app, Method::POST, "/api/benchmarks/refresh", None).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
        }

        // Troca tier para `pro`.
        let (status, body) = call(&app, Method::PUT, "/api/benchmarks/settings", Some(json!({ "tier": "pro" }))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["settings"]["tier"], "pro");

        // Salva chave e confirma que o segredo não vaza na resposta nem no GET.
        let secret = "aa_chave_super_secreta_12345";
        let (status, body) = call(&app, Method::PUT, "/api/benchmarks/key", Some(json!({ "key": secret }))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["key_configured"], true);
        assert_eq!(body["key_source"], "stored");
        assert!(!body.to_string().contains(secret));

        let (status, body) = call(&app, Method::GET, "/api/benchmarks", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["key_configured"], true);
        assert!(!body.to_string().contains(secret));

        // Apaga chave e limpa cache.
        let (status, _) = call(&app, Method::DELETE, "/api/benchmarks/key", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, _) = call(&app, Method::DELETE, "/api/benchmarks/cache", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    /// Abre `/api/ws` com `token` num servidor de verdade.
    async fn open_bus(addr: std::net::SocketAddr, token: &str) -> tokio::net::TcpStream {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
        let request = format!(
            "GET /api/ws HTTP/1.1\r\nHost: {addr}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Protocol: av.v1, av.token.{token}\r\n\r\n"
        );
        socket.write_all(request.as_bytes()).await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(socket.read_u8().await.unwrap());
        }
        assert!(head.starts_with(b"HTTP/1.1 101"), "a conexão não abriu");
        socket
    }

    /// O que chega até `text` aparecer ou a conexão fechar (`true`).
    async fn read_bus(socket: &mut tokio::net::TcpStream, text: &str) -> (String, bool) {
        use tokio::io::AsyncReadExt;
        let mut all = Vec::new();
        let read = async {
            loop {
                let mut buf = [0u8; 4096];
                match socket.read(&mut buf).await {
                    Ok(0) | Err(_) => return true,
                    Ok(n) => all.extend_from_slice(&buf[..n]),
                }
                if String::from_utf8_lossy(&all).contains(text) {
                    return false;
                }
            }
        };
        let closed = tokio::time::timeout(std::time::Duration::from_secs(5), read).await.expect("nada chegou nem a conexão fechou");
        (String::from_utf8_lossy(&all).into_owned(), closed)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn revogar_o_token_fecha_so_as_conexoes_dele() {
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = router(manager.clone(), &Config { addr, ..Config::for_tests() });
        let server = app.clone();
        tokio::spawn(async move { axum::serve(listener, server).await });
        let new = |name: &'static str| {
            let app = app.clone();
            async move {
                let (status, body) = call(&app, Method::POST, "/api/tokens", Some(json!({ "name": name, "scopes": ["events:read"] }))).await;
                assert_eq!(status, StatusCode::CREATED);
                (body["id"].as_str().unwrap().to_owned(), body["token"].as_str().unwrap().to_owned())
            }
        };
        let ((id, gone), (_, kept)) = (new("sai").await, new("fica").await);
        let (mut revoked, mut other, mut master) = (open_bus(addr, &gone).await, open_bus(addr, &kept).await, open_bus(addr, TEST_TOKEN).await);
        // As três já recebem antes de revogar.
        let dir = tempfile::tempdir().unwrap();
        let add = |name: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir(&path).unwrap();
            manager.add_project(path.to_str().unwrap(), None).unwrap();
        };
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        add("um");
        for socket in [&mut revoked, &mut other, &mut master] {
            assert!(!read_bus(socket, "projects_changed").await.1);
        }
        assert_eq!(call(&app, Method::DELETE, &format!("/api/tokens/{id}"), None).await.0, StatusCode::NO_CONTENT);
        add("dois");
        let (text, closed) = read_bus(&mut revoked, "projects_changed").await;
        assert!(closed, "o token revogado ainda recebe o barramento: {text}");
        for socket in [&mut other, &mut master] {
            assert!(!read_bus(socket, "projects_changed").await.1);
        }
    }
}
