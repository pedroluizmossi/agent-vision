//! Guarda as preferências do usuário na tabela `settings` ([`crate::preferences`]).

use chrono::Utc;
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::model::{BusMessage, Project};
use crate::preferences::{self, MAX_ITEMS, Preference, PreferenceSource};

const KEY: &str = "preferences";

impl Manager {
    pub fn preferences(&self) -> Result<Vec<Preference>> {
        self.load_setting(KEY)
    }

    /// Lê, muda e grava com a trava na mão: a tela e o assistente podem mexer juntos.
    fn change_preferences<T>(&self, change: impl FnOnce(&mut Vec<Preference>) -> Result<T>) -> Result<T> {
        let _one = self.inner.saving_preferences.lock().unwrap_or_else(|p| p.into_inner());
        let mut list = self.preferences()?;
        let out = change(&mut list)?;
        self.save_setting(KEY, &list)?;
        self.publish(BusMessage::PreferencesChanged);
        Ok(out)
    }

    pub fn add_preference(&self, text: &str, source: PreferenceSource) -> Result<Preference> {
        let text = preferences::clean(text).map_err(ManagerError::Invalid)?;
        self.change_preferences(|list| {
            check(list, &text, None)?;
            if list.len() >= MAX_ITEMS {
                return Err(ManagerError::Invalid(format!("a lista tem no máximo {MAX_ITEMS} preferências: apague uma antes")));
            }
            let made = Preference { id: Uuid::new_v4(), text, source, created_at: Utc::now() };
            list.push(made.clone());
            Ok(made)
        })
    }

    pub fn edit_preference(&self, id: Uuid, text: &str) -> Result<Preference> {
        let text = preferences::clean(text).map_err(ManagerError::Invalid)?;
        self.change_preferences(|list| {
            check(list, &text, Some(id))?;
            let found = list.iter_mut().find(|p| p.id == id).ok_or(ManagerError::PreferenceNotFound(id))?;
            found.text = text;
            Ok(found.clone())
        })
    }

    pub fn remove_preference(&self, id: Uuid) -> Result<()> {
        self.change_preferences(|list| {
            let before = list.len();
            list.retain(|p| p.id != id);
            if list.len() == before { Err(ManagerError::PreferenceNotFound(id)) } else { Ok(()) }
        })
    }

    /// O que vale para um projeto só entra no fim das instruções dele.
    pub fn add_project_instruction(&self, id: Uuid, text: &str) -> Result<Project> {
        let text = preferences::clean(text).map_err(ManagerError::Invalid)?;
        let project = self.project(id)?;
        if project.instructions.lines().any(|line| preferences::same(line.trim().trim_start_matches("- "), &text)) {
            return Err(ManagerError::Invalid(format!("as instruções do projeto {} já dizem isso", project.name)));
        }
        let own = project.instructions.trim_end();
        self.update_project(id, None, Some(if own.is_empty() { format!("- {text}") } else { format!("{own}\n- {text}") }), None)
    }
}

/// Recusa o que a lista já diz, menos no próprio item.
fn check(list: &[Preference], text: &str, own: Option<Uuid>) -> Result<()> {
    match list.iter().find(|p| Some(p.id) != own && preferences::same(&p.text, text)) {
        Some(_) => Err(ManagerError::Invalid("essa preferência já está na lista".into())),
        None => Ok(()),
    }
}
