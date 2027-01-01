//! O controle de fluxo, em funções puras que o executor (`manager/workflows.rs`) chama:
//!
//! - [`Condition`]: a linguagem pequena do `when:` e do `where:` de um `reduce filter`. Sem `eval` e sem efeito:
//!   comparações (`==`, `!=`, `<`, `<=`, `>`, `>=`, `in`), lógica (`and`, `or`, `not`), parênteses, literais (texto
//!   entre aspas, número, `true`, `false`, `null`, lista `[a, b]`), referências sem chaves (`inputs.x`,
//!   `steps.x.outputs.y.caminho`, `steps.x.error`, `item`, `item_index`, `run.id`...) e só as funções
//!   `contains(a, b)`, `exists(ref)`, `length(a)`, `lower(a)`, `failed('id')`, `succeeded('id')` e `skipped('id')`. Até
//!   [`MAX_CONDITION_CHARS`] caracteres e [`MAX_DEPTH`] níveis.
//! - [`read_outputs`]: as saídas tipadas (`outputs:`) de uma resposta, conferidas pelo tipo (e pelo schema, no `json`).
//! - [`items`]: a lista de um `for_each`; [`single_ref`]: a referência única de `for_each` e do `from` do `reduce`.
//! - [`reduce`]: as operações do passo `reduce`, determinísticas.
//!
//! O valor de uma referência vem de [`Context::value`] (JSON); números comparam pelo valor (`3 == 3.0`), e verdadeiro ou
//! falso é igual ao texto dele (`true == 'true'`).

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::interp::{Context, Ref, Template, parse_ref, text_of, walk};
use super::spec::{ItemError, MAX_CONDITION_CHARS, OutputDecl, ReduceOp, ReduceStep, ValueType};

/// Níveis de aninhamento de uma condição.
pub const MAX_DEPTH: usize = 32;
/// As funções da linguagem e quantos argumentos cada uma pede.
const FUNCS: [(&str, usize); 7] =
    [("contains", 2), ("exists", 1), ("length", 1), ("lower", 1), ("failed", 1), ("succeeded", 1), ("skipped", 1)];

/// As que falam do estado de um passo, pelo id entre aspas.
fn reads_state(name: &str) -> bool {
    matches!(name, "failed" | "succeeded" | "skipped")
}

/// O estado de um passo, como as funções `failed`, `succeeded` e `skipped` o veem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Succeeded,
    Failed,
    Skipped,
    /// Ainda não acabou (ou foi cancelado).
    Other,
}

/// Um erro de leitura ou de avaliação, com o byte onde aparece (`None`: a condição toda).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CondError {
    pub offset: Option<usize>,
    pub message: String,
}

impl std::fmt::Display for CondError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn err<T>(offset: impl Into<Option<usize>>, message: impl Into<String>) -> Result<T, CondError> {
    Err(CondError { offset: offset.into(), message: message.into() })
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Lit(Value),
    Ref { at: usize, raw: String, reference: Ref },
    List(Vec<Node>),
    Call { at: usize, name: &'static str, args: Vec<Node> },
    Not(usize, Box<Node>),
    Bin { at: usize, op: &'static str, left: Box<Node>, right: Box<Node> },
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Num(f64),
    Op(&'static str),
    End,
}

/// Uma condição já lida.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    root: Node,
}

impl Condition {
    pub fn parse(src: &str) -> Result<Condition, CondError> {
        if src.chars().count() > MAX_CONDITION_CHARS {
            return err(None, format!("a condição passa de {MAX_CONDITION_CHARS} caracteres"));
        }
        if src.trim().is_empty() {
            return err(None, "a condição está vazia");
        }
        let toks = lex(src)?;
        let mut p = CondParser { toks, i: 0 };
        let root = p.or(0)?;
        if let (at, tok) = p.peek()
            && *tok != Tok::End
        {
            return err(at, format!("sobrou {} no fim da condição", show_tok(tok)));
        }
        Ok(Condition { root })
    }

    /// As referências, com a posição.
    pub fn refs(&self) -> Vec<(usize, Ref)> {
        let mut out = Vec::new();
        visit(&self.root, &mut |n| {
            if let Node::Ref { at, reference, .. } = n {
                out.push((*at, reference.clone()));
            }
        });
        out
    }

    /// Os passos citados em `failed`/`succeeded`/`skipped`, com a posição.
    pub fn state_steps(&self) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        visit(&self.root, &mut |n| {
            if let Node::Call { at, name, args } = n
                && reads_state(name)
                && let Some(Node::Lit(Value::String(id))) = args.first()
            {
                out.push((*at, id.clone()));
            }
        });
        out
    }

    /// Os passos citados: nas referências e em `failed`/`succeeded`/`skipped`, com a posição.
    pub fn steps(&self) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        visit(&self.root, &mut |n| match n {
            Node::Ref { at, reference, .. } => out.extend(reference.step().map(|s| (*at, s.to_owned()))),
            Node::Call { at, name, args } if reads_state(name) => {
                if let Some(Node::Lit(Value::String(id))) = args.first() {
                    out.push((*at, id.clone()));
                }
            }
            _ => {}
        });
        out
    }

