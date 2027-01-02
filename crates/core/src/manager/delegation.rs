//! Delegação entre agents: árvore de subtarefas e orquestração.

use uuid::Uuid;

use crate::adapters::Orchestration;
use crate::model::{Autonomy, Preset, Task, TaskSpec, TaskStatus};

use super::{Delegation, Manager, ManagerError, Result, SubmitOptions};

/// O modelo (ou esforço) de uma delegação como vai no envio. Só espaços é um agent que não informou; o texto vazio é o
/// nível que escolheu o padrão da CLI ([`crate::run_choice`]).
pub(super) fn asked(text: &Option<String>) -> Option<String> {
    text.clone().filter(|t| t.is_empty() || !t.trim().is_empty())
}

impl Manager {
    /// Liga as ferramentas de orquestração: daqui em diante as tarefas que podem escrever
    /// recebem o endpoint MCP `<url>/<id da tarefa>`. Vale a primeira chamada.
    pub fn enable_orchestration(&self, url: &str) {
        // O Oh My Pi não aceita servidor MCP por execução; ele carrega uma extensão equivalente.
        let path = self.inner.worktrees.with_file_name("agent-vision-omp.ts");
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, crate::orchestration::omp_extension_source()));
        if let Err(e) = &written {
            tracing::warn!("sem orquestração no Oh My Pi: falha ao gravar {}: {e}", path.display());
        }
        let agy_dir = self.write_agy_mcp_dir();
        if let Some(av) = crate::cli_link::av_binary() {
            self.set_agy_bridge(av);
        }
        let _ = self.inner.orchestration.set(Orchestration {
            url: url.trim_end_matches('/').to_owned(),
            omp_extension: written.is_ok().then_some(path),
            agy_dir,
            token: String::new(),
            delegate: false,
        });
    }

    /// O Antigravity também não aceita servidor MCP no argv: ele lê `.agents/mcp_config.json` das pastas do
    /// workspace, e a tarefa ganha esta com `--add-dir`. O servidor é a ponte `av mcp task`, que herda endereço e
    /// token do ambiente, então o arquivo é um só para todas as tarefas e não leva segredo. Sem o `av`, nada.
    fn write_agy_mcp_dir(&self) -> Option<std::path::PathBuf> {
        let Some(av) = crate::cli_link::av_binary() else {
            tracing::warn!("sem orquestração no Antigravity: o `av` não foi encontrado para a ponte do MCP");
            return None;
        };
        let dir = self.inner.worktrees.with_file_name("agy-mcp");
        let config = crate::adapters::agy::mcp_config(&av);
        let written = std::fs::create_dir_all(dir.join(".agents"))
            .and_then(|()| std::fs::write(dir.join(".agents").join("mcp_config.json"), serde_json::to_vec_pretty(&config).unwrap_or_default()));
        match written {
            Ok(()) => Some(dir),
            Err(e) => {
                tracing::warn!("sem orquestração no Antigravity: falha ao gravar {}: {e}", dir.display());
                None
            }
        }
    }

    /// A árvore de delegação da tarefa: a raiz e tudo o que saiu dela, da mais antiga à mais nova.
    pub fn tree(&self, id: Uuid) -> Result<Vec<Task>> {
        Ok(self.inner.store.tree(self.get_task(id)?.root())?)
    }

    /// Subtarefas delegadas diretamente por esta tarefa.
    pub fn children(&self, id: Uuid) -> Result<Vec<Task>> {
        Ok(self.tree(id)?.into_iter().filter(|t| t.parent_id == Some(id)).collect())
    }

    /// Tudo o que foi delegado abaixo da tarefa, em qualquer nível; as mais fundas primeiro.
    pub(super) fn descendants(&self, task: &Task) -> Result<Vec<Task>> {
        Ok(descendants_in(&self.inner.store.tree(task.root())?, task.id))
    }

    /// Cria uma subtarefa em nome de `parent`, que precisa estar rodando. Aplica os [`Limits`].
    pub fn delegate(&self, parent: Uuid, request: Delegation) -> Result<Task> {
        let parent = self.get_task(parent)?;
        if !self.inner.running.lock().unwrap().contains_key(&parent.id) {
            return Err(ManagerError::Invalid("só uma tarefa em execução pode delegar".into()));
        }
        // Uma delegação por árvore de cada vez, da contagem até a subtarefa estar gravada: chamadas
        // de ferramenta em paralelo do mesmo agent não furam os limites.
        let _claim = self.inner.claims.lock(parent.root());
        // E a do próprio pai até a entrega estar gravada: o fim do turno dele, sob a mesma trava, a conta.
        let _parent_claim = (parent.root() != parent.id).then(|| self.inner.claims.lock(parent.id));
        if !self.inner.running.lock().unwrap().contains_key(&parent.id) {
            return Err(ManagerError::Invalid("só uma tarefa em execução pode delegar".into()));
        }
        self.delegate_locked(parent, request, None)
    }

    /// Sob as travas da raiz e do pai. A supervisão só entra aqui depois do fim da tentativa anterior.
    pub(super) fn delegate_locked(&self, parent: Task, request: Delegation, previous: Option<Uuid>) -> Result<Task> {
        self.check_tree_room(&parent)?;

        let allowed = self.delegable_presets(&parent)?;
        let preset = match request.preset.as_deref().map(str::trim).filter(|key| !key.is_empty()) {
            Some(key) => Some(
                allowed
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(key) || p.id.to_string() == key)
                    .ok_or_else(|| ManagerError::Invalid(format!("preset `{key}` não existe ou não está liberado para esta tarefa; veja `list_agents`")))?,
            ),
            None => None,
        };
        if parent.spec.delegates_to.is_some() && preset.is_none() {
            let names: Vec<&str> = allowed.iter().map(|p| p.name.as_str()).collect();
            return Err(ManagerError::Invalid(format!(
                "esta tarefa só delega para os presets: {}",
                names.join(", ")
            )));
        }
        let Some(agent) = request.agent.or(preset.map(|p| p.agent)) else {
            return Err(ManagerError::Invalid("informe `preset` ou `agent`".into()));
        };
        if self.resolve_binary(agent).is_none() {
            if previous.is_none() && request.work_item.is_some()
                && let Some(next) = self.fallback(&parent, agent)?
            {
                let cap = request.autonomy.or(preset.map(|p| p.autonomy)).unwrap_or(parent.spec.autonomy);
                return self.delegate_locked(parent, Delegation {
                    preset: Some(next.id.to_string()), agent: None, model: None, effort: None,
                    autonomy: Some(cap.min(next.autonomy)),
                    isolated: if next.isolated { Some(true) } else { request.isolated.or(preset.map(|p| p.isolated)) },
                    ..request
                }, None);
            }
            return Err(ManagerError::Invalid(format!(
                "a CLI do {} (`{}`) não está instalada; escolha outro preset ou agent em `list_agents`",
                agent.label(),
                agent.binary()
            )));
        }
        if request.review.is_some() && request.work_item.is_some() {
            return Err(ManagerError::Invalid("uma revisão não responde por um item planejado: use `review` ou `work_item`".into()));
        }
        // Nunca acima da de quem delega. Vale também para a revisão, que roda na worktree da subtarefa revisada
        // (`submit_inner_with` confere e aplica) com a autonomia do preset dela.
        let autonomy = request
            .autonomy
            .or(preset.map(|p| p.autonomy))
            .unwrap_or(parent.spec.autonomy)
            .min(parent.spec.autonomy);
        let spec = |isolated| TaskSpec {
            base_branch: None,
            shared_dirs: Vec::new(),
            panels: false,
            agent,
            prompt: request.prompt.clone(),
            // A subtarefa vê o que o pai vê, inclusive quando ele próprio está numa worktree.
            cwd: parent.run_dir().to_owned(),
            role: request.role.clone(),
            // O que não foi pedido sai do preset, do projeto e dos padrões no envio (`run_choice`), e a conta, desta tarefa.
            model: asked(&request.model),
            effort: asked(&request.effort),
            autonomy,
            isolated,
            // A subtarefa trabalha no mesmo item que o pai.
            source: parent.spec.source.clone(),
            related: Vec::new(),
            // `submit_inner_with` copia do preset a função, as instruções e os limites.
            preset_id: preset.map(|p| p.id),
            instructions: None,
            delegates_to: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            review_of: request.review,
            criteria: Vec::new(),
            timeout_secs: request.work_item.and(self.limits().work_timeout_secs),
            // A subtarefa de um chat leva a marca dele, e vai junto quando ele vira tarefa.
            chat: parent.spec.chat,
            chat_kind: parent.spec.chat_kind,
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: None,
            skills: None,
            account: None,
            chosen_by: None,
            parts: Vec::new(),
        };
        // Uma tarefa planejada: a subtarefa responde por ela (`bind_work_execution` confere a coordenação).
        let submit = |isolated| self.submit_inner_with(spec(isolated), previous, Some(&parent), None,
            SubmitOptions { work_id: request.work_item, invoked: true, ..SubmitOptions::default() });
        // O relatório de leitura de um item isolado precisa da mesma base Git que a coordenação.
        if request.work_item.is_some() && parent.spec.isolated && autonomy == Autonomy::ReadOnly {
            if request.isolated == Some(false) {
                return Err(ManagerError::Invalid("a revisão final do plano exige isolated=true".into()));
            }
            return submit(true);
        }
        // Um preset que não pede worktree roda na pasta do pai.
        let isolated = if request.review.is_some() { Some(false) } else { request.isolated.or(preset.filter(|p| !p.isolated).map(|_| false)) };
        match isolated {
            Some(isolated) => submit(isolated),
            None if autonomy == Autonomy::ReadOnly => submit(false),
            // Fora de um repositório git não há worktree; a subtarefa roda na própria pasta.
            None => match submit(true) {
                Err(ManagerError::Invalid(_)) => submit(false),
                other => other,
            },
        }
    }

    /// Os limites da árvore antes de `parent` invocar mais uma subtarefa (`delegate` e o pedido a um bot): níveis
    /// (`max_depth`), subtarefas criadas (`max_tree_tasks`). Quem chama segura
    /// `claims.lock(parent.root())` da conferência até a gravação.
    pub(super) fn check_tree_room(&self, parent: &Task) -> Result<()> {
        if self.awaiting_plan(parent) {
            return Err(ManagerError::Conflict("esta orquestração ainda não tem um plano aprovado: nenhuma subtarefa abre antes disso".into()));
        }
        if self.plan_paused(parent) { return Err(ManagerError::Conflict("plano pausado ou cancelado".into())); }
        let limits = self.limits();
        let tree = self.inner.store.tree(parent.root())?;
        if depth(&tree, parent) >= limits.max_depth {
            return Err(ManagerError::Invalid(format!(
                "limite de {} níveis de subtarefas atingido; faça este trabalho você mesmo",
                limits.max_depth
            )));
        }
        self.check_tree_tasks(tree.iter().filter(|t| t.parent_id.is_some()), "na árvore")?;
        Ok(())
    }

    /// A vaga de uma subtarefa é disputada na árvore dela; a de uma tarefa de terminal, no projeto.
    pub(super) fn slot_key(task: &Task) -> Uuid {
        match (&task.terminal, task.parent_id) {
            (Some(origin), None) => origin.project,
            _ => task.root(),
        }
    }

    /// Em que lugar da fila de subtarefas a tarefa está; `None` se ela tem (ou já vai ter) vaga.
    pub fn queue_position(&self, task: &Task) -> Option<usize> {
        self.inner.subtask_slots.position(Self::slot_key(task), task.id, self.plan_limits_of(task).max_active)
    }

    /// Enquanto a guarda vive, a tarefa espera outras e a vaga dela fica livre.
    pub(crate) fn pause_slot(&self, id: Uuid) -> Option<super::slots::Pause> {
        let task = self.get_task(id).ok()?;
        self.inner.subtask_slots.pause(Self::slot_key(&task), id)
    }

    /// `AV_MAX_TREE_TASKS` sobre as tarefas já criadas em `place`: contam só as da janela
    /// (`AV_TREE_TASKS_WINDOW_HOURS`, pelo `created_at`), então o limite volta a liberar com o tempo. O limite
    /// segura um laço de delegação; uma conversa ou sessão longa não fica sem delegar para sempre.
    pub(super) fn check_tree_tasks<'a>(&self, created: impl IntoIterator<Item = &'a Task>, place: &str) -> Result<()> {
        let limits = self.limits();
        let created = count_in_window(created, limits.tree_tasks_window_hours, chrono::Utc::now());
        let max = limits.max_tree_tasks;
        if created >= max {
            let (within, frees) = match limits.tree_tasks_window_hours {
                0 => (String::new(), String::new()),
                hours => (
                    format!(" nas últimas {hours} h"),
                    format!(
                        ", ou delegue mais tarde: as criadas há mais de {hours} h deixam de contar (`AV_TREE_TASKS_WINDOW_HOURS`)"
                    ),
                ),
            };
            return Err(ManagerError::Invalid(format!(
                "já foram criadas {created} subtarefas {place}{within} (limite {max}, `AV_MAX_TREE_TASKS`); faça o resto você mesmo{frees}"
            )));
        }
        Ok(())
    }

    /// O que se confere de novo quando a subtarefa sai da fila. Devolve a worktree, criada agora a partir do
    /// commit atual, com o aviso do que ela recebeu do projeto, ou o estado e o motivo com que ela termina sem abrir a CLI.
    pub(super) fn open_subtask(&self, task: &Task) -> std::result::Result<Option<super::tasks::NewWorktree>, (TaskStatus, String)> {
        let failed = |e: ManagerError| (TaskStatus::Failed, e.to_string());
        if let Some(target) = task.spec.review_of {
            let target = self.get_task(target).map_err(failed)?;
            self.check_review(&target, task.parent_id == Some(target.id)).map_err(failed)?;
        }
        if task.spec.isolated && task.worktree.is_none() {
            return self.create_worktree(task.id, &task.spec).map(Some)
                .map_err(|e| (TaskStatus::Failed, format!("não deu para criar a worktree: {e}")));
        }
        Ok(None)
    }

    /// Presets para os quais a tarefa pode delegar: todos, se ela for livre.
    pub fn delegable_presets(&self, task: &Task) -> Result<Vec<Preset>> {
        let presets = self.presets()?;
        Ok(match &task.spec.delegates_to {
            Some(allowed) => presets.into_iter().filter(|p| allowed.contains(&p.id)).collect(),
            None => presets,
        })
    }

    /// Quem só lê não delega (a subtarefa também só leria), nem a revisão (só devolve o parecer), nem quem já está no
    /// último nível.
    pub fn can_delegate(&self, task: &Task) -> bool {
        self.may_delegate(task) && !self.awaiting_plan(task)
    }

    /// [`Self::can_delegate`] sem a espera do plano (ADR 0076): é o que se confere de uma execução que ainda está sendo ligada
    /// ao item dela.
    pub(super) fn may_delegate(&self, task: &Task) -> bool {
        if task.spec.autonomy == Autonomy::ReadOnly || task.spec.review_of.is_some() {
            return false;
        }
        // Preset sem ninguém para quem delegar.
        if task.spec.delegates_to.as_ref().is_some_and(Vec::is_empty) {
            return false;
        }
        if task.parent_id.is_some() {
            let Ok(tree) = self.inner.store.tree(task.root()) else { return false };
            if depth(&tree, task) >= self.limits().max_depth {
                return false;
            }
        }
        true
    }

    /// A tarefa responde a quem a delegou: tem pai e não é revisão. A revisão (a automática, que ninguém
    /// lê como entrega, ou a pedida por `review`) só devolve o parecer, sem perguntar nem avisar. Ganha a
    /// orientação de subtarefa no prompt de sistema (`adapters::SUBTASK_GUIDE`).
    pub fn reports_to_parent(task: &Task) -> bool {
        task.parent_id.is_some() && task.spec.review_of.is_none()
    }

    /// Quem lê a resposta final é o usuário: a tarefa sem pai que não é revisão. Ganha a orientação de como perguntar a ele
    /// (`adapters::USER_GUIDE`), a menos que `AV_AGENT_QUESTIONS=0`.
    pub fn asks_user(task: &Task) -> bool {
        Self::speaks_to_user(task.parent_id, &task.spec)
    }

    pub(super) fn speaks_to_user(parent: Option<Uuid>, spec: &TaskSpec) -> bool {
        parent.is_none() && spec.review_of.is_none() && crate::adapters::agent_questions()
    }

    /// Quem responde a outra tarefa recebe `notify_parent` pelo MCP do daemon, quando a CLI tem o MCP.
    pub fn uses_parent_tools(task: &Task) -> bool {
        Self::reports_to_parent(task)
    }

    /// Vê e avisa as outras subtarefas de quem a delegou (`list_siblings`, `notify_sibling`, ADR 0094). A revisão não.
    pub fn uses_sibling_tools(task: &Task) -> bool {
        Self::reports_to_parent(task) && crate::adapters::sibling_notes()
    }

    /// Quem delegou espera o resultado e recebe os achados no meio (`report_finding`, ADR 0093): toda subtarefa, e a revisão
    /// que ele pediu. A automática não: ninguém a espera, e o veredito dela já volta sozinho.
    pub fn uses_findings(task: &Task) -> bool {
        task.parent_id.is_some() && task.spec.review_of != task.parent_id
    }

    /// A tarefa recebe a `update_plan` pelo MCP do daemon ([`crate::adapters::Adapter::uses_av_plan`]). A só leitura não: ela
    /// ligaria o MCP só por isso.
    pub fn uses_plan_tool(task: &Task) -> bool {
        crate::adapters::agent_plan() && task.spec.autonomy == Autonomy::Full && crate::adapters::of(task.spec.agent).uses_av_plan()
    }

    /// Quem revisa uma worktree (`TaskSpec::review_of`) ou começa numa com o trabalho de outros passos do workflow recebe a
    /// ferramenta `changes` pelo MCP do daemon.
    pub fn uses_review(task: &Task) -> bool {
        Self::reviewed_task(task).is_some()
    }

    /// A tarefa registra a ficha da revisão (`finish_review`): revisa a worktree de outra ou o passo de um workflow.
    pub fn uses_review_form(task: &Task) -> bool {
        task.spec.review_of.is_some() || task.meta.contains_key(super::workflows::META_REVIEW)
    }

    /// A tarefa cuja worktree a `changes` mostra: a revisada; num passo de workflow, a dona da worktree em que ele roda, ou
    /// ele mesmo, se a dele nasceu com o trabalho de outros passos (`manager/workflows/folders.rs`).
    pub fn reviewed_task(task: &Task) -> Option<Uuid> {
        let owner = || task.meta.get(super::workflows::META_WORKTREE).map(|owner| owner.parse().unwrap_or(task.id));
        task.spec.review_of.or_else(owner)
    }

    /// A tarefa recebe as ferramentas dos servidores MCP que ela guardou antes das conexões.
    pub fn uses_mcp_servers(task: &Task) -> bool {
        !task.spec.mcp_servers.is_empty()
    }

    /// A tarefa recebe as ferramentas dos plugins listados no preset.
    pub fn uses_plugin_tools(task: &Task) -> bool {
        !task.spec.plugin_tools.is_empty()
    }

    /// A tarefa recebe as ferramentas das conexões dela (decisão 0013).
    pub fn uses_connections(task: &Task) -> bool {
        task.spec.connections.as_ref().is_some_and(|c| !c.is_empty())
    }

    /// A tarefa recebe as skills dela pelo MCP do daemon.
    pub fn uses_skills(task: &Task) -> bool {
        task.spec.skills.as_ref().is_some_and(|s| !s.is_empty())
    }

    pub(super) fn orchestration_for(&self, task: &Task) -> Option<Orchestration> {
        let base = self.inner.orchestration.get()?;
        let delegate = self.can_delegate(task);
        if !Self::uses_review(task)
            && !Self::uses_review_form(task)
            // Só leitura não liga o MCP só pelo aviso: no Claude Code, o MCP tira a tarefa do modo `plan`
            // (`autonomia.md`), e a pergunta no fim do turno não precisa de ferramenta.
            && !(Self::uses_parent_tools(task) && task.spec.autonomy != Autonomy::ReadOnly)
            // As perguntas ao usuário, pela mesma regra do aviso ao pai.
            && !(Self::asks_user(task) && task.spec.autonomy != Autonomy::ReadOnly)
            // As esperas, também.
            && !(self.uses_watches(task) && task.spec.autonomy != Autonomy::ReadOnly)
            && !Self::uses_plan_tool(task)
            && !Self::uses_mcp_servers(task)
            && !Self::uses_plugin_tools(task)
            && !Self::uses_connections(task)
            && !Self::uses_skills(task)
            // A conversa do assistente (ADR 0039) só age pelas ferramentas dele.
            && !Self::uses_assistant_tools(task)
            // Os pedidos de um bot ao usuário (ADR 0109), pela mesma regra do aviso ao pai: o que só lê perderia os comandos de
            // leitura do modo `plan`, então só os recebe quando já tem o MCP por outro motivo.
            && !(Self::uses_approval_requests(task) && task.spec.autonomy != Autonomy::ReadOnly)
            // A orquestração que ainda não tem plano aprovado (ADR 0076) o propõe por ferramenta.
            && !self.uses_direct_tools(task)
            && !delegate
            && !self.work_tools_scope(task).is_ok_and(|scope| scope.is_some())
        {
            return None;
        }
        // Um token novo a cada turno: o anterior já foi apagado quando o turno dele acabou. Com o processo vivo
        // do Claude Code (ADR 0028), o token é o dele, fixado na `--mcp-config` da abertura.
        let token = self.live_token(task.id).unwrap_or_else(|| self.issue_task_token(task.id));
        Some(Orchestration { url: format!("{}/{}", base.url, task.id), token, delegate, ..base.clone() })
    }

    pub(super) fn issue_task_token(&self, id: Uuid) -> String {
        let token = crate::secret::random_token();
        self.inner.task_tokens.lock().unwrap().insert(id, token.clone());
        token
    }

    /// Só para os testes do daemon: o token que um turno aberto da tarefa `id` teria.
    #[doc(hidden)]
    pub fn issue_task_token_for_tests(&self, id: Uuid) -> String {
        self.issue_task_token(id)
    }

    /// O token confere com o da tarefa `id` no turno aberto agora, ou no processo vivo dela (ADR 0028), que
    /// também fala entre os turnos. Tarefa sem turno nem processo (terminada, ou sem orquestração) não tem
    /// token, e nada confere.
    pub fn task_token_matches(&self, id: Uuid, token: &str) -> bool {
        self.inner
            .task_tokens
            .lock()
            .unwrap()
            .get(&id)
            .is_some_and(|expected| crate::secret::constant_time_eq(expected, token))
    }

    /// O turno acabou: a CLI fechou, e o token dela deixa de valer. Só apaga se ainda for o token
    /// deste turno: um turno seguinte da mesma tarefa pode já ter aberto com outro.
    pub(super) fn drop_task_token(&self, id: Uuid, token: &str) {
        let mut tokens = self.inner.task_tokens.lock().unwrap();
        if tokens.get(&id).is_some_and(|current| current == token) {
            tokens.remove(&id);
        }
    }
}

