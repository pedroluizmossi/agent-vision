//! `av mcp`: o servidor MCP (stdio) que o Claude Code, o Codex, o Oh My Pi e o Antigravity abrem nas sessões do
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
//!   agent (ou pelo `AV_MCP_TOKEN`), neste processo ou, no Linux, em qualquer um acima dele (`/proc`).
//! - **No Windows, pelo job das tarefas.** Ler o ambiente de outro processo pede memória dele (PEB), e o
//!   pid do pai pode ser de outro processo quando o pai já saiu. Em vez disso, o daemon abre toda CLI de
//!   agent suspensa dentro de um Job Object de nome conhecido (`av_core::process::AGENTS_JOB`, sem
//!   permissão de sair), e o Windows põe nele todo processo que ela abrir, com qualquer ambiente; o
//!   `av mcp` pergunta `IsProcessInJob` sobre si mesmo. Só estar num job qualquer não serve: o Windows
//!   Terminal e as IDEs põem os shells em jobs próprios; por isso o nome. Job inexistente: fora de
//!   tarefa. Erro ao perguntar: conta como dentro (fica vazio).
//!   O que não cobre: um processo que a tarefa faz nascer fora da árvore dela (pelo Agendador de
//!   Tarefas, WMI ou outro serviço) e um processo do mesmo usuário que mexa no job; os dois pedem
//!   intenção, e a mesma CLI já lê o token mestre (ADR 0020). Também conta como dentro um daemon que uma
//!   tarefa tenha subido (`av` sem daemon no ar), e com ele os terminais dele.
//! - Pedidos correm em paralelo (um `tools/call` demorado não segura um `ping`); a escrita na saída é
//!   uma linha inteira por vez.
//! - Daemon fora do ar: sobe como o resto da CLI; se não der, cada pedido recebe um erro JSON-RPC com o
//!   motivo.
//! - **`av mcp task` é outra coisa:** a ponte de uma tarefa do Antigravity, que só aceita servidor MCP por arquivo
//!   ([`serve_task`]). Ela não usa o token mestre nem sobe o daemon: repassa ao `/mcp/<id>` da tarefa
//!   (`AV_MCP_URL`) com o token dela (`AV_MCP_TOKEN`), os dois herdados do ambiente que o daemon deu ao `agy`. O
//!   endereço só vale em host local, para o token não sair da máquina.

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

/// Se este processo roda dentro de uma tarefa do daemon. Olha todos os processos acima (no Windows, o job
/// das tarefas): uma CLI pode limpar o ambiente dos servidores MCP ou abri-los por um shell.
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

/// No Windows, pelo job das tarefas (ver o topo do arquivo). Sem conseguir perguntar, conta como dentro:
/// o `av mcp` fica vazio, que é o lado seguro.
#[cfg(windows)]
fn ancestor_in_task() -> bool {
    av_core::process::inside_agents_job().unwrap_or_else(|e| {
        eprintln!("av mcp: não deu para saber se esta sessão é uma tarefa do agent-vision ({e}); as ferramentas ficam desligadas");
        true
    })
}

/// Identifica a sessão pela CLI que abriu este processo (pid, início e boot): reconectar o MCP na mesma
/// CLI continua a mesma sessão e mantém o alcance sobre o que ela delegou.
///
/// No Windows, pid e início do pai (`GetProcessTimes`). O início é uma data absoluta, não uma contagem
/// desde o boot como no `/proc/<pid>/stat`, então já separa um boot do outro sem o `boot_id`.
#[cfg(windows)]
fn session_id() -> String {
    match av_core::process::parent_process() {
        Some((parent, start)) => format!("{parent}-{start}"),
        None => uuid::Uuid::new_v4().to_string(),
    }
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
            let reply = hub_reply(&client, ready, &cwd, &session, &name, &line).await;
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

/// Repassa a mensagem ao daemon. O que não subiu na abertura (`ready`) pode só ter passado do prazo: se já responde, vale.
async fn hub_reply(
    client: &Client,
    ready: Result<(), String>,
    cwd: &str,
    session: &str,
    name: &str,
    line: &str,
) -> Result<Option<String>, String> {
    if let Err(e) = ready {
        if !client.health().await {
            return Err(e);
        }
        if !client.has_token() {
            client.reload_token();
        }
    }
    client.hub_message(cwd, session, name, line).await.map_err(|e| format!("{e:#}"))
}

/// O endereço do MCP da tarefa, só `http://` em host local (o token vai junto).
fn task_url(raw: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|e| format!("{} inválido: {e}", av_core::orchestration::OMP_URL_ENV))?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]" | "::1"));
    if url.scheme() != "http" || !local {
        return Err(format!("{} precisa ser um endereço http local", av_core::orchestration::OMP_URL_ENV));
    }
    Ok(url)
}

