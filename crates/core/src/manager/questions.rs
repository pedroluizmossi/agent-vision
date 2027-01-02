//! As perguntas que o agent deixa para o usuário e continua trabalhando ([`crate::questions`]).
//!
//! - **Só a tarefa que fala com o usuário pergunta** ([`Manager::asks_user`]), e só nas próprias perguntas: quem chama é
//!   provado pelo token da tarefa no MCP. **Nenhuma ferramenta responde**: responder é a rota do token mestre.
//! - **A resposta é uma mensagem comum**: abre um turno na tarefa parada ou entra na fila da que está rodando. A pergunta fecha na mesma
//!   transação ([`Closing`]): não há resposta entregue com a pergunta aberta.
//! - A resposta do central que perdeu a permissão de conversar fica na fila, e para o agent a pergunta continua aberta
//!   ([`Manager::held_answers`]).
//! - **A resposta tirada da fila não vale** ([`Manager::unqueue_message`]): a pergunta reabre, na mesma gravação. Se o agent já a tinha lido,
//!   ela fecha de novo ([`Manager::answer_entered`]).
//! - Se o agent a lê antes, por `question_status` ou `question_wait`, ela sai da fila, para não chegar duas vezes. A que
//!   leva mais do que a ferramenta mostra (anexo, esforço, texto cortado) fica na fila. A do assistente ou de um bot lida
//!   assim entra na conversa mesmo assim, com o autor, no meio do turno ([`Manager::take_read_answers`], ADR 0114).
//! - O turno que acaba com pergunta aberta deixa a tarefa em `asking`, como o que termina com "Pergunta:": o trabalho não
//!   acabou.
//! - **Ignorar é só do usuário** ([`Manager::ignore_question`]), pela rota do token mestre. O agent trabalhando é avisado dentro do
//!   turno; o aviso que ele não leu sai da fila quando ele para, porque não abre turno ([`Manager::drop_ignored_notes`]).
//! - Fechada sem resposta a última pergunta de uma tarefa parada, vale o fim do turno que ela segurava: o item planejado, a
//!   revisão, o workflow e a encadeada seguem ([`Manager::close_question`]).
//! - Tudo sob `claims`, como a fila.

use std::time::Duration;

use uuid::Uuid;

use super::chat::MessageOptions;
use super::{Manager, ManagerError, Result};
use crate::model::{BusMessage, EventKind, QueuedMessage, Task, TaskStatus, WaitReason};
use crate::questions::{AgentQuestion, Closing, MAX_KEPT, MAX_OPEN, QuestionAnswer, QuestionInput, QuestionState};
use crate::store::off_runtime;

/// Espera máxima de `question_wait`: algumas CLIs cortam uma chamada de ferramenta em 60 s.
pub const MAX_WAIT: Duration = Duration::from_secs(50);

/// Como terminou uma espera de `question_wait`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionWait {
    Answered,
    Cancelled,
    /// O usuário ignorou a pergunta: a resposta não vem.
    Ignored,
    NoOpen,
    StillOpen,
}

fn conflict(message: String) -> ManagerError {
    ManagerError::Conflict(message)
}

fn find(task: &Task, number: u32) -> Result<&AgentQuestion> {
    task.questions.iter().find(|q| q.number == number).ok_or_else(|| ManagerError::Invalid(format!("esta tarefa não tem a pergunta #{number}")))
}

/// O que o agent trabalhando recebe de uma pergunta ignorada. O app reconhece o começo (`lib/daemon-notes.ts`).
fn ignored_note(question: &AgentQuestion) -> String {
    let text = question.text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("[agent-vision] O usuário ignorou a pergunta #{}: {text}\nA resposta não vem. Siga sem ela e não repita a pergunta.", question.number)
}

/// A resposta (ou o aviso de que ela não vem) espera na fila: o agent ainda não a viu.
fn unread(task: &Task, question: &AgentQuestion) -> bool {
    question.message.is_some_and(|m| task.queue.iter().any(|q| q.id == m))
}

