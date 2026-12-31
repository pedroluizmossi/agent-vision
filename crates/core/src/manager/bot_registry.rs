//! Cadastro de bots, validação de vínculos e histórico de gatilhos.

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::bots::{Bot, BotEvent, BotEventKind, BotInput, BotTrigger, MAX_BOT_NAME, MAX_GLOBS, MAX_LINKS, MAX_TRIGGERS, PullRef, TriggerAction, TriggerEvent};
use crate::model::{BusMessage, Project};
use crate::providers::pulls::RepoId;
use crate::providers::{Capability, Providers};
use crate::store::bots as db;

/// Papel de um vínculo, em caracteres.
pub(super) const MAX_ROLE: usize = 40;
/// Instruções de um vínculo, em bytes.
pub(super) const MAX_LINK_INSTRUCTIONS: usize = 8_192;
/// Descrição de um bot, em caracteres.
const MAX_BOT_DESCRIPTION: usize = 500;
/// A missão de um bot, em bytes.
const MAX_MISSION: usize = 32_768;
/// O pedido de um gatilho, em bytes.
const MAX_TRIGGER_PROMPT: usize = 8_192;
/// Texto de um evento, em bytes.
const MAX_EVENT_TEXT: usize = 500;
/// Linhas do histórico numa consulta.
const MAX_EVENTS: usize = 500;
pub(super) fn invalid(message: impl Into<String>) -> ManagerError {
    ManagerError::Invalid(message.into())
}

pub(super) fn conflict(message: impl Into<String>) -> ManagerError {
    ManagerError::Conflict(message.into())
}

/// Corta em `max` bytes, sem partir um caractere, e marca o corte com reticências.
pub(super) fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.len() <= max {
        return text.to_owned();
    }
    format!("{}…", text[..text.floor_char_boundary(max - '…'.len_utf8())].trim_end())
}

/// O PR é um endereço que faz sentido (os nomes vão para o SQL como parâmetro e para a tela).
pub(super) fn check_pull(pull: &PullRef) -> Result<()> {
    use crate::providers::rules::valid_part;
    let owner = pull.owner.split('/').all(valid_part) && pull.owner.len() <= 200;
    if !owner || !valid_part(&pull.repo) || !pull.host.split('.').all(valid_part) || pull.number == 0 {
        return Err(invalid("endereço de PR inválido"));
    }
    Ok(())
}

pub(super) fn event(conn: &rusqlite::Connection, bot: Uuid, kind: BotEventKind, text: &str) -> Result<()> {
    db::add_event(conn, &db::event(bot, kind, clip(text, MAX_EVENT_TEXT)))?;
    Ok(())
}

/// Confere e normaliza uma lista de padrões de um vínculo.
pub(super) fn globs(list: &[String], what: &str) -> Result<Vec<String>> {
    if list.len() > MAX_GLOBS {
        return Err(invalid(format!("no máximo {MAX_GLOBS} padrões em {what}")));
    }
    let mut out: Vec<String> = Vec::with_capacity(list.len());
    for pattern in list {
        validate_glob(pattern).map_err(|e| invalid(format!("padrão inválido em {what} ({}): {e}", clip(pattern, 80))))?;
        let pattern = pattern.trim().to_owned();
        if !out.contains(&pattern) {
            out.push(pattern);
        }
    }
    Ok(out)
}

impl Manager {
    pub fn bots(&self) -> Result<Vec<Bot>> {
        Ok(self.inner.store.read_bots(db::bots)?)
    }

    pub fn bot(&self, id: Uuid) -> Result<Bot> {
        self.inner.store.read_bots(|conn| db::bot(conn, id))?.ok_or(ManagerError::BotNotFound(id))
    }

