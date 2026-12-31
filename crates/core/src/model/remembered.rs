//! O que a conversa já sabia ao começar ([`crate::Task::remembered`]): o app mostra, e o texto que o agent lê vai nas instruções.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::preferences::RuleOwner;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct Remembered {
    pub rules: Vec<RememberedRule>,
    pub tasks: Vec<RememberedTask>,
    pub decisions: Vec<RememberedDecision>,
}

/// Uma regra entregue, com o texto que ela tinha no envio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RememberedRule {
    pub id: Uuid,
    pub text: String,
    pub owner: RuleOwner,
}

/// Como terminou uma das últimas conversas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RememberedTask {
    pub id: Uuid,
    pub title: String,
    pub outcome: String,
    /// Terminou bem.
    pub good: bool,
}

/// O que o usuário já respondeu sobre o mesmo pull request ou a mesma issue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RememberedDecision {
    pub task_id: Uuid,
    /// O item, como `#45`.
    pub about: String,
    pub question: String,
    pub answer: String,
    pub at: DateTime<Utc>,
}