/// O que vem antes da resposta na mensagem que a leva.
pub(super) fn answer_opening(number: u32, question: &str) -> String {
    format!("Resposta à pergunta #{number} (\"{question}\"): ")
}

impl Manager {
    /// As perguntas cuja resposta veio do central e não pode chegar ao agent agora (ADR 0126).
    fn held_answers(&self, task: &Task) -> Vec<u32> {
        if self.remote_held(task).is_none() {
            return Vec::new();
        }
        let waits = |q: &&AgentQuestion| {
            q.state == QuestionState::Answered && task.queue.iter().any(|m| m.remote && m.answers.as_ref().is_some_and(|a| a.number == q.number))
        };
        task.questions.iter().filter(waits).map(|q| q.number).collect()
    }

    fn change_questions(&self, id: Uuid, change: impl FnOnce(&mut Task)) -> Result<Task> {
        let (task, _) = self
            .inner
            .store
            .update_task(id, |task| {
                change(task);
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Uma pergunta aberta com o mesmo texto volta em vez de se repetir (`false`).
    pub fn create_question(&self, id: Uuid, input: QuestionInput) -> Result<(AgentQuestion, bool)> {
        let _claim = self.inner.claims.lock(id);
        let task = self.get_task(id)?;
        if !Self::asks_user(&task) {
            return Err(ManagerError::Invalid("esta tarefa não fala com o usuário".into()));
        }
        let number = task.questions.iter().map(|q| q.number).max().unwrap_or(0) + 1;
        let made = AgentQuestion::new(number, input).map_err(ManagerError::Invalid)?;
        if let Some(same) = task.questions.iter().find(|q| q.is_open() && q.text.eq_ignore_ascii_case(&made.text)) {
            return Ok((same.clone(), false));
        }
        let open: Vec<String> = task.questions.iter().filter(|q| q.is_open()).map(|q| format!("#{}", q.number)).collect();
        if open.len() >= MAX_OPEN {
            return Err(conflict(format!("já há {} perguntas abertas ({}): espere uma resposta ou cancele alguma", open.len(), open.join(", "))));
        }
        self.change_questions(id, |task| {
            task.questions.push(made.clone());
            while task.questions.len() > MAX_KEPT {
                let Some(oldest) = task.questions.iter().position(|q| !q.is_open()) else { break };
                task.questions.remove(oldest);
            }
        })?;
        Ok((made, true))
    }

    fn change_open(&self, id: Uuid, number: u32, change: impl FnOnce(&mut AgentQuestion) -> std::result::Result<(), String>) -> Result<AgentQuestion> {
        let _claim = self.inner.claims.lock(id);
        let mut question = find(&self.get_task(id)?, number)?.clone();
        if !question.is_open() {
            return Err(conflict(format!("a pergunta #{number} não está mais aberta")));
        }
        change(&mut question).map_err(ManagerError::Invalid)?;
        let saved = question.clone();
        self.change_questions(id, |task| {
            // [`Manager::answer_entered`] não usa `claims`, e a resposta que o agent leu vale mais.
            if let Some(slot) = task.questions.iter_mut().find(|q| q.number == number && q.is_open()) {
                *slot = saved;
            }
        })?;
        Ok(question)
    }

    pub fn recommend_answer(&self, id: Uuid, number: u32, option: &str, reason: Option<String>) -> Result<AgentQuestion> {
        self.change_open(id, number, |q| q.recommend(option, reason))
    }

    /// O agent desistiu da pergunta, com o motivo.
    pub fn cancel_question(&self, id: Uuid, number: u32, reason: Option<String>) -> Result<AgentQuestion> {
        let reason = reason.map(|r| r.trim().chars().take(300).collect()).filter(|r: &String| !r.is_empty());
        let task = self.close_question(id, number, |question| {
            question.state = QuestionState::Cancelled;
            question.answer = reason;
        })?;
        find(&task, number).cloned()
    }

    /// O usuário não vai responder à pergunta (ADR 0053). O agent trabalhando é avisado dentro do turno; parado, nenhum turno abre,
    /// e ele a vê ignorada se a consultar.
    pub fn ignore_question(&self, id: Uuid, number: u32) -> Result<Task> {
        self.close_question(id, number, |question| {
            question.state = QuestionState::Ignored;
            question.ignored_at = Some(chrono::Utc::now());
        })
    }

    /// Fecha sem resposta uma pergunta aberta. Se a tarefa está parada e era só isso que ela esperava, o turno que acabou
    /// perguntando passa a valer como o fim do trabalho.
    fn close_question(&self, id: Uuid, number: u32, change: impl FnOnce(&mut AgentQuestion)) -> Result<Task> {
        let claim = self.inner.claims.lock(id);
        let before = self.get_task(id)?;
        let mut question = find(&before, number)?.clone();
        if !question.is_open() {
            return Err(conflict(format!("a pergunta #{number} não está mais aberta")));
        }
        change(&mut question);
        // Quem já respondeu e só espera um comando está parado: avisar seria outra rodada do modelo.
        let working = !before.status.is_idle() && before.waiting != Some(WaitReason::Background);
        if question.state == QuestionState::Ignored && working {
            let options = MessageOptions { enter_turn: true, from_user: true, ..MessageOptions::default() };
            match self.queue_locked(id, ignored_note(&question), options) {
                Ok(sent) => question.message = sent.queue.iter().map(|q| q.id).find(|item| !before.queue.iter().any(|q| q.id == *item)),
                // Com a fila cheia a pergunta fecha do mesmo jeito: `question_status` conta.
                Err(e) => tracing::warn!(task = %id, "o agent não foi avisado da pergunta ignorada: {e}"),
            }
        }
        let mut task = self.change_questions(id, |task| {
            if let Some(slot) = task.questions.iter_mut().find(|q| q.number == number && q.is_open()) {
                *slot = question;
            }
            if task.status.is_idle() && task.asking && !task.still_asks(task.summary.as_deref()) {
                task.asking = false;
            }
        })?;
        let released = before.asking && !task.asking && task.status.succeeded() && task.closed_at.is_none() && !self.engaged(id);
        if !released {
            return Ok(task);
        }
        if let Err(e) = self.release_work(id) {
            tracing::warn!(task = %id, "o item que esperava a resposta não voltou a andar: {e}");
        }
        let status = task.status;
        let done = self.close_locked(&mut task, status, None);
        drop(claim);
        self.turn_ended(&task, done);
        self.get_task(id)
    }

    /// Tira da fila os avisos de pergunta ignorada que o agent não leu: com ele parado, um aviso não abre turno.
    pub(super) fn drop_ignored_notes(&self, id: Uuid) {
        let note = |task: &Task, item: Uuid| task.questions.iter().any(|q| q.state == QuestionState::Ignored && q.message == Some(item));
        let Ok(task) = self.get_task(id) else { return };
        for item in task.queue.iter().map(|q| q.id).filter(|item| note(&task, *item)) {
            self.remove_queued(id, item);
        }
    }

    /// A resposta do usuário. Se a mensagem não pode ser entregue (worktree encerrada), a pergunta continua aberta e o erro volta.
    pub fn answer_question(&self, id: Uuid, number: u32, answer: &QuestionAnswer) -> Result<Task> {
        self.answer_question_with(id, number, answer, MessageOptions::default())
    }

    /// [`Manager::answer_question`] com o que acompanha uma mensagem da conversa. Autonomia e modelo só valem no envio
    /// imediato, como em [`Manager::send_message_with`]: com a tarefa ocupada, `Busy`.
    pub fn answer_question_with(&self, id: Uuid, number: u32, answer: &QuestionAnswer, mut options: MessageOptions) -> Result<Task> {
        let _claim = self.inner.claims.lock(id);
        let before = self.get_task(id)?;
        let question = find(&before, number)?;
        if !question.is_open() {
            return Err(conflict(format!("a pergunta #{number} não está mais aberta")));
        }
        let text = match question.answer_text(answer) {
            Err(_) if !options.attachments.is_empty() && answer.option.is_none() => "veja o anexo".to_owned(),
            text => text.map_err(ManagerError::Invalid)?,
        };
        let extra = !options.attachments.is_empty() || options.effort.is_some() || options.note.is_some();
        let prompt = options.with_note(format!("{}{text}", answer_opening(number, &question.text)));
        options.closes = Some(Closing { number, text, author: options.author.clone(), extra });
        if before.status.is_idle() && !self.engaged(id) {
            self.send_in_order(id, prompt, options)
        } else if options.autonomy.is_some() || options.model.is_some() {
            Err(ManagerError::Busy(id))
        } else {
            self.queue_locked(id, prompt, options)
        }
    }

    /// As perguntas da tarefa para o agent (todas, ou só a `number`). As respostas que ainda esperavam na fila saem dela:
    /// ele as lê agora.
    pub fn read_questions(&self, id: Uuid, number: Option<u32>) -> Result<Vec<AgentQuestion>> {
        let _claim = self.inner.claims.lock(id);
        let mut task = self.get_task(id)?;
        if let Some(number) = number {
            find(&task, number)?;
        }
        let wanted = |q: &AgentQuestion| number.is_none_or(|n| n == q.number);
        let held = self.held_answers(&task);
        let read: Vec<Uuid> = task.questions.iter().filter(|q| wanted(q) && unread(&task, q) && !held.contains(&q.number)).filter_map(|q| q.message).collect();
        // A que leva mais do que a ferramenta mostra continua na fila, mas a resposta já foi lida: tirá-la de lá não reabre a pergunta.
        let seen: Vec<u32> = task.questions.iter().filter(|q| wanted(q) && !q.is_open() && !held.contains(&q.number)).map(|q| q.number).collect();
        let answers_seen = |m: &QueuedMessage| m.answers.as_ref().is_some_and(|a| seen.contains(&a.number));
        if !read.is_empty() || task.queue.iter().any(answers_seen) {
            // Sem isto, nada na conversa diria que não foi o usuário quem respondeu.
            let authored: Vec<EventKind> = task.queue.iter().filter(|q| read.contains(&q.id) && q.author.is_some()).map(|q| EventKind::UserMessage {
                text: q.text.clone(), attachments: Vec::new(), message_id: None, from: q.from, author: q.author.clone(), by_tool: true,
            }).collect();
            read.iter().for_each(|item| self.forget_send_now(id, *item));
            task = self.change_questions(id, |task| {
                // A resposta entra no turno agora, como uma mensagem.
                task.asked_by_user &= task.queue.iter().all(|q| q.from_user || !read.contains(&q.id));
                task.queue.retain(|q| !read.contains(&q.id));
                task.queue.iter_mut().filter(|m| answers_seen(m)).for_each(|m| m.answers = None);
            })?;
            if !authored.is_empty() {
                self.inner.read_answers.lock().unwrap().entry(id).or_default().extend(authored);
            }
        }
        let shown = |mut q: AgentQuestion| {
            if held.contains(&q.number) {
                (q.state, q.answer, q.author, q.message) = (QuestionState::Open, None, None, None);
            }
            q
        };
        Ok(task.questions.into_iter().filter(wanted).map(shown).collect())
    }

    /// O agent leu no meio do turno a mensagem `item`. Se ela leva uma resposta que o usuário tirou da fila tarde demais, a pergunta que
    /// reabriu fecha com ela.
    pub(super) fn answer_entered(&self, id: Uuid, item: &QueuedMessage) {
        let Some(answer) = &item.answers else { return };
        let closed = self.inner.store.update_task(id, |task| {
            let Some(question) = task.questions.iter_mut().find(|q| q.number == answer.number && q.is_open()) else { return false };
            question.answered(&answer.text);
            question.author = item.author.clone();
            true
        });
        match closed {
            Ok(Some((task, true))) => self.publish(BusMessage::TaskUpdated(task)),
            Ok(_) => {}
            Err(e) => tracing::warn!(task = %id, "não deu para fechar a pergunta que o agent já tem respondida: {e:#}"),
        }
    }

    /// As respostas de outro autor que o agent leu por uma ferramenta e ainda não estão no log. Quem as grava é quem numera os
    /// eventos do turno.
    pub(super) fn take_read_answers(&self, id: Uuid) -> Vec<EventKind> {
        self.inner.read_answers.lock().unwrap().remove(&id).unwrap_or_default()
    }

    /// Espera uma resposta (da `number`, ou de qualquer uma que o agent ainda não leu) até `wait`, no máximo [`MAX_WAIT`].
    /// Devolve as que fecharam, já lidas.
    pub async fn wait_question(&self, id: Uuid, number: Option<u32>, wait: Duration) -> Result<(QuestionWait, Vec<AgentQuestion>)> {
        let mut bus = self.subscribe();
        let deadline = tokio::time::Instant::now() + wait.min(MAX_WAIT);
        let mut task = off_runtime(|| self.get_task(id))?;
        let watched: Vec<u32> = match number {
            Some(number) => vec![find(&task, number)?.number],
            None => task.questions.iter().filter(|q| q.is_open() || unread(&task, q)).map(|q| q.number).collect(),
        };
        if watched.is_empty() {
            return Ok((QuestionWait::NoOpen, Vec::new()));
        }
        let closed = |task: &Task| -> Vec<u32> {
            let held = self.held_answers(task);
            task.questions.iter().filter(|q| watched.contains(&q.number) && !q.is_open() && !held.contains(&q.number)).map(|q| q.number).collect()
        };
        // Até a resposta, este turno só espera o usuário: não segura o computador acordado.
        let _awaiting = self.inner.awake.awaiting_user(id);
        let read = loop {
            let mut read = Vec::new();
            for number in off_runtime(|| closed(&task)) {
                read.extend(off_runtime(|| self.read_questions(id, Some(number)))?);
            }
            // O usuário pode tirar a resposta da fila antes desta leitura: a pergunta reabriu, e a espera continua.
            read.retain(|q| !q.is_open());
            if !read.is_empty() {
                break read;
            }
            if matches!(task.status, TaskStatus::Cancelled | TaskStatus::Failed) || task.closed_at.is_some() {
                return Ok((QuestionWait::StillOpen, Vec::new()));
            }
            let changed = async {
                loop {
                    match bus.recv().await {
                        Ok(BusMessage::TaskUpdated(t)) if t.id == id => return,
                        Ok(BusMessage::TaskDeleted(deleted)) if deleted == id => return,
                        Ok(_) => {}
                        // Perdeu mensagens, ou o barramento fechou: relê, sem girar em falso.
                        Err(_) => return tokio::time::sleep(Duration::from_millis(200)).await,
                    }
                }
            };
            if tokio::time::timeout_at(deadline, changed).await.is_err() {
                return Ok((QuestionWait::StillOpen, Vec::new()));
            }
            task = off_runtime(|| self.get_task(id))?;
        };
        let any = |state| read.iter().any(|q| q.state == state);
        let outcome = if any(QuestionState::Answered) {
            QuestionWait::Answered
        } else if any(QuestionState::Ignored) {
            QuestionWait::Ignored
        } else {
            QuestionWait::Cancelled
        };
        Ok((outcome, read))
    }

    /// [`Task::still_asks`] com as perguntas de agora: quem grava o andamento tem uma cópia antiga delas.
    pub(super) fn still_asks(&self, id: Uuid, text: Option<&str>) -> bool {
        self.get_task(id).map_or_else(|_| text.is_some_and(crate::model::asks_question), |task| task.still_asks(text))
    }

    /// Se a tarefa tem pergunta aberta: o fim do turno não é o fim do trabalho. Lida do banco, porque quem grava o
    /// andamento tem uma cópia antiga dela.
    pub(super) fn has_open_question(&self, id: Uuid) -> bool {
        self.get_task(id).is_ok_and(|task| task.questions.iter().any(AgentQuestion::is_open))
    }
}
