//! Continuar sozinho a conversa que parou no limite do plano, quando ele renova (ADR 0106).
//!
//! - **Desligado por padrão** ([`super::agent_helpers`]): gasta do plano sem ninguém pedir na hora.
//! - **Só com a hora conhecida.** O limite recusado precisa dizer quando renova; um "tente mais tarde" sem hora, ou uma recusa por
//!   excesso de pedidos, não agenda nada.
//! - **Na mesma sessão**, com uma mensagem do daemon ([`LIMIT_MESSAGE`]). O reenvio automático (`auto_retry`) abre outra tarefa, e
//!   quem ainda tem tentativas dele segue por lá.
//! - **Só a tarefa do usuário**: a subtarefa que falha vai a quem a delegou, e o passo de workflow tem a tentativa dele.
//! - **Até [`MAX_RESUMES`] seguidas** sem uma mensagem do usuário, espalhadas por até [`SPREAD`] segundos para as conversas da mesma
//!   conta não voltarem todas juntas.
//! - **O agendamento mora na tarefa** ([`crate::model::Task::limit_resume`]) e sobrevive ao reinício. Qualquer turno novo, reenvio,
//!   conclusão ou cancelamento o tira.

use std::time::Duration;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::{Manager, ManagerError, MessageOptions, Result};
use crate::model::{AgentLimits, BusMessage, FailureKind, LimitResume, LimitStatus, Task, TaskStatus};

/// O pedido que o daemon manda no lugar do usuário.
pub const LIMIT_MESSAGE: &str = "[agent-vision] O limite de uso do plano renovou. Continue de onde parou.";
const MAX_RESUMES: u32 = 3;
/// Folga mínima depois da renovação, em segundos: a hora que a CLI informa é aproximada.
const MARGIN: i64 = 30;
const SPREAD: i64 = 240;
const TICK: Duration = Duration::from_secs(15);

/// Quando o que recusou renova: a última das janelas esgotadas. `None` se alguma delas não diz a hora.
fn resets_at(limits: &AgentLimits, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let rejected = limits.limits.iter().filter(|l| l.status == LimitStatus::Rejected && l.resets_at.is_none_or(|at| at > now));
    rejected.map(|l| l.resets_at).collect::<Option<Vec<_>>>()?.into_iter().max()
}

/// O mesmo atraso sempre para a mesma tarefa, e diferente entre elas.
fn spread(id: Uuid) -> chrono::Duration {
    chrono::Duration::seconds(MARGIN + (id.as_u128() % SPREAD as u128) as i64)
}

impl Manager {
    fn limit_reset(&self, task: &Task, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let account = task.spec.account.clone().or_else(|| self.default_account(task.spec.agent));
        let limits = self.inner.usage_limits.lock().unwrap().get(&(task.spec.agent, account)).cloned()?;
        resets_at(&limits, now)
    }

    /// O turno falhou: agenda a volta em `task`, que quem chama grava. `retries`: a tarefa ainda sai de novo sozinha.
    pub(super) fn plan_limit_resume(&self, task: &mut Task, retries: bool) {
        let fits = task.failure == Some(FailureKind::RateLimit)
            && !retries
            && task.session_id.is_some()
            && task.parent_id.is_none()
            && !task.meta.contains_key(super::workflows::META_RUN)
            && task.marks.limit_resumes < MAX_RESUMES;
        if fits && self.agent_helpers().resume_on_limit {
            let now = Utc::now();
            task.limit_resume = self.limit_reset(task, now).map(|at| LimitResume { at: at + spread(task.id), attempt: task.marks.limit_resumes + 1, max: MAX_RESUMES });
        }
    }

    fn change_limit_resume(&self, id: Uuid, to: Option<LimitResume>) -> Result<Task> {
        let updated = self.inner.store.update_task(id, |task| std::mem::replace(&mut task.limit_resume, to.clone()) != to)?;
        let (task, changed) = updated.ok_or(ManagerError::NotFound(id))?;
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }

    /// O usuário não quer que ela continue sozinha.
    pub fn cancel_limit_resume(&self, id: Uuid) -> Result<Task> {
        let _claim = self.inner.claims.lock(id);
        self.change_limit_resume(id, None)
    }

