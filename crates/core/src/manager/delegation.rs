//! Delegação entre agents: árvore de subtarefas e orquestração.

use uuid::Uuid;

use crate::adapters::Orchestration;
use crate::model::{AgentKind, Autonomy, Preset, Task, TaskSpec};

use super::{Delegation, Manager, ManagerError, Result, SubmitOptions};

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
        let _ = self.inner.orchestration.set(Orchestration {
            url: url.trim_end_matches('/').to_owned(),
            omp_extension: written.is_ok().then_some(path),
            token: String::new(),
            delegate: false,
        });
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
        let mut rest = self.inner.store.tree(task.root())?;
        let mut found: Vec<Task> = Vec::new();
        let mut frontier = vec![task.id];
        while !frontier.is_empty() {
            let (next, others): (Vec<Task>, Vec<Task>) =
                rest.into_iter().partition(|t| t.parent_id.is_some_and(|p| frontier.contains(&p)));
            rest = others;
            frontier = next.iter().map(|t| t.id).collect();
            found.extend(next);
        }
        found.reverse();
        Ok(found)
    }

    /// Cria uma subtarefa em nome de `parent`, que precisa estar rodando. Aplica os [`Limits`].
    pub fn delegate(&self, parent: Uuid, request: Delegation) -> Result<Task> {
        let parent = self.get_task(parent)?;
        if !self.inner.running.lock().unwrap().contains_key(&parent.id) {
            return Err(ManagerError::Invalid("só uma tarefa em execução pode delegar".into()));
        }
        let limits = self.inner.limits;
        // Uma delegação por árvore de cada vez, da contagem até a subtarefa estar gravada: chamadas
        // de ferramenta em paralelo do mesmo agent não furam `max_active`.
        let _claim = self.inner.claims.lock(parent.root());
        let tree = self.inner.store.tree(parent.root())?;
        if depth(&tree, &parent) >= limits.max_depth {
            return Err(ManagerError::Invalid(format!(
                "limite de {} níveis de subtarefas atingido; faça este trabalho você mesmo",
                limits.max_depth
            )));
        }
        let active = tree.iter().filter(|t| t.parent_id.is_some() && !t.status.is_terminal()).count();
        if active >= limits.max_active {
            return Err(ManagerError::Invalid(format!(
                "já há {active} subtarefas rodando (limite {}); espere alguma terminar",
                limits.max_active
            )));
        }
        let spent: f64 = tree.iter().map(Task::consumed_usd).sum();
        if let Some(max) = limits.max_cost.filter(|max| spent >= *max) {
            return Err(ManagerError::Invalid(format!(
                "a árvore já gastou US$ {spent:.2} (limite US$ {max:.2}); não dá para delegar mais"
            )));
        }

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
            return Err(ManagerError::Invalid(format!(
                "a CLI do {} (`{}`) não está instalada; escolha outro preset ou agent em `list_agents`",
                agent.label(),
                agent.binary()
            )));
        }
        if request.review.is_some() && request.work_item.is_some() {
            return Err(ManagerError::Invalid("uma revisão não responde por um item planejado: use `review` ou `work_item`".into()));
        }
        let autonomy = request
            .autonomy
            .or(preset.map(|p| p.autonomy))
            .unwrap_or(parent.spec.autonomy)
            .min(parent.spec.autonomy);
        // Revisão: só leitura, na worktree da subtarefa revisada (`submit_inner_with` confere e aplica).
        let autonomy = if request.review.is_some() { Autonomy::ReadOnly } else { autonomy };
        let spec = |isolated| TaskSpec {
            agent,
            prompt: request.prompt.clone(),
            // A subtarefa vê o que o pai vê, inclusive quando ele próprio está numa worktree.
            cwd: parent.run_dir().to_owned(),
            role: request.role.clone(),
            model: request.model.clone().or_else(|| preset.and_then(|p| p.model.clone())),
            effort: request.effort.clone().or_else(|| preset.and_then(|p| p.effort.clone())),
            autonomy,
            isolated,
            // A subtarefa trabalha no mesmo item que o pai.
            source: parent.spec.source.clone(),
            // `submit_inner` copia do preset a função, as instruções e os limites.
            preset_id: preset.map(|p| p.id),
            instructions: None,
            delegates_to: None,
            max_cost_usd: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            review_of: request.review,
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            code_index: false,
            ai_memory: false,
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: None,
            skills: None,
            // Subtarefa do Claude Code de um pai do Claude Code: na mesma conta.
            account: parent.spec.account.clone().filter(|_| agent == AgentKind::ClaudeCode && parent.spec.agent == AgentKind::ClaudeCode),
        };
        // Uma tarefa planejada: a subtarefa responde por ela (`bind_work_execution` confere a coordenação).
        let submit = |isolated| self.submit_inner_with(spec(isolated), None, Some(&parent), None,
            SubmitOptions { work_id: request.work_item, ..SubmitOptions::default() });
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

    /// `parent` quer ser acordado quando a subtarefa `child` terminar ([`Manager::deliver_notices`]).
    pub fn request_notice(&self, parent: Uuid, child: Uuid) -> Result<()> {
        Ok(self.inner.store.add_notice(parent, child)?)
    }

    /// O pai já leu o fim destas subtarefas (com `wait` ou `result`): não precisa mais do aviso.
    pub fn notices_seen(&self, children: &[Uuid]) -> Result<()> {
        Ok(self.inner.store.drop_notices(children)?)
    }

    /// Aviso em vez de espera: se `parent` está parado depois de um turno concluído e todas as
    /// subtarefas de que ele pediu aviso terminaram, abre um turno novo nele com o resultado delas.
    ///
    /// Chamado no fim de cada turno, pelo lado da subtarefa (ela terminou) e pelo lado do pai (ele
    /// parou, e alguma pode ter terminado enquanto ele ainda rodava). Um pai cancelado ou com falha
    /// não é acordado; os pedidos ficam para o fim do próximo turno que ele concluir.
    pub(super) fn deliver_notices(&self, parent: Uuid) {
        if self.stopping() {
            return;
        }
        let Ok(task) = self.get_task(parent) else { return };
        if task.status != crate::model::TaskStatus::Completed || self.inner.running.lock().unwrap().contains_key(&parent) {
            return;
        }
        let done = match self.inner.store.take_ready_notices(parent) {
            Ok(done) => done,
            Err(e) => {
                tracing::warn!(task = %parent, "não deu para ler os avisos das subtarefas: {e:#}");
                return;
            }
        };
        if done.is_empty() {
            return;
        }
        match self.send_message(parent, notice_text(&done)) {
            Ok(_) => tracing::info!(task = %parent, "{} subtarefa(s) terminaram: a tarefa foi acordada com o resultado", done.len()),
            // Outro pedido abriu um turno no pai nesse meio tempo: o aviso sai no fim dele.
            Err(ManagerError::Busy(_)) => {
                for child in &done {
                    if let Err(e) = self.inner.store.add_notice(parent, child.id) {
                        tracing::warn!(task = %parent, "não deu para guardar o aviso de {}: {e:#}", child.id);
                    }
                }
            }
            Err(e) => tracing::warn!(task = %parent, "o aviso das subtarefas não foi entregue: {e}"),
        }
    }

    /// Presets para os quais a tarefa pode delegar: todos, se ela for livre.
    pub fn delegable_presets(&self, task: &Task) -> Result<Vec<Preset>> {
        let presets = self.presets()?;
        Ok(match &task.spec.delegates_to {
            Some(allowed) => presets.into_iter().filter(|p| allowed.contains(&p.id)).collect(),
            None => presets,
        })
    }

    /// Quem só lê não delega (a subtarefa também só leria), nem quem já está no último nível.
    pub fn can_delegate(&self, task: &Task) -> bool {
        if task.spec.autonomy == Autonomy::ReadOnly {
            return false;
        }
        // Preset sem ninguém para quem delegar.
        if task.spec.delegates_to.as_ref().is_some_and(Vec::is_empty) {
            return false;
        }
        if task.parent_id.is_some() {
            let Ok(tree) = self.inner.store.tree(task.root()) else { return false };
            if depth(&tree, task) >= self.inner.limits.max_depth {
                return false;
            }
        }
        true
    }

    /// Se a CLI da tarefa alcança as ferramentas de fora do daemon (code-index, ai-memory, conexões,
    /// skills, plugins). Claude Code e Codex pelo MCP; o Oh My Pi pela extensão (`av_tools`/`av_call`),
    /// menos na tarefa só leitura, que roda sem extensões.
    fn reaches_tools(task: &Task) -> bool {
        task.spec.agent != AgentKind::Omp || task.spec.autonomy != Autonomy::ReadOnly
    }

    /// Quem revisa uma worktree (`TaskSpec::review_of`) recebe a ferramenta `changes` pelo MCP do daemon.
    pub fn uses_review(task: &Task) -> bool {
        task.spec.review_of.is_some() && Self::reaches_tools(task)
    }

    /// As ferramentas do code-index chegam pelo mesmo MCP do daemon, também a quem só lê.
    pub fn uses_code_index(task: &Task) -> bool {
        task.spec.code_index && Self::reaches_tools(task)
    }

    /// As ferramentas do ai-memory chegam pelo mesmo MCP do daemon, como as do code-index.
    pub fn uses_ai_memory(task: &Task) -> bool {
        task.spec.ai_memory && Self::reaches_tools(task)
    }

    /// A tarefa recebe as ferramentas dos servidores MCP que ela guardou antes das conexões.
    pub fn uses_mcp_servers(task: &Task) -> bool {
        !task.spec.mcp_servers.is_empty() && Self::reaches_tools(task)
    }

    /// A tarefa recebe as ferramentas dos plugins listados no preset.
    pub fn uses_plugin_tools(task: &Task) -> bool {
        !task.spec.plugin_tools.is_empty() && Self::reaches_tools(task)
    }

    /// A tarefa recebe as ferramentas das conexões dela (decisão 0013).
    pub fn uses_connections(task: &Task) -> bool {
        task.spec.connections.as_ref().is_some_and(|c| !c.is_empty()) && Self::reaches_tools(task)
    }

    /// A tarefa recebe as skills dela pelo MCP do daemon.
    pub fn uses_skills(task: &Task) -> bool {
        task.spec.skills.as_ref().is_some_and(|s| !s.is_empty()) && Self::reaches_tools(task)
    }

    pub(super) fn orchestration_for(&self, task: &Task) -> Option<Orchestration> {
        let base = self.inner.orchestration.get()?;
        let delegate = self.can_delegate(task);
        if !Self::uses_code_index(task)
            && !Self::uses_review(task)
            && !Self::uses_ai_memory(task)
            && !Self::uses_mcp_servers(task)
            && !Self::uses_plugin_tools(task)
            && !Self::uses_connections(task)
            && !Self::uses_skills(task)
            && !delegate
            && !self.work_tools_scope(task).is_ok_and(|scope| scope.is_some())
        {
            return None;
        }
        // Um token novo a cada turno: o anterior já foi apagado quando o turno dele acabou.
        let token = self.issue_task_token(task.id);
        Some(Orchestration { url: format!("{}/{}", base.url, task.id), token, delegate, ..base.clone() })
    }

    fn issue_task_token(&self, id: Uuid) -> String {
        let token = crate::secret::random_token();
        self.inner.task_tokens.lock().unwrap().insert(id, token.clone());
        token
    }

    /// Só para os testes do daemon: o token que um turno aberto da tarefa `id` teria.
    #[doc(hidden)]
    pub fn issue_task_token_for_tests(&self, id: Uuid) -> String {
        self.issue_task_token(id)
    }

    /// O token confere com o da tarefa `id` no turno aberto agora. Tarefa sem turno aberto (terminada,
    /// ou sem orquestração) não tem token, e nada confere.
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

