//! Ciclo de vida das tarefas: delega para a CLI, acompanha a saída,
//! persiste eventos e publica tudo no barramento.
//!
//! Um `impl Manager` por assunto: `runner` (o `Runner`: esperas, execução da CLI, eventos e fim do
//! turno), `live` (o processo vivo do Claude Code, ADR 0028), `tasks` (ciclo de vida),`task_data` (consulta e manutenção), `delegation`, `projects` (e
//! worktrees), `delivered` e `build_cleanup` (as worktrees que o daemon encerra ou limpa sozinho, ADR 0121), `triage` (o Coveiro, ADR 0124), `presets`, `services` (configurações da janela Serviços), `accounts`, `sessions` (indexação e comms), `limits`,
//! `awake` (o computador não dorme com um agent trabalhando), `login` (login das CLIs, a pedido), `problems` (o que não está bem, ADR 0110), `settings`,
//! `subtask_limits` (os limites de subtarefas que o usuário
//! muda) e `stats`. Método usado por outro arquivo fica `pub(super)`, não mais aberto que isso.
//!
//! # Regras das tarefas
//!
//! - **Do usuário:** `pinned`, `notes`, `labels` (`annotate`; etiquetas normalizadas por
//!   `normalize_labels`, regra que o app repete em `lib/labels.ts`) e `meta` (`set_meta`, com namespace
//!   opcional; regras em `validate_meta`). Cada lado grava só o que é seu, numa
//!   transação: o usuário por `Store::update_task` (parte do que está no banco) e o `Runner` e as ações
//!   de worktree por `Store::save_task_state` (mantém os três e a marca `chat` do banco), então o fim da
//!   tarefa não apaga o que foi marcado enquanto ela rodava e uma anotação não volta o estado para trás.
//!   Não use `Store::save_task` numa tarefa que já existe. O reenvio copia as etiquetas e o `meta`. Etiquetas automáticas: `LabelRule` (chave `label_rules` em
//!   `settings`), aplicadas no `submit_inner` só sem pai.
//! - **Envio de cliente** (`submit_with`, `SubmitOptions`): `meta` inicial e `client_ref` (idempotente:
//!   o mesmo devolve a tarefa existente). A checagem e a gravação ficam sob `Inner.claims` (chave tirada do
//!   `client_ref`), e o índice único `tasks_client_ref` garante o mesmo no banco. Só a tarefa enviada tem
//!   `client_ref`: reenvio, repetição, revisão e subtarefas não copiam (`submit_inner` passa vazio).
//! - **Feed de mudanças** (`changes`, `trim_changes`): `Store::upsert_task`, o único lugar que grava uma
//!   tarefa, acrescenta a linha em `task_changes` na mesma transação quando ela nasce ou muda de estado;
//!   `delete_task` grava `deleted`. Fim de turno não tem linha própria (passa por `queued`/`running`).
//!   Retenção de 7 dias e 100 000 linhas, podada no `prune` e em `trim_changes`. Não substitui o barramento.
//! - **Chats do painel** (`TaskSpec.chat`): o daemon filtra `chat = Some(false)` quando a query não traz
//!   `chat`, então listas, contagens e CSV ficam sem eles; `promote_chat` desliga a marca.
//! - **Envio** (`prepare_spec`, também usado pela prévia `preview`): copia o preset (`role`,
//!   `instructions`, `delegates_to`) e acrescenta as `instructions` do projeto mais
//!   específico que contém a pasta, então editar um preset nunca muda tarefas existentes. Critérios de
//!   aceite (`criteria`) vão normalizados para as instruções, sem repetir no reenvio, e para o prompt da
//!   revisão. Conta, modelo e esforço que ninguém pediu saem de `settle_choice` (`run_choice`, ADR 0065): quem monta um
//!   `TaskSpec` deixa `None` e não repete a regra. `SubmitOptions::settled` é de quem reenvia uma spec já resolvida.
//! - **Esperas antes de abrir a CLI**, nesta ordem, cada uma gravada em `Task.waiting` (`WaitReason`) e
//!   limpa quando ela sai da fila: horário (`start_at`, só no primeiro turno, relendo o relógio a cada minuto; `repeat_daily` cria a
//!   próxima com `schedule_next`), dependência (`after`: bus + checagem a cada 2 s; se a anterior falhar, sem tentativa
//!   automática por vir, a tarefa é cancelada sem abrir a CLI), pausa do projeto (`Project.paused`, conferida de novo com a vaga na mão; subtarefas sem item não param) e vaga
//!   (`Limits.max_running`: um `Semaphore` FIFO por projeto em `slot_for`; subtarefas não entram na fila, o
//!   pai ocupa a vaga). `start_now` marca a tarefa em `forced` e acorda o `Runner` (`force_wake`), que pula
//!   todas.
//! - **Eventos:** `Runner::emit` junta em `pending` e `flush_events` grava numa transação e só depois
//!   publica no bus; as linhas já prontas no stdout (até `EVENT_BATCH`) entram na mesma transação, e `save`
//!   grava os pendentes antes.
//! - **Estado:** `Task.status` é o estado do trabalho, e não da CLI (ADR 0021). `is_idle` (nenhum turno em
//!   andamento, com ou sem o processo vivo do Claude Code aberto) decide o que mexe na conversa; `is_settled` (o trabalho acabou), o que depende do fim: `after`, revisão,
//!   `wait`, avisos, webhook, mesclar e descartar; `succeeded`, quem terminou bem. Todo fim de turno passa por
//!   `Manager::close_turn` (`review` com a worktree própria aberta, `waiting`/`blocked` com entregas abertas), e mesclar ou descartar grava a worktree e o
//!   `completed` juntos (`close_worktree`). Vagas (`max_active`, `slots`, ADR 0023) contam só as subtarefas
//!   rodando fora de `wait`; as outras invocadas esperam na fila, por ordem de chegada.
//! - **Fim do turno:** `failure_kind` classifica a falha (`FailureKind::classify`); `timeout_secs` encerra
//!   a CLI com `TIMEOUT_MARK` (vira `FailureKind::Timeout`); na sessão viva, vale por turno e começa pelo
//!   `interrupt`. Em `review` e com `review_with`,
//!   `start_review` cria a subtarefa de revisão com o diff. Falha no primeiro turno com
//!   `auto_retry` chama `schedule_auto_retry` (espera `retry_delay_secs` × tentativa e reenvia com uma
//!   tentativa a menos).
//! - **Confere e depois age:** `send_message` e `delegate` seguram `Inner.claims` (por tarefa e por
//!   árvore) da checagem até a tarefa estar em `running` ou gravada; sem isso dois pedidos juntos abrem
//!   duas CLIs na mesma sessão ou furam os limites da árvore. Operação nova desse tipo usa a mesma trava.
//! - **Esperas pelo barramento:** quem espera outra tarefa ou o projeto só relê o banco quando a
//!   mensagem é sobre o que espera (`task_changed`, `projects_changed`), não a cada evento.
//! - **Ordem das travas** (`Inner.claims`, não reentrante): o bot (o teto de execuções por evento,
//!   `manager/bots.rs`), depois o projeto do terminal ou `client_ref`, depois a
//!   tarefa de cima (a raiz, o pai), depois a filha, por fim o item planejado. Quem cancela ou entrega segura
//!   uma tarefa de cada vez. `running`, `merging`, `live` e `limits` são folhas: ninguém pega `claims` com uma delas na
//!   mão. Quem fecha um processo vivo segurando `claims` (terminal, mesclar, apagar) espera a árvore sair; o dono
//!   do processo (`live::Actor`) nunca espera `claims` no laço dele: abrir o turno da CLI roda à parte.
//! - **Sessão viva do Claude Code** (`live`, ADR 0028): um processo por tarefa, aberto no primeiro turno e
//!   mantido entre os turnos, no mapa `live`, separado de `running`. Só o `Manager` escreve no stdin, e nunca duas
//!   mensagens sem um `result` entre elas, fora o que entra no meio do turno: o "enviar agora" da fila (`Control::SendNow`, ADR 0030) e a mensagem com `enter_turn`
//!   (ADR 0073). Todo turno, pedido pelo daemon ou aberto pela CLI (`open_cli_turn`), passa por `Store::start_turn` e por `close_turn`, que acontece uma vez, com a CLI quieta
//!   (um `result` sem comando em segundo plano vivo); até lá a tarefa fica `running`, com `WaitReason::Background`
//!   enquanto só o segundo plano roda. A entrega do turno é confirmada pelo `command_lifecycle` (ou o eco) da
//!   mensagem. Com o processo vivo, o `cancel` manda `interrupt`, e o token do MCP é o do processo, não o do
//!   turno. O processo fecha por ociosidade, por excesso, ao abrir o terminal, ao mesclar ou descartar, ao apagar,
//!   ao reabrir e no desligamento. As regras estão no `//!` de `live.rs`.
//! - **Entregas** (`deliveries`, ADR 0022): o resultado de toda subtarefa invocada por `delegate`/`send` vai a
//!   quem a invocou. As regras estão no `//!` de `manager/deliveries.rs`.
//! - **Esperas** (`watches`, ADR 0079): uma conversa acompanha uma tarefa que não delegou e é acordada quando ela para. Não mudam o
//!   estado de quem espera. As regras estão no `//!` de `manager/watches.rs`.
//! - **Orquestração direta** (`direct`, ADR 0076): a tarefa raiz que propõe o plano e, aprovada, vira a coordenadora dele. Até lá
//!   `check_tree_room` e `can_delegate` a recusam. As regras estão no `//!` de `manager/direct.rs`.
//! - **Painéis com erro** (ADR 0066): o fim do turno confere os painéis da resposta e pode abrir outro para o agent
//!   corrigir. As regras estão no `//!` de `manager/panels.rs`.
//! - **Desligamento:** `Manager::shutdown` pede `end_session` aos processos vivos, encerra as CLIs pela árvore de
//!   processos (`process::Tree`: o grupo no Unix, o Job Object no Windows) e liga `stopping`; o
//!   `Runner` para sem gravar o fim do turno, e a tarefa fica `running` para a subida seguinte.
//! - **Subida do daemon:** `build` marca como falha (`interrupted`) o que rodava quando ele caiu, menos as
//!   agendadas que não começaram; `serve` encerra as CLIs que sobraram (`stop_leftovers`, em `manager/leftovers.rs`) e só então chama
//!   `resume_scheduled`, `resume_deliveries` e, com `Limits.resume_interrupted`, `resume_interrupted` (manda `RESUME_MESSAGE` pela
//!   sessão).

