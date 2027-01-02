//! Validação de um workflow já lido: as regras que cruzam campos.
//!
//! - nomes e ids no formato, ids únicos, teto de passos e de entradas;
//! - `needs` só com passos que existem, sem o próprio passo e sem ciclo ([`Graph`]);
//! - os textos (`prompt`, `message`) escritos certo, citando só entradas declaradas e só passos que rodam **antes**
//!   no grafo (dependência direta ou indireta); `steps.x.json` só de passo com `output.format: json`;
//! - entradas coerentes (`choice` com opções, padrão entre elas) e `limits.max_parallel` de 1 a [`MAX_PARALLEL`];
//! - o comando da conversa (`command`): nome curto e as entradas que ele preenche, sem sobrar uma obrigatória sem valor;
//! - o controle de fluxo: `when` legível e citando só passos anteriores, `retry` nos tetos, `on_error:
//!   default` com `defaults`, `outputs` com nomes e tipos coerentes, `for_each` com `max_items` e uma referência só, e
//!   o `reduce` com os campos que a operação pede; `item` só num passo com `for_each` (ou no `where` do `filter`);
//! - o passo `tool`: nome `<plugin>__<ferramenta>`, argumentos com nome simples e textos escritos certo;
//! - a pasta de cada passo ([`super::place`]): quem recebe mais de um trabalho isolado diz onde roda, e dois passos que
//!   escrevem na mesma pasta ao mesmo tempo ganham um aviso;
//! - o passo em outra máquina (`machine`, ADR 0130): o texto é literal ou uma entrada inteira, e não leva o que não viaja (`skills`, anexos
//!   pedidos) nem escreve na pasta do projeto;
//! - os passos `http` e `command`: `effects` obrigatório, escrita (externa ou de arquivos) só com `permission: full`,
//!   host da URL literal e declarado em `effects.network`, programa literal, tetos de prazo e de tamanho, e
//!   `{{ secrets.<nome> }}` só nos cabeçalhos do `http` e no `env` do `command`.
//!
//! Cada problema sai com código estável, gravidade, conserto, linha e coluna. [`check_inputs`] confere as entradas
//! de uma execução contra o que o workflow declara e aplica os padrões.

use std::collections::{HashMap, HashSet};

use super::flow::{Condition, single_ref};
use super::interp::{Expr, Ref, Template};
use super::parse::suggest;
use super::place::{self, Place};
use super::spec::*;
use super::{Diagnostic, Rule};
use crate::model::valid_effort;

/// Passos num workflow.
pub const MAX_STEPS: usize = 50;
/// Caracteres do nome de um comando da conversa.
pub const MAX_COMMAND_NAME: usize = 32;
/// Entradas num workflow.
pub const MAX_INPUTS: usize = 50;

const INVALID_NAME: Rule =
    Rule::error("invalid_name", "Use só letras minúsculas, dígitos e hífen, começando por letra ou dígito (até 64).");
const INVALID_ID: Rule =
    Rule::error("invalid_id", "Use só letras minúsculas, dígitos e `_`, começando por letra (até 40).");
const DUPLICATE_ID: Rule = Rule::error("duplicate_id", "Dê a cada passo um id diferente.");
const DUPLICATE_INPUT: Rule = Rule::error("duplicate_input", "Dê a cada entrada um id diferente.");
const COMMAND_INVALID: Rule = Rule::error(
    "command_invalid",
    "Use em `command` um nome curto (minúsculas, dígitos e hífen, até 32) e, em `input` e `conversation`, entradas de texto deste workflow.",
);
const NO_STEPS: Rule = Rule::error("no_steps", "Acrescente ao menos um passo em `steps`.");
const TOO_MANY_STEPS: Rule = Rule::error("too_many_steps", "Divida o workflow em outros menores.");
const TOO_MANY_INPUTS: Rule = Rule::error("too_many_inputs", "Junte entradas ou divida o workflow.");
const UNKNOWN_NEED: Rule = Rule::error("unknown_need", "Cite em `needs` só ids de passos deste workflow.");
const SELF_NEED: Rule = Rule::error("self_need", "Tire o próprio passo de `needs`.");
const DUPLICATE_NEED: Rule = Rule::warning("duplicate_need", "Deixe cada passo uma vez só em `needs`.");
const CYCLE: Rule = Rule::error("cycle", "Quebre o ciclo tirando uma das dependências de `needs`.");
const MAX_PARALLEL_RANGE: Rule = Rule::error("max_parallel_range", "Use um número de 1 a 4.");
const PARALLEL_WITHOUT_NEEDS: Rule =
    Rule::hint("parallel_without_needs", "Sem `needs`, os passos rodam um por vez: tire `max_parallel` ou use `needs`.");
const MISSING_AGENT: Rule = Rule::error("missing_agent", "Diga a CLI em `agent:` ou o preset em `preset:`.");
const INVALID_LEVEL: Rule = Rule::error("invalid_level", "Use `light`, `standard` ou `strong`, ou uma referência que dê um deles.");
const LEVEL_WITH_AGENT: Rule =
    Rule::error("level_with_agent", "Deixe só o `level`, que já diz a CLI e o modelo, ou só `agent` e `model`.");
const INVALID_EFFORT: Rule = Rule::error("invalid_effort", "Use uma palavra curta, como `low`, `medium` ou `high`.");
const SCHEMA_WITHOUT_JSON: Rule =
    Rule::warning("schema_without_json", "Use `format: json` para a saída ser conferida contra o schema.");
const CORRECTIONS_RANGE: Rule = Rule::error("corrections_range", "Use um número de 0 a 5 (0 não pede correção).");
const REVIEW_INVALID: Rule = Rule::error("review_invalid", "Diga quem revisa (`level`, `agent` ou `preset`) ou use `confirm: true`, com `rounds` de 0 a 5.");
const CORRECTIONS_UNUSED: Rule =
    Rule::warning("corrections_unused", "Tire `corrections`: só a saída `json` ou com `outputs` é conferida.");
const WORKTREE_CHOICE: Rule = Rule::error(
    "worktree_choice",
    "Use `worktree: true` (uma worktree nova com tudo junto) ou `worktree: false` (a pasta do projeto, sem ver esse trabalho).",
);
const MACHINE_INVALID: Rule = Rule::error(
    "machine_invalid",
    "Escreva em `machine` o nome ou o id da máquina, ou uma entrada inteira (`{{ inputs.maquina }}`); veja o que não vale num passo de outra máquina.",
);
const SHARED_WRITES: Rule =
    Rule::warning("shared_writes", "Use `worktree: true` em cada um ou ponha um depois do outro em `needs`.");
const TEMPLATE_INVALID: Rule = Rule::error("template_invalid", "Confira as chaves `{{ }}` da referência indicada.");
const UNKNOWN_INPUT: Rule = Rule::error("unknown_input", "Declare a entrada em `inputs` ou corrija o nome.");
const UNKNOWN_STEP: Rule = Rule::error("unknown_step", "Cite só ids de passos deste workflow.");
const STEP_NOT_BEFORE: Rule =
    Rule::error("step_not_before", "Ponha o passo citado em `needs` (ou antes, num workflow sem `needs`).");
const NO_JSON: Rule = Rule::error("no_json", "Use `output.format: json` no passo citado ou cite `.output`.");
const NO_OUTPUT: Rule = Rule::error("no_output", "Cite a saída de um passo de agent.");
const UNKNOWN_REVIEWS: Rule = Rule::error("unknown_reviews", "Cite em `reviews` um passo de agent que roda antes.");
const CHOICE_WITHOUT_CHOICES: Rule = Rule::error("choice_without_choices", "Liste as opções em `choices`.");
const CHOICES_UNUSED: Rule = Rule::warning("choices_unused", "Use `type: choice` ou tire `choices`.");
const INVALID_DEFAULT: Rule = Rule::error("invalid_default", "Use como padrão um valor que a entrada aceita.");
const REQUIRED_WITH_DEFAULT: Rule =
    Rule::warning("required_with_default", "Com padrão, a entrada nunca falta: tire `required` ou o `default`.");
const WHEN_INVALID: Rule = Rule::error("when_invalid", "Confira a condição: comparações, and/or/not, aspas e funções.");
const RETRY_RANGE: Rule = Rule::error(
    "retry_range",
    "Use `max` de 1 a 10, `factor` de 1 a 10, esperas até 10m e a soma das esperas até 30m.",
);
const RETRY_NOT_AGENT: Rule = Rule::error("retry_not_agent", "Tire `retry`: só o passo de agent tenta de novo.");
const DEFAULTS_MISSING: Rule = Rule::error("defaults_missing", "Escreva `defaults:` com as saídas fixas.");
const DEFAULTS_UNUSED: Rule = Rule::warning("defaults_unused", "Use `on_error: default` ou tire `defaults`.");
const DEFAULT_UNKNOWN: Rule = Rule::error("default_unknown", "Dê padrão só às saídas que o passo tem.");
const OUTPUT_INVALID: Rule = Rule::error("output_invalid", "Corrija a saída: nome, tipo e de onde ela sai.");
const OUTPUT_HINT: Rule = Rule::warning("output_hint", "Tire o campo que não vale para este tipo de saída.");
const FOR_EACH_INVALID: Rule =
    Rule::error("for_each_invalid", "Use `for_each` num passo de agent, com uma referência só e `max_items` de 1 a 200.");
const ITEM_WITHOUT_LOOP: Rule = Rule::error("item_without_loop", "Use `item` só num passo com `for_each`.");
const REDUCE_INVALID: Rule = Rule::error("reduce_invalid", "Dê ao `reduce` os campos que a operação pede.");
const NO_OUTPUTS: Rule = Rule::error("no_outputs", "Declare a saída em `outputs` do passo citado ou corrija o nome.");
const EFFECTS_MISSING: Rule =
    Rule::error("effects_missing", "Declare em `effects:` o que o passo toca (`network`, `external_writes`, `files`).");
const EFFECTS_UNDECLARED: Rule = Rule::error("effects_undeclared", "Ponha o host da URL em `effects.network`.");
const EFFECTS_INVALID: Rule = Rule::error("effects_invalid", "Corrija o `effects` conforme o tipo do passo.");
const WRITE_NEEDS_EDIT: Rule =
    Rule::error("write_needs_edit", "Suba o passo para `permission: full` ou tire a escrita de `effects`.");
