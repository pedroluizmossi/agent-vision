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
//! - **A sessão não é uma tarefa.** O que ela delega é tarefa de topo com `Task::terminal`, então
//!   a fila e a pausa do projeto valem. Ela só alcança as tarefas da própria sessão.
//! - `max_active` conta as tarefas de todos os terminais do projeto (abrir outra sessão não fura o limite; as
//!   que não cabem esperam na fila).
//! - **Pedir a um bot** ([`Manager::ask_bot_from_terminal`], ADR 0034) é o pedido direto do app (`Manager::bot_run`,
//!   origem `manual`): a execução é do bot, com o preset e o projeto dele, e não uma tarefa de terminal. Só num
//!   projeto que o bot alcança (`Bot::reaches`: a casa e as pontas dos vínculos). O teto vale igual: recusa se a
//!   autonomia da execução passa do teto dos terminais no projeto da sessão ou no da execução (desligado lá,
//!   recusa), e recusa `ask`, cuja aprovação só aparece no app. A execução leva `meta` [`BOT_TERMINAL_META`] com a
//!   sessão (o reenvio não copia), e por ela entra em [`Manager::terminal_children`] (`wait`, `result`, `send`...) e
//!   nos limites da sessão ([`Manager::check_session_limits`]: `AV_MAX_TREE_TASKS` conta as tarefas delegadas
//!   e as execuções pedidas, com as árvores delas, criadas dentro da janela `AV_TREE_TASKS_WINDOW_HOURS`).
//! - **O teto de uma tarefa é o do projeto dela** ([`Manager::check_terminal_ceiling`]): a execução de bot em outro
//!   projeto segue também o teto dos terminais de lá, e com a delegação desligada lá a sessão não age mais nela.

use std::collections::BTreeMap;

use uuid::Uuid;

use crate::model::{Autonomy, Project, Task, TaskSpec, TerminalOrigin};

use super::{Delegation, Manager, ManagerError, Result, SubmitOptions};

const KEY: &str = "terminal_delegation";
/// A sessão do terminal que pediu a execução de um bot (`ask_bot`).
pub const BOT_TERMINAL_META: &str = "bot.terminal";
/// Execuções de bot pedidas por uma sessão que ela ainda alcança.
const MAX_BOT_RUNS: usize = 200;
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

/// Um item pelo nome (sem diferenciar maiúsculas) ou pelo começo do id; o erro completa "bot `x` ...".
pub(super) fn find_by_name<'a, T>(items: &'a [T], query: &str, key: impl Fn(&T) -> (&str, Uuid)) -> std::result::Result<&'a T, &'static str> {
    let query = query.trim().to_lowercase();
    let by_name: Vec<&T> = items.iter().filter(|i| key(i).0.to_lowercase() == query).collect();
    match by_name.as_slice() {
        [one] => return Ok(one),
        [] => {}
        _ => return Err("tem mais de um com esse nome: use o id"),
    }
    let found: Vec<&T> = items
        .iter()
        .filter(|i| {
            let id = key(i).1;
            !query.is_empty() && (id.to_string().starts_with(&query) || id.simple().to_string().starts_with(&query))
        })
        .collect();
    match found.as_slice() {
        [one] => Ok(one),
        [] => Err("não existe"),
        _ => Err("é ambíguo: use mais letras do id"),
    }
}

impl Manager {
    /// O teto em vigor em cada projeto cadastrado; `None` é desligada. Sem escolha gravada, [`DEFAULT`].
    pub fn terminal_delegation(&self) -> Result<BTreeMap<Uuid, Option<Autonomy>>> {
        let saved: BTreeMap<Uuid, Option<Autonomy>> = self.load_setting(KEY)?;
        Ok(self.projects()?.into_iter().map(|p| (p.id, saved.get(&p.id).copied().unwrap_or(Some(DEFAULT)))).collect())
    }