mod accounts;
mod agent_helpers;
pub use agent_helpers::{AgentHelpers, AgentHelpersPatch};
mod app_settings;
mod avatars;
pub mod awake;
mod bots;
mod browse;
mod build_cleanup;
mod chat;
mod chat_commands;
mod cli_subagents;
mod code_mode;
mod context_items;
mod code_workspace;
mod api_tokens;
mod compaction;
mod connections;
mod delegation;
mod delivered;
mod deliveries;
mod bot_registry;
pub mod hub;
mod history_retention;
mod conversation_links;
mod jobs;
mod leftovers;
mod limit_resume;
pub use limit_resume::LIMIT_MESSAGE;
mod limits;
mod live;
mod local_images;
mod login;
mod machines;
mod orchestration_profiles;
mod packages;
mod panels;
mod plugin_usage;
mod preferences;
mod presets;
mod problems;
mod project_clone;
mod remote_code;
mod remote_inbox;
pub use remote_inbox::{NamedGrant, Refusal};
mod projects;
mod questions;
mod remote_tasks;
pub use questions::{MAX_WAIT as QUESTION_WAIT_MAX, QuestionWait};
mod workspaces;
mod run_choice;
mod review_checks;
mod runner;
mod schedules;
mod pulls;
mod assistant;
mod direct;
mod services;
mod session_ops;
mod sessions;
mod settings;
mod slots;
mod stats;
mod subtask_limits;
mod suggestions;
pub use suggestions::SUGGESTED_META;
pub use subtask_limits::{PinnedLimits, SubtaskLimit, SubtaskLimits, SubtaskLimitsPatch};
mod task_data;
mod tasks;
mod terminal;
mod triage;
mod turn_notes;
mod vault;
mod service_prefs;
mod waits;
mod watches;
pub use watches::{Watching, title as watch_title};
mod work;
mod workflows;
mod worktree_include;

pub use deliveries::Reader;
pub use live::PermissionAnswer;
pub use terminal::TerminalTurn;
pub use chat_commands::CommandWorkflow;
pub use workflows::{
    CodeJob, CodeKey, CodeOutcome, ConfirmAnswer, ExternalRequest, ExternalResult, ExternalStep, Opened, WorkflowFile, WorkflowInfo, WorkflowOrigin, WorkflowRequest,
    WorkflowRunDetail, WorkflowSteps, WorkflowWait,
};
pub use services::{ServiceReply, ServiceRunner, TaskServices};
pub use code_workspace::WorkspaceImport;
pub use browse::{DirEntry, DirListing, FoundProject, ProjectDiscovery};
pub use stats::EstimateQuery;
pub use avatars::MAX_AVATAR_BYTES;
pub use conversation_links::{PullRound, links_enabled};
pub use project_clone::{CLONE_JOB, CLONE_SCOPE, CloneOptions, FETCH_JOB};
pub use connections::TOOL_CALLS_DAYS;
pub use packages::{Delivery, PackageState};
pub use chat::{BINARY_MIME, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS, MAX_QUEUE, MAX_TITLE_CHARS, MessageOptions};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use chrono::Utc;
use tokio::process::Command;
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

use crate::cache::TtlCache;
use crate::adapters::Orchestration;
use crate::git::GitError;
use crate::integrations::{Integrations, RepoStatus};
use crate::model::{AgentInfo, AgentKind, Autonomy, BusMessage, DeliveryReason, Project, TaskStatus};
use crate::store::Store;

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
    #[error("serviço não encontrado: {0}")]
    ServiceNotFound(Uuid),
    #[error("conexão não encontrada: {0}")]
    ConnectionNotFound(String),
    #[error("skill não encontrada: {0}")]
    SkillNotFound(String),
    #[error("job não encontrado: {0}")]
    JobNotFound(Uuid),
    #[error("bot ou vínculo não encontrado: {0}")]
    BotNotFound(Uuid),
    /// Agendamento que não existe (`crate::schedules`).
    #[error("agendamento não encontrado: {0}")]
    ScheduleNotFound(Uuid),
    /// Item da lista de preferências (`crate::preferences`).
    #[error("preferência não encontrada: {0}")]
    PreferenceNotFound(Uuid),
    /// Workflow (pelo nome) ou execução de workflow (pelo id) que não existe.
    #[error("{0}")]
    WorkflowNotFound(String),
    /// Apagar um vínculo que algum bot usa; a mensagem diz quais.
    #[error("{0}")]
    LinkInUse(String),
    /// O modelo pedido está na lista de bloqueados do usuário (`Manager::blocked_models`).
    #[error("{0}")]
    ModelBlocked(String),
    #[error("{0}")]
    PublishWarn(String),
    /// Não dá para saber de que commit a worktree da tarefa parte agora (`git::start_point`).
    #[error(transparent)]
    StartUnknown(GitError),
    /// Não dá para abrir um turno na tarefa; o motivo vira o `reason_code` da entrega retida. Para o cliente é
    /// um `invalid`.
    #[error("{1}")]
    Refused(DeliveryReason, String),
    #[error("{0}")]
    Conflict(String),
    /// O pedido de permissão não está aberto: já foi decidido (pelo usuário, pelo prazo, pela CLI) ou nunca existiu
    /// nesta tarefa (ADR 0028).
    #[error("{0}")]
    PermissionNotOpen(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl ManagerError {
    /// Nome estável do erro, para um cliente tratar ou traduzir sem depender do texto (que é em
    /// português e pode mudar). Vai em `code` nas respostas de erro da API.
    pub fn code(&self) -> &'static str {
        match self {
            ManagerError::NotFound(_) => "task_not_found",
            ManagerError::Invalid(_) | ManagerError::Refused(..) => "invalid",
            ManagerError::NotRunning(_) => "task_not_running",
            ManagerError::Busy(_) => "task_busy",
            ManagerError::ProjectNotFound(_) => "project_not_found",
            ManagerError::PresetNotFound(_) => "preset_not_found",
            ManagerError::ServiceNotFound(_) => "service_not_found",
            ManagerError::ConnectionNotFound(_) => "connection_not_found",
            ManagerError::SkillNotFound(_) => "skill_not_found",
            ManagerError::JobNotFound(_) => "job_not_found",
            ManagerError::BotNotFound(_) => "bot_not_found",
            ManagerError::ScheduleNotFound(_) => "schedule_not_found",
            ManagerError::PreferenceNotFound(_) => "preference_not_found",
            ManagerError::WorkflowNotFound(_) => "workflow_not_found",
            ManagerError::LinkInUse(_) => "link_in_use",
            ManagerError::ModelBlocked(_) => "model_blocked",
            ManagerError::PublishWarn(_) => "publish_warn",
            ManagerError::StartUnknown(_) => "start_unknown",
            ManagerError::Conflict(_) => "conflict",
            ManagerError::PermissionNotOpen(_) => "permission_not_open",
            ManagerError::Internal(_) => "internal",
        }
    }
}