const CALL_INVALID: Rule = Rule::error("call_invalid", "Corrija o campo do passo `http`/`command` indicado.");
const CALL_LIMIT: Rule = Rule::error(
    "call_limit",
    "Use no `http` prazo até 10m e resposta até 16MiB; no `command`, prazo até 30m e saída até 16MiB.",
);
const SECRET_NOT_ALLOWED: Rule = Rule::error(
    "secret_not_allowed",
    "Use `{{ secrets.<nome> }}` só nos cabeçalhos de um `http` ou no `env` de um `command`.",
);
const ARG_FROM_STEP: Rule = Rule::warning(
    "arg_from_step",
    "Confira se o programa aceita o valor como argumento; prefira passar o dado por arquivo ou `env`.",
);
/// Cabeçalhos que o daemon monta e o passo não escreve.
const FORBIDDEN_HEADERS: [&str; 5] = ["host", "content-length", "transfer-encoding", "connection", "upgrade"];
const TOOL_INVALID: Rule = Rule::error(
    "tool_invalid",
    "Escreva a ferramenta como `<plugin>__<ferramenta>`, argumentos com nome simples e `timeout` até 2m.",
);
const INPUT_MISSING: Rule = Rule::error("input_missing", "Preencha a entrada obrigatória.");
const INPUT_UNKNOWN: Rule = Rule::error("input_unknown", "Envie só as entradas que o workflow declara.");
const INPUT_INVALID: Rule = Rule::error("input_invalid", "Envie um valor que a entrada aceita.");

/// As regras que cruzam campos. Não repete o que o parser já garante.
pub fn validate(w: &Workflow) -> Vec<Diagnostic> {
    let mut v = Validator { w, ds: Vec::new() };
    v.top();
    v.inputs();
    v.chat_command();
    let graph = Graph::build(w);
    v.steps(&graph);
    super::sort(&mut v.ds);
    v.ds
}

/// Confere as entradas de uma execução: as obrigatórias vêm, as que não existem são recusadas, `choice` e `bool`
/// só com valores aceitos. Devolve todas as entradas declaradas que têm valor, com os padrões aplicados.
pub fn check_inputs(w: &Workflow, given: &HashMap<String, String>) -> Result<HashMap<String, String>, Vec<Diagnostic>> {
    let mut ds = Vec::new();
    let mut out = HashMap::new();
    for (i, input) in w.inputs.iter().enumerate() {
        let path = format!("inputs[{i}]");
        let value = given.get(&input.id).filter(|v| !v.is_empty()).or(input.default.as_ref());
        let Some(value) = value else {
            if input.required {
                ds.push(INPUT_MISSING.at(w.pos(&path), &path, format!("falta a entrada obrigatória `{}`", input.id)));
            }
            continue;
        };
        if let Some(problem) = bad_value(input, value) {
            ds.push(INPUT_INVALID.at(w.pos(&path), &path, format!("entrada `{}`: {problem}", input.id)));
        }
        out.insert(input.id.clone(), value.clone());
    }
    let mut unknown: Vec<&String> = given.keys().filter(|k| w.input(k).is_none()).collect();
    unknown.sort();
    for id in unknown {
        ds.push(INPUT_UNKNOWN.at(Pos::NONE, "", format!("o workflow não tem a entrada `{id}`")));
    }
    if ds.is_empty() { Ok(out) } else { Err(ds) }
}

/// O que há de errado com `value` para a entrada, se houver.
fn bad_value(input: &Input, value: &str) -> Option<String> {
    match input.kind {
        InputKind::Choice if !input.choices.iter().any(|c| c == value) => {
            Some(format!("`{value}` não é uma das opções ({})", input.choices.join(", ")))
        }
        InputKind::Bool if value != "true" && value != "false" => Some(format!("`{value}` não é `true` nem `false`")),
        _ => None,
    }
}

fn valid_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// Nome de argumento de ferramenta: letra ou `_` no começo, depois letras, dígitos e `_`, até 64.
fn valid_variable(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty() && b.len() <= 64 && (b[0].is_ascii_alphabetic() || b[0] == b'_') && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    !b.is_empty()
        && b.len() <= 40
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// Nome de cabeçalho HTTP (o `token` da RFC 9110), até 64.
fn valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// Nome de variável de ambiente: letras, dígitos e `_`, sem começar por dígito, até 128.
fn valid_env_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= 128
        && !b[0].is_ascii_digit()
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

fn secret_message(name: &str) -> String {
    format!("`{{{{ secrets.{name} }}}}` só vale num cabeçalho de `http` ou no `env` de `command`")
}

/// A posição do byte `offset` de um texto cujo valor começa em `base`. A coluna só é dada na primeira linha do
/// valor; nas outras, o recuo do YAML não está no texto.
fn offset_pos(base: Pos, text: &str, offset: usize) -> Pos {
    if base.line == 0 {
        return base;
    }
    let before = &text[..offset.min(text.len())];
    let lines = before.matches('\n').count() as u32;
    if lines == 0 {
        Pos { line: base.line, col: base.col + before.chars().count() as u32 }
    } else {
        Pos { line: base.line + lines, col: 0 }
    }
}

struct Validator<'a> {
    w: &'a Workflow,
    ds: Vec<Diagnostic>,
}

