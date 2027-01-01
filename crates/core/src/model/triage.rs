//! A triagem das worktrees paradas em revisão: o Coveiro (ADR 0124).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Task, TaskStatus};

/// O destino que a triagem sugere para uma worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WorktreeFate {
    /// Nenhum commit nem arquivo mudado.
    Unchanged,
    /// O git prova que o trabalho já está numa branch de destino.
    Merged,
    /// Quase todas as linhas já estão lá. É um indício, não uma prova.
    Likely,
    /// Não dá para dizer que morreu.
    Doubtful,
    /// A pasta sumiu e a branch ficou.
    Lost,
    /// A pasta e a branch sumiram: não há o que recuperar.
    Gone,
    /// Entregue por um pull request mesclado: encerra sozinha (ADR 0121).
    Delivered,
    /// Alguém ainda a usa.
    Busy,
}

/// Por que a triagem deu aquele destino.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TriageReason {
    NoChanges,
    /// Mesclar agora não mudaria `into`.
    MergeChangesNothing,
    /// O commit `proof` de `into` tem o mesmo patch.
    SamePatch,
    SimilarLines,
    DifferentLines,
    /// As linhas batem, mas há binário, arquivo grande ou arquivo apagado que não bate.
    PartlyCompared,
    /// Nenhuma linha serve de comparação.
    NothingToCompare,
    /// Há commits, e a soma deles não muda nada.
    NetsToNothing,
    /// Um pull request foi mesclado e algo ficou fora dele (`worktree.delivery`).
    LeftOutOfPull,
    /// Não deu para ler (`error`).
    Unreadable,
    FolderMissing,
    NothingLeft,
    ClosesItself,
    /// Turno, fila, pergunta, revisor, subtarefa, serviço ou terminal na pasta.
    InUse,
    /// A tarefa que delegou, ou uma acima dela, ainda trabalha.
    ParentActive,
}

/// O que a triagem contou.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TriageFacts {
    pub folder: bool,
    pub branch: bool,
    /// Commits próprios da tarefa.
    pub commits: usize,
    /// Arquivos mudados sem commit, sem os ignorados.
    pub uncommitted: usize,
    /// Arquivos que o trabalho todo muda, e quantos deles são novos ou apagados.
    pub files: usize,
    pub new_files: usize,
    pub removed_files: usize,
    pub additions: usize,
    pub deletions: usize,
    /// A branch com que foi comparada.
    pub into: Option<String>,
    /// `into` é a branch principal do projeto ou a escolhida no envio, e não só a que a pasta do projeto tem aberta.
    pub in_main: bool,
    /// O commit de `into` com o mesmo patch.
    pub proof: Option<String>,
    /// Quantos por cento das linhas acrescentadas já estão no mesmo arquivo de `into`.
    pub similarity: Option<u8>,
    /// Nomes dos arquivos que o git ignora e só existem assim na worktree: não entram na cópia.
    pub ignored: Vec<String>,
    pub ignored_more: usize,
}

/// Uma tarefa em revisão diante da triagem.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorktreeTriage {
    pub task: Task,
    pub fate: WorktreeFate,
    pub reason: TriageReason,
    pub facts: TriageFacts,
    pub error: Option<String>,
    /// É entrega de um plano ou passo de um workflow, que têm o próprio fechamento.
    pub planned: bool,
    /// Pode vir marcada para o descarte.
    pub preselect: bool,
    /// Dá para descartar por aqui.
    pub discardable: bool,
    /// O que foi examinado. O descarte o manda de volta, e recusa se mudou.
    pub stamp: String,
    pub opinion: Option<TriageOpinion>,
}

/// O que há nas worktrees em revisão (`GET /api/worktrees/triage`).
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TriageReport {
    pub items: Vec<WorktreeTriage>,
    /// Onde as cópias ficam.
    pub patches: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TriageVerdict {
    Merged,
    Superseded,
    Stands,
    Unknown,
}

/// O laudo de um agent, pedido pelo usuário. Só informa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TriageOpinion {
    /// A tarefa que o escreve.
    pub task_id: Uuid,
    pub status: TaskStatus,
    /// `null` enquanto ela trabalha, ou se a resposta não disse.
    pub verdict: Option<TriageVerdict>,
    pub text: Option<String>,
    /// O trabalho mudou depois do laudo.
    pub stale: bool,
    pub at: DateTime<Utc>,
}

/// Uma tarefa que o usuário marcou, com o selo que ele viu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(deny_unknown_fields)]
pub struct TriagePick {
    pub id: Uuid,
    pub stamp: String,
}

/// O que aconteceu com uma tarefa marcada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TriageOutcome {
    pub id: Uuid,
    /// `null`: feito.
    pub error: Option<String>,
    /// A cópia do que foi descartado. `null` quando não havia o que copiar. Com `error`, a worktree já saiu e só a gravação falhou.
    pub patch: Option<String>,
}
