//! Turno de uma tarefa aberta no terminal (ADR 0019). A CLI roda interativa, num PTY do daemon, e
//! recebe o mesmo MCP do chat; enquanto o terminal está aberto, a tarefa conta como rodando:
//!
//! - **Um turno de verdade.** Abrir o terminal soma um turno (`turns + 1`), emite o token da tarefa e
//!   põe a tarefa no mapa `running`. O chat enfileira as mensagens (`Task.queue`) em vez de retomar a
//!   mesma sessão ao mesmo tempo, e `cancel` fecha o terminal pelo mesmo canal do runner.
//! - **O fim fecha como o runner.** Fechar o terminal derruba o token, aplica a declaração do item
//!   planejado ([`Manager::finish_work`]) e leva as entregas de subtarefas e a fila da conversa.
//! - **A conversa vem do mesmo arquivo.** A cada passada ([`Manager::sync_terminal_turn`]) o trecho novo
//!   vira eventos da tarefa, entre dois [`EventKind::Terminal`], para a tela separar o que veio do terminal.
//! - **O custo vem do arquivo da sessão.** A saída de um PTY é tela, não JSON: o uso do turno é lido do
//!   arquivo que a própria CLI grava (`session_stats::parse_lines`), só o trecho escrito depois da
//!   abertura, e precificado como no runner. O leitor de sessões deixa as sessões das tarefas de fora,
//!   então nada conta em dobro.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use tokio::sync::oneshot;
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::model::{BusMessage, EventKind, MessageOrigin, Task, TaskEvent, TaskStatus, WorktreeState};
use crate::session_stats::{ParseState, parse_lines};
use crate::sessions::ConversationKind;
use crate::store::off_runtime;

/// O que o daemon passa à CLI interativa da tarefa.
pub struct TerminalTurn {
    /// Vão antes dos argumentos que retomam a sessão.
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Dispara quando a tarefa é cancelada: o daemon fecha o terminal.
    pub cancel: oneshot::Receiver<()>,
}

/// Turno aberto: o token e até onde o arquivo da sessão já foi lido.
pub(super) struct TerminalMark {
    token: Option<String>,
    /// Derrubado no fim do turno: uma passada atrasada não grava mais nada.
    closed: bool,
    pid: Option<u32>,
    opened_at: DateTime<Utc>,
    /// A branch da pasta na abertura.
    branch: Option<String>,
    #[cfg(windows)]
    last_probe: Option<std::time::Instant>,
    session: String,
    file: Option<PathBuf>,
    offset: u64,
    state: ParseState,
    /// Parcelas de uso já gravadas neste turno.
    parts: usize,
    models: HashSet<String>,
    seq: u64,
    /// Eventos que ainda não entraram no banco (uma gravação que falhou tenta de novo).
    pending: Vec<TaskEvent>,
    last_text: Option<String>,
}

pub(super) type SharedMark = Arc<tokio::sync::Mutex<TerminalMark>>;

impl TerminalMark {
    fn push(&mut self, task: Uuid, ts: DateTime<Utc>, kind: EventKind) {
        self.seq += 1;
        self.pending.push(TaskEvent { task_id: task, seq: self.seq, ts, kind });
    }

    /// Passa a seguir `file`. O que ele já tinha antes da abertura não é deste turno: entra só no estado.
    fn follow(&mut self, agent: crate::AgentKind, file: PathBuf) {
        self.state = ParseState::default();
        self.offset = 0;
        // Contado nos bytes do arquivo: o texto convertido (`from_utf8_lossy`) muda de tamanho com um byte
        // inválido, e o offset seguinte começaria no meio de uma linha.
        let (before, kept) = match read_bytes(&file, 0) {
            Some(bytes) => {
                let mut kept = 0;
                for line in bytes.split_inclusive(|b| *b == b'\n') {
                    if line_time(&String::from_utf8_lossy(line)).is_some_and(|at| at >= self.opened_at) { break }
                    kept += line.len();
                }
                let text = String::from_utf8_lossy(&bytes[..kept]).into_owned();
                // Um arquivo só com linhas novas (sem nenhuma anterior com horário) entra inteiro.
                if text.lines().any(|l| line_time(l).is_some()) { (text, kept) } else { (String::new(), 0) }
            }
            None => (String::new(), 0),
        };
        self.offset = kept as u64;
        parse_lines(agent, &before, &mut self.state);
        self.file = Some(file);
    }
}

