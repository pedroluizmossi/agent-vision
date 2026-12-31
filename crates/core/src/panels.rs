//! Os painéis que o agent monta na resposta (ADR 0066): acha os blocos `spec` de um texto e confere cada um, para o agent
//! saber o que errou. Quem desenha é o app (`app/src/components/json-render`); quem devolve o erro é `manager/panels.rs`.
//!
//! - **O catálogo vem do app** (`panels/catalog.json`, regerado por `src/json-render-catalog.test.ts`): componente ou campo
//!   novo não é escrito duas vezes.
//! - **O que o app conserta sozinho não é erro** (`visible`, `on` ou `repeat` soltos na linha ou dentro de `props`).
//! - **O que passaria calado é erro:** um formulário que nunca manda nada ao agent, um botão sem ação, um elemento que
//!   ninguém mostra, um arquivo que não existe.
//! - **O texto é de um agent:** nada aqui executa ou segue o que ele diz. Arquivo só dentro da pasta da tarefa, por
//!   [`crate::nofollow`].

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Read;
use std::path::{Component, Path};
use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::nofollow::Dir;

mod text;

/// Maior bloco que o app desenha (`MAX_SPEC`).
const MAX_SPEC: usize = 64 * 1024;
/// Problemas devolvidos de uma vez.
pub const MAX_PROBLEMS: usize = 8;
const MAX_PROBLEM: usize = 240;
/// Maior arquivo de dados que a conferência abre; o app lê até o limite da rota de arquivos.
const MAX_DATA: u64 = 4 * 1024 * 1024;
/// Maior arquivo que a prévia do app mostra (`MAX_HTML`).
const MAX_HTML: u64 = 128 * 1024;
const MAX_DEPTH: usize = 40;
/// Partes de um `path`. Sem este teto, um bloco pequeno monta um valor tão fundo que percorrê-lo estoura a pilha do daemon.
const MAX_PATH: usize = 32;

/// O que ensina o agent a montar painéis. `docs/referencia/paineis.md` mostra o mesmo texto.
pub const GUIDE: &str = include_str!("panels/guide.md");

/// Um painel que o usuário respondeu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PanelAnswer {
    /// Qual painel, pela marca que o app calcula do conteúdo dele.
    pub id: String,
    /// O que estava preenchido; `null` se passou do tamanho guardado.
    #[ts(type = "unknown")]
    pub values: Value,
    /// A mensagem da fila que leva a resposta: tirá-la de lá reabre o painel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub message: Option<Uuid>,
    pub at: DateTime<Utc>,
}

/// O que o app manda junto da mensagem que responde a um painel.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelReply {
    pub id: String,
    #[serde(default)]
    pub values: Value,
}

impl PanelReply {
    pub fn is_valid(&self) -> bool {
        (1..=64).contains(&self.id.len()) && self.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }
}

/// Um painel recusado: o que vai no evento do turno que pede a correção.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub problems: Vec<String>,
    /// Quais painéis tinham erro, por [`id`].
    pub panels: Vec<String>,
    pub attempt: u32,
    pub max: u32,
}

static CATALOG: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("panels/catalog.json")).expect("catálogo de painéis inválido"));

/// As ações da biblioteca que valem sem estar no catálogo, com os campos que precisam ter.
const BUILTIN: &[(&str, &[&str])] =
    &[("setState", &["statePath", "value"]), ("pushState", &["statePath", "value"]), ("removeState", &["statePath", "index"]), ("validateForm", &[])];
/// Os componentes que a pessoa preenche.
const FIELDS: &[&str] = &["Input", "Select", "Checkbox", "Slider"];
/// O que fica no elemento, e não em `props`.
const ELEMENT_KEYS: &[&str] = &["visible", "on", "repeat"];

/// Os blocos `spec` que são painéis. `spec` também é a linguagem dos pacotes RPM: só conta o que começa como um painel, a
/// mesma regra do `hasPanel` do app.
pub fn blocks(text: &str) -> Vec<String> {
    split(text).into_iter().filter_map(|part| if let Part::Panel(code) = part { Some(code) } else { None }).collect()
}

/// A marca de um painel, a mesma do `panelId` do app: por ela o app sabe qual recolher.
pub fn id(code: &str) -> String {
    let (mut a, mut b) = (0xdead_beef_u32, 0x41c6_ce57_u32);
    for c in code.trim().chars() {
        a = (a ^ c as u32).wrapping_mul(2_654_435_761);
        b = (b ^ c as u32).wrapping_mul(1_597_334_677);
    }
    a = (a ^ (a >> 16)).wrapping_mul(2_246_822_507) ^ (b ^ (b >> 13)).wrapping_mul(3_266_489_909);
    b = (b ^ (b >> 16)).wrapping_mul(2_246_822_507) ^ (a ^ (a >> 13)).wrapping_mul(3_266_489_909);
    format!("{b:08x}{a:08x}")
}

