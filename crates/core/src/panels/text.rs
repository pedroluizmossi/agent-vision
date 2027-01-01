//! Um painel como Markdown, para quem não o vê desenhado: a `av` e a exportação.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{FIELDS, MAX_DEPTH, MAX_SPEC, Problems, Spec, children, compile};

/// Elementos escritos de um painel: um filho repetido em cada nível dobraria o trabalho a cada um.
const MAX_DRAWN: usize = 2_000;

pub(super) fn render(code: &str) -> String {
    if code.len() > MAX_SPEC {
        return "_[painel com erro]_".into();
    }
    let Some(spec) = compile(code, &mut Problems::default()) else { return "_[painel com erro]_".into() };
    let mut tabs = BTreeMap::new();
    for element in spec.elements.values().filter(|e| e.get("type").is_some_and(|t| t == "Tabs")) {
        let props = &element.get("props").cloned().unwrap_or_default();
        let Some(path) = props["value"]["$bindState"].as_str() else { continue };
        let options = resolve(&spec.state, &props["options"], None);
        for option in options.as_array().into_iter().flatten() {
            if let (Some(value), Some(label)) = (option["value"].as_str(), option["label"].as_str()) {
                tabs.insert((path.to_owned(), value.to_owned()), label.to_owned());
            }
        }
    }
    let mut view = View { spec: &spec, tabs, tab: None, out: String::new(), drawn: 0 };
    view.element(&spec.root, None, 0);
    if spec.elements.values().any(|e| e.get("type").and_then(Value::as_str).is_some_and(|t| FIELDS.contains(&t))) {
        view.block("_Para responder por aqui, escreva os dados numa mensagem._");
    }
    view.out.trim().to_owned()
}

struct View<'a> {
    spec: &'a Spec,
    /// O nome da aba de cada valor do estado.
    tabs: BTreeMap<(String, String), String>,
    /// A aba cujo nome já foi escrito: os elementos seguintes dela não o repetem.
    tab: Option<(String, String)>,
    out: String,
    drawn: usize,
}

