//! Execução de um turno de uma tarefa ([`Runner`]).

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use chrono::Utc;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

use crate::adapters::{self, ParseState, Turn};
use crate::model::{AgentKind, BusMessage, EventKind, Task, TaskEvent, TaskStatus, WaitReason, WorktreeState};

use super::Manager;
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
    /// Tokens e custo que a CLI informou neste turno (para estimar o custo de quem não informa).
    turn_tokens: Option<crate::model::TokenUsage>,
    turn_cost: Option<f64>,
}

/// Linhas da CLI já disponíveis que entram numa mesma transação.
const EVENT_BATCH: usize = 64;

/// Maior linha que o `Runner` guarda da saída de uma CLI. O que passa disso é lido e descartado, sem
/// ficar na memória; nenhum evento legítimo chega perto (uma imagem em base64 fica em poucos MB).
const MAX_LINE_BYTES: usize = 32 << 20;

/// Uma linha da saída da CLI.
#[derive(Debug, PartialEq)]
enum Line {
    Text(String),
    /// Passou de [`MAX_LINE_BYTES`]: só o tamanho sobra.
    TooLong(usize),
}

/// Leitor de linhas com teto de tamanho, no lugar do `lines()` do tokio, que junta a linha inteira
/// na memória e falha com UTF-8 inválido. Pode ser abandonado no meio de uma espera sem perder o que
/// já leu (o estado só muda depois que os bytes chegam).
struct CappedLines<R> {
    reader: BufReader<R>,
    max: usize,
    buf: Vec<u8>,
    /// Bytes já descartados da linha atual, quando ela passou do teto.
    dropped: usize,
}

impl<R: AsyncRead + Unpin> CappedLines<R> {
    fn new(inner: R, max: usize) -> Self {
        Self { reader: BufReader::new(inner), max, buf: Vec::new(), dropped: 0 }
    }

    fn finish(&mut self) -> Line {
        if self.dropped > 0 {
            return Line::TooLong(std::mem::take(&mut self.dropped));
        }
        if self.buf.last() == Some(&b'\r') {
            self.buf.pop();
        }
        let line = String::from_utf8_lossy(&self.buf).into_owned();
        self.buf.clear();
        Line::Text(line)
    }

