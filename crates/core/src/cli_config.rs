//! Lê, **sem gravar**, os servidores MCP configurados nas CLIs, para importar como conexões (decisão
//! 0013): `~/.claude.json` (global e por projeto cadastrado), o `.mcp.json` dos projetos cadastrados,
//! `~/.codex/config.toml` (`[mcp_servers.*]`) e `~/.omp/agent/mcp.json`.
//!
//! Regras:
//!
//! - **Segredo escrito na configuração não é copiado.** Uma referência (`${VAR}`, `bearer_token_env_var`,
//!   `env_http_headers`) vira credencial por variável do daemon; um valor literal numa variável ou cabeçalho
//!   que parece segredo pelo nome ([`looks_secret`]), ou numa variável pelo conteúdo (senha num endereço, token
//!   de formato conhecido), fica de fora, com um aviso e a nota na conexão.
//! - O mesmo vale para os argumentos do comando ([`arguments`]). A conexão roda sem shell: nos argumentos e nas
//!   variáveis, `${VAR:-padrão}` vira o padrão e `${VAR}` fica como está, com aviso.
//! - Cabeçalhos fixos que não são segredo também ficam de fora (a conexão não guarda cabeçalhos), com aviso.
//! - As ferramentas limitadas no Codex continuam limitadas: `enabled_tools` (menos `disabled_tools`) vira o filtro da
//!   conexão. Só com `disabled_tools`, ou sem nenhuma ferramenta permitida, a conexão entra desligada.
//! - O servidor do próprio agent-vision (`agent-vision`, `agent_vision`) não é candidato.
//! - O nome vira um nome de conexão válido ([`connection_name`]).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::connections::{self, ConnectionInput, ConnectionTransport, Credential, CredentialSource, CredentialTarget};

/// Um servidor achado numa CLI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ConnectionCandidate {
    /// De onde veio: `claude`, `claude:<pasta do projeto>`, `codex` ou `omp`.
    pub origin: String,
    /// O nome na CLI.
    pub source_name: String,
    /// Como a conexão ficaria (já com nome válido).
    pub connection: ConnectionInput,
    /// O que não veio (segredo literal, cabeçalho fixo, transporte desconhecido).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// Uma conexão com o mesmo nome já existe.
    #[serde(default)]
    pub exists: bool,
    /// Uma conexão com outro nome já fala com o mesmo servidor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<String>,
}

/// Nome de variável ou cabeçalho que costuma guardar segredo.
pub fn looks_secret(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    // `PAT` e `PASS` só como palavra inteira (`GH_PAT`, `DB_PASS`): no meio do nome pegariam `PATH`,
    // `NODE_PATH`, `CLASSPATH` e `BYPASS`, que não são segredo.
    let word = |w: &str| upper.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| part == w);
    ["TOKEN", "KEY", "SECRET", "PASSWORD", "PASSWD", "AUTH", "CREDENTIAL", "COOKIE"].iter().any(|w| upper.contains(w))
        || ["PAT", "PASS"].iter().any(|w| word(w))
}

/// O padrão de `${VAR:-padrão}`, se houver.
fn env_default(value: &str) -> Option<String> {
    let inner = value.trim().strip_prefix("${")?.strip_suffix('}')?;
    inner.split_once(":-").map(|(_, default)| default.to_owned())
}

/// A variável citada em `${VAR}`, `${VAR:-padrão}` ou `$VAR`, se o valor for só isso.
fn env_reference(value: &str) -> Option<String> {
    let value = value.trim();
    let name = if let Some(inner) = value.strip_prefix("${").and_then(|v| v.strip_suffix('}')) {
        inner.split(":-").next().unwrap_or_default()
    } else {
        value.strip_prefix('$')?
    };
    crate::model::valid_env_name(name).then(|| name.to_owned())
}

/// `--api-key`, `--githubToken`: a opção leva um segredo. Só o fim do nome conta (`--token-file` e `--auth-type` não levam).
/// `key` só com o que a faz segredo (`--api-key`): `--sort-key` e `--partition-key` são nomes de campo.
fn secret_flag(flag: &str) -> bool {
    let name = flag.trim_start_matches('-').to_ascii_lowercase();
    let last = name.rsplit(['-', '_', '.']).next().unwrap_or_default();
    let joined = name.replace(['-', '_', '.'], "");
    flag.starts_with('-')
        && (["token", "secret", "password", "passwd"].iter().any(|w| last.ends_with(w))
            || ["pat", "pass"].contains(&last)
            || joined == "key"
            || ["apikey", "accesskey", "secretkey", "privatekey", "authkey"].iter().any(|w| joined.ends_with(w)))
}

/// O texto tem um segredo escrito: token de formato conhecido, senha num endereço, `password=...` (uma `${VAR}` não conta).
fn carries_secret(value: &str) -> bool {
    crate::redaction::redact(value) != value
}