    /// O teto que o usuário gravou para este projeto, se gravou um: é o que limita também o que o assistente delega
    /// (ADR 0039). Sem escolha, ou com a delegação pelos terminais desligada, não há teto para ele.
    pub(super) fn terminal_ceiling_chosen(&self, project: Uuid) -> Result<Option<Autonomy>> {
        let saved: BTreeMap<Uuid, Option<Autonomy>> = self.load_setting(KEY)?;
        Ok(saved.get(&project).copied().flatten())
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

    /// As tarefas que a sessão delegou neste projeto e as execuções de bot que ela pediu (em qualquer projeto).
    pub fn terminal_children(&self, caller: &TerminalCaller) -> Result<Vec<Task>> {
        let mut tasks = self.inner.store.terminal_tasks(&caller.origin.project.to_string())?;
        tasks.retain(|t| t.terminal.as_ref().is_some_and(|o| o.session == caller.origin.session));
        let runs = self.session_bot_runs(caller)?;
        tasks.extend(runs.into_iter().filter(|run| !tasks.iter().any(|own| own.id == run.id)).collect::<Vec<_>>());
        Ok(tasks)
    }

    /// Se `prefix` (8 caracteres ou mais) começa o id de uma tarefa que outra sessão do terminal delegou neste
    /// projeto: a mesma CLI reiniciada (`--resume`) vira outra sessão e perde o alcance (ADR 0020). Só confirma que
    /// ela existe, para o erro explicar o caminho; a sessão continua sem alcançá-la.
    pub fn other_session_task(&self, caller: &TerminalCaller, prefix: &str) -> Result<bool> {
        let prefix = prefix.trim().to_ascii_lowercase();
        if prefix.len() < 8 {
            return Ok(false);
        }
        Ok(self.inner.store.terminal_tasks(&caller.origin.project.to_string())?.iter().any(|t| {
            t.terminal.as_ref().is_some_and(|o| o.session != caller.origin.session) && t.id.to_string().starts_with(&prefix)
        }))
    }

    /// As execuções de bot que a sessão pediu (`ask_bot`), das mais antigas para as mais novas.
    fn session_bot_runs(&self, caller: &TerminalCaller) -> Result<Vec<Task>> {
        let meta = [(BOT_TERMINAL_META.to_owned(), caller.origin.session.clone())];
        let mut runs = self.list_tasks_with_meta(MAX_BOT_RUNS, None, &crate::model::TaskFilter::default(), &meta, None)?;
        runs.retain(|t| t.meta.contains_key("bot.id") && t.terminal.is_none());
        runs.reverse();
        Ok(runs)
    }

    /// Conta as tarefas delegadas e as execuções de bot da sessão, com suas subtarefas (só as da janela, em
    /// [`Manager::check_tree_tasks`]).
    /// Quem chama segura `claims.lock(caller.origin.project)` da contagem até a gravação.
    fn check_session_limits(&self, caller: &TerminalCaller) -> Result<()> {
        let origin = &caller.origin;
        let mut created = Vec::new();
        for task in self.inner.store.terminal_tasks(&origin.project.to_string())? {
            if task.terminal.as_ref().is_some_and(|o| o.session == origin.session) {
                created.extend(self.inner.store.tree(task.id)?);
            }
        }
        for run in self.session_bot_runs(caller)? {
            created.extend(self.inner.store.tree(run.id)?);
        }
        self.check_tree_tasks(&created, "nesta sessão")
    }

    /// Pede ao bot (nome ou começo do id) em nome da sessão: a execução do pedido direto, no `project` (nome ou começo
    /// do id) ou no da casa do bot. Regras no `//!`.
    pub fn ask_bot_from_terminal(&self, caller: &TerminalCaller, bot: &str, prompt: &str, project: Option<&str>) -> Result<Task> {
        let invalid = |message: String| ManagerError::Invalid(message);
        let bots = self.bots()?;
        let bot = find_by_name(&bots, bot, |b| (b.name.as_str(), b.id))
            .map_err(|why| invalid(format!("bot `{}` {why}; veja `list_bots`", bot.trim())))?;
        let projects = self.projects()?;
        let project = project
            .map(|query| {
                find_by_name(&projects, query, |p| (p.name.as_str(), p.id))
                    .map_err(|why| invalid(format!("projeto `{}` {why}", query.trim())))
            })
            .transpose()?;
        // O mesmo projeto e a mesma autonomia que `Manager::bot_run` escolhe para o pedido direto.
        let target = project
            .map(|p| p.id)
            .or(bot.home_project)
            .or_else(|| bot.links.first().map(|l| l.from_project))
            .ok_or_else(|| invalid(format!("o bot {} não tem projeto: passe `project`", bot.name)))?;
        let target_project = projects.iter().find(|p| p.id == target).ok_or(ManagerError::ProjectNotFound(target))?;
        if !bot.reaches(target) {
            return Err(invalid(format!(
                "o bot {} não alcança o projeto {}: ele roda no projeto da casa e nos dos vínculos dele",
                bot.name, target_project.name
            )));
        }
        let Some(target_ceiling) = self.terminal_delegation()?.get(&target).copied().flatten() else {
            return Err(invalid(format!("o projeto {} não deixa os terminais delegarem; peça ao bot pelo app", target_project.name)));
        };
        let preset = match bot.preset_id {
            Some(id) => Some(self.presets()?.into_iter().find(|p| p.id == id).ok_or(ManagerError::PresetNotFound(id))?),
            None => None,
        };
        let autonomy = preset.map(|p| p.autonomy).or(target_project.defaults.autonomy).unwrap_or(Autonomy::Edit);
        if autonomy == Autonomy::Ask {
            return Err(invalid(format!(
                "o bot {} roda pedindo aprovação (`ask`), e a aprovação só aparece no app; peça ao bot pelo app",
                bot.name
            )));
        }
        if autonomy.reach() > caller.ceiling.reach().min(target_ceiling.reach()) {
            return Err(invalid(format!(
                "o bot {} roda com autonomia {}, acima do que os terminais podem pedir neste projeto; peça pelo app",
                bot.name,
                match autonomy {
                    Autonomy::ReadOnly => "read-only",
                    Autonomy::Edit => "edit",
                    Autonomy::Ask => "ask",
                    Autonomy::Full => "full",
                }
            )));
        }
        let input = crate::bots::BotRunInput {
            prompt: prompt.to_owned(),
            project_id: project.map(|p| p.id),
            source: crate::bots::RunSource::Manual,
            schedule_id: None,
            client_ref: None,
            pull: None,
            parent_id: None,
            context: false,
            continue_id: None,
        };
        // Da contagem até a marca da sessão: chamadas em paralelo não furam o limite.
        let _claim = self.inner.claims.lock(caller.origin.project);
        self.check_session_limits(caller)?;
        let task = self.bot_run(bot.id, input)?;
        let session = BTreeMap::from([(BOT_TERMINAL_META.to_owned(), Some(caller.origin.session.clone()))]);
        self.set_meta(task.id, session, None)
    }

    /// Confere se a sessão ainda pode agir numa tarefa dela: o teto pode ter baixado depois do envio. Numa tarefa de
    /// outro projeto (a execução de bot pedida para lá), vale também o teto dos terminais daquele projeto.
    pub fn check_terminal_ceiling(&self, caller: &TerminalCaller, task: &Task) -> Result<()> {
        let refused = || Err(ManagerError::Invalid("o projeto não permite mais essa autonomia aos terminais; use o app".into()));
        let mut ceiling = caller.ceiling;
        let project = self.project_for_dir(&task.spec.cwd)?.map(|p| p.id);
        if project != Some(caller.origin.project) {
            let there = project.and_then(|id| self.terminal_delegation().ok()?.get(&id).copied().flatten());
            let Some(there) = there else { return refused() };
            ceiling = if there.reach() < ceiling.reach() { there } else { ceiling };
        }
        // Com a aprovação do usuário, `ask` roda qualquer coisa: no teto conta como `full` (ADR 0028).
        if task.spec.autonomy.reach() > ceiling.reach() {
            return refused();
        }
        Ok(())
    }

    /// Cria uma tarefa em nome da sessão.
    pub fn delegate_from_terminal(&self, caller: &TerminalCaller, request: Delegation) -> Result<Task> {
        let invalid = |message: String| Err(ManagerError::Invalid(message));
        if request.work_item.is_some() {
            return invalid("o terminal não delega itens planejados".into());
        }
        // Da contagem até a gravação: chamadas em paralelo não furam o limite.
        let _claim = self.inner.claims.lock(caller.origin.project);
        self.check_session_limits(caller)?;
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
