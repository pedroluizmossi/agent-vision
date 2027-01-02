//! As execuções de um workflow e de cada passo, como ficam no banco (`store/workflows.rs`) e chegam ao app.
//!
//! A saída de um passo é guardada com teto ([`MAX_STEP_OUTPUT_BYTES`]): o texto é cortado numa fronteira de
//! caractere e o JSON que passa do teto não é guardado (`truncated` diz que houve corte). O hash da saída é o do
//! que ficou guardado, então quem retoma confere a saída pelo próprio banco ([`WorkflowStepRun::output_intact`]).
//!
//! - **Confirmação** (passo `confirm`): a linha guarda a pergunta aberta (`ask`); enquanto alguma está aberta, a
//!   execução fica `waiting_human`, e o tempo parado (`waited_secs`, `waiting_since`) não conta no `max_duration`.
//! - **Refazer**: o passo revisado e os que dependem dele voltam a `pending` com `round` mais um (o `client_ref` da
//!   tarefa nova muda com ele); o revisado leva o comentário da pessoa em `feedback` e a resposta recusada em `previous`.
//! - **Correção**: a resposta fora do formato é pedida de novo à mesma tarefa, e o passo segue `running` (`corrections`).
//! - **Retomada**: a execução nova guarda de qual veio (`resumed_from`), e o passo reaproveitado também.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Teto da saída guardada de um passo, no texto e no JSON (cada um).
pub const MAX_STEP_OUTPUT_BYTES: usize = 256 * 1024;

/// O hash (SHA-256, em hexadecimal) de um texto: o do YAML de uma execução, o da saída de um passo.
pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Uma execução de workflow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowRun {
    pub id: Uuid,
    /// O `name` do workflow.
    pub workflow: String,
    /// O `title` do workflow no começo da execução.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// SHA-256 do YAML que rodou.
    pub hash: String,
    /// O YAML que rodou, copiado no começo (como a tarefa copia o preset, ADR 0006): editar o workflow nunca muda uma
    /// execução que já existe. Fica de fora da lista de execuções.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// O projeto em cuja pasta a execução roda.
    pub project: Uuid,
    /// As entradas, já com os padrões.
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    pub status: WorkflowRunStatus,
    pub started_at: DateTime<Utc>,
    #[serde(default)]
    pub finished_at: Option<DateTime<Utc>>,
    /// Por que falhou, foi cancelada ou parou.
    #[serde(default)]
    pub error: Option<String>,
    /// O mesmo motivo como dado, quando a tela sabe dizê-lo no idioma dela.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cause: Option<WorkflowCause>,
    /// Segundos em que a execução ficou parada esperando uma pessoa (não contam no `max_duration`).
    #[serde(default)]
    pub waited_secs: u32,
    /// Desde quando espera uma pessoa (`waiting_human`).
    #[serde(default)]
    pub waiting_since: Option<DateTime<Utc>>,
    /// A execução que esta retoma.
    #[serde(default)]
    pub resumed_from: Option<Uuid>,
    /// Quem pediu a execução; `None` nas gravadas antes deste campo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<WorkflowRunOrigin>,
    /// O agendamento ou o bot que pediu, nas origens `schedule` e `bot`; na `user`, a conversa de onde a pessoa pediu: a do
    /// assistente ou a de um comando (ADR 0125).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin_id: Option<Uuid>,
    /// A tarefa em cuja worktree a execução trabalha, no lugar da pasta do projeto: a conversa isolada que a pediu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub base: Option<Uuid>,
    /// A entrada que leva o fim da conversa de onde o comando veio. Só quem lê a conversa a vê ([`WorkflowRun::without_conversation`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub conversation_input: Option<String>,
    /// Os arquivos do pedido, na pasta de anexos da execução. Vão com o pedido de cada passo de agent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::model::Attachment>>")]
    pub attachments: Vec<crate::model::Attachment>,
}

/// Quem pediu uma execução, para a lista e o histórico mostrarem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRunOrigin {
    /// A pessoa, pelo app ou por um token dela.
    User,
    /// Uma tarefa, pelo MCP.
    Task,
    /// Uma sessão do terminal ou um plugin.
    Terminal,
    /// Um plugin, pela API, com o teto de autonomia dele.
    Plugin,
    /// Um agendamento, na hora marcada ou pelo "Rodar agora".
    Schedule,
    /// O gatilho de um bot, com o teto de autonomia dele.
    Bot,
}