/// Um caminho ou um endereço diz onde o segredo está, não o segredo (`--key ~/.ssh/id_rsa`).
fn is_place(value: &str) -> bool {
    ["/", "./", "../", "~", ".\\"].iter().any(|start| value.starts_with(start)) || value.contains("://") || value.get(1..3).is_some_and(|s| s == ":\\" || s == ":/")
}

/// Os argumentos do comando como a conexão os roda: sem segredo escrito e com o padrão no lugar de `${VAR:-padrão}`.
/// Avisa em `warnings` o que mudou e devolve se algum segredo ficou de fora.
fn arguments(command: &[String], warnings: &mut Vec<String>) -> (Vec<String>, bool) {
    let mut out: Vec<String> = Vec::with_capacity(command.len());
    let mut dropped = false;
    for (i, raw) in command.iter().enumerate() {
        let (arg, missing) = expand_defaults(raw);
        let previous = out.last().filter(|_| i > 1).cloned().unwrap_or_default();
        let (flag, value) = arg.split_once('=').filter(|(flag, _)| flag.starts_with('-')).unwrap_or((&previous, &arg));
        let separate = flag == previous;
        let written = !value.is_empty() && !value.starts_with('-') && missing.is_empty();
        if i > 0 && written && ((secret_flag(flag) && !is_place(value)) || crate::redaction::redact(&arg) != arg) {
            dropped = true;
            // A opção sem o valor dela engoliria o argumento seguinte.
            let named = secret_flag(flag) || (separate && ["--header", "-H", "--env", "-e"].contains(&flag));
            if named {
                warnings.push(format!("o valor de {flag} está escrito na configuração e não foi copiado"));
                if separate {
                    out.pop();
                }
            } else {
                warnings.push("um argumento com segredo está escrito na configuração e não foi copiado".into());
            }
            continue;
        }
        for var in missing {
            warnings.push(format!("o comando cita ${var}, que a conexão não troca pelo valor: ajuste o argumento"));
        }
        out.push(arg);
    }
    (out, dropped)
}

/// Troca cada `${VAR:-padrão}` pelo padrão. Devolve também as variáveis citadas sem padrão.
fn expand_defaults(text: &str) -> (String, Vec<String>) {
    let (mut out, mut missing) = (String::new(), Vec::new());
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let Some(len) = rest[start..].find('}') else { break };
        let reference = &rest[start..=start + len];
        out.push_str(&rest[..start]);
        match (env_reference(reference), env_default(reference)) {
            (Some(_), Some(default)) => out.push_str(&default),
            (var, _) => {
                out.push_str(reference);
                missing.extend(var);
            }
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    (out, missing)
}

/// Um nome de conexão válido a partir do nome na CLI.
pub fn connection_name(raw: &str) -> String {
    let mut name: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    for (pair, one) in [("__", "_"), ("--", "-")] {
        while name.contains(pair) {
            name = name.replace(pair, one);
        }
    }
    let name: String = name.trim_start_matches(['-', '_']).chars().take(32).collect();
    let mut name = name.trim_end_matches(['-', '_']).to_owned();
    if name.is_empty() {
        name = "mcp".into();
    }
    if connections::RESERVED.contains(&name.as_str()) {
        name = format!("{}-mcp", name.chars().take(28).collect::<String>());
    }
    name
}

fn is_self(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().as_str(), "agent-vision" | "agent_vision" | "agentvision")
}

/// O que juntar de um servidor: transporte, env e cabeçalhos já lidos do formato da CLI.
struct Raw {
    name: String,
    enabled: bool,
    url: Option<String>,
    command: Vec<String>,
    cwd: Option<String>,
    env: BTreeMap<String, String>,
    headers: BTreeMap<String, String>,
    /// Cabeçalho → variável (Codex `env_http_headers`).
    env_headers: BTreeMap<String, String>,
    /// Variável do bearer (Codex `bearer_token_env_var`).
    bearer_env: Option<String>,
    kind: Option<String>,
    /// As ferramentas permitidas e as desligadas na CLI (Codex `enabled_tools` e `disabled_tools`).
    only_tools: Option<Vec<String>>,
    off_tools: Vec<String>,
}

