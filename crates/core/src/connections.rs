//! Conexões: os servidores MCP do usuário, guardados uma vez no daemon e entregues pelo MCP dele às
//! tarefas e às sessões do terminal (decisão 0013).
//!
//! Regras:
//!
//! - **Uma conexão é HTTP ou stdio** ([`ConnectionTransport`]). HTTP segue a regra de URL de
//!   [`crate::model::mcp_server_url`]; stdio é um argv (sem shell) e variáveis **sem segredo**.
//! - **A credencial é uma referência, nunca o valor** ([`Credential`]): uma variável de ambiente do daemon,
//!   um comando que o daemon roda na hora de usar ou o nome de um segredo do cofre (o valor fica no chaveiro do
//!   sistema). O destino é o `Authorization: Bearer`, outro
//!   cabeçalho (HTTP) ou uma variável do processo (stdio). O core só valida; quem resolve é o daemon.
//! - **O nome é o prefixo das ferramentas** (`<nome>__<ferramenta>`): [`valid_name`], fora de
//!   [`RESERVED`]. Único, sem diferenciar maiúsculas (o nome já é minúsculo).
//! - **Camadas:** uma conexão vale em toda tarefa ([`Connection::everywhere`]), nas sessões do terminal
//!   ([`Connection::terminal`]) e onde um projeto, um preset ou a própria tarefa a citar pelo nome. O envio
//!   resolve a lista ([`resolve`]) e a tarefa guarda só os nomes (decisão 0006); a definição vem do
//!   registro na hora da chamada.
//! - **Desligada** ([`Connection::enabled`] falso) não chega a ninguém. O que vem de arquivo (bundle)
//!   entra desligado, porque liga um comando que o usuário ainda não viu.
//! - [`from_legacy`] converte os servidores MCP que os presets guardavam antes das conexões.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{McpServerRef, mcp_server_url, valid_env_name};

/// Nomes que não podem virar conexão: o servidor do daemon nas CLIs, as fontes embutidas e as
/// ferramentas das skills.
pub const RESERVED: &[&str] = &[
    "agent_vision",
    "agent-vision",
    "av",
    "code_index",
    "code-index",
    "orchestration",
    "skill",
    "skills",
    "memory",
];

/// Quantas conexões o daemon guarda.
pub const MAX_CONNECTIONS: usize = 64;
/// Itens do argv de um servidor stdio ou de um comando de credencial.
pub const MAX_ARGS: usize = 64;
/// Caracteres de cada item do argv e de cada valor de variável.
pub const MAX_ARG_CHARS: usize = 4_096;
/// Variáveis de ambiente de um servidor stdio.
pub const MAX_ENV: usize = 32;
/// Ferramentas citadas em `tools` ou `read_tools`.
pub const MAX_TOOL_NAMES: usize = 128;
/// Caracteres da descrição.
pub const MAX_DESCRIPTION: usize = 300;

/// Como o daemon fala com o servidor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum ConnectionTransport {
    /// Streamable HTTP.
    Http { url: String },
    /// Processo local que fala MCP pela entrada e saída padrão; roda como o usuário.
    Stdio {
        /// Programa e argumentos, sem shell. O programa pode vir pelo `PATH` do daemon.
        command: Vec<String>,
        /// Variáveis sem segredo; o segredo vai pela [`Credential`].
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        env: BTreeMap<String, String>,
        /// Pasta de trabalho (absoluta, ou começando por `~`). Vazio: o `HOME`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
    },
}

/// De onde vem o segredo.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "from", rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum CredentialSource {
    /// Variável de ambiente do daemon, lida a cada uso.
    Env { var: String },
    /// Comando (argv, sem shell) que imprime o segredo; o daemon o roda e guarda o valor por pouco tempo.
    Command { command: Vec<String> },
    /// Nome de um segredo do cofre (o valor fica no chaveiro do sistema, nunca no banco); ver [`valid_vault_name`].
    Vault { name: String },
}

