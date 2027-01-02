//! Sessão viva do Claude Code (ADR 0028): um processo `claude -p --input-format stream-json` por tarefa, aberto no
//! primeiro turno e mantido entre os turnos. O protocolo (o que se escreve e como se lê) é de
//! `adapters::claude::session`; aqui ficam o processo, a escrita, a leitura, a ociosidade e o teto. O turno em si
//! (do começo que a CLI anuncia até ela ficar quieta) é do `Runner` (`runner.rs`).
//!
//! # Regras
//!
//! - **Mapa `live`** (tarefa → processo, [`LiveMap`]), separado de `running` (tarefa → turno). É trava folha, como
//!   `running`: ninguém pega `claims` com ela na mão, e nada aqui espera outra trava com ela segura (o token do MCP
//!   cai depois de soltá-la).
//! - **Um dono por processo:** uma task do runtime ([`Actor`]) lê o stdout e o stderr o tempo todo e é a única que
//!   escreve no stdin. O turno se prende a ela ([`LiveHandle::attach`]) e recebe as linhas já lidas ([`Out`]). Sem
//!   turno preso, o que chega é saída atrasada, gravada no log sem abrir turno, ou um `system/init` novo: a CLI
//!   abriu um turno sozinha, e o `Manager` abre um turno da tarefa para ele (`Manager::open_cli_turn`), que recebe
//!   as linhas guardadas enquanto ele abria; até ele se prender (também depois de aberto, enquanto o `Runner` não
//!   chega, com o prazo de `OPEN_CLI_TURN_WAIT`), o processo conta como ocupado, e se fechar antes as linhas guardadas
//!   vão para o log. Ao se soltar, o turno devolve o que não leu, e um `system/init` ali vira turno
//!   da CLI do mesmo jeito.
//! - **Saída atrasada só sob `claims` e sem turno** (`append_late`): o `Runner` e o terminal numeram os eventos por
//!   conta própria, e o banco grava por cima (`INSERT OR REPLACE`); com turno aberto, ela espera ele acabar.
//! - **Ocupado e ocioso por número** (`Entry::claim`): quem ocupa o processo (a abertura, `live_claim`, o turno da CLI
//!   abrindo) recebe um número, e só esse número o solta (`live_release`). O fim de um turno chega ao [`Actor`] pelo
//!   canal, depois de o turno seguinte já poder ter ocupado o processo; sem o número, ele marcaria ocioso um processo
//!   em uso, e o teto o despejaria no meio do turno.
//! - **A reconciliação é contra o processo de agora** (`LiveHandle::current`): a abertura mais os controles que a CLI
//!   aceitou depois.
//! - **Só o `Manager` escreve no stdin**, por [`LiveHandle`]; o `Runner` nunca manda duas mensagens sem um `result`
//!   entre elas.
//! - **Pedido da CLI que o host não atende é recusado na hora:** num processo sem `--permission-prompt-tool`, ou num
//!   que o tem só para as perguntas (`full` ainda pede a remoção de caminho crítico), um `can_use_tool` de outra ferramenta recebe `deny` com o motivo, e outro `control_request`, erro.
//!   Nenhum evento vai ao log.
//! - **Perguntas (`AskUserQuestion`, ADR 0030):** o processo de uma tarefa com alguém para responder abre com
//!   `--permission-prompt-tool stdio` em qualquer autonomia, e a pergunta fica aberta até
//!   a resposta, o prazo, o cancelamento ou a queda. A resposta (`PermissionAnswer.answers`) só passa com uma
//!   resposta para cada pergunta, conferida contra as do pedido, e volta à CLI em `updatedInput.answers`. O Antigravity e o
//!   Codex perguntam por pedidos próprios, que chegam aqui como o mesmo quadro (`adapters::live::asks`, `allow_line`).
//! - **Pedidos abertos:** no processo aberto com `--permission-prompt-tool stdio`, o `can_use_tool` de uma pergunta vira
//!   `EventKind::PermissionRequest` na linha entregue ao turno e fica aberto só aqui, no [`Actor`] (pedidos abertos
//!   não sobrevivem ao processo). Todo pedido tem fim, sempre com um `EventKind::PermissionDecision` entregue como
//!   [`Out::Event`]: a resposta do usuário (`Manager::answer_permission`, que o [`Actor`] escreve: vale a primeira),
//!   o prazo (`Limits.permission_timeout_secs`, `deny` "sem resposta do usuário"), o `control_cancel_request` da CLI
//!   (`cancelled`, sem resposta) ou o processo que sai ou fecha (`shutdown`). A sugestão escolhida volta com destino
//!   `session` (`session::PermissionUpdate::to_cli`): nada é gravado na pasta da tarefa.
//! - **A resposta do `initialize` traz dados da conta (e-mail):** só o sucesso ou o erro de um controle sai do
//!   [`Actor`], nunca o payload (nem em log, nem em evento, nem no banco). Resposta com um id que não é de um
//!   controle nosso (o eco da resposta a um `can_use_tool`) é ignorada.
//! - **Abertura conferida:** o `initialize` responde em [`INIT_TIMEOUT`], ou o processo fecha e o turno roda no modo
//!   por turno, com o motivo no log da tarefa (`EventKind::Notice`).
//! - **Fecha** por ociosidade (`Limits.live_idle_secs`) e por excesso (`Limits.live_sessions`, sai o ocioso mais
//!   antigo), só sem turno; ao abrir o terminal da tarefa, mesclar ou descartar a worktree
//!   (também os de quem roda nela sem ser o dono, como o revisor: `close_live_within`), apagar a tarefa,
//!   reabrir (`session::reconcile`) e no desligamento. O fechamento é `end_session`, o stdin fechado e a árvore de
//!   processos se ele não sair em `TERMINATE_GRACE`. Fechar com comando em segundo plano vivo grava no log da
//!   tarefa que ele foi encerrado.
//! - **O token do MCP vive com o processo:** emitido na abertura e derrubado quando ele sai do mapa.
//! - **Aquecer** (`Manager::warm_session`) abre o processo de uma tarefa ociosa com sessão, sem mensagem, com a mesma
//!   invocação que o próximo turno montaria (então ele o reaproveita). Só numa vaga livre (não despeja ninguém), sem
//!   mexer na tarefa, e segurando `claims` dela até o `initialize`: quem confere a tarefa e age espera, e a ordem das
//!   travas não muda (`claims` antes de `live`). O processo aquecido fecha pela ociosidade de sempre.
//! - **Limite de compactação** (ADR 0075) vai na invocação por `adapters::Tuning`, como o prazo do cache: mudar reabre o processo.
//! - **Prazo do cache** (`CacheTtl` da conta, `adapters::claude::with_cache_ttl`) vai no ambiente da invocação, nos
//!   dois modos: trocar o prazo reabre o processo vivo pela `session::reconcile`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::process::{ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use uuid::Uuid;

use crate::adapters::claude::session::{self, BackgroundTask, Control, Frame, PermissionRequest};
use crate::adapters::live::SlashCommand;
use crate::adapters::running::{MAX_OUTPUT, Output, plain};
use crate::adapters::{self, Invocation, MCP_TOKEN_ENV, ParseState};
use crate::model::{AgentKind, BackgroundCommand, BusMessage, EventKind, PermissionBy, TaskEvent, WarmOutcome};
use crate::nofollow::Dir;
use crate::process::{CappedLines, Line, Spawned, Tree};
use crate::store::off_runtime;

use super::runner::{DRAIN_GRACE, MAX_LINE_BYTES, TERMINATE_GRACE};
use super::{Inner, Manager, ManagerError};

/// Prazo da resposta ao `initialize` na abertura (a CLI real responde em 0,5 s; a partida a frio é mais lenta).
pub(super) const INIT_TIMEOUT: Duration = Duration::from_secs(30);
/// Prazo da lista de comandos de barra, quando a primeira mensagem do processo parece um.
const COMMANDS_TIMEOUT: Duration = Duration::from_secs(10);
/// Prazo da resposta a um controle de antes da mensagem (modo de permissão, modelo).
pub(super) const CONTROL_TIMEOUT: Duration = Duration::from_secs(10);

/// O número com que o turno que abre o processo o ocupa ([`Entry::claim`]).
const OPEN_CLAIM: u64 = 1;

/// Quanto o turno que a CLI abriu sozinha espera a tarefa sair de um turno que ainda fecha.
const OPEN_CLI_TURN_WAIT: Duration = Duration::from_secs(10);

/// O que vai ao modelo num `can_use_tool` que chega sem `--permission-prompt-tool`.
const DENIED: &str = "O agent-vision não aprova ferramentas nesta tarefa: o que a autonomia dela não libera fica negado.";
/// O que vai num `control_request` que o agent-vision não atende.
const REFUSED: &str = "pedido não atendido pelo agent-vision";
/// O que vai ao modelo quando o pedido de permissão passa do prazo (ADR 0028).
pub(super) const NO_ANSWER: &str = "sem resposta do usuário";
/// O que vai ao modelo quando o usuário nega sem escrever o motivo.
const DENIED_BY_USER: &str = "O usuário negou esta ferramenta.";
/// O que vai ao modelo quando o usuário fecha as perguntas sem responder.
const SKIPPED_BY_USER: &str = "O usuário preferiu não responder a estas perguntas; siga pelo seu melhor julgamento ou pergunte na resposta.";
/// Um pedido de permissão chegou sem turno da tarefa para mostrá-lo.
const NO_TURN: &str = "O agent-vision não tinha como mostrar este pedido ao usuário: negado.";
/// Maior motivo de uma negação, em caracteres.
const MAX_DENY_MESSAGE: usize = 2000;
/// Maior resposta a uma pergunta, em caracteres (a escolhida ou a escrita pelo usuário).
const MAX_ANSWER: usize = 2000;

/// O corpo de `POST /api/tasks/{id}/permissions/{request_id}`, o mesmo de [`crate::remote::RemoteAction::Permission`].
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PermissionBody {
    decision: PermissionChoice,
    message: Option<String>,
    suggestion: Option<usize>,
    #[serde(default)]
    answers: std::collections::BTreeMap<String, String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum PermissionChoice {
    Allow,
    Deny,
}

impl From<PermissionBody> for PermissionAnswer {
    fn from(body: PermissionBody) -> Self {
        Self { allow: matches!(body.decision, PermissionChoice::Allow), message: body.message, suggestion: body.suggestion, answers: body.answers }
    }
}

/// A resposta do usuário a um pedido de permissão ([`Manager::answer_permission`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(from = "PermissionBody")]
pub struct PermissionAnswer {
    pub allow: bool,
    /// O motivo que vai ao modelo, só numa negação.
    pub message: Option<String>,
    /// O índice de uma das sugestões do pedido, liberada junto só nesta sessão; só numa permissão.
    pub suggestion: Option<usize>,
    /// As respostas a um `AskUserQuestion`: o texto de cada pergunta e a escolha (ou o texto escrito). Só numa
    /// permissão, e só numa pergunta.
    pub answers: std::collections::BTreeMap<String, String>,
}

/// O que o processo escreveu, entregue ao turno preso a ele.
pub(super) enum Out {
    /// Uma linha do stdout: os eventos de log e o quadro do protocolo (sem o payload das respostas).
    Line(session::Line),
    /// Um evento do daemon sobre o processo, que vai ao log como veio: a decisão de um pedido de permissão.
    Event(EventKind),
    Stderr(String),
    /// Linha acima do teto, descartada: só o tamanho.
    TooLong(usize),
    /// Aviso do daemon sobre o processo (comando em segundo plano encerrado ao fechar).
    Notice(String),
    /// O processo saiu, com o motivo.
    Exited(String),
}

/// Pedido ao [`Actor`].
enum Cmd {
    /// Um turno passa a receber as linhas (as guardadas antes, primeiro).
    Attach(mpsc::UnboundedSender<Out>, oneshot::Sender<()>),
    /// O turno acabou: a CLI está quieta e o relógio da ociosidade começa. O que ficou no canal do turno volta a
    /// ser do processo, na ordem.
    /// Leva o número com que o turno ocupou o processo: só ele o solta ([`Manager::live_release`]).
    Detach(mpsc::UnboundedReceiver<Out>, u64),
    /// Uma linha para o stdin (a mensagem de um turno).
    Write(String),
    /// Escreve uma linha JSON-RPC e espera a resposta com `request_id` (Codex `app-server`).
    RawRequest(String, String, oneshot::Sender<Result<(), String>>),
    /// Um pedido que não é turno (`adapters::ops`), montado com o id que o dono der. É o único cujo payload sai do
    /// [`Actor`]: o `initialize` nunca vai por aqui.
    Query(Box<dyn FnOnce(&str) -> String + Send>, oneshot::Sender<Result<serde_json::Value, String>>),
    /// Os avisos desta thread do Codex (a cópia de uma pergunta paralela) vão para quem a abriu, e não para o turno.
    Watch(String, mpsc::UnboundedSender<serde_json::Value>),
    /// Um controle, com quem espera a resposta (só sucesso ou erro, nunca o payload).
    Control(Control, Option<oneshot::Sender<Result<(), String>>>),
    /// Se algo segura o turno e a CLI pode passar para o segundo plano (`ParseState::foreground`).
    HoldsTurn(oneshot::Sender<bool>),
    /// Um aviso para o turno preso, ou para o log.
    Notice(String),
    /// Encerra todos os comandos da sessão ([`adapters::live::leaves_commands`]), com quem espera a confirmação.
    StopCommands(oneshot::Sender<Result<(), String>>),
    /// A resposta do usuário a um pedido de permissão aberto, pelo `request_id`.
    Answer(String, PermissionAnswer, oneshot::Sender<Result<(), ManagerError>>),
    Close(Close),
}

/// Um pedido de permissão aberto, esperando a resposta até `deadline`.
struct OpenAsk {
    request: PermissionRequest,
    deadline: Instant,
}

/// Por que o processo fecha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Close {
    Idle,
    Excess,
    Terminal,
    Worktree,
    Deleted,
    Shutdown,
    Reopen,
    /// A sessão da CLI vai ser continuada fora da tarefa (`continue_session`).
    Session,
    /// A abertura falhou ou o turno não acabou no prazo: a árvore, sem `end_session`.
    Killed,
    /// Encerrada manualmente pelo usuário (aba Sistema).
    User,
    /// A conversa voltou a uma mensagem ou foi copiada (`session_ops`): o próximo turno reabre no ponto novo.
    Rewound,
    /// O projeto não está mais liberado para o central que pediu a tarefa (ADR 0126).
    Revoked,
    /// O `Manager` foi largado.
    Dropped,
}

