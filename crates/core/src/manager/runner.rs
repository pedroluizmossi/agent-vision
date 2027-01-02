//! Execução de um turno de uma tarefa ([`Runner`]).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use chrono::Utc;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{broadcast, mpsc, oneshot};
use uuid::Uuid;

use crate::adapters::claude::session::{self, Control, Frame, Lifecycle, Reconcile};
use crate::adapters::live::SendNow;
use crate::adapters::{self, Invocation, ParseState, Turn};
use crate::process::{CappedLines, Line, Spawned};
use crate::model::{BusMessage, EventKind, MessageAuthor, MessageOrigin, PermissionBy, QueuedMessage, SettingChange, Task, TaskEvent, TaskSpec, TaskStatus, TurnSetting, WaitReason};

use super::Manager;
use super::live::{self, Close, LiveHandle, Out, Reserve};
use crate::store::deliveries::TurnStart;
use crate::store::off_runtime;

/// A escolha do usuário sobre a volta depois do limite, feita com a tarefa parada numa falha e um comando em segundo plano.
enum HeldChoice {
    /// Pediu para continuar quando o limite renovar.
    Asked(crate::model::LimitResume),
    /// Desmarcou a volta, ou levou a conversa para outro agent.
    Dropped,
}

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
    /// O aviso do que o `.worktreeinclude` levou para a worktree, ainda fora do log.
    included: Option<String>,
    /// O item planejado aceitou o fim do turno (`finish_work`).
    work_done: bool,
    /// Num turno que corrige um painel, o resultado que a tarefa já tinha.
    before_fix: Option<Option<String>>,
    /// A correção do painel não terminou: a tarefa voltou ao que era.
    fix_failed: bool,
    /// O turno já viu o pedido de cancelar, e o fim dele o leva em conta.
    cancel_seen: bool,
    /// O turno leva entregas e a CLI ainda não escreveu nada.
    unconfirmed: bool,
    /// O turno foi aberto pela CLI da sessão viva, sem mensagem (`Manager::open_cli_turn`): não espera nada, só lê.
    cli_turn: bool,
    /// O turno rodou num processo vivo: o token do MCP é do processo e não cai com o turno.
    keeps_token: bool,
    /// Só uma retomada do plano pode repetir a abertura, antes de qualquer trabalho.
    recoverable: bool,
    /// A última lista de comandos em segundo plano mostrada tinha algum.
    listed: bool,
    recovering: bool,
    missing_session: bool,
    /// Os scripts do Code Mode sem título ainda e quantas vezes ele foi procurado, os já vistos e a última busca.
    scripts: Vec<(String, u8)>,
    scripts_seen: std::collections::HashSet<String>,
    scripts_tried: Option<std::time::Instant>,
    /// Quantas vezes o esforço do turno ainda é procurado no histórico, a última busca e desde quando o que está lá conta.
    effort_tries: u8,
    effort_tried: Option<std::time::Instant>,
    effort_since: chrono::DateTime<Utc>,
    /// A CLI informou o contexto neste turno.
    context_seen: bool,
    /// As medidas do contexto neste turno, para o histórico ([`crate::turn_context`]).
    meter: crate::turn_context::Meter,
    /// O que ocupava o contexto no fim do turno, já perguntado à CLI. A resposta entra na linha do turno, que não a espera.
    context_groups: Option<tokio::task::JoinHandle<Option<Vec<crate::turn_context::ContextGroup>>>>,
    /// As janelas do plano que o provedor recusou, sem o agent ter voltado a trabalhar depois disso.
    rejected: Vec<crate::model::UsageLimit>,
    /// A volta depois do limite já foi marcada, com o segundo plano ainda rodando.
    planned_resume: bool,
    /// O que o usuário escolheu na pausa de uma falha, enquanto roda o turno que a CLI abriu sozinha depois dela.
    held_choice: Option<HeldChoice>,
    /// As marcas da mensagem que foi à CLI com os avisos, até a CLI a receber (ADR 0105).
    told: Option<crate::turn_notes::TurnMarks>,
    /// O que uma revisão leva depois do pedido: o diff, os critérios e como terminar.
    review: String,
    /// A mensagem que foi com referências cortadas: o número dela no log, o texto que foi e o inteiro ([`Self::restore_cut`]).
    cut: Option<(u64, String, String)>,
    /// A branch da pasta quando o agent começou a trabalhar. `None`: ele está parado, ou nada foi à CLI.
    start_branch: Option<Option<String>>,
    /// O prazo do cache e o limite de compactação (ADRs 0028 e 0075), lidos no começo do turno: vão em toda invocação.
    tuning: adapters::Tuning,
}

/// Buscas do esforço no meio do turno: a CLI grava o histórico um instante depois de falar. O fim do turno é a última chance.
const EFFORT_TRIES: u8 = 8;

/// Linhas da CLI já disponíveis que entram numa mesma transação.
const EVENT_BATCH: usize = 64;
/// Quanto uma chamada de script roda antes de a tarefa dizer que o agent está livre: as curtas acabam antes, e o estado
/// piscaria.
const SCRIPT_CALL_LONG: Duration = Duration::from_secs(3);
/// De quanto em quanto tempo o histórico é relido enquanto uma dessas chamadas roda.
const SCRIPT_CHECK: Duration = Duration::from_secs(2);

/// Maior linha que o `Runner` guarda da saída de uma CLI. O que passa disso é lido e descartado, sem
/// ficar na memória; nenhum evento legítimo chega perto (uma imagem em base64 fica em poucos MB).
pub(super) const MAX_LINE_BYTES: usize = 32 << 20;

/// Prazo entre o `SIGTERM` e o `SIGKILL` ao encerrar a CLI. Na sessão viva, também o prazo do `result` depois do
/// `interrupt` e o da saída depois do `end_session`.
pub(super) const TERMINATE_GRACE: Duration = Duration::from_secs(5);
/// Quanto se lê da saída depois que a CLI saiu e um filho dela ainda a segura aberta.
pub(super) const DRAIN_GRACE: Duration = Duration::from_secs(1);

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