impl WorkflowRun {
    /// A execução sem o trecho da conversa: quem lê workflows não passa a ler conversas.
    pub fn without_conversation(mut self) -> Self {
        if let Some(input) = &self.conversation_input {
            self.inputs.remove(input);
        }
        self
    }

    /// Uma execução nova, `running`, do YAML `source`.
    pub fn new(workflow: impl Into<String>, source: &str, project: Uuid, inputs: BTreeMap<String, String>) -> Self {
        WorkflowRun {
            id: Uuid::new_v4(),
            workflow: workflow.into(),
            title: None,
            hash: sha256_hex(source),
            source: source.to_owned(),
            project,
            inputs,
            status: WorkflowRunStatus::Running,
            started_at: Utc::now(),
            finished_at: None,
            error: None,
            cause: None,
            waited_secs: 0,
            waiting_since: None,
            resumed_from: None,
            origin: None,
            origin_id: None,
            base: None,
            conversation_input: None,
            attachments: Vec::new(),
        }
    }

    /// Como a pessoa conhece o workflow: o título, ou o nome sem ele.
    pub fn label(&self) -> &str {
        self.title.as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&self.workflow)
    }

    /// Para o relógio do prazo: a execução passa a esperar uma pessoa.
    pub fn pause(&mut self, now: DateTime<Utc>) {
        self.status = WorkflowRunStatus::WaitingHuman;
        self.waiting_since.get_or_insert(now);
    }

    /// Solta o relógio do prazo: o tempo parado (arredondado para cima, em segundos) vai para `waited_secs` e a
    /// execução volta a `running`.
    pub fn unpause(&mut self, now: DateTime<Utc>) {
        if let Some(since) = self.waiting_since.take() {
            let millis = (now - since).num_milliseconds().max(0) as u64;
            let secs = millis.div_ceil(1000).min(u64::from(u32::MAX)) as u32;
            self.waited_secs = self.waited_secs.saturating_add(secs);
        }
        if self.status == WorkflowRunStatus::WaitingHuman {
            self.status = WorkflowRunStatus::Running;
        }
    }

    /// O prazo da execução com `max_duration` segundos, sem o tempo parado esperando uma pessoa.
    pub fn deadline(&self, max_duration: Option<u64>) -> Option<DateTime<Utc>> {
        let max = max_duration?;
        Some(self.started_at + chrono::Duration::seconds(max as i64 + i64::from(self.waited_secs)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRunStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
    /// Esperando a resposta de uma pessoa (passo `confirm`); o prazo não corre.
    WaitingHuman,
}

impl WorkflowRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowRunStatus::Running => "running",
            WorkflowRunStatus::Succeeded => "succeeded",
            WorkflowRunStatus::Failed => "failed",
            WorkflowRunStatus::Cancelled => "cancelled",
            WorkflowRunStatus::WaitingHuman => "waiting_human",
        }
    }

    /// Se a execução acabou (não volta a rodar sozinha; retomar é uma execução nova).
    pub fn is_finished(self) -> bool {
        !matches!(self, WorkflowRunStatus::Running | WorkflowRunStatus::WaitingHuman)
    }
}

/// O que avisar à pessoa sobre uma execução: ela espera uma resposta ou acabou. Vai no barramento.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowNotice {
    /// Como a pessoa conhece o workflow ([`WorkflowRun::label`]).
    pub workflow: String,
    /// `waiting_human` (uma confirmação abriu) ou como a execução acabou.
    pub status: WorkflowRunStatus,
    /// O começo da pergunta, ou por que a execução falhou.
    pub detail: String,
    /// O passo ou item de que o aviso trata, e o motivo como dado, para a tela dizer no idioma dela.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub about: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ask: Option<AskReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cause: Option<WorkflowCause>,
}

impl WorkflowNotice {
    /// Caracteres do `detail`: é o corpo de uma notificação.
    const MAX_DETAIL: usize = 200;