    async fn next_line(&mut self) -> std::io::Result<Option<Line>> {
        loop {
            let available = self.reader.fill_buf().await?;
            if available.is_empty() {
                // Fim da saída: o que sobrou sem quebra de linha ainda é uma linha.
                return Ok((self.dropped > 0 || !self.buf.is_empty()).then(|| self.finish()));
            }
            let end = available.iter().position(|b| *b == b'\n');
            let chunk = &available[..end.unwrap_or(available.len())];
            if self.dropped > 0 {
                self.dropped += chunk.len();
            } else if self.buf.len() + chunk.len() > self.max {
                self.dropped = self.buf.len() + chunk.len();
                self.buf = Vec::new();
            } else {
                self.buf.extend_from_slice(chunk);
            }
            let used = chunk.len() + usize::from(end.is_some());
            self.reader.consume(used);
            if end.is_some() {
                return Ok(Some(self.finish()));
            }
        }
    }
}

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
    pub(super) fn start(&self, mut task: Task, program: PathBuf, mut turn: Turn, seq: u64) -> anyhow::Result<Task> {
        turn.orchestration = self.orchestration_for(&task);
        turn.budget_usd = task.spec.max_cost_usd.map(|max| (max - task.consumed_usd()).max(0.0));
        self.inner.store.save_task_state(&mut task)?;
        self.publish(BusMessage::TaskUpdated(task.clone()));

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
            turn_tokens: None,
            turn_cost: None,
        };
        tokio::spawn(runner.run(program, cancel_rx));
        Ok(task)
    }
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
        if self.mgr.stopping() || !self.task.status.is_terminal() {
            return;
        }
        let (mgr, id, parent) = (&self.mgr, self.task.id, self.task.parent_id);
        off_runtime(|| {
            if let Some(parent) = parent {
                mgr.deliver_notices(parent);
            }
            mgr.deliver_notices(id);
        });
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
                        self.mgr.inner.running.lock().unwrap().remove(&id);
                        self.task.finished_at = Some(Utc::now());
                        self.task.summary = Some("cancelada antes do horário agendado".into());
                        self.set_status(TaskStatus::Cancelled);
                        return;
                    }
                }
            }
            if self.task.spec.repeat_daily {
                self.mgr.schedule_next(&self.task);
            }
        }
        // Encadeada: espera a tarefa anterior terminar bem; se ela falhar, esta nem roda.
        if self.task.spec.after.is_some() {
            self.set_waiting(Some(WaitReason::Dependency));
        }
        if let Some(dep) = self.task.spec.after
            && let Err(reason) = self.wait_dependency(dep, &mut cancel).await
        {
            self.mgr.inner.running.lock().unwrap().remove(&id);
            self.task.finished_at = Some(Utc::now());
            self.task.summary = Some(reason);
            self.set_status(TaskStatus::Cancelled);
            return;
        }
        // Projeto pausado: espera retomar (ou o cancelamento) antes de disputar a vaga.
        if self.mgr.paused_for(&self.task) && !self.forced() {
            self.set_waiting(Some(WaitReason::Paused));
            let mut bus = self.mgr.subscribe();
            while self.mgr.paused_for(&self.task) && !self.forced() {
                tokio::select! {
                    _ = projects_changed(&mut bus) => {}
                    _ = self.mgr.inner.force_wake.notified() => {}
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    _ = &mut cancel => {
                        self.mgr.inner.running.lock().unwrap().remove(&id);
                        self.task.finished_at = Some(Utc::now());
                        self.task.summary = Some("cancelada enquanto o projeto estava pausado".into());
                        self.set_status(TaskStatus::Cancelled);
                        return;
                    }
                }
            }
            self.set_waiting(None);
        }
        // Na fila: espera uma vaga do projeto (por ordem de chegada) ou o cancelamento.
        let _permit = match self.mgr.slot_for(&self.task).filter(|_| !self.forced()) {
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
                            self.mgr.inner.running.lock().unwrap().remove(&id);
                            self.task.waiting = None;
                            self.task.finished_at = Some(Utc::now());
                            self.task.summary = Some("cancelada enquanto esperava na fila".into());
                            self.set_status(TaskStatus::Cancelled);
                            return;
                        }
                    }
                }
            }
            Some(slot) => tokio::select! {
                permit = slot.acquire_owned() => permit.ok(),
                _ = &mut cancel => {
                    self.mgr.inner.running.lock().unwrap().remove(&id);
                    self.task.finished_at = Some(Utc::now());
                    self.task.summary = Some("cancelada enquanto esperava na fila".into());
                    self.set_status(TaskStatus::Cancelled);
                    return;
                }
            },
            None => None,
        };
        self.mgr.inner.forced.lock().unwrap().remove(&id);
        self.task.failure = None;
        self.mgr.inner.activity.lock().unwrap().insert(id, Utc::now());
        let outcome = self.execute(program, &mut cancel).await;
        self.mgr.inner.children.lock().unwrap().remove(&id);
        // O daemon está desligando e matou a CLI: a tarefa fica `running` no banco, e a próxima
        // subida a marca como interrompida (em vez de falha comum, revisão ou nova tentativa).
        if self.mgr.stopping() {
            self.flush_events();
            return;
        }
        self.mgr.inner.running.lock().unwrap().remove(&id);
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
        self.set_status(status);
        // Revisão automática: concluída numa worktree, chama o preset revisor sobre o diff.
        if status == TaskStatus::Completed
            && self.task.spec.review_with.is_some()
            && self.task.worktree.as_ref().is_some_and(|w| w.state == WorktreeState::Active)
        {
            self.mgr.start_review(&self.task);
        }
        // Falha (não cancelamento) com tentativas sobrando: reenvia sozinha depois de esperar.
        if status == TaskStatus::Failed && self.task.spec.auto_retry > 0 && self.task.turns == 1 {
            self.mgr.schedule_auto_retry(&self.task);
        }
    }

    /// Fecha a conta do turno: soma os tokens no modelo usado (`usage_by_model`) e calcula o custo com
    /// a mesma regra das sessões ([`crate::cost::usage_cost`]). O valor fica gravado na tarefa (ver o
    /// README, "Custo"). O Codex não manda limites nem custo no stream: os limites, o plano e o modelo
    /// vêm da sessão que ele grava, e o custo é estimado pelos tokens do turno.
    async fn finish_turn(&mut self) {
        let agent = self.task.spec.agent;
        let tokens = self.turn_tokens.take();
        let reported_usd = self.turn_cost.take();
        let mut plan = None;
        let mut session_model = None;
        if agent == AgentKind::Codex {
            let info = match self.task.session_id.clone() {
                Some(thread) => {
                    let mgr = self.mgr.clone();
                    let started = self.task.created_at;
                    tokio::task::spawn_blocking(move || mgr.codex_turn(&thread, started)).await.ok().flatten()
                }
                None => None,
            }
            .unwrap_or_default();
            if let Some(limits) = info.limits {
                self.mgr.record_limits(AgentKind::Codex, None, limits, info.plan.clone());
            }
            if let Some(model) = info.model.as_ref().filter(|m| !m.trim().is_empty()) {
                self.task.model_used = Some(model.clone());
                self.save();
            }
            plan = info.plan;
            session_model = info.model;
        }
        if tokens.is_none() && reported_usd.is_none() {
            return;
        }
        let tokens = tokens.unwrap_or_default();
        let configured = self.task.spec.model.clone().filter(|m| !m.trim().is_empty());
        // O Codex usa o modelo pedido (o da sessão quando vale o padrão); as outras CLIs dizem o modelo.
        let model = match agent {
            AgentKind::Codex => configured.or(session_model),
            _ => self.task.model_used.clone().or(configured),
        }
        .unwrap_or_default();
        let price = match reported_usd {
            None if !model.is_empty() => self.mgr.model_price(agent, &model).await,
            _ => None,
        };
        let subscription = self.mgr.subscription(agent, plan.as_deref());
        let cost = crate::cost::usage_cost(&crate::cost::UsageInput {
            agent,
            model: &model,
            tokens: &tokens,
            reported_usd,
            subscription,
            price,
        });
        if let Some(usd) = cost.spent {
            self.task.cost_usd = Some(self.task.cost_usd.unwrap_or(0.0) + usd);
            self.task.cost_estimated |= cost.estimated;
        }
        if let Some(usd) = cost.api_equivalent {
            self.task.api_equivalent_usd = Some(self.task.api_equivalent_usd.unwrap_or(0.0) + usd);
        }
        let usage = match self.task.usage_by_model.iter_mut().find(|u| u.model == model) {
            Some(usage) => usage,
            None => {
                self.task.usage_by_model.push(crate::model::ModelUsage { model, ..Default::default() });
                self.task.usage_by_model.last_mut().expect("acabou de entrar")
            }
        };
        usage.tokens = usage.tokens + tokens;
        if let Some(usd) = reported_usd {
            usage.reported_usd = Some(usage.reported_usd.unwrap_or(0.0) + usd);
        }
        usage.turns += 1;
        self.save();
    }

    /// Espera `dep` concluir. `Err` com o motivo se ela falhar, sumir ou esta for cancelada.
    async fn wait_dependency(&self, dep: Uuid, cancel: &mut oneshot::Receiver<()>) -> std::result::Result<(), String> {
        let mut bus = self.mgr.subscribe();
        let short = &dep.simple().to_string()[..8];
        loop {
            if self.forced() {
                return Ok(());
            }
            match off_runtime(|| self.mgr.inner.store.get_task(dep)) {
                Ok(Some(task)) => match task.status {
                    TaskStatus::Completed => return Ok(()),
                    TaskStatus::Failed | TaskStatus::Cancelled => {
                        return Err(format!("não rodou: a tarefa anterior {short} não terminou com sucesso"));
                    }
                    TaskStatus::Queued | TaskStatus::Running => {}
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
        let inv = adapters::build_invocation(&spec, program, &self.turn);
        let mut cmd = Command::new(&inv.program);
        cmd.args(&inv.args)
            .envs(inv.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&spec.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            // Evita que a CLI filha ache que está aninhada numa sessão do Claude Code.
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_ENTRYPOINT");
        // Outra conta do Claude Code: a CLI lê login e histórico da pasta dela.
        if spec.agent == AgentKind::ClaudeCode
            && let Some(home) = spec.account.as_deref().and_then(|a| self.mgr.claude_home_for(a))
        {
            cmd.env("CLAUDE_CONFIG_DIR", home);
        }
        #[cfg(unix)]
        cmd.process_group(0);

        self.emit(EventKind::UserMessage {
            text: self.turn.prompt.clone(),
        });
        let mut child = cmd.spawn()?;
        // Com `process_group(0)`, o id do grupo é o pid da CLI.
        if let Some(pid) = child.id() {
            self.mgr.inner.children.lock().unwrap().insert(self.task.id, pid as i32);
        }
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
                                Line::Text(line) => self.emit(EventKind::Stderr { line }),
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

    fn emit(&mut self, kind: EventKind) {
        if let EventKind::RateLimit { limits } = kind {
            self.mgr.record_limits(self.task.spec.agent, self.task.spec.account.clone(), limits, None);
            return;
        }
        if let Some(at) = self.mgr.inner.activity.lock().unwrap().get_mut(&self.task.id) {
            *at = Utc::now();
        }
        let mut changed = false;
        match &kind {
            EventKind::SessionStarted { session_id, model } => {
                self.task.session_id = Some(session_id.clone());
                if let Some(model) = model.as_ref().filter(|m| !m.trim().is_empty()) {
                    self.task.model_used = Some(model.clone());
                }
                changed = true;
            }
            EventKind::Result { text, cost_usd, tokens, model, .. } => {
                if let Some(model) = model.as_ref().filter(|m| !m.trim().is_empty()) {
                    self.task.model_used = Some(model.clone());
                }
                if let Some(turn) = tokens {
                    self.turn_tokens = Some(self.turn_tokens.unwrap_or_default() + *turn);
                }
                if let Some(c) = cost_usd {
                    self.turn_cost = Some(self.turn_cost.unwrap_or(0.0) + c);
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
            ts: Utc::now(),
            kind,
        });
        if changed {
            self.save();
        } else if !self.batching {
            self.flush_events();
        }
    }

    /// Grava os eventos pendentes numa transação e só então avisa os clientes, para quem buscar
    /// `events?after=` ao receber o aviso já achar o evento no banco.
    fn flush_events(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let events = std::mem::take(&mut self.pending);
        if let Err(e) = off_runtime(|| self.mgr.inner.store.append_events(&events)) {
            tracing::error!(task = %self.task.id, "falha ao gravar {} evento(s): {e:#}", events.len());
        }
        for event in events {
            self.mgr.publish(BusMessage::TaskEvent(event));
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

/// SIGTERM no grupo de processos (a CLI costuma ter filhos), SIGKILL após 5s.
async fn terminate(child: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // SAFETY: kill(2) com pid negativo sinaliza o grupo criado via process_group(0).
        unsafe {
            libc::kill(-(pid as i32), libc::SIGTERM);
        }
        if tokio::time::timeout(Duration::from_secs(5), child.wait())
            .await
            .is_ok()
        {
            return;
        }
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    let _ = child.kill().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn all_lines(input: &[u8], max: usize) -> Vec<Line> {
        // Leitor de 7 em 7 bytes: as linhas atravessam as leituras.
        let mut lines = CappedLines { reader: BufReader::with_capacity(7, input), max, buf: Vec::new(), dropped: 0 };
        let mut out = Vec::new();
        while let Some(line) = lines.next_line().await.unwrap() {
            out.push(line);
        }
        out
    }

    #[tokio::test]
    async fn linhas_com_teto_descartam_so_a_que_passa_do_limite() {
        let text = |s: &str| Line::Text(s.to_owned());
        let lines = all_lines(b"curta\r\n\numa linha comprida demais para caber\nfim sem quebra", 20).await;
        assert_eq!(lines, vec![text("curta"), text(""), Line::TooLong(36), text("fim sem quebra")]);
        // Bytes que não são UTF-8 não derrubam a leitura.
        assert_eq!(all_lines(b"ol\xff\n", 20).await, vec![text("ol\u{fffd}")]);
        assert_eq!(all_lines(b"", 20).await, vec![]);
        // Passou do teto e a saída acabou sem quebra de linha.
        assert_eq!(all_lines(&[b'x'; 50], 20).await, vec![Line::TooLong(50)]);
    }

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
