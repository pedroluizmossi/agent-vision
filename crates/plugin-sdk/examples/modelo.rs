//! Plugin {{id}} do agent-vision, gerado pelo `av plugin new`. O protocolo fica com o SDK (a pasta `sdk/`, uma
//! cópia do `av-plugin-sdk`); aqui ficam os manipuladores do que o `plugin.toml` declara em `[contributes]`.
//!
//! Lembretes: a saída padrão é do protocolo (nada de `println!`; use `ctx.info(...)` ou `eprintln!`), o plugin
//! roda no sandbox (só grava em `data/`, que também é o `HOME`, e sem rede se o manifesto não pedir) e cada
//! pedido do daemon chega numa thread própria.
// {{#modelo}}
//
// Este arquivo também é o modelo que o `av plugin new --lang rust` usa (`crates/plugin-sdk/examples/modelo.rs`):
// as linhas com as marcas de trecho saem do arquivo gerado, e cada trecho fica só com a contribuição dele. Com
// todos os trechos, o arquivo compila como exemplo do SDK (o `cargo test` confere).
// {{/modelo}}

// {{#work_items}}
use std::sync::Mutex;

// {{/work_items}}
use av_plugin_sdk::{Context, Error, Init, Plugin};
// {{#events}}
use av_plugin_sdk::Changes;
// {{/events}}
// {{#tools}}
use av_plugin_sdk::{Tool, ToolList, ToolResult};
// {{/tools}}
// {{#work_items}}
use av_plugin_sdk::{Comment, Project, State, WorkItem};
// {{/work_items}}
use serde_json::{Map, Value};
// {{#tools}}
use serde_json::json;
// {{/tools}}
// {{#screen}}

const SCREEN_URI: &str = "ui://{{id}}/tela.html";
// {{/screen}}

struct MeuPlugin {
    // {{#work_items}}
    /// Itens de exemplo, em memória: troque pela consulta ao serviço de verdade.
    items: Mutex<Vec<WorkItem>>,
    // {{/work_items}}
}

// {{#work_items}}
/// Os estados por onde um item passa: `(id, rótulo)`.
const STATES: [(&str, &str); 3] = [("todo", "A fazer"), ("doing", "Fazendo"), ("done", "Feito")];

fn sample_items() -> Vec<WorkItem> {
    vec![
        WorkItem { state: Some("todo".into()), kind: Some("Tarefa".into()), ..WorkItem::new("ITEM-1", "Primeiro item") },
        WorkItem { state: Some("doing".into()), kind: Some("Bug".into()), ..WorkItem::new("ITEM-2", "Segundo item") },
    ]
}

fn not_found(id: &str) -> Error {
    Error::invalid_params(format!("item não encontrado: {id}"))
}

// {{/work_items}}
impl Plugin for MeuPlugin {
    fn initialize(&self, ctx: &Context, init: Init) -> Result<Map<String, Value>, Error> {
        ctx.info(format!("{} {} no ar", init.plugin.id, init.plugin.version));
        let mut info = Map::new();
        info.insert("name".into(), Value::from("{{id}}"));
        Ok(info)
    }
    // {{#events}}

    /// Um lote do feed: responder `Ok` confirma; erro faz o daemon repetir o lote. Uma mudança pode chegar de
    /// novo (mesmo `seq`): trate como já vista.
    fn changes(&self, ctx: &Context, changes: Changes) -> Result<(), Error> {
        if changes.reset {
            ctx.warn("o feed perdeu mudanças: releia as listas pela API");
        }
        for change in &changes.changes {
            ctx.info(format!(
                "tarefa {} {}: {} -> {}",
                change.task_id,
                change.kind,
                change.from_status.as_deref().unwrap_or("-"),
                change.to_status.as_deref().unwrap_or("-")
            ));
        }
        Ok(())
    }
    // {{/events}}
    // {{#tools}}

    /// As ferramentas que os agents veem como `{{id}}__<nome>`.
    fn tools(&self, _ctx: &Context) -> Result<ToolList, Error> {
        Ok(ToolList::new(vec![
            Tool::new(
                "eco",
                "Devolve o texto recebido, com o prefixo da configuração.",
                json!({ "type": "object", "properties": { "texto": { "type": "string" } }, "required": ["texto"] }),
            ),
            Tool::new("contar_tarefas", "Conta as tarefas do agent-vision por estado.", json!({ "type": "object", "properties": {} })),
        ])
        .with_instructions("Ferramentas do plugin {{id}}."))
    }

