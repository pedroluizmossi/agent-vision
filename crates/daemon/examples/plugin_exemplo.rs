//! Plugin de exemplo do agent-vision: o mínimo de um plugin de verdade, usado nos testes do hospedeiro e
//! citado em `docs/referencia/plugins.md`.
//!
//! - Fala JSON-RPC 2.0 na entrada e na saída padrão, uma mensagem por linha, com pedidos simultâneos:
//!   uma thread lê a entrada e entrega as respostas a quem espera; cada pedido do daemon roda na própria
//!   thread (o `tools/call` de `contar_tarefas` faz um pedido `api` e espera a resposta enquanto outros
//!   pedidos chegam).
//! - `initialize`: guarda a configuração e responde o que implementa.
//! - `changes`: registra cada mudança com o método `log` e confirma (ou recusa, com a configuração
//!   `recusar_mudancas`, para testar o cursor).
//! - `tools/list` e `tools/call`: `eco` (devolve o texto) e `contar_tarefas` (chama `GET /api/tasks/counts`
//!   pela ponte, que pede o escopo `tasks:read`).
//! - `work_items/*`: uma fonte de work items em memória (`EX-1` e `EX-2`), com busca pelo título,
//!   comentários e os estados `todo`, `doing` e `done`. A descrição cita o projeto pedido: a fonte vale para
//!   todo projeto cadastrado, e o plugin decide o que devolver para cada um.
//! - `config_changed` e `shutdown`.
//!
//! Compile com `cargo build -p av-daemon --example plugin_exemplo` (o `cargo test` também compila) e
//! copie `target/debug/examples/plugin_exemplo` para `bin/plugin` na pasta do plugin, ao lado de
//! `plugin.toml` e `settings.schema.json` (em `crates/daemon/examples/plugin-exemplo/`). Só depende das
//! bibliotecas do sistema, que o sandbox monta.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

struct Plugin {
    out: Mutex<std::io::Stdout>,
    pending: Mutex<HashMap<u64, Sender<Value>>>,
    next_id: AtomicU64,
    config: Mutex<Value>,
    /// Os work items de exemplo (mudam com `work_items/comment` e `work_items/set_state`).
    items: Mutex<Vec<Value>>,
}

/// Estados da fonte de exemplo: `(id, rótulo)`.
const STATES: [(&str, &str); 3] = [("todo", "A fazer"), ("doing", "Fazendo"), ("done", "Feito")];

fn sample_items() -> Vec<Value> {
    ["Primeiro item de exemplo", "Segundo item de exemplo"]
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let id = format!("EX-{}", i + 1);
            json!({
                "id": id, "title": title, "kind": "Tarefa", "state": "todo",
                "url": format!("https://exemplo.invalid/itens/{id}"),
                "labels": ["exemplo"], "assignees": [], "updated_at": "2026-11-28T12:00:00Z", "comments": [],
            })
        })
        .collect()
}

impl Plugin {
    fn send(&self, message: Value) {
        let mut out = self.out.lock().unwrap();
        let _ = writeln!(out, "{message}");
        let _ = out.flush();
    }

