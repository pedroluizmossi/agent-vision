//! Leitura estrita do YAML de um workflow.
//!
//! O texto vira primeiro uma árvore genérica ([`Node`]), lida por serde com a posição de cada valor (`serde-saphyr`,
//! que também aplica os tetos de profundidade e de itens e recusa âncora, tag e mesclagem). Depois a árvore é
//! conferida campo a campo contra o subconjunto aceito, juntando todos os problemas em vez de parar no primeiro:
//!
//! - campo aceito vira o tipo de [`super::spec`], com os padrões aplicados;
//! - campo do formato completo que ainda não roda aqui dá `unsupported_field`, com o nome;
//! - campo de outro tipo de passo dá `wrong_step_field`, dizendo de qual;
//! - o resto dá `unknown_field`, com o nome mais parecido entre os aceitos ali (só quando há um claro).
//!
//! Texto que o YAML leria como número ou booleano (`version: "1.0"` sem aspas) é recusado em vez de convertido: o
//! autor quis texto? Regras que cruzam campos (ids, `needs`, referências) ficam na validação.

use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::de::{Deserialize, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
use serde_saphyr::budget::BudgetBreach;
use serde_saphyr::{MessageFormatter, Spanned};

use super::spec::*;
use super::{Diagnostic, Rule};
use crate::model::AgentKind;

/// Maior arquivo aceito: um workflow é um arquivo pequeno.
pub const MAX_FILE_BYTES: usize = 256 * 1024;
/// Níveis de mapa e lista aninhados.
pub const MAX_DEPTH: usize = 24;
/// Valores no documento (mapas, listas e textos).
pub const MAX_NODES: usize = 20_000;
/// Maior texto para o qual se procura uma sugestão: uma chave enorme não é erro de digitação.
const MAX_SUGGEST_CHARS: usize = 40;

const FILE_TOO_BIG: Rule = Rule::error("file_too_big", "Divida o workflow em arquivos menores ou tire os textos repetidos.");
const YAML_INVALID: Rule = Rule::error("yaml_invalid", "Confira o recuo (os espaços) e os dois-pontos perto da linha indicada.");
const YAML_FEATURE: Rule =
    Rule::error("yaml_feature", "Escreva o valor por extenso: âncora, alias, tag e mesclagem não são aceitos.");
const TOO_DEEP: Rule = Rule::error("too_deep", "Diminua o aninhamento de mapas e listas.");
const TOO_MANY_NODES: Rule = Rule::error("too_many_nodes", "Divida o workflow em arquivos menores.");
const EMPTY_FILE: Rule = Rule::error("empty_file", "Escreva ao menos `version`, `name` e `steps`.");
const NOT_A_MAP: Rule = Rule::error("not_a_map", "Escreva como `chave: valor`, um por linha.");
const NOT_A_LIST: Rule = Rule::error("not_a_list", "Escreva como lista, um item por linha começando com `- `.");
const WRONG_TYPE: Rule = Rule::error("wrong_type", "Troque pelo tipo de valor indicado.");
const TEXT_NEEDS_QUOTES: Rule = Rule::error("text_needs_quotes", "Coloque o valor entre aspas.");
const DUPLICATE_FIELD: Rule = Rule::error("duplicate_field", "Deixe só uma vez cada campo.");
const MISSING_FIELD: Rule = Rule::error("missing_field", "Acrescente o campo que falta.");
const UNKNOWN_FIELD: Rule = Rule::error("unknown_field", "Apague o campo ou troque por um dos aceitos ali.");
const UNSUPPORTED_FIELD: Rule =
    Rule::error("unsupported_field", "Tire o campo: ele existe no formato, mas ainda não roda aqui.");
const WRONG_STEP_FIELD: Rule =
    Rule::error("wrong_step_field", "Mova o campo para um passo do tipo certo ou apague-o.");
const UNKNOWN_VALUE: Rule = Rule::error("unknown_value", "Use um dos valores aceitos.");
const UNSUPPORTED_VALUE: Rule = Rule::error("unsupported_value", "Use um dos valores aceitos: este ainda não roda aqui.");
const UNSUPPORTED_AGENT: Rule = Rule::error("unsupported_agent", "Use claude, codex, antigravity ou omp.");
const UNSUPPORTED_VERSION: Rule = Rule::error("unsupported_version", "Use `version: 3`.");
const INVALID_DURATION: Rule = Rule::error("invalid_duration", "Escreva um prazo como `90s`, `30m`, `2h` ou `1h30m`.");
const INVALID_NUMBER: Rule = Rule::error("invalid_number", "Use um número inteiro maior que zero.");
const INVALID_SIZE: Rule = Rule::error("invalid_size", "Escreva um tamanho em bytes ou com unidade, como `512KiB` ou `4MiB`.");
const STEP_WITHOUT_KIND: Rule = Rule::error(
    "step_without_kind",
    "Dê ao passo `agent:` (ou `preset:`) e `prompt:`, `type: confirm` com `message:`, `type: reduce` com `op:`, \
     `type: tool` com `tool:`, `type: http` com `url:` ou `type: command` com `run:`.",
);

const TOP_FIELDS: &[&str] = &["version", "name", "title", "description", "command", "inputs", "limits", "steps"];
const CHAT_COMMAND_FIELDS: &[&str] = &["name", "input", "conversation"];
const TOP_UNSUPPORTED: &[&str] = &["account", "tipo", "workspaces", "roles", "mcp_servers", "on", "requires"];
const INPUT_FIELDS: &[&str] = &["id", "prompt", "type", "required", "default", "choices"];
const INPUT_UNSUPPORTED: &[&str] = &["secret"];
const LIMIT_FIELDS: &[&str] = &["max_duration", "max_parallel"];
const LIMIT_UNSUPPORTED: &[&str] = &["max_credits", "stop_at_quota", "inline_prompt_bytes", "max_cost_usd", "on_unknown_cost"];
const OUTPUT_FIELDS: &[&str] = &["format", "schema", "max_chars", "corrections"];
const OUTPUT_UNSUPPORTED: &[&str] = &["file", "on_exists", "pattern", "trim_preamble"];
/// Os passos aceitam o controle de fluxo (`when`, `retry`, `on_error`, `defaults`, `outputs`, `for_each`).
const AGENT_FIELDS: &[&str] = &[
    "id", "name", "type", "needs", "agent", "preset", "level", "model", "effort", "skills", "permission", "prompt", "timeout", "worktree", "machine",
    "machine_project", "attachments", "output", "review", "when", "retry", "on_error", "defaults", "outputs", "for_each", "max_items", "parallel", "on_item_error",
    "item_id", "item_needs",
];
const AGENT_ONLY: &[&str] = &[
    "agent", "preset", "level", "model", "effort", "skills", "permission", "prompt", "timeout", "worktree", "machine", "machine_project",
    "attachments", "output", "review", "item_id", "item_needs",
];
/// Os campos só do passo de agent, que nem `http` nem `command` têm.
const AGENT_BODY: &[&str] = &["agent", "preset", "level", "model", "effort", "skills", "prompt", "machine", "machine_project", "attachments", "output", "review", "item_id", "item_needs"];
const REVIEW_FIELDS: &[&str] = &["level", "agent", "preset", "model", "effort", "prompt", "rounds", "on_reject", "confirm", "timeout"];
const HTTP_FIELDS: &[&str] = &[
    "id", "name", "type", "needs", "permission", "method", "url", "headers", "body", "timeout", "max_response",
    "expect", "allow_private", "effects", "when", "retry", "on_error", "defaults", "outputs", "for_each", "max_items",
    "parallel", "on_item_error",
];
const HTTP_ONLY: &[&str] = &["method", "url", "headers", "body", "max_response", "expect", "allow_private"];
const COMMAND_FIELDS: &[&str] = &[
    "id", "name", "type", "needs", "permission", "run", "env", "worktree", "timeout", "max_output", "effects", "when",
    "retry", "on_error", "defaults", "outputs", "for_each", "max_items", "parallel", "on_item_error",
];
const COMMAND_ONLY: &[&str] = &["run", "env", "max_output"];
/// O que só `http` e `command` têm.
const CALL_ONLY: &[&str] = &["effects"];
const EFFECTS_FIELDS: &[&str] = &["network", "external_writes", "files"];
const FILE_ACCESS: &[(&str, FileAccess)] = &[("read", FileAccess::Read), ("write", FileAccess::Write)];
const CONFIRM_FIELDS: &[&str] = &[
    "id", "name", "type", "needs", "message", "reviews", "on_reject", "when", "retry", "on_error", "defaults", "outputs",
    "for_each", "max_items", "parallel", "on_item_error",
];
const CONFIRM_ONLY: &[&str] = &["message", "reviews", "on_reject"];
const REDUCE_FIELDS: &[&str] = &[
    "id", "name", "type", "needs", "op", "from", "separator", "path", "template", "where", "when", "retry", "on_error",
    "defaults", "outputs", "for_each", "max_items", "parallel", "on_item_error",
];
const REDUCE_ONLY: &[&str] = &["op", "from", "separator", "path", "template", "where"];
const TOOL_FIELDS: &[&str] = &[
    "id", "name", "type", "needs", "tool", "inputs", "timeout", "when", "retry", "on_error", "defaults", "outputs",
    "for_each", "max_items", "parallel", "on_item_error",
];
const TOOL_ONLY: &[&str] = &["tool", "inputs"];
/// Os campos só de agent que o passo `tool` também não aceita (o `timeout` ele aceita).
const AGENT_NOT_TOOL: &[&str] = &[
    "agent", "preset", "level", "model", "effort", "skills", "permission", "prompt", "worktree", "machine", "machine_project", "attachments", "output", "review", "item_id",
    "item_needs",
];
const DECL_FIELDS: &[&str] = &["type", "of", "from", "schema"];
const RETRY_FIELDS: &[&str] = &["max", "wait", "factor", "max_wait", "on"];
/// Campos de passo do formato completo (isolamento, contas, o corpo do passo `mcp-tool`, a `key` de idempotência...) que ainda não rodam aqui.
const STEP_UNSUPPORTED: &[&str] = &[
    "account", "reserva", "isolation", "retries", "on_denied", "kiro", "baseline", "escalate_to", "role", "dir", "read",
    "writes", "writes_justified", "context", "tools", "allowed_commands", "limits", "verify", "candidates",
    "mcp_tools", "mcp", "perfil", "on_timeout", "cache", "cache_ttl", "server", "args", "access", "key",
    "idempotency_key",
];
/// O que um `confirm` ainda não aceita, além dos campos de passo do formato completo.
const CONFIRM_UNSUPPORTED: &[&str] = &["timeout"];

const AGENTS: &[(&str, AgentKind)] = &[
    ("claude", AgentKind::ClaudeCode),
    ("claude_code", AgentKind::ClaudeCode),
    ("codex", AgentKind::Codex),
    ("antigravity", AgentKind::Agy),
    ("agy", AgentKind::Agy),
    ("omp", AgentKind::Omp),
];
/// CLIs do formato completo que o agent-vision não dirige.
const AGENTS_UNSUPPORTED: &[&str] = &["opencode", "kiro"];
const INPUT_KINDS: &[(&str, InputKind)] = &[
    ("string", InputKind::String),
    ("text", InputKind::Text),
    ("path", InputKind::Path),
    ("choice", InputKind::Choice),
    ("bool", InputKind::Bool),
];
const PERMISSIONS: &[(&str, Permission)] = &[("read-only", Permission::ReadOnly), ("full", Permission::Full)];
/// Nomes do formato original que aqui valem `full` (ADR 0050): lidos, mas fora das mensagens.
const OLD_FULL: &[&str] = &["edit", "unattended"];
const FORMATS: &[(&str, OutputFormat)] = &[("text", OutputFormat::Text), ("json", OutputFormat::Json)];
const ON_REJECT: &[(&str, OnReject)] = &[("fail", OnReject::Fail)];
const REVIEW_REJECT: &[(&str, ReviewReject)] = &[("ask", ReviewReject::Ask), ("fail", ReviewReject::Fail), ("continue", ReviewReject::Continue)];
const ON_ERROR: &[(&str, OnError)] = &[("fail", OnError::Fail), ("continue", OnError::Continue), ("default", OnError::Default)];
const ITEM_ERRORS: &[(&str, ItemError)] = &[("fail", ItemError::Fail), ("continue", ItemError::Continue), ("drop", ItemError::Drop)];
const RETRY_CAUSES: &[(&str, RetryCause)] = &[("transient", RetryCause::Transient), ("timeout", RetryCause::Timeout)];
/// Causas do formato completo que um passo daqui não tem como reconhecer.
const RETRY_CAUSES_UNSUPPORTED: &[&str] = &["stalled", "no_start", "http_5xx", "http_429", "exit_code"];
const VALUE_TYPES: &[(&str, ValueType)] = &[
    ("text", ValueType::Text),
    ("number", ValueType::Number),
    ("bool", ValueType::Bool),
    ("json", ValueType::Json),
    ("list", ValueType::List),
];
const REDUCE_OPS: &[(&str, ReduceOp)] = &[
    ("concat", ReduceOp::Concat),
    ("merge", ReduceOp::Merge),
    ("collect", ReduceOp::Collect),
    ("count", ReduceOp::Count),
    ("pick", ReduceOp::Pick),
    ("template", ReduceOp::Template),
    ("filter", ReduceOp::Filter),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Agent,
    Confirm,
    Reduce,
    Http,
    Command,
    Tool,
}
const STEP_TYPES: &[(&str, Kind)] = &[
    ("agent", Kind::Agent),
    ("confirm", Kind::Confirm),
    ("reduce", Kind::Reduce),
    ("http", Kind::Http),
    ("command", Kind::Command),
    ("tool", Kind::Tool),
];
const STEP_TYPES_UNSUPPORTED: &[&str] = &["mcp-tool"];

/// Lê um workflow. Devolve o workflow com os padrões aplicados, ou todos os problemas achados (sempre erros), na
/// ordem do arquivo.
pub fn parse(src: &str) -> Result<Workflow, Vec<Diagnostic>> {
    if src.len() > MAX_FILE_BYTES {
        let message =
            format!("arquivo grande demais ({} bytes; o limite é {} KiB)", src.len(), MAX_FILE_BYTES / 1024);
        return Err(vec![FILE_TOO_BIG.at(Pos::NONE, "", message)]);
    }
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let limits = TreeLimits { bytes: MAX_FILE_BYTES, depth: MAX_DEPTH, nodes: MAX_NODES };
    let root = read_tree(src, limits).map_err(|d| vec![d])?;
    let mut p = Parser::default();
    let mut workflow = p.workflow(&root);
    if p.ds.is_empty() {
        workflow.positions = p.positions;
        Ok(workflow)
    } else {
        super::sort(&mut p.ds);
        Err(p.ds)
    }
}

/// Os tetos da leitura de um YAML de fora: bytes, níveis aninhados e valores. A loja de apps (`crate::apps`) lê o
/// índice e o manifesto pela mesma leitura, com os tetos dela.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TreeLimits {
    pub bytes: usize,
    pub depth: usize,
    pub nodes: usize,
}

