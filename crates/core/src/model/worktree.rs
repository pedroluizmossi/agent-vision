//! Worktree da tarefa isolada e o pull request que sai dela.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::Task;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WorktreeState {
    /// A pasta e a branch existem; dá para revisar, mesclar ou descartar.
    Active,
    Merged,
    Discarded,
}

/// Cópia de trabalho isolada de uma tarefa (`git worktree` numa branch `av/…`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskWorktree {
    /// Raiz do repositório de origem.
    pub repo: String,
    /// Nome da worktree no repositório de origem.
    pub name: String,
    /// Raiz da worktree.
    pub path: String,
    /// Pasta dentro da worktree equivalente ao `cwd` da tarefa; é onde o agent roda.
    pub dir: String,
    pub branch: String,
    /// A branch escolhida no envio, que recebe o merge e o pull request. Ausente: a que o projeto tiver aberta ao mesclar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub target: Option<String>,
    /// Commit em que a worktree nasceu. A branch pode ter passado a partir de outro (`git reset`, rebase): quem compara
    /// ou publica usa `git::start_point`.
    pub base: String,
    /// O ponto de partida conferido no começo do último turno e, mesclada, o que valia ao mesclar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub start: Option<String>,
    /// Mesclada sem que desse para saber de onde ela partia: o diff continua sem resposta.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub start_unknown: bool,
    /// Onde o HEAD estava e de onde a branch partia, conferidos no começo e no fim de cada turno (`git::mark_start`). O
    /// último é o ponto mais recente; os de antes, o fim de cada linha de histórico que a branch deixou.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trail: Vec<StartMark>,
    /// Os commits que o pull request da tarefa já teve. O publicado pela API não descende do trabalho da worktree, mas é o
    /// mesmo trabalho: a branch que o contém não serve de ponto de partida ([`Task::note_pull`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub published: Vec<String>,
    /// Commit com o trabalho da tarefa, gravado ao mesclar.
    #[serde(default)]
    pub commit: Option<String>,
    /// Árvore da worktree no início do turno mais recente, para alternar entre diff acumulado e diff do último turno.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_base_tree: Option<String>,
    pub state: WorktreeState,
    /// A worktree foi mesclada ou descartada, mas a pasta ou a branch não saiu (no Windows, um processo ainda
    /// está na pasta). O daemon tenta de novo até conseguir.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cleanup_pending: bool,
}

/// Se a worktree de uma tarefa nova recebe os arquivos do `.worktreeinclude` do projeto (`Manager::worktree_include`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorktreeIncludeSetting {
    pub enabled: bool,
}

/// Um ponto do histórico de uma worktree em que a base dela foi conferida (`TaskWorktree.trail`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct StartMark {
    pub head: String,
    pub start: String,
    /// O commit de partida foi reescrito pela tarefa e saiu do histórico.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rewritten: bool,
    /// Quando, em segundos.
    pub at: i64,
}

/// O pull request de uma tarefa isolada: o trabalho da worktree publicado no provedor do repositório (ADR 0038).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskPull {
    pub url: String,
    pub number: u32,
    #[serde(default = "crate::providers::legacy::provider")]
    pub provider: crate::integrations::ProviderId,
    #[serde(default = "crate::providers::legacy::host")]
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub branch: String,
    /// O commit no vínculo ou na última publicação. Atualizar só move o branch se ele ainda estiver aqui.
    pub commit: String,
    /// O ponto de partida da worktree na última publicação. `None` no PR só vinculado e nos publicados antes de ele ser
    /// guardado, que partiram do commit em que a worktree nasceu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub base: Option<String>,
    #[serde(default)]
    pub state: crate::bots::PublishedState,
    /// Os checks do último commit, na última consulta; `None` antes da primeira.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub checks: Option<PullChecks>,
    /// O que falta para mesclar, na última consulta. Só se o provedor diz, como o tamanho.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub standing: Option<PullStanding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<PullSize>,
    /// O título no serviço, na última consulta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    pub published_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub checked_at: Option<DateTime<Utc>>,
    /// O resumo do título e da descrição que saíram daqui por último (`task_pull::fingerprint`): diferente do que está no
    /// serviço, alguém os editou lá. `None` no PR só vinculado e nos publicados antes de ele ser guardado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    // Até a primeira publicação pelo daemon, o commit vinculado precisa estar na worktree.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub linked: bool,
}

/// Os checks de um PR, contados, e os que falharam.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullChecks {
    pub passed: u32,
    pub failed: u32,
    pub pending: u32,
    /// Os que falharam, até [`crate::task_pull::MAX_FAILING`].
    #[serde(default)]
    pub failing: Vec<PullCheck>,
}

impl PullChecks {
    /// Como os checks acabaram: `Some(false)` já na primeira falha; `None` com algum ainda rodando, ou sem nenhum.
    pub fn ended(&self) -> Option<bool> {
        if self.failed > 0 {
            return Some(false);
        }
        (self.pending == 0 && self.passed > 0).then_some(true)
    }
}

/// O que um pull request mostra ainda muda: ele está aberto, ou foi mesclado com checks rodando.
pub fn pull_moves(state: crate::bots::PublishedState, checks: Option<&PullChecks>) -> bool {
    use crate::bots::PublishedState;
    match state {
        PublishedState::Open => true,
        PublishedState::Merged => checks.is_some_and(|c| c.pending > 0),
        PublishedState::Closed => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullCheck {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
}

/// Se um PR aberto pode ser mesclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PullMerge {
    /// Nada impede: nem conflito, nem check, nem revisão.
    Ready,
    /// Conflito com a branch de destino.
    Conflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PullReview {
    Approved,
    ChangesRequested,
    /// O repositório exige uma revisão que ainda falta.
    Required,
    /// Ninguém revisou, e o repositório não exige.
    NotReviewed,
}

/// O tamanho da mudança de um PR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullSize {
    pub additions: u32,
    pub deletions: u32,
    pub files: u32,
}

/// O que falta para um PR ser mesclado. `None` num campo: o provedor não disse.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullStanding {
    #[serde(default)]
    pub draft: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub merge: Option<PullMerge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub review: Option<PullReview>,
}

/// Worktree aberta de uma tarefa, com o espaço que ocupa (`GET /api/worktrees`).
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct OpenWorktree {
    pub task: Task,
    /// Bytes dos arquivos da worktree; `None` se a pasta sumiu.
    pub size_bytes: Option<u64>,
    /// A contagem parou no limite de arquivos: o tamanho real é maior.
    pub size_partial: bool,
}

/// Worktrees abertas e pastas na pasta de worktrees que nenhuma tarefa usa mais.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorktreeReport {
    pub open: Vec<OpenWorktree>,
    pub orphans: Vec<String>,
}

/// A worktree aberta de uma tarefa e o que o merge dela encontraria agora (`GET /api/worktrees/checks`).
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorktreeCheck {
    pub task_id: Uuid,
    /// Raiz do repositório de origem: só worktrees do mesmo disputam arquivos.
    pub repo: String,
    pub check: Option<crate::git::MergeCheck>,
    /// Por que não deu para ler a worktree.
    pub error: Option<String>,
}
