//! As tarefas que o agent sugere e o fecho do trabalho ([`crate::suggestions`]).
//!
//! - **Só a conversa que fala com o usuário sugere** ([`Manager::closing_tools`]), e só o token mestre resolve uma sugestão:
//!   nenhuma ferramenta abre, guarda ou dispensa.
//! - **Uma sugestão vira uma coisa só**: ela sai de aberta sob `claims`, antes de a ação rodar, e volta se a ação falhar.
//! - A tarefa aberta por ela não é subtarefa: não entrega resultado a ninguém e roda isolada, se a pasta for um repositório,
//!   porque a conversa de origem pode seguir mexendo ali.

use std::path::Path;

use uuid::Uuid;

use super::chat::MessageOptions;
use super::workspaces::SPACE_META;
use super::{Manager, ManagerError, Result, SubmitOptions};
use crate::model::{Autonomy, BusMessage, Task};
use crate::suggestions::{MAX_KEPT, MAX_OPEN, SuggestionAction, SuggestionState, TaskSuggestion, WrapUp};
use crate::work::{WorkFields, WorkKind};

/// De que tarefa esta foi sugerida, na `meta`.
pub const SUGGESTED_META: &str = "suggested.task";
/// O começo da mensagem que traz a sugestão para a própria conversa.
pub(crate) const HERE: &str = "Faça aqui a tarefa que você sugeriu";

impl Manager {
    /// A conversa recebe `(suggest_task, wrap_up)`: a que fala com o usuário, conforme as opções dele. Num bot ou passo de
    /// workflow ninguém está ali para clicar.
    pub fn closing_tools(&self, task: &Task) -> (bool, bool) {
        let talks = Self::asks_user(task)
            && task.spec.chat_kind.is_panel()
            && !task.meta.keys().any(|key| key == super::workflows::META_RUN || key.starts_with("bot."))
            && !self.awaiting_plan(task);
        if !talks {
            return (false, false);
        }
        let helpers = self.agent_helpers();
        (helpers.suggest_tasks, helpers.wrap_up)
    }

