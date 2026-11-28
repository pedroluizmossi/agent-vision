//! Hospedeiro dos plugins: abre o processo de cada plugin ligado e aprovado **sempre** pelo sandbox
//! ([`crate::sandbox::command`]), conversa com ele por JSON-RPC ([`super::rpc`]) e cuida do ciclo de vida.
//!
//! - **Quando sobe:** com o daemon ([`Hosts::start`]) o plugin com `contributes.events` (precisa seguir o
//!   feed) e o que não oferece ferramentas nem fonte de work items (só age por conta própria); o que só tem
//!   `contributes.tools` ou `contributes.work_items` sobe **sob demanda**, na primeira chamada de
//!   ferramenta ou pedido `work_items/*` ([`super::work_items`]), e para depois de [`Timings::idle`] sem uso.
//! - **Sem sandbox, nada roda:** o estado vira `blocked` com o motivo (sem a ferramenta, teste real
//!   falhando, interpretador fora do sandbox). No macOS vale ainda [`MACOS_SANDBOX_VERIFIED`]: o
//!   perfil do `sandbox-exec` só pode ser conferido no CI, e a constante volta a `false` se o job
//!   `sandbox-macos` deixar de passar; não há variável para rodar sem sandbox.
//! - **Subida:** processo no sandbox, depois o pedido `initialize`, com prazo [`Timings::init`]. Falhar ao
//!   iniciar (o processo sai, responde erro, ou não responde no prazo) deixa o plugin `crashed` na hora:
//!   reiniciar não conserta um plugin que não sobe.
//! - **Queda** depois de rodando: reinicia com espera crescente ([`Timings::backoff`], dobrando até
//!   [`Timings::backoff_max`]); depois de [`Timings::crash_limit`] quedas em [`Timings::crash_window`],
//!   fica `crashed` até o usuário desligar e ligar. O plugin sob demanda não reinicia sozinho: volta na
//!   próxima chamada (as quedas contam do mesmo jeito).
//! - **Encerramento:** pedido `shutdown` (prazo [`Timings::shutdown`]), depois [`crate::sandbox::stop`]
//!   (`SIGTERM`, `SIGKILL` depois de [`Timings::stop_grace`]). Vale para desligar o plugin, para o
//!   manifesto que mudou (volta a `needs_approval`, sai de [`Registry::approved`]) e para o desligamento
//!   do daemon ([`Hosts::shutdown`], dentro do `tokio::join!` do `serve`). A reconciliação
//!   ([`Hosts::sync`]) roda a cada [`Timings::reconcile`] e logo depois de ligar, desligar ou configurar.
//! - **Eventos** ([`Hosts::follow_changes`]): o feed durável (`Manager::changes`) vai em lotes de até
//!   [`CHANGES_BATCH`] pelo pedido `changes`; o cursor de cada plugin fica em `settings`
//!   (`plugin-cursor:<id>`, fora da configuração) e só avança quando o plugin responde sem erro. Na
//!   primeira vez começa no fim do feed; parado, o plugin não perde nada dentro da retenção, e um cursor
//!   que ficou para trás chega com `reset: true`.
//! - **A API** que o plugin chama (método `api`) passa pela ponte ([`super::bridge`]) com a identidade
//!   [`Caller::Plugin`]: os escopos e o teto de autonomia aprovados.
//! - **Estado** em [`Runtime`], publicado no barramento (`BusMessage::PluginsChanged`) a cada mudança, e
//!   **log** por plugin em [`PluginLog`] (memória + arquivo fora da pasta do plugin).

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use av_core::Manager;
use av_core::process::{CappedLines, Line};
use axum::Router;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::process::Child;
use tokio::sync::watch;

use super::logs::PluginLog;
use super::registry::{ApprovedPlugin, Registry, Runtime};
use super::rpc::{self, Handler, METHOD_NOT_FOUND, Peer, RpcError};
use super::{LogLine, bridge};
use crate::sandbox::{self, Availability, SandboxSpec};
use crate::scopes::Caller;
use crate::tool_sources::SourceCatalog;

/// O perfil do `sandbox-exec` passou no job de CI do macOS (`sandbox-macos`, execução 46105678945 do
/// GitHub Actions, com os testes de integração do sandbox). Com `false`, plugins ficam bloqueados no macOS
/// (decisão 0011): é o que fazer se o job deixar de passar. Só serve para bloquear: não existe o contrário.
pub const MACOS_SANDBOX_VERIFIED: bool = true;

/// Mudanças do feed por pedido `changes`.
pub const CHANGES_BATCH: usize = 100;
/// Teto de uma linha do stderr do plugin (o resto é descartado).
const STDERR_LINE: usize = 16 * 1024;
/// Validade do catálogo de ferramentas de um plugin rodando.
const CATALOG_TTL: Duration = Duration::from_secs(60);
/// Prefixo da chave do cursor do feed em `settings`.
const CURSOR_KEY: &str = "plugin-cursor:";

