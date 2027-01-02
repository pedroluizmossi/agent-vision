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
//! - **Uma conversa pode pedir a dela** ([`Manager::ask_limit_resume`]), com a opção geral desligada.
//! - **Um comando em segundo plano não a perde**: a resposta falhou e a tarefa segue `running` ([`held`]). A volta é marcada ali, e na
//!   hora a mensagem entra pela fila, sem parar o comando. Se ele acabar antes, a tarefa falha com a volta já marcada.
//!   Se a CLI abre um turno sozinha com o fim do comando, e ele também para no limite, vale o que o usuário escolheu na pausa.
//! - **O agendamento mora na tarefa** ([`crate::model::Task::limit_resume`]) e sobrevive ao reinício. Qualquer turno novo, reenvio,
//!   conclusão, volta a uma mensagem anterior ou cancelamento o tira. A volta confere e envia sob a mesma trava do cancelamento.

use std::time::Duration;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::chat::TurnOrigin;
use super::{Manager, ManagerError, MessageOptions, Result};
use crate::model::{AgentKind, BusMessage, FailureKind, LimitResume, LimitStatus, Task, TaskStatus, UsageLimit, WaitReason};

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

/// A resposta parou no limite, e só um comando em segundo plano mantém a tarefa de pé.
fn held(task: &Task) -> bool {
    task.status == TaskStatus::Running && task.waiting == Some(WaitReason::Background) && task.failure == Some(FailureKind::RateLimit)
}

