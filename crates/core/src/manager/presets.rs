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
            return invalid(&format!("o nome do preset não pode ser o de um agent ({})", AgentKind::ALL.map(AgentKind::binary).join(", ")));
        }
        let text = |value: Option<String>| value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let effort = text(input.effort);
        if effort.as_deref().is_some_and(|e| !crate::model::valid_effort(e)) {
            return invalid("esforço inválido");
        }
        let mut delegates_to = input.delegates_to;
        // `dedup` só tira repetidos vizinhos (`[a, b, a]` ficaria igual); a ordem escolhida fica.
        let mut seen = std::collections::HashSet::new();
        delegates_to.retain(|target| seen.insert(*target));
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
        if let Some(avatar) = &input.avatar {
            avatar.validate().map_err(ManagerError::Invalid)?;
        }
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
            mcp_servers: Vec::new(),
            plugin_tools,
            connections,
            skills,
            // Editar um preset padrão não tira a marca: uma versão nova do app continua achando ele.
            builtin: existing.and_then(|p| p.builtin.clone()),
            avatar: input.avatar,
            created_at: existing.map_or(now, |p| p.created_at),
            updated_at: now,
        };
        if !self.inner.store.save_preset(&preset)? {
            return Err(ManagerError::Conflict(format!("já existe um preset chamado {}", preset.name)));
        }
        self.publish(BusMessage::PresetsChanged);
        Ok(preset)
    }

    /// Se o agent de ajuda já existe (o daemon só cria um com um índice de código configurado).
    pub fn has_help_assistant(&self) -> Result<bool> {
        let key = crate::presets::HELP_ASSISTANT;
        Ok(self.presets()?.iter().any(|p| p.builtin.as_deref() == Some(key)))
    }

    /// O agent de ajuda do app ([`crate::presets::HELP_ASSISTANT`]): devolve o preset com essa
    /// marca, se existir (mesmo editado ou renomeado), ou o cria, com os plugins que conhecem o código dos projetos.
    pub fn ensure_help_assistant(&self) -> Result<Preset> {
        let key = crate::presets::HELP_ASSISTANT;
        if let Some(found) = self.presets()?.into_iter().find(|p| p.builtin.as_deref() == Some(key)) {
            return Ok(found);
        }
        let definition = crate::presets::definition(key, |_| None).expect("chave conhecida");
        let mut input = definition.input;
        input.agent = crate::presets::pick_agent(definition.agents, |agent| self.resolve_binary(agent).is_some());
        input.model = crate::presets::default_model(key, input.agent);
        input.plugin_tools = self.providers().with(crate::providers::Capability::CodeInsights).into_iter().map(|p| p.plugin).collect();
        // Um preset do usuário com o mesmo nome não impede a ajuda de existir.
        let taken: Vec<String> = self.presets()?.into_iter().map(|p| p.name).collect();
        if taken.iter().any(|name| name.eq_ignore_ascii_case(&input.name)) {
            input.name = Self::copy_name(&input.name, taken.iter().map(String::as_str), 40);
        }
        let mut preset = self.create_preset(input)?;
        preset.builtin = Some(key.to_owned());
        self.inner.store.save_preset(&preset)?;
        self.publish(BusMessage::PresetsChanged);
        Ok(preset)
    }

    /// Uma vez por banco: os presets padrão criados antes dos avatares ganham a arte deles. Não sobe
    /// [`crate::presets::VERSION`], que reaplicaria as definições (instruções, descrição) por cima do que o
    /// usuário mudou; e um avatar já escolhido fica.
    fn give_builtin_presets_art(&self) -> Result<()> {
        const DONE_KEY: &str = "builtin_preset_avatars";
        let store = &self.inner.store;
        if store.setting(DONE_KEY)?.as_deref() == Some("1") {
            return Ok(());
        }
        let mut changed = false;
        for mut preset in self.presets()? {
            let Some(key) = preset.builtin.clone() else { continue };
            if preset.avatar.is_some() {
                continue;
            }
            preset.avatar = crate::presets::builtin_avatar(&key);
            store.save_preset(&preset)?;
            changed = true;
        }
        store.set_setting(DONE_KEY, "1")?;
        if changed {
            self.publish(BusMessage::PresetsChanged);
        }
        Ok(())
    }

    /// A cada subida: o preset padrão que aponta para uma CLI que não está na máquina passa para uma que está.
    fn rescue_builtin_presets(&self) -> Result<()> {
        let mut changed = false;
        for mut preset in self.presets()? {
            let Some(key) = preset.builtin.clone() else { continue };
            // O assistente não está em `BUILTIN`, e segue a ordem comum.
            let order = crate::presets::definition(&key, |_| None).map_or(&crate::presets::CLAUDE_FIRST[..], |d| d.agents);
            let Some(agent) = crate::presets::rescue(&preset, &key, order, |agent| self.resolve_binary(agent).is_some()) else { continue };
            tracing::info!("preset {}: {} não está instalado; passa a usar {}", preset.name, preset.agent.label(), agent.label());
            preset.agent = agent;
            preset.model = crate::presets::default_model(&key, agent);
            preset.updated_at = Utc::now();
            self.inner.store.save_preset(&preset)?;
            changed = true;
        }
        if changed {
            self.publish(BusMessage::PresetsChanged);
        }
        Ok(())
    }

    /// Cria ou atualiza os presets padrão ([`crate::presets`], regras no `//!` de lá). Roda na subida:
    /// cria tudo num banco novo (`fresh`) e atualiza os existentes quando [`crate::presets::VERSION`] sobe.
    /// Um banco de antes da marca `builtin` tem os presets adotados pelo nome com que eram criados.
    pub(super) fn sync_builtin_presets(&self, fresh: bool) -> Result<()> {
        const VERSION_KEY: &str = "builtin_presets_version";
        let store = &self.inner.store;
        let stored = store.setting(VERSION_KEY)?.and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        if !fresh && stored >= crate::presets::VERSION {
            self.rescue_builtin_presets()?;
            return self.give_builtin_presets_art();
        }
        let mut all = self.presets()?;
        let installed = |agent: AgentKind| self.resolve_binary(agent).is_some();
        let mut changed = 0;
        for key in crate::presets::BUILTIN {
            let ids: Vec<(String, Uuid)> =
                all.iter().filter_map(|p| p.builtin.clone().map(|k| (k, p.id))).collect();
            let id_of = |key: &str| ids.iter().find(|(k, _)| k == key).map(|(_, id)| *id);
            let definition = crate::presets::definition(key, id_of).expect("chave conhecida");
            let delegates: Vec<Uuid> = definition.delegates.iter().filter_map(|k| id_of(k)).collect();
            let marked = all.iter().position(|p| p.builtin.as_deref() == Some(key));
            let legacy = || all.iter().position(|p| p.builtin.is_none() && p.name.eq_ignore_ascii_case(definition.legacy_name));
            let preset = match marked.or_else(legacy) {
                Some(index) => {
                    let existing = &all[index];
                    // A CLI do usuário fica, a menos que não esteja instalada.
                    let agent = if installed(existing.agent) {
                        existing.agent
                    } else {
                        crate::presets::pick_agent(definition.agents, installed)
                    };
                    let mut preset = crate::presets::apply(existing, &definition, delegates, agent);
                    if agent != existing.agent {
                        // O modelo e o esforço eram da CLI que saiu.
                        preset.model = crate::presets::default_model(key, agent);
                        preset.effort = None;
                    }
                    preset.updated_at = Utc::now();
                    preset
                }
                // Apagado pelo usuário: não volta.
                None if !fresh => continue,
                // Depende de um índice de código, que só o daemon sabe se está configurado: nasce sob demanda.
                None if key == crate::presets::HELP_ASSISTANT => continue,
                None => {
                    let input = definition.input;
                    let now = Utc::now();
                    Preset {
                        id: Uuid::new_v4(),
                        name: input.name,
                        description: input.description,
                        agent: crate::presets::pick_agent(definition.agents, installed),
                        model: input.model,
                        effort: input.effort,
                        autonomy: input.autonomy,
                        isolated: input.isolated,
                        instructions: input.instructions,
                        delegates_to: delegates,
                        mcp_servers: Vec::new(),
                        plugin_tools: Vec::new(),
                        connections: Vec::new(),
                        skills: Vec::new(),
                        builtin: Some(key.to_owned()),
                        avatar: input.avatar,
                        created_at: now,
                        updated_at: now,
                    }
                }
            };
            if !store.save_preset(&preset)? {
                tracing::warn!("preset padrão {key} não foi gravado: já existe um preset chamado {}", preset.name);
                continue;
            }
            changed += 1;
            match all.iter_mut().find(|p| p.id == preset.id) {
                Some(slot) => *slot = preset,
                None => all.push(preset),
            }
        }
        store.set_setting(VERSION_KEY, &crate::presets::VERSION.to_string())?;
        if changed > 0 {
            tracing::info!("{changed} preset(s) padrão criados ou atualizados (versão {})", crate::presets::VERSION);
            self.publish(BusMessage::PresetsChanged);
        }
        // Depois da adoção pelo nome: um preset de um banco de antes da marca `builtin` também ganha a arte.
        self.give_builtin_presets_art()
    }

    /// Apaga o preset e o tira da lista de quem podia delegar para ele e dos padrões dos projetos e espaços. As tarefas já
    /// criadas a partir dele não mudam.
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
        self.drop_from_defaults(id)?;
        self.drop_from_bots(Some(id), None);
        self.drop_from_schedules(super::schedules::DeletedTarget::Preset(id));
        self.publish(BusMessage::PresetsChanged);
        Ok(())
    }

    /// Os projetos e espaços que usavam o preset apagado como padrão ficam sem nenhum.
    fn drop_from_defaults(&self, id: Uuid) -> Result<()> {
        let store = &self.inner.store;
        let mut changed = false;
        for mut project in store.list_projects()?.into_iter().filter(|p| p.defaults.preset_id == Some(id)) {
            project.defaults.preset_id = None;
            store.update_project(&project)?;
            changed = true;
        }
        for mut space in store.workspaces()?.into_iter().filter(|w| w.defaults.preset_id == Some(id)) {
            space.defaults.preset_id = None;
            // Outra gravação passou na frente: o id que sobrar não impede salvar o espaço de novo.
            changed |= store.save_workspace(&space, false)?;
        }
        if changed {
            self.publish(BusMessage::ProjectsChanged);
        }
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
            mcp_servers: original.mcp_servers.clone(),
            plugin_tools: original.plugin_tools.clone(),
            connections: original.connections.clone(),
            skills: original.skills.clone(),
            avatar: original.avatar.clone(),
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
    pub(super) fn copy_name<'a>(name: &str, taken: impl Iterator<Item = &'a str>, max: usize) -> String {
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
        let project = self.project(project_id)?;
        // Preset apagado depois de salvar o modelo: segue sem ele, com a função livre.
        let preset_id = input.preset_id.filter(|id| self.presets().is_ok_and(|all| all.iter().any(|p| p.id == *id)));
        let spec = TaskSpec {
            shared_dirs: Vec::new(),
            panels: false,
            agent: input.agent,
            prompt: input.prompt,
            cwd: project.path,
            role: if preset_id.is_some() { None } else { input.role },
            // O modelo de tarefa guarda a escolha feita: vazio é o padrão da CLI.
            model: Some(input.model.unwrap_or_default()),
            effort: Some(input.effort.unwrap_or_default()),
            autonomy: input.autonomy,
            isolated: input.isolated,
            source: None,
            related: Vec::new(),
            preset_id,
            instructions: None,
            delegates_to: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            review_of: None,
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            chat_kind: Default::default(),
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: None,
            skills: None,
            account: None,
            chosen_by: None,
        };
        check(&spec)?;
        self.submit_with(spec, options).map(|(task, _)| task)
    }
}
