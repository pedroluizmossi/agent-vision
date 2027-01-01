//! Perfis e etapas extensíveis de orquestração (ADR 0046).
//!
//! Um perfil descreve as políticas do plano (`isolated`, `max_parallel`, `retries`, `corrections`) e duas
//! pipelines ordenadas de etapas:
//! - `per_task`: etapas por entrega do plano (ex.: implementar, revisor técnico, revisão humana, integrar).
//! - `on_finish`: etapas disparadas após as entregas do plano (ex.: Bot para abrir PR com evidências, ou um
//!   Preset com prompt parametrizado por `{plan.title}`, `{plan.branch}`, `{plan.evidence}`, `{plan.items}`).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MAX_CUSTOM_PROFILES: usize = 32;
pub const MAX_STAGES_PER_LIST: usize = 12;

/// O tipo de uma etapa na pipeline de orquestração.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StageKind {
    Implement,
    Review,
    HumanReview,
    Integrate,
    /// Dispara um Bot cadastrado (ADR 0034) com o contexto do plano.
    Bot {
        bot_id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
    },
    /// Abre uma tarefa com um Preset cadastrado e o prompt expandido com o contexto do plano.
    Preset {
        preset_id: Uuid,
        prompt: String,
    },
}

/// Como a etapa inicia quando chega a vez dela.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum StageGate {
    #[default]
    Auto,
    /// Pede o clique do usuário antes de executar (ex.: abrir um PR).
    Ask,
}

/// O que fazer quando uma etapa falha.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum StageFailure {
    #[default]
    Block,
    Retry,
    Skip,
}

/// Uma etapa na pipeline `per_task` ou `on_finish` de um perfil de orquestração.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct OrchestrationStage {
    pub id: String,
    pub label: String,
    pub kind: StageKind,
    #[serde(default)]
    pub gate: StageGate,
    #[serde(default)]
    pub on_failure: StageFailure,
}

/// Um perfil de orquestração (embutido ou criado pelo usuário).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct OrchestrationProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default = "default_true")]
    pub isolated: bool,
    #[serde(default = "default_parallel")]
    pub max_parallel: u8,
    #[serde(default = "default_one")]
    pub retries: u8,
    #[serde(default = "default_two")]
    pub corrections: u8,
    #[serde(default)]
    pub per_task: Vec<OrchestrationStage>,
    #[serde(default)]
    pub on_finish: Vec<OrchestrationStage>,
}

/// Entrada da API para criar ou atualizar um perfil customizado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct OrchestrationProfileInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub isolated: bool,
    #[serde(default = "default_parallel")]
    pub max_parallel: u8,
    #[serde(default = "default_one")]
    pub retries: u8,
    #[serde(default = "default_two")]
    pub corrections: u8,
    #[serde(default)]
    pub per_task: Vec<OrchestrationStage>,
    #[serde(default)]
    pub on_finish: Vec<OrchestrationStage>,
}

/// Estado de execução de uma etapa `on_finish` num plano.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PlanStageStatus {
    Pending,
    WaitingApproval,
    Running,
    Done,
    Failed,
    Skipped,
}

/// Registro da execução de uma etapa `on_finish` dentro de um plano.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PlanStageRun {
    pub stage_id: String,
    pub label: String,
    pub status: PlanStageStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn default_true() -> bool { true }
fn default_parallel() -> u8 { 4 }
fn default_one() -> u8 { 1 }
fn default_two() -> u8 { 2 }

fn stage(id: &str, label: &str, kind: StageKind, gate: StageGate, on_failure: StageFailure) -> OrchestrationStage {
    OrchestrationStage { id: id.into(), label: label.into(), kind, gate, on_failure }
}