/// Caracteres do resumo de cada subtarefa no aviso; o texto inteiro sai pela ferramenta `result`.
const NOTICE_SUMMARY: usize = 1_500;

/// A mensagem que acorda o pai. Diz logo que não é o usuário falando: chega como o prompt do turno.
fn notice_text(done: &[Task]) -> String {
    let mut out = String::from(
        "[Aviso do agent-vision, não é uma mensagem do usuário] As subtarefas de que você pediu aviso terminaram:\n",
    );
    for task in done {
        let id = task.id.simple().to_string();
        let who = task.spec.role.clone().unwrap_or_else(|| task.spec.agent.as_str().to_owned());
        out.push_str(&format!("\n- {} ({who}): {}", &id[..8], task.status.as_str()));
        if let Some(wt) = task.worktree.as_ref().filter(|w| w.state == crate::model::WorktreeState::Active) {
            out.push_str(&format!(", worktree na branch {}", wt.branch));
        }
        if let Some(summary) = task.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let cut: String = summary.chars().take(NOTICE_SUMMARY).collect();
            let more = if cut.len() < summary.len() { "…" } else { "" };
            out.push_str(&format!("\n  {}{more}", cut.replace('\n', "\n  ")));
        }
    }
    out.push_str(
        "\n\nUse `result` para ler a resposta completa e o diff de cada uma e `merge` para trazer o trabalho \
         das isoladas. Continue de onde parou.",
    );
    out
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