    fn call_tool(&self, ctx: &Context, name: &str, arguments: Value) -> Result<ToolResult, Error> {
        match name {
            "eco" => {
                let prefix = ctx.config().get("prefixo").and_then(Value::as_str).unwrap_or_default().to_owned();
                Ok(ToolResult::text(format!("{prefix}{}", arguments["texto"].as_str().unwrap_or_default())))
            }
            // A ponte para a API do daemon: só as rotas dos escopos do manifesto (aqui, `tasks:read`).
            "contar_tarefas" => {
                let reply = ctx.get("/api/tasks/counts")?;
                if !reply.is_success() {
                    return Ok(ToolResult::error(format!("a API respondeu {}", reply.status)));
                }
                Ok(ToolResult::text(reply.body.to_string()))
            }
            _ => Ok(ToolResult::error(format!("ferramenta desconhecida: {name}"))),
        }
    }
    // {{/tools}}
    // {{#screen}}

    /// A tela declarada em `actions`: um bloco só, que ocupa o painel inteiro, e o HTML dele.
    fn extension(&self, _ctx: &Context, method: &str, params: &Value) -> Option<Result<Value, Error>> {
        match method {
            "ui/render" if params["id"] == "tela" => Some(Ok(json!({
                "blocks": [{ "type": "mcp_app", "uri": SCREEN_URI, "title": "{{label}}", "full_bleed": true }]
            }))),
            "resources/read" if params["uri"] == SCREEN_URI => Some(Ok(json!({
                "contents": [{ "uri": SCREEN_URI, "mimeType": "text/html;profile=mcp-app", "file": "ui/tela.html" }]
            }))),
            _ => None,
        }
    }
    // {{/screen}}
    // {{#work_items}}

    /// Os itens abertos, mais recentes primeiro (até 50). Vale para todo projeto: use `project` para escolher.
    fn list_work_items(&self, _ctx: &Context, _project: &Project, query: Option<&str>) -> Result<Vec<WorkItem>, Error> {
        let query = query.unwrap_or_default().to_lowercase();
        let items = self.items.lock().unwrap();
        Ok(items.iter().filter(|i| i.title.to_lowercase().contains(&query) || i.id.to_lowercase() == query).cloned().collect())
    }

    fn get_work_item(&self, _ctx: &Context, project: &Project, id: &str) -> Result<Option<WorkItem>, Error> {
        let items = self.items.lock().unwrap();
        Ok(items.iter().find(|i| i.id == id).map(|item| WorkItem {
            body: Some(format!("Descrição do item no projeto {}.", project.name)),
            ..item.clone()
        }))
    }

    fn comment_work_item(&self, _ctx: &Context, _project: &Project, id: &str, body: &str) -> Result<(), Error> {
        let mut items = self.items.lock().unwrap();
        let item = items.iter_mut().find(|i| i.id == id).ok_or_else(|| not_found(id))?;
        item.comments.push(Comment { author: Some("{{id}}".into()), created_at: None, body: body.into() });
        Ok(())
    }

    fn work_item_states(&self, _ctx: &Context, _project: &Project, id: &str) -> Result<Vec<State>, Error> {
        let items = self.items.lock().unwrap();
        let item = items.iter().find(|i| i.id == id).ok_or_else(|| not_found(id))?;
        Ok(STATES
            .iter()
            .map(|(state, label)| State { id: (*state).into(), label: (*label).into(), current: item.state.as_deref() == Some(*state) })
            .collect())
    }

    fn set_work_item_state(&self, _ctx: &Context, _project: &Project, id: &str, state: &str) -> Result<(), Error> {
        if !STATES.iter().any(|(known, _)| *known == state) {
            return Err(Error::invalid_params(format!("estado desconhecido: {state}")));
        }
        let mut items = self.items.lock().unwrap();
        let item = items.iter_mut().find(|i| i.id == id).ok_or_else(|| not_found(id))?;
        item.state = Some(state.into());
        Ok(())
    }
    // {{/work_items}}

    fn shutdown(&self, ctx: &Context) {
        ctx.info("encerrando");
    }
}

fn main() {
    let plugin = MeuPlugin {
        // {{#work_items}}
        items: Mutex::new(sample_items()),
        // {{/work_items}}
    };
    if let Err(e) = av_plugin_sdk::run(plugin) {
        eprintln!("{{id}}: {e}");
        std::process::exit(1);
    }
}
