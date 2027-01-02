//! Execução dos workflows no `Manager` (tipos e regras puras em `crate::workflows`, gravação em `store/workflows.rs`).
//!
//! - **O motor não depende de integração nenhuma.** Ele conhece tarefa, projeto, preset e nível de modelo. O que é de
//!   fora entra por uma porta só, [`WorkflowSteps`]: o motor monta o pedido ([`ExternalRequest`]), quem o executa é o
//!   daemon, e o fim volta por [`Manager::workflow_step_finished`]. A ferramenta de um plugin (passo `tool`) passa por
//!   ali só com o nome e os argumentos. **Nunca ponha o nome de um produto aqui nem em `crate::workflows`**: integração
//!   nova é um plugin.
//! - **A definição é do daemon** (`<dados>/workflows/<nome>.yaml`), e só a pessoa a grava (`workflows/library.rs`). O
//!   arquivo de um repositório, que um agent pode ter escrito, não roda sozinho. A execução guarda uma cópia do texto (`WorkflowRun::source`), como a tarefa copia o
//!   preset (ADR 0006): editar o workflow nunca muda quem já roda, nem na retomada nem depois de um reinício.
//! - **Cada passo `agent` é uma tarefa comum** (`submit_with`), com `meta` `workflow-run.id`, `workflow-run.step` e
//!   `workflow-run.name` e `client_ref` `workflow-run:<execução>:<passo>`: repetir o envio devolve a mesma tarefa. O
//!   namespace e o prefixo são só do daemon, para ninguém se passar pela tarefa de um passo; `workflow.*` continua livre
//!   para o plugin ou a automação que já o usa. A autonomia é a do preset limitada ao `permission` do passo; quem pede de
//!   uma tarefa, do terminal ou de um plugin não roda workflow com passo acima da própria. Tarefa de workflow não inicia
//!   outro workflow.
//! - **O avanço vem do fim do turno** ([`Manager::settled`], sem trava na mão), sem laço em segundo plano; só dormem o
//!   relógio do `max_duration` e o do `retry`, com o `Manager` fraco. **Quem terminou perguntando não acabou** (ADR
//!   0053): o passo segue aberto, com o prazo da execução parado, até a resposta da pessoa fechar outro turno.
//! - **Uma decisão por execução:** tudo o que lê e grava a execução segura `claims` com a chave do id dela, antes do
//!   `client_ref` e das tarefas. Cancelar as tarefas acontece depois de soltar a trava, porque chama o gancho de novo.
//! - **Falha:** `on_error: fail` (o padrão) falha a execução e cancela o resto; `continue` e `default` seguem. O `retry`
//!   só cobre limite de uso, rede e prazo. O laço (`for_each`) abre uma linha por item (`passo[i]`).
//! - **Resposta fora do formato** (JSON inválido, schema, `outputs`) não é falha de cara: o motor diz o problema à mesma
//!   tarefa e pede a resposta de novo, até `output.corrections` vezes ([`Manager::ask_correction`]). O trabalho do agent
//!   não se perde por causa do último parágrafo. O formato vai no fim do prompt, que nenhum preset troca.
//! - **O passo com `machine`** roda em outra máquina (ADR 0130): a linha não tem `task`, e sim `remote`. O que muda nele está em
//!   `workflows/remote.rs`; acabado o turno, ele volta para o mesmo caminho daqui.
//! - **A pasta de cada passo** e como o trabalho isolado chega ao seguinte: `workflows/folders.rs`.
//! - **Confirmação:** a pergunta fica na própria linha do passo (`WorkflowStepRun::ask`) e a execução passa a
//!   `waiting_human`, com o prazo parado. Só a pessoa responde ([`Manager::answer_workflow`], rota do token mestre):
//!   nenhuma ferramenta nem plugin a alcança. Refazer abre outra tarefa, que recebe a resposta recusada e o comentário;
//!   não há limite de vezes, porque cada uma é um pedido da pessoa.
//! - **Revisão no passo** (`review:`, ADR 0090): quem fez, quem revisa e a pessoa se revezam sem o passo acabar; as fases e as
//!   conversas ficam em `workflows/review.rs`. A pergunta pode ser de um item do laço, e quem espera a pessoa não ocupa vaga.
//! - **Itens que esperam outros** (`item_needs`): a ordem sai da lista, conferida já na resposta de quem a escreveu
//!   ([`check_list`]), e o item nasce com o trabalho isolado dos que esperou.
//! - **Quem acompanha é avisado pelo barramento** ([`Manager::run_changed`]) a cada gravação; a notificação à pessoa
//!   (`WorkflowNotice`) sai só quando uma confirmação abre e quando a execução acaba.
//! - **Subida** ([`Manager::reconcile_workflows`]): as execuções abertas voltam a andar pelo estado gravado, sem abrir
//!   duas tarefas para o mesmo passo. A chamada externa que pode ter tido efeito não se repete sozinha: falha o passo.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

mod calls;
mod folders;
mod later;
mod library;
mod remote;
mod review;

pub(super) use folders::META_WORKTREE;
pub(super) use review::META_REVIEW;
pub use library::{WorkflowFile, WorkflowInfo};
pub use remote::{CodeJob, CodeKey, CodeOutcome, RemoteNews};

use super::{INTERRUPTED_SUMMARY, Manager, ManagerError, Result, SubmitOptions};
use crate::levels::ModelLevel;
use crate::model::{Autonomy, BusMessage, Project, Task, TaskSpec, TaskStatus};
use crate::store::off_runtime;
use crate::store::WorkflowRunFilter;
use crate::workflows::flow::{self, Condition};
use crate::workflows::{
    self, Context, Diagnostic, Graph, ItemError, OnError, OnReject, OutputFormat, Permission, Place, StepKind, StepValue,
    ValueType, Workflow, WorkflowAsk, WorkflowCause, WorkflowNotice, WorkflowRun, WorkflowRunStatus, WorkflowStepRun, WorkflowStepStatus,
};
use folders::{Folder, OWN_WORKTREE, folder_note, path_note};
use library::name_mismatch;

/// Chaves de `meta` que o daemon grava nas tarefas dos passos.
pub const META_RUN: &str = "workflow-run.id";
pub const META_STEP: &str = "workflow-run.step";
/// Como a pessoa conhece o workflow, para mostrar.
pub const META_NAME: &str = "workflow-run.name";
/// Um passo que roda fora do core, no daemon.
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalStep {
    pub run: Uuid,
    /// O id do passo.
    pub step: String,
    /// A rodada da linha (muda com um Refazer): o fim de uma rodada velha é ignorado.
    pub round: u32,
    pub request: ExternalRequest,
}

/// O que o daemon executa.
#[derive(Debug, Clone, PartialEq)]
pub enum ExternalRequest {
    /// Chamar a ferramenta de um plugin com os argumentos já montados, até o prazo.
    Tool { plugin: String, tool: String, arguments: serde_json::Map<String, serde_json::Value>, project: Uuid, timeout_secs: u64 },
    /// Uma chamada HTTP (`workflows::call`), com os segredos ainda como marca.
    Http(workflows::call::HttpCall),
    /// Um programa com argv literal, sem shell, com os segredos do `env` ainda como marca.
    Command(workflows::call::CommandCall),
}

/// O fim de um passo externo, como o daemon o entrega.
#[derive(Debug, Clone, PartialEq)]
pub enum ExternalResult {
    /// A ferramenta respondeu: o texto e, se for JSON, o valor.
    Tool { text: String, json: Option<serde_json::Value> },
    /// A resposta do `http`, já sem os valores dos segredos.
    Http(workflows::call::HttpReply),
    /// O fim do `command`, já sem os valores dos segredos.
    Command(workflows::call::CommandReply),
    /// Falhou, com o motivo (sem segredo).
    Failed(String),
}

/// A porta dos passos que rodam no daemon. O core chama com a trava da execução na mão: **nenhum método bloqueia nem
/// chama o `Manager` de volta na mesma pilha**; o fim chega depois por [`Manager::workflow_step_finished`].
pub trait WorkflowSteps: Send + Sync {
    /// Começa o passo. O `manager` é para devolver o fim, de outra task: **quem implementa não guarda um `Manager`**
    /// (o motor guarda a porta, e o ciclo nunca soltaria o banco).
    fn start(&self, manager: &Manager, step: ExternalStep);
    /// A execução acabou: o que ainda roda dela pode parar (o fim que chegar depois é ignorado).
    fn cancel(&self, run: Uuid);
    /// Se este daemon executa o tipo de passo. O que não executa vira erro do arquivo, antes de a execução gastar com os
    /// passos de agent. Chamado sem trava na mão.
    fn runs(&self, _step: &StepKind) -> bool {
        true
    }
}

/// O maior prazo de `workflow_wait`.
pub const MAX_WAIT_SECS: u64 = 50;
/// A maior mensagem da confirmação, em caracteres (ela pode citar a saída de um passo).
const MAX_CONFIRM_MESSAGE: usize = 16_000;
/// O maior prazo de uma tarefa (o mesmo de `prepare_spec`).
const MAX_TASK_TIMEOUT: u64 = 86_400;
/// Níveis de pai lidos na trava contra laço.
const MAX_ANCESTORS: usize = 64;

/// O estado dos workflows no `Manager`: a definição de cada execução em andamento (trava folha) e a pasta global.
pub(super) struct State {
    active: Mutex<HashMap<Uuid, Arc<Active>>>,
    dir: std::sync::RwLock<PathBuf>,
    /// Acorda quem espera uma execução ([`Manager::wait_workflow_run`]) a cada gravação.
    changed: tokio::sync::Notify,
    /// Quem roda os passos externos (o daemon); sem ela, o passo falha dizendo isso.
    steps: std::sync::RwLock<Option<Arc<dyn WorkflowSteps>>>,
    /// As execuções com um passo esperando uma worktree ocupada, que têm um relógio armado (`arm_advance`).
    waiting: Mutex<HashSet<Uuid>>,
    /// Quem está gravando na biblioteca: conferir o arquivo e trocá-lo são um passo só.
    library: Mutex<()>,
    /// Quem ouve o que o motor faz com as tarefas de outras máquinas (o daemon).
    news: std::sync::RwLock<Option<RemoteNews>>,
    /// O relógio da varredura dos passos em outra máquina está armado, e de quanto em quanto tempo ele bate.
    sweeping: std::sync::atomic::AtomicBool,
    /// As execuções com um passo que chegou ao prazo, e a máquina que ainda precisa dizer se ele roda.
    overdue: Mutex<HashMap<Uuid, Uuid>>,
    sweep_every: Mutex<Duration>,
}

impl Default for State {
    fn default() -> Self {
        State {
            active: Mutex::default(),
            dir: std::sync::RwLock::new(std::env::temp_dir().join(format!("agent-vision-workflows-{}", Uuid::new_v4()))),
            changed: tokio::sync::Notify::new(),
            steps: std::sync::RwLock::new(None),
            waiting: Mutex::default(),
            library: Mutex::default(),
            news: std::sync::RwLock::new(None),
            sweeping: Default::default(),
            overdue: Mutex::default(),
            sweep_every: Mutex::new(Duration::from_secs(10)),
        }
    }
}

/// Uma execução em andamento: o workflow lido e o que não muda enquanto ela roda.
pub(super) struct Active {
    pub(super) workflow: Workflow,
    graph: Graph,
    /// Onde cada passo trabalha.
    places: Vec<Place>,
    pub(super) project: Project,
    /// A worktree da conversa em que a execução trabalha, no lugar da pasta do projeto.
    base: Option<folders::Base>,
}

impl Active {
    fn new(workflow: Workflow, graph: Graph, project: Project, base: Option<folders::Base>) -> Self {
        let places = workflows::place::places(&workflow, &graph);
        Active { workflow, graph, places, project, base }
    }

    /// O prazo da execução (`limits.max_duration`), sem o tempo parado esperando uma pessoa; `None` enquanto ela espera.
    fn deadline(&self, run: &WorkflowRun) -> Option<DateTime<Utc>> {
        if run.waiting_since.is_some() {
            return None;
        }
        run.deadline(self.workflow.limits.max_duration_secs)
    }
}

/// Quem pede a execução.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowOrigin {
    /// O usuário, pelo app ou pela rota do token mestre.
    User,
    /// Uma tarefa, pelo MCP: a trava contra laço e o teto da autonomia dela valem.
    Task(Uuid),
    /// Uma sessão do terminal, com o teto de autonomia dela no projeto.
    Terminal(Autonomy),
    /// Um plugin, pela API, com o teto de autonomia aprovado dele: passo acima recusa o pedido.
    Plugin(Autonomy),
    /// Um agendamento, que a pessoa configurou: roda como ela.
    Schedule(Uuid),
    /// O gatilho de um bot, com o teto do que ele pode fazer sem ninguém olhando.
    Bot(Uuid, Autonomy),
    /// Uma conversa do assistente, em nome da pessoa (ADR 0111): o nível dela, ou o clique, já decidiu, até o acesso que o pedido mostrou.
    Assistant(Uuid, Autonomy),
    /// Um comando que a pessoa escreveu numa conversa (ADR 0125), até o acesso que a conversa tem.
    Chat(Uuid, Autonomy),
}

impl WorkflowOrigin {
    /// Como a execução guarda quem pediu.
    fn recorded(self) -> workflows::WorkflowRunOrigin {
        match self {
            // Sem origem própria: a versão anterior não leria a lista de execuções com um valor que ela não conhece.
            WorkflowOrigin::User | WorkflowOrigin::Assistant(..) | WorkflowOrigin::Chat(..) => workflows::WorkflowRunOrigin::User,
            WorkflowOrigin::Task(_) => workflows::WorkflowRunOrigin::Task,
            WorkflowOrigin::Terminal(_) => workflows::WorkflowRunOrigin::Terminal,
            WorkflowOrigin::Plugin(_) => workflows::WorkflowRunOrigin::Plugin,
            WorkflowOrigin::Schedule(_) => workflows::WorkflowRunOrigin::Schedule,
            WorkflowOrigin::Bot(..) => workflows::WorkflowRunOrigin::Bot,
        }
    }

    /// O agendamento, o bot ou a conversa que pediu.
    fn asker(self) -> Option<Uuid> {
        match self {
            WorkflowOrigin::Schedule(id) | WorkflowOrigin::Bot(id, _) | WorkflowOrigin::Assistant(id, _) | WorkflowOrigin::Chat(id, _) => Some(id),
            _ => None,
        }
    }
}

/// O pedido de execução.
#[derive(Debug, Clone)]
pub struct WorkflowRequest {
    /// O projeto em cuja pasta a execução roda.
    pub project: Uuid,
    pub name: String,
    pub inputs: HashMap<String, String>,
    pub origin: WorkflowOrigin,
    /// Arquivos do pedido, já guardados por `POST /api/attachments`.
    pub attachments: Vec<String>,
    /// O pedido que não pode abrir duas execuções (a hora marcada de um agendamento, o evento de um bot): repetido, devolve a
    /// que já existe.
    pub client_ref: Option<String>,
    /// O texto do workflow, quando ele não está na biblioteca (um comando que vem com o app).
    pub source: Option<String>,
    /// A tarefa em cuja worktree a execução trabalha ([`WorkflowRun::base`]).
    pub base: Option<Uuid>,
    /// A entrada com o fim da conversa ([`WorkflowRun::conversation_input`]).
    pub conversation: Option<String>,
}

impl WorkflowRequest {
    pub fn new(project: Uuid, name: impl Into<String>, inputs: HashMap<String, String>, origin: WorkflowOrigin) -> Self {
        WorkflowRequest { project, name: name.into(), inputs, origin, attachments: Vec::new(), client_ref: None, source: None, base: None, conversation: None }
    }
}

