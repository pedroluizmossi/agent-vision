//! Presets de agent e modelos de tarefa.

use chrono::Utc;
use uuid::Uuid;

use crate::model::{AgentKind, BusMessage, Preset, PresetInput, Task, TaskSpec, TaskTemplate, TemplateInput};

use super::{Manager, ManagerError, Result};

impl Manager {
    pub fn presets(&self) -> Result<Vec<Preset>> {
        Ok(self.inner.store.list_presets()?)
    }

    pub fn create_preset(&self, input: PresetInput) -> Result<Preset> {
        self.save_preset(None, input)
    }

    pub fn update_preset(&self, id: Uuid, input: PresetInput) -> Result<Preset> {
        self.save_preset(Some(id), input)
    }

    fn save_preset(&self, id: Option<Uuid>, input: PresetInput) -> Result<Preset> {
        let all = self.presets()?;
        let existing = match id {
            Some(id) => Some(all.iter().find(|p| p.id == id).ok_or(ManagerError::PresetNotFound(id))?),
            None => None,
        };
        let invalid = |message: &str| Err(ManagerError::Invalid(message.into()));
        let name = input.name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 40 {
            return invalid("o nome do preset precisa ter de 1 a 40 caracteres");
        }
        // `av run <agent|preset>` e a ferramenta `delegate` distinguem os dois pelo nome.
        if name.parse::<AgentKind>().is_ok() {
            return invalid("o nome do preset não pode ser o de um agent (claude, codex, omp)");
        }
        let text = |value: Option<String>| value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let effort = text(input.effort);
        if effort.as_deref().is_some_and(|e| !crate::model::valid_effort(e)) {
            return invalid("esforço inválido");
        }
        if input.max_cost_usd.is_some_and(|max| !max.is_finite() || max <= 0.0) {
            return invalid("o teto de custo precisa ser maior que zero");
        }
        let mut delegates_to = input.delegates_to;
        delegates_to.dedup();
        if delegates_to.iter().any(|target| Some(*target) == id || !all.iter().any(|p| p.id == *target)) {
            return invalid("um preset só pode delegar para outros presets que existem");
        }
        let mcp_servers = crate::model::validate_mcp_servers(&input.mcp_servers).map_err(ManagerError::Invalid)?;
        let plugin_tools = crate::model::validate_plugin_tools(&input.plugin_tools).map_err(ManagerError::Invalid)?;
        let mut connections =
            crate::connections::validate_names(&input.connections, "conexões do preset").map_err(ManagerError::Invalid)?;
        // Servidores MCP no formato de antes das conexões (um bundle antigo, a API) viram conexões.
        for name in self.adopt_legacy_servers(&mcp_servers, false)? {
            if !connections.contains(&name) {
                connections.push(name);
            }
        }
        let skills = crate::skills::validate_names(&input.skills, "skills do preset").map_err(ManagerError::Invalid)?;
        let now = Utc::now();
        let preset = Preset {
            id: id.unwrap_or_else(Uuid::new_v4),
            name,
            description: input.description.trim().to_owned(),
            agent: input.agent,
            model: text(input.model),
            effort,
            autonomy: input.autonomy,
            isolated: input.isolated,
            instructions: input.instructions.trim().to_owned(),
            delegates_to,
            max_cost_usd: input.max_cost_usd,
            code_index: input.code_index,
            ai_memory: input.ai_memory,
            mcp_servers: Vec::new(),
            plugin_tools,
            connections,
            skills,
            created_at: existing.map_or(now, |p| p.created_at),
            updated_at: now,
        };
        if !self.inner.store.save_preset(&preset)? {
            return Err(ManagerError::Conflict(format!("já existe um preset chamado {}", preset.name)));
        }
        self.publish(BusMessage::PresetsChanged);
        Ok(preset)
    }