/// Perfis embutidos do agent-vision: Rápido (sem revisor), Padrão (com revisor técnico) e Rigoroso.
pub fn builtin_profiles() -> Vec<OrchestrationProfile> {
    vec![
        OrchestrationProfile {
            id: "fast".into(),
            name: "Rápido".into(),
            description: "Pula o revisor técnico e humano: implementa em paralelo e integra direto.".into(),
            builtin: true,
            isolated: true,
            max_parallel: 4,
            retries: 1,
            corrections: 1,
            per_task: vec![
                stage("implement", "Implementar", StageKind::Implement, StageGate::Auto, StageFailure::Retry),
                stage("integrate", "Integrar", StageKind::Integrate, StageGate::Auto, StageFailure::Block),
            ],
            on_finish: Vec::new(),
        },
        OrchestrationProfile {
            id: "standard".into(),
            name: "Padrão".into(),
            description: "Implementa em paralelo com revisão técnica automática antes de integrar.".into(),
            builtin: true,
            isolated: true,
            max_parallel: 4,
            retries: 1,
            corrections: 2,
            per_task: vec![
                stage("implement", "Implementar", StageKind::Implement, StageGate::Auto, StageFailure::Retry),
                stage("review", "Revisor técnico", StageKind::Review, StageGate::Auto, StageFailure::Block),
                stage("integrate", "Integrar", StageKind::Integrate, StageGate::Auto, StageFailure::Block),
            ],
            on_finish: Vec::new(),
        },
        OrchestrationProfile {
            id: "strict".into(),
            name: "Rigoroso".into(),
            description: "Revisão técnica automática e aceite humano por entrega antes do fechamento.".into(),
            builtin: true,
            isolated: true,
            max_parallel: 3,
            retries: 1,
            corrections: 2,
            per_task: vec![
                stage("implement", "Implementar", StageKind::Implement, StageGate::Auto, StageFailure::Retry),
                stage("review", "Revisor técnico", StageKind::Review, StageGate::Auto, StageFailure::Block),
                stage("human_review", "Revisão humana", StageKind::HumanReview, StageGate::Ask, StageFailure::Block),
                stage("integrate", "Integrar", StageKind::Integrate, StageGate::Auto, StageFailure::Block),
            ],
            on_finish: Vec::new(),
        },
    ]
}

pub fn is_builtin_id(id: &str) -> bool {
    matches!(id, "fast" | "standard" | "strict")
}

/// Normaliza um texto em identificador seguro (`a-z`, `0-9`, `-`).
pub fn slugify(text: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in text.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    out.trim_end_matches('-').to_owned()
}

/// Valida e normaliza a entrada de um perfil customizado.
pub fn validate_input(input: OrchestrationProfileInput) -> Result<OrchestrationProfile, String> {
    let name = input.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 80 {
        return Err("informe um nome de perfil (até 80 caracteres)".into());
    }
    let id = match input.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => slugify(raw),
        // Um nome só com letras fora do ASCII não deixa nada.
        None => Some(slugify(&name)).filter(|id| !id.is_empty()).unwrap_or_else(|| "perfil".into()),
    };
    if id.is_empty() {
        return Err("identificador do perfil inválido".into());
    }
    if is_builtin_id(&id) {
        return Err(format!("`{id}` é um perfil embutido; duplique-o com outro nome"));
    }
    if input.per_task.len() > MAX_STAGES_PER_LIST || input.on_finish.len() > MAX_STAGES_PER_LIST {
        return Err(format!("no máximo {MAX_STAGES_PER_LIST} etapas por seção"));
    }
    let check_stages = |stages: Vec<OrchestrationStage>| -> Result<Vec<OrchestrationStage>, String> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::with_capacity(stages.len());
        for (idx, mut st) in stages.into_iter().enumerate() {
            st.label = st.label.trim().to_owned();
            if st.label.is_empty() || st.label.chars().count() > 80 {
                return Err("toda etapa precisa de um rótulo (até 80 caracteres)".into());
            }
            let sid = if st.id.trim().is_empty() {
                format!("stage-{}", idx + 1)
            } else {
                slugify(&st.id)
            };
            if sid.is_empty() || !seen.insert(sid.clone()) {
                return Err(format!("identificador de etapa duplicado ou inválido: `{}`", st.id));
            }
            st.id = sid;
            if let StageKind::Preset { ref prompt, .. } = st.kind
                && prompt.trim().is_empty()
            {
                return Err(format!("a etapa `{}` precisa de um prompt", st.label));
            }
            out.push(st);
        }
        Ok(out)
    };
    Ok(OrchestrationProfile {
        id,
        name,
        description: input.description.trim().chars().take(240).collect(),
        builtin: false,
        isolated: input.isolated,
        max_parallel: input.max_parallel.clamp(1, 16),
        retries: input.retries.min(5),
        corrections: input.corrections.min(10),
        per_task: check_stages(input.per_task)?,
        on_finish: check_stages(input.on_finish)?,
    })
}

