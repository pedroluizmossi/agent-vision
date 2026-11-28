//! `av mcp`: o servidor MCP (stdio) que o Claude Code, o Codex e o Oh My Pi abrem nas sessões do
//! terminal (decisão 0013). Cada mensagem JSON-RPC da entrada vira um `POST /api/hub/mcp` com a pasta
//! da sessão; a resposta vai para a saída, uma por linha.
//!
//! Regras:
//!
//! - **A saída padrão é só do protocolo.** Avisos vão para a saída de erro.
//! - **Dentro de uma tarefa do daemon, fica vazio:** a CLI de uma tarefa delegada também carrega a
//!   configuração do usuário (e com ela este servidor), mas as ferramentas da tarefa já chegam pelo
//!   `agent_vision` do daemon, com o filtro de autonomia. A tarefa é reconhecida pelo `AV_MCP_TOKEN` no
//!   ambiente deste processo ou no do processo pai (a CLI), que o daemon põe em toda tarefa com MCP.
//! - Pedidos correm em paralelo (um `tools/call` demorado não segura um `ping`); a escrita na saída é
//!   uma linha inteira por vez.
//! - Daemon fora do ar: sobe como o resto da CLI; se não der, cada pedido recebe um erro JSON-RPC com o
//!   motivo.

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

use crate::client::Client;

/// Se este processo roda dentro de uma tarefa do daemon.
fn inside_task() -> bool {
    if std::env::var_os(av_core::adapters::MCP_TOKEN_ENV).is_some() {
        return true;
    }
    let parent = std::os::unix::process::parent_id();
    std::fs::read(format!("/proc/{parent}/environ")).is_ok_and(|env| {
        let needle = format!("{}=", av_core::adapters::MCP_TOKEN_ENV);
        env.split(|b| *b == 0).any(|var| var.starts_with(needle.as_bytes()))
    })
}

/// A resposta local dentro de uma tarefa: nada além de dizer onde estão as ferramentas.
fn task_reply(message: &Value) -> Option<Value> {
    let id = message.get("id").filter(|id| !id.is_null())?.clone();
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": message["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {}, "prompts": {} },
            "serverInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Esta sessão é uma tarefa do agent-vision: as ferramentas dela vêm do servidor agent_vision.",
        }),
        "tools/list" => json!({ "tools": [] }),
        "prompts/list" => json!({ "prompts": [] }),
        "ping" => json!({}),
        other => {
            return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("método não suportado: {other}") } }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

async fn write_line(out: &Mutex<tokio::io::Stdout>, line: &str) {
    let mut out = out.lock().await;
    let _ = out.write_all(line.trim_end().as_bytes()).await;
    let _ = out.write_all(b"\n").await;
    let _ = out.flush().await;
}

/// Atende até a entrada fechar.
pub async fn serve(client: Client) -> anyhow::Result<()> {
    let in_task = inside_task();
    let cwd = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
    let ready: Result<(), String> = if in_task { Ok(()) } else { client.ensure_daemon().await.map_err(|e| format!("{e:#}")) };
    if let Err(e) = &ready {
        eprintln!("av mcp: {e}");
    }
    let client = Arc::new(client);
    let out = Arc::new(Mutex::new(tokio::io::stdout()));
    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    let mut pending = tokio::task::JoinSet::new();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            write_line(&out, &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "JSON inválido" } }).to_string()).await;
            continue;
        };
        if in_task {
            if let Some(reply) = task_reply(&message) {
                write_line(&out, &reply.to_string()).await;
            }
            continue;
        }
        let (client, out, cwd, ready) = (client.clone(), out.clone(), cwd.clone(), ready.clone());
        pending.spawn(async move {
            let id = message.get("id").filter(|id| !id.is_null()).cloned();
            let reply = match ready {
                Err(e) => Err(e),
                Ok(()) => client.hub_message(&cwd, &line).await.map_err(|e| format!("{e:#}")),
            };
            match (reply, id) {
                (Ok(Some(text)), _) => write_line(&out, &text).await,
                (Ok(None), _) | (Err(_), None) => {}
                (Err(e), Some(id)) => {
                    let error = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": format!("agent-vision: {e}") } });
                    write_line(&out, &error.to_string()).await;
                }
            }
        });
    }
    while pending.join_next().await.is_some() {}
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dentro_de_tarefa_responde_vazio() {
        let init = task_reply(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })).unwrap();
        assert!(init["result"]["instructions"].as_str().unwrap().contains("agent_vision"));
        let list = task_reply(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
        assert_eq!(list["result"]["tools"], json!([]));
        assert!(task_reply(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
        let other = task_reply(&json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call" })).unwrap();
        assert_eq!(other["error"]["code"], -32601);
    }
}
