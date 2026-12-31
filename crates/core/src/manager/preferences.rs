//! Guarda as regras do usuário, as sugestões dos agents e as opções da memória na tabela `settings` ([`crate::preferences`]).

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::model::{BusMessage, Task};
use crate::preferences::{self, MAX_ITEMS, MemorySettings, Preference, PreferenceInput, PreferenceSource, PreferenceSuggestion, RuleOwner};

const KEY: &str = "preferences";
const SUGGESTIONS_KEY: &str = "preference_suggestions";
const MEMORY_KEY: &str = "memory";
/// Sugestões que esperam o usuário: a mais antiga sai para a nova entrar.
const MAX_SUGGESTIONS: usize = 20;
/// Sugestões descartadas que a lista lembra, para não voltarem.
const MAX_DISMISSED: usize = 200;
/// Regras removidas que o Desfazer ainda alcança.
const MAX_REMOVED: usize = 20;

/// O que aconteceu com uma regra sugerida.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleState {
    /// Espera o usuário.
    Suggested,
    /// Já vale: ele pediu por escrito.
    Saved,
    /// Já existe igual, ou o usuário a descartou.
    Known,
}

/// As sugestões gravadas, da mais nova para a mais antiga.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Suggestions {
    open: Vec<PreferenceSuggestion>,
    dismissed: Vec<PreferenceSuggestion>,
}

impl Manager {
    /// As de todos os donos. Quem monta uma conversa pega só as dela, com [`preferences::rules_for`].
    pub fn preferences(&self) -> Result<Vec<Preference>> {
        self.load_setting(KEY)
    }

    /// Lê, muda e grava com a trava na mão: a tela, o assistente e os agents podem mexer juntos.
    fn change_preferences<T>(&self, change: impl FnOnce(&mut Vec<Preference>, &mut Suggestions) -> Result<T>) -> Result<T> {
        let _one = self.inner.saving_preferences.lock().unwrap_or_else(|p| p.into_inner());
        let mut list = self.preferences()?;
        let mut suggestions = self.load_setting(SUGGESTIONS_KEY)?;
        let out = change(&mut list, &mut suggestions)?;
        self.save_setting(KEY, &list)?;
        self.save_setting(SUGGESTIONS_KEY, &suggestions)?;
        self.publish(BusMessage::PreferencesChanged);
        Ok(out)
    }

    /// Uma regra que vale em tudo.
    pub fn add_preference(&self, text: &str, source: PreferenceSource) -> Result<Preference> {
        self.add_rule(PreferenceInput { text: text.to_owned(), ..Default::default() }, source)
    }

    /// Igual a uma removida há pouco, no mesmo dono, é o Desfazer: volta a própria, com o id e a origem.
    pub fn add_rule(&self, input: PreferenceInput, source: PreferenceSource) -> Result<Preference> {
        self.check_owner(input.owner)?;
        let made = made(input, source)?;
        self.change_preferences(|list, suggestions| {
            let mut removed = self.inner.removed_preferences.lock().unwrap_or_else(|p| p.into_inner());
            let back = removed.iter().rfind(|p| p.owner == made.owner && p.text == made.text).cloned();
            let saved = insert(list, suggestions, back.unwrap_or(made))?;
            // De volta à lista, ela não volta outra vez: editada, o texto antigo criaria outra com o mesmo id.
            removed.retain(|p| p.id != saved.id);
            Ok(saved)
        })
    }

    /// `owner`: `None` deixa a regra com o dono que tem. `seen`, aqui e em [`Self::remove_preference`]: o texto que quem pediu
    /// viu. Se a preferência já diz outra coisa, nada muda.
    pub fn edit_preference(&self, id: Uuid, text: &str, owner: Option<RuleOwner>, seen: Option<&str>) -> Result<Preference> {
        let text = preferences::clean(text).map_err(ManagerError::Invalid)?;
        owner.map_or(Ok(()), |owner| self.check_owner(owner))?;
        self.change_preferences(|list, _| {
            let at = position(list, id, seen)?;
            let owner = owner.unwrap_or(list[at].owner);
            check(list, &text, owner, Some(id))?;
            list[at].text = text;
            list[at].owner = owner;
            Ok(list[at].clone())
        })
    }