/// Prazos do hospedeiro. [`Timings::default`] é o do daemon; os testes encurtam.
#[derive(Debug, Clone)]
pub struct Timings {
    /// Prazo da resposta ao `initialize`.
    pub init: Duration,
    /// Prazo da resposta ao `shutdown`.
    pub shutdown: Duration,
    /// Entre o `SIGTERM` e o `SIGKILL`.
    pub stop_grace: Duration,
    /// Sem uso, o plugin sob demanda para.
    pub idle: Duration,
    /// Intervalo da reconciliação com o registro.
    pub reconcile: Duration,
    /// Primeira espera antes de reiniciar (dobra a cada queda).
    pub backoff: Duration,
    pub backoff_max: Duration,
    /// Quedas dentro desta janela...
    pub crash_window: Duration,
    /// ...a partir de quantas o plugin fica `crashed`.
    pub crash_limit: usize,
    /// Sem aviso do barramento, de quanto em quanto tempo o feed é relido.
    pub events_poll: Duration,
    /// Espera depois de o plugin não confirmar um lote.
    pub events_retry: Duration,
    /// Prazo da resposta ao `changes`.
    pub changes: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            init: Duration::from_secs(10),
            shutdown: Duration::from_secs(2),
            stop_grace: Duration::from_secs(3),
            idle: Duration::from_secs(10 * 60),
            reconcile: Duration::from_secs(5),
            backoff: Duration::from_secs(1),
            backoff_max: Duration::from_secs(30),
            crash_window: Duration::from_secs(60),
            crash_limit: 3,
            events_poll: Duration::from_secs(5),
            events_retry: Duration::from_secs(5),
            changes: Duration::from_secs(30),
        }
    }
}

/// Como o hospedeiro descobre se há sandbox (os testes trocam).
pub type AvailabilityFn = fn() -> Availability;

/// O sandbox desta máquina, com a regra do macOS.
pub fn availability() -> Availability {
    if cfg!(target_os = "macos") && !MACOS_SANDBOX_VERIFIED {
        return Availability::Unavailable {
            reason: "no macOS os plugins ficam bloqueados até o teste do sandbox-exec passar no CI (decisão 0011)".into(),
        };
    }
    sandbox::detect()
}

/// Opções do hospedeiro (os testes trocam os prazos e o sandbox).
#[derive(Clone)]
pub struct HostOptions {
    pub timings: Timings,
    pub availability: AvailabilityFn,
    pub bridge: bridge::Limits,
}

impl Default for HostOptions {
    fn default() -> Self {
        Self { timings: Timings::default(), availability, bridge: bridge::Limits::default() }
    }
}

/// Todos os hospedeiros, um por plugin ligado e aprovado. Fica no `AppState`.
pub struct Hosts {
    registry: Arc<Registry>,
    manager: Manager,
    /// O roteador do daemon, para a ponte (preenchido depois de montado: o estado dele tem `Hosts`).
    router: OnceLock<Router>,
    hosts: Mutex<HashMap<String, Arc<Host>>>,
    /// Logs por plugin; sobrevivem ao processo (desligar não apaga o que aconteceu).
    logs: Mutex<HashMap<String, Arc<PluginLog>>>,
    logs_dir: Option<PathBuf>,
    options: HostOptions,
    /// `start` foi chamado (o `serve`): só então algum plugin roda. O `router` dos testes não sobe nada.
    started: AtomicBool,
    closing: AtomicBool,
    /// Serializa as reconciliações.
    sync_lock: tokio::sync::Mutex<()>,
}

/// Um plugin com processo (rodando, subindo, ou parado com o estado guardado).
struct Host {
    id: String,
    /// O que foi aprovado e é executado (a configuração é atualizada no lugar).
    plugin: Mutex<ApprovedPlugin>,
    always_on: bool,
    status: watch::Sender<Status>,
    /// `true`: o supervisor deve parar.
    stop: watch::Sender<bool>,
    last_used: Mutex<Instant>,
    crashes: Mutex<VecDeque<Instant>>,
    catalog: Mutex<Option<(Instant, SourceCatalog)>>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    log: Arc<PluginLog>,
}

#[derive(Clone)]
struct Status {
    runtime: Runtime,
    peer: Option<Peer>,
}

/// O que se pede de um plugin sob demanda.
#[derive(Clone, Copy)]
enum Demand {
    Tools,
    WorkItems,
}

/// Fim de uma sessão do processo.
enum End {
    Stopped,
    Idle,
    Crashed(String),
}

enum LaunchError {
    Blocked(String),
    Failed(String),
    /// Pediram para parar enquanto subia.
    Stopped,
}