    fn change_suggestions(&self, id: Uuid, change: impl FnOnce(&mut Task)) -> Result<Task> {
        let updated = self.inner.store.update_task(id, |task| {
            change(task);
            true
        })?;
        let (task, _) = updated.ok_or(ManagerError::NotFound(id))?;
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    pub fn suggest_task(&self, id: Uuid, title: &str, reason: &str, prompt: &str) -> Result<TaskSuggestion> {
        let _claim = self.inner.claims.lock(id);
        let task = self.get_task(id)?;
        if !self.closing_tools(&task).0 {
            return Err(ManagerError::Invalid("esta tarefa não sugere outras".into()));
        }
        let number = task.suggestions.iter().map(|s| s.number).max().unwrap_or(0) + 1;
        let made = TaskSuggestion::new(number, title, reason, prompt).map_err(ManagerError::Invalid)?;
        if let Some(known) = task.suggestions.iter().find(|s| s.repeats(&made)) {
            let why = if known.is_open() { "já está no cartão" } else { "o usuário já resolveu" };
            return Err(ManagerError::Conflict(format!("você já sugeriu esta tarefa (#{}), e ela {why}: não repita", known.number)));
        }
        if task.suggestions.iter().filter(|s| s.is_open()).count() >= MAX_OPEN {
            return Err(ManagerError::Conflict(format!("já há {MAX_OPEN} sugestões abertas: cite o resto na resposta final")));
        }
        self.change_suggestions(id, |task| {
            task.suggestions.push(made.clone());
            while task.suggestions.len() > MAX_KEPT {
                let Some(oldest) = task.suggestions.iter().position(|s| !s.is_open()) else { break };
                task.suggestions.remove(oldest);
            }
        })?;
        Ok(made)
    }

    /// O clique do usuário numa sugestão aberta. Devolve a tarefa que a guarda.
    pub fn resolve_suggestion(&self, id: Uuid, number: u32, action: SuggestionAction) -> Result<Task> {
        let set = |state: SuggestionState, made: Option<Uuid>| {
            self.change_suggestions(id, |task| {
                if let Some(suggestion) = task.suggestions.iter_mut().find(|s| s.number == number) {
                    suggestion.state = state;
                    match action {
                        SuggestionAction::Start => suggestion.task = made,
                        SuggestionAction::Save => suggestion.item = made,
                        SuggestionAction::Here | SuggestionAction::Dismiss => {}
                    }
                }
            })
        };
        let (task, suggestion) = {
            let _claim = self.inner.claims.lock(id);
            let task = self.get_task(id)?;
            let found = task.suggestions.iter().find(|s| s.number == number).cloned();
            let found = found.ok_or_else(|| ManagerError::Invalid(format!("esta tarefa não tem a sugestão #{number}")))?;
            if !found.is_open() {
                return Err(ManagerError::Conflict(format!("a sugestão #{number} já foi resolvida")));
            }
            (set(action.state(), None)?, found)
        };
        let done = match action {
            SuggestionAction::Dismiss => return Ok(task),
            SuggestionAction::Here => {
                let text = format!("{HERE}, \"{}\":\n\n{}", suggestion.title, suggestion.prompt);
                self.queue_message_opts(id, text, MessageOptions { from_user: true, ..Default::default() }).map(|_| None)
            }
            SuggestionAction::Save => self.save_suggestion(&task, &suggestion).map(Some),
            SuggestionAction::Start => self.start_suggestion(&task, &suggestion).map(Some),
        };
        match done {
            Ok(None) => self.get_task(id),
            Ok(made) => set(action.state(), made),
            Err(e) => {
                set(SuggestionState::Open, None)?;
                Err(e)
            }
        }
    }

    fn save_suggestion(&self, task: &Task, suggestion: &TaskSuggestion) -> Result<Uuid> {
        let project = self.project_for_dir(task.origin())?;
        let project = project.ok_or_else(|| ManagerError::Invalid("esta pasta não é de um projeto cadastrado, e não há onde guardar".into()))?;
        let description = format!("{}\n\n{}", suggestion.reason, suggestion.prompt);
        let fields = WorkFields { title: suggestion.title.clone(), description, ..Default::default() };
        Ok(self.create_work_item(project.id, WorkKind::Task, fields)?.id)
    }

    fn start_suggestion(&self, task: &Task, suggestion: &TaskSuggestion) -> Result<Uuid> {
        let mut spec = task.spec.clone();
        self.renew_spec(&mut spec)?;
        spec.prompt = suggestion.prompt.clone();
        spec.isolated = spec.autonomy == Autonomy::Full && crate::git::check_worktree(Path::new(&spec.cwd)).is_ok();
        (spec.after, spec.start_at, spec.repeat_daily, spec.auto_retry) = (None, None, false, 0);
        (spec.review_of, spec.review_with, spec.source) = (None, None, None);
        spec.related.clear();
        spec.criteria.clear();
        let mut meta = std::collections::BTreeMap::from([(SUGGESTED_META.to_owned(), task.id.to_string())]);
        meta.extend(task.meta.get_key_value(SPACE_META).map(|(key, space)| (key.clone(), space.clone())));
        let options = SubmitOptions { meta, shared_dirs: self.space_dirs(task)?, settled: true, from_user: true, ..Default::default() };
        let (opened, _) = self.submit_with(spec, options)?;
        if let Err(e) = self.rename_task(opened.id, Some(suggestion.title.clone())) {
            tracing::warn!(task = %opened.id, "a tarefa sugerida ficou sem o título: {e}");
        }
        Ok(opened.id)
    }

    /// O fecho do turno em andamento. Outro no mesmo turno o troca.
    pub fn wrap_up(&self, id: Uuid, summary: &str, next_steps: &[&str]) -> Result<()> {
        let _claim = self.inner.claims.lock(id);
        let task = self.get_task(id)?;
        if !self.closing_tools(&task).1 {
            return Err(ManagerError::Invalid("esta tarefa não fecha o trabalho com um resumo".into()));
        }
        let made = WrapUp::new(summary, next_steps, task.turns).map_err(ManagerError::Invalid)?;
        self.change_suggestions(id, |task| task.wrap_up = Some(made)).map(drop)
    }
}