    pub fn remove_preference(&self, id: Uuid, seen: Option<&str>) -> Result<()> {
        self.change_preferences(|list, _| {
            let at = position(list, id, seen)?;
            let mut removed = self.inner.removed_preferences.lock().unwrap_or_else(|p| p.into_inner());
            removed.retain(|p| p.id != id);
            removed.push(list.remove(at));
            let extra = removed.len().saturating_sub(MAX_REMOVED);
            removed.drain(..extra);
            Ok(())
        })
    }

    /// O dono foi apagado: as regras e as sugestões dele vão junto.
    pub(super) fn drop_rules_of(&self, owner: RuleOwner) {
        let any = || Ok::<_, ManagerError>(self.preferences()?.iter().any(|p| p.owner == owner) || self.rule_suggestions()?.iter().any(|s| s.owner == owner));
        if matches!(any(), Ok(false)) {
            return;
        }
        let gone = self.change_preferences(|list, suggestions| {
            list.retain(|p| p.owner != owner);
            suggestions.open.retain(|s| s.owner != owner);
            Ok(())
        });
        if let Err(e) = gone {
            tracing::warn!(error = %e, "não apagou as regras de quem saiu");
        }
    }

    /// As que esperam o usuário, da mais nova para a mais antiga.
    pub fn rule_suggestions(&self) -> Result<Vec<PreferenceSuggestion>> {
        Ok(self.load_setting::<Suggestions>(SUGGESTIONS_KEY)?.open)
    }

    /// O usuário aceitou a sugestão, como ela está ou com o texto e o dono que ele trocou.
    pub fn accept_rule(&self, id: Uuid, text: Option<String>, owner: Option<RuleOwner>) -> Result<Preference> {
        owner.map_or(Ok(()), |owner| self.check_owner(owner))?;
        self.change_preferences(|list, suggestions| {
            let suggestion = take(suggestions, id)?;
            let input = PreferenceInput {
                text: text.unwrap_or(suggestion.text),
                owner: owner.unwrap_or(suggestion.owner),
                said: suggestion.said,
                task_id: suggestion.task_id,
            };
            // O mesmo id: a conversa acha a regra pelo que a `rule_suggest` devolveu.
            insert(list, suggestions, Preference { id, ..made(input, PreferenceSource::Agent)? })
        })
    }

    pub fn dismiss_rule(&self, id: Uuid) -> Result<()> {
        self.change_preferences(|_, suggestions| {
            let suggestion = take(suggestions, id)?;
            suggestions.dismissed.insert(0, PreferenceSuggestion { said: None, ..suggestion });
            suggestions.dismissed.truncate(MAX_DISMISSED);
            Ok(())
        })
    }

    pub fn memory_settings(&self) -> Result<MemorySettings> {
        self.load_setting(MEMORY_KEY)
    }

    pub fn set_memory_settings(&self, settings: MemorySettings) -> Result<MemorySettings> {
        self.save_setting(MEMORY_KEY, &settings)?;
        self.publish(BusMessage::PreferencesChanged);
        Ok(settings)
    }

    /// O projeto ou o bot dono da regra existe.
    fn check_owner(&self, owner: RuleOwner) -> Result<()> {
        match owner {
            RuleOwner::Project { id } => self.project(id).map(drop),
            RuleOwner::Bot { id } => self.bot(id).map(drop),
            RuleOwner::Everywhere | RuleOwner::Assistant => Ok(()),
        }
    }

    /// A conversa recebe a `rule_suggest`: a que fala com o usuário, com a opção ligada. O assistente tem a `preference_save`.
    pub fn suggests_rules(&self, task: &Task) -> bool {
        Self::asks_user(task) && !Self::uses_assistant_tools(task) && self.memory_settings().is_ok_and(|s| s.suggestions)
    }

    /// O dono da regra que nasce na conversa: o bot dela, o projeto ou, sem nenhum, tudo.
    fn owner_of(&self, task: &Task) -> Result<RuleOwner> {
        if let Some(bot) = task.meta.get("bot.id").and_then(|id| id.parse().ok()) {
            return Ok(RuleOwner::Bot { id: bot });
        }
        Ok(self.project_for(&task.spec.cwd)?.map_or(RuleOwner::Everywhere, |project| RuleOwner::Project { id: project.id }))
    }