impl View<'_> {
    /// Um parágrafo, com uma linha vazia antes e depois.
    fn block(&mut self, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.out = format!("{}\n\n{text}\n\n", self.out.trim_end());
        }
    }

    /// Um item de lista, junto dos vizinhos.
    fn item(&mut self, text: &str) {
        self.out.push_str("- ");
        self.out.push_str(text.trim());
        self.out.push('\n');
    }

    fn element(&mut self, id: &str, item: Option<&Value>, depth: usize) {
        let spec = self.spec;
        self.drawn += 1;
        if self.drawn > MAX_DRAWN || self.out.len() > MAX_SPEC {
            return;
        }
        let Some(element) = spec.elements.get(id).filter(|_| depth <= MAX_DEPTH) else { return };
        let visible = &element.get("visible").cloned().unwrap_or_default();
        // O que só aparece depois de um clique (um "obrigado") não faz parte; o conteúdo das abas, sim.
        if let (Some(path), Some(1)) = (visible["$state"].as_str(), visible.as_object().map(serde_json::Map::len))
            && spec.state.pointer(path).is_none_or(|v| v.is_null() || v == false || v == "" || v == 0)
        {
            return;
        }
        if let (Some(path), Some(value)) = (visible["$state"].as_str(), visible["eq"].as_str())
            && let tab = (path.to_owned(), value.to_owned())
            && self.tab.as_ref() != Some(&tab)
            && let Some(label) = self.tabs.get(&tab).cloned()
        {
            self.block(&format!("### {label}"));
            self.tab = Some(tab);
        }
        let props = element.get("props").cloned().unwrap_or_default();
        let get = |name: &str| self.plain(&props[name], item);
        let label = get("label");
        let detail = |text: String| if text.is_empty() { text } else { format!(" ({text})") };
        match element.get("type").and_then(Value::as_str).unwrap_or_default() {
            "Card" => {
                let (title, description) = (get("title"), get("description"));
                if !title.is_empty() {
                    self.block(&format!("**{title}**"));
                }
                self.block(&description);
            }
            "Text" => {
                let text = get("text");
                self.block(&text);
            }
            "Badge" => self.item(&format!("[{label}]")),
            "Metric" => {
                let text = format!("{label}: **{}**{}", get("value"), detail(get("detail")));
                self.item(&text);
            }
            "Progress" => {
                let number = |name: &str| resolve(&spec.state, &props[name], item).as_f64();
                let part = number("value").zip(number("max")).filter(|(_, max)| *max > 0.0).map(|(v, max)| v * 100.0 / max);
                self.item(&format!("{label}: {}", part.map_or("?".into(), |p| format!("{p:.0}%"))));
            }
            "Table" => self.table(&props, item),
            "BarChart" => {
                self.block(&format!("**{label}**"));
                for point in resolve(&spec.state, &props["points"], item).as_array().into_iter().flatten() {
                    self.item(&format!("{}: {}", self.plain(&point["label"], item), self.plain(&point["value"], item)));
                }
            }
            "TaskCard" => {
                let id = get("id");
                self.item(&format!("tarefa `{}`", id.chars().take(8).collect::<String>()));
            }
            "LineChart" => {
                let file = get("file");
                self.item(&format!("gráfico “{label}”: `{file}`"));
            }
            "Image" => {
                let text = format!("imagem “{}”: `{}`", get("alt"), get("path"));
                self.item(&text);
            }
            "Preview" => {
                let file = get("file");
                self.item(&format!("prévia “{label}”: `{file}`"));
            }
            "Select" => {
                let all: Vec<String> = resolve(&spec.state, &props["options"], item).as_array().into_iter().flatten().map(|o| self.plain(&o["label"], item)).collect();
                let text = format!("{label}: {} ({})", blank(get("value")), all.join(", "));
                self.item(&text);
            }
            "Input" | "Slider" => {
                let text = format!("{label}: {}", blank(get("value")));
                self.item(&text);
            }
            "Checkbox" => {
                let mark = if get("checked") == "sim" { "x" } else { " " };
                self.item(&format!("[{mark}] {label}"));
            }
            "Button" => self.item(&format!("botão “{label}”")),
            _ => {}
        }
        let list = element.get("repeat").and_then(|r| r["statePath"].as_str()).and_then(|path| spec.state.pointer(path)).and_then(Value::as_array);
        match list {
            Some(list) => list.iter().for_each(|one| children(element).iter().for_each(|child| self.element(child, Some(one), depth + 1))),
            None => children(element).iter().for_each(|child| self.element(child, item, depth + 1)),
        }
    }

    fn table(&mut self, props: &Value, item: Option<&Value>) {
        let row = |cells: &Value| -> Vec<String> { cells.as_array().into_iter().flatten().map(|c| self.plain(c, item).replace('|', "\\|").replace('\n', " ")).collect() };
        let head = row(resolve(&self.spec.state, &props["columns"], item));
        let mut lines = vec![format!("| {} |", head.join(" | ")), format!("|{}", " --- |".repeat(head.len()))];
        lines.extend(resolve(&self.spec.state, &props["rows"], item).as_array().into_iter().flatten().map(|cells| format!("| {} |", row(cells).join(" | "))));
        self.block(&lines.join("\n"));
    }

    /// Um valor como texto, com o que ele lê do estado inicial ou do item da lista.
    fn plain(&self, value: &Value, item: Option<&Value>) -> String {
        // O que o estado guarda é dado: uma expressão ali dentro não se resolve, senão ela poderia apontar para si mesma.
        let state = |path: &str| self.spec.state.pointer(path).map(scalar).unwrap_or_default();
        let field = |name: &str| item.map(|i| if name.is_empty() { i } else { &i[name] }).map(scalar).unwrap_or_default();
        match value {
            Value::Object(map) => match map.iter().next().map(|(key, inner)| (key.as_str(), inner.as_str())) {
                Some(("$state" | "$bindState", Some(path))) => state(path),
                Some(("$item" | "$bindItem", Some(name))) => field(name),
                Some(("$template", Some(text))) => {
                    let mut pieces = text.split("${");
                    let mut out = pieces.next().unwrap_or_default().to_owned();
                    for piece in pieces {
                        if out.len() > MAX_SPEC {
                            break;
                        }
                        let (name, rest) = piece.split_once('}').unwrap_or((piece, ""));
                        out.push_str(&if name.starts_with('/') { state(name) } else { field(name) });
                        out.push_str(rest);
                    }
                    out
                }
                _ => String::new(),
            },
            other => scalar(other),
        }
    }
}