/// Lê o texto como árvore genérica, com a posição de cada valor, dentro de `limits`. Quem chama confere o tamanho
/// antes, com a mensagem do próprio arquivo.
pub(crate) fn read_tree(src: &str, limits: TreeLimits) -> Result<Item, Diagnostic> {
    serde_saphyr::from_str_with_options::<Item>(src, options(limits)).map_err(|err| yaml_error(&err, limits))
}

fn options(limits: TreeLimits) -> serde_saphyr::Options {
    serde_saphyr::options! {
        // As repetições chegam à árvore, e o parser aponta a segunda com o nome.
        duplicate_keys: serde_saphyr::DuplicateKeyPolicy::PassThrough,
        // `yes`/`no`/`on` são texto, não booleano.
        strict_booleans: true,
        merge_keys: serde_saphyr::MergeKeyPolicy::Error,
        reject_unsupported_tags: true,
        with_snippet: false,
        budget: serde_saphyr::budget! {
            max_depth: limits.depth,
            max_nodes: limits.nodes,
            max_documents: 1,
            max_anchors: 0,
            max_aliases: 0,
            max_reader_input_bytes: Some(limits.bytes),
        },
    }
}

/// O erro da leitura do YAML, em português quando é um dos tetos.
fn yaml_error(err: &serde_saphyr::Error, limits: TreeLimits) -> Diagnostic {
    let pos = err.location().map(|l| pos_of(&l)).unwrap_or_default();
    let (rule, message) = match err.budget_breach() {
        Some(BudgetBreach::Depth { .. }) => (TOO_DEEP, format!("estrutura funda demais (mais de {} níveis)", limits.depth)),
        Some(BudgetBreach::Nodes { .. }) => {
            (TOO_MANY_NODES, format!("documento grande demais (mais de {} valores)", limits.nodes))
        }
        Some(BudgetBreach::Documents { .. }) => {
            (YAML_FEATURE, "o arquivo tem mais de um documento YAML (`---`); deixe um só por arquivo".to_owned())
        }
        Some(BudgetBreach::Anchors { .. } | BudgetBreach::Aliases { .. }) => {
            (YAML_FEATURE, "âncora (`&`) e alias (`*`) não são aceitos; repita o valor".to_owned())
        }
        _ => {
            let detail = serde_saphyr::DefaultMessageFormatter.format_message(err);
            let detail: String = detail.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
            (YAML_INVALID, format!("YAML inválido: {detail}"))
        }
    };
    rule.at(pos, "", message)
}

/// Um valor do YAML, com a posição em [`Spanned`].
#[derive(Debug)]
pub(crate) enum Node {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    List(Vec<Item>),
    Map(Vec<(Spanned<String>, Item)>),
}

pub(crate) type Item = Spanned<Node>;

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(NodeVisitor)
    }
}

struct NodeVisitor;