/// Resumo de um processo vivo aberto no daemon, para visibilidade e controle na aba Sistema.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LiveSessionInfo {
    pub task_id: Uuid,
    pub agent: AgentKind,
    pub title: String,
    pub busy: bool,
    pub idle_secs: u64,
    pub serial: u64,
}

impl Close {
    fn text(self) -> &'static str {
        match self {
            Close::Idle => "a tarefa ficou ociosa",
            Close::Excess => "o teto de sessões vivas foi atingido",
            Close::Terminal => "o terminal da tarefa abriu",
            Close::Worktree => "a worktree foi mesclada ou descartada",
            Close::Deleted => "a tarefa foi apagada",
            Close::Shutdown => "o daemon está desligando",
            Close::Reopen => "o turno pediu outra invocação",
            Close::Session => "a sessão foi continuada numa tarefa nova",
            Close::Killed => "o processo foi encerrado à força",
            Close::User => "encerrada pelo usuário",
            Close::Rewound => "a conversa mudou de ponto",
            Close::Revoked => "o projeto não está mais liberado para o central",
            Close::Dropped => "o daemon largou a sessão",
        }
    }
}

/// Um processo vivo, como o mapa `live` o guarda. As cópias falam com o mesmo processo.
#[derive(Clone)]
pub(super) struct LiveHandle {
    /// Distingue este processo de outro, aberto depois, da mesma tarefa.
    serial: u64,
    agent: AgentKind,
    cmd: mpsc::UnboundedSender<Cmd>,
    tree: Tree,
    /// A invocação que descreve o processo agora: a da abertura com os controles aceitos depois
    /// ([`session::applied`]). A [`adapters::live::reconcile`] do turno seguinte compara com ela.
    current: Arc<std::sync::Mutex<Invocation>>,
    /// Identificador da thread aberta na sessão viva (Codex `app-server`).
    thread_id: Arc<std::sync::Mutex<Option<String>>>,
    /// O turno em andamento nela.
    turn_id: Arc<std::sync::Mutex<Option<String>>>,
    /// Os comandos de barra que a sessão aceita.
    commands: Arc<std::sync::Mutex<Vec<SlashCommand>>>,
    /// O token do MCP da tarefa: vive e morre com o processo.
    token: Option<String>,
    /// Os comandos rodando no processo e a saída deles.
    running: adapters::running::Running,
    ready: watch::Receiver<Ready>,
}

/// O sinal `ready` da CLI (Oh My Pi e a ponte do Antigravity), ou por que ela não abriu. Fica guardado: a CLI pode avisar, e
/// até sair, antes de alguém esperar por ele.
type Ready = Option<Result<(), String>>;

/// Espera o sinal até `wait`.
async fn ready_within(mut ready: watch::Receiver<Ready>, wait: Duration) -> Result<(), String> {
    match tokio::time::timeout(wait, ready.wait_for(Option::is_some)).await {
        Ok(Ok(outcome)) => outcome.clone().unwrap_or(Ok(())),
        Ok(Err(_)) => Err("o processo saiu antes de ficar pronto".into()),
        Err(_) => Err(format!("sem sinal ready em {} s", wait.as_secs())),
    }
}

impl LiveHandle {
    pub(super) fn serial(&self) -> u64 {
        self.serial
    }

    pub(super) fn agent(&self) -> AgentKind {
        self.agent
    }

    pub(super) fn thread_id(&self) -> Option<String> {
        self.thread_id.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub(super) fn commands(&self) -> Vec<SlashCommand> {
        self.commands.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub(super) fn turn_id(&self) -> Option<String> {
        self.turn_id.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Encerra os comandos que o turno interrompido deixou rodando e espera a CLI confirmar até `wait`.
    pub(super) async fn stop_commands(&self, wait: Duration) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        self.cmd.send(Cmd::StopCommands(tx)).map_err(|_| "o processo já tinha fechado".to_owned())?;
        match tokio::time::timeout(wait, rx).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err("o processo saiu antes de responder".into()),
            Err(_) => Err(format!("sem resposta em {} s", wait.as_secs())),
        }
    }

    /// O que o processo tem agora: modo de permissão, modelo e esforço depois dos controles aceitos.
    pub(super) fn current(&self) -> Invocation {
        self.current.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// O controle voltou com sucesso: o processo passa a ter o modo, o modelo ou o esforço dele.
    pub(super) fn applied(&self, control: &Control) {
        let mut current = self.current.lock().unwrap_or_else(|p| p.into_inner());
        *current = adapters::live::applied(self.agent, &current, control);
    }

    /// Manda um controle antes de uma mensagem que vai em seguida, sem esperar a resposta: a CLI lê os dois na ordem. Aceito,
    /// vale para a [`adapters::live::reconcile`]; recusado, o turno avisa, e o seguinte pede de novo.
    pub(super) fn adopt(&self, control: Control) {
        let (tx, rx) = oneshot::channel();
        if self.cmd.send(Cmd::Control(control.clone(), Some(tx))).is_err() {
            return;
        }
        let handle = self.clone();
        tokio::spawn(async move {
            match rx.await {
                Ok(Ok(())) => handle.applied(&control),
                Ok(Err(reason)) => {
                    let _ = handle.cmd.send(Cmd::Notice(format!("o {} não aceitou a mudança de esforço agora ({reason})", handle.agent.label())));
                }
                Err(_) => {}
            }
        });
    }

    /// Algo segura o turno agora, e a CLI pode passar para o segundo plano.
    pub(super) async fn holds_turn(&self) -> bool {
        let (tx, rx) = oneshot::channel();
        self.cmd.send(Cmd::HoldsTurn(tx)).is_ok() && rx.await.unwrap_or(false)
    }

    /// Prende um turno ao processo. `None`: o processo já fechou.
    pub(super) async fn attach(&self) -> Option<mpsc::UnboundedReceiver<Out>> {
        let (tx, rx) = mpsc::unbounded_channel();
        let (ack, acked) = oneshot::channel();
        self.cmd.send(Cmd::Attach(tx, ack)).ok()?;
        acked.await.ok()?;
        Some(rx)
    }

    /// O turno acabou: devolve o processo, com o que ele já tinha escrito e o turno não leu (um `system/init` que
    /// chegou depois do fim vira um turno da CLI). O processo fica ocioso, se outro turno não o ocupou nesse meio tempo:
    /// `claim`: o número de [`Manager::live_claim`] (ou de [`Manager::live_open`]) deste turno.
    pub(super) fn detach(&self, unread: mpsc::UnboundedReceiver<Out>, claim: u64) {
        let _ = self.cmd.send(Cmd::Detach(unread, claim));
    }

    /// Manda uma linha ao stdin. `false`: o processo já fechou.
    pub(super) fn write(&self, line: String) -> bool {
        self.cmd.send(Cmd::Write(line)).is_ok()
    }

    /// Manda um controle sem esperar a resposta.
    pub(super) fn send_control(&self, control: Control) {
        let _ = self.cmd.send(Cmd::Control(control, None));
    }

    /// Manda um controle e espera a resposta até `wait`.
    pub(super) async fn control(&self, control: Control, wait: Duration) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        self.cmd.send(Cmd::Control(control, Some(tx))).map_err(|_| "o processo já tinha fechado".to_owned())?;
        match tokio::time::timeout(wait, rx).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err("o processo saiu antes de responder".into()),
            Err(_) => Err(format!("sem resposta em {} s", wait.as_secs())),
        }
    }

    /// Envia um pedido JSON-RPC e espera a resposta pelo `id` até `wait` (Codex `app-server`).
    async fn raw_request(&self, id: &str, line: String, wait: Duration) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        self.cmd
            .send(Cmd::RawRequest(id.to_owned(), line, tx))
            .map_err(|_| "o processo já tinha fechado".to_owned())?;
        match tokio::time::timeout(wait, rx).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err("o processo saiu antes de responder".into()),
            Err(_) => Err(format!("sem resposta em {} s", wait.as_secs())),
        }
    }

    /// Manda um pedido que não é turno e espera a resposta até `wait` ([`Cmd::Query`]).
    /// O pedido sai já na chamada, antes do que se mandar depois; só a resposta é esperada.
    pub(super) fn query<B>(&self, build: B, wait: Duration) -> impl Future<Output = Result<serde_json::Value, String>> + Send + use<B>
    where
        B: FnOnce(&str) -> String + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        let sent = self.cmd.send(Cmd::Query(Box::new(build), tx)).map_err(|_| "o processo já tinha fechado".to_owned());
        async move {
            sent?;
            match tokio::time::timeout(wait, rx).await {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(_)) => Err("o processo saiu antes de responder".into()),
                Err(_) => Err(format!("sem resposta em {} s", wait.as_secs())),
            }
        }
    }

    /// Recebe os avisos de uma thread do Codex até largar a ponta ([`Cmd::Watch`]).
    pub(super) fn watch(&self, thread: String) -> mpsc::UnboundedReceiver<serde_json::Value> {
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = self.cmd.send(Cmd::Watch(thread, tx));
        rx
    }

    /// Pede o fechamento (`end_session`, stdin fechado e a árvore se não sair a tempo). Não espera.
    pub(super) fn close(&self, why: Close) {
        if self.cmd.send(Cmd::Close(why)).is_err() && self.tree.alive() {
            self.tree.kill();
        }
    }

    /// Encerra a árvore agora, sem `end_session`.
    pub(super) fn kill(&self) {
        self.tree.kill();
        let _ = self.cmd.send(Cmd::Close(Close::Killed));
    }

    /// Espera a árvore sair, até o fechamento dela vencer o prazo, e força o que sobrou.
    pub(super) async fn closed(&self) {
        let deadline = Instant::now() + TERMINATE_GRACE * 2;
        while self.tree.alive() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        if self.tree.alive() {
            self.tree.kill();
        }
    }

}

/// Espera as árvores saírem, até o fechamento delas vencer o prazo, e força o que sobrou. Para quem não está numa
/// task do runtime (segura `claims`): no runtime de uma thread só o [`Actor`] não roda enquanto isto espera, o prazo
/// vence e a árvore é encerrada.
fn wait_trees_blocking(trees: &[Tree]) {
    let deadline = std::time::Instant::now() + TERMINATE_GRACE * 2;
    while trees.iter().any(Tree::alive) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    trees.iter().filter(|t| t.alive()).for_each(Tree::kill);
}