/// Vezes que uma etapa com [`StageFailure::Retry`] roda sozinha: a primeira e mais uma.
pub const STAGE_ATTEMPTS: u64 = 2;

/// O que a ordem das etapas finais precisa saber de cada uma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageState {
    pub status: PlanStageStatus,
    /// Vezes que ela já abriu.
    pub attempts: u64,
    /// O usuário cancelou a tarefa dela: não se tenta de novo sozinho.
    pub cancelled: bool,
}

/// A etapa final que o daemon abre agora, com o plano pronto. Elas vão em ordem: a que roda, a que espera o clique e a que
/// falhou sem conserto seguram as seguintes.
pub fn next_stage(stages: &[OrchestrationStage], state: impl Fn(&OrchestrationStage) -> StageState) -> Option<&OrchestrationStage> {
    for stage in stages {
        let at = state(stage);
        match at.status {
            PlanStageStatus::Done | PlanStageStatus::Skipped => {}
            PlanStageStatus::Failed if stage.on_failure == StageFailure::Skip && !at.cancelled => {}
            PlanStageStatus::Failed => {
                return (stage.on_failure == StageFailure::Retry && !at.cancelled && at.attempts < STAGE_ATTEMPTS).then_some(stage);
            }
            PlanStageStatus::Running => return None,
            PlanStageStatus::Pending | PlanStageStatus::WaitingApproval => return (stage.gate == StageGate::Auto).then_some(stage),
        }
    }
    None
}