    /// Se a condição fala do passo `id` (então ela decide sobre um passo que falhou ou foi pulado).
    pub fn mentions(&self, id: &str) -> bool {
        self.steps().iter().any(|(_, s)| s == id)
    }

    pub fn eval(&self, ctx: &Context, states: &HashMap<String, StepState>) -> Result<bool, CondError> {
        match eval(&self.root, ctx, states)? {
            Value::Bool(b) => Ok(b),
            other => err(None, format!("a condição precisa dar verdadeiro ou falso, e deu {}", show(&other))),
        }
    }
}

fn visit(node: &Node, f: &mut impl FnMut(&Node)) {
    f(node);
    match node {
        Node::List(items) | Node::Call { args: items, .. } => items.iter().for_each(|n| visit(n, f)),
        Node::Not(_, inner) => visit(inner, f),
        Node::Bin { left, right, .. } => {
            visit(left, f);
            visit(right, f);
        }
        Node::Lit(_) | Node::Ref { .. } => {}
    }
}

fn lex(src: &str) -> Result<Vec<(usize, Tok)>, CondError> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'\'' || c == b'"' {
            let mut text = String::new();
            let mut j = i + 1;
            let mut closed = false;
            while j < b.len() {
                if b[j] == b'\\' && j + 1 < b.len() && (b[j + 1] == c || b[j + 1] == b'\\') {
                    text.push(b[j + 1] as char);
                    j += 2;
                    continue;
                }
                if b[j] == c {
                    closed = true;
                    break;
                }
                let ch = src[j..].chars().next().expect("ainda há texto");
                text.push(ch);
                j += ch.len_utf8();
            }
            if !closed {
                return err(i, "texto entre aspas sem a aspa que o fecha");
            }
            out.push((i, Tok::Str(text)));
            i = j + 1;
        } else if c.is_ascii_digit() || (c == b'-' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
                j += 1;
            }
            let n: f64 = src[i..j].parse().map_err(|_| CondError { offset: Some(i), message: format!("número inválido `{}`", &src[i..j]) })?;
            out.push((i, Tok::Num(n)));
            i = j;
        } else if c == b'_' || c.is_ascii_alphabetic() {
            let mut j = i + 1;
            while j < b.len() && (b[j] == b'_' || b[j] == b'-' || b[j] == b'.' || b[j].is_ascii_alphanumeric()) {
                j += 1;
            }
            out.push((i, Tok::Ident(src[i..j].to_owned())));
            i = j;
        } else {
            let two = src.get(i..i + 2).unwrap_or("");
            let op: &'static str = match two {
                "==" => "==",
                "!=" => "!=",
                "<=" => "<=",
                ">=" => ">=",
                _ => match c {
                    b'<' => "<",
                    b'>' => ">",
                    b'(' => "(",
                    b')' => ")",
                    b'[' => "[",
                    b']' => "]",
                    b',' => ",",
                    _ => {
                        let ch = src[i..].chars().next().unwrap_or('?');
                        return err(
                            i,
                            format!("`{ch}` fora da linguagem da condição (use ==, !=, <, <=, >, >=, in, and, or, not, parênteses e aspas)"),
                        );
                    }
                },
            };
            out.push((i, Tok::Op(op)));
            i += op.len();
        }
    }
    out.push((src.len(), Tok::End));
    Ok(out)
}

fn show_tok(tok: &Tok) -> String {
    match tok {
        Tok::Ident(s) => format!("`{s}`"),
        Tok::Str(s) => format!("o texto '{s}'"),
        Tok::Num(n) => format!("o número {n}"),
        Tok::Op(o) => format!("`{o}`"),
        Tok::End => "o fim".into(),
    }
}

struct CondParser {
    toks: Vec<(usize, Tok)>,
    i: usize,
}

impl CondParser {
    fn peek(&self) -> (usize, &Tok) {
        let (at, tok) = &self.toks[self.i];
        (*at, tok)
    }

    fn next(&mut self) -> (usize, Tok) {
        let item = self.toks[self.i].clone();
        if self.i + 1 < self.toks.len() {
            self.i += 1;
        }
        item
    }

    fn word(&self, w: &str) -> bool {
        matches!(self.peek().1, Tok::Ident(s) if s == w)
    }

    fn op(&self, o: &str) -> bool {
        matches!(self.peek().1, Tok::Op(s) if *s == o)
    }

    fn deep(&self, depth: usize) -> Result<(), CondError> {
        if depth > MAX_DEPTH { err(self.peek().0, format!("condição funda demais (mais de {MAX_DEPTH} níveis)")) } else { Ok(()) }
    }

    fn or(&mut self, depth: usize) -> Result<Node, CondError> {
        self.deep(depth)?;
        let mut left = self.and(depth + 1)?;
        while self.word("or") {
            let (at, _) = self.next();
            let right = self.and(depth + 1)?;
            left = Node::Bin { at, op: "or", left: Box::new(left), right: Box::new(right) };
        }
        Ok(left)
    }

