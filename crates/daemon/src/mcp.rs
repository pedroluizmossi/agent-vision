//! Servidor MCP (Streamable HTTP, sem sessão) com as ferramentas de cada tarefa.
//!
//! Cada tarefa recebe a URL `/mcp/<id>`: é o id no caminho que diz quem chama, e o `guard` (`lib.rs`)
//! só deixa passar o token daquela tarefa, criado quando o turno abre ([`Manager::task_token_matches`];
//! o token mestre é recusado aqui). As ferramentas vêm das fontes da tarefa ([`crate::tool_sources`]):
//! - as de orquestração, se pode delegar (`Manager::can_delegate`);
//! - as do code-index, se o preset liga o acesso (`Manager::uses_code_index`) e a integração está
//!   configurada. O daemon repassa a chamada ao MCP do code-index com o token, que nunca chega à CLI;
//! - as do ai-memory, se o preset liga o acesso (`Manager::uses_ai_memory`). O daemon as chama pela CLI
//!   `ai-memory` na pasta da tarefa, com o escopo fixo no projeto dela (`ai_memory.rs`);
//! - as dos servidores MCP HTTP do preset (`TaskSpec::mcp_servers`, `Manager::uses_mcp_servers`), com
//!   o prefixo `<nome>__`. O token de cada um sai de uma variável de ambiente do daemon e também nunca
//!   chega à CLI.
//!
//! - as dos plugins que o preset lista (`TaskSpec::plugin_tools`, `Manager::uses_plugin_tools`), com o
//!   prefixo `<id do plugin>__`, se o plugin está ligado, aprovado e tem `contributes.tools` (o
//!   hospedeiro o sobe sob demanda).
//!
//! O Oh My Pi não recebe as quatro últimas: a extensão dele só conhece a tabela `TOOLS`.
//!
//! A checagem vale também na chamada: `tools/call` só atende nome que está no catálogo da tarefa, então
//! uma tarefa que só lê não delega nem sabendo o nome da ferramenta. Toda requisição é um POST com uma
//! mensagem JSON-RPC e a resposta volta no próprio corpo; não há stream do servidor para o cliente.

use av_core::Manager;
use av_core::orchestration::TOOLS;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::AppState;
use crate::ai_memory::AiMemorySource;
use crate::tool_sources::{CodeIndexSource, HttpServer, Orchestration, PluginTools, ToolSource, Toolbox, text_result};

/// Revisão do protocolo usada quando o cliente não diz qual quer.
const PROTOCOL_VERSION: &str = "2025-06-18";

