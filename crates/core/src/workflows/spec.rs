//! Os tipos de um workflow: `version` 2 ou 3, `name`, `title`, `description`, `inputs`, `limits`, os passos `agent`,
//! `confirm`, `reduce`, `http`, `command` e `tool` e o controle de fluxo comum a todo passo (`when`, `retry`,
//! `on_error` com `defaults`, `outputs` tipadas e `for_each`).
//!
//! **Nenhuma integração tem nome aqui.** O passo `tool` chama a ferramenta de um plugin pelo nome; `http`, `command` e
//! `tool` só são descritos: quem os executa é o daemon, pela porta [`crate::manager::WorkflowSteps`].
//!
//! Os valores já vêm com os padrões aplicados pelo parser (`permission` só leitura, `output.format` texto,
//! `on_reject` falha, `method` GET). Durações ficam em segundos e tamanhos em bytes. A posição de cada valor no
//! arquivo fica em [`Workflow::pos`], pelo caminho do campo (`steps[1].prompt`), para a validação e as telas
//! apontarem a linha.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::model::{AgentKind, Autonomy};

/// Versões do formato aceitas.
pub const VERSIONS: [u32; 2] = [2, 3];
/// Passos ao mesmo tempo quando `limits.max_parallel` não diz.
pub const DEFAULT_MAX_PARALLEL: usize = 2;
/// O maior `limits.max_parallel` aceito.
pub const MAX_PARALLEL: usize = 4;
/// O maior `max_items` de um `for_each`.
pub const MAX_FOR_EACH_ITEMS: u32 = 200;
/// O maior `retry.max`.
pub const MAX_RETRY_ATTEMPTS: u32 = 10;
/// O maior `retry.factor`.
pub const MAX_RETRY_FACTOR: f64 = 10.0;
/// A maior espera entre tentativas, em segundos (`retry.wait` e `retry.max_wait`).
pub const MAX_RETRY_WAIT_SECS: u64 = 600;
/// A soma das esperas de um passo, em segundos.
pub const MAX_RETRY_TOTAL_SECS: u64 = 1800;
/// Caracteres de uma condição (`when`, `where`).
pub const MAX_CONDITION_CHARS: usize = 500;
/// Saídas tipadas de um passo.
pub const MAX_OUTPUTS: usize = 32;
/// Prazo padrão e teto de um passo `http`, em segundos.
pub const HTTP_DEFAULT_TIMEOUT_SECS: u64 = 30;
pub const HTTP_MAX_TIMEOUT_SECS: u64 = 600;
/// Teto padrão e maior teto da resposta de um passo `http`, em bytes.
pub const HTTP_DEFAULT_MAX_RESPONSE: u64 = 4 * 1024 * 1024;
pub const HTTP_MAX_RESPONSE: u64 = 16 * 1024 * 1024;
/// Prazo padrão e teto de um passo `command`, em segundos.
pub const COMMAND_DEFAULT_TIMEOUT_SECS: u64 = 300;
pub const COMMAND_MAX_TIMEOUT_SECS: u64 = 1800;
/// Teto padrão e maior teto da saída (stdout e stderr, cada um) de um passo `command`, em bytes.
pub const COMMAND_DEFAULT_MAX_OUTPUT: u64 = 1024 * 1024;
pub const COMMAND_MAX_OUTPUT: u64 = 16 * 1024 * 1024;
/// Prazo padrão e teto de um passo `tool`, em segundos (o teto é o do `tools/call` do plugin).
pub const DEFAULT_TOOL_TIMEOUT_SECS: u64 = 60;
pub const MAX_TOOL_TIMEOUT_SECS: u64 = 120;
/// Argumentos de um passo `tool`.
pub const MAX_TOOL_INPUTS: usize = 50;
/// Pedidos de correção de uma resposta fora do formato: o padrão e o maior `output.corrections`.
pub const DEFAULT_CORRECTIONS: u32 = 2;
pub const MAX_CORRECTIONS: u32 = 5;

/// Posição no arquivo, a partir de 1. Linha 0 = desconhecida.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