    fn and(&mut self, depth: usize) -> Result<Node, CondError> {
        self.deep(depth)?;
        let mut left = self.not(depth + 1)?;
        while self.word("and") {
            let (at, _) = self.next();
            let right = self.not(depth + 1)?;
            left = Node::Bin { at, op: "and", left: Box::new(left), right: Box::new(right) };
        }
        Ok(left)
    }

    fn not(&mut self, depth: usize) -> Result<Node, CondError> {
        self.deep(depth)?;
        if self.word("not") {
            let (at, _) = self.next();
            return Ok(Node::Not(at, Box::new(self.not(depth + 1)?)));
        }
        self.cmp(depth + 1)
    }

    fn cmp(&mut self, depth: usize) -> Result<Node, CondError> {
        let left = self.primary(depth + 1)?;
        let op: Option<&'static str> = match self.peek().1 {
            Tok::Op(o @ ("==" | "!=" | "<" | "<=" | ">" | ">=")) => Some(o),
            Tok::Ident(w) if w == "in" => Some("in"),
            _ => None,
        };
        let Some(op) = op else { return Ok(left) };
        let (at, _) = self.next();
        let right = self.primary(depth + 1)?;
        Ok(Node::Bin { at, op, left: Box::new(left), right: Box::new(right) })
    }

    fn primary(&mut self, depth: usize) -> Result<Node, CondError> {
        self.deep(depth)?;
        let (at, tok) = self.next();
        match tok {
            Tok::Str(s) => Ok(Node::Lit(Value::String(s))),
            Tok::Num(n) => Ok(Node::Lit(serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number))),
            Tok::Op("(") => {
                let inner = self.or(depth + 1)?;
                if !self.op(")") {
                    return err(self.peek().0, "falta o `)` que fecha o parêntese");
                }
                self.next();
                Ok(inner)
            }
            Tok::Op("[") => {
                let mut items = Vec::new();
                if !self.op("]") {
                    loop {
                        items.push(self.primary(depth + 1)?);
                        if self.op(",") {
                            self.next();
                            continue;
                        }
                        break;
                    }
                }
                if !self.op("]") {
                    return err(self.peek().0, "falta o `]` que fecha a lista");
                }
                self.next();
                Ok(Node::List(items))
            }
            Tok::Ident(word) => match word.as_str() {
                "true" => Ok(Node::Lit(Value::Bool(true))),
                "false" => Ok(Node::Lit(Value::Bool(false))),
                "null" => Ok(Node::Lit(Value::Null)),
                "and" | "or" | "not" | "in" => err(at, format!("`{word}` fora do lugar")),
                _ if self.op("(") => self.call(at, &word, depth),
                _ => {
                    let reference = parse_ref(&word).map_err(|message| CondError { offset: Some(at), message })?;
                    Ok(Node::Ref { at, raw: word, reference })
                }
            },
            other => err(at, format!("esperava um valor, e veio {}", show_tok(&other))),
        }
    }

    fn call(&mut self, at: usize, word: &str, depth: usize) -> Result<Node, CondError> {
        let Some((name, arity)) = FUNCS.iter().find(|(n, _)| *n == word).copied() else {
            let names: Vec<&str> = FUNCS.iter().map(|(n, _)| *n).collect();
            return err(at, format!("a função `{word}` não existe (as funções são: {})", names.join(", ")));
        };
        self.next();
        let mut args = Vec::new();
        if !self.op(")") {
            loop {
                args.push(self.or(depth + 1)?);
                if self.op(",") {
                    self.next();
                    continue;
                }
                break;
            }
        }
        if !self.op(")") {
            return err(self.peek().0, format!("falta o `)` que fecha `{name}(`"));
        }
        self.next();
        if args.len() != arity {
            return err(at, format!("`{name}` pede {arity} argumento(s), e recebeu {}", args.len()));
        }
        match name {
            "exists" if !matches!(args[0], Node::Ref { .. }) => err(at, "`exists` pede uma referência, como `exists(steps.a.outputs.x)`"),
            "failed" | "succeeded" | "skipped" if !matches!(args[0], Node::Lit(Value::String(_))) => {
                err(at, format!("`{name}` pede o id do passo entre aspas, como `{name}('a')`"))
            }
            _ => Ok(Node::Call { at, name, args }),
        }
    }
}