    /// O agent de ajuda do app ([`crate::presets::code_index_assistant`]): devolve o preset com esse
    /// nome, se existir (mesmo editado), ou o cria.
    pub fn ensure_code_index_assistant(&self) -> Result<Preset> {
        let name = crate::presets::CODE_INDEX_ASSISTANT;
        if let Some(found) = self.presets()?.into_iter().find(|p| p.name.eq_ignore_ascii_case(name)) {
            return Ok(found);
        }
        self.create_preset(crate::presets::code_index_assistant())
    }

    /// Apaga o preset e o tira da lista de quem podia delegar para ele. As tarefas já criadas
    /// a partir dele não mudam.
    pub fn delete_preset(&self, id: Uuid) -> Result<()> {
        if !self.inner.store.delete_preset(id)? {
            return Err(ManagerError::PresetNotFound(id));
        }
        for mut other in self.presets()? {
            if other.delegates_to.contains(&id) {
                other.delegates_to.retain(|target| *target != id);
                self.inner.store.save_preset(&other)?;
            }
        }
        self.publish(BusMessage::PresetsChanged);
        Ok(())
    }

    /// Cria uma cópia do preset com um nome livre ("<nome> (cópia)", "<nome> (cópia 2)"...).
    pub fn duplicate_preset(&self, id: Uuid) -> Result<Preset> {
        let all = self.presets()?;
        let original = all.iter().find(|p| p.id == id).ok_or(ManagerError::PresetNotFound(id))?;
        let name = Self::copy_name(&original.name, all.iter().map(|p| p.name.as_str()), 40);
        self.create_preset(PresetInput {
            name,
            description: original.description.clone(),
            agent: original.agent,
            model: original.model.clone(),
            effort: original.effort.clone(),
            autonomy: original.autonomy,
            isolated: original.isolated,
            instructions: original.instructions.clone(),
            delegates_to: original.delegates_to.clone(),
            max_cost_usd: original.max_cost_usd,
            code_index: original.code_index,
            ai_memory: original.ai_memory,
            mcp_servers: original.mcp_servers.clone(),
            plugin_tools: original.plugin_tools.clone(),
            connections: original.connections.clone(),
            skills: original.skills.clone(),
        })
    }

    pub fn templates(&self) -> Result<Vec<TaskTemplate>> {
        Ok(self.inner.store.list_templates()?)
    }

    /// Cria o modelo ou, com `id`, substitui o que existe.
    pub fn save_template(&self, id: Option<Uuid>, input: TemplateInput) -> Result<TaskTemplate> {
        let existing = match id {
            Some(id) => Some(
                self.templates()?
                    .into_iter()
                    .find(|t| t.id == id)
                    .ok_or(ManagerError::TemplateNotFound(id))?,
            ),
            None => None,
        };
        let name = input.name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 60 {
            return Err(ManagerError::Invalid("o nome do modelo precisa ter de 1 a 60 caracteres".into()));
        }
        if input.prompt.trim().is_empty() {
            return Err(ManagerError::Invalid("o modelo precisa de instruções".into()));
        }
        let text = |value: Option<String>| value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let effort = text(input.effort);
        if effort.as_deref().is_some_and(|e| !crate::model::valid_effort(e)) {
            return Err(ManagerError::Invalid("esforço inválido".into()));
        }
        let now = Utc::now();
        let template = TaskTemplate {
            id: id.unwrap_or_else(Uuid::new_v4),
            input: TemplateInput {
                name,
                role: text(input.role),
                model: text(input.model),
                effort,
                ..input
            },
            created_at: existing.map_or(now, |t| t.created_at),
            updated_at: now,
        };
        if !self.inner.store.save_template(&template)? {
            return Err(ManagerError::Conflict(format!("já existe um modelo chamado {}", template.input.name)));
        }
        self.publish(BusMessage::TemplatesChanged);
        Ok(template)
    }