fn candidate(origin: &str, raw: Raw) -> Option<ConnectionCandidate> {
    if is_self(&raw.name) {
        return None;
    }
    let mut warnings = Vec::new();
    let mut credential: Option<Credential> = None;
    let mut secret_dropped = false;
    if raw.kind.as_deref() == Some("sse") {
        warnings.push("o servidor usa o transporte SSE antigo; a conexão tenta Streamable HTTP na mesma URL".into());
    }
    let transport = if let Some(url) = &raw.url {
        // Cabeçalhos: referência a variável vira credencial; literal de segredo fica de fora.
        let headers = raw.headers.iter().map(|(k, v)| (k.clone(), v.clone(), None::<String>));
        let env_headers = raw.env_headers.iter().map(|(k, var)| (k.clone(), String::new(), Some(var.clone())));
        if let Some(var) = &raw.bearer_env {
            credential = Some(Credential { source: CredentialSource::Env { var: var.clone() }, target: CredentialTarget::Bearer });
        }
        // A conexão leva uma credencial só: os cabeçalhos que parecem segredo escolhem antes dos comuns.
        let mut headers: Vec<_> = headers.chain(env_headers).collect();
        headers.sort_by_key(|(header, ..)| !looks_secret(header));
        for (header, value, var) in headers {
            let authorization = header.eq_ignore_ascii_case("authorization");
            let (value, bearer) = match value.trim().split_once(' ') {
                Some((scheme, rest)) if authorization && scheme.eq_ignore_ascii_case("bearer") => (rest.trim().to_owned(), true),
                _ => (value.trim().to_owned(), false),
            };
            let var = var.or_else(|| env_reference(&value));
            match var {
                Some(var) if credential.is_none() && (bearer || !authorization) => {
                    let target = if bearer { CredentialTarget::Bearer } else { CredentialTarget::Header { name: header.clone() } };
                    credential = Some(Credential { source: CredentialSource::Env { var }, target });
                }
                Some(_) => warnings.push(format!("o cabeçalho {header} não foi importado: a conexão leva uma credencial só")),
                None if authorization || looks_secret(&header) => {
                    secret_dropped = true;
                    warnings.push(format!("o valor do cabeçalho {header} está escrito na configuração e não foi copiado"));
                }
                None => warnings.push(format!("o cabeçalho fixo {header} não foi importado")),
            }
        }
        ConnectionTransport::Http { url: url.clone() }
    } else if !raw.command.is_empty() {
        let mut env = BTreeMap::new();
        for (key, value) in &raw.env {
            match env_reference(value) {
                Some(var) if credential.is_none() && looks_secret(key) => {
                    credential = Some(Credential { source: CredentialSource::Env { var }, target: CredentialTarget::Env { var: key.clone() } });
                }
                Some(var) if looks_secret(key) => {
                    warnings.push(format!("a variável {key} (de ${var}) não foi importada: a conexão leva uma credencial só"));
                }
                // `${LOG_LEVEL:-info}`: o daemon não tem a variável do usuário, mas o padrão escrito vale.
                Some(var) if crate::model::valid_env_name(key) && env_default(value).is_some_and(|default| !carries_secret(&default)) => {
                    let default = env_default(value).unwrap_or_default();
                    warnings.push(format!("a variável {key} ficou com o padrão de ${var}: {default}"));
                    env.insert(key.clone(), default);
                }
                Some(var) if env_default(value).is_some_and(|default| carries_secret(&default)) => {
                    secret_dropped = true;
                    warnings.push(format!("o padrão de ${var} em {key} é um segredo escrito na configuração e não foi copiado"));
                }
                Some(_) => warnings.push(format!("a variável {key} cita outra variável e não foi importada")),
                None => {
                    // `postgres://u:${SENHA}@db`, `http://${HOST:-localhost}`: o mesmo que nos argumentos.
                    let (value, missing) = expand_defaults(value);
                    // O nome nem sempre avisa: `DATABASE_URL` leva a senha no endereço.
                    if looks_secret(key) || carries_secret(&value) {
                        secret_dropped = true;
                        warnings.push(format!("o valor de {key} está escrito na configuração e não foi copiado"));
                    } else if crate::model::valid_env_name(key) {
                        for var in missing {
                            warnings.push(format!("a variável {key} cita ${var}, que a conexão não troca pelo valor: ajuste-a"));
                        }
                        env.insert(key.clone(), value);
                    } else {
                        warnings.push(format!("a variável {key} tem um nome que a conexão não aceita"));
                    }
                }
            }
        }
        let (command, dropped) = arguments(&raw.command, &mut warnings);
        secret_dropped |= dropped;
        ConnectionTransport::Stdio { command, env, cwd: raw.cwd.clone() }
    } else {
        return None;
    };
    // O Claude Code troca `${VAR}` também no endereço; a conexão leva o texto como está.
    if let Some(part) = raw.url.iter().find(|part| part.split_once("${").is_some_and(|(_, rest)| rest.contains('}'))) {
        warnings.push(format!("`{part}` cita uma variável, que a conexão não troca pelo valor: edite-a antes de usar"));
    }
    let mut note = secret_dropped
        .then(|| format!("Importada do {origin} sem o segredo: defina a credencial (variável do daemon ou comando)."));
    // O que a CLI não deixava o agent chamar continua fora. A lista vazia da conexão são todas: sem uma lista das
    // permitidas, a conexão entra desligada, para a pessoa escolher.
    let mut enabled = raw.enabled;
    let mut tools = Vec::new();
    match &raw.only_tools {
        Some(only) => {
            tools = only.iter().filter(|tool| !raw.off_tools.contains(tool) && connections::valid_tool(tool)).cloned().collect();
            if tools.is_empty() {
                enabled = false;
                warnings.push(format!("o {origin} não deixa chamar nenhuma ferramenta deste servidor: a conexão entra desligada"));
            }
        }
        None if !raw.off_tools.is_empty() => {
            enabled = false;
            let off = raw.off_tools.join(", ");
            warnings.push(format!("as ferramentas desligadas no {origin} ({off}) não viram filtro: a conexão entra desligada"));
            note = Some(format!("Desligadas no {origin}: {off}. Escolha as ferramentas permitidas antes de ligar."));
        }
        None => {}
    }
    let input = ConnectionInput {
        name: connection_name(&raw.name),
        description: String::new(),
        transport,
        credential,
        tools,
        read_tools: None,
        everywhere: false,
        terminal: false,
        enabled,
        note,
    };
    match connections::validate(input) {
        Ok(connection) => Some(ConnectionCandidate {
            origin: origin.to_owned(),
            source_name: raw.name,
            connection,
            warnings,
            exists: false,
            duplicate_of: None,
        }),
        Err(e) => {
            tracing::debug!(server = %raw.name, "servidor MCP da CLI não importável: {e}");
            None
        }
    }
}

