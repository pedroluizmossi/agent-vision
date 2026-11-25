//! Ciclo de vida das tarefas: delega para a CLI, acompanha a saída,
//! persiste eventos e publica tudo no barramento.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use chrono::Utc;

use crate::model::{OpenWorktree, WaitReason, PruneReport, WorktreeReport, SearchResult, TaskTemplate, TemplateInput, UsageRow};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

use crate::cache::TtlCache;
use crate::estimate::{self, EstimateBasis, TaskEstimate};
use crate::adapters::{self, Orchestration, ParseState, Turn};
use crate::git::{self, GitError, TaskReview};
use crate::integrations::{self, Integrations, Remote, RepoStatus};
use crate::model::{
    AgentInfo, AgentKind, Autonomy, BusMessage, EventKind, Preset, PresetInput, Project, ProjectScope, Task, TaskCounts, TaskEvent,
    TaskFilter, TaskSpec, TaskStatus, TaskWorktree, WorktreeState,
};
use crate::store::{Store, StoreFilter};

/// Chave da configuração das integrações na tabela `settings`.
const INTEGRATIONS_KEY: &str = "integrations";

#[derive(Debug, thiserror::Error)]
pub enum ManagerError {
    #[error("tarefa não encontrada: {0}")]
    NotFound(Uuid),
    #[error("{0}")]
    Invalid(String),
    #[error("a tarefa {0} não está em execução")]
    NotRunning(Uuid),
    #[error("a tarefa {0} ainda está em execução")]
    Busy(Uuid),
    #[error("projeto não encontrado: {0}")]
    ProjectNotFound(Uuid),
    #[error("preset não encontrado: {0}")]
    PresetNotFound(Uuid),
    #[error("modelo de tarefa não encontrado: {0}")]
    TemplateNotFound(Uuid),
    #[error("{0}")]
    Conflict(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<GitError> for ManagerError {
    fn from(e: GitError) -> Self {
        match e {
            GitError::Invalid(m) => ManagerError::Invalid(m),
            GitError::Conflict(m) => ManagerError::Conflict(m),
            GitError::Other(e) => ManagerError::Internal(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, ManagerError>;

/// Quantas sessões com comunicação recente `comms_pending` resolve, das mais recentes.
const PENDING_SESSIONS: usize = 200;

/// Chave da tabela `settings` com os prompts favoritos.
const FAVORITES_KEY: &str = "favorite_prompts";
const LABEL_RULES_KEY: &str = "label_rules";
const MAX_LABEL_RULES: usize = 50;

#[derive(Clone)]
pub struct Manager {
    inner: Arc<Inner>,
}

struct Inner {
    store: Store,
    bus: broadcast::Sender<BusMessage>,
    running: Mutex<HashMap<Uuid, oneshot::Sender<()>>>,
    /// Tarefas na fila que o usuário mandou começar já, furando as esperas.
    forced: Mutex<std::collections::HashSet<Uuid>>,
    /// Hora do último evento de cada tarefa com a CLI aberta (para achar agent parado).
    activity: Mutex<HashMap<Uuid, chrono::DateTime<Utc>>>,
    force_wake: tokio::sync::Notify,
    /// Caminhos explícitos das CLIs (env `AV_CLAUDE_BIN` / `AV_CODEX_BIN` ou testes).
    binaries: HashMap<AgentKind, PathBuf>,
    /// Onde ficam as worktrees das tarefas.
    worktrees: PathBuf,
    /// Listar modelos abre a CLI (o Claude Code sobe inteiro); o catálogo muda pouco.
    models: TtlCache<AgentKind, Vec<crate::ModelInfo>>,
    /// `<cli> --version`: abrir a CLI demora e a versão muda raramente.
    versions: TtlCache<AgentKind, String>,
    /// Status de repositórios grandes demora; várias janelas pedem o mesmo projeto.
    git: TtlCache<Uuid, Option<crate::GitInfo>>,
    integrations: Arc<Integrations>,
    /// Só o estado remoto. O git local tem seu próprio cache e invalidação.
    github: TtlCache<(), Vec<RepoStatus>>,
    /// Endpoint MCP do daemon (sem o id da tarefa); vazio enquanto ninguém ligou a orquestração.
    orchestration: OnceLock<Orchestration>,
    limits: Limits,
    /// Vagas por projeto (ou pasta fora de projetos) quando `limits.max_running` existe.
    slots: Mutex<HashMap<String, Arc<tokio::sync::Semaphore>>>,
    /// Tarefas do usuário que este reinício interrompeu e que podem continuar pela sessão.
    interrupted: Mutex<Vec<Uuid>>,
    /// Mensagens do barramento que algum ouvinte perdeu por ficar para trás.
    bus_lagged: std::sync::atomic::AtomicU64,
    /// Linhas de log que nenhum parser reconheceu, por agent e origem, desde a subida.
    formats: crate::formats::FormatWatch,
    /// Últimos limites de uso de cada agent e conta (gravados em `settings`, chave `usage_limits`).
    usage_limits: Mutex<HashMap<crate::session_stats::LimitKey, crate::model::AgentLimits>>,
    /// `~/.codex` (ou `CODEX_HOME`), de onde vêm os limites do Codex. Vazio nos testes.
    codex_home: OnceLock<PathBuf>,
    /// Pastas de histórico das CLIs que o indexador de sessões lê. Vazio nos testes.
    session_homes: crate::sessions::SharedHomes,
    /// Pastas do Claude Code achadas sozinhas (a principal primeiro), para o modo automático.
    claude_detected: Mutex<Vec<PathBuf>>,
    /// Apelidos das contas do Claude Code, pelo nome da conta.
    claude_labels: Mutex<HashMap<String, String>>,
    /// Pasta onde o statusline do Claude Code deixa os limites de cada conta ([`crate::statusline`]).
    limits_dir: OnceLock<PathBuf>,
    /// Uma passada do indexador por vez.
    scan_lock: tokio::sync::Mutex<()>,
}

/// Chave em `settings` dos últimos limites de uso.
/// Janela do laço quente do indexador: sessões com o arquivo mexido nos últimos 10 min.
pub const HOT_SESSION_SECS: i64 = 10 * 60;

const USAGE_LIMITS_KEY: &str = "usage_limits";
/// Pastas das contas do Claude Code escolhidas nas Configurações ([`crate::model::ClaudeAccountsSetting`]).
const CLAUDE_ACCOUNTS_KEY: &str = "claude_accounts";
const MAX_CLAUDE_ACCOUNTS: usize = 20;

/// Apelidos de uma configuração de contas, pelo nome da conta.
fn claude_labels(setting: &crate::model::ClaudeAccountsSetting) -> HashMap<String, String> {
    setting
        .folders
        .iter()
        .filter_map(|f| Some((crate::sessions::claude_account(Path::new(&f.path)), f.label.clone()?)))
        .collect()
}
/// Chave em `settings` dos preços definidos pelo usuário, por modelo (`ModelPrice`).
const MODEL_PRICES_KEY: &str = "model_prices";

/// Mensagem enviada à CLI ao continuar sozinho uma tarefa interrompida (a mesma do app).
pub const RESUME_MESSAGE: &str = "A execução anterior foi interrompida (o orquestrador reiniciou). Continue de onde parou.";

/// Retrato de [`Manager::health`].
#[derive(Debug, Clone, serde::Serialize)]
pub struct Health {
    pub running: u64,
    pub queued: u64,
    /// Tarefas com um `Runner` vivo (rodando ou esperando vaga, horário ou dependência).
    pub processes: usize,
    /// Clientes ouvindo o barramento (WebSockets, webhook, esperas).
    pub subscribers: usize,
    /// Mensagens perdidas por ouvintes lentos desde a subida.
    pub bus_lagged: u64,
    pub db_bytes: Option<u64>,
    /// Linhas de log das CLIs que nenhum parser reconheceu, por agent e origem.
    pub formats: Vec<crate::formats::FormatStats>,
}

/// Estado local e remoto de um projeto cadastrado com remote do GitHub.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ProjectRepoStatus {
    pub project: Project,
    pub git: Option<crate::GitInfo>,
    pub github: RepoStatus,
}

/// Limites do gerenciador e validade do cache de estado do GitHub.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Limits {
    /// Níveis de subtarefa abaixo da tarefa do usuário (`AV_MAX_DEPTH`).
    pub max_depth: u32,
    /// Subtarefas rodando ao mesmo tempo (`AV_MAX_SUBTASKS`).
    pub max_active: usize,
    /// Custo somado, em dólares, a partir do qual não se delega mais (`AV_MAX_TREE_COST`).
    pub max_cost: Option<f64>,
    /// Tarefas do usuário rodando ao mesmo tempo por projeto (`AV_MAX_RUNNING`); as outras
    /// esperam na fila, na ordem de envio. `None`: sem limite.
    #[serde(default)]
    pub max_running: Option<usize>,
    /// Gasto somado das tarefas criadas nas últimas 24 h a partir do qual novos envios do usuário
    /// são recusados (`AV_MAX_DAILY_COST`, em dólares). `None`: sem teto.
    #[serde(default)]
    pub max_daily_cost: Option<f64>,
    /// Espera antes de cada tentativa automática, multiplicada pelo número da tentativa
    /// (`AV_RETRY_DELAY`, em segundos).
    pub retry_delay_secs: u64,
    /// Apaga sozinho, uma vez por dia, as tarefas encerradas há mais destes dias (`AV_PRUNE_DAYS`).
    pub prune_days: Option<u32>,
    /// Ao subir, continua sozinho as tarefas do usuário que o reinício interrompeu (`AV_RESUME_INTERRUPTED`).
    #[serde(default)]
    pub resume_interrupted: bool,
    /// Validade do estado remoto do GitHub (`AV_GITHUB_STATUS_SECS`, em segundos).
    pub github_status_secs: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_depth: 2,
            max_active: 4,
            max_cost: None,
            max_running: None,
            max_daily_cost: None,
            retry_delay_secs: 10,
            prune_days: None,
            resume_interrupted: false,
            github_status_secs: 180,
        }
    }
}

impl Limits {
    pub fn from_env() -> Self {
        fn var<T: std::str::FromStr>(name: &str) -> Option<T> {
            std::env::var(name).ok()?.trim().parse().ok()
        }
        let default = Self::default();
        Self {
            max_depth: var("AV_MAX_DEPTH").unwrap_or(default.max_depth),
            max_active: var("AV_MAX_SUBTASKS").unwrap_or(default.max_active),
            max_cost: var("AV_MAX_TREE_COST"),
            max_running: var::<usize>("AV_MAX_RUNNING").filter(|n| *n > 0),
            max_daily_cost: var::<f64>("AV_MAX_DAILY_COST").filter(|c| c.is_finite() && *c > 0.0),
            retry_delay_secs: var("AV_RETRY_DELAY").unwrap_or(default.retry_delay_secs),
            prune_days: var::<u32>("AV_PRUNE_DAYS").filter(|d| *d > 0),
            resume_interrupted: std::env::var("AV_RESUME_INTERRUPTED")
                .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")),
            github_status_secs: var("AV_GITHUB_STATUS_SECS").unwrap_or(default.github_status_secs),
        }
    }
}

/// Pedido de subtarefa feito por um agent. O que falta vem da tarefa que delega.
#[derive(Debug, Clone)]
pub struct Delegation {
    /// Nome ou id de um preset. Com ele, o que não for informado aqui vem do preset.
    pub preset: Option<String>,
    /// Obrigatório quando não há preset.
    pub agent: Option<AgentKind>,
    pub prompt: String,
    pub role: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Nunca passa da autonomia de quem delega.
    pub autonomy: Option<Autonomy>,
    /// `None`: isola numa worktree se a subtarefa puder escrever e a pasta for um repositório.
    pub isolated: Option<bool>,
}

const MODELS_TTL: Duration = Duration::from_secs(10 * 60);
const GIT_TTL: Duration = Duration::from_secs(5);

impl Manager {
    pub fn new(store: Store) -> anyhow::Result<Self> {
        Self::with_binaries(store, env_binaries())
    }

    /// As worktrees ficam em `AV_WORKTREES` ou numa pasta temporária; `open` usa a pasta do banco.
    pub fn with_binaries(
        store: Store,
        binaries: HashMap<AgentKind, PathBuf>,
    ) -> anyhow::Result<Self> {
        let worktrees = std::env::var_os("AV_WORKTREES")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("agent-vision-worktrees"));
        Self::build(store, binaries, worktrees, Limits::from_env(), Integrations::default())
    }

    /// Como [`Manager::with_binaries`], com limites explícitos em vez dos do ambiente.
    pub fn with_limits(
        store: Store,
        binaries: HashMap<AgentKind, PathBuf>,
        limits: Limits,
    ) -> anyhow::Result<Self> {
        let worktrees = std::env::temp_dir().join("agent-vision-worktrees");
        Self::build(store, binaries, worktrees, limits, Integrations::default())
    }

    /// Usa integrações explícitas, por exemplo com as CLIs substituídas nos testes.
    pub fn with_integrations(store: Store, limits: Limits, integrations: Integrations) -> anyhow::Result<Self> {
        let worktrees = std::env::temp_dir().join("agent-vision-worktrees");
        Self::build(store, env_binaries(), worktrees, limits, integrations)
    }

    fn build(
        store: Store,
        binaries: HashMap<AgentKind, PathBuf>,
        worktrees: PathBuf,
        limits: Limits,
        integrations: Integrations,
    ) -> anyhow::Result<Self> {
        // Processos de uma execução anterior do daemon morreram com ele.
        let mut interrupted = Vec::new();
        for mut task in store.tasks_with_status(TaskStatus::Running)?
            .into_iter()
            .chain(store.tasks_with_status(TaskStatus::Queued)?)
            // Agendadas que ainda não começaram voltam a esperar (`resume_scheduled`).
            .filter(|t| t.spec.start_at.is_none() || t.started_at.is_some())
        {
            task.status = TaskStatus::Failed;
            task.finished_at = Some(Utc::now());
            task.summary = Some("interrompida: o daemon foi reiniciado".into());
            task.interrupted = task.session_id.is_some();
            store.save_task(&task)?;
            if task.interrupted && task.parent_id.is_none() {
                interrupted.push(task.id);
            }
        }
        if store.mark_once("presets_seeded")? && store.list_presets()?.is_empty() {
            for preset in crate::presets::starter() {
                store.save_preset(&preset)?;
            }
        }
        let usage_limits = store
            .setting(USAGE_LIMITS_KEY)?
            .and_then(|data| serde_json::from_str::<Vec<crate::model::AgentLimits>>(&data).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|l| ((l.agent, l.account.clone()), l))
            .collect();
        let (bus, _) = broadcast::channel(4096);
        Ok(Self {
            inner: Arc::new(Inner {
                store,
                bus,
                running: Mutex::new(HashMap::new()),
                forced: Mutex::new(Default::default()),
                activity: Mutex::new(HashMap::new()),
                force_wake: tokio::sync::Notify::new(),
                binaries,
                worktrees,
                models: TtlCache::new(MODELS_TTL),
                versions: TtlCache::new(MODELS_TTL),
                git: TtlCache::new(GIT_TTL),
                integrations: Arc::new(integrations),
                github: TtlCache::new(Duration::from_secs(limits.github_status_secs)),
                orchestration: OnceLock::new(),
                limits,
                slots: Mutex::new(HashMap::new()),
                interrupted: Mutex::new(interrupted),
                bus_lagged: Default::default(),
                formats: Default::default(),
                usage_limits: Mutex::new(usage_limits),
                codex_home: OnceLock::new(),
                session_homes: Default::default(),
                claude_detected: Default::default(),
                claude_labels: Default::default(),
                limits_dir: OnceLock::new(),
                scan_lock: tokio::sync::Mutex::new(()),
            }),
        })
    }

    pub fn open(db_path: &Path) -> anyhow::Result<Self> {
        Self::open_with_limits(db_path, Limits::from_env())
    }

    /// Abre o banco com os limites da configuração do daemon.
    pub fn open_with_limits(db_path: &Path, limits: Limits) -> anyhow::Result<Self> {
        let worktrees = std::env::var_os("AV_WORKTREES").map(PathBuf::from).unwrap_or_else(|| {
            db_path.parent().unwrap_or(Path::new(".")).join("worktrees")
        });
        let manager = Self::build(Store::open(db_path)?, env_binaries(), worktrees, limits, Integrations::default())?;
        if let Some(homes) = crate::sessions::Homes::from_env() {
            manager.set_codex_home(homes.codex.clone());
            manager.set_session_homes(homes);
        }
        let limits_dir = std::env::var_os("AV_LIMITS_DIR")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| db_path.parent().unwrap_or(Path::new(".")).join("limits"));
        manager.set_limits_dir(limits_dir);
        Ok(manager)
    }

    /// Pastas de histórico das CLIs que o indexador de sessões lê.
    /// As pastas do Claude Code que vierem são as achadas sozinhas; a configuração do usuário
    /// (chave `claude_accounts`) decide se valem elas ou a lista dele.
    pub fn set_session_homes(&self, mut homes: crate::sessions::Homes) {
        *self.inner.claude_detected.lock().unwrap() = homes.claude.clone();
        let setting: crate::model::ClaudeAccountsSetting = self.load_setting(CLAUDE_ACCOUNTS_KEY).unwrap_or_default();
        homes.claude = self.claude_folders(&setting);
        *self.inner.claude_labels.lock().unwrap() = claude_labels(&setting);
        *self.inner.session_homes.write().unwrap() = Some(homes);
        // Limites do Claude gravados antes de existir conta: eram da conta principal.
        let Some(account) = self.default_account(AgentKind::ClaudeCode) else { return };
        let all: Vec<_> = {
            let mut map = self.inner.usage_limits.lock().unwrap();
            let Some(mut old) = map.remove(&(AgentKind::ClaudeCode, None)) else { return };
            old.account = Some(account.clone());
            map.entry((AgentKind::ClaudeCode, Some(account))).or_insert(old);
            map.values().cloned().collect()
        };
        if let Err(e) = self.save_setting(USAGE_LIMITS_KEY, &all) {
            tracing::warn!("falha ao gravar os limites de uso: {e:#}");
        }
    }