/// Quem abre ou reconfere um processo pode parar no meio (o turno foi cancelado, ou houve um pânico): sem
/// [`CloseOnDrop::keep`], ele sai do mapa e é encerrado, em vez de ficar ocupado para sempre.
pub(super) struct CloseOnDrop {
    mgr: Manager,
    id: Uuid,
    handle: LiveHandle,
    armed: bool,
}

impl CloseOnDrop {
    pub(super) fn new(mgr: &Manager, id: Uuid, handle: &LiveHandle) -> Self {
        Self { mgr: mgr.clone(), id, handle: handle.clone(), armed: true }
    }

    /// Chegou ao fim: o processo segue com quem o pegou.
    pub(super) fn keep(mut self) {
        self.armed = false;
    }
}

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        if self.armed {
            self.mgr.live_retire(self.id, Some(self.handle.serial));
            self.handle.kill();
        }
    }
}

/// O processo ocupado por um pedido que não é turno: volta a ficar ocioso em todo caminho, também num pânico.
pub(super) struct Occupied {
    mgr: Manager,
    id: Uuid,
    pub(super) handle: LiveHandle,
    claim: u64,
}

impl Drop for Occupied {
    fn drop(&mut self) {
        self.mgr.live_release(self.id, self.handle.serial, self.claim);
    }
}

struct Entry {
    handle: LiveHandle,
    /// Um turno está preso ao processo (ou vai se prender): ele não fecha por ociosidade nem por excesso.
    busy: bool,
    /// O número do último a ocupar o processo (abertura, turno ou turno da CLI abrindo). Só ele solta: o fim de um
    /// turno chega ao [`Actor`] depois de o seguinte já ter ocupado o processo, e não pode soltá-lo por baixo dele.
    claim: u64,
    idle_since: Instant,
}

/// Os processos vivos, por tarefa (`Inner.live`).
#[derive(Default)]
pub(super) struct LiveMap {
    entries: HashMap<Uuid, Entry>,
    /// Processos abrindo agora: contam para o teto.
    opening: usize,
    serial: u64,
    /// Processos que saíram do mapa e ainda estão fechando, pela `serial`: um novo da mesma tarefa (ou o terminal
    /// dela) espera estes saírem.
    closing: HashMap<u64, (Uuid, Tree)>,
}

impl LiveMap {
    /// Tira o processo da tarefa do mapa; ele fica em `closing` até o dono dele terminar.
    fn take(&mut self, id: Uuid) -> Option<LiveHandle> {
        let handle = self.entries.remove(&id)?.handle;
        self.closing.insert(handle.serial, (id, handle.tree.clone()));
        Some(handle)
    }
}

/// O lugar para abrir um processo novo.
pub(super) enum Reserve {
    Open,
    /// Abre no lugar deste, ocioso, que sai do mapa: feche-o.
    Evict(LiveHandle),
    /// Todos ocupados: o turno roda no modo por turno.
    Full,
}

impl Manager {
    fn live_map(&self) -> std::sync::MutexGuard<'_, LiveMap> {
        self.inner.live.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// O turno deste agent pode rodar num processo vivo.
    pub(super) fn live_enabled(&self, agent: AgentKind) -> bool {
        self.limits().live_sessions > 0 && (agent != AgentKind::Agy || self.inner.agy_bridge.get().is_some())
    }

    /// O `av` que serve de ponte para a sessão viva do Antigravity (`av agy-hub`, ADR 0057). Sem ele, o Antigravity roda no
    /// modo por turno. Vale a primeira chamada.
    pub fn set_agy_bridge(&self, av: std::path::PathBuf) {
        let _ = self.inner.agy_bridge.set(av);
    }

    /// A invocação do processo vivo deste turno.
    pub(super) fn live_invocation(&self, id: Uuid, spec: &crate::model::TaskSpec, program: std::path::PathBuf, turn: &adapters::Turn, tuning: &adapters::Tuning) -> Invocation {
        adapters::live::invocation(spec, program, turn, tuning, self.inner.agy_bridge.get().map(std::path::PathBuf::as_path), &self.attachments_dir(id))
    }

    /// O token do MCP do processo vivo da tarefa: o turno seguinte usa o mesmo, porque a `--mcp-config` foi fixada
    /// na abertura.
    pub(super) fn live_token(&self, id: Uuid) -> Option<String> {
        self.live_map().entries.get(&id).and_then(|e| e.handle.token.clone())
    }

    /// O processo vivo da tarefa, sem ocupá-lo: para um pedido que não é turno.
    pub(super) fn live_handle(&self, id: Uuid) -> Option<LiveHandle> {
        self.live_map().entries.get(&id).map(|e| e.handle.clone())
    }

    /// A tarefa tem um processo vivo aberto.
    pub(super) fn live_open_for(&self, id: Uuid) -> bool {
        self.live_map().entries.contains_key(&id)
    }

    /// Quantos processos vivos há agora.
    pub fn live_sessions(&self) -> usize {
        self.live_map().entries.len()
    }

