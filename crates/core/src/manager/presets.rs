//! Presets de agent.

use std::collections::BTreeMap;

use chrono::Utc;
use uuid::Uuid;

use crate::model::{AgentKind, BusMessage, Preset, PresetInput};

use super::{Manager, ManagerError, Result};

/// Onde o banco guarda a última revisão que cada preset padrão recebeu (JSON, por chave).
const REVISIONS_KEY: &str = "builtin_presets_revisions";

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

    /// Uma vez por banco: os presets padrão criados antes dos avatares ganham a arte deles. Não sobe
    /// a revisão deles, que reaplicaria as definições (instruções, descrição) por cima do que o usuário mudou; e um avatar já escolhido fica.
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

    /// A última revisão de cada preset padrão que este banco recebeu ([`crate::presets::Definition::revision`]). Uma chave
    /// daqui sem preset foi apagada pelo usuário. `stored` é a versão gravada, de antes da revisão por padrão.
    fn builtin_revisions(&self, fresh: bool, stored: u32) -> Result<BTreeMap<String, u32>> {
        if fresh {
            return Ok(BTreeMap::new());
        }
        Ok(match self.inner.store.setting(REVISIONS_KEY)? {
            // Ilegível: na dúvida, nada volta e nada é reaplicado.
            Some(data) => serde_json::from_str(&data).unwrap_or_else(|_| {
                crate::presets::BUILTIN.iter().map(|key| ((*key).to_owned(), crate::presets::VERSION)).collect()
            }),
            None => crate::presets::BEFORE_REVISIONS.iter().map(|key| ((*key).to_owned(), stored)).collect(),
        })
    }

    /// Cria ou atualiza os presets padrão ([`crate::presets`], regras no `//!` de lá). Roda na subida:
    /// cria os que o banco ainda não recebeu (todos, num banco novo: `fresh`) e atualiza só os que têm uma revisão nova. Um
    /// banco de antes da marca `builtin` tem os presets adotados pelo nome com que eram criados.
    pub(super) fn sync_builtin_presets(&self, fresh: bool) -> Result<()> {
        const VERSION_KEY: &str = "builtin_presets_version";
        let store = &self.inner.store;
        let stored = store.setting(VERSION_KEY)?.and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let mut revisions = self.builtin_revisions(fresh, stored)?;
        self.rescue_builtin_presets()?;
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
            // Fora do registro, foi criado por uma subida que caiu antes de gravá-lo: já nasceu nesta revisão.
            if marked.is_some() {
                revisions.entry(key.to_owned()).or_insert(definition.revision);
            }
            let received = revisions.get(key).copied();
            // Só num banco de antes da marca, que chegou junto com a versão. Depois dela, um preset sem marca é do usuário,
            // também o que ele criou com o nome de um padrão que apagou.
            let legacy = || {
                let name = definition.legacy_name.filter(|_| stored == 0)?;
                all.iter().position(|p| p.builtin.is_none() && p.name.eq_ignore_ascii_case(name))
            };
            let preset = match marked.or_else(legacy) {
                Some(_) if received.is_some_and(|revision| revision >= definition.revision) => continue,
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
                None if received.is_some() => continue,
                // O painel de ajuda virou o do assistente (ADR 0104): quem já tem o preset fica com ele, e ninguém o ganha.
                None if key == crate::presets::HELP_ASSISTANT => {
                    revisions.insert(key.to_owned(), definition.revision);
                    continue;
                }
                None => {
                    let input = definition.input;
                    let now = Utc::now();
                    Preset {
                        id: Uuid::new_v4(),
                        name: crate::presets::free_name(&input.name, &all),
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
            revisions.insert(key.to_owned(), definition.revision);
            changed += 1;
            match all.iter_mut().find(|p| p.id == preset.id) {
                Some(slot) => *slot = preset,
                None => all.push(preset),
            }
        }
        store.set_setting(REVISIONS_KEY, &serde_json::to_string(&revisions).map_err(anyhow::Error::from)?)?;
        // Quem volta de uma versão mais nova do app fica com a versão que já recebeu.
        store.set_setting(VERSION_KEY, &stored.max(crate::presets::VERSION).to_string())?;
        if changed > 0 {
            tracing::info!("{changed} preset(s) padrão criados ou atualizados");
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
}