impl Pos {
    pub const NONE: Pos = Pos { line: 0, col: 0 };
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Workflow {
    pub version: u32,
    /// Nome do arquivo, sem a extensão: minúsculas, dígitos e hífen.
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// O comando `/av:<nome>` que o roda de uma conversa.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<CommandSpec>,
    pub inputs: Vec<Input>,
    pub limits: Limits,
    pub steps: Vec<Step>,
    /// Onde está cada valor, pelo caminho do campo.
    #[serde(skip)]
    pub(crate) positions: HashMap<String, Pos>,
}

impl Workflow {
    /// A posição do campo `path` (`steps[1].prompt`); sem ela, a do campo mais próximo acima (`steps[1]`).
    pub fn pos(&self, path: &str) -> Pos {
        let mut path = path;
        loop {
            if let Some(pos) = self.positions.get(path) {
                return *pos;
            }
            match path.rfind(['.', '[']) {
                Some(cut) => path = &path[..cut],
                None => return Pos::NONE,
            }
        }
    }

    /// O índice do passo `id` (o primeiro, se houver repetido).
    pub fn step_index(&self, id: &str) -> Option<usize> {
        self.steps.iter().position(|s| s.id == id)
    }

    pub fn step(&self, id: &str) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }

    pub fn input(&self, id: &str) -> Option<&Input> {
        self.inputs.iter().find(|i| i.id == id)
    }

    /// O maior teto de autonomia que os passos pedem (agent, `http` e `command`).
    pub fn max_permission(&self) -> Permission {
        self.steps.iter().filter_map(Step::permission).max().unwrap_or_default()
    }
}

/// `command:`: o workflow também roda por um comando da conversa (ADR 0125).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "WorkflowCommand")]
pub struct CommandSpec {
    /// O nome depois de `/av:`.
    pub name: String,
    /// A entrada que recebe o que foi escrito depois do comando. Sem ela, o comando não aceita texto.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub input: Option<String>,
    /// A entrada que recebe o fim da conversa, já entre `<data>` e `</data>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub conversation: Option<String>,
}

/// Um campo do formulário de execução.
#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "WorkflowInput")]
pub struct Input {
    pub id: String,
    /// A pergunta mostrada no formulário.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub prompt: Option<String>,
    #[serde(rename = "type")]
    pub kind: InputKind,
    pub required: bool,
    /// Padrão como texto (`true`/`false` num `bool`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub default: Option<String>,
    /// As opções de um `choice`; vazio nos outros tipos.
    pub choices: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "WorkflowInputKind")]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    /// Uma linha de texto.
    #[default]
    String,
    /// Texto de várias linhas.
    Text,
    /// Um caminho de arquivo ou pasta.
    Path,
    /// Uma das `choices`.
    Choice,
    Bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Limits {
    /// Prazo da execução inteira, em segundos (o tempo esperando uma pessoa não conta).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_duration_secs: Option<u64>,
    /// Passos que rodam ao mesmo tempo, de 1 a [`MAX_PARALLEL`]; fora disso a validação recusa.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_parallel: Option<i64>,
}

impl Limits {
    /// Quantos passos rodam juntos: o escrito, dentro do intervalo, ou [`DEFAULT_MAX_PARALLEL`].
    pub fn parallel(&self) -> usize {
        match self.max_parallel {
            Some(n) => n.clamp(1, MAX_PARALLEL as i64) as usize,
            None => DEFAULT_MAX_PARALLEL,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    /// Identificador usado em `needs` e nas referências `{{ steps.<id>... }}`.
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// De quem o passo depende. `None` em todos os passos: cada um depende do anterior. Com `needs` em algum, o
    /// workflow é um grafo, e o passo sem `needs` não depende de ninguém.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs: Option<Vec<String>>,
    /// A condição para rodar, avaliada quando o passo fica pronto; falsa, o passo fica `skipped`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<Retry>,
    pub on_error: OnError,
    /// As saídas fixas de `on_error: default`, pelo nome.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defaults: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<OutputDecl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub for_each: Option<ForEach>,
    #[serde(flatten)]
    pub kind: StepKind,
}

impl Default for Step {
    fn default() -> Self {
        Step {
            id: String::new(),
            name: None,
            needs: None,
            when: None,
            retry: None,
            on_error: OnError::Fail,
            defaults: None,
            outputs: Vec::new(),
            for_each: None,
            kind: StepKind::Agent(Box::default()),
        }
    }
}

/// `retry: { max, wait, factor, max_wait, on }`: até `max` novas tentativas, com espera `wait * factor^(n-1)`,
/// limitada a `max_wait`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Retry {
    pub max: u32,
    pub wait_secs: u64,
    pub factor: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_wait_secs: Option<u64>,
    /// As causas que repetem; vazio = `transient` e `timeout`.
    pub on: Vec<RetryCause>,
}

impl Retry {
    /// A espera antes da tentativa `n` (a partir de 1), em segundos, sem variação aleatória.
    pub fn wait(&self, n: u32) -> u64 {
        let ceiling = self.max_wait_secs.unwrap_or(MAX_RETRY_WAIT_SECS).min(MAX_RETRY_WAIT_SECS) as f64;
        let wait = self.wait_secs as f64 * self.factor.max(1.0).powi(n.saturating_sub(1) as i32);
        if wait.is_finite() { wait.min(ceiling) as u64 } else { ceiling as u64 }
    }