/// Um pedido que passou por [`Manager::checked_run`].
struct Checked {
    file: WorkflowFile,
    workflow: Workflow,
    inputs: HashMap<String, String>,
    project: Project,
}

/// O id da execução de um pedido com `client_ref`: o mesmo pedido dá sempre no mesmo.
pub(super) fn run_id_of(client_ref: &str) -> Uuid {
    let hash = workflows::run::sha256_hex(&format!("workflow-run:{client_ref}"));
    let bytes: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16).unwrap_or_default()).collect();
    uuid::Builder::from_random_bytes(bytes.try_into().unwrap_or_default()).into_uuid()
}

/// O que um agendamento ou o gatilho de um bot abriu.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Opened {
    Task(Box<Task>),
    Workflow(Box<WorkflowRun>),
}

impl Opened {
    pub fn id(&self) -> Uuid {
        match self {
            Opened::Task(task) => task.id,
            Opened::Workflow(run) => run.id,
        }
    }

    pub fn task(&self) -> Option<&Task> {
        match self {
            Opened::Task(task) => Some(task),
            Opened::Workflow(_) => None,
        }
    }

    pub fn workflow(&self) -> Option<&WorkflowRun> {
        match self {
            Opened::Workflow(run) => Some(run),
            Opened::Task(_) => None,
        }
    }
}

/// Uma execução com os passos.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowRunDetail {
    pub run: WorkflowRun,
    pub steps: Vec<WorkflowStepRun>,
    /// O que cada passo e item gastou até agora; quem não gastou fica de fora. Só em [`Manager::workflow_run_report`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<workflows::WorkflowStepUsage>>")]
    pub usage: Vec<workflows::WorkflowStepUsage>,
}

/// Como acabou a espera de [`Manager::wait_workflow_run`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowWait {
    Finished,
    WaitingHuman,
    StillRunning,
}

pub(super) fn invalid(message: impl Into<String>) -> ManagerError {
    ManagerError::Invalid(message.into())
}

/// Os erros de um texto numa mensagem só (os três primeiros).
fn problems(diagnostics: &[Diagnostic]) -> String {
    let errors: Vec<String> = diagnostics.iter().filter(|d| d.is_error()).take(3).map(ToString::to_string).collect();
    let more = diagnostics.iter().filter(|d| d.is_error()).count().saturating_sub(3);
    let mut text = errors.join("; ");
    if more > 0 {
        text.push_str(&format!(" (e mais {more})"));
    }
    text
}

/// A maior autonomia que os passos do workflow pedem.
pub(super) fn max_autonomy(w: &Workflow) -> Autonomy {
    w.steps.iter().filter_map(|s| s.permission()).map(Permission::autonomy).max().unwrap_or(Autonomy::ReadOnly)
}

/// O fim de um passo.
enum Outcome {
    Succeeded { text: String, json: Option<serde_json::Value>, outputs: Option<serde_json::Value> },
    Failed(String),
    /// Falhou por um motivo que a tela sabe dizer no idioma dela.
    Because(WorkflowCause),
    Cancelled(WorkflowCause),
    /// Não rodou: condição falsa ou dependência que não terminou bem.
    Skipped(WorkflowCause),
}

impl Outcome {
    /// O texto da falha; `None` se não é uma.
    fn failure(&self) -> Option<String> {
        match self {
            Outcome::Failed(error) => Some(error.clone()),
            Outcome::Because(cause) => Some(cause.text()),
            _ => None,
        }
    }
}

/// O que o avanço fez com um passo pronto.
enum Ready {
    /// Esperando vaga (`max_parallel` ou `parallel` do laço).
    Waiting,
    /// Esperando a worktree em que trabalharia, em uso por outro turno.
    Busy,
    /// Algo mudou; as tarefas a cancelar, se a execução acabou.
    Done(Vec<Uuid>),
}

/// O `client_ref` da tarefa de um passo (ou item `passo[i]`, escrito `passo.i`) na tentativa `attempt`.
pub fn step_client_ref(run: Uuid, key: &str, attempt: u32) -> String {
    let key = key.replace('[', ".").replace(']', "");
    if attempt == 0 { format!("workflow-run:{run}:{key}") } else { format!("workflow-run:{run}:{key}:{attempt}") }
}

/// O `client_ref` da tarefa de uma linha: o do passo na rodada (`:r<n>`, depois de um Refazer) e na tentativa dela.
fn row_client_ref(run: Uuid, row: &WorkflowStepRun) -> String {
    let key = if row.round == 0 { row.step.clone() } else { format!("{}:r{}", row.step, row.round) };
    step_client_ref(run, &key, row.attempt)
}

/// O passo de agent (ou o item) ou a chamada está em andamento e ocupa uma vaga. O laço em si não ocupa: quem ocupa são os itens.
fn working(w: &Workflow, row: &WorkflowStepRun) -> bool {
    let (id, item) = split_key(&row.step);
    let Some(step) = w.step(id).filter(|_| row.status == WorkflowStepStatus::Running) else { return false };
    step.is_call() || (step.agent().is_some() && (item.is_some() || step.for_each.is_none()))
}

/// O nome da tarefa de um passo ou de um item.
fn step_title(run: &WorkflowRun, step: &workflows::Step, row: &WorkflowStepRun) -> String {
    let name = step.name.as_deref().unwrap_or(&step.id);
    let title = match split_key(&row.step).1 {
        // O item primeiro: as listas cortam o fim do título.
        Some(k) => format!("{}: {} · {name}", run.label(), row.label.clone().unwrap_or_else(|| (k + 1).to_string())),
        None => format!("{}: {name}", run.label()),
    };
    title.chars().take(super::MAX_TITLE_CHARS).collect()
}

/// Uma tarefa só com o que todo passo tem.
fn plain_spec(agent: crate::model::AgentKind, prompt: String, cwd: String, autonomy: Autonomy) -> TaskSpec {
    TaskSpec {
        base_branch: None,
        agent,
        prompt,
        cwd,
        role: None,
        model: None,
        effort: None,
        autonomy,
        isolated: false,
        source: None,
        related: Vec::new(),
        preset_id: None,
        instructions: None,
        delegates_to: None,
        after: None,
        start_at: None,
        repeat_daily: false,
        auto_retry: 0,
        review_with: None,
        review_of: None,
        criteria: Vec::new(),
        timeout_secs: None,
        chat: false,
        chat_kind: Default::default(),
        mcp_servers: Vec::new(),
        plugin_tools: Vec::new(),
        connections: None,
        skills: None,
        shared_dirs: Vec::new(),
        panels: false,
        account: None,
        chosen_by: None,
    }
}

/// O texto como dado de fora: entre `<data>` e `</data>`, com o fechamento de dentro neutralizado pela mesma
/// interpolação dos prompts.
fn data_block(text: &str) -> String {
    let mut ctx = Context::new(String::new(), PathBuf::new());
    ctx.steps.insert("dado".into(), StepValue { text: text.to_owned(), ..StepValue::default() });
    workflows::interpolate("{{ steps.dado.output }}", &ctx).unwrap_or_else(|_| "<data></data>".into())
}

/// O fim do prompt do passo refeito a pedido da pessoa: a resposta que ela recusou, como dado (quem a escreveu foi um
/// agent, numa conversa que este não viu), e o que ela pediu.
fn redo_note(feedback: &str, previous: Option<&str>) -> String {
    let mut note = "\n\nVocê está refazendo este passo: a pessoa leu a resposta anterior e pediu outra.".to_owned();
    if let Some(previous) = previous.map(str::trim).filter(|p| !p.is_empty()) {
        note.push_str(&format!("\nA resposta anterior:\n{}", data_block(previous)));
    }
    match feedback.trim() {
        "" => note.push_str("\nEla não deixou comentário."),
        text => note.push_str(&format!("\nO que ela pediu:\n{text}")),
    }
    note
}

/// Corta o texto em `max` caracteres; diz se cortou.
fn cut_chars(text: &str, max: usize) -> (String, bool) {
    let mut chars = text.chars();
    let shown: String = chars.by_ref().take(max).collect();
    (shown, chars.next().is_some())
}

/// A mensagem da confirmação como a pessoa a lê: sem as marcas de dado, que são para os agents.
fn confirm_message(message: &str, ctx: &Context) -> std::result::Result<String, String> {
    let template = workflows::Template::parse(message).map_err(|e| e.message)?;
    let text = template.render_raw(ctx).map_err(|e| e.to_string())?;
    let (shown, cut) = cut_chars(text.trim(), MAX_CONFIRM_MESSAGE);
    Ok(if cut { format!("{shown}…") } else { shown })
}

/// O que a pessoa responde a uma confirmação ([`Manager::answer_workflow`]). Só a rota do token mestre chega aqui:
/// nenhuma ferramenta de agent responde.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfirmAnswer {
    Approve(Option<String>),
    /// Aprova com a resposta do passo revisado trocada por esta: os passos seguintes recebem a da pessoa.
    ApproveEdited { comment: Option<String>, answer: serde_json::Value },
    /// Repete o passo revisado, com a resposta recusada e o comentário no prompt.
    Redo(String),
    Reject(Option<String>),
}

/// Os passos da execução anterior que a retomada reaproveita: `succeeded`, com a saída conferida pelo hash, ou `skipped`,
/// com o trabalho isolado ainda de pé (`remains`) e com todas as dependências também reaproveitadas. O laço com um item que
/// não terminou bem abre de novo, e aproveita os outros ([`Manager::kept_items`]).
fn reusable(
    w: &Workflow,
    graph: &Graph,
    previous: &WorkflowRunDetail,
    remains: impl Fn(&WorkflowStepRun) -> bool,
) -> HashMap<String, WorkflowStepRun> {
    let old: HashMap<&str, &WorkflowStepRun> = previous.steps.iter().map(|r| (r.step.as_str(), r)).collect();
    let mut kept = vec![false; w.steps.len()];
    let mut out = HashMap::new();
    for wave in graph.waves() {
        for &i in wave {
            let step = &w.steps[i];
            let Some(row) = old.get(step.id.as_str()) else { continue };
            let ended = match row.status {
                WorkflowStepStatus::Succeeded => {
                    let mut items = previous.steps.iter().filter(|r| r.round == row.round && matches!(split_key(&r.step), (id, Some(_)) if id == step.id));
                    row.output_intact() && items.all(|r| r.status == WorkflowStepStatus::Succeeded)
                }
                // Com as mesmas dependências, a condição daria o mesmo resultado.
                WorkflowStepStatus::Skipped => true,
                _ => false,
            };
            if ended && graph.deps(i).iter().all(|d| kept[*d]) && remains(row) {
                kept[i] = true;
                out.insert(step.id.clone(), (*row).clone());
            }
        }
    }
    out
}

/// A chave de um item do laço.
fn item_key(step: &str, k: usize) -> String {
    format!("{step}[{k}]")
}

/// O passo e, num item, a posição: `doc[3]` → (`doc`, 3).
fn split_key(key: &str) -> (&str, Option<usize>) {
    match key.split_once('[') {
        Some((id, rest)) => (id, rest.trim_end_matches(']').parse().ok()),
        None => (key, None),
    }
}

/// A causa da falha de uma tarefa, para o `retry`.
fn retry_cause(task: &Task) -> Option<workflows::RetryCause> {
    match task.failure? {
        crate::model::FailureKind::RateLimit | crate::model::FailureKind::Network => Some(workflows::RetryCause::Transient),
        crate::model::FailureKind::Timeout => Some(workflows::RetryCause::Timeout),
        _ => None,
    }
}

/// O estado de cada passo, como `failed()`, `succeeded()` e `skipped()` o veem.
fn states(w: &Workflow, rows: &HashMap<String, WorkflowStepRun>) -> HashMap<String, flow::StepState> {
    w.steps
        .iter()
        .map(|s| {
            let state = match rows.get(&s.id).map(|r| r.status) {
                Some(WorkflowStepStatus::Succeeded) => flow::StepState::Succeeded,
                Some(WorkflowStepStatus::Failed) => flow::StepState::Failed,
                Some(WorkflowStepStatus::Skipped) => flow::StepState::Skipped,
                _ => flow::StepState::Other,
            };
            (s.id.clone(), state)
        })
        .collect()
}

/// A lista de um laço, com o teto de `max_items` conferido antes de abrir qualquer tarefa.
fn loop_items(each: &workflows::ForEach, ctx: &Context) -> std::result::Result<Vec<serde_json::Value>, String> {
    let reference = flow::single_ref(&each.from)?;
    let value = ctx.value(&reference).map_err(|e| format!("a lista do `for_each` não tem valor: {e}"))?;
    let list = flow::items(&value).map_err(|e| format!("a lista do `for_each` {e}"))?;
    let max = each.max_items.unwrap_or(workflows::MAX_FOR_EACH_ITEMS as i64).max(0) as usize;
    if list.len() > max {
        return Err(format!("a lista do `for_each` tem {} itens, acima de `max_items` ({max}); nada abriu", list.len()));
    }
    Ok(list)
}

/// O resultado de um item do laço: as saídas tipadas, o JSON ou o texto.
fn item_result(row: &WorkflowStepRun) -> serde_json::Value {
    row.outputs
        .clone()
        .or_else(|| row.output_json.clone())
        .unwrap_or_else(|| serde_json::Value::String(row.output.clone().unwrap_or_default()))
}

/// Roda o passo `reduce`: resolve o `from` e aplica a operação.
fn run_reduce(
    step: &workflows::Step,
    reduce: &workflows::ReduceStep,
    mut ctx: Context,
    states: &HashMap<String, flow::StepState>,
) -> Outcome {
    let mut values = Vec::new();
    for text in &reduce.from {
        let value = flow::single_ref(text).and_then(|r| ctx.value(&r));
        match value {
            Ok(value) => values.push(value),
            Err(e) => return Outcome::Failed(format!("`from` sem valor ({text}): {e}")),
        }
    }
    let value = match flow::reduce(reduce, values, &mut ctx, states) {
        Ok(value) => value,
        Err(e) => return Outcome::Failed(format!("o `reduce` falhou: {e}")),
    };
    let mut outputs = serde_json::Map::new();
    for decl in &step.outputs {
        // Só um objeto tem o campo com o nome da saída; de um número ou de uma lista, ela é o valor inteiro.
        let json = Some(&value).filter(|v| v.is_object() || (decl.from.is_some() && !v.is_string()));
        match flow::read_outputs(std::slice::from_ref(decl), &workflows::interp::text_of(&value), json) {
            Ok(read) => outputs.extend(read),
            Err(e) => return Outcome::Failed(format!("saída inválida: {e}")),
        }
    }
    outputs.entry("result").or_insert_with(|| value.clone());
    let json = (!value.is_string()).then(|| value.clone());
    Outcome::Succeeded { text: workflows::interp::text_of(&value), json, outputs: Some(serde_json::Value::Object(outputs)) }
}

/// Lê a resposta de uma tarefa que terminou bem, conforme o `output` e as `outputs` do passo. `Err`: está fora do formato.
fn read_output(step: &workflows::Step, agent: &workflows::AgentStep, full: String) -> std::result::Result<Outcome, String> {
    let mut text = full.clone();
    if let Some(max) = agent.output.max_chars {
        let max = max as usize;
        if text.chars().count() > max {
            text = text.chars().take(max).collect();
        }
    }
    let json = match agent.output.format {
        OutputFormat::Text => None,
        OutputFormat::Json => {
            let json = workflows::schema::extract_json(&full).ok_or("a saída do passo não é um JSON válido")?;
            if let Some(schema) = &agent.output.schema {
                workflows::schema::check(schema, &json).map_err(|e| format!("a saída do passo não cumpre o schema: {e}"))?;
            }
            Some(json)
        }
    };
    let outputs = if step.outputs.is_empty() {
        None
    } else {
        let outputs = flow::read_outputs(&step.outputs, &full, json.as_ref()).map_err(|e| format!("saída inválida: {e}"))?;
        Some(serde_json::Value::Object(outputs))
    };
    Ok(Outcome::Succeeded { text, json, outputs })
}

