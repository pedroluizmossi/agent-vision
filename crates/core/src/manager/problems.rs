//! O que não está bem agora ([`Manager::problems`], ADR 0110): junta os fatos e aplica as regras de [`crate::problems`].
//!
//! - **Uma conferência vale para todos.** `agent_version` e `agent_login` anotam aqui o que acharam, seja qual for a tela que
//!   pediu; ler os problemas sem `check` usa a última e não abre processo.
//! - Os fatos do daemon chegam por [`Host`], ligada na subida ([`Manager::set_problem_host`]). Sem ela, valem só os daqui.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};

use chrono::{DateTime, Utc};

use crate::LastCheck;
use crate::model::{AgentKind, Task, TaskStatus};
use crate::problems::{self, Facts, Host, HostFacts, Problem, ProblemReport};
use crate::shell::Shell;

use super::{Manager, Result, blocking_op};

/// As tarefas que falharam que entram na lista: as mais recentes.
const MAX_FAILED: usize = 20;

/// O que a última conferência de uma CLI achou.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct CliCheck {
    pub(super) broken: bool,
    pub(super) logged_out: bool,
}

#[derive(Default)]
pub(super) struct State {
    host: OnceLock<Arc<dyn Host>>,
    clis: Mutex<HashMap<AgentKind, CliCheck>>,
    checked: LastCheck<DateTime<Utc>>,
}

impl Manager {
    /// Liga quem conta os fatos do daemon.
    pub fn set_problem_host(&self, host: Arc<dyn Host>) {
        let _ = self.inner.problems.host.set(host);
    }

    /// Os problemas de agora. `check`: confere antes o que abre processos (versão e login das CLIs e dos serviços); quem
    /// pede ao mesmo tempo divide a conferência. Sem ele, vale o que a última achou.
    pub async fn problems(&self, check: bool) -> Result<ProblemReport> {
        let state = &self.inner.problems;
        let host = async {
            match state.host.get() {
                Some(host) => host.facts(self, check).await,
                None => HostFacts::default(),
            }
        };
        let clis = async {
            if check {
                state.checked.run(|| self.check_clis()).await;
            }
        };
        let (host, ()) = tokio::join!(host, clis);
        let mgr = self.clone();
        let problems = blocking_op(move || Ok(problems::find(&mgr.problem_facts(host)?))).await?;
        Ok(ProblemReport { problems, checked_at: state.checked.last() })
    }

    async fn check_clis(&self) -> DateTime<Utc> {
        let mut checks = tokio::task::JoinSet::new();
        for agent in self.agents().into_iter().filter(|agent| agent.available) {
            let mgr = self.clone();
            checks.spawn(async move {
                // O resultado fica em `note_cli`; o erro de uma não impede as outras.
                let _ = tokio::join!(mgr.agent_version(agent.kind, true), mgr.agent_login(agent.kind));
            });
        }
        checks.join_all().await;
        Utc::now()
    }

    /// Anota o que uma conferência achou.
    pub(super) fn note_cli(&self, kind: AgentKind, note: impl FnOnce(&mut CliCheck)) {
        note(self.inner.problems.clis.lock().unwrap().entry(kind).or_default());
    }

    fn problem_facts(&self, host: HostFacts) -> Result<Facts> {
        let clis = self.inner.problems.clis.lock().unwrap().clone();
        let found = |pick: fn(&CliCheck) -> bool| AgentKind::ALL.into_iter().filter(|kind| clis.get(kind).is_some_and(pick)).collect::<Vec<_>>();
        Ok(Facts {
            agents: self.agents(),
            broken: found(|cli| cli.broken),
            logged_out: found(|cli| cli.logged_out).into_iter().map(|kind| (kind, self.login_command(kind, None))).collect(),
            bus_lagged: self.inner.bus_lagged.load(Ordering::Relaxed),
            unknown_lines: self.formats().iter().map(|format| format.unknown_lines).sum(),
            failed: self.failed_tasks()?,
            host,
        })
    }

    /// As tarefas que falharam e ninguém reenviou, como o Início as conta. A que parou no limite do plano e vai continuar sozinha não pede nada.
    fn failed_tasks(&self) -> Result<Vec<Problem>> {
        let recent = self.inner.store.dashboard_tasks()?;
        let ids = recent.iter().filter(|task| task.status == TaskStatus::Failed).take(MAX_FAILED).map(|task| task.id);
        // Apagada entre as duas leituras: fica de fora.
        let tasks = ids.filter_map(|id| self.get_task(id).ok()).filter(|task| task.limit_resume.is_none());
        Ok(tasks.filter_map(|task| self.task_problem(&task)).collect())
    }

    /// Por que a tarefa falhou e o que resolve; `None` se ela não falhou.
    pub fn task_problem(&self, task: &Task) -> Option<Problem> {
        problems::of_task(task, || self.login_command(task.spec.agent, task.spec.account.as_deref()))
    }

    /// O comando que entra na conta (a principal, sem uma), no shell do daemon.
    fn login_command(&self, agent: AgentKind, account: Option<&str>) -> String {
        let home: Option<PathBuf> = match (agent, account) {
            (AgentKind::ClaudeCode, Some(account)) => self.claude_home_for(account),
            (AgentKind::ClaudeCode, None) => self.homes().and_then(|homes| homes.claude.into_iter().next()),
            _ => None,
        };
        problems::login_command(agent, home.as_deref(), Shell::current().kind)
    }
}