    /// A soma das esperas das `max` tentativas.
    pub fn total(&self) -> u64 {
        (1..=self.max).map(|n| self.wait(n)).sum()
    }

    /// Se a causa repete.
    pub fn covers(&self, cause: RetryCause) -> bool {
        if self.on.is_empty() { true } else { self.on.contains(&cause) }
    }
}

/// O que faz um passo tentar de novo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RetryCause {
    /// Limite de uso, sobrecarga ou rede do provedor.
    Transient,
    /// O passo passou do `timeout`.
    Timeout,
}

/// O que a execução faz quando o passo falha.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OnError {
    /// A execução falha (o padrão).
    #[default]
    Fail,
    /// O passo fica `failed` e a execução segue; quem depende dele é pulado, salvo um `when` que fala dele.
    Continue,
    /// O passo fica `failed` e entrega as saídas fixas de `defaults`.
    Default,
}

/// Uma saída tipada (`outputs: { nome: { type, of, from, schema } }`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OutputDecl {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ValueType,
    /// O tipo dos itens de uma `list`; sem ele, texto.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<ValueType>,
    /// O caminho no JSON da resposta (passo com `format: json`); sem ele, o próprio nome.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<serde_json::Value>,
}

/// O tipo de um valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    Text,
    Number,
    Bool,
    Json,
    List,
}

impl ValueType {
    pub fn as_str(self) -> &'static str {
        match self {
            ValueType::Text => "text",
            ValueType::Number => "number",
            ValueType::Bool => "bool",
            ValueType::Json => "json",
            ValueType::List => "list",
        }
    }
}

/// O laço: o passo roda uma vez por item da lista `from`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ForEach {
    /// A referência à lista, como `{{ steps.x.outputs.y }}`.
    pub from: String,
    /// Obrigatório, até [`MAX_FOR_EACH_ITEMS`]; a lista maior falha antes de abrir qualquer tarefa.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_items: Option<i64>,
    /// Itens ao mesmo tempo (padrão 1, até [`MAX_PARALLEL`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel: Option<i64>,
    pub on_item_error: ItemError,
    /// O campo do item que dá o nome dele, único na lista.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// O campo do item com os nomes dos itens que precisam terminar bem antes ([`super::flow::item_order`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_needs: Option<String>,
}

/// Correções pedidas depois de uma revisão com problemas: o padrão e o maior `review.rounds`.
pub const DEFAULT_REVIEW_ROUNDS: u32 = 2;
pub const MAX_REVIEW_ROUNDS: u32 = 5;

/// A revisão do trabalho de um passo de agent, antes de ele acabar: outro agent confere na mesma pasta e responde com a ficha
/// ([`crate::review_form`]); os problemas voltam a quem fez, na mesma conversa, até `rounds` vezes.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ReviewSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// O que conferir, além do pedido original.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounds: Option<i64>,
    pub on_reject: ReviewReject,
    /// A pessoa também aprova, depois do agent (ou sozinha, sem agent nenhum).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub confirm: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
}

impl ReviewSpec {
    pub fn rounds(&self) -> u32 {
        self.rounds.map_or(DEFAULT_REVIEW_ROUNDS, |n| n.clamp(0, i64::from(MAX_REVIEW_ROUNDS)) as u32)
    }