fn line_time(line: &str) -> Option<DateTime<Utc>> {
    let row: serde_json::Value = serde_json::from_str(line).ok()?;
    row["timestamp"].as_str()?.parse().ok()
}

/// O arquivo nasceu depois da abertura do terminal (o `/clear` de dentro dele). Uma sessão antiga
/// escolhida por `/resume` pode ser de outra conversa e não é adotada.
fn born_after(file: &Path, opened: DateTime<Utc>) -> bool {
    read_from(file, 0).and_then(|(text, _)| text.lines().find_map(line_time)).is_some_and(|at| at >= opened)
}

/// Lê `file` a partir de `offset`, só até a última linha completa.
fn read_from(file: &std::path::Path, offset: u64) -> Option<(String, u64)> {
    let bytes = read_bytes(file, offset)?;
    Some((String::from_utf8_lossy(&bytes).into_owned(), offset + bytes.len() as u64))
}

/// Os bytes de `file` a partir de `offset`, só até a última linha completa.
fn read_bytes(file: &std::path::Path, offset: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(file).ok()?;
    let len = f.metadata().ok()?.len();
    if len < offset { return None; }
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let complete = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    bytes.truncate(complete);
    Some(bytes)
}

/// Um turno aberto no terminal, para os testes de outros módulos.
#[cfg(test)]
pub(super) fn test_mark() -> SharedMark {
    Arc::new(tokio::sync::Mutex::new(TerminalMark {
        #[cfg(windows)]
        last_probe: None,
        token: None, closed: false, pid: None, opened_at: Utc::now(), branch: None, session: String::new(), file: None, offset: 0,
        state: ParseState::default(), parts: 0, models: HashSet::new(), seq: 0, pending: Vec::new(), last_text: None,
    }))
}

impl Manager {
    /// Abre um turno da tarefa no terminal. `Ok(None)`: a tarefa não pode retomar agora (sem sessão ou
    /// com a worktree encerrada) e o terminal abre só a sessão. Item já entregue não impede: `report_work`
    /// continua recusando declarar de novo, e `send_to_child` não desfaz o aceite do usuário.
    pub fn begin_terminal_turn(&self, id: Uuid) -> Result<Option<TerminalTurn>> {
        let _claim = self.inner.claims.lock(id);
        let mut task = self.get_task(id)?;
        if !task.status.is_idle() || self.engaged(id) {
            return Err(ManagerError::Busy(id));
        }
        // Duas CLIs na mesma sessão, nunca: o processo vivo da tarefa (ADR 0028) fecha antes do PTY abrir.
        self.close_live(id, super::live::Close::Terminal);
        let Some(session) = task.session_id.clone() else { return Ok(None) };
        if task.worktree.as_ref().is_some_and(|w| w.state != WorktreeState::Active) {
            return Ok(None);
        }
        let mut mark = TerminalMark {
            #[cfg(windows)]
            last_probe: None,
            token: None, closed: false, pid: None, opened_at: Utc::now(), branch: super::turn_notes::branch_now(&task), session, file: None, offset: 0,
            state: ParseState::default(), parts: 0, models: HashSet::new(), seq: self.inner.store.last_seq(id)?,
            pending: Vec::new(), last_text: None,
        };
        if let Some(file) = self.terminal_file(&task, &mark.session) {
            // Na abertura tudo o que está no arquivo é anterior.
            if let Some((text, end)) = read_from(&file, 0) {
                parse_lines(task.spec.agent, &text, &mut mark.state);
                mark.offset = end;
            }
            mark.file = Some(file);
        }
        mark.push(id, mark.opened_at, EventKind::Terminal { open: true });
        task.turns += 1;
        let orchestration = self.orchestration_for(&task);
        let (mut args, env) = orchestration.as_ref()
            .map(|o| crate::adapters::interactive_tools(task.spec.agent, o))
            .unwrap_or_default();
        args.extend(crate::adapters::shared_dir_args(&task.spec));
        if task.spec.agent == crate::AgentKind::Agy {
            args.extend(crate::adapters::agy::rules_args(&self.attachments_dir(id)));
        }
        mark.token = orchestration.map(|o| o.token);
        let token = mark.token.clone();
        task.status = TaskStatus::Running;
        task.finished_at = None;
        task.exit_code = None;
        task.failure = None;
        task.interrupted = false;
        task.limit_resume = None;
        task.marks.limit_resumes = 0;
        task.waiting = None;
        // A pergunta era do turno anterior; este pode ser a resposta.
        task.asking = false;
        if let Some(wt) = &mut task.worktree {
            wt.delivery = None;
        }
        let opened = std::mem::take(&mut mark.pending);
        let (tx, cancel) = oneshot::channel();
        self.inner.running.lock().unwrap().insert(id, tx);
        let saved = self.inner.store.append_events(&opened).and_then(|()| self.inner.store.save_task_state(&mut task));
        if let Err(error) = saved {
            self.inner.running.lock().unwrap().remove(&id);
            if let Some(token) = &token { self.drop_task_token(id, token); }
            return Err(error.into());
        }
        self.inner.terminal_turns.lock().unwrap().insert(id, Arc::new(tokio::sync::Mutex::new(mark)));
        for event in opened { self.publish(BusMessage::TaskEvent(event)); }
        self.publish(BusMessage::TaskUpdated(task));
        // No terminal quem escreve é o usuário.
        self.set_asked_by_user(id, true);
        if let Err(error) = self.begin_work(id, true) {
            tracing::error!(task = %id, %error, "não foi possível registrar o início do trabalho no terminal");
        }
        let mut env = env;
        env.push((crate::adapters::TASK_ENV.to_owned(), "1".to_owned()));
        Ok(Some(TerminalTurn { args, env, cancel }))
    }

