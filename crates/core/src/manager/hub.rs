//! Delegação pelas sessões do terminal (`av mcp`, ADR 0020): qualquer CLI com MCP delega ao daemon sem
//! ser uma tarefa dele.
//!
//! Regras:
//!
//! - **Por projeto** (`settings`, chave `terminal_delegation`), só com o token mestre; sem escolha, o teto
//!   é total, e desligar é uma escolha gravada. Não mora em `ProjectDefaults`: tokens `projects:write`, plugins e bundles mexem ali.
//! - **O teto é do daemon.** A autonomia pedida nunca passa da do projeto, e sem pedido nem preset vale
//!   no máximo `edit`: `full` só quando alguém o pede e o projeto deixa. Baixar o teto vale também para
//!   as tarefas que já existem (`send` e `merge`). `ask` (ADR 0028) não é teto nem nível de quem um terminal
//!   delega (vira `edit`: ninguém aprova pelo app o que a sessão pediu); na conferência do teto, conta como `full`.
//! - **A sessão não é uma tarefa.** O que ela delega é tarefa de topo com `Task::terminal`, então os tetos
//!   diários, a fila e a pausa do projeto valem. Ela só alcança as tarefas da própria sessão.
//! - `max_active` conta as tarefas de todos os terminais do projeto (abrir outra sessão não fura o limite; as
//!   que não cabem esperam na fila)
//!   e `max_cost`, o que a sessão gastou.

use std::collections::BTreeMap;

use uuid::Uuid;

use crate::model::{Autonomy, Project, Task, TaskSpec, TerminalOrigin};

use super::{Delegation, Manager, ManagerError, Result, SubmitOptions};

const KEY: &str = "terminal_delegation";
/// O teto de um projeto em que ninguém escolheu (decisão do usuário, ADR 0020).
const DEFAULT: Autonomy = Autonomy::Full;

/// Quem chama: uma sessão do terminal num projeto que deixa delegar.
#[derive(Debug, Clone)]
pub struct TerminalCaller {
    pub origin: TerminalOrigin,
    pub cwd: String,
    pub ceiling: Autonomy,
}