impl From<GitError> for ManagerError {
    fn from(e: GitError) -> Self {
        match e {
            GitError::Invalid(m) => ManagerError::Invalid(m),
            GitError::Conflict(m) => ManagerError::Conflict(m),
            GitError::StartUnknown => ManagerError::StartUnknown(e),
            GitError::Other(e) => ManagerError::Internal(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, ManagerError>;

#[derive(Clone)]
pub struct Manager {
    inner: Arc<Inner>,
}

/// Consulta síncrona do hospedeiro antes de persistir uma tarefa ou mesclar sua worktree.
/// O callback não pode fazer mutações no Manager (o chamador pode estar com claims).
pub type TaskGate = dyn Fn(&crate::model::TaskSpec, Option<Uuid>, Option<Uuid>) -> std::result::Result<(), String> + Send + Sync;

/// Transições de serviços para o hospedeiro. Não expõe o comando nem o log.
#[derive(Clone)]
pub struct ServiceTransition {
    pub project: Uuid,
    pub service: Uuid,
    pub status: &'static str,
    pub code: Option<i32>,
}

type DefaultPlugins = dyn Fn(Option<Uuid>) -> Vec<String> + Send + Sync;

type FolderInUse = dyn Fn(&str) -> bool + Send + Sync;

struct Inner {
    service_transitions: broadcast::Sender<ServiceTransition>,
    default_plugins: OnceLock<Arc<DefaultPlugins>>,
    task_gate: OnceLock<Arc<TaskGate>>,
    store: Store,
    bus: broadcast::Sender<BusMessage>,
    running: Mutex<HashMap<Uuid, oneshot::Sender<()>>>,
    /// Processo vivo do Claude Code de cada tarefa (ADR 0028), com ou sem turno: separado de `running`, que é o
    /// turno. Trava folha, como `running` ([`live`]).
    live: Mutex<live::LiveMap>,
    /// Workflows: as definições em andamento, a pasta e a porta dos passos externos.
    workflows: workflows::State,
    /// Tarefas com um turno aberto no terminal (ADR 0019); também estão em `running`.
    terminal_turns: Mutex<HashMap<Uuid, terminal::SharedMark>>,
    /// Tarefas na fila que o usuário mandou começar já, furando as esperas.
    forced: Mutex<std::collections::HashSet<Uuid>>,
    /// Tarefas que falharam e esperam o reenvio automático ([`watches`]). Trava folha, fora o banco.
    retrying: Mutex<std::collections::HashSet<Uuid>>,
    /// Desde quando o último commit de cada pull request esperado está lá ([`watches::Bare`]).
    bare_pulls: Mutex<watches::Bare>,
    /// A mensagem da fila que o usuário mandou entregar já (ADR 0030), por tarefa: o `Runner` da sessão viva a
    /// escreve no meio do turno se ela ainda é a primeira da fila. Trava folha.
    send_now: Mutex<HashMap<Uuid, Uuid>>,
    /// Quem pediu o cancelamento de cada tarefa que está parando, até o fim do turno dela. Trava folha.
    cancelled_by: Mutex<HashMap<Uuid, crate::model::CancelledBy>>,
    /// Hora do último evento de cada tarefa com a CLI aberta (para achar agent parado).
    activity: Mutex<HashMap<Uuid, chrono::DateTime<Utc>>>,
    /// Os servidores MCP que não abriram no processo vivo de cada tarefa ([`turn_notes`]). Trava folha.
    mcp_down: Mutex<HashMap<Uuid, Vec<crate::turn_notes::NotedServer>>>,
    force_wake: tokio::sync::Notify,
    /// Avisa os `wait` de que chegou uma nota urgente (`notify_parent`).
    urgent_notes: tokio::sync::Notify,
    /// Chegou algo das subtarefas desta tarefa: o `Runner` da sessão viva dela confere (ADR 0093).
    mail: broadcast::Sender<Uuid>,
    /// Respostas do assistente ou de um bot lidas por `question_status` ou `question_wait`, à espera de entrar no log. Trava folha.
    read_answers: Mutex<HashMap<Uuid, Vec<crate::model::EventKind>>>,
    /// Tarefas com um `wait` aberto, e quantos: o que chega sai na resposta dele, e não no meio do turno. Trava folha.
    in_wait: Mutex<HashMap<Uuid, usize>>,
    /// O pedido para o computador não dormir ([`awake`]).
    awake: awake::Shared,
    /// Pais parados com um achado grave esperando o prazo de juntar ([`Limits::finding_group_ms`]). Trava folha.
    waking: Mutex<std::collections::HashSet<Uuid>>,
    /// Os arquivos da worktree como cada revisor os leu ([`work`], `finish_review`). Trava folha.
    review_seen: Mutex<HashMap<Uuid, work::ReviewSeen>>,
    /// O que os plugins acharam no diff de cada tarefa ([`review_checks`]).
    review_checks: Mutex<review_checks::Kept>,
    /// Caminhos explícitos das CLIs (env `AV_CLAUDE_BIN` / `AV_CODEX_BIN` ou testes).
    binaries: HashMap<AgentKind, PathBuf>,
    /// Onde ficam as worktrees das tarefas.
    worktrees: PathBuf,
    /// Biblioteca de skills (decisão 0013).
    skills_dir: std::sync::RwLock<PathBuf>,
    /// Onde nascem os projetos clonados e onde ficam os espelhos deles (ADR 0047).
    clone_dirs: std::sync::RwLock<project_clone::CloneDirs>,
    /// Pasta dos anexos das mensagens (uma subpasta por tarefa).
    attachments_dir: std::sync::RwLock<PathBuf>,
    /// Imagens enviadas para avatar de preset ou bot ([`avatars`]).
    avatars_dir: std::sync::RwLock<PathBuf>,
    /// A foto de fundo do app ([`app_settings`]).
    app_wallpaper_dir: std::sync::RwLock<PathBuf>,
    /// Uma mudança das preferências da interface ou da foto por vez ([`app_settings`]).
    saving_app_settings: Mutex<()>,
    /// Listar modelos abre a CLI (o Claude Code sobe inteiro); o catálogo muda pouco.
    models: TtlCache<(AgentKind, Option<String>), Vec<crate::ModelInfo>>,
    /// `<cli> --version`: abrir a CLI demora e a versão muda raramente.
    versions: TtlCache<AgentKind, String>,
    /// O que as conferências das CLIs acharam e a porta dos fatos do daemon ([`Manager::problems`]).
    problems: problems::State,
    /// Quem roda os serviços: o daemon.
    service_runner: OnceLock<Arc<dyn ServiceRunner>>,
    /// Um serviço ou um terminal roda na pasta ([`Manager::set_folder_watch`]).
    folder_in_use: OnceLock<Box<FolderInUse>>,
    /// O que já foi conferido das worktrees entregues ([`delivered`]).
    delivered: Mutex<delivered::Checks>,
    /// Uma limpeza de build por vez ([`build_cleanup`]).
    cleaning_builds: Mutex<()>,
    /// Status de repositórios grandes demora; várias janelas pedem o mesmo projeto.
    git: TtlCache<Uuid, Option<crate::GitInfo>>,
    /// Quem atende as capacidades (issues, PRs, CI...): os plugins, que o daemon registra.
    providers: Arc<crate::providers::Providers>,
    integrations: Arc<Integrations>,
    /// Só o estado remoto. O git local tem seu próprio cache e invalidação.
    repos: TtlCache<(), Vec<RepoStatus>>,
    /// Endpoint MCP do daemon (sem o id da tarefa); vazio enquanto ninguém ligou a orquestração.
    orchestration: OnceLock<Orchestration>,
    /// O `av` da ponte do Antigravity ([`Manager::set_agy_bridge`]).
    agy_bridge: OnceLock<PathBuf>,
    /// Token de cada tarefa no `/mcp/{id}`, só em memória: criado quando o turno abre e apagado
    /// quando ele acaba e no desligamento ([`Manager::task_token_matches`]).
    task_tokens: Mutex<HashMap<Uuid, String>>,
    /// Os limites em uso ([`Manager::limits`]). Os de subtarefas mudam com o daemon no ar ([`subtask_limits`]): leia na
    /// hora de conferir. Trava folha.
    limits: std::sync::RwLock<Limits>,
    /// Os da subida: o ambiente e o padrão, sem o que o usuário salvou.
    startup_limits: Limits,
    /// Uma mudança dos limites de subtarefas por vez.
    saving_limits: Mutex<()>,
    /// Uma mudança das preferências por vez (`preferences.rs`).
    saving_preferences: Mutex<()>,
    /// Vagas por projeto (ou pasta fora de projetos) quando `limits.max_running` existe.
    slots: Mutex<HashMap<String, Arc<tokio::sync::Semaphore>>>,
    /// Tarefas do usuário que este reinício interrompeu e que podem continuar pela sessão.
    interrupted: Mutex<Vec<Uuid>>,
    /// Tarefas concluídas nesta subida com mensagens na fila: nenhum fim de turno as mandaria
    /// ([`Manager::resume_scheduled`]).
    stranded: Mutex<Vec<Uuid>>,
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
    /// O que já foi lido dos subagentes das tarefas ([`cli_subagents`]).
    cli_subagents: cli_subagents::SubagentCache,
    /// Pastas do Claude Code achadas sozinhas (a principal primeiro), para o modo automático.
    claude_detected: Mutex<Vec<PathBuf>>,
    /// Apelidos das contas do Claude Code, pelo nome da conta.
    claude_labels: Mutex<HashMap<String, String>>,
    /// Pasta onde o statusline do Claude Code deixa os limites de cada conta ([`crate::statusline`]).
    limits_dir: OnceLock<PathBuf>,
    /// As ações de um central em andamento ([`remote_inbox`]).
    inbox_running: remote_inbox::Running,
    /// Os commits que o central manda e busca ([`remote_code`]).
    code: remote_code::Transfers,
    grants_epoch: std::sync::atomic::AtomicU64,
    /// Uma passada do indexador por vez.
    scan_lock: tokio::sync::Mutex<()>,
    session_lifecycle: Mutex<HashMap<crate::model::SessionRef, sessions::SessionLifecycle>>,
    /// Operações em segundo plano pedidas pelo usuário (decisão 0017).
    jobs: crate::jobs::Jobs,
    /// Uma decisão por tarefa (ou por árvore) de cada vez: quem confere o estado e depois age segura
    /// a trava da chave entre as duas coisas ([`KeyLocks`]).
    claims: KeyLocks,
    verifying: KeyLocks,
    /// Tarefas com a worktree sendo mesclada ou descartada: ninguém abre um turno nelas até o fim.
    merging: Mutex<std::collections::HashSet<Uuid>>,
    /// Vagas das subtarefas ([`slots`]).
    subtask_slots: Arc<slots::Slots>,
    /// Árvore de processos da CLI de cada tarefa com ela aberta (o grupo, ou o Job Object no Windows),
    /// para o desligamento do daemon.
    children: Mutex<HashMap<Uuid, crate::process::Tree>>,
    /// O daemon está desligando: os `Runner` param de gravar e as tarefas ficam como estavam, para a
    /// próxima subida marcá-las como interrompidas.
    stopping: std::sync::atomic::AtomicBool,
}

/// Travas por chave: chaves diferentes nunca esperam uma pela outra, e a chave sai do conjunto quando
/// ninguém a segura. Serve para trechos curtos e síncronos do tipo "confere e depois age" (continuar uma
/// tarefa, delegar dentro de uma árvore). Não é reentrante, e a ordem de aquisição está no `//!` do módulo.
#[derive(Default)]
struct KeyLocks {
    held: Mutex<std::collections::HashSet<Uuid>>,
    freed: std::sync::Condvar,
}

struct KeyGuard<'a> {
    locks: &'a KeyLocks,
    key: Uuid,
}

impl KeyLocks {
    fn try_lock(&self, key: Uuid) -> Option<KeyGuard<'_>> {
        self.held().insert(key).then(|| KeyGuard { locks: self, key })
    }

    fn lock(&self, key: Uuid) -> KeyGuard<'_> {
        if !self.held().insert(key) {
            // Quem espera aqui pode estar numa task do runtime (o MCP delegando).
            crate::store::off_runtime(|| {
                let mut held = self.held();
                while !held.insert(key) {
                    held = self.freed.wait(held).unwrap_or_else(|p| p.into_inner());
                }
            });
        }
        // Só com a chave na mão: um guarda criado antes soltaria a de outro se a espera entrasse em pânico.
        KeyGuard { locks: self, key }
    }

    fn held(&self) -> std::sync::MutexGuard<'_, std::collections::HashSet<Uuid>> {
        self.held.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Drop for KeyGuard<'_> {
    fn drop(&mut self) {
        self.locks.held().remove(&self.key);
        self.locks.freed.notify_all();
    }
}

/// Quanto o desligamento espera as CLIs saírem com `SIGTERM` antes do `SIGKILL` (no Windows, quanto
/// espera os processos sumirem depois do `TerminateJobObject`).
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

/// Janela do laço quente do indexador: sessões com o arquivo mexido nos últimos 10 min.
pub const HOT_SESSION_SECS: i64 = 10 * 60;

/// Chave em `settings` dos últimos limites de uso.
const USAGE_LIMITS_KEY: &str = "usage_limits";

/// Apelidos de uma configuração de contas, pelo nome da conta.
fn claude_labels(setting: &crate::model::ClaudeAccountsSetting) -> HashMap<String, String> {
    setting
        .folders
        .iter()
        .filter_map(|f| Some((crate::sessions::claude_account(Path::new(&f.path)), f.label.clone()?)))
        .collect()
}

/// O resumo da tarefa que o daemon caiu com ela aberta ([`Manager::build`]); o motor de workflows o reconhece.
const INTERRUPTED_SUMMARY: &str = "interrompida: o daemon foi reiniciado";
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

/// Estado local e remoto de um projeto cadastrado, quando o provedor dele resume o repositório.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProjectRepoStatus {
    pub project: Project,
    pub git: Option<crate::GitInfo>,
    pub remote: RepoStatus,
}

