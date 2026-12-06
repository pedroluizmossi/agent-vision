//! Bots (ADR 0033 e 0034): um bot é um agent com identidade (nome, descrição, avatar), missão, alcance (os
//! vínculos entre projetos) e gatilhos. O bot de documentação lê um PR de produto, consulta a documentação dos
//! projetos vinculados e diz se alguma promessa ficou errada; hoje ele é uma das ações de um gatilho de PR
//! (`docs_review`). Regras:
//!
//! - **O bot é configuração** ([`Bot`]): identidade, missão, presets, vínculos e gatilhos. Não tem conversa nem
//!   memória. O que atravessa os PRs é dado conferido: as lacunas abertas.
//! - **Vínculo é cadastro próprio** ([`BotLink`], tabela `links`), reaproveitado por vários bots: o bot guarda
//!   `link_ids`, e `Bot.links` é resolvido na leitura. Editar um vínculo vale para todos os bots que o usam;
//!   apagar um vínculo em uso é recusado (`ManagerError::LinkInUse`).
//! - **Execução do bot** (`Manager::bot_run`, [`BotRunInput`]): uma tarefa comum no projeto da casa, com o preset
//!   do bot, a missão e os vínculos nas instruções (o bloco entre [`BOT_BLOCK_START`] e [`BOT_BLOCK_END`], que o
//!   reenvio com preset preserva) e `meta` `bot.id`/`bot.name`/`bot.source`. Sem ninguém olhando (agenda,
//!   evento), a autonomia é `unattended` e o bot pausado recusa.
//! - **Gatilhos de PR** ([`BotTrigger`], `events`): a vigia lista os PRs das origens dos vínculos e dispara
//!   `pull_opened`, `pull_updated` e `pull_merged` uma vez cada, lembrando o que viu no banco (sobrevive a
//!   reinício). A primeira volta depois de ligar só registra os PRs abertos.
//! - **Outros eventos** (`task_failed`, `work_item_added`) valem nos projetos que o bot alcança ([`Bot::reaches`]: a
//!   casa e as pontas dos vínculos) e só com a ação `run` ([`TriggerEvent::accepts`]). Uma vez por tarefa ou item,
//!   pelo `client_ref`; a tarefa aberta por bot e a subtarefa nunca disparam `task_failed` (sem laço). O texto da
//!   tarefa, do erro e do item vai no pedido só cercado como dado (`events::task_data`, `events::item_data`).
//! - **O PR é a identidade do trabalho de documentação** ([`DocRequest`], um por `bot + repositório + número`).
//!   Cada commit analisado é uma [`Analysis`] imutável; reanalisar cria outra, e a anterior fica `superseded_by`.
//! - **Quem diz onde procurar é o vínculo** ([`BotLink`]), nunca o modelo: os destinos, as pastas lidas
//!   (`read`) e a superfície pública da origem (`surface`).
//! - **Ler é por construção:** o analista roda só leitura numa pasta montada pelo daemon com o diff e os
//!   arquivos permitidos, lidos com `git2` de um commit fixado (`evidence`). A CLI ainda alcança o resto do
//!   disco; isso reduz o alcance, não é sandbox.
//! - **O parecer é conferido** (`report`): toda citação precisa existir no blob do SHA registrado, e um
//!   destino que não pôde ser lido nunca conta como coberto.
//! - **Editar em outro projeto não passa por `delegate`:** a lacuna aceita vira item planejado no projeto de
//!   destino, e a execução dele é uma tarefa comum ali (instruções e conexões do destino por `prepare_spec`).
//! - **Publicar é sempre ação do usuário**, e o bot nunca faz merge.
//! - Transições de estado (novo commit, PR fechado, release, sobreposição) são funções puras em `state`.

pub mod events;
pub mod evidence;
pub mod pr;
pub mod publish;
pub mod report;
pub mod state;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::Autonomy;

/// Tamanho máximo do nome de um bot.
pub const MAX_BOT_NAME: usize = 40;
/// Vínculos por bot.
pub const MAX_LINKS: usize = 20;
/// Gatilhos por bot.
pub const MAX_TRIGGERS: usize = 20;
/// Padrões de pasta por lista (`read`/`surface`) de um vínculo.
pub const MAX_GLOBS: usize = 32;