/// Para onde vai o segredo.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "to", rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum CredentialTarget {
    /// `Authorization: Bearer <segredo>` (HTTP).
    Bearer,
    /// Um cabeçalho com o segredo puro (HTTP), como `X-Api-Key`.
    Header { name: String },
    /// Uma variável de ambiente do processo (stdio).
    Env { var: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Credential {
    pub source: CredentialSource,
    pub target: CredentialTarget,
}

/// Um servidor MCP do usuário.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Connection {
    /// Prefixo das ferramentas e chave da conexão.
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub transport: ConnectionTransport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<Credential>,
    /// Só estas ferramentas (nomes do servidor, sem prefixo). Vazio: todas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// As ferramentas que só leem. `None`: vale a marcação do servidor (`annotations.readOnlyHint`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_tools: Option<Vec<String>>,
    /// Vale em toda tarefa.
    #[serde(default)]
    pub everywhere: bool,
    /// Vale nas sessões do terminal (`av mcp`).
    #[serde(default)]
    pub terminal: bool,
    #[serde(default = "enabled_default")]
    pub enabled: bool,
    /// Aviso para o usuário: credencial que não veio na importação, conexão que veio de um arquivo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Veio da loja: `<pacote>/<item>`. Acompanha a conexão quando ela muda de nome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Por que a loja tirou este servidor do ar. Enquanto ele for o da loja, não liga.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn enabled_default() -> bool {
    true
}

/// O que o usuário edita numa conexão; o daemon cuida das datas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ConnectionInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub transport: ConnectionTransport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<Credential>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_tools: Option<Vec<String>>,
    #[serde(default)]
    pub everywhere: bool,
    #[serde(default)]
    pub terminal: bool,
    #[serde(default = "enabled_default")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Connection {
    pub fn input(&self) -> ConnectionInput {
        ConnectionInput {
            name: self.name.clone(),
            description: self.description.clone(),
            transport: self.transport.clone(),
            credential: self.credential.clone(),
            tools: self.tools.clone(),
            read_tools: self.read_tools.clone(),
            everywhere: self.everywhere,
            terminal: self.terminal,
            enabled: self.enabled,
            note: self.note.clone(),
        }
    }

    /// Se a ferramenta `tool` (nome do servidor) passa na lista da conexão.
    pub fn offers(&self, tool: &str) -> bool {
        self.tools.is_empty() || self.tools.iter().any(|t| t == tool)
    }

    /// Se a ferramenta só lê: pela lista da conexão ou, sem ela, pela marcação do servidor.
    pub fn reads_only(&self, tool: &str, read_only_hint: bool) -> bool {
        match &self.read_tools {
            Some(list) => list.iter().any(|t| t == tool),
            None => read_only_hint,
        }
    }
}

/// `^[a-z0-9][a-z0-9_-]{0,31}$`, sem `__` (o separador entre conexão e ferramenta).
pub fn valid_name(name: &str) -> bool {
    crate::model::valid_mcp_server_name(name) && name.as_bytes()[0].is_ascii_alphanumeric()
}

/// Nome de ferramenta citado numa lista: `[A-Za-z0-9_.-]{1,64}`.
pub(crate) fn valid_tool(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}

/// Nome de cabeçalho HTTP: `[A-Za-z0-9-]{1,64}`, sem os que o cliente MCP controla.
fn valid_header(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !["host", "content-type", "content-length", "accept", "mcp-session-id", "mcp-protocol-version"].contains(&lower.as_str())
}

/// Valida e normaliza a referência de uma credencial (o nome da variável ou o argv do comando).
pub fn validate_credential_source(source: &CredentialSource) -> Result<CredentialSource, String> {
    Ok(match source {
        CredentialSource::Env { var } => {
            let var = var.trim().to_owned();
            if !valid_env_name(&var) {
                return Err(format!("{var:?} não é nome de variável de ambiente (use A-Z, 0-9 e _, começando por letra)"));
            }
            CredentialSource::Env { var }
        }
        CredentialSource::Command { command } => {
            CredentialSource::Command { command: valid_argv(command, "comando da credencial")? }
        }
        CredentialSource::Vault { name } => {
            let name = name.trim().to_owned();
            if !valid_vault_name(&name) {
                return Err(format!("{name:?} não é nome de segredo do cofre (letras, números, _ e -, começando por letra; ou <fonte>/<app>/<nome>)"));
            }
            CredentialSource::Vault { name }
        }
    })
}