/// Limites do gerenciador e validade do cache do estado dos repositórios.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Limits {
    /// Quais dos limites de subtarefas o ambiente define ([`subtask_limits`]).
    #[serde(skip)]
    pub pinned: PinnedLimits,
    /// Níveis de subtarefa abaixo da tarefa do usuário (`AV_MAX_DEPTH`).
    pub max_depth: u32,
    /// Subtarefas rodando ao mesmo tempo, por árvore; as outras esperam na fila (`AV_MAX_SUBTASKS`).
    pub max_active: usize,
    /// Subtarefas criadas por árvore dentro da janela [`Limits::tree_tasks_window_hours`]; nas tarefas dos
    /// terminais, por sessão (`AV_MAX_TREE_TASKS`). Contém laço de delegação, não dá vida útil à árvore.
    pub max_tree_tasks: usize,
    /// Horas para trás em que uma subtarefa criada conta em [`Limits::max_tree_tasks`]
    /// (`AV_TREE_TASKS_WINDOW_HOURS`); `0` conta todas.
    #[serde(default)]
    pub tree_tasks_window_hours: u32,
    /// Esperas abertas por conversa (`AV_MAX_WATCHES`, ADR 0079); `0` tira as ferramentas.
    #[serde(default)]
    pub max_watches: u32,
    /// Turnos que os achados graves de uma subtarefa abrem em quem a delegou, se ele está parado
    /// (`AV_MAX_FINDING_WAKES`, ADR 0093); `0` deixa o achado para o próximo turno.
    #[serde(default)]
    pub max_finding_wakes: u32,
    /// Quanto o primeiro achado grave espera por outros antes de abrir o turno, em milissegundos.
    #[serde(skip)]
    pub finding_group_ms: u64,
    /// Supervisão das tarefas de um plano, por coordenadora e item.
    pub work_retries: u8,
    pub work_corrections: u8,
    pub work_timeout_secs: Option<u32>,
    pub work_fallback_preset: Option<Uuid>,
    /// Tarefas do usuário rodando ao mesmo tempo por projeto (`AV_MAX_RUNNING`); as outras
    /// esperam na fila, na ordem de envio. `None`: sem limite.
    #[serde(default)]
    pub max_running: Option<usize>,
    /// Espera antes de cada tentativa automática, multiplicada pelo número da tentativa
    /// (`AV_RETRY_DELAY`, em segundos).
    pub retry_delay_secs: u64,
    /// Apaga sozinho, uma vez por dia, as tarefas encerradas há mais destes dias (`AV_PRUNE_DAYS`).
    pub prune_days: Option<u32>,
    /// Ao subir, continua sozinho as tarefas do usuário que o reinício interrompeu (`AV_RESUME_INTERRUPTED`).
    #[serde(default)]
    pub resume_interrupted: bool,
    /// Validade do estado remoto dos repositórios (`AV_REPO_STATUS_SECS`, em segundos).
    pub repo_status_secs: u64,
    /// Processos vivos das CLIs abertos ao mesmo tempo (`AV_LIVE_SESSIONS`, ADR 0028); `0` volta ao
    /// processo por turno. `Limits::default()`, o dos testes, deixa desligada: as CLIs falsas que não falam o
    /// protocolo continuam no modo por turno. Sem a variável, [`Limits::from_env`] liga com
    /// [`LIVE_SESSIONS`].
    pub live_sessions: usize,
    /// Segundos sem turno até o processo vivo de uma tarefa fechar (`AV_LIVE_IDLE_SECS`).
    pub live_idle_secs: u64,
    /// Prazo, em segundos, da espera pelos comandos em segundo plano depois do fim do turno da CLI
    /// (`AV_LIVE_BACKGROUND_SECS`): passado, o daemon os encerra e assenta o turno.
    pub live_background_secs: u64,
    /// Segundos que uma pergunta do agent espera o usuário (`AV_PERMISSION_TIMEOUT_SECS`,
    /// ADR 0028): passado, a ferramenta é negada com "sem resposta do usuário".
    pub permission_timeout_secs: u64,
    /// Execuções que um bot abre por hora a partir de eventos (PR, tarefa que falhou, work item novo), contadas sob a
    /// trava do bot (`AV_BOT_RUNS_PER_HOUR`); acima disso o disparo é recusado e fica no histórico. `0`: sem teto.
    #[serde(default)]
    pub bot_runs_per_hour: u32,
    /// Mudanças que o assistente executa por hora sem o clique do usuário, por conversa
    /// (`AV_ASSISTANT_ACTIONS_PER_HOUR`, ADR 0039); acima disso a ferramenta recusa com o motivo. `0`: sem teto.
    #[serde(default)]
    pub assistant_actions_per_hour: u32,
}