    /// Estado das pastas das CLIs, para o leitor de sessões do daemon seguir as mesmas.
    pub fn session_homes_handle(&self) -> crate::sessions::SharedHomes {
        self.inner.session_homes.clone()
    }

    fn homes(&self) -> Option<crate::sessions::Homes> {
        self.inner.session_homes.read().unwrap().clone()
    }

    /// Pastas do Claude Code de uma configuração: as achadas sozinhas, ou a principal mais as do usuário.
    fn claude_folders(&self, setting: &crate::model::ClaudeAccountsSetting) -> Vec<PathBuf> {
        let detected = self.inner.claude_detected.lock().unwrap().clone();
        if setting.automatic {
            return detected;
        }
        let Some(primary) = detected.first().cloned() else { return Vec::new() };
        crate::sessions::claude_homes(primary, setting.folders.iter().map(|f| PathBuf::from(&f.path)).collect())
    }

    /// Contas do Claude Code em uso, com apelido e de onde vieram (`GET /api/accounts/claude`).
    pub fn claude_accounts(&self) -> crate::model::ClaudeAccounts {
        let setting: crate::model::ClaudeAccountsSetting = self.load_setting(CLAUDE_ACCOUNTS_KEY).unwrap_or_default();
        let detected = self.inner.claude_detected.lock().unwrap().clone();
        let labels = self.inner.claude_labels.lock().unwrap().clone();
        let folders = self.homes().map(|h| h.claude).unwrap_or_default();
        let limits_dir = self.inner.limits_dir.get().cloned();
        let accounts = folders
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let name = crate::sessions::claude_account(path);
                let limits_at = limits_dir.as_deref().and_then(|dir| crate::statusline::last_reading(dir, &name));
                crate::model::ClaudeAccount {
                    label: labels.get(&name).cloned(),
                    name,
                    path: path.display().to_string(),
                    primary: i == 0,
                    detected: detected.contains(path),
                    has_sessions: path.join("projects").is_dir(),
                    statusline: match &limits_dir {
                        Some(dir) => crate::statusline::state(path, dir),
                        None => crate::statusline::StatuslineState::Other,
                    },
                    limits_at,
                }
            })
            .collect();
        crate::model::ClaudeAccounts { automatic: setting.automatic, accounts }
    }

    /// Troca as pastas das contas do Claude Code (e os apelidos). A principal sempre fica. As
    /// sessões e os limites das contas que saíram deixam de contar. Faz I/O de disco e no banco.
    pub fn set_claude_accounts(&self, input: crate::model::ClaudeAccountsSetting) -> Result<crate::model::ClaudeAccounts> {
        if input.folders.len() > MAX_CLAUDE_ACCOUNTS {
            return Err(ManagerError::Invalid(format!("no máximo {MAX_CLAUDE_ACCOUNTS} pastas")));
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut folders = Vec::with_capacity(input.folders.len());
        for folder in input.folders {
            let raw = folder.path.trim();
            let path = match (raw.strip_prefix("~/"), &home) {
                (Some(rest), Some(home)) => home.join(rest),
                _ => PathBuf::from(raw),
            };
            if !path.is_absolute() {
                return Err(ManagerError::Invalid(format!("informe o caminho completo da pasta: {raw}")));
            }
            if !path.is_dir() {
                return Err(ManagerError::Invalid(format!("a pasta não existe: {}", path.display())));
            }
            let label = folder.label.map(|l| l.trim().to_owned()).filter(|l| !l.is_empty());
            if label.as_ref().is_some_and(|l| l.chars().count() > 40) {
                return Err(ManagerError::Invalid("o apelido passa de 40 caracteres".into()));
            }
            folders.push(crate::model::ClaudeFolder { path: path.display().to_string(), label });
        }
        let setting = crate::model::ClaudeAccountsSetting { automatic: input.automatic, folders };
        let list = self.claude_folders(&setting);
        let mut names = std::collections::HashSet::new();
        for path in &list {
            let name = crate::sessions::claude_account(path);
            if !names.insert(name.clone()) {
                return Err(ManagerError::Invalid(format!("duas pastas dariam a mesma conta ({name}); renomeie uma delas")));
            }
        }
        self.save_setting(CLAUDE_ACCOUNTS_KEY, &setting)?;
        *self.inner.claude_labels.lock().unwrap() = claude_labels(&setting);
        if let Some(homes) = self.inner.session_homes.write().unwrap().as_mut() {
            homes.claude = list.clone();
        }
        self.inner.store.forget_claude_sessions_outside(&list)?;
        let removed: Vec<_> = {
            let mut map = self.inner.usage_limits.lock().unwrap();
            map.retain(|(agent, account), _| *agent != AgentKind::ClaudeCode || account.as_ref().is_none_or(|a| names.contains(a)));
            map.values().cloned().collect()
        };
        self.save_setting(USAGE_LIMITS_KEY, &removed)?;
        Ok(self.claude_accounts())
    }

    /// Põe (`on`) ou tira o repasse dos limites do plano no statusline de uma conta do Claude Code:
    /// escreve no `settings.json` da conta, que fica igual no resto (ver [`crate::statusline::install`]).
    /// É a única escrita do daemon nas pastas do Claude, e só a pedido do usuário.
    pub fn set_claude_statusline(&self, account: &str, on: bool) -> Result<crate::model::ClaudeAccounts> {
        let home = self.claude_home_for(account).ok_or_else(|| ManagerError::Invalid(format!("conta do Claude Code desconhecida: {account}")))?;
        let dir = self.inner.limits_dir.get().ok_or_else(|| ManagerError::Invalid("o daemon não tem pasta de limites".into()))?;
        if on {
            crate::statusline::install(&home, dir)
        } else {
            crate::statusline::remove(&home, dir)
        }
        .map_err(|e| ManagerError::Invalid(format!("não deu para mudar o statusline de {account}: {e:#}")))?;
        Ok(self.claude_accounts())
    }

    /// Pasta dos limites que o statusline do Claude Code grava (lida a cada passada do indexador).
    pub fn set_limits_dir(&self, dir: PathBuf) {
        let _ = self.inner.limits_dir.set(dir);
    }

    pub fn limits_dir(&self) -> Option<&Path> {
        self.inner.limits_dir.get().map(PathBuf::as_path)
    }

    /// Pastas do Claude Code que o indexador lê, uma por conta (a principal primeiro).
    pub fn claude_homes(&self) -> Vec<String> {
        self.homes().map(|h| h.claude.iter().map(|p| p.display().to_string()).collect()).unwrap_or_default()
    }

    /// Pasta de configuração de uma conta do Claude Code (só as que o daemon conhece).
    pub fn claude_home_for(&self, account: &str) -> Option<PathBuf> {
        let homes = self.homes()?;
        homes.claude.iter().find(|h| crate::sessions::claude_account(h) == account).cloned()
    }

    /// Conta que o daemon (e as tarefas) usa: no Claude Code, a primeira pasta de configuração
    /// ([`crate::sessions::Homes::claude`]); `None` nas outras CLIs.
    fn default_account(&self, agent: AgentKind) -> Option<String> {
        let homes = self.homes()?;
        (agent == AgentKind::ClaudeCode).then(|| homes.claude.first().map(|h| crate::sessions::claude_account(h))).flatten()
    }

    /// Lê o que as sessões locais dos projetos ganharam desde a última passada e atualiza os limites
    /// do plano com o que elas registraram. Passadas simultâneas esperam a que está rodando.
    pub async fn scan_sessions(&self) -> Result<crate::session_stats::ScanReport> {
        let Some(homes) = self.homes() else {
            return Ok(Default::default());
        };
        let _guard = self.inner.scan_lock.lock().await;
        let projects: Vec<String> = self.inner.store.list_projects()?.into_iter().map(|p| p.path).collect();
        let mgr = self.clone();
        let (report, readings, tallies) = tokio::task::spawn_blocking(move || {
            let store = &mgr.inner.store;
            let tasks = store.task_session_ids()?;
            let (report, mut readings, tallies) = crate::session_stats::scan(store, &homes, projects, &tasks)?;
            mgr.statusline_limits(&mut readings);
            anyhow::Ok((report, readings, tallies))
        })
        .await
        .map_err(anyhow::Error::from)??;
        self.finish_scan(&report, readings, tallies);
        Ok(report)
    }

    /// Passada curta do laço quente (`AV_SESSION_WATCH_SECS` no daemon): relê só as sessões já
    /// indexadas mexidas nos últimos [`HOT_SESSION_SECS`] (e as filhas delas) que mudaram desde a
    /// última leitura. Com uma passada rodando, não espera: devolve vazio e fica para a próxima volta.
    pub async fn scan_hot_sessions(&self) -> Result<crate::session_stats::ScanReport> {
        if self.homes().is_none() {
            return Ok(Default::default());
        }
        let Ok(_guard) = self.inner.scan_lock.try_lock() else {
            return Ok(Default::default());
        };
        let projects: Vec<String> = self.inner.store.list_projects()?.into_iter().map(|p| p.path).collect();
        let since = Utc::now().timestamp() - HOT_SESSION_SECS;
        let mgr = self.clone();
        let (report, readings, tallies) = tokio::task::spawn_blocking(move || {
            let store = &mgr.inner.store;
            let (report, mut readings, tallies) = crate::session_stats::scan_hot(store, &projects, since, || store.task_session_ids())?;
            mgr.statusline_limits(&mut readings);
            anyhow::Ok((report, readings, tallies))
        })
        .await
        .map_err(anyhow::Error::from)??;
        self.finish_scan(&report, readings, tallies);
        Ok(report)
    }

    /// Fim de uma passada do indexador: limites do plano, formatos lidos e o aviso das sessões que
    /// ganharam conteúdo (nada é publicado quando nada mudou).
    fn finish_scan(
        &self,
        report: &crate::session_stats::ScanReport,
        readings: HashMap<crate::session_stats::LimitKey, crate::session_stats::LimitReading>,
        tallies: HashMap<AgentKind, crate::formats::Tally>,
    ) {
        for ((agent, account), reading) in readings {
            self.merge_limits(agent, account, reading);
        }
        for (agent, tally) in tallies {
            self.note_formats(agent, crate::formats::FormatSource::Session, tally);
        }
        if !report.changed.is_empty() {
            self.publish(BusMessage::SessionsChanged(report.changed.clone()));
        }
    }

    /// Junta às leituras das sessões as do statusline ([`crate::statusline`]), ficando com a mais nova
    /// de cada conta. Faz I/O de disco: chame fora do runtime.
    fn statusline_limits(&self, readings: &mut HashMap<crate::session_stats::LimitKey, crate::session_stats::LimitReading>) {
        let Some(dir) = self.inner.limits_dir.get() else { return };
        for (key, reading) in crate::statusline::read(dir) {
            match readings.get_mut(&key) {
                // A sessão só grava a janela que bloqueou; o statusline traz todas.
                Some(old) if old.at > reading.at => {}
                _ => {
                    readings.insert(key, reading);
                }
            }
        }
    }

    /// Limites lidos numa sessão: só valem se forem mais novos que os guardados, e trocam só as
    /// janelas que trazem (o Claude grava na sessão só a janela que bloqueou).
    fn merge_limits(&self, agent: AgentKind, account: Option<String>, reading: crate::session_stats::LimitReading) {
        let merged = {
            let map = self.inner.usage_limits.lock().unwrap();
            let old = map.get(&(agent, account.clone()));
            if old.is_some_and(|old| old.updated_at >= reading.at) {
                return;
            }
            let mut limits: Vec<_> = old
                .map(|o| o.limits.iter().filter(|l| !reading.limits.iter().any(|n| n.window == l.window)).cloned().collect())
                .unwrap_or_default();
            limits.extend(reading.limits);
            crate::model::AgentLimits { agent, account, limits, plan: reading.plan.or_else(|| old.and_then(|o| o.plan.clone())), updated_at: reading.at }
        };
        self.store_limits(merged);
    }

    /// Sessões com o arquivo mexido nos últimos `minutes` minutos, com o último modelo, o começo e as
    /// últimas linhas da conversa (lidas do fim do arquivo, só nos projetos cadastrados). Faz I/O de
    /// disco: no daemon, chame por `blocking`.
    pub fn active_sessions(&self, minutes: u32) -> Result<Vec<crate::session_stats::ActiveSession>> {
        let since = Utc::now() - chrono::Duration::minutes(minutes.clamp(1, 24 * 60).into());
        let mut sessions = self.inner.store.recent_session_files(since.timestamp())?;
        let projects: Vec<String> = self.projects()?.into_iter().map(|p| p.path).collect();
        let owners = self.inner.store.session_task_ids()?;
        for session in &mut sessions {
            session.task_id = owners.get(&session.id).cloned();
            let Some(path) = session.path.as_deref() else { continue };
            if session.started_at.is_none() {
                session.started_at = crate::sessions::first_timestamp(std::path::Path::new(path), session.cwd.as_deref(), &projects);
            }
            session.recent = crate::sessions::recent_lines(
                std::path::Path::new(path),
                session.agent,
                &session.id,
                session.cwd.as_deref(),
                &projects,
            );
        }
        Ok(sessions)
    }

    /// Tarefa do av dona de cada sessão local (a sessão da tarefa e as descendentes dela).
    pub fn session_task_ids(&self) -> Result<std::collections::HashMap<String, String>> {
        Ok(self.inner.store.session_task_ids()?)
    }

    /// Sessão indexada pelo daemon, inclusive as filhas (subagentes, teammates, workers), que a lista de
    /// sessões não mostra.
    pub fn indexed_session(&self, agent: AgentKind, id: &str) -> Result<Option<crate::store::IndexedSession>> {
        Ok(self.inner.store.indexed_session(agent, id)?)
    }

    /// Comunicação de uma sessão local: quem a criou, os subagentes dela e as mensagens trocadas.
    pub fn session_comms(&self, agent: AgentKind, id: &str) -> Result<crate::comms::CommsView> {
        Ok(crate::comms::session_view(&self.inner.store, agent, id)?)
    }

    /// Comunicação de uma tarefa do av: a tarefa que a delegou e as subtarefas.
    pub fn task_comms(&self, id: Uuid) -> Result<crate::comms::CommsView> {
        let task = self.get_task(id)?;
        let tree = self.inner.store.tree(task.root())?;
        Ok(crate::comms::task_view(&task, &tree))
    }

    /// Árvore inteira de um nó (da raiz para baixo), com o título das sessões nos nós.
    pub fn comms_tree(&self, node: &crate::comms::NodeRef) -> Result<crate::comms::CommsTree> {
        use crate::comms::NodeRef;
        match node {
            NodeRef::Task { id } => {
                let tree = self.tree(*id)?;
                crate::comms::task_tree(&tree).ok_or(ManagerError::NotFound(*id))
            }
            NodeRef::Session { agent, id } => {
                let mut tree = crate::comms::session_tree(&self.inner.store, *agent, id)?;
                for n in tree.nodes.iter_mut().filter(|n| n.label.is_none()) {
                    if let NodeRef::Session { agent, id } = &n.node {
                        n.label = self.inner.store.session_label(*agent, id)?.and_then(|(title, _)| title);
                    }
                }
                Ok(tree)
            }
        }
    }

    /// Mensagens dos últimos `days` dias que falharam, não chegaram ou chegaram e não foram lidas, da
    /// mais nova à mais velha. Cada sessão com comunicação no período é resolvida uma vez (a ligação
    /// sem chave, por texto e horário, só a resolução sabe), e o destinatário vem como nó quando é
    /// conhecido.
    pub fn comms_pending(&self, days: u32) -> Result<Vec<crate::comms::AgentMessage>> {
        use crate::comms::MessageStatus;
        let since = Utc::now() - chrono::Duration::days(days.clamp(1, 365).into());
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for (agent, session) in self.inner.store.comms_sessions_since(since, PENDING_SESSIONS)? {
            for m in crate::comms::session_view(&self.inner.store, agent, &session)?.messages {
                let at = m.sent_at.or(m.delivered_at);
                if m.status != MessageStatus::Read && at.is_some_and(|at| at >= since) && seen.insert(m.id.clone()) {
                    out.push(m);
                }
            }
        }
        out.sort_by_key(|m| std::cmp::Reverse(m.sent_at.or(m.delivered_at)));
        Ok(out)
    }

    /// Custo de um uso das sessões: (gasto, gasto estimado, equivalente em API), pela mesma regra das
    /// tarefas ([`crate::cost::usage_cost`]). As sessões não guardam custo: ele é calculado a cada
    /// consulta com o preço atual. `prices` guarda o preço de cada modelo durante uma consulta.
    #[allow(clippy::too_many_arguments)]
    async fn session_cost(
        &self,
        prices: &mut HashMap<(AgentKind, String), Option<crate::model::ModelPrice>>,
        agent: AgentKind,
        model: &str,
        tokens: &crate::model::TokenUsage,
        cost: f64,
        has_cost: bool,
        plan: Option<&str>,
    ) -> (Option<f64>, bool, Option<f64>) {
        let reported_usd = has_cost.then_some(cost);
        let price = match reported_usd {
            Some(_) => None,
            None => {
                let key = (agent, model.to_owned());
                match prices.get(&key) {
                    Some(price) => *price,
                    None => {
                        let price = if model.is_empty() { None } else { self.model_price(agent, model).await };
                        prices.insert(key, price);
                        price
                    }
                }
            }
        };
        let subscription = self.subscription(agent, plan);
        let cost = crate::cost::usage_cost(&crate::cost::UsageInput { agent, model, tokens, reported_usd, subscription, price });
        (cost.spent, cost.estimated, cost.api_equivalent)
    }

    /// A conta do `agent` é um plano por assinatura: o Codex grava o plano (`plan`) na sessão; o Claude
    /// Code não grava, e o plano se reconhece por ter limites de plano registrados. O Oh My Pi não
    /// informa o plano, mas o custo dele é sempre o preço de lista (ver [`crate::cost`]).
    fn subscription(&self, agent: AgentKind, plan: Option<&str>) -> bool {
        plan.is_some()
            || (agent == AgentKind::ClaudeCode && self.inner.usage_limits.lock().unwrap().keys().any(|(a, _)| *a == AgentKind::ClaudeCode))
    }

    /// Uso das sessões locais no mesmo formato do das tarefas (`source: session`).
    pub async fn session_usage(&self, days: u32, tz_offset_minutes: i32) -> Result<Vec<UsageRow>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        let since = usage_since(days, tz);
        let rows = self.inner.store.session_usage(since, tz)?;
        let mut prices = HashMap::new();
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let (spent, estimated, api) = self.session_cost(&mut prices, row.agent, &row.model, &row.tokens, row.cost, row.has_cost, row.plan.as_deref()).await;
            out.push(UsageRow {
                day: row.day,
                agent: row.agent,
                model: Some(row.model).filter(|m| !m.is_empty()),
                cwd: row.cwd,
                tasks: row.sessions,
                failed: 0,
                cost_usd: spent.unwrap_or(0.0),
                duration_s: row.duration_s,
                tokens_in: row.tokens.input,
                tokens_out: row.tokens.output,
                api_equivalent_usd: api.unwrap_or(0.0),
                estimated_usd: if estimated { spent.unwrap_or(0.0) } else { 0.0 },
                source: crate::model::UsageSource::Session,
            });
        }
        Ok(out)
    }

    /// Estatísticas das sessões já indexadas; `only` restringe a uma.
    pub async fn session_stats(&self, only: Option<(AgentKind, &str)>) -> Result<Vec<crate::session_stats::SessionStats>> {
        let rows = self.inner.store.session_stat_rows(only)?;
        let mut prices = HashMap::new();
        type Entry = (crate::session_stats::SessionStats, Vec<(String, u64)>);
        let mut by_session: HashMap<(AgentKind, String), Entry> = HashMap::new();
        for row in rows {
            let (spent, estimated, api) = self.session_cost(&mut prices, row.agent, &row.model, &row.tokens, row.cost, row.has_cost, row.plan.as_deref()).await;
            let (stats, models) = by_session.entry((row.agent, row.id.clone())).or_insert_with(|| {
                (
                    crate::session_stats::SessionStats {
                        agent: row.agent,
                        id: row.id.clone(),
                        models: Vec::new(),
                        tokens: Default::default(),
                        cost_usd: None,
                        cost_estimated: false,
                        api_equivalent_usd: None,
                        plan: row.plan.clone(),
                        messages: 0,
                        tool_calls: 0,
                        tool_errors: 0,
                        first_at: None,
                        last_at: None,
                    },
                    Vec::new(),
                )
            });
            stats.tokens = stats.tokens + row.tokens;
            if let Some(usd) = spent {
                stats.cost_usd = Some(stats.cost_usd.unwrap_or(0.0) + usd);
                stats.cost_estimated |= estimated;
            }
            if let Some(usd) = api {
                stats.api_equivalent_usd = Some(stats.api_equivalent_usd.unwrap_or(0.0) + usd);
            }
            stats.messages += row.messages;
            stats.tool_calls += row.tool_calls;
            stats.tool_errors += row.tool_errors;
            stats.first_at = match (stats.first_at, row.first_at) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) };
            stats.last_at = match (stats.last_at, row.last_at) { (Some(a), Some(b)) => Some(a.max(b)), (a, b) => a.or(b) };
            if !row.model.is_empty() {
                models.push((row.model, row.tokens.input + row.tokens.output));
            }
        }
        let mut list: Vec<_> = by_session
            .into_values()
            .map(|(mut stats, mut models)| {
                models.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                stats.models = models.into_iter().map(|(m, _)| m).collect();
                stats
            })
            .collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.last_at));
        Ok(list)
    }

    /// Pasta do Codex de onde ler os limites de uso das sessões das tarefas.
    pub fn set_codex_home(&self, dir: PathBuf) {
        let _ = self.inner.codex_home.set(dir);
    }

    /// Últimos limites de uso informados por cada agent e conta. Em cada agent, a conta que o daemon
    /// usa vem primeiro (é a das tarefas, a que o aviso do Delegar olha) e as outras pelo nome.
    pub fn usage_limits(&self) -> Vec<crate::model::AgentLimits> {
        let mut list: Vec<_> = self.inner.usage_limits.lock().unwrap().values().cloned().collect();
        let claude = self.default_account(AgentKind::ClaudeCode);
        list.sort_by(|a, b| {
            let other = |l: &crate::model::AgentLimits| l.agent == AgentKind::ClaudeCode && l.account.is_some() && l.account != claude;
            (a.agent.as_str(), other(a), &a.account).cmp(&(b.agent.as_str(), other(b), &b.account))
        });
        list
    }

    /// Guarda os limites que um agent acabou de informar e avisa os clientes.
    fn record_limits(&self, agent: AgentKind, account: Option<String>, limits: Vec<crate::model::UsageLimit>, plan: Option<String>) {
        if limits.is_empty() {
            return;
        }
        let account = account.or_else(|| self.default_account(agent));
        self.store_limits(crate::model::AgentLimits { agent, account, limits, plan, updated_at: Utc::now() });
    }

    fn store_limits(&self, entry: crate::model::AgentLimits) {
        let key = (entry.agent, entry.account.clone());
        let all: Vec<_> = {
            let mut map = self.inner.usage_limits.lock().unwrap();
            if map.get(&key).is_some_and(|old| old.limits == entry.limits && old.plan == entry.plan) {
                // Igual ao último: só a hora muda; não vale uma gravação a cada turno.
                map.insert(key, entry);
                return;
            }
            map.insert(key, entry.clone());
            map.values().cloned().collect()
        };
        if let Err(e) = self.save_setting(USAGE_LIMITS_KEY, &all) {
            tracing::warn!("falha ao gravar os limites de uso: {e:#}");
        }
        self.publish(BusMessage::LimitsUpdated(entry));
    }

    /// Preço por milhão de tokens de um modelo: o que o usuário definiu (chave `model_prices` em
    /// `settings`), o catálogo do Oh My Pi e, para o Codex, a tabela embutida da OpenAI.
    pub async fn model_price(&self, agent: AgentKind, model: &str) -> Option<crate::model::ModelPrice> {
        let custom: HashMap<String, crate::model::ModelPrice> = self.load_setting(MODEL_PRICES_KEY).unwrap_or_default();
        if let Some(price) = custom.get(model) {
            return Some(*price);
        }
        let omp = self.models(AgentKind::Omp, false).await.ok();
        match agent {
            AgentKind::Codex => omp
                .and_then(|omp| crate::catalog::codex_price_in(&omp, model))
                .or_else(|| crate::catalog::builtin_openai_price(model)),
            AgentKind::ClaudeCode => omp.and_then(|omp| crate::catalog::claude_price_in(&omp, model)),
            // O Oh My Pi grava o custo; não precisa de preço.
            AgentKind::Omp => None,
        }
    }

    /// Limites, plano e modelo da sessão `thread_id` do Codex. Procura nas pastas de hoje e de ontem
    /// e, numa sessão retomada, nas do dia em que ela começou (`started`), onde o Codex continua gravando.
    fn codex_turn(&self, thread_id: &str, started: chrono::DateTime<Utc>) -> Option<crate::sessions::CodexTurn> {
        let home = self.inner.codex_home.get()?;
        let now = chrono::Local::now();
        let started = started.with_timezone(&chrono::Local);
        let mut days: Vec<String> = Vec::new();
        for d in [now, now - chrono::Duration::days(1), started, started - chrono::Duration::days(1)] {
            let day = d.format("%Y/%m/%d").to_string();
            if !days.contains(&day) {
                days.push(day);
            }
        }
        crate::sessions::codex_turn(home, thread_id, &days)
    }

    /// Liga as ferramentas de orquestração: daqui em diante as tarefas que podem escrever
    /// recebem o endpoint MCP `<url>/<id da tarefa>`. Vale a primeira chamada.
    pub fn enable_orchestration(&self, url: &str) {
        // O Oh My Pi não aceita servidor MCP por execução; ele carrega uma extensão equivalente.
        let path = self.inner.worktrees.with_file_name("agent-vision-omp.ts");
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, crate::orchestration::omp_extension_source()));
        if let Err(e) = &written {
            tracing::warn!("sem orquestração no Oh My Pi: falha ao gravar {}: {e}", path.display());
        }
        let _ = self.inner.orchestration.set(Orchestration {
            url: url.trim_end_matches('/').to_owned(),
            omp_extension: written.is_ok().then_some(path),
        });
    }

    pub fn limits(&self) -> Limits {
        self.inner.limits
    }

    /// Onde ficam as worktrees das tarefas isoladas.
    pub fn worktrees_dir(&self) -> &Path {
        &self.inner.worktrees
    }

    /// Endpoint MCP de orquestração (sem o id da tarefa), se estiver ligado.
    pub fn orchestration_url(&self) -> Option<&str> {
        self.inner.orchestration.get().map(|o| o.url.as_str())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<BusMessage> {
        self.inner.bus.subscribe()
    }

    pub fn agents(&self) -> Vec<AgentInfo> {
        AgentKind::ALL
            .iter()
            .map(|&kind| {
                let path = self.resolve_binary(kind);
                AgentInfo {
                    kind,
                    label: kind.label().into(),
                    binary: kind.binary().into(),
                    available: path.is_some(),
                    path: path.map(|p| p.display().to_string()),
                    accounts: match (kind, self.homes()) {
                        (AgentKind::ClaudeCode, Some(homes)) => {
                            let labels = self.inner.claude_labels.lock().unwrap();
                            homes
                                .claude
                                .iter()
                                .map(|h| {
                                    let name = crate::sessions::claude_account(h);
                                    crate::model::AccountInfo { label: labels.get(&name).cloned(), name }
                                })
                                .collect()
                        }
                        _ => Vec::new(),
                    },
                }
            })
            .collect()
    }

    /// Catálogo de modelos da CLI, guardado por alguns minutos. `refresh` força uma nova consulta.
    pub async fn models(&self, kind: AgentKind, refresh: bool) -> Result<Vec<crate::ModelInfo>> {
        let program = self.program_for(kind)?;
        self.inner
            .models
            .get(kind, refresh, || async {
                crate::catalog::models(kind, &program).await.map_err(ManagerError::Internal)
            })
            .await
    }

    /// Versão que a CLI informa em `--version` (primeira linha), para diagnosticar falhas.
    pub async fn agent_version(&self, kind: AgentKind, refresh: bool) -> Result<String> {
        let program = self.program_for(kind)?;
        self.inner
            .versions
            .get(kind, refresh, || async {
                let mut cmd = Command::new(&program);
                cmd.arg("--version")
                    .stdin(Stdio::null())
                    .kill_on_drop(true)
                    .env_remove("CLAUDECODE")
                    .env_remove("CLAUDE_CODE_ENTRYPOINT");
                let output = tokio::time::timeout(Duration::from_secs(15), cmd.output())
                    .await
                    .map_err(|_| ManagerError::Invalid(format!("`{} --version` não respondeu em 15 s", kind.binary())))?
                    .map_err(|e| ManagerError::Invalid(format!("não deu para rodar `{}`: {e}", kind.binary())))?;
                let text = if output.stdout.is_empty() { &output.stderr } else { &output.stdout };
                let line = String::from_utf8_lossy(text).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_owned();
                if !output.status.success() || line.is_empty() {
                    return Err(ManagerError::Invalid(format!(
                        "`{} --version` falhou ({}): {line}",
                        kind.binary(),
                        output.status
                    )));
                }
                Ok(line)
            })
            .await
    }

    /// Catálogo já consultado, sem abrir a CLI; vazio se ninguém pediu ainda.
    pub fn cached_models(&self, kind: AgentKind) -> Vec<crate::ModelInfo> {
        self.inner.models.peek(&kind).unwrap_or_default()
    }

    /// Mais recentes primeiro. `before` é o id da última tarefa da página anterior.
    pub fn list_tasks(&self, limit: usize, before: Option<Uuid>, filter: &TaskFilter) -> Result<Vec<Task>> {
        let filter = self.store_filter(filter)?;
        let cursor = before.map(|id| self.get_task(id)).transpose()?;
        Ok(self.inner.store.list_tasks(limit, cursor.as_ref(), &filter)?)
    }

    /// Arquivos do projeto para referenciar no prompt (`@arquivo`): caminhos relativos à pasta.
    pub async fn project_file_index(&self, id: Uuid) -> Result<(Vec<String>, bool)> {
        let project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ManagerError::ProjectNotFound(id))?;
        let path = PathBuf::from(project.path);
        tokio::task::spawn_blocking(move || git::file_index(&path))
            .await
            .map_err(anyhow::Error::from)?
            .map_err(ManagerError::Internal)
    }

    /// Busca de texto em tarefas e conversas; com `project`, só as tarefas daquela pasta.
    pub fn search(&self, text: &str, limit: usize, project: Option<Uuid>) -> Result<Vec<SearchResult>> {
        let limit = limit.clamp(1, 200);
        let Some(project) = project else {
            return Ok(self.inner.store.search(text, limit)?);
        };
        let project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == project)
            .ok_or(ManagerError::ProjectNotFound(project))?;
        let root = project.path.trim_end_matches('/');
        let prefix = format!("{root}/");
        Ok(self
            .inner
            .store
            .search(text, 200)?
            .into_iter()
            .filter(|r| r.task.spec.cwd == root || r.task.spec.cwd.starts_with(&prefix))
            .take(limit)
            .collect())
    }

    /// Commits recentes do projeto, cada um com a tarefa que o gerou (merge de worktree), se houver.
    /// `None` fora de um repositório git.
    pub async fn project_commits(&self, id: Uuid, limit: usize) -> Result<Option<Vec<crate::model::ProjectCommit>>> {
        let project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ManagerError::ProjectNotFound(id))?;
        let path = PathBuf::from(project.path);
        let commits = tokio::task::spawn_blocking(move || git::recent_commits(&path, limit))
            .await
            .map_err(anyhow::Error::from)??;
        let Some(commits) = commits else { return Ok(None) };
        let ids: Vec<String> = commits.iter().map(|c| c.id.clone()).collect();
        let tasks = self.inner.store.tasks_by_merge_commit(&ids)?;
        Ok(Some(
            commits
                .into_iter()
                .map(|commit| {
                    let task = tasks.iter().find(|t| t.worktree.as_ref().and_then(|w| w.commit.as_deref()) == Some(&commit.id)).cloned();
                    crate::model::ProjectCommit { commit, task }
                })
                .collect(),
        ))
    }

    /// Ferramentas mais chamadas por agent nos últimos `days` dias.
    /// Ferramentas mais chamadas por agent nos últimos `days` dias, nas tarefas e/ou nas sessões locais.
    /// Com as duas origens, soma por (agent, ferramenta); `tasks` passa a contar tarefas e sessões.
    pub fn tool_usage(&self, days: u32, tasks: bool, sessions: bool) -> Result<Vec<crate::model::ToolUsage>> {
        let since = Utc::now() - chrono::Duration::days(i64::from(days.clamp(1, 366)));
        let mut rows = Vec::new();
        if tasks {
            rows.extend(self.inner.store.tool_usage(since, 200)?);
        }
        if sessions {
            rows.extend(self.inner.store.session_tool_usage(since, 200)?);
        }
        let mut sum: HashMap<(AgentKind, String), crate::model::ToolUsage> = HashMap::new();
        for row in rows {
            let entry = sum.entry((row.agent, row.tool.clone())).or_insert(crate::model::ToolUsage { calls: 0, tasks: 0, ..row.clone() });
            entry.calls += row.calls;
            entry.tasks += row.tasks;
        }
        let mut out: Vec<_> = sum.into_values().collect();
        out.sort_by(|a, b| b.calls.cmp(&a.calls).then_with(|| a.tool.cmp(&b.tool)));
        out.truncate(200);
        Ok(out)
    }

    /// O projeto mais específico que contém a pasta.
    fn project_for(&self, cwd: &str) -> Result<Option<Project>> {
        Ok(self
            .projects()?
            .into_iter()
            .filter(|p| {
                let root = p.path.trim_end_matches('/');
                cwd == root || cwd.starts_with(&format!("{root}/"))
            })
            .max_by_key(|p| p.path.len()))
    }

    /// Tarefas, falhas e custo por preset nos últimos `days` dias (só tarefas enviadas com preset).
    pub fn preset_usage(&self, days: u32) -> Result<Vec<crate::model::PresetUsage>> {
        let since = Utc::now() - chrono::Duration::days(i64::from(days.clamp(1, 366)));
        Ok(self.inner.store.preset_usage(since)?)
    }

    /// Consumo (gasto mais equivalente em API) das últimas 24 h dentro da pasta do projeto.
    pub fn project_spent_last_day(&self, project: &Project) -> Result<f64> {
        Ok(self.inner.store.cost_since_in(Utc::now() - chrono::Duration::hours(24), &project.path)?)
    }

    /// Consumo (gasto mais equivalente em API) das tarefas criadas nas últimas 24 horas.
    pub fn spent_last_day(&self) -> Result<f64> {
        Ok(self.inner.store.cost_since(Utc::now() - chrono::Duration::hours(24))?)
    }

    /// Uso dos últimos `days` dias (contando hoje) no fuso do cliente.
    pub fn usage(&self, days: u32, tz_offset_minutes: i32) -> Result<Vec<UsageRow>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        Ok(self.inner.store.usage(usage_since(days, tz), tz)?)
    }

    /// Atividade por dia da semana e hora local nos últimos `days` dias, das tarefas e/ou das sessões.
    pub fn hour_activity(&self, days: u32, tz_offset_minutes: i32, tasks: bool, sessions: bool) -> Result<Vec<crate::model::HourActivity>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        let since = usage_since(days, tz);
        let mut sum: std::collections::BTreeMap<(u8, u8), u64> = Default::default();
        let mut rows = Vec::new();
        if tasks {
            rows.extend(self.inner.store.task_hours(since, tz)?);
        }
        if sessions {
            rows.extend(self.inner.store.session_hours(since, tz)?);
        }
        for row in rows {
            *sum.entry((row.weekday, row.hour)).or_default() += row.count;
        }
        Ok(sum.into_iter().map(|((weekday, hour), count)| crate::model::HourActivity { weekday, hour, count }).collect())
    }

    /// As `limit` tarefas mais caras dos últimos `days` dias (no fuso do cliente).
    pub fn costliest_tasks(&self, days: u32, tz_offset_minutes: i32, limit: usize) -> Result<Vec<Task>> {
        let tz = tz_offset_minutes.clamp(-14 * 60, 14 * 60);
        Ok(self.inner.store.costliest_tasks(usage_since(days, tz), limit.clamp(1, 50))?)
    }

    /// Contagem por status; `status` e `review` do filtro não se aplicam.
    pub fn task_counts(&self, filter: &TaskFilter) -> Result<TaskCounts> {
        let filter = self.store_filter(filter)?;
        Ok(self.inner.store.task_counts(&filter)?)
    }

    /// Os últimos `n` eventos da tarefa, para mostrar o que ela está fazendo agora.
    pub fn tail_events(&self, id: Uuid, n: usize) -> Result<Vec<TaskEvent>> {
        self.get_task(id)?;
        Ok(self.inner.store.tail_events(id, n)?)
    }

    /// Traduz o projeto do filtro em pastas, do mesmo jeito que o app atribui uma tarefa
    /// ao projeto mais específico que contém o `cwd`.
    fn store_filter(&self, filter: &TaskFilter) -> Result<StoreFilter> {
        let (within, exclude) = match filter.project {
            None => (None, Vec::new()),
            Some(scope) => {
                let projects = self.projects()?;
                match scope {
                    ProjectScope::Outside => (None, projects.into_iter().map(|p| p.path).collect()),
                    ProjectScope::Project(id) => {
                        let root = projects
                            .iter()
                            .find(|p| p.id == id)
                            .ok_or(ManagerError::ProjectNotFound(id))?
                            .path
                            .clone();
                        let nested = projects
                            .into_iter()
                            .map(|p| p.path)
                            .filter(|path| path != &root && Path::new(path).starts_with(&root))
                            .collect();
                        (Some(root), nested)
                    }
                }
            }
        };
        Ok(StoreFilter {
            within,
            exclude,
            agent: filter.agent,
            status: filter.status,
            review: filter.review,
            text: filter.text.clone(),
            since: filter.since,
            label: filter
                .label
                .as_deref()
                .map(crate::model::normalize_label)
                .transpose()
                .map_err(ManagerError::Invalid)?
                .flatten(),
            chat: filter.chat,
            roots: filter.roots,
        })
    }

    /// Etiquetas em uso e quantas tarefas têm cada uma.
    pub fn labels(&self) -> Result<Vec<crate::model::LabelCount>> {
        Ok(self.inner.store.labels()?)
    }

    /// Apaga uma tarefa parada, as subtarefas dela e todo o histórico.
    pub fn delete_task(&self, id: Uuid) -> Result<()> {
        let task = self.get_task(id)?;
        let mut doomed = self.descendants(&task)?;
        doomed.push(task);
        {
            let running = self.inner.running.lock().unwrap();
            if let Some(busy) = doomed.iter().find(|t| !t.status.is_terminal() || running.contains_key(&t.id)) {
                return Err(ManagerError::Busy(busy.id));
            }
        }
        for task in doomed {
            // O que não foi mesclado vai embora junto com a tarefa.
            if let Some(wt) = task.worktree.as_ref().filter(|w| w.state == WorktreeState::Active) {
                git::remove_worktree(wt)?;
            }
            if !self.inner.store.delete_task(task.id)? && task.id == id {
                return Err(ManagerError::NotFound(id));
            }
            self.publish(BusMessage::TaskDeleted(task.id));
        }
        Ok(())
    }

    /// Apaga as tarefas do usuário encerradas há mais de `days` dias, com subtarefas, eventos e
    /// worktrees. Com `dry_run`, só conta.
    pub fn prune(&self, days: u32, include_review: bool, dry_run: bool) -> Result<PruneReport> {
        if days == 0 {
            return Err(ManagerError::Invalid("informe pelo menos 1 dia".into()));
        }
        let before = Utc::now() - chrono::Duration::days(i64::from(days));
        let mut report = PruneReport { dry_run, ..PruneReport::default() };
        for task in self.inner.store.prune_candidates(before, include_review)? {
            let below = self.descendants(&task)?;
            if dry_run {
                report.tasks += 1;
                report.subtasks += below.len();
                continue;
            }
            match self.delete_task(task.id) {
                Ok(()) => {
                    report.tasks += 1;
                    report.subtasks += below.len();
                }
                Err(ManagerError::Busy(_)) => report.skipped += 1,
                Err(e) => return Err(e),
            }
        }
        Ok(report)
    }

    /// Worktrees abertas (com tamanho) e pastas órfãs na pasta de worktrees do daemon.
    pub async fn worktree_report(&self) -> Result<WorktreeReport> {
        let tasks = self.inner.store.tasks_with_open_worktree()?;
        let root = self.inner.worktrees.clone();
        let report = tokio::task::spawn_blocking(move || {
            let used: std::collections::HashSet<PathBuf> =
                tasks.iter().filter_map(|t| t.worktree.as_ref()).map(|w| PathBuf::from(&w.path)).collect();
            let open = tasks
                .into_iter()
                .map(|task| {
                    let path = task.worktree.as_ref().map(|w| PathBuf::from(&w.path));
                    let (size_bytes, size_partial) = match path.filter(|p| p.is_dir()) {
                        Some(p) => {
                            let (size, partial) = dir_size(&p, 200_000);
                            (Some(size), partial)
                        }
                        None => (None, false),
                    };
                    OpenWorktree { task, size_bytes, size_partial }
                })
                .collect();
            let mut orphans: Vec<String> = std::fs::read_dir(&root)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("av-")))
                .filter(|p| !used.contains(p))
                .map(|p| p.display().to_string())
                .collect();
            orphans.sort();
            WorktreeReport { open, orphans }
        })
        .await
        .map_err(anyhow::Error::from)?;
        Ok(report)
    }

    /// Agenda a próxima ocorrência de uma tarefa que repete todo dia.
    fn schedule_next(&self, task: &Task) {
        let mut spec = task.spec.clone();
        let Some(mut at) = spec.start_at else { return };
        let now = Utc::now();
        while at <= now {
            at += chrono::Duration::days(1);
        }
        spec.start_at = Some(at);
        if let Err(e) = self.submit_inner(spec, None, None, None) {
            tracing::warn!(task = %task.id, "não deu para agendar a próxima repetição: {e}");
        }
    }

    /// Com `AV_RESUME_INTERRUPTED`, continua pela sessão da CLI as tarefas do usuário que o
    /// reinício interrompeu (as subtarefas ficam a cargo de quem as delegou). Vale uma vez.
    pub fn resume_interrupted(&self) -> usize {
        if !self.inner.limits.resume_interrupted {
            return 0;
        }
        let ids = std::mem::take(&mut *self.inner.interrupted.lock().unwrap());
        let mut resumed = 0;
        for id in ids {
            match self.send_message(id, RESUME_MESSAGE.to_owned()) {
                Ok(_) => resumed += 1,
                Err(e) => tracing::warn!(task = %id, "não deu para continuar a tarefa interrompida: {e}"),
            }
        }
        resumed
    }

    /// Último `seq` gravado de cada tarefa com `Runner` vivo, para um cliente que perdeu mensagens
    /// do barramento buscar só os eventos que faltam.
    pub fn active_seqs(&self) -> HashMap<Uuid, u64> {
        let ids: Vec<Uuid> = self.inner.running.lock().unwrap().keys().copied().collect();
        ids.into_iter()
            .filter_map(|id| Some((id, self.inner.store.last_seq(id).ok()?)))
            .collect()
    }

    /// Anota mensagens do barramento perdidas por um ouvinte lento (aparece em `health`).
    pub fn note_bus_lag(&self, missed: u64) {
        self.inner.bus_lagged.fetch_add(missed, std::sync::atomic::Ordering::Relaxed);
    }

    /// Números para saber se o daemon está saudável: tarefas ativas, ouvintes e banco.
    pub fn health(&self) -> Health {
        let counts = self.inner.store.task_counts(&StoreFilter::default()).unwrap_or_default();
        Health {
            running: counts.running,
            queued: counts.queued,
            processes: self.inner.running.lock().unwrap().len(),
            subscribers: self.inner.bus.receiver_count(),
            bus_lagged: self.inner.bus_lagged.load(std::sync::atomic::Ordering::Relaxed),
            db_bytes: self.inner.store.size_bytes().ok(),
            formats: self.formats(),
        }
    }

    /// Soma uma contagem de linhas lidas de `agent` (o indexador e o `Runner` chamam).
    pub fn note_formats(&self, agent: AgentKind, source: crate::formats::FormatSource, tally: crate::formats::Tally) {
        self.inner.formats.record(agent, source, tally);
    }

    /// Linhas de log lidas por agent e origem e as que nenhum parser reconheceu (formato novo da CLI).
    pub fn formats(&self) -> Vec<crate::formats::FormatStats> {
        self.inner.formats.report()
    }

    /// Religa as tarefas agendadas que esperavam quando o daemon parou.
    pub fn resume_scheduled(&self) -> Result<usize> {
        let mut resumed = 0;
        for task in self.inner.store.tasks_with_status(TaskStatus::Queued)? {
            if task.spec.start_at.is_none() || task.started_at.is_some() {
                continue;
            }
            let program = self.program_for(task.spec.agent)?;
            let seq = self.inner.store.last_seq(task.id)?;
            let turn = Turn::first(&task.spec);
            self.start(task, program, turn, seq)?;
            resumed += 1;
        }
        Ok(resumed)
    }

    /// Fixa/desafixa, anota e etiqueta a tarefa. Vale com ela rodando ou parada. `labels`
    /// substitui a lista inteira, normalizada por [`crate::model::normalize_labels`].
    pub fn annotate(
        &self,
        id: Uuid,
        pinned: Option<bool>,
        notes: Option<String>,
        labels: Option<Vec<String>>,
    ) -> Result<Task> {
        let mut task = self.get_task(id)?;
        if let Some(notes) = &notes
            && notes.chars().count() > 20_000
        {
            return Err(ManagerError::Invalid("as anotações passam de 20 000 caracteres".into()));
        }
        if let Some(labels) = labels {
            task.labels = crate::model::normalize_labels(&labels).map_err(ManagerError::Invalid)?;
        }
        if let Some(pinned) = pinned {
            task.pinned = pinned;
        }
        if let Some(notes) = notes {
            task.notes = notes.trim_end().to_owned();
        }
        self.inner.store.save_task(&task)?;
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Tira a conversa do painel e a põe no quadro e nas listas como uma tarefa comum.
    pub fn promote_chat(&self, id: Uuid) -> Result<Task> {
        let mut task = self.get_task(id)?;
        if task.spec.chat {
            task.spec.chat = false;
            self.inner.store.save_task(&task)?;
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }

    /// A árvore de delegação da tarefa: a raiz e tudo o que saiu dela, da mais antiga à mais nova.
    pub fn tree(&self, id: Uuid) -> Result<Vec<Task>> {
        Ok(self.inner.store.tree(self.get_task(id)?.root())?)
    }

    /// Subtarefas delegadas diretamente por esta tarefa.
    pub fn children(&self, id: Uuid) -> Result<Vec<Task>> {
        Ok(self.tree(id)?.into_iter().filter(|t| t.parent_id == Some(id)).collect())
    }

    /// Tudo o que foi delegado abaixo da tarefa, em qualquer nível; as mais fundas primeiro.
    fn descendants(&self, task: &Task) -> Result<Vec<Task>> {
        let mut rest = self.inner.store.tree(task.root())?;
        let mut found: Vec<Task> = Vec::new();
        let mut frontier = vec![task.id];
        while !frontier.is_empty() {
            let (next, others): (Vec<Task>, Vec<Task>) =
                rest.into_iter().partition(|t| t.parent_id.is_some_and(|p| frontier.contains(&p)));
            rest = others;
            frontier = next.iter().map(|t| t.id).collect();
            found.extend(next);
        }
        found.reverse();
        Ok(found)
    }

    /// Cria uma subtarefa em nome de `parent`, que precisa estar rodando. Aplica os [`Limits`].
    pub fn delegate(&self, parent: Uuid, request: Delegation) -> Result<Task> {
        let parent = self.get_task(parent)?;
        if !self.inner.running.lock().unwrap().contains_key(&parent.id) {
            return Err(ManagerError::Invalid("só uma tarefa em execução pode delegar".into()));
        }
        let limits = self.inner.limits;
        let tree = self.inner.store.tree(parent.root())?;
        if depth(&tree, &parent) >= limits.max_depth {
            return Err(ManagerError::Invalid(format!(
                "limite de {} níveis de subtarefas atingido; faça este trabalho você mesmo",
                limits.max_depth
            )));
        }
        let active = tree.iter().filter(|t| t.parent_id.is_some() && !t.status.is_terminal()).count();
        if active >= limits.max_active {
            return Err(ManagerError::Invalid(format!(
                "já há {active} subtarefas rodando (limite {}); espere alguma terminar",
                limits.max_active
            )));
        }
        let spent: f64 = tree.iter().map(Task::consumed_usd).sum();
        if let Some(max) = limits.max_cost.filter(|max| spent >= *max) {
            return Err(ManagerError::Invalid(format!(
                "a árvore já gastou US$ {spent:.2} (limite US$ {max:.2}); não dá para delegar mais"
            )));
        }

        let allowed = self.delegable_presets(&parent)?;
        let preset = match request.preset.as_deref().map(str::trim).filter(|key| !key.is_empty()) {
            Some(key) => Some(
                allowed
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(key) || p.id.to_string() == key)
                    .ok_or_else(|| ManagerError::Invalid(format!("preset `{key}` não existe ou não está liberado para esta tarefa; veja `list_agents`")))?,
            ),
            None => None,
        };
        if parent.spec.delegates_to.is_some() && preset.is_none() {
            let names: Vec<&str> = allowed.iter().map(|p| p.name.as_str()).collect();
            return Err(ManagerError::Invalid(format!(
                "esta tarefa só delega para os presets: {}",
                names.join(", ")
            )));
        }
        let Some(agent) = request.agent.or(preset.map(|p| p.agent)) else {
            return Err(ManagerError::Invalid("informe `preset` ou `agent`".into()));
        };
        let autonomy = request
            .autonomy
            .or(preset.map(|p| p.autonomy))
            .unwrap_or(parent.spec.autonomy)
            .min(parent.spec.autonomy);
        let spec = |isolated| TaskSpec {
            agent,
            prompt: request.prompt.clone(),
            // A subtarefa vê o que o pai vê, inclusive quando ele próprio está numa worktree.
            cwd: parent.run_dir().to_owned(),
            role: request.role.clone(),
            model: request.model.clone().or_else(|| preset.and_then(|p| p.model.clone())),
            effort: request.effort.clone().or_else(|| preset.and_then(|p| p.effort.clone())),
            autonomy,
            isolated,
            // A subtarefa trabalha no mesmo item que o pai.
            source: parent.spec.source.clone(),
            // `submit_inner` copia do preset a função, as instruções e os limites.
            preset_id: preset.map(|p| p.id),
            instructions: None,
            delegates_to: None,
            max_cost_usd: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            // Subtarefa do Claude Code de um pai do Claude Code: na mesma conta.
            account: parent.spec.account.clone().filter(|_| agent == AgentKind::ClaudeCode && parent.spec.agent == AgentKind::ClaudeCode),
        };
        // Um preset que não pede worktree roda na pasta do pai.
        let isolated = request.isolated.or(preset.filter(|p| !p.isolated).map(|_| false));
        match isolated {
            Some(isolated) => self.submit_inner(spec(isolated), None, Some(&parent), None),
            None if autonomy == Autonomy::ReadOnly => self.submit_inner(spec(false), None, Some(&parent), None),
            // Fora de um repositório git não há worktree; a subtarefa roda na própria pasta.
            None => match self.submit_inner(spec(true), None, Some(&parent), None) {
                Err(ManagerError::Invalid(_)) => self.submit_inner(spec(false), None, Some(&parent), None),
                other => other,
            },
        }
    }

    /// Espera as tarefas pararem, até `timeout`. Devolve o estado delas no fim da espera.
    pub async fn wait_tasks(&self, ids: &[Uuid], timeout: Duration) -> Result<Vec<Task>> {
        // Assina antes de ler para não perder a mudança de status no intervalo.
        let mut bus = self.subscribe();
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let tasks = ids.iter().map(|id| self.get_task(*id)).collect::<Result<Vec<_>>>()?;
            if tasks.iter().all(|t| t.status.is_terminal()) {
                return Ok(tasks);
            }
            loop {
                match tokio::time::timeout_at(deadline, bus.recv()).await {
                    Err(_) | Ok(Err(broadcast::error::RecvError::Closed)) => return Ok(tasks),
                    Ok(Ok(BusMessage::TaskUpdated(t))) if ids.contains(&t.id) && t.status.is_terminal() => break,
                    Ok(Ok(BusMessage::TaskDeleted(id))) if ids.contains(&id) => break,
                    // Ficou para trás no barramento: relê tudo.
                    Ok(Err(broadcast::error::RecvError::Lagged(_))) => break,
                    Ok(Ok(_)) => {}
                }
            }
        }
    }

    /// O que a tarefa mudou na worktree dela.
    pub async fn task_review(&self, id: Uuid) -> Result<TaskReview> {
        let wt = self.worktree_of(&self.get_task(id)?)?;
        blocking(move || git::review(&wt)).await
    }

    /// O diff inteiro da worktree da tarefa, pronto para `git apply`.
    pub async fn task_patch(&self, id: Uuid) -> Result<String> {
        let wt = self.worktree_of(&self.get_task(id)?)?;
        blocking(move || git::patch(&wt)).await
    }

    /// Conteúdo de um arquivo no commit de onde a worktree da tarefa partiu.
    pub async fn task_file_base(&self, id: Uuid, path: String) -> Result<Option<String>> {
        let wt = self.worktree_of(&self.get_task(id)?)?;
        if wt.state != WorktreeState::Active {
            return Err(ManagerError::Invalid("a worktree da tarefa foi encerrada".into()));
        }
        blocking(move || git::base_text(Path::new(&wt.path), Some(&wt.base), &path)).await
    }

    /// Leva o trabalho da tarefa para a branch atual do projeto e remove a worktree.
    pub async fn merge_worktree(&self, id: Uuid) -> Result<Task> {
        let (mut task, mut wt) = self.idle_worktree(id)?;
        let summary = task.spec.prompt.lines().next().unwrap_or_default().trim().to_owned();
        let summary: String = summary.chars().take(72).collect();
        wt = blocking(move || {
            let commit = git::merge(&wt, &summary)?;
            wt.commit = Some(commit.to_string());
            wt.state = WorktreeState::Merged;
            git::remove_worktree(&wt)?;
            Ok(wt)
        })
        .await?;
        task.worktree = Some(wt);
        self.save_and_publish(task)
    }

    /// Joga fora a worktree e a branch da tarefa.
    pub async fn discard_worktree(&self, id: Uuid) -> Result<Task> {
        let (mut task, mut wt) = self.idle_worktree(id)?;
        wt = blocking(move || {
            git::remove_worktree(&wt)?;
            wt.state = WorktreeState::Discarded;
            Ok(wt)
        })
        .await?;
        task.worktree = Some(wt);
        self.save_and_publish(task)
    }

    fn worktree_of(&self, task: &Task) -> Result<TaskWorktree> {
        task.worktree
            .clone()
            .ok_or_else(|| ManagerError::Invalid("a tarefa não rodou numa worktree".into()))
    }

    /// Tarefa parada com a worktree ainda de pé.
    fn idle_worktree(&self, id: Uuid) -> Result<(Task, TaskWorktree)> {
        let task = self.get_task(id)?;
        if !task.status.is_terminal() || self.inner.running.lock().unwrap().contains_key(&id) {
            return Err(ManagerError::Busy(id));
        }
        let wt = self.worktree_of(&task)?;
        if wt.state != WorktreeState::Active {
            return Err(ManagerError::Invalid("a worktree desta tarefa já foi encerrada".into()));
        }
        Ok((task, wt))
    }

    fn save_and_publish(&self, task: Task) -> Result<Task> {
        self.inner.store.save_task(&task)?;
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Configuração genérica guardada em JSON na tabela `settings`; o padrão se nunca foi salva.
    pub fn load_setting<T: serde::de::DeserializeOwned + Default>(&self, key: &str) -> Result<T> {
        Ok(match self.inner.store.setting(key)? {
            Some(data) => serde_json::from_str(&data).unwrap_or_default(),
            None => T::default(),
        })
    }

    /// Prompts favoritos do usuário (Delegar), na ordem em que foram guardados.
    pub fn favorite_prompts(&self) -> Result<Vec<String>> {
        self.load_setting(FAVORITES_KEY)
    }

    /// Troca a lista de favoritos: sem vazios nem repetidos (ignorando espaços), até 50.
    pub fn set_favorite_prompts(&self, prompts: Vec<String>) -> Result<Vec<String>> {
        let mut seen = std::collections::HashSet::new();
        let mut list = Vec::new();
        for prompt in prompts {
            let prompt = prompt.trim().to_owned();
            if prompt.chars().count() > 20_000 {
                return Err(ManagerError::Invalid("um favorito passa de 20 000 caracteres".into()));
            }
            let key = prompt.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
            if !prompt.is_empty() && seen.insert(key) {
                list.push(prompt);
            }
        }
        if list.len() > 50 {
            return Err(ManagerError::Invalid("no máximo 50 prompts favoritos".into()));
        }
        self.save_setting(FAVORITES_KEY, &list)?;
        Ok(list)
    }

    /// Regras de etiqueta automática, na ordem em que foram salvas.
    pub fn label_rules(&self) -> Result<Vec<crate::model::LabelRule>> {
        self.load_setting(LABEL_RULES_KEY)
    }

    /// Troca as regras de etiqueta automática: até 50, etiqueta normalizada e pelo menos uma
    /// condição. Textos e pastas vazios contam como ausentes.
    pub fn set_label_rules(&self, rules: Vec<crate::model::LabelRule>) -> Result<Vec<crate::model::LabelRule>> {
        if rules.len() > MAX_LABEL_RULES {
            return Err(ManagerError::Invalid(format!("no máximo {MAX_LABEL_RULES} regras de etiqueta")));
        }
        let mut list = Vec::with_capacity(rules.len());
        for rule in rules {
            let label = crate::model::normalize_label(&rule.label)
                .map_err(ManagerError::Invalid)?
                .ok_or_else(|| ManagerError::Invalid("toda regra precisa de uma etiqueta".into()))?;
            let prompt_contains = rule.prompt_contains.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
            if prompt_contains.as_ref().is_some_and(|t| t.chars().count() > 200) {
                return Err(ManagerError::Invalid("o texto de uma regra passa de 200 caracteres".into()));
            }
            let project = rule
                .project
                .map(|p| p.trim().trim_end_matches('/').to_owned())
                .filter(|p| !p.is_empty());
            if prompt_contains.is_none() && project.is_none() && rule.agent.is_none() {
                return Err(ManagerError::Invalid(format!(
                    "a regra da etiqueta \"{label}\" precisa de pelo menos uma condição"
                )));
            }
            list.push(crate::model::LabelRule { label, prompt_contains, project, agent: rule.agent });
        }
        self.save_setting(LABEL_RULES_KEY, &list)?;
        Ok(list)
    }

    /// Etiquetas das regras que casam com a tarefa, juntadas às que ela já tem (sem repetir,
    /// até o máximo por tarefa).
    fn apply_label_rules(&self, spec: &TaskSpec, mut labels: Vec<String>) -> Vec<String> {
        let rules = match self.label_rules() {
            Ok(rules) => rules,
            Err(e) => {
                tracing::warn!("não deu para ler as regras de etiqueta: {e}");
                return labels;
            }
        };
        let prompt = fold_text(&spec.prompt);
        for rule in rules {
            let matches = rule.agent.is_none_or(|a| a == spec.agent)
                && rule.project.as_deref().is_none_or(|root| {
                    let root = root.trim_end_matches('/');
                    spec.cwd == root || spec.cwd.starts_with(&format!("{root}/"))
                })
                && rule.prompt_contains.as_deref().is_none_or(|t| prompt.contains(&fold_text(t)));
            if matches && !labels.contains(&rule.label) && labels.len() < crate::model::MAX_LABELS {
                labels.push(rule.label);
            }
        }
        labels
    }

    pub fn save_setting<T: serde::Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let data = serde_json::to_string(value).map_err(anyhow::Error::from)?;
        Ok(self.inner.store.set_setting(key, &data)?)
    }

    /// Configuração das integrações; a padrão se nunca foi salva.
    pub fn integration_settings(&self) -> Result<crate::integrations::IntegrationSettings> {
        Ok(match self.inner.store.setting(INTEGRATIONS_KEY)? {
            Some(data) => serde_json::from_str(&data).map_err(anyhow::Error::from)?,
            None => Default::default(),
        })
    }

    /// Valida e grava a configuração das integrações.
    pub fn save_integration_settings(
        &self,
        settings: crate::integrations::IntegrationSettings,
    ) -> Result<crate::integrations::IntegrationSettings> {
        let settings = settings.normalized().map_err(|e| ManagerError::Invalid(e.to_string()))?;
        let data = serde_json::to_string(&settings).map_err(anyhow::Error::from)?;
        self.inner.store.set_setting(INTEGRATIONS_KEY, &data)?;
        Ok(settings)
    }

    pub fn presets(&self) -> Result<Vec<Preset>> {
        Ok(self.inner.store.list_presets()?)
    }

    pub fn create_preset(&self, input: PresetInput) -> Result<Preset> {
        self.save_preset(None, input)
    }

    pub fn update_preset(&self, id: Uuid, input: PresetInput) -> Result<Preset> {
        self.save_preset(Some(id), input)
    }

    fn save_preset(&self, id: Option<Uuid>, input: PresetInput) -> Result<Preset> {
        let all = self.presets()?;
        let existing = match id {
            Some(id) => Some(all.iter().find(|p| p.id == id).ok_or(ManagerError::PresetNotFound(id))?),
            None => None,
        };
        let invalid = |message: &str| Err(ManagerError::Invalid(message.into()));
        let name = input.name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 40 {
            return invalid("o nome do preset precisa ter de 1 a 40 caracteres");
        }
        // `av run <agent|preset>` e a ferramenta `delegate` distinguem os dois pelo nome.
        if name.parse::<AgentKind>().is_ok() {
            return invalid("o nome do preset não pode ser o de um agent (claude, codex, omp)");
        }
        let text = |value: Option<String>| value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let effort = text(input.effort);
        if effort.as_deref().is_some_and(|e| !crate::model::valid_effort(e)) {
            return invalid("esforço inválido");
        }
        if input.max_cost_usd.is_some_and(|max| !max.is_finite() || max <= 0.0) {
            return invalid("o teto de custo precisa ser maior que zero");
        }
        let mut delegates_to = input.delegates_to;
        delegates_to.dedup();
        if delegates_to.iter().any(|target| Some(*target) == id || !all.iter().any(|p| p.id == *target)) {
            return invalid("um preset só pode delegar para outros presets que existem");
        }
        let now = Utc::now();
        let preset = Preset {
            id: id.unwrap_or_else(Uuid::new_v4),
            name,
            description: input.description.trim().to_owned(),
            agent: input.agent,
            model: text(input.model),
            effort,
            autonomy: input.autonomy,
            isolated: input.isolated,
            instructions: input.instructions.trim().to_owned(),
            delegates_to,
            max_cost_usd: input.max_cost_usd,
            created_at: existing.map_or(now, |p| p.created_at),
            updated_at: now,
        };
        if !self.inner.store.save_preset(&preset)? {
            return Err(ManagerError::Conflict(format!("já existe um preset chamado {}", preset.name)));
        }
        self.publish(BusMessage::PresetsChanged);
        Ok(preset)
    }

    /// Apaga o preset e o tira da lista de quem podia delegar para ele. As tarefas já criadas
    /// a partir dele não mudam.
    pub fn delete_preset(&self, id: Uuid) -> Result<()> {
        if !self.inner.store.delete_preset(id)? {
            return Err(ManagerError::PresetNotFound(id));
        }
        for mut other in self.presets()? {
            if other.delegates_to.contains(&id) {
                other.delegates_to.retain(|target| *target != id);
                self.inner.store.save_preset(&other)?;
            }
        }
        self.publish(BusMessage::PresetsChanged);
        Ok(())
    }

    /// Cria uma cópia do preset com um nome livre ("<nome> (cópia)", "<nome> (cópia 2)"...).
    pub fn duplicate_preset(&self, id: Uuid) -> Result<Preset> {
        let all = self.presets()?;
        let original = all.iter().find(|p| p.id == id).ok_or(ManagerError::PresetNotFound(id))?;
        let name = Self::copy_name(&original.name, all.iter().map(|p| p.name.as_str()), 40);
        self.create_preset(PresetInput {
            name,
            description: original.description.clone(),
            agent: original.agent,
            model: original.model.clone(),
            effort: original.effort.clone(),
            autonomy: original.autonomy,
            isolated: original.isolated,
            instructions: original.instructions.clone(),
            delegates_to: original.delegates_to.clone(),
            max_cost_usd: original.max_cost_usd,
        })
    }

    pub fn templates(&self) -> Result<Vec<TaskTemplate>> {
        Ok(self.inner.store.list_templates()?)
    }

    /// Cria o modelo ou, com `id`, substitui o que existe.
    pub fn save_template(&self, id: Option<Uuid>, input: TemplateInput) -> Result<TaskTemplate> {
        let existing = match id {
            Some(id) => Some(
                self.templates()?
                    .into_iter()
                    .find(|t| t.id == id)
                    .ok_or(ManagerError::TemplateNotFound(id))?,
            ),
            None => None,
        };
        let name = input.name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 60 {
            return Err(ManagerError::Invalid("o nome do modelo precisa ter de 1 a 60 caracteres".into()));
        }
        if input.prompt.trim().is_empty() {
            return Err(ManagerError::Invalid("o modelo precisa de instruções".into()));
        }
        let text = |value: Option<String>| value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let effort = text(input.effort);
        if effort.as_deref().is_some_and(|e| !crate::model::valid_effort(e)) {
            return Err(ManagerError::Invalid("esforço inválido".into()));
        }
        let now = Utc::now();
        let template = TaskTemplate {
            id: id.unwrap_or_else(Uuid::new_v4),
            input: TemplateInput {
                name,
                role: text(input.role),
                model: text(input.model),
                effort,
                ..input
            },
            created_at: existing.map_or(now, |t| t.created_at),
            updated_at: now,
        };
        if !self.inner.store.save_template(&template)? {
            return Err(ManagerError::Conflict(format!("já existe um modelo chamado {}", template.input.name)));
        }
        self.publish(BusMessage::TemplatesChanged);
        Ok(template)
    }

    pub fn delete_template(&self, id: Uuid) -> Result<()> {
        if !self.inner.store.delete_template(id)? {
            return Err(ManagerError::TemplateNotFound(id));
        }
        self.publish(BusMessage::TemplatesChanged);
        Ok(())
    }

    /// Cria uma cópia do modelo com um nome livre ("<nome> (cópia)", "<nome> (cópia 2)"...).
    pub fn duplicate_template(&self, id: Uuid) -> Result<TaskTemplate> {
        let all = self.templates()?;
        let original = all.iter().find(|t| t.id == id).ok_or(ManagerError::TemplateNotFound(id))?;
        let name = Self::copy_name(&original.input.name, all.iter().map(|t| t.input.name.as_str()), 60);
        self.save_template(None, TemplateInput { name, ..original.input.clone() })
    }

    /// Primeiro nome "<nome> (cópia)", "<nome> (cópia 2)"... que não está em `taken` (sem
    /// diferenciar maiúsculas), encurtando `name` para caber em `max` caracteres.
    fn copy_name<'a>(name: &str, taken: impl Iterator<Item = &'a str>, max: usize) -> String {
        let taken: std::collections::HashSet<String> = taken.map(str::to_lowercase).collect();
        (1..)
            .map(|n| {
                let suffix = if n == 1 { " (cópia)".to_owned() } else { format!(" (cópia {n})") };
                let room = max.saturating_sub(suffix.chars().count());
                let base: String = name.chars().take(room).collect();
                format!("{}{suffix}", base.trim_end())
            })
            .find(|candidate| !taken.contains(&candidate.to_lowercase()))
            .expect("sempre há um número livre")
    }

    /// Envia uma tarefa a partir do modelo, no projeto dele ou em `project`.
    pub fn run_template(
        &self,
        id: Uuid,
        project: Option<Uuid>,
        vars: &std::collections::HashMap<String, String>,
    ) -> Result<Task> {
        let template = self
            .templates()?
            .into_iter()
            .find(|t| t.id == id)
            .ok_or(ManagerError::TemplateNotFound(id))?;
        let mut input = template.input;
        input.prompt = crate::template_vars::fill(&input.prompt, vars).map_err(|missing| {
            ManagerError::Invalid(format!("faltam valores para: {}", missing.join(", ")))
        })?;
        let project_id = project
            .or(input.project_id)
            .ok_or_else(|| ManagerError::Invalid("escolha um projeto para rodar o modelo".into()))?;
        let project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == project_id)
            .ok_or(ManagerError::ProjectNotFound(project_id))?;
        // Preset apagado depois de salvar o modelo: segue sem ele, com a função livre.
        let preset_id = input.preset_id.filter(|id| self.presets().is_ok_and(|all| all.iter().any(|p| p.id == *id)));
        self.submit(TaskSpec {
            agent: input.agent,
            prompt: input.prompt,
            cwd: project.path,
            role: if preset_id.is_some() { None } else { input.role },
            model: input.model,
            effort: input.effort,
            autonomy: input.autonomy,
            isolated: input.isolated,
            source: None,
            preset_id,
            instructions: None,
            delegates_to: None,
            max_cost_usd: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            account: None,
        })
    }

    /// Presets para os quais a tarefa pode delegar: todos, se ela for livre.
    pub fn delegable_presets(&self, task: &Task) -> Result<Vec<Preset>> {
        let presets = self.presets()?;
        Ok(match &task.spec.delegates_to {
            Some(allowed) => presets.into_iter().filter(|p| allowed.contains(&p.id)).collect(),
            None => presets,
        })
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        Ok(self.inner.store.list_projects()?)
    }

    /// Serviço compartilhado com as rotas de integração do daemon.
    pub fn integrations(&self) -> Arc<Integrations> {
        self.inner.integrations.clone()
    }

    /// Consulta o GitHub só para os projetos cadastrados cujo remote foi reconhecido.
    pub async fn github_status(&self, force: bool) -> Result<Vec<ProjectRepoStatus>> {
        let github = self
            .inner
            .github
            .get_coalescing(
                (),
                force,
                |statuses| statuses.is_empty() || statuses.iter().any(|repo| repo.error.is_none()),
                || async {
                    let manager = self.clone();
                    // Leia os projetos dentro do carregamento. Após clear(), a consulta antiga fica
                    // separada da entrada usada pelas próximas chamadas.
                    let repos = tokio::task::spawn_blocking(move || {
                        let mut repos = Vec::new();
                        for project in manager.projects()? {
                            match integrations::detect(Path::new(&project.path)) {
                                Ok(Some(remote @ Remote::Github { .. })) => repos.push((project.id, remote)),
                                Ok(_) => {}
                                Err(e) => tracing::warn!("não deu para ler o remote de {}: {e}", project.path),
                            }
                        }
                        Ok::<_, ManagerError>(repos)
                    })
                    .await
                    .map_err(anyhow::Error::from)??;
                    Ok::<_, ManagerError>(self.inner.integrations.github_status(&repos).await)
                },
            )
            .await?;

        let manager = self.clone();
        let projects = tokio::task::spawn_blocking(move || manager.projects())
            .await
            .map_err(anyhow::Error::from)??;
        let mut github: HashMap<_, _> = github.into_iter().map(|repo| (repo.project_id, repo)).collect();
        let mut result = Vec::new();
        for project in projects {
            let Some(github) = github.remove(&project.id) else { continue };
            let git = match self.project_git(project.id).await {
                Ok(git) => git,
                // O projeto pode ter sido removido durante a consulta.
                Err(ManagerError::ProjectNotFound(_)) => continue,
                Err(e) => {
                    tracing::warn!("não deu para ler o git de {}: {e}", project.path);
                    None
                }
            };
            result.push(ProjectRepoStatus { project, git, github });
        }
        Ok(result)
    }

    /// Muda o nome e as instruções do projeto. As tarefas já criadas não mudam.
    pub fn update_project(
        &self,
        id: Uuid,
        name: Option<String>,
        instructions: Option<String>,
        defaults: Option<crate::model::ProjectDefaults>,
    ) -> Result<Project> {
        let mut project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ManagerError::ProjectNotFound(id))?;
        if let Some(name) = name.map(|n| n.trim().to_owned()) {
            if name.is_empty() {
                return Err(ManagerError::Invalid("o nome do projeto não pode ser vazio".into()));
            }
            project.name = name;
        }
        if let Some(text) = instructions {
            if text.chars().count() > 20_000 {
                return Err(ManagerError::Invalid("as instruções passam de 20 000 caracteres".into()));
            }
            project.instructions = text.trim().to_owned();
        }
        if let Some(defaults) = defaults {
            if let Some(id) = defaults.preset_id
                && !self.presets()?.iter().any(|p| p.id == id)
            {
                return Err(ManagerError::PresetNotFound(id));
            }
            // Autonomia total não vira padrão: tem de ser escolhida a cada envio.
            if defaults.autonomy == Some(Autonomy::Full) {
                return Err(ManagerError::Invalid("autonomia total não pode ser padrão do projeto".into()));
            }
            if defaults.max_daily_cost.is_some_and(|max| !max.is_finite() || max <= 0.0) {
                return Err(ManagerError::Invalid("o teto diário do projeto precisa ser maior que zero".into()));
            }
            project.defaults = defaults;
        }
        self.inner.store.update_project(&project)?;
        self.publish(BusMessage::ProjectsChanged);
        Ok(project)
    }

    /// Pausa ou retoma o projeto. Pausado, as tarefas novas do usuário esperam na fila.
    pub fn set_project_paused(&self, id: Uuid, paused: bool) -> Result<Project> {
        let mut project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ManagerError::ProjectNotFound(id))?;
        project.paused = paused;
        self.inner.store.update_project(&project)?;
        self.publish(BusMessage::ProjectsChanged);
        Ok(project)
    }

    /// O projeto da tarefa (o mais específico) está pausado. Subtarefas não param: o pai as espera.
    fn paused_for(&self, task: &Task) -> bool {
        task.parent_id.is_none()
            && self.projects().ok().and_then(|all| {
                all.into_iter()
                    .filter(|p| {
                        let root = p.path.trim_end_matches('/');
                        task.spec.cwd == root || task.spec.cwd.starts_with(&format!("{root}/"))
                    })
                    .max_by_key(|p| p.path.len())
            })
            .is_some_and(|p| p.paused)
    }

    /// Cadastra um diretório existente. O nome padrão é o da pasta.
    pub fn add_project(&self, path: &str, name: Option<String>) -> Result<Project> {
        let dir = expand_home(path);
        if path.trim().is_empty() || !dir.is_dir() {
            return Err(ManagerError::Invalid(format!("diretório não existe: {}", dir.display())));
        }
        let dir = dir.canonicalize().map_err(anyhow::Error::from)?;
        let name = name
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| dir.display().to_string());
        let project = Project {
            id: Uuid::new_v4(),
            name,
            path: dir.display().to_string(),
            created_at: Utc::now(),
            instructions: String::new(),
            defaults: Default::default(),
            paused: false,
        };
        if !self.inner.store.insert_project(&project)? {
            return Err(ManagerError::Conflict(format!(
                "o projeto {} já foi adicionado",
                project.path
            )));
        }
        self.inner.github.clear();
        self.publish(BusMessage::ProjectsChanged);
        Ok(project)
    }

    /// Só tira o diretório da lista; as tarefas dele continuam guardadas.
    pub fn remove_project(&self, id: Uuid) -> Result<()> {
        if !self.inner.store.delete_project(id)? {
            return Err(ManagerError::ProjectNotFound(id));
        }
        self.inner.github.clear();
        self.publish(BusMessage::ProjectsChanged);
        Ok(())
    }

    /// Estado do git do projeto; `None` se a pasta não estiver num repositório.
    /// Pasta de um projeto cadastrado.
    pub fn project_path(&self, id: Uuid) -> Result<PathBuf> {
        self.projects()?
            .into_iter()
            .find(|p| p.id == id)
            .map(|p| PathBuf::from(p.path))
            .ok_or(ManagerError::ProjectNotFound(id))
    }

    /// O que mudou na pasta do projeto desde o HEAD; `None` fora de um repositório git.
    pub async fn project_changes(&self, id: Uuid) -> Result<Option<TaskReview>> {
        let path = self.project_path(id)?;
        blocking(move || git::working_changes(&path)).await
    }

    /// Conteúdo de um arquivo do projeto no HEAD, para o diff do editor.
    pub async fn project_file_base(&self, id: Uuid, path: String) -> Result<Option<String>> {
        let dir = self.project_path(id)?;
        blocking(move || git::base_text(&dir, None, &path)).await
    }

    pub async fn project_git(&self, id: Uuid) -> Result<Option<crate::GitInfo>> {
        let manager = self.clone();
        let path = tokio::task::spawn_blocking(move || manager.project_path(id))
            .await
            .map_err(anyhow::Error::from)??;
        self.inner
            .git
            .get(id, false, || async move {
                tokio::task::spawn_blocking(move || crate::git::inspect(&path))
                    .await
                    .map_err(anyhow::Error::from)?
                    .map_err(ManagerError::Internal)
            })
            .await
    }

    pub fn get_task(&self, id: Uuid) -> Result<Task> {
        self.inner
            .store
            .get_task(id)?
            .ok_or(ManagerError::NotFound(id))
    }

    pub fn events(&self, id: Uuid, after: Option<u64>) -> Result<Vec<TaskEvent>> {
        self.get_task(id)?;
        Ok(self.inner.store.events(id, after)?)
    }

    /// Delega uma nova tarefa e começa a executá-la imediatamente.
    pub fn submit(&self, spec: TaskSpec) -> Result<Task> {
        self.submit_inner(spec, None, None, None)
    }

    /// Nova tarefa que retoma uma sessão local da CLI (feita fora do daemon): o primeiro turno
    /// já roda com `--resume`/`resume`. Fica na pasta da sessão, sem worktree.
    pub fn continue_session(&self, mut spec: TaskSpec, session_id: String) -> Result<Task> {
        if session_id.trim().is_empty() {
            return Err(ManagerError::Invalid("sessão sem id".into()));
        }
        spec.isolated = false;
        self.submit_inner(spec, None, None, Some(session_id))
    }

    /// Reenvia uma tarefa com a mesma especificação, como uma nova tarefa.
    pub fn retry(&self, id: Uuid) -> Result<Task> {
        self.retry_inner(id, false)
    }

    /// Reenvio automático de uma tarefa que falhou: gasta uma das tentativas que ela tinha.
    fn retry_inner(&self, id: Uuid, automatic: bool) -> Result<Task> {
        let mut original = self.get_task(id)?;
        if automatic {
            original.spec.auto_retry = original.spec.auto_retry.saturating_sub(1);
        }
        // Se o preset foi apagado, o reenvio usa o que a tarefa copiou dele.
        if original.spec.preset_id.is_some_and(|id| !self.presets().is_ok_and(|all| all.iter().any(|p| p.id == id))) {
            original.spec.preset_id = None;
        }
        // O reenvio de uma subtarefa continua no mesmo lugar da árvore.
        let parent = original.parent_id.and_then(|p| self.inner.store.get_task(p).ok().flatten());
        // A espera e o horário já foram cumpridos (ou falharam) na tarefa original.
        original.spec.after = None;
        original.spec.start_at = None;
        original.spec.repeat_daily = false;
        self.submit_inner(original.spec, Some(id), parent.as_ref(), None)
    }

    /// Cria a subtarefa de revisão: o preset `review_with`, só leitura, na worktree da tarefa,
    /// com o diff no prompt. A resposta fica na árvore da tarefa.
    fn start_review(&self, task: &Task) {
        let (Some(preset_id), Some(wt)) = (task.spec.review_with, task.worktree.clone()) else { return };
        let Ok(Some(preset)) = self.presets().map(|all| all.into_iter().find(|p| p.id == preset_id)) else {
            tracing::warn!(task = %task.id, "preset de revisão {preset_id} não existe mais");
            return;
        };
        let diff = match git::review(&wt) {
            Ok(review) => review
                .files
                .iter()
                .map(|f| format!("--- {} (+{} -{})\n{}", f.path, f.additions, f.deletions, f.patch))
                .collect::<Vec<_>>()
                .join("\n"),
            Err(e) => {
                tracing::warn!(task = %task.id, "sem diff para revisar: {e}");
                return;
            }
        };
        let diff: String = diff.chars().take(40_000).collect();
        let criteria = if task.spec.criteria.is_empty() {
            String::new()
        } else {
            let list: Vec<String> = task.spec.criteria.iter().map(|c| format!("- {c}")).collect();
            format!("\n\nConfira cada critério de aceite (cumprido ou não, e por quê):\n{}", list.join("\n"))
        };
        let prompt = format!(
            "Revise as mudanças que a tarefa anterior fez nesta worktree (branch {}). O pedido era:\n\n{}\n\nDiff:\n```diff\n{}\n```\n\nAponte bugs, riscos e o que falta; não edite arquivos.{}",
            wt.branch, task.spec.prompt, diff, criteria
        );
        let spec = TaskSpec {
            agent: preset.agent,
            prompt,
            cwd: task.run_dir().to_owned(),
            role: None,
            model: preset.model.clone(),
            effort: preset.effort.clone(),
            autonomy: Autonomy::ReadOnly,
            isolated: false,
            source: task.spec.source.clone(),
            preset_id: Some(preset.id),
            instructions: None,
            delegates_to: None,
            max_cost_usd: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            account: task.spec.account.clone().filter(|_| preset.agent == AgentKind::ClaudeCode && task.spec.agent == AgentKind::ClaudeCode),
        };
        if let Err(e) = self.submit_inner(spec, None, Some(task), None) {
            tracing::warn!(task = %task.id, "a revisão automática não começou: {e}");
        }
    }

    /// Agenda o reenvio automático depois da espera configurada.
    fn schedule_auto_retry(&self, task: &Task) {
        let attempt = 4u64.saturating_sub(u64::from(task.spec.auto_retry)).max(1);
        let delay = Duration::from_secs(self.inner.limits.retry_delay_secs.saturating_mul(attempt));
        let mgr = self.clone();
        let id = task.id;
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            if let Err(e) = mgr.retry_inner(id, true) {
                tracing::warn!(task = %id, "a tentativa automática não começou: {e}");
            }
        });
    }

    /// Continua a conversa de uma tarefa parada, retomando a sessão da CLI.
    pub fn send_message(&self, id: Uuid, text: String) -> Result<Task> {
        if text.trim().is_empty() {
            return Err(ManagerError::Invalid("a mensagem não pode ser vazia".into()));
        }
        let mut task = self.get_task(id)?;
        if !task.status.is_terminal() || self.inner.running.lock().unwrap().contains_key(&id) {
            return Err(ManagerError::Busy(id));
        }
        if task.worktree.as_ref().is_some_and(|w| w.state != WorktreeState::Active) {
            return Err(ManagerError::Invalid(
                "a worktree desta tarefa já foi encerrada; reenvie como uma tarefa nova".into(),
            ));
        }
        let session = task.session_id.clone().ok_or_else(|| {
            ManagerError::Invalid("a tarefa não registrou sessão; não há como continuar".into())
        })?;
        let program = self.program_for(task.spec.agent)?;
        if let Some(max) = task.spec.max_cost_usd.filter(|max| task.consumed_usd() >= *max) {
            return Err(ManagerError::Invalid(format!(
                "a tarefa já atingiu o teto de custo de US$ {max:.2}"
            )));
        }

        task.status = TaskStatus::Queued;
        task.finished_at = None;
        task.exit_code = None;
        task.summary = None;
        task.interrupted = false;
        task.turns += 1;
        let seq = self.inner.store.last_seq(id)?;
        let turn = Turn {
            prompt: text,
            resume: Some(session),
            orchestration: None,
            budget_usd: None,
        };
        Ok(self.start(task, program, turn, seq)?)
    }

    /// Cancela todas as tarefas ativas do usuário (com as subtarefas), de um projeto ou de todos.
    /// Devolve quantas tarefas do usuário foram canceladas.
    pub fn cancel_all(&self, project: Option<Uuid>) -> Result<usize> {
        let root = match project {
            Some(id) => Some(
                self.projects()?
                    .into_iter()
                    .find(|p| p.id == id)
                    .ok_or(ManagerError::ProjectNotFound(id))?
                    .path,
            ),
            None => None,
        };
        let mut cancelled = 0;
        let active: Vec<Task> = [TaskStatus::Queued, TaskStatus::Running]
            .into_iter()
            .map(|status| self.inner.store.tasks_with_status(status))
            .collect::<anyhow::Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .filter(|t| t.parent_id.is_none())
            .filter(|t| {
                root.as_deref().is_none_or(|r| {
                    let r = r.trim_end_matches('/');
                    t.spec.cwd == r || t.spec.cwd.starts_with(&format!("{r}/"))
                })
            })
            .collect();
        for task in active {
            match self.cancel(task.id) {
                Ok(()) => cancelled += 1,
                // Terminou entre a leitura e o pedido.
                Err(ManagerError::NotRunning(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(cancelled)
    }

    /// Hora do último evento de cada tarefa com a CLI aberta agora.
    pub fn activity(&self) -> Vec<crate::model::TaskActivity> {
        let mut list: Vec<_> = self
            .inner
            .activity
            .lock()
            .unwrap()
            .iter()
            .map(|(id, at)| crate::model::TaskActivity { id: *id, last_event_at: *at })
            .collect();
        list.sort_by_key(|a| a.last_event_at);
        list
    }

    /// Faz uma tarefa na fila começar já: ignora o horário, a tarefa anterior, a pausa do projeto e a
    /// vaga da fila.
    pub fn start_now(&self, id: Uuid) -> Result<()> {
        let task = self.get_task(id)?;
        if task.status != TaskStatus::Queued || !self.inner.running.lock().unwrap().contains_key(&id) {
            return Err(ManagerError::NotRunning(id));
        }
        self.inner.forced.lock().unwrap().insert(id);
        self.inner.force_wake.notify_waiters();
        Ok(())
    }

    /// Cancela a tarefa e, junto, todas as subtarefas que ainda rodam abaixo dela.
    pub fn cancel(&self, id: Uuid) -> Result<()> {
        let task = self.get_task(id)?;
        let mut targets: Vec<Uuid> = self.descendants(&task)?.into_iter().map(|t| t.id).collect();
        targets.push(id);
        let mut running = self.inner.running.lock().unwrap();
        let senders: Vec<_> = targets.into_iter().filter_map(|id| running.remove(&id)).collect();
        if senders.is_empty() {
            return Err(ManagerError::NotRunning(id));
        }
        for tx in senders {
            let _ = tx.send(());
        }
        Ok(())
    }

    /// O que o envio faz com o pedido antes de abrir a CLI: copia o preset, acrescenta critérios
    /// e instruções do projeto, normaliza a pasta. Usado no envio e na prévia.
    fn prepare_spec(&self, mut spec: TaskSpec) -> Result<TaskSpec> {
        if spec.prompt.trim().is_empty() {
            return Err(ManagerError::Invalid("o prompt não pode ser vazio".into()));
        }
        spec.criteria = spec.criteria.iter().map(|c| c.trim().to_owned()).filter(|c| !c.is_empty()).collect();
        spec.account = spec.account.take().map(|a| a.trim().to_owned()).filter(|a| !a.is_empty());
        if let Some(account) = &spec.account {
            if spec.agent != AgentKind::ClaudeCode {
                return Err(ManagerError::Invalid("só o Claude Code tem conta".into()));
            }
            if self.claude_home_for(account).is_none() {
                return Err(ManagerError::Invalid(format!("conta do Claude Code desconhecida: {account}")));
            }
        }
        if let Some(id) = spec.preset_id {
            let preset = self
                .presets()?
                .into_iter()
                .find(|p| p.id == id)
                .ok_or(ManagerError::PresetNotFound(id))?;
            spec.role = Some(preset.name);
            spec.instructions = Some(preset.instructions).filter(|text| !text.is_empty());
            spec.delegates_to = Some(preset.delegates_to);
            spec.max_cost_usd = preset.max_cost_usd;
        }
        if !spec.criteria.is_empty() {
            let list: Vec<String> = spec.criteria.iter().map(|c| format!("- {c}")).collect();
            let block = format!(
                "Critérios de aceite (a tarefa só está pronta quando todos forem cumpridos; termine dizendo como cada um foi atendido):\n{}",
                list.join("\n")
            );
            spec.instructions = Some(match spec.instructions.take().filter(|i| !i.trim().is_empty()) {
                Some(own) if own.contains(&block) => own,
                Some(own) => format!("{own}\n\n{block}"),
                None => block,
            });
        }
        if spec.timeout_secs.is_some_and(|s| s == 0 || s > 86_400) {
            return Err(ManagerError::Invalid("o tempo máximo precisa ficar entre 1 segundo e 24 horas".into()));
        }
        if spec.max_cost_usd.is_some_and(|max| !max.is_finite() || max <= 0.0) {
            return Err(ManagerError::Invalid("o teto de custo precisa ser maior que zero".into()));
        }
        spec.effort = spec.effort.map(|e| e.trim().to_owned()).filter(|e| !e.is_empty());
        if let Some(effort) = spec.effort.as_deref().filter(|e| !crate::model::valid_effort(e)) {
            return Err(ManagerError::Invalid(format!("esforço inválido: {effort}")));
        }
        let cwd = expand_home(&spec.cwd);
        if !cwd.is_dir() {
            return Err(ManagerError::Invalid(format!(
                "diretório de trabalho não existe: {}",
                cwd.display()
            )));
        }
        spec.cwd = cwd
            .canonicalize()
            .map_err(anyhow::Error::from)?
            .display()
            .to_string();
        // Instruções do projeto (o mais específico que contém a pasta) vão junto, copiadas no envio.
        if let Some(project) = self
            .projects()?
            .into_iter()
            .filter(|p| {
                let root = p.path.trim_end_matches('/');
                spec.cwd == root || spec.cwd.starts_with(&format!("{root}/"))
            })
            .max_by_key(|p| p.path.len())
            .filter(|p| !p.instructions.is_empty())
        {
            let block = format!("Instruções do projeto {}:\n{}", project.name, project.instructions);
            spec.instructions = Some(match spec.instructions.take().filter(|i| !i.trim().is_empty()) {
                Some(own) if own.contains(&block) => own,
                Some(own) => format!("{own}\n\n{block}"),
                None => block,
            });
        }
        Ok(spec)
    }

    /// Como a tarefa seria enviada, sem criar nada: as instruções finais e o comando da CLI.
    pub fn preview(&self, spec: TaskSpec) -> Result<crate::model::TaskPreview> {
        let spec = self.prepare_spec(spec)?;
        let program = self
            .resolve_binary(spec.agent)
            .unwrap_or_else(|| PathBuf::from(spec.agent.binary()));
        let invocation = adapters::build_invocation(&spec, program, &Turn::first(&spec));
        Ok(crate::model::TaskPreview {
            instructions: spec.instructions.clone(),
            role: spec.role.clone(),
            cwd: spec.cwd.clone(),
            program: invocation.program.display().to_string(),
            args: invocation.args,
            stdin: invocation.stdin,
            labels: self.apply_label_rules(&spec, Vec::new()),
        })
    }

    fn submit_inner(
        &self,
        spec: TaskSpec,
        retry_of: Option<Uuid>,
        parent: Option<&Task>,
        resume: Option<String>,
    ) -> Result<Task> {
        let spec = self.prepare_spec(spec)?;
        // Teto diário: vale para o que o usuário envia; subtarefas seguem o teto da árvore.
        if parent.is_none()
            && let Some(max) = self.inner.limits.max_daily_cost
        {
            let spent = self.spent_last_day()?;
            if spent >= max {
                return Err(ManagerError::Invalid(format!(
                    "o teto de gasto diário de US$ {max:.2} foi atingido (US$ {spent:.2} nas últimas 24 h)"
                )));
            }
        }
        // Teto diário do projeto (o mais específico que contém a pasta), também só para o usuário.
        if parent.is_none()
            && let Some(project) = self.project_for(&spec.cwd)?
            && let Some(max) = project.defaults.max_daily_cost
        {
            let spent = self.project_spent_last_day(&project)?;
            if spent >= max {
                return Err(ManagerError::Invalid(format!(
                    "o teto diário do projeto {} (US$ {max:.2}) foi atingido (US$ {spent:.2} nas últimas 24 h)",
                    project.name
                )));
            }
        }
        if let Some(id) = spec.review_with
            && !self.presets()?.iter().any(|p| p.id == id)
        {
            return Err(ManagerError::PresetNotFound(id));
        }
        if spec.criteria.len() > 20 {
            return Err(ManagerError::Invalid("no máximo 20 critérios de aceite".into()));
        }
        if spec.auto_retry > 3 {
            return Err(ManagerError::Invalid("no máximo 3 tentativas automáticas".into()));
        }
        if spec.repeat_daily && spec.start_at.is_none() {
            return Err(ManagerError::Invalid("repetir todo dia precisa de um horário".into()));
        }
        if let Some(at) = spec.start_at {
            let now = Utc::now();
            if at < now - chrono::Duration::minutes(1) || at > now + chrono::Duration::days(31) {
                return Err(ManagerError::Invalid("o horário precisa estar nos próximos 31 dias".into()));
            }
        }
        if let Some(dep) = spec.after {
            let before = self.get_task(dep)?;
            if matches!(before.status, TaskStatus::Failed | TaskStatus::Cancelled) {
                return Err(ManagerError::Invalid(
                    "a tarefa anterior não terminou com sucesso; escolha outra ou envie sem esperar".into(),
                ));
            }
        }
        let program = self.program_for(spec.agent)?;
        let mut turn = Turn::first(&spec);
        turn.resume = resume.clone();

        let id = Uuid::new_v4();
        let worktree = if spec.isolated {
            let short = &id.simple().to_string()[..8];
            let dest = self.inner.worktrees.join(format!("av-{short}"));
            let wt = git::create_worktree(Path::new(&spec.cwd), &dest, short)?;
            // A subpasta do projeto pode não ter nada rastreado e não existir na worktree.
            std::fs::create_dir_all(&wt.dir).map_err(anyhow::Error::from)?;
            Some(wt)
        } else {
            None
        };

        // As etiquetas são do usuário e acompanham o reenvio; nas tarefas do usuário (não nas
        // subtarefas), as regras de etiqueta automática acrescentam as delas.
        let inherited = retry_of
            .and_then(|id| self.inner.store.get_task(id).ok().flatten())
            .map(|original| original.labels)
            .unwrap_or_default();
        let labels = if parent.is_none() { self.apply_label_rules(&spec, inherited) } else { inherited };
        let task = Task {
            id,
            spec,
            status: TaskStatus::Queued,
            created_at: Utc::now(),
            started_at: None,
            finished_at: None,
            exit_code: None,
            session_id: resume,
            cost_usd: None,
            cost_estimated: false,
            api_equivalent_usd: None,
            model_used: None,
            summary: None,
            retry_of,
            turns: 1,
            worktree,
            parent_id: parent.map(|p| p.id),
            root_id: parent.map(Task::root),
            tokens: None,
            usage_by_model: Vec::new(),
            interrupted: false,
            failure: None,
            waiting: None,
            pinned: false,
            notes: String::new(),
            labels,
        };
        Ok(self.start(task, program, turn, 0)?)
    }

    fn start(&self, task: Task, program: PathBuf, mut turn: Turn, seq: u64) -> anyhow::Result<Task> {
        turn.orchestration = self.orchestration_for(&task);
        turn.budget_usd = task.spec.max_cost_usd.map(|max| (max - task.consumed_usd()).max(0.0));
        self.inner.store.save_task(&task)?;
        self.publish(BusMessage::TaskUpdated(task.clone()));

        let (cancel_tx, cancel_rx) = oneshot::channel();
        self.inner
            .running
            .lock()
            .unwrap()
            .insert(task.id, cancel_tx);

        let runner = Runner {
            mgr: self.clone(),
            task: task.clone(),
            seq,
            turn,
            pending: Vec::new(),
            batching: false,
            turn_tokens: None,
            turn_cost: None,
        };
        tokio::spawn(runner.run(program, cancel_rx));
        Ok(task)
    }

    /// Vaga que a tarefa precisa esperar antes de rodar: só tarefas do usuário, com limite
    /// configurado. Subtarefas não entram na fila (quem as espera ocupa uma vaga).
    fn slot_for(&self, task: &Task) -> Option<Arc<tokio::sync::Semaphore>> {
        let limit = self.inner.limits.max_running?;
        if task.parent_id.is_some() {
            return None;
        }
        let key = self
            .projects()
            .ok()
            .and_then(|all| {
                all.into_iter()
                    .filter(|p| {
                        let root = p.path.trim_end_matches('/');
                        task.spec.cwd == root || task.spec.cwd.starts_with(&format!("{root}/"))
                    })
                    .max_by_key(|p| p.path.len())
                    .map(|p| p.path)
            })
            .unwrap_or_else(|| task.spec.cwd.clone());
        let mut slots = self.inner.slots.lock().unwrap();
        Some(slots.entry(key).or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(limit))).clone())
    }

    /// Quem só lê não delega (a subtarefa também só leria), nem quem já está no último nível.
    fn orchestration_for(&self, task: &Task) -> Option<Orchestration> {
        let base = self.inner.orchestration.get()?;
        if task.spec.autonomy == Autonomy::ReadOnly {
            return None;
        }
        // Preset sem ninguém para quem delegar.
        if task.spec.delegates_to.as_ref().is_some_and(Vec::is_empty) {
            return None;
        }
        if task.parent_id.is_some() {
            let tree = self.inner.store.tree(task.root()).ok()?;
            if depth(&tree, task) >= self.inner.limits.max_depth {
                return None;
            }
        }
        Some(Orchestration { url: format!("{}/{}", base.url, task.id), ..base.clone() })
    }

    fn program_for(&self, kind: AgentKind) -> Result<PathBuf> {
        self.resolve_binary(kind).ok_or_else(|| {
            ManagerError::Invalid(format!(
                "`{}` não foi encontrado no PATH do daemon (ou defina {})",
                kind.binary(),
                binary_env_var(kind)
            ))
        })
    }

    fn resolve_binary(&self, kind: AgentKind) -> Option<PathBuf> {
        match self.inner.binaries.get(&kind) {
            Some(p) => which::which(p).ok(),
            None => which::which(kind.binary()).ok(),
        }
    }

    fn publish(&self, msg: BusMessage) {
        // Sem assinantes não é erro.
        let _ = self.inner.bus.send(msg);
    }
}

// --------------------------------------------------------------- estimativa

/// O que se quer estimar (`GET /api/stats/estimate`). Campos vazios não filtram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EstimateQuery {
    pub agent: Option<AgentKind>,
    pub model: Option<String>,
    pub preset_id: Option<Uuid>,
    pub project: Option<Uuid>,
}