/// Expande variáveis do plano num prompt de etapa `on_finish`.
pub fn render_stage_prompt(
    template: &str,
    plan_title: &str,
    branch: &str,
    items_summary: &str,
    evidence_summary: &str,
) -> String {
    let base = if template.trim().is_empty() {
        "Execute esta etapa final do plano `{plan.title}` na branch `{plan.branch}`.\n\nEntregas:\n{plan.items}\n\nEvidências:\n{plan.evidence}"
    } else {
        template
    };
    let vars = [("{plan.title}", plan_title), ("{plan.branch}", branch), ("{plan.items}", items_summary), ("{plan.evidence}", evidence_summary)];
    // Num passe só: um título ou uma entrega que cite `{plan.evidence}` fica como foi escrito.
    let mut out = String::with_capacity(base.len());
    let mut rest = base;
    while let Some((at, name, value)) = vars.iter().filter_map(|(name, value)| Some((rest.find(name)?, *name, *value))).min_by_key(|(at, ..)| *at) {
        out.push_str(&rest[..at]);
        out.push_str(value);
        rest = &rest[at + name.len()..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perfis_embutidos_incluem_rapido_sem_revisor() {
        let list = builtin_profiles();
        assert_eq!(list.len(), 3);
        let fast = list.iter().find(|p| p.id == "fast").unwrap();
        assert!(!fast.per_task.iter().any(|s| matches!(s.kind, StageKind::Review | StageKind::HumanReview)));
        let strict = list.iter().find(|p| p.id == "strict").unwrap();
        assert!(strict.per_task.iter().any(|s| matches!(s.kind, StageKind::HumanReview)));
    }

    #[test]
    fn valida_perfil_customizado_com_bot_no_fechamento() {
        let bot_id = Uuid::new_v4();
        let profile = validate_input(OrchestrationProfileInput {
            id: None,
            name: "Rápido + PR".into(),
            description: "Pula revisor e abre PR no final".into(),
            isolated: true,
            max_parallel: 6,
            retries: 1,
            corrections: 1,
            per_task: vec![stage("impl", "Implementar", StageKind::Implement, StageGate::Auto, StageFailure::Retry)],
            on_finish: vec![stage(
                "open-pr",
                "Abrir PR com evidências",
                StageKind::Bot { bot_id, prompt: Some("Abra PR para {plan.title}".into()) },
                StageGate::Ask,
                StageFailure::Block,
            )],
        })
        .unwrap();
        assert_eq!(profile.id, "r-pido-pr");
        assert!(!profile.builtin);
        assert_eq!(profile.on_finish.len(), 1);
        assert_eq!(profile.on_finish[0].gate, StageGate::Ask);

        // Não deixa sobrescrever perfil embutido.
        let err = validate_input(OrchestrationProfileInput {
            id: Some("fast".into()),
            name: "Fast".into(),
            description: String::new(),
            isolated: true,
            max_parallel: 4,
            retries: 1,
            corrections: 1,
            per_task: Vec::new(),
            on_finish: Vec::new(),
        });
        assert!(err.is_err());
    }

    #[test]
    fn as_etapas_finais_vao_em_ordem_e_so_as_automaticas_abrem_sozinhas() {
        use PlanStageStatus::*;
        let bot = || StageKind::Bot { bot_id: Uuid::nil(), prompt: None };
        let stages = [
            stage("a", "A", bot(), StageGate::Auto, StageFailure::Retry),
            stage("b", "B", bot(), StageGate::Auto, StageFailure::Skip),
            stage("c", "C", bot(), StageGate::Ask, StageFailure::Block),
            stage("d", "D", bot(), StageGate::Auto, StageFailure::Block),
        ];
        let next = |states: [(PlanStageStatus, u64, bool); 4]| {
            next_stage(&stages, |s| {
                let (status, attempts, cancelled) = states[stages.iter().position(|o| o.id == s.id).unwrap()];
                StageState { status, attempts, cancelled }
            })
            .map(|s| s.id.clone())
        };
        let new = (Pending, 0, false);
        assert_eq!(next([new; 4]).as_deref(), Some("a"));
        assert_eq!(next([(Running, 1, false), new, new, new]), None);
        assert_eq!(next([(Failed, 1, false), new, new, new]).as_deref(), Some("a"), "uma nova tentativa");
        assert_eq!(next([(Failed, 2, false), new, new, new]), None, "e só uma");
        assert_eq!(next([(Failed, 1, true), new, new, new]), None, "a que o usuário cancelou não volta sozinha");
        let done = (Done, 1, false);
        assert_eq!(next([done, (Failed, 1, false), new, new]), None, "pulou a que falhou e parou na que pede o clique");
        assert_eq!(next([done, done, (WaitingApproval, 0, false), new]), None);
        assert_eq!(next([done, done, (Skipped, 0, false), new]).as_deref(), Some("d"));
        assert_eq!(next([done; 4]), None);
    }

    #[test]
    fn expande_variaveis_do_plano_no_prompt_da_etapa() {
        let out = render_stage_prompt(
            "PR de {plan.title} ({plan.branch}):\n{plan.evidence}",
            "Clipboard",
            "av/clip",
            "- Item 1",
            "- Passou nos testes",
        );
        assert_eq!(out, "PR de Clipboard (av/clip):\n- Passou nos testes");
        // O texto do plano entra como está, mesmo citando uma variável.
        let out = render_stage_prompt("{plan.title}: {plan.items}", "Explicar {plan.items}", "b", "- usa {plan.evidence}", "segredo");
        assert_eq!(out, "Explicar {plan.items}: - usa {plan.evidence}");
    }
}