    /// A sessão é do Code Mode do Claude Code, que só a retoma com ele ligado. Lê o arquivo: fora do runtime.
    pub fn session_code_mode(&self, agent: crate::AgentKind, session: &str, claude_home: Option<&Path>) -> bool {
        agent == crate::AgentKind::ClaudeCode
            && self.homes()
                .and_then(|homes| crate::sessions::session_file(&homes, agent, session, claude_home))
                .is_some_and(|file| crate::sessions::claude_code_mode(&file))
    }

    pub(super) fn terminal_file(&self, task: &Task, session: &str) -> Option<PathBuf> {
        let account = task.spec.account.as_deref().and_then(|a| self.claude_home_for(a));
        crate::sessions::session_file(&self.homes()?, task.spec.agent, session, account.as_deref())
    }

    /// O processo da CLI do terminal, para notar quando ela troca de sessão (`/clear`).
    pub async fn set_terminal_pid(&self, id: Uuid, pid: u32) {
        let mark = self.inner.terminal_turns.lock().unwrap().get(&id).cloned();
        if let Some(mark) = mark { mark.lock().await.pid = Some(pid); }
    }

    /// Uma passada: grava na tarefa o que a CLI escreveu desde a anterior. `false`: o turno já fechou.
    pub async fn sync_terminal_turn(&self, id: Uuid) -> bool {
        let mark = self.inner.terminal_turns.lock().unwrap().get(&id).cloned();
        let Some(mark) = mark else { return false };
        let mut mark = mark.lock().await;
        if mark.closed { return false }
        self.sync_mark(id, &mut mark).await;
        true
    }

    async fn sync_mark(&self, id: Uuid, mark: &mut TerminalMark) {
        let Ok(task) = self.get_task(id) else { return };
        self.read_terminal(&task, mark).await;
        let account = task.spec.account.as_deref().and_then(|a| self.claude_home_for(a));
        let current = mark.pid.zip(self.homes()).and_then(|(pid, homes)| {
            #[cfg(windows)]
            if matches!(task.spec.agent, crate::AgentKind::Codex | crate::AgentKind::Omp) {
                if mark.last_probe.is_some_and(|last| last.elapsed().as_secs() < 2) { return None }
                mark.last_probe = Some(std::time::Instant::now());
                let file = mark.file.as_deref()?;
                return off_runtime(|| crate::sessions::windows::changed_session(
                    &homes, task.spec.agent, pid, file, mark.opened_at.timestamp_millis(),
                ));
            }
            crate::sessions::process_session(&homes, task.spec.agent, pid, account.as_deref())
        });
        if let Some(session) = current.filter(|s| *s != mark.session)
            && let Some(file) = self.terminal_file(&task, &session).filter(|f| born_after(f, mark.opened_at))
            && let Ok(mut task) = self.get_task(id)
        {
            task.session_id = Some(session.clone());
            if let Err(error) = off_runtime(|| self.inner.store.save_new_task_session(&mut task)) {
                tracing::error!(task = %id, "falha ao gravar a sessão nova do terminal: {error:#}");
                return;
            }
            mark.session = session;
            mark.file = Some(file);
            mark.offset = 0;
            mark.state = ParseState::default();
            self.publish(BusMessage::TaskUpdated(task.clone()));
            self.read_terminal(&task, mark).await;
        }
    }