impl Validator<'_> {
    fn push(&mut self, rule: Rule, path: &str, message: impl Into<String>) {
        let diagnostic = rule.at(self.w.pos(path), path, message);
        self.ds.push(diagnostic);
    }

    fn top(&mut self) {
        let w = self.w;
        if !valid_name(&w.name) {
            self.push(INVALID_NAME, "name", format!("nome inválido `{}`", w.name));
        }
        if w.steps.is_empty() {
            self.push(NO_STEPS, "steps", "o workflow não tem passos");
        }
        if w.steps.len() > MAX_STEPS {
            self.push(TOO_MANY_STEPS, "steps", format!("{} passos; o limite é {MAX_STEPS}", w.steps.len()));
        }
        if let Some(n) = w.limits.max_parallel
            && !(1..=MAX_PARALLEL as i64).contains(&n)
        {
            self.push(MAX_PARALLEL_RANGE, "limits.max_parallel", format!("`max_parallel` é {n}; use de 1 a {MAX_PARALLEL}"));
        }
        // O laço com `parallel` também respeita o `max_parallel`, com ou sem `needs`.
        let alone = |s: &Step| s.needs.is_none() && s.for_each.as_ref().is_none_or(|each| each.workers() == 1);
        if w.limits.max_parallel.is_some() && w.steps.iter().all(alone) {
            self.push(PARALLEL_WITHOUT_NEEDS, "limits.max_parallel", "`max_parallel` sem `needs` não tem efeito");
        }
    }

    fn chat_command(&mut self) {
        let w = self.w;
        let Some(command) = &w.command else { return };
        if !valid_name(&command.name) || command.name.len() > MAX_COMMAND_NAME {
            self.push(COMMAND_INVALID, "command", format!("nome de comando inválido `{}`", command.name));
        }
        let fields = [("command.input", &command.input), ("command.conversation", &command.conversation)];
        for (path, id) in fields.into_iter().filter_map(|(path, id)| Some((path, id.as_ref()?))) {
            match w.input(id) {
                None => self.push(COMMAND_INVALID, path, format!("o workflow não tem a entrada `{id}`")),
                Some(input) if !matches!(input.kind, InputKind::String | InputKind::Text) => {
                    self.push(COMMAND_INVALID, path, format!("a entrada `{id}` não é de texto"));
                }
                Some(_) => {}
            }
        }
        if command.input.is_some() && command.input == command.conversation {
            self.push(COMMAND_INVALID, "command.conversation", "o texto do comando e a conversa precisam de entradas diferentes");
        }
        let filled = |id: &String| command.input.as_ref() == Some(id) || command.conversation.as_ref() == Some(id);
        for input in w.inputs.iter().filter(|i| i.required && i.default.is_none() && !filled(&i.id)) {
            self.push(COMMAND_INVALID, "command", format!("a entrada obrigatória `{}` ficaria sem valor: dê um `default` a ela ou a cite no comando", input.id));
        }
    }

    fn inputs(&mut self) {
        let w = self.w;
        if w.inputs.len() > MAX_INPUTS {
            self.push(TOO_MANY_INPUTS, "inputs", format!("{} entradas; o limite é {MAX_INPUTS}", w.inputs.len()));
        }
        let mut seen = HashSet::new();
        for (i, input) in w.inputs.iter().enumerate() {
            let path = format!("inputs[{i}]");
            if !valid_id(&input.id) {
                self.push(INVALID_ID, &format!("{path}.id"), format!("id de entrada inválido `{}`", input.id));
            } else if !seen.insert(input.id.as_str()) {
                self.push(DUPLICATE_INPUT, &format!("{path}.id"), format!("a entrada `{}` aparece duas vezes", input.id));
            }
            match input.kind {
                InputKind::Choice if input.choices.is_empty() => {
                    self.push(CHOICE_WITHOUT_CHOICES, &path, format!("a entrada `{}` é `choice` sem opções", input.id));
                }
                InputKind::Choice => {}
                _ if !input.choices.is_empty() => {
                    self.push(CHOICES_UNUSED, &format!("{path}.choices"), "`choices` só vale em `type: choice`");
                }
                _ => {}
            }
            if let Some(default) = &input.default {
                let unchecked = input.kind == InputKind::Choice && input.choices.is_empty();
                if let Some(problem) = bad_value(input, default).filter(|_| !unchecked) {
                    self.push(INVALID_DEFAULT, &format!("{path}.default"), format!("padrão inválido: {problem}"));
                }
                if input.required {
                    self.push(REQUIRED_WITH_DEFAULT, &format!("{path}.required"), "entrada obrigatória com padrão");
                }
            }
        }
    }


    /// O nível e o esforço de um passo ou da revisão dele. `cli`: a CLI ou o modelo também foram ditos.
    fn who(&mut self, graph: &Graph, i: usize, path: &str, what: &str, (level, cli, effort): (&Option<String>, bool, &Option<String>)) {
        if let Some(level) = level {
            let at = format!("{path}.level");
            if cli {
                self.push(LEVEL_WITH_AGENT, &at, format!("{what} diz o nível e também a CLI ou o modelo"));
            }
            if level.contains("{{") {
                self.template(graph, i, &at, level, false);
            } else if level.parse::<crate::levels::ModelLevel>().is_err() {
                self.push(INVALID_LEVEL, &at, format!("nível inválido `{level}`"));
            }
        }
        if let Some(effort) = effort.as_ref().filter(|effort| !valid_effort(effort)) {
            self.push(INVALID_EFFORT, &format!("{path}.effort"), format!("esforço inválido `{effort}`"));
        }
    }

    /// O passo em outra máquina.
    fn machine(&mut self, graph: &Graph, i: usize, path: &str, agent: &AgentStep) {
        for (field, text) in [("machine", &agent.machine), ("machine_project", &agent.machine_project)] {
            let Some(text) = text.as_ref().filter(|text| text.contains("{{")) else { continue };
            let at = format!("{path}.{field}");
            self.template(graph, i, &at, text, false);
            // A máquina é conferida antes de a execução começar, quando só as entradas têm valor.
            if !matches!(single_ref(text), Ok(Ref::Input(_))) {
                self.push(MACHINE_INVALID, &at, format!("`{field}` mistura texto com referência, ou cita o que só se sabe depois"));
            }
        }
        if agent.machine().is_none() {
            if agent.machine_project.as_ref().is_some_and(|project| !project.trim().is_empty()) {
                self.push(MACHINE_INVALID, &format!("{path}.machine_project"), "`machine_project` só vale com `machine`");
            }
            return;
        }
        if agent.worktree == Some(false) && agent.writes_away() {
            self.push(MACHINE_INVALID, &format!("{path}.worktree"), "um passo que escreve em outra máquina não usa a pasta do projeto: tire `worktree: false`");
        }
        if !agent.skills.is_empty() {
            self.push(MACHINE_INVALID, &format!("{path}.skills"), "as skills daqui não vão para a outra máquina");
        }
        if agent.attachments == Some(true) {
            self.push(MACHINE_INVALID, &format!("{path}.attachments"), "os anexos do pedido não vão para a outra máquina");
        }
    }

    fn review(&mut self, graph: &Graph, i: usize, path: &str, review: &ReviewSpec) {
        if !review.has_agent() && !review.confirm {
            self.push(REVIEW_INVALID, path, "a revisão não diz quem revisa");
        }
        if !review.has_agent() && (review.prompt.is_some() || review.rounds.is_some() || review.model.is_some()) {
            self.push(REVIEW_INVALID, path, "`prompt`, `rounds` e `model` são de quem revisa, e falta dizer quem");
        }
        let cli = review.agent.is_some() || review.model.is_some();
        self.who(graph, i, path, "a revisão", (&review.level, cli, &review.effort));
        if let Some(n) = review.rounds.filter(|n| !(0..=i64::from(MAX_REVIEW_ROUNDS)).contains(n)) {
            self.push(REVIEW_INVALID, &format!("{path}.rounds"), format!("`rounds` é {n}; use de 0 a {MAX_REVIEW_ROUNDS}"));
        }
        if let Some(prompt) = &review.prompt {
            self.template(graph, i, &format!("{path}.prompt"), prompt, false);
        }
    }

    fn steps(&mut self, graph: &Graph) {
        let w = self.w;
        let mut seen = HashSet::new();
        for (i, step) in w.steps.iter().enumerate() {
            let path = format!("steps[{i}]");
            if !valid_id(&step.id) {
                self.push(INVALID_ID, &format!("{path}.id"), format!("id de passo inválido `{}`", step.id));
            } else if !seen.insert(step.id.as_str()) {
                self.push(DUPLICATE_ID, &format!("{path}.id"), format!("o id `{}` aparece em mais de um passo", step.id));
            }
            self.needs(step, &path);
            match &step.kind {
                StepKind::Agent(agent) => {
                    if agent.agent.is_none() && agent.preset.is_none() && agent.level.is_none() {
                        self.push(MISSING_AGENT, &path, format!("o passo `{}` não diz o nível, a CLI nem o preset", step.id));
                    }
                    let who = (&agent.level, agent.agent.is_some() || agent.model.is_some(), &agent.effort);
                    self.who(graph, i, &path, &format!("o passo `{}`", step.id), who);
                    if let Some(review) = &agent.review {
                        self.review(graph, i, &format!("{path}.review"), review);
                    }
                    if agent.output.schema.is_some() && agent.output.format != OutputFormat::Json {
                        let message = "`output.schema` só é conferido com `format: json`";
                        self.push(SCHEMA_WITHOUT_JSON, &format!("{path}.output.schema"), message);
                    }
                    if let Some(n) = agent.output.corrections {
                        let at = format!("{path}.output.corrections");
                        if !(0..=i64::from(MAX_CORRECTIONS)).contains(&n) {
                            self.push(CORRECTIONS_RANGE, &at, format!("`corrections` é {n}; use de 0 a {MAX_CORRECTIONS}"));
                        } else if agent.output.format == OutputFormat::Text && step.outputs.is_empty() {
                            self.push(CORRECTIONS_UNUSED, &at, "`corrections` numa saída de texto livre não tem efeito");
                        }
                    }
                    self.template(graph, i, &format!("{path}.prompt"), &agent.prompt, false);
                    self.machine(graph, i, &path, agent);
                }
                StepKind::Reduce(reduce) => self.reduce(graph, i, &path, reduce),
                StepKind::Tool(tool) => self.tool(graph, i, &path, tool),
                StepKind::Confirm(confirm) => {
                    if let Some(reviews) = &confirm.reviews {
                        let ok = w.step_index(reviews).is_some_and(|j| graph.depends_on(i, j) && w.steps[j].agent().is_some());
                        if !ok {
                            let message = format!("`reviews` cita `{reviews}`, que não é um passo de agent que roda antes");
                            self.push(UNKNOWN_REVIEWS, &format!("{path}.reviews"), message);
                        }
                    }
                    self.template(graph, i, &format!("{path}.message"), &confirm.message, false);
                }
                StepKind::Http(http) => self.http(graph, i, &path, step, http),
                StepKind::Command(command) => self.command(graph, i, &path, step, command),
            }
            self.flow(graph, i, &path, step);
        }
        self.places(graph);
        if let Some(first) = graph.cycle().first() {
            let mut ids: Vec<&str> = graph.cycle().iter().map(|j| w.steps[*j].id.as_str()).collect();
            ids.push(&w.steps[*first].id);
            let path = format!("steps[{first}].needs");
            self.push(CYCLE, &path, format!("ciclo de dependências: {}", ids.join(" → ")));
        }
    }

    /// A pasta de cada passo: quem recebe mais de um trabalho isolado diz onde roda, e quem escreve não divide a pasta
    /// com outro que escreve ao mesmo tempo.
    fn places(&mut self, graph: &Graph) {
        let w = self.w;
        let from = place::declared(w, graph);
        let places = place::places(w, graph);
        for (i, step) in w.steps.iter().enumerate() {
            let fix = match &step.kind {
                StepKind::Agent(agent) if agent.worktree.is_none() => None,
                StepKind::Command(command) if command.worktree.is_none() => {
                    Some("Cite em `worktree:` o passo em cuja worktree o comando roda.")
                }
                _ => continue,
            };
            if !place::is_ambiguous(w, &from[i]) {
                continue;
            }
            let names: Vec<String> = from[i]
                .iter()
                .map(|j| &w.steps[*j])
                .map(|s| if s.for_each.is_some() { format!("`{}`, uma por item", s.id) } else { format!("`{}`", s.id) })
                .collect();
            let path = format!("steps[{i}]");
            let message = format!("o passo `{}` vem depois de mais de uma worktree ({}) e não diz onde roda", step.id, names.join("; "));
            let d = WORKTREE_CHOICE.at(w.pos(&path), &path, message);
            self.ds.push(match fix {
                Some(fix) => d.with_fix(fix),
                None => d,
            });
        }
        if w.limits.parallel() == 1 {
            return;
        }
        // A pasta que o passo divide com outros: a do projeto ou a worktree de um passo anterior; a própria, com ninguém.
        let shared = |i: usize| match (places[i], w.steps[i].command().and_then(|c| c.worktree.as_deref())) {
            (Place::Own, _) => None,
            (Place::Project, _) => Some(None),
            (Place::Follow, Some(id)) => {
                w.step_index(id).map(|j| if places[j] == Place::Own { Some(j) } else { from[j].first().copied() })
            }
            (Place::Follow, None) => from[i].first().copied().map(Some),
        };
        let writes = |i: usize| match &w.steps[i].kind {
            StepKind::Agent(agent) => agent.permission > Permission::ReadOnly,
            StepKind::Command(command) => command.effects.as_ref().is_some_and(|e| e.files == FileAccess::Write),
            _ => false,
        };
        for (j, step) in w.steps.iter().enumerate().filter(|(j, _)| writes(*j)) {
            let path = format!("steps[{j}].worktree");
            if let Some(each) = &step.for_each
                && each.workers() > 1
                && places[j] != Place::Own
            {
                let message = format!("os itens de `{}` podem escrever ao mesmo tempo na mesma pasta", step.id);
                let fix = "Use `worktree: true` no passo (uma worktree por item) ou `parallel: 1`.";
                self.ds.push(SHARED_WRITES.at(w.pos(&path), &path, message).with_fix(fix));
            }
            for (i, other) in w.steps.iter().enumerate().filter(|(i, _)| *i != j) {
                if graph.depends_on(i, j) || graph.depends_on(j, i) {
                    continue;
                }
                if i < j && writes(i) && shared(i).is_some() && shared(i) == shared(j) {
                    let message = format!("`{}` e `{}` podem escrever ao mesmo tempo na mesma pasta", other.id, step.id);
                    self.push(SHARED_WRITES, &path, message);
                }
                // `other` leva para a worktree dele o trabalho da que `step` ainda pode estar mudando. O que escreve em outra máquina sai
                // antes ou espera (`Manager::hold_folder`).
                if places[i] == Place::Own
                    && !other.agent().is_some_and(AgentStep::writes_away)
                    && let Some(Some(copy)) = shared(j)
                    && from[i].contains(&copy)
                {
                    let source = &w.steps[copy].id;
                    let message = format!("`{}` pode escrever na worktree de `{source}` enquanto `{}` leva o trabalho dela", step.id, other.id);
                    self.push(SHARED_WRITES, &path, message);
                }
            }
        }
    }

    fn needs(&mut self, step: &Step, path: &str) {
        let w = self.w;
        let ids: Vec<&str> = w.steps.iter().map(|s| s.id.as_str()).collect();
        let mut seen = HashSet::new();
        for (k, need) in step.needs.iter().flatten().enumerate() {
            let at = format!("{path}.needs[{k}]");
            if *need == step.id {
                self.push(SELF_NEED, &at, format!("o passo `{need}` depende de si mesmo"));
            } else if w.step_index(need).is_none() {
                let mut d = UNKNOWN_NEED.at(w.pos(&at), &at, format!("o passo `{need}` não existe"));
                if let Some(meant) = suggest(need, &ids) {
                    d = d.with_fix(format!("Troque por `{meant}`."));
                }
                self.ds.push(d);
            } else if !seen.insert(need.as_str()) {
                self.push(DUPLICATE_NEED, &at, format!("`{need}` aparece duas vezes em `needs`"));
            }
        }
    }

    /// O controle de fluxo do passo `i`.
    fn flow(&mut self, graph: &Graph, i: usize, path: &str, step: &Step) {
        if let Some(when) = &step.when {
            self.condition(graph, i, &format!("{path}.when"), when, false);
        }
        if let Some(retry) = &step.retry {
            let at = format!("{path}.retry");
            if step.agent().is_none() {
                self.push(RETRY_NOT_AGENT, &at, format!("o passo `{}` não é de agent e não tenta de novo", step.id));
            } else if !(1..=MAX_RETRY_ATTEMPTS).contains(&retry.max)
                || !(1.0..=MAX_RETRY_FACTOR).contains(&retry.factor)
                || retry.wait_secs > MAX_RETRY_WAIT_SECS
                || retry.max_wait_secs.is_some_and(|m| m > MAX_RETRY_WAIT_SECS)
            {
                self.push(RETRY_RANGE, &at, "`retry` fora dos limites");
            } else if retry.total() > MAX_RETRY_TOTAL_SECS {
                self.push(RETRY_RANGE, &at, format!("as esperas somam {}s; o limite é {MAX_RETRY_TOTAL_SECS}s", retry.total()));
            }
        }
        match (step.on_error, &step.defaults) {
            (OnError::Default, None) => {
                self.push(DEFAULTS_MISSING, &format!("{path}.on_error"), "`on_error: default` sem `defaults`");
            }
            (OnError::Default, Some(defaults)) if !step.output_names().is_empty() => {
                let names = step.output_names();
                for key in defaults.keys().filter(|k| !names.contains(&k.as_str())) {
                    self.push(DEFAULT_UNKNOWN, &format!("{path}.defaults"), format!("o passo `{}` não tem a saída `{key}`", step.id));
                }
            }
            (OnError::Fail | OnError::Continue, Some(_)) => {
                self.push(DEFAULTS_UNUSED, &format!("{path}.defaults"), "`defaults` só vale com `on_error: default`");
            }
            _ => {}
        }
        self.outputs(path, step);
        if let Some(each) = &step.for_each {
            let at = format!("{path}.for_each");
            if step.agent().is_none() {
                self.push(FOR_EACH_INVALID, &at, "`for_each` só vale num passo de agent");
            }
            match each.max_items {
                None => self.push(FOR_EACH_INVALID, &at, "falta `max_items` (o teto de itens, até 200)"),
                Some(n) if !(1..=MAX_FOR_EACH_ITEMS as i64).contains(&n) => {
                    self.push(FOR_EACH_INVALID, &format!("{path}.max_items"), format!("`max_items` é {n}; use de 1 a 200"));
                }
                _ => {}
            }
            if let Some(n) = each.parallel.filter(|n| !(1..=MAX_PARALLEL as i64).contains(n)) {
                self.push(FOR_EACH_INVALID, &format!("{path}.parallel"), format!("`parallel` é {n}; use de 1 a {MAX_PARALLEL}"));
            }
            self.list_ref(graph, i, &at, &each.from);
            if each.item_needs.is_some() && each.item_id.is_none() {
                let message = "`item_needs` cita os itens pelo nome, e falta dizer em `item_id` qual campo é o nome";
                self.push(FOR_EACH_INVALID, &format!("{path}.item_needs"), message);
            }
        }

    }

    /// Uma referência única a uma lista (`for_each`, `from` do `reduce`).
    fn list_ref(&mut self, graph: &Graph, i: usize, path: &str, text: &str) {
        let w = self.w;
        let base = w.pos(path);
        match single_ref(text) {
            Err(message) => self.ds.push(FOR_EACH_INVALID.at(base, path, message)),
            Ok(Ref::Input(id)) if w.input(&id).is_none() => {
                self.ds.push(UNKNOWN_INPUT.at(base, path, format!("a entrada `{id}` não está em `inputs`")));
            }
            Ok(Ref::Secret(name)) => self.ds.push(SECRET_NOT_ALLOWED.at(base, path, secret_message(&name))),
            Ok(reference) => {
                if let Some(id) = reference.step() {
                    let expr = Expr { reference: reference.clone(), filters: Vec::new(), raw: text.trim().to_owned(), offset: 0 };
                    if let Some(d) = self.step_ref(graph, i, id, &expr, base, path) {
                        self.ds.push(d);
                    }
                } else if matches!(reference, Ref::Item(_) | Ref::ItemIndex) {
                    self.ds.push(ITEM_WITHOUT_LOOP.at(base, path, "a lista não pode vir do próprio item"));
                }
            }
        }
    }

    /// Uma condição do passo `i` (`when`, `where`): legível, citando só entradas que existem e passos anteriores.
    fn condition(&mut self, graph: &Graph, i: usize, path: &str, text: &str, item: bool) {
        let w = self.w;
        let base = w.pos(path);
        let condition = match Condition::parse(text) {
            Ok(c) => c,
            Err(e) => {
                let at = e.offset.map_or(base, |o| offset_pos(base, text, o));
                self.ds.push(WHEN_INVALID.at(at, path, e.message));
                return;
            }
        };
        for (offset, reference) in condition.refs() {
            let at = offset_pos(base, text, offset);
            match &reference {
                Ref::Input(id) if w.input(id).is_none() => {
                    self.ds.push(UNKNOWN_INPUT.at(at, path, format!("a entrada `{id}` não está em `inputs`")));
                }
                Ref::Item(_) | Ref::ItemIndex if !item => {
                    self.ds.push(ITEM_WITHOUT_LOOP.at(at, path, if self.w.steps[i].for_each.is_some() {
                        "o `when` é avaliado uma vez, antes do laço, e ainda não há `item`; filtre a lista num passo `reduce`, com `where`"
                    } else {
                        "`item` só vale num passo com `for_each`"
                    }));
                }
                Ref::Secret(name) => self.ds.push(SECRET_NOT_ALLOWED.at(at, path, secret_message(name))),
                Ref::StepError(id) => match w.step_index(id) {
                    None => self.ds.push(UNKNOWN_STEP.at(at, path, format!("o passo `{id}` não existe"))),
                    Some(j) if !graph.depends_on(i, j) => {
                        self.ds.push(STEP_NOT_BEFORE.at(at, path, format!("a condição cita `{id}`, que não roda antes deste")));
                    }
                    Some(_) => {}
                },
                other => {
                    if let Some(id) = other.step() {
                        let expr = Expr { reference: other.clone(), filters: Vec::new(), raw: text.trim().to_owned(), offset };
                        if let Some(d) = self.step_ref(graph, i, id, &expr, at, path) {
                            self.ds.push(d);
                        }
                    }
                }
            }
        }
        for (offset, id) in condition.state_steps() {
            let at = offset_pos(base, text, offset);
            match w.step_index(&id) {
                None => self.ds.push(UNKNOWN_STEP.at(at, path, format!("o passo `{id}` não existe"))),
                Some(j) if !graph.depends_on(i, j) => {
                    self.ds.push(STEP_NOT_BEFORE.at(at, path, format!("a condição cita `{id}`, que não roda antes deste")));
                }
                Some(_) => {}
            }
        }
    }

    fn outputs(&mut self, path: &str, step: &Step) {
        if step.outputs.len() > MAX_OUTPUTS {
            self.push(OUTPUT_INVALID, &format!("{path}.outputs"), format!("mais de {MAX_OUTPUTS} saídas"));
        }
        if step.confirm().is_some() && !step.outputs.is_empty() {
            self.push(OUTPUT_INVALID, &format!("{path}.outputs"), "a confirmação não tem saídas");
        }
        let json = step.agent().is_some_and(|a| a.output.format == OutputFormat::Json);
        let mut seen = HashSet::new();
        for decl in &step.outputs {
            let at = format!("{path}.outputs.{}", decl.name);
            if !valid_id(&decl.name) {
                self.push(OUTPUT_INVALID, &at, format!("nome de saída inválido `{}`", decl.name));
            } else if !seen.insert(decl.name.as_str()) {
                self.push(OUTPUT_INVALID, &at, format!("a saída `{}` aparece duas vezes", decl.name));
            }
            if decl.from.is_some() && step.agent().is_some() && !json {
                self.push(OUTPUT_INVALID, &format!("{at}.from"), "`from` só vale com `output.format: json`");
            }
            if decl.of.is_some() && decl.kind != ValueType::List {
                self.push(OUTPUT_HINT, &format!("{at}.of"), "`of` só vale em `type: list`");
            }
            if decl.schema.is_some() && decl.kind != ValueType::Json {
                self.push(OUTPUT_HINT, &format!("{at}.schema"), "`schema` só vale em `type: json`");
            }
        }
    }

    /// O passo `reduce`: os campos que a operação pede e as referências de `from`.
    fn reduce(&mut self, graph: &Graph, i: usize, path: &str, reduce: &ReduceStep) {
        let needs_from = reduce.op != ReduceOp::Template;
        if needs_from && reduce.from.is_empty() {
            self.push(REDUCE_INVALID, path, "falta `from` (as saídas a juntar)");
        }
        for (k, text) in reduce.from.iter().enumerate() {
            let at = if reduce.from.len() == 1 { format!("{path}.from") } else { format!("{path}.from[{k}]") };
            self.list_ref(graph, i, &at, text);
        }
        let mut need = |field: &str, ok: bool, op: &str| {
            if !ok {
                self.push(REDUCE_INVALID, path, format!("`op: {op}` pede `{field}`"));
            }
        };
        match reduce.op {
            ReduceOp::Pick => need("path", reduce.path.is_some(), "pick"),
            ReduceOp::Template => need("template", reduce.template.is_some(), "template"),
            ReduceOp::Filter => need("where", reduce.filter.is_some(), "filter"),
            _ => {}
        }
        // Os campos que a operação escrita não lê.
        for (field, op, given, used) in [
            ("separator", "concat", reduce.separator.is_some(), reduce.op == ReduceOp::Concat),
            ("path", "pick", reduce.path.is_some(), reduce.op == ReduceOp::Pick),
            ("template", "template", reduce.template.is_some(), reduce.op == ReduceOp::Template),
            ("where", "filter", reduce.filter.is_some(), reduce.op == ReduceOp::Filter),
        ] {
            if given && !used {
                self.push(OUTPUT_HINT, &format!("{path}.{field}"), format!("`{field}` só vale em `op: {op}`"));
            }
        }
        if let Some(template) = &reduce.template {
            self.template(graph, i, &format!("{path}.template"), template, false);
        }
        if let Some(filter) = &reduce.filter {
            self.condition(graph, i, &format!("{path}.where"), filter, true);
        }
    }

    /// O passo `http`: efeitos, URL com host literal declarado, cabeçalhos, tetos e os textos.
    fn http(&mut self, graph: &Graph, i: usize, path: &str, step: &Step, http: &HttpStep) {
        let effects = self.effects(path, step, http.permission);
        if effects.is_some_and(|e| e.files != FileAccess::Read) {
            self.push(EFFECTS_INVALID, &format!("{path}.effects.files"), "um passo `http` não mexe em arquivos; tire `files`");
        }
        let url_path = format!("{path}.url");
        match super::call::literal_host(&http.url) {
            None => self.push(CALL_INVALID, &url_path, "a URL precisa começar com `https://` e o host escrito por extenso, sem `{{ }}`"),
            Some((scheme, host)) => {
                if scheme == "http" && !http.allow_private {
                    self.push(CALL_INVALID, &url_path, "`http://` sem TLS só vale para endereço local, com `allow_private: true`");
                }
                let declared = effects.is_some_and(|e| e.network.iter().any(|h| h.eq_ignore_ascii_case(host)));
                if effects.is_some() && !declared {
                    let message = format!("o host `{host}` da URL não está em `effects.network`");
                    self.push(EFFECTS_UNDECLARED, &format!("{path}.effects.network"), message);
                }
            }
        }
        self.template(graph, i, &url_path, &http.url, false);
        for (name, value) in &http.headers {
            let at = format!("{path}.headers.{name}");
            if !valid_header_name(name) {
                self.push(CALL_INVALID, &at, format!("nome de cabeçalho inválido `{name}`"));
            } else if FORBIDDEN_HEADERS.iter().any(|h| h.eq_ignore_ascii_case(name)) {
                self.push(CALL_INVALID, &at, format!("o cabeçalho `{name}` é do daemon e não pode ser escrito"));
            }
            self.template(graph, i, &at, value, true);
        }
        match &http.body {
            Some(HttpBody::Text(text)) => self.template(graph, i, &format!("{path}.body"), text, false),
            Some(HttpBody::Json(value)) => self.json_templates(graph, i, &format!("{path}.body"), value),
            None => {}
        }
        if http.timeout_secs.is_some_and(|t| t > HTTP_MAX_TIMEOUT_SECS) {
            self.push(CALL_LIMIT, &format!("{path}.timeout"), format!("o prazo passa de {} minutos", HTTP_MAX_TIMEOUT_SECS / 60));
        }
        if http.max_response.is_some_and(|m| m > HTTP_MAX_RESPONSE) {
            self.push(CALL_LIMIT, &format!("{path}.max_response"), format!("o teto passa de {} MiB", HTTP_MAX_RESPONSE >> 20));
        }
    }

    /// O passo `command`: efeitos, programa literal, argumentos, variáveis, pasta e tetos.
    fn command(&mut self, graph: &Graph, i: usize, path: &str, step: &Step, command: &CommandStep) {
        let w = self.w;
        // `effects.network` de um comando é só declarado: o daemon não restringe a rede de um programa.
        self.effects(path, step, command.permission);
        let run = format!("{path}.run");
        match command.run.split_first() {
            None => self.push(CALL_INVALID, &run, "o `run` está vazio; escreva o programa e os argumentos"),
            Some((program, args)) => {
                if program.trim().is_empty() || program.contains("{{") {
                    self.push(CALL_INVALID, &format!("{run}[0]"), "o programa precisa ser literal, sem `{{ }}`");
                }
                for (k, arg) in args.iter().enumerate() {
                    let at = format!("{run}[{}]", k + 1);
                    self.template(graph, i, &at, arg, false);
                    let from_step = Template::parse(arg).is_ok_and(|t| t.exprs().any(|e| e.reference.is_external()));
                    if from_step {
                        let message = "o argumento leva texto de outro passo ou do git; sem shell, ele não vira comando, mas pode virar opção do programa";
                        self.push(ARG_FROM_STEP, &at, message);
                    }
                }
            }
        }
        for (name, value) in &command.env {
            let at = format!("{path}.env.{name}");
            if !valid_env_name(name) {
                self.push(CALL_INVALID, &at, format!("nome de variável inválido `{name}`"));
            }
            self.template(graph, i, &at, value, true);
        }
        if let Some(id) = &command.worktree {
            let places = place::places(w, graph);
            let ok = w.step_index(id).is_some_and(|j| {
                let target = &w.steps[j];
                graph.depends_on(i, j) && target.agent().is_some() && target.for_each.is_none() && places[j] != Place::Project
            });
            if !ok {
                let message = format!("`worktree` cita `{id}`, que não é um passo de agent que roda antes numa worktree");
                self.push(CALL_INVALID, &format!("{path}.worktree"), message);
            }
        }
        if command.timeout_secs.is_some_and(|t| t > COMMAND_MAX_TIMEOUT_SECS) {
            self.push(CALL_LIMIT, &format!("{path}.timeout"), format!("o prazo passa de {} minutos", COMMAND_MAX_TIMEOUT_SECS / 60));
        }
        if command.max_output.is_some_and(|m| m > COMMAND_MAX_OUTPUT) {
            self.push(CALL_LIMIT, &format!("{path}.max_output"), format!("o teto passa de {} MiB", COMMAND_MAX_OUTPUT >> 20));
        }
    }

    /// Os `effects` de um `http`/`command`: obrigatórios, e quem escreve precisa de `permission: full`.
    fn effects<'s>(&mut self, path: &str, step: &'s Step, permission: Permission) -> Option<&'s Effects> {
        let Some(effects) = step.effects() else {
            let message = format!("o passo `{}` não declara `effects` (o que ele toca fora do motor)", step.id);
            self.push(EFFECTS_MISSING, path, message);
            return None;
        };
        if effects.writes() && permission < Permission::Full {
            let message = "o passo declara escrita em `effects`, mas o teto é `read-only`";
            self.push(WRITE_NEEDS_EDIT, &format!("{path}.effects"), message);
        }
        for (service, actions) in &effects.external_writes {
            if actions.is_empty() {
                self.push(EFFECTS_INVALID, &format!("{path}.effects.external_writes.{service}"), format!("o serviço `{service}` sem ações"));
            }
        }
        Some(effects)
    }

    /// Os textos de um corpo JSON, cada um como um texto do passo.
    fn json_templates(&mut self, graph: &Graph, i: usize, path: &str, value: &serde_json::Value) {
        match value {
            serde_json::Value::String(text) => self.template(graph, i, path, text, false),
            serde_json::Value::Array(items) => {
                for item in items {
                    self.json_templates(graph, i, path, item);
                }
            }
            serde_json::Value::Object(map) => {
                for item in map.values() {
                    self.json_templates(graph, i, path, item);
                }
            }
            _ => {}
        }
    }

    /// O passo `tool`: o nome da ferramenta, os argumentos (os textos com referências) e o prazo.
    fn tool(&mut self, graph: &Graph, i: usize, path: &str, tool: &ToolStep) {
        if !valid_tool(&tool.tool) {
            self.push(TOOL_INVALID, &format!("{path}.tool"), format!("ferramenta inválida `{}`", tool.tool));
        }
        if tool.timeout_secs.is_some_and(|t| t > MAX_TOOL_TIMEOUT_SECS) {
            self.push(TOOL_INVALID, &format!("{path}.timeout"), format!("o prazo de um passo `tool` vai até {MAX_TOOL_TIMEOUT_SECS}s"));
        }
        if tool.inputs.len() > MAX_TOOL_INPUTS {
            self.push(TOOL_INVALID, &format!("{path}.inputs"), format!("mais de {MAX_TOOL_INPUTS} argumentos"));
        }
        for (name, value) in &tool.inputs {
            let at = format!("{path}.inputs.{name}");
            if !valid_variable(name) {
                self.push(TOOL_INVALID, &at, format!("nome de argumento inválido `{name}`"));
            }
            if let Some(text) = value.as_str() {
                self.template(graph, i, &at, text, false);
            }
        }
    }
    /// Confere um texto com referências do passo `i`. `secrets`: o texto aceita `{{ secrets.<nome> }}` (cabeçalho do
    /// `http`, `env` do `command`).
    fn template(&mut self, graph: &Graph, i: usize, path: &str, text: &str, secrets: bool) {
        let w = self.w;
        let base = w.pos(path);
        let template = match Template::parse(text) {
            Ok(t) => t,
            Err(err) => {
                let d = TEMPLATE_INVALID.at(offset_pos(base, text, err.offset), path, err.message);
                self.ds.push(d);
                return;
            }
        };
        for expr in template.exprs() {
            if let Ref::Secret(name) = &expr.reference {
                if !secrets {
                    let at = offset_pos(base, text, expr.offset);
                    self.ds.push(SECRET_NOT_ALLOWED.at(at, path, secret_message(name)));
                }
                continue;
            }
            let at = offset_pos(base, text, expr.offset);
            let problem = match &expr.reference {
                Ref::Input(id) if w.input(id).is_none() => {
                    let ids: Vec<&str> = w.inputs.iter().map(|i| i.id.as_str()).collect();
                    let d = UNKNOWN_INPUT.at(at, path, format!("`{{{{ {} }}}}`: a entrada `{id}` não está em `inputs`", expr.raw));
                    Some(match suggest(id, &ids) {
                        Some(meant) => d.with_fix(format!("Troque por `{meant}`.")),
                        None => d,
                    })
                }
                Ref::Item(_) | Ref::ItemIndex if w.steps[i].for_each.is_none() => {
                    Some(ITEM_WITHOUT_LOOP.at(at, path, format!("`{{{{ {} }}}}`: `item` só vale num passo com `for_each`", expr.raw)))
                }
                reference => reference.step().and_then(|id| self.step_ref(graph, i, id, expr, at, path)),
            };
            self.ds.extend(problem);
        }
    }

    /// O problema de uma referência do passo `i` ao passo `id`, se houver.
    fn step_ref(&self, graph: &Graph, i: usize, id: &str, expr: &Expr, at: Pos, path: &str) -> Option<Diagnostic> {
        let w = self.w;
        let shown = format!("`{{{{ {} }}}}`", expr.raw);
        let Some(j) = w.step_index(id) else {
            return Some(UNKNOWN_STEP.at(at, path, format!("{shown}: o passo `{id}` não existe")));
        };
        if !graph.depends_on(i, j) {
            let why = if j >= i { "vem depois deste" } else { "não é dependência deste" };
            return Some(STEP_NOT_BEFORE.at(at, path, format!("{shown}: o passo `{id}` {why}")));
        }
        let target = &w.steps[j];
        if !target.has_output() {
            return Some(NO_OUTPUT.at(at, path, format!("{shown}: o passo `{id}` é uma confirmação e não tem saída")));
        }
        match &expr.reference {
            Ref::StepJson { .. } if target.agent().is_some_and(|a| a.output.format != OutputFormat::Json) => {
                Some(NO_JSON.at(at, path, format!("{shown}: o passo `{id}` não tem `output.format: json`")))
            }
            Ref::StepJson { .. } if target.is_call() => Some(
                NO_JSON
                    .at(at, path, format!("{shown}: o passo `{id}` não tem `.json`; use as saídas dele"))
                    .with_fix(format!("Cite `steps.{id}.outputs.<nome>` (como `body` ou `stdout`).")),
            ),
            Ref::StepOutputs { name, .. } if !target.output_names().contains(&name.as_str()) => {
                Some(NO_OUTPUTS.at(at, path, format!("{shown}: o passo `{id}` não tem a saída `{name}`")))
            }
            _ => None,
        }
    }
}