/// Espera chegar algo das subtarefas de `id`.
async fn mail_for(mail: &mut broadcast::Receiver<Uuid>, id: Uuid) {
    loop {
        match mail.recv().await {
            Ok(to) if to == id => return,
            Ok(_) => {}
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

/// Linha acima de [`MAX_LINE_BYTES`], descartada.
fn too_long(bytes: usize) -> EventKind {
    EventKind::Raw { line: format!("linha de {bytes} bytes descartada (o limite é {MAX_LINE_BYTES})") }
}

/// O fim de um turno que passou de `timeout_secs`.
fn timed_out(secs: u32) -> (TaskStatus, Option<i32>, Option<String>) {
    let span = if secs.is_multiple_of(60) { format!("{} min", secs / 60) } else { format!("{secs} s") };
    (TaskStatus::Failed, None, Some(format!("{} {span} atingido; a CLI foi encerrada", crate::model::TIMEOUT_MARK)))
}

/// Como o turno rodou na sessão viva.
enum Live {
    Done(anyhow::Result<(TaskStatus, Option<i32>, Option<String>)>),
    /// Roda no modo por turno, com o aviso para o log quando o usuário precisa saber por quê.
    PerTurn(Option<String>),
}

/// Por que o daemon pede o fim de um turno na sessão viva.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Cancel,
    Timeout,
    /// O segundo plano passou de `Limits.live_background_secs`.
    Background,
}

/// O que o `Runner` acompanha de um turno na sessão viva.
#[derive(Default)]
struct LiveTurn {
    /// `uuid` da última mensagem escrita: o `command_lifecycle` e o eco dela confirmam a entrega.
    mine: Option<String>,
    /// A mensagem foi escrita e o turno dela ainda não começou.
    awaiting: bool,
    /// Chegou o `command_lifecycle` `started` da mensagem: o próximo `system/init` é dela.
    started: bool,
    /// Esta CLI manda `command_lifecycle`; sem ele, o `init` depois da mensagem é o dela.
    lifecycle: bool,
    /// Entre o começo de um turno da CLI e o `result` dele.
    in_turn: bool,
    /// Um turno que a CLI abriu sozinha, cujo `system/init` este turno ainda não leu (o turno da tarefa foi aberto
    /// para ele): a CLI já trabalha.
    cli_open: bool,
    /// O último `result` disse que a CLI tem mensagem na fila: outro turno vem sem o daemon escrever.
    more_queued: bool,
    /// Os comandos em segundo plano vivos, pelo último `background_tasks_changed`.
    background: Vec<session::BackgroundTask>,
    /// O aviso da última tarefa em segundo plano que acabou: a origem do turno que a CLI abre.
    note: Option<String>,
    /// A última tarefa em segundo plano que acabou foi parada (`stop_task`): depois dela a CLI não abre turno.
    stopped_last: bool,
    /// `is_error` e a parada do último `result`.
    last: Option<(bool, Option<crate::model::StopReason>)>,
    /// O fim que o daemon pediu, e até quando ele espera a CLI.
    ending: Option<(Ending, tokio::time::Instant)>,
    /// O `result` que chegou depois do pedido de fim.
    after_end: Option<(bool, Option<crate::model::StopReason>)>,
    /// Até quando a tarefa espera o segundo plano.
    bg_deadline: Option<tokio::time::Instant>,
    /// O processo saiu no meio, com o motivo.
    exited: Option<String>,
    /// As perguntas abertas do agent: a tarefa espera o usuário, e o tempo máximo não corre.
    asking: Vec<String>,
    /// Desde quando a tarefa espera uma aprovação.
    asked_at: Option<tokio::time::Instant>,
    /// O tempo esperando aprovações que ainda não foi devolvido ao prazo do turno.
    credit: Duration,
    /// A mensagem posta no turno em andamento que o modelo ainda não leu ([`SendNow::Steer`]). Uma de cada vez.
    steer: Option<Steer>,
    /// As mensagens da fila escritas no meio do turno que o modelo ainda não leu ([`SendNow::Interrupt`], ADR 0073).
    entering: Vec<Entering>,
    /// As que saíram da fila antes de lidas: a CLI recebeu o pedido de esquecê-las, mas pode já tê-las lido.
    dropped: Vec<Entering>,
    /// O último turno da CLI acabou e nenhum outro começou. Diferente de `in_turn`, vale também na CLI que não anuncia o
    /// começo.
    closed: bool,
    /// O agent parou e só espera um comando em segundo plano, com o turno da CLI aberto ([`Frame::Resting`]).
    resting: bool,
    /// As chamadas abertas que um script do Code Mode fez, com a hora em que começaram.
    script_calls: Vec<(String, tokio::time::Instant)>,
    /// Quando conferir se o agent só espera os scripts dele ([`Runner::check_scripts`]).
    scripts_at: Option<tokio::time::Instant>,
    /// Ele só espera: a tarefa está com [`WaitReason::Background`] por isso.
    waits_scripts: bool,
}

/// O texto de `author` como a CLI o recebe. O de quem delegou a tarefa (`parent`) vai como sempre foi, e um comando da CLI só vale
/// sozinho.
fn told(author: &MessageAuthor, parent: Option<Uuid>, text: &str) -> String {
    if parent == Some(author.task) || adapters::live::split_command(text).is_some() {
        return text.to_owned();
    }
    author.told(text)
}

/// Tira do log a marca de referência encurtada da mensagem `seq`: a CLI acabou recebendo o texto inteiro.
fn unmark_shortened(store: &crate::Store, task: Uuid, seq: u64) -> anyhow::Result<()> {
    if let Some(mut event) = store.event_at(task, seq)?
        && let EventKind::UserMessage { parts, .. } = &mut event.kind
    {
        crate::model::shorten_references(parts, false);
        store.append_event(&event)?;
    }
    Ok(())
}

/// Uma mensagem do meio do turno, na CLI que a recebe por um pedido próprio.
struct Steer {
    uuid: String,
    /// Para mandá-la de novo, como mensagem comum, se o turno acabar sem lê-la.
    turn: Turn,
    /// A resposta da CLI ao pedido, quando ela já veio.
    accepted: Option<bool>,
}

/// Uma mensagem escrita no meio do turno que o modelo ainda não leu.
struct Entering {
    uuid: String,
    what: Entry,
}

enum Entry {
    /// Da fila da tarefa, onde continua até ser lida.
    Queued(QueuedMessage),
    /// O que veio das subtarefas (ADR 0093), com o evento que a mostra na conversa.
    Mail(EventKind),
}

impl Entering {
    fn queued(&self) -> Option<&QueuedMessage> {
        match &self.what {
            Entry::Queued(item) => Some(item),
            Entry::Mail(_) => None,
        }
    }
}

/// Uma mensagem da fila pronta para o processo aberto ([`Runner::fit`]).
struct Fit {
    spec: TaskSpec,
    turn: Turn,
    /// Os controles que vão antes dela.
    controls: Vec<Control>,
    /// As partes dela como foram, para o log.
    parts: Vec<crate::model::MessagePart>,
}

/// O que um evento muda nos pedidos de permissão do turno.
enum Asking {
    Opened(String),
    Closed(String),
}

impl Asking {
    fn of(ev: &EventKind) -> Option<Self> {
        match ev {
            EventKind::PermissionRequest { request_id, .. } => Some(Asking::Opened(request_id.clone())),
            EventKind::PermissionDecision { request_id, .. } => Some(Asking::Closed(request_id.clone())),
            _ => None,
        }
    }
}

impl LiveTurn {
    /// O turno que começa: o aberto pela CLI já está em andamento, mesmo antes de o `system/init` guardado ser lido.
    fn new(cli_turn: bool) -> Self {
        Self { cli_open: cli_turn, ..Self::default() }
    }

    /// A CLI está num turno, ou vai entrar no da mensagem que escrevemos: cancelar manda `interrupt`.
    fn busy(&self) -> bool {
        self.in_turn || self.awaiting || self.cli_open || !self.entering.is_empty()
    }

    fn take_entering(&mut self, uuid: &str) -> Option<Entering> {
        [&mut self.entering, &mut self.dropped].into_iter().find_map(|list| {
            let at = list.iter().position(|e| e.uuid == uuid)?;
            Some(list.remove(at))
        })
    }

    /// A nossa mensagem foi atendida. `true` se ela ainda esperava.
    fn answer(&mut self) -> bool {
        self.started = false;
        std::mem::take(&mut self.awaiting)
    }

    /// A mensagem do meio do turno que a CLI recusou ou deixou sem ler num turno que já acabou: abre o seguinte. Enquanto
    /// ela não responde ao pedido, não se sabe.
    fn unread_steer(&mut self, keeps_queue: bool) -> Option<Steer> {
        let accepted = self.steer.as_ref()?.accepted?;
        // Aceita, a CLI que guarda a mensagem na própria fila a lê sozinha no turno seguinte.
        (self.closed && !(accepted && keeps_queue)).then(|| self.steer.take()).flatten()
    }

    /// Só o segundo plano roda: a CLI fechou o turno e não há mensagem nossa esperando.
    fn waits_background(&self) -> bool {
        self.ending.is_none() && !self.busy() && !self.background.is_empty()
    }
}

impl Manager {
    /// O comando da CLI de uma tarefa, no modo por turno e na sessão viva: argumentos e ambiente da invocação, a
    /// marca [`adapters::TASK_ENV`], a pasta, as três saídas em pipe e a conta da tarefa. Abra com
    /// `process::spawn_agent`.
    pub(super) fn agent_command(&self, spec: &TaskSpec, inv: &Invocation) -> super::Result<Command> {
        let mut cmd = Command::from(crate::process::agent_command(&inv.program));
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
        // A conta da tarefa: a CLI lê login e histórico da pasta dela. A que saiu da lista não vira a principal.
        if let Some(home) = self.account_home(spec)? {
            for (name, value) in adapters::of(spec.agent).account_env(&home) {
                match value {
                    Some(value) => cmd.env(name, value),
                    None => cmd.env_remove(name),
                };
            }
        }
        Ok(cmd)
    }

    pub(super) fn start(&self, task: Task, program: PathBuf, turn: Turn, seq: u64, start: TurnStart) -> anyhow::Result<Task> {
        self.start_runner(task, program, turn, seq, start, false)
    }

    /// [`Manager::start`]; com `cli_turn`, o turno é um que a CLI da sessão viva já abriu sozinha.
    pub(super) fn start_runner(&self, mut task: Task, program: PathBuf, mut turn: Turn, seq: u64, start: TurnStart, cli_turn: bool) -> anyhow::Result<Task> {
        turn.orchestration = self.orchestration_for(&task);
        turn.subtask = Self::reports_to_parent(&task);
        turn.asks_user = Self::asks_user(&task);
        turn.images_dir = Some(self.attachments_dir(task.id).display().to_string());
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
            included: start.included,
            work_done: false,
            before_fix: None,
            fix_failed: false,
            cancel_seen: false,
            unconfirmed: !start.deliveries.is_empty() || !start.notes.is_empty() || !start.watches.is_empty(),
            cli_turn,
            keeps_token: false,
            listed: false,
            recoverable: !start.targets.is_empty() || start.recovery.is_some(),
            recovering: start.recovery.is_some(),
            missing_session: false,
            scripts: Vec::new(),
            scripts_seen: Default::default(),
            scripts_tried: None,
            effort_tries: EFFORT_TRIES,
            effort_tried: None,
            effort_since: Utc::now(),
            context_seen: false,
            meter: Default::default(),
            context_groups: None,
            rejected: Vec::new(),
            review: String::new(),
            cut: None,
            planned_resume: false,
            held_choice: None,
            told: None,
            start_branch: None,
            tuning: Default::default(),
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
        self.before_fix = self.turn.panel.as_ref().map(|_| self.task.summary.clone());
        off_runtime(|| self.mgr.workflow_turn_opened(&self.task));
        self.turn(program, cancel).await;
        // Qualquer que seja o fim do turno (concluído, cancelado, desligamento), a CLI não está mais
        // aberta e o token do MCP desta tarefa deixa de valer. Na sessão viva, o token cai com o processo.
        if let Some(o) = &self.turn.orchestration
            && !self.keeps_token
        {
            self.mgr.drop_task_token(self.task.id, &o.token);
        }
        if self.mgr.stopping() || !self.task.status.is_idle() {
            return;
        }
        off_runtime(|| self.mgr.turn_ended_with(&self.task, self.work_done, !self.fix_failed));
    }

    async fn turn(&mut self, program: PathBuf, mut cancel: oneshot::Receiver<()>) {
        let id = self.task.id;
        if self.recovering {
            self.park(true);
            tokio::select! {
                _ = &mut cancel => return self.end_waiting(TaskStatus::Cancelled, None),
                _ = tokio::time::sleep(Duration::from_secs(self.mgr.limits().retry_delay_secs)) => {}
            }
        }
        // O turno que a CLI da sessão viva abriu sozinha já está rodando: não espera nada.
        let _permit = if self.cli_turn {
            None
        } else {
            match self.wait_turn(&mut cancel).await {
                Some(permit) => permit,
                None => return,
            }
        };
        self.task.failure = None;
        if self.recovering && !matches!(off_runtime(|| self.mgr.worker_context(&self.task)), Ok(Some(_))) {
            return self.end_waiting(TaskStatus::Cancelled, Some("o plano foi pausado ou a atribuição mudou durante a espera".into()));
        }
        // Só o turno que responde ao usuário libera o conserto depois do diagnóstico.
        let by_user = !self.cli_turn && !self.recovering && !self.turn.by_daemon();
        if let Err(error) = self.mgr.begin_work(id, by_user) {
            tracing::error!(task = %id, %error, "não foi possível registrar o início do trabalho");
        }
        self.mgr.inner.activity.lock().unwrap().insert(id, Utc::now());
        match off_runtime(|| self.mgr.begin_plan_review(&self.task)) {
            Ok(context) => self.review = context,
            Err(e) => return self.end_waiting(TaskStatus::Failed, Some(e.to_string())),
        }
        let mut outcome = self.execute(program.clone(), &mut cancel).await;
        if self.recoverable && self.missing_session && matches!(outcome, Ok((TaskStatus::Failed, _, _)))
            && !self.mgr.stopping()
            && let Ok(Some(context)) = off_runtime(|| {
                if self.recovering { self.mgr.worker_context(&self.task) } else { self.mgr.recovery_context(&self.task) }
            })
        {
            self.mgr.inner.children.lock().unwrap().remove(&id);
            if self.keeps_token {
                self.mgr.close_live(id, Close::Reopen);
                self.mgr.live_wait_closing(id).await;
                self.keeps_token = false;
            }
            if let Some(o) = &self.turn.orchestration { self.mgr.drop_task_token(id, &o.token); }
            self.turn.orchestration = off_runtime(|| self.mgr.orchestration_for(&self.task));
            self.turn.resume = None;
            self.restore_cut();
            self.turn.prompt.push_str(&context);
            self.task.session_id = None;
            self.task.meter = None;
            self.task.summary = None;
            self.task.context = None;
            self.meter = Default::default();
            self.emit(EventKind::Notice { text: "Sessão indisponível. Retomando o plano em uma sessão nova.".into() });
            self.save();
            match off_runtime(|| self.mgr.check_plan_running(&self.task)) {
                Ok(()) => {
                    outcome = self.execute(program, &mut cancel).await;
                }
                Err(e) => outcome = Ok((TaskStatus::Cancelled, None, Some(e.to_string()))),
            }
        }
        self.mgr.inner.children.lock().unwrap().remove(&id);
        if let Some(o) = &self.turn.orchestration
            && !self.keeps_token
        {
            self.mgr.drop_task_token(id, &o.token);
        }
        self.after_execute(outcome, &mut cancel).await;
    }

    /// A mensagem foi com referências cortadas a uma sessão que não existe mais. A nova começa vazia: o texto volta inteiro, no pedido e no log.
    fn restore_cut(&mut self) {
        let Some((seq, cut, whole)) = self.cut.take() else { return };
        self.turn.prompt = self.turn.prompt.replacen(&cut, &whole, 1);
        self.flush_events();
        if let Err(e) = off_runtime(|| unmark_shortened(&self.mgr.inner.store, self.task.id, seq)) {
            tracing::warn!(task = %self.task.id, "a mensagem continua marcada como encurtada: {e:#}");
        }
    }

    /// As esperas antes de abrir a CLI, na ordem do `//!` de `manager/mod.rs`. `None`: a tarefa terminou sem abrir
    /// (cancelada ou com falha numa delas); senão, a vaga do projeto, se ela ocupa uma.
    async fn wait_turn(&mut self, cancel: &mut oneshot::Receiver<()>) -> Option<Option<tokio::sync::OwnedSemaphorePermit>> {
        let id = self.task.id;
        // Agendada: espera o horário (relendo o relógio a cada minuto, por causa de suspensões).
        // Só o primeiro turno: a mensagem mandada depois (começada antes da hora, ou cancelada) não espera.
        let first = self.task.turns == 1;
        if let Some(at) = self.task.spec.start_at.filter(|at| first && *at > Utc::now()) {
            self.set_waiting(Some(WaitReason::Schedule));
            loop {
                let left = (at - Utc::now()).to_std().unwrap_or_default();
                if left.is_zero() || self.forced() {
                    break;
                }
                tokio::select! {
                    _ = tokio::time::sleep(left.min(Duration::from_secs(60))) => {}
                    _ = self.mgr.inner.force_wake.notified() => {}
                    _ = &mut *cancel => {
                        self.end_waiting(TaskStatus::Cancelled, Some("cancelada antes do horário agendado".into()));
                        return None;
                    }
                }
            }
        }
        // A repetição sai do primeiro turno também quando o horário já passou (escolhido no minuto atual,
        // ou o daemon estava fora na hora): senão a série acaba ali.
        if first && self.task.spec.repeat_daily && self.task.spec.start_at.is_some() && self.task.started_at.is_none()
            && let Err(e) = off_runtime(|| self.mgr.schedule_next(&self.task))
        {
            tracing::warn!(task = %id, "não deu para agendar a próxima repetição: {e}");
            self.emit(EventKind::Notice { text: format!("A próxima repetição não foi agendada, e a tarefa deixa de repetir: {e}") });
        }
        // Encadeada: espera a tarefa anterior terminar bem; se ela falhar, esta nem roda.
        // O turno que leva entregas ou avisos de espera continua um trabalho que já esperou tudo isso.
        let wake = self.turn.delivers() || !self.turn.watches.is_empty();
        let after = self.task.spec.after.filter(|_| !wake);
        if after.is_some() {
            self.set_waiting(Some(WaitReason::Dependency));
        }
        if let Some(dep) = after
            && let Err(reason) = self.wait_dependency(dep, cancel).await
        {
            self.end_waiting(TaskStatus::Cancelled, Some(reason));
            return None;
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
                    return None;
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                _ = &mut *cancel => {
                    self.end_waiting(TaskStatus::Cancelled, None);
                    return None;
                }
            }
        }
        let permit = loop {
            let permit = self.wait_slot(cancel).await?;
            // A pausa pode ter chegado enquanto ela esperava a vaga.
            if !self.held() {
                self.mgr.inner.forced.lock().unwrap().remove(&id);
                break permit;
            }
            drop(permit);
            if let Some(ticket) = &self.ticket { ticket.requeue(); }
        };
        // A vaga é dela: o motivo da espera não fica na tela enquanto a CLI abre.
        self.set_waiting(None);
        if let Err((status, reason)) = self.open_subtask().await {
            self.end_waiting(status, Some(reason));
            return None;
        }
        Some(permit)
    }

    async fn wait_slot(&mut self, cancel: &mut oneshot::Receiver<()>) -> Option<Option<tokio::sync::OwnedSemaphorePermit>> {
        // Projeto pausado: espera retomar (ou o cancelamento) antes de disputar a vaga.
        // Assina o barramento antes de olhar: uma retomada entre a leitura e a espera não se perde.
        let mut bus = self.mgr.subscribe();
        if self.held() {
            self.park(true);
            self.set_waiting(Some(WaitReason::Paused));
            loop {
                tokio::select! {
                    _ = projects_changed(&mut bus) => {}
                    _ = self.mgr.inner.force_wake.notified() => {}
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    _ = &mut *cancel => {
                        self.end_waiting(TaskStatus::Cancelled, Some("cancelada enquanto o projeto estava pausado".into()));
                        return None;
                    }
                }
                if !self.held() {
                    break;
                }
            }
            self.set_waiting(None);
        }
        drop(bus);
        // Subtarefa: espera a vez dela na árvore.
        self.park(false);
        if let Some(ticket) = self.ticket.take() {
            let mgr = self.mgr.clone();
            let task = self.task.clone();
            let limit = || off_runtime(|| mgr.plan_limits_of(&task).max_active);
            if !self.forced() && !ticket.try_acquire(limit()) {
                self.set_waiting(Some(WaitReason::Subtask));
                loop {
                    let mgr = self.mgr.clone();
                    let forced = mgr.inner.force_wake.notified();
                    tokio::pin!(forced);
                    forced.as_mut().enable();
                    if self.forced() {
                        break;
                    }
                    // O cancelamento vem antes da vaga: parar uma árvore cancela a que roda e as da fila juntas, e a
                    // vaga que a primeira solta não pode abrir a que já foi cancelada (o `select!` sem ordem escolhia
                    // ao acaso quando as duas chegavam juntas).
                    tokio::select! {
                        biased;
                        _ = &mut *cancel => {
                            drop(ticket);
                            self.end_waiting(TaskStatus::Cancelled, Some("cancelada enquanto esperava na fila de subtarefas".into()));
                            return None;
                        }
                        _ = ticket.acquire(limit) => break,
                        _ = &mut forced => {}
                    }
                }
            }
            // Desligando: quem parou soltou a vaga, mas nada novo abre. Continua na fila para a próxima subida.
            if self.mgr.stopping() {
                return None;
            }
            // Mandada começar já: roda fora da fila, sem vaga.
            if !self.forced() || ticket.try_acquire(limit()) {
                self.ticket = Some(ticket);
            }
        }
        // Na fila: espera uma vaga do projeto (por ordem de chegada) ou o cancelamento.
        let permit = match off_runtime(|| self.mgr.slot_for(&self.task)).filter(|_| !self.turn.delivers() && !self.forced()) {
            Some(slot) if slot.available_permits() == 0 => {
                self.set_waiting(Some(WaitReason::Slot));
                loop {
                    // Como na fila de subtarefas: o cancelamento vem antes da vaga.
                    tokio::select! {
                        biased;
                        _ = &mut *cancel => {
                            self.end_waiting(TaskStatus::Cancelled, Some("cancelada enquanto esperava na fila".into()));
                            return None;
                        }
                        permit = slot.clone().acquire_owned() => break permit.ok(),
                        // Mandada começar já: roda fora da fila, sem vaga.
                        _ = self.mgr.inner.force_wake.notified() => {
                            if self.forced() {
                                break None;
                            }
                        }
                    }
                }
            }
            Some(slot) => tokio::select! {
                biased;
                _ = &mut *cancel => {
                    self.end_waiting(TaskStatus::Cancelled, Some("cancelada enquanto esperava na fila".into()));
                    return None;
                }
                permit = slot.acquire_owned() => permit.ok(),
            },
            None => None,
        };
        // Desligando: a vaga abriu porque a CLI de outra tarefa foi encerrada, e nada novo começa.
        if self.mgr.stopping() {
            return None;
        }
        Some(permit)
    }

    /// O fim do turno, depois da CLI: grava o uso, o estado e o que vem depois.
    async fn after_execute(&mut self, outcome: anyhow::Result<(TaskStatus, Option<i32>, Option<String>)>, cancel: &mut oneshot::Receiver<()>) {
        let id = self.task.id;
        // O daemon está desligando e matou a CLI: a tarefa fica `running` no banco, e a próxima
        // subida a marca como interrompida (em vez de falha comum, revisão ou nova tentativa).
        if self.mgr.stopping() {
            self.finish_turn().await;
            self.save_context();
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
        // Cancelada enquanto o uso era consolidado: o pedido foi aceito, e a fila espera como no meio do turno.
        // O que chegar daqui em diante é visto no fechamento ([`Manager::close_turn`]).
        let asked = cancel.try_recv();
        self.cancel_seen = asked != Err(oneshot::error::TryRecvError::Empty);
        let (status, exit_code, failure) = if asked.is_ok() { (TaskStatus::Cancelled, None, None) } else { (status, exit_code, failure) };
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
        self.task.failure = if status == TaskStatus::Failed { self.failure_kind() } else { None };
        if status == TaskStatus::Failed {
            self.log_failure(None);
        }
        self.mark_branch();
        // O agent provavelmente mexeu nos arquivos: o próximo pedido relê o git.
        self.mgr.inner.git.clear();
        // Falha (não cancelamento) com tentativas sobrando: reenvia sozinha depois de esperar.
        let retries = status == TaskStatus::Failed && self.task.spec.auto_retry > 0 && self.task.turns == 1;
        // Quem só diz os limites por um comando ainda não os leu: planeja depois dele.
        let asks_limits = adapters::of(self.task.spec.agent).usage_limits_args().is_some();
        // Marcada (ou desmarcada pelo usuário) enquanto o segundo plano rodava: vale o que está gravado.
        let planned = std::mem::take(&mut self.planned_resume);
        let choice = self.held_choice.take();
        let dropped = matches!(choice, Some(HeldChoice::Dropped));
        let stored = off_runtime(|| self.mgr.get_task(id)).ok().and_then(|task| task.limit_resume);
        self.task.limit_resume = stored.filter(|resume| status == TaskStatus::Failed && (planned || resume.asked));
        if status == TaskStatus::Failed && !planned && self.task.limit_resume.is_none() {
            match choice {
                Some(HeldChoice::Asked(asked)) if !retries => off_runtime(|| self.mgr.keep_asked_resume(&mut self.task, asked, &self.rejected)),
                None if !asks_limits => off_runtime(|| self.mgr.plan_limit_resume(&mut self.task, retries, &self.rejected)),
                _ => {}
            }
        }
        if retries {
            // Antes de gravar a falha: quem espera por esta tarefa segue o reenvio.
            self.mgr.inner.retrying.lock().unwrap().insert(id);
        }
        self.finish(status);
        if asks_limits {
            // Não trava o fim do turno (e a próxima mensagem da fila) esperando `agy usage --json`.
            let (mgr, agent, turns) = (self.mgr.clone(), self.task.spec.agent, self.task.turns);
            let resumes = status == TaskStatus::Failed && !retries && !dropped && self.task.limit_resume.is_none();
            tokio::spawn(async move {
                mgr.refresh_cli_limits(agent).await;
                if resumes {
                    off_runtime(|| mgr.plan_limit_resume_late(id, turns));
                }
            });
        }
        if retries {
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
        // Uma mensagem pode ter trocado o esforço no meio do turno: vale o da última resposta.
        if !self.mgr.stopping() && self.read_effort() {
            self.save();
        }
        if !self.mgr.stopping() && let Some(probe) = self.mgr.session_probe(&self.task) {
            let extras = tokio::task::spawn_blocking(move || adapters::of(agent).after_turn(&probe)).await.ok().flatten().unwrap_or_default();
            if let Some(limits) = extras.limits {
                off_runtime(|| self.mgr.record_limits(agent, None, limits, extras.plan.clone()));
            }
            let model = extras.model.filter(|m| !m.trim().is_empty());
            if model.is_some() || extras.context.is_some() {
                self.task.model_used = model.clone().or(self.task.model_used.take());
                self.context_seen |= extras.context.is_some();
                self.task.context = extras.context.or(self.task.context);
                // O arquivo da sessão repete a última medida do stream; só conta se não houve nenhuma.
                if let Some(context) = extras.context.filter(|_| !self.meter.seen()) {
                    self.meter.measured(context.used);
                }
                self.save();
            }
            plan = extras.plan;
            session_model = model;
            // Imagem que a CLI gerou sem mandar no stream: entra na conversa como o resultado de uma ferramenta.
            for generated in extras.images {
                let id = Some(format!("{}-{}", adapters::GENERATED_IMAGE_TOOL, self.seq));
                self.emit(EventKind::ToolCall {
                    id: id.clone(),
                    name: adapters::GENERATED_IMAGE_TOOL.into(),
                    input: serde_json::json!({ "path": generated.path }),
                    parent: None,
                    script: None,
                    full_content: None,
                });
                self.emit(EventKind::ToolResult {
                    id,
                    output: generated.path,
                    is_error: false,
                    full_chars: None,
                    parent: None,
                    images: vec![generated.image],
                    patch: None,
                });
            }
        }
        if measurements.is_empty() { return; }
        let finished = Utc::now();
        let configured = self.task.spec.model.clone().filter(|m| !m.trim().is_empty());
        // Sem o modelo na sessão nem no pedido, vale o último que a tarefa usou: uso sem modelo fica sem preço.
        let configured_model = session_model.clone().or(configured).or_else(|| self.task.model_used.clone());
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

    /// Espera `dep` terminar bem. `Err` com o motivo se ela falhar, sumir ou esta for cancelada. A que falha e ainda sai de
    /// novo sozinha não acabou: a espera segue a tentativa.
    async fn wait_dependency(&self, mut dep: Uuid, cancel: &mut oneshot::Receiver<()>) -> std::result::Result<(), String> {
        let mut bus = self.mgr.subscribe();
        let mut unreplaced = None;
        loop {
            let short = dep.simple().to_string()[..8].to_owned();
            if self.forced() {
                return Ok(());
            }
            match off_runtime(|| self.mgr.inner.store.get_task(dep)) {
                Ok(Some(task)) => match task.status {
                    // Quem terminou perguntando não acabou o trabalho: espera a resposta, ou o usuário encerrar.
                    TaskStatus::Review | TaskStatus::Completed if task.asking && task.closed_at.is_none() => {}
                    TaskStatus::Review | TaskStatus::Completed => return Ok(()),
                    TaskStatus::Failed | TaskStatus::Cancelled => {
                        let retrying = self.mgr.inner.retrying.lock().unwrap().contains(&dep);
                        if !retrying {
                            if let Some(next) = off_runtime(|| self.mgr.retried_as(&task)) {
                                dep = next;
                                continue;
                            }
                            // O reenvio pedido à mão larga a marca antes de a tarefa nova existir: confere mais uma vez.
                            if task.spec.auto_retry == 0 || unreplaced.replace(dep) == Some(dep) {
                                return Err(format!("não rodou: a tarefa anterior {short} não terminou com sucesso"));
                            }
                        }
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
        self.task.note_pull();
        // Os adapters leem o diretório de `spec.cwd`; numa worktree ele é outro.
        if let Some(mut wt) = self.task.worktree.clone().filter(|w| w.state == crate::model::WorktreeState::Active)
            && let Some(tree) = off_runtime(|| crate::git::snapshot_tree(&wt).ok())
        {
            let start = off_runtime(|| crate::git::mark_start(&mut wt).ok());
            // Sem saber de onde o turno partiu, não há com o que comparar o fim dele.
            wt.turn_base_tree = start.map(|_| tree);
            wt.start = start.map(|start| start.to_string());
            self.task.worktree = Some(wt);
            self.save();
        }
        let mut spec = self.task.spec.clone();
        spec.cwd = self.task.run_dir().to_owned();
        self.tuning = off_runtime(|| self.mgr.tuning_for(&spec));
        // Também no recomeço depois de perder a sessão, que abre uma nova.
        self.turn.code_mode = off_runtime(|| self.mgr.turn_code_mode(&spec, self.turn.resume.as_deref()));
        off_runtime(|| self.mgr.write_rules(self.task.id, &spec, &mut self.turn));
        // Sessão retomada sem marca, ou num processo novo (ela pode ter andado por fora da conta): pergunta à CLI o que ela
        // já acumulava, antes de abrir.
        if self.turn.resume.is_some()
            && (!self.mgr.live_open_for(self.task.id)
                || self.task.meter.as_ref().is_none_or(|m| Some(&m.session) != self.task.session_id.as_ref() || m.tokens.is_none()))
            && let Some(probe) = self.mgr.session_probe(&self.task)
        {
            let (agent, session) = (spec.agent, probe.session.clone());
            let tokens = tokio::task::spawn_blocking(move || adapters::of(agent).session_tokens(&probe)).await.ok().flatten();
            if tokens.is_some() {
                let cost_usd = self.task.meter.take().filter(|m| m.session == session).and_then(|m| m.cost_usd);
                self.task.meter = Some(crate::model::SessionMeter { session, cost_usd, tokens });
            }
        }
        // Sem turno preso, o processo vivo grava a saída atrasada com a numeração do banco: a deste turno segue dali.
        if self.mgr.live_enabled(spec.agent)
            && let Ok(last) = off_runtime(|| self.mgr.inner.store.last_seq(self.task.id))
        {
            self.seq = self.seq.max(last);
        }
        // A segunda abertura após perder a sessão ainda responde à mesma mensagem.
        if !self.cli_turn && !self.missing_session {
            // No modo por turno a CLI não recebe o id: sem ele no log, o app não oferece voltar a esta mensagem.
            if !self.turn.by_daemon() && self.mgr.live_enabled(spec.agent) {
                self.turn.message_id = Some(Uuid::new_v4().to_string());
            }
            // Uma sessão nova começa vazia, e a marca de uma mensagem repetida não vale para este momento.
            let on = self.turn.resume.is_some() && self.shortens(&self.turn.parts);
            crate::model::shorten_references(&mut self.turn.parts, on);
            let whole = on.then(|| crate::model::compose(&self.turn.prompt, &self.turn.parts));
            self.emit(match self.turn.deliveries.clone() {
                items if self.turn.delivers() => EventKind::Delivery { items, notes: self.turn.notes.clone() },
                _ if !self.turn.watches.is_empty() => EventKind::Watched { items: self.turn.watches.clone() },
                _ if self.turn.panel.is_some() => {
                    let crate::panels::Refused { problems, panels, attempt, max } = self.turn.panel.clone().expect("conferido acima");
                    EventKind::PanelRefused { problems, panels, attempt, max }
                }
                _ => self.turn.event(),
            });
            let seq = self.seq;
            self.turn.compose();
            self.cut = whole.filter(|whole| *whole != self.turn.prompt).map(|whole| (seq, self.turn.prompt.clone(), whole));
            self.turn.prompt.push_str(&std::mem::take(&mut self.review));
            if let Some(author) = &self.turn.author {
                self.turn.prompt = told(author, self.task.parent_id, &self.turn.prompt);
            }
        }
        if let Some(text) = self.included.take() {
            self.emit(EventKind::Notice { text });
        }
        // Depois do log, que guarda só o que o usuário escreveu. Um comando da CLI tomaria o texto como argumento.
        if self.task.turns > 1 && self.turn.resume.is_none() && !self.cli_turn && !self.missing_session
            && !self.turn.by_daemon() && adapters::live::split_command(&self.turn.prompt).is_none()
        {
            self.flush_events();
            match off_runtime(|| self.mgr.unread_requests(&self.task, &self.turn.prompt)) {
                Ok((context, attachments)) => {
                    self.turn.prompt.push_str(&context);
                    for file in attachments {
                        if !self.turn.attachments.iter().any(|a| a.name == file.name) && Path::new(&file.path).is_file() {
                            self.turn.attachments.push(file);
                        }
                    }
                }
                Err(e) => tracing::warn!(task = %self.task.id, "a sessão nova abre sem as mensagens de antes: {e}"),
            }
        }
        if !self.cli_turn && !self.missing_session && !self.turn.by_daemon() && adapters::live::split_command(&self.turn.prompt).is_none() {
            let mut marks = self.task.marks.clone();
            let notes = off_runtime(|| self.mgr.turn_notes(self.task.id, &mut marks));
            self.told = Some(marks);
            if !notes.is_empty() {
                self.turn.prompt.push_str(&crate::turn_notes::text(&notes));
                self.emit(EventKind::TurnNotes { notes });
            }
        }
        self.start_branch = Some(off_runtime(|| super::turn_notes::branch_now(&self.task)));
        let mut notice = None;
        if self.mgr.live_enabled(spec.agent) {
            match self.live(&spec, &program, cancel).await {
                Live::Done(outcome) => return outcome,
                Live::PerTurn(text) => {
                    notice = text;
                    // O token do processo que não abriu (ou fechou para reabrir) já caiu: este turno leva outro.
                    if let Some(o) = self.turn.orchestration.as_mut().filter(|o| !self.mgr.task_token_matches(self.task.id, &o.token)) {
                        o.token = self.mgr.issue_task_token(self.task.id);
                    }
                }
            }
        }
        if let Some(text) = notice {
            tracing::warn!(task = %self.task.id, "{text}");
            self.emit(EventKind::Notice { text });
        }
        // A sessão viva que o desligamento fechou não vira um processo novo no modo por turno.
        if self.mgr.stopping() {
            return Ok((TaskStatus::Failed, None, None));
        }
        let inv = self.tuning.apply(spec.agent, adapters::build_invocation(&spec, program, &self.turn), false);
        let mut cmd = self.mgr.agent_command(&spec, &inv)?;
        // Árvore própria (grupo de processos, ou Job Object dentro do job das tarefas no Windows).
        let mut child = crate::process::spawn_agent(&mut cmd)?;
        self.mgr.note_process(self.task.id, &child);
        self.mgr.inner.children.lock().unwrap().insert(self.task.id, child.tree().clone());
        // O `shutdown` liga `stopping` antes de ler `children`: ou ele viu esta árvore, ou aqui se vê o desligamento.
        // Sem isso, a CLI aberta no meio do desligamento ficava viva depois dele (e o banco, com dono).
        if self.mgr.stopping() {
            crate::process::stop_trees(std::slice::from_ref(child.tree()), Duration::from_millis(500)).await;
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
        let agent = self.task.spec.agent;
        let mut state = ParseState::default();
        let (mut out_open, mut err_open) = (true, true);
        let mut result_error: Option<bool> = None;
        let limit = self.task.spec.timeout_secs;
        let deadline = tokio::time::sleep(Duration::from_secs(u64::from(limit.unwrap_or(0))));
        tokio::pin!(deadline);

        // A CLI saiu: o que ainda está na saída tem até aqui para ser lido. Um filho em segundo plano pode segurá-la
        // aberta, e o turno não espera por ele.
        let mut drain: Option<tokio::time::Instant> = None;
        while out_open || err_open {
            tokio::select! {
                _ = child.exited(), if drain.is_none() => drain = Some(tokio::time::Instant::now() + DRAIN_GRACE),
                _ = tokio::time::sleep_until(drain.unwrap_or_else(tokio::time::Instant::now)), if drain.is_some() => break,
                _ = &mut *cancel => {
                    terminate(&mut child).await;
                    return Ok((TaskStatus::Cancelled, None, None));
                }
                _ = &mut deadline, if limit.is_some() => {
                    terminate(&mut child).await;
                    return Ok(timed_out(limit.unwrap_or_default()));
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
                                Line::Text(line) => self.stderr(line),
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

        if out_open {
            crate::process::discard(stdout);
        }
        if err_open {
            crate::process::discard(stderr);
        }

        let status = tokio::select! {
            _ = &mut *cancel => {
                terminate(&mut child).await;
                return Ok((TaskStatus::Cancelled, None, None));
            }
            _ = &mut deadline, if limit.is_some() => {
                terminate(&mut child).await;
                return Ok(timed_out(limit.unwrap_or_default()));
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

    /// O turno no processo vivo da tarefa (ADR 0028). [`Live::PerTurn`]: este turno roda no modo por turno,
    /// com o motivo quando o usuário precisa saber.
    async fn live(&mut self, spec: &TaskSpec, program: &Path, cancel: &mut oneshot::Receiver<()>) -> Live {
        let id = self.task.id;
        let attached = if self.cli_turn {
            // O processo que abriu o turno, sem conferir a invocação: a CLI já está no meio dele.
            let handle = self.mgr.live_claim(id);
            match handle {
                Some((handle, claim)) => handle.attach().await.map(|rx| (handle, rx, claim)),
                None => None,
            }
            .ok_or(None)
        } else {
            // Cancelada enquanto a CLI abre: largar a abertura encerra o processo (`CloseOnDrop`), e nada vai ao modelo.
            let session = tokio::select! {
                biased;
                _ = &mut *cancel => None,
                session = self.live_session(spec, program) => Some(session),
            };
            match session {
                Some(session) => session,
                None => {
                    self.mgr.live_wait_closing(id).await;
                    return Live::Done(Ok((TaskStatus::Cancelled, None, None)));
                }
            }
        };
        let (handle, mut rx, claim) = match attached {
            Ok(attached) => attached,
            Err(_) if self.cli_turn => {
                return Live::Done(Ok((TaskStatus::Failed, None, Some("a sessão viva fechou antes de o turno que ela abriu ser lido".into()))));
            }
            Err(notice) => return Live::PerTurn(notice),
        };
        self.keeps_token = true;
        let outcome = self.live_turn(&handle, &mut rx, spec, program, cancel).await;
        if self.meter.seen() && !self.mgr.stopping() {
            // Sem esperar a resposta: o turno já acabou, e cancelar ou desligar agora não pode pegá-lo ainda aberto.
            self.context_groups = super::session_ops::context_groups(&handle);
        }
        // O processo segue vivo para a próxima mensagem, com o que ele escreveu depois do fim e este turno não leu;
        // se caiu ou foi encerrado, nada acontece.
        handle.detach(rx, claim);
        // Ocioso já, e não só quando o dono do processo tratar o `Detach`: quando a tarefa assentar, o processo dela
        // pode sair pelo teto. O número impede que isto solte um turno seguinte.
        self.mgr.live_release(id, handle.serial(), claim);
        Live::Done(outcome)
    }

    /// O processo vivo da tarefa, preso a este turno: o que já está aberto, se a invocação dele serve (com os
    /// controles que ela pede), ou um novo, com `--resume` quando a tarefa já tem sessão. `Err`: modo por turno.
    async fn live_session(&mut self, spec: &TaskSpec, program: &Path) -> std::result::Result<(LiveHandle, mpsc::UnboundedReceiver<Out>, u64), Option<String>> {
        let id = self.task.id;
        if let Some((handle, claim)) = self.mgr.live_claim(id) {
            let guard = live::CloseOnDrop::new(&self.mgr, id, &handle);
            let next = self.mgr.live_invocation(id, spec, program.to_path_buf(), &self.turn, &self.tuning);
            // Contra o que o processo tem agora, com os controles aceitos nos turnos anteriores.
            if let Reconcile::Keep(controls) = adapters::live::reconcile(spec.agent, &handle.current(), &next)
                && let Some(rx) = handle.attach().await
            {
                let mut kept = true;
                for control in controls {
                    match handle.control(control.clone(), live::CONTROL_TIMEOUT).await {
                        Ok(()) => handle.applied(&control),
                        Err(reason) => {
                            tracing::info!(task = %id, "a sessão viva não aceitou {control:?} ({reason}); reabrindo");
                            kept = false;
                            break;
                        }
                    }
                }
                if kept {
                    guard.keep();
                    return Ok((handle, rx, claim));
                }
                handle.detach(rx, claim);
            }
            guard.keep();
            // Reabre: o processo fecha antes de outro abrir na mesma sessão (`--resume`).
            if let Some(old) = self.mgr.live_retire(id, Some(handle.serial())) {
                old.close(Close::Reopen);
                old.closed().await;
            }
        }
        // Um processo desta tarefa que ainda fecha (por ociosidade, por exemplo) sai antes de outro abrir na sessão.
        self.mgr.live_wait_closing(id).await;
        // Antes de reservar o lugar, que só o `live_open` devolve: a conta que saiu da lista para aqui.
        off_runtime(|| self.mgr.account_home(spec).map(drop)).map_err(|e| Some(e.to_string()))?;
        match self.mgr.live_reserve() {
            Reserve::Open => {}
            Reserve::Evict(old) => old.close(Close::Excess),
            Reserve::Full => {
                tracing::info!(task = %id, "todas as sessões vivas estão ocupadas; este turno roda no modo por turno");
                return Err(None);
            }
        }
        // O token do MCP vive com o processo: um novo na abertura.
        if let Some(o) = &mut self.turn.orchestration {
            o.token = self.mgr.issue_task_token(id);
        }
        let inv = self.mgr.live_invocation(id, spec, program.to_path_buf(), &self.turn, &self.tuning);
        let cmd = self.mgr.agent_command(spec, &inv).map_err(|e| Some(e.to_string()))?;
        self.mgr.live_open(id, spec.agent, cmd, inv, spec, &self.turn).await.map_err(|reason| {
            Some(format!("a sessão viva do {} não abriu ({reason}); este turno rodou no modo por turno", spec.agent.label()))
        })
    }

    /// Escreve a mensagem e lê até a CLI ficar quieta: um `result` sem mensagem na fila dela e sem comando em
    /// segundo plano vivo. Os turnos que a CLI abre sozinha no meio (um comando em segundo plano acabou) fazem
    /// parte deste; até o fim a tarefa fica `running`, com `WaitReason::Background` enquanto só o segundo plano
    /// roda.
    async fn live_turn(
        &mut self,
        handle: &LiveHandle,
        rx: &mut mpsc::UnboundedReceiver<Out>,
        spec: &TaskSpec,
        program: &Path,
        cancel: &mut oneshot::Receiver<()>,
    ) -> anyhow::Result<(TaskStatus, Option<i32>, Option<String>)> {
        let id = self.task.id;
        // Sem turno preso, o processo grava a saída atrasada com a numeração do banco.
        if let Ok(last) = off_runtime(|| self.mgr.inner.store.last_seq(id)) {
            self.seq = self.seq.max(last);
        }
        self.task.started_at = Some(Utc::now());
        self.task.waiting = None;
        self.set_status(TaskStatus::Running);
        // O turno que a CLI abriu já está aberto, mesmo antes de o `system/init` guardado ser lido: cancelar interrompe.
        let mut lt = LiveTurn::new(self.cli_turn);
        if !self.cli_turn {
            // Cancelada entre a abertura e aqui: o pedido não chega ao modelo.
            if !matches!(cancel.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
                return Ok((TaskStatus::Cancelled, None, None));
            }
            let uuid = self.turn.message_id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
            // A mensagem lê as imagens anexadas do disco.
            let thread_id = handle.thread_id();
            let line = off_runtime(|| adapters::live::turn_message(spec.agent, spec, &self.turn, &uuid, thread_id.as_deref(), &handle.commands()));
            if !handle.write(line) {
                return Ok((TaskStatus::Failed, None, Some("a sessão viva fechou antes de receber a mensagem".into())));
            }
            lt.mine = Some(uuid);
            lt.awaiting = true;
        }
        let mut bus = self.mgr.subscribe();
        let mut mail = self.mgr.inner.mail.subscribe();
        let limit = self.task.spec.timeout_secs;
        let deadline = tokio::time::sleep(Duration::from_secs(u64::from(limit.unwrap_or(0))));
        tokio::pin!(deadline);
        let never = || tokio::time::Instant::now() + Duration::from_secs(365 * 24 * 3600);
        loop {
            let grace = lt.ending.map(|(_, at)| at);
            let waits = lt.waits_background();
            // O prazo do segundo plano só corta a espera: com a CLI no meio de um turno, ele espera o `result`.
            let background = lt.bg_deadline.filter(|_| waits);
            tokio::select! {
                // Cancelar vale também com o daemon encerrando o segundo plano ou com o prazo estourado.
                _ = &mut *cancel, if !matches!(lt.ending, Some((Ending::Cancel, _))) => {
                    if self.end_live(handle, &mut lt, Ending::Cancel) { break }
                }
                // Esperando uma aprovação, o relógio para (o tempo volta ao prazo quando o último pedido acaba).
                _ = &mut deadline, if limit.is_some() && lt.ending.is_none() && lt.asking.is_empty() => {
                    if self.end_live(handle, &mut lt, Ending::Timeout) { break }
                }
                _ = tokio::time::sleep_until(grace.unwrap_or_else(never)), if grace.is_some() => {
                    // Nem `result` nem o fim do segundo plano no prazo: a árvore, como no modo por turno.
                    self.mgr.live_retire(id, Some(handle.serial()));
                    handle.kill();
                    // O que o dono do processo ainda decidiria se perde com ele: os pedidos abertos acabam aqui.
                    for request_id in std::mem::take(&mut lt.asking) {
                        self.emit(EventKind::PermissionDecision { request_id, allow: false, by: PermissionBy::Shutdown, message: None, suggestion: None, answers: Default::default() });
                    }
                    break;
                }
                _ = tokio::time::sleep_until(background.unwrap_or_else(never)), if background.is_some() => {
                    if self.end_live(handle, &mut lt, Ending::Background) { break }
                }
                _ = tokio::time::sleep_until(lt.scripts_at.unwrap_or_else(never)), if lt.scripts_at.is_some() => self.check_scripts(&mut lt),
                // Quieta com o segundo plano, a fila anda; no meio de um turno, só o que entra nele (ADRs 0030 e 0073).
                _ = task_changed(&mut bus, id), if waits || lt.busy() => self.pull(handle, &mut lt, spec, program),
                // Chegou um resultado, um aviso ou um achado das subtarefas (ADR 0093).
                _ = mail_for(&mut mail, id), if waits || lt.busy() => self.pull(handle, &mut lt, spec, program),
                out = rx.recv() => {
                    let Some(out) = out else {
                        lt.exited.get_or_insert_with(|| "a sessão viva fechou".into());
                        break;
                    };
                    // Sob carga a CLI manda várias linhas de uma vez: grava todas numa transação.
                    self.batching = true;
                    let mut done = self.live_out(out, &mut lt, handle, spec, program);
                    let mut taken = 1;
                    while !done && taken < EVENT_BATCH {
                        let Ok(out) = rx.try_recv() else { break };
                        done = self.live_out(out, &mut lt, handle, spec, program);
                        taken += 1;
                    }
                    self.batching = false;
                    self.flush_events();
                    if done { break }
                    // O tempo esperando aprovações não conta no prazo do turno.
                    if !lt.credit.is_zero() {
                        let at = deadline.deadline() + std::mem::take(&mut lt.credit);
                        deadline.as_mut().reset(at);
                    }
                }
            }
        }
        // Interromper o turno não para todo comando em algumas CLIs: a tarefa só assenta com eles encerrados. Se a CLI não
        // tem um pedido para isso (ou é uma versão antiga), cai a árvore dela, e o turno seguinte retoma a sessão num
        // processo novo.
        let leaves = match lt.ending {
            Some((Ending::Cancel | Ending::Timeout, _)) => adapters::live::leaves_commands(spec.agent),
            Some((Ending::Background, _)) => adapters::live::leaves_subagents(spec.agent),
            None => false,
        };
        if leaves
            && let Err(reason) = handle.stop_commands(live::CONTROL_TIMEOUT).await
        {
            tracing::info!(task = %id, "a CLI não encerrou os comandos do turno ({reason}); encerrando o processo");
            self.mgr.live_retire(id, Some(handle.serial()));
            handle.kill();
            handle.closed().await;
        }
        // O turno acabou sem a lista esvaziar (cancelado, processo caído): o que estava nela não roda mais.
        if self.listed || !lt.background.is_empty() {
            self.emit(EventKind::BackgroundTasks { tasks: Vec::new() });
            self.flush_events();
        }
        Ok(self.live_outcome(&lt, limit))
    }

    /// Uma saída do processo no turno. `true`: o turno acabou (a CLI ficou quieta, o fim pedido chegou ou o
    /// processo saiu).
    fn live_out(&mut self, out: Out, lt: &mut LiveTurn, handle: &LiveHandle, spec: &TaskSpec, program: &Path) -> bool {
        let session::Line { events, frame } = match out {
            Out::Line(line) => line,
            Out::Stderr(line) => {
                self.stderr(line);
                return false;
            }
            Out::TooLong(bytes) => {
                self.emit(too_long(bytes));
                return false;
            }
            Out::Notice(text) => {
                self.emit(EventKind::Notice { text });
                return false;
            }
            Out::Event(event) => {
                self.emit_asking(event, lt);
                return false;
            }
            Out::Exited(reason) => {
                lt.exited = Some(reason);
                return true;
            }
        };
        // O começo vem antes dos eventos da linha (o `CliTurn` antes do `SessionStarted` do `init`).
        let mut answered = false;
        let mut stopped_settles = false;
        let mut forgotten = false;
        // Uma mensagem do meio do turno acabou de ser lida, ou o turno começou: outra pode ir.
        let mut next_now = false;
        match &frame {
            Some(Frame::Steer { uuid, accepted }) => {
                if let Some(steer) = lt.steer.as_mut().filter(|s| s.uuid == *uuid) {
                    steer.accepted = Some(*accepted);
                }
                self.resend_steer(handle, lt, spec);
                return false;
            }
            Some(Frame::SteerRead { uuid }) => {
                if lt.steer.as_ref().is_some_and(|s| uuid.as_ref().is_none_or(|u| *u == s.uuid)) {
                    lt.steer = None;
                    lt.closed = false;
                    next_now = true;
                    self.confirm_deliveries();
                }
            }
            Some(Frame::Resting(resting)) => {
                lt.resting = *resting;
                if !*resting {
                    if self.task.waiting == Some(WaitReason::Background) {
                        self.set_waiting(None);
                    }
                } else if lt.ending.is_none() {
                    self.set_waiting(Some(WaitReason::Background));
                    self.pull_resting(handle, lt, spec, program);
                }
            }
            // A CLI parou com a mensagem ainda na fila dela (o turno falhou): ela sai com a próxima, e a tarefa assenta.
            Some(Frame::Settled) => {
                if lt.last.is_some() && lt.steer.as_ref().is_some_and(|s| s.accepted == Some(true)) {
                    lt.steer = None;
                    answered = lt.answer();
                }
            }
            Some(Frame::Lifecycle { uuid, state }) => {
                lt.lifecycle = true;
                match state {
                    Lifecycle::Started => self.entered(lt, uuid),
                    // A CLI a esqueceu sem ler.
                    Lifecycle::Cancelled if lt.take_entering(uuid).is_some() => {
                        lt.more_queued = false;
                        forgotten = true;
                    }
                    _ => {}
                }
                if lt.mine.as_ref() == Some(uuid) {
                    match state {
                        Lifecycle::Queued => {}
                        // A CLI recebeu e começou: as entregas que o turno leva chegaram (ADR 0022).
                        Lifecycle::Started => {
                            lt.started = true;
                            self.confirm_deliveries();
                        }
                        // A mensagem foi atendida (ou interrompida), com ou sem um `system/init` próprio.
                        Lifecycle::Completed | Lifecycle::Cancelled => {
                            self.confirm_deliveries();
                            answered = lt.answer();
                        }
                    }
                }
            }
            Some(Frame::Replay { uuid }) => {
                self.entered(lt, uuid);
                if lt.mine.as_ref() == Some(uuid) {
                    self.confirm_deliveries();
                }
            }
            Some(Frame::BackgroundTasks(list)) => {
                if lt.background != *list {
                    self.emit(EventKind::BackgroundTasks { tasks: list.clone() });
                }
                // Esperando só o segundo plano, o último comando parado pelo app (ADR 0032) não abre turno na CLI: a
                // tarefa assenta aqui, como no fim pedido pelo daemon.
                // Na CLI que não abre turno quando um comando acaba, o último da lista também assenta.
                let quiet = lt.stopped_last || !adapters::live::wakes_after_background(spec.agent);
                let settles = list.is_empty() && quiet && lt.waits_background() && !lt.more_queued;
                lt.background = list.clone();
                // Sem nada em segundo plano, o prazo recomeça na próxima espera.
                if list.is_empty() {
                    lt.bg_deadline = None;
                }
                stopped_settles = settles;
            }
            Some(Frame::TaskNotification(note)) => {
                lt.note = note.summary.clone();
                lt.stopped_last = note.status == "stopped";
            }
            Some(Frame::TurnStarted { .. }) if !lt.in_turn => {
                // É o da nossa mensagem só depois do `started` dela. A CLI fala sozinha quando nada nosso espera, ou
                // depois do aviso de uma tarefa que acabou (o que a faz voltar); sem `command_lifecycle` (CLI antiga)
                // e sem aviso, é o nosso.
                let cli = lt.cli_open || (!lt.started && (!lt.awaiting || lt.note.is_some()));
                lt.cli_open = false;
                if cli {
                    self.emit(EventKind::CliTurn { summary: lt.note.take() });
                } else {
                    lt.started = false;
                }
                lt.in_turn = true;
                lt.closed = false;
                next_now = true;
                if self.start_branch.is_none() {
                    self.start_branch = Some(off_runtime(|| super::turn_notes::branch_now(&self.task)));
                }
                if self.task.waiting == Some(WaitReason::Background) {
                    self.set_waiting(None);
                }
                // Uma mensagem nossa recomeça a conta: o que foi escolhido na pausa não vale mais.
                if !cli {
                    self.held_choice = None;
                }
            }
            _ => {}
        }
        for ev in events {
            if let EventKind::Result { is_error, stop, .. } = &ev {
                self.confirm_deliveries();
                lt.last = Some((*is_error, *stop));
                if lt.ending.is_some() {
                    lt.after_end = lt.last;
                }
            }
            self.follow_scripts(&ev, lt);
            self.emit_asking(ev, lt);
        }
        if stopped_settles {
            return true;
        }
        if next_now {
            self.pull_now(handle, lt, spec, program);
        }
        if let Some(Frame::TurnEnded(end)) = frame {
            lt.in_turn = false;
            lt.cli_open = false;
            lt.closed = true;
            lt.resting = false;
            lt.more_queued = end.more_queued();
            // A CLI que só conta no fim do turno o que deixou rodando.
            if let Some(list) = end.background.clone().filter(|list| *list != lt.background) {
                self.emit(EventKind::BackgroundTasks { tasks: list.clone() });
                lt.background = list;
            }
            for uuid in &end.messages {
                self.entered(lt, uuid);
            }
            // O `result` diz que mensagens atendeu: a nossa pode ter entrado num turno que a CLI abriu sozinha.
            // Numa CLI sem `command_lifecycle` nem a lista, o `result` que não veio de um aviso é o dela.
            if lt.mine.as_ref().is_some_and(|mine| end.messages.contains(mine))
                || (!lt.lifecycle && end.messages.is_empty() && end.origin.is_none() && lt.steer.is_none())
            {
                lt.answer();
            }
            // O turno interrompido fechou.
            if matches!(lt.ending, Some((Ending::Cancel | Ending::Timeout, _))) {
                return true;
            }
            self.resend_steer(handle, lt, spec);
            return self.after_cli_turn(lt, handle, spec, program);
        }
        // O `completed` da mensagem chega depois do `result`: pode ser ele que deixa a CLI quieta.
        if answered && !lt.in_turn && lt.ending.is_none() {
            return self.after_cli_turn(lt, handle, spec, program);
        }
        // A que a CLI esqueceu era o que faltava, entre dois turnos.
        if forgotten && !lt.busy() {
            return match lt.ending {
                Some((Ending::Cancel | Ending::Timeout, _)) => true,
                Some(_) => false,
                None => self.after_cli_turn(lt, handle, spec, program),
            };
        }
        // O daemon encerrou o segundo plano e a lista esvaziou.
        matches!(lt.ending, Some((Ending::Background, _))) && lt.background.is_empty() && !lt.in_turn && !lt.awaiting
    }

    /// Um turno da CLI acabou. `true`: ela está quieta (sem mensagem nossa nem dela na fila e sem segundo plano) e o
    /// trabalho assenta. Com o segundo plano vivo, a tarefa passa a esperá-lo, e a fila pode andar.
    fn after_cli_turn(&mut self, lt: &mut LiveTurn, handle: &LiveHandle, spec: &TaskSpec, program: &Path) -> bool {
        if lt.in_turn || lt.awaiting || lt.more_queued || !lt.entering.is_empty() {
            return false;
        }
        if lt.background.is_empty() {
            return true;
        }
        if lt.ending.is_none() {
            // A mensagem da fila abre uma resposta nova daqui, como no começo de um turno.
            self.mark_branch();
            // A tarefa só assenta com o fim do comando, e quem espera precisa saber já que a resposta falhou e por quê.
            let failed = matches!(lt.last, Some((true, stop)) if stop != Some(crate::model::StopReason::Aborted));
            let failure = if failed { self.failure_kind() } else { None };
            let fresh = self.task.waiting != Some(WaitReason::Background);
            if self.task.failure != failure {
                self.task.failure = failure;
                self.save();
            }
            self.set_waiting(Some(WaitReason::Background));
            // Quem ainda tem tentativa automática segue por ela, e quem só diz os limites por um comando espera o fim da tarefa.
            let retries = self.task.spec.auto_retry > 0 && self.task.turns == 1;
            let choice = self.held_choice.take().filter(|_| failure.is_some());
            if fresh && failure.is_some() && !retries {
                self.planned_resume = match choice {
                    Some(HeldChoice::Dropped) => true,
                    Some(HeldChoice::Asked(asked)) => {
                        off_runtime(|| self.mgr.hold_asked_resume(&self.task, asked, &self.rejected));
                        true
                    }
                    None => adapters::of(self.task.spec.agent).usage_limits_args().is_none()
                        && off_runtime(|| self.mgr.plan_held_resume(&self.task, &self.rejected)),
                };
            }
            let secs = self.mgr.limits().live_background_secs;
            lt.bg_deadline.get_or_insert_with(|| tokio::time::Instant::now() + Duration::from_secs(secs));
            self.pull_queue(handle, lt, spec, program);
        }
        false
    }

    /// Grava o evento e acompanha os pedidos de permissão: com um aberto, a tarefa espera o usuário
    /// (`WaitReason::Permission`) e o relógio do turno para; com o último decidido, a espera sai e o tempo parado
    /// volta ao prazo. O evento vai antes do estado, para quem recebe a tarefa achar o pedido no log.
    fn emit_asking(&mut self, ev: EventKind, lt: &mut LiveTurn) {
        let asking = Asking::of(&ev);
        self.emit(ev);
        match asking {
            Some(Asking::Opened(request_id)) => {
                if lt.asking.is_empty() {
                    lt.asked_at = Some(tokio::time::Instant::now());
                }
                lt.asking.push(request_id);
                self.set_waiting(Some(WaitReason::Permission));
            }
            Some(Asking::Closed(request_id)) => {
                lt.asking.retain(|r| *r != request_id);
                if lt.asking.is_empty() {
                    if let Some(at) = lt.asked_at.take() {
                        lt.credit += at.elapsed();
                    }
                    if self.task.waiting == Some(WaitReason::Permission) {
                        self.set_waiting(None);
                    }
                }
            }
            None => {}
        }
    }

    /// O daemon pede o fim do turno: `interrupt` se a CLI está no meio de um, `stop_task` para cada comando em
    /// segundo plano. `true`: não há o que esperar. Cancelar passa por cima do fim que já corria (prazo, segundo
    /// plano), sem dar mais tempo à CLI.
    fn end_live(&mut self, handle: &LiveHandle, lt: &mut LiveTurn, why: Ending) -> bool {
        let busy = lt.busy();
        if busy && why != Ending::Background {
            // Antes de interromper: a CLI abriria outro turno com elas. Seguem na fila da tarefa.
            for entering in std::mem::take(&mut lt.entering) {
                handle.send_control(Control::CancelMessage(entering.uuid.clone()));
                lt.dropped.push(entering);
            }
            handle.send_control(Control::Interrupt);
        }
        for task in &lt.background {
            handle.send_control(Control::StopTask(task.task_id.clone()));
        }
        if why == Ending::Background && !lt.background.is_empty() {
            let list: Vec<String> = lt.background.iter().map(|t| t.description.clone().unwrap_or_else(|| t.task_id.clone())).collect();
            self.emit(EventKind::Notice {
                text: format!(
                    "os comandos em segundo plano passaram de {} s e foram encerrados: {}",
                    self.mgr.limits().live_background_secs,
                    list.join("; ")
                ),
            });
        }
        let until = lt.ending.map(|(_, at)| at).unwrap_or_else(|| tokio::time::Instant::now() + TERMINATE_GRACE);
        lt.ending = Some((why, until));
        lt.after_end = None;
        match why {
            Ending::Background => lt.background.is_empty(),
            Ending::Cancel | Ending::Timeout => !busy,
        }
    }

    /// O que espera para entrar na conversa, conforme o momento da CLI: a fila do usuário e, sem nada dela para mandar, o que
    /// veio das subtarefas.
    fn pull(&mut self, handle: &LiveHandle, lt: &mut LiveTurn, spec: &TaskSpec, program: &Path) {
        if lt.waits_background() {
            self.pull_queue(handle, lt, spec, program);
        } else if lt.resting {
            self.pull_resting(handle, lt, spec, program);
        } else {
            self.pull_now(handle, lt, spec, program);
        }
    }

    /// O resultado, os avisos e os achados das subtarefas (ADR 0093), numa mensagem do daemon e uma de cada vez. No meio do
    /// turno ela entra entre duas etapas, sem interromper nada. Com a CLI quieta (`quiet`), abre uma resposta, e aí vale a
    /// regra do pai parado ([`Manager::with_mail`]). `true`: escrita.
    ///
    /// No meio de um turno do usuário ela não tira a marca dele: o mesmo conteúdo já entrava ali pelo `wait`. A resposta que
    /// ela abre é do daemon.
    fn pull_mail(&mut self, handle: &LiveHandle, lt: &mut LiveTurn, spec: &TaskSpec, quiet: bool) -> bool {
        self.pull_notice(handle, lt, spec, quiet, |mgr, id, send| mgr.with_mail(id, quiet, send))
    }

    /// Os avisos das esperas (ADR 0079) para quem já respondeu e só espera o segundo plano: abrem uma resposta, no mesmo turno e
    /// com o comando vivo ([`Manager::with_watches`]).
    fn pull_watches(&mut self, handle: &LiveHandle, lt: &mut LiveTurn, spec: &TaskSpec) -> bool {
        // A trava da pergunta lê a resposta no banco.
        self.flush_events();
        self.pull_notice(handle, lt, spec, true, |mgr, id, send| mgr.with_watches(id, send))
    }

    /// Escreve na CLI a mensagem que `take` entrega, com o evento que a mostra na conversa.
    fn pull_notice(
        &mut self,
        handle: &LiveHandle,
        lt: &mut LiveTurn,
        spec: &TaskSpec,
        quiet: bool,
        take: impl FnOnce(&Manager, Uuid, &mut dyn FnMut(&super::deliveries::Mail) -> bool) -> super::Result<bool>,
    ) -> bool {
        let id = self.task.id;
        if lt.steer.is_some() || lt.entering.iter().any(|e| matches!(e.what, Entry::Mail(_))) {
            return false;
        }
        let uuid = Uuid::new_v4().to_string();
        let thread_id = handle.thread_id();
        let steers = adapters::live::send_now(spec.agent) == SendNow::Steer && (!quiet || lt.resting);
        let resume = self.turn.resume.clone().or_else(|| self.task.session_id.clone());
        let mut sent = None;
        let written = off_runtime(|| {
            take(&self.mgr, id, &mut |mail| {
                let turn = Turn { prompt: mail.text.clone(), attachments: Vec::new(), resume: resume.clone(), ..self.turn.clone() };
                let line = if steers {
                    adapters::live::steer_message(spec.agent, &turn, &uuid, thread_id.as_deref(), handle.turn_id().as_deref())
                } else {
                    Some(adapters::live::turn_message(spec.agent, spec, &turn, &uuid, thread_id.as_deref(), &handle.commands()))
                };
                let Some(line) = line else { return false };
                if quiet && !self.mgr.set_asked_by_user(id, false) {
                    return false;
                }
                sent = Some((turn, mail.event.clone()));
                handle.write(line)
            })
        });
        match written {
            Ok(true) => {}
            Ok(false) => return false,
            Err(e) => {
                tracing::warn!(task = %id, "não deu para levar o que chegou ao turno: {e}");
                return false;
            }
        }
        let Some((turn, event)) = sent else { return false };
        // No Claude Code, no meio do turno, ela só aparece na conversa quando o modelo a lê ([`Self::entered`]).
        if !steers && !quiet {
            lt.entering.push(Entering { uuid, what: Entry::Mail(event) });
            return true;
        }
        if steers {
            lt.steer = Some(Steer { uuid: uuid.clone(), turn, accepted: None });
        }
        self.emit(event);
        self.unconfirmed = true;
        lt.mine = Some(uuid);
        lt.awaiting = true;
        lt.started = false;
        lt.closed = lt.closed && steers;
        true
    }

    /// Esperando o segundo plano depois de um `result` que acabou bem, a próxima mensagem da fila vai pelo stdin:
    /// no mesmo processo e no mesmo turno da tarefa, nunca duas sem um `result` entre elas (fora o "enviar agora",
    /// [`Self::pull_now`]). A que pede outra
    /// invocação (anexo numa pasta que o processo não liberou) espera o fim do turno, como hoje. Ela só sai da fila
    /// depois de entregue ao processo ([`Manager::send_first_queued`]).
    fn pull_queue(&mut self, handle: &LiveHandle, lt: &mut LiveTurn, spec: &TaskSpec, program: &Path) {
        // Depois de uma falha a fila espera o usuário, menos quando o limite que a causou renovou.
        let renewed = || off_runtime(|| self.mgr.get_task(self.task.id)).is_ok_and(|task| task.queue.iter().any(|item| item.text == super::LIMIT_MESSAGE));
        if !lt.waits_background() || !(matches!(lt.last, Some((false, _))) || renewed()) {
            return;
        }
        off_runtime(|| self.mgr.drop_ignored_notes(self.task.id));
        if self.write_queued(handle, lt, spec, program, None).is_some()
            || self.pull_mail(handle, lt, spec, true)
            || self.pull_watches(handle, lt, spec)
        {
            self.set_waiting(None);
            self.held_choice = None;
        }
    }

    /// [`Self::pull_queue`] na CLI que não fecha o turno enquanto o comando roda: a próxima da fila entra nele.
    fn pull_resting(&mut self, handle: &LiveHandle, lt: &mut LiveTurn, spec: &TaskSpec, program: &Path) {
        if lt.ending.is_some() || !lt.asking.is_empty() || lt.steer.is_some() {
            return;
        }
        off_runtime(|| self.mgr.drop_ignored_notes(self.task.id));
        if self.write_queued(handle, lt, spec, program, None).is_some()
            || self.pull_mail(handle, lt, spec, true)
            || self.pull_watches(handle, lt, spec)
        {
            lt.resting = false;
            self.set_waiting(None);
            self.held_choice = None;
        }
    }

    /// As mensagens da fila que vão ao turno em andamento, do jeito da CLI ([`SendNow`]): a do "enviar agora"
    /// (ADR 0030) e as que entram sozinhas (`QueuedMessage::enter_turn`, ADR 0073), na ordem da fila. Com uma pergunta
    /// aberta elas esperam a decisão; a que pede outra invocação sai no fim do turno, e as de trás não a passam.
    fn pull_now(&mut self, handle: &LiveHandle, lt: &mut LiveTurn, spec: &TaskSpec, program: &Path) {
        let id = self.task.id;
        let Some(queue) = off_runtime(|| self.mgr.get_task(id)).ok().map(|task| task.queue) else { return };
        // O usuário tirou da fila uma que já foi escrita: a CLI a esquece, se ainda não a leu.
        for gone in lt.entering.extract_if(.., |e| e.queued().is_some_and(|item| !queue.iter().any(|q| q.id == item.id))) {
            handle.send_control(Control::CancelMessage(gone.uuid.clone()));
            lt.dropped.push(gone);
        }
        if lt.ending.is_some() || !lt.asking.is_empty() || !lt.busy() {
            return;
        }
        let wanted = self.mgr.wants_send_now(id);
        match adapters::live::send_now(spec.agent) {
            SendNow::Steer => {
                let next = wanted.or_else(|| queue.first().filter(|q| q.enter_turn).map(|q| q.id));
                if let Some(next) = next.filter(|_| lt.steer.is_none()) {
                    self.write_queued(handle, lt, spec, program, Some(next));
                }
            }
            SendNow::Interrupt => {
                for item in queue {
                    let now = wanted == Some(item.id);
                    let written = lt.entering.iter().find(|e| e.queued().is_some_and(|q| q.id == item.id)).map(|e| e.uuid.clone());
                    if written.is_none() && !now && !item.enter_turn {
                        break;
                    }
                    let item_id = item.id;
                    let Some(uuid) = written.or_else(|| self.enter_queued(handle, lt, spec, program, item)) else { break };
                    if now {
                        self.mgr.forget_send_now(id, item_id);
                        handle.send_control(Control::SendNow(uuid));
                    }
                }
            }
        }
        self.pull_mail(handle, lt, spec, false);
    }

    /// Escreve `item` no meio do turno, na CLI que o lê sozinha entre duas etapas. Ele só sai da fila quando o modelo o lê
    /// ([`Self::entered`]): até lá o usuário ainda pode tirá-lo, e parar o turno não o perde. `None`: pede outro processo.
    fn enter_queued(&mut self, handle: &LiveHandle, lt: &mut LiveTurn, spec: &TaskSpec, program: &Path, mut item: QueuedMessage) -> Option<String> {
        // O esforço que uma mensagem anterior já pediu, mesmo sem ter sido lida.
        let before = lt.entering.iter().rev().find_map(|e| e.queued()?.effort.clone());
        let effort = item.effort.clone().or(before).or_else(|| self.task.spec.effort.clone()).filter(|e| !e.is_empty());
        let Some(fit) = off_runtime(|| self.fit(handle, spec, program, &item, effort)) else {
            off_runtime(|| self.mgr.waits_turn_end(self.task.id, item.id));
            return None;
        };
        let uuid = Uuid::new_v4().to_string();
        let thread_id = handle.thread_id();
        let line = off_runtime(|| adapters::live::turn_message(spec.agent, &fit.spec, &fit.turn, &uuid, thread_id.as_deref(), &handle.commands()));
        if !item.from_user && !off_runtime(|| self.mgr.set_asked_by_user(self.task.id, false)) {
            return None;
        }
        fit.controls.into_iter().for_each(|control| handle.adopt(control));
        if !handle.write(line) {
            return None;
        }
        item.parts = fit.parts;
        lt.entering.push(Entering { uuid: uuid.clone(), what: Entry::Queued(item) });
        Some(uuid)
    }

    /// O modelo leu a mensagem `uuid`, escrita no meio do turno: ela sai da fila, entra na conversa e passa a ser a que o
    /// turno espera. A que o usuário tirou tarde demais também entra: o agent a leu.
    fn entered(&mut self, lt: &mut LiveTurn, uuid: &str) {
        let Some(Entering { uuid, what }) = lt.take_entering(uuid) else { return };
        match what {
            Entry::Queued(item) => {
                off_runtime(|| self.mgr.remove_queued(self.task.id, item.id));
                self.user_spoke(&item);
                if let Some(effort) = &item.effort {
                    self.change_effort(Some(effort.clone()).filter(|e| !e.is_empty()));
                }
                self.emit(item.into_event(Some(uuid.clone())));
            }
            Entry::Mail(event) => {
                self.emit(event);
                self.unconfirmed = true;
                self.confirm_deliveries();
                // O que chegou enquanto esta esperava vai na próxima.
                let _ = self.mgr.inner.mail.send(self.task.id);
            }
        }
        lt.mine = Some(uuid);
        lt.awaiting = true;
        lt.started = false;
    }

    /// Quem abriu o turno: o uso dele é desse pedido. O que a CLI abriu sozinha e o que o daemon mandou são do sistema.
    fn asked_by(&self) -> Option<MessageOrigin> {
        if self.cli_turn || self.turn.by_daemon() { Some(MessageOrigin::System) } else { self.turn.origin }
    }

    /// As referências de `parts` vão cortadas: a opção está ligada e a conversa passou do limite dela.
    fn shortens(&self, parts: &[crate::model::MessagePart]) -> bool {
        let cites = parts.iter().any(|part| matches!(part, crate::model::MessagePart::Reference(_)));
        let context = self.task.context;
        cites && off_runtime(|| self.mgr.shortens_references(context.map(|c| c.used), context.and_then(|c| c.window)))
    }

    /// Uma mensagem da fila entrou no turno. A de quem delegou não é do usuário.
    fn user_spoke(&self, item: &QueuedMessage) {
        if item.from.is_none() {
            off_runtime(|| self.mgr.user_spoke(self.task.id));
        }
    }

    /// O esforço que passou a valer com uma mensagem da fila.
    fn change_effort(&mut self, effort: Option<String>) {
        if effort == self.task.spec.effort {
            return;
        }
        let from = std::mem::replace(&mut self.task.spec.effort, effort.clone());
        self.task.effort_used = None;
        (self.effort_tries, self.effort_since) = (EFFORT_TRIES, Utc::now());
        self.emit(EventKind::SettingsChanged { changes: vec![SettingChange { setting: TurnSetting::Effort, from, to: effort }] });
        self.save();
    }

    /// O que falta para o processo aberto receber `item` com `effort`, se ele serve sem reabrir (só o esforço muda).
    fn fit(&self, handle: &LiveHandle, spec: &TaskSpec, program: &Path, item: &QueuedMessage, effort: Option<String>) -> Option<Fit> {
        // A conversa já começou: na CLI em que a função e as instruções vão na primeira mensagem, elas não se repetem.
        let resume = self.turn.resume.clone().or_else(|| self.task.session_id.clone());
        let mut parts = item.parts.clone();
        crate::model::shorten_references(&mut parts, self.shortens(&item.parts));
        let text = crate::model::compose_sent(&item.text, &parts);
        let prompt = item.author.as_ref().map_or_else(|| text.clone(), |author| told(author, self.task.parent_id, &text));
        let turn = Turn { prompt, parts: Vec::new(), origin: item.origin, plugin: item.plugin.clone(), attachments: item.attachments.clone(), resume, ..self.turn.clone() };
        let spec = TaskSpec { effort, ..spec.clone() };
        let next = self.mgr.live_invocation(self.task.id, &spec, program.to_path_buf(), &turn, &self.tuning);
        match adapters::live::reconcile(spec.agent, &handle.current(), &next) {
            Reconcile::Keep(controls) if controls.iter().all(|c| matches!(c, Control::SetEffort(_))) => Some(Fit { spec, turn, controls, parts }),
            _ => None,
        }
    }

    /// O turno acabou sem o modelo ler a mensagem do meio dele: ela abre o seguinte, uma vez só.
    fn resend_steer(&mut self, handle: &LiveHandle, lt: &mut LiveTurn, spec: &TaskSpec) {
        if lt.ending.is_some() {
            return;
        }
        let Some(steer) = lt.unread_steer(adapters::live::keeps_queue(spec.agent)) else { return };
        let thread_id = handle.thread_id();
        let line = off_runtime(|| adapters::live::turn_message(spec.agent, spec, &steer.turn, &steer.uuid, thread_id.as_deref(), &handle.commands()));
        handle.write(line);
        lt.awaiting = true;
        lt.closed = false;
    }

    /// Escreve no processo a primeira mensagem da fila (só `only`, se dado) quando ela cabe na invocação atual, e a
    /// marca como a mensagem que o turno espera. O esforço que ela traz vai antes, por controle. A que pede outro processo
    /// fica na fila, com a marca de que sai no fim do turno. Devolve o `uuid` dela.
    fn write_queued(&mut self, handle: &LiveHandle, lt: &mut LiveTurn, spec: &TaskSpec, program: &Path, only: Option<Uuid>) -> Option<String> {
        let thread_id = handle.thread_id();
        let id = self.task.id;
        let effort_of = |item: &QueuedMessage| match &item.effort {
            Some(effort) => Some(effort.clone()).filter(|e| !e.is_empty()),
            None => self.task.spec.effort.clone(),
        };
        let fitted = std::cell::RefCell::new(None);
        let unfit = std::cell::Cell::new(None);
        let fits = |item: &QueuedMessage| {
            if only.is_some_and(|only| only != item.id) {
                return false;
            }
            let fit = self.fit(handle, spec, program, item, effort_of(item));
            if fit.is_none() {
                unfit.set(Some(item.id));
            }
            *fitted.borrow_mut() = fit;
            fitted.borrow().is_some()
        };
        let uuid = Uuid::new_v4().to_string();
        // No meio do turno, a CLI que tem um pedido próprio para isso recebe por ele. Sem saber qual é o turno (ele ainda
        // está abrindo), a mensagem fica na fila: o começo dele chama de novo.
        let steers = (only.is_some() || lt.resting) && adapters::live::send_now(spec.agent) == SendNow::Steer;
        let turn_id = handle.turn_id();
        let sent_turn = std::cell::RefCell::new(None);
        let sent_parts = std::cell::RefCell::new(None);
        // Depois de um `result`, a mensagem abre uma resposta nova; no meio de uma, ela só pode tirar a marca do usuário.
        let fresh = only.is_none() && !lt.resting && lt.entering.is_empty();
        let mut marks = self.task.marks.clone();
        let mut noted = false;
        let mut notes = Vec::new();
        let send = |item: &QueuedMessage| {
            let Some(Fit { spec, mut turn, controls, parts }) = fitted.take() else { return false };
            sent_parts.replace(Some(parts));
            if fresh && adapters::live::split_command(&turn.prompt).is_none() {
                notes = self.mgr.turn_notes(id, &mut marks);
                noted = true;
                turn.prompt.push_str(&crate::turn_notes::text(&notes));
            }
            let line = if steers {
                adapters::live::steer_message(spec.agent, &turn, &uuid, thread_id.as_deref(), turn_id.as_deref())
            } else {
                Some(adapters::live::turn_message(spec.agent, &spec, &turn, &uuid, thread_id.as_deref(), &handle.commands()))
            };
            let Some(line) = line else { return false };
            if !item.from_user && !self.mgr.set_asked_by_user(id, false) {
                return false;
            }
            controls.into_iter().for_each(|control| handle.adopt(control));
            sent_turn.replace(Some(turn));
            handle.write(line)
        };
        let item = off_runtime(|| self.mgr.send_first_queued(id, fits, send));
        if let Some(unfit) = unfit.get() {
            off_runtime(|| self.mgr.waits_turn_end(id, unfit));
        }
        let mut item = item?;
        item.parts = sent_parts.take().unwrap_or(item.parts);
        let resumes = if item.text == super::LIMIT_MESSAGE { marks.limit_resumes + 1 } else if item.from_user { 0 } else { marks.limit_resumes };
        (marks.limit_resumes, self.task.marks.limit_resumes) = (resumes, resumes);
        self.user_spoke(&item);
        if fresh && item.from_user {
            off_runtime(|| self.mgr.set_asked_by_user(id, true));
        }
        let effort = effort_of(&item);
        if let Some(turn) = sent_turn.take().filter(|_| steers) {
            lt.steer = Some(Steer { uuid: uuid.clone(), turn, accepted: None });
        }
        self.change_effort(effort);
        self.emit(item.into_event(Some(uuid.clone())));
        if noted {
            self.told = Some(marks);
        }
        if fresh {
            self.start_branch = Some(off_runtime(|| super::turn_notes::branch_now(&self.task)));
        }
        if !notes.is_empty() {
            self.emit(EventKind::TurnNotes { notes });
        }
        lt.mine = Some(uuid.clone());
        lt.awaiting = true;
        lt.started = false;
        lt.closed = lt.closed && steers;
        Some(uuid)
    }

    /// O estado em que o turno na sessão viva assenta.
    fn live_outcome(&self, lt: &LiveTurn, limit: Option<u32>) -> (TaskStatus, Option<i32>, Option<String>) {
        match lt.ending.map(|(why, _)| why) {
            // Um `result` de sucesso que chega depois do pedido vale como sucesso.
            Some(Ending::Cancel) => match lt.after_end {
                Some((false, None)) => (TaskStatus::Completed, None, None),
                _ => (TaskStatus::Cancelled, None, None),
            },
            Some(Ending::Timeout) => timed_out(limit.unwrap_or_default()),
            Some(Ending::Background) | None => {
                if let Some(reason) = &lt.exited
                    && (lt.busy() || lt.last.is_none())
                {
                    return (TaskStatus::Failed, None, Some(format!("a sessão viva do {} terminou no meio do turno ({reason})", self.task.spec.agent.label())));
                }
                match lt.last {
                    None => (TaskStatus::Failed, None, Some("a CLI não respondeu".into())),
                    Some((_, Some(crate::model::StopReason::Aborted))) => (TaskStatus::Cancelled, None, None),
                    Some((true, _)) => (TaskStatus::Failed, None, None),
                    Some((false, _)) => (TaskStatus::Completed, None, None),
                }
            }
        }
    }

    /// Acompanha as chamadas abertas dos scripts do Code Mode. O que o próprio agent faz (pensar, responder, chamar uma
    /// ferramenta, escrever outro script) diz que ele voltou a trabalhar.
    fn follow_scripts(&mut self, ev: &EventKind, lt: &mut LiveTurn) {
        let now = tokio::time::Instant::now();
        let acted = match ev {
            EventKind::ToolCall { parent: Some(_), .. } => false,
            EventKind::ToolCall { id: Some(id), script: Some(script), .. } => {
                lt.script_calls.push((id.clone(), now));
                !self.scripts_seen.contains(script)
            }
            EventKind::ToolResult { id: Some(id), .. } => {
                lt.script_calls.retain(|(call, _)| call != id);
                false
            }
            EventKind::Result { .. } => {
                lt.script_calls.clear();
                true
            }
            EventKind::ToolCall { .. } | EventKind::Message { .. } | EventKind::Thinking { .. } | EventKind::Partial { .. } => true,
            _ => return,
        };
        if acted || lt.script_calls.is_empty() {
            self.agent_works(lt);
        }
        lt.scripts_at = match lt.script_calls.iter().map(|(_, at)| *at + SCRIPT_CALL_LONG).min() {
            Some(due) if acted => Some(due.max(now + SCRIPT_CHECK)),
            Some(due) => Some(lt.scripts_at.unwrap_or(due)),
            None => None,
        };
    }

    /// Um comando de script demora: o agent só espera por ele, e responde a uma mensagem na hora? A CLI não o conta no
    /// stream; quem sabe é o histórico ([`crate::sessions::waits_scripts`]).
    fn check_scripts(&mut self, lt: &mut LiveTurn) {
        let now = tokio::time::Instant::now();
        lt.scripts_at = None;
        let Some(due) = lt.script_calls.iter().map(|(_, at)| *at + SCRIPT_CALL_LONG).min() else { return };
        if due > now {
            self.agent_works(lt);
            lt.scripts_at = Some(due);
            return;
        }
        lt.scripts_at = Some(now + SCRIPT_CHECK);
        let waits = off_runtime(|| {
            let path = self.mgr.terminal_file(&self.task, self.task.session_id.as_deref()?)?;
            crate::sessions::waits_scripts(&path)
        });
        match waits {
            Some(true) if self.task.waiting.is_none() && lt.asking.is_empty() && lt.ending.is_none() => {
                lt.waits_scripts = true;
                self.set_waiting(Some(WaitReason::Background));
            }
            Some(false) => self.agent_works(lt),
            _ => {}
        }
    }

    /// O agent não está mais só esperando os scripts dele.
    fn agent_works(&mut self, lt: &mut LiveTurn) {
        if std::mem::take(&mut lt.waits_scripts) && self.task.waiting == Some(WaitReason::Background) {
            self.set_waiting(None);
        }
    }

    /// Conta o que faz cada script do Code Mode, pelo histórico da sessão. A CLI o grava um instante depois de rodar as
    /// primeiras chamadas: a busca repete nos eventos seguintes, e o fim do turno é a última chance.
    fn announce_scripts(&mut self, kind: &EventKind) {
        const TRIES: u8 = 8;
        const EVERY: std::time::Duration = std::time::Duration::from_millis(150);
        if let EventKind::ToolCall { script: Some(id), .. } = kind && self.scripts_seen.insert(id.clone()) {
            self.scripts.push((id.clone(), 0));
        }
        let settled = matches!(kind, EventKind::Message { .. } | EventKind::Thinking { .. } | EventKind::Result { .. });
        if self.scripts.is_empty() || matches!(kind, EventKind::Partial { .. })
            || (!settled && self.scripts_tried.is_some_and(|at| at.elapsed() < EVERY)) {
            return;
        }
        self.scripts_tried = Some(std::time::Instant::now());
        let Some(path) = self.task.session_id.as_deref().and_then(|s| off_runtime(|| self.mgr.terminal_file(&self.task, s))) else { return };
        for (id, tries) in std::mem::take(&mut self.scripts) {
            match off_runtime(|| crate::sessions::script_title(&path, &id)) {
                Some(title) => self.emit(EventKind::Script { id, title }),
                None if tries + 1 < TRIES => self.scripts.push((id, tries + 1)),
                None => {}
            }
        }
    }

    /// Procura o esforço do turno quando o agent já fez algo, para a tela não esperar o fim dele.
    fn note_effort(&mut self, kind: &EventKind) {
        const EVERY: Duration = Duration::from_millis(150);
        let worked = matches!(kind, EventKind::Message { .. } | EventKind::Thinking { .. } | EventKind::ToolCall { .. } | EventKind::ToolResult { .. });
        if self.effort_tries == 0 || !worked || self.effort_tried.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        self.effort_tries -= 1;
        self.effort_tried = Some(std::time::Instant::now());
        let before = self.task.effort_used.clone();
        if self.read_effort() {
            self.effort_tries = 0;
            if self.task.effort_used != before {
                self.save();
            }
        }
    }

    /// Lê no histórico da CLI o esforço deste turno ([`crate::sessions::turn_effort`]). `false`: ela ainda não o gravou.
    fn read_effort(&mut self) -> bool {
        let Some(session) = self.task.session_id.as_deref() else { return false };
        let found = off_runtime(|| {
            let path = self.mgr.terminal_file(&self.task, session)?;
            crate::sessions::turn_effort(&path, self.task.spec.agent, self.effort_since)
        });
        let Some(effort) = found else { return false };
        self.task.effort_used = Some(effort);
        true
    }

    /// Troca o que a CLI informou como total da sessão pelo valor deste turno, e mede o tempo real do turno quando
    /// a CLI não informa uma duração por turno.
    fn settle(&mut self, kind: &mut EventKind) {
        let EventKind::Result { text, stop, cost_usd, tokens, duration_ms, cumulative, .. } = kind else { return };
        if *stop == Some(crate::model::StopReason::Error)
            && self.failure_of(text.as_deref().unwrap_or_default()) == Some(crate::model::FailureKind::RateLimit)
        {
            *stop = Some(crate::model::StopReason::RateLimit);
        }
        if duration_ms.is_none() {
            *duration_ms = self.task.started_at.map(|s| (Utc::now() - s).num_milliseconds().max(0) as u64);
        }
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

    fn stderr(&mut self, line: String) {
        let adapter = adapters::of(self.task.spec.agent);
        if self.recoverable && self.turn.resume.as_deref().is_some_and(|id| adapter.missing_session(line.trim(), id)) {
            self.missing_session = true;
        }
        self.emit(adapter.parse_stderr(line));
    }

    /// Guarda onde a CLI diz que o agent está ([`crate::agent_folder`]).
    fn agent_at(&mut self, dir: &str, moved: bool) {
        use crate::agent_folder::{Seen, locate};
        let folder = match off_runtime(|| locate(self.task.run_dir(), dir, moved)) {
            Seen::Home => None,
            Seen::Away(folder) => Some(folder),
            Seen::Elsewhere => return,
        };
        if self.task.agent_folder != folder {
            self.task.agent_folder = folder;
            self.save();
        }
    }

    fn emit(&mut self, mut kind: EventKind) {
        if let EventKind::AgentFolder { dir, moved } = &kind {
            self.agent_at(dir, *moved);
            return;
        }
        // Fora da pasta da tarefa, o agent pode trocar de branch com qualquer ferramenta.
        if matches!(kind, EventKind::ToolResult { .. }) && let Some(at) = self.task.agent_folder.clone()
            && std::path::Path::new(&at.dir).is_dir()
        {
            self.agent_at(&at.dir, true);
        }
        if let EventKind::BackgroundTasks { tasks } = &kind {
            self.listed = !tasks.is_empty();
        }
        if matches!(kind, EventKind::ToolCall { .. } | EventKind::Message { .. } | EventKind::Thinking { .. }
            | EventKind::ToolResult { .. } | EventKind::Result { is_error: false, .. }) {
            self.recoverable = false;
        }
        if let EventKind::Context { used, window } = kind {
            if let Some(used) = used {
                self.meter.measured(used);
            }
            let old = self.task.context;
            if let Some(used) = used.or(old.map(|c| c.used)) {
                let window = window.or(old.and_then(|c| c.window));
                let model = self.task.model_used.as_deref().or(self.task.spec.model.as_deref());
                self.task.context = Some(crate::model::ContextUse { used, window, limit: self.tuning.compaction(model, window) });
            }
            if self.task.context != old { self.save(); }
            self.context_seen = true;
            return;
        }
        if let EventKind::Retry { attempt, max, delay_ms, reason } = &kind {
            let at = Utc::now();
            let next_at = delay_ms.and_then(|ms| i64::try_from(ms).ok()).map(|ms| at + chrono::Duration::milliseconds(ms.min(24 * 3_600_000)));
            self.task.retry = Some(crate::model::ProviderRetry { attempt: *attempt, max: *max, reason: reason.clone(), at, next_at });
            self.save();
        }
        // O modelo respondeu, ou o turno acabou: a CLI não está mais tentando.
        if matches!(kind, EventKind::Partial { .. } | EventKind::Message { .. } | EventKind::Thinking { .. } | EventKind::ToolCall { .. } | EventKind::Result { .. })
            && self.task.retry.take().is_some()
        {
            self.save();
        }
        self.settle(&mut kind);
        self.announce_scripts(&kind);
        self.note_effort(&kind);
        // Imagem de ferramenta vai para a pasta de anexos; o evento segue só com o nome.
        if let EventKind::ToolResult { images, .. } = &mut kind && !images.is_empty() {
            off_runtime(|| {
                self.mgr.read_local_images(&self.task, images);
                self.mgr.keep_tool_images(self.task.id, images);
            });
        }
        // Com uso extra ligado, a janela vem recusada e o trabalho segue: a ferramenta chamada depois mostra isso.
        match &kind {
            EventKind::RateLimit { limits } => {
                self.rejected = limits.iter().filter(|l| l.status == crate::model::LimitStatus::Rejected).cloned().collect();
            }
            EventKind::ToolCall { .. } => self.rejected.clear(),
            _ => {}
        }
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
            EventKind::SessionStarted { session_id, model, .. } => {
                new_session = (self.turn.resume.is_none() || self.turn.fork) && self.task.session_id.as_ref() != Some(session_id);
                // A cópia já tem o id dela: reabrir a CLI daqui em diante continua a cópia, sem copiar de novo.
                if std::mem::take(&mut self.turn.fork) {
                    self.turn.resume = Some(session_id.clone());
                }
                self.task.session_id = Some(session_id.clone());
                self.meter.session(session_id);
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
                            model, provider: None, plan: None, tokens, money, attribution, partial: true, origin: self.asked_by() });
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
            EventKind::Compacted { before, after, .. } => self.meter.compacted(*before, *after),
            _ => {}
        }

        // A resposta que uma ferramenta leu entra logo depois do resultado dela e, no máximo, antes do fim do turno.
        let answers_after = matches!(kind, EventKind::ToolResult { .. });
        if matches!(kind, EventKind::Result { .. }) {
            self.log_read_answers();
        }
        self.seq += 1;
        self.pending.push(TaskEvent {
            task_id: self.task.id,
            seq: self.seq,
            ts: at,
            kind,
        });
        if answers_after {
            self.log_read_answers();
        }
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

    fn log_read_answers(&mut self) {
        for kind in self.mgr.take_read_answers(self.task.id) {
            self.seq += 1;
            self.pending.push(TaskEvent { task_id: self.task.id, seq: self.seq, ts: Utc::now(), kind });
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

    /// A falha no log do daemon, com o que a CLI e o daemon disseram dela. O pedido e a resposta ficam só na conversa ([`failure_text`]).
    fn log_failure(&self, reason: Option<&str>) {
        let task = &self.task;
        let said = match reason {
            Some(reason) => reason.to_owned(),
            None => off_runtime(|| self.mgr.inner.store.tail_events(task.id, 50)).map(|events| failure_text(&events)).unwrap_or_default(),
        };
        let secs = task.started_at.map(|at| (Utc::now() - at).num_seconds());
        tracing::warn!(
            task = %task.id, agent = task.spec.agent.as_str(), kind = task.failure.map(tracing::field::debug), exit = task.exit_code, secs,
            "a tarefa falhou: {}", crate::redaction::clip(&crate::redaction::redact(if said.is_empty() { "o motivo está na conversa" } else { &said }), 600)
        );
    }

    /// Procura a causa da falha nos erros deste turno (stderr, erros e o resultado com erro).
    fn failure_kind(&self) -> Option<crate::model::FailureKind> {
        let events = off_runtime(|| self.mgr.inner.store.tail_events(self.task.id, 200)).ok()?;
        let mut text = self.task.summary.clone().unwrap_or_default();
        for event in events.iter().rev() {
            match &event.kind {
                EventKind::UserMessage { .. } | EventKind::Rewound { .. } | EventKind::Delivery { .. } | EventKind::Watched { .. } | EventKind::PanelRefused { .. } | EventKind::Status { .. } => break,
                EventKind::Stderr { line } => text.push_str(&format!("\n{line}")),
                EventKind::Error { message } => text.push_str(&format!("\n{message}")),
                EventKind::Result { text: Some(t), is_error: true, .. } => text.push_str(&format!("\n{t}")),
                EventKind::Raw { line } => text.push_str(&format!("\n{line}")),
                _ => {}
            }
        }
        self.failure_of(&text)
    }

    /// A causa pelo texto do erro. Sem uma conhecida, vale a recusa por limite que a CLI informou à parte: o texto dela muda.
    fn failure_of(&self, text: &str) -> Option<crate::model::FailureKind> {
        crate::model::FailureKind::classify(text).or((!self.rejected.is_empty()).then_some(crate::model::FailureKind::RateLimit))
    }

    fn forced(&self) -> bool {
        self.mgr.inner.forced.lock().unwrap().contains(&self.task.id)
    }

    /// Uma pausa segura a tarefa. "Começar agora" fura a do projeto, e não a do plano.
    fn held(&self) -> bool {
        off_runtime(|| self.mgr.plan_paused(&self.task) || (!self.forced() && self.mgr.paused_for(&self.task)))
    }

    fn set_waiting(&mut self, reason: Option<WaitReason>) {
        if self.task.waiting != reason {
            // A falha da resposta anterior vale até o agent voltar a trabalhar.
            if self.task.waiting == Some(WaitReason::Background) && self.task.failure.take().is_some() {
                let planned = std::mem::take(&mut self.planned_resume);
                self.task.limit_resume = None;
                self.held_choice = match off_runtime(|| self.mgr.take_limit_resume(self.task.id)) {
                    Ok(Some(resume)) if resume.asked => Some(HeldChoice::Asked(resume)),
                    Ok(None) if planned => Some(HeldChoice::Dropped),
                    Ok(_) => None,
                    Err(e) => {
                        tracing::warn!(task = %self.task.id, "a volta depois do limite não foi desmarcada: {e}");
                        None
                    }
                };
            }
            self.task.waiting = reason;
            self.save();
        }
    }

    /// O agent parou: guarda a branch em que ele deixou a pasta. Se a mensagem não chegou à CLI, ele não mexeu em nada.
    fn mark_branch(&mut self) {
        if self.told.is_none()
            && let Some(start) = self.start_branch.take()
        {
            off_runtime(|| super::turn_notes::mark_branch(&mut self.task, start.as_deref()));
        }
    }

    /// A CLI escreveu: os avisos e as entregas que este turno leva chegaram.
    fn confirm_deliveries(&mut self) {
        if let Some(marks) = self.told.take() {
            self.task.marks = marks;
        }
        if std::mem::take(&mut self.unconfirmed)
            && let Err(e) = off_runtime(|| self.mgr.inner.store.confirm_deliveries(self.task.id))
        {
            tracing::error!(task = %self.task.id, "falha ao confirmar as entregas do turno: {e:#}");
        }
    }

    /// A tarefa termina sem abrir a CLI (cancelada ou falha numa das esperas), com o motivo no resumo.
    fn end_waiting(&mut self, status: TaskStatus, summary: Option<String>) {
        // O pedido que a CLI não chegou a receber continua sendo de quem o escreveu: fora do log ele sumiria da conversa, e
        // «Repetir a última mensagem» mandaria a anterior. Sem `message_id`: a CLI não tem como voltar a ele.
        if !self.cli_turn && !self.recovering && !self.turn.by_daemon() {
            self.turn.message_id = None;
            crate::model::shorten_references(&mut self.turn.parts, false);
            self.emit(self.turn.event());
        }
        if status == TaskStatus::Failed {
            self.log_failure(summary.as_deref());
        }
        self.task.finished_at = Some(Utc::now());
        if summary.is_some() {
            self.task.summary = summary;
        }
        self.finish(status);
    }

    /// Fim do turno: grava o estado do trabalho, com o evento.
    fn finish(&mut self, status: TaskStatus) {
        // "Começar agora" vale para este turno: o pedido que chegou com a CLI já abrindo não fura a pausa do seguinte.
        self.mgr.inner.forced.lock().unwrap().remove(&self.task.id);
        let cancellable = !self.cancel_seen && self.before_fix.is_none();
        let status = match self.before_fix.take() {
            Some(before) => self.end_fix(status, before),
            None => status,
        };
        self.task.waiting = None;
        self.task.retry = None;
        self.log_read_answers();
        // O contexto deste turno, uma vez só: `Task.context` guarda só o último.
        if let Some(c) = self.task.context.filter(|_| std::mem::take(&mut self.context_seen)) {
            self.seq += 1;
            let kind = EventKind::Context { used: Some(c.used), window: c.window };
            self.pending.push(TaskEvent { task_id: self.task.id, seq: self.seq, ts: Utc::now(), kind });
        }
        self.flush_events();
        // Antes do aviso de que o turno acabou: quem o recebe já acha a linha.
        self.save_context();
        let seq = self.seq + 1;
        // Só o turno que terminou bem pergunta; a falha também deixa texto em `summary`.
        self.task.asking = status.succeeded()
            && off_runtime(|| self.mgr.still_asks(self.task.id, self.task.summary.as_deref()));
        self.work_done = off_runtime(|| self.mgr.close_turn(&mut self.task, status, Some(seq), cancellable));
        self.seq = seq;
        // A próxima da fila não espera o que vem depois do fim do turno.
        self.ticket = None;
    }

    /// O contexto do turno vai para o histórico de uso; a composição entra na linha quando a CLI responder. Falhar não muda
    /// o turno.
    fn save_context(&mut self) {
        let context = self.task.context;
        let window = context.and_then(|c| c.window);
        let limit = self.tuning.compaction(self.task.model_used.as_deref().or(self.task.spec.model.as_deref()), window).map(|l| l.tokens);
        let groups = self.context_groups.take();
        let Some(row) = self.meter.take(&self.task, window, limit) else { return };
        let (id, turn, seq) = (row.task_id, row.turn, self.seq);
        if let Err(e) = off_runtime(|| self.mgr.inner.store.save_turn_context(&self.task, row, seq)) {
            tracing::error!(task = %id, "falha ao gravar o contexto do turno: {e:#}");
            return;
        }
        let Some(groups) = groups else { return };
        let mgr = self.mgr.clone();
        tokio::spawn(async move {
            if let Ok(Some(groups)) = groups.await
                && let Err(e) = off_runtime(|| mgr.inner.store.save_context_groups(id, turn, seq, &groups))
            {
                tracing::error!(task = %id, "falha ao gravar o que ocupava o contexto: {e:#}");
            }
        });
    }

    /// O fim do turno que corrige um painel (ADR 0066). O trabalho já estava pronto, e um defeito na tela não o desfaz: se a
    /// correção falha ou é interrompida, a tarefa volta ao que era; se dá certo, o resultado só troca o painel.
    fn end_fix(&mut self, status: TaskStatus, before: Option<String>) -> TaskStatus {
        let wrong = self.turn.panel.as_ref().map(|refused| refused.panels.clone()).unwrap_or_default();
        if status.succeeded() {
            // Sem texto novo, o que está em `summary` ainda é o de antes.
            if let (Some(before), Some(fix)) = (&before, &self.task.summary)
                && before != fix
            {
                self.task.summary = Some(crate::panels::replace_panels(before, &wrong, fix));
            }
            return status;
        }
        self.fix_failed = true;
        self.task.summary = before;
        self.task.failure = None;
        self.task.exit_code = None;
        self.emit(EventKind::Notice { text: "A correção do painel não terminou. O resultado da tarefa continua o mesmo.".into() });
        TaskStatus::Completed
    }

    fn park(&self, parked: bool) {
        if let Some(ticket) = &self.ticket {
            ticket.park(parked);
        }
    }

    /// O que mudou enquanto a subtarefa esperava a vez: a revisada e a worktree, criada agora. `Err`
    /// com o estado em que ela termina sem abrir a CLI.
    async fn open_subtask(&mut self) -> std::result::Result<(), (TaskStatus, String)> {
        if !self.gated {
            return Ok(());
        }
        let (mgr, task) = (self.mgr.clone(), self.task.clone());
        let opened = tokio::task::spawn_blocking(move || mgr.open_subtask(&task)).await;
        let opened = opened.unwrap_or_else(|e| Err((TaskStatus::Failed, e.to_string())))?;
        if let Some((worktree, included)) = opened {
            self.task.worktree = Some(worktree);
            self.included = included;
            self.save();
        }
        Ok(())
    }

    fn set_status(&mut self, status: TaskStatus) {
        self.task.status = status;
        if status != TaskStatus::Queued {
            self.task.waiting = None;
        }
        self.emit(EventKind::Status { status, cancelled_by: None });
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

/// Os últimos erros do turno, para o log. Só o que não pode ser conversa nem arquivo:
/// - o que o daemon anotou e o erro que a CLI manda à parte (`Error`), menos o do `apply_patch`, que cita linhas do arquivo;
/// - a linha do stderr com cara de erro;
/// - do `Result`, só o erro da API que o Claude Code marca no começo. O texto dele também pode ser a **resposta do agent**: o
///   Antigravity, o Codex e o Oh My Pi a põem ali quando a CLI não manda um erro.
fn failure_text(events: &[TaskEvent]) -> String {
    const LINES: usize = 4;
    let in_stderr = |line: &str| {
        let line = line.to_lowercase();
        ["error", "erro:", "fatal", "failed", "denied", "refused", "panic", "not found"].iter().any(|word| line.contains(word))
    };
    let mut lines: Vec<&str> = events
        .iter()
        .rev()
        .take_while(|event| !matches!(event.kind, EventKind::UserMessage { .. } | EventKind::Delivery { .. } | EventKind::Watched { .. }))
        .filter_map(|event| match &event.kind {
            EventKind::Stderr { line } => Some(line.as_str()).filter(|line| in_stderr(line)),
            EventKind::Error { message } => Some(message.as_str()),
            EventKind::Result { text: Some(text), is_error: true, .. } => text.lines().next().filter(|line| line.starts_with("API Error")),
            _ => None,
        })
        .filter(|line| !line.contains("apply_patch") && !line.trim().is_empty())
        .take(LINES)
        .collect();
    lines.reverse();
    lines.join(" | ")
}

/// Encerra a árvore da CLI (ela costuma ter filhos): no Unix, SIGTERM no grupo e SIGKILL ao que restar após 5s; no
/// Windows, o Job Object na hora.
async fn terminate(child: &mut Spawned) {
    child.terminate(TERMINATE_GRACE).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turno_aberto_pela_cli_ja_conta_como_em_andamento() {
        // Cancelar antes de o `system/init` guardado ser lido ainda manda `interrupt`.
        let cli = LiveTurn::new(true);
        assert!(cli.busy() && !cli.waits_background());
        // O `init` dele é o turno da CLI, e o `result` fecha.
        let daemon = LiveTurn::new(false);
        assert!(!daemon.busy());
    }

    #[test]
    fn a_sessao_nova_recebe_a_referencia_inteira_e_o_log_deixa_de_dizer_que_encurtou() {
        use crate::model::{MessagePart, TaskEvent, compose, compose_sent};
        let store = crate::Store::in_memory().unwrap();
        let task: Task = serde_json::from_value(serde_json::json!({ "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "p", "cwd": "/p", "status": "running", "created_at": Utc::now() })).unwrap();
        store.save_task(&task).unwrap();
        let parts = serde_json::json!([{ "type": "reference", "kind": "git", "label": "", "text": "x".repeat(2000), "shortened": 2000 }]);
        let kind = serde_json::from_value(serde_json::json!({ "type": "user_message", "text": "veja", "parts": parts })).unwrap();
        store.append_event(&TaskEvent { task_id: task.id, seq: 1, ts: Utc::now(), kind }).unwrap();
        unmark_shortened(&store, task.id, 1).unwrap();
        let Some(EventKind::UserMessage { parts, .. }) = store.event_at(task.id, 1).unwrap().map(|e| e.kind) else { panic!() };
        assert!(matches!(&parts[..], [MessagePart::Reference(r)] if r.shortened.is_none()));
        assert_eq!(compose_sent("veja", &parts), compose("veja", &parts));
        unmark_shortened(&store, task.id, 9).unwrap();
    }

    #[test]
    fn a_falha_no_log_leva_so_os_erros_do_turno() {
        let id = Uuid::new_v4();
        let kinds = vec![
            EventKind::Stderr { line: "erro do turno anterior".into() },
            serde_json::from_value(serde_json::json!({ "type": "user_message", "text": "o pedido da pessoa" })).unwrap(),
            serde_json::from_value(serde_json::json!({ "type": "message", "text": "a resposta do agent" })).unwrap(),
            EventKind::Stderr { line: "Error: ECONNREFUSED".into() },
            EventKind::Stderr { line: "  ".into() },
            EventKind::Error { message: "processo terminou com exit status: 1".into() },
        ];
        let events: Vec<TaskEvent> =
            kinds.into_iter().enumerate().map(|(seq, kind)| TaskEvent { task_id: id, seq: seq as u64, ts: Utc::now(), kind }).collect();
        assert_eq!(failure_text(&events), "Error: ECONNREFUSED | processo terminou com exit status: 1");
        assert_eq!(failure_text(&events[..3]), "");
    }

    /// Cada CLI põe a resposta do agent no resultado que falhou, quando não tem um erro para pôr.
    #[test]
    fn a_resposta_do_agent_nunca_vai_para_o_log_da_falha() {
        use crate::model::AgentKind;
        let answer = "RESPOSTA: o contrato da Maria";
        let turn = |agent, lines: &[serde_json::Value]| {
            let mut state = adapters::ParseState::default();
            let kinds = lines.iter().flat_map(|line| adapters::parse_line(agent, &line.to_string(), &mut state)).collect::<Vec<_>>();
            assert!(kinds.iter().any(|kind| matches!(kind, EventKind::Result { is_error: true, text: Some(text), .. } if text.contains(answer))), "{agent:?}: {kinds:?}");
            kinds.into_iter().enumerate().map(|(seq, kind)| TaskEvent { task_id: Uuid::nil(), seq: seq as u64, ts: Utc::now(), kind }).collect::<Vec<_>>()
        };
        let agy = serde_json::json!({ "event": "result", "result": { "status": "ERROR", "response": answer, "error": { "message": "quota exceeded" } } });
        let omp = serde_json::json!({ "type": "agent_end", "messages": [{ "role": "assistant", "stopReason": "error", "content": [{ "type": "text", "text": answer }] }] });
        let said = serde_json::json!({ "type": "message_end", "message": { "role": "assistant", "content": [{ "type": "text", "text": answer }] } });
        let claude = serde_json::json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "result": answer });
        for (agent, lines) in [(AgentKind::Agy, vec![agy]), (AgentKind::Omp, vec![said, omp]), (AgentKind::ClaudeCode, vec![claude])] {
            assert_eq!(failure_text(&turn(agent, &lines)), "", "{agent:?}");
        }
        let api = serde_json::json!({ "type": "result", "subtype": "success", "is_error": true, "result": format!("API Error: 529 Overloaded\n{answer}") });
        assert_eq!(failure_text(&turn(AgentKind::ClaudeCode, &[api])), "API Error: 529 Overloaded");
        let patch = vec![EventKind::Error { message: "apply_patch verification failed: Failed to find expected lines: let senha = 1;".into() }];
        let patch: Vec<_> = patch.into_iter().map(|kind| TaskEvent { task_id: Uuid::nil(), seq: 0, ts: Utc::now(), kind }).collect();
        assert_eq!(failure_text(&patch), "");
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