/// Nome de um segredo do cofre: `^[A-Za-z][A-Za-z0-9_-]{0,63}$`, ou escopado, `<fonte>/<app>/<nome>` (os três
/// pedaços nessa mesma regra).
pub fn valid_vault_name(name: &str) -> bool {
    let part = |s: &str| {
        let b = s.as_bytes();
        (1..=64).contains(&b.len()) && b[0].is_ascii_alphabetic() && b.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    };
    let mut parts = name.split('/');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(only), None, _, _) => part(only),
        (Some(source), Some(app), Some(secret), None) => part(source) && part(app) && part(secret),
        _ => false,
    }
}

fn valid_argv(argv: &[String], what: &str) -> Result<Vec<String>, String> {
    if argv.is_empty() || argv[0].trim().is_empty() {
        return Err(format!("{what}: falta o programa"));
    }
    if argv.len() > MAX_ARGS {
        return Err(format!("{what}: até {MAX_ARGS} argumentos"));
    }
    for arg in argv {
        if arg.chars().count() > MAX_ARG_CHARS || arg.contains('\0') {
            return Err(format!("{what}: argumento longo demais ou com caractere nulo"));
        }
    }
    let mut out = argv.to_vec();
    out[0] = out[0].trim().to_owned();
    Ok(out)
}

fn tool_list(list: &[String], what: &str) -> Result<Vec<String>, String> {
    if list.len() > MAX_TOOL_NAMES {
        return Err(format!("{what}: até {MAX_TOOL_NAMES} ferramentas"));
    }
    let mut out: Vec<String> = Vec::with_capacity(list.len());
    for tool in list {
        let tool = tool.trim();
        if !valid_tool(tool) {
            return Err(format!("{what}: {tool:?} não é nome de ferramenta"));
        }
        if !out.iter().any(|t| t == tool) {
            out.push(tool.to_owned());
        }
    }
    Ok(out)
}

/// Confere e normaliza o que o usuário mandou.
pub fn validate(mut input: ConnectionInput) -> Result<ConnectionInput, String> {
    input.name = input.name.trim().to_ascii_lowercase();
    if !valid_name(&input.name) {
        return Err(format!(
            "nome inválido: {:?} (de 1 a 32 letras minúsculas, números, - ou _, sem __, começando por letra ou número)",
            input.name
        ));
    }
    if RESERVED.contains(&input.name.as_str()) {
        return Err(format!("o nome {} é reservado", input.name));
    }
    input.description = input.description.trim().to_owned();
    if input.description.chars().count() > MAX_DESCRIPTION {
        return Err(format!("a descrição passa de {MAX_DESCRIPTION} caracteres"));
    }
    let http = matches!(input.transport, ConnectionTransport::Http { .. });
    input.transport = match input.transport {
        ConnectionTransport::Http { url } => ConnectionTransport::Http { url: mcp_server_url(&url)? },
        ConnectionTransport::Stdio { command, env, cwd } => {
            let command = valid_argv(&command, "comando do servidor")?;
            if env.len() > MAX_ENV {
                return Err(format!("até {MAX_ENV} variáveis de ambiente"));
            }
            for (key, value) in &env {
                if !valid_env_name(key) {
                    return Err(format!("{key:?} não é nome de variável de ambiente (use A-Z, 0-9 e _, começando por letra)"));
                }
                if value.chars().count() > MAX_ARG_CHARS || value.contains('\0') {
                    return Err(format!("valor longo demais na variável {key}"));
                }
            }
            let cwd = cwd.map(|c| c.trim().to_owned()).filter(|c| !c.is_empty());
            if let Some(dir) = &cwd
                && !(crate::paths::is_absolute(dir) || dir == "~" || crate::paths::strip_tilde(dir).is_some())
            {
                return Err("a pasta do servidor precisa ser absoluta (ou começar por ~)".into());
            }
            ConnectionTransport::Stdio { command, env, cwd }
        }
    };
    if let Some(credential) = &mut input.credential {
        credential.source = validate_credential_source(&credential.source)?;
        credential.target = match (&credential.target, http) {
            (CredentialTarget::Bearer, true) => CredentialTarget::Bearer,
            (CredentialTarget::Header { name }, true) => {
                let name = name.trim().to_owned();
                if !valid_header(&name) {
                    return Err(format!("{name:?} não é um cabeçalho aceito"));
                }
                CredentialTarget::Header { name }
            }
            (CredentialTarget::Env { var }, false) => {
                let var = var.trim().to_owned();
                if !valid_env_name(&var) {
                    return Err(format!("{var:?} não é nome de variável de ambiente (use A-Z, 0-9 e _, começando por letra)"));
                }
                CredentialTarget::Env { var }
            }
            (_, true) => return Err("num servidor HTTP, a credencial vai num cabeçalho".into()),
            (_, false) => return Err("num servidor stdio, a credencial vai numa variável de ambiente".into()),
        };
    }
    input.tools = tool_list(&input.tools, "ferramentas da conexão")?;
    input.read_tools = input.read_tools.as_deref().map(|list| tool_list(list, "ferramentas de leitura")).transpose()?;
    input.note = input.note.map(|n| n.trim().chars().take(MAX_DESCRIPTION).collect::<String>()).filter(|n| !n.is_empty());
    Ok(input)
}