    /// Lê o trecho novo: o uso e a conversa. A posição só avança com o uso gravado; os eventos têm
    /// numeração própria e ficam pendentes até entrarem no banco, então nada duplica.
    async fn read_terminal(&self, task: &Task, mark: &mut TerminalMark) {
        if mark.file.is_none() && let Some(file) = self.terminal_file(task, &mark.session) {
            mark.follow(task.spec.agent, file);
        }
        if let Some((text, end)) = mark.file.as_deref().and_then(|f| read_from(f, mark.offset)).filter(|(text, _)| !text.is_empty()) {
            let mut state = mark.state.clone();
            let usage = self.terminal_usage(task, &text, &mut state).await;
            let events = crate::sessions::chunk_events(task.spec.agent, &mark.session, &text);
            let last = events.iter().rev().find_map(|e| match e.kind() {
                ConversationKind::Message { text } => Some(text.clone()),
                _ => None,
            });
            let Ok(mut task) = self.get_task(task.id) else { return };
            let mut models = mark.models.clone();
            {
                let mut seen: HashSet<&str> = mark.models.iter().map(String::as_str).collect();
                for u in &usage {
                    let model = u.model.as_deref().unwrap_or_default();
                    let tokens = u.tokens.unwrap_or_default();
                    super::runner::add_to_task(&mut task, model, tokens, &u.money, u.money.reported_usd, &mut seen);
                    task.tokens = Some(task.tokens.unwrap_or_default() + tokens);
                    // Entra no acumulado da sessão: os tokens são exatos; o custo, só a CLI sabe.
                    if let Some(meter) = task.meter.as_mut().filter(|m| m.session == mark.session) {
                        meter.cost_usd = None;
                        meter.tokens = meter.tokens.map(|sum| sum + tokens);
                    }
                    models.insert(model.to_owned());
                    if !model.is_empty() { task.model_used = Some(model.to_owned()); }
                }
            }
            if let Some(effort) = crate::sessions::chunk_effort(&text, task.spec.agent) { task.effort_used = Some(effort); }
            if last.is_some() { task.summary.clone_from(&last); }
            if !usage.is_empty() || last.is_some() {
                if let Err(error) = off_runtime(|| self.inner.store.save_task_with_turn(&mut task, mark.parts, &usage)) {
                    tracing::error!(task = %task.id, "falha ao gravar o uso do terminal: {error:#}");
                    return;
                }
                self.publish(BusMessage::TaskUpdated(task.clone()));
            }
            mark.parts += usage.len();
            mark.models = models;
            mark.state = state;
            mark.offset = end;
            if last.is_some() { mark.last_text = last; }
            for event in events {
                let at = event.at().unwrap_or_else(Utc::now);
                let kind = match event.kind().clone() {
                    ConversationKind::UserMessage { text } => {
                        // No terminal quem digita é o usuário, menos no que uma marca diz ser de outro.
                        let read = crate::message_reader::read(&text);
                        EventKind::UserMessage {
                            text: read.text, parts: read.parts, origin: read.origin.or(Some(MessageOrigin::User)), plugin: None, attachments: Vec::new(),
                            message_id: None, from: None, author: None, by_tool: false,
                        }
                    }
                    ConversationKind::Message { text } => EventKind::Message { text },
                    ConversationKind::Thinking { text } if text.trim().is_empty() => continue,
                    ConversationKind::Thinking { text } => EventKind::Thinking { text },
                    ConversationKind::Script { id, title } => EventKind::Script { id, title },
                    ConversationKind::ToolCall { id, name, input, script } => EventKind::ToolCall { id: Some(id), name, input, parent: None, script, full_content: None },
                    ConversationKind::ToolResult { id, output, is_error, patch } => {
                        let (output, full_chars) = crate::adapters::truncate(&output);
                        EventKind::ToolResult { id: Some(id), output, is_error, full_chars, parent: None, images: Vec::new(), patch }
                    }
                };
                mark.push(task.id, at, kind);
            }
            for kind in self.take_read_answers(task.id) {
                mark.push(task.id, Utc::now(), kind);
            }
        }
        self.flush_terminal(mark);
    }