fn eval(node: &Node, ctx: &Context, states: &HashMap<String, StepState>) -> Result<Value, CondError> {
    Ok(match node {
        Node::Lit(v) => v.clone(),
        Node::Ref { at, raw, reference } => match ctx.value(reference) {
            Ok(v) => v,
            Err(_) => return err(*at, format!("`{raw}` não tem valor (use `exists({raw})` antes, se ele pode faltar)")),
        },
        Node::List(items) => Value::Array(items.iter().map(|n| eval(n, ctx, states)).collect::<Result<_, _>>()?),
        Node::Not(at, inner) => match eval(inner, ctx, states)? {
            Value::Bool(b) => Value::Bool(!b),
            other => return err(*at, format!("`not` pede verdadeiro ou falso, e recebeu {}", show(&other))),
        },
        Node::Call { at, name, args } => match *name {
            "exists" => {
                let Node::Ref { reference, .. } = &args[0] else { unreachable!("conferido na leitura") };
                Value::Bool(ctx.value(reference).is_ok_and(|v| !v.is_null()))
            }
            "contains" => Value::Bool(contains(*at, &eval(&args[0], ctx, states)?, &eval(&args[1], ctx, states)?)?),
            "length" => match eval(&args[0], ctx, states)? {
                Value::String(s) => Value::from(s.chars().count()),
                Value::Array(items) => Value::from(items.len()),
                Value::Object(map) => Value::from(map.len()),
                other => return err(*at, format!("`length` pede um texto, uma lista ou um objeto, e recebeu {}", show(&other))),
            },
            "lower" => match eval(&args[0], ctx, states)? {
                Value::String(s) => Value::String(s.to_lowercase()),
                other => return err(*at, format!("`lower` pede um texto, e recebeu {}", show(&other))),
            },
            state => {
                let Node::Lit(Value::String(id)) = &args[0] else { unreachable!("conferido na leitura") };
                let now = states.get(id).copied().unwrap_or(StepState::Other);
                let wanted = match state {
                    "failed" => StepState::Failed,
                    "succeeded" => StepState::Succeeded,
                    _ => StepState::Skipped,
                };
                Value::Bool(now == wanted)
            }
        },
        Node::Bin { at, op, left, right } => {
            let l = eval(left, ctx, states)?;
            if matches!(*op, "and" | "or") {
                let Value::Bool(lb) = l else {
                    return err(*at, format!("`{op}` pede verdadeiro ou falso dos dois lados, e recebeu {}", show(&l)));
                };
                if (*op == "and" && !lb) || (*op == "or" && lb) {
                    return Ok(Value::Bool(lb));
                }
                return match eval(right, ctx, states)? {
                    Value::Bool(rb) => Ok(Value::Bool(rb)),
                    other => err(*at, format!("`{op}` pede verdadeiro ou falso dos dois lados, e recebeu {}", show(&other))),
                };
            }
            let r = eval(right, ctx, states)?;
            match *op {
                "==" => Value::Bool(same(&l, &r)),
                "!=" => Value::Bool(!same(&l, &r)),
                "in" => Value::Bool(contains(*at, &r, &l)?),
                _ => Value::Bool(order(*at, op, &l, &r)?),
            }
        }
    })
}

/// Igualdade com números pelo valor e verdadeiro ou falso também pelo texto.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Bool(b), Value::String(s)) | (Value::String(s), Value::Bool(b)) => s == if *b { "true" } else { "false" },
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn contains(at: usize, hay: &Value, needle: &Value) -> Result<bool, CondError> {
    match hay {
        Value::String(h) => match needle {
            Value::String(n) => Ok(h.contains(n.as_str())),
            other => err(at, format!("`contains` num texto pede outro texto, e recebeu {}", show(other))),
        },
        Value::Array(items) => Ok(items.iter().any(|it| same(it, needle))),
        other => err(at, format!("`contains` pede um texto ou uma lista, e recebeu {}", show(other))),
    }
}

fn order(at: usize, op: &str, l: &Value, r: &Value) -> Result<bool, CondError> {
    let (less, equal) = match (l, r) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or_default(), b.as_f64().unwrap_or_default());
            (a < b, a == b)
        }
        (Value::String(a), Value::String(b)) => (a < b, a == b),
        _ => return err(at, format!("`{op}` compara número com número ou texto com texto, e recebeu {} e {}", show(l), show(r))),
    };
    Ok(match op {
        "<" => less,
        "<=" => less || equal,
        ">" => !less && !equal,
        _ => !less,
    })
}

/// Um valor para a mensagem, cortado.
fn show(value: &Value) -> String {
    let text = match value {
        Value::Null => return "null".into(),
        Value::String(s) => format!("o texto \"{s}\""),
        Value::Bool(b) => return b.to_string(),
        Value::Number(n) => format!("o número {n}"),
        Value::Array(_) => format!("a lista {value}"),
        Value::Object(_) => format!("o objeto {value}"),
    };
    if text.chars().count() > 80 { format!("{}…", text.chars().take(80).collect::<String>()) } else { text }
}

/// A referência única de um texto `{{ ref }}` (sem filtro), como em `for_each` e no `from` do `reduce`.
pub fn single_ref(text: &str) -> Result<Ref, String> {
    let trimmed = text.trim();
    let template = Template::parse(trimmed).map_err(|e| e.message)?;
    match template.single_expr() {
        Some(expr) if expr.filters.is_empty() => Ok(expr.reference.clone()),
        _ => Err(format!("escreva uma referência só, sem filtro, como `{{{{ steps.x.outputs.y }}}}` (veio `{trimmed}`)")),
    }
}