    fn respond(&self, id: &Value, result: Result<Value, (i64, String)>) {
        self.send(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
        });
    }

    fn log(&self, level: &str, message: &str) {
        self.send(json!({ "jsonrpc": "2.0", "method": "log", "params": { "level": level, "message": message } }));
    }

    /// Pede ao daemon e espera a resposta (a thread de leitura a entrega).
    fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        self.pending.lock().unwrap().insert(id, tx);
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let reply = rx.recv_timeout(Duration::from_secs(400)).map_err(|_| "o daemon não respondeu".to_owned())?;
        match reply.get("error") {
            Some(error) => Err(error["message"].as_str().unwrap_or("erro").to_owned()),
            None => Ok(reply["result"].clone()),
        }
    }

    fn handle(&self, method: &str, params: Value) -> Result<Value, (i64, String)> {
        match method {
            "initialize" => {
                *self.config.lock().unwrap() = params["config"].clone();
                self.log("info", &format!("iniciado: {} {}", params["plugin"]["id"], params["plugin"]["version"]));
                Ok(json!({ "name": "plugin-exemplo", "implements": ["changes", "tools", "work_items", "config_changed", "shutdown"] }))
            }
            "changes" => {
                if self.config.lock().unwrap()["recusar_mudancas"] == json!(true) {
                    return Err((-32000, "recusando as mudanças (recusar_mudancas)".into()));
                }
                if params["reset"] == json!(true) {
                    self.log("warn", "o feed perdeu mudanças (reset): relendo as listas");
                }
                for change in params["changes"].as_array().into_iter().flatten() {
                    self.log(
                        "info",
                        &format!(
                            "mudança {}: tarefa {} {} {} -> {}",
                            change["seq"],
                            change["task_id"].as_str().unwrap_or("?"),
                            change["kind"].as_str().unwrap_or("?"),
                            change["from_status"].as_str().unwrap_or("-"),
                            change["to_status"].as_str().unwrap_or("-"),
                        ),
                    );
                }
                Ok(json!({}))
            }
            "tools/list" => Ok(json!({
                "tools": [
                    { "name": "eco", "description": "Devolve o texto recebido.",
                      "inputSchema": { "type": "object", "properties": { "texto": { "type": "string" } }, "required": ["texto"] } },
                    { "name": "contar_tarefas", "description": "Conta as tarefas do agent-vision por estado.",
                      "inputSchema": { "type": "object", "properties": {} } },
                ],
                "instructions": "Ferramentas de exemplo: eco e contar_tarefas.",
            })),
            "tools/call" => {
                let text = match params["name"].as_str() {
                    Some("eco") => params["arguments"]["texto"].as_str().unwrap_or_default().to_owned(),
                    Some("contar_tarefas") => {
                        let reply = self
                            .request("api", json!({ "method": "GET", "path": "/api/tasks/counts" }))
                            .map_err(|e| (-32000, e))?;
                        format!("status {}: {}", reply["status"], reply["body"])
                    }
                    _ => return Ok(json!({ "content": [{ "type": "text", "text": "ferramenta desconhecida" }], "isError": true })),
                };
                Ok(json!({ "content": [{ "type": "text", "text": text }] }))
            }
            "work_items/list" => {
                let query = params["query"].as_str().unwrap_or_default().to_lowercase();
                let items = self.items.lock().unwrap();
                let found: Vec<&Value> =
                    items.iter().filter(|i| i["title"].as_str().unwrap_or_default().to_lowercase().contains(&query)).collect();
                Ok(json!({ "items": found }))
            }
            "work_items/get" => {
                let items = self.items.lock().unwrap();
                let item = items.iter().find(|i| i["id"] == params["id"]).map(|item| {
                    let mut item = item.clone();
                    item["body"] = json!(format!("Item de exemplo do projeto {}.", params["project"]["name"].as_str().unwrap_or("?")));
                    item
                });
                Ok(json!({ "item": item }))
            }
            "work_items/comment" => {
                let mut items = self.items.lock().unwrap();
                let item = items.iter_mut().find(|i| i["id"] == params["id"]).ok_or((-32602, "item não encontrado".to_owned()))?;
                item["comments"].as_array_mut().unwrap().push(json!({ "author": "exemplo", "body": params["body"] }));
                Ok(json!({}))
            }
            "work_items/states" => {
                let items = self.items.lock().unwrap();
                let item = items.iter().find(|i| i["id"] == params["id"]).ok_or((-32602, "item não encontrado".to_owned()))?;
                let states: Vec<Value> = STATES
                    .iter()
                    .map(|(id, label)| json!({ "id": id, "label": label, "current": item["state"] == *id }))
                    .collect();
                Ok(json!({ "states": states }))
            }
            "work_items/set_state" => {
                let state = params["state"].as_str().unwrap_or_default();
                if !STATES.iter().any(|(id, _)| *id == state) {
                    return Err((-32602, format!("estado desconhecido: {state}")));
                }
                let mut items = self.items.lock().unwrap();
                let item = items.iter_mut().find(|i| i["id"] == params["id"]).ok_or((-32602, "item não encontrado".to_owned()))?;
                item["state"] = json!(state);
                Ok(json!({}))
            }
            _ => Err((-32601, format!("método desconhecido: {method}"))),
        }
    }
}

fn main() {
    let plugin = Arc::new(Plugin {
        out: Mutex::new(std::io::stdout()),
        pending: Mutex::new(HashMap::new()),
        next_id: AtomicU64::new(1),
        config: Mutex::new(Value::Null),
        items: Mutex::new(sample_items()),
    });
    eprintln!("plugin de exemplo no ar (AV_PLUGIN_ID={})", std::env::var("AV_PLUGIN_ID").unwrap_or_default());
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            eprintln!("linha que não é JSON ignorada");
            continue;
        };
        let method = message["method"].as_str().map(str::to_owned);
        match (method, message.get("id").cloned()) {
            // Resposta a um pedido nosso.
            (None, Some(id)) => {
                if let Some(tx) = id.as_u64().and_then(|id| plugin.pending.lock().unwrap().remove(&id)) {
                    let _ = tx.send(message);
                }
            }
            (Some(method), id) if method == "shutdown" => {
                plugin.log("info", "encerrando a pedido do daemon");
                if let Some(id) = id {
                    plugin.respond(&id, Ok(Value::Null));
                }
                return;
            }
            (Some(method), None) => {
                if method == "config_changed" {
                    *plugin.config.lock().unwrap() = message["params"]["config"].clone();
                    plugin.log("info", "configuração alterada");
                }
            }
            (Some(method), Some(id)) => {
                let plugin = plugin.clone();
                std::thread::spawn(move || {
                    let result = plugin.handle(&method, message["params"].clone());
                    plugin.respond(&id, result);
                });
            }
            (None, None) => eprintln!("mensagem sem método nem id ignorada"),
        }
    }
}