    /// Um agent revisa; sem ele, só a pessoa.
    pub fn has_agent(&self) -> bool {
        self.level.is_some() || self.agent.is_some() || self.preset.is_some()
    }
}

/// O que acontece quando as correções acabam e a revisão ainda aponta problemas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewReject {
    /// A pessoa decide, com os problemas à vista (o padrão).
    #[default]
    Ask,
    /// O passo (ou o item) falha.
    Fail,
    /// O trabalho segue como está.
    Continue,
}

impl ForEach {
    pub fn workers(&self) -> usize {
        self.parallel.unwrap_or(1).clamp(1, MAX_PARALLEL as i64) as usize
    }
}

/// O que o laço faz quando um item falha.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemError {
    /// O passo falha (o padrão).
    #[default]
    Fail,
    /// O item vira `null` na lista e o passo segue.
    Continue,
    /// O item sai da lista e o passo segue.
    Drop,
}

impl Step {
    pub fn agent(&self) -> Option<&AgentStep> {
        match &self.kind {
            StepKind::Agent(a) => Some(a),
            _ => None,
        }
    }

    pub fn confirm(&self) -> Option<&ConfirmStep> {
        match &self.kind {
            StepKind::Confirm(c) => Some(c),
            _ => None,
        }
    }

    pub fn reduce(&self) -> Option<&ReduceStep> {
        match &self.kind {
            StepKind::Reduce(r) => Some(r),
            _ => None,
        }
    }

    pub fn http(&self) -> Option<&HttpStep> {
        match &self.kind {
            StepKind::Http(h) => Some(h),
            _ => None,
        }
    }

    pub fn tool(&self) -> Option<&ToolStep> {
        match &self.kind {
            StepKind::Tool(t) => Some(t),
            _ => None,
        }
    }

    pub fn command(&self) -> Option<&CommandStep> {
        match &self.kind {
            StepKind::Command(c) => Some(c),
            _ => None,
        }
    }

    /// Se o passo chama algo fora do motor sem tarefa (`http` ou `command`), pelo daemon.
    pub fn is_call(&self) -> bool {
        matches!(self.kind, StepKind::Http(_) | StepKind::Command(_))
    }

    /// O teto de autonomia que o passo declara (agent, http e command); confirmação, redutor e `tool` não têm.
    pub fn permission(&self) -> Option<Permission> {
        match &self.kind {
            StepKind::Agent(a) => Some(a.permission),
            StepKind::Http(h) => Some(h.permission),
            StepKind::Command(c) => Some(c.permission),
            StepKind::Confirm(_) | StepKind::Reduce(_) | StepKind::Tool(_) => None,
        }
    }

    /// Se o passo roda no daemon, fora de qualquer isolamento de tarefa (`http`, `command` e `tool`).
    pub fn runs_in_daemon(&self) -> bool {
        matches!(self.kind, StepKind::Http(_) | StepKind::Command(_) | StepKind::Tool(_))
    }

    /// Os efeitos declarados de um passo `http` ou `command`.
    pub fn effects(&self) -> Option<&Effects> {
        match &self.kind {
            StepKind::Http(h) => h.effects.as_ref(),
            StepKind::Command(c) => c.effects.as_ref(),
            _ => None,
        }
    }

    /// Se o passo tem saída que outro pode citar (todos menos a confirmação).
    pub fn has_output(&self) -> bool {
        !matches!(self.kind, StepKind::Confirm(_))
    }

    /// Os nomes que `steps.<id>.outputs.<nome>` alcança: os declarados; no redutor, também `result`; no `http`, `status`,
    /// `headers` e `body`; no `command`, `exit_code`, `stdout` e `stderr`. No laço, só `result`: as declaradas são de cada
    /// item, dentro da lista.
    pub fn output_names(&self) -> Vec<&str> {
        if self.for_each.is_some() {
            return vec!["result"];
        }
        let mut names: Vec<&str> = self.outputs.iter().map(|o| o.name.as_str()).collect();
        let builtin: &[&str] = match &self.kind {
            StepKind::Reduce(_) => &["result"],
            StepKind::Http(_) => &HTTP_OUTPUTS,
            StepKind::Command(_) => &COMMAND_OUTPUTS,
            _ => &[],
        };
        for name in builtin {
            if !names.contains(name) {
                names.push(name);
            }
        }
        names
    }
}