/// Os itens de uma lista: a lista JSON, ou um texto com uma lista JSON, ou as linhas não vazias do texto.
pub fn items(value: &Value) -> Result<Vec<Value>, String> {
    match value {
        Value::Array(items) => Ok(items.clone()),
        Value::String(text) => match serde_json::from_str::<Value>(text.trim()) {
            Ok(Value::Array(items)) => Ok(items),
            _ => Ok(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| Value::String(l.to_owned())).collect()),
        },
        other => Err(format!("precisa ser uma lista, e é {}", show(other))),
    }
}

/// De quais itens da lista cada um depende, pelas posições (`item_id` e `item_needs` do laço). Sem `item_needs`, nenhum
/// depende de outro. `Err`: nome que falta, repetido ou desconhecido, ou um ciclo.
pub fn item_order(each: &super::ForEach, list: &[Value]) -> Result<Vec<Vec<usize>>, String> {
    let (Some(id), Some(needs)) = (&each.item_id, &each.item_needs) else { return Ok(vec![Vec::new(); list.len()]) };
    let mut names: Vec<String> = Vec::with_capacity(list.len());
    for (k, item) in list.iter().enumerate() {
        let name = item.get(id).filter(|v| v.is_string() || v.is_number()).map(text_of).unwrap_or_default().trim().to_owned();
        if name.is_empty() {
            return Err(format!("o item {k} não tem o nome em `{id}`"));
        }
        if names.contains(&name) {
            return Err(format!("dois itens se chamam `{name}` em `{id}`"));
        }
        names.push(name);
    }
    let mut out = Vec::with_capacity(list.len());
    for (k, item) in list.iter().enumerate() {
        let cited = match item.get(needs) {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(list)) => list.iter().map(text_of).collect(),
            Some(value @ (Value::String(_) | Value::Number(_))) => vec![text_of(value)],
            Some(other) => return Err(format!("`{needs}` do item `{}` precisa ser uma lista de nomes, e é {}", names[k], show(other))),
        };
        let mut deps = Vec::new();
        for name in cited.iter().map(|name| name.trim()).filter(|name| !name.is_empty()) {
            let at = names.iter().position(|n| n == name).ok_or_else(|| format!("o item `{}` espera `{name}`, que não está na lista", names[k]))?;
            if !deps.contains(&at) {
                deps.push(at);
            }
        }
        out.push(deps);
    }
    // Tira, a cada volta, quem só depende de quem já saiu; o que sobra está num ciclo.
    let mut done = vec![false; out.len()];
    while let Some(k) = (0..out.len()).find(|k| !done[*k] && out[*k].iter().all(|d| done[*d])) {
        done[k] = true;
    }
    let stuck: Vec<&str> = (0..out.len()).filter(|k| !done[*k]).map(|k| names[k].as_str()).collect();
    if stuck.is_empty() { Ok(out) } else { Err(format!("os itens esperam uns pelos outros em círculo: {}", stuck.join(", "))) }
}

/// O valor convertido para o tipo, ou o problema.
pub fn coerce(value: Value, kind: ValueType, of: Option<ValueType>) -> Result<Value, String> {
    match kind {
        ValueType::Text => Ok(Value::String(text_of(&value))),
        ValueType::Number => match &value {
            Value::Number(_) => Ok(value),
            // O inteiro fica inteiro: `42` lido como `42.0` não serve de número de issue.
            Value::String(s) => s
                .trim()
                .parse::<i64>()
                .ok()
                .map(serde_json::Number::from)
                .or_else(|| s.trim().parse::<f64>().ok().and_then(serde_json::Number::from_f64))
                .map(Value::Number)
                .ok_or_else(|| format!("`{}` não é um número", s.trim())),
            other => Err(format!("precisa ser número, e é {}", show(other))),
        },
        ValueType::Bool => match &value {
            Value::Bool(_) => Ok(value),
            Value::String(s) if s.trim().eq_ignore_ascii_case("true") => Ok(Value::Bool(true)),
            Value::String(s) if s.trim().eq_ignore_ascii_case("false") => Ok(Value::Bool(false)),
            other => Err(format!("precisa ser `true` ou `false`, e é {}", show(other))),
        },
        ValueType::Json => Ok(match value {
            Value::String(s) => serde_json::from_str(s.trim()).unwrap_or(Value::String(s)),
            other => other,
        }),
        ValueType::List => {
            let inner = of.unwrap_or(ValueType::Text);
            let list = items(&value)?;
            Ok(Value::Array(list.into_iter().map(|v| coerce(v, inner, None)).collect::<Result<_, _>>()?))
        }
    }
}