fn string_map(value: &Value) -> BTreeMap<String, String> {
    value
        .as_object()
        .map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned()))).collect())
        .unwrap_or_default()
}

/// Os servidores de um objeto `mcpServers` (Claude Code e Oh My Pi).
pub fn from_mcp_servers(origin: &str, servers: &Value) -> Vec<ConnectionCandidate> {
    let Some(servers) = servers.as_object() else { return Vec::new() };
    servers
        .iter()
        .filter_map(|(name, server)| {
            let mut command: Vec<String> = server["command"].as_str().map(|c| vec![c.to_owned()]).unwrap_or_default();
            if !command.is_empty() {
                command.extend(server["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(str::to_owned)));
            }
            candidate(
                origin,
                Raw {
                    name: name.clone(),
                    enabled: server["enabled"].as_bool().unwrap_or(true) && server["disabled"].as_bool() != Some(true),
                    url: server["url"].as_str().map(str::to_owned),
                    command,
                    cwd: server["cwd"].as_str().map(str::to_owned),
                    env: string_map(&server["env"]),
                    headers: string_map(&server["headers"]),
                    env_headers: BTreeMap::new(),
                    bearer_env: None,
                    kind: server["type"].as_str().map(str::to_owned),
                    only_tools: None,
                    off_tools: Vec::new(),
                },
            )
        })
        .collect()
}

/// Os servidores de `[mcp_servers.*]` do `config.toml` do Codex.
pub fn from_codex_toml(text: &str) -> Vec<ConnectionCandidate> {
    let Ok(doc) = text.parse::<toml::Table>() else { return Vec::new() };
    let Some(servers) = doc.get("mcp_servers").and_then(|v| v.as_table()) else { return Vec::new() };
    let table_map = |v: Option<&toml::Value>| -> BTreeMap<String, String> {
        v.and_then(|v| v.as_table())
            .map(|t| t.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned()))).collect())
            .unwrap_or_default()
    };
    let list = |v: Option<&toml::Value>| -> Option<Vec<String>> {
        v.and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
    };
    servers
        .iter()
        .filter_map(|(name, server)| {
            let server = server.as_table()?;
            let mut command: Vec<String> = server.get("command").and_then(|c| c.as_str()).map(|c| vec![c.to_owned()]).unwrap_or_default();
            if !command.is_empty() {
                command.extend(
                    server.get("args").and_then(|a| a.as_array()).into_iter().flatten().filter_map(|a| a.as_str().map(str::to_owned)),
                );
            }
            candidate(
                "codex",
                Raw {
                    name: name.clone(),
                    enabled: server.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true),
                    url: server.get("url").and_then(|v| v.as_str()).map(str::to_owned),
                    command,
                    cwd: server.get("cwd").and_then(|v| v.as_str()).map(str::to_owned),
                    env: table_map(server.get("env")),
                    headers: table_map(server.get("http_headers")),
                    env_headers: table_map(server.get("env_http_headers")),
                    bearer_env: server.get("bearer_token_env_var").and_then(|v| v.as_str()).map(str::to_owned),
                    kind: None,
                    only_tools: list(server.get("enabled_tools")),
                    off_tools: list(server.get("disabled_tools")).unwrap_or_default(),
                },
            )
        })
        .collect()
}

