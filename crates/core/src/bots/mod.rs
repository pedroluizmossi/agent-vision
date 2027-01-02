//! Bots, vínculos e gatilhos de execução. Cada gatilho abre uma tarefa comum.

pub mod events;
pub mod publish;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::Autonomy;
use crate::providers::pulls::RepoId;

/// Tamanho máximo do nome de um bot.
pub const MAX_BOT_NAME: usize = 40;
/// Vínculos por bot.
pub const MAX_LINKS: usize = 20;
/// Gatilhos por bot.
pub const MAX_TRIGGERS: usize = 20;
/// Padrões de pasta de leitura de um vínculo.
pub const MAX_GLOBS: usize = 32;

/// Um bot: um agent com identidade (nome, descrição, avatar), missão, alcance (os vínculos) e gatilhos. O
/// pedido direto e os agendamentos estão sempre disponíveis; os gatilhos de PR decidem o que ele faz sozinho.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Bot {
    pub id: Uuid,
    /// Único, sem diferenciar maiúsculas.
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub avatar: Option<crate::model::Avatar>,
    /// Sem preset, usa o agent padrão do projeto.
    #[serde(default)]
    pub preset_id: Option<Uuid>,
    /// A missão: vai nas instruções de toda execução.
    #[serde(default)]
    pub instructions: String,
    /// Onde as execuções rodam; vazio: a origem do primeiro vínculo.
    #[serde(default)]
    pub home_project: Option<Uuid>,
    #[serde(default)]
    pub triggers: Vec<BotTrigger>,
    #[serde(default)]
    pub paused: bool,
    /// Os vínculos que o bot usa (tabela `links`, ver [`BotLink`]).
    #[serde(default)]
    pub link_ids: Vec<Uuid>,
    /// Os vínculos de `link_ids`, resolvidos na leitura (o banco guarda só os ids).
    #[serde(default)]
    pub links: Vec<BotLink>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Bot {
    /// O bot alcança o projeto: é a casa dele ou a origem ou o destino de um vínculo. É onde valem os gatilhos
    /// `task_failed` e `work_item_added`.
    pub fn reaches(&self, project: Uuid) -> bool {
        self.home_project == Some(project) || self.links.iter().any(|l| l.from_project == project || l.to_project == project)
    }
}

/// O que o usuário edita num bot; o daemon cuida de id e datas.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    #[ts(optional)]
    pub avatar: Option<crate::model::Avatar>,
    #[serde(default)]
    #[ts(optional)]
    pub preset_id: Option<Uuid>,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    #[ts(optional)]
    pub home_project: Option<Uuid>,
    /// Gatilho sem `id` é novo.
    #[serde(default)]
    pub triggers: Vec<BotTriggerInput>,
    #[serde(default)]
    #[ts(optional)]
    pub paused: Option<bool>,
    /// Vínculos cadastrados (`/api/links`).
    #[serde(default)]
    pub link_ids: Vec<Uuid>,
}

/// "Mudanças públicas em `from` podem afetar `to`."
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotLink {
    pub id: Uuid,
    /// Nome para a tela; vazio: o app mostra "origem → destino".
    #[serde(default)]
    pub name: String,
    /// Projeto de origem (onde nascem os PRs).
    pub from_project: Uuid,
    /// Projeto de destino (onde mora a documentação). Igual à origem: a documentação do próprio repositório.
    pub to_project: Uuid,
    /// Papel do destino, livre (`portal`, `sdk`, `readme`): vai para o prompt e para a tela.
    #[serde(default)]
    pub role: String,
    /// Padrões de leitura enviados nas instruções do bot.
    #[serde(default)]
    pub read: Vec<String>,
    #[serde(default)]
    pub edit: LinkEdit,
    /// Teto de autonomia das execuções sem ninguém olhando. O app não oferece mais a escolha: sem valor, `full`; o
    /// `read_only` gravado antes continua valendo.
    #[serde(default = "default_ceiling")]
    pub ceiling: Autonomy,
    /// Instruções extras deste vínculo para o bot.
    #[serde(default)]
    pub instructions: String,
}