/// As saídas que todo passo `http` tem.
pub const HTTP_OUTPUTS: [&str; 3] = ["status", "headers", "body"];
/// As saídas que todo passo `command` tem.
pub const COMMAND_OUTPUTS: [&str; 3] = ["exit_code", "stdout", "stderr"];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StepKind {
    /// Uma tarefa numa CLI de agent.
    Agent(Box<AgentStep>),
    /// Uma pergunta à pessoa: aprovar, refazer ou rejeitar.
    Confirm(ConfirmStep),
    /// Junta saídas de outros passos sem modelo.
    Reduce(ReduceStep),
    /// Uma chamada HTTP, feita pelo daemon (o core não tem rede).
    Http(HttpStep),
    /// Um programa com argv literal, sem shell, aberto pelo daemon.
    Command(CommandStep),
    /// Chama uma ferramenta de um plugin (pelo daemon).
    Tool(ToolStep),
}

impl StepKind {
    /// Como o arquivo escreve o tipo (`type:`).
    pub fn as_str(&self) -> &'static str {
        match self {
            StepKind::Agent(_) => "agent",
            StepKind::Confirm(_) => "confirm",
            StepKind::Reduce(_) => "reduce",
            StepKind::Http(_) => "http",
            StepKind::Command(_) => "command",
            StepKind::Tool(_) => "tool",
        }
    }
}

/// O passo `type: http`.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct HttpStep {
    pub method: HttpMethod,
    /// A URL; esquema e host são literais (a validação confere), caminho e query aceitam referências.
    pub url: String,
    /// Os cabeçalhos, pelo nome; o valor aceita `{{ secrets.<nome> }}`, resolvido pelo cofre só no daemon.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<HttpBody>,
    /// Prazo da chamada inteira (padrão [`HTTP_DEFAULT_TIMEOUT_SECS`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    /// Teto da resposta em bytes (padrão [`HTTP_DEFAULT_MAX_RESPONSE`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_response: Option<u64>,
    /// Os status aceitos; vazio = qualquer 2xx.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub expect: Vec<u16>,
    /// Aceita endereço privado e de loopback (e `http://` sem TLS, só para eles).
    pub allow_private: bool,
    /// O teto do passo: com escrita externa, `full`.
    pub permission: Permission,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effects: Option<Effects>,
}

impl HttpStep {
    pub fn timeout(&self) -> u64 {
        self.timeout_secs.unwrap_or(HTTP_DEFAULT_TIMEOUT_SECS)
    }

    pub fn response_cap(&self) -> u64 {
        self.max_response.unwrap_or(HTTP_DEFAULT_MAX_RESPONSE)
    }
}

/// Os métodos HTTP aceitos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    #[default]
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
    Options,
}

impl HttpMethod {
    pub const ALL: [(&'static str, HttpMethod); 7] = [
        ("GET", HttpMethod::Get),
        ("HEAD", HttpMethod::Head),
        ("POST", HttpMethod::Post),
        ("PUT", HttpMethod::Put),
        ("PATCH", HttpMethod::Patch),
        ("DELETE", HttpMethod::Delete),
        ("OPTIONS", HttpMethod::Options),
    ];

    pub fn as_str(self) -> &'static str {
        Self::ALL.iter().find(|(_, m)| *m == self).map_or("GET", |(name, _)| name)
    }
}

/// O corpo de um `http`: um texto, ou um mapa/lista que vai como JSON (cada texto dentro dele aceita referências).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum HttpBody {
    Text(String),
    Json(serde_json::Value),
}

/// O passo `type: command`.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CommandStep {
    /// O argv: o programa (literal) e os argumentos (com referências), sem shell.
    pub run: Vec<String>,
    /// Variáveis acrescentadas ao processo; o valor aceita `{{ secrets.<nome> }}`, que só existe nele.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// O passo de agent em cuja worktree o comando roda; sem ele, a mesma regra do passo de agent ([`super::place`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    /// Prazo do comando (padrão [`COMMAND_DEFAULT_TIMEOUT_SECS`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    /// Teto de stdout e de stderr, cada um, em bytes (padrão [`COMMAND_DEFAULT_MAX_OUTPUT`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_output: Option<u64>,
    /// O teto do passo: com escrita (arquivos ou externa), `full`.
    pub permission: Permission,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effects: Option<Effects>,
}

