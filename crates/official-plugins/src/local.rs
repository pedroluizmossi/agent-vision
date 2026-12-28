//! O que o ai-memory e o Code Index têm em comum: um servidor do próprio usuário (MCP e REST) ou a CLI dele.
//!
//! - **O transporte é escolhido antes da chamada** ([`Choices`]), ao listar as ferramentas. Uma chamada que falhou nunca é
//!   repetida pelo outro: ela pode ter gravado.
//! - **O daemon é quem fala com o servidor e abre a CLI** (`server/*` e `cli/run`). O plugin não vê o endereço com o token, e a
//!   pasta é sempre a que o daemon mandou no contexto.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use av_plugin_sdk::{Context, Error, codes};
use serde_json::{Map, Value, json};

/// O daemon espera o catálogo por 10 s: aqui acaba antes, para a falha ficar guardada.
const LIST_BUDGET: Duration = Duration::from_secs(9);
/// O tempo do servidor quando ainda dá para tentar a CLI.
const FIRST_BUDGET: Duration = Duration::from_millis(4_500);
/// Validade do transporte escolhido, e a de uma falha.
const CHOICE_TTL: Duration = Duration::from_secs(5 * 60);
const FAILURE_TTL: Duration = Duration::from_secs(30);
/// Projetos e pastas guardados.
const MAX_CHOICES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transport {
    Server,
    Cli,
}

/// Até quando tentar.
#[derive(Clone, Copy)]
pub(crate) struct Deadline(Instant);

impl Deadline {
    pub(crate) fn after(time: Duration) -> Self {
        Self(Instant::now() + time)
    }

    fn millis(self) -> u64 {
        // Zero seria "sem prazo" para quem lê.
        self.0.saturating_duration_since(Instant::now()).as_millis().max(1) as u64
    }
}

/// O caminho até o serviço e as ferramentas que ele ofereceu.
#[derive(Debug, Clone)]
pub(crate) struct Choice {
    pub transport: Transport,
    pub tools: Vec<Value>,
    pub instructions: Option<String>,
    /// O escopo no servidor: `workspace` e `project` do ai-memory.
    pub scope: Option<(String, String)>,
}

/// Uma escolha, ou a falta dela, e de quando é.
type Known = (Instant, Result<Choice, Error>);

/// As escolhas guardadas, por pasta e configuração.
#[derive(Default)]
pub(crate) struct Choices(Mutex<HashMap<String, Known>>);

impl Choices {
    pub(crate) fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// A escolha guardada, ou a primeira que `open` conseguir, na ordem de `transport` da configuração.
    pub(crate) fn get(
        &self,
        config: &Map<String, Value>,
        folder: Option<&str>,
        open: impl Fn(Transport, Deadline) -> Result<Choice, Error>,
    ) -> Result<Choice, Error> {
        let key = json!([config, folder]).to_string();
        let ttl = |found: &Result<Choice, Error>| if found.is_ok() { CHOICE_TTL } else { FAILURE_TTL };
        if let Some((at, found)) = self.0.lock().unwrap_or_else(|e| e.into_inner()).get(&key)
            && at.elapsed() < ttl(found)
        {
            return found.clone();
        }
        let found = first(config, open);
        let mut known = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if known.len() >= MAX_CHOICES {
            known.retain(|_, (at, found)| at.elapsed() < ttl(found));
            if known.len() >= MAX_CHOICES {
                known.clear();
            }
        }
        known.insert(key, (Instant::now(), found.clone()));
        found
    }
}

/// O que o usuário escolheu em `transport`. O automático começa pelo servidor.
pub(crate) fn transports(config: &Map<String, Value>) -> &'static [Transport] {
    match config.get("transport").and_then(Value::as_str) {
        Some("server") => &[Transport::Server],
        Some("cli") => &[Transport::Cli],
        _ => &[Transport::Server, Transport::Cli],
    }
}

/// O primeiro transporte que abrir. Nenhum: os motivos de todos, com o código do primeiro.
pub(crate) fn first<T>(config: &Map<String, Value>, open: impl Fn(Transport, Deadline) -> Result<T, Error>) -> Result<T, Error> {
    let options = transports(config);
    let last = Deadline::after(LIST_BUDGET);
    let mut problems: Vec<Error> = Vec::new();
    for (at, transport) in options.iter().enumerate() {
        let deadline = if at + 1 < options.len() { Deadline::after(FIRST_BUDGET) } else { last };
        match open(*transport, deadline) {
            Ok(found) => return Ok(found),
            Err(e) => problems.push(e),
        }
    }
    let code = problems.first().map_or(codes::PLUGIN_ERROR, |e| e.code);
    let text = |(transport, e): (&Transport, &Error)| match (options.len(), transport) {
        (1, _) => e.message.clone(),
        (_, Transport::Server) => format!("servidor: {}", e.message),
        (_, Transport::Cli) => format!("CLI: {}", e.message),
    };
    Err(Error::with_code(code, options.iter().zip(&problems).map(text).collect::<Vec<_>>().join(" / ")))
}

/// O endereço do servidor, sem o login.
pub(crate) fn server_url(ctx: &Context, config: &Map<String, Value>) -> Result<String, Error> {
    let info = ctx.request("server/info", json!({ "config": config }))?;
    Ok(info["url"].as_str().unwrap_or_default().to_owned())
}