fn default_ceiling() -> Autonomy {
    Autonomy::Full
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotLinkInput {
    /// Ignorado pelas rotas de vínculo (o id vem do caminho).
    #[serde(default)]
    #[ts(optional)]
    pub id: Option<Uuid>,
    #[serde(default)]
    pub name: String,
    pub from_project: Uuid,
    pub to_project: Uuid,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub read: Vec<String>,
    #[serde(default)]
    pub edit: LinkEdit,
    #[serde(default = "default_ceiling")]
    pub ceiling: Autonomy,
    #[serde(default)]
    pub instructions: String,
}

/// Se o bot pode editar o destino.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum LinkEdit {
    /// Orienta o bot a não editar.
    Off,
    /// O bot propõe mudanças ao usuário.
    #[default]
    Propose,
    /// As instruções permitem editar dentro da autonomia da tarefa.
    Allowed,
}

impl LinkEdit {
    /// O mais restritivo dos dois (`off` < `propose` < `allowed`).
    pub fn min(self, other: Self) -> Self {
        let rank = |edit: Self| match edit {
            Self::Off => 0,
            Self::Propose => 1,
            Self::Allowed => 2,
        };
        if rank(other) < rank(self) { other } else { self }
    }
}

/// De onde veio uma execução do bot ([`BotRunInput`]); vai em `meta` `bot.source`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum RunSource {
    /// O usuário pediu ("Pedir ao bot").
    #[default]
    Manual,
    /// Um agendamento (`crate::schedules`).
    Schedule,
    PullOpened,
    PullUpdated,
    PullMerged,
    ChecksFailed,
    ChecksPassed,
    /// Uma tarefa falhou num projeto que o bot alcança.
    TaskFailed,
    /// A vigia dos work items viu um item novo num board de um projeto que o bot alcança.
    WorkItemAdded,
    /// Um plugin avisou de um evento que ele declara ([`PluginTrigger`]).
    PluginEvent,
}

impl RunSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Schedule => "schedule",
            Self::PullOpened => "pull_opened",
            Self::PullUpdated => "pull_updated",
            Self::PullMerged => "pull_merged",
            Self::ChecksFailed => "checks_failed",
            Self::ChecksPassed => "checks_passed",
            Self::TaskFailed => "task_failed",
            Self::WorkItemAdded => "work_item_added",
            Self::PluginEvent => "plugin_event",
        }
    }

    /// Ninguém está olhando: a execução roda sem quem responda, e o bot pausado recusa.
    pub fn unattended(self) -> bool {
        self != Self::Manual
    }

    /// O gatilho de um evento (não o pedido direto nem a agenda), se for um.
    pub fn event(self) -> Option<TriggerEvent> {
        match self {
            Self::Manual | Self::Schedule => None,
            Self::PullOpened => Some(TriggerEvent::PullOpened),
            Self::PullUpdated => Some(TriggerEvent::PullUpdated),
            Self::PullMerged => Some(TriggerEvent::PullMerged),
            Self::ChecksFailed => Some(TriggerEvent::ChecksFailed),
            Self::ChecksPassed => Some(TriggerEvent::ChecksPassed),
            Self::TaskFailed => Some(TriggerEvent::TaskFailed),
            Self::WorkItemAdded => Some(TriggerEvent::WorkItemAdded),
            Self::PluginEvent => Some(TriggerEvent::PluginEvent),
        }
    }
}

impl From<TriggerEvent> for RunSource {
    fn from(event: TriggerEvent) -> Self {
        match event {
            TriggerEvent::PullOpened => Self::PullOpened,
            TriggerEvent::PullUpdated => Self::PullUpdated,
            TriggerEvent::PullMerged => Self::PullMerged,
            TriggerEvent::ChecksFailed => Self::ChecksFailed,
            TriggerEvent::ChecksPassed => Self::ChecksPassed,
            TriggerEvent::TaskFailed => Self::TaskFailed,
            TriggerEvent::WorkItemAdded => Self::WorkItemAdded,
            TriggerEvent::PluginEvent => Self::PluginEvent,
        }
    }
}