/// Um bot: um agent com identidade (nome, descrição, avatar), missão, alcance (os vínculos) e gatilhos. O
/// pedido direto e os agendamentos estão sempre disponíveis; os gatilhos de PR decidem o que ele faz sozinho.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Bot {
    pub id: Uuid,
    /// Único, sem diferenciar maiúsculas.
    pub name: String,
    /// Só o modelo inicial na tela; o que o bot faz vem dos gatilhos.
    #[serde(default)]
    pub kind: BotKind,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub avatar: Option<crate::model::Avatar>,
    /// O agent das execuções (`Manager::bot_run`) e o analista, se `analyst_preset_id` estiver vazio. Sem preset:
    /// o agent padrão do projeto.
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
    /// Preset do analista (roda sempre só leitura). Sem preset: `preset_id`, senão o agent padrão do app, sem
    /// instruções.
    #[serde(default)]
    pub analyst_preset_id: Option<Uuid>,
    /// Preset das tarefas de edição no destino.
    #[serde(default)]
    pub editor_preset_id: Option<Uuid>,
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum BotKind {
    /// Revisor de documentação (o padrão dos bots antigos).
    #[default]
    Docs,
    General,
}

/// O que o usuário edita num bot; o daemon cuida de id e datas.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotInput {
    pub name: String,
    /// Sem ele: o do bot, ou `docs` no bot novo.
    #[serde(default)]
    #[ts(optional)]
    pub kind: Option<BotKind>,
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
    pub analyst_preset_id: Option<Uuid>,
    #[serde(default)]
    #[ts(optional)]
    pub editor_preset_id: Option<Uuid>,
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
    /// Padrões (`**`, `*`, `?`) dos arquivos do destino que o analista pode ler. Vazio: os `.md` e `.mdx` de
    /// qualquer pasta (`evidence::DEFAULT_READ`).
    #[serde(default)]
    pub read: Vec<String>,
    /// Padrões dos arquivos da origem que são superfície pública. Vazio: todo arquivo alterado conta.
    #[serde(default)]
    pub surface: Vec<String>,
    #[serde(default)]
    pub edit: LinkEdit,
    /// Teto de autonomia da tarefa de edição (nunca `full`).
    #[serde(default = "default_ceiling")]
    pub ceiling: Autonomy,
    #[serde(default)]
    pub publish: PublishWhen,
    /// Instruções extras deste vínculo para o analista e o editor.
    #[serde(default)]
    pub instructions: String,
}

fn default_ceiling() -> Autonomy {
    Autonomy::Edit
}

fn is_zero(n: &u32) -> bool {
    *n == 0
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
    pub surface: Vec<String>,
    #[serde(default)]
    pub edit: LinkEdit,
    #[serde(default = "default_ceiling")]
    pub ceiling: Autonomy,
    #[serde(default)]
    pub publish: PublishWhen,
    #[serde(default)]
    pub instructions: String,
}

/// Se o bot pode editar o destino.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum LinkEdit {
    /// Só aponta a lacuna.
    Off,
    /// "Preparar edição" cria o item planejado no destino; o usuário inicia.
    #[default]
    Propose,
    /// O daemon pode iniciar a edição sozinho (a publicação continua do usuário).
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

/// Quando a correção no destino pode ser publicada sem aviso.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PublishWhen {
    Immediately,
    OnSourceMerge,
    #[default]
    OnSourceRelease,
}

impl PublishWhen {
    /// O que espera mais dos dois (`immediately` < `on_source_merge` < `on_source_release`).
    pub fn strictest(self, other: Self) -> Self {
        let rank = |when: Self| match when {
            Self::Immediately => 0,
            Self::OnSourceMerge => 1,
            Self::OnSourceRelease => 2,
        };
        if rank(other) > rank(self) { other } else { self }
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
    /// Uma tarefa falhou num projeto que o bot alcança.
    TaskFailed,
    /// A vigia dos work items viu um item novo num board de um projeto que o bot alcança.
    WorkItemAdded,
}

impl RunSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Schedule => "schedule",
            Self::PullOpened => "pull_opened",
            Self::PullUpdated => "pull_updated",
            Self::PullMerged => "pull_merged",
            Self::TaskFailed => "task_failed",
            Self::WorkItemAdded => "work_item_added",
        }
    }

    /// Ninguém está olhando: a execução roda com `Autonomy::unattended` e o bot pausado recusa.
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
            Self::TaskFailed => Some(TriggerEvent::TaskFailed),
            Self::WorkItemAdded => Some(TriggerEvent::WorkItemAdded),
        }
    }
}