impl CommandStep {
    pub fn timeout(&self) -> u64 {
        self.timeout_secs.unwrap_or(COMMAND_DEFAULT_TIMEOUT_SECS)
    }

    pub fn output_cap(&self) -> u64 {
        self.max_output.unwrap_or(COMMAND_DEFAULT_MAX_OUTPUT)
    }
}

/// O que um passo `http` ou `command` toca fora do motor (`effects:`), obrigatório nos dois.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Effects {
    /// Os hosts que o passo alcança; no `http`, o da URL precisa estar aqui.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub network: Vec<String>,
    /// Escritas fora da máquina, por serviço (`github: [pr.comment]`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub external_writes: BTreeMap<String, Vec<String>>,
    /// O que o `command` faz com os arquivos da pasta onde roda.
    pub files: FileAccess,
}

impl Effects {
    /// Se o passo declara que escreve (fora da máquina ou nos arquivos): pede `permission: full`.
    pub fn writes(&self) -> bool {
        self.files == FileAccess::Write || self.external_writes.values().any(|actions| !actions.is_empty())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileAccess {
    /// Só lê (o padrão).
    #[default]
    Read,
    Write,
}

/// O passo `type: tool`: chama uma ferramenta de um plugin (`<plugin>__<ferramenta>`), sem tarefa e sem modelo. O motor
/// só conhece o nome e os argumentos: quem acha o plugin, confere a permissão e chama é o daemon.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ToolStep {
    /// `<plugin>__<ferramenta>`, o mesmo nome que os agents veem.
    pub tool: String,
    /// Os argumentos. Um texto é montado com as referências `{{ ... }}`; uma referência sozinha entra com o tipo do valor.
    pub inputs: Vec<(String, serde_json::Value)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
}

impl ToolStep {
    /// O prazo da chamada, dentro do teto.
    pub fn timeout(&self) -> u64 {
        self.timeout_secs.unwrap_or(DEFAULT_TOOL_TIMEOUT_SECS).clamp(1, MAX_TOOL_TIMEOUT_SECS)
    }

    /// O plugin e a ferramenta.
    pub fn target(&self) -> Option<(&str, &str)> {
        self.tool.split_once("__").filter(|(plugin, tool)| !plugin.is_empty() && !tool.is_empty())
    }
}

/// O caminho de uma saída do passo `tool` no JSON que a ferramenta devolveu: o `from` escrito ou o próprio nome.
pub fn tool_output_path(decl: &OutputDecl) -> String {
    decl.from.clone().unwrap_or_else(|| decl.name.clone())
}

/// Nome de ferramenta de plugin: `[A-Za-z0-9_-]{1,64}`, com o prefixo do plugin.
pub fn valid_tool(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && name.split_once("__").is_some_and(|(plugin, tool)| !plugin.is_empty() && !tool.is_empty())
}

/// O passo `type: reduce`.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ReduceStep {
    pub op: ReduceOp,
    /// As referências (`{{ steps.x.outputs.y }}`), uma por item; uma só, que dá uma lista, vale pelos itens dela.
    pub from: Vec<String>,
    /// O separador do `concat` (padrão: quebra de linha).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    /// O caminho do `pick`, como `a.b`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// O texto do `template`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// A condição do `filter`, sobre cada `item`.
    #[serde(rename = "where", skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
}