/// Confere uma lista de nomes de conexão ou skill citada por um projeto, preset ou tarefa: nomes
/// válidos, sem repetir.
pub fn validate_names(names: &[String], what: &str) -> Result<Vec<String>, String> {
    let rules = NameList { max: MAX_CONNECTIONS, too_many: "nomes", invalid: "nome inválido", valid: valid_name };
    rules.check(names, what, |name| name.trim().to_ascii_lowercase())
}

/// Regras de uma lista de nomes citada por um projeto, preset ou tarefa (conexões aqui, skills em
/// [`crate::skills::validate_names`]): até `max` nomes, cada um aceito por `valid`, sem repetir.
/// `too_many` e `invalid` completam as mensagens de erro.
pub(crate) struct NameList {
    pub max: usize,
    pub too_many: &'static str,
    pub invalid: &'static str,
    pub valid: fn(&str) -> bool,
}

impl NameList {
    /// Os nomes, depois de `normalize`, na ordem e sem repetir; o primeiro inválido é o erro.
    pub fn check(&self, names: &[String], what: &str, normalize: impl Fn(&str) -> String) -> Result<Vec<String>, String> {
        if names.len() > self.max {
            return Err(format!("{what}: até {} {}", self.max, self.too_many));
        }
        let mut out: Vec<String> = Vec::with_capacity(names.len());
        for name in names {
            let name = normalize(name);
            if !(self.valid)(&name) {
                return Err(format!("{what}: {} {name:?}", self.invalid));
            }
            if !out.contains(&name) {
                out.push(name);
            }
        }
        Ok(out)
    }
}