/// A resposta com os painéis corrigidos no lugar dos recusados (`wrong`, por [`id`]): a correção troca o painel, e não o que
/// o agent tinha escrito em volta. Correção sem painel nenhum entra no fim, como texto.
pub fn replace_panels(answer: &str, wrong: &[String], fix: &str) -> String {
    let mut fixed = blocks(fix).into_iter().peekable();
    if fixed.peek().is_none() {
        return format!("{}\n\n{}", answer.trim_end(), fix.trim()).trim().to_owned();
    }
    let parts = split(answer);
    let is_wrong = |part: &Part| matches!(part, Part::Panel(code) if wrong.contains(&id(code)));
    let mut left = parts.iter().filter(|part| is_wrong(part)).count();
    let mut out = String::new();
    let put = |out: &mut String, code: &str| {
        // A cerca precisa ser maior que qualquer uma dentro do bloco.
        let ticks = "`".repeat(code.split(|c| c != '`').map(str::len).max().unwrap_or(0).max(2) + 1);
        out.push_str(&format!("{ticks}spec\n{}\n{ticks}\n", code.trim_end()));
    };
    for part in &parts {
        match part {
            Part::Text(text) => out.push_str(text),
            Part::Panel(_) if is_wrong(part) => {
                left -= 1;
                let take = if left == 0 { usize::MAX } else { 1 };
                fixed.by_ref().take(take).for_each(|code| put(&mut out, &code));
            }
            Part::Panel(code) => put(&mut out, code),
        }
    }
    fixed.for_each(|code| {
        out.push('\n');
        put(&mut out, &code);
    });
    out.trim().to_owned()
}

enum Part {
    Text(String),
    Panel(String),
}

fn split(text: &str) -> Vec<Part> {
    let (mut parts, mut plain) = (Vec::new(), String::new());
    let mut lines = text.lines();
    let push = |to: &mut String, line: &str| {
        to.push_str(line);
        to.push('\n');
    };
    while let Some(line) = lines.next() {
        let Some((mark, size, info)) = fence(line) else {
            push(&mut plain, line);
            continue;
        };
        // Dentro de uma lista, o bloco vem recuado: o recuo da cerca não é do conteúdo, como no Markdown.
        let indent = line.len() - line.trim_start_matches(' ').len();
        let (mut body, mut end) = (String::new(), None);
        for line in lines.by_ref() {
            if fence(line).is_some_and(|(m, s, info)| m == mark && s >= size && info.is_empty()) {
                end = Some(line);
                break;
            }
            let lead = line.len() - line.trim_start_matches(' ').len();
            push(&mut body, &line[lead.min(indent)..]);
        }
        if info.split_whitespace().next() == Some("spec") && starts_like_panel(&body) {
            parts.push(Part::Text(std::mem::take(&mut plain)));
            parts.push(Part::Panel(body));
        } else {
            push(&mut plain, line);
            plain.push_str(&body);
            if let Some(end) = end {
                push(&mut plain, end);
            }
        }
    }
    parts.push(Part::Text(plain));
    parts
}

/// O texto com cada painel no lugar do JSON dele, para a `av` e a exportação. Sem painel, o texto como veio.
pub fn to_text(text: &str) -> Cow<'_, str> {
    if !text.contains("spec") {
        return Cow::Borrowed(text);
    }
    let parts = split(text);
    if !parts.iter().any(|part| matches!(part, Part::Panel(_))) {
        return Cow::Borrowed(text);
    }
    let shown: Vec<String> = parts
        .into_iter()
        .map(|part| match part {
            Part::Text(text) => text.trim().to_owned(),
            Part::Panel(code) => text::render(&code),
        })
        .filter(|text| !text.is_empty())
        .collect();
    Cow::Owned(shown.join("\n\n"))
}

/// A marca, o tamanho e o que vem depois numa linha de cerca de código.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let line = line.trim();
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let size = line.chars().take_while(|c| *c == mark).count();
    // Como no Markdown: depois de uma cerca de crases não vem crase. Senão é código no meio da frase.
    (size >= 3 && !(mark == '`' && line[size..].contains('`'))).then(|| (mark, size, line[size..].trim()))
}

fn starts_like_panel(body: &str) -> bool {
    let Some(rest) = body.trim_start().strip_prefix('{') else { return false };
    let rest = rest.trim_start();
    ["\"op\"", "\"root\"", "\"state\"", "\"elements\""].iter().any(|key| rest.starts_with(key))
}

/// O que está errado num bloco; vazio, está certo. `root`: a pasta da tarefa, para conferir os arquivos citados.
pub fn check(code: &str, root: Option<&Path>) -> Vec<String> {
    let mut problems = Problems::default();
    if code.len() > MAX_SPEC {
        problems.add(format!("o bloco passa de {} KB", MAX_SPEC / 1024));
        return problems.0;
    }
    let Some(spec) = compile(code, &mut problems) else { return problems.0 };
    Checker { spec: &spec, root, problems: &mut problems }.run();
    problems.0
}

#[derive(Default)]
struct Problems(Vec<String>);

impl Problems {
    fn add(&mut self, text: String) {
        let text: String = if text.chars().count() > MAX_PROBLEM { text.chars().take(MAX_PROBLEM - 1).chain(['…']).collect() } else { text };
        if self.0.len() < MAX_PROBLEMS && !self.0.contains(&text) {
            self.0.push(text);
        }
    }
}

struct Spec {
    root: String,
    elements: BTreeMap<String, Map<String, Value>>,
    state: Value,
}