    /// Cria (`id` vazio) ou altera um bot. Os vínculos são os do cadastro (`link_ids`); gatilho sem `id` é novo.
    pub fn save_bot(&self, id: Option<Uuid>, input: BotInput) -> Result<Bot> {
        let name = input.name.trim().to_owned();
        let chars = name.chars().count();
        if chars == 0 || chars > MAX_BOT_NAME || name.chars().any(char::is_control) {
            return Err(invalid(format!("o nome do bot precisa ter de 1 a {MAX_BOT_NAME} caracteres")));
        }
        let description = input.description.trim().to_owned();
        if description.chars().count() > MAX_BOT_DESCRIPTION {
            return Err(invalid(format!("a descrição do bot tem no máximo {MAX_BOT_DESCRIPTION} caracteres")));
        }
        let mission = input.instructions.trim().to_owned();
        if mission.len() > MAX_MISSION {
            return Err(invalid(format!("a missão do bot tem no máximo {MAX_MISSION} bytes")));
        }
        if let Some(avatar) = &input.avatar {
            avatar.validate().map_err(invalid)?;
        }
        if let Some(preset) = input.preset_id
            && !self.presets()?.iter().any(|p| p.id == preset)
        {
            return Err(ManagerError::PresetNotFound(preset));
        }
        if let Some(home) = input.home_project {
            self.project(home)?;
        }
        if input.link_ids.len() > MAX_LINKS {
            return Err(invalid(format!("no máximo {MAX_LINKS} vínculos por bot")));
        }
        if input.triggers.len() > MAX_TRIGGERS {
            return Err(invalid(format!("no máximo {MAX_TRIGGERS} gatilhos por bot")));
        }
        let before = id.map(|id| self.bot(id)).transpose()?;
        let mut trigger_ids = HashSet::new();
        let mut triggers = Vec::with_capacity(input.triggers.len());
        for trigger in &input.triggers {
            if trigger.prompt.len() > MAX_TRIGGER_PROMPT {
                return Err(invalid(format!("o pedido de um gatilho tem no máximo {MAX_TRIGGER_PROMPT} bytes")));
            }
            let trigger_id = trigger.id.unwrap_or_else(Uuid::new_v4);
            if !trigger_ids.insert(trigger_id) {
                return Err(invalid("o mesmo gatilho aparece duas vezes"));
            }
            match (&trigger.source, trigger.event) {
                (Some(source), TriggerEvent::PluginEvent) if source.valid() => {}
                (None, event) if event != TriggerEvent::PluginEvent => {}
                (_, TriggerEvent::PluginEvent) => return Err(invalid("escolha o plugin e o evento dele que disparam o gatilho")),
                _ => return Err(invalid("`source` só vale no gatilho de um evento de plugin")),
            }
            match (trigger.action, &trigger.workflow) {
                (TriggerAction::Run, None) => {}
                (TriggerAction::Run, Some(_)) => return Err(invalid("`workflow` só vale no gatilho que roda um workflow")),
                (TriggerAction::Workflow, call) if call.as_ref().is_none_or(|c| c.name.trim().is_empty()) => return Err(invalid("escolha o workflow que o gatilho roda")),
                (TriggerAction::Workflow, None) => {}
                (TriggerAction::Workflow, Some(call)) => {
                    if call.inputs.values().map(String::len).sum::<usize>() > MAX_TRIGGER_PROMPT {
                        return Err(invalid(format!("as entradas do workflow de um gatilho têm no máximo {MAX_TRIGGER_PROMPT} bytes")));
                    }
                    // O gatilho que já estava assim passa: o workflow apagado não pode impedir de pausar ou editar o bot.
                    let kept = before.iter().flat_map(|b| &b.triggers).any(|t| t.id == trigger_id && t.enabled && t.workflow.as_ref() == Some(call));
                    if trigger.enabled.unwrap_or(true) && !kept {
                        self.check_workflow_call(&call.name, &call.inputs)?;
                    }
                }
            }
            triggers.push(BotTrigger {
                id: trigger_id,
                event: trigger.event,
                enabled: trigger.enabled.unwrap_or(true),
                action: trigger.action,
                prompt: trigger.prompt.trim().to_owned(),
                source: trigger.source.clone(),
                workflow: trigger.workflow.clone(),
            });
        }
        let now = Utc::now();
        let saved = self.inner.store.write_bots(|tx| {
            let existing = match id {
                Some(id) => Some(db::bot(tx, id)?.ok_or(ManagerError::BotNotFound(id))?),
                None => None,
            };
            let lower = name.to_lowercase();
            if db::bots(tx)?.iter().any(|b| Some(b.id) != id && b.name.to_lowercase() == lower) {
                return Err(conflict(format!("já existe um bot chamado {name}")));
            }
            let mut pairs = HashSet::new();
            let mut link_ids = Vec::with_capacity(input.link_ids.len());
            for link_id in &input.link_ids {
                if link_ids.contains(link_id) {
                    return Err(invalid("o mesmo vínculo aparece duas vezes"));
                }
                let link = db::link(tx, *link_id)?.ok_or_else(|| invalid(format!("vínculo desconhecido: {link_id}")))?;
                if !pairs.insert((link.from_project, link.to_project)) {
                    return Err(invalid("dois vínculos do bot ligam a mesma origem ao mesmo destino"));
                }
                link_ids.push(*link_id);
            }
            let bot = Bot {
                id: existing.as_ref().map_or_else(Uuid::new_v4, |b| b.id),
                name: name.clone(),
                description: description.clone(),
                avatar: input.avatar.clone(),
                preset_id: input.preset_id,
                instructions: mission.clone(),
                home_project: input.home_project,
                triggers: triggers.clone(),
                paused: input.paused.unwrap_or_else(|| existing.as_ref().is_some_and(|b| b.paused)),
                link_ids,
                links: Vec::new(),
                created_at: existing.as_ref().map_or(now, |b| b.created_at),
                updated_at: now,
            };
            db::save_bot(tx, &bot)?;
            // O gatilho desligado, apagado ou com outro evento (ou o bot pausado) esquece o que viu agora, não só na
            // próxima volta da vigia: religar recomeça pela primeira volta, que só registra.
            let before: HashMap<Uuid, BotTrigger> =
                existing.iter().flat_map(|b| b.triggers.iter().map(|t| (t.id, t.clone()))).collect();
            let keep: Vec<Uuid> = bot
                .triggers
                .iter()
                .filter(|t| t.enabled && !bot.paused)
                .filter(|t| before.get(&t.id).is_some_and(|old| old.enabled && old.event == t.event) && !existing.as_ref().is_some_and(|b| b.paused))
                .map(|t| t.id)
                .collect();
            db::forget_seen(tx, bot.id, &keep, None)?;
            db::forget_item_seen(tx, bot.id, &keep)?;
            let bot = db::bot(tx, bot.id)?.ok_or(ManagerError::BotNotFound(bot.id))?;
            Ok(bot)
        })?;
        self.publish(BusMessage::BotsChanged);
        Ok(saved)
    }

