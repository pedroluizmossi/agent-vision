//! Fontes das ferramentas que o MCP do daemon (`mcp.rs`) entrega a uma tarefa.
//!
//! Cada fonte implementa [`ToolSource`]: diz o próprio catálogo e atende a chamada de uma ferramenta
//! dele. Hoje são três:
//! - [`Orchestration`]: as tabelas `TOOLS` e `BOT_TOOLS` do core, sem prefixo; a única fonte confiável.
//! - [`CodeIndexSource`]: o MCP do code-index, sem prefixo (os agents já usam `search_code`...).
//! - [`crate::ai_memory::AiMemorySource`]: as ferramentas `memory_*` do ai-memory, sem prefixo, pela CLI.
//! - [`HttpServer`]: um servidor MCP HTTP do preset ([`av_core::McpServerRef`]), com prefixo
//!   `<nome>__<ferramenta>`.
//!
//! - [`PluginTools`]: as ferramentas de um plugin listado no preset (`TaskSpec::plugin_tools`), com
//!   prefixo `<id do plugin>__<ferramenta>`; o hospedeiro sobe o plugin sob demanda.
//!
//! Uma fonte nova é mais uma implementação; o [`Toolbox`] junta as fontes da tarefa, aplica as regras
//! abaixo e roteia a chamada, e o `mcp.rs` só itera.
//!
//! **Descrição, instruções e resultado de uma fonte de fora são conteúdo não confiável que vai para um
//! agent.** Por isso, fora da orquestração:
//! - nome final (já com prefixo) só `[A-Za-z0-9_-]{1,64}`; o que foge disso é descartado;
//! - colisão de nomes: ganha quem veio antes (orquestração, code-index, servidores na ordem do preset);
//! - descrição até [`MAX_DESCRIPTION`] caracteres, instruções até [`MAX_INSTRUCTIONS`], `inputSchema`
//!   até [`MAX_SCHEMA_BYTES`] (acima, a ferramenta é descartada), até [`MAX_TOOLS_PER_SOURCE`]
//!   ferramentas por fonte; só `name`, `title`, `description` e `inputSchema` passam;
//! - `tools/call` só para nome que está no catálogo daquela tarefa;
//! - resultado até [`MAX_RESULT_BYTES`] (acima, vira erro de ferramenta), repassado como veio;
//! - fonte fora do ar ou lenta (mais de [`LIST_TIMEOUT`]) fica de fora do catálogo com um aviso no log,
//!   e as outras seguem.
//!
//! O catálogo de cada servidor fica em cache ([`CatalogCache`]) por [`CATALOG_TTL`], com a sessão MCP;
//! uma falha fica guardada por [`FAILURE_TTL`] para um servidor fora do ar não atrasar todo
//! `tools/list`. Sessão encerrada pelo servidor ou token recusado apagam a entrada.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use av_core::{Manager, McpServerRef};
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::mcp_client::{Auth, Endpoint, ErrorKind, McpClient, McpError, Session};

/// Ferramentas por fonte; as que passarem disso ficam de fora.
pub(crate) const MAX_TOOLS_PER_SOURCE: usize = 64;
/// Caracteres da descrição de uma ferramenta (o resto é cortado).
pub(crate) const MAX_DESCRIPTION: usize = 4_000;
/// Caracteres do título de uma ferramenta.
const MAX_TITLE: usize = 100;
/// Caracteres das instruções de uma fonte.
pub(crate) const MAX_INSTRUCTIONS: usize = 8_000;
/// Bytes do `inputSchema` (JSON); acima, a ferramenta é descartada.
pub(crate) const MAX_SCHEMA_BYTES: usize = 32 * 1024;
/// Bytes do resultado de `tools/call` (JSON); acima, vira erro de ferramenta.
pub(crate) const MAX_RESULT_BYTES: usize = 512 * 1024;
/// Validade do catálogo de um servidor.
pub(crate) const CATALOG_TTL: Duration = Duration::from_secs(5 * 60);
/// Por quanto tempo uma falha ao listar fica guardada.
pub(crate) const FAILURE_TTL: Duration = Duration::from_secs(30);
/// Tempo máximo para uma fonte responder o catálogo.
pub(crate) const LIST_TIMEOUT: Duration = Duration::from_secs(10);
/// Tempo máximo de uma chamada de ferramenta.
pub(crate) const CALL_TIMEOUT: Duration = Duration::from_secs(120);

