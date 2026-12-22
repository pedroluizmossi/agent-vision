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
    /// Diagnóstico antes do conserto: a execução responsável investiga, registra o diagnóstico
    /// ([`WorkItem::diagnosis`]) e espera a liberação antes de mexer no código. Só vale em tarefa.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub diagnose_first: bool,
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
    /// O diagnóstico que a execução registrou num item com `diagnose_first`. Fica entre as tentativas e
    /// some quando o item é reaberto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnosis: Option<String>,
    /// O diagnóstico foi registrado e espera a resposta do usuário. Enquanto vale, a entrega não pode ser
    /// declarada e a coordenadora não responde por ele.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub diagnosis_held: bool,
    pub evidence: Vec<String>,
    pub accepted_at: Option<DateTime<Utc>>,
    /// Quem deu o aceite. Ausente sem aceite e nos aceites de antes deste campo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub accepted_by: Option<WorkAcceptor>,
    pub revision: i64,
    /// A última vez que o daemon rodou a suíte do projeto na entrega da execução responsável. Calculado na
    /// leitura; nunca é gravado no item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub check: Option<WorkCheck>,
    /// Por que o item não pode receber uma execução agora; ausente quando pode. Calculado na leitura
    /// (`manager/work.rs`); nunca é gravado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub blocked: Option<WorkBlock>,
    /// O daemon já mesclou a worktree da execução responsável: `integration_required` está cumprido e
    /// ninguém precisa confirmar. Calculado na leitura; nunca é gravado.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub integrated: bool,
}

/// Quem deu o aceite de um item. A coordenadora só desfaz o automático (ADR 0018).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkAcceptor")]
#[serde(rename_all = "snake_case")]
pub enum WorkAcceptor {
    /// O usuário, no app, na API ou pela fonte externa que ele sincroniza.
    User,
    /// O daemon: a entrega cumpriu a política do item sem precisar do usuário.
    Auto,
}

/// O resultado da suíte do projeto sobre a entrega de uma execução. Quem roda é o daemon, não o agent.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkCheck")]
pub struct WorkCheck {
    /// Nome da suíte autorizada no projeto.
    pub suite: String,
    /// O comando que rodou.
    pub command: String,
    pub ok: bool,
    pub at: DateTime<Utc>,
    /// Tentativas da suíte nesta execução até aqui; 1 quer dizer que passou (ou falhou) de primeira.
    pub runs: u32,
}

/// O motivo de um item não aceitar execução.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkBlock")]
#[serde(rename_all = "snake_case")]
pub enum WorkBlock {
    /// Ainda falta integrar a entrega na worktree da coordenação.
    PendingMerge,
    Accepted,
    InReview,
    /// A execução responsável ainda não assentou.
    Active,
    /// Há dependência sem aceite.
    Dependencies,
    /// Feature ou épico sem tarefa a fazer.
    NoPendingTasks,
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
    /// Vínculos com o backlog externo, um por item vinculado.
    pub links: Vec<WorkLink>,
}

/// O item externo a que um item planejado está vinculado, com o que as telas precisam para mostrar e abrir.
#[derive(Clone, Debug, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "PlannedWorkLink")]
pub struct WorkLink {
    pub item_id: Uuid,
    pub provider: crate::integrations::ProviderId,
    /// Id do item na fonte.
    pub item: String,
    pub url: String,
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
    /// Tipo da fonte (`User Story`, `Bug`) → nível em que ele é trazido. Sem entrada, vale [`default_import_kind`].
    #[serde(default)]
    #[ts(as = "Option<std::collections::BTreeMap<String, WorkKind>>", optional)]
    pub import: std::collections::BTreeMap<String, WorkKind>,
}

/// Nível em que um tipo da fonte é trazido quando a política não diz outro.
fn default_import_kind(kind: &str) -> WorkKind {
    match kind.trim().to_lowercase().as_str() {
        "epic" => WorkKind::Epic,
        "feature" | "user story" | "product backlog item" | "requirement" => WorkKind::Feature,
        _ => WorkKind::Task,
    }
}

/// Nível em que um item da fonte é trazido: o mapeamento da política ou o padrão.
pub fn import_kind(kind: Option<&str>, policy: Option<&SyncPolicy>) -> WorkKind {
    let kind = kind.unwrap_or_default();
    let fold = |text: &str| text.trim().to_lowercase();
    policy.and_then(|p| p.import.iter().find(|(name, _)| fold(name) == fold(kind)))
        .map_or_else(|| default_import_kind(kind), |(_, level)| *level)
}

/// Idioma dos rótulos do prompt de execução.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PromptLang { En, #[default] Pt }

impl PromptLang {
    fn pick(self, en: &'static str, pt: &'static str) -> &'static str {
        match self { Self::En => en, Self::Pt => pt }
    }

    fn status(self, status: WorkStatus) -> &'static str {
        match status {
            WorkStatus::Open => self.pick("Open", "Aberto"),
            WorkStatus::InProgress => self.pick("In progress", "Em andamento"),
            WorkStatus::Waiting => self.pick("Waiting", "Em espera"),
            WorkStatus::InReview => self.pick("In review", "Em revisão"),
            WorkStatus::Accepted => self.pick("Accepted", "Aceito"),
        }
    }
}

/// O prompt de execução de um item. `tasks` são as tarefas abaixo dele (só feature e épico as levam: o
/// coordenador lê os detalhes pelas ferramentas do planejamento); `items`, os do projeto.
pub fn execution_prompt(item: &WorkItem, tasks: &[&WorkItem], items: &[WorkItem], lang: PromptLang) -> String {
    let mut parts = vec![item.fields.title.clone(), item.fields.description.clone()];
    if !item.fields.criteria.is_empty() {
        let list: Vec<_> = item.fields.criteria.iter().map(|c| format!("- {c}")).collect();
        parts.push(format!("{}:\n{}", lang.pick("Acceptance criteria", "Critérios de aceite"), list.join("\n")));
    }
    if !tasks.is_empty() {
        let list: Vec<_> = tasks.iter().map(|task| {
            let deps: Vec<_> = task.fields.dependencies.iter()
                .map(|id| items.iter().find(|i| i.id == *id).map_or_else(|| id.to_string(), |i| i.fields.title.clone()))
                .collect();
            let deps = if deps.is_empty() { String::new() } else {
                format!(" · {}: {}", lang.pick("depends on", "depende de"), deps.join(", "))
            };
            format!("- [{}] {} ({}){deps}", lang.status(task.status), task.fields.title, task.id)
        }).collect();
        parts.push(format!("{}:\n{}", lang.pick("Tasks", "Tarefas"), list.join("\n")));
    }
    parts.retain(|part| !part.is_empty());
    parts.join("\n\n")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nivel_trazido_usa_o_padrao_e_a_politica_por_cima() {
        let kinds = ["EPIC", "feature", "User Story", "product backlog item", "Requirement", "Bug"].map(|k| import_kind(Some(k), None));
        use WorkKind::{Epic, Feature, Task};
        assert_eq!(kinds, [Epic, Feature, Feature, Feature, Feature, Task]);
        assert_eq!(import_kind(None, None), Task);
        let policy: SyncPolicy = serde_json::from_value(serde_json::json!({ "provider": "github", "mode": "manual",
            "direction": "both", "authority": "local", "states": {}, "import": { "Bug": "feature", "user story": "task" } })).unwrap();
        assert_eq!(import_kind(Some("bug"), Some(&policy)), Feature);
        assert_eq!(import_kind(Some("User Story"), Some(&policy)), Task);
    }
}