/// O objeto inteiro ou uma linha de patch por vez.
fn compile(code: &str, problems: &mut Problems) -> Option<Spec> {
    let mut doc = match serde_json::from_str::<Value>(code) {
        Ok(Value::Object(whole)) if !whole.contains_key("op") => Value::Object(whole),
        _ => {
            let mut doc = Value::Object(Map::new());
            for (at, line) in code.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
                if let Err(why) = apply(&mut doc, line.trim()) {
                    problems.add(format!("linha {}: {why}", at + 1));
                }
            }
            doc
        }
    };
    let root = doc["root"].as_str().unwrap_or_default().to_owned();
    if root.is_empty() {
        problems.add("falta a raiz: {\"op\":\"add\",\"path\":\"/root\",\"value\":\"<id>\"}".into());
        return None;
    }
    let Value::Object(raw) = doc["elements"].take() else {
        problems.add("o painel não tem elementos".into());
        return None;
    };
    let mut elements = BTreeMap::new();
    for (id, value) in raw {
        let Value::Object(mut element) = value else {
            problems.add(format!("`{id}`: o elemento precisa ser um objeto"));
            continue;
        };
        for key in ELEMENT_KEYS.iter().chain(&["watch"]) {
            let inner = element.get_mut("props").and_then(Value::as_object_mut).and_then(|props| props.remove(*key));
            if let Some(inner) = inner {
                element.entry(*key).or_insert(inner);
            }
        }
        elements.insert(id, element);
    }
    let state = doc["state"].take();
    if !state.is_null() && !state.is_object() {
        problems.add("/state precisa ser um objeto".into());
    }
    Some(Spec { root, elements, state })
}

fn apply(doc: &mut Value, line: &str) -> Result<(), String> {
    let Ok(Value::Object(mut patch)) = serde_json::from_str::<Value>(line) else {
        return Err("não é um objeto JSON numa linha só".into());
    };
    let op = patch.remove("op").and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let path = patch.remove("path").and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let mut value = patch.remove("value");
    let keys: Vec<String> = path.strip_prefix('/').map(|p| p.split('/').map(|k| k.replace("~1", "/").replace("~0", "~")).collect()).unwrap_or_default();
    if keys.is_empty() || !matches!(keys[0].as_str(), "root" | "elements" | "state") {
        return Err(format!("path `{path}` não existe; use /root, /elements/<id> ou /state"));
    }
    if keys.len() > MAX_PATH {
        return Err(format!("o path tem mais de {MAX_PATH} partes"));
    }
    // O app devolve estes ao elemento; o resto solto se perderia.
    if keys[0] == "elements" && keys.len() == 2 && let Some(Value::Object(element)) = &mut value {
        for key in ELEMENT_KEYS {
            if let Some(loose) = patch.remove(*key) {
                element.entry(*key).or_insert(loose);
            }
        }
    }
    match op.as_str() {
        "add" | "replace" => set(doc, &keys, value.ok_or("falta `value`")?, op == "add"),
        "remove" => remove(doc, &keys),
        _ => return Err(format!("op `{op}` não existe; use add, replace ou remove")),
    }
    match patch.keys().next() {
        Some(lost) => Err(format!("`{lost}` está fora de `value` e seria ignorado")),
        None => Ok(()),
    }
}

/// `insert`: numa lista, `add` abre espaço e `replace` troca, como no JSON Patch que o app segue.
fn set(doc: &mut Value, keys: &[String], value: Value, insert: bool) {
    let (last, parents) = keys.split_last().expect("path conferido");
    let mut at = doc;
    for key in parents {
        at = match at {
            Value::Array(list) => {
                let Some(next) = key.parse::<usize>().ok().and_then(|i| list.get_mut(i)) else { return };
                next
            }
            other => {
                if !other.is_object() {
                    *other = Value::Object(Map::new());
                }
                other.as_object_mut().expect("acabou de virar objeto").entry(key.clone()).or_insert_with(|| Value::Object(Map::new()))
            }
        };
    }
    match at {
        Value::Array(list) => match last.parse::<usize>() {
            Ok(i) if i < list.len() && insert => list.insert(i, value),
            Ok(i) if i < list.len() => list[i] = value,
            _ => list.push(value),
        },
        other => {
            if !other.is_object() {
                *other = Value::Object(Map::new());
            }
            other.as_object_mut().expect("acabou de virar objeto").insert(last.clone(), value);
        }
    }
}

fn remove(doc: &mut Value, keys: &[String]) {
    let (last, parents) = keys.split_last().expect("path conferido");
    let pointer: String = parents.iter().map(|k| format!("/{}", k.replace('~', "~0").replace('/', "~1"))).collect();
    match doc.pointer_mut(&pointer) {
        Some(Value::Object(map)) => drop(map.remove(last)),
        Some(Value::Array(list)) => {
            if let Some(i) = last.parse::<usize>().ok().filter(|i| *i < list.len()) {
                list.remove(i);
            }
        }
        _ => {}
    }
}

struct Checker<'a> {
    spec: &'a Spec,
    root: Option<&'a Path>,
    problems: &'a mut Problems,
}

