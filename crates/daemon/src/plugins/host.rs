//! Hospedeiro dos plugins: abre o processo de cada plugin ligado e aprovado pela política da plataforma
//! ([`crate::sandbox::host_command`]), conversa com ele por JSON-RPC ([`super::rpc`]) e cuida do ciclo de vida.
//!
//! - **Quando sobe:** com o daemon ([`Hosts::start`]) o plugin com `contributes.events` (precisa seguir o
//!   feed) e o que não oferece ferramentas nem fonte de work items (só age por conta própria); o que só tem
//!   `contributes.tools` ou `contributes.work_items` sobe **sob demanda**, na primeira chamada de
//!   ferramenta ou pedido `work_items/*` ([`super::work_items`]), e para depois de [`Timings::idle`] sem uso.
//! - **Windows:** só abre sem sandbox com consentimento específico para o conteúdo atual.
//!   O Job Object encerra descendentes, mas não isola arquivos, rede ou credenciais.
//! - **Subida:** processo no sandbox, depois o pedido `initialize`, com prazo [`Timings::init`]. Falhar ao
//!   iniciar (o processo sai, responde erro, ou não responde no prazo) deixa o plugin `crashed` na hora:
//!   reiniciar não conserta um plugin que não sobe.
//! - **Queda** depois de rodando: reinicia com espera crescente ([`Timings::backoff`], dobrando até
//!   [`Timings::backoff_max`]); depois de [`Timings::crash_limit`] quedas em [`Timings::crash_window`],
//!   fica `crashed` até o usuário desligar e ligar, ou reiniciar ([`Hosts::restart`], que também serve
//!   ao `av plugin dev`). O plugin sob demanda não reinicia sozinho: volta na próxima chamada (as quedas
//!   contam do mesmo jeito).
//! - **Encerramento:** pedido `shutdown` (prazo [`Timings::shutdown`]), depois [`crate::sandbox::stop`]
//!   (`SIGTERM`, `SIGKILL` depois de [`Timings::stop_grace`]). Vale para desligar o plugin, para o
//!   manifesto que mudou (volta a `needs_approval`, sai de [`Registry::approved`]) e para o desligamento
//!   do daemon ([`Hosts::shutdown`], dentro do `tokio::join!` do `serve`). A reconciliação
//!   ([`Hosts::sync`]) roda a cada [`Timings::reconcile`] e logo depois de ligar, desligar ou configurar.
//! - **Conteúdo novo sem privilégios** (o resumo de [`super::digest`] mudou): o
//!   processo é encerrado e sobe de novo (o sob demanda, na próxima chamada), com um aviso no log do plugin.
//! - **Eventos** ([`Hosts::follow_changes`]): o feed durável (`Manager::changes`) vai em lotes de até
//!   [`CHANGES_BATCH`] pelo pedido `changes`; o cursor de cada plugin fica em `settings`
//!   (`plugin-cursor:<id>`, fora da configuração) e só avança quando o plugin responde sem erro. Na
//!   primeira vez começa no fim do feed; parado, o plugin não perde nada dentro da retenção, e um cursor
//!   que ficou para trás chega com `reset: true`.
//! - **A API** que o plugin chama (método `api`) passa pela ponte ([`super::bridge`]) com a identidade
//!   [`Caller::Plugin`]: os escopos e o teto de autonomia aprovados.
//! - **Estado** em [`Runtime`], publicado no barramento (`BusMessage::PluginsChanged`) a cada mudança, e
//!   **log** por plugin em [`PluginLog`] (memória + arquivo fora da pasta do plugin).

pub(super) mod delivery;
use axum::http::StatusCode;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use av_core::Manager;
use av_core::connections::ToolOutcome;
use av_core::plugin_usage::{LIFE_CRASH, LIFE_START, LIFE_START_FAILED, UsageOutcome};
use av_core::process::{CappedLines, Line};
use axum::Router;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use crate::tool_calls::CallError;
#[cfg(not(windows))]
use tokio::process::Child;
#[cfg(windows)]
use av_core::process::Spawned as Child;

async fn stop_plugin(child: &mut Child, grace: Duration) {
    #[cfg(windows)]
    child.terminate(grace).await;
    #[cfg(not(windows))]
    sandbox::stop(child, grace).await;
}
use tokio::sync::watch;

use super::logs::PluginLog;
use super::PluginError;
use super::registry::{ApprovedPlugin, Registry, Runtime};
use super::rpc::{self, Handler, METHOD_NOT_FOUND, Peer, RpcError};
use super::{LogLine, bridge};
use crate::sandbox::{self, Availability, SandboxSpec};
use crate::scopes::Caller;
use crate::tool_sources::SourceCatalog;

/// Mudanças do feed por pedido `changes`.
pub const CHANGES_BATCH: usize = 100;
/// Teto de uma linha do stderr do plugin (o resto é descartado).
const STDERR_LINE: usize = 16 * 1024;
/// Validade do catálogo de ferramentas de um plugin rodando.
const CATALOG_TTL: Duration = Duration::from_secs(60);
/// O tipo que um navegador daria a um arquivo pelo nome.
fn mime_by_name(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("pdf") => "application/pdf",
        Some("txt" | "log") => "text/plain",
        Some("md") => "text/markdown",
        Some("csv") => "text/csv",
        Some("html" | "htm") => "text/html",
        Some("json") => "application/json",
        Some("xml") => "text/xml",
        Some("zip") => "application/zip",
        Some("mp3") => "audio/mpeg",
        Some("mp4") => "video/mp4",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        _ => "application/octet-stream",
    }
}

/// Imagens que uma chamada entrega ao plugin (`x-av-image`), e o tamanho de cada uma.
const MAX_TOOL_IMAGES: usize = 4;
const MAX_TOOL_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Um arquivo que uma chamada entrega a um plugin oficial (`x-av-file`).
const MAX_TOOL_FILE_BYTES: usize = 5 * 1024 * 1024;
/// Prefixo da chave do cursor do feed em `settings`.
pub(super) const CURSOR_KEY: &str = "plugin-cursor:";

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

/// O sandbox desta máquina.
pub fn availability() -> Availability {
    sandbox::detect()
}

/// Opções do hospedeiro (os testes trocam os prazos e o sandbox).
#[derive(Clone)]
pub struct HostOptions {
    pub timings: Timings,
    pub availability: AvailabilityFn,
    pub bridge: bridge::Limits,
    /// Quem manda os pedidos HTTPS dos plugins. Os testes trocam a rede.
    pub(crate) http: super::http::Sender,
    /// O login de todo domínio dos oficiais, nos testes: nenhuma CLI é aberta.
    pub(crate) login: Option<&'static str>,
    /// O ambiente em que os oficiais acham o servidor e a CLI do usuário.
    pub(crate) env: super::local::Env,
}

impl Default for HostOptions {
    fn default() -> Self {
        Self { timings: Timings::default(), availability, bridge: bridge::Limits::default(), http: super::http::network(), login: None, env: super::local::daemon_env() }
    }
}

/// Todos os hospedeiros, um por plugin ligado e aprovado. Fica no `AppState`.
pub struct Hosts {
    pub(crate) vault: OnceLock<Arc<crate::vault::Vault>>,
    registry: Arc<Registry>,
    manager: Manager,
    /// O roteador do daemon, para a ponte (preenchido depois de montado: o estado dele tem `Hosts`).
    router: Mutex<Option<Router>>,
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
    pub(crate) telemetry: Arc<super::telemetry::Telemetry>,
    workers: Mutex<HashMap<String, (uuid::Uuid, tokio::sync::oneshot::Sender<()>)>>,
    defaults: Mutex<Vec<(String, super::extensions::Extensions)>>,
    /// Registro independente do processo. Um restart não abre uma janela sem veto.
    hooks: Mutex<Vec<(String, Vec<super::extensions::Hook>)>>,
    /// Os provedores agora (`providers.rs`), para quem pergunta não ir ao banco.
    snapshot: std::sync::RwLock<Arc<super::providers::Snapshot>>,
    pub(crate) files: Arc<super::files::Files>,
    pub(crate) logins: Arc<super::embedded::Logins>,
    /// Pedidos HTTPS ao mesmo tempo, por plugin oficial.
    embedded_http: Mutex<HashMap<String, Arc<tokio::sync::Semaphore>>>,
    pub(crate) local: super::local::Local,
    /// As credenciais do `http/request` dos plugins de fora.
    credentials: OnceLock<Arc<crate::credentials::Credentials>>,
}

/// Um plugin com processo (rodando, subindo, ou parado com o estado guardado).
struct Host {
    in_hook: Arc<tokio::sync::Mutex<()>>,
    id: String,
    /// O que foi aprovado e é executado (a configuração é atualizada no lugar).
    plugin: Mutex<ApprovedPlugin>,
    always_on: bool,
    status: watch::Sender<Status>,
    /// `true`: o supervisor deve parar.
    stop: watch::Sender<bool>,
    last_used: Mutex<Instant>,
    /// Chamadas RPC em curso: impede o encerramento por ociosidade no meio de um pedido.
    in_flight: AtomicUsize,
    crashes: Mutex<VecDeque<Instant>>,
    /// Por que ele caiu ou não subiu da última vez, para quem esperava por ele. Some quando ele sobe.
    failure: Mutex<Option<String>>,
    /// O que saiu da última resposta de cada ação ([`super::panels::rejected`]): o painel é relido sempre, e o aviso só vai ao log
    /// quando muda.
    rejected: Mutex<HashMap<String, String>>,
    /// O catálogo de ferramentas, por projeto: a configuração dele pode mudar o que o plugin oferece.
    catalogs: Mutex<HashMap<String, (Instant, SourceCatalog)>>,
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
    Extension,
    Tools,
    Provider,
}

/// O que roda o plugin: um processo no sandbox ou, num que já vem com o app, uma thread do daemon.
enum Body {
    Process(Box<Child>),
    Embedded { ended: tokio::sync::oneshot::Receiver<()>, over: bool },
}

impl Body {
    /// Espera acabar e devolve o motivo. Dá para cancelar e chamar de novo.
    async fn wait(&mut self) -> String {
        match self {
            Body::Process(child) => exit_reason(child.wait().await),
            Body::Embedded { ended, over } => {
                if !*over {
                    let _ = ended.await;
                    *over = true;
                }
                "o plugin encerrou".into()
            }
        }
    }

    /// Encerra. A thread de um embutido sai sozinha: o canal dela já fechou.
    async fn stop(&mut self, grace: Duration) {
        match self {
            Body::Process(child) => stop_plugin(child, grace).await,
            Body::Embedded { .. } => drop(tokio::time::timeout(grace, self.wait()).await),
        }
    }
}

/// Fim de uma sessão do processo.
enum End {
    Stopped,
    Idle,
    Crashed(String),
}

/// Os sites do manifesto e os segredos que vão neles.
#[derive(Default)]
struct Sites {
    list: Vec<super::manifest::Site>,
    secrets: BTreeMap<String, String>,
}