/// Padrão de [`Limits::tree_tasks_window_hours`].
pub const TREE_TASKS_WINDOW_HOURS: u32 = 24;

/// Padrão de [`Limits::bot_runs_per_hour`].
pub const BOT_RUNS_PER_HOUR: u32 = 10;

/// Processos vivos das CLIs sem `AV_LIVE_SESSIONS`: tantos quantas subtarefas rodam juntas (`Limits.max_active`), para o turno
/// delas não cair no modo por turno. O ocioso fecha sozinho por `live_idle_secs`.
pub const LIVE_SESSIONS: usize = 10;

impl Default for Limits {
    fn default() -> Self {
        Self {
            pinned: PinnedLimits::default(),
            max_depth: 2,
            max_active: 10,
            max_tree_tasks: 50,
            tree_tasks_window_hours: TREE_TASKS_WINDOW_HOURS,
            max_watches: 5,
            max_finding_wakes: 3,
            finding_group_ms: 15_000,
            work_retries: 1,
            work_corrections: 2,
            work_timeout_secs: None,
            work_fallback_preset: None,
            max_running: None,
            retry_delay_secs: 10,
            prune_days: None,
            resume_interrupted: false,
            repo_status_secs: 180,
            live_sessions: 0,
            live_idle_secs: 600,
            // Acima do máximo do próprio CLI (2 h por comando): é só a rede de segurança.
            live_background_secs: 9000,
            permission_timeout_secs: 1800,
            bot_runs_per_hour: BOT_RUNS_PER_HOUR,
            assistant_actions_per_hour: crate::assistant::ACTIONS_PER_HOUR,
        }
    }
}

impl Limits {
    pub fn from_env() -> Self {
        Self::from_vars(|name| std::env::var(name).ok())
    }

    /// [`Limits::from_env`] sobre qualquer fonte de variáveis (os testes não mexem no ambiente do processo).
    fn from_vars(get: impl Fn(&str) -> Option<String>) -> Self {
        fn parse<T: std::str::FromStr>(value: Option<String>) -> Option<T> {
            value?.trim().parse().ok()
        }
        let default = Self::default();
        let (max_depth, max_active, max_tree_tasks) = (parse(get("AV_MAX_DEPTH")), parse(get("AV_MAX_SUBTASKS")), parse(get("AV_MAX_TREE_TASKS")));
        let max_watches = parse(get("AV_MAX_WATCHES"));
        let max_finding_wakes = parse(get("AV_MAX_FINDING_WAKES"));
        Self {
            pinned: PinnedLimits {
                max_active: max_active.is_some(),
                max_depth: max_depth.is_some(),
                max_tree_tasks: max_tree_tasks.is_some(),
                max_watches: max_watches.is_some(),
                max_finding_wakes: max_finding_wakes.is_some(),
            },
            max_depth: max_depth.unwrap_or(default.max_depth),
            // Com 0 nenhuma subtarefa abriria: o mínimo é 1.
            max_active: max_active.unwrap_or(default.max_active).max(1),
            max_tree_tasks: max_tree_tasks.unwrap_or(default.max_tree_tasks),
            tree_tasks_window_hours: parse(get("AV_TREE_TASKS_WINDOW_HOURS")).unwrap_or(default.tree_tasks_window_hours),
            max_watches: max_watches.unwrap_or(default.max_watches),
            max_finding_wakes: max_finding_wakes.unwrap_or(default.max_finding_wakes),
            finding_group_ms: default.finding_group_ms,
            work_retries: parse(get("AV_WORK_RETRIES")).unwrap_or(default.work_retries),
            work_corrections: parse(get("AV_WORK_CORRECTIONS")).unwrap_or(default.work_corrections),
            work_timeout_secs: parse(get("AV_WORK_TIMEOUT_SECS")).filter(|n| (1..=86400).contains(n)),
            work_fallback_preset: parse(get("AV_WORK_FALLBACK_PRESET")),
            max_running: parse::<usize>(get("AV_MAX_RUNNING")).filter(|n| *n > 0),
            retry_delay_secs: parse(get("AV_RETRY_DELAY")).unwrap_or(default.retry_delay_secs),
            prune_days: parse::<u32>(get("AV_PRUNE_DAYS")).filter(|d| *d > 0),
            resume_interrupted: get("AV_RESUME_INTERRUPTED")
                .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")),
            repo_status_secs: parse(get("AV_REPO_STATUS_SECS")).unwrap_or(default.repo_status_secs),
            live_sessions: parse(get("AV_LIVE_SESSIONS")).unwrap_or(LIVE_SESSIONS),
            // Com 0 o processo fecharia no fim de todo turno: o mínimo é 1 s.
            live_idle_secs: parse(get("AV_LIVE_IDLE_SECS")).unwrap_or(default.live_idle_secs).max(1),
            live_background_secs: parse(get("AV_LIVE_BACKGROUND_SECS")).unwrap_or(default.live_background_secs).max(1),
            permission_timeout_secs: parse(get("AV_PERMISSION_TIMEOUT_SECS")).unwrap_or(default.permission_timeout_secs).max(1),
            bot_runs_per_hour: parse(get("AV_BOT_RUNS_PER_HOUR")).unwrap_or(default.bot_runs_per_hour),
            assistant_actions_per_hour: parse(get("AV_ASSISTANT_ACTIONS_PER_HOUR")).unwrap_or(default.assistant_actions_per_hour),
        }
    }
}