impl<'de> Visitor<'de> for NodeVisitor {
    type Value = Node;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("um valor YAML")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Node, E> {
        Ok(Node::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Node, E> {
        Ok(Node::Int(v))
    }

    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Node, E> {
        i64::try_from(v).map(Node::Int).map_err(|_| E::custom("número grande demais"))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Node, E> {
        Ok(Node::Float(v))
    }

    fn visit_str<E>(self, v: &str) -> Result<Node, E> {
        Ok(Node::Text(v.to_owned()))
    }

    fn visit_string<E>(self, v: String) -> Result<Node, E> {
        Ok(Node::Text(v))
    }

    fn visit_unit<E>(self) -> Result<Node, E> {
        Ok(Node::Null)
    }

    fn visit_none<E>(self) -> Result<Node, E> {
        Ok(Node::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Node, D::Error> {
        Node::deserialize(d)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Node, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Node::List(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Node, A::Error> {
        let mut entries = Vec::new();
        while let Some(key) = map.next_key::<Spanned<String>>()? {
            if key.value.is_empty() {
                return Err(A::Error::custom("chave vazia"));
            }
            entries.push((key, map.next_value()?));
        }
        Ok(Node::Map(entries))
    }
}

pub(crate) fn pos_of(loc: &serde_saphyr::Location) -> Pos {
    let n = |x: u64| u32::try_from(x).unwrap_or(u32::MAX);
    Pos { line: n(loc.line()), col: n(loc.column()) }
}

pub(crate) fn pos(item: &Item) -> Pos {
    pos_of(&item.referenced)
}

pub(crate) fn join(path: &str, key: &str) -> String {
    if path.is_empty() { key.to_owned() } else { format!("{path}.{key}") }
}

/// Como a mensagem chama o tipo de um valor.
pub(crate) fn describe(node: &Node) -> &'static str {
    match node {
        Node::Null => "vazio",
        Node::Bool(_) => "verdadeiro ou falso",
        Node::Int(_) => "um número inteiro",
        Node::Float(_) => "um número",
        Node::Text(_) => "um texto",
        Node::List(_) => "uma lista",
        Node::Map(_) => "um mapa",
    }
}

/// O que um mapa aceita: os campos lidos, os do formato completo que ainda não rodam e, num passo, os do outro tipo
/// de passo (com o nome do tipo).
pub(crate) struct Shape<'a> {
    pub accepted: &'a [&'a str],
    pub unsupported: &'a [&'a [&'a str]],
    pub foreign: &'a [(&'a [&'a str], &'a str)],
    /// Campos `x-...` são livres (do autor) e ficam de fora sem aviso.
    pub extensions: bool,
}

/// Os campos aceitos de um mapa, já conferidos.
pub(crate) struct Fields<'a> {
    pub entries: Vec<(&'a str, &'a Item)>,
    pub at: Pos,
}

impl<'a> Fields<'a> {
    pub fn get(&self, key: &str) -> Option<&'a Item> {
        self.entries.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }

    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

#[derive(Default)]
pub(crate) struct Parser {
    pub ds: Vec<Diagnostic>,
    pub positions: HashMap<String, Pos>,
}

impl Parser {
    pub fn err(&mut self, rule: Rule, pos: Pos, path: &str, message: impl Into<String>) {
        self.ds.push(rule.at(pos, path, message));
    }

    fn workflow(&mut self, root: &Item) -> Workflow {
        let mut w = Workflow::default();
        if matches!(root.value, Node::Null) {
            self.err(EMPTY_FILE, Pos::NONE, "", "o arquivo está vazio");
            return w;
        }
        let shape = Shape { accepted: TOP_FIELDS, unsupported: &[TOP_UNSUPPORTED], foreign: &[], extensions: false };
        let Some(f) = self.fields(root, "", &shape) else {
            return w;
        };
        self.require(&f, "", &["version", "name", "steps"]);
        if let Some(v) = f.get("version") {
            w.version = self.version(v);
        }
        w.name = self.field_text(&f, "", "name").unwrap_or_default();
        w.title = self.field_text(&f, "", "title");
        w.description = self.field_text(&f, "", "description");
        if let Some(v) = f.get("command") {
            w.command = self.chat_command(v);
        }
        if let Some(v) = f.get("inputs") {
            w.inputs = self.list(v, "inputs", |p, item, path| p.input(item, path));
        }
        if let Some(v) = f.get("limits") {
            w.limits = self.limits(v);
        }
        if let Some(v) = f.get("steps") {
            w.steps = self.list(v, "steps", |p, item, path| p.step(item, path));
        }
        w
    }

    /// Confere um mapa contra `shape` e devolve os campos aceitos, guardando a posição de cada valor. Campo
    /// repetido, não suportado, de outro tipo de passo ou desconhecido vira erro.
    pub fn fields<'a>(&mut self, item: &'a Item, path: &str, shape: &Shape) -> Option<Fields<'a>> {
        let Node::Map(entries) = &item.value else {
            let message = format!("precisa ser um mapa (chave: valor), e é {}", describe(&item.value));
            self.err(NOT_A_MAP, pos(item), path, message);
            return None;
        };
        self.positions.insert(path.to_owned(), pos(item));
        let mut out = Fields { entries: Vec::new(), at: pos(item) };
        let mut seen = HashSet::new();
        for (key, value) in entries {
            let name = key.value.as_str();
            let at = pos_of(&key.referenced);
            let field = join(path, name);
            if shape.extensions && name.starts_with("x-") {
                continue;
            }
            if !seen.insert(name) {
                self.err(DUPLICATE_FIELD, at, &field, format!("campo `{name}` repetido"));
            } else if shape.accepted.contains(&name) {
                self.positions.insert(field, pos(value));
                out.entries.push((name, value));
            } else if shape.unsupported.iter().any(|list| list.contains(&name)) {
                self.err(UNSUPPORTED_FIELD, at, &field, format!("o campo `{name}` ainda não é suportado"));
            } else if let Some((_, owner)) = shape.foreign.iter().find(|(names, _)| names.contains(&name)) {
                self.err(WRONG_STEP_FIELD, at, &field, format!("o campo `{name}` é de passo `{owner}`"));
            } else {
                let accepted = shape.accepted.join(", ");
                let diagnostic = match suggest(name, shape.accepted) {
                    Some(meant) => UNKNOWN_FIELD
                        .at(at, &field, format!("campo desconhecido `{name}`; você quis dizer `{meant}`? (aceitos aqui: {accepted})"))
                        .with_fix(format!("Troque por `{meant}`.")),
                    None => UNKNOWN_FIELD.at(at, &field, format!("campo desconhecido `{name}` (aceitos aqui: {accepted})")),
                };
                self.ds.push(diagnostic);
            }
        }
        Some(out)
    }

    pub fn require(&mut self, f: &Fields, path: &str, names: &[&str]) {
        for name in names {
            if !f.has(name) {
                self.err(MISSING_FIELD, f.at, path, format!("falta o campo obrigatório `{name}`"));
            }
        }
    }

    /// Lê cada item de uma lista com `read`; os caminhos são `path[i]`.
    pub fn list<T>(&mut self, item: &Item, path: &str, mut read: impl FnMut(&mut Self, &Item, &str) -> Option<T>) -> Vec<T> {
        let Node::List(items) = &item.value else {
            self.err(NOT_A_LIST, pos(item), path, format!("precisa ser uma lista, e é {}", describe(&item.value)));
            return Vec::new();
        };
        let mut out = Vec::with_capacity(items.len());
        for (i, it) in items.iter().enumerate() {
            let at = format!("{path}[{i}]");
            self.positions.insert(at.clone(), pos(it));
            if let Some(value) = read(self, it, &at) {
                out.push(value);
            }
        }
        out
    }

    pub fn text(&mut self, item: &Item, path: &str) -> Option<String> {
        match &item.value {
            Node::Text(s) => Some(s.clone()),
            Node::Int(n) => self.quotes(item, path, &n.to_string()),
            Node::Float(x) => self.quotes(item, path, &x.to_string()),
            Node::Bool(b) => self.quotes(item, path, &b.to_string()),
            other => {
                self.err(WRONG_TYPE, pos(item), path, format!("precisa ser um texto, e é {}", describe(other)));
                None
            }
        }
    }

    fn quotes(&mut self, item: &Item, path: &str, shown: &str) -> Option<String> {
        let message = format!("precisa ser um texto, mas `{shown}` é {}; coloque entre aspas", describe(&item.value));
        self.err(TEXT_NEEDS_QUOTES, pos(item), path, message);
        None
    }

    pub fn field_text(&mut self, f: &Fields, path: &str, key: &str) -> Option<String> {
        let item = f.get(key)?;
        self.text(item, &join(path, key))
    }

    pub fn boolean(&mut self, item: &Item, path: &str) -> Option<bool> {
        match item.value {
            Node::Bool(b) => Some(b),
            ref other => {
                let message = format!("precisa ser `true` ou `false`, e é {}", describe(other));
                self.err(WRONG_TYPE, pos(item), path, message);
                None
            }
        }
    }

    pub fn integer(&mut self, item: &Item, path: &str) -> Option<i64> {
        match item.value {
            Node::Int(n) => Some(n),
            ref other => {
                let message = format!("precisa ser um número inteiro, e é {}", describe(other));
                self.err(WRONG_TYPE, pos(item), path, message);
                None
            }
        }
    }

    pub fn text_list(&mut self, item: &Item, path: &str) -> Option<Vec<String>> {
        if !matches!(item.value, Node::List(_)) {
            self.list(item, path, |_, _, _| None::<String>);
            return None;
        }
        Some(self.list(item, path, |p, it, at| p.text(it, at)))
    }

    /// Uma palavra de uma lista fechada. A do formato completo que ainda não roda dá `unsupported`; a desconhecida,
    /// a sugestão da mais parecida.
    pub fn word<T: Copy>(&mut self, item: &Item, path: &str, options: &[(&str, T)], unsupported: &[&str], unsupported_rule: Rule) -> Option<T> {
        let word = self.text(item, path)?;
        if let Some((_, value)) = options.iter().find(|(name, _)| *name == word) {
            return Some(*value);
        }
        let names: Vec<&str> = options.iter().map(|(name, _)| *name).collect();
        let accepted = names.join(", ");
        let at = pos(item);
        let diagnostic = if unsupported.contains(&word.as_str()) {
            unsupported_rule.at(at, path, format!("`{word}` ainda não é suportado aqui (aceitos: {accepted})"))
        } else if let Some(meant) = suggest(&word, &names) {
            UNKNOWN_VALUE
                .at(at, path, format!("valor desconhecido `{word}`; você quis dizer `{meant}`? (aceitos: {accepted})"))
                .with_fix(format!("Troque por `{meant}`."))
        } else {
            UNKNOWN_VALUE.at(at, path, format!("valor desconhecido `{word}` (aceitos: {accepted})"))
        };
        self.ds.push(diagnostic);
        None
    }

    fn duration(&mut self, item: &Item, path: &str) -> Option<u64> {
        if let Node::Int(n) = item.value {
            let message = format!("o prazo `{n}` não diz a unidade; escreva `{n}s` ou `{n}m`");
            self.err(INVALID_DURATION, pos(item), path, message);
            return None;
        }
        let text = self.text(item, path)?;
        let secs = parse_duration(&text);
        if secs.is_none() {
            self.err(INVALID_DURATION, pos(item), path, format!("prazo inválido `{text}`"));
        }
        secs
    }

    fn version(&mut self, item: &Item) -> u32 {
        let Some(n) = self.integer(item, "version") else {
            return 0;
        };
        match u32::try_from(n) {
            Ok(v) if VERSIONS.contains(&v) => v,
            _ => {
                let message = format!("a versão {n} não é aceita (use 2 ou 3)");
                self.err(UNSUPPORTED_VERSION, pos(item), "version", message);
                0
            }
        }
    }

    /// `command: fix` ou o mapa com as entradas que ele preenche.
    fn chat_command(&mut self, item: &Item) -> Option<CommandSpec> {
        let path = "command";
        if matches!(item.value, Node::Text(_)) {
            return Some(CommandSpec { name: self.text(item, path)?, ..CommandSpec::default() });
        }
        let shape = Shape { accepted: CHAT_COMMAND_FIELDS, unsupported: &[], foreign: &[], extensions: false };
        let f = self.fields(item, path, &shape)?;
        self.require(&f, path, &["name"]);
        Some(CommandSpec {
            name: self.field_text(&f, path, "name").unwrap_or_default(),
            input: self.field_text(&f, path, "input"),
            conversation: self.field_text(&f, path, "conversation"),
        })
    }

    fn input(&mut self, item: &Item, path: &str) -> Option<Input> {
        let shape = Shape { accepted: INPUT_FIELDS, unsupported: &[INPUT_UNSUPPORTED], foreign: &[], extensions: false };
        let f = self.fields(item, path, &shape)?;
        self.require(&f, path, &["id"]);
        let mut input = Input {
            id: self.field_text(&f, path, "id").unwrap_or_default(),
            prompt: self.field_text(&f, path, "prompt"),
            ..Input::default()
        };
        if let Some(v) = f.get("type") {
            let at = join(path, "type");
            input.kind = self.word(v, &at, INPUT_KINDS, &["number"], UNSUPPORTED_VALUE).unwrap_or_default();
        }
        if let Some(v) = f.get("required") {
            input.required = self.boolean(v, &join(path, "required")).unwrap_or_default();
        }
        if let Some(v) = f.get("default") {
            input.default = match v.value {
                Node::Bool(b) => Some(b.to_string()),
                _ => self.text(v, &join(path, "default")),
            };
        }
        if let Some(v) = f.get("choices") {
            input.choices = self.text_list(v, &join(path, "choices")).unwrap_or_default();
        }
        Some(input)
    }

    fn limits(&mut self, item: &Item) -> Limits {
        let shape = Shape { accepted: LIMIT_FIELDS, unsupported: &[LIMIT_UNSUPPORTED], foreign: &[], extensions: false };
        let mut limits = Limits::default();
        if let Some(f) = self.fields(item, "limits", &shape) {
            if let Some(v) = f.get("max_duration") {
                limits.max_duration_secs = self.duration(v, "limits.max_duration");
            }
            if let Some(v) = f.get("max_parallel") {
                limits.max_parallel = self.integer(v, "limits.max_parallel");
            }
        }
        limits
    }

    fn step(&mut self, item: &Item, path: &str) -> Option<Step> {
        let kind = self.step_kind(item, path)?;
        // O dono escrito na mensagem do `wrong_step_field` («é de passo `http`/`command`»).
        const CALLS: &str = "http`/`command";
        let shape = match kind {
            Kind::Agent => Shape {
                accepted: AGENT_FIELDS,
                unsupported: &[STEP_UNSUPPORTED],
                foreign: &[
                    (CONFIRM_ONLY, "confirm"),
                    (REDUCE_ONLY, "reduce"),
                    (TOOL_ONLY, "tool"),
                    (HTTP_ONLY, "http"),
                    (COMMAND_ONLY, "command"),
                    (CALL_ONLY, CALLS),
                ],
                extensions: false,
            },
            Kind::Confirm => Shape {
                accepted: CONFIRM_FIELDS,
                unsupported: &[STEP_UNSUPPORTED, CONFIRM_UNSUPPORTED],
                foreign: &[
                    (AGENT_ONLY, "agent"),
                    (REDUCE_ONLY, "reduce"),
                    (TOOL_ONLY, "tool"),
                    (HTTP_ONLY, "http"),
                    (COMMAND_ONLY, "command"),
                    (CALL_ONLY, CALLS),
                ],
                extensions: false,
            },
            Kind::Reduce => Shape {
                accepted: REDUCE_FIELDS,
                unsupported: &[STEP_UNSUPPORTED],
                foreign: &[
                    (AGENT_ONLY, "agent"),
                    (CONFIRM_ONLY, "confirm"),
                    (TOOL_ONLY, "tool"),
                    (HTTP_ONLY, "http"),
                    (COMMAND_ONLY, "command"),
                    (CALL_ONLY, CALLS),
                ],
                extensions: false,
            },
            Kind::Http => Shape {
                accepted: HTTP_FIELDS,
                unsupported: &[STEP_UNSUPPORTED],
                foreign: &[
                    (AGENT_BODY, "agent"),
                    (&["worktree"], "agent`/`command"),
                    (CONFIRM_ONLY, "confirm"),
                    (REDUCE_ONLY, "reduce"),
                    (TOOL_ONLY, "tool"),
                    (COMMAND_ONLY, "command"),
                ],
                extensions: false,
            },
            Kind::Command => Shape {
                accepted: COMMAND_FIELDS,
                unsupported: &[STEP_UNSUPPORTED],
                foreign: &[
                    (AGENT_BODY, "agent"),
                    (CONFIRM_ONLY, "confirm"),
                    (REDUCE_ONLY, "reduce"),
                    (TOOL_ONLY, "tool"),
                    (HTTP_ONLY, "http"),
                ],
                extensions: false,
            },
            Kind::Tool => Shape {
                accepted: TOOL_FIELDS,
                unsupported: &[STEP_UNSUPPORTED],
                foreign: &[
                    (AGENT_NOT_TOOL, "agent"),
                    (CONFIRM_ONLY, "confirm"),
                    (REDUCE_ONLY, "reduce"),
                    (HTTP_ONLY, "http"),
                    (COMMAND_ONLY, "command"),
                    (CALL_ONLY, CALLS),
                ],
                extensions: false,
            },
        };
        let f = self.fields(item, path, &shape)?;
        self.require(&f, path, &["id"]);
        let id = self.field_text(&f, path, "id");
        let name = self.field_text(&f, path, "name");
        let needs = f.get("needs").and_then(|v| self.text_list(v, &join(path, "needs")));
        let kind = match kind {
            Kind::Agent => StepKind::Agent(Box::new(self.agent_step(&f, path))),
            Kind::Confirm => StepKind::Confirm(self.confirm_step(&f, path)),
            Kind::Reduce => StepKind::Reduce(self.reduce_step(&f, path)),
            Kind::Http => StepKind::Http(self.http_step(&f, path)),
            Kind::Command => StepKind::Command(self.command_step(&f, path)),
            Kind::Tool => StepKind::Tool(self.tool_step(&f, path)),
        };
        let mut step = Step { id: id.unwrap_or_default(), name, needs, kind, ..Step::default() };
        self.flow(&f, path, &mut step);
        Some(step)
    }

    /// O controle de fluxo, comum a todo passo.
    fn flow(&mut self, f: &Fields, path: &str, step: &mut Step) {
        step.when = self.field_text(f, path, "when");
        if let Some(v) = f.get("retry") {
            step.retry = self.retry(v, &join(path, "retry"));
        }
        if let Some(v) = f.get("on_error") {
            step.on_error = self.word(v, &join(path, "on_error"), ON_ERROR, &[], UNSUPPORTED_VALUE).unwrap_or_default();
        }
        if let Some(v) = f.get("defaults") {
            let at = join(path, "defaults");
            match &v.value {
                Node::Map(_) => step.defaults = self.json(v, &at).as_object().cloned(),
                other => {
                    let message = format!("`defaults` precisa ser um mapa (nome da saída: valor), e é {}", describe(other));
                    self.err(NOT_A_MAP, pos(v), &at, message);
                }
            }
        }
        if let Some(v) = f.get("outputs") {
            step.outputs = self.outputs(v, &join(path, "outputs"));
        }
        let loop_fields = ["max_items", "parallel", "on_item_error", "item_id", "item_needs"];
        if let Some(v) = f.get("for_each") {
            let from = self.text(v, &join(path, "for_each")).unwrap_or_default();
            let mut each = ForEach {
                from,
                max_items: None,
                parallel: None,
                on_item_error: ItemError::Fail,
                item_id: self.field_text(f, path, "item_id"),
                item_needs: self.field_text(f, path, "item_needs"),
            };
            if let Some(v) = f.get("max_items") {
                each.max_items = self.integer(v, &join(path, "max_items"));
            }
            if let Some(v) = f.get("parallel") {
                each.parallel = self.integer(v, &join(path, "parallel"));
            }
            if let Some(v) = f.get("on_item_error") {
                let at = join(path, "on_item_error");
                each.on_item_error = self.word(v, &at, ITEM_ERRORS, &[], UNSUPPORTED_VALUE).unwrap_or_default();
            }
            step.for_each = Some(each);
        } else {
            for name in loop_fields {
                if let Some(v) = f.get(name) {
                    let message = format!("`{name}` só vale com `for_each`");
                    self.err(MISSING_FIELD, pos(v), &join(path, name), message);
                }
            }
        }
    }

    fn retry(&mut self, item: &Item, path: &str) -> Option<Retry> {
        let shape = Shape { accepted: RETRY_FIELDS, unsupported: &[], foreign: &[], extensions: false };
        let f = self.fields(item, path, &shape)?;
        self.require(&f, path, &["max"]);
        let mut retry = Retry { max: 0, wait_secs: 0, factor: 1.0, max_wait_secs: None, on: Vec::new() };
        if let Some(v) = f.get("max") {
            retry.max = self.integer(v, &join(path, "max")).and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        }
        if let Some(v) = f.get("wait") {
            retry.wait_secs = self.duration(v, &join(path, "wait")).unwrap_or(0);
        }
        if let Some(v) = f.get("factor") {
            let at = join(path, "factor");
            retry.factor = match v.value {
                Node::Int(n) => n as f64,
                Node::Float(x) => x,
                ref other => {
                    self.err(WRONG_TYPE, pos(v), &at, format!("precisa ser um número, e é {}", describe(other)));
                    1.0
                }
            };
        }
        if let Some(v) = f.get("max_wait") {
            retry.max_wait_secs = self.duration(v, &join(path, "max_wait"));
        }
        if let Some(v) = f.get("on") {
            let at = join(path, "on");
            retry.on = self.list(v, &at, |p, it, ip| p.word(it, ip, RETRY_CAUSES, RETRY_CAUSES_UNSUPPORTED, UNSUPPORTED_VALUE));
        }
        Some(retry)
    }

    /// `outputs: { nome: { type, of, from, schema } }`.
    fn outputs(&mut self, item: &Item, path: &str) -> Vec<OutputDecl> {
        let Node::Map(entries) = &item.value else {
            let message = format!("`outputs` precisa ser um mapa (nome: {{ type: ... }}), e é {}", describe(&item.value));
            self.err(NOT_A_MAP, pos(item), path, message);
            return Vec::new();
        };
        self.positions.insert(path.to_owned(), pos(item));
        let mut out = Vec::new();
        for (key, value) in entries {
            let at = join(path, &key.value);
            let shape = Shape { accepted: DECL_FIELDS, unsupported: &[], foreign: &[], extensions: false };
            let Some(f) = self.fields(value, &at, &shape) else { continue };
            self.require(&f, &at, &["type"]);
            let mut decl = OutputDecl { name: key.value.clone(), kind: ValueType::Text, of: None, from: None, schema: None };
            if let Some(v) = f.get("type") {
                decl.kind = self.word(v, &join(&at, "type"), VALUE_TYPES, &["file", "secret"], UNSUPPORTED_VALUE).unwrap_or(ValueType::Text);
            }
            if let Some(v) = f.get("of") {
                decl.of = self.word(v, &join(&at, "of"), VALUE_TYPES, &["file", "secret"], UNSUPPORTED_VALUE);
            }
            decl.from = self.field_text(&f, &at, "from");
            if let Some(v) = f.get("schema") {
                if matches!(v.value, Node::Map(_)) {
                    decl.schema = Some(self.json(v, &join(&at, "schema")));
                } else {
                    let message = format!("o JSON Schema precisa ser um mapa, e é {}", describe(&v.value));
                    self.err(NOT_A_MAP, pos(v), &join(&at, "schema"), message);
                }
            }
            out.push(decl);
        }
        out
    }

    fn reduce_step(&mut self, f: &Fields, path: &str) -> ReduceStep {
        self.require(f, path, &["op"]);
        let mut step = ReduceStep {
            separator: self.field_text(f, path, "separator"),
            path: self.field_text(f, path, "path"),
            template: self.field_text(f, path, "template"),
            filter: self.field_text(f, path, "where"),
            ..ReduceStep::default()
        };
        if let Some(v) = f.get("op") {
            step.op = self.word(v, &join(path, "op"), REDUCE_OPS, &[], UNSUPPORTED_VALUE).unwrap_or_default();
        }
        if let Some(v) = f.get("from") {
            let at = join(path, "from");
            step.from = match v.value {
                Node::List(_) => self.text_list(v, &at).unwrap_or_default(),
                _ => self.text(v, &at).into_iter().collect(),
            };
        }
        step
    }

    /// O tipo do passo: o `type` escrito ou, sem ele, o que os campos dizem (`agent`, `preset`, `level`, `model` ou `prompt` é passo de
    /// agent; `message`, confirmação; `op`, redutor; `tool`, ferramenta de plugin).
    fn step_kind(&mut self, item: &Item, path: &str) -> Option<Kind> {
        let Node::Map(entries) = &item.value else {
            let message = format!("precisa ser um mapa (chave: valor), e é {}", describe(&item.value));
            self.err(NOT_A_MAP, pos(item), path, message);
            return None;
        };
        let value = |key: &str| entries.iter().find(|(k, _)| k.value == key).map(|(_, v)| v);
        if let Some(ty) = value("type") {
            let at = join(path, "type");
            return self.word(ty, &at, STEP_TYPES, STEP_TYPES_UNSUPPORTED, UNSUPPORTED_VALUE);
        }
        if ["agent", "preset", "level", "model", "prompt"].iter().any(|k| value(k).is_some()) {
            return Some(Kind::Agent);
        }
        if value("message").is_some() {
            return Some(Kind::Confirm);
        }
        if value("op").is_some() {
            return Some(Kind::Reduce);
        }
        if value("url").is_some() {
            return Some(Kind::Http);
        }
        if value("run").is_some() {
            return Some(Kind::Command);
        }
        if value("tool").is_some() {
            return Some(Kind::Tool);
        }
        self.err(STEP_WITHOUT_KIND, pos(item), path, "não dá para saber o tipo do passo");
        None
    }

    fn agent_step(&mut self, f: &Fields, path: &str) -> AgentStep {
        self.require(f, path, &["prompt"]);
        let mut step = AgentStep {
            preset: self.field_text(f, path, "preset"),
            level: self.field_text(f, path, "level"),
            model: self.field_text(f, path, "model"),
            effort: self.field_text(f, path, "effort"),
            prompt: self.field_text(f, path, "prompt").unwrap_or_default(),
            machine: self.field_text(f, path, "machine"),
            machine_project: self.field_text(f, path, "machine_project"),
            ..AgentStep::default()
        };
        if let Some(v) = f.get("skills") {
            step.skills = self.text_list(v, &join(path, "skills")).unwrap_or_default();
        }
        if let Some(v) = f.get("agent") {
            step.agent = self.word(v, &join(path, "agent"), AGENTS, AGENTS_UNSUPPORTED, UNSUPPORTED_AGENT);
        }
        step.permission = self.permission(f, path);
        if let Some(v) = f.get("timeout") {
            step.timeout_secs = self.duration(v, &join(path, "timeout"));
        }
        if let Some(v) = f.get("worktree") {
            step.worktree = self.boolean(v, &join(path, "worktree"));
        }
        if let Some(v) = f.get("attachments") {
            step.attachments = self.boolean(v, &join(path, "attachments"));
        }
        if let Some(v) = f.get("output") {
            step.output = self.output(v, &join(path, "output"));
        }
        step.review = f.get("review").and_then(|v| self.review(v, &join(path, "review")));
        step
    }

    /// `review: { level, prompt, rounds, on_reject, confirm... }`.
    fn review(&mut self, item: &Item, path: &str) -> Option<ReviewSpec> {
        let shape = Shape { accepted: REVIEW_FIELDS, unsupported: &[], foreign: &[], extensions: false };
        let f = self.fields(item, path, &shape)?;
        let mut review = ReviewSpec {
            level: self.field_text(&f, path, "level"),
            preset: self.field_text(&f, path, "preset"),
            model: self.field_text(&f, path, "model"),
            effort: self.field_text(&f, path, "effort"),
            prompt: self.field_text(&f, path, "prompt"),
            rounds: f.get("rounds").and_then(|v| self.integer(v, &join(path, "rounds"))),
            timeout_secs: f.get("timeout").and_then(|v| self.duration(v, &join(path, "timeout"))),
            confirm: f.get("confirm").and_then(|v| self.boolean(v, &join(path, "confirm"))).unwrap_or_default(),
            ..ReviewSpec::default()
        };
        if let Some(v) = f.get("agent") {
            review.agent = self.word(v, &join(path, "agent"), AGENTS, AGENTS_UNSUPPORTED, UNSUPPORTED_AGENT);
        }
        if let Some(v) = f.get("on_reject") {
            review.on_reject = self.word(v, &join(path, "on_reject"), REVIEW_REJECT, &[], UNSUPPORTED_VALUE).unwrap_or_default();
        }
        Some(review)
    }

    /// O passo `type: http`.
    fn http_step(&mut self, f: &Fields, path: &str) -> HttpStep {
        self.require(f, path, &["url"]);
        let mut step = HttpStep { url: self.field_text(f, path, "url").unwrap_or_default(), ..HttpStep::default() };
        if let Some(v) = f.get("method") {
            let at = join(path, "method");
            if let Some(word) = self.text(v, &at) {
                let upper = word.to_ascii_uppercase();
                match HttpMethod::ALL.iter().find(|(name, _)| *name == upper) {
                    Some((_, method)) => step.method = *method,
                    None => {
                        let names: Vec<&str> = HttpMethod::ALL.iter().map(|(n, _)| *n).collect();
                        let message = format!("método desconhecido `{word}` (aceitos: {})", names.join(", "));
                        self.err(UNKNOWN_VALUE, pos(v), &at, message);
                    }
                }
            }
        }
        if let Some(v) = f.get("headers") {
            step.headers = self.text_map(v, &join(path, "headers"));
        }
        if let Some(v) = f.get("body") {
            step.body = match &v.value {
                Node::Map(_) | Node::List(_) => Some(HttpBody::Json(self.json(v, &join(path, "body")))),
                _ => self.text(v, &join(path, "body")).map(HttpBody::Text),
            };
        }
        step.timeout_secs = f.get("timeout").and_then(|v| self.duration(v, &join(path, "timeout")));
        step.max_response = f.get("max_response").and_then(|v| self.size(v, &join(path, "max_response")));
        if let Some(v) = f.get("expect") {
            let at = join(path, "expect");
            step.expect = self.list(v, &at, |p, it, ip| {
                let n = p.integer(it, ip)?;
                let status = u16::try_from(n).ok().filter(|s| (100..=599).contains(s));
                if status.is_none() {
                    p.err(INVALID_NUMBER, pos(it), ip, format!("o status `{n}` não está entre 100 e 599"));
                }
                status
            });
        }
        if let Some(v) = f.get("allow_private") {
            step.allow_private = self.boolean(v, &join(path, "allow_private")).unwrap_or_default();
        }
        step.permission = self.permission(f, path);
        step.effects = f.get("effects").and_then(|v| self.effects(v, &join(path, "effects")));
        step
    }

    /// O passo `type: command`.
    fn command_step(&mut self, f: &Fields, path: &str) -> CommandStep {
        self.require(f, path, &["run"]);
        let mut step = CommandStep {
            run: f.get("run").and_then(|v| self.text_list(v, &join(path, "run"))).unwrap_or_default(),
            worktree: self.field_text(f, path, "worktree"),
            ..CommandStep::default()
        };
        if let Some(v) = f.get("env") {
            step.env = self.text_map(v, &join(path, "env"));
        }
        step.timeout_secs = f.get("timeout").and_then(|v| self.duration(v, &join(path, "timeout")));
        step.max_output = f.get("max_output").and_then(|v| self.size(v, &join(path, "max_output")));
        step.permission = self.permission(f, path);
        step.effects = f.get("effects").and_then(|v| self.effects(v, &join(path, "effects")));
        step
    }

    fn permission(&mut self, f: &Fields, path: &str) -> Permission {
        match f.get("permission") {
            Some(v) if matches!(&v.value, Node::Text(word) if OLD_FULL.contains(&word.as_str())) => Permission::Full,
            Some(v) => self.word(v, &join(path, "permission"), PERMISSIONS, &[], UNSUPPORTED_VALUE).unwrap_or_default(),
            None => Permission::default(),
        }
    }

    /// `effects: { network, external_writes, files }`.
    fn effects(&mut self, item: &Item, path: &str) -> Option<Effects> {
        let shape = Shape { accepted: EFFECTS_FIELDS, unsupported: &[], foreign: &[], extensions: false };
        let f = self.fields(item, path, &shape)?;
        let mut effects = Effects::default();
        if let Some(v) = f.get("network") {
            effects.network = self.text_list(v, &join(path, "network")).unwrap_or_default();
        }
        if let Some(v) = f.get("external_writes") {
            let at = join(path, "external_writes");
            if let Node::Map(entries) = &v.value {
                self.positions.insert(at.clone(), pos(v));
                for (key, value) in entries {
                    let actions = self.text_list(value, &join(&at, &key.value)).unwrap_or_default();
                    if effects.external_writes.insert(key.value.clone(), actions).is_some() {
                        self.err(DUPLICATE_FIELD, pos_of(&key.referenced), &at, format!("serviço `{}` repetido", key.value));
                    }
                }
            } else {
                let message = format!("precisa ser um mapa (serviço: [ações]), e é {}", describe(&v.value));
                self.err(NOT_A_MAP, pos(v), &at, message);
            }
        }
        if let Some(v) = f.get("files") {
            effects.files = self.word(v, &join(path, "files"), FILE_ACCESS, &[], UNSUPPORTED_VALUE).unwrap_or_default();
        }
        Some(effects)
    }

    /// Um mapa de nome para texto (`headers`, `env`), sem nome repetido.
    fn text_map(&mut self, item: &Item, path: &str) -> std::collections::BTreeMap<String, String> {
        let mut out = std::collections::BTreeMap::new();
        let Node::Map(entries) = &item.value else {
            let message = format!("precisa ser um mapa (nome: valor), e é {}", describe(&item.value));
            self.err(NOT_A_MAP, pos(item), path, message);
            return out;
        };
        self.positions.insert(path.to_owned(), pos(item));
        for (key, value) in entries {
            let at = join(path, &key.value);
            self.positions.insert(at.clone(), pos(value));
            let Some(text) = self.text(value, &at) else { continue };
            if out.insert(key.value.clone(), text).is_some() {
                self.err(DUPLICATE_FIELD, pos_of(&key.referenced), &at, format!("`{}` repetido", key.value));
            }
        }
        out
    }

    /// Um tamanho: inteiro em bytes ou texto com `B`, `KiB` ou `MiB`.
    fn size(&mut self, item: &Item, path: &str) -> Option<u64> {
        let parsed = match &item.value {
            Node::Int(n) => u64::try_from(*n).ok().filter(|n| *n > 0),
            Node::Text(text) => parse_size(text),
            _ => None,
        };
        if parsed.is_none() {
            let shown = match &item.value {
                Node::Text(t) => t.clone(),
                Node::Int(n) => n.to_string(),
                other => describe(other).to_owned(),
            };
            self.err(INVALID_SIZE, pos(item), path, format!("tamanho inválido `{shown}`"));
        }
        parsed
    }

    fn output(&mut self, item: &Item, path: &str) -> Output {
        let shape = Shape { accepted: OUTPUT_FIELDS, unsupported: &[OUTPUT_UNSUPPORTED], foreign: &[], extensions: false };
        let mut output = Output::default();
        let Some(f) = self.fields(item, path, &shape) else {
            return output;
        };
        if let Some(v) = f.get("format") {
            output.format = self.word(v, &join(path, "format"), FORMATS, &[], UNSUPPORTED_VALUE).unwrap_or_default();
        }
        if let Some(v) = f.get("schema") {
            let at = join(path, "schema");
            if matches!(v.value, Node::Map(_)) {
                output.schema = Some(self.json(v, &at));
            } else {
                let message = format!("o JSON Schema precisa ser um mapa, e é {}", describe(&v.value));
                self.err(NOT_A_MAP, pos(v), &at, message);
            }
        }
        if let Some(v) = f.get("max_chars") {
            let at = join(path, "max_chars");
            if let Some(n) = self.integer(v, &at) {
                output.max_chars = u32::try_from(n).ok().filter(|n| *n > 0);
                if output.max_chars.is_none() {
                    self.err(INVALID_NUMBER, pos(v), &at, format!("`{n}` não é um teto válido"));
                }
            }
        }
        if let Some(v) = f.get("corrections") {
            output.corrections = self.integer(v, &join(path, "corrections"));
        }
        output
    }

    /// O passo `tool`: `tool`, `inputs` (argumento: texto com referências, número ou booleano) e `timeout`.
    fn tool_step(&mut self, f: &Fields, path: &str) -> ToolStep {
        self.require(f, path, &["tool"]);
        let mut step = ToolStep { tool: self.field_text(f, path, "tool").unwrap_or_default(), ..ToolStep::default() };
        if let Some(v) = f.get("timeout") {
            step.timeout_secs = self.duration(v, &join(path, "timeout"));
        }
        if let Some(v) = f.get("inputs") {
            let at = join(path, "inputs");
            let Node::Map(entries) = &v.value else {
                let message = format!("`inputs` precisa ser um mapa (argumento: valor), e é {}", describe(&v.value));
                self.err(NOT_A_MAP, pos(v), &at, message);
                return step;
            };
            self.positions.insert(at.clone(), pos(v));
            let mut seen = HashSet::new();
            for (key, value) in entries {
                let field = join(&at, &key.value);
                if !seen.insert(key.value.as_str()) {
                    self.err(DUPLICATE_FIELD, pos_of(&key.referenced), &field, format!("entrada `{}` repetida", key.value));
                    continue;
                }
                self.positions.insert(field.clone(), pos(value));
                let json = match &value.value {
                    Node::Text(s) => serde_json::Value::String(s.clone()),
                    Node::Int(_) | Node::Float(_) | Node::Bool(_) => self.json(value, &field),
                    other => {
                        let message = format!("a entrada precisa ser texto, número ou booleano, e é {}", describe(other));
                        self.err(WRONG_TYPE, pos(value), &field, message);
                        continue;
                    }
                };
                step.inputs.push((key.value.clone(), json));
            }
        }
        step
    }

    /// Um valor do YAML como JSON. A chave repetida é erro, como nos campos do próprio formato.
    fn json(&mut self, item: &Item, path: &str) -> serde_json::Value {
        use serde_json::Value;
        match &item.value {
            Node::Null => Value::Null,
            Node::Bool(b) => Value::Bool(*b),
            Node::Int(n) => Value::from(*n),
            Node::Float(x) => serde_json::Number::from_f64(*x).map(Value::Number).unwrap_or(Value::Null),
            Node::Text(s) => Value::String(s.clone()),
            Node::List(items) => Value::Array(items.iter().enumerate().map(|(i, item)| self.json(item, &format!("{path}[{i}]"))).collect()),
            Node::Map(entries) => {
                let mut map = serde_json::Map::new();
                for (key, value) in entries {
                    let at = join(path, &key.value);
                    let value = self.json(value, &at);
                    if map.insert(key.value.clone(), value).is_some() {
                        self.err(DUPLICATE_FIELD, pos_of(&key.referenced), &at, format!("campo `{}` repetido", key.value));
                    }
                }
                Value::Object(map)
            }
        }
    }

    fn confirm_step(&mut self, f: &Fields, path: &str) -> ConfirmStep {
        self.require(f, path, &["message"]);
        let mut step = ConfirmStep {
            message: self.field_text(f, path, "message").unwrap_or_default(),
            reviews: self.field_text(f, path, "reviews"),
            ..ConfirmStep::default()
        };
        if let Some(v) = f.get("on_reject") {
            let at = join(path, "on_reject");
            step.on_reject = self.word(v, &at, ON_REJECT, &["escalate"], UNSUPPORTED_VALUE).unwrap_or_default();
        }
        step
    }
}

/// Um prazo como `90s`, `30m`, `2h`, `1d` ou `1h30m`, em segundos. Só números inteiros; zero não vale.
pub(crate) fn parse_duration(text: &str) -> Option<u64> {
    let mut total: u64 = 0;
    let mut rest = text.trim();
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        if digits == 0 {
            return None;
        }
        let n: u64 = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        let unit_len = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
        let factor = match &rest[..unit_len] {
            "s" => 1,
            "m" => 60,
            "h" => 3600,
            "d" => 86_400,
            _ => return None,
        };
        total = total.checked_add(n.checked_mul(factor)?)?;
        rest = &rest[unit_len..];
    }
    (total > 0).then_some(total)
}