/// Confere a lista que este passo entrega a um laço, enquanto ainda dá para pedir outra a quem a escreveu: itens demais, nomes
/// repetidos ou uma ordem impossível fariam o laço falhar depois. `Err`: o que está errado.
fn check_list(active: &Active, step: &workflows::Step, outcome: Outcome) -> std::result::Result<Outcome, String> {
    let Outcome::Succeeded { text, json, outputs } = &outcome else { return Ok(outcome) };
    if step.for_each.is_some() {
        return Ok(outcome);
    }
    let mut ctx = Context::new(String::new(), PathBuf::new());
    let outputs = outputs.as_ref().and_then(|o| o.as_object()).cloned().unwrap_or_default();
    ctx.steps.insert(step.id.clone(), StepValue { text: text.clone(), json: json.clone(), outputs, ..StepValue::default() });
    for each in active.workflow.steps.iter().filter_map(|s| s.for_each.as_ref()) {
        let Ok(reference) = flow::single_ref(&each.from) else { continue };
        // Sem valor, quem decide é o laço: uma condição pode nem deixar ele rodar.
        if reference.step() != Some(step.id.as_str()) || ctx.value(&reference).is_err() {
            continue;
        }
        let list = loop_items(each, &ctx)?;
        flow::item_order(each, &list).map_err(|e| format!("a lista em `{}`: {e}", each.from))?;
    }
    Ok(outcome)
}

/// O fim da tarefa de um passo. `Err`: ela terminou bem, mas a resposta está fora do formato pedido.
fn outcome(step: &workflows::Step, agent: &workflows::AgentStep, task: &Task) -> std::result::Result<Outcome, String> {
    Ok(match task.status {
        status if status.succeeded() => read_output(step, agent, task.summary.clone().unwrap_or_default())?,
        TaskStatus::Cancelled => Outcome::Cancelled(WorkflowCause::TaskCancelled { task: short_id(task.id) }),
        _ => {
            let detail = task.summary.as_deref().unwrap_or_default().trim().chars().take(500).collect();
            Outcome::Because(WorkflowCause::TaskFailed { task: short_id(task.id), detail })
        }
    })
}

/// Os argumentos do passo `tool`: o texto com referências é montado; a referência sozinha entra com o tipo do valor;
/// número e booleano entram como estão.
fn tool_arguments(tool: &workflows::ToolStep, ctx: &Context) -> std::result::Result<serde_json::Map<String, serde_json::Value>, String> {
    let mut out = serde_json::Map::new();
    for (name, value) in &tool.inputs {
        let value = match value {
            serde_json::Value::String(text) => match flow::single_ref(text) {
                Ok(reference) => ctx.value(&reference).map_err(|e| format!("argumento `{name}`: {e}"))?,
                Err(_) => {
                    let template = workflows::Template::parse(text).map_err(|e| format!("argumento `{name}`: {}", e.message))?;
                    serde_json::Value::String(template.render_raw(ctx).map_err(|e| format!("argumento `{name}`: {e}"))?)
                }
            },
            other => other.clone(),
        };
        out.insert(name.clone(), value);
    }
    Ok(out)
}

/// O fim do passo `tool`: o texto e o JSON que a ferramenta devolveu, com as saídas declaradas lidas do JSON.
fn tool_outcome(step: &workflows::Step, result: ExternalResult) -> Outcome {
    let (text, json) = match result {
        ExternalResult::Failed(error) => return Outcome::Failed(error),
        ExternalResult::Tool { text, json } => (text, json),
        ExternalResult::Http(_) | ExternalResult::Command(_) => {
            return Outcome::Failed("o daemon devolveu a resposta de outro tipo de passo".into());
        }
    };
    let typed = if step.outputs.is_empty() {
        None
    } else {
        let decls: Vec<workflows::OutputDecl> =
            step.outputs.iter().map(|d| workflows::OutputDecl { from: Some(workflows::tool_output_path(d)), ..d.clone() }).collect();
        match flow::read_outputs(&decls, &text, json.as_ref()) {
            Ok(typed) => Some(serde_json::Value::Object(typed)),
            Err(e) => return Outcome::Failed(format!("saída inválida da ferramenta: {e}")),
        }
    };
    Outcome::Succeeded { text, json, outputs: typed }
}

