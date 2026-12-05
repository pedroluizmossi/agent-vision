//! Execução de um turno de uma tarefa ([`Runner`]).

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use chrono::Utc;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

use crate::adapters::{self, ParseState, Turn};
use crate::process::{CappedLines, Line, Spawned};
use crate::model::{BusMessage, EventKind, Task, TaskEvent, TaskStatus, WaitReason};

use super::Manager;
use crate::store::deliveries::TurnStart;
use crate::store::off_runtime;

/// Executa um turno de uma tarefa, do início ao fim.
///
/// Roda numa task do runtime assíncrono e o SQLite é síncrono: toda leitura e gravação daqui passa
/// por [`off_runtime`], para um agent tagarela não segurar as threads que atendem os outros.
struct Runner {
    mgr: Manager,
    task: Task,
    seq: u64,
    turn: Turn,
    /// Eventos ainda não gravados; com `batching`, `emit` junta em vez de gravar um por um.
    pending: Vec<TaskEvent>,
    batching: bool,
    /// Parcelas observadas no turno, na ordem em que a CLI informou o consumo.
    turn_usage: Vec<crate::store::TurnUsage>,
    /// Modelo que a CLI disse usar nesta invocação.
    turn_model: Option<String>,
    turn_attribution: Option<crate::store::UsageAttribution>,
    /// Resposta parcial ainda não publicada: num lote só sai a última (os pedaços se acumulam).
    partial: Option<crate::model::TaskPartial>,
    /// O lugar na fila de subtarefas e, depois, a vaga.
    ticket: Option<super::slots::Ticket>,
    /// Passou pela fila de subtarefas.
    gated: bool,
    /// O item planejado aceitou o fim do turno (`finish_work`).
    work_done: bool,
    /// O turno leva entregas e a CLI ainda não escreveu nada.
    unconfirmed: bool,
}

/// Linhas da CLI já disponíveis que entram numa mesma transação.
const EVENT_BATCH: usize = 64;

/// Maior linha que o `Runner` guarda da saída de uma CLI. O que passa disso é lido e descartado, sem
/// ficar na memória; nenhum evento legítimo chega perto (uma imagem em base64 fica em poucos MB).
const MAX_LINE_BYTES: usize = 32 << 20;

/// Prazo entre o `SIGTERM` e o `SIGKILL` ao encerrar a CLI.
const TERMINATE_GRACE: Duration = Duration::from_secs(5);

/// Espera o barramento dizer que a tarefa `id` mudou (ou sumiu). Os eventos das outras tarefas passam
/// direto: quem espera não relê o banco a cada linha que um agent qualquer escreve.
async fn task_changed(bus: &mut broadcast::Receiver<BusMessage>, id: Uuid) {
    loop {
        match bus.recv().await {
            Ok(BusMessage::TaskUpdated(task)) if task.id == id => return,
            Ok(BusMessage::TaskDeleted(deleted)) if deleted == id => return,
            Ok(_) => {}
            // Ficou para trás: pode ter perdido a mudança, quem chamou confere de novo.
            Err(broadcast::error::RecvError::Lagged(_)) => return,
            Err(broadcast::error::RecvError::Closed) => std::future::pending::<()>().await,
        }
    }
}

/// Espera os projetos mudarem (pausar e retomar passam por aqui).
async fn projects_changed(bus: &mut broadcast::Receiver<BusMessage>) {
    loop {
        match bus.recv().await {
            Ok(BusMessage::ProjectsChanged) | Err(broadcast::error::RecvError::Lagged(_)) => return,
            Ok(_) => {}
            Err(broadcast::error::RecvError::Closed) => std::future::pending::<()>().await,
        }
    }
}

/// O resultado do future se ele já estiver pronto, sem esperar.
async fn ready_now<F: std::future::Future>(fut: F) -> Option<F::Output> {
    let mut fut = std::pin::pin!(fut);
    std::future::poll_fn(|cx| std::task::Poll::Ready(match fut.as_mut().poll(cx) {
        std::task::Poll::Ready(v) => Some(v),
        std::task::Poll::Pending => None,
    }))
    .await
}

impl Manager {
    pub(super) fn start(&self, mut task: Task, program: PathBuf, mut turn: Turn, seq: u64, start: TurnStart) -> anyhow::Result<Task> {
        turn.orchestration = self.orchestration_for(&task);
        turn.subtask = Self::reports_to_parent(&task);
        turn.budget_usd = task.spec.max_cost_usd.map(|max| (max - task.consumed_usd()).max(0.0));
        self.inner.store.start_turn(&mut task, &start)?;
        self.publish(BusMessage::TaskUpdated(task.clone()));

        // Entra na fila aqui, e não na task do `Runner`: a ordem é a de quem chamou.
        let ticket = start.gated.then(|| self.inner.subtask_slots.enqueue(Self::slot_key(&task), task.id));
        let (cancel_tx, cancel_rx) = oneshot::channel();
        self.inner
            .running
            .lock()
            .unwrap()
            .insert(task.id, cancel_tx);

        let runner = Runner {
            mgr: self.clone(),
            task: task.clone(),
            seq,
            turn,
            pending: Vec::new(),
            batching: false,
            turn_usage: Vec::new(),
            turn_model: None,
            turn_attribution: None,
            partial: None,
            ticket,
            gated: start.gated,
            work_done: false,
            unconfirmed: !start.deliveries.is_empty(),
        };
        tokio::spawn(runner.run(program, cancel_rx));
        Ok(task)
    }
}