/// As fontes de ferramentas da tarefa do caminho, na ordem de prioridade dos nomes. Tarefa que não
/// existe fica com as ferramentas de orquestração, que respondem "tarefa não encontrada" na chamada.
async fn sources(s: &AppState, id: Uuid) -> (Vec<Box<dyn ToolSource>>, bool) {
    let manager = s.manager.clone();
    let task = tokio::task::spawn_blocking(move || manager.get_task(id).ok()).await.ok().flatten();
    let orchestration = || Box::new(Orchestration { manager: s.manager.clone(), task: id }) as Box<dyn ToolSource>;
    let Some(task) = task else {
        return (vec![orchestration()], true);
    };
    let delegate = s.manager.can_delegate(&task);
    let mut sources: Vec<Box<dyn ToolSource>> = Vec::new();
    if delegate {
        sources.push(orchestration());
    }
    if Manager::uses_code_index(&task)
        && let Some(target) = s.code_index.tools_target(&s.manager)
    {
        sources.push(Box::new(CodeIndexSource { service: s.code_index.clone(), target }));
    }
    if Manager::uses_ai_memory(&task) {
        sources.push(Box::new(AiMemorySource {
            service: s.ai_memory.clone(),
            cwd: task.spec.cwd.clone().into(),
            autonomy: task.spec.autonomy,
        }));
    }
    let plugin_tools = Manager::uses_plugin_tools(&task);
    if Manager::uses_mcp_servers(&task) {
        for server in task.spec.mcp_servers {
            let name = server.name.clone();
            match HttpServer::new(s.mcp_servers.clone(), server) {
                Some(source) => sources.push(Box::new(source)),
                None => tracing::warn!(task = %id, server = %name, "servidor MCP com URL inválida ignorado"),
            }
        }
    }
    if plugin_tools {
        for id in task.spec.plugin_tools {
            sources.push(Box::new(PluginTools { hosts: s.plugin_hosts.clone(), id }));
        }
    }
    (sources, delegate)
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
        "initialize" | "tools/list" | "tools/call" => {
            let (sources, delegate) = sources(&s, task).await;
            handle(method, params, Toolbox::assemble(sources).await, delegate).await
        }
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

async fn handle(method: &str, params: &Value, toolbox: Toolbox, delegate: bool) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") },
            "instructions": toolbox.instructions.join("\n\n"),
        })),
        "tools/list" => Ok(json!({ "tools": toolbox.tools })),
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return Err((-32602, "falta o nome da ferramenta".to_owned()));
            };
            if let Some(result) = toolbox.call(name, &params["arguments"]).await {
                return Ok(result);
            }
            if !delegate && TOOLS.iter().any(|t| t.name == name) {
                return Ok(text_result("esta tarefa não pode delegar".into(), true));
            }
            Ok(text_result(format!("ferramenta desconhecida: {name}"), true))
        }
        _ => unreachable!("métodos filtrados em `post`"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_client::{Mode, fake_server};
    use crate::{Config, router};
    use axum::body::Body;
    use axum::http::{Request, header};
    use tower::ServiceExt;

    async fn rpc(app: &axum::Router, uri: &str, token: &str, method: &str, params: Value) -> Value {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let req = Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn tarefa_recebe_as_ferramentas_dos_servidores_do_preset() {
        let tools = json!([
            { "name": "buscar", "description": "busca", "inputSchema": { "type": "object" } },
            { "name": "nome inválido" },
            { "name": "delegate" },
        ]);
        let (url, seen) = fake_server(Mode::Sse, None, tools).await;
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let down = format!("http://{}/mcp", closed.local_addr().unwrap());
        drop(closed);

        // Agendada e só leitura: nenhuma CLI roda e a tarefa não delega.
        let bin = std::env::current_exe().unwrap();
        let manager =
            Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, bin)].into()).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let server = |name: &str, url: &str| av_core::McpServerRef { name: name.into(), url: url.into(), token_env: None };
        let preset = manager
            .create_preset(av_core::PresetInput {
                name: "Com MCP".into(),
                description: String::new(),
                agent: av_core::AgentKind::ClaudeCode,
                model: None,
                effort: None,
                autonomy: av_core::Autonomy::ReadOnly,
                isolated: false,
                instructions: String::new(),
                delegates_to: Vec::new(),
                max_cost_usd: None,
                code_index: false,
                ai_memory: false,
                mcp_servers: vec![server("fora", &down), server("docs", &url)],
                plugin_tools: Vec::new(),
            })
            .unwrap();
        let task = manager
            .submit(av_core::TaskSpec {
                preset_id: Some(preset.id),
                start_at: Some(chrono::Utc::now() + chrono::Duration::days(1)),
                ..serde_json::from_value(json!({ "agent": "claude_code", "prompt": "x", "cwd": std::env::temp_dir() })).unwrap()
            })
            .unwrap();
        let uri = format!("/mcp/{}", task.id);
        let token = manager.issue_task_token_for_tests(task.id);

        let init = rpc(&app, &uri, &token, "initialize", json!({})).await;
        assert!(init["result"]["instructions"].as_str().unwrap().contains("Ferramentas docs__*"));
        let list = rpc(&app, &uri, &token, "tools/list", json!({})).await;
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        // O servidor fora do ar não derruba os outros; nome inválido fica de fora; com prefixo, `delegate`
        // não colide com a orquestração (que esta tarefa nem recebe).
        assert_eq!(names, ["docs__buscar", "docs__delegate"]);

        let call = rpc(&app, &uri, &token, "tools/call", json!({ "name": "docs__buscar", "arguments": { "q": "a" } })).await;
        assert_eq!(call["result"]["content"][0]["text"], "eco {\"q\":\"a\"}");
        let before = seen.lock().unwrap().len();
        for name in ["docs__nome inválido", "docs__outra", "buscar"] {
            let call = rpc(&app, &uri, &token, "tools/call", json!({ "name": name, "arguments": {} })).await;
            assert_eq!(call["result"]["isError"], true);
            assert_eq!(call["result"]["content"][0]["text"], format!("ferramenta desconhecida: {name}"));
        }
        let call = rpc(&app, &uri, &token, "tools/call", json!({ "name": "delegate", "arguments": {} })).await;
        assert_eq!(call["result"]["content"][0]["text"], "esta tarefa não pode delegar");
        assert_eq!(seen.lock().unwrap().len(), before, "nome fora do catálogo não chega ao servidor");
        let _ = manager.cancel(task.id);
    }
}