    pub fn new(run: &WorkflowRun, status: WorkflowRunStatus, detail: &str) -> Self {
        WorkflowNotice { workflow: run.label().to_owned(), status, detail: detail.chars().take(Self::MAX_DETAIL).collect(), about: None, ask: None, cause: None }
    }
}

/// O andamento dos passos de uma execução, para a lista: os itens de um laço (`passo[i]`) contam pelo passo.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowProgress {
    /// Quantos passos a execução tem.
    pub total: u32,
    /// Os que terminaram bem ou foram pulados.
    pub done: u32,
    /// Os que falharam.
    pub failed: u32,
    /// Os passos rodando agora (também a confirmação que espera uma pessoa), na ordem do workflow.
    pub running: Vec<String>,
}

impl WorkflowProgress {
    /// Soma uma linha de `workflow_step_runs` (o item de um laço só conta pelo passo, uma vez).
    pub fn add(&mut self, step: &str, status: WorkflowStepStatus) {
        if let Some((id, _)) = step.split_once('[') {
            if status == WorkflowStepStatus::Running && !self.running.iter().any(|s| s == id) {
                self.running.push(id.to_owned());
            }
            return;
        }
        self.total += 1;
        match status {
            WorkflowStepStatus::Succeeded | WorkflowStepStatus::Skipped => self.done += 1,
            WorkflowStepStatus::Failed => self.failed += 1,
            WorkflowStepStatus::Running if !self.running.iter().any(|s| s == step) => self.running.push(step.to_owned()),
            _ => {}
        }
    }
}

/// Uma execução na lista (`GET /api/workflow-runs`), com o andamento dos passos.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowRunItem {
    #[serde(flatten)]
    pub run: WorkflowRun,
    pub progress: WorkflowProgress,
}

/// O que um passo gastou: a tarefa de quem fez, a de quem revisou, as novas tentativas e o que elas delegaram. Só do que
/// rodou nesta execução: o passo reaproveitado de outra não gasta de novo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowStepUsage {
    /// O passo ou item (`passo[i]`).
    pub step: String,
    pub cost_usd: Option<f64>,
    /// O gasto (ou parte dele) foi calculado pelos tokens.
    pub cost_estimated: bool,
    /// O que os turnos em planos por assinatura custariam pela API.
    pub api_equivalent_usd: Option<f64>,
    pub tokens: crate::model::TokenUsage,
}

/// Um workflow com as entradas dele, guardado por quem o roda sozinho (o gatilho de um bot).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowCall {
    /// O `name` do workflow na biblioteca.
    pub name: String,
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
}