impl Host {
    fn new(plugin: ApprovedPlugin, log: Arc<PluginLog>) -> Self {
        let contributes = &plugin.manifest.contributes;
        // Ferramentas e fonte de work items sobem sob demanda; só eventos (ou nada a atender) pede ficar no ar.
        let always_on = contributes.events || (!contributes.tools && contributes.work_items.is_none());
        Self {
            id: plugin.manifest.id.clone(),
            plugin: Mutex::new(plugin),
            always_on,
            status: watch::channel(Status { runtime: Runtime::NotStarted, peer: None }).0,
            stop: watch::channel(false).0,
            last_used: Mutex::new(Instant::now()),
            crashes: Mutex::new(VecDeque::new()),
            catalog: Mutex::new(None),
            task: Mutex::new(None),
            log,
        }
    }

    fn runtime(&self) -> Runtime {
        self.status.borrow().runtime.clone()
    }

    fn touch(&self) {
        *self.last_used.lock().unwrap() = Instant::now();
    }

    fn active(&self) -> bool {
        self.task.lock().unwrap().as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Registra a queda e devolve quantas houve dentro da janela.
    fn record_crash(&self, window: Duration) -> usize {
        let mut crashes = self.crashes.lock().unwrap();
        let now = Instant::now();
        crashes.push_back(now);
        while crashes.front().is_some_and(|t| now.duration_since(*t) > window) {
            crashes.pop_front();
        }
        crashes.len()
    }
}

impl Hosts {
    pub fn new(registry: Arc<Registry>, manager: Manager, logs_dir: Option<PathBuf>, options: HostOptions) -> Arc<Self> {
        Arc::new(Self {
            registry,
            manager,
            router: OnceLock::new(),
            hosts: Mutex::new(HashMap::new()),
            logs: Mutex::new(HashMap::new()),
            logs_dir,
            options,
            started: AtomicBool::new(false),
            closing: AtomicBool::new(false),
            sync_lock: tokio::sync::Mutex::new(()),
        })
    }

    /// Liga a ponte ao roteador do daemon (uma vez, logo depois de montá-lo).
    pub fn set_router(&self, router: Router) {
        let _ = self.router.set(router);
    }

    /// Começa a rodar plugins: a primeira reconciliação e depois uma a cada [`Timings::reconcile`].
    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        // O teste real do sandbox leva alguns segundos na primeira vez: já adianta.
        drop(tokio::task::spawn_blocking(self.options.availability));
        let weak = Arc::downgrade(self);
        let every = self.options.timings.reconcile;
        tokio::spawn(async move {
            loop {
                let Some(hosts) = weak.upgrade() else { return };
                if hosts.closing.load(Ordering::SeqCst) {
                    return;
                }
                hosts.sync().await;
                drop(hosts);
                tokio::time::sleep(every).await;
            }
        });
    }

    /// Como este hospedeiro confere o sandbox (o de verdade, ou o dos testes).
    pub fn availability_fn(&self) -> AvailabilityFn {
        self.options.availability
    }

    /// Estado de execução de um plugin; `None` se ele não tem hospedeiro (desligado ou nunca subiu).
    pub fn runtime(&self, id: &str) -> Option<Runtime> {
        self.hosts.lock().unwrap().get(id).map(|h| h.runtime())
    }

    /// As linhas de log guardadas do plugin (vazio se nunca rodou).
    pub fn logs(&self, id: &str) -> Vec<LogLine> {
        self.logs.lock().unwrap().get(id).map(|l| l.lines()).unwrap_or_default()
    }

    fn log_for(&self, id: &str) -> Arc<PluginLog> {
        self.logs
            .lock()
            .unwrap()
            .entry(id.to_owned())
            .or_insert_with(|| Arc::new(PluginLog::new(self.logs_dir.as_deref(), id)))
            .clone()
    }