/// O grafo de dependências e as ondas de execução, calculados só de `needs`.
///
/// Sem `needs` em nenhum passo, cada passo depende do anterior (uma onda por passo, na ordem do arquivo). Com
/// `needs` em algum, o passo sem `needs` não depende de ninguém. Onda 1: quem não depende de ninguém; onda N: quem
/// depende só das anteriores; dentro da onda, a ordem do arquivo. Tolerante: id inexistente, repetido ou o próprio
/// passo em `needs` são ignorados aqui (a validação aponta).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Graph {
    parallel: bool,
    deps: Vec<Vec<usize>>,
    waves: Vec<Vec<usize>>,
    closure: Vec<Vec<bool>>,
    cycle: Vec<usize>,
}

impl Graph {
    pub fn build(w: &Workflow) -> Graph {
        let n = w.steps.len();
        let parallel = w.steps.iter().any(|s| s.needs.is_some());
        let mut index = HashMap::new();
        for (i, s) in w.steps.iter().enumerate() {
            index.entry(s.id.as_str()).or_insert(i);
        }
        let deps: Vec<Vec<usize>> = (0..n)
            .map(|i| {
                if !parallel {
                    return if i > 0 { vec![i - 1] } else { Vec::new() };
                }
                let mut d: Vec<usize> = w.steps[i]
                    .needs
                    .iter()
                    .flatten()
                    .filter_map(|id| index.get(id.as_str()).copied())
                    .filter(|j| *j != i)
                    .collect();
                d.sort_unstable();
                d.dedup();
                d
            })
            .collect();
        let mut wave: Vec<Option<usize>> = vec![None; n];
        let mut waves = Vec::new();
        loop {
            let ready: Vec<usize> =
                (0..n).filter(|i| wave[*i].is_none() && deps[*i].iter().all(|d| wave[*d].is_some())).collect();
            if ready.is_empty() {
                break;
            }
            for i in &ready {
                wave[*i] = Some(waves.len());
            }
            waves.push(ready);
        }
        let closure = (0..n)
            .map(|i| {
                let mut reach = vec![false; n];
                let mut stack = deps[i].clone();
                while let Some(d) = stack.pop() {
                    if !std::mem::replace(&mut reach[d], true) {
                        stack.extend(&deps[d]);
                    }
                }
                reach
            })
            .collect();
        let cycle = find_cycle(&deps, &wave);
        Graph { parallel, deps, waves, closure, cycle }
    }