/// Um passo dentro de uma execução. A chave é (`run`, `step`): gravar de novo o mesmo passo substitui.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowStepRun {
    pub run: Uuid,
    /// O `id` do passo no YAML.
    pub step: String,
    pub status: WorkflowStepStatus,
    /// A tarefa que executa o passo (passo `agent`).
    #[serde(default)]
    pub task: Option<Uuid>,
    /// As tarefas donas das worktrees em que o passo trabalha ou deixou trabalho: a dele, a de um passo anterior que ele
    /// continuou ou, num laço, as dos itens. Vazio na pasta do projeto. É nelas que a pessoa revisa e mescla.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktrees: Vec<Uuid>,
    /// A saída em texto, com teto.
    #[serde(default)]
    pub output: Option<String>,
    /// A saída lida como JSON (`output.format: json`), se coube no teto.
    #[serde(default)]
    #[ts(type = "unknown")]
    pub output_json: Option<serde_json::Value>,
    /// SHA-256 da saída guardada (texto e JSON).
    #[serde(default)]
    pub output_hash: Option<String>,
    /// A saída passou do teto e foi cortada.
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub finished_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub error: Option<String>,
    /// O motivo do `error` como dado, quando a tela sabe dizê-lo no idioma dela.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cause: Option<WorkflowCause>,
    /// Tentativas repetidas pelo `retry` até agora (0: a primeira).
    #[serde(default)]
    pub attempt: u32,
    /// Vezes que esta tentativa teve a resposta fora do formato pedida de novo, na mesma conversa.
    #[serde(default)]
    pub corrections: u32,
    /// As saídas tipadas (`outputs`), um objeto pelo nome; no laço e no `reduce`, também `result`.
    #[serde(default)]
    #[ts(type = "unknown")]
    pub outputs: Option<serde_json::Value>,
    /// Quantas vezes uma confirmação mandou refazer o passo (ou um anterior a ele); entra no `client_ref`.
    #[serde(default)]
    pub round: u32,
    /// O comentário da pessoa que pediu para refazer o passo (vazio: pediu sem comentário). Vai no prompt.
    #[serde(default)]
    pub feedback: Option<String>,
    /// A saída que a pessoa recusou ao pedir para refazer: vai no prompt com o comentário, porque a tarefa nova não a viu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    /// No passo `confirm`: a pergunta aberta para a pessoa. Vazio quando não espera ninguém.
    #[serde(default)]
    pub ask: Option<WorkflowAsk>,
    /// Como a pessoa conhece o item do laço (`item_id`, ou o próprio item se é um texto).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// A tarefa (de quem faz ou de quem revisa) que terminou perguntando à pessoa e espera a resposta na conversa dela.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<Uuid>,
    /// A revisão do trabalho, no passo com `review:`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<StepReview>,
    /// A pessoa mudou a resposta do agent antes de aprovar: a saída é a dela.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub edited: bool,
    /// A saída foi reaproveitada da execução retomada (o id dela).
    #[serde(default)]
    pub resumed_from: Option<Uuid>,
    /// O passo roda em outra máquina: `task` fica vazio, e a conversa é a de `remote.task`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub remote: Option<StepRemote>,
    /// Por que o passo, já pronto, ainda não abriu: a worktree de que ele precisa está em uso.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub waiting: Option<String>,
}

/// Em que pé está um passo que roda em outra máquina (ADR 0130).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum StepRemotePhase {
    /// O código de que ele parte ainda vai para a máquina.
    #[default]
    Sending,
    /// O pedido está com a máquina. O andamento é o da tarefa remota.
    Running,
    /// A tarefa acabou, e o código dela vem para cá.
    Receiving,
    Done,
}

/// A parte de outra máquina num passo ou num item do laço.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct StepRemote {
    pub machine: Uuid,
    /// Os nomes do começo do passo: continuam depois de a máquina ser removida.
    pub machine_name: String,
    /// O projeto na máquina.
    pub project: Uuid,
    pub project_name: String,
    #[serde(default)]
    pub phase: StepRemotePhase,
    /// A tarefa remota ([`crate::remote::RemoteTask`]), com o id daqui. Vazio até o código chegar lá.
    #[serde(default)]
    pub task: Option<Uuid>,
    /// O commit de que ela parte.
    pub base: String,
    /// O último commit dela que já está aqui.
    #[serde(default)]
    pub tip: Option<String>,
    /// Por que a fase não andou na última tentativa. Ela é repetida. Num passo cancelado, o que falta a máquina confirmar.
    #[serde(default)]
    pub waiting: Option<String>,
    /// O que a pessoa precisa saber do começo do passo: as mudanças sem commit do projeto não foram junto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub notice: Option<String>,
    /// Os turnos da tarefa remota que o passo já leu: a resposta a uma mensagem é sempre de um turno depois destes.
    #[serde(default)]
    #[ts(skip)]
    pub turns: u32,
    /// Mensagens que o motor já mandou a ela, para cada uma ter a própria referência.
    #[serde(default)]
    #[ts(skip)]
    pub messages: u32,
    /// A mensagem do motor cuja resposta o passo espera.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub message: Option<Uuid>,
    /// Desde quando o turno corre, para o `timeout` do passo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub since: Option<DateTime<Utc>>,
    /// O cancelamento foi pedido, e a máquina ainda não o confirmou.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub stopping: bool,
    /// Num passo que já acabou bem: o que a pessoa pediu depois, na conversa de lá, ainda vem para a worktree daqui.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub later: Option<StepLater>,
    /// A worktree daqui estava exatamente no commit entregue quando a revisão abriu.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub review_clean: bool,
    /// Como a pasta ficou no fim da revisão, se ela a encontrou limpa e deixou algo solto. Enquanto continuar assim, o solto é dela, e não da pessoa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub review_left: Option<String>,
}