    /// Lista os processos vivos abertos agora (ocupados primeiro, depois os ociosos há mais tempo).
    pub fn list_live_sessions(&self) -> Vec<LiveSessionInfo> {
        let now = Instant::now();
        let snapshot: Vec<(Uuid, AgentKind, bool, u64, u64)> = self
            .live_map()
            .entries
            .iter()
            .map(|(id, e)| {
                let idle_secs = if e.busy { 0 } else { now.saturating_duration_since(e.idle_since).as_secs() };
                (*id, e.handle.agent, e.busy, idle_secs, e.handle.serial)
            })
            .collect();
        let mut out: Vec<LiveSessionInfo> = snapshot
            .into_iter()
            .map(|(task_id, agent, busy, idle_secs, serial)| {
                let title = self
                    .inner
                    .store
                    .get_task(task_id)
                    .ok()
                    .flatten()
                    .map(|t| {
                        t.title
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| t.spec.prompt.lines().next().unwrap_or(""))
                            .chars()
                            .take(80)
                            .collect::<String>()
                    })
                    .unwrap_or_default();
                LiveSessionInfo { task_id, agent, title, busy, idle_secs, serial }
            })
            .collect();
        out.sort_by(|a, b| b.busy.cmp(&a.busy).then_with(|| b.idle_secs.cmp(&a.idle_secs)));
        out
    }

    /// Encerra um processo vivo ocioso a pedido do usuário. Recusa se houver um turno em andamento.
    pub fn close_idle_live_session(&self, id: Uuid) -> super::Result<bool> {
        let handle = {
            let mut map = self.live_map();
            match map.entries.get(&id) {
                Some(e) if e.busy => {
                    return Err(ManagerError::Busy(id));
                }
                Some(_) => map.take(id),
                None => return Ok(false),
            }
        };
        if let Some(handle) = handle {
            if let Some(token) = &handle.token {
                self.drop_task_token(id, token);
            }
            handle.close(Close::User);
            return Ok(true);
        }
        Ok(false)
    }

    /// Encerra todos os processos vivos ociosos e devolve quantos foram fechados.
    pub fn close_idle_live_sessions(&self) -> usize {
        let handles: Vec<(Uuid, LiveHandle)> = {
            let mut map = self.live_map();
            let idle: Vec<Uuid> = map.entries.iter().filter(|(_, e)| !e.busy).map(|(id, _)| *id).collect();
            idle.into_iter().filter_map(|id| map.take(id).map(|h| (id, h))).collect()
        };
        let count = handles.len();
        for (id, handle) in handles {
            if let Some(token) = &handle.token {
                self.drop_task_token(id, token);
            }
            handle.close(Close::User);
        }
        count
    }

    /// O processo vivo da tarefa, marcado como ocupado: não fecha por ociosidade nem por excesso até
    /// [`Manager::live_release`] com o número devolvido aqui.
    pub(super) fn live_claim(&self, id: Uuid) -> Option<(LiveHandle, u64)> {
        let mut map = self.live_map();
        let entry = map.entries.get_mut(&id)?;
        entry.claim += 1;
        entry.busy = true;
        Some((entry.handle.clone(), entry.claim))
    }

    /// [`Manager::live_claim`] para um pedido fora de um turno: solta sozinho ao ser largado.
    pub(super) fn live_occupy(&self, id: Uuid) -> Option<Occupied> {
        let (handle, claim) = self.live_claim(id)?;
        Some(Occupied { mgr: self.clone(), id, handle, claim })
    }

    /// Quem ocupou o processo com `claim` acabou: ele fica ocioso, se ninguém o ocupou depois.
    pub(super) fn live_release(&self, id: Uuid, serial: u64, claim: u64) {
        if let Some(entry) = self.live_map().entries.get_mut(&id).filter(|e| e.handle.serial == serial && e.claim == claim) {
            entry.busy = false;
            entry.idle_since = Instant::now();
        }
    }

    /// Tira o processo do mapa (o desta `serial`, ou qualquer um) e derruba o token dele. Quem recebe fecha.
    pub(super) fn live_retire(&self, id: Uuid, serial: Option<u64>) -> Option<LiveHandle> {
        let handle = {
            let mut map = self.live_map();
            match map.entries.get(&id) {
                Some(e) if serial.is_none_or(|s| s == e.handle.serial) => map.take(id),
                _ => None,
            }
        };
        if let Some(token) = handle.as_ref().and_then(|h| h.token.as_ref()) {
            self.drop_task_token(id, token);
        }
        handle
    }

    /// O processo ocioso sai do mapa por ociosidade. `false`: um turno o pegou nesse meio tempo.
    fn live_retire_idle(&self, id: Uuid, serial: u64) -> bool {
        let token = {
            let mut map = self.live_map();
            match map.entries.get(&id) {
                Some(e) if e.handle.serial == serial && e.busy => return false,
                Some(e) if e.handle.serial == serial => map.take(id).and_then(|h| h.token),
                // Já saiu (outro o fechou) ou é de um processo mais novo: este é que sobra.
                _ => None,
            }
        };
        if let Some(token) = token {
            self.drop_task_token(id, &token);
        }
        true
    }

    /// Reserva o lugar de um processo novo no teto (`Limits.live_sessions`). Cheio, sai o ocioso mais antigo; todos
    /// ocupados, nenhum.
    pub(super) fn live_reserve(&self) -> Reserve {
        let max = self.limits().live_sessions;
        let (evicted, id) = {
            let mut map = self.live_map();
            if map.entries.len() + map.opening < max {
                map.opening += 1;
                return Reserve::Open;
            }
            let oldest = map.entries.iter().filter(|(_, e)| !e.busy).min_by_key(|(_, e)| e.idle_since).map(|(id, _)| *id);
            let Some(id) = oldest else { return Reserve::Full };
            map.opening += 1;
            (map.take(id), id)
        };
        match evicted {
            Some(handle) => {
                if let Some(token) = &handle.token {
                    self.drop_task_token(id, token);
                }
                Reserve::Evict(handle)
            }
            None => Reserve::Full,
        }
    }

    /// O teto de sessões está cheio (contando as que abrem).
    fn live_full(&self) -> bool {
        let map = self.live_map();
        map.entries.len() + map.opening >= self.limits().live_sessions
    }

    /// Reserva um lugar livre no teto, sem despejar ninguém (para aquecer). `false`: cheio.
    fn live_reserve_free(&self) -> bool {
        let mut map = self.live_map();
        let free = map.entries.len() + map.opening < self.limits().live_sessions;
        if free {
            map.opening += 1;
        }
        free
    }

    /// Devolve o lugar reservado de um processo que não chegou a abrir.
    fn live_unreserve(&self) {
        let mut map = self.live_map();
        map.opening = map.opening.saturating_sub(1);
    }

    /// Abre o processo vivo de uma tarefa ociosa do Claude Code que já tem sessão, sem mensagem e sem chamar o
    /// modelo, para a primeira mensagem não pagar a abertura (o app chama quando o usuário começa a digitar). Não
    /// despeja ninguém (teto cheio: [`WarmOutcome::NoSlot`]), não mexe na tarefa (estado, turnos, log) e o processo
    /// fecha pela ociosidade de sempre. A invocação é a mesma que o próximo turno montaria, então ele o reaproveita.
    /// Segura `claims` da tarefa até o `initialize` responder: uma mensagem, o terminal ou mesclar no meio esperam, e
    /// a mensagem encontra o processo aberto. Termina mesmo se quem pediu desistir.
    pub async fn warm_session(&self, id: Uuid) -> super::Result<WarmOutcome> {
        let mgr = self.clone();
        super::detached(async move { mgr.warm_now(id).await }).await
    }

    async fn warm_now(&self, id: Uuid) -> super::Result<WarmOutcome> {
        let task = off_runtime(|| self.get_task(id))?;
        if !self.live_enabled(task.spec.agent) {
            return Ok(WarmOutcome::Unsupported);
        }
        let _claim = self.inner.claims.lock(id);
        let task = off_runtime(|| self.get_task(id))?;
        if !task.status.is_idle() || self.engaged(id) {
            return Ok(WarmOutcome::Busy);
        }
        let Some(session) = task.session_id.clone() else { return Ok(WarmOutcome::NoSession) };
        if task.worktree.as_ref().is_some_and(|w| w.state != crate::model::WorktreeState::Active) {
            return Ok(WarmOutcome::NoSession);
        }
        if self.live_map().entries.contains_key(&id) {
            return Ok(WarmOutcome::AlreadyOpen);
        }
        let program = self.program_for(task.spec.agent)?;
        if self.live_full() {
            return Ok(WarmOutcome::NoSlot);
        }
        self.live_wait_closing(id).await;
        // O que o `Runner` montaria para o turno seguinte (`start_runner` e `execute`), sem mensagem.
        let mut spec = task.spec.clone();
        spec.cwd = task.run_dir().to_owned();
        // Antes do token do MCP: a conta que saiu da lista para aqui.
        let home = self.account_home(&spec)?;
        let mut turn = adapters::Turn {
            prompt: String::new(),
            resume: Some(session.clone()),
            fork: false,
            message_id: None,
            orchestration: self.orchestration_for(&task),
            attachments: Vec::new(),
            author: None,
            deliveries: Vec::new(),
            notes: Vec::new(),
            watches: Vec::new(),
            panel: None,
            code_mode: off_runtime(|| self.session_code_mode(spec.agent, &session, home.as_deref())),
            subtask: Self::reports_to_parent(&task),
            asks_user: Self::asks_user(&task),
            images_dir: Some(self.attachments_dir(id).display().to_string()),
            rules_dir: None,
        };
        off_runtime(|| self.write_rules(id, &spec, &mut turn));
        let tuning = off_runtime(|| self.tuning_for(&spec));
        let inv = self.live_invocation(id, &spec, program, &turn, &tuning);
        let cmd = self.agent_command(&spec, &inv)?;
        // Só aqui, sem nada que possa parar no meio até o `live_open`, que passa a responder pelo lugar.
        if !self.live_reserve_free() {
            if let Some(o) = &turn.orchestration {
                self.drop_task_token(id, &o.token);
            }
            return Ok(WarmOutcome::NoSlot);
        }
        match self.live_open(id, spec.agent, cmd, inv, &spec, &turn).await {
            Ok((handle, rx, claim)) => {
                // Sem turno: o processo fica ocioso e o relógio da ociosidade começa.
                handle.detach(rx, claim);
                self.live_release(id, handle.serial(), claim);
                Ok(WarmOutcome::Opened)
            }
            Err(reason) => {
                if let Some(o) = &turn.orchestration {
                    self.drop_task_token(id, &o.token);
                }
                tracing::warn!(task = %id, "a sessão viva não abriu para aquecer: {reason}");
                Ok(WarmOutcome::Failed)
            }
        }
    }

    /// Fecha o processo vivo da tarefa, se houver, e espera ele sair. Para quem segura `claims` (abrir o terminal,
    /// mesclar, apagar): depois disto nenhuma CLI roda mais na sessão da tarefa.
    pub(super) fn close_live(&self, id: Uuid, why: Close) {
        if let Some(handle) = self.live_retire(id, None) {
            tracing::info!(task = %id, "fechando a sessão viva: {}", why.text());
            handle.close(why);
        }
        // Também o que já estava fechando (por ociosidade, por exemplo).
        let trees = self.closing_trees(id);
        off_runtime(|| wait_trees_blocking(&trees));
    }

    /// Fecha os processos vivos de qualquer tarefa que rode dentro de `dir` e espera eles saírem: a revisão roda na
    /// worktree da tarefa revisada, e o Windows não apaga a pasta atual de um processo. Para quem vai apagar a pasta,
    /// depois de conferir que nenhuma revisão está aberta nela. Fica de pé só o processo ocupado de quem não é revisor.
    pub(super) fn close_live_within(&self, dir: &str) {
        let known: Vec<Uuid> = {
            let map = self.live_map();
            map.entries.keys().copied().chain(map.closing.values().map(|(id, _)| *id)).collect()
        };
        // O revisor que já assentou pode aparecer ocupado por um instante, até o turno dele soltar o processo.
        let inside: Vec<(Uuid, bool)> = known
            .into_iter()
            .filter_map(|id| self.get_task(id).ok())
            .filter(|t| crate::paths::is_within(t.run_dir(), dir))
            .map(|t| (t.id, t.spec.review_of.is_some() && t.status.is_settled()))
            .collect();
        let handles: Vec<(Uuid, LiveHandle)> = {
            let mut map = self.live_map();
            inside
                .iter()
                .filter_map(|(id, reviewed)| {
                    let free = map.entries.get(id).is_some_and(|e| *reviewed || !e.busy);
                    free.then(|| map.take(*id)).flatten().map(|handle| (*id, handle))
                })
                .collect()
        };
        for (id, handle) in handles {
            tracing::info!(task = %id, "fechando a sessão viva: {}", Close::Worktree.text());
            if let Some(token) = &handle.token {
                self.drop_task_token(id, token);
            }
            handle.close(Close::Worktree);
        }
        let trees: Vec<Tree> = inside.iter().flat_map(|(id, _)| self.closing_trees(*id)).collect();
        off_runtime(|| wait_trees_blocking(&trees));
    }

    /// Espera sair o processo da tarefa que ainda fecha: o próximo abre na mesma sessão (`--resume`).
    pub(super) async fn live_wait_closing(&self, id: Uuid) {
        let trees = self.closing_trees(id);
        let deadline = Instant::now() + TERMINATE_GRACE * 2;
        while trees.iter().any(Tree::alive) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        trees.iter().filter(|t| t.alive()).for_each(Tree::kill);
    }

    fn closing_trees(&self, id: Uuid) -> Vec<Tree> {
        self.live_map().closing.values().filter(|(task, _)| *task == id).map(|(_, tree)| tree.clone()).collect()
    }

    /// O dono do processo terminou: ele não fecha mais.
    fn live_closed(&self, serial: u64) {
        self.live_map().closing.remove(&serial);
    }

    /// Fecha todos os processos vivos (desligamento) e devolve as árvores, também as dos que já estavam fechando, para
    /// quem desliga esperar.
    pub(super) fn close_all_live(&self, why: Close) -> Vec<Tree> {
        let handles: Vec<(Uuid, LiveHandle)> = {
            let mut map = self.live_map();
            let ids: Vec<Uuid> = map.entries.keys().copied().collect();
            ids.into_iter().filter_map(|id| map.take(id).map(|h| (id, h))).collect()
        };
        // O que acabou de sair do mapa também está em `closing`.
        let trees = self.live_map().closing.values().map(|(_, tree)| tree.clone()).collect();
        for (id, handle) in handles {
            if let Some(token) = &handle.token {
                self.drop_task_token(id, token);
            }
            handle.close(why);
        }
        trees
    }

    /// Abre o processo vivo da tarefa com `cmd` (montado de `inv`, com o lugar já reservado por
    /// [`Manager::live_reserve`]), já preso ao turno que abre, e confere o `initialize`. `Err` com o motivo, sem
    /// dado da conta: o processo já fechou e o turno roda no modo por turno.
    pub(super) async fn live_open(
        &self,
        id: Uuid,
        agent: AgentKind,
        mut cmd: Command,
        inv: Invocation,
        spec: &crate::model::TaskSpec,
        turn: &adapters::Turn,
    ) -> Result<(LiveHandle, mpsc::UnboundedReceiver<Out>, u64), String> {
        // Antes de a CLI abrir: ela só libera a pasta que já existe (`session::invocation`).
        let attachments = self.attachments_dir(id);
        if agent == AgentKind::ClaudeCode
            && let Err(e) = off_runtime(|| std::fs::create_dir_all(&attachments))
        {
            tracing::warn!(task = %id, "não deu para criar a pasta de anexos: {e}");
        }
        let mut child = match crate::process::spawn_agent(&mut cmd) {
            Ok(child) => child,
            Err(e) => {
                self.live_unreserve();
                return Err(format!("a CLI não abriu: {}", crate::process::spawn_error(&inv.program, &e)));
            }
        };
        self.note_process(id, &child);
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            self.live_unreserve();
            child.terminate(TERMINATE_GRACE).await;
            return Err("a CLI abriu sem entrada ou saída".into());
        };
        let token = inv.env.iter().find(|(k, _)| k == MCP_TOKEN_ENV).map(|(_, v)| v.clone());
        let ask = adapters::live::asks(agent, &inv);
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let tree = child.tree().clone();
        let thread_id = Arc::new(std::sync::Mutex::new(turn.resume.clone()));
        let turn_id = Arc::new(std::sync::Mutex::new(None));
        let commands = Arc::new(std::sync::Mutex::new(Vec::new()));
        let state = ParseState::default();
        let (ready_tx, ready_rx) = watch::channel(None);
        let (handle, replaced) = {
            let mut map = self.live_map();
            map.serial += 1;
            map.opening = map.opening.saturating_sub(1);
            let handle = LiveHandle {
                serial: map.serial,
                agent,
                cmd: cmd_tx,
                tree,
                current: Arc::new(std::sync::Mutex::new(inv)),
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                commands: commands.clone(),
                token,
                running: state.running.clone(),
                ready: ready_rx,
            };
            // Ocupado pelo turno que abre, com o número [`OPEN_CLAIM`].
            let replaced = map.entries.insert(id, Entry { handle: handle.clone(), busy: true, claim: OPEN_CLAIM, idle_since: Instant::now() });
            (handle, replaced)
        };
        // Quem abre já fechou o anterior; um que tenha sobrado não fica sem dono.
        if let Some(old) = replaced {
            old.handle.close(Close::Reopen);
        }
        let serial = handle.serial;
        let actor = Actor {
            id,
            serial,
            agent,
            mgr: Arc::downgrade(&self.inner),
            child,
            stdin: Some(stdin),
            cmds: cmd_rx,
            turn: Some(out_tx),
            held: None,
            opening: None,
            attach_by: None,
            hold: 0,
            pending: HashMap::new(),
            queries: HashMap::new(),
            watches: HashMap::new(),
            ready: ready_tx,
            ask,
            asks: Vec::new(),
            permission_timeout: Duration::from_secs(self.limits().permission_timeout_secs),
            background: Vec::new(),
            note: None,
            late_tx: late_writer(Arc::downgrade(&self.inner), id),
            state,
            codex: adapters::codex::CodexLiveState::default(),
            thread_id,
            turn_id,
            commands,
            session: None,
            announce: false,
            next: 0,
            idle: Duration::from_secs(self.limits().live_idle_secs),
            idle_since: Instant::now(),
        };
        tokio::spawn(actor.run(stdout, stderr));
        let guard = CloseOnDrop::new(self, id, &handle);
        // O `shutdown` liga `stopping` antes de esvaziar o mapa: ou ele viu este processo, ou aqui se vê o desligamento.
        if self.stopping() {
            drop(guard);
            handle.closed().await;
            return Err("o daemon está desligando".into());
        }
        let handshake = match agent {
            AgentKind::ClaudeCode => handle.control(Control::Initialize, INIT_TIMEOUT).await.map_err(|r| format!("o initialize falhou: {r}")),
            AgentKind::Agy => ready_within(handle.ready.clone(), INIT_TIMEOUT).await.map_err(|r| format!("o hub do Antigravity não abriu: {r}")),
            AgentKind::Omp => ready_within(handle.ready.clone(), INIT_TIMEOUT).await.map(|()| {
                let _ = handle.write(adapters::omp::live_get_state("av-state"));
            }).map_err(|r| format!("o handshake RPC falhou: {r}")),
            AgentKind::Codex => {
                let init = adapters::codex::live_initialize_line("av-init");
                match handle.raw_request("av-init", init, INIT_TIMEOUT).await {
                    Err(r) => Err(format!("o initialize do app-server falhou: {r}")),
                    Ok(()) => {
                        let _ = handle.write(adapters::codex::live_initialized_line());
                        let thread = adapters::codex::live_thread_line("av-thread", spec, turn);
                        handle
                            .raw_request("av-thread", thread, INIT_TIMEOUT)
                            .await
                            .map_err(|r| format!("a abertura da thread no app-server falhou: {r}"))
                    }
                }
            }
        };
        // A mensagem que abre o processo pode ser um comando: sem a lista, ele iria como texto. Uma CLI sem o pedido segue sem ela.
        if handshake.is_ok() && let Some(line) = adapters::live::commands_line(agent, &spec.cwd) {
            if adapters::live::split_command(&turn.prompt).is_some() {
                if let Err(reason) = handle.raw_request(adapters::live::COMMANDS_ID, line, COMMANDS_TIMEOUT).await {
                    tracing::info!(task = %id, "a CLI não disse os comandos de barra: {reason}");
                }
            } else {
                let _ = handle.write(line);
            }
        }
        if let Err(reason) = handshake {
            drop(guard);
            handle.closed().await;
            return Err(reason);
        }
        guard.keep();
        self.watch_mcp(id, handle.clone());
        Ok((handle, out_rx, OPEN_CLAIM))
    }

    /// Responde uma pergunta aberta do agent (ADR 0030): o dono do processo escreve `allow`
    /// (com a sugestão escolhida, só na sessão) ou `deny` (com o motivo) e entrega o `PermissionDecision` ao turno,
    /// que o grava com a numeração dele. Vale a primeira resposta: pedido já decidido, cancelado pela CLI ou de
    /// outra tarefa devolve [`ManagerError::PermissionNotOpen`]. Não pega `claims` (o [`Actor`] decide sozinho qual
    /// resposta vale); a trava `live` só é lida e solta antes de esperar.
    pub async fn answer_permission(&self, id: Uuid, request_id: &str, mut answer: PermissionAnswer) -> super::Result<()> {
        answer.message = answer.message.map(|m| m.trim().to_owned()).filter(|m| !m.is_empty());
        if answer.allow && answer.message.is_some() {
            return Err(ManagerError::Invalid("o motivo vai só numa negação".into()));
        }
        if !answer.allow && answer.suggestion.is_some() {
            return Err(ManagerError::Invalid("a sugestão vale só numa permissão".into()));
        }
        if answer.message.as_ref().is_some_and(|m| m.chars().count() > MAX_DENY_MESSAGE) {
            return Err(ManagerError::Invalid(format!("o motivo passa de {MAX_DENY_MESSAGE} caracteres")));
        }
        if !answer.allow && !answer.answers.is_empty() {
            return Err(ManagerError::Invalid("as respostas vão só numa permissão".into()));
        }
        off_runtime(|| self.get_task(id))?;
        let not_open = || ManagerError::PermissionNotOpen(format!("o pedido de permissão {request_id} não está aberto nesta tarefa"));
        let handle = self.live_map().entries.get(&id).map(|e| e.handle.clone()).ok_or_else(not_open)?;
        let (tx, rx) = oneshot::channel();
        handle.cmd.send(Cmd::Answer(request_id.to_owned(), answer, tx)).map_err(|_| not_open())?;
        match tokio::time::timeout(CONTROL_TIMEOUT, rx).await {
            Ok(Ok(outcome)) => outcome,
            _ => Err(not_open()),
        }
    }

    /// Encerra um comando que a CLI deixou em segundo plano (ADR 0032), pelo `task_id` dela. A CLI responde
    /// `success` mesmo para um id que não existe: o fim chega pelo `task_notification` e pela lista nova.
    pub async fn stop_background(&self, id: Uuid, task_id: &str) -> super::Result<()> {
        let task_id = task_id.trim();
        if task_id.is_empty() || task_id.len() > 200 {
            return Err(ManagerError::Invalid("id do comando em segundo plano inválido".into()));
        }
        off_runtime(|| self.get_task(id))?;
        let handle = self.live_map().entries.get(&id).map(|e| e.handle.clone()).ok_or(ManagerError::NotRunning(id))?;
        handle.control(Control::StopTask(task_id.to_owned()), CONTROL_TIMEOUT).await.map_err(ManagerError::Invalid)
    }

    /// O comando em segundo plano `task_id` e o fim da saída dele até agora (ADR 0063). Também aceita o id da chamada que
    /// ainda segura o agent (ADR 0086). Os campos ficam vazios no que a
    /// CLI não conta, e também quando ele já acabou. Lê arquivo: chame fora do runtime.
    pub fn background_command(&self, id: Uuid, task_id: &str) -> super::Result<BackgroundCommand> {
        self.get_task(id)?;
        let running = self.live_map().entries.get(&id).map(|e| e.handle.running.clone()).ok_or(ManagerError::NotRunning(id))?;
        let Some((command, output)) = running.get(task_id) else { return Ok(BackgroundCommand::default()) };
        let (text, cut) = match output {
            Output::Text { tail, cut } => (Some(tail), cut),
            Output::File(path) => read_tail(&path).map_or((None, false), |(text, cut)| (Some(text), cut)),
        };
        Ok(BackgroundCommand { command: Some(command).filter(|c| !c.is_empty()), output: text.map(|t| plain(&t)), cut })
    }

    /// Grava um aviso no log de uma tarefa sem turno em andamento (o daemon parou um serviço que ela subiu, ADR
    /// 0032). Com turno, nada é gravado (o log é do `Runner`): `false`.
    pub fn notice_idle(&self, id: Uuid, text: String) -> super::Result<bool> {
        let _claim = self.inner.claims.lock(id);
        if self.engaged(id) {
            return Ok(false);
        }
        let store = &self.inner.store;
        let event = TaskEvent { task_id: id, seq: store.last_seq(id)? + 1, ts: chrono::Utc::now(), kind: EventKind::Notice { text } };
        store.append_event(&event)?;
        self.publish(BusMessage::TaskEvent(event));
        Ok(true)
    }

    /// O processo da tarefa vai abrir um turno (a CLI começou um sozinha): ocupado até o turno da tarefa se soltar.
    /// Devolve o número com que o [`Actor`] solta, se ninguém se prender.
    fn live_hold(&self, id: Uuid, serial: u64) -> Option<u64> {
        let mut map = self.live_map();
        let entry = map.entries.get_mut(&id).filter(|e| e.handle.serial == serial)?;
        entry.claim += 1;
        entry.busy = true;
        Some(entry.claim)
    }

    /// Fecha o processo vivo ocioso que está na sessão `session` da CLI: ela vai ser continuada fora da tarefa
    /// (`continue_session`), e duas CLIs na mesma sessão, nunca. Um processo no meio de um turno fica, como antes
    /// da sessão viva ficava o turno.
    pub(super) fn close_live_session(&self, agent: AgentKind, session: &str) {
        let idle: Vec<Uuid> = self.live_map().entries.iter().filter(|(_, e)| !e.busy && e.handle.agent == agent).map(|(id, _)| *id).collect();
        for id in idle {
            if self.inner.store.get_task(id).ok().flatten().is_some_and(|t| t.session_id.as_deref() == Some(session)) {
                self.close_live(id, Close::Session);
            }
        }
    }
}