    pub fn delete_template(&self, id: Uuid) -> Result<()> {
        if !self.inner.store.delete_template(id)? {
            return Err(ManagerError::TemplateNotFound(id));
        }
        self.publish(BusMessage::TemplatesChanged);
        Ok(())
    }

    /// Cria uma cópia do modelo com um nome livre ("<nome> (cópia)", "<nome> (cópia 2)"...).
    pub fn duplicate_template(&self, id: Uuid) -> Result<TaskTemplate> {
        let all = self.templates()?;
        let original = all.iter().find(|t| t.id == id).ok_or(ManagerError::TemplateNotFound(id))?;
        let name = Self::copy_name(&original.input.name, all.iter().map(|t| t.input.name.as_str()), 60);
        self.save_template(None, TemplateInput { name, ..original.input.clone() })
    }

    /// Primeiro nome "<nome> (cópia)", "<nome> (cópia 2)"... que não está em `taken` (sem
    /// diferenciar maiúsculas), encurtando `name` para caber em `max` caracteres.
    fn copy_name<'a>(name: &str, taken: impl Iterator<Item = &'a str>, max: usize) -> String {
        let taken: std::collections::HashSet<String> = taken.map(str::to_lowercase).collect();
        (1..)
            .map(|n| {
                let suffix = if n == 1 { " (cópia)".to_owned() } else { format!(" (cópia {n})") };
                let room = max.saturating_sub(suffix.chars().count());
                let base: String = name.chars().take(room).collect();
                format!("{}{suffix}", base.trim_end())
            })
            .find(|candidate| !taken.contains(&candidate.to_lowercase()))
            .expect("sempre há um número livre")
    }

    /// Envia uma tarefa a partir do modelo, no projeto dele ou em `project`.
    pub fn run_template(
        &self,
        id: Uuid,
        project: Option<Uuid>,
        vars: &std::collections::HashMap<String, String>,
    ) -> Result<Task> {
        self.run_template_with(id, project, vars, crate::SubmitOptions::default(), |_| Ok(()))
    }

    /// Como [`Manager::run_template`], com o `meta` inicial de `options` e uma conferência `check` da
    /// especificação montada, antes do envio (o daemon aplica ali o teto de autonomia de um plugin).
    pub fn run_template_with(
        &self,
        id: Uuid,
        project: Option<Uuid>,
        vars: &std::collections::HashMap<String, String>,
        options: crate::SubmitOptions,
        check: impl FnOnce(&TaskSpec) -> Result<()>,
    ) -> Result<Task> {
        let template = self
            .templates()?
            .into_iter()
            .find(|t| t.id == id)
            .ok_or(ManagerError::TemplateNotFound(id))?;
        let mut input = template.input;
        input.prompt = crate::template_vars::fill(&input.prompt, vars).map_err(|missing| {
            ManagerError::Invalid(format!("faltam valores para: {}", missing.join(", ")))
        })?;
        let project_id = project
            .or(input.project_id)
            .ok_or_else(|| ManagerError::Invalid("escolha um projeto para rodar o modelo".into()))?;
        let project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == project_id)
            .ok_or(ManagerError::ProjectNotFound(project_id))?;
        // Preset apagado depois de salvar o modelo: segue sem ele, com a função livre.
        let preset_id = input.preset_id.filter(|id| self.presets().is_ok_and(|all| all.iter().any(|p| p.id == *id)));
        let spec = TaskSpec {
            agent: input.agent,
            prompt: input.prompt,
            cwd: project.path,
            role: if preset_id.is_some() { None } else { input.role },
            model: input.model,
            effort: input.effort,
            autonomy: input.autonomy,
            isolated: input.isolated,
            source: None,
            preset_id,
            instructions: None,
            delegates_to: None,
            max_cost_usd: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            code_index: false,
            ai_memory: false,
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: None,
            skills: None,
            account: None,
        };
        check(&spec)?;
        self.submit_with(spec, options).map(|(task, _)| task)
    }
}
