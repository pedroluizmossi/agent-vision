//! Servidor MCP (Streamable HTTP, sem sessão) com as ferramentas de cada tarefa.
//!
//! Cada tarefa recebe a URL `/mcp/<id>`: é o id no caminho que diz quem chama, e o `guard` (`lib.rs`)
//! só deixa passar o token daquela tarefa, criado quando o turno abre ([`Manager::task_token_matches`];
//! o token mestre é recusado aqui). O que ela vê:
//! - as ferramentas de orquestração, se pode delegar (`Manager::can_delegate`);
//! - as do code-index, se o preset liga o acesso (`Manager::uses_code_index`) e a integração está
//!   configurada. O daemon repassa a chamada ao MCP do code-index com o token, que nunca chega à CLI.
//!
//! A checagem vale também na chamada: uma tarefa que só lê não delega nem sabendo o nome da ferramenta.
//! Toda requisição é um POST com uma mensagem JSON-RPC e a resposta volta no próprio corpo;
//! não há stream do servidor para o cliente.

use av_core::Manager;
use av_core::orchestration::{self, TOOLS};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::AppState;
use crate::code_index::{McpCatalog, Target};

/// Revisão do protocolo usada quando o cliente não diz qual quer.
const PROTOCOL_VERSION: &str = "2025-06-18";

/// O que a tarefa do caminho pode usar.
struct Access {
    delegate: bool,
    code_index: Option<Target>,
}

/// Tarefa que não existe fica com as ferramentas de orquestração, que respondem "tarefa não
/// encontrada" na chamada, como antes do code-index.
async fn access(s: &AppState, task: Uuid) -> Access {
    let manager = s.manager.clone();
    let Some(task) = tokio::task::spawn_blocking(move || manager.get_task(task).ok()).await.ok().flatten() else {
        return Access { delegate: true, code_index: None };
    };
    let code_index = Manager::uses_code_index(&task).then(|| s.code_index.tools_target(&s.manager)).flatten();
    Access { delegate: s.manager.can_delegate(&task), code_index }
}

async fn catalog(s: &AppState, access: &Access) -> Option<McpCatalog> {
    let target = access.code_index.as_ref()?;
    s.code_index
        .catalog(target)
        .await
        .inspect_err(|e| tracing::warn!("code-index: ferramentas indisponíveis: {e}"))
        .ok()
}

fn text_result(text: String, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

pub(crate) async fn post(
    State(s): State<AppState>,
    Path(task): Path<Uuid>,
    Json(message): Json<Value>,
) -> Response {
    // Notificações e respostas do cliente não têm o que responder.
    let Some(id) = message.get("id").filter(|id| !id.is_null()).cloned() else {
        return StatusCode::ACCEPTED.into_response();
    };
    let Some(method) = message["method"].as_str() else {
        return StatusCode::ACCEPTED.into_response();
    };
    let params = &message["params"];
    let result = match method {
        "ping" => Ok(json!({})),
        "initialize" | "tools/list" | "tools/call" => handle(&s, task, method, params, &access(&s, task).await).await,
        other => Err((-32601, format!("método não suportado: {other}"))),
    };
    Json(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
        }
    })
    .into_response()
}

async fn handle(s: &AppState, task: Uuid, method: &str, params: &Value, access: &Access) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => {
            let mut instructions = Vec::new();
            if access.delegate {
                instructions.push(orchestration::INSTRUCTIONS.to_owned());
            }
            if let Some(text) = catalog(s, access).await.and_then(|c| c.instructions) {
                instructions.push(text);
            }
            Ok(json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") },
                "instructions": instructions.join("\n\n"),
            }))
        }
        "tools/list" => {
            let mut tools: Vec<Value> = Vec::new();
            if access.delegate {
                tools.extend(TOOLS.iter().map(|t| json!({
                    "name": t.name,
                    "description": t.doc,
                    "inputSchema": orchestration::input_schema(t),
                })));
            }
            if let Some(catalog) = catalog(s, access).await {
                tools.extend(catalog.tools);
            }
            Ok(json!({ "tools": tools }))
        }
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return Err((-32602, "falta o nome da ferramenta".to_owned()));
            };
            if TOOLS.iter().any(|t| t.name == name) {
                if !access.delegate {
                    return Ok(text_result("esta tarefa não pode delegar".into(), true));
                }
                let outcome = orchestration::call(&s.manager, task, name, &params["arguments"]).await;
                let is_error = outcome.is_err();
                return Ok(text_result(outcome.unwrap_or_else(|e| e), is_error));
            }
            let Some(target) = &access.code_index else {
                return Ok(text_result(format!("ferramenta desconhecida: {name}"), true));
            };
            match s.code_index.call_tool(target, name, &params["arguments"]).await {
                Ok(result) => Ok(result),
                Err(e) => Ok(text_result(e.to_string(), true)),
            }
        }
        _ => unreachable!("métodos filtrados em `post`"),
    }
}
