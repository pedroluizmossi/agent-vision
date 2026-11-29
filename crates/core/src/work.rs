//! Planejamento do projeto. A fila, os turnos e o custo pertencem às execuções (`Task`).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkKind")]
#[serde(rename_all = "snake_case")]
pub enum WorkKind { Epic, Feature, Task }

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkStatus")]
#[serde(rename_all = "snake_case")]
pub enum WorkStatus {
    #[default]
    Open,
    InProgress,
    Waiting,
    InReview,
    Accepted,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkFields")]
pub struct WorkFields {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    #[serde(default)]
    pub criteria: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<Uuid>,
    #[serde(default)]
    pub review_required: bool,
    #[serde(default)]
    pub integration_required: bool,
}

/// Descendente novo na gravação de um plano. O pai vem da estrutura da árvore.
#[derive(Debug, Deserialize)]
pub struct WorkChild {
    pub kind: WorkKind,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub criteria: Vec<String>,
    #[serde(default)]
    pub children: Vec<WorkChild>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkItem")]
pub struct WorkItem {
    pub id: Uuid,
    pub project_id: Uuid,
    pub kind: WorkKind,
    #[serde(flatten)]
    pub fields: WorkFields,
    pub status: WorkStatus,
    pub execution_id: Option<Uuid>,
    pub note: Option<String>,
    pub evidence: Vec<String>,
    pub accepted_at: Option<DateTime<Utc>>,
    pub revision: i64,
}

/// Uma execução e o item de trabalho a que ela foi atribuída. Auxiliares não têm linha própria: valem
/// pela execução raiz (`Task::root_id`).
#[derive(Clone, Debug, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkExecution")]
pub struct WorkExecution {
    pub execution_id: Uuid,
    pub item_id: Uuid,
}

/// O planejamento de todos os projetos, para as telas que mostram o trabalho fora do backlog.
#[derive(Clone, Debug, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkOverview")]
pub struct WorkOverview {
    pub items: Vec<WorkItem>,
    pub executions: Vec<WorkExecution>,
}

#[derive(Clone, Copy, Debug, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkAction")]
#[serde(rename_all = "snake_case")]
pub enum WorkAction { Accept, Reopen, RequestChanges }

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkSyncMode")]
#[serde(rename_all = "snake_case")]
pub enum SyncMode { Manual, Automatic }

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkSyncDirection")]
#[serde(rename_all = "snake_case")]
pub enum SyncDirection { Inbound, Outbound, Both }

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkSyncAuthority")]
#[serde(rename_all = "snake_case")]
pub enum SyncAuthority { Local, Remote }

#[derive(Clone, Debug, Deserialize, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkPolicy")]
pub struct SyncPolicy {
    pub provider: crate::integrations::ProviderId,
    pub mode: SyncMode,
    pub direction: SyncDirection,
    pub authority: SyncAuthority,
    pub states: std::collections::BTreeMap<WorkStatus, String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkExternalLink")]
pub struct ExternalWork {
    pub provider: crate::integrations::ProviderId,
    pub item: String,
    pub url: String,
    pub remote_state: Option<String>,
    pub synced_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub local_status: WorkStatus,
}