/// A lista de uma tarefa: as que valem em toda tarefa, as do projeto e as do preset, nessa ordem e sem
/// repetir. `everywhere` já vem filtrada (ligadas e marcadas).
pub fn resolve<'a>(everywhere: impl IntoIterator<Item = &'a str>, project: &[String], preset: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in everywhere.into_iter().map(str::to_owned).chain(project.iter().cloned()).chain(preset.iter().cloned()) {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Nota da conexão criada a partir de um arquivo importado, que fica desligada.
pub const IMPORTED_NOTE: &str = "Veio de um arquivo importado: revise o comando e a credencial antes de ligar.";

/// A conexão equivalente a um servidor MCP de preset (antes das conexões). O nome antigo podia começar
/// por `_` ou `-` e não tinha nomes reservados: vira um nome que [`validate`] aceita ([`legacy_name`]).
pub fn from_legacy(server: &McpServerRef) -> ConnectionInput {
    ConnectionInput {
        name: legacy_name(&server.name),
        description: String::new(),
        transport: ConnectionTransport::Http { url: server.url.clone() },
        credential: server.token_env.clone().map(|var| Credential {
            source: CredentialSource::Env { var },
            target: CredentialTarget::Bearer,
        }),
        tools: Vec::new(),
        read_tools: None,
        everywhere: false,
        terminal: false,
        enabled: true,
        note: None,
    }
}

/// Um nome de conexão válido e fora de [`RESERVED`] a partir do nome de um servidor de preset antigo:
/// minúsculo, só com os caracteres aceitos, começando por letra ou número, e `-mcp` no fim se for reservado.
pub fn legacy_name(name: &str) -> String {
    let mut out: String = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
        .collect::<String>()
        .trim_start_matches(['_', '-'])
        .chars()
        .take(28)
        .collect();
    while out.contains("__") {
        out = out.replace("__", "_");
    }
    if out.is_empty() {
        out = "mcp".into();
    }
    if RESERVED.contains(&out.as_str()) {
        out.push_str("-mcp");
    }
    out
}

/// Se dois cadastros falam com o mesmo servidor do mesmo jeito (para não duplicar ao importar).
pub fn same_server(a: &ConnectionInput, b: &ConnectionInput) -> bool {
    a.transport == b.transport && a.credential == b.credential
}

/// Uma chamada de ferramenta, para a tabela de uso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCallRecord {
    /// `task`, `terminal` ou `workflow`.
    pub origin: String,
    pub task_id: Option<uuid::Uuid>,
    /// A fonte (`mcp:<conexão>`, `skills`, `plugin:<id>`, `code_index`...).
    pub source: String,
    /// O nome original da ferramenta, sem prefixo.
    pub tool: String,
    /// Só a chamada, sem a espera pelo catálogo.
    pub ms: u64,
    /// Quanto a montagem do catálogo segurou a chamada.
    pub catalog_ms: u64,
    pub outcome: ToolOutcome,
    /// O tamanho do resultado em JSON; `None` se não chegou nenhum.
    pub bytes: Option<u64>,
    /// A própria ferramenta cortou a resposta para caber.
    pub cut: bool,
}

/// Como uma chamada de ferramenta acabou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ToolOutcome {
    Ok,
    /// A ferramenta rodou e respondeu com erro.
    ToolError,
    /// O daemon não deixou: sem permissão, fonte desligada, argumentos fora do formato.
    Refused,
    /// Não está no catálogo de quem chamou.
    Unknown,
    Login,
    Timeout,
    /// Quem chamou desistiu antes da resposta.
    Canceled,
    /// Não deu para falar com a fonte, ou ela caiu no meio.
    Transport,
    /// O resultado passou do teto e não foi entregue.
    TooLarge,
}

impl ToolOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::ToolError => "tool_error",
            Self::Refused => "refused",
            Self::Unknown => "unknown",
            Self::Login => "login",
            Self::Timeout => "timeout",
            Self::Canceled => "canceled",
            Self::Transport => "transport",
            Self::TooLarge => "too_large",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        serde_json::from_value(text.into()).ok()
    }
}