/// O que um cliente da API manda junto com o envio ([`Manager::submit_with`]). Fica fora do
/// `TaskSpec` porque a spec é copiada no reenvio e nas subtarefas, e estes campos não.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SubmitOptions {
    /// `meta` inicial da tarefa ([`crate::model::validate_meta`]).
    pub meta: std::collections::BTreeMap<String, String>,
    /// Envio idempotente ([`crate::model::valid_client_ref`]).
    pub client_ref: Option<String>,
    /// Anexos da primeira mensagem: nomes devolvidos por [`Manager::save_pending_attachment`].
    pub attachments: Vec<String>,
    /// Tarefa de trabalho que esta execução vai atender.
    pub work_id: Option<Uuid>,
    /// Sessão do terminal que delega (`delegate_from_terminal`).
    pub terminal: Option<crate::model::TerminalOrigin>,
    /// Invocada pela tarefa mãe (`delegate`, ou a nova tentativa de um `send`): o resultado é entregue a ela.
    pub invoked: bool,
    /// Tarefas isoladas cujo trabalho a worktree desta já recebe ao nascer (os passos de um workflow).
    pub carry: Vec<Uuid>,
    /// A spec já foi resolvida por um envio anterior (reenvio, repetição, ramo, sessão retomada): modelo e esforço vazios
    /// são o padrão da CLI, e não "não informei".
    pub settled: bool,
    /// Com uma sessão a retomar, continua uma cópia dela (`Manager::fork_task`).
    pub fork: bool,
    /// O usuário pediu, com o token mestre ([`crate::model::Task::asked_by_user`]). O padrão é não: uma origem nova já nasce sem o
    /// que só o pedido dele libera.
    pub from_user: bool,
    /// As pastas extras, no lugar das que o cadastro daria: só do reenvio e do ramo de uma conversa no espaço, que levam as
    /// da tarefa original (`Manager::space_dirs`), nunca as do pedido.
    pub shared_dirs: Option<Vec<String>>,
    /// O pedido de um central que a tarefa atende, gravado junto com ela (ADR 0126).
    pub request: Option<crate::store::remote_inbox::InboxRequest>,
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
    /// Tarefa planejada que a subtarefa vai atender; só quem coordena a feature ou o épico dela passa.
    pub work_item: Option<Uuid>,
    /// Subtarefa (de quem delega) cuja worktree a nova revisa: roda na pasta dela e acha o
    /// diff com a ferramenta `changes` ([`crate::model::TaskSpec::review_of`]).
    pub review: Option<Uuid>,
}

const MODELS_TTL: Duration = Duration::from_secs(10 * 60);
const GIT_TTL: Duration = Duration::from_secs(5);

impl Manager {
    pub fn new(store: Store) -> anyhow::Result<Self> {
        Self::with_binaries(store, env_binaries())
    }