impl Manager {
    /// Custo e duração típicos das tarefas parecidas terminadas nos últimos
    /// [`estimate::WINDOW_DAYS`] dias. Tenta o preset, depois agent + modelo e por fim só o
    /// agent, ficando com o primeiro critério que tiver [`estimate::MIN_SAMPLES`] tarefas.
    /// Sem preset, o agent é obrigatório; com preset, o agent e o modelo dele completam o que faltar.
    pub fn estimate(&self, query: &EstimateQuery) -> Result<TaskEstimate> {
        let preset = match query.preset_id {
            Some(id) => Some(self.presets()?.into_iter().find(|p| p.id == id).ok_or(ManagerError::PresetNotFound(id))?),
            None => None,
        };
        let agent = query
            .agent
            .or(preset.as_ref().map(|p| p.agent))
            .ok_or_else(|| ManagerError::Invalid("informe o agent ou o preset".into()))?;
        let model = query
            .model
            .clone()
            .or_else(|| preset.as_ref().and_then(|p| p.model.clone()))
            .map(|m| m.trim().to_owned())
            .filter(|m| !m.is_empty());

        let base = self.store_filter(&TaskFilter {
            project: query.project.map(ProjectScope::Project),
            ..TaskFilter::default()
        })?;
        let mut levels = Vec::new();
        if preset.is_some() {
            levels.push(EstimateBasis::Preset);
        }
        if model.is_some() {
            levels.push(EstimateBasis::Model);
        }
        levels.push(EstimateBasis::Agent);

        let since = Utc::now() - chrono::Duration::days(estimate::WINDOW_DAYS);
        let found = estimate::relax(&levels, |basis| {
            let (filter, model, preset) = match basis {
                EstimateBasis::Preset => (base.clone(), None, query.preset_id),
                EstimateBasis::Model => (StoreFilter { agent: Some(agent), ..base.clone() }, model.as_deref(), None),
                EstimateBasis::Agent => (StoreFilter { agent: Some(agent), ..base.clone() }, None, None),
            };
            self.inner.store.estimate_samples(since, &filter, model, preset, estimate::MAX_SAMPLES)
        })?;
        Ok(found.expect("o critério do agent sempre entra"))
    }
}