/// Um pedido REST ao servidor. Devolve o status e o corpo em JSON.
pub(crate) fn rest(ctx: &Context, config: &Map<String, Value>, path: &str) -> Result<(u16, Value), Error> {
    let reply = ctx.request("server/request", json!({ "config": config, "path": path }))?;
    let status = reply["status"].as_u64().and_then(|n| u16::try_from(n).ok()).unwrap_or_default();
    Ok((status, serde_json::from_str(reply["text"].as_str().unwrap_or_default()).unwrap_or(Value::Null)))
}

/// As ferramentas e as instruções do MCP do servidor.
pub(crate) fn server_tools(ctx: &Context, config: &Map<String, Value>, deadline: Deadline) -> Result<(Vec<Value>, Option<String>), Error> {
    let listed = ctx.request("server/tools", json!({ "config": config, "timeout_ms": deadline.millis() }))?;
    Ok((listed["tools"].as_array().cloned().unwrap_or_default(), listed["instructions"].as_str().map(str::to_owned)))
}

pub(crate) fn server_call(ctx: &Context, config: &Map<String, Value>, name: &str, arguments: Value) -> Result<Value, Error> {
    ctx.request("server/call", json!({ "config": config, "name": name, "arguments": arguments }))
}

/// Roda a CLI do plugin na pasta que o daemon indicou (sem pasta, na do usuário). O erro é o que ela disse em `Error:`.
pub(crate) fn cli(ctx: &Context, args: &[&str], folder: Option<&str>, deadline: Option<Deadline>) -> Result<String, Error> {
    let done = ctx.request("cli/run", json!({ "args": args, "folder": folder, "timeout_ms": deadline.map(Deadline::millis) }))?;
    if done["ok"] == true {
        return Ok(done["stdout"].as_str().unwrap_or_default().to_owned());
    }
    let error = done["stderr"].as_str().unwrap_or_default();
    Err(Error::new(error_line(error).unwrap_or_else(|| "a CLI saiu com erro, sem dizer o motivo".into())))
}

/// A linha `Error: ...` da CLI, sem o log que vem antes dela; sem uma assim, a última com texto.
fn error_line(stderr: &str) -> Option<String> {
    let lines = || stderr.lines().rev().map(str::trim).filter(|line| !line.is_empty());
    let line = lines().find_map(|line| line.strip_prefix("Error:")).or_else(|| lines().next())?;
    Some(line.trim().chars().take(400).collect::<String>()).filter(|line| !line.is_empty())
}

/// O `http://` só serve nesta máquina: fora dela, o token iria sem TLS.
pub(crate) fn is_loopback(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority.rsplit_once(':').map_or(authority, |(host, _)| host),
    };
    host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(transport: Transport) -> Choice {
        Choice { transport, tools: Vec::new(), instructions: None, scope: None }
    }

    #[test]
    fn o_automatico_passa_para_a_cli_e_a_escolha_fica_guardada() {
        let choices = Choices::default();
        let config = Map::new();
        let asked = Mutex::new(0);
        let open = |transport, _| {
            *asked.lock().unwrap() += 1;
            if transport == Transport::Server { Err(Error::new("fora do ar")) } else { Ok(choice(transport)) }
        };
        for _ in 0..2 {
            assert_eq!(choices.get(&config, Some("/p"), open).unwrap().transport, Transport::Cli);
        }
        assert_eq!(*asked.lock().unwrap(), 2, "a segunda vez não tenta de novo");
        choices.get(&config, Some("/outra"), open).unwrap();
        assert_eq!(*asked.lock().unwrap(), 4, "cada pasta tem a sua");
    }

    #[test]
    fn sem_nenhum_transporte_os_dois_motivos_aparecem() {
        let open = |transport, _| Err::<Choice, _>(Error::with_code(codes::NOT_CONFIGURED, format!("{transport:?}")));
        let error = Choices::default().get(&Map::new(), None, open).unwrap_err();
        assert_eq!((error.code, error.message.as_str()), (codes::NOT_CONFIGURED, "servidor: Server / CLI: Cli"));
        let only = json!({ "transport": "cli" }).as_object().unwrap().clone();
        assert_eq!(Choices::default().get(&only, None, open).unwrap_err().message, "Cli");
    }

    #[test]
    fn a_mensagem_de_erro_e_a_linha_error_da_cli() {
        let stderr = "2026 INFO ai-memory starting\nError: Mcp error: -32602: page x not found\n";
        assert_eq!(error_line(stderr).unwrap(), "Mcp error: -32602: page x not found");
        assert_eq!(error_line("sem servidor\n").unwrap(), "sem servidor");
        assert_eq!(error_line("\n"), None);
    }

    #[test]
    fn so_o_endereco_desta_maquina_e_local() {
        for url in ["http://localhost:8765", "http://127.0.0.1", "http://[::1]:80/x"] {
            assert!(is_loopback(url), "{url}");
        }
        for url in ["http://indice.exemplo.com", "http://127.0.0.1.exemplo.com", "http://10.0.0.5:80", "x"] {
            assert!(!is_loopback(url), "{url}");
        }
    }
}