/// O `input` de um `AskUserQuestion` com as respostas do usuário em `answers`, como a CLI espera (ADR 0030): uma
/// para cada pergunta do pedido, pelo texto dela, sem pergunta a mais, nenhuma vazia nem acima de [`MAX_ANSWER`].
fn answered(input: &serde_json::Value, answers: &std::collections::BTreeMap<String, String>) -> Result<serde_json::Value, ManagerError> {
    let asked: Vec<&str> = input["questions"].as_array().into_iter().flatten().filter_map(|q| q["question"].as_str()).collect();
    if asked.is_empty() {
        return Err(ManagerError::Invalid("o pedido não traz perguntas".into()));
    }
    if let Some(extra) = answers.keys().find(|k| !asked.contains(&k.as_str())) {
        return Err(ManagerError::Invalid(format!("\"{extra}\" não é uma das perguntas do pedido")));
    }
    let mut clean = serde_json::Map::new();
    for question in asked {
        let answer = answers.get(question).map(|a| a.trim()).filter(|a| !a.is_empty())
            .ok_or_else(|| ManagerError::Invalid(format!("falta a resposta de \"{question}\"")))?;
        if answer.chars().count() > MAX_ANSWER {
            return Err(ManagerError::Invalid(format!("a resposta de \"{question}\" passa de {MAX_ANSWER} caracteres")));
        }
        clean.insert(question.to_owned(), serde_json::Value::String(answer.to_owned()));
    }
    let mut input = input.clone();
    input["answers"] = serde_json::Value::Object(clean);
    Ok(input)
}

/// Quanto a saída atrasada espera a tarefa ficar sem turno antes de ser descartada.
const LATE_WAIT: Duration = Duration::from_secs(600);

/// Quem grava a saída sem turno de um processo, na ordem em que chegou (uma task por processo).
fn late_writer(mgr: Weak<Inner>, id: Uuid) -> mpsc::UnboundedSender<Vec<EventKind>> {
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<EventKind>>();
    tokio::spawn(async move {
        while let Some(events) = rx.recv().await {
            let mgr = mgr.clone();
            let _ = tokio::task::spawn_blocking(move || append_late(&mgr, id, events)).await;
        }
    });
    tx
}