/// Executa um turno de uma tarefa, do início ao fim.
struct Runner {
    mgr: Manager,
    task: Task,
    seq: u64,
    turn: Turn,
    /// Eventos ainda não gravados; com `batching`, `emit` junta em vez de gravar um por um.
    pending: Vec<TaskEvent>,
    batching: bool,
    /// Tokens e custo que a CLI informou neste turno (para estimar o custo de quem não informa).
    turn_tokens: Option<crate::model::TokenUsage>,
    turn_cost: Option<f64>,
}

/// Linhas da CLI já disponíveis que entram numa mesma transação.
const EVENT_BATCH: usize = 64;

/// O resultado do future se ele já estiver pronto, sem esperar.
async fn ready_now<F: std::future::Future>(fut: F) -> Option<F::Output> {
    let mut fut = std::pin::pin!(fut);
    std::future::poll_fn(|cx| std::task::Poll::Ready(match fut.as_mut().poll(cx) {
        std::task::Poll::Ready(v) => Some(v),
        std::task::Poll::Pending => None,
    }))
    .await
}

impl Runner {
    async fn run(mut self, program: PathBuf, mut cancel: oneshot::Receiver<()>) {
        let id = self.task.id;
        // Agendada: espera o horário (relendo o relógio a cada minuto, por causa de suspensões).
        if let Some(at) = self.task.spec.start_at.filter(|at| *at > Utc::now()) {
            self.set_waiting(Some(WaitReason::Schedule));
            loop {
                let left = (at - Utc::now()).to_std().unwrap_or_default();
                if left.is_zero() || self.forced() {
                    break;
                }
                tokio::select! {
                    _ = tokio::time::sleep(left.min(Duration::from_secs(60))) => {}
                    _ = self.mgr.inner.force_wake.notified() => {}
                    _ = &mut cancel => {
                        self.mgr.inner.running.lock().unwrap().remove(&id);
                        self.task.finished_at = Some(Utc::now());
                        self.task.summary = Some("cancelada antes do horário agendado".into());
                        self.set_status(TaskStatus::Cancelled);
                        return;
                    }
                }
            }
            if self.task.spec.repeat_daily {
                self.mgr.schedule_next(&self.task);
            }
        }
        // Encadeada: espera a tarefa anterior terminar bem; se ela falhar, esta nem roda.
        if self.task.spec.after.is_some() {
            self.set_waiting(Some(WaitReason::Dependency));
        }
        if let Some(dep) = self.task.spec.after
            && let Err(reason) = self.wait_dependency(dep, &mut cancel).await
        {
            self.mgr.inner.running.lock().unwrap().remove(&id);
            self.task.finished_at = Some(Utc::now());
            self.task.summary = Some(reason);
            self.set_status(TaskStatus::Cancelled);
            return;
        }
        // Projeto pausado: espera retomar (ou o cancelamento) antes de disputar a vaga.
        if self.mgr.paused_for(&self.task) && !self.forced() {
            self.set_waiting(Some(WaitReason::Paused));
            let mut bus = self.mgr.subscribe();
            while self.mgr.paused_for(&self.task) && !self.forced() {
                tokio::select! {
                    _ = bus.recv() => {}
                    _ = self.mgr.inner.force_wake.notified() => {}
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    _ = &mut cancel => {
                        self.mgr.inner.running.lock().unwrap().remove(&id);
                        self.task.finished_at = Some(Utc::now());
                        self.task.summary = Some("cancelada enquanto o projeto estava pausado".into());
                        self.set_status(TaskStatus::Cancelled);
                        return;
                    }
                }
            }
            self.set_waiting(None);
        }
        // Na fila: espera uma vaga do projeto (por ordem de chegada) ou o cancelamento.
        let _permit = match self.mgr.slot_for(&self.task).filter(|_| !self.forced()) {
            Some(slot) if slot.available_permits() == 0 => {
                self.set_waiting(Some(WaitReason::Slot));
                loop {
                    tokio::select! {
                        permit = slot.clone().acquire_owned() => break permit.ok(),
                        // Mandada começar já: roda fora da fila, sem vaga.
                        _ = self.mgr.inner.force_wake.notified() => {
                            if self.forced() {
                                break None;
                            }
                        }
                        _ = &mut cancel => {
                            self.mgr.inner.running.lock().unwrap().remove(&id);
                            self.task.waiting = None;
                            self.task.finished_at = Some(Utc::now());
                            self.task.summary = Some("cancelada enquanto esperava na fila".into());
                            self.set_status(TaskStatus::Cancelled);
                            return;
                        }
                    }
                }
            }
            Some(slot) => tokio::select! {
                permit = slot.acquire_owned() => permit.ok(),
                _ = &mut cancel => {
                    self.mgr.inner.running.lock().unwrap().remove(&id);
                    self.task.finished_at = Some(Utc::now());
                    self.task.summary = Some("cancelada enquanto esperava na fila".into());
                    self.set_status(TaskStatus::Cancelled);
                    return;
                }
            },
            None => None,
        };
        self.mgr.inner.forced.lock().unwrap().remove(&id);
        self.task.failure = None;
        self.mgr.inner.activity.lock().unwrap().insert(id, Utc::now());
        let outcome = self.execute(program, &mut cancel).await;
        self.mgr.inner.running.lock().unwrap().remove(&id);
        self.mgr.inner.activity.lock().unwrap().remove(&id);
        self.finish_turn().await;

        let (status, exit_code, failure) = match outcome {
            Ok(o) => o,
            Err(e) => (TaskStatus::Failed, None, Some(format!("{e:#}"))),
        };
        if let Some(message) = failure {
            self.emit(EventKind::Error {
                message: message.clone(),
            });
            if self.task.summary.is_none() {
                self.task.summary = Some(message);
            }
        }
        self.task.exit_code = exit_code;
        self.task.finished_at = Some(Utc::now());
        if status == TaskStatus::Failed {
            self.task.failure = self.failure_kind();
        }
        // O agent provavelmente mexeu nos arquivos: o próximo pedido relê o git.
        self.mgr.inner.git.clear();
        self.set_status(status);
        // Revisão automática: concluída numa worktree, chama o preset revisor sobre o diff.
        if status == TaskStatus::Completed
            && self.task.spec.review_with.is_some()
            && self.task.worktree.as_ref().is_some_and(|w| w.state == WorktreeState::Active)
        {
            self.mgr.start_review(&self.task);
        }
        // Falha (não cancelamento) com tentativas sobrando: reenvia sozinha depois de esperar.
        if status == TaskStatus::Failed && self.task.spec.auto_retry > 0 && self.task.turns == 1 {
            self.mgr.schedule_auto_retry(&self.task);
        }
    }