impl Checker<'_> {
    fn run(&mut self) {
        let spec = self.spec;
        if !spec.elements.contains_key(&spec.root) {
            self.problems.add(format!("a raiz `{}` não está em /elements", spec.root));
            return;
        }
        for (id, element) in &spec.elements {
            self.element(id, element);
        }
        self.tree();
        self.form();
    }

    fn element(&mut self, id: &str, element: &Map<String, Value>) {
        let kind = element.get("type").and_then(Value::as_str).unwrap_or_default();
        let known = &CATALOG["components"][kind];
        if known.is_null() {
            let all: Vec<&str> = CATALOG["components"].as_object().into_iter().flatten().map(|(name, _)| name.as_str()).collect();
            self.problems.add(format!("`{id}`: o componente `{kind}` não existe; use {}", all.join(", ")));
            return;
        }
        if element.contains_key("watch") {
            self.problems.add(format!("`{id}`: `watch` não é aceito; use on.press num Button"));
        }
        let empty = Value::Object(Map::new());
        let mut why = Vec::new();
        matches_schema(element.get("props").unwrap_or(&empty), &known["props"], "props", &mut why);
        for text in why {
            self.problems.add(format!("`{id}` ({kind}): {text}"));
        }
        if element.get("children").is_some_and(|c| !c.as_array().is_some_and(|list| list.iter().all(Value::is_string))) {
            self.problems.add(format!("`{id}`: children precisa ser uma lista de ids"));
        }
        if element.get("visible").is_some_and(|v| !is_condition(v)) {
            self.problems.add(format!("`{id}`: `visible` inválido; use {{\"$state\":\"/campo\",\"eq\":valor}}, true ou false"));
        }
        let children = children(element);
        if !children.is_empty() && known["children"] != true {
            self.problems.add(format!("`{id}`: {kind} não aceita filhos"));
        }
        for child in children.iter().filter(|c| !self.spec.elements.contains_key(**c)) {
            self.problems.add(format!("`{id}`: o filho `{child}` não existe"));
        }
        if let Some(repeat) = element.get("repeat") {
            let path = repeat.get("statePath");
            if !path.is_some_and(|p| p.is_string() || p.get("$item").is_some_and(Value::is_string)) {
                self.problems.add(format!("`{id}`: repeat precisa de statePath, o caminho de uma lista em /state"));
            }
            if let Some(path) = path.and_then(Value::as_str) && !self.spec.state.pointer(path).is_some_and(Value::is_array) {
                self.problems.add(format!("`{id}`: repeat lê `{path}`, que não é uma lista em /state"));
            }
            if children.is_empty() {
                self.problems.add(format!("`{id}`: repeat sem filhos não mostra nada"));
            }
        }
        self.events(id, kind, element, known);
        self.files(id, kind, &element.get("props").cloned().unwrap_or_default());
    }

    fn events(&mut self, id: &str, kind: &str, element: &Map<String, Value>, known: &Value) {
        let events = known["events"].as_array().cloned().unwrap_or_default();
        let on = element.get("on").and_then(Value::as_object);
        for name in on.into_iter().flat_map(|on| on.keys()).filter(|name| !events.iter().any(|e| e == name.as_str())) {
            self.problems.add(format!("`{id}`: {kind} não tem o evento `{name}`"));
        }
        let actions: Vec<&Value> = actions(element).collect();
        if events.iter().any(|e| e == "press") && actions.is_empty() {
            self.problems.add(format!("`{id}`: o botão não faz nada; ponha on.press com uma ação"));
        }
        for action in actions {
            let name = action["action"].as_str().unwrap_or_default();
            let params = &action["params"];
            if let Some((_, needed)) = BUILTIN.iter().find(|(n, _)| *n == name) {
                for field in needed.iter().filter(|f| params.get(**f).is_none()) {
                    self.problems.add(format!("`{id}`: a ação {name} precisa de `{field}` em params"));
                }
            } else if let Some(schema) = CATALOG["actions"].get(name) {
                let mut why = Vec::new();
                matches_schema(params, schema, "params", &mut why);
                for text in why {
                    self.problems.add(format!("`{id}`: ação {name}: {text}"));
                }
            } else {
                self.problems.add(format!("`{id}`: a ação `{name}` não existe; use reply, setState, pushState ou removeState"));
            }
        }
    }

    /// Todo elemento precisa ser alcançado da raiz, uma vez só e sem voltas.
    fn tree(&mut self) {
        let spec = self.spec;
        let (mut seen, mut pending) = (HashSet::new(), vec![(spec.root.as_str(), 0)]);
        while let Some((id, depth)) = pending.pop() {
            if depth > MAX_DEPTH || !seen.insert(id) {
                self.problems.add(format!("`{id}` aparece mais de uma vez na árvore"));
                continue;
            }
            if let Some(element) = spec.elements.get(id) {
                pending.extend(children(element).into_iter().map(|child| (child, depth + 1)));
            }
        }
        for id in spec.elements.keys().filter(|id| !seen.contains(id.as_str())) {
            self.problems.add(format!("`{id}` não aparece: nenhum elemento o tem em children"));
        }
    }

    /// Um campo preenchido precisa chegar ao agent, e só `reply` chega. Um seletor que só troca o que aparece não é um
    /// formulário.
    fn form(&mut self) {
        let spec = self.spec;
        let mut shows = BTreeSet::new();
        for element in spec.elements.values() {
            if let Some(visible) = element.get("visible") {
                state_paths(visible, &mut shows);
            }
        }
        let mut fields = Vec::new();
        for (id, element) in &spec.elements {
            let kind = element.get("type").and_then(Value::as_str).unwrap_or_default();
            if !FIELDS.contains(&kind) {
                continue;
            }
            let mut bound = BTreeSet::new();
            state_paths(element.get("props").unwrap_or(&Value::Null), &mut bound);
            let binds = ["value", "checked"].iter().any(|prop| element.get("props").and_then(|props| props.get(prop)).is_some_and(|v| v.get("$bindState").is_some() || v.get("$bindItem").is_some()));
            if !binds {
                self.problems.add(format!("`{id}`: o campo não guarda o que a pessoa preenche; ligue-o com $bindState"));
            } else if kind == "Input" || !bound.iter().any(|path| shows.contains(path)) {
                fields.push(id.as_str());
            }
        }
        if fields.is_empty() {
            return;
        }
        let replies: Vec<&Value> = spec.elements.values().flat_map(actions).filter(|a| a["action"] == "reply").collect();
        if replies.is_empty() {
            self.problems.add(format!("há campos ({}), mas nenhum botão com a ação reply: você nunca receberia o que foi preenchido", fields.join(", ")));
        } else if !replies.iter().any(|reply| {
            let mut read = BTreeSet::new();
            state_paths(&reply["params"], &mut read);
            !read.is_empty()
        }) {
            self.problems.add("o reply não leva nenhum campo preenchido; use $template ou $state em params".into());
        }
    }

    fn files(&mut self, id: &str, kind: &str, props: &Value) {
        let wanted: Vec<&str> = match kind {
            "Image" => props["path"].as_str().into_iter().collect(),
            "Preview" => props["file"].as_str().into_iter().collect(),
            "LineChart" => props["file"].as_str().into_iter().chain(props["reference"]["file"].as_str()).collect(),
            _ => return,
        };
        for file in wanted {
            if !is_inside(file) {
                self.problems.add(format!("`{id}`: `{file}` precisa ser um caminho relativo à pasta da tarefa"));
                continue;
            }
            let Some(root) = self.root else { continue };
            let Some(opened) = open(root, file) else {
                self.problems.add(format!("`{id}`: o arquivo `{file}` não existe na pasta da tarefa"));
                continue;
            };
            match kind {
                "LineChart" => self.columns(id, file, opened, props),
                "Preview" if opened.metadata().is_ok_and(|m| m.len() > MAX_HTML) => {
                    self.problems.add(format!("`{id}`: `{file}` passa de {} KB, o máximo da prévia", MAX_HTML / 1024));
                }
                "Preview" => {
                    let mut html = String::new();
                    let read = opened.take(MAX_DATA).read_to_string(&mut html);
                    if let (Ok(_), Some(part)) = (read, fetches(&html)) {
                        self.problems.add(format!("`{id}`: `{file}` usa `{part}`, e a prévia não acessa a rede; escreva tudo no arquivo"));
                    }
                }
                _ => {}
            }
        }
    }

    fn columns(&mut self, id: &str, file: &str, opened: std::fs::File, props: &Value) {
        if opened.metadata().is_ok_and(|m| m.len() > MAX_DATA) {
            return;
        }
        let mut text = String::new();
        let data = opened.take(MAX_DATA).read_to_string(&mut text).ok().and_then(|_| serde_json::from_str::<Value>(&text).ok());
        for axis in ["x", "y"] {
            let Some(column) = props[axis].as_str() else { continue };
            if !data.as_ref().and_then(|d| d.get(column)).and_then(Value::as_array).is_some_and(|list| list.iter().any(Value::is_number)) {
                self.problems.add(format!("`{id}`: `{file}` não tem a coluna `{column}` com números"));
            }
        }
    }
}