/// A autonomia como o JSON a escreve (`read_only`, `edit`...).
fn autonomy_name(autonomy: Autonomy) -> String {
    serde_json::to_value(autonomy).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

fn short_id(id: Uuid) -> String {
    id.to_string()[..8].to_owned()
}

/// A tarefa falhou porque o daemon caiu com ela aberta (`Manager::build`).
pub(super) fn interrupted_by_restart(task: &Task) -> bool {
    task.status == TaskStatus::Failed && task.summary.as_deref() == Some(INTERRUPTED_SUMMARY)
}

impl Manager {
    /// A pasta dos workflows globais (`<dados>/workflows`).
    pub fn workflows_dir(&self) -> PathBuf {
        self.inner.workflows.dir.read().unwrap().clone()
    }

    pub fn set_workflows_dir(&self, dir: PathBuf) {
        *self.inner.workflows.dir.write().unwrap() = dir;
    }

    /// Liga quem roda os passos externos (o daemon).
    pub fn set_workflow_steps(&self, steps: Arc<dyn WorkflowSteps>) {
        *self.inner.workflows.steps.write().unwrap() = Some(steps);
    }

    fn workflow_steps(&self) -> Option<Arc<dyn WorkflowSteps>> {
        self.inner.workflows.steps.read().unwrap().clone()
    }

    /// O fim de um passo externo (veja o `//!`): grava, aplica o `on_error` e avança. Um fim que não serve mais (a
    /// execução acabou, o passo já terminou ou é de outra rodada) é ignorado.
    pub fn workflow_step_finished(&self, run: Uuid, step: &str, round: u32, result: ExternalResult) {
        let live = {
            let _claim = self.inner.claims.lock(run);
            self.external_finished_locked(run, step, round, result).unwrap_or_else(|e| {
                tracing::warn!(run = %run, step = %step, "não deu para gravar o fim do passo: {e}");
                Vec::new()
            })
        };
        self.cancel_step_tasks(&live);
    }

    fn external_finished_locked(&self, run_id: Uuid, key: &str, round: u32, result: ExternalResult) -> Result<Vec<Uuid>> {
        let run = self.workflow_run(run_id)?.run;
        if run.status.is_finished() {
            return Ok(Vec::new());
        }
        let Some(row) = self.rows(run_id)?.remove(key) else { return Ok(Vec::new()) };
        if row.status != WorkflowStepStatus::Running || row.round != round || row.task.is_some() || row.ask.is_some() {
            return Ok(Vec::new());
        }
        let active = match self.active(&run) {
            Ok(active) => active,
            Err(reason) => return self.finish_run_locked(run_id, WorkflowRunStatus::Failed, &reason),
        };
        let Some(step) = active.workflow.step(key) else { return Ok(Vec::new()) };
        if step.is_call() {
            return self.call_finished_locked(&active, run_id, step, row, result);
        }
        if step.tool().is_none() {
            return Ok(Vec::new());
        }
        let live = self.record_locked(&active, run_id, row, tool_outcome(step, result))?;
        if !live.is_empty() || self.workflow_run(run_id)?.run.status.is_finished() {
            return Ok(live);
        }
        self.advance_locked(&active, run_id)
    }

    /// Confere um pedido guardado para rodar depois (um agendamento, o gatilho de um bot): o workflow existe, não tem erro e as
    /// entradas servem. Devolve a autonomia que ele pede.
    pub(super) fn check_workflow_call(&self, name: &str, inputs: &BTreeMap<String, String>) -> Result<Autonomy> {
        let file = self.workflow_file(name)?;
        let (workflow, _) =
            workflows::load(&file.source).map_err(|ds| invalid(format!("o workflow {name} tem erros: {}", problems(&ds))))?;
        let inputs = inputs.clone().into_iter().collect();
        workflows::check_inputs(&workflow, &inputs).map_err(|ds| invalid(format!("entradas inválidas: {}", problems(&ds))))?;
        Ok(max_autonomy(&workflow))
    }

    /// Roda um workflow: confere a definição, as entradas e a autonomia, grava a execução e abre os primeiros passos.
    pub fn run_workflow(&self, request: WorkflowRequest) -> Result<WorkflowRun> {
        self.start_run(request, None)
    }

    /// Retoma uma execução que acabou sem sucesso (veja o `//!`): uma execução nova, pelas mesmas conferências e
    /// com as mesmas entradas, que reaproveita os passos concluídos cuja saída confere e roda a mesma definição.
    /// Recusa a execução que ainda roda ou que terminou bem.
    pub fn resume_workflow_run(&self, id: Uuid, origin: WorkflowOrigin) -> Result<WorkflowRun> {
        let previous = self.workflow_run(id)?;
        let status = previous.run.status;
        if !status.is_finished() {
            return Err(invalid(format!("a execução {id} ainda não terminou ({}); cancele antes de retomar", status.as_str())));
        }
        if status == WorkflowRunStatus::Succeeded && previous.run.error.is_none() {
            return Err(invalid(format!("a execução {id} terminou bem; não há o que retomar")));
        }
        let request = WorkflowRequest {
            project: previous.run.project,
            name: previous.run.workflow.clone(),
            inputs: previous.run.inputs.clone().into_iter().collect(),
            origin,
            attachments: self.copy_first_attachments(id)?,
            client_ref: None,
            // Uma execução nova roda o texto guardado na anterior.
            source: None,
            base: previous.run.base,
            conversation: previous.run.conversation_input.clone(),
        };
        // A retomada volta à worktree da conversa: a mesma vez de um comando.
        let _turn = request.base.map(|id| self.command_turn(id));
        if let Some(id) = request.base {
            self.check_no_command(id)?;
        }
        self.start_run(request, Some(&previous))
    }

    /// As conferências de [`Manager::run_workflow`], sem abrir nada. Devolve como a pessoa conhece o workflow.
    pub(super) fn check_run(&self, request: &WorkflowRequest) -> Result<String> {
        let checked = self.checked_run(request, None)?;
        self.run_base(request.base).map_err(ManagerError::Conflict)?;
        Ok(checked.workflow.title.filter(|t| !t.trim().is_empty()).unwrap_or(checked.file.name))
    }

    /// O workflow, as entradas e o acesso de um pedido, conferidos; com `previous`, os da retomada dela.
    fn checked_run(&self, request: &WorkflowRequest, previous: Option<&WorkflowRunDetail>) -> Result<Checked> {
        let ceiling = match request.origin {
            WorkflowOrigin::User | WorkflowOrigin::Schedule(_) => None,
            WorkflowOrigin::Task(task) => {
                if let Some(run) = self.workflow_of_task(task)? {
                    return Err(invalid(format!(
                        "uma tarefa de workflow não inicia outro workflow (esta faz parte da execução {run})"
                    )));
                }
                Some(self.get_task(task)?.spec.autonomy)
            }
            WorkflowOrigin::Terminal(ceiling) => Some(ceiling),
            WorkflowOrigin::Plugin(ceiling) | WorkflowOrigin::Bot(_, ceiling) | WorkflowOrigin::Assistant(_, ceiling) | WorkflowOrigin::Chat(_, ceiling) => {
                Some(ceiling)
            }
        };
        let project = self.project(request.project)?;
        // A retomada roda a definição da execução anterior; uma execução nova, a que está guardada agora.
        let file = match previous {
            Some(previous) => WorkflowFile { name: request.name.clone(), source: previous.run.source.clone() },
            None => match &request.source {
                Some(source) => WorkflowFile { name: request.name.clone(), source: source.clone() },
                None => self.workflow_file(&request.name)?,
            },
        };
        let (workflow, _) = workflows::load(&file.source)
            .map_err(|ds| invalid(format!("o workflow {} tem erros: {}", request.name, problems(&ds))))?;
        if let Some(d) = name_mismatch(&workflow, &request.name) {
            return Err(invalid(d.message));
        }
        let unavailable = self.unavailable(&workflow);
        if !unavailable.is_empty() {
            return Err(invalid(format!("o workflow {} não roda aqui: {}", request.name, problems(&unavailable))));
        }
        let inputs = workflows::check_inputs(&workflow, &request.inputs)
            .map_err(|ds| invalid(format!("entradas inválidas: {}", problems(&ds))))?;
        let wanted = max_autonomy(&workflow);
        if let Some(ceiling) = ceiling
            && wanted > ceiling
        {
            if matches!(request.origin, WorkflowOrigin::Plugin(_)) {
                return Err(invalid(format!(
                    "o workflow pede autonomia {}, acima da aprovada para o plugin ({})",
                    autonomy_name(wanted),
                    autonomy_name(ceiling)
                )));
            }
            if matches!(request.origin, WorkflowOrigin::Assistant(..)) {
                return Err(ManagerError::Conflict("o workflow passou a pedir mais acesso desde o pedido: peça de novo".into()));
            }
            if matches!(request.origin, WorkflowOrigin::Chat(..)) {
                return Err(invalid(format!(
                    "o comando pede autonomia {}, e esta conversa tem {}: mude o acesso da conversa para rodá-lo",
                    autonomy_name(wanted),
                    autonomy_name(ceiling)
                )));
            }
            if matches!(request.origin, WorkflowOrigin::Bot(..)) {
                return Err(invalid(format!(
                    "o workflow pede autonomia {}, acima da que o bot tem sozinho ({}): ela vem do agent, dos vínculos e do projeto dele",
                    autonomy_name(wanted),
                    autonomy_name(ceiling)
                )));
            }
            return Err(invalid(format!(
                "o workflow pede autonomia {}, acima da de quem pediu ({}); rode pelo app",
                autonomy_name(wanted),
                autonomy_name(ceiling)
            )));
        }
        Ok(Checked { file, workflow, inputs, project })
    }

    /// As conferências e o começo de uma execução; com `previous`, a retomada dela.
    fn start_run(&self, request: WorkflowRequest, previous: Option<&WorkflowRunDetail>) -> Result<WorkflowRun> {
        let id = request.client_ref.as_deref().map(run_id_of);
        if let Some(id) = id
            && let Some(run) = off_runtime(|| self.inner.store.workflow_run(id))?
        {
            return Ok(run);
        }
        let Checked { file, workflow, inputs, project } = self.checked_run(&request, previous)?;
        let mut run = WorkflowRun::new(&workflow.name, &file.source, project.id, inputs.into_iter().collect());
        run.resumed_from = previous.map(|p| p.run.id);
        run.origin = Some(request.origin.recorded());
        run.origin_id = request.origin.asker();
        run.base = request.base;
        run.conversation_input = request.conversation.clone();
        let base = self.run_base(run.base).map_err(ManagerError::Conflict)?;
        run.id = id.unwrap_or(run.id);
        run.title = workflow.title.clone();
        let workflow = workflow.with_machines(&run.inputs);
        let graph = Graph::build(&workflow);
        // O que ainda vem da conversa de um passo aproveitado passa a ser da linha nova: nada muda nas antigas no meio.
        let taken = previous.map(|p| self.inner.claims.lock(p.run.id));
        let previous = previous.map(|p| self.workflow_run(p.run.id)).transpose()?;
        // O trabalho que a junção da outra execução já recebeu está na worktree dela.
        let previous = previous.map(|p| WorkflowRunDetail { steps: p.steps.iter().map(|r| self.with_live_work(r)).collect(), ..p.clone() });
        let reused = previous.as_ref().map(|p| reusable(&workflow, &graph, p, |row| self.work_remains(row))).unwrap_or_default();
        self.check_machines(&workflow, &project, &run.inputs, |step| reused.contains_key(step))?;
        self.check_pending_attachments(&request.attachments)?;
        run.attachments = self.claim_pending_attachments(run.id, &request.attachments)?;
        let store = &self.inner.store;
        off_runtime(|| -> anyhow::Result<()> {
            store.save_workflow_run(&run)?;
            for step in &workflow.steps {
                let row = match reused.get(&step.id) {
                    Some(old) => {
                        store.hand_over_later(old)?;
                        WorkflowStepRun { run: run.id, resumed_from: Some(old.run), ..old.clone() }
                    }
                    None => WorkflowStepRun::pending(run.id, &step.id),
                };
                store.save_workflow_step(&row)?;
            }
            Ok(())
        })?;
        drop(taken);
        let deadline = run.deadline(workflow.limits.max_duration_secs);
        self.inner.workflows.active.lock().unwrap().insert(run.id, Arc::new(Active::new(workflow, graph, project, base)));
        if let Some(deadline) = deadline {
            self.arm_deadline(run.id, deadline);
        }
        tracing::info!(run = %run.id, workflow = %run.workflow, resumed_from = ?run.resumed_from, reused = reused.len(), "execução de workflow começou");
        self.advance(run.id);
        Ok(self.workflow_run(run.id)?.run)
    }

    /// A execução e os passos dela.
    pub fn workflow_run(&self, id: Uuid) -> Result<WorkflowRunDetail> {
        let store = &self.inner.store;
        let run = off_runtime(|| store.workflow_run(id))?
            .ok_or_else(|| ManagerError::WorkflowNotFound(format!("execução de workflow não encontrada: {id}")))?;
        let mut steps = off_runtime(|| store.workflow_steps(id))?;
        // O item de uma rodada que a pessoa mandou refazer não é mais do passo: a lista nova pode ter menos itens.
        let rounds: HashMap<String, u32> =
            steps.iter().filter(|r| split_key(&r.step).1.is_none()).map(|r| (r.step.clone(), r.round)).collect();
        steps.retain(|r| match split_key(&r.step) {
            (id, Some(_)) => rounds.get(id) == Some(&r.round),
            _ => true,
        });
        Ok(WorkflowRunDetail { run, steps, usage: Vec::new() })
    }

    /// [`Manager::workflow_run`] com o que cada passo gastou, para a tela.
    pub fn workflow_run_report(&self, id: Uuid) -> Result<WorkflowRunDetail> {
        let detail = self.workflow_run(id)?;
        let usage = off_runtime(|| self.inner.store.workflow_usage(id))?;
        Ok(WorkflowRunDetail { usage, ..detail })
    }

    /// As execuções do filtro, das mais recentes para as mais antigas.
    pub fn workflow_runs(&self, filter: &WorkflowRunFilter) -> Result<Vec<WorkflowRun>> {
        Ok(off_runtime(|| self.inner.store.workflow_runs(filter))?)
    }

    /// As execuções do filtro com o andamento dos passos de cada uma, sem o YAML nem o trecho da conversa (a lista do app).
    pub fn workflow_run_items(&self, filter: &WorkflowRunFilter) -> Result<Vec<workflows::WorkflowRunItem>> {
        let store = &self.inner.store;
        let runs = off_runtime(|| store.workflow_runs(filter))?;
        let ids: Vec<Uuid> = runs.iter().map(|r| r.id).collect();
        let mut progress = off_runtime(|| store.workflow_progress(&ids))?;
        Ok(runs
            .into_iter()
            .map(|mut run| {
                let progress = progress.remove(&run.id).unwrap_or_default();
                run.source.clear();
                workflows::WorkflowRunItem { run: run.without_conversation(), progress }
            })
            .collect())
    }

    /// Cancela a execução: os passos pendentes ficam `cancelled` e as tarefas vivas são canceladas.
    pub fn cancel_workflow_run(&self, id: Uuid) -> Result<WorkflowRun> {
        let live = {
            let _claim = self.inner.claims.lock(id);
            let run = self.workflow_run(id)?.run;
            if run.status.is_finished() {
                return Err(ManagerError::Conflict(format!("a execução já terminou ({})", run.status.as_str())));
            }
            self.finish_run_because(id, WorkflowRunStatus::Cancelled, WorkflowCause::CancelledByPerson)?
        };
        self.cancel_step_tasks(&live);
        Ok(self.workflow_run(id)?.run)
    }

    /// Espera a execução sair de `running` (terminar ou parar para uma pessoa), até `timeout` (no máximo
    /// [`MAX_WAIT_SECS`]).
    pub async fn wait_workflow_run(&self, id: Uuid, timeout: Duration) -> Result<(WorkflowWait, WorkflowRunDetail)> {
        let deadline = tokio::time::Instant::now() + timeout.min(Duration::from_secs(MAX_WAIT_SECS));
        loop {
            // Antes de ler: a gravação entre a leitura e a espera acorda do mesmo jeito.
            let changed = self.inner.workflows.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let detail = self.workflow_run(id)?;
            match detail.run.status {
                WorkflowRunStatus::Running => {}
                WorkflowRunStatus::WaitingHuman => return Ok((WorkflowWait::WaitingHuman, detail)),
                _ => return Ok((WorkflowWait::Finished, detail)),
            }
            if tokio::time::Instant::now() >= deadline {
                return Ok((WorkflowWait::StillRunning, detail));
            }
            tokio::select! {
                _ = &mut changed => {}
                _ = tokio::time::sleep_until(deadline) => {}
            }
        }
    }

    /// A execução de workflow de que a tarefa (ou quem a delegou) é passo.
    pub fn workflow_of_task(&self, task: Uuid) -> Result<Option<Uuid>> {
        let mut current = Some(task);
        for _ in 0..MAX_ANCESTORS {
            let Some(id) = current else { break };
            let Some(task) = off_runtime(|| self.inner.store.get_task(id))? else { break };
            if let Some(run) = task.meta.get(META_RUN) {
                return Ok(Some(run.parse().unwrap_or_default()));
            }
            current = task.parent_id;
        }
        Ok(None)
    }

    /// Na subida do daemon: as execuções `running` e `waiting_human` voltam a andar (veja o `//!`). Devolve quantas.
    pub fn reconcile_workflows(&self) -> usize {
        let mut runs = Vec::new();
        for status in [WorkflowRunStatus::Running, WorkflowRunStatus::WaitingHuman] {
            let filter = WorkflowRunFilter { status: Some(status), ..WorkflowRunFilter::default() };
            match off_runtime(|| self.inner.store.workflow_runs(&filter)) {
                Ok(found) => runs.extend(found),
                Err(e) => {
                    tracing::warn!("não deu para ler as execuções de workflow: {e:#}");
                    return 0;
                }
            }
        }
        for run in &runs {
            let live = {
                let _claim = self.inner.claims.lock(run.id);
                self.reconcile_locked(run.id).unwrap_or_else(|e| {
                    tracing::warn!(run = %run.id, "não deu para retomar a execução de workflow: {e}");
                    Vec::new()
                })
            };
            self.cancel_step_tasks(&live);
        }
        // A conversa de um passo acabado que andou, e a queda não deixou ver.
        for run in off_runtime(|| self.inner.store.runs_behind()).unwrap_or_default() {
            self.check_remote_run(run);
        }
        // Os passos de execuções acabadas que a outra máquina ainda não confirmou.
        if self.sweep_remote_steps() > 0 {
            self.arm_remote_sweep();
        }
        runs.len()
    }

    fn reconcile_locked(&self, id: Uuid) -> Result<Vec<Uuid>> {
        let run = self.workflow_run(id)?.run;
        let active = match self.active(&run) {
            Ok(active) => active,
            Err(reason) => return self.finish_run_locked(id, WorkflowRunStatus::Failed, &reason),
        };
        if run.status == WorkflowRunStatus::Running
            && let Some(deadline) = active.deadline(&run)
        {
            self.arm_deadline(id, deadline);
        }
        let store = &self.inner.store;
        for row in off_runtime(|| store.workflow_steps(id))? {
            // A confirmação aberta continua esperando a pessoa: nada a refazer.
            if row.status == WorkflowStepStatus::Running && row.ask.is_some() {
                continue;
            }
            if row.status == WorkflowStepStatus::Running && row.task.is_none() && active.workflow.step(&row.step).is_some_and(|s| s.is_call()) {
                let live = self.call_interrupted_locked(&active, id, row)?;
                if self.workflow_run(id)?.run.status.is_finished() {
                    return Ok(live);
                }
                continue;
            }
            // O passo externo que o reinício interrompeu: a chamada não é repetida às cegas.
            if row.status == WorkflowStepStatus::Running
                && row.task.is_none()
                && active.workflow.step(&row.step).is_some_and(|s| s.tool().is_some())
            {
                let why = "a chamada ao plugin foi interrompida pelo reinício do daemon; ela pode ter tido efeito, então não se repete sozinha".to_owned();
                let live = self.record_locked(&active, id, row, Outcome::Failed(why))?;
                if self.workflow_run(id)?.run.status.is_finished() {
                    return Ok(live);
                }
                continue;
            }
            if row.status == WorkflowStepStatus::Running
                && let Some(live) = self.reconcile_review_locked(&active, id, &row)?
            {
                if self.workflow_run(id)?.run.status.is_finished() {
                    return Ok(live);
                }
                continue;
            }
            if row.status == WorkflowStepStatus::Running && row.remote.is_some() {
                self.arm_step_timeout(&active, &row);
                let live = self.remote_step_locked(&active, id, row, false)?;
                if self.workflow_run(id)?.run.status.is_finished() {
                    return Ok(live);
                }
                continue;
            }
            // Esperava a próxima tentativa em outra máquina: a linha já não tem a anterior.
            if row.task.is_none() && working(&active.workflow, &row) {
                self.arm_retry(id, &row.step, row.attempt, 0);
                continue;
            }
            let (WorkflowStepStatus::Running, Some(task_id)) = (row.status, row.task) else { continue };
            let task = off_runtime(|| store.get_task(task_id))?;
            let live = match task {
                None => self.record_locked(&active, id, row, Outcome::Because(WorkflowCause::TaskDeleted))?,
                Some(task) if interrupted_by_restart(&task) => self.resume_step_task(&active, id, row, &task)?,
                // A tarefa é de uma tentativa anterior: o passo esperava a próxima, que a queda não deixou abrir.
                Some(task)
                    if row.attempt > 0
                        && task.status == TaskStatus::Failed
                        && task.client_ref.is_some()
                        && task.client_ref.as_deref() != Some(row_client_ref(id, &row).as_str()) =>
                {
                    self.arm_retry(id, &row.step, row.attempt, 0);
                    Vec::new()
                }
                Some(task) if task.status.is_settled() => self.task_settled_locked(&active, id, row, &task, false)?,
                Some(_) => Vec::new(),
            };
            if self.workflow_run(id)?.run.status.is_finished() {
                return Ok(live);
            }
        }
        self.question_answered(&active, id)?;
        self.advance_locked(&active, id)
    }

    /// Continua a tarefa de um passo que o reinício interrompeu: pela sessão, se houver, senão reenviada. A isolada volta
    /// pelo motor, que monta a worktree nova com o trabalho dos passos anteriores; o reenvio simples abriria uma sem ele.
    fn resume_step_task(&self, active: &Active, run: Uuid, mut row: WorkflowStepRun, task: &Task) -> Result<Vec<Uuid>> {
        if task.session_id.is_none() && task.worktree.is_some() {
            row.attempt += 1;
            row.worktrees.clear();
            self.save_step(&row)?;
            tracing::info!(run = %run, step = %row.step, "passo interrompido abre de novo");
            return self.retry_step_locked(run, &row.step, row.attempt);
        }
        let resumed = if task.session_id.is_some() {
            self.send_message(task.id, super::RESUME_MESSAGE.to_owned())
        } else {
            self.retry(task.id)
        };
        match resumed {
            Ok(task) => {
                row.task = Some(task.id);
                self.save_step(&row)?;
                tracing::info!(run = %run, step = %row.step, "passo interrompido continua");
                Ok(Vec::new())
            }
            Err(e) => self.record_locked(active, run, row, Outcome::Failed(format!("o reinício do daemon parou a tarefa do passo, e ela não continuou: {e}"))),
        }
    }

    /// O gancho do fim do turno (`Manager::settled`): se a tarefa é passo de workflow, grava o fim e avança.
    pub(super) fn workflow_task_settled(&self, task: &Task) {
        let Some(run) = task.meta.get(META_RUN).and_then(|r| r.parse::<Uuid>().ok()) else { return };
        let Some(step) = task.meta.get(META_STEP).cloned() else { return };
        let live = {
            let _claim = self.inner.claims.lock(run);
            self.step_task_settled(run, &step, task).unwrap_or_else(|e| {
                tracing::warn!(run = %run, step = %step, "não deu para avançar o workflow: {e}");
                Vec::new()
            })
        };
        self.cancel_step_tasks(&live);
    }

    fn step_task_settled(&self, run: Uuid, key: &str, task: &Task) -> Result<Vec<Uuid>> {
        let Some(row) = self.rows(run)?.remove(key) else { return Ok(Vec::new()) };
        let reviewer = row.review.as_ref().is_some_and(|r| r.task == Some(task.id));
        // Só a tarefa que o passo abriu: um reenvio dela (que copia a `meta`) ou uma `meta` plantada não conta.
        let ours = row.task == Some(task.id)
            || (row.task.is_none() && task.client_ref.as_deref() == Some(row_client_ref(run, &row).as_str()));
        if !(ours || reviewer) || row.status.is_finished() {
            return Ok(Vec::new());
        }
        let current = self.workflow_run(run)?.run;
        if current.status.is_finished() {
            // A execução já acabou (cancelada, falhou noutro passo): só fica o registro de como o passo terminou.
            let mut row = row;
            row.finished_at = Some(Utc::now());
            if ours {
                row.task = Some(task.id);
            }
            row.status = match task.status {
                // O trabalho que a revisão ainda não resolveu não terminou bem.
                _ if row.review.is_some() => WorkflowStepStatus::Cancelled,
                status if status.succeeded() => WorkflowStepStatus::Succeeded,
                TaskStatus::Failed => WorkflowStepStatus::Failed,
                _ => WorkflowStepStatus::Cancelled,
            };
            self.save_step(&row)?;
            return Ok(Vec::new());
        }
        let active = match self.active(&current) {
            Ok(active) => active,
            Err(reason) => return self.finish_run_locked(run, WorkflowRunStatus::Failed, &reason),
        };
        if reviewer {
            let live = self.review_settled_locked(&active, run, row, task)?;
            if !live.is_empty() || self.workflow_run(run)?.run.status.is_finished() {
                return Ok(live);
            }
            return self.advance_locked(&active, run);
        }
        self.task_settled_locked(&active, run, row, task, true)
    }

    /// A tarefa de um passo foi apagada: nenhum fim de turno virá, e o passo que a esperava falha agora. Sem trava na mão.
    pub(super) fn workflow_task_deleted(&self, task: &Task) {
        // Falhou: ou o passo já tem o fim gravado, ou espera a próxima tentativa, que abre outra tarefa.
        if task.status == TaskStatus::Failed {
            return;
        }
        let Some(run) = task.meta.get(META_RUN).and_then(|r| r.parse::<Uuid>().ok()) else { return };
        let Some(step) = task.meta.get(META_STEP) else { return };
        let live = {
            let _claim = self.inner.claims.lock(run);
            self.step_task_deleted(run, step, task.id).unwrap_or_else(|e| {
                tracing::warn!(run = %run, step = %step, "não deu para fechar o passo da tarefa apagada: {e}");
                Vec::new()
            })
        };
        self.cancel_step_tasks(&live);
    }

    fn step_task_deleted(&self, run: Uuid, key: &str, task: Uuid) -> Result<Vec<Uuid>> {
        let current = self.workflow_run(run)?.run;
        let Some(row) = self.rows(run)?.remove(key) else { return Ok(Vec::new()) };
        let reviewer = row.review.as_ref().is_some_and(|r| r.phase == workflows::ReviewPhase::Reviewing && r.task == Some(task));
        if current.status.is_finished() || row.status != WorkflowStepStatus::Running || (row.task != Some(task) && !reviewer) {
            return Ok(Vec::new());
        }
        let active = match self.active(&current) {
            Ok(active) => active,
            Err(reason) => return self.finish_run_locked(run, WorkflowRunStatus::Failed, &reason),
        };
        let live = if reviewer {
            self.reviewer_gone_locked(&active, run, row)?
        } else {
            self.record_locked(&active, run, row, Outcome::Because(WorkflowCause::TaskDeleted))?
        };
        if !live.is_empty() || self.workflow_run(run)?.run.status.is_finished() {
            return Ok(live);
        }
        self.question_answered(&active, run)?;
        self.advance_locked(&active, run)
    }

    /// Um passo terminou perguntando: o prazo para. A execução segue `running`, porque os outros ramos andam.
    /// `row` diz de quem é a pergunta, para a tela levar a ela.
    fn hold_deadline(&self, run: Uuid, row: &WorkflowStepRun) -> Result<()> {
        let now = Utc::now();
        // Juntas: quem lê no meio, ou uma queda, não vê a execução parada sem saber por quem, nem a pergunta com o prazo correndo.
        off_runtime(|| {
            self.inner.store.update_workflow_run_with(run, Some(row), |r| {
                if !r.status.is_finished() {
                    r.waiting_since.get_or_insert(now);
                }
            })
        })?;
        self.run_changed(run, None);
        Ok(())
    }

    /// Abriu mais um turno na tarefa de um passo: se era a resposta à pergunta dele, o prazo volta a correr.
    pub(super) fn workflow_turn_opened(&self, task: &Task) {
        let Some(run) = task.meta.get(META_RUN).and_then(|r| r.parse::<Uuid>().ok()).filter(|_| task.turns > 1) else { return };
        let _claim = self.inner.claims.lock(run);
        let resumed = self.workflow_run(run).and_then(|detail| match self.active(&detail.run) {
            Ok(active) => {
                for mut row in self.rows(run)?.into_values().filter(|row| row.question == Some(task.id)) {
                    row.question = None;
                    self.save_step(&row)?;
                }
                self.question_answered(&active, run)
            }
            Err(_) => Ok(()),
        });
        if let Err(e) = resumed {
            tracing::warn!(run = %run, "não deu para religar o prazo do workflow: {e}");
        }
    }

    /// O passo que perguntava recebeu a resposta ou acabou: o prazo volta a correr, se ninguém mais espera a pessoa.
    fn question_answered(&self, active: &Active, run: Uuid) -> Result<()> {
        let current = self.workflow_run(run)?.run;
        if current.status == WorkflowRunStatus::Running && current.waiting_since.is_some() {
            self.unpause_locked(active, run)?;
        }
        Ok(())
    }

    /// O fim da tarefa de um passo (ou de um item do laço), com a trava da execução na mão: tenta de novo pelo
    /// `retry`, ou grava o fim e, com `advance`, solta os próximos.
    fn task_settled_locked(&self, active: &Active, run: Uuid, mut row: WorkflowStepRun, task: &Task, advance: bool) -> Result<Vec<Uuid>> {
        // Terminou perguntando à pessoa (ADR 0053): o passo segue aberto até a resposta fechar outro turno.
        if task.asking && task.status.succeeded() {
            row.question = Some(task.id);
            self.hold_deadline(run, &row)?;
            return Ok(Vec::new());
        }
        self.question_answered(active, run)?;
        if row.remote.is_none() {
            row.task = Some(task.id);
        }
        let (id, _) = split_key(&row.step);
        let Some(step) = active.workflow.step(id) else {
            return self.record_locked(active, run, row, Outcome::Failed("o passo não existe no workflow".into()));
        };
        let Some(agent) = step.agent() else {
            return self.record_locked(active, run, row, Outcome::Failed("o passo não é de agent".into()));
        };
        let outcome = match outcome(step, agent, task).and_then(|outcome| check_list(active, step, outcome)) {
            Ok(outcome) => outcome,
            Err(problem) => {
                if self.ask_correction(&mut row, step, agent, task, &problem)? {
                    return Ok(Vec::new());
                }
                Outcome::Failed(match row.corrections {
                    0 => problem,
                    1 => format!("{problem}, mesmo depois de um pedido de correção"),
                    n => format!("{problem}, mesmo depois de {n} pedidos de correção"),
                })
            }
        };
        if let (Some(error), Some(retry)) = (outcome.failure(), &step.retry)
            && row.attempt < retry.max
            // Na correção pedida pela revisão, abrir de novo jogaria fora o trabalho que já existe.
            && row.review.is_none()
            && retry_cause(task).is_some_and(|cause| retry.covers(cause))
        {
            row.attempt += 1;
            row.corrections = 0;
            row.review = None;
            row.remote = None;
            row.worktrees.clear();
            let wait = retry.wait(row.attempt);
            row.error = Some(format!("tentativa {} falhou ({error}); a próxima abre em {wait}s", row.attempt));
            self.save_step(&row)?;
            self.arm_retry(run, &row.step, row.attempt, wait);
            return Ok(Vec::new());
        }
        let fixing = row.review.as_ref().is_some_and(|r| r.phase == workflows::ReviewPhase::Fixing);
        let live = match outcome {
            done @ Outcome::Succeeded { .. } if agent.review.is_some() => self.review_work_locked(active, run, step, row, task, done)?,
            outcome if fixing && outcome.failure().is_some() => {
                self.fix_failed_locked(active, run, step, row, &outcome.failure().unwrap_or_default())?
            }
            outcome => self.record_locked(active, run, row, outcome)?,
        };
        if !advance || !live.is_empty() || self.workflow_run(run)?.run.status.is_finished() {
            return Ok(live);
        }
        self.advance_locked(active, run)
    }

    /// Diz à tarefa o que a resposta tem de errado e a pede de novo, na mesma conversa: o passo segue aberto até o fim
    /// desse turno. `false`: acabaram os pedidos (`output.corrections`) ou a conversa não continua. O pedido é contado
    /// antes de sair: uma queda no meio gasta um, e nunca manda dois.
    fn ask_correction(
        &self,
        row: &mut WorkflowStepRun,
        step: &workflows::Step,
        agent: &workflows::AgentStep,
        task: &Task,
        problem: &str,
    ) -> Result<bool> {
        let max = agent.output.corrections();
        if row.corrections >= max {
            return Ok(false);
        }
        row.corrections += 1;
        row.error = Some(format!("{problem}; pedido de correção {} de {max}", row.corrections));
        self.save_step(row)?;
        let message = format!(
            "A sua resposta não serve para o próximo passo do workflow: {problem}. O trabalho que você já fez está valendo: não \
             o refaça, só responda de novo no formato pedido.\n\n{}",
            answer_format(step, agent).unwrap_or_default()
        );
        match self.tell_worker(row, message) {
            Ok(()) => {
                tracing::info!(run = %row.run, step = %row.step, correction = row.corrections, "resposta fora do formato pedida de novo");
                Ok(true)
            }
            // A pessoa mandou uma mensagem no mesmo instante: o fim desse turno é lido do mesmo jeito.
            Err(ManagerError::Busy(_)) if self.inner.running.lock().unwrap().contains_key(&task.id) => Ok(true),
            Err(e) => {
                tracing::warn!(run = %row.run, step = %row.step, "a correção não foi pedida: {e}");
                row.corrections -= 1;
                Ok(false)
            }
        }
    }

    /// Grava o fim de um passo (ou item) e aplica o `on_error` (no item, o `on_item_error` fica para o avanço).
    /// Devolve as tarefas a cancelar, se a execução acabou aqui.
    fn record_locked(&self, active: &Active, run: Uuid, mut row: WorkflowStepRun, outcome: Outcome) -> Result<Vec<Uuid>> {
        row.finished_at = Some(Utc::now());
        row.question = None;
        row.waiting = None;
        let (outcome, cause) = match outcome {
            Outcome::Because(cause) => (Outcome::Failed(cause.text()), Some(cause)),
            other => (other, None),
        };
        row.cause = cause;
        let (id, item) = split_key(&row.step);
        let on_error = active.workflow.step(id).map_or(OnError::Fail, |s| s.on_error);
        match outcome {
            Outcome::Succeeded { text, json, outputs } => {
                row.status = WorkflowStepStatus::Succeeded;
                row.error = None;
                row.set_output(&text, json);
                row.outputs = outputs;
                self.save_step(&row)?;
                Ok(Vec::new())
            }
            Outcome::Skipped(why) => {
                row.worktrees.clear();
                row.status = WorkflowStepStatus::Skipped;
                row.error = Some(why.text());
                row.cause = Some(why);
                self.save_step(&row)?;
                Ok(Vec::new())
            }
            Outcome::Cancelled(why) if item.is_some() => {
                row.status = WorkflowStepStatus::Failed;
                row.error = Some(why.text());
                row.cause = Some(why);
                self.save_step(&row)?;
                Ok(Vec::new())
            }
            Outcome::Because(_) => unreachable!("virou `Failed` acima"),
            Outcome::Failed(error) if item.is_some() => {
                row.status = WorkflowStepStatus::Failed;
                row.error = Some(error);
                self.save_step(&row)?;
                Ok(Vec::new())
            }
            Outcome::Cancelled(why) => {
                row.status = WorkflowStepStatus::Cancelled;
                row.error = Some(why.text());
                row.cause = Some(why);
                self.save_step(&row)?;
                self.finish_run_because(run, WorkflowRunStatus::Cancelled, WorkflowCause::StepCancelled { step: row.step })
            }
            Outcome::Failed(error) => {
                row.status = WorkflowStepStatus::Failed;
                row.error = Some(error.clone());
                if on_error == OnError::Default
                    && let Some(defaults) = active.workflow.step(id).and_then(|s| s.defaults.clone())
                {
                    let defaults = serde_json::Value::Object(defaults);
                    row.set_output(&defaults.to_string(), Some(defaults.clone()));
                    row.outputs = Some(defaults);
                }
                self.save_step(&row)?;
                match on_error {
                    OnError::Fail => {
                        self.finish_run_because(run, WorkflowRunStatus::Failed, WorkflowCause::StepFailed { step: row.step, detail: error })
                    }
                    OnError::Continue | OnError::Default => Ok(Vec::new()),
                }
            }
        }
    }

    /// Avança a execução (veja [`Manager::advance_locked`]) com a trava dela.
    fn advance(&self, run: Uuid) {
        let live = {
            let _claim = self.inner.claims.lock(run);
            let active = self.workflow_run(run).map_err(|e| e.to_string()).and_then(|d| self.active(&d.run));
            match active {
                Ok(active) => self.advance_locked(&active, run),
                Err(reason) => self.finish_run_locked(run, WorkflowRunStatus::Failed, &reason),
            }
            .unwrap_or_else(|e| {
                tracing::warn!(run = %run, "não deu para avançar o workflow: {e}");
                Vec::new()
            })
        };
        self.cancel_step_tasks(&live);
    }

    /// Resolve o que está pronto: pula (dependência que não terminou bem, `when` falso), roda o `reduce`, abre o laço
    /// e abre as tarefas até o `max_parallel` (e os itens até o `parallel` do laço); quando tudo acabou, encerra a
    /// execução. Devolve as tarefas a cancelar, se ela falhou aqui.
    fn advance_locked(&self, active: &Active, run_id: Uuid) -> Result<Vec<Uuid>> {
        let run = self.workflow_run(run_id)?.run;
        // Esperando uma pessoa, os outros ramos seguem; só o prazo fica parado.
        if run.status.is_finished() {
            return Ok(Vec::new());
        }
        if run.status == WorkflowRunStatus::Running && active.deadline(&run).is_some_and(|d| Utc::now() >= d) {
            return self.finish_run_because(run_id, WorkflowRunStatus::Failed, WorkflowCause::Deadline);
        }
        let w = &active.workflow;
        let parallel = w.limits.parallel();
        // Quem vai a outra máquina numa worktree própria sai antes: leva o trabalho de que parte sem o que um passo daqui, solto junto, ainda
        // vai escrever nele.
        let away = |i: usize| active.places[i] == Place::Own && w.steps[i].agent().is_some_and(workflows::AgentStep::writes_away);
        let (first, rest): (Vec<usize>, Vec<usize>) = (0..w.steps.len()).partition(|i| away(*i));
        // O que foi feito depois, na conversa de um passo acabado, entra antes de outro partir dele.
        for row in self.rows(run_id)?.into_values().filter(|row| row.remote.is_some()) {
            self.check_later_locked(row)?;
        }
        let mut to_cancel = Vec::new();
        'scan: loop {
            if self.workflow_run(run_id)?.run.status.is_finished() {
                return Ok(to_cancel);
            }
            let rows = self.rows(run_id)?;
            let status = |id: &str| rows.get(id).map_or(WorkflowStepStatus::Pending, |r| r.status);
            if w.steps.iter().all(|s| status(&s.id).is_finished()) {
                let failed = |s: &&workflows::Step| status(&s.id) == WorkflowStepStatus::Failed;
                let mut names: Vec<String> = w.steps.iter().filter(failed).map(|s| s.id.clone()).collect();
                let whole = names.is_empty();
                // Um item que falhou num laço com `on_item_error: continue` também se diz, e a retomada refaz só ele.
                for step in w.steps.iter().filter(|s| status(&s.id) == WorkflowStepStatus::Succeeded) {
                    let mut bad: Vec<(usize, &WorkflowStepRun)> = rows
                        .values()
                        .filter(|r| r.status == WorkflowStepStatus::Failed && rows.get(&step.id).is_some_and(|s| s.round == r.round))
                        .filter_map(|r| match split_key(&r.step) {
                            (id, Some(k)) if id == step.id => Some((k, r)),
                            _ => None,
                        })
                        .collect();
                    bad.sort_by_key(|(k, _)| *k);
                    names.extend(bad.into_iter().map(|(_, r)| r.label.clone().unwrap_or_else(|| r.step.clone())));
                }
                match names.is_empty() {
                    true => self.finish_run_locked(run_id, WorkflowRunStatus::Succeeded, "")?,
                    false => self.finish_run_because(run_id, WorkflowRunStatus::Succeeded, WorkflowCause::WithFailures { names })?,
                };
                if whole {
                    self.close_absorbed(active, &rows);
                }
                return Ok(to_cancel);
            }
            // As tarefas abertas e as chamadas (`http`, `command`) em andamento ocupam vaga do `max_parallel`.
            let running = rows
                .values()
                .filter(|r| r.ask.is_none() && working(w, r))
                .count();
            for &i in first.iter().chain(&rest) {
                let step = &w.steps[i];
                let Some(row) = rows.get(&step.id).cloned() else { continue };
                match row.status {
                    WorkflowStepStatus::Pending
                        if active.graph.deps(i).iter().all(|d| status(&w.steps[*d].id).is_finished()) =>
                    {
                        match self.ready_locked(active, &run, i, row, &rows, running < parallel)? {
                            Ready::Waiting => {}
                            Ready::Busy => self.arm_advance(run_id),
                            Ready::Done(live) => {
                                to_cancel.extend(live);
                                if self.workflow_run(run_id)?.run.status.is_finished() {
                                    return Ok(to_cancel);
                                }
                                continue 'scan;
                            }
                        }
                    }
                    WorkflowStepStatus::Running if step.for_each.is_some() && row.task.is_none() => {
                        match self.loop_locked(active, &run, i, row, &rows, running, parallel)? {
                            Ready::Waiting => {}
                            Ready::Busy => self.arm_advance(run_id),
                            Ready::Done(live) => {
                                to_cancel.extend(live);
                                if self.workflow_run(run_id)?.run.status.is_finished() {
                                    return Ok(to_cancel);
                                }
                                continue 'scan;
                            }
                        }
                    }
                    _ => {}
                }
            }
            return Ok(to_cancel);
        }
    }

    /// Um passo com as dependências acabadas. `slot`: ainda cabe uma tarefa no `max_parallel`.
    fn ready_locked(
        &self,
        active: &Active,
        run: &WorkflowRun,
        i: usize,
        mut row: WorkflowStepRun,
        rows: &HashMap<String, WorkflowStepRun>,
        slot: bool,
    ) -> Result<Ready> {
        let w = &active.workflow;
        let step = &w.steps[i];
        let when = match step.when.as_deref().map(Condition::parse).transpose() {
            Ok(when) => when,
            Err(e) => return self.done(active, run.id, row, Outcome::Failed(format!("condição inválida: {e}"))),
        };
        // Quem depende de um passo que falhou (sem `defaults`) ou foi pulado é pulado, salvo um `when` que fala dele.
        for d in active.graph.deps(i) {
            let dep = &w.steps[*d];
            let resolved = match rows.get(&dep.id).map(|r| r.status) {
                Some(WorkflowStepStatus::Succeeded) => true,
                Some(WorkflowStepStatus::Failed) => dep.on_error == OnError::Default && dep.defaults.is_some(),
                _ => false,
            };
            if !resolved && !when.as_ref().is_some_and(|c| c.mentions(&dep.id)) {
                return self.done(active, run.id, row, Outcome::Skipped(WorkflowCause::Dependency { step: dep.id.clone() }));
            }
        }
        let ctx = self.context(active, run, rows);
        if let Some(when) = &when {
            match when.eval(&ctx, &states(w, rows)) {
                Ok(true) => {}
                Ok(false) => return self.done(active, run.id, row, Outcome::Skipped(WorkflowCause::Condition)),
                Err(e) => return self.done(active, run.id, row, Outcome::Failed(format!("a condição `when` não pôde ser avaliada: {e}"))),
            }
        }
        row.started_at = Some(Utc::now());
        match &step.kind {
            StepKind::Confirm(confirm) => self.open_confirm_locked(active, run, confirm, row, &ctx),
            StepKind::Reduce(reduce) => {
                let outcome = run_reduce(step, reduce, ctx, &states(w, rows));
                self.done(active, run.id, row, outcome)
            }
            StepKind::Tool(tool) => {
                let arguments = match tool_arguments(tool, &ctx) {
                    Ok(arguments) => arguments,
                    Err(e) => return self.done(active, run.id, row, Outcome::Failed(format!("os argumentos não puderam ser montados: {e}"))),
                };
                let (Some(port), Some((plugin, name))) = (self.workflow_steps(), tool.target()) else {
                    let why = "o passo `tool` roda no daemon, e não há quem o execute aqui".to_owned();
                    return self.done(active, run.id, row, Outcome::Failed(why));
                };
                row.status = WorkflowStepStatus::Running;
                self.save_step(&row)?;
                let request = ExternalRequest::Tool {
                    plugin: plugin.to_owned(),
                    tool: name.to_owned(),
                    arguments,
                    project: active.project.id,
                    timeout_secs: tool.timeout(),
                };
                port.start(self, ExternalStep { run: run.id, step: step.id.clone(), round: row.round, request });
                tracing::info!(run = %run.id, step = %step.id, tool = %tool.tool, "passo de ferramenta começou");
                Ok(Ready::Done(Vec::new()))
            }
            StepKind::Agent(_) if step.for_each.is_some() => {
                // O laço abre: os itens viram linhas próprias (`passo[i]`), e o passo fica rodando sem tarefa.
                let each = step.for_each.as_ref().expect("conferido acima");
                let items = match loop_items(each, &ctx) {
                    Ok(items) => items,
                    Err(e) => return self.done(active, run.id, row, Outcome::Failed(e)),
                };
                if let Err(e) = flow::item_order(each, &items) {
                    return self.done(active, run.id, row, Outcome::Failed(format!("a lista do `for_each` não serve: {e}")));
                }
                if items.is_empty() {
                    let empty = serde_json::json!([]);
                    let outputs = Some(serde_json::json!({ "result": [] }));
                    return self.done(active, run.id, row, Outcome::Succeeded { text: "[]".into(), json: Some(empty), outputs });
                }
                row.status = WorkflowStepStatus::Running;
                self.save_step(&row)?;
                // Os itens são da rodada do passo (e levam o comentário de um Refazer); os de rodadas antigas ficam de fora.
                let mut ctx = ctx;
                let mut kept = self.kept_items(active, run, i, each, &items, &row, rows)?;
                for (k, value) in items.into_iter().enumerate() {
                    if let Some(done) = kept.remove(&k) {
                        self.save_step(&done)?;
                        continue;
                    }
                    ctx.item = Some((k, value));
                    let item = WorkflowStepRun {
                        round: row.round,
                        label: review::item_name(step, &ctx),
                        feedback: row.feedback.clone(),
                        ..WorkflowStepRun::pending(run.id, item_key(&step.id, k))
                    };
                    self.save_step(&item)?;
                }
                Ok(Ready::Done(Vec::new()))
            }
            StepKind::Agent(_) | StepKind::Http(_) | StepKind::Command(_) if !slot => Ok(Ready::Waiting),
            StepKind::Agent(_) => self.start_task_locked(active, run, step, row, ctx, &[]),
            StepKind::Http(_) | StepKind::Command(_) => self.start_call_locked(active, run, step, row, &ctx, rows),
        }
    }

    /// Numa retomada, os itens do laço que já terminaram bem na execução anterior, prontos para gravar nesta. Só com todas as
    /// dependências do passo aproveitadas, porque aí a lista e o pedido de cada item são os mesmos; o item que esperava outro só
    /// vale se o outro também vale.
    #[allow(clippy::too_many_arguments)]
    fn kept_items(
        &self,
        active: &Active,
        run: &WorkflowRun,
        i: usize,
        each: &workflows::ForEach,
        list: &[serde_json::Value],
        row: &WorkflowStepRun,
        rows: &HashMap<String, WorkflowStepRun>,
    ) -> Result<HashMap<usize, WorkflowStepRun>> {
        let steps = &active.workflow.steps;
        let same = |d: &usize| rows.get(&steps[*d].id).is_some_and(|r| r.resumed_from.is_some());
        let (Some(previous), true) = (run.resumed_from, row.round == 0 && active.graph.deps(i).iter().all(same)) else { return Ok(HashMap::new()) };
        // A execução nova vem sempre antes da que ela retoma.
        let _taken = self.inner.claims.lock(previous);
        let old = self.rows(previous)?;
        let Some(round) = old.get(&steps[i].id).map(|r| r.round) else { return Ok(HashMap::new()) };
        let order = flow::item_order(each, list).unwrap_or_default();
        let mut kept: HashMap<usize, WorkflowStepRun> = (0..list.len())
            .filter_map(|k| Some((k, self.with_live_work(old.get(&item_key(&steps[i].id, k))?))))
            .filter(|(_, r)| r.round == round && r.status == WorkflowStepStatus::Succeeded && r.output_intact() && self.work_remains(r))
            .map(|(k, r)| (k, WorkflowStepRun { run: run.id, round: 0, resumed_from: Some(previous), ..r }))
            .collect();
        loop {
            let orphan = kept.keys().copied().find(|k| order.get(*k).is_some_and(|needs| needs.iter().any(|n| !kept.contains_key(n))));
            let Some(k) = orphan else {
                for row in kept.values() {
                    let old = WorkflowStepRun { run: previous, ..row.clone() };
                    off_runtime(|| self.inner.store.hand_over_later(&old))?;
                }
                return Ok(kept);
            };
            kept.remove(&k);
        }
    }

    /// O laço de um passo rodando: abre os itens prontos até o `parallel` e, quando todos acabaram, junta o resultado.
    #[allow(clippy::too_many_arguments)]
    fn loop_locked(
        &self,
        active: &Active,
        run: &WorkflowRun,
        i: usize,
        mut row: WorkflowStepRun,
        rows: &HashMap<String, WorkflowStepRun>,
        running: usize,
        parallel: usize,
    ) -> Result<Ready> {
        let step = &active.workflow.steps[i];
        let each = step.for_each.as_ref().expect("passo com laço");
        let mut items: Vec<&WorkflowStepRun> =
            rows.values().filter(|r| r.round == row.round && matches!(split_key(&r.step), (id, Some(_)) if id == step.id)).collect();
        items.sort_by_key(|r| split_key(&r.step).1);
        let failed = items.iter().find(|r| matches!(r.status, WorkflowStepStatus::Failed | WorkflowStepStatus::Cancelled));
        if let (Some(bad), ItemError::Fail) = (failed, each.on_item_error) {
            // O item que falhou derruba o passo: os outros itens param.
            let name = bad.label.clone().unwrap_or_else(|| split_key(&bad.step).1.unwrap_or_default().to_string());
            let cause = WorkflowCause::ItemFailed { name, detail: bad.error.clone().unwrap_or_default() };
            let mut live = Vec::new();
            for item in &items {
                match item.status {
                    WorkflowStepStatus::Pending => {
                        let mut item = (*item).clone();
                        item.status = WorkflowStepStatus::Cancelled;
                        item.finished_at = Some(Utc::now());
                        self.save_step(&item)?;
                    }
                    WorkflowStepStatus::Running if item.remote.is_some() => live.extend(self.cancel_remote_locked(item)?),
                    WorkflowStepStatus::Running => {
                        let open = self.open_tasks(item);
                        if open.is_empty() {
                            let mut item = (*item).clone();
                            item.status = WorkflowStepStatus::Cancelled;
                            item.finished_at = Some(Utc::now());
                            item.ask = None;
                            self.save_step(&item)?;
                        } else {
                            live.extend(open);
                        }
                    }
                    _ => {}
                }
            }
            let mut ended = self.record_locked(active, run.id, row, Outcome::Because(cause))?;
            ended.extend(live);
            // O item que perguntava parou junto.
            self.question_answered(active, run.id)?;
            return Ok(Ready::Done(ended));
        }
        if items.iter().all(|r| r.status.is_finished()) {
            let results: Vec<Option<serde_json::Value>> = items
                .iter()
                .map(|r| (r.status == WorkflowStepStatus::Succeeded).then(|| item_result(r)))
                .collect();
            let list = flow::collect_items(results, each.on_item_error);
            // O trabalho isolado do laço é o dos itens que terminaram bem, na ordem da lista.
            row.worktrees.clear();
            for owner in items.iter().filter(|r| r.status == WorkflowStepStatus::Succeeded).flat_map(|r| &r.worktrees) {
                if !row.worktrees.contains(owner) {
                    row.worktrees.push(*owner);
                }
            }
            let outputs = Some(serde_json::json!({ "result": list.clone() }));
            return self.done(active, run.id, row, Outcome::Succeeded { text: list.to_string(), json: Some(list), outputs });
        }
        let busy = items.iter().filter(|r| r.status == WorkflowStepStatus::Running && r.ask.is_none()).count();
        if busy >= each.workers() || running >= parallel {
            return Ok(Ready::Waiting);
        }
        let mut ctx = self.context(active, run, rows);
        let order = loop_items(each, &ctx).and_then(|list| flow::item_order(each, &list).map(|order| (list, order)));
        let (list, order) = match order {
            Ok(order) => order,
            Err(e) => return self.done(active, run.id, row, Outcome::Failed(e)),
        };
        let state = |k: &usize| items.get(*k).map(|r| r.status);
        let needs = |r: &WorkflowStepRun| order.get(split_key(&r.step).1.unwrap_or_default()).cloned().unwrap_or_default();
        // Quem esperava um item que não terminou bem não roda: partiria de um trabalho que não existe.
        if let Some((item, bad)) = items.iter().filter(|r| r.status == WorkflowStepStatus::Pending).find_map(|r| {
            let ended = |k: &usize| state(k).is_some_and(|s| s.is_finished() && s != WorkflowStepStatus::Succeeded);
            needs(r).into_iter().find(ended).map(|bad| (r, bad))
        }) {
            ctx.item = list.get(bad).cloned().map(|value| (bad, value));
            let name = review::item_name(step, &ctx).unwrap_or_default();
            return self.done(active, run.id, (*item).clone(), Outcome::Because(WorkflowCause::Waited { name }));
        }
        let ready = |r: &&&WorkflowStepRun| r.status == WorkflowStepStatus::Pending && needs(r).iter().all(|k| state(k) == Some(WorkflowStepStatus::Succeeded));
        let Some(next) = items.iter().find(ready) else { return Ok(Ready::Waiting) };
        let k = split_key(&next.step).1.unwrap_or_default();
        let Some(value) = list.get(k).cloned() else {
            return self.done(active, run.id, row, Outcome::Failed("a lista do laço mudou no meio".into()));
        };
        ctx.item = Some((k, value));
        let mut item = (*next).clone();
        item.started_at = Some(Utc::now());
        // O trabalho isolado de quem ele esperou vai junto para a worktree dele.
        let from: Vec<Uuid> = needs(next).iter().filter_map(|k| items.get(*k)).flat_map(|r| r.worktrees.iter().copied()).collect();
        self.start_task_locked(active, run, step, item, ctx, &from)
    }

    /// Grava o fim de um passo resolvido sem tarefa (pulado, `reduce`, falha antes de abrir) como uma ação do avanço.
    fn done(&self, active: &Active, run: Uuid, row: WorkflowStepRun, outcome: Outcome) -> Result<Ready> {
        Ok(Ready::Done(self.record_locked(active, run, row, outcome)?))
    }

    /// Abre a tarefa de um passo `agent` (ou de um item do laço, com `ctx.item`), na tentativa `row.attempt` e na pasta que
    /// cabe a ele (`folders.rs`). [`Ready::Busy`]: nada abriu, e quem chamou olha de novo depois.
    fn start_task_locked(
        &self,
        active: &Active,
        run: &WorkflowRun,
        step: &workflows::Step,
        mut row: WorkflowStepRun,
        ctx: Context,
        from: &[Uuid],
    ) -> Result<Ready> {
        let agent = step.agent().expect("só um passo de agent abre tarefa");
        let i = active.workflow.step_index(&step.id).expect("o passo é do workflow");
        let rows = self.rows(run.id)?;
        let placed = self.step_folder(active, &rows, i, &row).and_then(|folder| self.with_work_of(folder, from));
        let folder = match placed.and_then(|folder| self.on_base(active, folder)) {
            Ok(folder) => folder,
            Err(e) => return self.done(active, run.id, row, Outcome::Failed(e)),
        };
        if agent.machine().is_some() {
            return self.start_remote_locked(active, run, step, row, ctx, &rows, folder);
        }
        let mut prompt = match workflows::interpolate(&agent.prompt, &ctx) {
            Ok(prompt) => prompt,
            Err(e) => return self.done(active, run.id, row, Outcome::Failed(format!("o prompt não pôde ser montado: {e}"))),
        };
        if let Some(feedback) = &row.feedback {
            prompt.push_str(&redo_note(feedback, row.previous.as_deref()));
        }
        prompt.push_str(&folder_note(active, &rows, i, &folder, row.round > 0));
        if !matches!(folder, Folder::Project) {
            prompt.push_str(&path_note(&active.project.path, &prompt));
        }
        if let Some(format) = answer_format(step, agent) {
            prompt.push_str("\n\n");
            prompt.push_str(&format);
        }
        let level = agent.level.as_ref().map(|level| {
            // Cru: é uma palavra para o daemon, não texto para um modelo.
            let template = workflows::interp::Template::parse(level).map_err(|e| e.message)?;
            template.render_raw(&ctx).map_err(|e| e.to_string())?.parse::<ModelLevel>()
        });
        let level = match level.transpose() {
            Ok(level) => level,
            Err(e) => return self.done(active, run.id, row, Outcome::Failed(e)),
        };
        let mut spec = match self.step_spec(active, step, agent, level, prompt) {
            Ok(spec) => spec,
            Err(e) => return self.done(active, run.id, row, Outcome::Failed(e.to_string())),
        };
        if !self.hold_folder(active, &mut row, &folder, false)? {
            return Ok(Ready::Busy);
        }
        let mut meta = BTreeMap::from([
            (META_RUN.to_owned(), run.id.to_string()),
            (META_STEP.to_owned(), row.step.clone()),
            (META_NAME.to_owned(), run.label().to_owned()),
        ]);
        let mut options = SubmitOptions { client_ref: Some(row_client_ref(run.id, &row)), ..SubmitOptions::default() };
        row.worktrees.clear();
        match folder {
            Folder::Project => {}
            Folder::Open { owner, dir, carry } => {
                meta.insert(META_WORKTREE.to_owned(), owner.to_string());
                spec.cwd = dir;
                row.worktrees.push(owner);
                if let Err(e) = self.carry_into(&carry, owner) {
                    return self.done(active, run.id, row, Outcome::Failed(e.to_string()));
                }
            }
            Folder::New { carry } => {
                if !carry.is_empty() {
                    meta.insert(META_WORKTREE.to_owned(), OWN_WORKTREE.to_owned());
                }
                spec.isolated = true;
                options.carry = carry;
            }
        }
        options.meta = meta;
        options.attachments = self.step_attachments(run, agent);
        let (task, created) = match self.submit_with(spec, options) {
            Ok(done) => done,
            Err(e) => return self.done(active, run.id, row, Outcome::Failed(format!("a tarefa não abriu: {e}"))),
        };
        if task.worktree.is_some() {
            row.worktrees.push(task.id);
        }
        row.status = WorkflowStepStatus::Running;
        row.task = Some(task.id);
        self.save_step(&row)?;
        if created {
            if let Err(e) = self.rename_task(task.id, Some(step_title(run, step, &row))) {
                tracing::warn!(task = %task.id, "não deu para dar nome à tarefa do passo: {e}");
            }
            return Ok(Ready::Done(Vec::new()));
        }
        // O `client_ref` já tinha tarefa (uma subida no meio do avanço): ela pode ter assentado sem gancho.
        if interrupted_by_restart(&task) {
            return Ok(Ready::Done(self.resume_step_task(active, run.id, row, &task)?));
        }
        if task.status.is_settled() {
            return Ok(Ready::Done(self.task_settled_locked(active, run.id, row, &task, false)?));
        }
        Ok(Ready::Done(Vec::new()))
    }

    /// Os anexos do pedido para a tarefa de um passo: cada uma ganha a própria cópia. Um que se perdeu não para a execução.
    fn step_attachments(&self, run: &WorkflowRun, agent: &workflows::AgentStep) -> Vec<String> {
        if run.attachments.is_empty() || agent.attachments == Some(false) {
            return Vec::new();
        }
        self.copy_first_attachments(run.id).unwrap_or_else(|e| {
            tracing::warn!(run = %run.id, "o passo abre sem os anexos do pedido: {e}");
            Vec::new()
        })
    }

    /// Abre a próxima tentativa de um passo (ou item) que falhou, se ele ainda a espera.
    fn retry_step(&self, run: Uuid, key: &str, attempt: u32) {
        let live = {
            let _claim = self.inner.claims.lock(run);
            self.retry_step_locked(run, key, attempt).unwrap_or_else(|e| {
                tracing::warn!(run = %run, step = %key, "não deu para tentar o passo de novo: {e}");
                Vec::new()
            })
        };
        self.cancel_step_tasks(&live);
    }

    fn retry_step_locked(&self, run_id: Uuid, key: &str, attempt: u32) -> Result<Vec<Uuid>> {
        let run = self.workflow_run(run_id)?.run;
        let Some(row) = self.rows(run_id)?.remove(key) else { return Ok(Vec::new()) };
        if run.status.is_finished() || row.status != WorkflowStepStatus::Running || row.attempt != attempt {
            return Ok(Vec::new());
        }
        let active = match self.active(&run) {
            Ok(active) => active,
            Err(reason) => return self.finish_run_locked(run_id, WorkflowRunStatus::Failed, &reason),
        };
        let (id, item) = split_key(key);
        let Some(step) = active.workflow.step(id) else { return Ok(Vec::new()) };
        if step.agent().is_none() {
            return Ok(Vec::new());
        }
        let rows = self.rows(run_id)?;
        let mut ctx = self.context(&active, &run, &rows);
        if let (Some(k), Some(each)) = (item, &step.for_each) {
            match loop_items(each, &ctx).map(|list| list.get(k).cloned()) {
                Ok(Some(value)) => ctx.item = Some((k, value)),
                _ => return self.record_locked(&active, run_id, row, Outcome::Failed("a lista do laço mudou no meio".into())),
            }
        }
        let from = self.item_sources(&active, &run, step, &row, &rows);
        match self.start_task_locked(&active, &run, step, row, ctx, &from)? {
            Ready::Done(live) => Ok(live),
            Ready::Waiting | Ready::Busy => {
                self.arm_retry(run_id, key, attempt, folders::BUSY_WAIT_SECS);
                Ok(Vec::new())
            }
        }
    }

    /// As worktrees dos itens que o item da linha `row` esperou.
    fn item_sources(&self, active: &Active, run: &WorkflowRun, step: &workflows::Step, row: &WorkflowStepRun, rows: &HashMap<String, WorkflowStepRun>) -> Vec<Uuid> {
        let (Some(k), Some(each)) = (split_key(&row.step).1, &step.for_each) else { return Vec::new() };
        let order = loop_items(each, &self.context(active, run, rows)).and_then(|list| flow::item_order(each, &list)).unwrap_or_default();
        let needs = order.get(k).cloned().unwrap_or_default();
        needs.iter().filter_map(|d| rows.get(&item_key(&step.id, *d))).flat_map(|r| r.worktrees.iter().copied()).collect()
    }

    /// O relógio da próxima tentativa (`retry`): dorme `wait` segundos e abre a tarefa. Sem runtime, nada. Guarda o
    /// `Manager` fraco: o relógio não segura o banco (que só tem um dono) depois do desligamento.
    fn arm_retry(&self, run: Uuid, key: &str, attempt: u32, wait: u64) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        let (mgr, key) = (std::sync::Arc::downgrade(&self.inner), key.to_owned());
        handle.spawn(async move {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let Some(inner) = mgr.upgrade() else { return };
            let mgr = Manager { inner };
            let _ = tokio::task::spawn_blocking(move || mgr.retry_step(run, &key, attempt)).await;
        });
    }

    /// A tarefa de um passo `agent` (veja o `//!`).
    fn step_spec(
        &self,
        active: &Active,
        step: &workflows::Step,
        agent: &workflows::AgentStep,
        level: Option<ModelLevel>,
        prompt: String,
    ) -> Result<TaskSpec> {
        let preset = match &agent.preset {
            Some(name) => Some(
                self.presets()?
                    .into_iter()
                    .find(|p| &p.name == name)
                    .ok_or_else(|| invalid(format!("o preset `{name}` do passo `{}` não existe", step.id)))?,
            ),
            None => None,
        };
        // O nível traz CLI, modelo e esforço; do preset ficam as instruções, a autonomia e o isolamento.
        let target = match level {
            Some(level) => {
                let target = self.model_levels()?.resolve(level, None, None, agent.effort.clone()).map_err(invalid)?;
                // O nível sem modelo escolheu o padrão da CLI: não desce para o do usuário.
                let settled = |text: Option<String>| Some(text.unwrap_or_default());
                crate::levels::LevelTarget { agent: target.agent, model: settled(target.model), effort: settled(target.effort) }
            }
            None => crate::levels::LevelTarget {
                agent: agent
                    .agent
                    .or(preset.as_ref().map(|p| p.agent))
                    .ok_or_else(|| invalid(format!("o passo `{}` não diz a CLI", step.id)))?,
                model: agent.model.clone(),
                effort: agent.effort.clone(),
            },
        };
        let ceiling = agent.permission.autonomy();
        // Nunca acima do teto do passo.
        let autonomy = preset.as_ref().map_or(ceiling, |p| p.autonomy).min(ceiling);
        // A pasta e o isolamento são de quem abre (`start_task_locked`).
        Ok(TaskSpec {
            model: target.model,
            effort: target.effort,
            preset_id: preset.as_ref().map(|p| p.id),
            timeout_secs: agent.timeout_secs.map(|s| s.clamp(1, MAX_TASK_TIMEOUT) as u32),
            skills: (!agent.skills.is_empty()).then(|| agent.skills.clone()),
            ..plain_spec(target.agent, prompt, active.project.path.clone(), autonomy)
        })
    }

    /// Os passos da execução, pela chave (`passo` ou `passo[i]`).
    fn rows(&self, run: Uuid) -> Result<HashMap<String, WorkflowStepRun>> {
        Ok(off_runtime(|| self.inner.store.workflow_steps(run))?.into_iter().map(|r| (r.step.clone(), r)).collect())
    }

    /// De onde a interpolação tira os valores: entradas e saídas dos passos acabados (os que falharam ficam com a
    /// falha e, com `defaults`, as saídas fixas).
    fn context(&self, active: &Active, run: &WorkflowRun, rows: &HashMap<String, WorkflowStepRun>) -> Context {
        let mut ctx = Context::new(run.id.to_string(), active.dir());
        ctx.worktree = active.worktree().cloned();
        ctx.inputs = run.inputs.clone().into_iter().collect();
        let bools = active.workflow.inputs.iter().filter(|i| i.kind == workflows::InputKind::Bool);
        ctx.bools = bools.map(|i| i.id.clone()).collect();
        for step in &active.workflow.steps {
            let Some(row) = rows.get(&step.id) else { continue };
            let failed = match row.status {
                WorkflowStepStatus::Succeeded => false,
                WorkflowStepStatus::Failed => true,
                _ => continue,
            };
            // De um passo que falhou, só valem as saídas dos `defaults`: as de um trabalho recusado na revisão ficam
            // gravadas na linha, para a tela, e não passam adiante.
            let kept = row.outputs.as_ref().filter(|_| !failed || step.on_error == OnError::Default);
            let outputs = kept.and_then(|o| o.as_object()).cloned().unwrap_or_default();
            let value = StepValue {
                text: row.output.clone().unwrap_or_default(),
                json: row.output_json.clone(),
                outputs,
                error: row.error.clone(),
                failed,
            };
            ctx.steps.insert(row.step.clone(), value);
        }
        ctx
    }

    /// Encerra a execução com `status`: os pendentes ficam `cancelled`. Devolve as tarefas vivas dos passos, que quem
    /// chamou cancela depois de soltar a trava.
    fn finish_run_locked(&self, run: Uuid, status: WorkflowRunStatus, error: &str) -> Result<Vec<Uuid>> {
        self.finish_run_with(run, status, error, None)
    }

    /// [`Manager::finish_run_locked`] com o motivo como dado, para a tela dizer no idioma dela.
    fn finish_run_because(&self, run: Uuid, status: WorkflowRunStatus, cause: WorkflowCause) -> Result<Vec<Uuid>> {
        self.finish_run_with(run, status, &cause.text(), Some(cause.clone()))
    }

    fn finish_run_with(&self, run: Uuid, status: WorkflowRunStatus, error: &str, cause: Option<WorkflowCause>) -> Result<Vec<Uuid>> {
        let store = &self.inner.store;
        let now = Utc::now();
        let updated = off_runtime(|| {
            store.update_workflow_run(run, |r| {
                if r.status.is_finished() {
                    return false;
                }
                r.status = status;
                r.finished_at = Some(now);
                let warning = r.error.take().filter(|text| text.starts_with("aviso: "));
                // Com um aviso junto, só o texto diz tudo.
                r.cause = cause.clone().filter(|_| warning.is_none());
                r.error = match (warning, error.is_empty()) {
                    (Some(warning), true) => Some(warning),
                    (Some(warning), false) => Some(format!("{warning}; {error}")),
                    (None, true) => None,
                    (None, false) => Some(error.to_owned()),
                };
                true
            })
        })?;
        let Some((mut finished, true)) = updated else { return Ok(Vec::new()) };
        let mut live = Vec::new();
        // Os passos externos (`tool`, `http`, `command`) da definição em memória: os que rodam param junto com a execução.
        let external: Vec<String> = self.inner.workflows.active.lock().unwrap().get(&run).map_or_else(Vec::new, |a| {
            a.workflow.steps.iter().filter(|s| s.runs_in_daemon()).map(|s| s.id.clone()).collect()
        });
        let mut external_stopped = false;
        for mut row in off_runtime(|| store.workflow_steps(run))? {
            match row.status {
                WorkflowStepStatus::Pending => {
                    row.status = WorkflowStepStatus::Cancelled;
                    row.finished_at = Some(now);
                    self.save_step(&row)?;
                }
                WorkflowStepStatus::Running if row.remote.is_some() => live.extend(self.cancel_remote_locked(&row)?),
                // A confirmação aberta: ninguém mais espera a resposta.
                WorkflowStepStatus::Running if row.ask.is_some() => {
                    row.status = WorkflowStepStatus::Cancelled;
                    row.finished_at = Some(now);
                    row.ask = None;
                    self.save_step(&row)?;
                }
                WorkflowStepStatus::Running if row.task.is_none() && external.contains(&row.step) => {
                    row.status = WorkflowStepStatus::Cancelled;
                    row.finished_at = Some(now);
                    row.error = Some(format!("a execução do workflow terminou ({}) antes do fim do passo", status.as_str()));
                    self.save_step(&row)?;
                    external_stopped = true;
                }
                WorkflowStepStatus::Running if row.task.is_none() => {
                    row.status = WorkflowStepStatus::Cancelled;
                    row.finished_at = Some(now);
                    self.save_step(&row)?;
                }
                WorkflowStepStatus::Running => {
                    // Se a tarefa já assentou (ex.: aguardando o relógio de `retry`), o gancho não volta a rodar.
                    let open = self.open_tasks(&row);
                    if open.is_empty() {
                        row.status = WorkflowStepStatus::Cancelled;
                        row.finished_at = Some(now);
                        self.save_step(&row)?;
                    } else {
                        live.extend(open);
                    }
                }
                _ => {}
            }
        }
        if external_stopped && let Some(port) = self.workflow_steps() {
            port.cancel(run);
        }
        self.inner.workflows.active.lock().unwrap().remove(&run);
        if let Some(noted) = self.note_unconfirmed(run)? {
            finished = noted;
        }
        let notice = WorkflowNotice::new(&finished, status, finished.error.as_deref().unwrap_or_default());
        self.run_changed(run, Some(WorkflowNotice { cause: finished.cause.clone(), ..notice }));
        tracing::info!(run = %run, status = status.as_str(), "execução de workflow terminou");
        Ok(live)
    }

    /// As tarefas de um passo que ainda não assentaram: a de quem faz e a de quem revisa.
    fn open_tasks(&self, row: &WorkflowStepRun) -> Vec<Uuid> {
        let store = &self.inner.store;
        let tasks = row.task.into_iter().chain(row.review.as_ref().and_then(|r| r.task));
        tasks.filter(|id| off_runtime(|| store.get_task(*id)).ok().flatten().is_some_and(|t| !t.status.is_settled())).collect()
    }

    /// Cancela as tarefas dos passos (sem trava na mão: o cancelamento chama o gancho). A que já parou fica como está.
    fn cancel_step_tasks(&self, tasks: &[Uuid]) {
        for id in tasks {
            match self.cancel_by(*id, crate::model::CancelledBy::Workflow) {
                Ok(()) | Err(ManagerError::NotRunning(_)) | Err(ManagerError::NotFound(_)) => {}
                Err(e) => tracing::warn!(task = %id, "não deu para cancelar a tarefa do passo: {e}"),
            }
        }
    }

    fn save_step(&self, row: &WorkflowStepRun) -> Result<()> {
        off_runtime(|| self.inner.store.save_workflow_step(row))?;
        self.run_changed(row.run, None);
        Ok(())
    }

    /// Avisa que a execução andou: a quem a espera ([`Manager::wait_workflow_run`]) e a quem ouve o barramento.
    fn run_changed(&self, run: Uuid, notice: Option<WorkflowNotice>) {
        self.inner.workflows.changed.notify_waiters();
        self.publish(BusMessage::WorkflowRunChanged { run, notice });
    }

    /// A definição da execução: a da memória ou, depois de um reinício, a que a própria execução guardou no começo.
    fn active(&self, run: &WorkflowRun) -> std::result::Result<Arc<Active>, String> {
        if let Some(active) = self.inner.workflows.active.lock().unwrap().get(&run.id) {
            return Ok(active.clone());
        }
        let project = self.project(run.project).map_err(|e| format!("o projeto da execução não existe mais: {e}"))?;
        let (workflow, _) = workflows::load(&run.source).map_err(|ds| format!("o workflow tem erros: {}", problems(&ds)))?;
        let workflow = workflow.with_machines(&run.inputs);
        let graph = Graph::build(&workflow);
        let active = Arc::new(Active::new(workflow, graph, project, self.run_base(run.base)?));
        self.inner.workflows.active.lock().unwrap().insert(run.id, active.clone());
        Ok(active)
    }

    /// O passo `confirm` pronto: a pergunta fica na linha do passo e a execução passa a esperar a pessoa.
    fn open_confirm_locked(
        &self,
        active: &Active,
        run: &WorkflowRun,
        confirm: &workflows::ConfirmStep,
        mut row: WorkflowStepRun,
        ctx: &Context,
    ) -> Result<Ready> {
        let message = match confirm_message(&confirm.message, ctx) {
            Ok(message) => message,
            Err(e) => return self.done(active, run.id, row, Outcome::Failed(format!("a mensagem não pôde ser montada: {e}"))),
        };
        row.status = WorkflowStepStatus::Running;
        row.ask = Some(WorkflowAsk { message: message.clone(), reason: None, reviews: confirm.reviews.clone() });
        self.wait_person(run, &row, &message, None)?;
        Ok(Ready::Done(Vec::new()))
    }

    /// Grava a pergunta na linha e põe a execução para esperar a pessoa.
    /// `about`: de que passo ou item é o trabalho revisado que espera.
    fn wait_person(&self, run: &WorkflowRun, row: &WorkflowStepRun, message: &str, about: Option<String>) -> Result<()> {
        let ask = row.ask.as_ref().and_then(|ask| ask.reason.clone());
        let notice = WorkflowNotice { about, ask, ..WorkflowNotice::new(run, WorkflowRunStatus::WaitingHuman, message) };
        self.save_step(row)?;
        let now = Utc::now();
        off_runtime(|| {
            self.inner.store.update_workflow_run(run.id, |r| {
                if !r.status.is_finished() {
                    r.pause(now);
                }
            })
        })?;
        self.run_changed(run.id, Some(notice));
        tracing::info!(run = %run.id, step = %row.step, "execução de workflow espera a pessoa");
        Ok(())
    }

    /// A resposta da pessoa à confirmação `step` da execução. Recusa a que não espera mais ninguém.
    pub fn answer_workflow(&self, run: Uuid, step: &str, answer: ConfirmAnswer) -> Result<WorkflowRunDetail> {
        let live = {
            let _claim = self.inner.claims.lock(run);
            self.confirm_answered_locked(run, step, answer)?
        };
        self.cancel_step_tasks(&live);
        self.workflow_run(run)
    }

    fn confirm_answered_locked(&self, run_id: Uuid, step: &str, answer: ConfirmAnswer) -> Result<Vec<Uuid>> {
        let detail = self.workflow_run(run_id)?;
        if detail.run.status.is_finished() {
            return Err(ManagerError::Conflict(format!("a execução já terminou ({})", detail.run.status.as_str())));
        }
        let mut row = detail
            .steps
            .iter()
            .find(|r| r.step == step && r.status == WorkflowStepStatus::Running && r.ask.is_some())
            .cloned()
            .ok_or_else(|| ManagerError::Conflict("esta confirmação já foi respondida".into()))?;
        if !matches!(answer, ConfirmAnswer::Reject(_)) {
            self.check_conversation_rests(&detail.run)?;
        }
        let active = match self.active(&detail.run) {
            Ok(active) => active,
            Err(reason) => return self.finish_run_locked(run_id, WorkflowRunStatus::Failed, &reason),
        };
        if row.review.is_some() {
            return self.review_answered_locked(&active, run_id, row, answer);
        }
        let Some(confirm) = active.workflow.step(step).and_then(|s| s.confirm()) else {
            return self.finish_run_locked(run_id, WorkflowRunStatus::Failed, "a confirmação não existe no workflow");
        };
        let now = Utc::now();
        let answer = match answer {
            ConfirmAnswer::ApproveEdited { comment, answer } => {
                self.edit_reviewed_locked(&active, run_id, confirm, &answer)?;
                ConfirmAnswer::Approve(comment)
            }
            other => other,
        };
        match answer {
            ConfirmAnswer::ApproveEdited { .. } => unreachable!("virou `Approve` acima"),
            ConfirmAnswer::Approve(comment) => {
                let text = comment.filter(|c| !c.trim().is_empty()).map_or_else(|| "Aprovado".to_owned(), |c| format!("Aprovado: {c}"));
                row.status = WorkflowStepStatus::Succeeded;
                row.ask = None;
                row.error = None;
                row.finished_at = Some(now);
                row.set_output(&text, None);
                self.save_step(&row)?;
            }
            ConfirmAnswer::Reject(comment) => {
                let comment = comment.filter(|c| !c.trim().is_empty());
                let why = WorkflowCause::Rejected { comment: comment.clone() };
                row.status = WorkflowStepStatus::Failed;
                row.ask = None;
                row.error = Some(why.text());
                row.cause = Some(why);
                row.finished_at = Some(now);
                self.save_step(&row)?;
                return match confirm.on_reject {
                    OnReject::Fail => self.finish_run_because(run_id, WorkflowRunStatus::Failed, WorkflowCause::StepRejected { step: step.to_owned(), comment }),
                };
            }
            ConfirmAnswer::Redo(comment) => self.redo_locked(&active, run_id, &row, confirm, comment)?,
        }
        self.unpause_locked(&active, run_id)?;
        self.advance_locked(&active, run_id)
    }

    /// A pessoa aprovou outra resposta no lugar da que o passo revisado deu. Ela passa pelas mesmas conferências da resposta do
    /// agent (schema, saídas e a lista de um laço) e só vale para quem ainda não rodou.
    fn edit_reviewed_locked(&self, active: &Active, run: Uuid, confirm: &workflows::ConfirmStep, answer: &serde_json::Value) -> Result<()> {
        let step = confirm.reviews.as_deref().and_then(|id| active.workflow.step(id));
        let agent = step.and_then(|s| s.agent().filter(|a| a.output.format == OutputFormat::Json && s.for_each.is_none()));
        let (Some(step), Some(agent)) = (step, agent) else {
            return Err(invalid("esta confirmação não revisa uma resposta em JSON: não há o que editar"));
        };
        let Some(mut row) = self.rows(run)?.remove(&step.id).filter(|row| row.status == WorkflowStepStatus::Succeeded) else {
            return Err(invalid(format!("o passo `{}` não tem resposta para editar", step.id)));
        };
        let text = serde_json::to_string_pretty(answer).map_err(anyhow::Error::from)?;
        let read = read_output(step, agent, text).and_then(|outcome| check_list(active, step, outcome)).map_err(invalid)?;
        let Outcome::Succeeded { text, json, outputs } = read else { return Err(invalid("a resposta editada não foi lida")) };
        if json == row.output_json {
            return Ok(());
        }
        row.set_output(&text, json);
        if row.truncated {
            return Err(invalid("a resposta editada é grande demais"));
        }
        row.outputs = outputs;
        row.edited = true;
        self.save_step(&row)
    }

    /// Refazer: o passo revisado (com o comentário) e os que já acabaram depois dele, a confirmação inclusive, voltam a
    /// `pending` na rodada seguinte. Um passo que depende do revisado e ainda roda segue com a saída antiga.
    fn redo_locked(&self, active: &Active, run: Uuid, row: &WorkflowStepRun, confirm: &workflows::ConfirmStep, comment: String) -> Result<()> {
        let w = &active.workflow;
        let reviewed = confirm.reviews.as_deref().and_then(|id| w.step_index(id));
        let (Some(r), Some(c)) = (reviewed, w.step_index(&row.step)) else {
            return Err(invalid("a confirmação não revisa nenhum passo: não há o que refazer"));
        };
        let rows = self.rows(run)?;
        // A tarefa nova parte do que está aqui, e a conversa antiga sai da linha.
        if let Some(why) = rows.get(&w.steps[r].id).map(|row| self.later_reason(row)).transpose()?.flatten() {
            return Err(ManagerError::Conflict(format!("{why}: espere chegar para mandar refazer")));
        }
        for (j, step) in w.steps.iter().enumerate() {
            if j != r && !active.graph.depends_on(j, r) {
                continue;
            }
            let Some(mut again) = rows.get(&step.id).cloned() else { continue };
            if j != c && !again.status.is_finished() {
                continue;
            }
            again.reset_for_round((j == r).then(|| comment.clone()));
            // Só quem tem uma worktree própria continua nela; os itens de um laço nascem de novo.
            if step.for_each.is_some() || active.places[j] != Place::Own {
                again.worktrees.clear();
            }
            self.save_step(&again)?;
        }
        tracing::info!(run = %run, step = %w.steps[r].id, "a pessoa pediu para refazer o passo");
        Ok(())
    }

    /// Sem outra confirmação aberta, a execução volta a `running`. O relógio volta a correr, com o prazo novo armado, se
    /// nenhum passo terminou perguntando.
    fn unpause_locked(&self, active: &Active, run: Uuid) -> Result<()> {
        let rows = self.rows(run)?;
        let mut running = rows.values().filter(|r| r.status == WorkflowStepStatus::Running);
        if running.clone().any(|r| r.ask.is_some()) {
            return Ok(());
        }
        let asking = running.any(|r| r.question.is_some());
        let now = Utc::now();
        let updated = off_runtime(|| {
            self.inner.store.update_workflow_run(run, |r| {
                r.unpause(now);
                if asking {
                    r.waiting_since = Some(now);
                }
            })
        })?;
        self.run_changed(run, None);
        if let Some((run_now, ())) = updated
            && run_now.status == WorkflowRunStatus::Running
            && let Some(deadline) = active.deadline(&run_now)
        {
            self.arm_deadline(run, deadline);
        }
        Ok(())
    }

    /// O relógio do `max_duration`: dorme até o prazo e encerra a execução se ela ainda roda. Se o prazo andou (a
    /// execução parou esperando uma pessoa), dorme de novo até o novo; esperando, não faz nada (a resposta arma outro).
    /// Sem runtime (testes síncronos), o prazo só é conferido a cada avanço.
    fn arm_deadline(&self, run: Uuid, deadline: DateTime<Utc>) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        // Fraco, como em `arm_retry`.
        let mgr = std::sync::Arc::downgrade(&self.inner);
        let wait = (deadline - Utc::now()).to_std().unwrap_or_default();
        handle.spawn(async move {
            tokio::time::sleep(wait).await;
            let Some(inner) = mgr.upgrade() else { return };
            let mgr = Manager { inner };
            let _ = tokio::task::spawn_blocking(move || mgr.workflow_deadline(run)).await;
        });
    }

    fn workflow_deadline(&self, run: Uuid) {
        let live = {
            let _claim = self.inner.claims.lock(run);
            let Ok(detail) = self.workflow_run(run) else { return };
            if detail.run.status != WorkflowRunStatus::Running {
                return;
            }
            let Ok(active) = self.active(&detail.run) else { return };
            let Some(deadline) = active.deadline(&detail.run) else { return };
            if Utc::now() < deadline {
                self.arm_deadline(run, deadline);
                return;
            }
            self.finish_run_because(run, WorkflowRunStatus::Failed, WorkflowCause::Deadline)
                .unwrap_or_default()
        };
        self.cancel_step_tasks(&live);
    }
}