/// Onde procurar.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    /// `~/.claude.json` de cada conta do Claude Code.
    pub claude_files: Vec<std::path::PathBuf>,
    /// `config.toml` do Codex.
    pub codex_config: Option<std::path::PathBuf>,
    /// `mcp.json` do Oh My Pi.
    pub omp_config: Option<std::path::PathBuf>,
    /// Pastas dos projetos cadastrados (para `.mcp.json` e a seção do projeto no `~/.claude.json`).
    pub projects: Vec<String>,
}

impl Sources {
    /// Os lugares de sempre a partir do `HOME` (e de `CODEX_HOME`).
    pub fn from_home(home: &Path, claude_homes: &[std::path::PathBuf], projects: Vec<String>) -> Self {
        let mut claude_files = vec![home.join(".claude.json")];
        for dir in claude_homes {
            let file = dir.join(".claude.json");
            if !claude_files.contains(&file) {
                claude_files.push(file);
            }
        }
        let codex_home = std::env::var_os("CODEX_HOME").filter(|dir| !dir.is_empty()).map(std::path::PathBuf::from).unwrap_or_else(|| home.join(".codex"));
        Self {
            claude_files,
            codex_config: Some(codex_home.join("config.toml")),
            omp_config: Some(home.join(".omp/agent/mcp.json")),
            projects,
        }
    }
}

const MAX_CONFIG_BYTES: u64 = 16 * 1024 * 1024;