    /// Fecha a conta do turno: soma os tokens no modelo usado (`usage_by_model`) e calcula o custo com
    /// a mesma regra das sessões ([`crate::cost::usage_cost`]). O valor fica gravado na tarefa (ver o
    /// README, "Custo"). O Codex não manda limites nem custo no stream: os limites, o plano e o modelo
    /// vêm da sessão que ele grava, e o custo é estimado pelos tokens do turno.
    async fn finish_turn(&mut self) {
        let agent = self.task.spec.agent;
        let tokens = self.turn_tokens.take();
        let reported_usd = self.turn_cost.take();
        let mut plan = None;
        let mut session_model = None;
        if agent == AgentKind::Codex {
            let info = match self.task.session_id.clone() {
                Some(thread) => {
                    let mgr = self.mgr.clone();
                    let started = self.task.created_at;
                    tokio::task::spawn_blocking(move || mgr.codex_turn(&thread, started)).await.ok().flatten()
                }
                None => None,
            }
            .unwrap_or_default();
            if let Some(limits) = info.limits {
                self.mgr.record_limits(AgentKind::Codex, None, limits, info.plan.clone());
            }
            if let Some(model) = info.model.as_ref().filter(|m| !m.trim().is_empty()) {
                self.task.model_used = Some(model.clone());
                self.save();
            }
            plan = info.plan;
            session_model = info.model;
        }
        if tokens.is_none() && reported_usd.is_none() {
            return;
        }
        let tokens = tokens.unwrap_or_default();
        let configured = self.task.spec.model.clone().filter(|m| !m.trim().is_empty());
        // O Codex usa o modelo pedido (o da sessão quando vale o padrão); as outras CLIs dizem o modelo.
        let model = match agent {
            AgentKind::Codex => configured.or(session_model),
            _ => self.task.model_used.clone().or(configured),
        }
        .unwrap_or_default();
        let price = match reported_usd {
            None if !model.is_empty() => self.mgr.model_price(agent, &model).await,
            _ => None,
        };
        let subscription = self.mgr.subscription(agent, plan.as_deref());
        let cost = crate::cost::usage_cost(&crate::cost::UsageInput {
            agent,
            model: &model,
            tokens: &tokens,
            reported_usd,
            subscription,
            price,
        });
        if let Some(usd) = cost.spent {
            self.task.cost_usd = Some(self.task.cost_usd.unwrap_or(0.0) + usd);
            self.task.cost_estimated |= cost.estimated;
        }
        if let Some(usd) = cost.api_equivalent {
            self.task.api_equivalent_usd = Some(self.task.api_equivalent_usd.unwrap_or(0.0) + usd);
        }
        let usage = match self.task.usage_by_model.iter_mut().find(|u| u.model == model) {
            Some(usage) => usage,
            None => {
                self.task.usage_by_model.push(crate::model::ModelUsage { model, ..Default::default() });
                self.task.usage_by_model.last_mut().expect("acabou de entrar")
            }
        };
        usage.tokens = usage.tokens + tokens;
        if let Some(usd) = reported_usd {
            usage.reported_usd = Some(usage.reported_usd.unwrap_or(0.0) + usd);
        }
        usage.turns += 1;
        self.save();
    }