    /// Se algum passo escreveu `needs` (o workflow é um grafo).
    pub fn is_parallel(&self) -> bool {
        self.parallel
    }

    /// As ondas, com os índices dos passos. Com ciclo, só as dos passos que não dependem dele.
    pub fn waves(&self) -> &[Vec<usize>] {
        &self.waves
    }

    /// De quem o passo `i` depende diretamente, em ordem.
    pub fn deps(&self, i: usize) -> &[usize] {
        &self.deps[i]
    }

    /// Se o passo `i` depende do `j`, direta ou indiretamente.
    pub fn depends_on(&self, i: usize, j: usize) -> bool {
        self.closure.get(i).and_then(|r| r.get(j)).copied().unwrap_or(false)
    }

    /// Um ciclo (índices, começando pelo passo mais antigo do arquivo; cada um depende do seguinte), ou vazio.
    pub fn cycle(&self) -> &[usize] {
        &self.cycle
    }
}

/// Anda pelas dependências dos passos sem onda até repetir um: é o ciclo, girado para começar pelo menor índice.
fn find_cycle(deps: &[Vec<usize>], wave: &[Option<usize>]) -> Vec<usize> {
    let Some(start) = wave.iter().position(Option::is_none) else {
        return Vec::new();
    };
    let mut path: Vec<usize> = Vec::new();
    let mut cur = start;
    loop {
        if let Some(at) = path.iter().position(|p| *p == cur) {
            let mut cycle = path[at..].to_vec();
            let low = cycle.iter().enumerate().min_by_key(|(_, v)| **v).map(|(k, _)| k).unwrap_or(0);
            cycle.rotate_left(low);
            return cycle;
        }
        path.push(cur);
        match deps[cur].iter().find(|d| wave[**d].is_none()) {
            Some(next) => cur = *next,
            None => return Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::parse;

    fn codes(src: &str) -> Vec<(&'static str, u32)> {
        validate(&parse(src).unwrap()).iter().map(|d| (d.code, d.line)).collect()
    }

    const BASE: &str = "version: 3\nname: teste\n";

    #[test]
    fn workflow_certo_nao_tem_problemas() {
        let src = format!(
            "{BASE}inputs:\n  - id: alvo\n    required: true\nsteps:\n  - id: a\n    agent: codex\n    prompt: \"{{{{ inputs.alvo }}}}\"\n    output:\n      format: json\n  - id: b\n    agent: claude\n    needs: [a]\n    prompt: \"{{{{ steps.a.json.x }}}} {{{{ steps.a.output }}}}\"\n  - id: ok\n    type: confirm\n    message: Pode?\n    reviews: b\n    needs: [b]\n"
        );
        assert_eq!(codes(&src), []);
    }

    #[test]
    fn http_e_command_certos_nao_tem_problemas() {
        let src = format!(
            "{BASE}inputs:\n  - id: repo\nsteps:\n  - id: a\n    agent: codex\n    prompt: oi\n    worktree: true\n  - id: ler\n    type: http\n    url: \"https://api.github.com/repos/{{{{ inputs.repo }}}}\"\n    headers: {{ Authorization: \"Bearer {{{{ secrets.gh_token }}}}\" }}\n    effects: {{ network: [API.github.com] }}\n  - id: comentar\n    type: http\n    method: POST\n    url: https://api.github.com/x\n    body: {{ texto: \"{{{{ steps.ler.outputs.body.title }}}}\" }}\n    permission: edit\n    effects: {{ network: [api.github.com], external_writes: {{ github: [pr.comment] }} }}\n  - id: fmt\n    run: [cargo, fmt, \"{{{{ inputs.repo }}}}\"]\n    worktree: a\n    env: {{ TOKEN: \"{{{{ secrets.tok }}}}\" }}\n    permission: edit\n    effects: {{ files: write }}\n  - id: local\n    type: http\n    url: http://127.0.0.1:8080/x\n    allow_private: true\n    effects: {{ network: [127.0.0.1] }}\n"
        );
        assert_eq!(codes(&src), []);
    }

    #[test]
    fn http_e_command_com_problemas() {
        let wf = |steps: &str| format!("{BASE}inputs:\n  - id: x\nsteps:\n  - id: a\n    agent: codex\n    prompt: oi\n{steps}");
        let code = |steps: &str| codes(&wf(steps)).into_iter().map(|(c, _)| c).collect::<Vec<_>>();
        // `http` sem `effects` é recusado.
        assert_eq!(code("  - {id: h, url: \"https://x.com\"}\n"), ["effects_missing"]);
        assert_eq!(code("  - {id: c, run: [ls]}\n"), ["effects_missing"]);
        // O host da URL precisa estar declarado e ser literal.
        assert_eq!(code("  - {id: h, url: \"https://x.com\", effects: {network: [y.com]}}\n"), ["effects_undeclared"]);
        assert!(code("  - {id: h, url: \"https://{{ inputs.x }}/a\", effects: {network: [x.com]}}\n").contains(&"call_invalid"));
        assert_eq!(code("  - {id: h, url: \"http://x.com\", effects: {network: [x.com]}}\n"), ["call_invalid"]);
        // Quem escreve precisa de `edit`.
        assert_eq!(code("  - {id: h, url: \"https://x.com\", method: POST, effects: {network: [x.com], external_writes: {gh: [c]}}}\n"), ["write_needs_edit"]);
        assert_eq!(code("  - {id: c, run: [cargo, fmt], effects: {files: write}}\n"), ["write_needs_edit"]);
        assert_eq!(code("  - {id: h, url: \"https://x.com\", effects: {network: [x.com], files: write}}\n"), ["write_needs_edit", "effects_invalid"]);
        // Segredo só no cabeçalho e no `env`.
        assert_eq!(code("  - {id: h, url: \"https://x.com/{{ secrets.t }}\", effects: {network: [x.com]}}\n"), ["secret_not_allowed"]);
        assert_eq!(code("  - {id: c, run: [echo, \"{{ secrets.t }}\"], effects: {}}\n"), ["secret_not_allowed"]);
        assert_eq!(code("  - {id: b, agent: codex, prompt: \"{{ secrets.t }}\"}\n"), ["secret_not_allowed"]);
        assert_eq!(code("  - {id: b, agent: codex, prompt: oi, when: \"secrets.t == 'x'\"}\n"), ["secret_not_allowed"]);
        // Programa literal, cabeçalho do daemon, nome de variável, worktree, tetos e `.json`.
        assert_eq!(code("  - {id: c, run: [\"{{ inputs.x }}\"], effects: {}}\n"), ["call_invalid"]);
        assert_eq!(code("  - {id: h, url: \"https://x.com\", headers: {Host: y.com}, effects: {network: [x.com]}}\n"), ["call_invalid"]);
        assert_eq!(code("  - {id: c, run: [ls], env: {1A: b}, effects: {}}\n"), ["call_invalid"]);
        assert_eq!(code("  - {id: c, run: [ls], worktree: a, effects: {}}\n"), ["call_invalid"]);
        assert_eq!(code("  - {id: c, run: [ls], timeout: 1h, effects: {}}\n"), ["call_limit"]);
        assert_eq!(code("  - {id: c, run: [ls], effects: {}}\n  - {id: d, agent: codex, prompt: \"{{ steps.c.json.x }}\"}\n"), ["no_json"]);
        assert_eq!(code("  - {id: c, run: [ls, \"{{ steps.a.output }}\"], effects: {}}\n"), ["arg_from_step"]);
        assert_eq!(code("  - {id: c, run: [ls], effects: {}}\n  - {id: d, agent: codex, prompt: \"{{ steps.c.outputs.stdout }}\"}\n"), Vec::<&str>::new());
    }

    #[test]
    fn when_nao_ve_o_item_do_laco() {
        let step = |when: &str| codes(&format!(
            "{BASE}inputs:\n  - {{id: l, default: '[1]'}}\nsteps:\n  - {{id: a, agent: codex, prompt: \"{{{{ item }}}}\", for_each: \"{{{{ inputs.l }}}}\", max_items: 2, when: \"{when}\"}}\n"
        )).into_iter().map(|(c, _)| c).collect::<Vec<_>>();
        // A condição é avaliada uma vez, antes do laço: o item ainda não existe.
        assert_eq!(step("item != 'um'"), ["item_without_loop"]);
        assert_eq!(step("item_index == 0"), ["item_without_loop"]);
        assert_eq!(step("inputs.l != ''"), Vec::<&str>::new());
    }

    #[test]
    fn ciclo_e_detectado_com_os_ids() {
        let src = format!(
            "{BASE}steps:\n  - id: a\n    agent: codex\n    prompt: oi\n  - id: b\n    agent: codex\n    needs: [a, c]\n    prompt: oi\n  - id: c\n    agent: codex\n    needs: [b]\n    prompt: oi\n"
        );
        let w = parse(&src).unwrap();
        let ds = validate(&w);
        let cycle: Vec<_> = ds.iter().filter(|d| d.code == "cycle").collect();
        assert_eq!(cycle.len(), 1, "{ds:#?}");
        assert_eq!(cycle[0].message, "ciclo de dependências: b → c → b");
        assert_eq!(cycle[0].line, 9, "aponta o needs de b");
        assert_eq!(Graph::build(&w).waves(), [vec![0]]);
    }

    #[test]
    fn referencia_a_passo_posterior_e_recusada() {
        let src = format!(
            "{BASE}steps:\n  - id: a\n    agent: codex\n    prompt: \"use {{{{ steps.b.output }}}}\"\n  - id: b\n    agent: codex\n    prompt: oi\n"
        );
        let ds = validate(&parse(&src).unwrap());
        assert_eq!(ds.len(), 1, "{ds:#?}");
        assert_eq!(ds[0].code, "step_not_before");
        assert_eq!((ds[0].line, ds[0].col), (6, 17), "aponta o {{{{ dentro do texto");
        assert!(ds[0].message.contains("vem depois"), "{}", ds[0].message);

        // Num grafo, passo anterior no arquivo mas sem dependência também não vale.
        let src = format!(
            "{BASE}steps:\n  - id: a\n    agent: codex\n    prompt: oi\n  - id: b\n    agent: codex\n    needs: []\n    prompt: |\n      linha\n      {{{{ steps.a.output }}}}\n"
        );
        assert_eq!(codes(&src), [("step_not_before", 12)]);
    }

    #[test]
    fn redutor_avisa_do_campo_que_a_operacao_nao_le() {
        let hints = |extra: &str| {
            let src = format!("{BASE}steps:\n  - {{id: a, agent: codex, prompt: oi}}\n  - {{id: r, op: collect, from: \"{{{{ steps.a.output }}}}\", {extra}}}\n");
            validate(&parse(&src).unwrap()).into_iter().map(|d| (d.code, d.path)).collect::<Vec<_>>()
        };
        for (field, value) in [("separator", "x"), ("path", "a.b"), ("template", "oi"), ("where", "item == 1")] {
            assert_eq!(hints(&format!("{field}: \"{value}\"")), [("output_hint", format!("steps[1].{field}"))]);
        }
    }

    #[test]
    fn referencias_e_needs_com_problema() {
        let src = format!(
            "{BASE}inputs:\n  - id: alvo\nsteps:\n  - id: a\n    agent: codex\n    prompt: \"{{{{ inputs.alvi }}}} {{{{ steps.z.output }}}}\"\n  - id: b\n    agent: codex\n    needs: [a, a, b, x]\n    prompt: \"{{{{ steps.a.json.k }}}} {{{{ steps.a.output | upper }}}}\"\n"
        );
        let ds = validate(&parse(&src).unwrap());
        let got: Vec<_> = ds.iter().map(|d| d.code).collect();
        assert_eq!(got, ["unknown_input", "unknown_step", "duplicate_need", "self_need", "unknown_need", "template_invalid"], "{ds:#?}");
        assert_eq!(ds[0].fix, "Troque por `alvo`.");

        let src = format!(
            "{BASE}steps:\n  - id: a\n    agent: codex\n    prompt: oi\n  - id: b\n    agent: codex\n    prompt: \"{{{{ steps.a.json.k }}}}\"\n"
        );
        assert_eq!(codes(&src), [("no_json", 9)]);
    }

    #[test]
    fn o_passo_em_outra_maquina_so_leva_o_que_viaja() {
        let wf = |fields: &str| format!("{BASE}inputs: [{{id: m}}]\nsteps:\n  - {{id: a, agent: codex, prompt: x, {fields}}}\n");
        for right in [
            "machine: perto",
            "machine: \"{{ inputs.m }}\", machine_project: \"{{ inputs.m }}\"",
            "machine: \"\", worktree: false, permission: full, attachments: true",
            "machine: perto, worktree: false",
            "machine: perto, worktree: true, permission: full, attachments: false",
        ] {
            assert_eq!(codes(&wf(right)), [], "{right}");
        }
        for wrong in [
            "machine: \"pc-{{ inputs.m }}\"",
            "machine: \"{{ run.id }}\"",
            "machine: perto, machine_project: \"x {{ inputs.m }}\"",
            "machine_project: outro",
            "machine: perto, worktree: false, permission: full",
            "machine: \"{{ inputs.m }}\", worktree: false, permission: full",
            "machine: perto, skills: [revisar]",
            "machine: perto, attachments: true",
        ] {
            assert_eq!(codes(&wf(wrong)), [("machine_invalid", 5)], "{wrong}");
        }
        // No corpo do laço vale; nos outros tipos de passo, o campo não existe.
        assert_eq!(codes(&wf("machine: perto, for_each: \"{{ inputs.m }}\", max_items: 2")), []);
        assert!(parse(&format!("{BASE}steps:\n  - {{id: a, type: confirm, message: x, machine: perto}}\n")).is_err());
        assert!(parse(&format!("{BASE}steps:\n  - {{id: a, run: [ls], effects: {{}}, machine: perto}}\n")).is_err());
        assert!(parse(&format!("{BASE}steps:\n  - {{id: a, tool: p__f, machine: perto}}\n")).is_err());
    }

    #[test]
    fn quem_recebe_mais_de_uma_worktree_diz_onde_roda() {
        let wf = |c: &str| {
            format!(
                "{BASE}inputs: [{{id: l}}]\nsteps:\n  - {{id: a, agent: codex, prompt: x, permission: edit, worktree: true, needs: []}}\n  - {{id: b, agent: codex, prompt: x, permission: edit, worktree: true, needs: []}}\n{c}"
            )
        };
        let ds = validate(&parse(&wf("  - {id: c, agent: codex, prompt: x, needs: [a, b]}\n")).unwrap());
        assert_eq!(ds.iter().map(|d| (d.code, d.line)).collect::<Vec<_>>(), [("worktree_choice", 7)]);
        assert!(ds[0].message.contains("(`a`; `b`)"), "{}", ds[0].message);
        assert_eq!(codes(&wf("  - {id: c, agent: codex, prompt: x, needs: [a, b], worktree: true}\n")), []);
        assert_eq!(codes(&wf("  - {id: c, agent: codex, prompt: x, needs: [a, b], worktree: false}\n")), []);
        // O comando não junta: cita uma.
        let command = |c: &str| wf(&format!("  - {{id: c, run: [ls], needs: [a, b], effects: {{}}{c}}}\n"));
        let ds = validate(&parse(&command("")).unwrap());
        assert_eq!((ds[0].code, ds[0].fix.starts_with("Cite em `worktree:`")), ("worktree_choice", true));
        assert_eq!(codes(&command(", worktree: b")), []);
        // Um laço abre uma por item.
        let each = "  - {id: c, agent: codex, prompt: x, needs: [], worktree: true, for_each: \"{{ inputs.l }}\", max_items: 3}\n  - {id: d, agent: codex, prompt: x, needs: [c]}\n";
        let ds = validate(&parse(&wf(each)).unwrap());
        assert_eq!(ds.len(), 1, "{ds:#?}");
        assert!(ds[0].message.contains("`c`, uma por item"), "{}", ds[0].message);
        // Quem segue uma worktree também pode ser citado pelo comando; quem roda na pasta do projeto, não.
        let chain = |c: &str| {
            format!("{BASE}steps:\n  - {{id: a, agent: codex, prompt: x, worktree: true}}\n  - {{id: b, agent: codex, prompt: x{c}}}\n  - {{id: c, run: [ls], worktree: b, effects: {{}}}}\n")
        };
        assert_eq!(codes(&chain("")), []);
        assert_eq!(codes(&chain(", worktree: false")), [("call_invalid", 6)]);
    }

    #[test]
    fn escrever_ao_mesmo_tempo_na_mesma_pasta_ganha_um_aviso() {
        let wf = |steps: &str| format!("{BASE}inputs: [{{id: l}}]\nsteps:\n{steps}");
        let step = |id: &str, extra: &str| format!("  - {{id: {id}, agent: codex, prompt: x, permission: edit, {extra}}}\n");
        let found = |steps: &str| validate(&parse(&wf(steps)).unwrap()).into_iter().map(|d| (d.code, d.message)).collect::<Vec<_>>();
        // Na pasta do projeto, dois que escrevem; só leitura, um depois do outro ou cada um na sua, nada.
        let two = found(&(step("a", "needs: []") + &step("b", "needs: []")));
        assert_eq!(two, [("shared_writes", "`a` e `b` podem escrever ao mesmo tempo na mesma pasta".to_owned())]);
        assert_eq!(found(&(step("a", "needs: []") + "  - {id: b, agent: codex, prompt: x, needs: []}\n")), []);
        assert_eq!(found(&(step("a", "needs: []") + &step("b", "needs: [a]"))), []);
        assert_eq!(found(&(step("a", "needs: [], worktree: true") + &step("b", "needs: [], worktree: true"))), []);
        let one_at_a_time = format!("{BASE}limits: {{max_parallel: 1}}\nsteps:\n{}{}", step("a", "needs: []"), step("b", "needs: []"));
        assert_eq!(codes(&one_at_a_time), []);
        // Na worktree de um passo anterior, e quem leva o trabalho dela no meio.
        let base = step("a", "needs: [], worktree: true");
        let same = found(&(base.clone() + &step("b", "needs: [a]") + &step("c", "needs: [a]")));
        assert_eq!(same.len(), 1, "{same:?}");
        assert!(same[0].1.contains("`b` e `c`"), "{same:?}");
        let fork = found(&(base + &step("b", "needs: [a]") + &step("c", "needs: [a], worktree: true")));
        assert_eq!(fork, [("shared_writes", "`b` pode escrever na worktree de `a` enquanto `c` leva o trabalho dela".to_owned())]);
        // Em outra máquina, cada um ganha a própria, e o daqui não muda a pasta debaixo dele.
        let base = step("a", "needs: [], worktree: true");
        let far = step("c", "needs: [a], machine: y");
        assert_eq!(found(&(base.clone() + &step("b", "needs: [a], machine: x") + &far)), []);
        assert_eq!(found(&(base.clone() + &step("b", "needs: [a]") + &far)), []);
        let joined = found(&(base + &step("b", "needs: [a], machine: x") + &far + &step("d", "needs: [b, c]")));
        assert_eq!(joined.iter().map(|d| d.0).collect::<Vec<_>>(), ["worktree_choice"], "quem junta diz onde");
        // Os itens de um laço.
        let each = |extra: &str| step("a", &format!("for_each: \"{{{{ inputs.l }}}}\", max_items: 3{extra}"));
        assert_eq!(found(&each(", parallel: 2"))[0].0, "shared_writes");
        assert_eq!(found(&each("")), []);
        assert_eq!(found(&each(", parallel: 2, worktree: true")), []);
        let after = step("antes", "worktree: true") + &each(", parallel: 2, machine: x");
        assert_eq!(found(&after), []);
    }

    #[test]
    fn corrections_so_vale_de_0_a_5_e_numa_saida_conferida() {
        let wf = |output: &str| format!("{BASE}steps:\n  - {{id: a, agent: codex, prompt: x, output: {output}}}\n");
        assert_eq!(codes(&wf("{format: json, corrections: 0}")), []);
        assert_eq!(codes(&wf("{format: json, corrections: 6}")), [("corrections_range", 4)]);
        assert_eq!(codes(&wf("{corrections: 1}")), [("corrections_unused", 4)]);
        assert_eq!(codes(&wf("{corrections: 1}, outputs: {n: {type: number}}")), []);
        let corrections = |output: &str| parse(&wf(output)).unwrap().steps[0].agent().unwrap().output.corrections();
        assert_eq!((corrections("{format: json}"), corrections("{format: json, corrections: 1}")), (2, 1));
    }

    #[test]
    fn regras_dos_campos() {
        let src = "version: 3\nname: Errado\nlimits:\n  max_parallel: 9\ninputs:\n  - id: modo\n    type: choice\n  - id: modo\n    type: bool\n    default: talvez\nsteps:\n  - id: A\n    model: x\n    prompt: oi\n    effort: \"muito alto\"\n  - id: c\n    type: confirm\n    message: ok?\n    reviews: c\n";
        let got = codes(src);
        assert_eq!(
            got,
            [
                ("invalid_name", 2),
                ("max_parallel_range", 4),
                ("parallel_without_needs", 4),
                ("choice_without_choices", 6),
                ("duplicate_input", 8),
                ("invalid_default", 10),
                ("missing_agent", 12),
                ("invalid_id", 12),
                ("invalid_effort", 15),
                ("unknown_reviews", 19),
            ]
        );
    }

    #[test]
    fn grafo_sem_needs_e_sequencial_e_com_needs_tem_ondas() {
        let seq = parse(&format!("{BASE}steps:\n  - {{id: a, agent: codex, prompt: x}}\n  - {{id: b, agent: codex, prompt: x}}\n")).unwrap();
        let g = Graph::build(&seq);
        assert!(!g.is_parallel());
        assert_eq!(g.waves(), [vec![0], vec![1]]);
        assert!(g.depends_on(1, 0));

        let dag = parse(&format!(
            "{BASE}steps:\n  - {{id: a, agent: codex, prompt: x}}\n  - {{id: b, agent: codex, prompt: x, needs: []}}\n  - {{id: c, agent: codex, prompt: x, needs: [a, b]}}\n"
        ))
        .unwrap();
        let g = Graph::build(&dag);
        assert_eq!(g.waves(), [vec![0, 1], vec![2]]);
        assert_eq!(g.deps(2), [0, 1]);
        assert!(!g.depends_on(1, 0));
        assert!(g.cycle().is_empty());
    }

    #[test]
    fn entradas_da_execucao() {
        let w = parse(&format!(
            "{BASE}inputs:\n  - id: alvo\n    required: true\n  - id: modo\n    type: choice\n    choices: [rapido, lento]\n    default: rapido\n  - id: seco\n    type: bool\nsteps:\n  - {{id: a, agent: codex, prompt: x}}\n"
        ))
        .unwrap();
        let given = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let ok = check_inputs(&w, &given(&[("alvo", "src")])).unwrap();
        assert_eq!(ok.get("modo").map(String::as_str), Some("rapido"), "padrão aplicado");
        assert!(!ok.contains_key("seco"));

        let err = check_inputs(&w, &given(&[("modo", "medio"), ("seco", "sim"), ("extra", "1")])).unwrap_err();
        let got: Vec<_> = err.iter().map(|d| d.code).collect();
        assert_eq!(got, ["input_missing", "input_invalid", "input_invalid", "input_unknown"]);
    }




    #[test]
    fn controle_de_fluxo_certo_nao_tem_problemas() {
        let src = format!(
            "{BASE}steps:\n  - id: a\n    agent: codex\n    prompt: liste\n    output: {{format: json}}\n    outputs:\n      itens: {{type: list}}\n    on_error: continue\n  - id: b\n    agent: claude\n    needs: [a]\n    when: \"failed('a') or steps.a.outputs.itens != []\"\n    for_each: \"{{{{ steps.a.outputs.itens }}}}\"\n    max_items: 10\n    retry: {{max: 2, wait: 5s}}\n    prompt: \"item {{{{ item_index }}}}: {{{{ item }}}}\"\n  - id: c\n    type: reduce\n    needs: [b]\n    op: filter\n    from: \"{{{{ steps.b.outputs.result }}}}\"\n    where: \"item != null\"\n  - {{id: d, type: reduce, needs: [c], op: template, template: \"{{{{ steps.c.outputs.result }}}}\"}}\n"
        );
        assert_eq!(codes(&src), []);
    }

    #[test]
    fn do_laco_so_da_para_citar_a_lista() {
        let wf = |extra: &str, cited: &str| {
            format!(
                "{BASE}inputs: [{{id: l}}]\nsteps:\n  - {{id: a, agent: codex, prompt: x, for_each: \"{{{{ inputs.l }}}}\", max_items: 2, outputs: {{nota: {{type: number}}}}{extra}}}\n  - {{id: b, agent: codex, prompt: \"{{{{ steps.a.outputs.{cited} }}}}\"}}\n"
            )
        };
        assert_eq!(codes(&wf("", "result")), []);
        assert_eq!(codes(&wf("", "nota")), [("no_outputs", 6)], "a nota é de cada item");
        assert_eq!(codes(&wf(", on_error: default, defaults: {result: []}", "result")), []);
        assert_eq!(codes(&wf(", on_error: default, defaults: {nota: 0}", "result")), [("default_unknown", 5)]);
    }

    #[test]
    fn padrao_desconhecido_vale_para_saidas_que_o_passo_nao_declara() {
        // `reduce` e o laço têm saídas sem `outputs`: o erro de digitação em `defaults` não passa calado.
        let reduce = |defaults: &str| {
            format!("{BASE}inputs: [{{id: l}}]\nsteps:\n  - {{id: r, type: reduce, op: count, from: \"{{{{ inputs.l }}}}\", on_error: default, defaults: {defaults}}}\n")
        };
        assert_eq!(codes(&reduce("{result: 0}")), []);
        assert_eq!(codes(&reduce("{resultado: 0}")), [("default_unknown", 5)]);
        let each = format!(
            "{BASE}inputs: [{{id: l}}]\nsteps:\n  - {{id: a, agent: codex, prompt: x, for_each: \"{{{{ inputs.l }}}}\", max_items: 2, on_error: default, defaults: {{resultado: []}}}}\n"
        );
        assert_eq!(codes(&each), [("default_unknown", 5)]);
        // Sem saídas próprias, os `defaults` são livres (lidos por `json.<campo>`).
        let free = format!("{BASE}steps:\n  - {{id: a, agent: codex, prompt: x, on_error: default, defaults: {{nota: 0}}}}\n");
        assert_eq!(codes(&free), []);
    }

    #[test]
    fn a_revisao_diz_quem_e_os_itens_tem_nome() {
        let wf = |extra: &str| format!("{BASE}inputs: [{{id: l}}]\nsteps:\n  - {{id: a, agent: codex, prompt: x{extra}}}\n");
        let found = |extra: &str| validate(&parse(&wf(extra)).unwrap()).into_iter().map(|d| d.code).collect::<Vec<_>>();
        for ok in ["level: strong", "agent: claude, model: opus, rounds: 0", "preset: Revisor, on_reject: continue, timeout: 10m", "confirm: true", "level: light, confirm: true"] {
            assert_eq!(found(&format!(", review: {{{ok}}}")), [] as [&str; 0], "{ok}");
        }
        for (bad, code) in [
            ("{}", "review_invalid"), ("{confirm: true, rounds: 1}", "review_invalid"), ("{level: strong, rounds: 9}", "review_invalid"),
            ("{level: forte}", "invalid_level"), ("{level: strong, model: opus}", "level_with_agent"), ("{level: strong, prompt: '{{ item }}'}", "item_without_loop"),
        ] {
            assert_eq!(found(&format!(", review: {bad}")), [code], "{bad}");
        }
        let each = ", for_each: '{{ inputs.l }}', max_items: 2";
        assert_eq!(found(&format!("{each}, item_id: nome, item_needs: depois, review: {{level: '{{{{ item.nivel }}}}'}}")), [] as [&str; 0]);
        assert_eq!(found(&format!("{each}, item_needs: depois")), ["for_each_invalid"]);
        // Só o passo de agent os aceita, e os do laço pedem o laço.
        assert!(parse(&wf(", item_id: nome")).is_err() && parse(&wf(", review: {level: strong, nada: 1}")).is_err());
        assert!(parse(&format!("{BASE}steps:\n  - {{id: a, message: ok, review: {{confirm: true}}}}\n")).is_err());
    }

    #[test]
    fn controle_de_fluxo_com_problemas() {
        let src = format!(
            "{BASE}steps:\n  - id: a\n    agent: codex\n    prompt: \"{{{{ item }}}}\"\n    when: \"steps.b.output == 'x'\"\n    on_error: default\n  - id: b\n    agent: codex\n    prompt: \"{{{{ steps.a.outputs.nada }}}}\"\n    for_each: \"{{{{ steps.a.output }}}}\"\n    retry: {{max: 11}}\n  - id: c\n    type: reduce\n    op: pick\n    retry: {{max: 1}}\n    from: \"lista {{{{ steps.a.output }}}}\"\n"
        );
        let got: Vec<&str> = validate(&parse(&src).unwrap()).iter().map(|d| d.code).collect();
        for code in [
            "item_without_loop",
            "step_not_before",
            "defaults_missing",
            "no_outputs",
            "for_each_invalid",
            "retry_range",
            "retry_not_agent",
            "reduce_invalid",
        ] {
            assert!(got.contains(&code), "falta {code} em {got:?}");
        }
        let src = format!("{BASE}steps:\n  - id: a\n    agent: codex\n    prompt: oi\n    when: \"steps.a.output ==\"\n");
        assert_eq!(codes(&src), [("when_invalid", 7)]);

        // Condições (`when` e `where`) conferem `.json`, `.outputs` e passos sem saída como nos prompts.
        let bad_conds = format!(
            "{BASE}steps:\n  - id: a\n    agent: codex\n    prompt: oi\n  - id: ok\n    type: confirm\n    message: pode?\n  - id: b\n    agent: codex\n    prompt: oi\n    when: \"steps.a.json.x == 1 or steps.a.outputs.nao_existe == 1 or steps.ok.output == 'sim'\"\n"
        );
        let got: Vec<&str> = validate(&parse(&bad_conds).unwrap()).iter().map(|d| d.code).collect();
        assert_eq!(got, ["no_json", "no_outputs", "no_output"]);
    }
}