fn read_json(path: &Path) -> Option<Value> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_CONFIG_BYTES {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Os servidores de um projeto. O Claude Code os abre na pasta dele, e a conexão, na pasta do usuário: o que cita um
/// arquivo do projeto pelo caminho relativo (`./tools/mcp.js`) leva a pasta junto.
fn from_project(project: &str, servers: &Value) -> Vec<ConnectionCandidate> {
    let mut found = from_mcp_servers(&format!("claude:{project}"), servers);
    for candidate in &mut found {
        if let ConnectionTransport::Stdio { command, cwd: cwd @ None, .. } = &mut candidate.connection.transport
            && command.iter().any(|part| !part.is_empty() && !crate::paths::is_absolute(part) && Path::new(project).join(part).exists())
        {
            *cwd = Some(project.to_owned());
        }
    }
    found
}

/// Todos os candidatos, sem repetir o mesmo servidor (vale o primeiro achado).
pub fn discover(sources: &Sources) -> Vec<ConnectionCandidate> {
    let mut out: Vec<ConnectionCandidate> = Vec::new();
    for file in &sources.claude_files {
        let Some(doc) = read_json(file) else { continue };
        out.extend(from_mcp_servers("claude", &doc["mcpServers"]));
        for project in &sources.projects {
            out.extend(from_project(project, &doc["projects"][project]["mcpServers"]));
        }
    }
    for project in &sources.projects {
        if let Some(doc) = read_json(&Path::new(project).join(".mcp.json")) {
            out.extend(from_project(project, &doc["mcpServers"]));
        }
    }
    if let Some(path) = &sources.codex_config
        && std::fs::metadata(path).is_ok_and(|m| m.len() <= MAX_CONFIG_BYTES)
        && let Ok(text) = std::fs::read_to_string(path)
    {
        out.extend(from_codex_toml(&text));
    }
    if let Some(path) = &sources.omp_config
        && let Some(doc) = read_json(path)
    {
        out.extend(from_mcp_servers("omp", &doc["mcpServers"]));
    }
    let mut unique: Vec<ConnectionCandidate> = Vec::new();
    for candidate in out {
        if unique.iter().any(|c| connections::same_server(&c.connection, &candidate.connection)) {
            continue;
        }
        unique.push(candidate);
    }
    unique
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caminhos_nao_sao_segredo() {
        for name in ["PATH", "NODE_PATH", "PYTHONPATH", "CLASSPATH", "BYPASS_CACHE"] {
            assert!(!looks_secret(name), "{name}");
        }
        for name in ["GH_PAT", "DB_PASS", "API_KEY", "Authorization", "X-Api-Key", "MY_TOKEN"] {
            assert!(looks_secret(name), "{name}");
        }
    }
    use serde_json::json;

    #[test]
    fn variavel_comum_com_padrao_fica_com_o_padrao() {
        let servers = json!({ "s": { "command": "srv", "env": { "LOG_LEVEL": "${LOG_LEVEL:-info}", "MODO": "${MODO}", "PATH": "/opt/bin" } } });
        let found = from_mcp_servers("claude", &servers);
        let ConnectionTransport::Stdio { env, .. } = &found[0].connection.transport else { panic!() };
        assert_eq!(env.get("LOG_LEVEL").map(String::as_str), Some("info"));
        assert_eq!(env.get("PATH").map(String::as_str), Some("/opt/bin"));
        assert!(!env.contains_key("MODO"), "sem padrão, não há o que copiar");
        assert!(found[0].connection.note.is_none(), "nada de segredo ficou de fora");
    }

    #[test]
    fn segredo_escrito_nos_argumentos_nao_e_copiado() {
        let import = |args: Value| {
            let found = from_mcp_servers("claude", &json!({ "s": { "command": "npx", "args": args } })).remove(0);
            let ConnectionTransport::Stdio { command, .. } = found.connection.transport else { panic!() };
            (command[1..].join(" "), found.warnings.len(), found.connection.note.is_some())
        };
        let kept = |text: &str| (text.to_owned(), 0, false);
        assert_eq!(import(json!(["-y", "srv", "--api-key", "abc123", "--verbose"])), ("-y srv --verbose".into(), 1, true));
        assert_eq!(import(json!(["srv", "--githubToken=abc123"])), ("srv".into(), 1, true));
        assert_eq!(import(json!(["-y", "ghp_0123456789abcdefghij", "org"])), ("-y org".into(), 1, true));
        assert_eq!(import(json!(["mcp-remote", "https://s.com/mcp", "--header", "Authorization: Bearer 0123456789abcdef"])), ("mcp-remote https://s.com/mcp".into(), 1, true));
        assert_eq!(import(json!(["srv", "--token-file", "/tmp/t", "--auth-type", "oauth", "--key", "--porta=80"])), kept("srv --token-file /tmp/t --auth-type oauth --key --porta=80"));
        for text in ["ssh-mcp --user=root --key=/home/eu/.ssh/id_ed25519", "srv --private-key ~/.ssh/id_rsa", "srv --sort-key nome --partition-key=cliente", "srv --use-token https://x.com/mcp"] {
            assert_eq!(import(json!(text.split(' ').collect::<Vec<_>>())), kept(text));
        }
    }

    #[test]
    fn segredo_escrito_no_valor_de_uma_variavel_comum_nao_e_copiado() {
        let servers = json!({ "s": { "command": "srv", "env": {
            "DATABASE_URL": "postgres://app:s3nh4-secreta@db:5432/loja",
            "OUTRA_URI": "${OUTRA_URI:-redis://:s3nh4-secreta@cache:6379}",
            "GH": "ghp_0123456789abcdefghij",
            "LOG": "info",
        } } });
        let found = from_mcp_servers("claude", &servers).remove(0);
        let ConnectionTransport::Stdio { env, .. } = &found.connection.transport else { panic!() };
        assert_eq!(env.keys().collect::<Vec<_>>(), ["LOG"], "{env:?}");
        assert!(found.connection.note.is_some(), "a conexão diz que falta o segredo");
        for key in ["DATABASE_URL", "OUTRA_URI", "GH"] {
            assert!(found.warnings.iter().any(|w| w.contains(key)), "{key}: {:?}", found.warnings);
        }
        assert!(!found.warnings.iter().any(|w| w.contains("s3nh4")), "{:?}", found.warnings);
    }

    #[test]
    fn variavel_no_meio_de_um_valor_vira_o_padrao_ou_um_aviso() {
        let servers = json!({ "s": { "command": "srv", "env": {
            "BASE": "http://${HOST:-localhost}:8080",
            "BANCO": "postgres://app:${DB_PASSWORD}@db/loja",
        } } });
        let found = from_mcp_servers("claude", &servers).remove(0);
        let ConnectionTransport::Stdio { env, .. } = &found.connection.transport else { panic!() };
        assert_eq!(env["BASE"], "http://localhost:8080");
        assert_eq!(env["BANCO"], "postgres://app:${DB_PASSWORD}@db/loja");
        assert!(found.warnings.len() == 1 && found.warnings[0].contains("BANCO") && found.warnings[0].contains("$DB_PASSWORD"), "{:?}", found.warnings);
        assert!(found.connection.note.is_none(), "uma referência não é um segredo escrito");
    }

    #[test]
    fn variavel_nos_argumentos_vira_o_padrao_ou_um_aviso() {
        let servers = json!({ "s": { "command": "srv", "args": ["--url=http://${HOST:-localhost}:${PORTA:-80}/x", "--token", "${TOKEN}"] } });
        let found = from_mcp_servers("claude", &servers);
        let ConnectionTransport::Stdio { command, .. } = &found[0].connection.transport else { panic!() };
        assert_eq!(command, &["srv", "--url=http://localhost:80/x", "--token", "${TOKEN}"]);
        assert!(found[0].warnings.len() == 1 && found[0].warnings[0].contains("$TOKEN"), "{:?}", found[0].warnings);
        assert!(found[0].connection.note.is_none());
    }

    #[test]
    fn claude_http_com_bearer_por_variavel_e_stdio_com_segredo_literal() {
        let servers = json!({
            "docs": { "type": "http", "url": "https://docs.exemplo.com/mcp", "headers": { "Authorization": "Bearer ${DOCS_TOKEN}" } },
            "ado": { "type": "stdio", "command": "npx", "args": ["-y", "@azure-devops/mcp", "org"], "env": { "ADO_PAT": "abc123", "LOG": "info" } },
            "jira": { "command": "uvx", "args": ["mcp-jira"], "env": { "JIRA_API_TOKEN": "${JIRA}", "OUTRA_KEY": "${X}" } },
            "fixo": { "type": "http", "url": "https://f.com/mcp", "headers": { "Authorization": "Bearer literal", "X-Tenant": "t1" } },
            "agent-vision": { "command": "av", "args": ["mcp"] },
            "Nome Estranho!": { "type": "http", "url": "https://n.com/mcp" },
        });
        let found = from_mcp_servers("claude", &servers);
        let by = |name: &str| found.iter().find(|c| c.source_name == name).unwrap();
        assert!(found.iter().all(|c| c.source_name != "agent-vision"));

        let docs = &by("docs").connection;
        assert_eq!(
            docs.credential,
            Some(Credential { source: CredentialSource::Env { var: "DOCS_TOKEN".into() }, target: CredentialTarget::Bearer })
        );
        assert!(docs.note.is_none());

        let ado = by("ado");
        let ConnectionTransport::Stdio { command, env, .. } = &ado.connection.transport else { panic!() };
        assert_eq!(command, &["npx", "-y", "@azure-devops/mcp", "org"]);
        assert_eq!(env.get("LOG").map(String::as_str), Some("info"));
        assert!(!env.contains_key("ADO_PAT"), "segredo literal não é copiado");
        assert!(ado.connection.credential.is_none() && ado.connection.note.is_some());
        assert!(ado.warnings.iter().any(|w| w.contains("ADO_PAT")));

        let jira = by("jira");
        assert_eq!(
            jira.connection.credential,
            Some(Credential {
                source: CredentialSource::Env { var: "JIRA".into() },
                target: CredentialTarget::Env { var: "JIRA_API_TOKEN".into() }
            })
        );
        assert!(jira.warnings.iter().any(|w| w.contains("OUTRA_KEY")));

        let fixo = by("fixo");
        assert!(fixo.connection.credential.is_none());
        assert_eq!(fixo.warnings.len(), 2);
        assert_eq!(by("Nome Estranho!").connection.name, "nome-estranho");
    }

    #[test]
    fn cabecalho_de_segredo_fica_com_a_credencial_antes_de_um_comum() {
        let servers = json!({ "s": { "type": "http", "url": "https://s.com/mcp", "headers": { "X-Account-Id": "${ACCOUNT}", "X-Api-Key": "${API}" } } });
        let found = from_mcp_servers("claude", &servers);
        assert_eq!(
            found[0].connection.credential,
            Some(Credential { source: CredentialSource::Env { var: "API".into() }, target: CredentialTarget::Header { name: "X-Api-Key".into() } })
        );
        assert!(found[0].warnings.iter().any(|w| w.contains("X-Account-Id")));
    }

    #[test]
    fn codex_toml() {
        let text = r#"
model = "gpt-5"
[mcp_servers.code-index]
url = "https://ci.exemplo.com/mcp"
bearer_token_env_var = "CODE_INDEX_TOKEN"
[mcp_servers.chave]
url = "https://k.com/mcp"
env_http_headers = { "X-Api-Key" = "K_KEY" }
[mcp_servers.local]
command = "node"
args = ["srv.js"]
enabled = false
[mcp_servers.local.env]
MODE = "dev"
"#;
        let found = from_codex_toml(text);
        assert_eq!(found.len(), 3);
        let by = |name: &str| found.iter().find(|c| c.source_name == name).unwrap();
        assert_eq!(by("code-index").connection.name, "code-index-mcp", "nome reservado ganha sufixo");
        assert_eq!(
            by("code-index").connection.credential,
            Some(Credential { source: CredentialSource::Env { var: "CODE_INDEX_TOKEN".into() }, target: CredentialTarget::Bearer })
        );
        assert_eq!(
            by("chave").connection.credential,
            Some(Credential {
                source: CredentialSource::Env { var: "K_KEY".into() },
                target: CredentialTarget::Header { name: "X-Api-Key".into() }
            })
        );
        assert!(!by("local").connection.enabled);
        assert!(from_codex_toml("não é toml [").is_empty());
    }

    #[test]
    fn ferramentas_limitadas_no_codex_continuam_limitadas() {
        let text = r#"
[mcp_servers.so_le]
url = "https://a.com/mcp"
enabled_tools = ["ler", "listar", "apagar", " com espaço "]
disabled_tools = ["apagar"]
[mcp_servers.menos]
url = "https://b.com/mcp"
disabled_tools = ["apagar"]
[mcp_servers.nada]
url = "https://c.com/mcp"
enabled_tools = []
[mcp_servers.tudo]
url = "https://d.com/mcp"
disabled_tools = []
"#;
        let found = from_codex_toml(text);
        let by = |name: &str| found.iter().find(|c| c.source_name == name).unwrap();
        assert_eq!(by("so_le").connection.tools, ["ler", "listar"]);
        assert!(by("so_le").connection.enabled && by("so_le").warnings.is_empty());
        // Sem a lista das permitidas, não há como levar a restrição: entra desligada, para a pessoa escolher.
        let menos = by("menos");
        assert!(!menos.connection.enabled && menos.connection.note.is_some());
        assert!(menos.warnings.iter().any(|w| w.contains("apagar")), "{:?}", menos.warnings);
        // Lista vazia na conexão são todas: nenhuma vira conexão desligada.
        assert!(!by("nada").connection.enabled && !by("nada").warnings.is_empty());
        assert!(by("tudo").connection.enabled && by("tudo").warnings.is_empty());
    }

    #[test]
    fn descobre_nos_arquivos_sem_repetir() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("proj");
        std::fs::create_dir_all(&project).unwrap();
        let project_path = project.display().to_string();
        let server = json!({ "type": "http", "url": "https://docs.com/mcp" });
        std::fs::write(
            dir.path().join(".claude.json"),
            json!({ "mcpServers": { "docs": server }, "projects": { &project_path: { "mcpServers": { "proj": { "command": "x" } } } } }).to_string(),
        )
        .unwrap();
        std::fs::write(project.join(".mcp.json"), json!({ "mcpServers": { "docs-de-novo": server } }).to_string()).unwrap();
        std::fs::create_dir_all(dir.path().join(".omp/agent")).unwrap();
        std::fs::write(dir.path().join(".omp/agent/mcp.json"), json!({ "mcpServers": { "omp-srv": { "command": "y" } } }).to_string()).unwrap();
        let sources = Sources {
            claude_files: vec![dir.path().join(".claude.json")],
            codex_config: Some(dir.path().join("nao-existe.toml")),
            omp_config: Some(dir.path().join(".omp/agent/mcp.json")),
            projects: vec![project_path.clone()],
        };
        let found = discover(&sources);
        let names: Vec<_> = found.iter().map(|c| (c.origin.as_str(), c.source_name.as_str())).collect();
        assert_eq!(names, [("claude", "docs"), (format!("claude:{project_path}").as_str(), "proj"), ("omp", "omp-srv")]);
    }

    #[test]
    fn servidor_do_projeto_com_caminho_relativo_leva_a_pasta_dele() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("tools")).unwrap();
        std::fs::write(dir.path().join("tools/mcp.js"), "").unwrap();
        let project = dir.path().display().to_string();
        let servers = json!({ "mcpServers": {
            "daqui": { "command": "node", "args": ["./tools/mcp.js"] },
            "de-fora": { "command": "npx", "args": ["-y", "pacote"] },
        } });
        std::fs::write(dir.path().join(".mcp.json"), servers.to_string()).unwrap();
        let found = discover(&Sources { projects: vec![project.clone()], ..Default::default() });
        let cwd = |name: &str| match &found.iter().find(|c| c.source_name == name).unwrap().connection.transport {
            ConnectionTransport::Stdio { cwd, .. } => cwd.clone(),
            ConnectionTransport::Http { .. } => panic!(),
        };
        assert_eq!((cwd("daqui"), cwd("de-fora")), (Some(project), None));
    }

    #[test]
    fn variavel_no_endereco_vira_aviso() {
        let servers = json!({ "s": { "type": "http", "url": "https://s.com/${ORG}/mcp" }, "ok": { "command": "srv", "args": ["{x}"] } });
        let found = from_mcp_servers("claude", &servers);
        let warned = |name: &str| found.iter().find(|c| c.source_name == name).unwrap().warnings.iter().any(|w| w.contains("${ORG}"));
        assert!(warned("s") && !warned("ok"));
    }

    #[test]
    fn nomes_de_conexao() {
        assert_eq!(connection_name("GitHub Server"), "github-server");
        assert_eq!(connection_name("a__b"), "a_b");
        assert_eq!(connection_name("--x"), "x");
        assert_eq!(connection_name("skill"), "skill-mcp");
        assert_eq!(connection_name("!!!"), "mcp");
    }
}
