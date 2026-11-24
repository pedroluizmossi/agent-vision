//! Servidor MCP (Streamable HTTP, sem sessão) com as ferramentas de orquestração.
//!
//! Cada tarefa recebe a URL `/mcp/<id>`: é o id no caminho que diz quem está delegando.
//! Toda requisição é um POST com uma mensagem JSON-RPC e a resposta volta no próprio corpo;
//! não há stream do servidor para o cliente.

use av_core::orchestration::{self, TOOLS};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::AppState;

/// Revisão do protocolo usada quando o cliente não diz qual quer.
const PROTOCOL_VERSION: &str = "2025-06-18";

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
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") },
            "instructions": orchestration::INSTRUCTIONS,
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({
            "tools": TOOLS
                .iter()
                .map(|t| json!({
                    "name": t.name,
                    "description": t.doc,
                    "inputSchema": orchestration::input_schema(t),
                }))
                .collect::<Vec<_>>(),
        })),
        "tools/call" => match params["name"].as_str() {
            Some(name) => {
                let outcome = orchestration::call(&s.manager, task, name, &params["arguments"]).await;
                let is_error = outcome.is_err();
                let text = outcome.unwrap_or_else(|e| e);
                Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }))
            }
            None => Err((-32602, "falta o nome da ferramenta".to_owned())),
        },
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