    /// Reconcilia com o registro: encerra o que não está mais ligado e aprovado (ou cujo manifesto
    /// mudou), avisa mudança de configuração e sobe o que deve ficar sempre rodando.
    pub async fn sync(self: &Arc<Self>) {
        if !self.started.load(Ordering::SeqCst) || self.closing.load(Ordering::SeqCst) {
            return;
        }
        let _guard = self.sync_lock.lock().await;
        let (registry, manager) = (self.registry.clone(), self.manager.clone());
        let approved = match tokio::task::spawn_blocking(move || registry.approved(&manager)).await {
            Ok(Ok(list)) => list,
            Ok(Err(e)) => {
                tracing::warn!("plugins: não deu para ler os plugins aprovados: {e}");
                return;
            }
            Err(_) => return,
        };
        let mut gone = Vec::new();
        let mut to_start = Vec::new();
        {
            let mut hosts = self.hosts.lock().unwrap();
            let ids: Vec<String> = hosts.keys().cloned().collect();
            for id in ids {
                let current = approved.iter().find(|p| p.manifest.id == id);
                let host = hosts[&id].clone();
                let same = current.is_some_and(|p| host.plugin.lock().unwrap().manifest == p.manifest);
                if !same {
                    gone.push(hosts.remove(&id).expect("chave existe"));
                }
            }
            for plugin in &approved {
                let host = match hosts.get(&plugin.manifest.id) {
                    Some(host) => {
                        let changed = {
                            let mut current = host.plugin.lock().unwrap();
                            let changed = current.config != plugin.config;
                            current.config = plugin.config.clone();
                            changed
                        };
                        if changed && let Some(peer) = host.status.borrow().peer.clone() {
                            host.log.host("configuração alterada");
                            let _ = peer.notify("config_changed", json!({ "config": plugin.config }));
                        }
                        host.clone()
                    }
                    None => {
                        let host = Arc::new(Host::new(plugin.clone(), self.log_for(&plugin.manifest.id)));
                        hosts.insert(plugin.manifest.id.clone(), host.clone());
                        host
                    }
                };
                if host.always_on && !host.active() && matches!(host.runtime(), Runtime::NotStarted) {
                    to_start.push(host);
                }
            }
        }
        for host in gone {
            host.log.host("plugin desligado, sem aprovação ou com o manifesto alterado: encerrando");
            self.stop_host(&host).await;
            self.manager.notify_plugins_changed();
        }
        for host in to_start {
            self.launch(&host);
        }
    }

    /// Encerra todos os plugins (desligamento do daemon). Depois disso, nada sobe mais.
    pub async fn shutdown(&self) {
        self.closing.store(true, Ordering::SeqCst);
        let hosts: Vec<Arc<Host>> = self.hosts.lock().unwrap().drain().map(|(_, h)| h).collect();
        futures_util::future::join_all(hosts.iter().map(|h| self.stop_host(h))).await;
    }

    /// Pede ao supervisor para parar e espera ele terminar (processo encerrado).
    async fn stop_host(&self, host: &Host) {
        host.stop.send_replace(true);
        let task = host.task.lock().unwrap().take();
        if let Some(mut task) = task {
            let t = &self.options.timings;
            let limit = t.shutdown + t.stop_grace + Duration::from_secs(5);
            if tokio::time::timeout(limit, &mut task).await.is_err() {
                tracing::warn!(plugin = %host.id, "o plugin não encerrou no prazo; abortando o supervisor");
                task.abort();
            }
        }
    }

    /// Sobe o supervisor do plugin, se ainda não está ativo.
    fn launch(self: &Arc<Self>, host: &Arc<Host>) {
        if self.closing.load(Ordering::SeqCst) {
            return;
        }
        let mut task = host.task.lock().unwrap();
        if task.as_ref().is_some_and(|t| !t.is_finished()) {
            return;
        }
        host.stop.send_replace(false);
        host.status.send_modify(|s| s.runtime = Runtime::Starting);
        *task = Some(tokio::spawn(self.clone().supervise(host.clone())));
    }

    fn set(&self, host: &Host, runtime: Runtime, peer: Option<Peer>) {
        let changed = host.status.borrow().runtime != runtime;
        if changed {
            let detail = runtime.reason().map(|r| format!(": {r}")).unwrap_or_default();
            host.log.host(&format!("estado: {}{detail}", state_name(&runtime)));
        }
        host.status.send_replace(Status { runtime, peer });
        if changed {
            self.manager.notify_plugins_changed();
        }
    }

    async fn supervise(self: Arc<Self>, host: Arc<Host>) {
        let mut stop = host.stop.subscribe();
        let t = self.options.timings.clone();
        loop {
            if *stop.borrow() {
                self.set(&host, Runtime::Stopped, None);
                return;
            }
            self.set(&host, Runtime::Starting, None);
            let (child, peer) = match self.spawn_process(&host, &mut stop).await {
                Ok(session) => session,
                Err(LaunchError::Blocked(reason)) => return self.set(&host, Runtime::Blocked(reason), None),
                Err(LaunchError::Failed(reason)) => return self.set(&host, Runtime::Crashed(reason), None),
                Err(LaunchError::Stopped) => return self.set(&host, Runtime::Stopped, None),
            };
            match self.run_session(&host, child, peer, &mut stop).await {
                End::Stopped | End::Idle => return self.set(&host, Runtime::Stopped, None),
                End::Crashed(reason) => {
                    host.log.host(&format!("o plugin caiu: {reason}"));
                    let n = host.record_crash(t.crash_window);
                    if n >= t.crash_limit {
                        let reason = format!(
                            "{reason} ({n} quedas em {} s; desligue e ligue o plugin para tentar de novo)",
                            t.crash_window.as_secs()
                        );
                        return self.set(&host, Runtime::Crashed(reason), None);
                    }
                    if !host.always_on {
                        return self.set(&host, Runtime::Stopped, None);
                    }
                    let wait = t.backoff.saturating_mul(1 << (n - 1).min(16)).min(t.backoff_max);
                    host.log.host(&format!("reiniciando em {:.1} s", wait.as_secs_f32()));
                    self.set(&host, Runtime::Starting, None);
                    tokio::select! {
                        _ = tokio::time::sleep(wait) => {}
                        _ = stop.wait_for(|s| *s) => {}
                    }
                }
            }
        }
    }

