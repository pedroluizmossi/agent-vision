//! Cadastro e execução de perfis e etapas extensíveis de orquestração (ADR 0046).

use uuid::Uuid;

use crate::bots::{BotRunInput, RunSource};
use crate::model::TaskSpec;
use crate::orchestration_profiles::{
    self, MAX_CUSTOM_PROFILES, OrchestrationProfile, OrchestrationProfileInput, StageKind,
};

use super::{Manager, ManagerError, Result};

const PROFILES_KEY: &str = "orchestration_profiles";

impl Manager {
    /// Lista os perfis embutidos seguidos pelos perfis customizados cadastrados pelo usuário.
    pub fn orchestration_profiles(&self) -> Result<Vec<OrchestrationProfile>> {
        let mut all = orchestration_profiles::builtin_profiles();
        let custom: Vec<OrchestrationProfile> = self.load_setting(PROFILES_KEY)?;
        all.extend(custom.into_iter().filter(|p| !orchestration_profiles::is_builtin_id(&p.id)));
        Ok(all)
    }

    /// Busca um perfil por identificador (embutido ou customizado).
    pub fn orchestration_profile(&self, id: &str) -> Result<Option<OrchestrationProfile>> {
        Ok(self.orchestration_profiles()?.into_iter().find(|p| p.id == id))
    }

    /// Cria ou atualiza um perfil customizado de orquestração.
    pub fn save_orchestration_profile(&self, input: OrchestrationProfileInput) -> Result<OrchestrationProfile> {
        let profile = orchestration_profiles::validate_input(input).map_err(ManagerError::Invalid)?;
        let mut custom: Vec<OrchestrationProfile> = self.load_setting(PROFILES_KEY)?;
        if let Some(existing) = custom.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile.clone();
        } else {
            if custom.len() >= MAX_CUSTOM_PROFILES {
                return Err(ManagerError::Invalid(format!("no máximo {MAX_CUSTOM_PROFILES} perfis customizados")));
            }
            custom.push(profile.clone());
        }
        self.save_setting(PROFILES_KEY, &custom)?;
        Ok(profile)
    }

    /// Apaga um perfil customizado (perfis embutidos não podem ser apagados).
    pub fn delete_orchestration_profile(&self, id: &str) -> Result<()> {
        if orchestration_profiles::is_builtin_id(id) {
            return Err(ManagerError::Invalid("perfis embutidos não podem ser removidos".into()));
        }
        let mut custom: Vec<OrchestrationProfile> = self.load_setting(PROFILES_KEY)?;
        let before = custom.len();
        custom.retain(|p| p.id != id);
        if custom.len() == before {
            return Err(ManagerError::Invalid(format!("perfil `{id}` não encontrado")));
        }
        self.save_setting(PROFILES_KEY, &custom)?;
        Ok(())
    }

    /// Executa uma etapa `on_finish` (`Bot` ou `Preset`) para o plano `lead_id`, devolvendo o id da tarefa aberta.
    pub(super) fn launch_plan_stage(
        &self,
        lead_task: &crate::model::Task,
        project_id: Uuid,
        stage: &orchestration_profiles::OrchestrationStage,
        plan_title: &str,
        items_summary: &str,
        evidence_summary: &str,
    ) -> Result<Uuid> {
        let branch = lead_task
            .worktree
            .as_ref()
            .map(|w| w.branch.as_str())
            .unwrap_or("main");
        match &stage.kind {
            StageKind::Bot { bot_id, prompt } => {
                let text = orchestration_profiles::render_stage_prompt(
                    prompt.as_deref().unwrap_or_default(),
                    plan_title,
                    branch,
                    items_summary,
                    evidence_summary,
                );
                let input: BotRunInput = serde_json::from_value(serde_json::json!({
                    "prompt": text,
                    "project_id": project_id,
                    "source": RunSource::Manual,
                }))
                .map_err(anyhow::Error::from)?;
                let task = self.bot_run(*bot_id, input)?;
                Ok(task.id)
            }
            StageKind::Preset { preset_id, prompt } => {
                let preset = self
                    .presets()?
                    .into_iter()
                    .find(|p| p.id == *preset_id)
                    .ok_or_else(|| ManagerError::Invalid(format!("preset `{preset_id}` não encontrado")))?;
                let text = orchestration_profiles::render_stage_prompt(
                    prompt,
                    plan_title,
                    branch,
                    items_summary,
                    evidence_summary,
                );
                let spec: TaskSpec = serde_json::from_value(serde_json::json!({
                    "agent": preset.agent,
                    "prompt": text,
                    "cwd": lead_task.run_dir(),
                    "preset_id": preset.id,
                    "model": preset.model,
                    "effort": preset.effort,
                    "autonomy": preset.autonomy.unattended(),
                    "isolated": false,
                }))
                .map_err(anyhow::Error::from)?;
                let task = self.submit(spec)?;
                Ok(task.id)
            }
            _ => Err(ManagerError::Invalid("esta etapa não dispara uma execução avulsa".into())),
        }
    }
}