/// O trabalho de um turno depois do fim do passo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct StepLater {
    /// Os turnos que a tarefa de lá tinha.
    pub turns: u32,
    /// O commit que já chegou ao repositório daqui, à espera da worktree.
    #[serde(default)]
    pub tip: Option<String>,
}

/// Em que pé está a revisão de um passo (`review:`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ReviewPhase {
    /// Outro agent confere.
    #[default]
    Reviewing,
    /// Quem fez corrige.
    Fixing,
    /// Espera a pessoa.
    Asking,
    Done,
}

/// A revisão do trabalho de um passo ou de um item do laço.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct StepReview {
    #[serde(default)]
    pub phase: ReviewPhase,
    /// A tarefa de quem revisa. Vazio quando só a pessoa revisa.
    #[serde(default)]
    pub task: Option<Uuid>,
    /// Correções já pedidas a quem fez.
    #[serde(default)]
    pub rounds: u32,
    /// A última ficha.
    #[serde(default)]
    pub form: Option<crate::review_form::ReviewForm>,
    /// A primeira conversa da revisão falhou, e esta é a segunda.
    #[serde(default)]
    pub reopened: bool,
    /// O que a pessoa mandou refazer, na ordem. Vale sobre o pedido original, e quem revisa precisa saber.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<String>>")]
    pub asked: Vec<String>,
}

/// Por que um passo ou uma execução acabou assim, nos casos do dia a dia. A tela o diz no idioma dela; [`WorkflowCause::text`] é o
/// texto do daemon. O erro de quem escreve o workflow (referência, schema, condição) continua só em texto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkflowCause {
    /// A tarefa do passo falhou; `detail` é o que a CLI disse.
    TaskFailed { task: String, detail: String },
    TaskCancelled { task: String },
    TaskDeleted,
    /// O item esperava outro, que não terminou bem.
    Waited { name: String },
    ItemFailed { name: String, detail: String },
    Rejected { comment: Option<String> },
    /// A revisão não se resolveu; `found` são os problemas dela, já em linhas.
    Review { reason: AskReason, found: String },
    /// Pulado: a dependência não terminou bem.
    Dependency { step: String },
    /// Pulado: o `when` deu falso.
    Condition,
    CancelledByPerson,
    Deadline,
    StepCancelled { step: String },
    StepFailed { step: String, detail: String },
    StepRejected { step: String, comment: Option<String> },
    /// Chegou ao fim com passos ou itens que falharam.
    WithFailures { names: Vec<String> },
}

fn rejected(comment: &Option<String>) -> String {
    comment.as_ref().map_or_else(|| "a pessoa rejeitou".to_owned(), |c| format!("a pessoa rejeitou: {c}"))
}

impl WorkflowCause {
    pub fn text(&self) -> String {
        match self {
            Self::TaskFailed { task, detail } => format!("a tarefa {task} do passo falhou: {}", if detail.is_empty() { "sem resumo" } else { detail }),
            Self::TaskCancelled { task } => format!("a tarefa {task} do passo foi cancelada"),
            Self::TaskDeleted => "a tarefa do passo foi apagada".into(),
            Self::Waited { name } => format!("esperava `{name}`, que não terminou bem"),
            Self::ItemFailed { name, detail } => format!("o item {name} falhou: {detail}"),
            Self::Rejected { comment } => rejected(comment),
            Self::Review { reason, found } => format!("{}{found}", reason.text()),
            Self::Dependency { step } => format!("a dependência `{step}` não terminou bem"),
            Self::Condition => "a condição `when` deu falso".into(),
            Self::CancelledByPerson => "cancelada pelo usuário".into(),
            Self::Deadline => "passou do prazo da execução (`limits.max_duration`)".into(),
            Self::StepCancelled { step } => format!("o passo `{step}` foi cancelado"),
            Self::StepFailed { step, detail } => format!("o passo `{step}` falhou: {detail}"),
            Self::StepRejected { step, comment } => format!("no passo `{step}`, {}", rejected(comment)),
            Self::WithFailures { names } => format!("concluída com falhas: {}", names.join(", ")),
        }
    }
}