/// Grava no log a saída que chegou sem turno preso (de um turno que já fechou, cancelado ou com falha), sem abrir
/// turno. A numeração vem do banco: só sob `claims` e com a tarefa sem turno (`engaged`), senão um `Runner` ou o
/// terminal, que numeram por conta própria, gravariam por cima (`INSERT OR REPLACE`). Com turno, espera ele acabar,
/// até [`LATE_WAIT`].
fn append_late(mgr: &Weak<Inner>, id: Uuid, events: Vec<EventKind>) {
    let deadline = std::time::Instant::now() + LATE_WAIT;
    loop {
        let Some(inner) = mgr.upgrade() else { return };
        let mgr = Manager { inner };
        {
            let _claim = mgr.inner.claims.lock(id);
            if !mgr.engaged(id) {
                let store = &mgr.inner.store;
                let Ok(last) = store.last_seq(id) else { return };
                let now = chrono::Utc::now();
                let mut events = events;
                for kind in &mut events {
                    if let EventKind::ToolResult { images, .. } = kind {
                        if images.iter().any(|i| i.source_path.is_some())
                            && let Ok(task) = mgr.get_task(id)
                        {
                            mgr.read_local_images(&task, images);
                        }
                        mgr.keep_tool_images(id, images);
                    }
                }
                let events: Vec<TaskEvent> = events
                    .into_iter()
                    .enumerate()
                    .map(|(i, kind)| TaskEvent { task_id: id, seq: last + 1 + i as u64, ts: now, kind })
                    .collect();
                match store.append_events(&events) {
                    Ok(()) => events.into_iter().for_each(|e| mgr.publish(BusMessage::TaskEvent(e))),
                    Err(e) => tracing::warn!(task = %id, "não deu para gravar a saída atrasada da sessão viva: {e:#}"),
                }
                return;
            }
        }
        if mgr.stopping() || std::time::Instant::now() > deadline {
            tracing::warn!(task = %id, "saída atrasada da sessão viva descartada: a tarefa não ficou sem turno");
            return;
        }
        drop(mgr);
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// O dono de um processo vivo: lê a saída, escreve no stdin e fecha. Fala com o `Manager` por referência fraca:
/// largar o `Manager` (os testes) fecha o processo.
struct Actor {
    id: Uuid,
    serial: u64,
    agent: AgentKind,
    mgr: Weak<Inner>,
    child: Spawned,
    stdin: Option<ChildStdin>,
    cmds: mpsc::UnboundedReceiver<Cmd>,
    /// O turno preso agora.
    turn: Option<mpsc::UnboundedSender<Out>>,
    /// A CLI abriu um turno sem turno preso: as linhas esperam o turno da tarefa que abre para ele.
    held: Option<Vec<Out>>,
    /// Resposta de `Manager::open_cli_turn`: `false`, as linhas guardadas viram saída atrasada.
    opening: Option<oneshot::Receiver<bool>>,
    /// O turno da tarefa que `Manager::open_cli_turn` abriu ainda não se prendeu: até ele chegar (ou até este prazo,
    /// se ele nunca chegar), as linhas guardadas são dele e a ociosidade não as manda para o log.
    attach_by: Option<Instant>,
    /// O número com que o turno da CLI que abre ocupou o processo ([`Manager::live_hold`]): solta com ele se ninguém
    /// se prender. Um turno que se prende ocupa com um número novo, e este já não solta nada.
    hold: u64,
    /// Controles nossos esperando resposta, pelo `request_id`.
    pending: HashMap<String, Option<oneshot::Sender<Result<(), String>>>>,
    /// Quem espera o payload de um [`Cmd::Query`], pelo `request_id`.
    queries: HashMap<String, oneshot::Sender<Result<serde_json::Value, String>>>,
    /// Quem recebe os avisos de outra thread ([`Cmd::Watch`]).
    watches: HashMap<String, mpsc::UnboundedSender<serde_json::Value>>,
    ready: watch::Sender<Ready>,
    /// O processo foi aberto com `--permission-prompt-tool stdio`: as perguntas esperam o usuário.
    ask: bool,
    /// Os pedidos de permissão abertos, na ordem em que chegaram. Só aqui: não sobrevivem ao processo.
    asks: Vec<OpenAsk>,
    /// Quanto um pedido espera a resposta (`Limits.permission_timeout_secs`).
    permission_timeout: Duration,
    /// Os comandos em segundo plano vivos, pelo último `background_tasks_changed`.
    background: Vec<BackgroundTask>,
    /// O último aviso de tarefa que acabou sem turno preso: a origem do turno que a CLI abrir em seguida.
    note: Option<session::TaskNotification>,
    /// A saída sem turno, na ordem, para quem a grava ([`late_writer`]).
    late_tx: mpsc::UnboundedSender<Vec<EventKind>>,
    state: ParseState,
    codex: adapters::codex::CodexLiveState,
    thread_id: Arc<std::sync::Mutex<Option<String>>>,
    turn_id: Arc<std::sync::Mutex<Option<String>>>,
    commands: Arc<std::sync::Mutex<Vec<SlashCommand>>>,
    /// A sessão que a CLI disse ter aberto.
    session: Option<String>,
    /// A lista de comandos mudou e nenhum turno a gravou ainda ([`Actor::announce`]).
    announce: bool,
    next: u64,
    idle: Duration,
    idle_since: Instant,
}

/// Um pedido que chegou ao dono do processo depois de ele sair do laço: a resposta é que o processo está fechando.
/// Turno que ia se prender recebe `None` (o `ack` cai), e o resto não tem quem espere.
fn refuse_closing(cmd: Cmd) {
    match cmd {
        Cmd::Answer(request_id, _, reply) => {
            let _ = reply.send(Err(ManagerError::PermissionNotOpen(format!(
                "o processo da tarefa está fechando; o pedido de permissão {request_id} não está mais aberto"
            ))));
        }
        Cmd::Control(_, Some(reply)) | Cmd::RawRequest(_, _, reply) | Cmd::StopCommands(reply) => {
            let _ = reply.send(Err("o processo está fechando".into()));
        }
        Cmd::Query(_, reply) => {
            let _ = reply.send(Err("o processo está fechando".into()));
        }
        Cmd::HoldsTurn(reply) => {
            let _ = reply.send(false);
        }
        Cmd::Notice(_) | Cmd::Watch(..) | Cmd::Attach(..) | Cmd::Detach(..) | Cmd::Write(_) | Cmd::Control(_, None) | Cmd::Close(_) => {}
    }
}

/// O resultado de `Manager::open_cli_turn`, quando há um pedido aberto.
async fn opened(slot: &mut Option<oneshot::Receiver<bool>>) -> bool {
    match slot {
        Some(rx) => rx.await.unwrap_or(false),
        None => std::future::pending().await,
    }
}

/// O fim de um arquivo de saída que a CLI grava, e se o começo ficou de fora. Sem seguir link: o agent alcança a pasta
/// dele, e um link ali levaria a qualquer arquivo do usuário.
fn read_tail(path: &Path) -> Option<(String, bool)> {
    use std::io::{Read, Seek, SeekFrom};
    let dir = Dir::open(&crate::paths::canonicalize(path.parent()?).ok()?).ok()?;
    let mut file = dir.open_regular(path.file_name()?).ok()??;
    let from = file.metadata().ok()?.len().saturating_sub(MAX_OUTPUT as u64);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_OUTPUT as u64).read_to_end(&mut bytes).ok()?;
    // O corte pode cair no meio de uma letra: começa na linha seguinte.
    let start = if from > 0 { bytes.iter().position(|b| *b == b'\n').map_or(0, |i| i + 1) } else { 0 };
    Some((String::from_utf8_lossy(&bytes[start..]).into_owned(), from > 0))
}

impl Actor {
    fn manager(&self) -> Option<Manager> {
        self.mgr.upgrade().map(|inner| Manager { inner })
    }

    async fn run(mut self, stdout: ChildStdout, stderr: ChildStderr) {
        let mut out = CappedLines::new(stdout, MAX_LINE_BYTES);
        let mut err = CappedLines::new(stderr, MAX_LINE_BYTES);
        let (mut out_open, mut err_open) = (true, true);
        // A CLI saiu, e um filho dela pode segurar a saída aberta: só se espera o que ela já escreveu.
        let mut drain: Option<Instant> = None;
        let why = loop {
            if let Some(until) = drain
                && (!(out_open || err_open) || Instant::now() >= until)
            {
                let reason = match self.child.wait().await {
                    Ok(status) => format!("processo terminou com {status}"),
                    Err(e) => format!("processo perdido: {e}"),
                };
                self.exited(&reason);
                if out_open {
                    crate::process::discard(out);
                }
                if err_open {
                    crate::process::discard(err);
                }
                return;
            }
            // Sem turno preso, o relógio da ociosidade corre.
            let idle_at = self.turn.is_none().then(|| self.idle_since + self.idle);
            // O prazo do pedido de permissão mais antigo.
            let ask_at = self.asks.iter().map(|a| a.deadline).min();
            tokio::select! {
                _ = tokio::time::sleep_until(ask_at.unwrap_or_else(Instant::now)), if ask_at.is_some() => self.expire_asks().await,
                cmd = self.cmds.recv() => match cmd {
                    None => break Close::Dropped,
                    Some(Cmd::Close(why)) => break why,
                    Some(cmd) => self.command(cmd).await,
                },
                line = out.next_line(), if out_open => match line {
                    Ok(Some(Line::Text(text))) => self.stdout(&text).await,
                    Ok(Some(Line::TooLong(bytes))) => self.deliver(Out::TooLong(bytes)),
                    Ok(None) | Err(_) => out_open = false,
                },
                line = err.next_line(), if err_open => match line {
                    Ok(Some(Line::Text(text))) if text.trim().is_empty() => {}
                    Ok(Some(Line::Text(text))) => self.deliver(Out::Stderr(text)),
                    Ok(Some(Line::TooLong(bytes))) => self.deliver(Out::TooLong(bytes)),
                    Ok(None) | Err(_) => err_open = false,
                },
                keep = opened(&mut self.opening), if self.opening.is_some() => {
                    self.opening = None;
                    if keep {
                        // O turno abriu, mas o `Runner` ainda vai se prender: entre um e outro, o processo é dele.
                        self.attach_by = Some(Instant::now() + OPEN_CLI_TURN_WAIT);
                    } else if let Some(held) = self.held.take() {
                        self.late(held);
                        if let Some(mgr) = self.manager() {
                            mgr.live_release(self.id, self.serial, self.hold);
                        }
                    }
                }
                _ = tokio::time::sleep_until(idle_at.unwrap_or_else(Instant::now)), if idle_at.is_some() => {
                    // Um turno da CLI ainda abrindo, ou aberto e ainda sem se prender, segura o processo; um que ninguém
                    // levou vai para o log.
                    if self.opening.is_some() || self.attach_by.is_some_and(|at| Instant::now() < at) {
                        self.idle_since = Instant::now();
                        continue;
                    }
                    self.attach_by = None;
                    if let Some(held) = self.held.take() {
                        self.late(held);
                        self.idle_since = Instant::now();
                        if let Some(mgr) = self.manager() {
                            mgr.live_release(self.id, self.serial, self.hold);
                        }
                        continue;
                    }
                    match self.manager() {
                        Some(mgr) if mgr.live_retire_idle(self.id, self.serial) => break Close::Idle,
                        Some(_) => self.idle_since = Instant::now(),
                        None => break Close::Dropped,
                    }
                }
                _ = self.child.exited(), if drain.is_none() => drain = Some(Instant::now() + DRAIN_GRACE),
                _ = tokio::time::sleep_until(drain.unwrap_or_else(Instant::now)), if drain.is_some() => {}
            }
        };
        // Fora do laço ninguém mais lê os pedidos: o canal fecha (quem mandar agora recebe a recusa na hora) e o que já
        // estava na fila é respondido aqui, em vez de esperar o prazo de quem pediu.
        self.cmds.close();
        while let Ok(cmd) = self.cmds.try_recv() {
            refuse_closing(cmd);
        }
        self.close(why, out, err).await;
    }

    async fn command(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Attach(tx, ack) => {
                // Quem chega sabe o que roda em segundo plano, e recebe as linhas de um turno aberto pela CLI.
                if !self.background.is_empty() {
                    let _ = tx.send(Out::Line(session::Line { events: Vec::new(), frame: Some(Frame::BackgroundTasks(self.background.clone())) }));
                }
                for out in self.held.take().into_iter().flatten() {
                    let _ = tx.send(out);
                }
                self.note = None;
                self.opening = None;
                self.attach_by = None;
                self.turn = Some(tx);
                let _ = ack.send(());
            }
            Cmd::Detach(mut unread, claim) => {
                self.turn = None;
                self.idle_since = Instant::now();
                if let Some(mgr) = self.manager() {
                    mgr.live_release(self.id, self.serial, claim);
                }
                // O que o turno não leu volta a ser do processo, na ordem: um `system/init` ali é um turno da CLI.
                while let Ok(out) = unread.try_recv() {
                    if let Out::Line(line) = &out
                        && let Some(frame) = &line.frame
                    {
                        self.observe(frame);
                    }
                    if !matches!(out, Out::Exited(_)) {
                        self.deliver(out);
                    }
                }
            }
            Cmd::Write(line) => {
                self.write(&line).await;
            }
            Cmd::RawRequest(id, line, reply) => {
                if self.write(&line).await {
                    self.pending.insert(id, Some(reply));
                } else {
                    let _ = reply.send(Err("a CLI não recebe mais pelo stdin".into()));
                }
            }
            Cmd::Query(build, reply) => {
                self.next += 1;
                let id = format!("avq-{}", self.next);
                if self.write(&build(&id)).await {
                    self.queries.insert(id, reply);
                } else {
                    let _ = reply.send(Err("a CLI não recebe mais pelo stdin".into()));
                }
            }
            Cmd::Watch(thread, tx) => {
                self.watches.insert(thread, tx);
            }
            Cmd::Control(control, reply) => {
                self.next += 1;
                let id = format!("av-{}", self.next);
                match adapters::live::control_line(self.agent, &id, &control, &self.codex) {
                    Some(line) if self.write(&line).await => {
                        self.pending.insert(id, reply);
                    }
                    Some(_) => {
                        if let Some(reply) = reply {
                            let _ = reply.send(Err("a CLI não recebe mais pelo stdin".into()));
                        }
                    }
                    None => {
                        if let Some(reply) = reply {
                            let _ = reply.send(Err("controle não suportado por este agent".into()));
                        }
                    }
                }
            }
            Cmd::HoldsTurn(reply) => {
                let _ = reply.send(!self.state.foreground.is_empty());
            }
            Cmd::Notice(text) => self.deliver(Out::Notice(text)),
            Cmd::StopCommands(reply) => {
                self.next += 1;
                let id = format!("av-{}", self.next);
                use adapters::live::StopCommands;
                let _ = match adapters::live::stop_commands(self.agent, &id, &self.state, &self.codex) {
                    StopCommands::Line(line) if self.write(&line).await => {
                        self.pending.insert(id, Some(reply));
                        return;
                    }
                    StopCommands::Nothing => reply.send(Ok(())),
                    StopCommands::Line(_) => reply.send(Err("a CLI não recebe mais pelo stdin".into())),
                    StopCommands::Kill => reply.send(Err("ela não tem um pedido para isso".into())),
                };
            }
            Cmd::Answer(request_id, answer, reply) => {
                let outcome = self.answer(request_id, answer).await;
                let _ = reply.send(outcome);
            }
            // Tratado no laço.
            Cmd::Close(_) => {}
        }
    }

    /// Escreve a resposta do usuário a um pedido aberto e entrega a decisão. O pedido sai da lista antes de tudo:
    /// uma segunda resposta, o prazo ou o cancelamento da CLI não o decidem de novo.
    async fn answer(&mut self, request_id: String, answer: PermissionAnswer) -> Result<(), ManagerError> {
        let Some(at) = self.asks.iter().position(|a| a.request.request_id == request_id) else {
            return Err(ManagerError::PermissionNotOpen(format!(
                "o pedido de permissão {request_id} não está aberto: já foi decidido ou não é desta tarefa"
            )));
        };
        let suggestions = &self.asks[at].request.suggestions;
        let update = match answer.suggestion {
            Some(i) => Some(suggestions.get(i).cloned().ok_or_else(|| {
                ManagerError::Invalid(format!("o pedido tem {} sugestão(ões); a {i} não existe", suggestions.len()))
            })?),
            None => None,
        };
        let question = self.asks[at].request.tool == crate::model::QUESTION_TOOL;
        let input = match (question, answer.allow) {
            (true, true) => answered(&self.asks[at].request.input, &answer.answers)?,
            (false, _) if !answer.answers.is_empty() => {
                return Err(ManagerError::Invalid("as respostas vão só num pedido de pergunta (AskUserQuestion)".into()));
            }
            _ => self.asks[at].request.input.clone(),
        };
        let request = self.asks.remove(at).request;
        let written = answer.message.clone();
        let message = (!answer.allow).then(|| answer.message.unwrap_or_else(|| {
            if question { SKIPPED_BY_USER.to_owned() } else { DENIED_BY_USER.to_owned() }
        }));
        let deny = |text: &str| adapters::live::deny_line(self.agent, &request, text, written.as_deref(), &self.codex);
        let line = match &message {
            None => adapters::live::allow_line(self.agent, &request_id, &input, update.as_slice(), &self.codex),
            // O motivo chega ao modelo como resultado da ferramenta: sem dizer que é do usuário, o Claude o trata
            // como saída qualquer (conferido com o 2.1.334, que recusou seguir a mensagem crua).
            Some(message) if message == DENIED_BY_USER || message == SKIPPED_BY_USER => deny(message),
            // Fechar as perguntas escrevendo: o texto é a resposta dele, no lugar das opções.
            Some(message) if question => deny(&format!("O usuário não escolheu entre as opções e respondeu: {message}")),
            Some(message) => deny(&format!("{DENIED_BY_USER} Motivo dele: {message}")),
        };
        if !self.write(&line).await {
            self.decide(request_id.clone(), false, PermissionBy::Shutdown, None, None);
            return Err(ManagerError::PermissionNotOpen(format!("o processo da tarefa fechou antes da resposta ao pedido {request_id}")));
        }
        let suggestion = answer.suggestion.filter(|_| answer.allow).and_then(|i| u32::try_from(i).ok());
        // As respostas como foram à CLI (limpas), para a conversa mostrar.
        let answers = input["answers"].as_object().filter(|_| question && answer.allow).into_iter().flatten()
            .filter_map(|(q, a)| Some((q.clone(), a.as_str()?.to_owned())))
            .collect();
        self.deliver(Out::Event(EventKind::PermissionDecision { request_id, allow: answer.allow, by: PermissionBy::User, message, suggestion, answers }));
        Ok(())
    }

    /// Os pedidos que passaram do prazo: `deny` com "sem resposta do usuário".
    async fn expire_asks(&mut self) {
        let now = Instant::now();
        while let Some(at) = self.asks.iter().position(|a| a.deadline <= now) {
            let open = self.asks.remove(at);
            let line = adapters::live::deny_line(self.agent, &open.request, NO_ANSWER, None, &self.codex);
            let id = open.request.request_id;
            tracing::info!(task = %self.id, request = %id, "pedido de permissão sem resposta no prazo; negado");
            self.write(&line).await;
            // O texto é para o modelo; no log, o `by` diz o motivo e o app traduz.
            self.decide(id, false, PermissionBy::Timeout, None, None);
        }
    }

    /// Os pedidos abertos acabam com o processo, sem resposta.
    fn end_asks(&mut self) {
        for open in std::mem::take(&mut self.asks) {
            self.decide(open.request.request_id, false, PermissionBy::Shutdown, None, None);
        }
    }

    /// A decisão de um pedido vai ao turno (ou ao log, sem turno).
    fn decide(&mut self, request_id: String, allow: bool, by: PermissionBy, message: Option<String>, suggestion: Option<u32>) {
        self.deliver(Out::Event(EventKind::PermissionDecision { request_id, allow, by, message, suggestion, answers: Default::default() }));
    }

    /// Um `can_use_tool`. No processo com `--permission-prompt-tool`, com um turno para mostrar, a pergunta
    /// (`AskUserQuestion`) fica aberta e vai ao log na linha; todo o resto leva `deny` na hora, com o motivo, e nada
    /// no log: o que a autonomia não libera ninguém aprova (ADR 0050).
    async fn permission(&mut self, request: PermissionRequest, line: &mut session::Line) {
        let shown = self.ask && request.tool == crate::model::QUESTION_TOOL;
        if shown && (self.turn.is_some() || self.held.is_some()) {
            line.events.push(request.event());
            self.asks.push(OpenAsk { deadline: Instant::now() + self.permission_timeout, request });
            return;
        }
        let why = if shown { NO_TURN } else { DENIED };
        tracing::warn!(task = %self.id, tool = %request.tool, "a CLI pediu permissão sem o host poder aprovar; negado");
        let line = adapters::live::deny_line(self.agent, &request, why, None, &self.codex);
        self.write(&line).await;
    }

    async fn write(&mut self, line: &str) -> bool {
        let Some(stdin) = &mut self.stdin else { return false };
        let ok = stdin.write_all(format!("{line}\n").as_bytes()).await.is_ok() && stdin.flush().await.is_ok();
        if !ok {
            self.stdin = None;
        }
        ok
    }

    /// A linha é a resposta de um [`Cmd::Query`], ou um aviso de uma thread em [`Cmd::Watch`]: vai só para quem pediu. Antes
    /// do leitor da sessão, que tomaria a thread da cópia pela da tarefa.
    fn aside(&mut self, text: &str) -> bool {
        self.watches.retain(|_, tx| !tx.is_closed());
        if self.queries.is_empty() && self.watches.is_empty() {
            return false;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return false };
        if let Some(tx) = adapters::ops::codex_thread_of(&v).and_then(|thread| self.watches.get(thread)) {
            let _ = tx.send(v);
            return true;
        }
        let Some((id, outcome)) = adapters::ops::reply(self.agent, &v) else { return false };
        let Some(reply) = self.queries.remove(&id) else { return false };
        let _ = reply.send(outcome);
        true
    }

    async fn stdout(&mut self, text: &str) {
        if self.aside(text) {
            return;
        }
        let mut line = adapters::live::read_line(self.agent, text, &mut self.state, &mut self.codex);
        if let Some(tid) = self.codex.thread_id.as_ref() {
            let mut slot = self.thread_id.lock().unwrap_or_else(|p| p.into_inner());
            if slot.as_deref() != Some(tid.as_str()) {
                *slot = Some(tid.clone());
            }
        }
        self.turn_id.lock().unwrap_or_else(|p| p.into_inner()).clone_from(&self.codex.turn_id);
        if let Some(commands) = self.state.commands.take() {
            let mut known = self.commands.lock().unwrap_or_else(|p| p.into_inner());
            self.announce |= *known != commands;
            *known = commands;
        }
        for event in &line.events {
            if let EventKind::SessionStarted { session_id, .. } = event {
                self.session = Some(session_id.clone());
            }
        }
        if let Some(mgr) = self.manager() {
            mgr.note_formats(self.agent, crate::formats::FormatSource::Stream, std::mem::take(&mut self.state.tally));
        }
        match line.frame.take() {
            // O payload fica aqui: a resposta do `initialize` traz a conta.
            Some(Frame::Response { request_id, outcome }) => {
                if matches!(self.agent, AgentKind::Omp | AgentKind::Agy) && request_id == "ready" {
                    self.ready.send_replace(Some(outcome.map(|_| ()).map_err(|e| e.message)));
                } else if let Some(reply) = self.pending.remove(&request_id).flatten() {
                    let _ = reply.send(outcome.map(|_| ()).map_err(|e| e.message));
                }
            }
            Some(Frame::Permission(request)) => self.permission(request, &mut line).await,
            // A CLI desistiu (interrupção, ou um hook respondeu antes): sem resposta, e a decisão vai ao log.
            Some(Frame::RequestCancelled { request_id }) => {
                if let Some(at) = self.asks.iter().position(|a| a.request.request_id == request_id) {
                    self.asks.remove(at);
                    self.decide(request_id, false, PermissionBy::Cancelled, None, None);
                }
            }
            Some(Frame::Unsupported { request_id, subtype }) => {
                tracing::warn!(task = %self.id, %subtype, "pedido da CLI não atendido; recusado");
                let line = adapters::live::refuse_line(self.agent, &request_id, &subtype, REFUSED, &self.codex);
                self.write(&line).await;
            }
            Some(frame) => {
                self.observe(&frame);
                line.frame = Some(frame);
            }
            None => {}
        }
        if !line.events.is_empty() || line.frame.is_some() {
            self.deliver(Out::Line(line));
        }
        self.announce();
    }

    /// Grava os comandos de barra no turno preso, para o campo da conversa. Fora de um turno, espera o próximo: a saída sem
    /// turno não leva a sessão ([`Self::late`]).
    fn announce(&mut self) {
        if !self.announce || self.turn.is_none() {
            return;
        }
        let Some(session_id) = self.session.clone() else { return };
        self.announce = false;
        let mut known = self.commands.lock().unwrap_or_else(|p| p.into_inner()).clone();
        known.truncate(adapters::MAX_COMMANDS);
        let names_here = !adapters::live::names_every_turn(self.agent);
        let commands = known.iter().filter(|_| names_here).map(|c| c.name.clone()).collect();
        let command_details = known.iter().map(SlashCommand::detail).collect();
        self.deliver(Out::Line(session::Line { events: vec![EventKind::SessionStarted { session_id, model: None, commands, command_details }], frame: None }));
    }

    /// O que um quadro diz ao processo sem turno preso: a lista do segundo plano sempre; o aviso de tarefa que acabou
    /// e o começo de um turno da CLI, só sem turno.
    fn observe(&mut self, frame: &Frame) {
        match frame {
            Frame::BackgroundTasks(list) => self.background = list.clone(),
            Frame::TurnEnded(end) => {
                if let Some(list) = &end.background {
                    self.background = list.clone();
                }
            }
            Frame::TaskNotification(note) if self.turn.is_none() => self.note = Some(note.clone()),
            Frame::TurnStarted { .. } if self.turn.is_none() && self.held.is_none() => self.open_cli_turn(),
            _ => {}
        }
    }

    /// A CLI abriu um turno sem turno preso: o `Manager` abre um turno da tarefa para ele, que se prende e recebe o
    /// que ficou guardado. Fora do laço: abrir pega `claims`, e o laço não espera trava nenhuma. Até lá o processo
    /// conta como ocupado: não fecha por ociosidade nem sai pelo teto no meio do turno.
    fn open_cli_turn(&mut self) {
        // O aviso da tarefa que acabou chegou sem turno: vai na frente, como origem do turno.
        let note = self.note.take().map(|note| Out::Line(session::Line { events: Vec::new(), frame: Some(Frame::TaskNotification(note)) }));
        self.held = Some(note.into_iter().collect());
        let Some(mgr) = self.manager() else { return };
        self.hold = mgr.live_hold(self.id, self.serial).unwrap_or_default();
        let (tx, rx) = oneshot::channel();
        self.opening = Some(rx);
        let id = self.id;
        tokio::task::spawn_blocking(move || {
            // Ocupada: um turno do daemon está abrindo (e leva o que chegou, ao se prender) ou o anterior ainda está
            // fechando. Tenta de novo até alguém se prender ou o prazo acabar; no prazo, o que chegou vai para o log.
            // Confere antes de cada tentativa: o turno do daemon que se prendeu na espera pode já ter acabado, e abrir
            // agora daria um turno da CLI sem linha nenhuma.
            let deadline = std::time::Instant::now() + OPEN_CLI_TURN_WAIT;
            let keep = loop {
                if tx.is_closed() {
                    break false;
                }
                match mgr.open_cli_turn(id) {
                    Ok(_) => break true,
                    Err(ManagerError::Busy(_)) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    Err(ManagerError::Busy(_)) => break false,
                    Err(e) => {
                        tracing::info!(task = %id, "a CLI abriu um turno que não virou turno da tarefa: {e}");
                        break false;
                    }
                }
            };
            let _ = tx.send(keep);
        });
    }

    fn deliver(&mut self, out: Out) {
        let out = match &self.turn {
            Some(tx) => match tx.send(out) {
                Ok(()) => return,
                // O turno largou a leitura sem se soltar.
                Err(mpsc::error::SendError(out)) => {
                    self.turn = None;
                    self.idle_since = Instant::now();
                    out
                }
            },
            None => out,
        };
        match &mut self.held {
            Some(held) => held.push(out),
            None => self.late(vec![out]),
        }
    }

    /// Saída sem turno: vai para o log, sem abrir turno. O que não é conversa (parcial, contexto, sessão, limites)
    /// fica de fora.
    fn late(&mut self, outs: Vec<Out>) {
        let events: Vec<EventKind> = outs
            .into_iter()
            .flat_map(|out| match out {
                Out::Line(line) => line.events,
                Out::Event(event) => vec![event],
                Out::Stderr(line) => vec![adapters::of(self.agent).parse_stderr(line)],
                Out::TooLong(bytes) => vec![EventKind::Raw { line: format!("linha de {bytes} bytes descartada (o limite é {MAX_LINE_BYTES})") }],
                Out::Notice(text) => vec![EventKind::Notice { text }],
                Out::Exited(_) => Vec::new(),
            })
            .filter(|e| {
                !matches!(
                    e,
                    EventKind::Partial { .. } | EventKind::Context { .. } | EventKind::Retry { .. } | EventKind::RateLimit { .. } | EventKind::SessionStarted { .. } | EventKind::Status { .. }
                        | EventKind::AgentFolder { .. }
                )
            })
            .collect();
        if !events.is_empty() {
            let _ = self.late_tx.send(events);
        }
    }

    /// As linhas de um turno da CLI que nenhum turno da tarefa vai ler (o processo fechou ou saiu) vão para o log.
    fn flush_held(&mut self) {
        if let Some(held) = self.held.take() {
            self.late(held);
        }
    }

    /// Os comandos em segundo plano que o fechamento encerra vão para o log da tarefa (ou para o turno preso).
    fn report_background(&mut self, why: &str) {
        if self.background.is_empty() {
            return;
        }
        let list: Vec<String> =
            self.background.iter().map(|t| t.description.clone().unwrap_or_else(|| t.task_id.clone())).collect();
        let text = format!("{why}: o processo do {} fechou e encerrou o que rodava em segundo plano ({})", self.agent.label(), list.join("; "));
        self.background.clear();
        self.deliver(Out::Notice(text));
    }

    /// O processo saiu sozinho.
    fn exited(&mut self, reason: &str) {
        tracing::info!(task = %self.id, "a sessão viva terminou: {reason}");
        self.report_background("a sessão viva terminou");
        self.end_asks();
        self.flush_held();
        self.deliver(Out::Exited(reason.to_owned()));
        if let Some(mgr) = self.manager() {
            mgr.live_retire(self.id, Some(self.serial));
            mgr.live_closed(self.serial);
        }
    }

    /// Fecha: `end_session`, o stdin fechado e, se não sair em `TERMINATE_GRACE`, a árvore. O que ainda chegar é
    /// descartado.
    async fn close(mut self, why: Close, mut out: CappedLines<ChildStdout>, mut err: CappedLines<ChildStderr>) {
        if why != Close::Deleted {
            self.report_background(why.text());
            self.end_asks();
            self.flush_held();
        }
        let graceful = !matches!(why, Close::Killed);
        let mut exited = false;
        if graceful {
            if let Some(line) = adapters::live::end_session_line(self.agent, "av-end") {
                self.write(&line).await;
            }
            self.stdin = None;
            let child = &mut self.child;
            exited = tokio::time::timeout(TERMINATE_GRACE, async {
                let (mut out_open, mut err_open) = (true, true);
                while out_open || err_open {
                    tokio::select! {
                        line = out.next_line(), if out_open => out_open = matches!(line, Ok(Some(_))),
                        line = err.next_line(), if err_open => err_open = matches!(line, Ok(Some(_))),
                    }
                }
                child.exited().await;
            })
            .await
            .is_ok();
        }
        if exited {
            // O que ficou rodando no grupo (no Unix, o segundo plano sobrevive ao processo), antes de recolher o filho.
            self.child.tree().kill();
            let _ = self.child.wait().await;
        } else {
            self.child.terminate(TERMINATE_GRACE).await;
        }
        if let Some(turn) = self.turn.take() {
            let _ = turn.send(Out::Exited(format!("a sessão viva fechou: {}", why.text())));
        }
        if let Some(mgr) = self.manager() {
            mgr.live_retire(self.id, Some(self.serial));
            mgr.live_closed(self.serial);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Task;
    use crate::store::Store;

    fn task(mgr: &Manager) -> Uuid {
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "p", "cwd": std::env::temp_dir(), "status": "running",
            "created_at": "2026-12-05T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
        }))
        .unwrap();
        mgr.inner.store.save_task(&task).unwrap();
        task.id
    }

    /// Uma CLI falsa que só responde o `initialize` (e qualquer controle) e sai no `end_session`.
    const CONTROLS_ONLY: &str = r#"while IFS= read -r line; do
  rid=$(printf '%s' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
  printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{}}}\n' "$rid"
  case "$line" in *end_session*) exit 0 ;; esac