/// O formato da resposta final, como o prompt e o pedido de correção o dizem ao agent: o JSON, o schema e as saídas
/// declaradas. `None`: texto livre.
fn answer_format(step: &workflows::Step, agent: &workflows::AgentStep) -> Option<String> {
    let json = agent.output.format == OutputFormat::Json;
    let fields: Vec<String> = step
        .outputs
        .iter()
        .map(|decl| {
            let name = decl.from.as_deref().filter(|_| json).unwrap_or(&decl.name);
            format!("`{name}` ({})", type_label(decl, json))
        })
        .collect();
    if !json {
        // Texto serve de qualquer jeito; os outros tipos leem a resposta inteira.
        if step.outputs.iter().all(|decl| decl.kind == ValueType::Text) {
            return None;
        }
        return Some(format!(
            "Este é um passo de workflow, e a sua resposta final inteira vira a saída {}: termine só com ela, sem texto antes ou \
             depois.",
            fields.join(" e ")
        ));
    }
    let mut text = "Este é um passo de workflow com saída em JSON: termine com a resposta final só em JSON válido, sem \
                    texto antes ou depois."
        .to_owned();
    if let Some(schema) = &agent.output.schema {
        text.push_str(&format!("\nO JSON precisa cumprir este JSON Schema:\n{schema}"));
    }
    if !fields.is_empty() {
        text.push_str(&format!("\nO workflow lê estes campos dele: {}.", fields.join(", ")));
    }
    Some(text)
}

/// O tipo de uma saída, como o agent o lê.
fn type_label(decl: &workflows::OutputDecl, json: bool) -> String {
    let label = match (decl.kind, decl.of.unwrap_or(ValueType::Text)) {
        (ValueType::Text, _) => "texto",
        (ValueType::Number, _) => "número",
        (ValueType::Bool, _) => "`true` ou `false`",
        (ValueType::Json, _) => "JSON",
        (ValueType::List, ValueType::Text) => "lista de textos",
        (ValueType::List, ValueType::Number) => "lista de números",
        (ValueType::List, _) => "lista",
    };
    if decl.kind == ValueType::List && !json { format!("{label}, um por linha") } else { label.to_owned() }
}

#[cfg(test)]
mod tests;