    /// A opção foi desligada: nada do que estava agendado volta.
    pub(super) fn cancel_limit_resumes(&self) {
        for task in self.inner.store.tasks_with_limit_resume().unwrap_or_default() {
            if let Err(e) = self.cancel_limit_resume(task.id) {
                tracing::warn!(task = %task.id, "a volta depois do limite não foi cancelada: {e}");
            }
        }
    }

    /// Continua as que venceram até `now`. Devolve quantas.
    pub fn resume_limited(&self, now: DateTime<Utc>) -> usize {
        let due = self.inner.store.tasks_with_limit_resume().unwrap_or_default();
        due.into_iter().filter(|task| task.limit_resume.as_ref().is_some_and(|r| r.at <= now)).filter(|task| self.resume_one(task.id, now)).count()
    }

    fn resume_one(&self, id: Uuid, now: DateTime<Utc>) -> bool {
        let from_user = {
            let _claim = self.inner.claims.lock(id);
            let Ok(task) = self.get_task(id) else { return false };
            // Pode ter mudado desde a leitura da lista.
            let Some(resume) = task.limit_resume.clone().filter(|r| r.at <= now) else { return false };
            if task.status != TaskStatus::Failed || task.closed_at.is_some() || !self.agent_helpers().resume_on_limit {
                let _ = self.change_limit_resume(id, None);
                return false;
            }
            // O plano voltou a encher por outro caminho: espera a renovação seguinte, sem gastar uma tentativa.
            if let Some(at) = self.limit_reset(&task, now) {
                let _ = self.change_limit_resume(id, Some(LimitResume { at: at + spread(id), ..resume }));
                return false;
            }
            task.asked_by_user
        };
        // Continua o mesmo pedido, de quem ele for.
        match self.send_message_with(id, LIMIT_MESSAGE.to_owned(), MessageOptions { from_user, ..Default::default() }) {
            Ok(_) => true,
            // O usuário chegou antes: o turno dele já tirou o agendamento.
            Err(ManagerError::Busy(_)) => false,
            Err(e) => {
                tracing::warn!(task = %id, "não deu para continuar depois do limite: {e}");
                let _ = self.change_limit_resume(id, None);
                false
            }
        }
    }

    /// O relógio das voltas. Lê a hora do sistema a cada volta: uma suspensão não atrasa a retomada.
    pub async fn run_limit_resumes(self) {
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if self.stopping() {
                return;
            }
            let mgr = self.clone();
            match tokio::task::spawn_blocking(move || mgr.resume_limited(Utc::now())).await {
                Ok(0) => {}
                Ok(n) => tracing::info!("{n} conversa(s) continuaram depois de o limite do plano renovar"),
                Err(e) => tracing::warn!("a volta depois do limite parou: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AgentKind, UsageLimit};

    #[test]
    fn a_hora_e_a_da_ultima_janela_esgotada_e_sem_hora_nao_ha_volta() {
        let now = Utc::now();
        let hours = |h: i64| Some(now + chrono::Duration::hours(h));
        let limit = |status, resets_at| UsageLimit { window: "w".into(), used_percent: None, resets_at, status };
        let read = |limits: Vec<UsageLimit>| resets_at(&AgentLimits { agent: AgentKind::ClaudeCode, account: None, limits, plan: None, updated_at: now }, now);
        use LimitStatus::{Allowed, Rejected};
        assert_eq!(read(vec![limit(Rejected, hours(2)), limit(Rejected, hours(5)), limit(Allowed, hours(90))]), hours(5));
        assert_eq!(read(vec![limit(Rejected, hours(2)), limit(Rejected, None)]), None);
        assert_eq!(read(vec![limit(Rejected, hours(-1)), limit(Allowed, hours(3))]), None, "a que já renovou não segura");
    }

    #[test]
    fn as_voltas_se_espalham_com_uma_folga() {
        let at: Vec<i64> = (0..50).map(|_| spread(Uuid::new_v4()).num_seconds()).collect();
        assert!(at.iter().all(|s| (MARGIN..MARGIN + SPREAD).contains(s)) && at.iter().any(|s| *s != at[0]));
    }
}