fn children(element: &Map<String, Value>) -> Vec<&str> {
    element.get("children").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
}

/// As ações de todos os eventos: uma ou uma lista em cada.
fn actions(element: &Map<String, Value>) -> impl Iterator<Item = &Value> {
    element.get("on").and_then(Value::as_object).into_iter().flat_map(|on| on.values()).flat_map(|action| match action {
        Value::Array(list) => list.as_slice(),
        one => std::slice::from_ref(one),
    })
}

/// Os caminhos do estado que um valor lê ou liga, também dentro de `$template`.
fn state_paths(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::Array(list) => list.iter().for_each(|v| state_paths(v, out)),
        Value::Object(map) => {
            for (key, inner) in map {
                match (key.as_str(), inner.as_str()) {
                    ("$state" | "$bindState" | "$bindItem" | "$item", Some(path)) => drop(out.insert(path.to_owned())),
                    ("$template", Some(text)) => out.extend(text.split("${").skip(1).filter_map(|t| Some(t.split_once('}')?.0.to_owned()))),
                    _ => state_paths(inner, out),
                }
            }
        }
        _ => {}
    }
}

/// Um valor que só se resolve na tela, nas formas que a biblioteca do app conhece (`isPropExpression`).
fn is_expression(value: &Value) -> bool {
    let Some(map) = value.as_object() else { return false };
    ["$state", "$item", "$bindState", "$bindItem", "$template", "$computed"].iter().any(|key| map.get(*key).is_some_and(Value::is_string))
        || map.get("$index").is_some_and(|v| v == true)
        || ["$cond", "$then", "$else"].iter().all(|key| map.contains_key(*key))
}

