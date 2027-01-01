//! Esperas: o que uma conversa pediu para acompanhar fora das subtarefas dela (ADR 0079).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Task, TaskStatus, WaitReason};
use crate::workflows::WorkflowRunStatus;

/// O que encerrou uma espera.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WatchOutcome {
    Finished,
    Failed,
    Cancelled,
    /// O alvo parou numa pergunta: no fim do turno (`Task.asking`) ou no meio dele (`WaitReason::Permission`).
    Question,
    /// O alvo foi apagado.
    Deleted,
    /// O prazo acabou antes.
    Expired,
    /// O serviço saiu sem ninguém pedir.
    Exited,
}

impl WatchOutcome {
    /// Como uma execução de workflow encerra a espera. Parada numa confirmação ela segue aberta: a pergunta já chega ao usuário, e
    /// só ele responde.
    pub fn of_run(status: WorkflowRunStatus) -> Option<Self> {
        match status {
            WorkflowRunStatus::Succeeded => Some(Self::Finished),
            WorkflowRunStatus::Failed => Some(Self::Failed),
            WorkflowRunStatus::Cancelled => Some(Self::Cancelled),
            WorkflowRunStatus::Running | WorkflowRunStatus::WaitingHuman => None,
        }
    }

    /// O valor da coluna `outcome`, igual ao do JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Finished => "finished",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Question => "question",
            Self::Deleted => "deleted",
            Self::Expired => "expired",
            Self::Exited => "exited",
        }
    }

    /// O que o estado de agora do alvo encerra; `None` se ele ainda trabalha.
    pub fn of(task: &Task) -> Option<Self> {
        match task.status {
            TaskStatus::Failed => Some(Self::Failed),
            TaskStatus::Cancelled => Some(Self::Cancelled),
            // Entre um turno e outro: a mensagem da fila abre o próximo em seguida.
            TaskStatus::Review | TaskStatus::Completed if !task.queue.is_empty() => None,
            TaskStatus::Review | TaskStatus::Completed if task.asking => Some(Self::Question),
            TaskStatus::Review | TaskStatus::Completed => Some(Self::Finished),
            _ => (task.waiting == Some(WaitReason::Permission)).then_some(Self::Question),
        }
    }
}

/// Onde está uma espera.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WatchState {
    /// O alvo ainda trabalha.
    Waiting,
    /// Aconteceu, e espera a conversa poder abrir um turno.
    Ready,
    /// O turno que leva o aviso foi aberto, mas a CLI ainda não confirmou.
    Sending,
    /// Não deu para abrir o turno; o motivo está em `reason`.
    Held,
    Delivered,
    /// Retirada pelo usuário, pelo agent ou pelo fim da conversa.
    Cancelled,
}

/// Uma espera de uma conversa por uma tarefa, um chat, uma execução de workflow, a queda de um serviço ou os checks de um pull request.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Watch {
    pub id: Uuid,
    /// A conversa que pediu.
    pub waiter: Uuid,
    /// A tarefa; num serviço ou num workflow, a execução dele.
    pub target: Uuid,
    /// O alvo é a execução de um serviço.
    pub service: bool,
    /// O alvo é a execução de um workflow.
    pub workflow: bool,
    /// O endereço do pull request, se o alvo são os checks dele; `target` é só um id tirado do endereço.
    pub pull: Option<String>,
    /// O nome do alvo quando a espera foi pedida: vale também depois de ele ser apagado.
    pub title: String,
    pub state: WatchState,
    /// `null` enquanto nada aconteceu.
    pub outcome: Option<WatchOutcome>,
    pub deadline: DateTime<Utc>,
    pub reason: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Um aviso dentro do turno que o levou à conversa.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WatchItem {
    pub watch: Uuid,
    pub target: Uuid,
    pub title: String,
    pub outcome: WatchOutcome,
    /// O alvo é a execução de um serviço. Os avisos gravados antes disso são de tarefas.
    #[serde(default)]
    pub service: bool,
    /// O alvo é a execução de um workflow.
    #[serde(default)]
    pub workflow: bool,
    /// O endereço do pull request, se a espera era pelos checks dele.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pull: Option<String>,
    /// O estado do alvo na hora do aviso. `null`: foi apagado, ou não é uma tarefa.
    pub status: Option<TaskStatus>,
    /// O começo da resposta final do alvo; num workflow, como acabou cada passo e a última saída; num serviço, com que código ele saiu;
    /// num pull request, a conta dos checks.
    pub summary: Option<String>,
}

impl WatchItem {
    /// O que aconteceu, para o agent e para a leitura em texto.
    pub fn text(&self) -> String {
        match (self.outcome, self.status) {
            (WatchOutcome::Finished, _) if self.pull.is_some() => "os checks terminaram sem falha".into(),
            (WatchOutcome::Failed, _) if self.pull.is_some() => "há check que falhou".into(),
            (WatchOutcome::Cancelled, _) if self.pull.is_some() => "foi fechado sem merge".into(),
            (WatchOutcome::Expired, _) if self.pull.is_some() => "o prazo acabou com os checks sem terminar".into(),
            (WatchOutcome::Finished, _) => "terminou bem".into(),
            (WatchOutcome::Failed, _) => "falhou".into(),
            (WatchOutcome::Cancelled, _) => "foi cancelada".into(),
            (WatchOutcome::Question, _) => "parou com uma pergunta para o usuário".into(),
            (WatchOutcome::Deleted, _) if self.service => "foi apagado do cadastro".into(),
            (WatchOutcome::Deleted, _) => "foi apagada; não há resultado".into(),
            (WatchOutcome::Exited, _) => "saiu sem ninguém pedir".into(),
            (WatchOutcome::Expired, Some(status)) => format!("o prazo acabou, e ela segue em `{}`", status.as_str()),
            (WatchOutcome::Expired, None) if self.service => "o prazo acabou, e ele não caiu".into(),
            (WatchOutcome::Expired, None) if self.workflow => "o prazo acabou, e a execução não terminou".into(),
            (WatchOutcome::Expired, None) => "o prazo acabou".into(),
        }
    }
}