    /// A `SandboxSpec` do plugin aprovado: pastas canônicas, o programa resolvido e só as variáveis do
    /// protocolo.
    fn spec(plugin: &ApprovedPlugin) -> Result<SandboxSpec, String> {
        let canon = |p: &std::path::Path| p.canonicalize().map_err(|e| format!("{}: {e}", p.display()));
        let mut command = vec![canon(&plugin.manifest.program)?.display().to_string()];
        command.extend(plugin.manifest.command.iter().skip(1).cloned());
        Ok(SandboxSpec {
            plugin_dir: canon(&plugin.dir)?,
            data_dir: canon(&plugin.data_dir)?,
            command,
            network: plugin.manifest.permissions.network,
            env: vec![
                ("AV_PLUGIN_ID".into(), plugin.manifest.id.clone()),
                ("AV_PLUGIN_API".into(), plugin.manifest.api.to_string()),
            ],
        })
    }

    /// Abre o processo no sandbox e faz o `initialize`.
    async fn spawn_process(
        self: &Arc<Self>,
        host: &Arc<Host>,
        stop: &mut watch::Receiver<bool>,
    ) -> Result<(Child, Peer), LaunchError> {
        let check = self.options.availability;
        match tokio::task::spawn_blocking(check).await {
            Ok(Availability::Ready { .. }) => {}
            Ok(Availability::Unavailable { reason }) => return Err(LaunchError::Blocked(format!("sandbox indisponível: {reason}"))),
            Err(e) => return Err(LaunchError::Failed(format!("não deu para conferir o sandbox: {e}"))),
        }
        let plugin = host.plugin.lock().unwrap().clone();
        let spec = Self::spec(&plugin).map_err(LaunchError::Blocked)?;
        let mut command = tokio::task::spawn_blocking(move || sandbox::command(&spec))
            .await
            .map_err(|e| LaunchError::Failed(e.to_string()))?
            .map_err(|e| LaunchError::Blocked(format!("{e:#}")))?;
        let mut child = command.spawn().map_err(|e| LaunchError::Failed(format!("não deu para abrir o processo: {e}")))?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            sandbox::stop(&mut child, self.options.timings.stop_grace).await;
            return Err(LaunchError::Failed("o processo abriu sem os canais padrão".into()));
        };
        let log = host.log.clone();
        tokio::spawn(async move {
            let mut lines = CappedLines::new(stderr, STDERR_LINE);
            while let Ok(Some(line)) = lines.next_line().await {
                match line {
                    Line::Text(text) => log.push("stderr", None, &text),
                    Line::TooLong(n) => log.host(&format!("linha de {n} bytes no stderr descartada")),
                }
            }
        });
        let handler = Arc::new(PluginHandler {
            hosts: Arc::downgrade(self),
            caller: caller_for(&plugin),
            log: host.log.clone(),
        });
        let log = host.log.clone();
        let peer = rpc::start(stdout, stdin, handler, Arc::new(move |line| log.host(&line)));
        host.log.host(&format!("processo aberto no sandbox (pid {})", child.id().unwrap_or_default()));
        let init = json!({
            "api": plugin.manifest.api,
            "plugin": { "id": plugin.manifest.id, "version": plugin.manifest.version },
            "config": plugin.config,
            "data_dir": plugin.data_dir.canonicalize().unwrap_or(plugin.data_dir.clone()),
        });
        let result = tokio::select! {
            result = peer.request("initialize", init, self.options.timings.init) => Some(result),
            _ = stop.wait_for(|s| *s) => None,
        };
        match result {
            Some(Ok(Value::Object(_))) => Ok((child, peer)),
            None => {
                peer.close("encerrado pelo hospedeiro durante o initialize");
                sandbox::stop(&mut child, self.options.timings.stop_grace).await;
                Err(LaunchError::Stopped)
            }
            Some(failed) => {
                let reason = match failed {
                    Ok(_) => "o initialize devolveu algo que não é um objeto".to_owned(),
                    Err(e) => format!("o initialize falhou: {}", e.message),
                };
                peer.close(reason.clone());
                sandbox::stop(&mut child, self.options.timings.stop_grace).await;
                Err(LaunchError::Failed(reason))
            }
        }
    }

    async fn run_session(self: &Arc<Self>, host: &Arc<Host>, mut child: Child, peer: Peer, stop: &mut watch::Receiver<bool>) -> End {
        let t = self.options.timings.clone();
        host.touch();
        *host.catalog.lock().unwrap() = None;
        self.set(host, Runtime::Running, Some(peer.clone()));
        let events = host
            .plugin
            .lock()
            .unwrap()
            .manifest
            .contributes
            .events
            .then(|| tokio::spawn(self.clone().follow_changes(host.clone(), peer.clone())));
        let end = loop {
            let idle_at = tokio::time::Instant::from_std(*host.last_used.lock().unwrap() + t.idle);
            tokio::select! {
                status = child.wait() => break End::Crashed(exit_reason(status)),
                reason = peer.closed() => break End::Crashed(reason),
                _ = stop.wait_for(|s| *s) => break End::Stopped,
                _ = tokio::time::sleep_until(idle_at), if !host.always_on => {
                    if host.last_used.lock().unwrap().elapsed() >= t.idle {
                        host.log.host("ocioso: encerrando até a próxima chamada");
                        break End::Idle;
                    }
                }
            }
        };
        // A saída fecha junto com o fim do processo: se ele saiu, o código diz mais que o motivo da conexão.
        let end = match end {
            End::Crashed(reason) => match tokio::time::timeout(Duration::from_millis(500), child.wait()).await {
                Ok(status) => End::Crashed(exit_reason(status)),
                Err(_) => End::Crashed(reason),
            },
            other => other,
        };
        if let Some(events) = events {
            events.abort();
        }
        *host.catalog.lock().unwrap() = None;
        if matches!(end, End::Stopped | End::Idle) && !peer.is_closed() {
            // Não importa a resposta: dá a chance de gravar o estado e sair sozinho.
            let _ = peer.request("shutdown", Value::Null, t.shutdown).await;
        }
        peer.close("encerrado pelo hospedeiro");
        sandbox::stop(&mut child, t.stop_grace).await;
        end
    }

    /// Garante o plugin rodando e devolve a conexão (sobe o sob demanda).
    async fn ensure_running(self: &Arc<Self>, host: &Arc<Host>) -> Result<Peer, String> {
        host.touch();
        let deadline = tokio::time::Instant::now() + self.options.timings.init + Duration::from_secs(5);
        let mut status = host.status.subscribe();
        for _ in 0..2 {
            {
                let current = status.borrow_and_update().clone();
                match current.runtime {
                    Runtime::Running => {
                        if let Some(peer) = current.peer.filter(|p| !p.is_closed()) {
                            return Ok(peer);
                        }
                    }
                    Runtime::Blocked(reason) => return Err(format!("o plugin {} está bloqueado: {reason}", host.id)),
                    Runtime::Crashed(reason) => return Err(format!("o plugin {} caiu: {reason}", host.id)),
                    _ => {}
                }
            }
            if !host.active() {
                self.launch(host);
            }
            loop {
                let wait = tokio::time::timeout_at(deadline, status.changed()).await;
                if !matches!(wait, Ok(Ok(()))) {
                    return Err(format!("o plugin {} não ficou pronto a tempo", host.id));
                }
                match status.borrow_and_update().clone() {
                    Status { runtime: Runtime::Running, peer: Some(peer) } => return Ok(peer),
                    Status { runtime: Runtime::Blocked(reason), .. } => return Err(format!("o plugin {} está bloqueado: {reason}", host.id)),
                    Status { runtime: Runtime::Crashed(reason), .. } => return Err(format!("o plugin {} caiu: {reason}", host.id)),
                    // Parou (ocioso no mesmo instante, ou caiu sendo sob demanda): tenta subir mais uma vez.
                    Status { runtime: Runtime::Stopped, .. } => break,
                    _ => {}
                }
            }
        }
        Err(format!("o plugin {} não ficou pronto", host.id))
    }

    /// O hospedeiro de um plugin ligado, aprovado e que contribui `what` (cria se ainda não existe).
    async fn demand_host(self: &Arc<Self>, id: &str, what: Demand) -> Result<Arc<Host>, String> {
        if !self.started.load(Ordering::SeqCst) || self.closing.load(Ordering::SeqCst) {
            return Err("os plugins não rodam neste daemon".into());
        }
        let (registry, manager, owned) = (self.registry.clone(), self.manager.clone(), id.to_owned());
        let plugin = tokio::task::spawn_blocking(move || registry.approved_plugin(&manager, &owned))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("o plugin {id} está desligado ou precisa de aprovação"))?;
        let contributes = &plugin.manifest.contributes;
        match what {
            Demand::Tools if !contributes.tools => return Err(format!("o plugin {id} não oferece ferramentas")),
            Demand::WorkItems if contributes.work_items.is_none() => {
                return Err(format!("o plugin {id} não é fonte de work items"));
            }
            _ => {}
        }
        let mut hosts = self.hosts.lock().unwrap();
        let host = hosts.entry(id.to_owned()).or_insert_with(|| Arc::new(Host::new(plugin, self.log_for(id))));
        Ok(host.clone())
    }

    async fn tools_host(self: &Arc<Self>, id: &str) -> Result<Arc<Host>, String> {
        self.demand_host(id, Demand::Tools).await
    }

    /// As fontes de work items que valem agora: plugins ligados, aprovados, com `contributes.work_items` e
    /// não bloqueados (sem sandbox, nada roda), como `(id, rótulo)`. Vazio se os plugins não rodam aqui.
    pub(crate) async fn work_item_sources(self: &Arc<Self>) -> Vec<(String, String)> {
        if !self.started.load(Ordering::SeqCst) || self.closing.load(Ordering::SeqCst) {
            return Vec::new();
        }
        let (registry, manager) = (self.registry.clone(), self.manager.clone());
        let approved = match tokio::task::spawn_blocking(move || registry.approved(&manager)).await {
            Ok(Ok(list)) => list,
            _ => return Vec::new(),
        };
        let with_source: Vec<_> = approved
            .into_iter()
            .filter_map(|p| p.manifest.contributes.work_items.map(|w| (p.manifest.id, w.label)))
            .collect();
        if with_source.is_empty() {
            return with_source;
        }
        // O teste do sandbox fica guardado depois da primeira vez.
        let sandbox = tokio::task::spawn_blocking(self.options.availability).await;
        if !matches!(sandbox, Ok(Availability::Ready { .. })) {
            return Vec::new();
        }
        with_source
            .into_iter()
            .filter(|(id, _)| !matches!(self.runtime(id), Some(Runtime::Blocked(_))))
            .collect()
    }

    /// Um pedido `work_items/*` ao plugin (sobe o sob demanda), com prazo.
    pub(crate) async fn work_items_request(
        self: &Arc<Self>,
        id: &str,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, RpcError> {
        let host = self.demand_host(id, Demand::WorkItems).await.map_err(|e| RpcError::new(rpc::CLOSED, e))?;
        let peer = self.ensure_running(&host).await.map_err(|e| RpcError::new(rpc::CLOSED, e))?;
        let result = peer.request(method, params, timeout).await;
        host.touch();
        result
    }

    /// Um aviso no log do plugin (o que o hospedeiro descartou do que ele mandou, por exemplo).
    pub(crate) fn warn(&self, id: &str, line: &str) {
        self.log_for(id).host(line);
    }

    /// Catálogo de ferramentas do plugin (`tools/list`), com cache curto enquanto ele roda.
    pub(crate) async fn tool_catalog(self: &Arc<Self>, id: &str) -> Result<SourceCatalog, String> {
        let host = self.tools_host(id).await?;
        if let Some((at, catalog)) = host.catalog.lock().unwrap().clone()
            && at.elapsed() < CATALOG_TTL
            && matches!(host.runtime(), Runtime::Running)
        {
            host.touch();
            return Ok(catalog);
        }
        let peer = self.ensure_running(&host).await?;
        let listed = peer
            .request("tools/list", json!({}), crate::tool_sources::LIST_TIMEOUT)
            .await
            .map_err(|e| e.message)?;
        let catalog = SourceCatalog {
            tools: listed["tools"].as_array().cloned().unwrap_or_default(),
            instructions: listed["instructions"].as_str().map(str::to_owned),
        };
        *host.catalog.lock().unwrap() = Some((Instant::now(), catalog.clone()));
        Ok(catalog)
    }

    /// `tools/call` no plugin.
    pub(crate) async fn call_tool(self: &Arc<Self>, id: &str, tool: &str, arguments: &Value) -> Result<Value, String> {
        let host = self.tools_host(id).await?;
        let peer = self.ensure_running(&host).await?;
        let result = peer
            .request("tools/call", json!({ "name": tool, "arguments": arguments }), crate::tool_sources::CALL_TIMEOUT)
            .await
            .map_err(|e| e.message);
        host.touch();
        result
    }

    /// Segue o feed de mudanças para um plugin com `contributes.events`, enquanto a conexão vive.
    async fn follow_changes(self: Arc<Self>, host: Arc<Host>, peer: Peer) {
        let t = self.options.timings.clone();
        let key = format!("{CURSOR_KEY}{}", host.id);
        let mut bus = self.manager.subscribe();
        let mut cursor = match self.load_cursor(&key).await {
            Some(cursor) => cursor,
            None => {
                let manager = self.manager.clone();
                let last = tokio::task::spawn_blocking(move || manager.last_change_seq()).await.ok().and_then(Result::ok).unwrap_or(0);
                self.save_cursor(&key, last).await;
                last
            }
        };
        loop {
            if peer.is_closed() {
                return;
            }
            let manager = self.manager.clone();
            let page = match tokio::task::spawn_blocking(move || manager.changes(cursor, CHANGES_BATCH)).await {
                Ok(Ok(page)) => page,
                _ => {
                    tokio::time::sleep(t.events_retry).await;
                    continue;
                }
            };
            if page.changes.is_empty() && !page.reset {
                if page.next != cursor {
                    cursor = page.next;
                    self.save_cursor(&key, cursor).await;
                }
                tokio::select! {
                    _ = task_changed(&mut bus, t.events_poll) => {}
                    _ = tokio::time::sleep(t.events_poll) => {}
                    _ = peer.closed() => return,
                }
                continue;
            }
            let next = page.next;
            match peer.request("changes", json!(page), t.changes).await {
                Ok(_) => {
                    cursor = next;
                    self.save_cursor(&key, cursor).await;
                }
                Err(e) => {
                    host.log.host(&format!("o plugin não confirmou as mudanças até {next} ({}); repete em {} s", e.message, t.events_retry.as_secs_f32()));
                    tokio::select! {
                        _ = tokio::time::sleep(t.events_retry) => {}
                        _ = peer.closed() => return,
                    }
                }
            }
        }
    }

    async fn load_cursor(&self, key: &str) -> Option<u64> {
        let (manager, key) = (self.manager.clone(), key.to_owned());
        tokio::task::spawn_blocking(move || manager.load_setting::<Option<u64>>(&key)).await.ok()?.ok()?
    }

    async fn save_cursor(&self, key: &str, cursor: u64) {
        let (manager, owned) = (self.manager.clone(), key.to_owned());
        if let Ok(Err(e)) = tokio::task::spawn_blocking(move || manager.save_setting(&owned, &cursor)).await {
            tracing::warn!("plugins: não deu para gravar o cursor {key}: {e}");
        }
    }
}