/// Soma uma medição já precificada ao custo, ao equivalente em API e ao uso por modelo da tarefa.
/// `models` conta cada modelo uma vez por turno.
pub(super) fn add_to_task<'a>(task: &mut Task, model: &'a str, tokens: crate::model::TokenUsage,
    money: &crate::store::UsageMoney, reported_usd: Option<f64>, models: &mut std::collections::HashSet<&'a str>) {
    for usd in [money.spent_reported_usd, money.spent_estimated_usd].into_iter().flatten() {
        task.cost_usd = Some(task.cost_usd.unwrap_or(0.0) + usd);
    }
    task.cost_estimated |= money.spent_estimated_usd.is_some();
    if let Some(usd) = money.api_equivalent_usd {
        task.api_equivalent_usd = Some(task.api_equivalent_usd.unwrap_or(0.0) + usd);
    }
    let usage = match task.usage_by_model.iter_mut().find(|u| u.model == model) {
        Some(usage) => usage,
        None => {
            task.usage_by_model.push(crate::model::ModelUsage { model: model.to_owned(), ..Default::default() });
            task.usage_by_model.last_mut().expect("acabou de entrar")
        }
    };
    usage.tokens = usage.tokens + tokens;
    if let Some(usd) = reported_usd { usage.reported_usd = Some(usage.reported_usd.unwrap_or_default() + usd); }
    usage.turns += u32::from(models.insert(model));
}

impl Runner {
    /// O turno inteiro e, quando ele acaba, os avisos de fim de subtarefa: para o pai desta tarefa
    /// (ela terminou) e para ela mesma (parou, e alguma subtarefa dela pode já ter terminado).
    async fn run(mut self, program: PathBuf, cancel: oneshot::Receiver<()>) {
        self.turn(program, cancel).await;
        // Qualquer que seja o fim do turno (concluído, cancelado, desligamento), a CLI não está mais
        // aberta e o token do MCP desta tarefa deixa de valer.
        if let Some(o) = &self.turn.orchestration {
            self.mgr.drop_task_token(self.task.id, &o.token);
        }
        if self.mgr.stopping() || !self.task.status.is_idle() {
            return;
        }
        off_runtime(|| self.mgr.turn_ended(&self.task, self.work_done));
    }

