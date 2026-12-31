//! Continuar sozinho a conversa que parou no limite do plano, quando ele renova (ADR 0106).
//!
//! - **Desligado por padrão** ([`super::agent_helpers`]): gasta do plano sem ninguém pedir na hora.
//! - **Só com a hora conhecida.** O limite recusado precisa dizer quando renova; um "tente mais tarde" sem hora, ou uma recusa por
//!   excesso de pedidos, não agenda nada.
//! - **Na mesma sessão**, com uma mensagem do daemon ([`LIMIT_MESSAGE`]). O reenvio automático (`auto_retry`) abre outra tarefa, e
//!   quem ainda tem tentativas dele segue por lá.
//! - **Só as janelas que valem para a tarefa**: a semanal de outro modelo, esgotada por outra conversa, não a adia ([`applies`]).
//! - **Só a tarefa do usuário**: a que falha depois de delegada (por outra tarefa ou por um terminal) vai a quem a delegou, e o passo
//!   de workflow tem a tentativa dele.
//! - **Até [`MAX_RESUMES`] seguidas** sem uma mensagem do usuário, espalhadas por até [`SPREAD`] segundos para as conversas da mesma
//!   conta não voltarem todas juntas.
//! - **O agendamento mora na tarefa** ([`crate::model::Task::limit_resume`]) e sobrevive ao reinício. Qualquer turno novo, reenvio,
//!   conclusão, volta a uma mensagem anterior ou cancelamento o tira. A volta confere e envia sob a mesma trava do cancelamento.

use std::time::Duration;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::chat::TurnOrigin;
use super::{Manager, ManagerError, MessageOptions, Result};
use crate::model::{BusMessage, FailureKind, LimitResume, LimitStatus, Task, TaskStatus, UsageLimit};

/// O pedido que o daemon manda no lugar do usuário.
pub const LIMIT_MESSAGE: &str = "[agent-vision] O limite de uso do plano renovou. Continue de onde parou.";
const MAX_RESUMES: u32 = 3;
/// Folga mínima depois da renovação, em segundos: a hora que a CLI informa é aproximada.
const MARGIN: i64 = 30;
const SPREAD: i64 = 240;
const TICK: Duration = Duration::from_secs(15);
/// As palavras que, no nome de uma janela, dizem a que modelos ela vale (`seven_day_opus`, `Claude and GPT models · weekly`).
const FAMILIES: [&str; 7] = ["opus", "sonnet", "haiku", "fable", "gemini", "claude", "gpt"];

/// A janela vale para o modelo? Sem saber o modelo, ou numa janela da conta inteira, sim.
fn applies(window: &str, model: Option<&str>) -> bool {
    let Some(model) = model.map(str::to_lowercase) else { return true };
    let window = window.to_lowercase();
    let mut named = FAMILIES.iter().filter(|family| window.contains(**family)).peekable();
    named.peek().is_none() || named.any(|family| model.contains(family))
}

/// Quando o que recusou renova: a última das janelas esgotadas. `None` se alguma delas não diz a hora.
fn resets_at<'a>(limits: impl IntoIterator<Item = &'a UsageLimit>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let rejected = limits.into_iter().filter(|l| l.status == LimitStatus::Rejected && l.resets_at.is_none_or(|at| at > now));
    rejected.map(|l| l.resets_at).collect::<Option<Vec<_>>>()?.into_iter().max()
}

/// O mesmo atraso sempre para a mesma tarefa, e diferente entre elas.
fn spread(id: Uuid) -> chrono::Duration {
    chrono::Duration::seconds(MARGIN + (id.as_u128() % SPREAD as u128) as i64)
}

impl Manager {
    /// `rejected`: as janelas que o turno viu recusadas, que valem seja qual for o nome.
    fn limit_reset(&self, task: &Task, rejected: &[UsageLimit], now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let account = task.spec.account.clone().or_else(|| self.default_account(task.spec.agent));
        let limits = self.inner.usage_limits.lock().unwrap().get(&(task.spec.agent, account)).cloned()?;
        let model = task.model_used.as_deref().or(task.spec.model.as_deref());
        let mine = |l: &&UsageLimit| applies(&l.window, model) || rejected.iter().any(|r| r.window == l.window);
        resets_at(limits.limits.iter().filter(mine), now)
    }