/// Só a conversa do próprio usuário volta sozinha, e só com uma sessão para continuar.
fn own(task: &Task) -> bool {
    task.session_id.is_some() && task.parent_id.is_none() && task.terminal.is_none() && !task.meta.contains_key(super::workflows::META_RUN)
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
            && own(task)
            && task.marks.limit_resumes < MAX_RESUMES;
        if fits && self.agent_helpers().resume_on_limit {
            let now = Utc::now();
            task.limit_resume = self.limit_reset(task, rejected, now).map(|at| LimitResume { at: at + spread(task.id), attempt: task.marks.limit_resumes + 1, max: MAX_RESUMES, asked: false });
        }
    }

    /// A resposta falhou com um comando ainda em segundo plano: marca a volta já, sem esperar por ele. Diz se marcou.
    pub(super) fn plan_held_resume(&self, task: &Task, rejected: &[UsageLimit]) -> bool {
        let _claim = self.inner.claims.lock(task.id);
        let mut planned = task.clone();
        planned.limit_resume = None;
        self.plan_limit_resume(&mut planned, false, rejected);
        let marked = planned.limit_resume.is_some();
        self.change_limit_resume(task.id, planned.limit_resume).inspect_err(|e| {
            tracing::warn!(task = %task.id, "a volta depois do limite não foi marcada: {e}");
        }).is_ok() && marked
    }

    /// O usuário quer que esta conversa continue sozinha quando o limite renovar, esteja a opção geral ligada ou não.
    pub fn ask_limit_resume(&self, id: Uuid) -> Result<Task> {
        let _claim = self.inner.claims.lock(id);
        let task = self.get_task(id)?;
        let stopped = task.status == TaskStatus::Failed && task.failure == Some(FailureKind::RateLimit) && task.closed_at.is_none();
        if !(stopped || held(&task)) || !own(&task) {
            return Err(ManagerError::Conflict("só uma conversa sua parada no limite de uso pode continuar quando ele renovar".into()));
        }
        let at = self.limit_reset(&task, &[], Utc::now()).ok_or_else(|| ManagerError::Conflict(
            "não há uma renovação pela frente: a CLI não disse a hora, ou o limite já renovou. Mande uma mensagem para continuar".into(),
        ))?;
        self.change_limit_resume(id, Some(LimitResume { at: at + spread(id), attempt: 1, max: MAX_RESUMES, asked: true }))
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
        let updated = self.inner.store.update_task(id, |task| {
            // Desmarcada, o pedido que já esperava na fila também sai.
            let queued = task.queue.len();
            if to.is_none() {
                task.queue.retain(|item| item.text != LIMIT_MESSAGE);
            }
            std::mem::replace(&mut task.limit_resume, to.clone()) != to || task.queue.len() != queued
        })?;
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

    /// Desmarca a volta e devolve a que estava marcada: o agent recomeçou a trabalhar.
    pub(super) fn take_limit_resume(&self, id: Uuid) -> Result<Option<LimitResume>> {
        let _claim = self.inner.claims.lock(id);
        let before = self.get_task(id)?.limit_resume;
        self.change_limit_resume(id, None)?;
        Ok(before)
    }

    /// O limite recusou de novo o turno que a CLI abriu sozinha: a volta que o usuário pediu na pausa continua valendo.
    pub(super) fn keep_asked_resume(&self, task: &mut Task, asked: LimitResume, rejected: &[UsageLimit]) {
        if task.failure == Some(FailureKind::RateLimit) && own(task) {
            let at = self.limit_reset(task, rejected, Utc::now()).map_or(asked.at, |at| at + spread(task.id));
            task.limit_resume = Some(LimitResume { at, ..asked });
        }
    }

    /// O mesmo com um comando ainda em segundo plano: grava já, sem esperar por ele.
    pub(super) fn hold_asked_resume(&self, task: &Task, asked: LimitResume, rejected: &[UsageLimit]) {
        let _claim = self.inner.claims.lock(task.id);
        let mut planned = task.clone();
        planned.limit_resume = None;
        self.keep_asked_resume(&mut planned, asked, rejected);
        if let Err(e) = self.change_limit_resume(task.id, planned.limit_resume) {
            tracing::warn!(task = %task.id, "a volta depois do limite não foi marcada: {e}");
        }
    }

    /// A conversa dessa sessão foi para outro agent: ela não volta a trabalhar sozinha na mesma pasta.
    pub fn cancel_session_resume(&self, agent: AgentKind, session: &str) {
        let planned = self.inner.store.tasks_with_limit_resume().unwrap_or_default();
        for task in planned.into_iter().filter(|task| task.spec.agent == agent && task.session_id.as_deref() == Some(session)) {
            if let Err(e) = self.cancel_limit_resume(task.id) {
                tracing::warn!(task = %task.id, "a volta depois do limite não foi cancelada: {e}");
            }
        }
    }

    /// A opção foi desligada: só volta o que o usuário pediu numa conversa.
    pub(super) fn cancel_limit_resumes(&self) {
        let planned = self.inner.store.tasks_with_limit_resume().unwrap_or_default();
        for task in planned.into_iter().filter(|task| task.limit_resume.as_ref().is_some_and(|r| !r.asked)) {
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
        let waits = held(&task);
        if !(waits || task.status == TaskStatus::Failed) || task.closed_at.is_some() || !(resume.asked || self.agent_helpers().resume_on_limit) {
            let _ = self.change_limit_resume(id, None);
            return false;
        }
        // O plano voltou a encher por outro caminho: espera a renovação seguinte, sem gastar uma tentativa.
        if let Some(at) = self.limit_reset(&task, &[], now) {
            let _ = self.change_limit_resume(id, Some(LimitResume { at: at + spread(id), ..resume }));
            return false;
        }
        // Continua o mesmo pedido, de quem ele for.
        let options = MessageOptions { from_user: task.asked_by_user, ..MessageOptions::by_system(LIMIT_MESSAGE) };
        if waits {
            // Ela segue marcada até o agent voltar a trabalhar (`Runner::set_waiting`): se o comando acabar antes de a mensagem
            // sair da fila, a tarefa falha e a volta vai pelo caminho de sempre.
            if task.queue.iter().any(|item| item.text == LIMIT_MESSAGE) {
                return false;
            }
            return self.queue_locked(id, LIMIT_MESSAGE.to_owned(), options)
                .inspect_err(|e| tracing::warn!(task = %id, "a volta depois do limite não entrou na fila: {e}")).is_ok();
        }
        if task.queue.iter().any(|item| item.text == LIMIT_MESSAGE) {
            let _ = self.inner.store.update_task(id, |task| {
                task.queue.retain(|item| item.text != LIMIT_MESSAGE);
                true
            });
        }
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