    fn flush_terminal(&self, mark: &mut TerminalMark) {
        if mark.pending.is_empty() { return }
        if let Err(error) = off_runtime(|| self.inner.store.append_events(&mark.pending)) {
            tracing::error!("falha ao gravar a conversa do terminal: {error:#}");
            return;
        }
        for event in std::mem::take(&mut mark.pending) { self.publish(BusMessage::TaskEvent(event)); }
    }

    /// Fecha o turno do terminal: o processo saiu (`cancelled` quando foi por `cancel`).
    pub async fn end_terminal_turn(&self, id: Uuid, exit_code: Option<i32>, cancelled: bool) {
        let shared = self.inner.terminal_turns.lock().unwrap().remove(&id);
        let Some(shared) = shared else { return };
        let mut mark = shared.lock().await;
        mark.closed = true;
        if let Some(token) = &mark.token {
            self.drop_task_token(id, token);
        }
        self.sync_mark(id, &mut mark).await;
        if let Some(text) = mark.last_text.clone() {
            mark.push(id, Utc::now(), EventKind::Result { text: Some(text), is_error: false, cost_usd: None, duration_ms: None, tokens: None, model: None, stop: None,
                by_model: Vec::new(), cumulative: Default::default() });
        }
        mark.push(id, Utc::now(), EventKind::Terminal { open: false });
        self.flush_terminal(&mut mark);
        // Só agora a tarefa deixa de contar como rodando: um turno do chat não numera eventos junto.
        let Ok(mut task) = self.get_task(id) else {
            self.inner.running.lock().unwrap().remove(&id);
            return;
        };
        task.finished_at = Some(Utc::now());
        task.exit_code = exit_code;
        let status = if cancelled { TaskStatus::Cancelled } else { TaskStatus::Completed };
        // O `summary` só muda quando o terminal escreveu: a pergunta é a do texto deste turno.
        task.asking = !cancelled && task.still_asks(mark.last_text.as_deref());
        off_runtime(|| super::turn_notes::mark_branch(&mut task, mark.branch.as_deref()));
        self.close_turn(&mut task, status, None, false);
        if self.stopping() { return; }
        // Olhar a tarefa no terminal não pede outra revisão automática.
        off_runtime(|| self.turn_ended(&task, false));
    }

    /// O uso que a CLI gravou na sessão no trecho, precificado como no runner.
    async fn terminal_usage(&self, task: &Task, text: &str, state: &mut ParseState) -> Vec<crate::store::TurnUsage> {
        let agent = task.spec.agent;
        let samples = parse_lines(agent, text, state).usage;
        let attribution = off_runtime(|| self.inner.store.work_attribution(task.id, task.root_id)).unwrap_or_default();
        let configured = task.spec.model.clone().filter(|m| !m.trim().is_empty());
        let mut out = Vec::new();
        for sample in samples {
            let model = sample.model.clone().or_else(|| state.model.clone()).or_else(|| configured.clone());
            let name = model.as_deref().unwrap_or_default();
            let tokens = sample.tokens.unwrap_or_default();
            let price = if sample.tokens.is_some() && sample.reported_usd.is_none() && !name.is_empty() {
                self.model_price(agent, name).await
            } else { None };
            let subscription = self.subscription(agent, sample.plan.as_deref());
            let money = crate::store::UsageMoney::observed(crate::cost::UsageInput {
                agent, model: name, tokens: &tokens, reported_usd: sample.reported_usd, subscription, price,
            });
            out.push(crate::store::TurnUsage {
                at: sample.at, first_at: Some(sample.at), last_at: sample.at, active_seconds: None,
                model, provider: sample.provider, plan: sample.plan, tokens: sample.tokens, money, attribution,
                partial: sample.tokens.is_none(),
            });
        }
        out
    }

    /// Tarefas com um turno aberto no terminal agora.
    pub fn terminal_turns(&self) -> Vec<Uuid> {
        self.inner.terminal_turns.lock().unwrap().keys().copied().collect()
    }
}