    /// As worktrees ficam em `AV_WORKTREES` ou numa pasta temporária; `open` usa a pasta do banco. Os limites
    /// vêm do ambiente, menos a sessão viva (ADR 0028), que fica desligada: este construtor é o dos testes, com
    /// CLIs falsas que não falam o protocolo. O daemon abre por [`Manager::open_with_limits`].
    pub fn with_binaries(
        store: Store,
        binaries: HashMap<AgentKind, PathBuf>,
    ) -> anyhow::Result<Self> {
        let worktrees = std::env::var_os("AV_WORKTREES")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("agent-vision-worktrees"));
        let limits = Limits { live_sessions: 0, ..Limits::from_env() };
        Self::build(store, binaries, worktrees, limits)
    }

    /// Como [`Manager::with_binaries`], com limites explícitos em vez dos do ambiente.
    pub fn with_limits(
        store: Store,
        binaries: HashMap<AgentKind, PathBuf>,
        limits: Limits,
    ) -> anyhow::Result<Self> {
        let worktrees = std::env::temp_dir().join("agent-vision-worktrees");
        Self::build(store, binaries, worktrees, limits)
    }

    fn build(
        store: Store,
        binaries: HashMap<AgentKind, PathBuf>,
        worktrees: PathBuf,
        limits: Limits,
    ) -> anyhow::Result<Self> {
        let providers = Arc::new(crate::providers::Providers::default());
        // Nenhuma CLI de uma execução anterior do daemon responde mais: as que ele deixou caem em `stop_leftovers`.
        store.reset_sending()?;
        let (mut interrupted, mut stranded) = (Vec::new(), Vec::new());
        for mut task in store.tasks_with_status(TaskStatus::Running)?
            .into_iter()
            .chain(store.tasks_with_status(TaskStatus::Queued)?)
            // Agendadas e subtarefas que ainda não começaram voltam a esperar (`resume_scheduled`).
            .filter(|t| !t.waits_again())
        {
            // Terminal aberto quando o daemon caiu: ninguém pediu um turno automático. Não vira falha nem é
            // retomado sozinho; a conversa só volta ao app.
            let marker = store.last_event_of_type(task.id, "terminal")?.and_then(|e| match e.kind {
                crate::model::EventKind::Terminal { open } => Some(open),
                _ => None,
            });
            if task.status == TaskStatus::Running && marker == Some(true) {
                let seq = store.last_seq(task.id)? + 1;
                store.append_event(&crate::model::TaskEvent {
                    task_id: task.id, seq, ts: Utc::now(), kind: crate::model::EventKind::Terminal { open: false },
                })?;
                task.finished_at = Some(Utc::now());
                task.waiting = None;
                store.close_turn(&mut task, TaskStatus::Completed, None, None)?;
                stranded.extend((!task.queue.is_empty()).then_some(task.id));
                continue;
            }
            // Só a correção de um painel ficou pela metade: o trabalho já estava pronto, e o resultado continua gravado.
            if matches!(store.turn_messages(task.id)?.first().map(|e| &e.kind), Some(crate::model::EventKind::PanelRefused { .. })) {
                task.finished_at = Some(Utc::now());
                task.waiting = None;
                store.close_turn(&mut task, TaskStatus::Completed, None, None)?;
                stranded.extend((!task.queue.is_empty()).then_some(task.id));
                continue;
            }
            let seq = store.last_seq(task.id)?;
            let failed = crate::model::EventKind::Status { status: TaskStatus::Failed, cancelled_by: None };
            for (seq, kind) in (seq + 1..).zip([crate::model::EventKind::Interrupted, failed]) {
                store.append_event(&crate::model::TaskEvent { task_id: task.id, seq, ts: Utc::now(), kind })?;
            }
            task.status = TaskStatus::Failed;
            task.finished_at = Some(Utc::now());
            task.summary = Some(INTERRUPTED_SUMMARY.into());
            task.retry = None;
            task.waiting = None;
            // Uma executora planejada também pode recuperar o pedido sem sessão registrada.
            task.interrupted = task.session_id.is_some() || (task.parent_id.is_some()
                && store.read_work(|conn| crate::store::work::execution_item_id(conn, task.id))?.is_some());
            task.closed_at = None;
            store.save_task_state(&mut task)?;
            tracing::warn!(task = %task.id, agent = task.spec.agent.as_str(), "a tarefa ficou interrompida: o daemon parou com ela em andamento");
            if task.interrupted && task.parent_id.is_none() {
                interrupted.push(task.id);
            }
        }
        // Banco novo: os presets padrão nascem em `sync_builtin_presets`, logo abaixo.
        let fresh_presets = store.mark_once("presets_seeded")? && store.list_presets()?.is_empty();
        let usage_limits = store
            .setting(USAGE_LIMITS_KEY)?
            .and_then(|data| serde_json::from_str::<Vec<crate::model::AgentLimits>>(&data).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|l| ((l.agent, l.account.clone()), l))
            .collect();
        let current_limits = subtask_limits::at_startup(&store, limits)?;
        let (bus, _) = broadcast::channel(4096);
        let manager = Self {
            inner: Arc::new(Inner {
                task_gate: OnceLock::new(),
                service_transitions: broadcast::channel(512).0,
                default_plugins: OnceLock::new(),
                store,
                bus,
                running: Mutex::new(HashMap::new()),
                live: Mutex::default(),
                workflows: Default::default(),
                terminal_turns: Mutex::new(HashMap::new()),
                forced: Mutex::new(Default::default()),
                retrying: Mutex::default(),
                bare_pulls: Mutex::default(),
                activity: Mutex::new(HashMap::new()),
                force_wake: tokio::sync::Notify::new(),
                urgent_notes: tokio::sync::Notify::new(),
                mail: broadcast::channel(1024).0,
                read_answers: Mutex::default(),
                in_wait: Mutex::default(),
                awake: Default::default(),
                waking: Mutex::default(),
                review_seen: Mutex::default(),
                review_checks: Mutex::default(),
                binaries,
                clone_dirs: Default::default(),
                skills_dir: std::sync::RwLock::new(
                    std::env::var_os("AV_SKILLS_DIR")
                        .filter(|d| !d.is_empty())
                        .map(PathBuf::from)
                        .unwrap_or_else(|| std::env::temp_dir().join(format!("agent-vision-skills-{}", Uuid::new_v4()))),
                ),
                attachments_dir: std::sync::RwLock::new(
                    std::env::temp_dir().join(format!("agent-vision-attachments-{}", Uuid::new_v4())),
                ),
                avatars_dir: std::sync::RwLock::new(
                    std::env::temp_dir().join(format!("agent-vision-avatars-{}", Uuid::new_v4())),
                ),
                app_wallpaper_dir: std::sync::RwLock::new(
                    std::env::temp_dir().join(format!("agent-vision-app-wallpaper-{}", Uuid::new_v4())),
                ),
                saving_app_settings: Mutex::default(),
                worktrees,
                models: TtlCache::new(MODELS_TTL),
                versions: TtlCache::new(MODELS_TTL),
                problems: Default::default(),
                service_runner: OnceLock::new(),
                folder_in_use: OnceLock::new(),
                delivered: Mutex::default(),
                cleaning_builds: Mutex::default(),
                git: TtlCache::new(GIT_TTL),
                integrations: Arc::new(Integrations::new(providers.clone())),
                providers,
                repos: TtlCache::new(Duration::from_secs(limits.repo_status_secs)),
                orchestration: OnceLock::new(),
                agy_bridge: OnceLock::new(),
                task_tokens: Mutex::new(HashMap::new()),
                limits: std::sync::RwLock::new(current_limits),
                startup_limits: limits,
                saving_limits: Mutex::default(),
                saving_preferences: Mutex::default(),
                slots: Mutex::new(HashMap::new()),
                interrupted: Mutex::new(interrupted),
                stranded: Mutex::new(stranded),
                bus_lagged: Default::default(),
                formats: Default::default(),
                usage_limits: Mutex::new(usage_limits),
                codex_home: OnceLock::new(),
                session_homes: Default::default(),
                cli_subagents: Default::default(),
                claude_detected: Default::default(),
                claude_labels: Default::default(),
                limits_dir: OnceLock::new(),
                inbox_running: Default::default(),
                code: Default::default(),
                grants_epoch: Default::default(),
                scan_lock: tokio::sync::Mutex::new(()),
                session_lifecycle: Default::default(),
                jobs: crate::jobs::Jobs::default(),
                claims: KeyLocks::default(),
                verifying: KeyLocks::default(),
                send_now: Mutex::default(),
                mcp_down: Mutex::default(),
                cancelled_by: Mutex::default(),
                merging: Mutex::default(),
                subtask_slots: Default::default(),
                children: Mutex::new(HashMap::new()),
                stopping: Default::default(),
            }),
        };
        // Presets de antes das conexões citam servidores MCP; viram conexões uma vez (decisão 0013).
        match manager.migrate_legacy_presets() {
            Ok(0) => {}
            Ok(n) => tracing::info!("{n} preset(s) com servidores MCP passaram a usar conexões"),
            Err(e) => tracing::warn!("não deu para converter os servidores MCP dos presets em conexões: {e}"),
        }
        manager.sync_builtin_presets(fresh_presets)?;
        Ok(manager)
    }

    pub fn open(db_path: &Path) -> anyhow::Result<Self> {
        Self::open_with_limits(db_path, Limits::from_env())
    }

    /// Abre o banco com os limites da configuração do daemon.
    pub fn open_with_limits(db_path: &Path, limits: Limits) -> anyhow::Result<Self> {
        Self::open_as(db_path, limits, env_binaries())
    }

    /// Com as CLIs escolhidas por quem abre: os testes que sobem daemons inteiros.
    #[doc(hidden)]
    pub fn open_as(db_path: &Path, limits: Limits, binaries: HashMap<AgentKind, PathBuf>) -> anyhow::Result<Self> {
        let worktrees = std::env::var_os("AV_WORKTREES").map(PathBuf::from).unwrap_or_else(|| {
            db_path.parent().unwrap_or(Path::new(".")).join("worktrees")
        });
        let manager = Self::build(Store::open(db_path)?, binaries, worktrees, limits)?;
        manager.set_attachments_dir(db_path.parent().unwrap_or(Path::new(".")).join("attachments"));
        manager.set_avatars_dir(db_path.parent().unwrap_or(Path::new(".")).join("avatars"));
        let data = db_path.parent().unwrap_or(Path::new("."));
        let projects = std::env::var("AV_PROJECTS").ok().filter(|d| !d.trim().is_empty());
        manager.set_app_wallpaper_dir(data.join("app-wallpaper"));
        manager.set_workflows_dir(data.join("workflows"));
        manager.set_clone_dirs(projects.map_or_else(|| data.join("projects"), |d| crate::paths::expand_home(d.trim())), data.join("git"));
        if std::env::var_os("AV_SKILLS_DIR").is_none_or(|d| d.is_empty()) {
            manager.set_skills_dir(db_path.parent().unwrap_or(Path::new(".")).join("skills"));
        }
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

    /// Os limites em uso agora.
    pub fn limits(&self) -> Limits {
        *self.inner.limits.read().unwrap_or_else(|p| p.into_inner())
    }

    /// Troca a pasta da biblioteca de skills (a subida usa a pasta ao lado do banco; os testes, outra).
    pub fn set_skills_dir(&self, dir: PathBuf) {
        *self.inner.skills_dir.write().unwrap() = dir;
    }

    /// Onde fica a biblioteca de skills.
    pub fn skills_dir(&self) -> PathBuf {
        self.inner.skills_dir.read().unwrap().clone()
    }

    /// Onde ficam as worktrees das tarefas isoladas.
    pub fn worktrees_dir(&self) -> &Path {
        &self.inner.worktrees
    }

    /// Endpoint MCP de orquestração (sem o id da tarefa), se estiver ligado.
    pub fn orchestration_url(&self) -> Option<&str> {
        self.inner.orchestration.get().map(|o| o.url.as_str())
    }

    pub fn set_default_plugins(&self, select: Arc<DefaultPlugins>) {
        let _ = self.inner.default_plugins.set(select);
    }

    pub fn service_transition(&self, project: Uuid, service: Uuid, status: &'static str, code: Option<i32>) {
        let _ = self.inner.service_transitions.send(ServiceTransition { project, service, status, code });
    }

    pub fn service_transitions(&self) -> broadcast::Receiver<ServiceTransition> {
        self.inner.service_transitions.subscribe()
    }

    pub fn set_task_gate(&self, gate: Arc<TaskGate>) {
        let _ = self.inner.task_gate.set(gate);
    }

    fn check_gate(&self, spec: &crate::model::TaskSpec, parent: Option<Uuid>, merge: Option<Uuid>) -> Result<()> {
        if let Some(gate) = self.inner.task_gate.get() {
            gate(spec, parent, merge).map_err(ManagerError::Invalid)?;
        }
        Ok(())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<BusMessage> {
        self.inner.bus.subscribe()
    }

    pub fn agents(&self) -> Vec<AgentInfo> {
        AgentKind::ALL
            .iter()
            .map(|&kind| {
                let (path, source) = self.locate_binary(kind);
                let (requested, _) = self.requested_binary(kind);
                AgentInfo {
                    kind,
                    label: kind.label().into(),
                    binary: kind.binary().into(),
                    requested: Some(requested),
                    source: Some(source),
                    env_var: Some(binary_env_var(kind).into()),
                    available: path.is_some(),
                    features: crate::features::Feature::ALL.into_iter().filter(|f| self.has_feature(kind, *f)).collect(),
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

    /// Catálogo de modelos da CLI, guardado por alguns minutos. `refresh` força uma nova consulta. Cada conta do Claude
    /// Code tem o seu; sem `account`, o da principal.
    pub async fn models(&self, kind: AgentKind, account: Option<&str>, refresh: bool) -> Result<Vec<crate::ModelInfo>> {
        let program = self.program_for(kind)?;
        let account = self.catalog_account(kind, account)?;
        let home = account.as_deref().and_then(|a| self.claude_home_for(a));
        self.inner
            .models
            .get((kind, account), refresh, || async {
                let env = home.map(|home| crate::adapters::of(kind).account_env(&home)).unwrap_or_default();
                crate::catalog::models(kind, &program, &env).await.map_err(ManagerError::Internal)
            })
            .await
            .map(|models| self.mark_blocked(kind, models))
    }

    /// Marca os bloqueados na hora da leitura: o cache guarda o catálogo da CLI como veio.
    fn mark_blocked(&self, kind: AgentKind, mut models: Vec<crate::ModelInfo>) -> Vec<crate::ModelInfo> {
        let blocked = self.blocked_models().unwrap_or_default();
        for model in &mut models {
            model.blocked = blocked.blocks(kind, &model.id, None);
        }
        models
    }

    /// Versão que a CLI informa em `--version` (primeira linha), para diagnosticar falhas.
    pub async fn agent_version(&self, kind: AgentKind, refresh: bool) -> Result<String> {
        let program = self.program_for(kind)?;
        let version = self
            .inner
            .versions
            // Duas telas que conferem ao mesmo tempo dividem o processo.
            .get_coalescing(kind, refresh, |_| true, || async {
                let mut cmd = Command::from(crate::process::agent_command(&program));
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
            .await;
        self.note_cli(kind, |cli| cli.broken = version.is_err());
        version
    }

    /// Catálogo já consultado, sem abrir a CLI; vazio se ninguém pediu ainda.
    pub fn cached_models(&self, kind: AgentKind, account: Option<&str>) -> Vec<crate::ModelInfo> {
        let key = self.catalog_account(kind, account).ok().map(|account| (kind, account));
        self.mark_blocked(kind, key.and_then(|key| self.inner.models.peek(&key)).unwrap_or_default())
    }

    /// A conta de que é o catálogo: a pedida (se o daemon a conhece) ou a principal; `None` na CLI que não tem conta.
    fn catalog_account(&self, kind: AgentKind, account: Option<&str>) -> Result<Option<String>> {
        if kind != AgentKind::ClaudeCode {
            return Ok(None);
        }
        let account = account.map(str::trim).filter(|a| !a.is_empty());
        self.check_account(account)?;
        Ok(account.map(str::to_owned).or_else(|| self.default_account(kind)))
    }

    fn program_for(&self, kind: AgentKind) -> Result<PathBuf> {
        self.resolve_binary(kind).ok_or_else(|| {
            let message = match self.requested_binary(kind) {
                (requested, crate::model::BinarySource::Env) => format!(
                    "`{requested}`, pedido em {}, não foi encontrado (confira o caminho)",
                    binary_env_var(kind)
                ),
                (_, crate::model::BinarySource::Path | crate::model::BinarySource::UserInstall) => format!(
                    "`{}` não foi encontrado pelo daemon (reinicie o AV após mudar o PATH ou defina {})",
                    kind.binary(),
                    binary_env_var(kind)
                ),
            };
            ManagerError::Refused(DeliveryReason::CliMissing, message)
        })
    }

    /// O que o daemon procura para a CLI e de onde veio: o caminho de `AV_<NOME>_BIN` (ou dos testes) ou o
    /// nome padrão no PATH. Diferente de [`Manager::resolve_binary`], existe mesmo sem nada encontrado.
    pub fn requested_binary(&self, kind: AgentKind) -> (String, crate::model::BinarySource) {
        match self.inner.binaries.get(&kind) {
            Some(p) => (p.display().to_string(), crate::model::BinarySource::Env),
            None => (kind.binary().to_owned(), crate::model::BinarySource::Path),
        }
    }

    /// O binário da CLI do agent que o daemon usaria (`AV_<NOME>_BIN` ou o PATH).
    pub fn resolve_binary(&self, kind: AgentKind) -> Option<PathBuf> {
        self.locate_binary(kind).0
    }

    /// A CLI de quem não escolheu nenhuma (nem preset, nem padrão no projeto): a dos padrões do usuário, se estiver na
    /// máquina, ou a primeira instalada.
    pub fn default_agent(&self) -> AgentKind {
        let chosen = self.run_defaults().ok().and_then(|saved| saved.defaults.agent);
        chosen.filter(|agent| self.resolve_binary(*agent).is_some()).unwrap_or_else(|| self.installed_agent())
    }

    /// A primeira CLI instalada, com o Claude Code na frente.
    pub(super) fn installed_agent(&self) -> AgentKind {
        crate::presets::pick_agent(&crate::presets::CLAUDE_FIRST, |kind| self.resolve_binary(kind).is_some())
    }

    fn locate_binary(&self, kind: AgentKind) -> (Option<PathBuf>, crate::model::BinarySource) {
        use crate::model::BinarySource;
        if let Some(path) = self.inner.binaries.get(&kind) {
            return (which::which(path).ok(), BinarySource::Env);
        }
        let found = which::which(kind.binary()).ok();
        #[cfg(windows)]
        if found.is_none() && let Some(path) = crate::process::installed_agent(kind.binary()) {
            return (Some(path), BinarySource::UserInstall);
        }
        (found, BinarySource::Path)
    }

    /// Desligamento do daemon: encerra as CLIs das tarefas pela árvore de processos (no Unix, `SIGTERM`
    /// ao grupo e `SIGKILL` depois de [`SHUTDOWN_GRACE`]; no Windows, `TerminateJobObject`), para nenhum
    /// agent continuar mexendo nos arquivos sem ninguém acompanhando. As tarefas não mudam de estado: a
    /// próxima subida as marca como interrompidas, e quem tem sessão pode continuar de onde parou.
    pub async fn shutdown(&self) {
        self.inner.stopping.store(true, std::sync::atomic::Ordering::SeqCst);
        // Os processos vivos (ADR 0028) recebem `end_session` primeiro; o que não sair no prazo cai com os outros.
        let live = self.close_all_live(live::Close::Shutdown);
        self.inner.task_tokens.lock().unwrap().clear();
        let trees: Vec<crate::process::Tree> = self.inner.children.lock().unwrap().values().cloned().collect();
        if trees.is_empty() && live.is_empty() {
            return;
        }
        tracing::info!("encerrando {} CLI(s) de tarefas em andamento e {} sessão(ões) viva(s)", trees.len(), live.len());
        let deadline = tokio::time::Instant::now() + SHUTDOWN_GRACE;
        crate::process::stop_trees(&trees, SHUTDOWN_GRACE).await;
        while live.iter().any(crate::process::Tree::alive) && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let left: Vec<crate::process::Tree> = live.into_iter().filter(crate::process::Tree::alive).collect();
        crate::process::stop_trees(&left, Duration::from_millis(500)).await;
    }

    pub(super) fn stopping(&self) -> bool {
        self.inner.stopping.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn publish(&self, msg: BusMessage) {
        // Sem assinantes não é erro.
        let _ = self.inner.bus.send(msg);
    }
}

/// libgit2 é síncrona; não pode segurar uma thread do runtime.
/// [`blocking`] para uma operação do próprio `Manager`.
async fn blocking_op<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(anyhow::Error::from)?
}

/// Uma operação que termina mesmo se quem pediu desistir no meio (a conexão HTTP caiu, e o axum larga o pedido): roda numa
/// task própria.
async fn detached<T: Send + 'static>(work: impl Future<Output = Result<T>> + Send + 'static) -> Result<T> {
    tokio::spawn(work).await.map_err(anyhow::Error::from)?
}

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
        // Vazia é como não definida: vale o nome padrão no PATH.
        .filter_map(|&k| std::env::var_os(binary_env_var(k)).filter(|p| !p.is_empty()).map(|p| (k, PathBuf::from(p))))
        .collect()
}

fn binary_env_var(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::ClaudeCode => "AV_CLAUDE_BIN",
        AgentKind::Codex => "AV_CODEX_BIN",
        AgentKind::Omp => "AV_OMP_BIN",
        AgentKind::Agy => "AV_AGY_BIN",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaves_diferentes_nao_esperam_uma_pela_outra() {
        let locks = KeyLocks::default();
        // Com as travas em 32 faixas, estas duas eram a mesma.
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(33));
        let first = locks.lock(a);
        let second = locks.lock(b);
        assert_eq!(locks.held().len(), 2);
        drop((first, second));
        assert!(locks.held().is_empty(), "a chave sai quando ninguém a segura");
    }

    #[test]
    fn a_mesma_chave_e_de_um_de_cada_vez() {
        let locks = KeyLocks::default();
        let inside = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..200 {
                        let _guard = locks.lock(Uuid::nil());
                        assert_eq!(inside.fetch_add(1, std::sync::atomic::Ordering::SeqCst), 0);
                        inside.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    }
                });
            }
        });
        assert!(locks.held().is_empty());
    }
}