done"#;

    /// A ponte do Antigravity diz por que não abriu e sai logo: o motivo não pode depender de quem chega primeiro.
    #[tokio::test]
    async fn motivo_de_nao_abrir_vale_mesmo_se_a_cli_saiu_antes_da_espera() {
        let (tx, rx) = watch::channel(None);
        tx.send_replace(Some(Err("versão antiga".to_owned())));
        drop(tx);
        assert_eq!(ready_within(rx, Duration::from_secs(5)).await, Err("versão antiga".to_owned()));
        let (tx, rx) = watch::channel(None);
        drop(tx);
        assert_eq!(ready_within(rx, Duration::from_secs(5)).await, Err("o processo saiu antes de ficar pronto".to_owned()));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn resposta_com_o_processo_fechando_e_recusada_na_hora() {
        let dir = tempfile::tempdir().unwrap();
        let closing = dir.path().join("fechando");
        // Responde os controles; no `end_session` marca que o dono entrou no fechamento e demora a sair.
        let script = format!(
            "{}\n",
            CONTROLS_ONLY.replace(
                "case \"$line\" in *end_session*) exit 0 ;; esac",
                &format!("case \"$line\" in *end_session*) touch '{}'; sleep 3; exit 0 ;; esac", av_fake_cli::sh_path(&closing)),
            )
        );
        let cli = av_fake_cli::sh(&dir.path().join("claude"), &script);
        let limits = super::super::Limits { live_sessions: 1, ..Default::default() };
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), limits).unwrap();
        let id = task(&mgr);
        assert!(matches!(mgr.live_reserve(), Reserve::Open));
        let inv = Invocation { program: cli.clone(), args: Vec::new(), stdin: String::new(), env: Vec::new() };
        let mut cmd = Command::new(&cli);
        cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
        let dummy_spec: crate::model::TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": "claude_code", "prompt": "p", "cwd": std::env::temp_dir(),
        })).unwrap();
        let dummy_turn = adapters::Turn { prompt: String::new(), resume: None, fork: false, message_id: None, orchestration: None, attachments: Vec::new(), author: None, deliveries: Vec::new(), notes: Vec::new(), watches: Vec::new(), panel: None, code_mode: false, subtask: false, asks_user: false, images_dir: None, rules_dir: None };
        let (handle, rx, claim) = mgr.live_open(id, AgentKind::ClaudeCode, cmd, inv, &dummy_spec, &dummy_turn).await.unwrap();
        handle.detach(rx, claim);
        // O dono sai do laço e fecha, com o processo ainda no mapa (como entre achar o processo e mandar a resposta).
        handle.close(Close::Excess);
        tokio::time::timeout(Duration::from_secs(10), async {
            while !closing.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("o dono não chegou ao fechamento");
        let asked = std::time::Instant::now();
        let err = mgr.answer_permission(id, "pedido-1", PermissionAnswer { allow: true, ..Default::default() }).await.unwrap_err();
        assert_eq!(err.code(), "permission_not_open");
        assert!(asked.elapsed() < Duration::from_secs(2), "esperou {:?} pelo dono que já fechava", asked.elapsed());
        mgr.live_retire(id, None);
        handle.closed().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn fim_atrasado_de_um_turno_nao_solta_o_processo_do_turno_seguinte() {
        let dir = tempfile::tempdir().unwrap();
        let cli = av_fake_cli::sh(&dir.path().join("claude"), CONTROLS_ONLY);
        let limits = super::super::Limits { live_sessions: 1, ..Default::default() };
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), limits).unwrap();
        let id = task(&mgr);
        assert!(matches!(mgr.live_reserve(), Reserve::Open));
        let inv = Invocation { program: cli.clone(), args: Vec::new(), stdin: String::new(), env: Vec::new() };
        let mut cmd = Command::new(&cli);
        cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
        let dummy_spec: crate::model::TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": "claude_code", "prompt": "p", "cwd": std::env::temp_dir(),
        })).unwrap();
        let dummy_turn = adapters::Turn { prompt: String::new(), resume: None, fork: false, message_id: None, orchestration: None, attachments: Vec::new(), author: None, deliveries: Vec::new(), notes: Vec::new(), watches: Vec::new(), panel: None, code_mode: false, subtask: false, asks_user: false, images_dir: None, rules_dir: None };
        let (handle, rx, first) = mgr.live_open(id, AgentKind::ClaudeCode, cmd, inv, &dummy_spec, &dummy_turn).await.unwrap();

        // A ordem ruim, sem depender de carga: o turno seguinte ocupa o processo antes de o fim do primeiro chegar
        // ao dono do processo.
        let (_, second) = mgr.live_claim(id).unwrap();
        handle.detach(rx, first);
        // O dono trata os pedidos na ordem: respondido este controle, o `Detach` já foi tratado.
        handle.control(Control::Initialize, CONTROL_TIMEOUT).await.unwrap();
        assert!(matches!(mgr.live_reserve(), Reserve::Full), "o fim do primeiro turno soltou o processo do segundo");

        // O segundo turno acaba: aí sim o processo fica ocioso e pode sair pelo teto.
        mgr.live_release(id, handle.serial(), second);
        let Reserve::Evict(old) = mgr.live_reserve() else { panic!("o processo ocioso não saiu pelo teto") };
        old.close(Close::Excess);
        old.closed().await;
    }

    #[test]
    fn saida_atrasada_espera_o_turno_acabar_e_nao_grava_por_cima_dele() {
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let id = task(&mgr);
        // Um turno aberto: o `Runner` numera os eventos por conta própria.
        let (tx, _rx) = oneshot::channel();
        mgr.inner.running.lock().unwrap().insert(id, tx);
        let weak = Arc::downgrade(&mgr.inner);
        let writer = std::thread::spawn(move || append_late(&weak, id, vec![EventKind::Notice { text: "atrasada".into() }]));
        std::thread::sleep(Duration::from_millis(200));
        assert!(mgr.events(id, None).unwrap().is_empty(), "gravou com o turno aberto");
        // O turno grava o evento dele com a numeração que tinha e fecha.
        let mine = TaskEvent { task_id: id, seq: 1, ts: chrono::Utc::now(), kind: EventKind::Message { text: "do turno".into() } };
        mgr.inner.store.append_events(&[mine]).unwrap();
        mgr.inner.running.lock().unwrap().remove(&id);
        writer.join().unwrap();
        let log: Vec<(u64, EventKind)> = mgr.events(id, None).unwrap().into_iter().map(|e| (e.seq, e.kind)).collect();
        assert_eq!(
            log,
            [(1, EventKind::Message { text: "do turno".into() }), (2, EventKind::Notice { text: "atrasada".into() })]
        );
    }
}