/// Um pedido ao bot (`Manager::bot_run`): abre uma tarefa com a missão e os vínculos dele.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotRunInput {
    /// O pedido; pode ser vazio se a missão bastar.
    #[serde(default)]
    pub prompt: String,
    /// O que vai junto do pedido. Quem recebe de um cliente confere antes ([`crate::model::accept`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::model::MessagePart>>")]
    pub parts: Vec<crate::model::MessagePart>,
    /// Quem pediu. Sem ela, a execução que roda sozinha é automação.
    #[serde(skip)]
    #[ts(skip)]
    pub origin: Option<crate::model::MessageOrigin>,
    /// Onde roda; sem ele, o projeto da casa do bot (ou a origem do primeiro vínculo).
    #[serde(default)]
    #[ts(optional)]
    pub project_id: Option<Uuid>,
    #[serde(default)]
    pub source: RunSource,
    #[serde(default)]
    #[ts(optional)]
    pub schedule_id: Option<Uuid>,
    /// Envio idempotente (`crate::model::valid_client_ref`): o mesmo devolve a tarefa que já existe.
    #[serde(default)]
    #[ts(optional)]
    pub client_ref: Option<String>,
    /// O PR que disparou a execução (gatilhos de PR).
    #[serde(default)]
    #[ts(optional)]
    pub pull: Option<PullRef>,
    /// A tarefa (ou conversa) que pede: a execução nasce como subtarefa dela, com a autonomia limitada pela dela,
    /// conta nos limites da árvore e o resultado é entregue a ela (`Manager::bot_run`, ADR 0022 e 0034).
    #[serde(default)]
    #[ts(optional)]
    pub parent_id: Option<Uuid>,
    /// Com `parent_id`: o pedido leva as últimas mensagens da conversa que pede, como referência
    /// (`conversation_context`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub context: bool,
    /// Com `parent_id`: em vez de abrir outra execução, o pedido continua esta, que precisa ser uma execução deste
    /// bot pedida pela mesma tarefa e estar parada. Ela segue a mesma sessão, e o resultado volta à mãe.
    #[serde(default)]
    #[ts(optional)]
    pub continue_id: Option<Uuid>,
}

/// Mensagens da conversa que vão no contexto de um pedido ao bot.
const CONTEXT_MESSAGES: usize = 12;
/// Caracteres de cada mensagem no contexto.
const CONTEXT_MESSAGE_CHARS: usize = 1_500;
/// Caracteres do contexto inteiro.
const CONTEXT_CHARS: usize = 8_000;

/// O contexto da conversa que pede ao bot (`BotRunInput::context`): as últimas mensagens do usuário e as respostas do
/// agent, da mais antiga à mais nova, cada uma cortada em [`CONTEXT_MESSAGE_CHARS`] e o todo em [`CONTEXT_CHARS`].
/// `None` sem mensagem. Vai como [`crate::model::MessagePart::Conversation`], que põe o título.
pub fn conversation_context(events: &[crate::model::TaskEvent]) -> Option<String> {
    use crate::model::EventKind;
    let clip = |text: &str| {
        let text = text.trim();
        let cut: String = text.chars().take(CONTEXT_MESSAGE_CHARS).collect();
        if cut.len() < text.len() { format!("{cut}…") } else { cut }
    };
    let mut picked: Vec<String> = Vec::new();
    let mut size = 0;
    for event in events.iter().rev() {
        let entry = match &event.kind {
            EventKind::UserMessage { text, parts, author, .. } => {
                let text = crate::model::compose(text, parts);
                if text.trim().is_empty() {
                    continue;
                }
                let who = author.as_ref().map_or_else(|| "Usuário".to_owned(), |author| author.label());
                format!("**{who}:** {}", clip(&text))
            }
            EventKind::Message { text } if !text.trim().is_empty() => format!("**Agent:** {}", clip(text)),
            _ => continue,
        };
        if picked.len() == CONTEXT_MESSAGES || size + entry.len() > CONTEXT_CHARS {
            break;
        }
        size += entry.len();
        picked.push(entry);
    }
    if picked.is_empty() {
        return None;
    }
    picked.reverse();
    Some(picked.join("\n\n"))
}

/// Quando um gatilho dispara.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TriggerEvent {
    /// PR novo num projeto de origem de um vínculo do bot.
    PullOpened,
    /// Commit novo (head SHA) num PR que o bot já viu.
    PullUpdated,
    /// PR acompanhado foi mesclado.
    PullMerged,
    /// Os checks (o CI) do último commit de um PR aberto falharam.
    ChecksFailed,
    /// Os checks do último commit de um PR aberto terminaram sem falha.
    ChecksPassed,
    /// Uma tarefa terminou com falha num projeto que o bot alcança ([`Bot::reaches`]). Nunca a tarefa aberta por um
    /// bot nem uma subtarefa.
    TaskFailed,
    /// A vigia dos work items viu um item novo num board de um projeto que o bot alcança.
    WorkItemAdded,
    /// Um plugin avisou de um evento dele. Qual plugin e qual evento está em [`BotTrigger::source`].
    PluginEvent,
}

