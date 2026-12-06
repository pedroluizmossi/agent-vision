//! Bot de documentação: lê um PR de produto, consulta a documentação dos projetos vinculados e diz se
//! alguma promessa ficou errada (ADR 0033). Regras:
//!
//! - **O bot é configuração** ([`Bot`]): presets do analista e do editor e os vínculos entre projetos. Não
//!   tem conversa nem memória. O que atravessa os PRs é dado conferido: as lacunas abertas.
//! - **O PR é a identidade do trabalho** ([`DocRequest`], um por `bot + repositório + número`). Cada commit
//!   analisado é uma [`Analysis`] imutável; reanalisar cria outra, e a anterior fica `superseded_by`.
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
/// Padrões de pasta por lista (`read`/`surface`) de um vínculo.
pub const MAX_GLOBS: usize = 32;

/// Um bot cadastrado uma vez e vinculado a vários projetos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Bot {
    pub id: Uuid,
    /// Único, sem diferenciar maiúsculas.
    pub name: String,
    #[serde(default)]
    pub kind: BotKind,
    /// Preset do analista (roda sempre só leitura). Sem preset: o agent padrão do app, sem instruções.
    #[serde(default)]
    pub analyst_preset_id: Option<Uuid>,
    /// Preset das tarefas de edição no destino.
    #[serde(default)]
    pub editor_preset_id: Option<Uuid>,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub links: Vec<BotLink>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum BotKind {
    #[default]
    Docs,
}

/// O que o usuário edita num bot; o daemon cuida de id e datas. Vínculo sem `id` é novo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotInput {
    pub name: String,
    #[serde(default)]
    #[ts(optional)]
    pub analyst_preset_id: Option<Uuid>,
    #[serde(default)]
    #[ts(optional)]
    pub editor_preset_id: Option<Uuid>,
    #[serde(default)]
    #[ts(optional)]
    pub paused: Option<bool>,
    #[serde(default)]
    pub links: Vec<BotLinkInput>,
}

/// "Mudanças públicas em `from` podem afetar `to`."
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BotLink {
    pub id: Uuid,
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
    #[serde(default)]
    #[ts(optional)]
    pub id: Option<Uuid>,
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