/// `av mcp task`: repassa cada mensagem da entrada ao MCP da tarefa (ver o topo do arquivo) até a entrada fechar.
pub async fn serve_task() -> anyhow::Result<()> {
    let env = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let target: Result<(reqwest::Url, String), String> = match (env(av_core::orchestration::OMP_URL_ENV), env(av_core::adapters::MCP_TOKEN_ENV)) {
        (Some(url), Some(token)) => task_url(&url).map(|url| (url, token)),
        _ => Err(format!(
            "fora de uma tarefa: faltam {} e {}",
            av_core::orchestration::OMP_URL_ENV,
            av_core::adapters::MCP_TOKEN_ENV
        )),
    };
    if let Err(e) = &target {
        eprintln!("av mcp task: {e}");
    }
    // `task_url` só aceita endereço desta máquina.
    let http = crate::client::http_builder("localhost").build()?;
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
        let (http, out, target) = (http.clone(), out.clone(), target.clone());
        pending.spawn(async move {
            let id = message.get("id").filter(|id| !id.is_null()).cloned();
            let reply = match target {
                Err(e) => Err(e),
                Ok((url, token)) => forward(&http, url, &token, line).await,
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

/// Um POST ao MCP da tarefa; `None` quando ele não responde nada (notificação, `202`).
async fn forward(http: &reqwest::Client, url: reqwest::Url, token: &str, body: String) -> Result<Option<String>, String> {
    let resp = http
        .post(url)
        .bearer_auth(token)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header(reqwest::header::ACCEPT, "application/json, text/event-stream")
        .body(body)
        // O `wait` segura a chamada por até 600 s, o prazo do `mcp_config.json`.
        .timeout(std::time::Duration::from_secs(660))
        .send()
        .await
        .map_err(|e| format!("o daemon não respondeu: {e}"))?;
    if resp.status() == reqwest::StatusCode::ACCEPTED {
        return Ok(None);
    }
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("o daemon respondeu {status}: {}", text.chars().take(300).collect::<String>()));
    }
    Ok(Some(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ponte_da_tarefa_so_fala_com_endereco_local() {
        assert!(task_url("http://127.0.0.1:7317/mcp/abc").is_ok());
        assert!(task_url("http://localhost:7317/mcp/abc").is_ok());
        assert!(task_url("https://127.0.0.1/mcp").is_err());
        assert!(task_url("http://exemplo.com/mcp/abc").is_err());
        assert!(task_url("http://127.0.0.1.exemplo.com/mcp").is_err());
    }

    #[tokio::test]
    async fn daemon_que_subiu_depois_do_prazo_atende_o_pedido_seguinte() {
        use axum::routing::{get, post};
        let up = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let health = up.clone();
        let app = axum::Router::new()
            .route("/api/health", get(move || async move {
                if health.load(std::sync::atomic::Ordering::Relaxed) { axum::http::StatusCode::OK } else { axum::http::StatusCode::SERVICE_UNAVAILABLE }
            }))
            .route("/api/hub/mcp", post(|| async { "{}" }));
        let (client, server) = crate::client::tests::mock_client(app).await;
        let late = || Err("não respondeu".to_owned());
        assert_eq!(hub_reply(&client, late(), "/p", "s", "", "{}").await.unwrap_err(), "não respondeu");
        up.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(hub_reply(&client, late(), "/p", "s", "", "{}").await, Ok(Some("{}".to_owned())));
        server.abort();
    }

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