/// Quantos níveis a tarefa está abaixo da raiz da árvore (a raiz é 0).
fn depth(tree: &[Task], task: &Task) -> u32 {
    let mut depth = 0;
    let mut parent = task.parent_id;
    while let Some(id) = parent {
        depth += 1;
        parent = tree.iter().find(|t| t.id == id).and_then(|t| t.parent_id);
        if depth as usize > tree.len() {
            break; // dados corrompidos: não gira para sempre
        }
    }
    depth
}

/// Tudo abaixo de `top` na árvore `tree` (já lida), em qualquer nível; as mais fundas primeiro.
pub(super) fn descendants_in(tree: &[Task], top: Uuid) -> Vec<Task> {
    let mut rest: Vec<&Task> = tree.iter().collect();
    let mut found: Vec<Task> = Vec::new();
    let mut frontier = vec![top];
    while !frontier.is_empty() {
        let (next, others): (Vec<&Task>, Vec<&Task>) =
            rest.into_iter().partition(|t| t.parent_id.is_some_and(|p| frontier.contains(&p)));
        rest = others;
        frontier = next.iter().map(|t| t.id).collect();
        found.extend(next.into_iter().cloned());
    }
    found.reverse();
    found
}

/// Quantas de `tasks` foram criadas nas últimas `hours` horas antes de `now`; com `0`, todas
/// (`AV_TREE_TASKS_WINDOW_HOURS`).
fn count_in_window<'a>(tasks: impl IntoIterator<Item = &'a Task>, hours: u32, now: chrono::DateTime<chrono::Utc>) -> usize {
    let since = (hours > 0).then(|| now - chrono::Duration::hours(i64::from(hours)));
    tasks.into_iter().filter(|t| since.is_none_or(|since| t.created_at > since)).count()
}