/// Por que o trabalho revisado espera a pessoa. A tela o diz no idioma dela; [`AskReason::text`] é o texto do daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AskReason {
    /// Sem revisor: só a pessoa confere.
    Ready,
    Approved,
    Rejected { rounds: u32 },
    /// A revisão não abriu.
    NotOpened { detail: String },
    NotFinished,
    NoVerdict,
    /// A conversa da revisão foi apagada.
    Deleted,
    FixFailed { detail: String },
    /// A correção nem chegou a quem fez.
    FixNotSent { detail: String },
}

impl AskReason {
    pub fn text(&self) -> String {
        match self {
            Self::Ready => "O trabalho está pronto para você conferir.".into(),
            Self::Approved => "A revisão aprovou. Falta você conferir.".into(),
            Self::Rejected { rounds: 0 } => "A revisão apontou problemas.".into(),
            Self::Rejected { rounds: 1 } => "A revisão ainda aponta problemas depois de 1 correção.".into(),
            Self::Rejected { rounds } => format!("A revisão ainda aponta problemas depois de {rounds} correções."),
            Self::NotOpened { detail } => format!("A revisão não abriu: {detail}"),
            Self::NotFinished => "A revisão não terminou.".into(),
            Self::NoVerdict => "A revisão terminou sem dizer se aprova.".into(),
            Self::Deleted => "A conversa da revisão foi apagada.".into(),
            Self::FixFailed { detail } => format!("A correção pedida não terminou ({detail})."),
            Self::FixNotSent { detail } => format!("Não deu para pedir a correção: {detail}"),
        }
    }
}

/// A pergunta aberta de um passo `confirm` ou de um trabalho revisado que a pessoa decide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkflowAsk {
    /// A mensagem do passo, já com as referências trocadas. Pode trazer texto de um agent: é conteúdo não confiável.
    pub message: String,
    /// O motivo, no trabalho revisado; o passo `confirm` só tem a mensagem.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<AskReason>,
    /// O passo cuja saída a pessoa revisa, e que ela pode mandar refazer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviews: Option<String>,
}

impl WorkflowStepRun {
    /// Um passo ainda não começado.
    pub fn pending(run: Uuid, step: impl Into<String>) -> Self {
        WorkflowStepRun {
            run,
            step: step.into(),
            status: WorkflowStepStatus::Pending,
            task: None,
            worktrees: Vec::new(),
            output: None,
            output_json: None,
            output_hash: None,
            truncated: false,
            started_at: None,
            finished_at: None,
            error: None,
            cause: None,
            attempt: 0,
            corrections: 0,
            outputs: None,
            round: 0,
            feedback: None,
            previous: None,
            ask: None,
            label: None,
            question: None,
            review: None,
            edited: false,
            resumed_from: None,
            remote: None,
            waiting: None,
        }
    }

    /// O que um passo que ainda não acabou espera: a worktree que outro usa, a máquina em que roda ou os commits dela.
    pub fn waits_for(&self) -> Option<&str> {
        let remote = self.remote.as_ref().and_then(|remote| remote.waiting.as_deref());
        self.waiting.as_deref().or(remote).filter(|_| !self.status.is_finished())
    }

    /// Volta o passo a `pending` para rodar de novo na rodada seguinte, sem a tarefa antiga. O passo revisado
    /// (`feedback`) guarda a saída recusada em `previous`. As worktrees ficam: o passo refeito continua na que abriu.
    pub fn reset_for_round(&mut self, feedback: Option<String>) {
        let worktrees = std::mem::take(&mut self.worktrees);
        let previous = self.output.take().filter(|_| feedback.is_some());
        let next = WorkflowStepRun::pending(self.run, self.step.clone());
        *self = WorkflowStepRun { round: self.round + 1, feedback, previous, worktrees, ..next };
    }

    /// Se a saída guardada ainda bate com o hash gravado (a retomada só reaproveita o que confere).
    pub fn output_intact(&self) -> bool {
        match (&self.output, &self.output_hash) {
            (Some(output), Some(hash)) => &output_hash(output, self.output_json.as_ref()) == hash,
            _ => false,
        }
    }