/// O que `visible` aceita, como o `VisibilityConditionStrictSchema` da biblioteca do app.
fn is_condition(value: &Value) -> bool {
    let single = |value: &Value| {
        let Some(map) = value.as_object() else { return false };
        let sources = map.keys().filter(|key| matches!(key.as_str(), "$state" | "$item" | "$index" | "$value")).count();
        sources == 1
            && map.iter().all(|(key, inner)| match key.as_str() {
                "$state" | "$item" => inner.is_string(),
                "$index" | "not" => inner == true,
                "$value" | "eq" | "neq" => true,
                "gt" | "gte" | "lt" | "lte" => inner.is_number() || is_expression(inner),
                _ => false,
            })
    };
    match value {
        Value::Bool(_) => true,
        Value::Array(all) => all.iter().all(single),
        Value::Object(map) if map.len() == 1 && (map.contains_key("$and") || map.contains_key("$or")) => {
            map.values().all(|list| list.as_array().is_some_and(|list| list.iter().all(is_condition)))
        }
        one => single(one),
    }
}

/// O pedaço de JSON Schema que o zod gera para o catálogo. Um valor `{"$state": ...}` só se resolve na tela: vale em
/// qualquer campo.
fn matches_schema(value: &Value, schema: &Value, at: &str, why: &mut Vec<String>) {
    if is_expression(value) {
        return;
    }
    if let Some(options) = schema["anyOf"].as_array() {
        let mut first = None;
        for option in options {
            let mut tried = Vec::new();
            matches_schema(value, option, at, &mut tried);
            if tried.is_empty() {
                return;
            }
            first.get_or_insert(tried);
        }
        why.extend(first.unwrap_or_default());
        return;
    }
    let types: Vec<&str> = match &schema["type"] {
        Value::String(one) => vec![one],
        Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let is = |kind: &&str| match *kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "null" => value.is_null(),
        _ => true,
    };
    if !types.is_empty() && !types.iter().any(is) {
        why.push(format!("`{at}` precisa ser {}", types.join(" ou ")));
        return;
    }
    if let Some(allowed) = schema["enum"].as_array() && !allowed.contains(value) {
        let list: Vec<&str> = allowed.iter().filter_map(Value::as_str).collect();
        why.push(format!("`{at}` precisa ser um de: {}", list.join(", ")));
    }
    if let Some(number) = value.as_f64() {
        let under = schema["minimum"].as_f64().is_some_and(|min| number < min) || schema["exclusiveMinimum"].as_f64().is_some_and(|min| number <= min);
        if under || schema["maximum"].as_f64().is_some_and(|max| number > max) {
            why.push(format!("`{at}` está fora da faixa aceita"));
        }
    }
    let size = value.as_str().map(|s| s.chars().count()).or(value.as_array().map(Vec::len));
    if let Some(size) = size {
        let limit = |name: &str| schema[name].as_u64().map(|n| n as usize);
        if limit("maxLength").or(limit("maxItems")).is_some_and(|max| size > max) || limit("minItems").is_some_and(|min| size < min) {
            why.push(format!("`{at}` tem {size}, fora do tamanho aceito"));
        }
    }
    if let (Some(list), Some(item)) = (value.as_array(), schema.get("items")) {
        for (i, inner) in list.iter().enumerate() {
            matches_schema(inner, item, &format!("{at}[{i}]"), why);
        }
    }
    if let Some(map) = value.as_object() {
        for name in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !map.contains_key(name) {
                why.push(format!("falta `{name}`"));
            }
        }
        for (name, inner) in schema["properties"].as_object().into_iter().flatten() {
            if let Some(value) = map.get(name) {
                matches_schema(value, inner, name, why);
            }
        }
    }
}

/// A regra do `isInside` do app.
fn is_inside(path: &str) -> bool {
    let scheme = path.split_once(':').is_some_and(|(head, _)| !head.is_empty() && head.chars().all(|c| c.is_ascii_alphabetic()));
    !path.is_empty() && !scheme && !path.starts_with(['/', '\\']) && !path.split(['/', '\\']).any(|part| part == "..")
}

/// O que a prévia tenta buscar fora do arquivo: nada disso carrega.
fn fetches(html: &str) -> Option<&'static str> {
    let html = html.to_ascii_lowercase();
    let known = ["<script src", "<link", "@import", "url(http", "url(\"http", "url('http", "src=\"http", "src='http", "fetch(", "import("];
    // `prefetch(` ou `refetch(` são nomes do próprio arquivo.
    let whole = |at: usize| !html[..at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'));
    known.into_iter().find(|part| html.match_indices(part).any(|(at, _)| !part.ends_with('(') || part.starts_with("url") || whole(at)))
}