/// Ferramentas que esperam de propósito (o fim de uma tarefa, a resposta do usuário): o tempo delas não é lentidão.
pub fn waits_on_purpose(source: &str, tool: &str) -> bool {
    matches!((source, tool), ("orchestration", "wait") | ("assistant", "task_wait") | ("questions", "question_wait"))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolOutcomeCount {
    pub outcome: ToolOutcome,
    pub calls: u64,
}

/// Uso de uma ferramenta num período.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ConnectionToolUsage {
    pub source: String,
    pub tool: String,
    pub calls: u64,
    pub errors: u64,
    /// As que não deram certo, por causa, da mais comum para a menos.
    pub failures: Vec<ToolOutcomeCount>,
    pub avg_ms: u64,
    pub max_ms: u64,
    /// Espera de propósito: `avg_ms` e `max_ms` não são lentidão.
    pub waits: bool,
    /// Quanto o catálogo segurou cada chamada, em média.
    pub avg_catalog_ms: u64,
    /// O tamanho do resultado em JSON; `null` sem nenhuma chamada medida.
    pub avg_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
    /// Quantas a própria ferramenta cortou para caber.
    pub cut_calls: u64,
    pub last_at: DateTime<Utc>,
    /// Quantas vieram das sessões do terminal.
    pub terminal_calls: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nome_de_servidor_antigo_vira_nome_de_conexao_valido() {
        for (old, new) in [
            ("github", "github"),
            ("memory", "memory-mcp"),
            ("skills", "skills-mcp"),
            ("_interno", "interno"),
            ("-x", "x"),
            ("__", "mcp"),
            ("a__b", "a_b"),
            ("Docs", "docs"),
        ] {
            let name = legacy_name(old);
            assert_eq!(name, new, "{old}");
            let server = McpServerRef { name: old.into(), url: "https://exemplo.com/mcp".into(), token_env: None };
            assert!(validate(from_legacy(&server)).is_ok(), "{old} vira {name}, que precisa valer");
        }
    }

    fn http(name: &str, url: &str) -> ConnectionInput {
        ConnectionInput {
            name: name.into(),
            description: String::new(),
            transport: ConnectionTransport::Http { url: url.into() },
            credential: None,
            tools: Vec::new(),
            read_tools: None,
            everywhere: false,
            terminal: false,
            enabled: true,
            note: None,
        }
    }

    fn stdio(name: &str, command: &[&str]) -> ConnectionInput {
        ConnectionInput {
            transport: ConnectionTransport::Stdio {
                command: command.iter().map(|s| s.to_string()).collect(),
                env: BTreeMap::new(),
                cwd: None,
            },
            ..http(name, "https://x")
        }
    }

    #[test]
    fn valida_nome_url_e_credencial() {
        let ok = validate(ConnectionInput { name: " Jira ".into(), ..http("x", "https://jira.exemplo.com/mcp/") }).unwrap();
        assert_eq!(ok.name, "jira");
        assert_eq!(ok.transport, ConnectionTransport::Http { url: "https://jira.exemplo.com/mcp".into() });
        for name in ["", "a__b", "-a", "agent_vision", "skill", &"x".repeat(33), "a b"] {
            assert!(validate(http(name, "https://x.com")).is_err(), "{name}");
        }
        assert!(validate(http("a", "http://exemplo.com")).is_err(), "http fora do loopback");
        assert!(validate(http("a", "http://127.0.0.1:9000/mcp")).is_ok());

        let bearer = |source| Credential { source, target: CredentialTarget::Bearer };
        let with = |credential| ConnectionInput { credential: Some(credential), ..http("a", "https://x.com") };
        assert!(validate(with(bearer(CredentialSource::Env { var: "JIRA_TOKEN".into() }))).is_ok());
        assert!(validate(with(bearer(CredentialSource::Env { var: "jira".into() }))).is_err());
        assert!(validate(with(bearer(CredentialSource::Command { command: vec![] }))).is_err());
        assert!(validate(with(bearer(CredentialSource::Command { command: vec!["pass".into(), "show".into(), "x".into()] }))).is_ok());
        let header = |name: &str| Credential {
            source: CredentialSource::Env { var: "K".into() },
            target: CredentialTarget::Header { name: name.into() },
        };
        assert!(validate(with(header("X-Api-Key"))).is_ok());
        assert!(validate(with(header("Host"))).is_err());
        assert!(validate(with(header("a b"))).is_err());
        // Variável como destino só vale em stdio, e cabeçalho só em HTTP.
        let env_target = Credential { source: CredentialSource::Env { var: "K".into() }, target: CredentialTarget::Env { var: "API_KEY".into() } };
        assert!(validate(with(env_target.clone())).is_err());
        assert!(validate(ConnectionInput { credential: Some(env_target), ..stdio("s", &["npx", "x"]) }).is_ok());
        assert!(validate(ConnectionInput { credential: Some(header("X-Key")), ..stdio("s", &["npx"]) }).is_err());
    }

    #[test]
    fn nome_do_cofre_simples_ou_escopado() {
        for ok in ["a", "Jira_token", "api-key", &"x".repeat(64), "loja/dify/api_key", "A/b-c/D1"] {
            assert!(valid_vault_name(ok), "{ok}");
        }
        for bad in ["", "1a", "_a", "-a", "a b", "a.b", &"x".repeat(65), "a/b", "a/b/c/d", "a//c", "/a/b/c", "a/b/", "a/1b/c", "a/b/c d", "ação"] {
            assert!(!valid_vault_name(bad), "{bad}");
        }
    }

    #[test]
    fn credencial_do_cofre_serializa_e_valida() {
        let source = CredentialSource::Vault { name: "loja/dify/api_key".into() };
        let json = serde_json::to_value(&source).unwrap();
        assert_eq!(json, serde_json::json!({ "from": "vault", "name": "loja/dify/api_key" }));
        assert_eq!(serde_json::from_value::<CredentialSource>(json).unwrap(), source);
        // O nome vem aparado; um inválido é recusado antes de chegar ao daemon.
        assert_eq!(validate_credential_source(&CredentialSource::Vault { name: " jira ".into() }).unwrap(), CredentialSource::Vault { name: "jira".into() });
        assert!(validate_credential_source(&CredentialSource::Vault { name: "1jira".into() }).is_err());
        let bearer = Credential { source, target: CredentialTarget::Bearer };
        assert!(validate(ConnectionInput { credential: Some(bearer), ..http("a", "https://x.com") }).is_ok());
    }

    #[test]
    fn valida_stdio() {
        assert!(validate(stdio("s", &[])).is_err());
        assert!(validate(stdio("s", &[" "])).is_err());
        let ok = validate(stdio("s", &[" npx ", "-y", "pacote"])).unwrap();
        let ConnectionTransport::Stdio { command, .. } = ok.transport else { panic!() };
        assert_eq!(command, ["npx", "-y", "pacote"]);
        let with_env = |key: &str, cwd: Option<&str>| ConnectionInput {
            transport: ConnectionTransport::Stdio {
                command: vec!["x".into()],
                env: [(key.to_owned(), "v".to_owned())].into(),
                cwd: cwd.map(str::to_owned),
            },
            ..http("s", "https://x")
        };
        assert!(validate(with_env("DEBUG", Some("~/x"))).is_ok());
        assert!(validate(with_env("debug", None)).is_err());
        assert!(validate(with_env("DEBUG", Some("relativo"))).is_err());
    }

    #[test]
    fn listas_de_ferramentas_e_leitura() {
        let input = ConnectionInput {
            tools: vec!["buscar".into(), " buscar ".into(), "criar".into()],
            read_tools: Some(vec!["buscar".into()]),
            ..http("a", "https://x.com")
        };
        let ok = validate(input).unwrap();
        assert_eq!(ok.tools, ["buscar", "criar"]);
        let now = Utc::now();
        let connection = Connection {
            name: ok.name,
            description: ok.description,
            transport: ok.transport,
            credential: None,
            tools: ok.tools,
            read_tools: ok.read_tools,
            everywhere: false,
            terminal: false,
            enabled: true,
            note: None,
            package: None,
            blocked: None,
            created_at: now,
            updated_at: now,
        };
        assert!(connection.offers("criar") && !connection.offers("apagar"));
        assert!(connection.reads_only("buscar", false));
        assert!(!connection.reads_only("criar", true), "a lista da conexão ganha da marcação do servidor");
        let by_hint = Connection { read_tools: None, ..connection };
        assert!(by_hint.reads_only("criar", true) && !by_hint.reads_only("criar", false));
        assert!(validate(ConnectionInput { tools: vec!["com espaço".into()], ..http("a", "https://x.com") }).is_err());
    }

    #[test]
    fn resolve_junta_as_camadas_sem_repetir() {
        let got = resolve(["docs", "jira"], &["jira".into(), "sentry".into()], &["docs".into(), "linear".into()]);
        assert_eq!(got, ["docs", "jira", "sentry", "linear"]);
        assert_eq!(validate_names(&[" Jira".into(), "jira".into()], "preset").unwrap(), ["jira"]);
        assert!(validate_names(&["a__b".into()], "preset").is_err());
    }

    #[test]
    fn converte_servidor_antigo() {
        let legacy = McpServerRef { name: "docs".into(), url: "https://d.com/mcp".into(), token_env: Some("DOCS".into()) };
        let input = from_legacy(&legacy);
        assert_eq!(input.transport, ConnectionTransport::Http { url: "https://d.com/mcp".into() });
        assert_eq!(
            input.credential,
            Some(Credential { source: CredentialSource::Env { var: "DOCS".into() }, target: CredentialTarget::Bearer })
        );
        assert!(validate(input).is_ok());
    }
}