impl From<TriggerEvent> for RunSource {
    fn from(event: TriggerEvent) -> Self {
        match event {
            TriggerEvent::PullOpened => Self::PullOpened,
            TriggerEvent::PullUpdated => Self::PullUpdated,
            TriggerEvent::PullMerged => Self::PullMerged,
            TriggerEvent::TaskFailed => Self::TaskFailed,
            TriggerEvent::WorkItemAdded => Self::WorkItemAdded,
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
/// `None` sem mensagem.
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
            EventKind::UserMessage { text, .. } if !text.trim().is_empty() => format!("**Usuário:** {}", clip(text)),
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
    Some(format!(
        "Contexto da conversa que fez o pedido (as últimas mensagens, como referência; o pedido é o que vem acima):\n\n{}",
        picked.join("\n\n")
    ))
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
    /// Uma tarefa terminou com falha num projeto que o bot alcança ([`Bot::reaches`]). Nunca a tarefa aberta por um
    /// bot nem uma subtarefa.
    TaskFailed,
    /// A vigia dos work items viu um item novo num board de um projeto que o bot alcança.
    WorkItemAdded,
}

impl TriggerEvent {
    /// Evento de PR (a vigia dos PRs pelo `gh`).
    pub fn is_pull(self) -> bool {
        matches!(self, Self::PullOpened | Self::PullUpdated | Self::PullMerged)
    }

    /// A ação vale para o evento: a revisão de documentação só existe para um PR.
    pub fn accepts(self, action: TriggerAction) -> bool {
        match action {
            TriggerAction::Run => true,
            TriggerAction::DocsReview => self.is_pull(),
        }
    }
}

/// O que um gatilho faz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TriggerAction {
    /// Abre uma tarefa do bot com o pedido (`Manager::bot_run`).
    Run,
    /// O parecer conferido de documentação (ADR 0033): abre ou atualiza o pedido do PR e analisa.
    DocsReview,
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
    /// `{{pull.url}}`, `{{pull.title}}`, `{{pull.number}}` e `{{pull.repo}}`; de tarefa que falhou, `{{task.title}}`,
    /// `{{task.id}}` e `{{task.error}}`; de item novo, `{{item.title}}`, `{{item.url}}`, `{{item.id}}` e
    /// `{{item.provider}}` (`events::expand*`). Vazio: a missão basta.
    #[serde(default)]
    pub prompt: String,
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
    /// Lacunas de documentação pendentes.
    pub pending: u32,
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
        let title = task
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .or_else(|| task.spec.prompt.lines().map(str::trim).find(|l| !l.is_empty()))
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

/// Um PR do GitHub, pelo endereço.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullRef {
    pub owner: String,
    pub repo: String,
    pub number: u32,
}

impl PullRef {
    /// `https://github.com/<owner>/<repo>`, em minúsculas: a "home" que distingue o mesmo número em outro repositório.
    pub fn home(&self) -> String {
        format!("https://github.com/{}/{}", self.owner, self.repo).to_lowercase()
    }

    pub fn url(&self) -> String {
        format!("https://github.com/{}/{}/pull/{}", self.owner, self.repo, self.number)
    }