/// As operações do `reduce`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReduceOp {
    /// Os itens como texto, unidos pelo separador.
    #[default]
    Concat,
    /// Os objetos mesclados em ordem (o último vence).
    Merge,
    /// A lista dos itens.
    Collect,
    /// Quantos itens.
    Count,
    /// O valor no caminho `path` de cada item (ou do único valor).
    Pick,
    /// O texto `template` montado com as referências.
    Template,
    /// Os itens em que a condição `where` é verdadeira.
    Filter,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AgentStep {
    /// O nível do modelo ([`crate::levels`]): `light`, `standard`, `strong` ou uma referência que dê um deles, como
    /// `{{ item.level }}`. Diz CLI, modelo e esforço no lugar de `agent` e `model`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// A CLI. Sem ela, vale a do `preset`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKind>,
    /// Nome do preset de onde vêm agent, modelo, instruções e teto de custo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Skills da biblioteca que o agent carrega antes de começar.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// O teto de autonomia do passo.
    pub permission: Permission,
    /// O pedido, com as referências `{{ ... }}`.
    pub prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    /// `true`: uma worktree própria, que nasce com o trabalho isolado dos passos anteriores; `false`: a pasta do projeto.
    /// Sem o campo, continua na worktree do passo isolado anterior, se houver um só ([`super::place`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<bool>,
    /// A máquina em que o passo roda (nome, id ou o começo dele), ou uma entrada que a diga (`{{ inputs.maquina }}`). Sem o campo ou vazio, roda
    /// aqui ([ADR 0130]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// O projeto de lá, se o nome não é o mesmo daqui. Aceita uma entrada, como `machine`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_project: Option<String>,
    /// `false`: o passo (e quem o revisa) não recebe os anexos do pedido.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<bool>,
    pub output: Output,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<ReviewSpec>,
}

impl AgentStep {
    /// A máquina em que o passo roda; `None`, aqui.
    pub fn machine(&self) -> Option<&str> {
        self.machine.as_deref().map(str::trim).filter(|machine| !machine.is_empty())
    }

    /// O passo escreve em outra máquina: o trabalho dele fica sempre numa worktree, e nunca na pasta do projeto (ADR 0130).
    pub fn writes_away(&self) -> bool {
        self.machine().is_some() && self.permission > Permission::ReadOnly
    }
}

impl Workflow {
    /// O workflow com a máquina e o projeto de cada passo trocados pelo valor das entradas. Vazia, o passo roda aqui, como sem o campo.
    pub fn with_machines(mut self, inputs: &std::collections::BTreeMap<String, String>) -> Self {
        let value = |text: &Option<String>| {
            let text = text.as_deref().map(str::trim).unwrap_or_default();
            let text = match super::flow::single_ref(text) {
                Ok(super::interp::Ref::Input(id)) => inputs.get(&id).map(|value| value.trim()).unwrap_or_default(),
                _ => text,
            };
            Some(text.to_owned()).filter(|text| !text.is_empty())
        };
        for step in &mut self.steps {
            if let StepKind::Agent(agent) = &mut step.kind {
                agent.machine = value(&agent.machine);
                agent.machine_project = value(&agent.machine_project).filter(|_| agent.machine.is_some());
            }
        }
        self
    }
}

/// O teto de autonomia de um passo, nos dois níveis do agent-vision (ADR 0050). A tarefa nunca recebe mais que isso.
/// `edit` e `unattended`, do formato original, são lidos como `full`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "WorkflowPermission")]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    #[default]
    ReadOnly,
    Full,
}

impl Permission {
    /// Como o arquivo escreve.
    pub fn as_str(self) -> &'static str {
        match self {
            Permission::ReadOnly => "read-only",
            Permission::Full => "full",
        }
    }

    pub fn autonomy(self) -> Autonomy {
        match self {
            Permission::ReadOnly => Autonomy::ReadOnly,
            Permission::Full => Autonomy::Full,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Output {
    pub format: OutputFormat,
    /// JSON Schema que a saída `json` precisa cumprir.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<serde_json::Value>,
    /// Teto de caracteres da saída guardada.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_chars: Option<u32>,
    /// Quantas vezes pedir, na mesma conversa, a resposta fora do formato de novo (padrão [`DEFAULT_CORRECTIONS`], até
    /// [`MAX_CORRECTIONS`]; 0 desliga).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrections: Option<i64>,
}

impl Output {
    /// Os pedidos de correção que a resposta tem, dentro do teto.
    pub fn corrections(&self) -> u32 {
        self.corrections.map_or(DEFAULT_CORRECTIONS, |n| n.clamp(0, i64::from(MAX_CORRECTIONS)) as u32)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    #[default]
    Text,
    Json,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ConfirmStep {
    /// A pergunta, com as referências `{{ ... }}`.
    pub message: String,
    /// O passo cuja saída a pessoa revisa.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviews: Option<String>,
    pub on_reject: OnReject,
}

/// O que acontece quando a pessoa rejeita.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OnReject {
    /// A execução falha.
    #[default]
    Fail,
}
