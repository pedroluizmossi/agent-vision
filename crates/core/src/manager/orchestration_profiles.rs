//! Cadastro e execução de perfis e etapas extensíveis de orquestração (ADR 0046).

use uuid::Uuid;

use crate::bots::{BotRunInput, RunSource};
use crate::model::{MessageOrigin, TaskSpec};
use crate::orchestration_profiles::{
    self, MAX_CUSTOM_PROFILES, OrchestrationProfile, OrchestrationProfileInput, StageKind,
};

use super::{Manager, ManagerError, Result, SubmitOptions};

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

    /// Cria (sem `id`) ou atualiza um perfil customizado de orquestração. O novo nunca substitui outro: se o id tirado do
    /// nome já existe, ganha um número.
    pub fn save_orchestration_profile(&self, input: OrchestrationProfileInput) -> Result<OrchestrationProfile> {
        let new = input.id.as_deref().is_none_or(|id| id.trim().is_empty());
        let mut profile = orchestration_profiles::validate_input(input).map_err(ManagerError::Invalid)?;
        let mut custom: Vec<OrchestrationProfile> = self.load_setting(PROFILES_KEY)?;
        if new {
            // Com folga para o número: o id é cortado de novo quando o perfil volta para ser editado.
            let base = profile.id[..profile.id.len().min(44)].trim_end_matches('-').to_owned();
            let mut n = 1;
            while custom.iter().any(|p| p.id == profile.id) {
                n += 1;
                profile.id = format!("{base}-{n}");
            }
        }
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
        let branch = lead_task.worktree.as_ref().map(|w| w.branch.clone())
            .or_else(|| crate::git::inspect(std::path::Path::new(lead_task.run_dir())).ok().flatten()?.branch)
            .unwrap_or_else(|| "(sem branch)".into());
        match &stage.kind {
            StageKind::Bot { bot_id, prompt } => {
                let text = orchestration_profiles::render_stage_prompt(
                    prompt.as_deref().unwrap_or_default(),
                    plan_title,
                    &branch,
                    items_summary,
                    evidence_summary,
                );
                let mut input: BotRunInput = serde_json::from_value(serde_json::json!({
                    "prompt": text,
                    "project_id": project_id,
                    "source": RunSource::Manual,
                }))
                .map_err(anyhow::Error::from)?;
                input.origin = Some(MessageOrigin::System);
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
                    &branch,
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
                    "autonomy": preset.autonomy,
                    "isolated": false,
                }))
                .map_err(anyhow::Error::from)?;
                let options = SubmitOptions { origin: Some(MessageOrigin::System), ..Default::default() };
                let (task, _) = self.submit_with(spec, options)?;
                Ok(task.id)
            }
            _ => Err(ManagerError::Invalid("esta etapa não dispara uma execução avulsa".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perfil_novo_nunca_substitui_outro_de_nome_parecido() {
        let mgr = Manager::new(crate::Store::in_memory().unwrap()).unwrap();
        let input = |id: Option<&str>, name: &str| -> OrchestrationProfileInput {
            serde_json::from_value(serde_json::json!({ "id": id, "name": name })).unwrap()
        };
        let ids: Vec<String> =
            ["Rápido + PR", "Rápido, PR", "Релиз", "リリース"].iter().map(|name| mgr.save_orchestration_profile(input(None, name)).unwrap().id).collect();
        assert_eq!(ids, ["r-pido-pr", "r-pido-pr-2", "perfil", "perfil-2"]);
        // Com o id, é o mesmo perfil que muda.
        mgr.save_orchestration_profile(input(Some("r-pido-pr-2"), "Outro nome")).unwrap();
        let names: Vec<String> = mgr.orchestration_profiles().unwrap().into_iter().filter(|p| !p.builtin).map(|p| p.name).collect();
        assert_eq!(names, ["Rápido + PR", "Outro nome", "Релиз", "リリース"]);
        // O limite é de caracteres, não de bytes.
        assert!(mgr.save_orchestration_profile(input(None, &"ã".repeat(80))).is_ok());
        assert!(mgr.save_orchestration_profile(input(None, &"ã".repeat(81))).is_err());
    }
}