    /// `owner/repo#n`.
    pub fn label(&self) -> String {
        format!("{}/{}#{}", self.owner, self.repo, self.number)
    }
}

/// O PR acompanhado por um bot: a identidade que atravessa os commits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct DocRequest {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub pull: PullRef,
    #[serde(default)]
    pub title: String,
    pub source_project: Uuid,
    pub state: RequestState,
    /// Último head SHA visto no PR.
    #[serde(default)]
    pub head_sha: Option<String>,
    #[serde(default)]
    pub merge_sha: Option<String>,
    /// Release (tag) que contém o merge, quando conhecida, ou `manual` se o usuário marcou.
    #[serde(default)]
    pub release_tag: Option<String>,
    /// Veredito da última análise válida (para a lista).
    #[serde(default)]
    pub verdict: Option<Verdict>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum RequestState {
    Open,
    Merged,
    Released,
    ClosedUnmerged,
}

/// Um parecer para um head SHA.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Analysis {
    pub id: Uuid,
    pub request_id: Uuid,
    pub bot_id: Uuid,
    pub head_sha: String,
    #[serde(default)]
    pub base_sha: Option<String>,
    /// Reanalisar o mesmo SHA cria outra geração.
    #[serde(default)]
    pub generation: u32,
    pub status: AnalysisStatus,
    /// O que foi (ou não) consultado em cada destino.
    #[serde(default)]
    pub targets: Vec<TargetCoverage>,
    /// O parecer já conferido.
    #[serde(default)]
    pub report: Option<Report>,
    /// Citações do modelo que não conferiram com o blob.
    #[serde(default)]
    pub rejected: Vec<RejectedCitation>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub agent: Option<crate::model::AgentKind>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    #[serde(default)]
    pub cost_estimated: bool,
    pub started_at: DateTime<Utc>,
    #[serde(default)]
    pub finished_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub superseded_by: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum AnalysisStatus {
    Running,
    Done,
    Failed,
    /// O daemon caiu no meio; refazer é explícito.
    Interrupted,
    Cancelled,
}

/// A consulta de um destino.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TargetCoverage {
    pub project_id: Uuid,
    /// Nome do projeto no momento da análise.
    pub name: String,
    #[serde(default)]
    pub role: String,
    /// Commit lido. `None`: não foi possível ler.
    #[serde(default)]
    pub sha: Option<String>,
    /// Arquivos lidos.
    #[serde(default)]
    pub files: u32,
    /// O pacote passou do teto e parte ficou de fora.
    #[serde(default)]
    pub truncated: bool,
    /// Commit do branch padrão no GitHub, quando difere do lido (checkout local defasado).
    #[serde(default)]
    pub remote_sha: Option<String>,
    pub state: CoverageState,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum CoverageState {
    NeedsUpdate,
    Covered,
    /// Consultado e não diz nada sobre o assunto (não é lacuna).
    ConsultedSilent,
    NoImpact,
    Undetermined,
    /// Não foi possível consultar.
    Unreachable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    NeedsUpdate,
    Covered,
    NoImpact,
    Undetermined,
    /// Algum destino não foi consultado e nada mais pede atualização.
    Incomplete,
}

/// Um trecho de arquivo num commit, com a citação literal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Citation {
    pub project_id: Uuid,
    pub sha: String,
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub quote: String,
}

/// O que mudou, dito pelo modelo e provado na origem.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Fact {
    pub subject: String,
    #[serde(default)]
    pub before: Option<String>,
    #[serde(default)]
    pub after: Option<String>,
    #[serde(default)]
    pub evidence: Vec<Citation>,
}

/// Uma passagem que ficou falsa ou enganosa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct GapFinding {
    pub subject: String,
    pub citation: Citation,
    pub why: String,
    #[serde(default)]
    pub proposal: String,
    /// A passagem não cita o valor antigo, mas depende dele (ex.: "renovar a cada 12 h").
    #[serde(default)]
    pub derived: bool,
}

/// Uma passagem que já diz o fato novo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CoveredFinding {
    pub subject: String,
    pub citation: Citation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RejectedCitation {
    pub citation: Citation,
    pub reason: String,
}

/// O parecer conferido.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Report {
    pub verdict: Verdict,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub facts: Vec<Fact>,
    #[serde(default)]
    pub gaps: Vec<GapFinding>,
    #[serde(default)]
    pub covered: Vec<CoveredFinding>,
    /// Por que a mudança não tem impacto documental, quando for o caso.
    #[serde(default)]
    pub no_impact_reason: Option<String>,
    /// O que falta para decidir.
    #[serde(default)]
    pub missing: Vec<String>,
}