fn open(root: &Path, file: &str) -> Option<std::fs::File> {
    let mut parts: Vec<_> = Path::new(file).components().filter(|c| !matches!(c, Component::CurDir)).collect();
    let Component::Normal(name) = parts.pop()? else { return None };
    let mut dir = Dir::open(root).ok()?;
    for part in parts {
        let Component::Normal(part) = part else { return None };
        dir = dir.open_dir(part).ok()?;
    }
    dir.open_regular(name).ok().flatten()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn line(path: &str, value: Value) -> String {
        json!({ "op": "add", "path": path, "value": value }).to_string()
    }

    /// Os mesmos casos rodam no app (`json-render.test.ts`): o que um recusa o outro não pode aceitar calado.
    #[test]
    fn o_daemon_e_o_app_concordam() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("panels/cases.json")).unwrap();
        for case in &cases {
            let problems = check(case["code"].as_str().unwrap(), None);
            assert_eq!(problems.is_empty(), case["ok"] == true, "{}: {problems:#?}", case["name"]);
        }
    }

    #[test]
    fn a_correcao_troca_so_o_painel_errado() {
        let (good, bad, new) = (panel(&[("a", el("Text", json!({ "text": "certo" })))]), panel(&[("b", el("Text", json!({})))]), panel(&[("c", el("Text", json!({ "text": "novo" })))]));
        let answer = format!("Achei 3 bugs.\n\n```spec\n{good}\n```\n\nE:\n\n```spec\n{bad}\n```\n\nFim.");
        let fixed = replace_panels(&answer, &[id(&bad)], &format!("Corrigido:\n\n```spec\n{new}\n```"));
        assert_eq!(fixed, answer.replace(&bad, &new));
        assert_eq!(replace_panels("Só isto.", &[], "Sem painel."), "Só isto.\n\nSem painel.");
    }

    #[test]
    fn a_previa_recusa_a_rede_e_nao_o_nome_parecido() {
        assert_eq!(fetches("<script>fetch('/a')</script>"), Some("fetch("));
        assert_eq!(fetches("<style>a{background:url(https://x)}</style>"), Some("url(http"));
        assert_eq!(fetches("<style>a{background:url('https://x')}</style>"), Some("url('http"));
        assert_eq!(fetches("<style>a{background:url(\"https://x\")}</style>"), Some("url(\"http"));
        assert_eq!(fetches("<style>a{background:url('data:image/png')}</style>"), None);
        assert_eq!(fetches("<script>function refetch(){} refetch(); app.prefetch()</script>"), None);
    }

    /// O app tem o mesmo caso em `json-render.test.ts`.
    #[test]
    fn a_marca_e_a_mesma_do_app() {
        assert_eq!(id("{\"op\":\"add\",\"path\":\"/root\",\"value\":\"ação 🎢\"}\n"), "937e59328ba33fc9");
    }

    #[test]
    fn o_recuo_da_lista_nao_entra_no_bloco() {
        let body = panel(&[("t", json!({ "type": "Text", "props": { "text": "oi" }, "children": [] }))]);
        let indented: String = format!("```spec\n{body}\n```").lines().map(|l| format!("   {l}\n")).collect();
        assert_eq!(id(&blocks(&format!("1. veja\n\n{indented}"))[0]), id(&body));
    }

    /// Um painel com a raiz `r` e estes elementos dentro dela.
    fn panel(elements: &[(&str, Value)]) -> String {
        let ids: Vec<&str> = elements.iter().map(|(id, _)| *id).collect();
        let mut lines = vec![line("/root", json!("r")), line("/elements/r", json!({ "type": "Stack", "props": {}, "children": ids }))];
        lines.extend(elements.iter().map(|(id, element)| line(&format!("/elements/{id}"), element.clone())));
        lines.join("\n")
    }

    fn el(kind: &str, props: Value) -> Value {
        json!({ "type": kind, "props": props, "children": [] })
    }

    fn input() -> Value {
        el("Input", json!({ "label": "Nome", "value": { "$bindState": "/nome" } }))
    }

    fn button(action: Value) -> Value {
        json!({ "type": "Button", "props": { "label": "Enviar" }, "children": [], "on": { "press": action } })
    }

    fn only(code: &str, part: &str) {
        let problems = check(code, None);
        assert!(problems.len() == 1 && problems[0].contains(part), "{problems:#?}");
    }

    /// No Markdown, a linha com crases depois da marca é código no meio da frase, e não abre um bloco.
    #[test]
    fn codigo_no_comeco_da_linha_nao_esconde_o_painel_seguinte() {
        let text = "```cargo test``` passou.\n\n```spec\n{\"root\":\"r\"}\n```\n";
        assert_eq!(blocks(text), ["{\"root\":\"r\"}\n"]);
    }

    #[test]
    fn acha_so_os_blocos_que_sao_paineis() {
        let text = "Veja:\n\n```spec\n{\"op\":\"add\"}\n```\n\n```spec\nName: av\n```\n\n````markdown\n```spec\n{\"op\":1}\n```\n````\n~~~spec\n  {\"root\":\"r\"}\n";
        assert_eq!(blocks(text), ["{\"op\":\"add\"}\n", "  {\"root\":\"r\"}\n"]);
    }

    #[test]
    fn o_exemplo_das_instrucoes_esta_certo() {
        let page = include_str!("../../../docs/referencia/paineis.md").replace("\r\n", "\n");
        let (_, taught) = page.split_once("````markdown\n").unwrap();
        assert_eq!(taught.split_once("\n````").unwrap().0, GUIDE.replace("\r\n", "\n").trim_end(), "a página mostra outro texto");
        let example = blocks(GUIDE);
        assert_eq!(example.len(), 1);
        assert_eq!(check(&example[0], None), Vec::<String>::new());
    }

    #[test]
    fn formulario_que_manda_o_que_foi_preenchido_passa() {
        for params in [json!({ "text": { "$template": "Nome: ${/nome}" } }), json!({ "text": "segue", "data": { "$state": "/" } })] {
            assert_eq!(check(&panel(&[("n", input()), ("b", button(json!({ "action": "reply", "params": params })))]), None), Vec::<String>::new());
        }
    }

    #[test]
    fn o_enviar_que_so_muda_a_tela_e_erro() {
        let confirm = button(json!([{ "action": "setState", "params": { "statePath": "/enviado", "value": true } }]));
        only(&panel(&[("n", input()), ("b", confirm)]), "nenhum botão com a ação reply");
        only(&panel(&[("n", input()), ("b", button(json!({ "action": "reply", "params": { "text": "pronto" } })))]), "não leva nenhum campo");
        only(&panel(&[("b", el("Button", json!({ "label": "Enviar" })))]), "o botão não faz nada");
        only(&panel(&[("n", el("Input", json!({ "label": "Nome" })))]), "ligue-o com $bindState");
    }

    #[test]
    fn seletor_que_so_troca_o_que_aparece_nao_e_formulario() {
        let select = el("Select", json!({ "label": "Ver", "value": { "$bindState": "/aba" }, "options": [{ "value": "a", "label": "A" }] }));
        let mut shown = el("Text", json!({ "text": "oi" }));
        shown["visible"] = json!({ "$state": "/aba", "eq": "a" });
        assert_eq!(check(&panel(&[("s", select.clone()), ("t", shown)]), None), Vec::<String>::new());
        only(&panel(&[("s", select)]), "nenhum botão com a ação reply");
    }

    #[test]
    fn visible_solto_na_linha_o_app_conserta_e_o_resto_se_perde() {
        let base = panel(&[]).replace("\"children\":[]", "\"children\":[\"t\"]");
        let loose = |key: &str, value: Value| {
            let mut patch = json!({ "op": "add", "path": "/elements/t", "value": el("Text", json!({ "text": "oi" })) });
            patch[key] = value;
            format!("{base}\n{patch}")
        };
        assert_eq!(check(&loose("visible", json!({ "$state": "/a" })), None), Vec::<String>::new());
        only(&loose("children", json!(["x"])), "`children` está fora de `value`");
    }

    #[test]
    fn diz_o_que_esta_errado_em_cada_elemento() {
        only(&panel(&[("i", el("Iframe", json!({ "src": "x" })))]), "o componente `Iframe` não existe");
        only(&panel(&[("p", el("Progress", json!({ "label": "x", "value": "muito", "max": 10 })))]), "`value` precisa ser number");
        only(&panel(&[("m", el("Metric", json!({ "label": "x", "value": 1, "tone": "azul" })))]), "`tone` precisa ser um de");
        only(&panel(&[("g", json!({ "type": "Grid", "props": { "columns": 9 }, "children": ["t"] })), ("t", el("Text", json!({ "text": "oi" })))]).replace("[\"g\",\"t\"]", "[\"g\"]"), "fora da faixa");
        only(&panel(&[("t", json!({ "type": "Text", "props": { "text": "oi" }, "children": [], "watch": {} }))]), "`watch` não é aceito");
        only(&panel(&[("b", button(json!({ "action": "apagar", "params": {} })))]), "a ação `apagar` não existe");
        only(&panel(&[("l", json!({ "type": "Stack", "props": {}, "children": ["t"], "repeat": { "statePath": "/x" } })), ("t", el("Text", json!({ "text": "oi" })))]).replace("[\"l\",\"t\"]", "[\"l\"]"), "não é uma lista");
        only(&format!("{}\nisto não é json", panel(&[])), "linha 3");
    }

    #[test]
    fn arvore_quebrada_nao_passa_nem_trava() {
        only(&panel(&[]).replace("\"children\":[]", "\"children\":[\"x\"]"), "o filho `x` não existe");
        only(&format!("{}\n{}", panel(&[]), line("/elements/solto", el("Text", json!({ "text": "oi" })))), "`solto` não aparece");
        only(&panel(&[("a", json!({ "type": "Stack", "props": {}, "children": ["r"] }))]), "mais de uma vez");
        only("{\"op\":\"add\",\"path\":\"/elements/a\",\"value\":{}}", "falta a raiz");
        assert!(check(&"x".repeat(MAX_SPEC + 1), None)[0].contains("64 KB"));
    }

    #[test]
    fn confere_os_arquivos_dentro_da_pasta_da_tarefa() {
        let dir = crate::paths::canonicalize(std::env::temp_dir()).unwrap().join(format!("av-paineis-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("d")).unwrap();
        std::fs::write(dir.join("d/a.json"), r#"{"x":[1,2],"y":[3,null]}"#).unwrap();
        let chart = |file: &str, y: &str| panel(&[("c", el("LineChart", json!({ "label": "l", "file": file, "x": "x", "y": y, "name": "n" })))]);
        assert_eq!(check(&chart("d/a.json", "y"), Some(&dir)), Vec::<String>::new());
        for (code, part) in [(chart("d/a.json", "z"), "não tem a coluna `z`"), (chart("d/b.json", "y"), "não existe na pasta"), (chart("../a.json", "y"), "caminho relativo"), (chart("/etc/passwd", "y"), "caminho relativo")] {
            let problems = check(&code, Some(&dir));
            assert!(problems.len() == 1 && problems[0].contains(part), "{problems:#?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn remendos_montam_listas_e_campos_do_estado() {
        let code = [
            panel(&[("l", json!({ "type": "Stack", "props": {}, "children": ["t"], "repeat": { "statePath": "/itens", "key": "id" } }))]),
            line("/elements/t", el("Text", json!({ "text": "provisório" }))),
            line("/elements/t/props/text", json!({ "$item": "nome" })),
            line("/state/itens", json!([])),
            line("/state/itens/0", json!({ "id": 1, "nome": "a" })),
        ];
        assert_eq!(check(&code.join("\n"), None), Vec::<String>::new());
    }
}