/// Espera um aviso de tarefa no barramento (os eventos da conversa não mudam o feed).
async fn task_changed(bus: &mut tokio::sync::broadcast::Receiver<av_core::BusMessage>, poll: Duration) {
    use tokio::sync::broadcast::error::RecvError;
    loop {
        match bus.recv().await {
            Ok(av_core::BusMessage::TaskUpdated(_) | av_core::BusMessage::TaskDeleted(_)) | Err(RecvError::Lagged(_)) => return,
            Ok(_) => {}
            Err(RecvError::Closed) => return tokio::time::sleep(poll).await,
        }
    }
}

fn exit_reason(status: std::io::Result<std::process::ExitStatus>) -> String {
    match status {
        Ok(s) => match s.code() {
            Some(code) => format!("o processo saiu com o código {code}"),
            None => "o processo foi encerrado por um sinal".to_owned(),
        },
        Err(e) => format!("falha ao esperar o processo: {e}"),
    }
}

fn state_name(runtime: &Runtime) -> &'static str {
    match runtime {
        Runtime::NotStarted => "não iniciado",
        Runtime::Starting => "iniciando",
        Runtime::Running => "rodando",
        Runtime::Blocked(_) => "bloqueado",
        Runtime::Crashed(_) => "caiu",
        Runtime::Stopped => "parado",
    }
}