    /// O turno falhou: agenda a volta em `task`, que quem chama grava. `retries`: a tarefa ainda sai de novo sozinha.
    pub(super) fn plan_limit_resume(&self, task: &mut Task, retries: bool, rejected: &[UsageLimit]) {
        let fits = task.failure == Some(FailureKind::RateLimit)
            && !retries
            && task.session_id.is_some()
            && task.parent_id.is_none()
            && task.terminal.is_none()
            && !task.meta.contains_key(super::workflows::META_RUN)
            && task.marks.limit_resumes < MAX_RESUMES;
        if fits && self.agent_helpers().resume_on_limit {
            let now = Utc::now();
            task.limit_resume = self.limit_reset(task, rejected, now).map(|at| LimitResume { at: at + spread(task.id), attempt: task.marks.limit_resumes + 1, max: MAX_RESUMES });
        }
    }

    /// O mesmo depois de a CLI dizer os limites por um comando, com o turno `turns` já gravado.
    pub(super) fn plan_limit_resume_late(&self, id: Uuid, turns: u32) {
        let _claim = self.inner.claims.lock(id);
        let Ok(mut task) = self.get_task(id) else { return };
        if task.status != TaskStatus::Failed || task.turns != turns || task.closed_at.is_some() {
            return;
        }
        self.plan_limit_resume(&mut task, false, &[]);
        if task.limit_resume.is_some()
            && let Err(e) = self.change_limit_resume(id, task.limit_resume)
        {
            tracing::warn!(task = %id, "a volta depois do limite não foi marcada: {e}");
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
        // Até o fim: um cancelamento ou chega antes, e nada é enviado, ou encontra a conversa já rodando.
        let _claim = self.inner.claims.lock(id);
        let Ok(task) = self.get_task(id) else { return false };
        // Pode ter mudado desde a leitura da lista.
        let Some(resume) = task.limit_resume.clone().filter(|r| r.at <= now) else { return false };
        if task.status != TaskStatus::Failed || task.closed_at.is_some() || !self.agent_helpers().resume_on_limit {
            let _ = self.change_limit_resume(id, None);
            return false;
        }
        // O plano voltou a encher por outro caminho: espera a renovação seguinte, sem gastar uma tentativa.
        if let Some(at) = self.limit_reset(&task, &[], now) {
            let _ = self.change_limit_resume(id, Some(LimitResume { at: at + spread(id), ..resume }));
            return false;
        }
        // Continua o mesmo pedido, de quem ele for.
        let options = MessageOptions { from_user: task.asked_by_user, ..Default::default() };
        match self.send_locked(id, LIMIT_MESSAGE.to_owned(), options, TurnOrigin::User) {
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

    #[test]
    fn a_hora_e_a_da_ultima_janela_esgotada_e_sem_hora_nao_ha_volta() {
        let now = Utc::now();
        let hours = |h: i64| Some(now + chrono::Duration::hours(h));
        let limit = |status, resets_at| UsageLimit { window: "w".into(), used_percent: None, resets_at, status };
        let read = |limits: Vec<UsageLimit>| resets_at(&limits, now);
        use LimitStatus::{Allowed, Rejected};
        assert_eq!(read(vec![limit(Rejected, hours(2)), limit(Rejected, hours(5)), limit(Allowed, hours(90))]), hours(5));
        assert_eq!(read(vec![limit(Rejected, hours(2)), limit(Rejected, None)]), None);
        assert_eq!(read(vec![limit(Rejected, hours(-1)), limit(Allowed, hours(3))]), None, "a que já renovou não segura");
    }

    #[test]
    fn a_janela_de_outro_modelo_nao_conta() {
        for (window, model, expected) in [
            ("five_hour", Some("claude-sonnet-5-6"), true),
            ("seven_day_opus", Some("claude-sonnet-5-6"), false),
            ("seven_day_opus", Some("claude-opus-5-6"), true),
            ("seven_day_opus", None, true),
            ("Gemini Models · weekly", Some("claude-opus-5-6"), false),
            ("Claude and GPT models · weekly", Some("GPT-5.6"), true),
        ] {
            assert_eq!(applies(window, model), expected, "{window} {model:?}");
        }
    }

    #[test]
    fn as_voltas_se_espalham_com_uma_folga() {
        let at: Vec<i64> = (0..50).map(|_| spread(Uuid::new_v4()).num_seconds()).collect();
        assert!(at.iter().all(|s| (MARGIN..MARGIN + SPREAD).contains(s)) && at.iter().any(|s| *s != at[0]));
    }
}