/// Um tamanho como `4096`, `512KiB` ou `4MiB`, em bytes. Zero não vale.
pub fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let digits = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let n: u64 = text[..digits].parse().ok()?;
    let factor = match text[digits..].trim() {
        "" | "B" => 1,
        "KiB" => 1024,
        "MiB" => 1024 * 1024,
        _ => return None,
    };
    n.checked_mul(factor).filter(|n| *n > 0)
}

/// A opção mais parecida com `got`, se houver uma clara: distância de edição (com troca de letras vizinhas contando
/// como uma) até um terço do tamanho, entre 1 e 3, sem diferenciar maiúsculas. Empate não sugere nada.
pub(crate) fn suggest<'a>(got: &str, options: &[&'a str]) -> Option<&'a str> {
    let got = got.trim();
    if got.is_empty() || got.chars().count() > MAX_SUGGEST_CHARS {
        return None;
    }
    let low: Vec<char> = got.to_lowercase().chars().collect();
    let mut best: Option<(&str, usize)> = None;
    let mut tie = false;
    for option in options {
        let candidate: Vec<char> = option.to_lowercase().chars().collect();
        let d = edit_distance(&low, &candidate);
        if d > (low.len().max(candidate.len()) / 3).clamp(1, 3) {
            continue;
        }
        match best {
            Some((_, b)) if d > b => {}
            Some((_, b)) if d == b => tie = true,
            _ => {
                best = Some((option, d));
                tie = false;
            }
        }
    }
    if tie { None } else { best.map(|(o, _)| o) }
}