    /// Guarda a saída com o teto e o hash do que ficou.
    pub fn set_output(&mut self, text: &str, json: Option<serde_json::Value>) {
        let mut cut = text.len();
        let mut truncated = false;
        if cut > MAX_STEP_OUTPUT_BYTES {
            cut = MAX_STEP_OUTPUT_BYTES;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            truncated = true;
        }
        let output = text[..cut].to_owned();
        let json = json.filter(|j| {
            let fits = j.to_string().len() <= MAX_STEP_OUTPUT_BYTES;
            truncated |= !fits;
            fits
        });
        self.output_hash = Some(output_hash(&output, json.as_ref()));
        self.output = Some(output);
        self.output_json = json;
        self.truncated = truncated;
    }
}

/// O hash da saída guardada. O tamanho do texto vai antes: texto «a» com JSON «b» não colide com texto «ab» sem JSON.
fn output_hash(output: &str, json: Option<&serde_json::Value>) -> String {
    let mut hasher = Sha256::new();
    hasher.update((output.len() as u64).to_le_bytes());
    hasher.update(output.as_bytes());
    if let Some(json) = json {
        hasher.update(json.to_string().as_bytes());
    }
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WorkflowStepStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    /// Não rodou: condição `when` falsa ou dependência que não terminou bem.
    Skipped,
    Cancelled,
}

impl WorkflowStepStatus {
    /// Se o passo acabou.
    pub fn is_finished(self) -> bool {
        !matches!(self, WorkflowStepStatus::Pending | WorkflowStepStatus::Running)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saida_grande_e_cortada_e_o_hash_e_do_que_ficou() {
        let mut step = WorkflowStepRun::pending(Uuid::new_v4(), "a");
        step.set_output("ok", Some(serde_json::json!({"x": 1})));
        assert!(!step.truncated);
        let hash = step.output_hash.clone().unwrap();

        let mut other = WorkflowStepRun::pending(Uuid::new_v4(), "b");
        other.set_output("ok", None);
        assert_ne!(other.output_hash.unwrap(), hash, "o JSON entra no hash");

        let big = "é".repeat(MAX_STEP_OUTPUT_BYTES);
        step.set_output(&big, Some(serde_json::Value::String(big.clone())));
        assert!(step.truncated);
        assert!(step.output.as_ref().unwrap().len() <= MAX_STEP_OUTPUT_BYTES);
        assert!(step.output_json.is_none(), "JSON acima do teto não é guardado");
        assert!(step.output_intact());
    }

    #[test]
    fn saida_mexida_nao_confere_e_a_nova_rodada_limpa_o_passo() {
        let mut step = WorkflowStepRun::pending(Uuid::new_v4(), "a");
        assert!(!step.output_intact(), "sem saída não há o que conferir");
        step.set_output("ok", None);
        step.task = Some(Uuid::new_v4());
        assert!(step.output_intact());
        step.output = Some("outra".into());
        assert!(!step.output_intact());
        step.reset_for_round(Some("mais curto".into()));
        assert_eq!((step.round, step.status, step.task, step.output.as_deref()), (1, WorkflowStepStatus::Pending, None, None));
        assert_eq!((step.feedback.as_deref(), step.previous.as_deref()), (Some("mais curto"), Some("outra")));
        // Quem só depende do revisado roda de novo sem levar a saída velha.
        step.set_output("terceira", None);
        step.reset_for_round(None);
        assert_eq!((step.round, step.feedback, step.previous), (2, None, None));
    }

    #[test]
    fn o_prazo_nao_conta_o_tempo_parado() {
        let mut run = WorkflowRun::new("w", "x", Uuid::new_v4(), BTreeMap::new());
        let start = run.started_at;
        assert_eq!(run.deadline(None), None);
        assert_eq!(run.deadline(Some(60)), Some(start + chrono::Duration::seconds(60)));
        run.pause(start);
        assert_eq!(run.status, WorkflowRunStatus::WaitingHuman);
        run.pause(start + chrono::Duration::seconds(5));
        run.unpause(start + chrono::Duration::seconds(30));
        assert_eq!((run.status, run.waited_secs, run.waiting_since), (WorkflowRunStatus::Running, 30, None));
        assert_eq!(run.deadline(Some(60)), Some(start + chrono::Duration::seconds(90)));
    }
}