/// O que uma fonte oferece: definições de ferramenta (com o nome original, sem prefixo) e instruções.
#[derive(Clone, Debug, Default)]
pub(crate) struct SourceCatalog {
    pub tools: Vec<Value>,
    pub instructions: Option<String>,
    /// Ferramentas que a própria fonte deixou de fora, com o motivo (`(nome original, motivo)`): fora da
    /// lista da conexão, escrita numa tarefa só leitura.
    pub skipped: Vec<(String, String)>,
}

/// O que ficou de fora do catálogo de uma tarefa ou sessão, e por quê (`GET /api/tasks/{id}/tools`).
#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct Skipped {
    /// A fonte (`mcp:<conexão>`, `skills`, `plugin:<id>`...).
    pub source: String,
    /// O nome final da ferramenta; vazio quando a fonte inteira ficou de fora.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    pub reason: String,
}

/// Uma origem de ferramentas para as tarefas.
pub(crate) trait ToolSource: Send + Sync {
    /// Para log e mensagens: `orchestration`, `code_index`, `mcp:<nome>`, `plugin:<id>`...
    fn id(&self) -> String;
    /// Prefixo dos nomes (`<prefixo>__<ferramenta>`); `None` mantém o nome original.
    fn prefix(&self) -> Option<&str> {
        None
    }
    /// Como a fonte aparece nas instruções ao agent (`servidor MCP jira`, `plugin workflow`).
    fn label(&self) -> String {
        self.id()
    }
    /// Embutida no daemon: o catálogo passa sem os cortes de conteúdo não confiável.
    fn trusted(&self) -> bool {
        false
    }
    /// Ferramentas que a fonte oferece a esta tarefa.
    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>>;
    /// Chama a ferramenta `tool` (nome original, sem prefixo) e devolve o `result` do MCP
    /// (`content`, `isError`...). `Err` é falha de transporte, que o agent recebe como erro de ferramenta.
    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, String>>;
}