    /// Espera `dep` concluir. `Err` com o motivo se ela falhar, sumir ou esta for cancelada.
    async fn wait_dependency(&self, dep: Uuid, cancel: &mut oneshot::Receiver<()>) -> std::result::Result<(), String> {
        let mut bus = self.mgr.subscribe();
        let short = &dep.simple().to_string()[..8];
        loop {
            if self.forced() {
                return Ok(());
            }
            match self.mgr.inner.store.get_task(dep) {
                Ok(Some(task)) => match task.status {
                    TaskStatus::Completed => return Ok(()),
                    TaskStatus::Failed | TaskStatus::Cancelled => {
                        return Err(format!("não rodou: a tarefa anterior {short} não terminou com sucesso"));
                    }
                    TaskStatus::Queued | TaskStatus::Running => {}
                },
                Ok(None) => return Err(format!("não rodou: a tarefa anterior {short} foi apagada")),
                Err(e) => tracing::warn!("falha ao ler a tarefa anterior {dep}: {e:#}"),
            }
            tokio::select! {
                _ = bus.recv() => {}
                _ = self.mgr.inner.force_wake.notified() => {}
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                _ = &mut *cancel => return Err("cancelada enquanto esperava a tarefa anterior".into()),
            }
        }
    }

    /// Retorna (status final, exit code, mensagem de falha).
    async fn execute(
        &mut self,
        program: PathBuf,
        cancel: &mut oneshot::Receiver<()>,
    ) -> anyhow::Result<(TaskStatus, Option<i32>, Option<String>)> {
        // Os adapters leem o diretório de `spec.cwd`; numa worktree ele é outro.
        let mut spec = self.task.spec.clone();
        spec.cwd = self.task.run_dir().to_owned();
        let inv = adapters::build_invocation(&spec, program, &self.turn);
        let mut cmd = Command::new(&inv.program);
        cmd.args(&inv.args)
            .envs(inv.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&spec.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            // Evita que a CLI filha ache que está aninhada numa sessão do Claude Code.
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_ENTRYPOINT");
        // Outra conta do Claude Code: a CLI lê login e histórico da pasta dela.
        if spec.agent == AgentKind::ClaudeCode
            && let Some(home) = spec.account.as_deref().and_then(|a| self.mgr.claude_home_for(a))
        {
            cmd.env("CLAUDE_CONFIG_DIR", home);
        }
        #[cfg(unix)]
        cmd.process_group(0);

        self.emit(EventKind::UserMessage {
            text: self.turn.prompt.clone(),
        });
        let mut child = cmd.spawn()?;
        self.task.started_at = Some(Utc::now());
        self.task.waiting = None;
        self.set_status(TaskStatus::Running);

        let mut stdin = child.stdin.take().expect("stdin piped");
        let prompt = inv.stdin;
        tokio::spawn(async move {
            let _ = stdin.write_all(prompt.as_bytes()).await;
            let _ = stdin.shutdown().await;
        });

        let mut stdout = BufReader::new(child.stdout.take().expect("stdout piped")).lines();
        let mut stderr = BufReader::new(child.stderr.take().expect("stderr piped")).lines();
        let agent = self.task.spec.agent;
        let mut state = ParseState::default();
        let (mut out_open, mut err_open) = (true, true);
        let mut result_error: Option<bool> = None;
        let limit = self.task.spec.timeout_secs;
        let deadline = tokio::time::sleep(Duration::from_secs(u64::from(limit.unwrap_or(0))));
        tokio::pin!(deadline);
        let timed_out = |secs: u32| {
            let span = if secs.is_multiple_of(60) { format!("{} min", secs / 60) } else { format!("{secs} s") };
            Ok((TaskStatus::Failed, None, Some(format!("{} {span} atingido; a CLI foi encerrada", crate::model::TIMEOUT_MARK))))
        };

        while out_open || err_open {
            tokio::select! {
                _ = &mut *cancel => {
                    terminate(&mut child).await;
                    return Ok((TaskStatus::Cancelled, None, None));
                }
                _ = &mut deadline, if limit.is_some() => {
                    terminate(&mut child).await;
                    return timed_out(limit.unwrap_or_default());
                }
                line = stdout.next_line(), if out_open => match line? {
                    Some(line) => {
                        // Sob carga a CLI manda várias linhas de uma vez: grava todas numa transação.
                        self.batching = true;
                        let mut next = Some(line);
                        let mut taken = 0;
                        let mut failed = None;
                        while let Some(line) = next.take() {
                            for ev in adapters::parse_line(agent, &line, &mut state) {
                                if let EventKind::Result { is_error, .. } = &ev {
                                    result_error = Some(*is_error);
                                }
                                self.emit(ev);
                            }
                            taken += 1;
                            if taken < EVENT_BATCH {
                                match ready_now(stdout.next_line()).await {
                                    Some(Ok(Some(line))) => next = Some(line),
                                    Some(Ok(None)) => out_open = false,
                                    Some(Err(e)) => failed = Some(e),
                                    None => {}
                                }
                            }
                        }
                        self.batching = false;
                        self.flush_events();
                        self.mgr.note_formats(agent, crate::formats::FormatSource::Stream, std::mem::take(&mut state.tally));
                        if let Some(e) = failed {
                            return Err(e.into());
                        }
                    }
                    None => out_open = false,
                },
                line = stderr.next_line(), if err_open => match line? {
                    Some(line) if !line.trim().is_empty() => self.emit(EventKind::Stderr { line }),
                    Some(_) => {}
                    None => err_open = false,
                },
            }
        }

        let status = tokio::select! {
            _ = &mut *cancel => {
                terminate(&mut child).await;
                return Ok((TaskStatus::Cancelled, None, None));
            }
            _ = &mut deadline, if limit.is_some() => {
                terminate(&mut child).await;
                return timed_out(limit.unwrap_or_default());
            }
            s = child.wait() => s?,
        };
        let code = status.code();
        Ok(match (status.success(), result_error) {
            (true, Some(true)) => (TaskStatus::Failed, code, None),
            (true, _) => (TaskStatus::Completed, code, None),
            (false, _) => (
                TaskStatus::Failed,
                code,
                Some(format!("processo terminou com {status}")),
            ),
        })
    }

    fn emit(&mut self, kind: EventKind) {
        if let EventKind::RateLimit { limits } = kind {
            self.mgr.record_limits(self.task.spec.agent, self.task.spec.account.clone(), limits, None);
            return;
        }
        if let Some(at) = self.mgr.inner.activity.lock().unwrap().get_mut(&self.task.id) {
            *at = Utc::now();
        }
        let mut changed = false;
        match &kind {
            EventKind::SessionStarted { session_id, model } => {
                self.task.session_id = Some(session_id.clone());
                if let Some(model) = model.as_ref().filter(|m| !m.trim().is_empty()) {
                    self.task.model_used = Some(model.clone());
                }
                changed = true;
            }
            EventKind::Result { text, cost_usd, tokens, model, .. } => {
                if let Some(model) = model.as_ref().filter(|m| !m.trim().is_empty()) {
                    self.task.model_used = Some(model.clone());
                }
                if let Some(turn) = tokens {
                    self.turn_tokens = Some(self.turn_tokens.unwrap_or_default() + *turn);
                }
                if let Some(c) = cost_usd {
                    self.turn_cost = Some(self.turn_cost.unwrap_or(0.0) + c);
                }
                if let Some(t) = text {
                    self.task.summary = Some(t.clone());
                }
                if let Some(turn) = tokens {
                    let sum = self.task.tokens.unwrap_or_default();
                    self.task.tokens = Some(sum + *turn);
                }
                // O custo do turno é calculado no fim dele, em `finish_turn`.
                changed = true;
            }
            _ => {}
        }

        self.seq += 1;
        self.pending.push(TaskEvent {
            task_id: self.task.id,
            seq: self.seq,
            ts: Utc::now(),
            kind,
        });
        if changed {
            self.save();
        } else if !self.batching {
            self.flush_events();
        }
    }

    /// Grava os eventos pendentes numa transação e só então avisa os clientes, para quem buscar
    /// `events?after=` ao receber o aviso já achar o evento no banco.
    fn flush_events(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let events = std::mem::take(&mut self.pending);
        if let Err(e) = self.mgr.inner.store.append_events(&events) {
            tracing::error!(task = %self.task.id, "falha ao gravar {} evento(s): {e:#}", events.len());
        }
        for event in events {
            self.mgr.publish(BusMessage::TaskEvent(event));
        }
    }

    /// Procura a causa da falha nos erros deste turno (stderr, erros e o resultado com erro).
    fn failure_kind(&self) -> Option<crate::model::FailureKind> {
        let events = self.mgr.inner.store.events(self.task.id, None).ok()?;
        let mut text = self.task.summary.clone().unwrap_or_default();
        for event in events.iter().rev().take(200) {
            match &event.kind {
                EventKind::Stderr { line } => text.push_str(&format!("\n{line}")),
                EventKind::Error { message } => text.push_str(&format!("\n{message}")),
                EventKind::Result { text: Some(t), is_error: true, .. } => text.push_str(&format!("\n{t}")),
                EventKind::Raw { line } => text.push_str(&format!("\n{line}")),
                _ => {}
            }
        }
        crate::model::FailureKind::classify(&text)
    }

    fn forced(&self) -> bool {
        self.mgr.inner.forced.lock().unwrap().contains(&self.task.id)
    }

    fn set_waiting(&mut self, reason: Option<WaitReason>) {
        if self.task.waiting != reason {
            self.task.waiting = reason;
            self.save();
        }
    }

    fn set_status(&mut self, status: TaskStatus) {
        self.task.status = status;
        if status != TaskStatus::Queued {
            self.task.waiting = None;
        }
        self.emit(EventKind::Status { status });
        self.save();
    }

    fn save(&mut self) {
        self.flush_events();
        // Fixar e anotar acontecem por fora enquanto a tarefa roda: preserva o que está gravado.
        if let Ok(Some(stored)) = self.mgr.inner.store.get_task(self.task.id) {
            self.task.pinned = stored.pinned;
            self.task.notes = stored.notes;
            self.task.labels = stored.labels;
            self.task.spec.chat = stored.spec.chat;
        }
        if let Err(e) = self.mgr.inner.store.save_task(&self.task) {
            tracing::error!(task = %self.task.id, "falha ao gravar tarefa: {e:#}");
        }
        self.mgr.publish(BusMessage::TaskUpdated(self.task.clone()));
    }
}

/// Quantos níveis a tarefa está abaixo da raiz da árvore (a raiz é 0).
/// Minúscula e sem acento, como a busca, para comparar o texto das regras de etiqueta.
fn fold_text(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
            'ì'..='ï' | 'ĩ' | 'ī' | 'ı' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
            'ś' | 'ş' | 'š' => 's',
            'ù'..='ü' | 'ũ' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            c => c,
        })
        .collect()
}