/// Distância de edição com troca de vizinhas (Damerau-Levenshtein, alinhamento ótimo).
fn edit_distance(a: &[char], b: &[char]) -> usize {
    let mut prev2 = vec![0; b.len() + 1];
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cur[j] = cur[j].min(prev2[j - 2] + 1);
            }
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um workflow do formato completo, só com os campos do subconjunto.
    const VALIDO: &str = r#"version: 3
name: revisar-pr
title: Revisar um PR
description: Lê o diff e escreve a revisão.
inputs:
  - id: foco
    prompt: No que prestar atenção?
    type: choice
    choices: [segurança, desempenho]
    default: segurança
  - id: detalhado
    type: bool
    default: false
limits:
  max_duration: 1h30m
  max_parallel: 2
steps:
  - id: ler
    agent: claude
    model: sonnet
    effort: high
    prompt: |
      Leia o diff com foco em {{ inputs.foco }}.
      {{ git.diff }}
    output:
      format: json
      schema:
        type: object
        required: [achados]
      max_chars: 20000
    timeout: 10m
  - id: revisar
    agent: antigravity
    permission: edit
    worktree: true
    needs: [ler]
    prompt: "Revise: {{ steps.ler.json.achados }}"
  - id: aprovar
    type: confirm
    message: Publicar a revisão?
    reviews: revisar
    needs: [revisar]