/// O valor inteiro (uma lista, um número) que uma expressão lê do estado inicial ou do item; sem expressão, ele mesmo.
fn resolve<'a>(state: &'a Value, value: &'a Value, item: Option<&'a Value>) -> &'a Value {
    let read = |key: &str| value.get(key).and_then(Value::as_str);
    let found = if let Some(path) = read("$state").or_else(|| read("$bindState")) {
        state.pointer(path)
    } else if let Some(name) = read("$item").or_else(|| read("$bindItem")) {
        item.map(|item| if name.is_empty() { item } else { &item[name] })
    } else {
        Some(value)
    };
    found.unwrap_or(&Value::Null)
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(on) => if *on { "sim" } else { "não" }.into(),
        _ => String::new(),
    }
}

fn blank(value: String) -> String {
    if value.is_empty() { "____".into() } else { value }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    /// O texto é de um agent: nenhum bloco pequeno pode prender ou derrubar o daemon.
    #[test]
    fn bloco_hostil_termina() {
        let run = |doc: serde_json::Value| super::render(&doc.to_string());
        let twice: serde_json::Map<_, _> =
            (0..40).map(|i| (format!("e{i}"), json!({ "type": "Stack", "props": {}, "children": [format!("e{}", i + 1), format!("e{}", i + 1)] }))).collect();
        run(json!({ "root": "e0", "elements": twice }));
        let own = json!({ "root": "t", "state": { "a": { "$state": "/a" } }, "elements": { "t": { "type": "Text", "props": { "text": { "$state": "/a" } } } } });
        assert_eq!(run(own), "");
        let deep = format!("{{\"op\":\"add\",\"path\":\"/state{}\",\"value\":1}}", "/".repeat(48_000));
        assert_eq!(super::render(&deep), "_[painel com erro]_");
        assert!(!super::super::check(&deep, None).is_empty());
    }

    #[test]
    fn campo_sem_props_e_erro_e_nao_panico() {
        for kind in ["Input", "Select", "Checkbox", "Slider"] {
            let doc = json!({ "root": "i", "elements": { "i": { "type": kind } } }).to_string();
            assert!(!super::super::check(&doc, None).is_empty(), "{kind}");
            super::render(&doc);
        }
    }

    use super::super::to_text;

    fn block(state: serde_json::Value, elements: &[(&str, serde_json::Value)]) -> String {
        let add = |path: String, value: &serde_json::Value| json!({ "op": "add", "path": path, "value": value }).to_string();
        let mut lines = vec![add("/root".into(), &json!("r")), add("/state".into(), &state)];
        lines.extend(elements.iter().map(|(id, e)| add(format!("/elements/{id}"), e)));
        format!("Antes.\n\n```spec\n{}\n```\n\nDepois.", lines.join("\n"))
    }

    #[test]
    fn o_que_ainda_esta_escondido_nao_aparece() {
        let text = block(json!({ "ok": false }), &[
            ("r", json!({ "type": "Stack", "props": {}, "children": ["a", "b"] })),
            ("a", json!({ "type": "Text", "props": { "text": "pergunta" } })),
            ("b", json!({ "type": "Text", "props": { "text": "obrigado" }, "visible": { "$state": "/ok" } })),
        ]);
        let text = to_text(&text);
        assert!(text.contains("pergunta") && !text.contains("obrigado"), "{text}");
    }

    #[test]
    fn listas_e_numeros_do_estado_aparecem_no_texto() {
        let text = block(json!({ "linhas": [["a", 1]], "pontos": [{ "label": "seg", "value": 3 }], "feito": 1, "todos": 4, "ops": [{ "value": "x", "label": "Xis" }], "itens": [{ "n": 1 }] }), &[
            ("r", json!({ "type": "Stack", "props": {}, "children": ["t", "b", "p", "s", "l"] })),
            ("t", json!({ "type": "Table", "props": { "columns": ["Nome", "Total"], "rows": { "$state": "/linhas" } } })),
            ("b", json!({ "type": "BarChart", "props": { "label": "Dias", "points": { "$state": "/pontos" } } })),
            ("p", json!({ "type": "Progress", "props": { "label": "Pronto", "value": { "$state": "/feito" }, "max": { "$state": "/todos" } } })),
            ("s", json!({ "type": "Select", "props": { "label": "Qual", "value": { "$bindState": "/q" }, "options": { "$state": "/ops" } } })),
            ("l", json!({ "type": "Stack", "props": {}, "children": ["i"], "repeat": { "statePath": "/itens" } })),
            ("i", json!({ "type": "Progress", "props": { "label": "Item", "value": { "$item": "n" }, "max": 2 } })),
        ]);
        let text = to_text(&text);
        for part in ["| a | 1 |", "- seg: 3", "Pronto: 25%", "(Xis)", "Item: 50%"] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }

    #[test]
    fn o_nome_da_aba_aparece_uma_vez_para_os_elementos_dela() {
        let on = |tab: &str, text: &str| json!({ "type": "Text", "props": { "text": text }, "visible": { "$state": "/aba", "eq": tab } });
        let text = block(json!({ "aba": "a" }), &[
            ("r", json!({ "type": "Stack", "props": {}, "children": ["t", "a1", "a2", "b1"] })),
            ("t", json!({ "type": "Tabs", "props": { "label": "Ver", "value": { "$bindState": "/aba" }, "options": [{ "value": "a", "label": "Resumo" }, { "value": "b", "label": "Dados" }] } })),
            ("a1", on("a", "um")), ("a2", on("a", "dois")), ("b1", on("b", "três")),
        ]);
        assert!(to_text(&text).contains("### Resumo\n\num\n\ndois\n\n### Dados\n\ntrês"), "{}", to_text(&text));
    }

    #[test]
    fn painel_vira_texto_que_se_le_no_terminal() {
        let text = block(json!({ "aba": "a", "nome": "", "ok": true, "itens": [{ "n": "um" }, { "n": "dois" }] }), &[
            ("r", json!({ "type": "Stack", "props": {}, "children": ["t", "a", "b"] })),
            ("t", json!({ "type": "Tabs", "props": { "label": "Ver", "value": { "$bindState": "/aba" }, "options": [{ "value": "a", "label": "Resumo" }, { "value": "b", "label": "Dados" }] } })),
            ("a", json!({ "type": "Card", "props": { "title": "Testes" }, "children": ["m", "p"], "visible": { "$state": "/aba", "eq": "a" } })),
            ("m", json!({ "type": "Metric", "props": { "label": "Passaram", "value": 42, "detail": "3 novos" } })),
            ("p", json!({ "type": "Progress", "props": { "label": "Pronto", "value": 1, "max": 4 } })),
            ("b", json!({ "type": "Stack", "props": {}, "children": ["x", "l", "i", "c", "e"], "visible": { "$state": "/aba", "eq": "b" } })),
            ("x", json!({ "type": "Table", "props": { "columns": ["A", "B"], "rows": [["1|2", 3]] } })),
            ("l", json!({ "type": "Stack", "props": {}, "children": ["li"], "repeat": { "statePath": "/itens" } })),
            ("li", json!({ "type": "Badge", "props": { "label": { "$template": "${n} de ${/aba}" } } })),
            ("i", json!({ "type": "Input", "props": { "label": "Nome", "value": { "$bindState": "/nome" } } })),
            ("c", json!({ "type": "Checkbox", "props": { "label": "Certo", "checked": { "$bindState": "/ok" } } })),
            ("e", json!({ "type": "Button", "props": { "label": "Enviar" } })),
        ]);
        assert_eq!(to_text(&text), "Antes.\n\n### Resumo\n\n**Testes**\n\n- Passaram: **42** (3 novos)\n- Pronto: 25%\n\n### Dados\n\n\
            | A | B |\n| --- | --- |\n| 1\\|2 | 3 |\n\n- [um de a]\n- [dois de a]\n- Nome: ____\n- [x] Certo\n- botão “Enviar”\n\n\
            _Para responder por aqui, escreva os dados numa mensagem._\n\nDepois.");
    }

    #[test]
    fn o_que_nao_e_painel_fica_como_veio() {
        for text in ["oi", "```spec\nName: av\n```\n", "a spec\n\n```rust\nfn a() {}\n```"] {
            assert_eq!(to_text(text), text);
        }
        assert_eq!(to_text("```spec\n{\"op\":\"add\"}\n```"), "_[painel com erro]_");
        // Um ciclo não trava.
        let cycle = block(json!({}), &[("r", json!({ "type": "Stack", "props": {}, "children": ["r"] }))]);
        assert_eq!(to_text(&cycle), "Antes.\n\nDepois.");
    }
}