fn depth(tree: &[Task], task: &Task) -> u32 {
    let mut depth = 0;
    let mut parent = task.parent_id;
    while let Some(id) = parent {
        depth += 1;
        parent = tree.iter().find(|t| t.id == id).and_then(|t| t.parent_id);
        if depth as usize > tree.len() {
            break; // dados corrompidos: não gira para sempre
        }
    }
    depth
}

/// SIGTERM no grupo de processos (a CLI costuma ter filhos), SIGKILL após 5s.
async fn terminate(child: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // SAFETY: kill(2) com pid negativo sinaliza o grupo criado via process_group(0).
        unsafe {
            libc::kill(-(pid as i32), libc::SIGTERM);
        }
        if tokio::time::timeout(Duration::from_secs(5), child.wait())
            .await
            .is_ok()
        {
            return;
        }
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    let _ = child.kill().await;
}

/// libgit2 é síncrona; não pode segurar uma thread do runtime.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> std::result::Result<T, GitError> + Send + 'static,
) -> Result<T> {
    Ok(tokio::task::spawn_blocking(f).await.map_err(anyhow::Error::from)??)
}

/// Início (UTC) do período de `days` dias locais, contando o de hoje, no fuso `tz` (minutos).
fn usage_since(days: u32, tz: i32) -> chrono::DateTime<Utc> {
    let days = days.clamp(1, 366);
    let offset = chrono::Duration::minutes(tz.into());
    let local_today = (Utc::now() + offset).date_naive();
    let start = local_today - chrono::Days::new(u64::from(days - 1));
    start.and_hms_opt(0, 0, 0).expect("meia-noite").and_utc() - offset
}

fn env_binaries() -> HashMap<AgentKind, PathBuf> {
    AgentKind::ALL
        .iter()
        .filter_map(|&k| std::env::var_os(binary_env_var(k)).map(|p| (k, PathBuf::from(p))))
        .collect()
}

fn binary_env_var(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::ClaudeCode => "AV_CLAUDE_BIN",
        AgentKind::Codex => "AV_CODEX_BIN",
        AgentKind::Omp => "AV_OMP_BIN",
    }
}

fn expand_home(path: &str) -> PathBuf {
    let path = path.trim();
    if let Some(rest) = path.strip_prefix("~")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest.trim_start_matches('/'));
    }
    PathBuf::from(path)
}

/// Soma o tamanho dos arquivos sob `dir` sem seguir links; para depois de `limit` entradas.
fn dir_size(dir: &Path, limit: usize) -> (u64, bool) {
    let mut total = 0u64;
    let mut seen = 0usize;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > limit {
                return (total, true);
            }
            let Ok(meta) = entry.path().symlink_metadata() else { continue };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                total += meta.len();
            }
        }
    }
    (total, false)
}