/// As saídas tipadas de uma resposta. Com JSON (`format: json`), cada uma sai do caminho `from` (ou do nome); sem, da
/// resposta inteira.
pub fn read_outputs(decls: &[OutputDecl], text: &str, json: Option<&Value>) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    for decl in decls {
        let raw = match json {
            Some(json) => {
                let path: Vec<String> = decl.from.as_deref().unwrap_or(&decl.name).split('.').map(str::to_owned).collect();
                walk(json, &path).map_err(|e| format!("saída `{}`: {e}", decl.name))?.clone()
            }
            None => Value::String(text.to_owned()),
        };
        let value = coerce(raw, decl.kind, decl.of).map_err(|e| format!("saída `{}`: {e}", decl.name))?;
        if let Some(schema) = &decl.schema {
            super::schema::check(schema, &value).map_err(|e| format!("saída `{}`: {e}", decl.name))?;
        }
        out.insert(decl.name.clone(), value);
    }
    Ok(out)
}

/// O resultado de um laço: um valor por item, na ordem (o que falhou vira `null` com `continue` e sai com `drop`).
pub fn collect_items(results: Vec<Option<Value>>, policy: ItemError) -> Value {
    Value::Array(
        results
            .into_iter()
            .filter_map(|r| match (r, policy) {
                (Some(v), _) => Some(v),
                (None, ItemError::Drop) => None,
                (None, _) => Some(Value::Null),
            })
            .collect(),
    )
}