    async fn turn(&mut self, program: PathBuf, mut cancel: oneshot::Receiver<()>) {
        let id = self.task.id;
        // Agendada: espera o horário (relendo o relógio a cada minuto, por causa de suspensões).
        if let Some(at) = self.task.spec.start_at.filter(|at| *at > Utc::now()) {
            self.set_waiting(Some(WaitReason::Schedule));
            loop {
                let left = (at - Utc::now()).to_std().unwrap_or_default();
                if left.is_zero() || self.forced() {
                    break;
                }
                tokio::select! {
                    _ = tokio::time::sleep(left.min(Duration::from_secs(60))) => {}
                    _ = self.mgr.inner.force_wake.notified() => {}
                    _ = &mut cancel => {
                        self.end_waiting(TaskStatus::Cancelled, Some("cancelada antes do horário agendado".into()));
                        return;
                    }
                }
            }
            if self.task.spec.repeat_daily {
                off_runtime(|| self.mgr.schedule_next(&self.task));
            }
        }
        // Encadeada: espera a tarefa anterior terminar bem; se ela falhar, esta nem roda.
        // O turno que leva entregas continua um trabalho que já esperou tudo isso.
        let wake = !self.turn.deliveries.is_empty();
        let after = self.task.spec.after.filter(|_| !wake);
        if after.is_some() {
            self.set_waiting(Some(WaitReason::Dependency));
        }
        if let Some(dep) = after
            && let Err(reason) = self.wait_dependency(dep, &mut cancel).await
        {
            self.end_waiting(TaskStatus::Cancelled, Some(reason));
            return;
        }
        loop {
            match off_runtime(|| self.mgr.work_dependencies_ready(id)) {
                Ok(true) => break,
                Ok(false) => {
                    self.park(true);
                    self.set_waiting(Some(WaitReason::Dependency));
                }
                Err(error) => {
                    self.end_waiting(TaskStatus::Failed, Some(error.to_string()));
                    return;
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                _ = &mut cancel => {
                    self.end_waiting(TaskStatus::Cancelled, None);
                    return;
                }
            }
        }
        // Projeto pausado: espera retomar (ou o cancelamento) antes de disputar a vaga.
        // Assina o barramento antes de olhar: uma retomada entre a leitura e a espera não se perde.
        let mut bus = self.mgr.subscribe();
        if !self.forced() && off_runtime(|| self.mgr.paused_for(&self.task)) {
            self.park(true);
            self.set_waiting(Some(WaitReason::Paused));
            loop {
                tokio::select! {
                    _ = projects_changed(&mut bus) => {}
                    _ = self.mgr.inner.force_wake.notified() => {}
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    _ = &mut cancel => {
                        self.end_waiting(TaskStatus::Cancelled, Some("cancelada enquanto o projeto estava pausado".into()));
                        return;
                    }
                }
                if self.forced() || !off_runtime(|| self.mgr.paused_for(&self.task)) {
                    break;
                }
            }
            self.set_waiting(None);
        }
        drop(bus);
        // Subtarefa: espera a vez dela na árvore.
        self.park(false);
        if let Some(ticket) = self.ticket.take() {
            let limit = self.mgr.inner.limits.max_active;
            if !self.forced() && !ticket.try_acquire(limit) {
                self.set_waiting(Some(WaitReason::Subtask));
                loop {
                    let mgr = self.mgr.clone();
                    let forced = mgr.inner.force_wake.notified();
                    tokio::pin!(forced);
                    forced.as_mut().enable();
                    if self.forced() {
                        break;
                    }
                    tokio::select! {
                        _ = ticket.acquire(limit) => break,
                        _ = &mut forced => {}
                        _ = &mut cancel => {
                            drop(ticket);
                            self.end_waiting(TaskStatus::Cancelled, Some("cancelada enquanto esperava na fila de subtarefas".into()));
                            return;
                        }
                    }
                }
            }
            // Desligando: quem parou soltou a vaga, mas nada novo abre. Continua na fila para a próxima subida.
            if self.mgr.stopping() {
                return;
            }
            // Mandada começar já: roda fora da fila, sem vaga.
            if !self.forced() || ticket.try_acquire(limit) {
                self.ticket = Some(ticket);
            }
        }
        // Na fila: espera uma vaga do projeto (por ordem de chegada) ou o cancelamento.
        let _permit = match off_runtime(|| self.mgr.slot_for(&self.task)).filter(|_| !wake && !self.forced()) {
            Some(slot) if slot.available_permits() == 0 => {
                self.set_waiting(Some(WaitReason::Slot));
                loop {
                    tokio::select! {
                        permit = slot.clone().acquire_owned() => break permit.ok(),
                        // Mandada começar já: roda fora da fila, sem vaga.
                        _ = self.mgr.inner.force_wake.notified() => {
                            if self.forced() {
                                break None;
                            }
                        }
                        _ = &mut cancel => {
                            self.end_waiting(TaskStatus::Cancelled, Some("cancelada enquanto esperava na fila".into()));
                            return;
                        }
                    }
                }
            }
            Some(slot) => tokio::select! {
                permit = slot.acquire_owned() => permit.ok(),
                _ = &mut cancel => {
                    self.end_waiting(TaskStatus::Cancelled, Some("cancelada enquanto esperava na fila".into()));
                    return;
                }
            },
            None => None,
        };
        self.mgr.inner.forced.lock().unwrap().remove(&id);
        if let Err((status, reason)) = self.open_subtask().await {
            self.end_waiting(status, Some(reason));
            return;
        }
        self.task.failure = None;
        if let Err(error) = self.mgr.begin_work(id) {
            tracing::error!(task = %id, %error, "não foi possível registrar o início do trabalho");
        }
        self.mgr.inner.activity.lock().unwrap().insert(id, Utc::now());
        let outcome = self.execute(program, &mut cancel).await;
        self.mgr.inner.children.lock().unwrap().remove(&id);
        if let Some(o) = &self.turn.orchestration {
            self.mgr.drop_task_token(id, &o.token);
        }
        // O daemon está desligando e matou a CLI: a tarefa fica `running` no banco, e a próxima
        // subida a marca como interrompida (em vez de falha comum, revisão ou nova tentativa).
        if self.mgr.stopping() {
            self.finish_turn().await;
            if let Err(error) = self.mgr.finish_work(&self.task, TaskStatus::Failed) {
                tracing::error!(task = %id, %error, "não foi possível descartar a declaração de trabalho");
            }
            self.flush_events();
            return;
        }
        self.mgr.inner.activity.lock().unwrap().remove(&id);
        self.finish_turn().await;

        let (status, exit_code, failure) = match outcome {
            Ok(o) => o,
            Err(e) => (TaskStatus::Failed, None, Some(format!("{e:#}"))),
        };
        if let Some(message) = failure {
            self.emit(EventKind::Error {
                message: message.clone(),
            });
            if self.task.summary.is_none() {
                self.task.summary = Some(message);
            }
        }
        self.task.exit_code = exit_code;
        self.task.finished_at = Some(Utc::now());
        if status == TaskStatus::Failed {
            self.task.failure = self.failure_kind();
        }
        // O agent provavelmente mexeu nos arquivos: o próximo pedido relê o git.
        self.mgr.inner.git.clear();
        self.finish(status);
        // Falha (não cancelamento) com tentativas sobrando: reenvia sozinha depois de esperar.
        if status == TaskStatus::Failed && self.task.spec.auto_retry > 0 && self.task.turns == 1 {
            off_runtime(|| self.mgr.schedule_auto_retry(&self.task));
        }
    }

    /// Consolida o que foi observado no turno. A gravação parcial cria as mesmas chaves: completar
    /// os dados (modelo, plano e preço) no fechamento não cria uma segunda cobrança.
    async fn finish_turn(&mut self) {
        let agent = self.task.spec.agent;
        let mut measurements = std::mem::take(&mut self.turn_usage);
        let mut plan = None;
        let mut session_model = None;
        if !self.mgr.stopping() && let Some(probe) = self.mgr.session_probe(&self.task) {
            let extras = tokio::task::spawn_blocking(move || adapters::of(agent).after_turn(&probe)).await.ok().flatten().unwrap_or_default();
            if let Some(limits) = extras.limits {
                off_runtime(|| self.mgr.record_limits(agent, None, limits, extras.plan.clone()));
            }
            let model = extras.model.filter(|m| !m.trim().is_empty());
            if model.is_some() || extras.context.is_some() {
                self.task.model_used = model.clone().or(self.task.model_used.take());
                self.task.context = extras.context.or(self.task.context);
                self.save();
            }
            plan = extras.plan;
            session_model = model;
        }
        if measurements.is_empty() { return; }
        let finished = Utc::now();
        let configured = self.task.spec.model.clone().filter(|m| !m.trim().is_empty());
        let configured_model = session_model.clone().or(configured);
        let subscription = self.mgr.subscription(agent, plan.as_deref());
        let mut prices = std::collections::HashMap::new();
        let mut models = std::collections::HashSet::new();
        for measurement in &mut measurements {
            if measurement.model.is_none() { measurement.model.clone_from(&configured_model); }
            let model = measurement.model.as_deref().unwrap_or_default();
            let tokens = measurement.tokens.unwrap_or_default();
            let reported_usd = measurement.money.reported_usd;
            let price = if measurement.tokens.is_some() && reported_usd.is_none() && !model.is_empty() && !self.mgr.stopping() {
                if let Some(price) = prices.get(model) {
                    *price
                } else {
                    let price = self.mgr.model_price(agent, model).await;
                    prices.insert(model.to_owned(), price);
                    price
                }
            } else { None };
            measurement.plan.clone_from(&plan);
            measurement.money = crate::store::UsageMoney::observed(crate::cost::UsageInput {
                agent, model, tokens: &tokens, reported_usd, subscription, price,
            });
            measurement.last_at = finished;
            measurement.partial = self.mgr.stopping() || measurement.tokens.is_none();
            add_to_task(&mut self.task, model, tokens, &measurement.money, reported_usd, &mut models);
        }
        // Sem duração informada pela CLI, o turno medido pelo daemon (da partida da CLI ao fechamento)
        // fica numa parcela só, para as parcelas do mesmo turno não somarem o mesmo tempo.
        if measurements.iter().all(|m| m.active_seconds.is_none())
            && let (Some(started), Some(last)) = (self.task.started_at, measurements.last_mut())
        {
            last.active_seconds = Some((finished - started).num_milliseconds().max(0) as f64 / 1000.0);
        }
        self.save_usage(0, &measurements);
    }

    fn save_usage(&mut self, first_part: usize, usage: &[crate::store::TurnUsage]) {
        self.flush_events();
        if let Err(e) = off_runtime(|| self.mgr.inner.store.save_task_with_turn(&mut self.task, first_part, usage)) {
            tracing::error!(task = %self.task.id, "falha ao gravar uso do turno: {e:#}");
        }
        self.mgr.publish(BusMessage::TaskUpdated(self.task.clone()));
    }

    /// Espera `dep` terminar bem. `Err` com o motivo se ela falhar, sumir ou esta for cancelada.
    async fn wait_dependency(&self, dep: Uuid, cancel: &mut oneshot::Receiver<()>) -> std::result::Result<(), String> {
        let mut bus = self.mgr.subscribe();
        let short = &dep.simple().to_string()[..8];
        loop {
            if self.forced() {
                return Ok(());
            }
            match off_runtime(|| self.mgr.inner.store.get_task(dep)) {
                Ok(Some(task)) => match task.status {
                    TaskStatus::Review | TaskStatus::Completed => return Ok(()),
                    TaskStatus::Failed | TaskStatus::Cancelled => {
                        return Err(format!("não rodou: a tarefa anterior {short} não terminou com sucesso"));
                    }
                    TaskStatus::Queued | TaskStatus::Running | TaskStatus::Waiting | TaskStatus::Blocked => {}
                },
                Ok(None) => return Err(format!("não rodou: a tarefa anterior {short} foi apagada")),
                Err(e) => tracing::warn!("falha ao ler a tarefa anterior {dep}: {e:#}"),
            }
            tokio::select! {
                _ = task_changed(&mut bus, dep) => {}
                _ = self.mgr.inner.force_wake.notified() => {}
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                _ = &mut *cancel => return Err("cancelada enquanto esperava a tarefa anterior".into()),
            }
        }
    }

    /// Retorna (status final, exit code, mensagem de falha).
    async fn execute(
        &mut self,
        program: PathBuf,
        cancel: &mut oneshot::Receiver<()>,
    ) -> anyhow::Result<(TaskStatus, Option<i32>, Option<String>)> {
        // Os adapters leem o diretório de `spec.cwd`; numa worktree ele é outro.
        let mut spec = self.task.spec.clone();
        spec.cwd = self.task.run_dir().to_owned();
        if let Some(session) = self.turn.resume.clone() {
            let home = spec.account.as_deref().and_then(|a| self.mgr.claude_home_for(a));
            self.turn.code_mode = off_runtime(|| self.mgr.session_code_mode(spec.agent, &session, home.as_deref()));
        }
        let inv = adapters::build_invocation(&spec, program, &self.turn);
        let mut cmd = Command::new(&inv.program);
        cmd.args(&inv.args)
            .envs(inv.env.iter().map(|(k, v)| (k, v)))
            .env(adapters::TASK_ENV, "1")
            .current_dir(&spec.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            // Evita que a CLI filha ache que está aninhada numa sessão do Claude Code.
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_ENTRYPOINT");
        // A conta da tarefa: a CLI lê login e histórico da pasta dela.
        if let Some(home) = spec.account.as_deref().and_then(|a| self.mgr.claude_home_for(a)) {
            for (name, value) in adapters::of(spec.agent).account_env(&home) {
                match value {
                    Some(value) => cmd.env(name, value),
                    None => cmd.env_remove(name),
                };
            }
        }
        // Sessão retomada sem marca: pergunta à CLI o que ela já acumulava, antes de abrir.
        if self.turn.resume.is_some()
            && self.task.meter.as_ref().is_none_or(|m| Some(&m.session) != self.task.session_id.as_ref() || m.tokens.is_none())
            && let Some(probe) = self.mgr.session_probe(&self.task)
        {
            let (agent, session) = (spec.agent, probe.session.clone());
            let tokens = tokio::task::spawn_blocking(move || adapters::of(agent).session_tokens(&probe)).await.ok().flatten();
            if tokens.is_some() {
                let cost_usd = self.task.meter.take().filter(|m| m.session == session).and_then(|m| m.cost_usd);
                self.task.meter = Some(crate::model::SessionMeter { session, cost_usd, tokens });
            }
        }
        self.emit(match self.turn.deliveries.clone() {
            items if !items.is_empty() => EventKind::Delivery { items },
            _ => EventKind::UserMessage { text: self.turn.prompt.clone(), attachments: self.turn.attachments.clone() },
        });
        // Árvore própria (grupo de processos, ou Job Object dentro do job das tarefas no Windows).
        let mut child = crate::process::spawn_agent(&mut cmd)?;
        self.mgr.inner.children.lock().unwrap().insert(self.task.id, child.tree().clone());
        self.task.started_at = Some(Utc::now());
        self.task.waiting = None;
        self.set_status(TaskStatus::Running);

        let mut stdin = child.stdin.take().expect("stdin piped");
        let prompt = inv.stdin;
        tokio::spawn(async move {
            let _ = stdin.write_all(prompt.as_bytes()).await;
            let _ = stdin.shutdown().await;
        });

        let mut stdout = CappedLines::new(child.stdout.take().expect("stdout piped"), MAX_LINE_BYTES);
        let mut stderr = CappedLines::new(child.stderr.take().expect("stderr piped"), MAX_LINE_BYTES);
        let too_long = |bytes: usize| EventKind::Raw {
            line: format!("linha de {bytes} bytes descartada (o limite é {MAX_LINE_BYTES})"),
        };
        let agent = self.task.spec.agent;
        let mut state = ParseState::default();
        let (mut out_open, mut err_open) = (true, true);
        let mut result_error: Option<bool> = None;
        let limit = self.task.spec.timeout_secs;
        let deadline = tokio::time::sleep(Duration::from_secs(u64::from(limit.unwrap_or(0))));
        tokio::pin!(deadline);
        let timed_out = |secs: u32| {
            let span = if secs.is_multiple_of(60) { format!("{} min", secs / 60) } else { format!("{secs} s") };
            Ok((TaskStatus::Failed, None, Some(format!("{} {span} atingido; a CLI foi encerrada", crate::model::TIMEOUT_MARK))))
        };

        while out_open || err_open {
            tokio::select! {
                _ = &mut *cancel => {
                    terminate(&mut child).await;
                    return Ok((TaskStatus::Cancelled, None, None));
                }
                _ = &mut deadline, if limit.is_some() => {
                    terminate(&mut child).await;
                    return timed_out(limit.unwrap_or_default());
                }
                line = stdout.next_line(), if out_open => match line? {
                    Some(line) => {
                        // Sob carga a CLI manda várias linhas de uma vez: grava todas numa transação.
                        self.batching = true;
                        let mut next = Some(line);
                        let mut taken = 0;
                        let mut failed = None;
                        while let Some(line) = next.take() {
                            match line {
                                Line::Text(line) => {
                                    for ev in adapters::parse_line(agent, &line, &mut state) {
                                        if let EventKind::Result { is_error, .. } = &ev {
                                            result_error = Some(*is_error);
                                        }
                                        self.confirm_deliveries();
                                        self.emit(ev);
                                    }
                                }
                                Line::TooLong(bytes) => self.emit(too_long(bytes)),
                            }
                            taken += 1;
                            if taken < EVENT_BATCH {
                                match ready_now(stdout.next_line()).await {
                                    Some(Ok(Some(line))) => next = Some(line),
                                    Some(Ok(None)) => out_open = false,
                                    Some(Err(e)) => failed = Some(e),
                                    None => {}
                                }
                            }
                        }
                        self.batching = false;
                        self.flush_events();
                        self.mgr.note_formats(agent, crate::formats::FormatSource::Stream, std::mem::take(&mut state.tally));
                        if let Some(e) = failed {
                            return Err(e.into());
                        }
                    }
                    None => out_open = false,
                },
                line = stderr.next_line(), if err_open => match line? {
                    Some(line) => {
                        // Uma CLI despejando erros manda muitas linhas juntas: uma transação só.
                        self.batching = true;
                        let mut next = Some(line);
                        let mut taken = 0;
                        while let Some(line) = next.take() {
                            match line {
                                Line::Text(line) if line.trim().is_empty() => {}
                                Line::Text(line) => self.emit(adapters::of(agent).parse_stderr(line)),
                                Line::TooLong(bytes) => self.emit(too_long(bytes)),
                            }
                            taken += 1;
                            if taken < EVENT_BATCH {
                                match ready_now(stderr.next_line()).await {
                                    Some(Ok(Some(line))) => next = Some(line),
                                    Some(Ok(None)) | Some(Err(_)) => err_open = false,
                                    None => {}
                                }
                            }
                        }
                        self.batching = false;
                        self.flush_events();
                    }
                    None => err_open = false,
                },
            }
        }

        let status = tokio::select! {
            _ = &mut *cancel => {
                terminate(&mut child).await;
                return Ok((TaskStatus::Cancelled, None, None));
            }
            _ = &mut deadline, if limit.is_some() => {
                terminate(&mut child).await;
                return timed_out(limit.unwrap_or_default());
            }
            s = child.wait() => s?,
        };
        let code = status.code();
        Ok(match (status.success(), result_error) {
            (true, Some(true)) => (TaskStatus::Failed, code, None),
            (true, _) => (TaskStatus::Completed, code, None),
            (false, _) => (
                TaskStatus::Failed,
                code,
                Some(format!("processo terminou com {status}")),
            ),
        })
    }

    /// Troca o que a CLI informou como total da sessão pelo valor deste turno.
    fn settle(&mut self, kind: &mut EventKind) {
        let EventKind::Result { cost_usd, tokens, cumulative, .. } = kind else { return };
        let cumulative = std::mem::take(cumulative);
        if !cumulative.cost && !cumulative.tokens {
            // Medido por turno: a marca do acumulado ficou para trás.
            if cost_usd.is_some() && let Some(meter) = &mut self.task.meter { meter.cost_usd = None; }
            return;
        }
        let Some(session) = self.task.session_id.clone() else { return };
        let mut meter = self.task.meter.take().filter(|m| m.session == session).unwrap_or_else(|| {
            // Sessão aberta por este turno começa do zero; uma retomada sem marca, não se sabe de onde.
            let fresh = self.turn.resume.is_none();
            crate::model::SessionMeter { session, cost_usd: fresh.then_some(0.0), tokens: fresh.then(Default::default) }
        });
        if cumulative.cost { *cost_usd = cost_usd.and_then(|total| meter.cost_of_turn(total)); }
        if cumulative.tokens { *tokens = tokens.and_then(|total| meter.tokens_of_turn(total)); }
        self.task.meter = Some(meter);
    }

    fn emit(&mut self, mut kind: EventKind) {
        if let EventKind::Context { used, window } = kind {
            let old = self.task.context;
            if let Some(used) = used.or(old.map(|c| c.used)) {
                self.task.context = Some(crate::model::ContextUse { used, window: window.or(old.and_then(|c| c.window)) });
            }
            if self.task.context != old { self.save(); }
            return;
        }
        self.settle(&mut kind);
        if let EventKind::RateLimit { limits } = kind {
            off_runtime(|| self.mgr.record_limits(self.task.spec.agent, self.task.spec.account.clone(), limits, None));
            return;
        }
        // Resposta parcial: não vai para o log; o barramento recebe o texto acumulado.
        if let EventKind::Partial { thinking, text } = kind {
            self.partial = Some(crate::model::TaskPartial { task_id: self.task.id, seq: self.seq, thinking, text });
            if !self.batching {
                self.publish_partial();
            }
            return;
        }
        // Um evento gravado substitui o pedaço que ainda não saiu.
        self.partial = None;
        if let Some(at) = self.mgr.inner.activity.lock().unwrap().get_mut(&self.task.id) {
            *at = Utc::now();
        }
        let mut changed = false;
        let at = Utc::now();
        let mut measured = Vec::new();
        let mut new_session = false;
        match &kind {
            EventKind::SessionStarted { session_id, model } => {
                new_session = self.turn.resume.is_none() && self.task.session_id.as_ref() != Some(session_id);
                self.task.session_id = Some(session_id.clone());
                if let Some(model) = model.as_ref().filter(|m| !m.trim().is_empty()) {
                    self.task.model_used = Some(model.clone());
                    self.turn_model = Some(model.clone());
                }
                changed = true;
            }
            EventKind::Result { text, cost_usd, tokens, model, duration_ms, by_model, .. } => {
                if let Some(model) = model.as_ref().filter(|m| !m.trim().is_empty()) {
                    self.task.model_used = Some(model.clone());
                }
                if tokens.is_some() || cost_usd.is_some() {
                    let agent = self.task.spec.agent;
                    let model = model.clone().filter(|m| !m.trim().is_empty()).or_else(|| self.turn_model.clone());
                    let attribution = *self.turn_attribution.get_or_insert_with(|| {
                        off_runtime(|| self.mgr.inner.store.work_attribution(self.task.id, self.task.root_id)).unwrap_or_else(|e| {
                            tracing::error!(task = %self.task.id, "falha ao ler atribuição do trabalho: {e:#}");
                            Default::default()
                        })
                    });
                    let subscription = self.mgr.subscription(agent, None);
                    let parts = if by_model.is_empty() {
                        vec![(model, *tokens, *cost_usd)]
                    } else {
                        by_model.iter().map(|m| (Some(m.model.clone()), Some(m.tokens), m.cost_usd)).collect()
                    };
                    for (i, (model, tokens, reported_usd)) in parts.into_iter().enumerate() {
                        let money = crate::store::UsageMoney::observed(crate::cost::UsageInput {
                            agent, model: model.as_deref().unwrap_or_default(), tokens: &tokens.unwrap_or_default(),
                            reported_usd, subscription, price: None,
                        });
                        // A duração é do turno: fica numa parcela só.
                        let active_seconds = duration_ms.filter(|_| i == 0).map(|ms| ms as f64 / 1000.0);
                        measured.push(crate::store::TurnUsage { at, first_at: self.task.started_at, last_at: at, active_seconds,
                            model, provider: None, plan: None, tokens, money, attribution, partial: true });
                    }
                }
                if let Some(t) = text {
                    self.task.summary = Some(t.clone());
                }
                if let Some(turn) = tokens {
                    let sum = self.task.tokens.unwrap_or_default();
                    self.task.tokens = Some(sum + *turn);
                }
                // O custo do turno é calculado no fim dele, em `finish_turn`.
                changed = true;
            }
            _ => {}
        }

        self.seq += 1;
        self.pending.push(TaskEvent {
            task_id: self.task.id,
            seq: self.seq,
            ts: at,
            kind,
        });
        if !measured.is_empty() {
            self.save_usage(self.turn_usage.len(), &measured);
            self.turn_usage.extend(measured);
        } else if new_session {
            self.flush_events();
            if let Err(e) = off_runtime(|| self.mgr.inner.store.save_new_task_session(&mut self.task)) {
                tracing::error!(task = %self.task.id, "falha ao gravar sessão da execução: {e:#}");
            }
            self.mgr.publish(BusMessage::TaskUpdated(self.task.clone()));
        } else if changed {
            self.save();
        } else if !self.batching {
            self.flush_events();
        }
    }

    /// Grava os eventos pendentes numa transação e só então avisa os clientes, para quem buscar
    /// `events?after=` ao receber o aviso já achar o evento no banco.
    fn flush_events(&mut self) {
        if self.pending.is_empty() {
            self.publish_partial();
            return;
        }
        let events = std::mem::take(&mut self.pending);
        if let Err(e) = off_runtime(|| self.mgr.inner.store.append_events(&events)) {
            tracing::error!(task = %self.task.id, "falha ao gravar {} evento(s): {e:#}", events.len());
        }
        for event in events {
            self.mgr.publish(BusMessage::TaskEvent(event));
        }
        self.publish_partial();
    }

    fn publish_partial(&mut self) {
        if let Some(partial) = self.partial.take() {
            self.mgr.publish(BusMessage::TaskPartial(partial));
        }
    }

    /// Procura a causa da falha nos erros deste turno (stderr, erros e o resultado com erro).
    fn failure_kind(&self) -> Option<crate::model::FailureKind> {
        let events = off_runtime(|| self.mgr.inner.store.tail_events(self.task.id, 200)).ok()?;
        let mut text = self.task.summary.clone().unwrap_or_default();
        for event in events.iter().rev() {
            match &event.kind {
                EventKind::Stderr { line } => text.push_str(&format!("\n{line}")),
                EventKind::Error { message } => text.push_str(&format!("\n{message}")),
                EventKind::Result { text: Some(t), is_error: true, .. } => text.push_str(&format!("\n{t}")),
                EventKind::Raw { line } => text.push_str(&format!("\n{line}")),
                _ => {}
            }
        }
        crate::model::FailureKind::classify(&text)
    }

    fn forced(&self) -> bool {
        self.mgr.inner.forced.lock().unwrap().contains(&self.task.id)
    }

    fn set_waiting(&mut self, reason: Option<WaitReason>) {
        if self.task.waiting != reason {
            self.task.waiting = reason;
            self.save();
        }
    }

    /// A CLI escreveu: as entregas que este turno leva chegaram.
    fn confirm_deliveries(&mut self) {
        if std::mem::take(&mut self.unconfirmed)
            && let Err(e) = off_runtime(|| self.mgr.inner.store.confirm_deliveries(self.task.id))
        {
            tracing::error!(task = %self.task.id, "falha ao confirmar as entregas do turno: {e:#}");
        }
    }

    /// A tarefa termina sem abrir a CLI (cancelada ou falha numa das esperas), com o motivo no resumo.
    fn end_waiting(&mut self, status: TaskStatus, summary: Option<String>) {
        self.task.finished_at = Some(Utc::now());
        if summary.is_some() {
            self.task.summary = summary;
        }
        self.finish(status);
    }

    /// Fim do turno: grava o estado do trabalho, com o evento.
    fn finish(&mut self, status: TaskStatus) {
        self.task.waiting = None;
        self.flush_events();
        let seq = self.seq + 1;
        // Só o turno que terminou bem pergunta; a falha também deixa texto em `summary`.
        self.task.asking = status.succeeded() && self.task.summary.as_deref().is_some_and(crate::model::asks_question);
        self.work_done = off_runtime(|| self.mgr.close_turn(&mut self.task, status, Some(seq)));
        self.seq = seq;
        // A próxima da fila não espera o que vem depois do fim do turno.
        self.ticket = None;
    }

    fn park(&self, parked: bool) {
        if let Some(ticket) = &self.ticket {
            ticket.park(parked);
        }
    }

    /// O que mudou enquanto a subtarefa esperava a vez: os tetos, a revisada e a worktree, criada agora. `Err`
    /// com o estado em que ela termina sem abrir a CLI.
    async fn open_subtask(&mut self) -> std::result::Result<(), (TaskStatus, String)> {
        if !self.gated {
            return Ok(());
        }
        let (mgr, task) = (self.mgr.clone(), self.task.clone());
        let opened = tokio::task::spawn_blocking(move || mgr.open_subtask(&task)).await;
        let worktree = opened.unwrap_or_else(|e| Err((TaskStatus::Failed, e.to_string())))?;
        if worktree.is_some() {
            self.task.worktree = worktree;
            self.save();
        }
        self.turn.budget_usd = self.task.spec.max_cost_usd.map(|max| (max - self.task.consumed_usd()).max(0.0));
        Ok(())
    }

    fn set_status(&mut self, status: TaskStatus) {
        self.task.status = status;
        if status != TaskStatus::Queued {
            self.task.waiting = None;
        }
        self.emit(EventKind::Status { status });
        self.save();
    }

    fn save(&mut self) {
        self.flush_events();
        // Fixar e anotar acontecem por fora enquanto a tarefa roda: `save_task_state` mantém o que
        // está gravado desses campos e os devolve em `self.task`, na mesma transação.
        if let Err(e) = off_runtime(|| self.mgr.inner.store.save_task_state(&mut self.task)) {
            tracing::error!(task = %self.task.id, "falha ao gravar tarefa: {e:#}");
        }
        self.mgr.publish(BusMessage::TaskUpdated(self.task.clone()));
    }
}

/// Encerra a árvore da CLI (ela costuma ter filhos): no Unix, SIGTERM no grupo e SIGKILL após 5s; no
/// Windows, o Job Object na hora.
async fn terminate(child: &mut Spawned) {
    child.terminate(TERMINATE_GRACE).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn quem_espera_uma_tarefa_ignora_os_eventos_das_outras() {
        let (tx, mut rx) = broadcast::channel(16);
        let id = Uuid::new_v4();
        tx.send(BusMessage::ProjectsChanged).unwrap();
        tx.send(BusMessage::TaskDeleted(Uuid::new_v4())).unwrap();
        // Só mensagens de outras tarefas: continua esperando.
        assert!(ready_now(task_changed(&mut rx, id)).await.is_none());
        tx.send(BusMessage::TaskDeleted(id)).unwrap();
        assert!(ready_now(task_changed(&mut rx, id)).await.is_some());
        tx.send(BusMessage::PresetsChanged).unwrap();
        assert!(ready_now(projects_changed(&mut rx)).await.is_none());
        tx.send(BusMessage::ProjectsChanged).unwrap();
        assert!(ready_now(projects_changed(&mut rx)).await.is_some());
    }
}