/// Por que gravar ou apagar um segredo de plugin falhou. Nenhuma mensagem leva o valor.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SecretError {
    #[error(transparent)]
    Plugin(#[from] PluginError),
    #[error(transparent)]
    Vault(#[from] crate::vault::VaultError),
}

enum LaunchError {
    Blocked(String),
    Failed(String),
    /// Pode passar sozinho (uma credencial indisponível): segue a regra das quedas.
    Transient(String),
    /// Pediram para parar enquanto subia.
    Stopped,
}

impl Host {
    fn authorize_tools(&self, context: &Value) -> Result<(), String> {
        let plugin = self.plugin.lock().unwrap();
        // Um oficial é código do app: quem o escolhe é o preset, ou a pessoa que escreveu o workflow.
        if context["preset_id"].is_null() && !plugin.embedded && !plugin.extensions.tools_without_preset {
            return Err("ferramentas sem preset não autorizadas".into())
        }
        Ok(())
    }

    fn project_config(&self, project: &Value) -> Result<Option<Value>, String> {
        let plugin = self.plugin.lock().unwrap();
        Ok(plugin.extensions.project(project.as_str())?.map(|p| {
            let mut config = plugin.config.clone();
            config.extend(p.config.clone());
            Value::Object(config)
        }))
    }

    fn new(plugin: ApprovedPlugin, log: Arc<PluginLog>) -> Self {
        let contributes = &plugin.manifest.contributes;
        // Ferramentas e fonte de work items sobem sob demanda; só eventos (ou nada a atender) pede ficar no ar.
        let always_on = plugin.extensions.cron.is_some() || plugin.extensions.interval_secs.is_some() || contributes.events || (!contributes.tools && plugin.manifest.provides.is_none());
        Self {
            in_hook: Arc::default(),
            id: plugin.manifest.id.clone(),
            plugin: Mutex::new(plugin),
            always_on,
            status: watch::channel(Status { runtime: Runtime::NotStarted, peer: None }).0,
            stop: watch::channel(false).0,
            last_used: Mutex::new(Instant::now()),
            in_flight: AtomicUsize::new(0),
            crashes: Mutex::new(VecDeque::new()),
            failure: Mutex::default(),
            rejected: Mutex::default(),
            catalogs: Mutex::default(),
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

    /// Marca uma chamada RPC em curso; ao sair do escopo (inclusive por cancelamento), atualiza `last_used`.
    fn begin_call(&self) -> InFlightGuard<'_> {
        self.in_flight.fetch_add(1, Ordering::AcqRel);
        self.touch();
        InFlightGuard { host: self }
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

/// Guarda de chamada em curso no [`Host`], para o timer de ociosidade não derrubar pedidos ativos.
struct InFlightGuard<'a> {
    host: &'a Host,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.host.touch();
        self.host.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

/// O conteúdo da pasta é o mesmo de quando o processo subiu? Só é outro com dois resumos lidos e diferentes.
/// Sem o de agora (a pasta não deu para ler nesta volta, ou passa dos tetos), fica como está: senão uma leitura
/// que falha no meio de uma cópia reiniciaria o processo duas vezes. Sem o de antes, o de agora só passa a valer.
fn same_content(running: &mut Option<String>, now: &Option<String>) -> bool {
    match (&*running, now) {
        (Some(before), Some(now)) => before == now,
        (None, Some(_)) => {
            *running = now.clone();
            true
        }
        (_, None) => true,
    }
}

impl Hosts {
    pub fn new(registry: Arc<Registry>, manager: Manager, logs_dir: Option<PathBuf>, options: HostOptions) -> Arc<Self> {
        let hosts = Arc::new(Self {
            telemetry: super::telemetry::Telemetry::new(manager.clone()),
            registry,
            manager,
            router: Mutex::default(),
            vault: OnceLock::new(),
            hosts: Mutex::new(HashMap::new()),
            logs: Mutex::new(HashMap::new()),
            logs_dir,
            options,
            started: AtomicBool::new(false),
            closing: AtomicBool::new(false),
            sync_lock: tokio::sync::Mutex::new(()),
            hooks: Mutex::default(),
            defaults: Mutex::default(),
            workers: Mutex::default(),
            snapshot: Default::default(),
            files: Arc::default(),
            logins: Arc::default(),
            embedded_http: Mutex::default(),
            local: Default::default(),
            credentials: OnceLock::new(),
        });
        // Os que já vêm com o app valem desde a montagem: o roteador atende antes do `start`.
        match hosts.registry.approved(&hosts.manager) {
            Ok(approved) => hosts.refresh_providers(&approved, &[], |_| false),
            Err(e) => tracing::warn!("plugins: não deu para ler os plugins ligados: {e}"),
        }
        hosts
    }

    pub(crate) fn snapshot(&self) -> Arc<super::providers::Snapshot> {
        self.snapshot.read().unwrap().clone()
    }

    pub(super) fn set_snapshot(&self, next: super::providers::Snapshot) {
        *self.snapshot.write().unwrap() = Arc::new(next);
    }

    pub(super) fn manager(&self) -> &Manager {
        &self.manager
    }

    fn credentials(&self) -> Arc<crate::credentials::Credentials> {
        self.credentials.get_or_init(|| {
            let ttl = Duration::from_secs(crate::credentials::DEFAULT_TTL_SECS);
            let credentials = crate::credentials::Credentials::new(ttl);
            Arc::new(match self.vault.get() {
                Some(vault) => credentials.with_vault(vault.clone()),
                None => credentials,
            })
        }).clone()
    }

    /// A origem mudou (um segredo do Cofre trocado ou apagado): o valor guardado para os domínios de `http` não vale mais.
    pub(crate) fn forget_credential(&self, source: &av_core::connections::CredentialSource) {
        if let Some(credentials) = self.credentials.get() {
            credentials.invalidate(source);
        }
    }

    /// Liga a ponte ao roteador do daemon (uma vez, logo depois de montá-lo).
    pub fn set_router(&self, router: Router) {
        *self.router.lock().unwrap() = Some(router);
    }

    /// Solta o roteador no fim do `serve`. Ele guarda este hospedeiro: sem isto, um segura o outro, e o banco continua travado no processo.
    pub fn clear_router(&self) {
        self.router.lock().unwrap().take();
    }

    /// Começa a rodar plugins: a primeira reconciliação e depois uma a cada [`Timings::reconcile`].
    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        // O teste real do sandbox leva alguns segundos na primeira vez: já adianta.
        drop(tokio::task::spawn_blocking(self.options.availability));
        self.install_gate();
        let source = Arc::downgrade(self);
        self.manager.set_default_plugins(Arc::new(move |project| {
            let Some(hosts) = source.upgrade() else { return vec![] };
            let project = project.map(|id| id.to_string());
            hosts.defaults.lock().unwrap().iter().filter(|(_, p)| p.project(project.as_deref()).is_ok())
                .map(|(id, _)| id.clone()).collect()
        }));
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
        let telemetry = Arc::downgrade(&self.telemetry);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(super::telemetry::FLUSH).await;
                let Some(telemetry) = telemetry.upgrade() else { return };
                let _ = tokio::task::spawn_blocking(move || telemetry.flush()).await;
            }
        });
    }

    /// Os ids dos plugins ligados e aprovados. Lê o banco e o disco.
    pub(super) fn enabled(&self) -> Result<Vec<String>, super::PluginError> {
        Ok(self.registry.approved(&self.manager)?.into_iter().map(|p| p.manifest.id).collect())
    }

    fn recorder(&self, manifest: &super::manifest::Manifest) -> super::telemetry::Recorder {
        self.telemetry.recorder(&manifest.id, &manifest.version)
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
        let _guard = self.sync_lock.lock().await;
        if self.closing.load(Ordering::SeqCst) { return; }
        let (registry, manager) = (self.registry.clone(), self.manager.clone());
        // Antes do `start`, só os que já vêm com o app: nenhum processo sobe.
        let started = self.started.load(Ordering::SeqCst);
        let availability = self.options.availability;
        let read = move || {
            let mut approved = registry.approved(&manager)?;
            let off = if started { registry.disabled_providers(&manager, &approved)? } else { Vec::new() };
            approved.retain(|p| started || p.embedded);
            // O teste do sandbox fica guardado depois da primeira vez.
            let outside = approved.iter().any(|p| !p.embedded && p.manifest.provides.is_some());
            let sandboxed = outside && matches!(availability(), Availability::Ready { .. });
            Ok::<_, super::PluginError>((approved, off, sandboxed))
        };
        let approved = match tokio::task::spawn_blocking(read).await {
            Ok(Ok((list, off, sandboxed))) => {
                self.refresh_providers(&list, &off, |p| if cfg!(windows) { p.windows_trusted } else { sandboxed });
                list
            }
            Ok(Err(e)) => {
                tracing::warn!("plugins: não deu para ler os plugins aprovados: {e}");
                return;
            }
            Err(_) => return,
        };
        *self.defaults.lock().unwrap() = approved.iter()
            .filter(|p| p.extensions.tools_without_preset && p.manifest.contributes.tools)
            .map(|p| (p.manifest.id.clone(),p.extensions.clone())).collect();
        self.sync_workers(&approved);
        *self.hooks.lock().unwrap() = approved.iter()
            .filter(|p| !p.extensions.hooks.is_empty())
            .map(|p| (p.manifest.id.clone(), p.extensions.hooks.clone())).collect();
        let mut gone = Vec::new();
        let mut to_start = Vec::new();
        // O conteúdo da pasta mudou sem mudar o manifesto: o processo reinicia, a aprovação vale.
        let mut replaced: Vec<(Arc<Host>, ApprovedPlugin)> = Vec::new();
        {
            let mut hosts = self.hosts.lock().unwrap();
            let ids: Vec<String> = hosts.keys().cloned().collect();
            for id in ids {
                let current = approved.iter().find(|p| p.manifest.id == id);
                let host = hosts[&id].clone();
                let (same, same_content) = match current {
                    Some(p) => {
                        let mut running = host.plugin.lock().unwrap();
                        let same_content = same_content(&mut running.digest, &p.digest);
                        (running.generation == p.generation && running.manifest == p.manifest && running.extensions == p.extensions, same_content)
                    }
                    None => (false, false),
                };
                if !same {
                    gone.push(hosts.remove(&id).expect("chave existe"));
                } else if !same_content && let Some(plugin) = current {
                    replaced.push((hosts.remove(&id).expect("chave existe"), plugin.clone()));
                }
            }
            for plugin in &approved {
                if replaced.iter().any(|(host, _)| host.id == plugin.manifest.id) {
                    continue;
                }
                let host = match hosts.get(&plugin.manifest.id) {
                    Some(host) => {
                        let changed = {
                            let mut current = host.plugin.lock().unwrap();
                            let changed = current.config != plugin.config;
                            current.config = plugin.config.clone();
                            changed
                        };
                        if changed && let Some(peer) = host.status.borrow().peer.clone() {
                            host.catalogs.lock().unwrap().clear();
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
        for (old, plugin) in replaced {
            let before = old.plugin.lock().unwrap().digest.clone();
            let short = |d: &Option<String>| d.as_deref().map(super::digest::short).unwrap_or_else(|| "?".into());
            let was_running = old.active();
            old.log.push("host", Some("warn"), &format!(
                "o conteúdo da pasta mudou sem mudar o manifesto ({} → {}): a aprovação continua valendo{}",
                short(&before),
                short(&plugin.digest),
                if was_running { "; reiniciando o processo" } else { "" }
            ));
            self.stop_host(&old).await;
            let host = self
                .hosts
                .lock()
                .unwrap()
                .entry(old.id.clone())
                .or_insert_with(|| Arc::new(Host::new(plugin, self.log_for(&old.id))))
                .clone();
            if host.always_on && !host.active() && matches!(host.runtime(), Runtime::NotStarted) {
                self.launch(&host);
            }
            if host.always_on || was_running {
                self.manager.notify_plugins_changed();
            }
        }
        for host in to_start {
            self.launch(&host);
        }
    }

    /// Reinicia o plugin a pedido do usuário: encerra o processo (pelo `shutdown` e pelo sandbox), esquece as
    /// quedas e o `crashed`, e reconcilia, o que sobe de novo o plugin que roda com o daemon (o sob demanda
    /// volta na próxima chamada). Quem chama confere antes que ele está ligado e aprovado.
    pub async fn restart(self: &Arc<Self>, id: &str) {
        if self.closing.load(Ordering::SeqCst) {
            return;
        }
        {
            // Com a trava da reconciliação, ninguém sobe outro processo antes de este encerrar.
            let _guard = self.sync_lock.lock().await;
            let host = self.hosts.lock().unwrap().remove(id);
            self.log_for(id).host("reiniciando a pedido do usuário");
            if let Some(host) = host {
                self.stop_host(&host).await;
                self.manager.notify_plugins_changed();
            }
        }
        self.sync().await;
    }

    /// Para o plugin, faz a mudança na pasta dele e reconcilia. Com o processo parado, ninguém escreve na `data/` durante a troca, e no
    /// Windows os arquivos não estão abertos.
    pub(crate) async fn while_stopped<T: Send + 'static>(self: &Arc<Self>, id: &str, change: impl FnOnce() -> T + Send + 'static) -> Result<T, tokio::task::JoinError> {
        let out = {
            let _guard = self.sync_lock.lock().await;
            let host = self.hosts.lock().unwrap().remove(id);
            if let Some(host) = host {
                host.log.host("a loja vai trocar os arquivos: encerrando");
                self.stop_host(&host).await;
            }
            tokio::task::spawn_blocking(change).await
        };
        self.sync().await;
        out
    }

    /// Encerra todos os plugins (desligamento do daemon). Depois disso, nada sobe mais.
    pub async fn shutdown(&self) {
        self.closing.store(true, Ordering::SeqCst);
        let _guard = self.sync_lock.lock().await;
        self.workers.lock().unwrap().clear();
        let hosts: Vec<Arc<Host>> = self.hosts.lock().unwrap().drain().map(|(_, h)| h).collect();
        futures_util::future::join_all(hosts.iter().map(|h| self.stop_host(h))).await;
        let telemetry = self.telemetry.clone();
        let _ = tokio::task::spawn_blocking(move || telemetry.flush()).await;
    }

    /// Pede ao supervisor para parar e espera ele terminar (processo encerrado).
    async fn stop_host(&self, host: &Host) {
        let task = {
            let mut task = host.task.lock().unwrap();
            host.stop.send_replace(true);
            task.take()
        };
        if let Some(mut task) = task {
            let t = &self.options.timings;
            let limit = t.shutdown + t.stop_grace + Duration::from_secs(5);
            if tokio::time::timeout(limit, &mut task).await.is_err() {
                tracing::warn!(plugin = %host.id, "o plugin não encerrou no prazo; abortando o supervisor");
                task.abort();
                let _ = task.await;
                self.local.programs.close(&host.id).await;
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
        // Um Arc obtido antes de restart nunca pode relançar o supervisor retirado do mapa.
        if *host.stop.borrow() { return; }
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
            // Uma falha passageira ao subir (credencial indisponível) conta como queda: tenta de novo com
            // espera, até o teto de quedas, em vez de travar o plugin até desligar e ligar.
            let usage = self.recorder(&host.plugin.lock().unwrap().manifest);
            let end = match self.spawn_process(&host, &mut stop).await {
                Ok((body, peer)) => {
                    usage.life(LIFE_START, UsageOutcome::Ok);
                    self.run_session(&host, body, peer, &mut stop).await
                }
                Err(LaunchError::Blocked(reason)) => return self.set(&host, Runtime::Blocked(reason), None),
                Err(LaunchError::Failed(reason)) => {
                    usage.life(LIFE_START_FAILED, UsageOutcome::Crashed);
                    return self.set(&host, Runtime::Crashed(reason), None);
                }
                Err(LaunchError::Transient(reason)) => End::Crashed(reason),
                Err(LaunchError::Stopped) => return self.set(&host, Runtime::Stopped, None),
            };
            match end {
                End::Stopped | End::Idle => return self.set(&host, Runtime::Stopped, None),
                End::Crashed(reason) => {
                    host.log.host(&format!("o plugin caiu: {reason}"));
                    *host.failure.lock().unwrap() = Some(reason.clone());
                    usage.life(LIFE_CRASH, UsageOutcome::Crashed);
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
            network: plugin.manifest.permissions.network && plugin.extensions.limits.https_hosts.is_empty(),
            env: vec![
                ("AV_PLUGIN_ID".into(), plugin.manifest.id.clone()),
                ("AV_PLUGIN_API".into(), plugin.manifest.api.to_string()),
            ],
            secret_env: !plugin.manifest.secrets.is_empty(),
        })
    }

    /// Abre o processo no sandbox e faz o `initialize`.
    async fn spawn_process(
        self: &Arc<Self>,
        host: &Arc<Host>,
        stop: &mut watch::Receiver<bool>,
    ) -> Result<(Body, Peer), LaunchError> {
        let plugin = host.plugin.lock().unwrap().clone();
        if plugin.embedded {
            return self.start_embedded(host, &plugin, stop).await;
        }
        let trusted = cfg!(windows) && plugin.windows_trusted && plugin.digest.is_some();
        let check = self.options.availability;
        match tokio::task::spawn_blocking(check).await {
            Ok(Availability::Unavailable { kind: sandbox::Unavailable::Unsupported, .. }) if trusted => {}
            Ok(Availability::Ready { .. }) => {}
            Ok(Availability::Unavailable { reason, .. }) => return Err(LaunchError::Blocked(format!("sandbox indisponível: {reason}"))),
            Err(e) => return Err(LaunchError::Failed(format!("não deu para conferir o sandbox: {e}"))),
        }
        if let Some(missing) = plugin.missing_secret() {
            return Err(LaunchError::Blocked(missing));
        }
        let spec = Self::spec(&plugin).map_err(LaunchError::Blocked)?;
        let mut command = tokio::task::spawn_blocking(move || sandbox::host_command(&spec, trusted))
            .await
            .map_err(|e| LaunchError::Failed(e.to_string()))?
            .map_err(|e| LaunchError::Blocked(format!("{e:#}")))?;
        #[cfg(target_os = "linux")]
        plugin.extensions.limits.apply(&mut command);
        let secrets = plugin.extensions.resolve(self.vault.get()).await.map_err(LaunchError::Transient)?;
        let own = self.own_secrets(&plugin).await.map_err(LaunchError::Transient)?;
        // Um comando de credencial pode demorar. Confira novamente antes de entregar os valores.
        let (registry, manager, id) = (self.registry.clone(), self.manager.clone(), host.id.clone());
        let current = tokio::task::spawn_blocking(move || registry.approved_plugin(&manager, &id)).await
            .ok().and_then(Result::ok).flatten();
        if !current.is_some_and(|p| p.generation == plugin.generation && p.windows_trusted == plugin.windows_trusted && p.manifest == plugin.manifest && p.extensions == plugin.extensions && p.digest == plugin.digest) {
            return Err(LaunchError::Blocked("o código ou as permissões mudaram durante a inicialização".into()));
        }
        host.log.protect(secrets.values().chain(own.values()).cloned().collect());
        for secret in &plugin.manifest.secrets {
            if let Some(value) = own.get(&secret.name) {
                command.env(secret.env(), value);
            }
        }
        #[cfg(windows)]
        let spawned = av_core::process::spawn(&mut command);
        #[cfg(not(windows))]
        let spawned = command.spawn();
        let mut child = spawned.map_err(|e| LaunchError::Failed(format!("não deu para abrir o processo: {e}")))?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            stop_plugin(&mut child, self.options.timings.stop_grace).await;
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
        let log = host.log.clone();
        let mut peer = rpc::start(stdout, stdin, self.handler(host, &plugin, own), Arc::new(move |line| log.host(&line)));
        let mode = if trusted { "sem sandbox, por autorização no Windows" } else { "no sandbox" };
        host.log.host(&format!("processo aberto {mode} (pid {})", child.id().unwrap_or_default()));
        peer.usage = Some(self.recorder(&plugin.manifest));
        peer.pid = child.id();
        let mut init = json!({
            "protocol":super::protocol::offer(),
            "api": plugin.manifest.api,
            "plugin": { "id": plugin.manifest.id, "version": plugin.manifest.version },
            "config": plugin.config,
            "data_dir": plugin.data_dir.canonicalize().unwrap_or(plugin.data_dir.clone()),
        });
        if !secrets.is_empty() { init["credentials"] = json!(secrets); }
        let result = tokio::select! {
            result = peer.request("initialize", init, self.options.timings.init) => Some(result),
            _ = stop.wait_for(|s| *s) => None,
        };
        match result.map(|reply| reply
            .map_err(|e| format!("o initialize falhou: {}", host.log.redact(&e.message)))
            .and_then(|v| super::protocol::negotiate(&v))) {
            Some(Ok(protocol)) => {
                peer.protocol = protocol;
                Ok((Body::Process(Box::new(child)), peer))
            }
            None => {
                peer.close("encerrado pelo hospedeiro durante o initialize");
                stop_plugin(&mut child, self.options.timings.stop_grace).await;
                Err(LaunchError::Stopped)
            }
            Some(Err(reason)) => {
                peer.close(reason.clone());
                stop_plugin(&mut child, self.options.timings.stop_grace).await;
                Err(LaunchError::Failed(reason))
            }
        }
    }

    /// Os segredos que o plugin declarou, só os dele ([`crate::vault::Vault::plugin_secret`]).
    async fn own_secrets(&self, plugin: &ApprovedPlugin) -> Result<BTreeMap<String, String>, String> {
        let names: Vec<String> = plugin.manifest.secrets.iter().map(|s| s.name.clone()).filter(|name| plugin.filled_secrets.contains(name)).collect();
        if names.is_empty() {
            return Ok(BTreeMap::new());
        }
        let (vault, id) = (self.vault.get().cloned().ok_or("cofre indisponível")?, plugin.manifest.id.clone());
        tokio::task::spawn_blocking(move || {
            let read = |name: String| match vault.plugin_secret(&id, &name) {
                Ok(Some(value)) => Ok((name, value.expose().to_owned())),
                Ok(None) => Err(format!("o segredo {name} não está mais no chaveiro: preencha de novo na configuração do plugin")),
                Err(e) => Err(format!("o segredo {name} não pôde ser lido: {e}")),
            };
            names.into_iter().map(read).collect()
        })
        .await
        .map_err(|e| e.to_string())?
    }

    /// Grava ou apaga o valor de um segredo que o plugin declarou e o reinicia com ele.
    pub(crate) async fn set_secret(self: &Arc<Self>, id: &str, name: &str, value: Option<String>) -> Result<(), SecretError> {
        let vault = self.vault.get().cloned().ok_or_else(|| crate::vault::VaultError::NoKeyring("cofre indisponível".into()))?;
        let (registry, manager, plugin, secret) = (self.registry.clone(), self.manager.clone(), id.to_owned(), name.to_owned());
        tokio::task::spawn_blocking(move || -> Result<(), SecretError> {
            registry.declares_secret(&plugin, &secret)?;
            match &value {
                Some(value) => vault.set_plugin_secret(&plugin, &secret, value)?,
                None => vault.delete_plugin_secret(&plugin, &secret)?,
            }
            Ok(registry.note_secret(&manager, &plugin, &secret, value.is_some())?)
        })
        .await
        .map_err(|e| PluginError::Io(e.to_string()))??;
        self.restart(id).await;
        self.manager.notify_plugins_changed();
        Ok(())
    }

    /// Apaga os valores que o plugin não declara mais. Com a pasta dele apagada, todos: outro plugin com o mesmo id não os herda.
    pub(crate) async fn forget_leftover_secrets(&self, id: &str) -> Result<(), SecretError> {
        let Some(vault) = self.vault.get().cloned() else { return Ok(()) };
        let (registry, manager, id) = (self.registry.clone(), self.manager.clone(), id.to_owned());
        tokio::task::spawn_blocking(move || -> Result<(), SecretError> {
            for name in registry.leftover_secrets(&manager, &id)? {
                vault.delete_plugin_secret(&id, &name)?;
                registry.note_secret(&manager, &id, &name, false)?;
            }
            Ok(())
        })
        .await
        .map_err(|e| PluginError::Io(e.to_string()))?
    }

    fn handler(self: &Arc<Self>, host: &Arc<Host>, plugin: &ApprovedPlugin, secrets: BTreeMap<String, String>) -> Arc<PluginHandler> {
        Arc::new(PluginHandler {
            sites: Arc::new(Sites { list: plugin.manifest.http.clone(), secrets }),
            in_hook: host.in_hook.clone(),
            hosts: Arc::downgrade(self),
            policy: Arc::new(plugin.extensions.clone()),
            limits: plugin.extensions.limits.clone(),
            plugin_id: plugin.manifest.id.clone(),
            caller: caller_for(plugin),
            log: host.log.clone(),
            usage: self.recorder(&plugin.manifest),
            rate_limit: plugin.manifest.rate_limit.clone(),
            name: plugin.manifest.name.clone(),
            triggers: plugin.manifest.contributes.triggers.clone(),
        })
    }

    /// A pasta de dados de um plugin que já vem com o app: `plugin-data/<id>`, ao lado do banco e dos logs. O plugin a cria se
    /// precisar. Vazia sem banco em disco (os testes).
    fn embedded_data(&self, id: &str) -> PathBuf {
        self.logs_dir.as_deref().and_then(Path::parent).map(|dir| dir.join("plugin-data").join(id)).unwrap_or_default()
    }

    /// Sobe um plugin que já vem com o app, pelo mesmo protocolo ([`super::embedded`]).
    async fn start_embedded(
        self: &Arc<Self>,
        host: &Arc<Host>,
        plugin: &ApprovedPlugin,
        stop: &mut watch::Receiver<bool>,
    ) -> Result<(Body, Peer), LaunchError> {
        let failed = LaunchError::Failed;
        let embedded = super::embedded::get(&plugin.manifest.id).ok_or_else(|| failed("plugin desconhecido".into()))?;
        let (output, input, ended) = super::embedded::start(embedded).map_err(|e| failed(format!("não deu para abrir a thread: {e}")))?;
        let log = host.log.clone();
        let mut peer = rpc::start(output, input, self.handler(host, plugin, Default::default()), Arc::new(move |line| log.host(&line)));
        peer.usage = Some(self.recorder(&plugin.manifest));
        let mut body = Body::Embedded { ended, over: false };
        let init = json!({
            "protocol": super::protocol::offer(),
            "api": plugin.manifest.api,
            "plugin": { "id": plugin.manifest.id, "version": plugin.manifest.version },
            "config": plugin.config,
            "data_dir": self.embedded_data(&plugin.manifest.id),
        });
        let reply = tokio::select! {
            reply = peer.request("initialize", init, self.options.timings.init) => Some(reply),
            _ = stop.wait_for(|s| *s) => None,
        };
        let Some(reply) = reply else {
            peer.close("encerrado pelo hospedeiro durante o initialize");
            body.stop(self.options.timings.stop_grace).await;
            return Err(LaunchError::Stopped);
        };
        match reply.map_err(|e| e.message).and_then(|v| super::protocol::negotiate(&v)) {
            Ok(protocol) => {
                peer.protocol = protocol;
                Ok((body, peer))
            }
            Err(reason) => {
                peer.close(reason.clone());
                body.stop(self.options.timings.stop_grace).await;
                Err(failed(format!("o initialize falhou: {reason}")))
            }
        }
    }

    async fn run_session(self: &Arc<Self>, host: &Arc<Host>, mut body: Body, peer: Peer, stop: &mut watch::Receiver<bool>) -> End {
        let t = self.options.timings.clone();
        host.touch();
        host.catalogs.lock().unwrap().clear();
        *host.failure.lock().unwrap() = None;
        let runs_process = super::embedded::get(&host.id).is_some_and(|e| e.official.runs_process);
        if runs_process {
            self.local.programs.open(&host.id);
        }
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
                reason = body.wait() => break End::Crashed(reason),
                reason = peer.closed() => break End::Crashed(reason),
                _ = async { let _ = stop.wait_for(|s| *s).await; } => break End::Stopped,
                _ = tokio::time::sleep_until(idle_at), if !host.always_on => {
                    if host.in_flight.load(Ordering::Acquire) > 0 {
                        host.touch();
                    } else if host.last_used.lock().unwrap().elapsed() >= t.idle {
                        host.log.host("ocioso: encerrando até a próxima chamada");
                        break End::Idle;
                    }
                }
            }
        };
        // A saída fecha junto com o fim do processo: se ele saiu, o código diz mais que o motivo da conexão.
        let end = match end {
            End::Crashed(reason) => match tokio::time::timeout(Duration::from_millis(500), body.wait()).await {
                Ok(exit) => End::Crashed(exit),
                Err(_) => End::Crashed(reason),
            },
            other => other,
        };
        if let Some(events) = events {
            events.abort();
        }
        host.catalogs.lock().unwrap().clear();
        if matches!(end, End::Stopped | End::Idle) && !peer.is_closed() {
            // Não importa a resposta: dá a chance de gravar o estado e sair sozinho.
            let _ = peer.request("shutdown", Value::Null, t.shutdown).await;
        }
        peer.close("encerrado pelo hospedeiro");
        // Antes de esperar a thread: um comando em curso no programa cai junto com ele.
        if runs_process {
            self.local.programs.close(&host.id).await;
        }
        body.stop(t.stop_grace).await;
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
            // O supervisor publica `Stopped` pouco antes de terminar: espera a tarefa antiga acabar para
            // poder subir outra, senão ninguém sobe e o pedido só falha no prazo.
            while host.active() && status.borrow().runtime == Runtime::Stopped {
                if tokio::time::Instant::now() >= deadline {
                    return Err(format!("o plugin {} não ficou pronto a tempo", host.id));
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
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
        let why = host.failure.lock().unwrap().as_ref().map(|why| format!(": {}", host.log.redact(why))).unwrap_or_default();
        Err(format!("o plugin {} não ficou pronto{why}", host.id))
    }

    /// O hospedeiro de um plugin ligado, aprovado e que contribui `what` (cria se ainda não existe).
    async fn demand_host(self: &Arc<Self>, id: &str, what: Demand) -> Result<Arc<Host>, String> {
        let _guard = self.sync_lock.lock().await;
        let runs = self.started.load(Ordering::SeqCst) || super::embedded::get(id).is_some();
        if !runs || self.closing.load(Ordering::SeqCst) {
            return Err("os plugins não rodam neste daemon".into());
        }
        let (registry, manager, owned) = (self.registry.clone(), self.manager.clone(), id.to_owned());
        let plugin = tokio::task::spawn_blocking(move || registry.approved_plugin(&manager, &owned))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("o plugin {id} está desligado ou precisa de aprovação"))?;
        if let Some(missing) = plugin.missing_secret() {
            return Err(missing);
        }
        let contributes = &plugin.manifest.contributes;
        match what {
            Demand::Tools if !contributes.tools => return Err(format!("o plugin {id} não oferece ferramentas")),
            Demand::Provider if plugin.manifest.provides.is_none() => {
                return Err(format!("o plugin {id} não é um provedor"));
            }
            _ => {}
        }
        let mut hosts = self.hosts.lock().unwrap();
        if let Some(current) = hosts.get(id) {
            let old = current.plugin.lock().unwrap();
            if old.extensions != plugin.extensions || old.manifest != plugin.manifest {
                return Err("permissões em transição, tente novamente".into());
            }
        }
        let host = hosts.entry(id.to_owned()).or_insert_with(|| Arc::new(Host::new(plugin, self.log_for(id))));
        Ok(host.clone())
    }

    /// O contexto de uma chamada de ferramenta como o plugin o recebe. Um provedor recebe também o projeto; um oficial, a
    /// configuração em vigor e a pasta em que a CLI dele roda.
    async fn tool_context(&self, host: &Host, context: &Value) -> Result<Value, String> {
        let mut out = context.clone();
        let (embedded, provider, config) = {
            let plugin = host.plugin.lock().unwrap();
            (plugin.embedded, plugin.manifest.provides.is_some(), plugin.config.clone())
        };
        match host.project_config(&context["project_id"])? {
            Some(config) => out["config"] = config,
            None if embedded => out["config"] = Value::Object(config),
            None => {}
        }
        if !embedded {
            out.as_object_mut().map(|o| o.remove("folder"));
        }
        let id = context["project_id"].as_str().and_then(|id| id.parse::<uuid::Uuid>().ok());
        if let Some(id) = id.filter(|_| provider) {
            let manager = self.manager.clone();
            let project = tokio::task::spawn_blocking(move || {
                let project = manager.project(id).ok()?;
                let remote = av_core::providers::detect(std::path::Path::new(&project.path)).ok().flatten();
                Some(av_core::providers::project_value(&project.into(), remote.as_ref()))
            });
            if let Some(project) = project.await.ok().flatten() {
                if embedded && out["folder"].is_null() {
                    out["folder"] = project["path"].clone();
                }
                out["project"] = project;
            }
        }
        Ok(out)
    }

    async fn tools_host(self: &Arc<Self>, id: &str) -> Result<Arc<Host>, String> {
        self.demand_host(id, Demand::Tools).await
    }

    /// Um pedido do contrato dos provedores ao plugin (sobe o sob demanda), com prazo.
    pub(crate) async fn provider_request(
        self: &Arc<Self>,
        id: &str,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, RpcError> {
        if av_core::origin::current().is_background()
            && let Some(until) = self.telemetry.paused(id, |m| m == method)
        {
            let at = until.with_timezone(&chrono::Local).format("%H:%M");
            let why = format!("o limite de uso do serviço acabou; as consultas automáticas voltam às {at}");
            return Err(RpcError::new(rpc::BUSY, why).because(UsageOutcome::RateLimited));
        }
        // Um prazo só para o pedido inteiro, contando a subida do plugin sob demanda.
        let deadline = tokio::time::Instant::now() + timeout;
        let expired = || RpcError::new(rpc::TIMEOUT, format!("o plugin {id} não respondeu a tempo"));
        let host = tokio::time::timeout_at(deadline, self.demand_host(id, Demand::Provider)).await.map_err(|_| expired())?.map_err(|e| RpcError::new(rpc::REFUSED, e))?;
        let _call = host.begin_call();
        let peer = tokio::time::timeout_at(deadline, self.ensure_running(&host))
            .await
            .map_err(|_| expired())?
            .map_err(|e| RpcError::new(rpc::CLOSED, e))?;
        let timeout = deadline.saturating_duration_since(tokio::time::Instant::now());
        if timeout.is_zero() {
            return Err(expired());
        }
        let mut params = params;
        // O usuário pode ter acabado de entrar, ou de trocar de conta: testar e publicar usam a de agora.
        if matches!(method, "account/test" | "pulls/publish") {
            self.logins.forget(id);
        }
        if method == "account/test" {
            self.local.forget();
        }
        // `config` já vem no teste de uma configuração ainda não salva. Sem projeto no pedido, vale a do `initialize`: quem
        // confere o repositório é `PluginProviders::call`.
        if params["config"].is_null() && !params["project"].is_null() {
            let config = host.project_config(&params["project"]["id"]).map_err(|e| RpcError::new(rpc::REFUSED, e))?;
            match config {
                Some(config) => params["config"] = config,
                None => drop(params.as_object_mut().and_then(|p| p.remove("config"))),
            }
        }
        peer.request(method, params, timeout).await
    }

    /// A configuração de um oficial em vigor num projeto. Vazia: o plugin é de fora ou está desligado.
    pub(crate) fn effective_config(&self, plugin: &str, project: uuid::Uuid) -> Map<String, Value> {
        self.snapshot().config_in(plugin, Some(&project.to_string()))
    }

    /// O login de um plugin que já vem com o app para um domínio. `None`: o domínio não é dele.
    pub(super) async fn login(
        &self,
        embedded: &super::embedded::Embedded,
        (host, path): (&str, &str),
        config: &Map<String, Value>,
        tries: &mut super::embedded::Tries,
    ) -> Option<Result<super::embedded::Authorization, String>> {
        match self.options.login {
            Some(_) if tries.count() > 0 => Some(Err("sem outro login".into())),
            Some(token) if !(embedded.official.auth)(host, config).is_empty() => Some(Ok(super::embedded::Authorization(token.to_owned()))),
            Some(_) => None,
            None => self.logins.get(embedded, (host, path), config, self.vault.get(), tries).await,
        }
    }

    /// `http/request`: confere o domínio, põe a credencial, manda ([`super::http`]) e mede ([`super::telemetry`]).
    async fn http_request(
        &self,
        id: &str,
        (policy, sites): (&super::extensions::Extensions, &Sites),
        (usage, names): (&super::telemetry::Recorder, Option<&super::manifest::RateLimit>),
        params: Value,
    ) -> Result<Value, RpcError> {
        use super::{http, telemetry};
        let request: http::Request =
            serde_json::from_value(params).map_err(|e| RpcError::new(rpc::INVALID_PARAMS, format!("pedido inválido: {e}")))?;
        let target = http::check(&request)?;
        let host = target.1.host_str().unwrap_or_default().to_owned();
        let target_key = http::grant_key(&target.1);
        let span = usage.http();
        let embedded = super::embedded::get(id);
        let answer = match embedded {
            Some(embedded) => self.embedded_request(embedded, &request, target, &host).await,
            None => self.granted_request(id, (policy, sites), &request, target, &target_key).await,
        };
        match &answer {
            Ok(answer) => {
                let outcome = match embedded {
                    Some(e) if (e.official.refused)(answer.status) => UsageOutcome::Login,
                    _ => telemetry::of_status(answer.status, names, &answer.headers),
                };
                span.finish(&target_key, outcome, i64::from(answer.status));
                usage.pace(&target_key, outcome, names, &answer.headers);
                usage.limit(&target_key, names, &answer.headers);
            }
            // O domínio que o daemon não liberou é texto do plugin: conta sem nome.
            Err(e) if e.code == rpc::REFUSED && e.cause.is_none() => span.finish("", UsageOutcome::Refused, 0),
            Err(e) => span.finish(&target_key, telemetry::outcome(e), 0),
        }
        Ok(http::reply(answer?, request.save, &self.files, id))
    }

    /// O pedido de um plugin de fora, com a credencial que o usuário deu ao domínio ou com o segredo do próprio plugin.
    async fn granted_request(
        &self,
        id: &str,
        (policy, sites): (&super::extensions::Extensions, &Sites),
        request: &super::http::Request,
        target: (reqwest::Method, reqwest::Url),
        host: &str,
    ) -> Result<super::http::Answer, RpcError> {
        use super::http::{self, Credential};
        let refused = |why: String| RpcError::new(rpc::REFUSED, why);
        let grant = policy.http.iter().find(|g| g.host == host);
        if grant.is_none() && let Some(site) = sites.list.iter().find(|s| s.host == host) {
            let credential = match &site.secret {
                // Um segredo opcional que o usuário deixou vazio.
                Some(name) => Some(sites.secrets.get(name).ok_or_else(|| refused(format!("falta preencher {name} na configuração do plugin")))?),
                None => None,
            }.map(|value| Credential::new(&site.scheme, value));
            let call = http::prepare(request, target, credential.as_ref(), false, &self.files, id)?;
            return Ok((self.options.http)(call).await?);
        }
        for last in [false, true] {
            let credential = {
                let grant = grant.ok_or_else(|| refused(format!("{host} não está liberado em Acessos e extensões")))?;
                match &grant.auth {
                    None => None,
                    Some(auth) => {
                        let value = self.credentials().get(&auth.source).await.map_err(|_| refused(format!("credencial de {host} indisponível")).because(UsageOutcome::Login))?;
                        Some(Credential::new(&auth.scheme, &value))
                    }
                }
            };
            let trusted = target.1.scheme() == "http";
            let call = http::prepare(request, target.clone(), credential.as_ref(), trusted, &self.files, id)?;
            let answer = (self.options.http)(call).await?;
            // O login guardado pode ter vencido: resolve de novo, uma vez.
            if answer.status == 401 && credential.is_some() && !last {
                if let Some(auth) = grant.and_then(|g| g.auth.as_ref()) {
                    self.credentials().invalidate(&auth.source);
                }
                continue;
            }
            return Ok(answer);
        }
        unreachable!("a segunda volta sempre responde")
    }

    /// O pedido de um oficial. O login que o serviço recusa dá lugar ao seguinte (outro tenant do `az`, ou o mesmo, que a CLI
    /// acabou de renovar), até acabarem: aí vale a resposta do serviço.
    async fn embedded_request(
        &self,
        embedded: &super::embedded::Embedded,
        request: &super::http::Request,
        target: (reqwest::Method, reqwest::Url),
        host: &str,
    ) -> Result<super::http::Answer, RpcError> {
        use super::http::{self, Credential};
        if target.1.scheme() != "https" || target.1.port().is_some() {
            return Err(RpcError::new(rpc::REFUSED, "só endereços https na porta padrão"));
        }
        let id = embedded.manifest.id.as_str();
        let mut tries = super::embedded::Tries::default();
        let mut answer = None;
        while tries.count() < MAX_LOGINS {
            let config = self.snapshot().configs.get(id).cloned().unwrap_or_default();
            let value = match self.login(embedded, (host, target.1.path()), &config, &mut tries).await {
                None => return Err(RpcError::new(rpc::REFUSED, format!("{host} não é um domínio deste plugin"))),
                Some(Ok(value)) => value,
                Some(Err(_)) if answer.is_some() => break,
                Some(Err(why)) => return Err(RpcError::new(rpc::REFUSED, why).because(UsageOutcome::Login)),
            };
            let credential = Credential { header: super::embedded::header(embedded.official, host, &config).into(), value: value.clone() };
            let call = http::prepare(request, target.clone(), Some(&credential), true, &self.files, id)?;
            let got = {
                // Só durante o envio, e um teto por plugin: a espera por um login não segura os outros.
                let turns = self.embedded_http.lock().unwrap().entry(embedded.manifest.id.clone())
                    .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(EMBEDDED_HTTP))).clone();
                let _turn = turns.acquire_owned().await.map_err(|_| RpcError::new(rpc::CLOSED, "o daemon está encerrando"))?;
                (self.options.http)(call).await?
            };
            let done = !(embedded.official.refused)(got.status);
            answer = Some(got);
            if done {
                break;
            }
            tries.refuse(value);
        }
        answer.ok_or_else(|| RpcError::new(rpc::INTERNAL, "sem resposta"))
    }

    /// Um aviso no log do plugin (o que o hospedeiro descartou do que ele mandou, por exemplo).
    pub(crate) fn warn(&self, id: &str, line: &str) {
        self.log_for(id).host(line);
    }

    /// Catálogo de ferramentas do plugin (`tools/list`), com cache curto enquanto ele roda.
    pub(crate) async fn tool_catalog(self: &Arc<Self>, id: &str, context: &Value) -> Result<SourceCatalog, String> {
        let host = self.tools_host(id).await?;
        host.authorize_tools(context)?;
        Ok(for_autonomy(self.listed(&host, context).await?, context))
    }

    /// O `tools/list` cru do plugin para o projeto do contexto.
    async fn listed(self: &Arc<Self>, host: &Arc<Host>, context: &Value) -> Result<SourceCatalog, String> {
        host.project_config(&context["project_id"])?;
        let key = context["project_id"].as_str().unwrap_or_default().to_owned();
        let known = host.catalogs.lock().unwrap().get(&key).filter(|(at, _)| at.elapsed() < CATALOG_TTL).map(|(_, c)| c.clone());
        if let Some(catalog) = known.filter(|_| matches!(host.runtime(), Runtime::Running)) {
            host.touch();
            return Ok(catalog);
        }
        let _call = host.begin_call();
        let peer = self.ensure_running(host).await?;
        let full = self.tool_context(host, context).await?;
        let listed = peer
            .request("tools/list", json!({ "context": full }), crate::tool_sources::LIST_TIMEOUT)
            .await
            .map_err(|e| e.message)?;
        let catalog = SourceCatalog {
            tools: listed["tools"].as_array().cloned().unwrap_or_default(),
            instructions: listed["instructions"].as_str().map(str::to_owned),
            ..Default::default()
        };
        host.catalogs.lock().unwrap().insert(key, (Instant::now(), catalog.clone()));
        Ok(catalog)
    }

    /// O plugin oferece a ferramenta? Não sobe um que está parado só para responder.
    pub(crate) async fn has_tool(self: &Arc<Self>, id: &str, tool: &str, context: &Value) -> bool {
        if !matches!(self.runtime(id), Some(Runtime::Running)) {
            return false;
        }
        self.tool_catalog(id, context).await.is_ok_and(|catalog| catalog.tools.iter().any(|t| t["name"] == tool))
    }

    /// As ferramentas que um passo de workflow pode chamar no projeto, de todos os plugins ligados.
    pub(crate) async fn workflow_tools(self: &Arc<Self>, project: Option<uuid::Uuid>) -> crate::tool_sources::Toolbox {
        let (registry, manager) = (self.registry.clone(), self.manager.clone());
        let approved = tokio::task::spawn_blocking(move || registry.approved(&manager)).await;
        let context = json!({ "project_id": project, "preset_id": null });
        let sources = approved
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.manifest.contributes.tools)
            // Um oficial sem o serviço nesta máquina não é uma falha a mostrar: ninguém o pediu.
            .filter(|p| super::embedded::get(&p.manifest.id).is_none_or(|e| super::local::ready(e.official, &p.config, &self.options.env)))
            .map(|p| {
                let source = crate::tool_sources::PluginTools { context: context.clone(), hosts: self.clone(), id: p.manifest.id };
                Box::new(source) as Box<dyn crate::tool_sources::ToolSource>
            })
            .collect();
        crate::tool_sources::Toolbox::assemble(sources).await
    }

    /// O core também envia de threads síncronas. O plugin responde pelo runtime do daemon.
    fn install_gate(self: &Arc<Self>) {
        use super::extensions::Hook;
        let weak = Arc::downgrade(self);
        let runtime = tokio::runtime::Handle::current();
        self.manager.set_task_gate(Arc::new(move |spec, parent, merge| {
            let hosts = weak.upgrade().ok_or("hospedeiro encerrado")?;
            let hook = if merge.is_some() { Hook::BeforeMerge } else { Hook::BeforeSubmit };
            if !hosts.hooks.lock().unwrap().iter().any(|(_, kinds)| kinds.contains(&hook)) {
                return Ok(());
            }
            let project = hosts.manager.project_for_dir(&spec.cwd).map_err(|e| e.to_string())?.map(|p| p.id);
            let input = json!({"agent":spec.agent,"preset_id":spec.preset_id,"autonomy":spec.autonomy,
                "project_id":project,"parent_id":parent,"task_id":merge});
            let (send, recv) = std::sync::mpsc::sync_channel(1);
            let task = runtime.spawn(async move {
                let result = hosts.intercept(hook, input).await;
                let _ = send.send(result);
            });
            let wait = || recv.recv_timeout(Duration::from_secs(15));
            let result = if tokio::runtime::Handle::try_current().is_ok_and(|r|
                r.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread) {
                tokio::task::block_in_place(wait)
            } else { wait() };
            result.unwrap_or_else(|_| {
                task.abort();
                Err("tempo esgotado ao consultar os ganchos".into())
            })
        }));
    }

    pub(crate) async fn intercept(self: &Arc<Self>, hook: super::extensions::Hook, input: Value) -> Result<(), String> {
        let mut ids = self.hooks.lock().unwrap().iter()
            .filter(|(_, kinds)| kinds.contains(&hook))
            .map(|(id, _)| id.clone()).collect::<Vec<_>>();
        ids.sort();
        for id in ids {
            let host = self.demand_host(&id, Demand::Extension).await?;
            {
                let plugin = host.plugin.lock().unwrap();
                let p = &plugin.extensions;
                if !p.hooks.contains(&hook) || (p.restricted() && (input["project_id"].is_null() || p.project(input["project_id"].as_str()).is_err())) { continue; }
            }
            let _guard = host.in_hook.lock().await;
            let peer = self.ensure_running(&host).await?;
            let answer = peer.request("hook", json!({"kind":hook,"input":input}), Duration::from_secs(5)).await.map_err(|e| {
                host.log.host(&format!("o gancho falhou: {}", e.message));
                format!("falha no gancho de {id}")
            })?;
            if answer["allow"] != true {
                let reason = answer["reason"].as_str().unwrap_or("operação não autorizada");
                return Err(format!("{id}: {}", super::logs_safe(reason)));
            }
        }
        Ok(())
    }

    pub(crate) async fn action(self: &Arc<Self>, id: &str, action: &str, input: super::panels::ActionInput) -> Result<Value, (StatusCode, String)> {
        use super::extensions::Location;
        // Só a falha do próprio plugin é 502; o resto é do pedido (400/404) ou do estado do plugin (409/403).
        let bad = |e: String| (StatusCode::BAD_REQUEST, e);
        let location = input.location().map_err(bad)?;
        let super::panels::ActionInput { task_id: task, project_id, screen, interaction, surface, resource } = input;
        let host = self.demand_host(id, Demand::Extension).await.map_err(|e| (StatusCode::CONFLICT, e))?;
        let contextual = matches!(
            location,
            Location::Chat
                | Location::Message
                | Location::TaskDetails
                | Location::ComposerToolbar
                | Location::ComposerChip
                | Location::ChatHeader
                | Location::ChatBanner
                | Location::TurnFooter
                | Location::Project
                | Location::Session
                | Location::File
        );
        let project = if contextual || task.is_some() {
            let manager = self.manager.clone();
            tokio::task::spawn_blocking(move || -> anyhow::Result<Option<String>> {
                if let Some(id) = task {
                    let task = manager.get_task(id)?;
                    Ok(manager.project_for_dir(&task.spec.cwd)?.map(|p| p.id.to_string()))
                } else {
                    Ok(project_id.map(|id| manager.project(id).map(|p| p.id.to_string())).transpose()?)
                }
            }).await.map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "falha ao consultar contexto".to_owned()))?
              .map_err(|_| (StatusCode::NOT_FOUND, "contexto inválido".to_owned()))?
        } else { None };
        {
            let plugin = host.plugin.lock().unwrap();
            let policy = &plugin.extensions;
            if !policy.actions.iter().any(|a| a.id == action && a.location == location) {
                return Err((StatusCode::NOT_FOUND, "ação não registrada".into()));
            }
            if (contextual || task.is_some()) && policy.restricted() {
                let forbidden = |e: String| (StatusCode::FORBIDDEN, e);
                let key = project.as_deref().ok_or_else(|| forbidden("contexto sem projeto autorizado".into()))?;
                policy.project(Some(key)).map_err(forbidden)?;
            }
        }
        let _call = host.begin_call();
        let peer = self.ensure_running(&host).await.map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
        let mut params = json!({"id":action,"task_id":task});
        if let Some(surface) = surface {
            params["surface"] = json!(surface);
            params["project_id"] = json!(project);
        }
        if let Some(resource) = resource {
            params["resource"] = json!(resource);
        }
        if let Some(input) = interaction {
            if !peer.supports("ui_blocks") { return Err((StatusCode::CONFLICT, "interação não negociada".into())); }
            params["interaction"] = json!(input);
        }
        let mut reply = peer.request(if screen { "ui/render" } else { "ui/action" }, params, crate::tool_sources::CALL_TIMEOUT)
            .await.map_err(|e| (StatusCode::BAD_GATEWAY, action_error(&host.log, action, &e)))?;
        if !peer.supports("ui_blocks") && let Some(obj) = reply.as_object_mut() {
            obj.remove("blocks");
        }
        let rejected = super::panels::rejected(&reply["blocks"]).unwrap_or_default();
        let before = host.rejected.lock().unwrap().insert(action.to_owned(), rejected.clone()).unwrap_or_default();
        if !rejected.is_empty() && rejected != before {
            host.log.push("host", Some("warn"), &format!("a resposta de {action} tem blocos inválidos, que não aparecem na tela: {rejected}"));
        }
        Ok(reply)
    }

    /// Os plugins ligados e aprovados.
    pub(crate) async fn approved(&self) -> Vec<ApprovedPlugin> {
        let (registry, manager) = (self.registry.clone(), self.manager.clone());
        tokio::task::spawn_blocking(move || registry.approved(&manager)).await.ok().and_then(Result::ok).unwrap_or_default()
    }

    /// Pede ao plugin que atenda um comando da conversa (`chat/command`). Quem chama já conferiu o projeto e a conversa.
    pub(crate) async fn chat_command(self: &Arc<Self>, id: &str, command: &str, params: Value) -> Result<String, String> {
        let host = self.demand_host(id, Demand::Extension).await?;
        if !host.plugin.lock().unwrap().manifest.contributes.chat_commands.iter().any(|c| c.id == command && c.workflow.is_none()) {
            return Err("o plugin não oferece mais este comando".into());
        }
        let _call = host.begin_call();
        let peer = self.ensure_running(&host).await?;
        let reply = peer.request("chat/command", params, crate::tool_sources::CALL_TIMEOUT).await.map_err(|e| action_error(&host.log, command, &e))?;
        let text: String = reply["text"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
        Ok(text.trim().to_owned())
    }

    /// `tools/call` no plugin.
    pub(crate) async fn call_tool(self: &Arc<Self>, id: &str, tool: &str, arguments: &Value, context: &Value) -> Result<Value, CallError> {
        let host = self.tools_host(id).await?;
        host.authorize_tools(context)?;
        let _call = host.begin_call();
        let peer = self.ensure_running(&host).await.map_err(|e| CallError::new(ToolOutcome::Transport, e))?;
        let images = self.task_images(&host, tool, arguments, context).await?;
        let mut context = self.tool_context(&host, context).await?;
        if !images.is_empty() {
            context["images"] = Value::Object(images);
        }
        let files = self.task_files(&host, id, tool, arguments, &context).await?;
        if !files.is_empty() {
            context["files"] = Value::Object(files);
        }
        let mut arguments = arguments.clone();
        // O que sai para um site passa pelo filtro de segredos, como o texto de um pull request.
        if super::embedded::get(id).is_some_and(|e| e.official.server.is_none()) {
            redact(&mut arguments);
        }
        peer.request("tools/call", json!({ "name": tool, "arguments": arguments, "context": context }), crate::tool_sources::CALL_TIMEOUT)
            .await
            .map_err(CallError::from)
    }

    /// As imagens que o agent entregou: os argumentos de texto que a ferramenta marca com `x-av-image` no esquema são caminhos na pasta
    /// da tarefa, e o plugin, que não lê o disco, recebe o conteúdo. Quem escolhe a imagem é o agent, e só ela vai.
    async fn task_images(self: &Arc<Self>, host: &Arc<Host>, tool: &str, arguments: &Value, context: &Value) -> Result<Map<String, Value>, CallError> {
        let mut out = Map::new();
        let Some((task, wanted)) = self.marked_paths(host, tool, arguments, context, "x-av-image").await? else { return Ok(out) };
        if wanted.len() > MAX_TOOL_IMAGES {
            return Err(format!("uma chamada leva até {MAX_TOOL_IMAGES} imagens").into());
        }
        for (name, path) in wanted {
            let manager = self.manager.clone();
            let read = tokio::task::spawn_blocking(move || manager.task_image(task, &path, MAX_TOOL_IMAGE_BYTES));
            let (bytes, mime) = read.await.map_err(|e| e.to_string())??;
            out.insert(name, json!({ "mime_type": mime, "data": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes) }));
        }
        Ok(out)
    }

    /// Um arquivo qualquer da pasta da tarefa, nos argumentos marcados com `x-av-file`. **Só para os oficiais:** de um plugin de fora,
    /// o agent entregaria o conteúdo de qualquer arquivo do projeto a um código que o usuário não conhece.
    async fn task_files(self: &Arc<Self>, host: &Arc<Host>, id: &str, tool: &str, arguments: &Value, context: &Value) -> Result<Map<String, Value>, CallError> {
        let mut out = Map::new();
        if super::embedded::get(id).is_none() {
            return Ok(out);
        }
        let Some((task, wanted)) = self.marked_paths(host, tool, arguments, context, "x-av-file").await? else { return Ok(out) };
        for (field, path) in wanted {
            let (manager, wanted) = (self.manager.clone(), path.clone());
            let read = tokio::task::spawn_blocking(move || manager.task_file(task, &wanted, MAX_TOOL_FILE_BYTES));
            let bytes = read.await.map_err(|e| e.to_string())??;
            let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
            let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
            out.insert(field, json!({ "name": name, "mime_type": mime_by_name(name), "data": data }));
        }
        Ok(out)
    }

    /// A tarefa e os caminhos que o agent pôs nos argumentos de texto com a marca. `None`: sem tarefa (um passo de workflow) não há pasta
    /// de onde tirar, e a ferramenta diz que o conteúdo não chegou.
    async fn marked_paths(
        self: &Arc<Self>, host: &Arc<Host>, tool: &str, arguments: &Value, context: &Value, mark: &str,
    ) -> Result<Option<(uuid::Uuid, Vec<(String, String)>)>, CallError> {
        let Some(task) = context["task_id"].as_str().and_then(|id| id.parse::<uuid::Uuid>().ok()) else { return Ok(None) };
        let catalog = self.listed(host, context).await?;
        let schema = catalog.tools.iter().find(|t| t["name"] == tool).map(|t| &t["inputSchema"]["properties"]);
        let marked = schema.and_then(Value::as_object).into_iter().flatten().filter(|(_, field)| field[mark] == true);
        Ok(Some((task, marked.filter_map(|(name, _)| Some((name.clone(), arguments[name].as_str()?.to_owned()))).collect())))
    }

    /// Lê um recurso `ui://` de um plugin (`resources/read`), suportando texto inline ou arquivo relativo dentro da
    /// pasta do plugin (`file`, sem symlink fora, até 16 MiB) para bundles maiores que 1 MiB.
    pub(crate) async fn read_ui_resource(self: &Arc<Self>, id: &str, uri: &str) -> Result<Value, (StatusCode, String)> {
        if !super::panels::valid_ui_uri(uri) {
            return Err((StatusCode::BAD_REQUEST, "URI ui:// inválida".into()));
        }
        let host = self.demand_host(id, Demand::Extension).await.map_err(|e| (StatusCode::CONFLICT, e))?;
        let plugin_dir = host.plugin.lock().unwrap().dir.clone();
        let _call = host.begin_call();
        let peer = self.ensure_running(&host).await.map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
        if !peer.supports("mcp_apps") {
            return Err((StatusCode::CONFLICT, "o plugin não negociou a capacidade mcp_apps".into()));
        }
        let reply = peer
            .request("resources/read", json!({ "uri": uri }), crate::tool_sources::LIST_TIMEOUT)
            .await
            .map_err(|e| (StatusCode::BAD_GATEWAY, action_error(&host.log, "resources/read", &e)))?;
        let item = reply["contents"]
            .as_array()
            .and_then(|arr| arr.first())
            .ok_or_else(|| (StatusCode::BAD_GATEWAY, "recurso ui:// vazio".into()))?;
        let mime = item["mimeType"].as_str().unwrap_or("");
        if mime != "text/html;profile=mcp-app" && mime != "text/html" {
            return Err((StatusCode::BAD_GATEWAY, "tipo de recurso ui:// não suportado".into()));
        }
        if let Some(html) = item["text"].as_str() {
            if html.len() > super::panels::MAX_UI_BYTES {
                return Err((StatusCode::PAYLOAD_TOO_LARGE, "recurso ui:// passou do limite".into()));
            }
            return Ok(json!({ "uri": uri, "mimeType": "text/html;profile=mcp-app", "html": html }));
        }
        if let Some(rel) = item["file"].as_str() {
            let rel = rel.to_owned();
            let html = tokio::task::spawn_blocking(move || read_ui_file(&plugin_dir, &rel))
                .await
                .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "falha ao ler arquivo de UI".into()))??;
            return Ok(json!({ "uri": uri, "mimeType": "text/html;profile=mcp-app", "html": html }));
        }
        Err((StatusCode::BAD_GATEWAY, "recurso ui:// sem conteúdo HTML".into()))
    }

    /// `tools/call` disparado por um MCP App hospedado pelo plugin (respeita política de projeto).
    pub(crate) async fn call_app_tool(
        self: &Arc<Self>,
        id: &str,
        tool: &str,
        arguments: &Value,
        project_id: Option<uuid::Uuid>,
    ) -> Result<Value, (StatusCode, String)> {
        if !crate::tool_sources::valid_tool_name(tool) {
            return Err((StatusCode::BAD_REQUEST, "nome de ferramenta inválido".into()));
        }
        let host = self.tools_host(id).await.map_err(|e| (StatusCode::CONFLICT, e))?;
        let context = json!({
            "caller": "mcp_app",
            "project_id": project_id,
            "preset_id": null,
        });
        host.project_config(&context["project_id"]).map_err(|e| (StatusCode::FORBIDDEN, e))?;
        let catalog = self.listed(&host, &context).await.map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
        if !crate::tool_sources::app_may_call(&catalog.tools, tool) {
            return Err((StatusCode::FORBIDDEN, "o plugin não oferece esta ferramenta à interface".into()));
        }
        let _call = host.begin_call();
        let peer = self.ensure_running(&host).await.map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
        let full = self.tool_context(&host, &context).await.map_err(|e| (StatusCode::FORBIDDEN, e))?;
        peer.request("tools/call", json!({ "name": tool, "arguments": arguments, "context": full }), crate::tool_sources::CALL_TIMEOUT)
            .await
            .map_err(|e| (StatusCode::BAD_GATEWAY, action_error(&host.log, tool, &e)))
    }

    /// Segue o feed de mudanças para um plugin com `contributes.events`, enquanto a conexão vive.
    async fn follow_changes(self: Arc<Self>, host: Arc<Host>, peer: Peer) {
        let t = self.options.timings.clone();
        let (policy, waiting) = {
            let plugin = host.plugin.lock().unwrap();
            (Arc::new(plugin.extensions.clone()), plugin.manifest.contributes.waiting)
        };
        let key = format!("{CURSOR_KEY}{}", host.id);
        let mut bus = self.manager.subscribe();
        // Erro de leitura não é "primeira vez": gravar um cursor de reserva perderia ou repetiria o feed.
        let mut cursor = loop {
            match self.first_cursor(&key).await {
                Ok(cursor) => break cursor,
                Err(e) => {
                    tracing::warn!(plugin = %host.id, "plugins: não deu para ler o cursor do feed: {e}");
                    tokio::select! {
                        _ = tokio::time::sleep(t.events_retry) => {}
                        _ = peer.closed() => return,
                    }
                }
            }
        };
        loop {
            if peer.is_closed() {
                return;
            }
            let manager = self.manager.clone();
            let filter = policy.clone();
            let page = match tokio::task::spawn_blocking(move || {
                let page = if waiting { manager.changes_with_waits(cursor, CHANGES_BATCH) } else { manager.changes(cursor, CHANGES_BATCH) };
                page.map(|mut page| {
                    if filter.restricted() { page.changes.retain(|change| filter.permits_task(&manager, change.task_id)); }
                    page
                })
            }).await {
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
                Ok(reply) => {
                    // `confirmed`: o plugin só tratou até ali (um serviço lento), e quer o resto de novo.
                    let partial = reply["confirmed"].as_u64().filter(|at| *at < next);
                    cursor = partial.map_or(next, |at| at.max(cursor));
                    self.save_cursor(&key, cursor).await;
                    if partial.is_some() {
                        tokio::select! {
                            _ = tokio::time::sleep(t.events_retry) => {}
                            _ = peer.closed() => return,
                        }
                    }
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

    /// O cursor guardado; sem nenhum, o fim do feed (gravado), para o plugin começar do agora.
    async fn first_cursor(&self, key: &str) -> Result<u64, String> {
        let (manager, owned) = (self.manager.clone(), key.to_owned());
        let stored = tokio::task::spawn_blocking(move || manager.load_setting::<Option<u64>>(&owned))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        if let Some(cursor) = stored {
            return Ok(cursor);
        }
        let manager = self.manager.clone();
        let last = tokio::task::spawn_blocking(move || manager.last_change_seq())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        self.save_cursor(key, last).await;
        Ok(last)
    }

    async fn save_cursor(&self, key: &str, cursor: u64) {
        let (manager, owned) = (self.manager.clone(), key.to_owned());
        if let Ok(Err(e)) = tokio::task::spawn_blocking(move || manager.save_setting(&owned, &cursor)).await {
            tracing::warn!("plugins: não deu para gravar o cursor {key}: {e}");
        }
    }
}

/// A falha de uma ação, para a tela. O texto é do plugin só quando o erro é dele (código positivo, `codes` do SDK), e sai filtrado; o
/// log leva o motivo sempre.
fn action_error(log: &PluginLog, action: &str, e: &RpcError) -> String {
    log.host(&format!("a ação {action} falhou: {}", e.message));
    if e.code > 0 { super::manifest::clip(&log.redact(&e.message), 300) } else { "falha na ação do plugin; o motivo está no log dele".to_owned() }
}

/// Numa tarefa que só lê, sai a ferramenta que diz que grava (`annotations.readOnlyHint: false`).
fn for_autonomy(mut catalog: SourceCatalog, context: &Value) -> SourceCatalog {
    if context["autonomy"] == json!(av_core::Autonomy::ReadOnly) {
        let (writes, reads): (Vec<_>, Vec<_>) = catalog.tools.into_iter().partition(|tool| tool["annotations"]["readOnlyHint"] == false);
        catalog.tools = reads;
        let name = |tool: &Value| tool["name"].as_str().unwrap_or_default().to_owned();
        catalog.skipped.extend(writes.iter().map(|tool| (name(tool), "a tarefa só lê".to_owned())));
    }
    catalog
}

fn redact(value: &mut Value) {
    match value {
        Value::String(text) => *text = av_core::redaction::redact(text),
        Value::Array(list) => list.iter_mut().for_each(redact),
        Value::Object(map) => map.values_mut().for_each(redact),
        _ => {}
    }
}

/// Espera um aviso de tarefa no barramento (os eventos da conversa não mudam o feed).
async fn task_changed(bus: &mut tokio::sync::broadcast::Receiver<av_core::BusMessage>, poll: Duration) {
    use tokio::sync::broadcast::error::RecvError;
    loop {
        match bus.recv().await {
            Ok(av_core::BusMessage::TaskUpdated(_) | av_core::BusMessage::TaskDeleted(_) | av_core::BusMessage::AssistantActions { .. }) | Err(RecvError::Lagged(_)) => return,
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

/// Pedidos de um oficial na fila ao mesmo tempo.
const EMBEDDED_INCOMING: usize = 512;
/// Quantos de cada um saem para a rede juntos.
const EMBEDDED_HTTP: usize = 16;
/// Endereços lidos por pedido `remotes/parse`.
const MAX_REMOTES: usize = 1000;
/// Logins tentados num pedido antes de desistir.
const MAX_LOGINS: usize = 8;

/// O que o plugin pede ao daemon: `api` (pela ponte) e `log`.
struct PluginHandler {
    sites: Arc<Sites>,
    in_hook: Arc<tokio::sync::Mutex<()>>,
    policy: Arc<super::extensions::Extensions>,
    limits: super::limits::Limits,
    plugin_id: String,
    hosts: Weak<Hosts>,
    caller: Caller,
    log: Arc<PluginLog>,
    usage: super::telemetry::Recorder,
    rate_limit: Option<super::manifest::RateLimit>,
    name: String,
    /// Os eventos do manifesto: os únicos que ele pode avisar.
    triggers: Vec<super::manifest::TriggerContribution>,
}

/// O que `triggers/fire` traz. A mensagem do protocolo já tem teto; aqui se confere o que vira chave ou endereço.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Fire {
    trigger: String,
    /// O que distingue um acontecimento do outro (o id do alerta): o mesmo não dispara duas vezes.
    key: String,
    title: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    project_id: Option<uuid::Uuid>,
}

const MAX_FIRE_KEY: usize = 200;

impl PluginHandler {
    /// O evento conferido contra o manifesto e a política de projetos.
    fn event(&self, params: Value) -> Result<av_core::bots::events::PluginEvent, RpcError> {
        let fire: Fire = serde_json::from_value(params).map_err(|e| RpcError::new(rpc::INVALID_PARAMS, format!("evento inválido: {e}")))?;
        let Some(declared) = self.triggers.iter().find(|t| t.id == fire.trigger) else {
            return Err(RpcError::new(rpc::REFUSED, "o evento não está em `[[contributes.triggers]]` do manifesto"));
        };
        if fire.key.trim().is_empty() || fire.key.chars().count() > MAX_FIRE_KEY || fire.title.trim().is_empty() {
            return Err(RpcError::new(rpc::INVALID_PARAMS, format!("`key` (até {MAX_FIRE_KEY} caracteres) e `title` são obrigatórios")));
        }
        if self.policy.restricted() && self.policy.project(fire.project_id.map(|id| id.to_string()).as_deref()).is_err() {
            return Err(RpcError::new(rpc::REFUSED, "o plugin está limitado a certos projetos: informe `project_id` de um deles"));
        }
        Ok(av_core::bots::events::PluginEvent {
            plugin: self.plugin_id.clone(),
            trigger: fire.trigger,
            label: format!("{}: {}", self.name, declared.label),
            key: fire.key,
            title: fire.title,
            url: av_core::integrations::untrusted::url(&json!(fire.url)),
            body: fire.body.unwrap_or_default(),
            project: fire.project_id,
        })
    }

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
    /// Os oficiais atendem o app inteiro (telas, vigias, bots): o que passa do teto espera a vez em `http_request`.
    fn max_incoming(&self) -> usize {
        if super::embedded::get(&self.plugin_id).is_some() { EMBEDDED_INCOMING } else { rpc::MAX_INCOMING }
    }

    fn request(&self, method: String, params: Value) -> BoxFuture<'static, Result<Value, RpcError>> {
        match method.as_str() {
            "http/request" => {
                let hosts = self.hosts.upgrade();
                let (policy, sites, id) = (self.policy.clone(), self.sites.clone(), self.plugin_id.clone());
                let (usage, names) = (self.usage.clone(), self.rate_limit.clone());
                Box::pin(async move {
                    let hosts = hosts.ok_or_else(|| RpcError::new(rpc::CLOSED, "o daemon está encerrando"))?;
                    hosts.http_request(&id, (&policy, &sites), (&usage, names.as_ref()), params).await
                })
            }
            "server/info" | "server/request" | "server/post" | "server/tools" | "server/call" | "cli/run" | "process/start" | "process/status" | "process/stop" => {
                let (hosts, embedded) = (self.hosts.upgrade(), super::embedded::get(&self.plugin_id));
                // `server/info` só lê a configuração, e `process/*` cuida de um programa daqui: nada sai da máquina.
                let span = (method != "server/info" && !method.starts_with("process/")).then(|| self.usage.http());
                Box::pin(async move {
                    let embedded = embedded.ok_or_else(|| RpcError::new(rpc::REFUSED, "só um plugin que vem com o app pode pedir isso"))?;
                    let hosts = hosts.ok_or_else(|| RpcError::new(rpc::CLOSED, "o daemon está encerrando"))?;
                    let reply = hosts.local.request(embedded, &hosts.options.env, &method, params).await;
                    if let Some(span) = span {
                        use super::telemetry::{of_status, outcome};
                        let name = if method == "cli/run" { "cli" } else { "server" };
                        match &reply {
                            Ok(value) => {
                                let status = value["status"].as_u64().and_then(|s| u16::try_from(s).ok()).unwrap_or(0);
                                let outcome = if value["ok"] == false { UsageOutcome::Rejected } else { of_status(status, None, &Default::default()) };
                                span.finish(name, outcome, i64::from(status));
                            }
                            Err(e) => span.finish(name, outcome(e), 0),
                        }
                    }
                    reply
                })
            }
            "remotes/parse" => {
                // Só lê o texto: as regras dos provedores ligados dizem que repositório é cada endereço.
                let read = |url: &Value| url.as_str().and_then(av_core::providers::rules::parse_remote).map(|r| av_core::providers::remote_value(&r));
                let remotes: Vec<_> = params["urls"].as_array().into_iter().flatten().take(MAX_REMOTES).map(read).collect();
                Box::pin(async move { Ok(json!({ "remotes": remotes })) })
            }
            "https/get" => {
                let (limits, usage) = (self.limits.clone(), self.usage.clone());
                Box::pin(async move {
                    let url = params["url"].as_str().unwrap_or_default();
                    let host = reqwest::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned));
                    let host = host.filter(|h| limits.https_hosts.contains(h));
                    let span = usage.http();
                    let reply = tokio::time::timeout(Duration::from_secs(10), limits.get(url)).await.ok().flatten();
                    let status = reply.as_ref().and_then(|r| r["status"].as_u64()).and_then(|s| u16::try_from(s).ok());
                    let outcome = match (&host, status) {
                        (None, _) => UsageOutcome::Refused,
                        (_, None) => UsageOutcome::Network,
                        (_, Some(status)) => super::telemetry::of_status(status, None, &Default::default()),
                    };
                    span.finish(host.as_deref().unwrap_or_default(), outcome, i64::from(status.unwrap_or(0)));
                    reply.ok_or_else(|| RpcError::new(rpc::REFUSED, "destino indisponível ou não autorizado"))
                })
            }
            "project/read" => {
                let running = self.policy.clone();
                let hosts = self.hosts.upgrade();
                let id = self.plugin_id.clone();
                Box::pin(async move {
                    let denied = || RpcError::new(-32003, "arquivo indisponível");
                    let hosts = hosts.ok_or_else(denied)?;
                    tokio::task::spawn_blocking(move || {
                        let key = params["project_id"].as_str()?;
                        let path = params["path"].as_str()?;
                        let plugin = hosts.registry.approved_plugin(&hosts.manager, &id).ok()??;
                        if plugin.extensions != *running { return None; }
                        let policy = running.project(Some(key)).ok()??;
                        if !policy.read_files.iter().any(|f| f == path) { return None; }
                        let root = hosts.manager.project_path(key.parse().ok()?).ok()?;
                        super::extensions::read_file(&root, path).map(|text| json!({"text":text}))
                    }).await.ok().flatten().ok_or_else(denied)
                })
            }
            "api" | "triggers/fire" if self.in_hook.try_lock().is_err() => {
                Box::pin(async { Err(RpcError::new(rpc::REFUSED, "ponte indisponível durante o gancho")) })
            }
            "api" => {
                let target = self.hosts.upgrade().map(|h| (h.router.lock().unwrap().clone(), h.options.bridge, h.manager.clone()));
                let policy = self.policy.clone();
                let caller = self.caller.clone();
                Box::pin(async move {
                    let Some((Some(router), limits, manager)) = target else {
                        return Err(RpcError::new(rpc::CLOSED, "a API do daemon não está disponível"));
                    };
                    if policy.restricted() {
                        let request = params.clone();
                        if !tokio::task::spawn_blocking(move || policy.permits_bridge(&manager,&request)).await.unwrap_or(false) {
                            return Err(RpcError::new(rpc::REFUSED,"rota fora dos projetos autorizados"));
                        }
                    }
                    bridge::call(router, caller, params, limits).await
                })
            }
            "triggers/fire" => {
                let (event, hosts) = (self.event(params), self.hosts.upgrade());
                Box::pin(async move {
                    let event = event?;
                    let hosts = hosts.ok_or_else(|| RpcError::new(rpc::CLOSED, "o daemon está encerrando"))?;
                    let fires = tokio::task::spawn_blocking(move || hosts.manager.bot_plugin_event(&event))
                        .await
                        .map_err(|e| RpcError::new(rpc::INTERNAL, e.to_string()))?
                        .map_err(|e| RpcError::new(rpc::INTERNAL, e.to_string()))?;
                    crate::bots::log_fires(&fires);
                    // Só a contagem: que bots existem e o que abriram não é da conta do plugin.
                    Ok(json!({ "fired": fires.iter().filter(|f| f.outcome.is_ok()).count() }))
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

/// O arquivo de interface que um plugin indicou em `resources/read` (`file`): um caminho relativo, dentro da pasta dele mesmo
/// depois de resolver os links, e até [`super::panels::MAX_UI_BYTES`].
fn read_ui_file(plugin_dir: &Path, rel: &str) -> Result<String, (StatusCode, String)> {
    let rel_path = Path::new(rel);
    if rel.is_empty() || rel_path.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err((StatusCode::BAD_GATEWAY, "caminho de arquivo ui:// inválido".into()));
    }
    let base = std::fs::canonicalize(plugin_dir).map_err(|_| (StatusCode::BAD_GATEWAY, "pasta do plugin indisponível".into()))?;
    let target = std::fs::canonicalize(base.join(rel_path)).map_err(|_| (StatusCode::NOT_FOUND, "arquivo de UI não encontrado".into()))?;
    if !target.starts_with(&base) || !target.is_file() {
        return Err((StatusCode::FORBIDDEN, "arquivo de UI fora da pasta do plugin".into()));
    }
    let meta = std::fs::metadata(&target).map_err(|_| (StatusCode::BAD_GATEWAY, "não foi possível ler o arquivo de UI".into()))?;
    if meta.len() > super::panels::MAX_UI_BYTES as u64 {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "arquivo de UI passou do limite de 16 MiB".into()));
    }
    std::fs::read_to_string(&target).map_err(|_| (StatusCode::BAD_GATEWAY, "arquivo de UI não é UTF-8 válido".into()))
}

#[cfg(test)]
pub(crate) mod tests;