/// O passo `reduce`: junta os valores de `from` (já resolvidos) pela operação. `ctx` e `states` servem ao `template` e
/// ao `filter` (que lê cada item em `item`).
pub fn reduce(
    step: &ReduceStep,
    values: Vec<Value>,
    ctx: &mut Context,
    states: &HashMap<String, StepState>,
) -> Result<Value, String> {
    // Uma referência só, que dá uma lista, vale pelos itens dela.
    let unwrapped = matches!(values.as_slice(), [Value::Array(_)]);
    let list: Vec<Value> = match values.as_slice() {
        [Value::Array(items)] => items.clone(),
        _ => values,
    };
    Ok(match step.op {
        ReduceOp::Concat => {
            let separator = step.separator.as_deref().unwrap_or("\n");
            Value::String(list.iter().map(text_of).collect::<Vec<_>>().join(separator))
        }
        ReduceOp::Merge => {
            let mut merged = Map::new();
            for (i, item) in list.into_iter().enumerate() {
                let Value::Object(map) = item else { return Err(format!("`merge` pede objetos, e o item {i} não é")) };
                merged.extend(map);
            }
            Value::Object(merged)
        }
        ReduceOp::Collect => Value::Array(list),
        ReduceOp::Count => Value::from(list.len()),
        ReduceOp::Pick => {
            let path: Vec<String> = step.path.as_deref().unwrap_or_default().split('.').map(str::to_owned).collect();
            let picked: Vec<Value> = list.iter().map(|item| walk(item, &path).cloned().unwrap_or(Value::Null)).collect();
            match picked.as_slice() {
                [one] if step.from.len() == 1 && !unwrapped => one.clone(),
                _ => Value::Array(picked),
            }
        }
        ReduceOp::Template => {
            let text = step.template.as_deref().unwrap_or_default();
            // Sem as marcas `<data>`: o resultado é um valor (comparado num `when`, mostrado num `confirm`, mandado a um
            // plugin). O passo que o cita num pedido é quem o marca como dado.
            Value::String(Template::parse(text).map_err(|e| e.message)?.render_raw(ctx).map_err(|e| e.to_string())?)
        }
        ReduceOp::Filter => {
            let condition = Condition::parse(step.filter.as_deref().unwrap_or_default()).map_err(|e| e.message)?;
            let mut kept = Vec::new();
            for (i, item) in list.into_iter().enumerate() {
                ctx.item = Some((i, item.clone()));
                if condition.eval(ctx, states).map_err(|e| e.message)? {
                    kept.push(item);
                }
            }
            ctx.item = None;
            Value::Array(kept)
        }
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::workflows::interp::StepValue;

    fn ctx() -> Context {
        let mut ctx = Context::new("run-1", "/projeto");
        ctx.inputs.insert("modo".into(), "rapido".into());
        let outputs = json!({"risco": "alto", "nota": 7, "itens": ["a", "b"]}).as_object().unwrap().clone();
        ctx.steps.insert("rev".into(), StepValue { text: "ok".into(), outputs, ..StepValue::default() });
        ctx.steps.insert("doc".into(), StepValue { failed: true, error: Some("quebrou".into()), ..StepValue::default() });
        ctx
    }

    fn states() -> HashMap<String, StepState> {
        HashMap::from([("rev".to_owned(), StepState::Succeeded), ("doc".to_owned(), StepState::Failed)])
    }

    fn check(src: &str) -> Result<bool, String> {
        Condition::parse(src).and_then(|c| c.eval(&ctx(), &states())).map_err(|e| e.message)
    }

    #[test]
    fn condicoes_avaliam_com_referencias_e_funcoes() {
        assert_eq!(check("steps.rev.outputs.risco != 'nenhum'"), Ok(true));
        assert_eq!(check("steps.rev.outputs.nota >= 7.0 and inputs.modo == \"rapido\""), Ok(true));
        assert_eq!(check("'b' in steps.rev.outputs.itens and not contains(steps.rev.output, 'x')"), Ok(true));
        assert_eq!(check("failed('doc') and succeeded('rev') and not skipped('rev')"), Ok(true));
        assert_eq!(check("contains(steps.doc.error, 'quebr')"), Ok(true));
        assert_eq!(check("exists(steps.rev.outputs.falta) or (1 < 2)"), Ok(true));
        assert_eq!(check("steps.rev.outputs.itens == ['a', 'b']"), Ok(true));
        assert_eq!(check("length(steps.rev.outputs.itens) == 2 and length('ação') == 4 and length([]) < 1"), Ok(true));
        assert_eq!(check("lower(steps.rev.output) == 'ok' and contains(lower('SIM, Aprovado'), 'sim')"), Ok(true));
        assert!(check("length(steps.rev.outputs.nota) > 1").unwrap_err().contains("`length` pede"));
        assert!(Condition::parse("length('rev') > 1").unwrap().steps().is_empty(), "o texto não é o id de um passo");
        // `or` não lê o outro lado quando o primeiro já decide.
        assert_eq!(check("true or steps.rev.outputs.falta == 1"), Ok(true));
    }

    #[test]
    fn entrada_bool_vale_como_verdadeiro_ou_falso() {
        let mut ctx = ctx();
        ctx.bools.insert("testar".into());
        let mut check = |value: &str, src: &str| {
            ctx.inputs.insert("testar".into(), value.into());
            Condition::parse(src).and_then(|c| c.eval(&ctx, &states())).map_err(|e| e.message)
        };
        for src in ["inputs.testar", "inputs.testar == true", "inputs.testar != false", "inputs.testar == 'true'"] {
            assert_eq!(check("true", src), Ok(true), "{src}");
            assert_eq!(check("false", src), Ok(false), "{src}");
        }
        assert_eq!(check("false", "not inputs.testar and inputs.testar == 'false'"), Ok(true));
    }

    #[test]
    fn condicoes_com_erro_dizem_onde() {
        let parse = |src: &str| Condition::parse(src).unwrap_err();
        assert!(parse("inputs.x ==").message.contains("esperava um valor"));
        assert!(parse("nada == 1").message.contains("não é uma referência"));
        assert_eq!(parse("x == 'a").offset, Some(5));
        assert!(parse("upper(x)").message.contains("não existe"));
        assert!(parse("failed(steps.a.output)").message.contains("entre aspas"));
        assert!(parse("inputs.a = 1").message.contains("fora da linguagem"));
        assert!(parse(&"x".repeat(501)).message.contains("passa de"));
        assert!(check("steps.rev.outputs.falta == 1").unwrap_err().contains("não tem valor"));
        assert!(check("steps.rev.outputs.nota < 'a'").unwrap_err().contains("compara"));
        assert!(check("steps.rev.outputs.nota").unwrap_err().contains("verdadeiro ou falso"));
        let c = Condition::parse("failed('doc') or steps.rev.outputs.x == 1").unwrap();
        assert!(c.mentions("doc") && c.mentions("rev") && !c.mentions("outro"));
    }

    #[test]
    fn saidas_tipadas() {
        let decl = |name: &str, kind: ValueType, from: Option<&str>| OutputDecl {
            name: name.into(),
            kind,
            of: None,
            from: from.map(str::to_owned),
            schema: None,
        };
        let json = json!({"a": {"n": "3"}, "ok": true, "lista": "x\ny"});
        let decls = [
            decl("n", ValueType::Number, Some("a.n")),
            decl("ok", ValueType::Bool, None),
            decl("lista", ValueType::List, None),
            decl("a", ValueType::Json, None),
        ];
        let out = read_outputs(&decls, "", Some(&json)).unwrap();
        assert_eq!(Value::Object(out), json!({"n": 3, "ok": true, "lista": ["x", "y"], "a": {"n": "3"}}));
        // O inteiro escrito em texto não ganha casa decimal.
        let number = |text: &str| read_outputs(&[decl("n", ValueType::Number, None)], text, None).unwrap()["n"].to_string();
        assert_eq!([number(" 42 "), number("7.5")], ["42", "7.5"]);
        assert!(read_outputs(&[decl("n", ValueType::Number, None)], "não", None).unwrap_err().contains("não é um número"));
        assert!(read_outputs(&[decl("z", ValueType::Text, None)], "", Some(&json)).unwrap_err().contains("não tem `z`"));
        let schema = OutputDecl { schema: Some(json!({"type": "object", "required": ["x"]})), ..decl("a", ValueType::Json, None) };
        assert!(read_outputs(&[schema], "", Some(&json)).unwrap_err().contains("falta o campo"));
    }

    #[test]
    fn referencia_unica_e_itens() {
        assert_eq!(single_ref(" {{ steps.a.outputs.l }} "), Ok(Ref::StepOutputs { step: "a".into(), name: "l".into(), path: vec![] }));
        assert!(single_ref("lista {{ steps.a.output }}").is_err());
        assert!(single_ref("{{ steps.a.output | trim }}").is_err());
        assert!(single_ref("{{ steps.a.output }} texto }}").is_err(), "texto literal depois da expressão não é referência única");
        assert!(single_ref(r"{{ steps.a.output }} \{{ literal }}").is_err());
        assert_eq!(items(&json!("[1, 2]")).unwrap(), [json!(1), json!(2)]);
        assert_eq!(items(&json!("a\n\n b ")).unwrap(), [json!("a"), json!("b")]);
        assert!(items(&json!(3)).is_err());
        let collected = |p| collect_items(vec![Some(json!(1)), None, Some(json!(3))], p);
        assert_eq!(collected(ItemError::Continue), json!([1, null, 3]));
        assert_eq!(collected(ItemError::Drop), json!([1, 3]));
    }

    #[test]
    fn a_ordem_dos_itens_sai_dos_nomes() {
        let each = |needs: Option<&str>| super::super::ForEach {
            from: String::new(), max_items: None, parallel: None, on_item_error: ItemError::Fail,
            item_id: Some("n".into()), item_needs: needs.map(Into::into),
        };
        let order = |list: Value| item_order(&each(Some("d")), list.as_array().unwrap());
        // Um nome só, uma lista, um número e o repetido.
        let list = json!([{"n": "a", "d": "b"}, {"n": "b", "d": [3, " a ", "a"]}, {"n": 3}]);
        assert_eq!(item_order(&each(None), list.as_array().unwrap()), Ok(vec![vec![]; 3]), "sem `item_needs`, os nomes nem são lidos");
        assert_eq!(order(list).unwrap_err(), "os itens esperam uns pelos outros em círculo: a, b");
        assert_eq!(order(json!([{"n": "a", "d": "b"}, {"n": "b", "d": [3, ""]}, {"n": 3, "d": null}])), Ok(vec![vec![1], vec![2], vec![]]));
        for (list, why) in [
            (json!(["a"]), "item 0"), (json!([{"n": ""}]), "item 0"), (json!([{"n": "a"}, {"n": "a"}]), "dois itens"),
            (json!([{"n": "a", "d": ["x"]}]), "`x`"), (json!([{"n": "a", "d": ["a"]}]), "círculo"), (json!([{"n": "a", "d": true}]), "lista de nomes"),
        ] {
            assert!(order(list.clone()).unwrap_err().contains(why), "{list}");
        }
    }

    #[test]
    fn operacoes_do_reduce() {
        let run = |op: ReduceOp, values: Vec<Value>, extra: fn(&mut ReduceStep)| {
            let mut step = ReduceStep { op, from: vec!["{{ steps.a.output }}".into()], ..ReduceStep::default() };
            extra(&mut step);
            reduce(&step, values, &mut ctx(), &states())
        };
        let list = vec![json!([{"n": 1, "a": "x"}, {"n": 2, "b": "y"}])];
        assert_eq!(run(ReduceOp::Concat, vec![json!(["a", 1])], |s| s.separator = Some(", ".into())), Ok(json!("a, 1")));
        assert_eq!(run(ReduceOp::Merge, list.clone(), |_| {}), Ok(json!({"n": 2, "a": "x", "b": "y"})));
        assert_eq!(run(ReduceOp::Collect, vec![json!(1), json!(2)], |_| {}), Ok(json!([1, 2])));
        assert_eq!(run(ReduceOp::Count, list.clone(), |_| {}), Ok(json!(2)));
        assert_eq!(run(ReduceOp::Pick, list.clone(), |s| s.path = Some("n".into())), Ok(json!([1, 2])));
        assert_eq!(run(ReduceOp::Pick, vec![json!([{"n": 5}])], |s| s.path = Some("n".into())), Ok(json!([5])), "lista de um item segue lista");
        assert_eq!(run(ReduceOp::Pick, vec![json!({"n": 5})], |s| s.path = Some("n".into())), Ok(json!(5)));
        assert_eq!(
            run(ReduceOp::Template, vec![], |s| s.template = Some("modo {{ inputs.modo }}".into())),
            Ok(json!("modo rapido"))
        );
        // O texto montado é um valor, não um pedido: as marcas `<data>` entram só quando outro passo o cita.
        assert_eq!(
            run(ReduceOp::Template, vec![], |s| s.template = Some("risco {{ steps.rev.outputs.risco }}".into())),
            Ok(json!("risco alto"))
        );
        assert_eq!(run(ReduceOp::Filter, list.clone(), |s| s.filter = Some("item.n > 1".into())), Ok(json!([{"n": 2, "b": "y"}])));
        assert_eq!(
            run(ReduceOp::Filter, list.clone(), |s| s.filter = Some("succeeded('rev') and failed('doc') and item.n == 1".into())),
            Ok(json!([{"n": 1, "a": "x"}])),
            "filter enxerga os estados dos passos anteriores"
        );
        assert!(run(ReduceOp::Merge, vec![json!([1])], |_| {}).unwrap_err().contains("objetos"));
    }
}