/// A identidade do plugin na API: os escopos aprovados e o teto de autonomia.
pub fn caller_for(plugin: &ApprovedPlugin) -> Caller {
    Caller::Plugin {
        id: plugin.manifest.id.clone(),
        scopes: plugin.manifest.permissions.scopes.clone(),
        max_autonomy: plugin.manifest.permissions.max_autonomy.unwrap_or(av_core::Autonomy::ReadOnly),
    }
}

/// O que o plugin pede ao daemon: `api` (pela ponte) e `log`.
struct PluginHandler {
    hosts: Weak<Hosts>,
    caller: Caller,
    log: Arc<PluginLog>,
}

impl PluginHandler {
    fn log_message(&self, params: &Value) {
        let message = match &params["message"] {
            Value::String(text) => text.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        self.log.push("plugin", Some(params["level"].as_str().unwrap_or("info")), &message);
    }
}

impl Handler for PluginHandler {
    fn request(&self, method: String, params: Value) -> BoxFuture<'static, Result<Value, RpcError>> {
        match method.as_str() {
            "api" => {
                let target = self.hosts.upgrade().map(|h| (h.router.get().cloned(), h.options.bridge));
                let caller = self.caller.clone();
                Box::pin(async move {
                    let Some((Some(router), limits)) = target else {
                        return Err(RpcError::new(rpc::CLOSED, "a API do daemon não está disponível"));
                    };
                    bridge::call(router, caller, params, limits).await
                })
            }
            "log" => {
                self.log_message(&params);
                Box::pin(async { Ok(Value::Null) })
            }
            other => {
                let message = format!("método desconhecido: {}", super::logs_safe(other));
                Box::pin(async move { Err(RpcError::new(METHOD_NOT_FOUND, message)) })
            }
        }
    }

    fn notification(&self, method: String, params: Value) {
        match method.as_str() {
            "log" => self.log_message(&params),
            other => self.log.host(&format!("notificação desconhecida ignorada: {}", super::logs_safe(other))),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