/// Identificação da sessão, montada pelo `av mcp`.
pub fn valid_session(session: &str) -> bool {
    (8..=80).contains(&session.len()) && session.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// O nome que a CLI deu no `initialize`, limpo: é texto de fora e aparece no app.
pub fn client_name(name: &str) -> String {
    let clean: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ')).take(40).collect();
    let clean = clean.trim();
    if clean.is_empty() { "terminal".into() } else { clean.into() }
}

impl Manager {
    /// O teto em vigor em cada projeto cadastrado; `None` é desligada. Sem escolha gravada, [`DEFAULT`].
    pub fn terminal_delegation(&self) -> Result<BTreeMap<Uuid, Option<Autonomy>>> {
        let saved: BTreeMap<Uuid, Option<Autonomy>> = self.load_setting(KEY)?;
        Ok(self.projects()?.into_iter().map(|p| (p.id, saved.get(&p.id).copied().unwrap_or(Some(DEFAULT)))).collect())
    }

    /// Muda o teto do projeto, ou desliga a delegação pelos terminais (`None`). Devolve o de todos.
    pub fn set_terminal_delegation(&self, project: Uuid, ceiling: Option<Autonomy>) -> Result<BTreeMap<Uuid, Option<Autonomy>>> {
        let projects = self.projects()?;
        if !projects.iter().any(|p| p.id == project) {
            return Err(ManagerError::ProjectNotFound(project));
        }
        if ceiling == Some(Autonomy::Ask) {
            return Err(ManagerError::Invalid("o teto dos terminais é read-only, edit ou full: ninguém aprova o que eles delegam".into()));
        }
        {
            let _claim = self.inner.claims.lock(project);
            let mut saved: BTreeMap<Uuid, Option<Autonomy>> = self.load_setting(KEY)?;
            saved.retain(|id, _| projects.iter().any(|p| p.id == *id));
            saved.insert(project, ceiling);
            self.save_setting(KEY, &saved)?;
        }
        self.terminal_delegation()
    }

    /// A sessão, se o projeto da pasta deixa delegar. O mais específico decide, sem herdar do de fora.
    pub fn terminal_caller(&self, session: &str, client: &str, cwd: &str) -> Result<Option<TerminalCaller>> {
        let Ok(dir) = crate::paths::canonicalize(cwd) else { return Ok(None) };
        let cwd = dir.display().to_string();
        let Some(Project { id: project, .. }) = self.project_for_dir(&cwd)? else { return Ok(None) };
        let Some(ceiling) = self.terminal_delegation()?.get(&project).copied().flatten() else { return Ok(None) };
        if !valid_session(session) {
            return Ok(None);
        }
        Ok(Some(TerminalCaller {
            origin: TerminalOrigin { session: session.to_owned(), client: client_name(client), project },
            cwd,
            ceiling,
        }))
    }

    /// As tarefas que a sessão delegou neste projeto.
    pub fn terminal_children(&self, caller: &TerminalCaller) -> Result<Vec<Task>> {
        let mut tasks = self.inner.store.terminal_tasks(&caller.origin.project.to_string())?;
        tasks.retain(|t| t.terminal.as_ref().is_some_and(|o| o.session == caller.origin.session));
        Ok(tasks)
    }

    /// Confere se a sessão ainda pode agir numa tarefa dela: o teto pode ter baixado depois do envio.
    pub fn check_terminal_ceiling(&self, caller: &TerminalCaller, task: &Task) -> Result<()> {
        // Com a aprovação do usuário, `ask` roda qualquer coisa: no teto conta como `full` (ADR 0028).
        if task.spec.autonomy.reach() > caller.ceiling.reach() {
            return Err(ManagerError::Invalid("o projeto não permite mais essa autonomia aos terminais; use o app".into()));
        }
        Ok(())
    }

    /// Cria uma tarefa em nome da sessão.
    pub fn delegate_from_terminal(&self, caller: &TerminalCaller, request: Delegation) -> Result<Task> {
        let invalid = |message: String| Err(ManagerError::Invalid(message));
        if request.work_item.is_some() {
            return invalid("o terminal não delega itens planejados".into());
        }
        let limits = self.inner.limits;
        // Da contagem até a gravação: chamadas em paralelo não furam o limite.
        let _claim = self.inner.claims.lock(caller.origin.project);
        let all = self.session_trees(&caller.origin)?;
        self.check_tree_tasks(all.len(), "nesta sessão")?;
        if let Some(max) = limits.max_cost {
            let spent: f64 = all.iter().map(Task::consumed_usd).sum();
            if spent >= max {
                return invalid(format!("a sessão já gastou US$ {spent:.2} (limite US$ {max:.2}); não dá para delegar mais"));
            }
        }
        let presets = self.presets()?;
        let preset = match request.preset.as_deref().map(str::trim).filter(|key| !key.is_empty()) {
            Some(key) => Some(
                presets
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(key) || p.id.to_string() == key)
                    .ok_or_else(|| ManagerError::Invalid(format!("preset `{key}` não existe; veja `list_agents`")))?,
            ),
            None => None,
        };
        let Some(agent) = request.agent.or(preset.map(|p| p.agent)) else {
            return invalid("informe `preset` ou `agent`".into());
        };
        self.program_for(agent)?;
        let autonomy = match request.review {
            Some(_) => Autonomy::ReadOnly,
            // `full` só vale pedido na chamada: nem o teto nem um preset o ligam sozinhos. `ask` vira `edit`: o que
            // um terminal delega não tem quem aprove no app (ADR 0028).
            None => request
                .autonomy
                .unwrap_or_else(|| preset.map_or(Autonomy::Edit, |p| p.autonomy).min(Autonomy::Edit))
                .unattended()
                .min(caller.ceiling),
        };
        let same = preset.is_none_or(|p| p.agent == agent);
        let preset_value = |value: fn(&crate::model::Preset) -> Option<String>| preset.filter(|_| same).and_then(value);
        let spec: TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": agent,
            "prompt": request.prompt,
            "cwd": caller.cwd,
            "role": request.role,
            "model": request.model.or_else(|| preset_value(|p| p.model.clone())),
            "effort": request.effort.or_else(|| preset_value(|p| p.effort.clone())),
            "autonomy": autonomy,
            "preset_id": preset.map(|p| p.id),
            "review_of": request.review,
        }))
        .map_err(anyhow::Error::from)?;
        let submit = |isolated| {
            let options = SubmitOptions { terminal: Some(caller.origin.clone()), ..SubmitOptions::default() };
            self.submit_inner_with(TaskSpec { isolated, ..spec.clone() }, None, None, None, options)
        };
        if autonomy == Autonomy::ReadOnly {
            return submit(false);
        }
        match request.isolated.or(preset.filter(|p| !p.isolated).map(|_| false)) {
            Some(isolated) => submit(isolated),
            // Fora de um repositório git não há worktree; a tarefa roda na própria pasta.
            None => match submit(true) {
                Err(ManagerError::Invalid(_)) => submit(false),
                other => other,
            },
        }
    }
}
