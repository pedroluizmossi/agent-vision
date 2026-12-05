//! `av mcp`: o servidor MCP (stdio) que o Claude Code, o Codex e o Oh My Pi abrem nas sessões do
//! terminal (decisão 0013). Cada mensagem JSON-RPC da entrada vira um `POST /api/hub/mcp` com a pasta
//! da sessão; a resposta vai para a saída, uma por linha.
//!
//! Regras:
//!
//! - **A saída padrão é só do protocolo.** Avisos vão para a saída de erro.
//! - **Dentro de uma tarefa do daemon, fica vazio:** a CLI de uma tarefa delegada também carrega a
//!   configuração do usuário (e com ela este servidor), mas as ferramentas da tarefa já chegam pelo
//!   `agent_vision` do daemon, com o filtro de autonomia. Sem isso, uma tarefa só leitura delegaria outra
//!   com mais autonomia (ADR 0020). A tarefa é reconhecida pelo `AV_TASK`, que o daemon põe em toda CLI de
//!   agent (ou pelo `AV_MCP_TOKEN`), neste processo ou em qualquer um acima dele.
//! - Pedidos correm em paralelo (um `tools/call` demorado não segura um `ping`); a escrita na saída é
//!   uma linha inteira por vez.
//! - Daemon fora do ar: sobe como o resto da CLI; se não der, cada pedido recebe um erro JSON-RPC com o
//!   motivo.

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

use crate::client::Client;

/// Variáveis que o daemon põe nas CLIs que ele abre para um agent.
const TASK_MARKS: [&str; 2] = [av_core::adapters::TASK_ENV, av_core::adapters::MCP_TOKEN_ENV];

#[cfg(unix)]
fn has_mark(env: &[u8]) -> bool {
    env.split(|b| *b == 0).any(|var| TASK_MARKS.iter().any(|name| var.starts_with(format!("{name}=").as_bytes())))
}

/// O pai e a hora de início de um processo, do `/proc/<pid>/stat`. O nome entre parênteses pode ter
/// espaços e parênteses: os campos contam a partir do último `)`.
#[cfg(unix)]
fn parse_stat(stat: &str) -> Option<(u32, u64)> {
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    Some((fields.get(1)?.parse().ok()?, fields.get(19)?.parse().ok()?))
}

#[cfg(unix)]
fn stat(pid: u32) -> Option<(u32, u64)> {
    parse_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// Se este processo roda dentro de uma tarefa do daemon. Olha todos os processos acima: uma CLI pode
/// limpar o ambiente dos servidores MCP ou abri-los por um shell.
fn inside_task() -> bool {
    if TASK_MARKS.iter().any(|name| std::env::var_os(name).is_some()) {
        return true;
    }
    ancestor_in_task()
}

#[cfg(unix)]
fn ancestor_in_task() -> bool {
    let mut pid = std::os::unix::process::parent_id();
    while pid > 1 {
        if std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|env| has_mark(&env)) {
            return true;
        }
        let Some((parent, _)) = stat(pid) else { break };
        pid = parent;
    }
    false
}

/// PENDENTE (Windows nativo): ler o ambiente de outro processo pede a API do sistema; por enquanto só
/// o deste processo conta, então uma CLI que limpa o ambiente dos servidores MCP escapa da regra.
#[cfg(not(unix))]
fn ancestor_in_task() -> bool {
    false
}

/// Identifica a sessão pela CLI que abriu este processo (pid, início e boot): reconectar o MCP na mesma
/// CLI continua a mesma sessão e mantém o alcance sobre o que ela delegou.
///
/// PENDENTE (Windows nativo): sem `/proc`, cada abertura é uma sessão nova.
#[cfg(not(unix))]
fn session_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[cfg(unix)]
fn session_id() -> String {
    let parent = std::os::unix::process::parent_id();
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
    match stat(parent) {
        Some((_, start)) if parent > 1 && !boot.trim().is_empty() => format!("{parent}-{start}-{}", boot.trim()),
        _ => uuid::Uuid::new_v4().to_string(),
    }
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
    let session = session_id();
    // O nome que a CLI dá no `initialize`, que vem antes de qualquer outro pedido.
    let mut name = String::new();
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
        if message["method"] == "initialize" {
            message["params"]["clientInfo"]["name"].as_str().unwrap_or_default().chars().take(80).collect::<String>().clone_into(&mut name);
        }
        let (client, out, cwd, ready) = (client.clone(), out.clone(), cwd.clone(), ready.clone());
        let (session, name) = (session.clone(), name.clone());
        pending.spawn(async move {
            let id = message.get("id").filter(|id| !id.is_null()).cloned();
            let reply = match ready {
                Err(e) => Err(e),
                Ok(()) => client.hub_message(&cwd, &session, &name, &line).await.map_err(|e| format!("{e:#}")),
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

    #[cfg(unix)]
    #[test]
    fn marca_de_tarefa_no_ambiente() {
        assert!(has_mark(b"HOME=/x\0AV_TASK=1\0"));
        assert!(has_mark(b"AV_MCP_TOKEN=abc"));
        assert!(!has_mark(b"AV_TASKS=1\0X=AV_TASK=1\0"));
    }

    #[cfg(unix)]
    #[test]
    fn processo_com_parenteses_no_nome() {
        let stat = format!("42 (a) b (c) S 7 {}", (0..17).map(|n| n.to_string()).collect::<Vec<_>>().join(" "));
        assert_eq!(parse_stat(&format!("{stat} 999 0")), Some((7, 999)));
        assert_eq!(session_id(), session_id());
        assert!(av_core::manager::hub::valid_session(&session_id()));
    }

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