/// O evento de um plugin que dispara um gatilho: o que ele declara em `[[contributes.triggers]]`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PluginTrigger {
    /// O id do plugin.
    pub plugin: String,
    /// O id do evento no manifesto dele.
    pub trigger: String,
}

impl PluginTrigger {
    /// Os dois ids no formato do manifesto (`^[a-z][a-z0-9_-]{0,63}$`). O plugin pode não existir aqui: o gatilho só não dispara.
    pub fn valid(&self) -> bool {
        [&self.plugin, &self.trigger].into_iter().all(|id| {
            id.len() <= 64
                && id.starts_with(|c: char| c.is_ascii_lowercase())
                && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        })
    }
}

impl TriggerEvent {
    /// Todos: o banco só devolve os gatilhos de um evento que está aqui.
    pub const ALL: [Self; 8] = [
        Self::PullOpened, Self::PullUpdated, Self::PullMerged, Self::ChecksFailed, Self::ChecksPassed, Self::TaskFailed, Self::WorkItemAdded, Self::PluginEvent,
    ];

    /// Evento de PR (a vigia dos PRs dos provedores).
    pub fn is_pull(self) -> bool {
        self.is_checks() || matches!(self, Self::PullOpened | Self::PullUpdated | Self::PullMerged)
    }

    /// Evento do CI de um PR: além da lista, a vigia consulta os checks de cada um.
    pub fn is_checks(self) -> bool {
        matches!(self, Self::ChecksFailed | Self::ChecksPassed)
    }
}

/// O que um gatilho faz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TriggerAction {
    /// Abre uma tarefa do bot com o pedido (`Manager::bot_run`).
    Run,
    /// Roda um workflow da biblioteca no lugar da tarefa, com o teto de acesso do bot.
    Workflow,
}

fn yes() -> bool {
    true
}

/// Um gatilho de evento do bot. O pedido direto e os agendamentos não são gatilhos: estão sempre disponíveis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotTrigger {
    pub id: Uuid,
    pub event: TriggerEvent,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub action: TriggerAction,
    /// Pedido da execução (ação `run`); aceita `{{bot.name}}` e `{{project.name}}` e as variáveis do evento: de PR,
    /// `{{pull.url}}`, `{{pull.title}}`, `{{pull.number}}` e `{{pull.repo}}`, e nos do CI `{{pull.checks}}`; de tarefa que falhou, `{{task.title}}`,
    /// `{{task.id}}` e `{{task.error}}`; de item novo, `{{item.title}}`, `{{item.url}}`, `{{item.id}}` e
    /// `{{item.provider}}`; do de um plugin, `{{event.name}}`, `{{event.title}}`, `{{event.url}}` e `{{event.body}}`
    /// (`events::expand*`). Vazio: a missão basta.
    #[serde(default)]
    pub prompt: String,
    /// Só no evento `plugin_event`: de qual plugin e qual evento dele.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source: Option<PluginTrigger>,
    /// Só na ação `workflow`: qual, e as entradas dele, com as mesmas variáveis do `prompt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub workflow: Option<crate::workflows::WorkflowCall>,
}

/// O que o usuário edita num gatilho; sem `id`, um novo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotTriggerInput {
    #[serde(default)]
    #[ts(optional)]
    pub id: Option<Uuid>,
    pub event: TriggerEvent,
    #[serde(default)]
    #[ts(optional)]
    pub enabled: Option<bool>,
    pub action: TriggerAction,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    #[ts(optional)]
    pub source: Option<PluginTrigger>,
    #[serde(default)]
    #[ts(optional)]
    pub workflow: Option<crate::workflows::WorkflowCall>,
}

/// Quem usa um vínculo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotRef {
    pub id: Uuid,
    pub name: String,
}

/// Um vínculo com os bots que o usam (`GET /api/links`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct LinkSummary {
    pub link: BotLink,
    pub bots: Vec<BotRef>,
}

