//! Servidores MCP do preset e as regras de nome, variável e endereço.

use serde::{Deserialize, Serialize};

/// Um servidor MCP HTTP (Streamable HTTP) que o daemon consulta em nome das tarefas do preset. As
/// ferramentas dele chegam ao agent pelo MCP do daemon, com o nome `<name>__<ferramenta>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct McpServerRef {
    /// Prefixo das ferramentas: `[a-z0-9_-]`, até 32 caracteres, sem `__`.
    pub name: String,
    /// `https://`, ou `http://` só em localhost, 127.0.0.1 ou [::1].
    pub url: String,
    /// NOME da variável de ambiente do daemon com o token (vai como `Authorization: Bearer`), lida a
    /// cada pedido. O valor nunca é guardado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_env: Option<String>,
}

/// Quantos servidores MCP um preset pode listar.
pub const MAX_MCP_SERVERS: usize = 8;

/// Nomes que não podem virar prefixo: o servidor do daemon nas CLIs e as fontes embutidas.
const RESERVED_MCP_NAMES: &[&str] = &["agent_vision", "agent-vision", "av", "code_index", "code-index", "orchestration"];

/// Confere e normaliza a lista de servidores MCP de um preset ou tarefa.
pub fn validate_mcp_servers(servers: &[McpServerRef]) -> Result<Vec<McpServerRef>, String> {
    if servers.len() > MAX_MCP_SERVERS {
        return Err(format!("um preset aceita até {MAX_MCP_SERVERS} servidores MCP"));
    }
    let mut out: Vec<McpServerRef> = Vec::with_capacity(servers.len());
    for server in servers {
        let name = server.name.trim().to_owned();
        if !valid_mcp_server_name(&name) {
            return Err(format!(
                "nome de servidor MCP inválido: {name:?} (use de 1 a 32 letras minúsculas, números, - ou _, sem __)"
            ));
        }
        if RESERVED_MCP_NAMES.contains(&name.as_str()) {
            return Err(format!("o nome {name} é reservado"));
        }
        if out.iter().any(|s| s.name == name) {
            return Err(format!("dois servidores MCP com o nome {name}"));
        }
        let url = mcp_server_url(&server.url).map_err(|e| format!("servidor {name}: {e}"))?;
        let token_env = server.token_env.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
        if let Some(var) = &token_env
            && !valid_env_name(var)
        {
            return Err(format!(
                "servidor {name}: {var:?} não é nome de variável de ambiente (use A-Z, 0-9 e _, começando por letra)"
            ));
        }
        out.push(McpServerRef { name, url, token_env });
    }
    Ok(out)
}

/// `^[a-z0-9_-]{1,32}$`, sem `__` (o separador entre servidor e ferramenta).
pub fn valid_mcp_server_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && !name.contains("__")
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// `^[A-Z][A-Z0-9_]{0,63}$`.
pub fn valid_env_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_uppercase()
        && bytes.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_')
}

/// URL `http(s)` sem usuário, `?` nem `#`, sem a barra do fim. `what` entra na mensagem de erro.
pub fn normalize_http_url(raw: &str, what: &str) -> Result<String, String> {
    let url = raw.trim().trim_end_matches('/');
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .ok_or_else(|| format!("a URL {what} precisa começar com http:// ou https://"))?;
    if rest.is_empty()
        || url.len() > 2048
        || rest.contains(['?', '#', '@', '\\'])
        || rest.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(format!("a URL {what} não pode levar usuário, token, ?parâmetros nem #fragmento"));
    }
    Ok(url.to_owned())
}

/// O host da URL é desta máquina: `localhost` ou um IP de loopback (`127.0.0.0/8`, `::1`).
pub fn is_loopback_url(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// URL de um servidor MCP: `https://`, ou `http://` só em loopback (o token não trafega sem TLS).
pub fn mcp_server_url(raw: &str) -> Result<String, String> {
    let url = normalize_http_url(raw, "do servidor MCP")?;
    if url[..5].eq_ignore_ascii_case("http:") && !is_loopback_url(&url) {
        return Err("http:// só vale para localhost, 127.0.0.1 ou [::1]; use https://".into());
    }
    Ok(url)
}