#[cfg(test)]
mod tests {
    use super::count_in_window;
    use crate::model::Task;

    fn created(hours_ago: i64, now: chrono::DateTime<chrono::Utc>) -> Task {
        let mut task: Task = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": std::env::temp_dir(), "status": "completed",
            "created_at": now, "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
        }))
        .unwrap();
        task.created_at = now - chrono::Duration::hours(hours_ago);
        task
    }

    #[test]
    fn so_conta_as_subtarefas_criadas_dentro_da_janela() {
        let now = chrono::Utc::now();
        let tasks = [created(1, now), created(23, now), created(25, now), created(24 * 9, now)];
        assert_eq!(count_in_window(&tasks, 24, now), 2);
        assert_eq!(count_in_window(&tasks, 48, now), 3);
        // Janela 0: todas contam, como antes.
        assert_eq!(count_in_window(&tasks, 0, now), 4);
    }

    #[tokio::test]
    async fn delegar_com_modelo_diferente_do_preset_nao_herda_esforco_do_modelo_antigo() {
        use std::collections::HashMap;
        let dir = tempfile::tempdir().unwrap();
        let cli = av_fake_cli::sh(&dir.path().join("claude"), "sleep 10");
        let mgr = crate::Manager::with_limits(
            crate::Store::in_memory().unwrap(),
            HashMap::from([(crate::AgentKind::ClaudeCode, cli)]),
            crate::manager::Limits { live_sessions: 0, ..Default::default() },
        )
        .unwrap();
        let preset_input: crate::model::PresetInput = serde_json::from_value(serde_json::json!({
            "name": "revisor-custom",
            "agent": "claude_code",
            "model": "sonnet",
            "effort": "high",
        }))
        .unwrap();
        let preset = mgr.create_preset(preset_input).unwrap();
        let parent: Task = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::new_v4(), "agent": "claude_code", "prompt": "p", "cwd": dir.path(), "status": "running",
            "created_at": chrono::Utc::now(), "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
        }))
        .unwrap();
        mgr.inner.store.save_task(&parent).unwrap();
        let (tx, _rx) = tokio::sync::oneshot::channel();
        mgr.inner.running.lock().unwrap().insert(parent.id, tx);

        let req = |prompt: &str, model: &str| crate::manager::Delegation {
            preset: Some(preset.name.clone()),
            agent: None,
            prompt: prompt.into(),
            role: None,
            model: Some(model.into()),
            effort: None,
            autonomy: None,
            isolated: Some(false),
            work_item: None,
            review: None,
        };

        // Trocar o modelo do preset não pode herdar o esforço do modelo antigo.
        let child = mgr.delegate(parent.id, req("revise", "haiku")).unwrap();
        assert_eq!((child.spec.model.as_deref(), child.spec.effort.as_deref()), (Some("haiku"), None));

        // Modelo só com espaços cai no modelo e no esforço do preset.
        let child2 = mgr.delegate(parent.id, req("revise 2", "  ")).unwrap();
        assert_eq!((child2.spec.model.as_deref(), child2.spec.effort.as_deref()), (Some("sonnet"), Some("high")));
        mgr.inner.running.lock().unwrap().remove(&parent.id);
    }
}
