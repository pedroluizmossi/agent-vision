//! Delegação entre agents: árvore de subtarefas e orquestração.

use uuid::Uuid;

use crate::adapters::Orchestration;
use crate::model::{AgentKind, Autonomy, Preset, Task, TaskSpec};

use super::{Delegation, Manager, ManagerError, Result};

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
        let autonomy = request
            .autonomy
            .or(preset.map(|p| p.autonomy))
            .unwrap_or(parent.spec.autonomy)
            .min(parent.spec.autonomy);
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
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            code_index: false,
            // Subtarefa do Claude Code de um pai do Claude Code: na mesma conta.
            account: parent.spec.account.clone().filter(|_| agent == AgentKind::ClaudeCode && parent.spec.agent == AgentKind::ClaudeCode),
        };
        // Um preset que não pede worktree roda na pasta do pai.
        let isolated = request.isolated.or(preset.filter(|p| !p.isolated).map(|_| false));
        match isolated {
            Some(isolated) => self.submit_inner(spec(isolated), None, Some(&parent), None),
            None if autonomy == Autonomy::ReadOnly => self.submit_inner(spec(false), None, Some(&parent), None),
            // Fora de um repositório git não há worktree; a subtarefa roda na própria pasta.
            None => match self.submit_inner(spec(true), None, Some(&parent), None) {
                Err(ManagerError::Invalid(_)) => self.submit_inner(spec(false), None, Some(&parent), None),
                other => other,
            },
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

    /// As ferramentas do code-index chegam pelo mesmo MCP do daemon, também a quem só lê. O Oh My
    /// Pi fica de fora: a extensão dele só conhece as ferramentas de orquestração.
    pub fn uses_code_index(task: &Task) -> bool {
        task.spec.code_index && task.spec.agent != AgentKind::Omp
    }

    pub(super) fn orchestration_for(&self, task: &Task) -> Option<Orchestration> {
        let base = self.inner.orchestration.get()?;
        if !Self::uses_code_index(task) && !self.can_delegate(task) {
            return None;
        }
        Some(Orchestration { url: format!("{}/{}", base.url, task.id), ..base.clone() })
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