/// Um bot com o estado para a lista (`GET /api/bots/summary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotSummary {
    pub bot: Bot,
    /// Execuções do bot cujo trabalho não acabou.
    pub running: u32,
    /// Quando a última execução começou.
    pub last_run: Option<DateTime<Utc>>,
    /// O próximo agendamento ligado que pede ao bot.
    pub next_schedule: Option<DateTime<Utc>>,
    /// As últimas [`MAX_RECENT_RUNS`] execuções, das mais novas às mais antigas.
    pub recent: Vec<RecentRun>,
}

/// Execuções em [`BotSummary::recent`].
pub const MAX_RECENT_RUNS: usize = 5;

/// Uma execução recente de um bot, só o que a lista mostra.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RecentRun {
    pub id: Uuid,
    /// O nome da tarefa, senão a primeira linha do pedido.
    pub title: String,
    pub status: crate::model::TaskStatus,
    pub created_at: DateTime<Utc>,
    /// Custo como a lista de tarefas mostra (com `api_equivalent_usd` e `cost_estimated`); `None` sem custo.
    pub cost_usd: Option<f64>,
    pub api_equivalent_usd: Option<f64>,
    pub cost_estimated: bool,
}

impl RecentRun {
    pub fn of(task: &crate::model::Task) -> Self {
        let prompt = task.spec.shown_prompt();
        let title = task
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .or_else(|| prompt.lines().map(str::trim).find(|l| !l.is_empty()))
            .unwrap_or_default()
            .to_owned();
        Self {
            id: task.id,
            title,
            status: task.status,
            created_at: task.created_at,
            cost_usd: task.cost_usd,
            api_equivalent_usd: task.api_equivalent_usd,
            cost_estimated: task.cost_estimated,
        }
    }
}

/// Começo do bloco do bot nas instruções de uma execução (`Manager::bot_run`).
pub const BOT_BLOCK_START: &str = "<!-- av:bot -->";
/// Fim do bloco do bot.
pub const BOT_BLOCK_END: &str = "<!-- /av:bot -->";

/// O bloco do bot dentro das instruções (marcas incluídas), se houver: o envio com preset recompõe as instruções
/// a partir do preset e mantém este bloco.
pub fn bot_block(instructions: &str) -> Option<&str> {
    let start = instructions.find(BOT_BLOCK_START)?;
    let end = instructions[start..].find(BOT_BLOCK_END)? + start + BOT_BLOCK_END.len();
    Some(&instructions[start..end])
}

pub(crate) fn clip_chars(text: &str, max: usize) -> &str {
    text.char_indices().nth(max).map_or(text, |(end, _)| &text[..end])
}

/// Um pull request, pelo endereço.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullRef {
    #[serde(default = "crate::providers::legacy::provider")]
    pub provider: crate::integrations::ProviderId,
    #[serde(default = "crate::providers::legacy::host")]
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub number: u32,
}

impl PullRef {
    pub fn new(repo: &RepoId, number: u32) -> Self {
        let RepoId { provider, host, owner, repo } = repo.clone();
        Self { provider, host, owner, repo, number }
    }

    /// `https://<host>/<owner>/<repo>`, em minúsculas: a "home" que distingue o mesmo número em outro repositório.
    pub fn home(&self) -> String {
        format!("https://{}/{}/{}", self.host, self.owner, self.repo).to_lowercase()
    }

    pub fn url(&self) -> String {
        crate::providers::rules::link_url(&self.provider, crate::providers::LinkKind::Pull, &self.host, &self.owner, &self.repo, self.number)
    }

    /// `owner/repo#n`.
    pub fn label(&self) -> String {
        format!("{}/{}#{}", self.owner, self.repo, self.number)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PublishedState {
    #[default]
    Open,
    Merged,
    Closed,
}

/// Uma linha do histórico do bot (só acréscimo).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotEvent {
    pub id: u32,
    pub bot_id: Uuid,
    pub at: DateTime<Utc>,
    pub kind: BotEventKind,
    /// Texto curto para a tela (pt), já sem segredos.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum BotEventKind {
    /// Um gatilho disparou.
    TriggerFired,
    /// Um gatilho disparou e a ação falhou (não tenta de novo).
    TriggerFailed,
}