    /// Um agent sugere uma regra. Só o pedido escrito pelo usuário neste turno a guarda na hora ([`preferences::asked_by_writing`]).
    pub fn suggest_rule(&self, id: Uuid, text: &str, said: Option<&str>, everywhere: bool) -> Result<(Uuid, RuleState)> {
        let task = self.get_task(id)?;
        if !self.suggests_rules(&task) {
            return Err(ManagerError::Invalid("esta tarefa não sugere regras".into()));
        }
        let owner = if everywhere { RuleOwner::Everywhere } else { self.owner_of(&task)? };
        self.check_owner(owner)?;
        let input = PreferenceInput { text: text.to_owned(), owner, said: said.map(str::to_owned), task_id: Some(id) };
        let made = made(input, PreferenceSource::User)?;
        let asked = match said {
            Some(said) if task.asked_by_user && !task.meta.keys().any(|key| key.starts_with("bot.")) => {
                // O usuário só clicou: o pedido de uma tarefa sugerida ou de um item planejado e a mensagem de um painel vêm de um agent.
                let given = task.meta.contains_key(super::SUGGESTED_META) || self.work_for_execution(id)?.is_some();
                let by_others = |text: &str| (given && text == task.spec.prompt) || task.panel_answers.iter().any(|a| a.sent == crate::panels::id(text));
                preferences::asked_by_writing(&self.inner.store.events(id, None)?, &task.questions, by_others, said)
            }
            _ => false,
        };
        self.change_preferences(|list, suggestions| {
            let same = |text: &str| preferences::same(text, &made.text);
            if let Some(known) = list.iter().find(|p| (p.owner == owner || p.owner == RuleOwner::Everywhere) && same(&p.text)) {
                return Ok((known.id, RuleState::Known));
            }
            // Cada pedido guarda uma regra: a segunda com a mesma frase já é ideia do agent.
            if asked && !list.iter().any(|p| p.task_id == Some(id) && p.said == made.said) {
                return insert(list, suggestions, made).map(|saved| (saved.id, RuleState::Saved));
            }
            if let Some(known) = suggestions.open.iter().find(|s| s.owner == owner && same(&s.text)).or_else(|| suggestions.dismissed.iter().find(|s| same(&s.text))) {
                return Ok((known.id, RuleState::Known));
            }
            let Preference { id, text, owner, said, task_id, created_at, .. } = made;
            suggestions.open.insert(0, PreferenceSuggestion { id, text, owner, said, task_id, created_at });
            suggestions.open.truncate(MAX_SUGGESTIONS);
            Ok((id, RuleState::Suggested))
        })
    }
}

fn made(input: PreferenceInput, source: PreferenceSource) -> Result<Preference> {
    Ok(Preference {
        id: Uuid::new_v4(),
        text: preferences::clean(&input.text).map_err(ManagerError::Invalid)?,
        source,
        created_at: Utc::now(),
        owner: input.owner,
        said: preferences::clean_said(input.said),
        task_id: input.task_id,
    })
}

/// Põe a regra na lista. A sugestão igual, se houver, já está atendida.
fn insert(list: &mut Vec<Preference>, suggestions: &mut Suggestions, made: Preference) -> Result<Preference> {
    check(list, &made.text, made.owner, None)?;
    list.push(made.clone());
    suggestions.open.retain(|s| s.owner != made.owner || !preferences::same(&s.text, &made.text));
    Ok(made)
}

fn take(suggestions: &mut Suggestions, id: Uuid) -> Result<PreferenceSuggestion> {
    let at = suggestions.open.iter().position(|s| s.id == id).ok_or(ManagerError::PreferenceNotFound(id))?;
    Ok(suggestions.open.remove(at))
}

fn position(list: &[Preference], id: Uuid, seen: Option<&str>) -> Result<usize> {
    let at = list.iter().position(|p| p.id == id).ok_or(ManagerError::PreferenceNotFound(id))?;
    match seen {
        Some(seen) if seen != list[at].text => Err(ManagerError::Conflict("a preferência mudou desde o pedido: peça de novo".into())),
        _ => Ok(at),
    }
}

/// Recusa o que o dono já tem (menos no próprio item) e a lista cheia dele.
fn check(list: &[Preference], text: &str, owner: RuleOwner, own: Option<Uuid>) -> Result<()> {
    let mut others = list.iter().filter(|p| Some(p.id) != own && p.owner == owner);
    if others.clone().count() >= MAX_ITEMS {
        return Err(ManagerError::Invalid(format!("a lista tem no máximo {MAX_ITEMS} preferências: apague uma antes")));
    }
    match others.any(|p| preferences::same(&p.text, text)) {
        true => Err(ManagerError::Invalid("essa preferência já está na lista".into())),
        false => Ok(()),
    }
}