/// Uma pendência de documentação que sobrevive às análises.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Gap {
    pub id: Uuid,
    pub request_id: Uuid,
    pub bot_id: Uuid,
    /// Cópia do vínculo no nascimento da lacuna: mudar o vínculo depois não a altera.
    pub link: BotLink,
    pub target_project: Uuid,
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub quote: String,
    pub subject: String,
    /// `destino + arquivo + assunto` normalizados: casa a lacuna entre análises.
    pub fingerprint: String,
    pub why: String,
    #[serde(default)]
    pub proposal: String,
    #[serde(default)]
    pub derived: bool,
    pub state: GapState,
    pub first_analysis: Uuid,
    pub last_analysis: Uuid,
    /// Head SHA da origem em que a lacuna foi vista por último.
    pub last_sha: String,
    /// Commit do destino em que a citação foi conferida.
    pub target_sha: String,
    #[serde(default)]
    pub work_item_id: Option<Uuid>,
    #[serde(default)]
    pub task_id: Option<Uuid>,
    /// Outra lacuna no mesmo arquivo que precisa terminar antes desta (uma edição por arquivo por vez).
    #[serde(default)]
    pub after_gap: Option<Uuid>,
    #[serde(default)]
    pub published: Option<PublishedPull>,
    /// Arquivos que a edição mudou no destino (preenchido quando fica pronta); é o que a publicação envia.
    #[serde(default)]
    pub files: Vec<String>,
    /// Quantas vezes a edição foi preparada: a geração do preparo, que entra no `client_ref` da tarefa a partir da
    /// segunda (`bot-gap:{lacuna}`, `bot-gap:{lacuna}:2`...).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub prepared: u32,
    /// Motivo de ignorar, de conflito ou de desatualização.
    #[serde(default)]
    pub note: Option<String>,
    /// Avaliação do usuário: a lacuna era útil (`true`) ou falsa (`false`).
    #[serde(default)]
    pub feedback: Option<bool>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum GapState {
    Open,
    /// Item planejado criado no destino; edição em andamento.
    Preparing,
    /// Edição pronta (worktree em revisão), esperando publicar.
    Ready,
    /// PR aberto no destino.
    Published,
    /// Conferido no branch padrão do destino.
    Done,
    /// O PR de origem foi fechado sem merge.
    Obsolete,
    /// Um commit novo mudou o fato exigido; o usuário decide.
    Stale,
    /// Duas origens exigem valores incompatíveis na mesma passagem.
    Conflict,
    /// O vínculo do destino foi removido.
    Orphaned,
    Ignored,
}

impl GapState {
    /// Ainda pede trabalho (aparece nas pendências).
    pub fn is_pending(self) -> bool {
        matches!(self, Self::Open | Self::Preparing | Self::Ready | Self::Published | Self::Stale | Self::Conflict)
    }
}

/// O PR aberto no destino pela publicação.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PublishedPull {
    pub url: String,
    pub number: u32,
    pub branch: String,
    #[serde(default)]
    pub state: PublishedState,
    /// O commit que o bot pôs no branch. Publicar de novo só move o branch se ele ainda estiver nesse commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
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
    #[serde(default)]
    pub request_id: Option<Uuid>,
    #[serde(default)]
    pub gap_id: Option<Uuid>,
    pub at: DateTime<Utc>,
    pub kind: BotEventKind,
    /// Texto curto para a tela (pt), já sem segredos.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum BotEventKind {
    RequestOpened,
    AnalysisStarted,
    AnalysisDone,
    AnalysisFailed,
    Superseded,
    GapOpened,
    GapChanged,
    PullMerged,
    PullClosed,
    Released,
    EditPrepared,
    Published,
    /// Um gatilho disparou (a execução foi aberta ou o pedido de documentação, analisado).
    TriggerFired,
    /// Um gatilho disparou e a ação falhou (não tenta de novo).
    TriggerFailed,
}

/// O pedido com as análises e as lacunas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RequestDetail {
    pub request: DocRequest,
    /// Da mais nova para a mais antiga.
    pub analyses: Vec<Analysis>,
    pub gaps: Vec<Gap>,
}

/// Um pedido com lacunas pendentes, para a aba Pendências.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotPending {
    pub request: DocRequest,
    pub gaps: Vec<Gap>,
}