"#;

    fn erros(src: &str) -> Vec<Diagnostic> {
        parse(src).expect_err("devia recusar")
    }

    fn um_erro(src: &str) -> Diagnostic {
        let ds = erros(src);
        assert_eq!(ds.len(), 1, "{ds:#?}");
        ds.into_iter().next().unwrap()
    }

    #[test]
    fn workflow_valido_do_formato_completo_passa() {
        let w = parse(VALIDO).unwrap();
        assert_eq!(w.version, 3);
        assert_eq!(w.name, "revisar-pr");
        assert_eq!(w.inputs.len(), 2);
        assert_eq!(w.inputs[0].kind, InputKind::Choice);
        assert_eq!(w.inputs[0].choices, ["segurança", "desempenho"]);
        assert_eq!(w.inputs[1].default.as_deref(), Some("false"));
        assert_eq!(w.limits.max_duration_secs, Some(5400));
        assert_eq!(w.limits.parallel(), 2);
        assert_eq!(w.steps.len(), 3);

        let ler = w.steps[0].agent().unwrap();
        assert_eq!(ler.agent, Some(AgentKind::ClaudeCode));
        assert_eq!(ler.permission, Permission::ReadOnly, "o padrão é só leitura");
        assert_eq!(ler.output.format, OutputFormat::Json);
        assert_eq!(ler.output.schema.as_ref().unwrap()["required"][0], "achados");
        assert_eq!(ler.output.max_chars, Some(20_000));
        assert_eq!(ler.timeout_secs, Some(600));
        assert!(w.steps[0].needs.is_none());

        let revisar = w.steps[1].agent().unwrap();
        assert_eq!(revisar.agent, Some(AgentKind::Agy), "antigravity é o agy");
        assert_eq!(revisar.permission.autonomy(), crate::model::Autonomy::Full, "edit vale full (ADR 0050)");
        assert_eq!(revisar.worktree, Some(true));
        assert_eq!(w.steps[1].needs.as_deref(), Some(&["ler".to_owned()][..]));

        let aprovar = w.steps[2].confirm().unwrap();
        assert_eq!(aprovar.reviews.as_deref(), Some("revisar"));
        assert_eq!(aprovar.on_reject, OnReject::Fail);

        assert_eq!(w.pos("steps[1].prompt"), Pos { line: 37, col: 13 });
        assert_eq!(w.pos("steps[1].prompt.qualquer"), w.pos("steps[1].prompt"), "cai no campo de cima");
    }

    #[test]
    fn campo_errado_sugere_o_certo_com_linha_e_coluna() {
        let src = "version: 3\nname: x\nsteps:\n  - id: a\n    agent: codex\n    prompt: oi\n    modle: opus\n";
        let d = um_erro(src);
        assert_eq!(d.code, "unknown_field");
        assert_eq!((d.line, d.col), (7, 5));
        assert_eq!(d.path, "steps[0].modle");
        assert!(d.message.contains("você quis dizer `model`"), "{}", d.message);
        assert_eq!(d.fix, "Troque por `model`.");
    }

    #[test]
    fn campo_sem_parecido_nao_inventa_sugestao() {
        let d = um_erro("version: 3\nname: x\nsteps: []\nxyzzy: 1\n");
        assert_eq!(d.code, "unknown_field");
        assert!(!d.message.contains("quis dizer"), "{}", d.message);
    }

    #[test]
    fn campo_nao_suportado_diz_o_nome() {
        let src = "version: 3\nname: x\nsteps:\n  - id: a\n    agent: codex\n    prompt: oi\n    cache: on\n";
        let d = um_erro(src);
        assert_eq!(d.code, "unsupported_field");
        assert_eq!((d.line, d.col), (7, 5));
        assert!(d.message.contains("`cache` ainda não é suportado"), "{}", d.message);

        let d = um_erro("version: 3\nname: x\nsteps: []\nworkspaces: {}\n");
        assert_eq!(d.code, "unsupported_field");
        assert!(d.message.contains("`workspaces`"));

        let d = um_erro("version: 3\nname: x\nsteps:\n  - id: a\n    type: mcp-tool\n");
        assert_eq!(d.code, "unsupported_value");
        assert!(d.message.contains("`mcp-tool`"));
    }

    #[test]
    fn passos_http_e_command() {
        let src = r#"version: 3
name: x
steps:
  - id: chamar
    type: http
    method: post
    url: "https://api.github.com/x"
    headers: { Authorization: "Bearer {{ secrets.gh }}" }
    body: { a: 1 }
    timeout: 1m
    max_response: 512KiB
    expect: [200, 201]
    allow_private: false
    permission: edit
    effects:
      network: [api.github.com]
      external_writes: { github: [pr.comment] }
  - id: rodar
    run: [cargo, fmt]
    env: { RUST_LOG: info }
    max_output: 2048
    effects: { files: write }
"#;
        let w = parse(src).unwrap();
        let http = w.steps[0].http().unwrap();
        assert_eq!(http.method, HttpMethod::Post);
        assert_eq!(http.headers["Authorization"], "Bearer {{ secrets.gh }}");
        assert_eq!(http.body, Some(HttpBody::Json(serde_json::json!({ "a": 1 }))));
        assert_eq!((http.timeout_secs, http.max_response), (Some(60), Some(512 * 1024)));
        assert_eq!(http.expect, [200, 201]);
        assert_eq!(http.permission, Permission::Full);
        let effects = http.effects.as_ref().unwrap();
        assert_eq!(effects.external_writes["github"], ["pr.comment"]);
        assert!(effects.writes());
        let command = w.steps[1].command().unwrap();
        assert_eq!(command.run, ["cargo", "fmt"]);
        assert_eq!(command.max_output, Some(2048));
        assert_eq!(command.effects.as_ref().unwrap().files, FileAccess::Write);

        // Campo de outro tipo de passo, tamanho inválido, status fora da faixa e método desconhecido.
        let d = um_erro("version: 3\nname: x\nsteps:\n  - id: a\n    run: [ls]\n    url: https://x.com\n");
        assert_eq!(d.code, "wrong_step_field");
        assert!(d.message.contains("`run` é de passo `command`"), "{}", d.message);
        let d = um_erro("version: 3\nname: x\nsteps:\n  - id: a\n    agent: codex\n    prompt: oi\n    effects: {}\n");
        assert_eq!(d.code, "wrong_step_field");
        assert_eq!(um_erro("version: 3\nname: x\nsteps:\n  - {id: a, run: [ls], max_output: 4GB}\n").code, "invalid_size");
        assert_eq!(um_erro("version: 3\nname: x\nsteps:\n  - {id: a, url: \"https://x.com\", expect: [99]}\n").code, "invalid_number");
        assert_eq!(um_erro("version: 3\nname: x\nsteps:\n  - {id: a, url: \"https://x.com\", method: FETCH}\n").code, "unknown_value");
        assert_eq!(parse_size("4MiB"), Some(4 << 20));
        assert_eq!(parse_size("0"), None);
    }

    #[test]
    fn opencode_e_kiro_sao_recusados() {
        for cli in ["opencode", "kiro"] {
            let src = format!("version: 3\nname: x\nsteps:\n  - id: a\n    agent: {cli}\n    prompt: oi\n");
            let d = um_erro(&src);
            assert_eq!(d.code, "unsupported_agent", "{cli}");
            assert_eq!((d.line, d.col), (5, 12));
        }
        let d = um_erro("version: 3\nname: x\nsteps:\n  - id: a\n    agent: codx\n    prompt: oi\n");
        assert_eq!(d.code, "unknown_value");
        assert_eq!(d.fix, "Troque por `codex`.");
    }

    #[test]
    fn arquivo_grande_e_recusado_antes_de_ler() {
        let src = format!("version: 3\nname: x\nsteps: []\ndescription: \"{}\"\n", "a".repeat(MAX_FILE_BYTES));
        let d = um_erro(&src);
        assert_eq!(d.code, "file_too_big");
    }

    #[test]
    fn estrutura_funda_demais_e_recusada() {
        let mut src = String::from("version: 3\nname: x\nsteps:\n  - id: a\n    agent: codex\n    prompt: oi\n    output:\n      schema:\n");
        for depth in 0..MAX_DEPTH {
            src.push_str(&format!("{}n{depth}:\n", "  ".repeat(depth + 4)));
        }
        assert_eq!(um_erro(&src).code, "too_deep");
    }

    #[test]
    fn ancora_alias_e_varios_documentos_sao_recusados() {
        assert_eq!(um_erro("version: 3\nname: &n x\nsteps: []\n").code, "yaml_feature");
        assert_eq!(um_erro("version: 3\nname: x\nsteps: []\n---\nversion: 3\n").code, "yaml_feature");
        assert_eq!(um_erro("version: 3\nname: !t x\nsteps: []\n").code, "yaml_invalid");
        assert_eq!(um_erro("version: 3\nname: [x\n").code, "yaml_invalid");
    }

    #[test]
    fn tipos_e_campos_obrigatorios() {
        let d = um_erro("version: 3\nname: 1.0\nsteps: []\n");
        assert_eq!(d.code, "text_needs_quotes");
        assert_eq!((d.line, d.col), (2, 7));

        let d = um_erro("version: 1\nname: x\nsteps: []\n");
        assert_eq!(d.code, "unsupported_version");

        let ds = erros("name: x\n");
        assert_eq!(ds.iter().map(|d| d.code).collect::<Vec<_>>(), ["missing_field", "missing_field"]);

        let d = um_erro("version: 3\nname: x\nname: y\nsteps: []\n");
        assert_eq!((d.code, d.line), ("duplicate_field", 3));

        let schema = "version: 3\nname: x\nsteps:\n  - id: a\n    prompt: oi\n    output:\n      format: json\n      schema:\n        properties:\n          nota: {type: number}\n          nota: {type: string}\n";
        let d = um_erro(schema);
        assert_eq!((d.code, d.line, d.path.as_str()), ("duplicate_field", 11, "steps[0].output.schema.properties.nota"));

        assert_eq!(um_erro("").code, "empty_file");
        assert_eq!(um_erro("version: 3\nname: x\nsteps:\n  - id: a\n").code, "step_without_kind");
        for campo in ["agent: codex", "level: strong"] {
            assert_eq!(um_erro(&format!("version: 3\nname: x\nsteps:\n  - id: a\n    {campo}\n")).code, "missing_field", "{campo}");
        }
    }

    #[test]
    fn campo_do_outro_tipo_de_passo_diz_de_qual_e() {
        let d = um_erro("version: 3\nname: x\nsteps:\n  - id: a\n    type: confirm\n    message: ok?\n    prompt: oi\n");
        assert_eq!(d.code, "wrong_step_field");
        assert!(d.message.contains("passo `agent`"), "{}", d.message);
    }

    #[test]
    fn junta_todos_os_problemas_na_ordem_do_arquivo() {
        let src = "version: 3\nname: x\nlimits:\n  max_credits: 3\nsteps:\n  - id: a\n    agent: kiro\n    prompt: oi\n    timeout: 10\n";
        let ds = erros(src);
        assert_eq!(
            ds.iter().map(|d| (d.code, d.line)).collect::<Vec<_>>(),
            [("unsupported_field", 4), ("unsupported_agent", 7), ("invalid_duration", 9)]
        );
    }

    #[test]
    fn prazos() {
        assert_eq!(parse_duration("90s"), Some(90));
        assert_eq!(parse_duration("1h30m"), Some(5400));
        assert_eq!(parse_duration("2d"), Some(172_800));
        for ruim in ["", "0s", "10", "1.5h", "m", "10x", "-1s"] {
            assert_eq!(parse_duration(ruim), None, "{ruim}");
        }
    }

    #[test]
    fn sugestao_so_quando_ha_uma_clara() {
        assert_eq!(suggest("promt", AGENT_FIELDS), Some("prompt"));
        assert_eq!(suggest("nedes", AGENT_FIELDS), Some("needs"));
        assert_eq!(suggest("NAME", AGENT_FIELDS), Some("name"));
        assert_eq!(suggest("banana", AGENT_FIELDS), None);
        assert_eq!(suggest(&"a".repeat(50), AGENT_FIELDS), None);
    }

    #[test]
    fn controle_de_fluxo_e_reduce_sao_lidos() {
        let src = "version: 3\nname: x\nsteps:\n  - id: listar\n    agent: codex\n    prompt: liste\n    output: {format: json}\n    outputs:\n      pacotes: {type: list, of: text, from: itens}\n  - id: doc\n    agent: claude\n    needs: [listar]\n    when: \"steps.listar.outputs.pacotes != []\"\n    for_each: \"{{ steps.listar.outputs.pacotes }}\"\n    max_items: 60\n    parallel: 2\n    on_item_error: drop\n    retry: {max: 2, wait: 10s, factor: 3, max_wait: 2m, on: [transient]}\n    on_error: default\n    defaults: {result: []}\n    prompt: \"Resuma {{ item }}\"\n  - id: juntar\n    type: reduce\n    needs: [doc]\n    op: concat\n    from: \"{{ steps.doc.outputs.result }}\"\n    separator: \"\\n\\n\"\n";
        let w = parse(src).unwrap();
        let listar = &w.steps[0];
        assert_eq!(listar.outputs[0].kind, ValueType::List);
        assert_eq!(listar.outputs[0].of, Some(ValueType::Text));
        assert_eq!(listar.outputs[0].from.as_deref(), Some("itens"));
        let doc = &w.steps[1];
        let each = doc.for_each.as_ref().unwrap();
        assert_eq!((each.max_items, each.parallel, each.on_item_error), (Some(60), Some(2), ItemError::Drop));
        let retry = doc.retry.as_ref().unwrap();
        assert_eq!((retry.max, retry.wait_secs, retry.max_wait_secs, retry.on.clone()), (2, 10, Some(120), vec![RetryCause::Transient]));
        assert_eq!((retry.wait(1), retry.wait(2), retry.wait(3)), (10, 30, 90));
        assert_eq!(doc.on_error, OnError::Default);
        assert!(doc.when.is_some() && doc.defaults.is_some());
        let reduce = w.steps[2].reduce().unwrap();
        assert_eq!((reduce.op, reduce.from.len(), reduce.separator.as_deref()), (ReduceOp::Concat, 1, Some("\n\n")));
    }



    #[test]
    fn controle_de_fluxo_com_erro() {
        let d = um_erro("version: 3\nname: x\nsteps:\n  - id: a\n    agent: codex\n    prompt: oi\n    retry: {max: 1, on: [stalled]}\n");
        assert_eq!(d.code, "unsupported_value");
        let d = um_erro("version: 3\nname: x\nsteps:\n  - id: a\n    agent: codex\n    prompt: oi\n    max_items: 3\n");
        assert!(d.message.contains("só vale com `for_each`"), "{}", d.message);
        let d = um_erro("version: 3\nname: x\nsteps:\n  - id: a\n    type: reduce\n    op: somar\n");
        assert_eq!(d.code, "unknown_value");
        let d = um_erro("version: 3\nname: x\nsteps:\n  - id: a\n    type: reduce\n    op: count\n    prompt: oi\n");
        assert_eq!(d.code, "wrong_step_field");
        let d = um_erro("version: 3\nname: x\nsteps:\n  - id: a\n    agent: codex\n    prompt: oi\n    outputs:\n      n: {type: file}\n");
        assert_eq!(d.code, "unsupported_value");
    }
}
