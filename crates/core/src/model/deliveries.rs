//! Entregas das subtarefas à conversa que as abriu, e as notas entre elas.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{AgentKind, TaskStatus};
use crate::review_form::ReviewSeverity;

/// Uma entrega dentro do turno que a levou ao pai.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct DeliveryItem {
    pub delivery: Uuid,
    pub child: Uuid,
    /// `None`: a subtarefa foi apagada.
    pub status: Option<TaskStatus>,
    pub summary: Option<String>,
}

/// Um aviso ou achado de uma subtarefa dentro da mensagem que o levou ao pai.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct DeliveryNote {
    pub note: Uuid,
    pub child: Uuid,
    pub text: String,
    pub urgent: bool,
    /// A gravidade, quando é um achado (`report_finding`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub severity: Option<ReviewSeverity>,
    /// Veio de outra subtarefa da mesma tarefa (`notify_sibling`), e não de uma que esta delegou.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub sibling: bool,
}

impl From<&TaskNote> for DeliveryNote {
    fn from(note: &TaskNote) -> Self {
        Self { note: note.id, child: note.child, text: note.text.clone(), urgent: note.urgent, severity: note.severity, sibling: note.sibling }
    }
}

/// Onde está a entrega do resultado de uma subtarefa a quem a invocou.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    /// A subtarefa não assentou.
    Pending,
    /// Assentou e espera um turno do pai.
    Ready,
    /// O turno que a leva foi aberto, mas a CLI ainda não confirmou.
    Sending,
    Delivered,
    /// O pai a leu por `wait` ou `result`.
    Read,
    /// Não deu para abrir o turno; o motivo está em `reason`.
    Held,
    /// Não será entregue (o pai foi cancelado, ou a subtarefa recebeu outra instrução dele).
    Dropped,
}

/// Por que uma entrega foi retida ou descartada, ou a subtarefa dela não tem resultado. O que o código decide
/// sai daqui, nunca do texto em `reason`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum DeliveryReason {
    /// Quem invocou falhou. Só esta volta sozinha, no fim do próximo turno bom dele.
    ParentFailed,
    ParentCancelled,
    /// Quem invocou não registrou sessão.
    NoSession,
    /// A worktree de quem invocou foi encerrada.
    WorktreeClosed,
    /// A CLI de quem invocou não foi encontrada.
    CliMissing,
    ChildDeleted,
    /// Quem invocou mandou outra instrução à subtarefa.
    Superseded,
    /// Parada junto com as outras, com quem invocou já assentado.
    StoppedTogether,
    CancelledByParent,
    /// O texto em `reason` diz qual foi.
    Other,
}

impl DeliveryReason {
    /// O valor da coluna `reason_code`, igual ao do JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ParentFailed => "parent_failed",
            Self::ParentCancelled => "parent_cancelled",
            Self::NoSession => "no_session",
            Self::WorktreeClosed => "worktree_closed",
            Self::CliMissing => "cli_missing",
            Self::ChildDeleted => "child_deleted",
            Self::Superseded => "superseded",
            Self::StoppedTogether => "stopped_together",
            Self::CancelledByParent => "cancelled_by_parent",
            Self::Other => "other",
        }
    }
}

/// Aviso (`notify_parent`, ADR 0026) ou achado (`report_finding`, ADR 0093) de uma subtarefa para quem a delegou.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskNote {
    pub id: Uuid,
    /// Quem recebe: a tarefa que delegou, ou a irmã.
    pub parent: Uuid,
    /// Quem mandou.
    pub child: Uuid,
    pub text: String,
    pub urgent: bool,
    /// A gravidade, quando é um achado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub severity: Option<ReviewSeverity>,
    /// De uma irmã (`notify_sibling`, ADR 0094): `parent` é quem recebe, e não quem delegou `child`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub sibling: bool,
    pub created_at: DateTime<Utc>,
    /// Quando o pai viu o aviso (`wait`, no meio do turno ou turno de entrega). `None`: ainda não viu.
    pub read_at: Option<DateTime<Utc>>,
}

/// O resultado de uma invocação de subtarefa (`delegate` ou `send`), a caminho de quem a invocou.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Delivery {
    pub id: Uuid,
    pub parent: Uuid,
    pub child: Uuid,
    /// O turno da subtarefa que a invocação abriu.
    pub child_turn: u32,
    pub state: DeliveryState,
    /// O motivo em texto, para quem lê.
    pub reason: Option<String>,
    pub reason_code: Option<DeliveryReason>,
    /// O turno do pai que a levou.
    pub sent_turn: Option<u32>,
    /// O usuário cancelou a subtarefa (e não uma dependência).
    pub cancelled_by_user: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// O que aconteceu com as entregas de uma CLI e modelo, depois de a execução terminar. É registro, não
/// recomendação: com poucas entregas, a diferença entre dois grupos não quer dizer nada.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct DeliveryGroup {
    pub agent: AgentKind,
    pub model: Option<String>,
    /// Tarefas planejadas que tiveram a primeira entrega declarada no período.
    pub delivered: u64,
    pub accepted: u64,
    /// Aceitas com uma execução só e sem nenhuma devolução antes.
    pub first_try: u64,
    /// Devoluções: pedido de ajuste, devolução da coordenadora ou reabertura.
    pub returned: u64,
    /// Execuções em que a suíte do projeto rodou, e em quantas passou na primeira rodada.
    pub checks: u64,
    pub checks_first: u64,
    /// Revisões que deram veredito sobre a entrega, e quantas aprovaram sem ressalvas.
    pub reviews: u64,
    pub reviews_approved: u64,
    /// O consumo das entregas aceitas, somando as tentativas descartadas de cada item. `null` sem custo medido.
    pub accepted_cost: Option<f64>,
}