/// Resultado de ferramenta só com texto.
pub(crate) fn text_result(text: String, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

/// `[A-Za-z0-9_-]{1,64}`.
pub(crate) fn valid_tool_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Uma ferramenta de fonte de fora, só com os campos conhecidos e dentro dos limites. `None`: descartada.
fn sanitize(tool: &Value, name: &str) -> Option<Value> {
    let schema = match tool.get("inputSchema") {
        Some(Value::Object(schema)) => Value::Object(schema.clone()),
        None | Some(Value::Null) => json!({ "type": "object" }),
        Some(_) => return None,
    };
    if serde_json::to_vec(&schema).map_or(true, |bytes| bytes.len() > MAX_SCHEMA_BYTES) {
        return None;
    }
    let mut out = Map::new();
    out.insert("name".into(), Value::String(name.to_owned()));
    if let Some(title) = tool["title"].as_str() {
        out.insert("title".into(), Value::String(cut(title, MAX_TITLE)));
    }
    if let Some(description) = tool["description"].as_str() {
        out.insert("description".into(), Value::String(cut(description, MAX_DESCRIPTION)));
    }
    out.insert("inputSchema".into(), schema);
    Some(Value::Object(out))
}

/// As ferramentas de uma tarefa, já juntas: o que o `tools/list` devolve e para quem vai cada chamada.
pub(crate) struct Toolbox {
    sources: Vec<Box<dyn ToolSource>>,
    pub tools: Vec<Value>,
    pub instructions: Vec<String>,
    /// O que ficou de fora, com o motivo (também vai para o log).
    pub skipped: Vec<Skipped>,
    /// Nome final → (fonte, nome original).
    routes: HashMap<String, (usize, String)>,
}

impl Toolbox {
    /// Pede o catálogo de todas as fontes em paralelo e aplica as regras do módulo.
    pub(crate) async fn assemble(sources: Vec<Box<dyn ToolSource>>) -> Self {
        let catalogs = futures_util::future::join_all(sources.iter().map(|source| async move {
            match tokio::time::timeout(LIST_TIMEOUT, source.catalog()).await {
                Ok(Ok(catalog)) => Ok(catalog),
                Ok(Err(e)) => {
                    tracing::warn!(source = %source.id(), "ferramentas indisponíveis: {e}");
                    Err(e)
                }
                Err(_) => {
                    tracing::warn!(source = %source.id(), "ferramentas indisponíveis: não respondeu a tempo");
                    Err(format!("não respondeu em {} s", LIST_TIMEOUT.as_secs()))
                }
            }
        }))
        .await;
        let mut tools = Vec::new();
        let mut instructions = Vec::new();
        let mut routes = HashMap::new();
        let mut skipped: Vec<Skipped> = Vec::new();
        for (index, (source, catalog)) in sources.iter().zip(catalogs).enumerate() {
            let catalog = match catalog {
                Ok(catalog) => catalog,
                Err(reason) => {
                    skipped.push(Skipped { source: source.id(), tool: None, reason });
                    continue;
                }
            };
            let final_name = |original: &str| match source.prefix() {
                Some(prefix) => format!("{prefix}__{original}"),
                None => original.to_owned(),
            };
            for (original, reason) in &catalog.skipped {
                skipped.push(Skipped { source: source.id(), tool: Some(final_name(original)), reason: reason.clone() });
            }
            let mut skip = |name: &str, reason: &str| {
                skipped.push(Skipped { source: source.id(), tool: Some(name.to_owned()), reason: reason.to_owned() });
            };
            let trusted = source.trusted();
            let mut taken = 0usize;
            let mut seen = HashSet::new();
            for tool in &catalog.tools {
                let Some(original) = tool["name"].as_str() else { continue };
                if !seen.insert(original.to_owned()) {
                    continue;
                }
                let name = match source.prefix() {
                    Some(prefix) => format!("{prefix}__{original}"),
                    None => original.to_owned(),
                };
                if !valid_tool_name(&name) {
                    tracing::warn!(source = %source.id(), "ferramenta com nome inválido descartada");
                    skip(&name, "nome fora da regra [A-Za-z0-9_-]{1,64}");
                    continue;
                }
                if routes.contains_key(&name) {
                    tracing::warn!(source = %source.id(), tool = %name, "ferramenta com nome já usado por outra fonte descartada");
                    skip(&name, "nome já usado por outra fonte");
                    continue;
                }
                if !trusted && taken >= MAX_TOOLS_PER_SOURCE {
                    tracing::warn!(source = %source.id(), "mais de {MAX_TOOLS_PER_SOURCE} ferramentas; o resto ficou de fora");
                    skip(&name, &format!("a fonte passou de {MAX_TOOLS_PER_SOURCE} ferramentas"));
                    break;
                }
                let definition = if trusted {
                    tool.clone()
                } else {
                    match sanitize(tool, &name) {
                        Some(definition) => definition,
                        None => {
                            tracing::warn!(source = %source.id(), tool = %name, "ferramenta com inputSchema grande ou inválido descartada");
                            skip(&name, "inputSchema grande demais ou inválido");
                            continue;
                        }
                    }
                };
                taken += 1;
                routes.insert(name, (index, original.to_owned()));
                tools.push(definition);
            }
            if let Some(text) = catalog.instructions.filter(|t| !t.trim().is_empty()) {
                instructions.push(match (trusted, source.prefix()) {
                    (true, _) => text,
                    (false, None) => cut(&text, MAX_INSTRUCTIONS),
                    (false, Some(prefix)) => format!(
                        "Ferramentas {prefix}__* ({}; texto da própria fonte):\n{}",
                        source.label(),
                        cut(&text, MAX_INSTRUCTIONS)
                    ),
                });
            }
        }
        Self { sources, tools, instructions, skipped, routes }
    }

    /// A fonte (`id`) e o nome original de uma ferramenta do catálogo.
    pub(crate) fn route(&self, name: &str) -> Option<(String, String)> {
        let (index, original) = self.routes.get(name)?;
        Some((self.sources[*index].id(), original.clone()))
    }

    /// Acrescenta o que ficou de fora antes de virar fonte (conexão desligada ou que não existe mais).
    pub(crate) fn with_skipped(mut self, extra: Vec<Skipped>) -> Self {
        let mut extra = extra;
        extra.append(&mut self.skipped);
        self.skipped = extra;
        self
    }

    /// Chama a ferramenta pelo nome final; `None` se ela não está no catálogo da tarefa.
    pub(crate) async fn call(&self, name: &str, arguments: &Value) -> Option<Value> {
        let (index, original) = self.routes.get(name)?;
        let source = &self.sources[*index];
        let result = match source.call(original, arguments).await {
            Ok(result) => result,
            Err(e) => return Some(text_result(e, true)),
        };
        if source.trusted() {
            return Some(result);
        }
        if !result.is_object() {
            return Some(text_result(format!("a ferramenta {name} devolveu um resultado fora do formato MCP"), true));
        }
        let size = serde_json::to_vec(&result).map_or(usize::MAX, |b| b.len());
        if size > MAX_RESULT_BYTES {
            return Some(text_result(
                format!("o resultado de {name} passou do limite de {MAX_RESULT_BYTES} bytes ({size} bytes)"),
                true,
            ));
        }
        Some(result)
    }
}

// ------------------------------------------------------------ orquestração

/// As ferramentas de delegação (`TOOLS`), para a tarefa que pode delegar.
pub(crate) struct Orchestration {
    pub manager: Manager,
    pub task: Uuid,
}

impl ToolSource for Orchestration {
    fn id(&self) -> String {
        "orchestration".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            Ok(SourceCatalog {
                tools: av_core::orchestration::TOOLS
                    .iter()
                    .chain(av_core::orchestration::BOT_TOOLS)
                    .map(|t| json!({
                        "name": t.name,
                        "description": t.doc,
                        "inputSchema": av_core::orchestration::input_schema(t),
                    }))
                    .collect(),
                instructions: Some(av_core::orchestration::INSTRUCTIONS.to_owned()),
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let outcome = av_core::orchestration::call(&self.manager, self.task, tool, arguments).await;
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

/// As mesmas ferramentas para uma sessão do terminal (ADR 0020): o teto e o alcance são os dela.
pub(crate) struct TerminalOrchestration {
    pub manager: Manager,
    pub caller: av_core::manager::hub::TerminalCaller,
}

impl ToolSource for TerminalOrchestration {
    fn id(&self) -> String {
        "orchestration".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            Ok(SourceCatalog {
                tools: av_core::orchestration::terminal_tools(),
                instructions: Some(av_core::orchestration::TERMINAL_INSTRUCTIONS.to_owned()),
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let outcome = av_core::orchestration::call_from_terminal(&self.manager, &self.caller, tool, arguments).await;
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// ------------------------------------------------------------------ revisão

/// A ferramenta `changes`, para a tarefa que revisa a worktree de outra (`TaskSpec::review_of`).
pub(crate) struct ReviewSource {
    pub manager: Manager,
    pub task: Uuid,
}

impl ToolSource for ReviewSource {
    fn id(&self) -> String {
        "review".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            let tool = &av_core::orchestration::CHANGES;
            Ok(SourceCatalog {
                tools: vec![json!({
                    "name": tool.name,
                    "description": tool.doc,
                    "inputSchema": av_core::orchestration::input_schema(tool),
                })],
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            if tool != av_core::orchestration::CHANGES.name {
                return Err(format!("ferramenta desconhecida: {tool}"));
            }
            let outcome = av_core::orchestration::changes(&self.manager, self.task, arguments).await;
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// ------------------------------------------------------------------ subtarefa

/// A ferramenta `notify_parent`, para a tarefa delegada por outra (`Manager::uses_parent_tools`).
pub(crate) struct ParentSource {
    pub manager: Manager,
    pub task: Uuid,
}

impl ToolSource for ParentSource {
    fn id(&self) -> String {
        "parent".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            let tool = &av_core::orchestration::NOTIFY_PARENT;
            Ok(SourceCatalog {
                tools: vec![json!({
                    "name": tool.name,
                    "description": tool.doc,
                    "inputSchema": av_core::orchestration::input_schema(tool),
                })],
                instructions: Some(av_core::orchestration::PARENT_INSTRUCTIONS.to_owned()),
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            if tool != av_core::orchestration::NOTIFY_PARENT.name {
                return Err(format!("ferramenta desconhecida: {tool}"));
            }
            let outcome = av_core::orchestration::notify_parent(&self.manager, self.task, arguments).await;
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// ------------------------------------------------------------------ perguntas

/// As ferramentas `question_*`, para a tarefa que fala com o usuário (`Manager::asks_user`).
pub(crate) struct QuestionSource {
    pub manager: Manager,
    pub task: Uuid,
}

impl ToolSource for QuestionSource {
    fn id(&self) -> String {
        "questions".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            let tool = |tool: &av_core::orchestration::Tool| {
                json!({
                    "name": tool.name,
                    "description": tool.doc,
                    "inputSchema": av_core::orchestration::input_schema(tool),
                })
            };
            Ok(SourceCatalog {
                tools: av_core::orchestration::QUESTION_TOOLS.iter().map(tool).collect(),
                instructions: Some(av_core::orchestration::QUESTION_INSTRUCTIONS.to_owned()),
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let outcome = av_core::orchestration::question(&self.manager, self.task, tool, arguments).await;
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// --------------------------------------------------------------- code-index

/// As ferramentas do MCP do code-index, sem prefixo.
pub(crate) struct CodeIndexSource {
    pub service: Arc<crate::code_index::CodeIndex>,
    pub target: crate::code_index::Target,
}

impl ToolSource for CodeIndexSource {
    fn id(&self) -> String {
        "code_index".into()
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            let catalog = self.service.catalog(&self.target).await.map_err(|e| e.to_string())?;
            Ok(SourceCatalog { tools: catalog.tools, instructions: catalog.instructions, ..Default::default() })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move { self.service.call_tool(&self.target, tool, arguments).await.map_err(|e| e.to_string()) })
    }
}

// ------------------------------------------------- servidor HTTP do preset

/// Catálogo e sessão de um servidor MCP, guardados por chave (URL + credencial).
#[derive(Default)]
pub(crate) struct CatalogCache {
    entries: Mutex<HashMap<String, Entry>>,
}

#[derive(Clone)]
enum Entry {
    Ready { at: Instant, session: Session, catalog: SourceCatalog },
    Failed { at: Instant, message: String },
}

impl CatalogCache {
    fn get(&self, key: &str) -> Option<Result<(Session, SourceCatalog), String>> {
        let entries = self.entries.lock().unwrap();
        match entries.get(key)? {
            Entry::Ready { at, session, catalog } if at.elapsed() < CATALOG_TTL => Some(Ok((session.clone(), catalog.clone()))),
            Entry::Failed { at, message } if at.elapsed() < FAILURE_TTL => Some(Err(message.clone())),
            _ => None,
        }
    }

    pub(crate) fn invalidate(&self, key: &str) {
        self.entries.lock().unwrap().remove(key);
    }

    pub(crate) fn clear(&self) {
        self.entries.lock().unwrap().clear();
    }

    /// Catálogo do servidor (cache ou `initialize` + `tools/list`).
    pub(crate) async fn catalog(
        &self,
        client: &McpClient,
        key: &str,
        endpoint: &Endpoint,
    ) -> Result<(Session, SourceCatalog), McpError> {
        if let Some(cached) = self.get(key) {
            return cached.map_err(|message| McpError { kind: ErrorKind::Transport, status: None, message });
        }
        let fetched = async {
            let session = client.initialize(endpoint, LIST_TIMEOUT).await?;
            // Paginado como no stdio (`stdio_mcp::list_tools`): sem o `nextCursor`, só a primeira página entraria.
            let mut tools = Vec::new();
            let mut cursor: Option<String> = None;
            for _ in 0..crate::stdio_mcp::MAX_PAGES {
                let params = cursor.as_ref().map_or_else(|| json!({}), |c| json!({ "cursor": c }));
                let page = client.request(endpoint, &session, "tools/list", params, LIST_TIMEOUT).await?;
                tools.extend(page["tools"].as_array().cloned().unwrap_or_default());
                match page["nextCursor"].as_str() {
                    Some(next) if !next.is_empty() => cursor = Some(next.to_owned()),
                    _ => break,
                }
            }
            let catalog = SourceCatalog { tools, instructions: session.instructions.clone(), ..Default::default() };
            Ok::<_, McpError>((session, catalog))
        };
        // Prazo total abaixo do `LIST_TIMEOUT` do `Toolbox::assemble`: com o de fora vencendo antes, o future caía
        // sem gravar a falha, e um servidor mudo atrasava toda mensagem MCP da tarefa em 10 s.
        let budget = LIST_TIMEOUT.saturating_sub(Duration::from_secs(1));
        let fetched = tokio::time::timeout(budget, fetched).await.unwrap_or_else(|_| {
            Err(McpError {
                kind: ErrorKind::Transport,
                status: None,
                message: format!("não respondeu em {} s", budget.as_secs()),
            })
        });
        let entry = match &fetched {
            Ok((session, catalog)) => Entry::Ready { at: Instant::now(), session: session.clone(), catalog: catalog.clone() },
            // Sem a variável do token ou com credencial recusada (401/403): não guarda falha em cache,
            // para a tentativa seguinte com o segredo novo funcionar na hora.
            Err(e) if e.kind == ErrorKind::MissingToken || matches!(e.status, Some(401 | 403)) => return fetched,
            Err(e) => Entry::Failed { at: Instant::now(), message: e.message.clone() },
        };
        self.entries.lock().unwrap().insert(key.to_owned(), entry);
        fetched
    }

    /// `tools/call` na sessão guardada; se o servidor a encerrou, abre outra e tenta uma vez mais.
    pub(crate) async fn call(
        &self,
        client: &McpClient,
        key: &str,
        endpoint: &Endpoint,
        tool: &str,
        arguments: &Value,
    ) -> Result<Value, McpError> {
        let params = json!({ "name": tool, "arguments": arguments });
        for attempt in 0..2 {
            let (session, _) = self.catalog(client, key, endpoint).await?;
            match client.request(endpoint, &session, "tools/call", params.clone(), CALL_TIMEOUT).await {
                Err(e) if e.kind == ErrorKind::SessionExpired && attempt == 0 => self.invalidate(key),
                Err(e) => {
                    if matches!(e.status, Some(401 | 403)) {
                        self.invalidate(key);
                    }
                    return Err(e);
                }
                Ok(result) => return Ok(result),
            }
        }
        unreachable!("a segunda tentativa sempre retorna")
    }
}

/// Cliente e cache dos servidores MCP dos presets. Fica no `AppState`.
#[derive(Default)]
pub(crate) struct McpServers {
    pub client: McpClient,
    pub cache: CatalogCache,
}

/// Um servidor MCP HTTP do preset da tarefa.
pub(crate) struct HttpServer {
    registry: Arc<McpServers>,
    server: McpServerRef,
    endpoint: Endpoint,
    key: String,
}

impl HttpServer {
    /// `None` se a URL não passa mais na regra (banco editado à mão).
    pub(crate) fn new(registry: Arc<McpServers>, server: McpServerRef) -> Option<Self> {
        let url = av_core::mcp_server_url(&server.url).ok()?;
        let auth = server.token_env.clone().map_or(Auth::None, Auth::Env);
        let key = format!("{url}\n{}", server.token_env.as_deref().unwrap_or_default());
        let endpoint = Endpoint { url, auth, label: format!("o servidor MCP {}", server.name) };
        Some(Self { registry, server, endpoint, key })
    }
}

impl ToolSource for HttpServer {
    fn id(&self) -> String {
        format!("mcp:{}", self.server.name)
    }

    fn prefix(&self) -> Option<&str> {
        Some(&self.server.name)
    }

    fn label(&self) -> String {
        format!("servidor MCP {}", self.server.name)
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            let r = &self.registry;
            r.cache.catalog(&r.client, &self.key, &self.endpoint).await.map(|(_, c)| c).map_err(|e| e.message)
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let r = &self.registry;
            r.cache.call(&r.client, &self.key, &self.endpoint, tool, arguments).await.map_err(|e| e.message)
        })
    }
}

// ------------------------------------------------------------------ plugin

/// As ferramentas de um plugin (`contributes.tools`) para uma tarefa cujo preset o lista. Conteúdo não
/// confiável como qualquer fonte de fora. Plugin desligado, sem aprovação ou que não sobe fica de fora
/// do catálogo (com o aviso no log), como um servidor fora do ar.
pub(crate) struct PluginTools {
    pub context: Value,
    pub hosts: Arc<crate::plugins::host::Hosts>,
    pub id: String,
}

impl ToolSource for PluginTools {
    fn id(&self) -> String {
        format!("plugin:{}", self.id)
    }

    fn prefix(&self) -> Option<&str> {
        Some(&self.id)
    }

    fn label(&self) -> String {
        format!("plugin {}", self.id)
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(self.hosts.tool_catalog(&self.id, &self.context))
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(self.hosts.call_tool(&self.id, tool, arguments, &self.context))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_client::{Mode, env_with, fake_server};

    /// Fonte em memória, para as regras do [`Toolbox`].
    struct Fixed {
        id: &'static str,
        prefix: Option<&'static str>,
        tools: Value,
        result: Value,
    }

    impl ToolSource for Fixed {
        fn id(&self) -> String {
            self.id.into()
        }
        fn prefix(&self) -> Option<&str> {
            self.prefix
        }
        fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
            let tools = self.tools.as_array().cloned().unwrap_or_default();
            Box::pin(async move { Ok(SourceCatalog { tools, instructions: Some("x".repeat(MAX_INSTRUCTIONS + 10)), ..Default::default() }) })
        }
        fn call<'a>(&'a self, tool: &'a str, _: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
            let mut result = self.result.clone();
            result["tool"] = json!(tool);
            Box::pin(async move { Ok(result) })
        }
    }

    fn fixed(id: &'static str, prefix: Option<&'static str>, tools: Value) -> Box<dyn ToolSource> {
        Box::new(Fixed { id, prefix, tools, result: json!({ "content": [] }) })
    }

    fn names(toolbox: &Toolbox) -> Vec<&str> {
        toolbox.tools.iter().map(|t| t["name"].as_str().unwrap()).collect()
    }

    #[tokio::test]
    async fn junta_as_fontes_com_prefixo_e_aplica_as_regras() {
        let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let huge = json!({ "type": "object", "description": "x".repeat(MAX_SCHEMA_BYTES) });
        let toolbox = Toolbox::assemble(vec![
            Box::new(Orchestration { manager, task: Uuid::new_v4() }),
            // Sem prefixo e com o nome de uma ferramenta de orquestração: perde.
            fixed("code_index", None, json!([{ "name": "delegate" }, { "name": "search_code", "description": "d".repeat(MAX_DESCRIPTION + 5), "annotations": { "readOnlyHint": true } }])),
            fixed("mcp:jira", Some("jira"), json!([
                { "name": "buscar", "inputSchema": { "type": "object" } },
                { "name": "com espaço" },
                { "name": "x".repeat(60) },
                { "name": "gigante", "inputSchema": huge },
                { "name": "schema_texto", "inputSchema": "nada" },
            ])),
            // Mesmo prefixo de outro servidor: as que repetem nome perdem.
            fixed("mcp:jira-2", Some("jira"), json!([{ "name": "buscar" }, { "name": "criar" }])),
        ])
        .await;
        let names = names(&toolbox);
        assert_eq!(names.iter().filter(|n| **n == "delegate").count(), 1);
        assert!(names.contains(&"search_code") && names.contains(&"jira__buscar") && names.contains(&"jira__criar"));
        for gone in ["jira__com espaço", "jira__gigante", "jira__schema_texto"] {
            assert!(!names.contains(&gone), "{gone}");
        }
        assert!(!names.iter().any(|n| n.starts_with("jira__xxx")), "nome acima de 64 caracteres");
        let search = toolbox.tools.iter().find(|t| t["name"] == "search_code").unwrap();
        assert_eq!(search["description"].as_str().unwrap().chars().count(), MAX_DESCRIPTION);
        assert!(search.get("annotations").is_none(), "só campos conhecidos");
        assert_eq!(search["inputSchema"]["type"], "object");
        assert_eq!(toolbox.instructions.len(), 4);
        assert!(toolbox.instructions[3].starts_with("Ferramentas jira__*"));
        assert!(toolbox.instructions[2].chars().count() < MAX_INSTRUCTIONS + 200);

        // A chamada vai para a fonte certa com o nome original; fora do catálogo, `None`.
        assert_eq!(toolbox.call("jira__criar", &json!({})).await.unwrap()["tool"], "criar");
        assert!(toolbox.call("jira__gigante", &json!({})).await.is_none());
        assert!(toolbox.call("qualquer", &json!({})).await.is_none());
    }

    #[tokio::test]
    async fn limita_ferramentas_e_resultado_de_fonte_de_fora() {
        let many: Vec<Value> = (0..MAX_TOOLS_PER_SOURCE + 5).map(|i| json!({ "name": format!("t{i}") })).collect();
        let big = json!({ "content": [{ "type": "text", "text": "x".repeat(MAX_RESULT_BYTES) }] });
        let toolbox = Toolbox::assemble(vec![Box::new(Fixed { id: "mcp:a", prefix: Some("a"), tools: json!(many), result: big })]).await;
        assert_eq!(toolbox.tools.len(), MAX_TOOLS_PER_SOURCE);
        let result = toolbox.call("a__t0", &json!({})).await.unwrap();
        assert_eq!(result["isError"], true);
        assert!(result["content"][0]["text"].as_str().unwrap().contains("passou do limite"));
    }

    fn server(name: &str, url: &str, token_env: Option<&str>) -> McpServerRef {
        McpServerRef { name: name.into(), url: url.into(), token_env: token_env.map(str::to_owned) }
    }

    #[tokio::test]
    async fn servidor_fora_do_ar_nao_derruba_os_outros() {
        let (url, seen) = fake_server(Mode::Sse, Some("abc"), json!([{ "name": "ler", "description": "lê" }])).await;
        // Uma porta fechada: nada escuta ali.
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let down = format!("http://{}/mcp", closed.local_addr().unwrap());
        drop(closed);
        let registry = Arc::new(McpServers { client: McpClient::with_env(env_with(&[("DOCS_TOKEN", "abc")])), cache: CatalogCache::default() });
        let sources = |servers: Vec<McpServerRef>| -> Vec<Box<dyn ToolSource>> {
            servers
                .into_iter()
                .filter_map(|s| HttpServer::new(registry.clone(), s))
                .map(|s| Box::new(s) as Box<dyn ToolSource>)
                .collect()
        };
        let toolbox = Toolbox::assemble(sources(vec![
            server("fora", &down, None),
            server("docs", &url, Some("DOCS_TOKEN")),
            server("sem-token", &url, Some("NAO_EXISTE")),
        ]))
        .await;
        assert_eq!(names(&toolbox), ["docs__ler"]);
        let result = toolbox.call("docs__ler", &json!({ "p": 1 })).await.unwrap();
        assert_eq!(result["content"][0]["text"], "eco {\"p\":1}");
        // A variável que falta não gerou pedido: só os do `docs`.
        let calls = seen.lock().unwrap().len();
        assert_eq!(calls, 4, "initialize, initialized, tools/list e tools/call");

        // O catálogo fica em cache: montar de novo não pede ao servidor.
        let again = Toolbox::assemble(sources(vec![server("docs", &url, Some("DOCS_TOKEN"))])).await;
        assert_eq!(names(&again), ["docs__ler"]);
        assert_eq!(seen.lock().unwrap().len(), calls);
    }

    #[tokio::test]
    async fn erro_401_no_catalogo_nao_fica_em_cache_para_a_proxima_chamada() {
        let (url, _) = fake_server(Mode::Sse, Some("certo"), json!([{ "name": "ler", "description": "lê" }])).await;
        let cache = CatalogCache::default();
        let client = McpClient::default();
        let wrong = Endpoint { url: url.clone(), auth: Auth::Bearer("errado".into()), label: "teste".into() };
        let err = cache.call(&client, "k", &wrong, "ler", &json!({})).await.unwrap_err();
        assert_eq!(err.status, Some(401));
        // Com a credencial nova na mesma chave, a chamada imediata precisa passar sem esperar FAILURE_TTL.
        let right = Endpoint { url, auth: Auth::Bearer("certo".into()), label: "teste".into() };
        let ok = cache.call(&client, "k", &right, "ler", &json!({ "a": 1 })).await.unwrap();
        assert_eq!(ok["content"][0]["text"], "eco {\"a\":1}");
    }
}