    /// Apaga o bot e o histórico de gatilhos. As tarefas ficam.
    pub fn delete_bot(&self, id: Uuid) -> Result<()> {
        let deleted = self.inner.store.write_bots(|tx| Ok(db::delete_bot(tx, id)?))?;
        if !deleted {
            return Err(ManagerError::BotNotFound(id));
        }
        self.drop_from_schedules(super::schedules::DeletedTarget::Bot(id));
        self.drop_rules_of(crate::preferences::RuleOwner::Bot { id });
        self.publish(BusMessage::BotsChanged);
        Ok(())
    }

    /// O histórico do bot, dos mais recentes para os mais antigos; `limit` vai até 500.
    pub fn bot_events(&self, bot: Uuid, limit: usize) -> Result<Vec<BotEvent>> {
        Ok(self.inner.store.read_bots(|conn| db::events(conn, bot, limit.clamp(1, MAX_EVENTS)))?)
    }
}

/// O repositório do projeto, num provedor que lista pull requests.
pub(super) fn pulls_of(providers: &Providers, project: &Project) -> Result<RepoId> {
    repo_offering(providers, std::path::Path::new(&project.path), Capability::Pulls)
}

/// O repositório da pasta, num provedor ligado que oferece a capacidade; senão, o motivo.
pub(super) fn repo_offering(providers: &Providers, path: &std::path::Path, capability: Capability) -> Result<RepoId> {
    let remote = crate::providers::detect(path).map_err(|e| invalid(clip(&format!("não deu para ler o remote do repositório: {e:#}"), 600)))?;
    let remote = remote.ok_or_else(|| invalid("o repositório não tem remote de um provedor conhecido"))?;
    match providers.get(&remote.provider) {
        Some(info) if info.offers(capability) => Ok(RepoId::from(&remote)),
        Some(info) if info.enabled => Err(invalid(format!("{} não oferece pull requests no agent-vision", info.label))),
        Some(info) => Err(invalid(crate::integrations::IntegrationError::Off(info.label, info.plugin).to_string())),
        None => Err(invalid(format!("nenhum plugin ligado atende {}", remote.host))),
    }
}

/// Confere um padrão de pasta antes de gravar o vínculo.
fn validate_glob(pattern: &str) -> std::result::Result<(), String> {
    let p = pattern.trim();
    if p.is_empty() {
        return Err("padrão vazio".into());
    }
    if p.len() > 200 {
        return Err(format!("padrão longo demais: {p}"));
    }
    if p.starts_with('/') || p.contains('\\') || p.split('/').any(|part| part == "..") {
        return Err(format!("o padrão é relativo à raiz do repositório, com `/`: {p}"));
    }
    if p.split('/').any(|part| part.contains("**") && part != "**") {
        return Err(format!("`**` ocupa um trecho inteiro do caminho: {p}"));
    }
    Ok(())
}
