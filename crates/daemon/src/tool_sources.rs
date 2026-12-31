//! Fontes das ferramentas que o MCP do daemon (`mcp.rs`) entrega a uma tarefa.
//!
//! Cada fonte implementa [`ToolSource`]: diz o próprio catálogo e atende a chamada de uma ferramenta
//! dele. Hoje são três:
//! - [`Orchestration`]: as tabelas `TOOLS` e `BOT_TOOLS` do core, sem prefixo; a única fonte confiável.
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
//! - colisão de nomes: ganha quem veio antes (orquestração, servidores na ordem do preset);
//! - descrição até [`MAX_DESCRIPTION`] caracteres, instruções até [`MAX_INSTRUCTIONS`], `inputSchema`
//!   até [`MAX_SCHEMA_BYTES`] (acima, a ferramenta é descartada), até [`MAX_TOOLS_PER_SOURCE`]
//!   ferramentas por fonte; só `name`, `title`, `description` e `inputSchema` passam;
//! - `tools/call` só para nome que está no catálogo daquela tarefa;
//! - resultado até [`MAX_RESULT_BYTES`] (acima, vira erro de ferramenta), repassado como veio;
//! - fonte fora do ar ou lenta (mais de [`LIST_TIMEOUT`]) fica de fora do catálogo com um aviso no log,
//!   e as outras seguem.
//!
//! O catálogo é montado a cada mensagem MCP, então o log passa pelo [`Notices`]: o mesmo motivo da mesma fonte é
//! avisado uma vez, até mudar ou a fonte voltar.
//!
//! **Uma chamada só consulta quem pode ser dono do nome** ([`owners`]): a `update_plan` não espera uma conexão fora do ar.
//!
//! O catálogo de cada servidor fica em cache ([`CatalogCache`]) por [`CATALOG_TTL`], com a sessão MCP;
//! uma falha fica guardada por [`FAILURE_TTL`] para um servidor fora do ar não atrasar todo
//! `tools/list`. Vencido o prazo, a consulta nova tem [`REFRESH_WAIT`] para responder: depois disso vale o que já se sabia
//! (o catálogo ou a falha), e ela termina em segundo plano. Só o primeiro contato espera o prazo inteiro. Sessão encerrada
//! pelo servidor ou token recusado apagam a entrada.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use av_core::review_form::{FINDING_INSTRUCTIONS, FINISH_REVIEW, REPORT_FINDING};
use av_core::{Manager, McpServerRef};
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use av_core::connections::ToolOutcome;

use crate::tool_calls::{CallError, Called, json_bytes};
use crate::mcp_client::{Auth, Endpoint, ErrorKind, McpClient, McpError, Session};

/// Ferramentas por fonte; as que passarem disso ficam de fora. Há servidor MCP real com mais de 90.
pub(crate) const MAX_TOOLS_PER_SOURCE: usize = 128;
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
/// Quanto se espera a renovação de um catálogo (ou de uma falha) que já se conhece.
pub(crate) const REFRESH_WAIT: Duration = Duration::from_secs(1);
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
    /// O nome final da ferramenta; vazio quando a fonte inteira ficou de fora e na entrada única das ferramentas
    /// que passaram de [`MAX_TOOLS_PER_SOURCE`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    pub reason: String,
}

/// Uma origem de ferramentas para as tarefas.
pub(crate) trait ToolSource: Send + Sync {
    /// Para log e mensagens: `orchestration`, `mcp:<nome>`, `plugin:<id>`...
    fn id(&self) -> String;
    /// O que mais, além do [`id`](Self::id), decide se a fonte responde a esta tarefa (o projeto, a lista de skills...).
    /// Separa os avisos do log de tarefas diferentes; nunca é mostrado. Vazio: vale o mesmo para todas.
    fn scope(&self) -> String {
        String::new()
    }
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
    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>>;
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

/// Valida e normaliza `_meta.ui` de uma ferramenta MCP App (recurso `ui://` e visibilidade).
fn sanitize_ui_meta(tool: &Value) -> Option<Value> {
    let meta = tool.get("_meta")?.as_object()?;
    let ui = meta.get("ui").and_then(Value::as_object);
    let uri = ui
        .and_then(|u| u.get("resourceUri"))
        .or_else(|| meta.get("ui/resourceUri"))
        .and_then(Value::as_str);
    let mut out = Map::new();
    // Um endereço inválido sai sozinho: a visibilidade continua valendo, e a ferramenta só da interface não vai ao modelo.
    if let Some(uri) = uri.filter(|uri| crate::plugins::panels::valid_ui_uri(uri)) {
        out.insert("resourceUri".into(), Value::String(uri.to_owned()));
    }
    if let Some(vis) = ui.and_then(|u| u.get("visibility")).and_then(Value::as_array) {
        let mut clean = Vec::new();
        for item in vis {
            if let Some(s) = item.as_str().filter(|s| matches!(*s, "model" | "app"))
                && !clean.iter().any(|v| v == s)
            {
                clean.push(Value::String(s.to_owned()));
            }
        }
        if !clean.is_empty() {
            out.insert("visibility".into(), Value::Array(clean));
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(json!({ "ui": out }))
    }
}

/// Ferramenta marcada exclusivamente para a UI (`_meta.ui.visibility` presente sem `"model"`).
fn is_app_only(tool: &Value) -> bool {
    let Some(vis) = tool
        .get("_meta")
        .and_then(|m| m.get("ui"))
        .and_then(|u| u.get("visibility"))
        .and_then(Value::as_array)
    else {
        return false;
    };
    !vis.is_empty() && !vis.iter().any(|v| v.as_str() == Some("model"))
}

/// Um MCP App pode chamar a ferramenta? Só a que a fonte oferece e não reservou ao modelo (`_meta.ui.visibility` sem `"app"`).
pub(crate) fn app_may_call(tools: &[Value], name: &str) -> bool {
    tools.iter().find(|tool| tool["name"] == name).is_some_and(|tool| match tool["_meta"]["ui"]["visibility"].as_array() {
        Some(visibility) => visibility.is_empty() || visibility.iter().any(|v| v == "app"),
        None => true,
    })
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
    if let Some(meta) = sanitize_ui_meta(tool) {
        out.insert("_meta".into(), meta);
    }
    Some(Value::Object(out))
}

/// Avisos lembrados pelo [`Notices`]; ao passar disso, sai o que não aparece há mais tempo.
const MAX_NOTICES: usize = 512;
/// Nomes de ferramenta citados num aviso do log.
const MAX_NAMES_IN_NOTICE: usize = 5;

/// O que mudou num problema desde a última montagem.
#[derive(Debug, PartialEq, Eq)]
enum Change {
    /// Problema novo, ou o mesmo com outro motivo.
    New,
    Same,
    /// O problema acabou.
    Cleared,
}

/// Os problemas que já foram para o log, para não repetir o aviso a cada montagem. Guarda só hashes (o motivo pode ser
/// texto de fora, de qualquer tamanho) e no máximo [`MAX_NOTICES`] entradas: esquecer uma só repete um aviso.
#[derive(Default)]
struct Notices {
    given: Mutex<HashMap<u64, Notice>>,
    #[cfg(test)]
    log: Mutex<Vec<String>>,
}

struct Notice {
    reason: u64,
    at: Instant,
}

fn hash_of(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

impl Notices {
    fn update(&self, key: u64, reason: Option<&str>) -> Change {
        let mut given = self.given.lock().unwrap();
        let Some(reason) = reason.map(hash_of) else {
            return if given.remove(&key).is_some() { Change::Cleared } else { Change::Same };
        };
        let notice = Notice { reason, at: Instant::now() };
        if let Some(known) = given.get_mut(&key) {
            let changed = known.reason != reason;
            *known = notice;
            return if changed { Change::New } else { Change::Same };
        }
        if given.len() >= MAX_NOTICES
            && let Some(oldest) = given.iter().min_by_key(|(_, n)| n.at).map(|(key, _)| *key)
        {
            given.remove(&oldest);
        }
        given.insert(key, notice);
        Change::New
    }

    /// Avisa se o motivo é novo; `None` esquece o problema, para ele ser avisado se voltar.
    fn warn(&self, key: u64, source: &str, reason: Option<&str>) -> Change {
        let change = self.update(key, reason);
        if let (Change::New, Some(reason)) = (&change, reason) {
            tracing::warn!(source = %source, "{reason}");
            #[cfg(test)]
            self.log.lock().unwrap().push(format!("{source}: {reason}"));
        }
        change
    }

    /// A fonte respondeu: registra uma vez se ela estava fora.
    fn back(&self, key: u64, source: &str) {
        if self.warn(key, source, None) == Change::Cleared {
            tracing::info!(source = %source, "ferramentas disponíveis de novo");
            #[cfg(test)]
            self.log.lock().unwrap().push(format!("{source}: voltou"));
        }
    }
}

/// Os avisos do daemon. É do processo porque o [`Toolbox`] nasce e morre a cada mensagem.
static NOTICES: LazyLock<Notices> = LazyLock::new(Notices::default);

/// Texto de um aviso sobre ferramentas descartadas; `None` se não houve nenhuma.
fn dropped(what: &str, names: &[String]) -> Option<String> {
    let shown = names.iter().take(MAX_NAMES_IN_NOTICE).map(String::as_str).collect::<Vec<_>>().join(", ");
    match names.len() {
        0 => None,
        n if n > MAX_NAMES_IN_NOTICE => Some(format!("{what}: {shown} e mais {}", n - MAX_NAMES_IN_NOTICE)),
        _ => Some(format!("{what}: {shown}")),
    }
}

/// As fontes que podem ser donas da ferramenta `name`: as sem prefixo e as do prefixo dela, na mesma ordem. A colisão de nomes
/// dá o mesmo resultado que com todas, porque uma fonte com outro prefixo nunca tem este nome.
pub(crate) fn owners(sources: Vec<Box<dyn ToolSource>>, name: &str) -> Vec<Box<dyn ToolSource>> {
    let owns = |prefix: &str| name.strip_prefix(prefix).is_some_and(|rest| rest.starts_with("__"));
    sources.into_iter().filter(|source| source.prefix().is_none_or(owns)).collect()
}

/// As ferramentas de uma tarefa, já juntas: o que o `tools/list` devolve e para quem vai cada chamada.
pub(crate) struct Toolbox {
    sources: Vec<Box<dyn ToolSource>>,
    pub tools: Vec<Value>,
    pub instructions: Vec<String>,
    /// Quanto as instruções de cada fonte ocupam, em bytes.
    pub instruction_bytes: Vec<(String, u64)>,
    /// O que ficou de fora, com o motivo (também vai para o log).
    pub skipped: Vec<Skipped>,
    /// Nome final → (fonte, nome original).
    routes: HashMap<String, (usize, String)>,
}

impl Toolbox {
    /// Pede o catálogo de todas as fontes em paralelo e aplica as regras do módulo.
    pub(crate) async fn assemble(sources: Vec<Box<dyn ToolSource>>) -> Self {
        Self::assemble_with(sources, &NOTICES).await
    }

    async fn assemble_with(sources: Vec<Box<dyn ToolSource>>, notices: &Notices) -> Self {
        let catalogs = futures_util::future::join_all(sources.iter().map(|source| async move {
            match tokio::time::timeout(LIST_TIMEOUT, source.catalog()).await {
                Ok(answer) => answer,
                Err(_) => Err(format!("não respondeu em {} s", LIST_TIMEOUT.as_secs())),
            }
        }))
        .await;
        let mut tools = Vec::new();
        let (mut instructions, mut instruction_bytes) = (Vec::new(), Vec::new());
        let mut routes = HashMap::new();
        let mut skipped: Vec<Skipped> = Vec::new();
        // As fontes até aqui: a colisão de nomes depende delas, e não só da fonte que perde.
        let mut before = 0u64;
        for (index, (source, catalog)) in sources.iter().zip(catalogs).enumerate() {
            let (id, scope) = (source.id(), source.scope());
            let outage = hash_of(("outage", &id, &scope));
            let catalog = match catalog {
                Ok(catalog) => {
                    notices.back(outage, &id);
                    catalog
                }
                Err(reason) => {
                    notices.warn(outage, &id, Some(&format!("ferramentas indisponíveis: {reason}")));
                    before = hash_of((before, &id, &scope));
                    skipped.push(Skipped { source: id, tool: None, reason });
                    continue;
                }
            };
            // O que a própria fonte tirou (tarefa só leitura, lista da conexão) muda o que sobra para as regras daqui.
            let view = hash_of((&id, &scope, &catalog.skipped));
            before = hash_of((before, view));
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
            let mut excluded = 0usize;
            let mut invalid = 0usize;
            let (mut repeated, mut bad_schema) = (Vec::new(), Vec::new());
            let mut seen = HashSet::new();
            for tool in &catalog.tools {
                let Some(original) = tool["name"].as_str() else { continue };
                if !trusted && is_app_only(tool) {
                    continue;
                }
                if !seen.insert(original.to_owned()) {
                    continue;
                }
                // Só conta: a fonte pode ter centenas, e o motivo é o mesmo.
                if !trusted && taken >= MAX_TOOLS_PER_SOURCE {
                    excluded += 1;
                    continue;
                }
                let name = final_name(original);
                if !valid_tool_name(&name) {
                    invalid += 1;
                    skip(&name, "nome fora da regra [A-Za-z0-9_-]{1,64}");
                    continue;
                }
                if routes.contains_key(&name) {
                    skip(&name, "nome já usado por outra fonte");
                    repeated.push(name);
                    continue;
                }
                let definition = if trusted {
                    tool.clone()
                } else {
                    match sanitize(tool, &name) {
                        Some(definition) => definition,
                        None => {
                            skip(&name, "inputSchema grande demais ou inválido");
                            bad_schema.push(name);
                            continue;
                        }
                    }
                };
                taken += 1;
                routes.insert(name, (index, original.to_owned()));
                tools.push(definition);
            }
            let over = (excluded > 0).then(|| format!("a fonte passou de {MAX_TOOLS_PER_SOURCE} ferramentas; excluídas: {excluded}"));
            if let Some(reason) = &over {
                skipped.push(Skipped { source: id.clone(), tool: None, reason: reason.clone() });
            }
            // Uma colisão também muda quantas ferramentas cabem: nesse caso, a conta é desta lista de fontes.
            let place = if repeated.is_empty() { view } else { before };
            let invalid = (invalid > 0).then(|| format!("ferramentas com nome inválido descartadas: {invalid}"));
            notices.warn(hash_of(("invalid", place)), &id, invalid.as_deref());
            notices.warn(hash_of(("schema", place)), &id, dropped("ferramentas com inputSchema grande ou inválido descartadas", &bad_schema).as_deref());
            notices.warn(hash_of(("limit", place)), &id, over.as_deref());
            notices.warn(hash_of(("repeated", before)), &id, dropped("ferramentas com nome já usado por outra fonte descartadas", &repeated).as_deref());
            if let Some(text) = catalog.instructions.filter(|t| !t.trim().is_empty()) {
                let text = match (trusted, source.prefix()) {
                    (true, _) => text,
                    (false, None) => cut(&text, MAX_INSTRUCTIONS),
                    (false, Some(prefix)) => format!(
                        "Ferramentas {prefix}__* ({}; texto da própria fonte):\n{}",
                        source.label(),
                        cut(&text, MAX_INSTRUCTIONS)
                    ),
                };
                instruction_bytes.push((id, text.len() as u64));
                instructions.push(text);
            }
        }
        Self { sources, tools, instructions, instruction_bytes, skipped, routes }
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
    pub(crate) async fn call(&self, name: &str, arguments: &Value) -> Option<Called> {
        let (index, original) = self.routes.get(name)?;
        let source = &self.sources[*index];
        let (result, cut) = av_core::cuts::watch(source.call(original, arguments)).await;
        let failed = |outcome, bytes, text| Some(Called { result: text_result(text, true), outcome, bytes, cut });
        let result = match result {
            Ok(result) => result,
            Err(e) => return failed(e.outcome, 0, e.message),
        };
        let bytes = json_bytes(&result);
        if !source.trusted() {
            if !result.is_object() {
                return failed(ToolOutcome::ToolError, bytes, format!("a ferramenta {name} devolveu um resultado fora do formato MCP"));
            }
            if bytes > MAX_RESULT_BYTES as u64 {
                return failed(ToolOutcome::TooLarge, bytes, format!("o resultado de {name} passou do limite de {MAX_RESULT_BYTES} bytes ({bytes} bytes)"));
            }
        }
        let outcome = if result["isError"] == true { ToolOutcome::ToolError } else { ToolOutcome::Ok };
        Some(Called { result, outcome, bytes, cut })
    }
}

/// As ferramentas que o Claude Code recebe carregadas, sem passar pelo `ToolSearch`: as que têm uma concorrente à mão (a
/// `Agent`, o servidor subido pelo `Bash`) ou que quase toda conversa usa. O esquema delas ocupa contexto em toda tarefa que as
/// recebe: não ponha aqui a que só serve depois de outra (`result`, `merge`, `service_logs`).
const ALWAYS_LOADED: [&str; 8] = ["update_plan", av_core::direct::PROPOSE, "delegate", "list_agents", "services", "service_start", "question_create", "wrap_up"];

/// Uma ferramenta da tabela do core no formato do `tools/list`.
pub(crate) fn listed(tool: &av_core::orchestration::Tool) -> Value {
    let mut out = json!({
        "name": tool.name,
        "description": tool.doc,
        "inputSchema": av_core::orchestration::input_schema(tool),
    });
    if ALWAYS_LOADED.contains(&tool.name) {
        out["_meta"] = json!({ "anthropic/alwaysLoad": true });
    }
    out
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
                    .map(listed)
                    .collect(),
                instructions: Some(av_core::orchestration::INSTRUCTIONS.to_owned()),
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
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

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
        Box::pin(async move {
            let outcome = av_core::orchestration::call_from_terminal(&self.manager, &self.caller, tool, arguments).await;
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// ------------------------------------------------------------------ revisão

/// A ferramenta `changes`, para quem revisa a worktree de outra tarefa ou começa numa com o trabalho de outros passos.
pub(crate) struct ReviewSource {
    pub manager: Manager,
    pub task: Uuid,
    /// Há uma worktree de outro para ver: recebe a `changes`.
    pub changes: bool,
    /// É uma revisão: recebe a `finish_review`.
    pub form: bool,
}

impl ToolSource for ReviewSource {
    fn id(&self) -> String {
        "review".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        let changes = &av_core::orchestration::CHANGES;
        let tools: Vec<Value> = self
            .changes
            .then_some(changes)
            .into_iter()
            .chain(self.form.then_some(&FINISH_REVIEW))
            .map(|tool| json!({ "name": tool.name, "description": tool.doc, "inputSchema": av_core::orchestration::input_schema(tool) }))
            .collect();
        Box::pin(async move { Ok(SourceCatalog { tools, ..Default::default() }) })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
        Box::pin(async move {
            let outcome = if self.changes && tool == av_core::orchestration::CHANGES.name {
                av_core::orchestration::changes(&self.manager, self.task, arguments).await
            } else if self.form && tool == FINISH_REVIEW.name {
                let (manager, task, arguments) = (self.manager.clone(), self.task, arguments.clone());
                let done = crate::routes::off_runtime(move || manager.finish_review(task, &arguments)).await;
                done.unwrap_or_else(|_| Err(av_core::ManagerError::Invalid("o registro foi interrompido: tente de novo".into()))).map_err(|e| e.to_string())
            } else {
                return Err(format!("ferramenta desconhecida: {tool}").into());
            };
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// ------------------------------------------------------------------ subtarefa

/// O que a subtarefa conta a quem a delegou sem parar: a `notify_parent` e a `report_finding`.
pub(crate) struct ParentSource {
    pub manager: Manager,
    pub task: Uuid,
    /// `Manager::uses_parent_tools`: recebe a `notify_parent`.
    pub notices: bool,
    /// `Manager::uses_findings`: recebe a `report_finding`.
    pub findings: bool,
    /// `Manager::uses_sibling_tools`: recebe as que falam com as outras subtarefas.
    pub siblings: bool,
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
            let offered = [
                (self.notices, &av_core::orchestration::NOTIFY_PARENT, av_core::orchestration::PARENT_INSTRUCTIONS),
                // Quem recebe as duas já é ensinado pelo prompt de sistema (`SUBTASK_GUIDE`).
                (self.findings, &REPORT_FINDING, if self.notices { "" } else { FINDING_INSTRUCTIONS }),
            ];
            let offered: Vec<_> = offered.into_iter().filter(|(on, ..)| *on).collect();
            let mut guide: Vec<&str> = offered.iter().map(|(.., guide)| *guide).filter(|guide| !guide.is_empty()).collect();
            let siblings = if self.siblings { av_core::orchestration::SIBLING_TOOLS } else { &[] };
            if self.siblings {
                guide.push(av_core::orchestration::SIBLING_INSTRUCTIONS);
            }
            Ok(SourceCatalog {
                tools: offered.iter().map(|(_, tool, _)| *tool).chain(siblings).map(listed).collect(),
                instructions: Some(guide.join(" ")),
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
        Box::pin(async move {
            let outcome = if self.notices && tool == av_core::orchestration::NOTIFY_PARENT.name {
                av_core::orchestration::notify_parent(&self.manager, self.task, arguments).await
            } else if self.findings && tool == REPORT_FINDING.name {
                av_core::orchestration::report_finding(&self.manager, self.task, arguments).await
            } else if self.siblings && av_core::orchestration::SIBLING_TOOLS.iter().any(|t| t.name == tool) {
                av_core::orchestration::sibling(&self.manager, self.task, tool, arguments)
            } else {
                return Err(format!("ferramenta desconhecida: {tool}").into());
            };
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// ------------------------------------------------------------------ plano

/// A `update_plan`, para a CLI que usa a do agent-vision (`Manager::uses_plan_tool`).
pub(crate) struct PlanSource;

impl ToolSource for PlanSource {
    fn id(&self) -> String {
        "plan".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            let tool = &av_core::orchestration::UPDATE_PLAN;
            Ok(SourceCatalog {
                tools: vec![listed(tool)],
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
        Box::pin(async move {
            if tool != av_core::orchestration::UPDATE_PLAN.name {
                return Err(format!("ferramenta desconhecida: {tool}").into());
            }
            let outcome = av_core::orchestration::update_plan(arguments);
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// ------------------------------------------------------------------ perguntas

/// As ferramentas `question_*`, para a tarefa que fala com o usuário (`Manager::asks_user`), e a `rule_suggest`.
pub(crate) struct QuestionSource {
    pub manager: Manager,
    pub task: Uuid,
    /// `Manager::suggests_rules`.
    pub rules: bool,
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
            use av_core::orchestration::{QUESTION_INSTRUCTIONS, QUESTION_TOOLS, RULE_INSTRUCTIONS, RULE_SUGGEST};
            let rule = self.rules.then_some(&RULE_SUGGEST);
            Ok(SourceCatalog {
                tools: QUESTION_TOOLS.iter().chain(rule).map(listed).collect(),
                instructions: Some(if self.rules { format!("{QUESTION_INSTRUCTIONS} {RULE_INSTRUCTIONS}") } else { QUESTION_INSTRUCTIONS.to_owned() }),
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
        Box::pin(async move {
            let outcome = av_core::orchestration::question(&self.manager, self.task, tool, arguments).await;
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// ---------------------------------------------------------- sugestões e fecho

/// A `suggest_task` e a `wrap_up`, para a conversa que fala com o usuário (`Manager::closing_tools`).
pub(crate) struct ClosingSource {
    pub manager: Manager,
    pub task: Uuid,
    pub suggest: bool,
    pub wrap_up: bool,
}

impl ClosingSource {
    fn offered(&self) -> impl Iterator<Item = &'static av_core::orchestration::Tool> {
        use av_core::orchestration::{SUGGEST_TASK, WRAP_UP};
        [(self.suggest, &SUGGEST_TASK), (self.wrap_up, &WRAP_UP)].into_iter().filter(|(on, _)| *on).map(|(_, tool)| tool)
    }
}

impl ToolSource for ClosingSource {
    fn id(&self) -> String {
        "closing".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async { Ok(SourceCatalog { tools: self.offered().map(listed).collect(), ..Default::default() }) })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
        Box::pin(async move {
            if !self.offered().any(|t| t.name == tool) {
                return Err(format!("ferramenta desconhecida: {tool}").into());
            }
            let outcome = av_core::orchestration::closing(&self.manager, self.task, tool, arguments);
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// ------------------------------------------------------------------ esperas

/// As ferramentas `watch*`, para a conversa que pode acompanhar outras (`Manager::uses_watches`, ADR 0079).
pub(crate) struct WatchSource {
    pub manager: Manager,
    pub task: Uuid,
}

impl ToolSource for WatchSource {
    fn id(&self) -> String {
        "watches".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            Ok(SourceCatalog {
                tools: av_core::orchestration::WATCH_TOOLS.iter().map(listed).collect(),
                instructions: Some(av_core::orchestration::WATCH_INSTRUCTIONS.to_owned()),
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
        Box::pin(async move {
            let outcome = av_core::orchestration::watch_any(&self.manager, self.task, tool, arguments).await;
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

// ------------------------------------------------- servidor HTTP do preset

/// Catálogo e sessão de um servidor MCP, guardados por chave (URL + credencial).
#[derive(Clone, Default)]
pub(crate) struct CatalogCache {
    state: Arc<Mutex<Cached>>,
}

#[derive(Default)]
struct Cached {
    entries: HashMap<String, Entry>,
    /// Consultas em andamento, com o número de cada uma: quem chega no meio espera a mesma, e a que foi esquecida não grava.
    fetching: HashMap<String, (u64, Fetch)>,
    last_fetch: u64,
}

type Fetched = Result<(Session, SourceCatalog), McpError>;
type Fetch = futures_util::future::Shared<BoxFuture<'static, Fetched>>;

#[derive(Clone)]
enum Entry {
    Ready { at: Instant, session: Session, catalog: SourceCatalog },
    Failed { at: Instant, message: String },
}

impl Entry {
    fn fresh(&self) -> bool {
        match self {
            Self::Ready { at, .. } => at.elapsed() < CATALOG_TTL,
            Self::Failed { at, .. } => at.elapsed() < FAILURE_TTL,
        }
    }

    fn known(&self) -> Result<(Session, SourceCatalog), String> {
        match self {
            Self::Ready { session, catalog, .. } => Ok((session.clone(), catalog.clone())),
            Self::Failed { message, .. } => Err(message.clone()),
        }
    }
}

/// `initialize` e `tools/list`, com o prazo total abaixo do [`LIST_TIMEOUT`] do [`Toolbox::assemble`]: o motivo guardado é o
/// daqui, e não o do prazo de fora.
async fn fetch_catalog(client: &McpClient, endpoint: &Endpoint) -> Fetched {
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
        Ok((session, catalog))
    };
    let budget = LIST_TIMEOUT.saturating_sub(Duration::from_secs(1));
    tokio::time::timeout(budget, fetched).await.unwrap_or_else(|_| {
        Err(McpError { kind: ErrorKind::Timeout, status: None, message: format!("não respondeu em {} s", budget.as_secs()) })
    })
}

impl CatalogCache {
    fn get(&self, key: &str) -> Option<Result<(Session, SourceCatalog), String>> {
        let state = self.state.lock().unwrap();
        let entry = state.entries.get(key)?;
        entry.fresh().then(|| entry.known())
    }

    pub(crate) fn invalidate(&self, key: &str) {
        let mut state = self.state.lock().unwrap();
        state.entries.remove(key);
        state.fetching.remove(key);
    }

    pub(crate) fn clear(&self) {
        let mut state = self.state.lock().unwrap();
        state.entries.clear();
        state.fetching.clear();
    }

    /// Catálogo do servidor (cache ou `initialize` + `tools/list`). O que já se sabia, vencido, vale se a consulta nova passar
    /// de [`REFRESH_WAIT`].
    pub(crate) async fn catalog(&self, client: &McpClient, key: &str, endpoint: &Endpoint) -> Fetched {
        let failed = |message| McpError { kind: ErrorKind::Transport, status: None, message };
        if let Some(cached) = self.get(key) {
            return cached.map_err(failed);
        }
        let fetch = self.fetch(client, key, endpoint);
        // Sem `await` com a trava na mão.
        let known = self.state.lock().unwrap().entries.get(key).map(Entry::known);
        let Some(known) = known else { return fetch.await };
        match tokio::time::timeout(REFRESH_WAIT, fetch).await {
            Ok(fetched) => fetched,
            Err(_) => known.map_err(failed),
        }
    }

    /// Como [`catalog`](Self::catalog), para quem vai usar a sessão: a falha antiga não responde por um servidor que pode ter
    /// voltado.
    async fn session(&self, client: &McpClient, key: &str, endpoint: &Endpoint) -> Result<Session, McpError> {
        // Só a sessão: o catálogo de um servidor grande tem centenas de KB, e isto roda a cada chamada.
        let known = match self.state.lock().unwrap().entries.get(key) {
            Some(Entry::Ready { session, .. }) => Some(session.clone()),
            _ => None,
        };
        match known {
            Some(session) => Ok(session),
            None => match self.get(key) {
                Some(cached) => cached.map(|(session, _)| session).map_err(|message| McpError { kind: ErrorKind::Transport, status: None, message }),
                None => self.fetch(client, key, endpoint).await.map(|(session, _)| session),
            },
        }
    }

    /// A consulta ao servidor, numa tarefa própria: ela termina e grava mesmo que quem pediu desista.
    fn fetch(&self, client: &McpClient, key: &str, endpoint: &Endpoint) -> Fetch {
        let mut state = self.state.lock().unwrap();
        if let Some((_, running)) = state.fetching.get(key) {
            return running.clone();
        }
        state.last_fetch += 1;
        let (cache, number) = (self.clone(), state.last_fetch);
        let (client, name, endpoint) = (client.clone(), key.to_owned(), endpoint.clone());
        let run = tokio::spawn(async move {
            let fetched = fetch_catalog(&client, &endpoint).await;
            cache.store(&name, number, &fetched);
            fetched
        });
        let fetch: BoxFuture<'static, Fetched> = Box::pin(async move {
            run.await.unwrap_or_else(|e| Err(McpError { kind: ErrorKind::Transport, status: None, message: format!("a consulta caiu: {e}") }))
        });
        let fetch = futures_util::FutureExt::shared(fetch);
        state.fetching.insert(key.to_owned(), (number, fetch.clone()));
        fetch
    }

    fn store(&self, key: &str, number: u64, fetched: &Fetched) {
        let mut state = self.state.lock().unwrap();
        if state.fetching.get(key).is_none_or(|(current, _)| *current != number) {
            return;
        }
        state.fetching.remove(key);
        let entry = match fetched {
            Ok((session, catalog)) => Entry::Ready { at: Instant::now(), session: session.clone(), catalog: catalog.clone() },
            // Sem a variável do token ou com credencial recusada (401/403): não guarda falha em cache,
            // para a tentativa seguinte com o segredo novo funcionar na hora.
            Err(e) if e.kind == ErrorKind::MissingToken || matches!(e.status, Some(401 | 403)) => {
                state.entries.remove(key);
                return;
            }
            Err(e) => Entry::Failed { at: Instant::now(), message: e.message.clone() },
        };
        state.entries.insert(key.to_owned(), entry);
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
            let session = self.session(client, key, endpoint).await?;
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

    /// `resources/read` na sessão guardada (para MCP Apps `ui://`).
    pub(crate) async fn read_resource(
        &self,
        client: &McpClient,
        key: &str,
        endpoint: &Endpoint,
        uri: &str,
    ) -> Result<Value, McpError> {
        let params = json!({ "uri": uri });
        for attempt in 0..2 {
            let session = self.session(client, key, endpoint).await?;
            match client.request(endpoint, &session, "resources/read", params.clone(), LIST_TIMEOUT).await {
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

    /// Dois presets antigos podem dar o mesmo nome a servidores diferentes.
    fn scope(&self) -> String {
        self.key.clone()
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

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
        Box::pin(async move {
            let r = &self.registry;
            Ok(r.cache.call(&r.client, &self.key, &self.endpoint, tool, arguments).await?)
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

/// O que decide se um plugin atende a tarefa: o projeto dela e se ela tem preset (`Host::authorize_tools`).
pub(crate) fn plugin_scope(context: &Value) -> String {
    format!("{} {}", context["project_id"], context["preset_id"].is_null())
}

impl ToolSource for PluginTools {
    fn id(&self) -> String {
        format!("plugin:{}", self.id)
    }

    fn scope(&self) -> String {
        plugin_scope(&self.context)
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

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
        Box::pin(self.hosts.call_tool(&self.id, tool, arguments, &self.context))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_client::{Mode, env_with, fake_server};

    #[test]
    fn a_interface_so_chama_o_que_a_fonte_oferece_a_ela() {
        let tool = |name: &str, visibility: Value| json!({ "name": name, "_meta": { "ui": { "visibility": visibility } } });
        let tools = [json!({ "name": "comum" }), tool("so_app", json!(["app"])), tool("as_duas", json!(["model", "app"])), tool("so_modelo", json!(["model"]))];
        for name in ["comum", "so_app", "as_duas"] {
            assert!(app_may_call(&tools, name), "{name}");
        }
        assert!(!app_may_call(&tools, "so_modelo") && !app_may_call(&tools, "inventada"));
        assert!(is_app_only(&tools[1]) && !is_app_only(&tools[0]) && !is_app_only(&tools[2]), "o agent não vê a que é só da interface");
    }

    #[test]
    fn o_meta_de_interface_guarda_so_o_endereco_valido_e_a_visibilidade() {
        let schema = json!({ "type": "object" });
        let of = |meta: Value| sanitize(&json!({ "name": "t", "inputSchema": schema, "_meta": meta }), "t").unwrap();
        let both = of(json!({ "ui": { "resourceUri": "ui://app/tela.html", "visibility": ["app", "app", "outro"], "extra": 1 }, "fora": true }));
        assert_eq!(both["_meta"], json!({ "ui": { "resourceUri": "ui://app/tela.html", "visibility": ["app"] } }));
        assert_eq!(of(json!({ "ui/resourceUri": "ui://app/antigo.html" }))["_meta"]["ui"]["resourceUri"], "ui://app/antigo.html");
        // Com o endereço recusado, a ferramenta continua só da interface.
        let bad = of(json!({ "ui": { "resourceUri": "https://site/tela.html", "visibility": ["app"] } }));
        assert_eq!(bad["_meta"], json!({ "ui": { "visibility": ["app"] } }));
        assert!(is_app_only(&bad));
        assert!(of(json!({ "ui": { "resourceUri": "ui://app/../x" } })).get("_meta").is_none());
    }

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
        fn call<'a>(&'a self, tool: &'a str, _: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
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
        // As 64 primeiras, na ordem da fonte, e uma entrada só com o total do resto.
        let first: Vec<String> = (0..MAX_TOOLS_PER_SOURCE).map(|i| format!("a__t{i}")).collect();
        assert_eq!(names(&toolbox), first);
        assert_eq!(toolbox.skipped.len(), 1, "{:?}", toolbox.skipped);
        let over = &toolbox.skipped[0];
        assert_eq!((over.source.as_str(), &over.tool), ("mcp:a", &None));
        assert_eq!(over.reason, "a fonte passou de 128 ferramentas; excluídas: 5");
        assert!(toolbox.call("a__t128", &json!({})).await.is_none());
        let result = toolbox.call("a__t0", &json!({})).await.unwrap();
        assert_eq!(result["isError"], true);
        assert!(result["content"][0]["text"].as_str().unwrap().contains("passou do limite"));
        assert_eq!((result.outcome, result.bytes > MAX_RESULT_BYTES as u64), (ToolOutcome::TooLarge, true));
    }

    /// Fonte que falha com `Err` ou oferece `Ok` ferramentas, para os avisos do log.
    struct Flaky {
        id: &'static str,
        scope: &'static str,
        answer: Result<usize, &'static str>,
    }

    impl ToolSource for Flaky {
        fn id(&self) -> String {
            self.id.into()
        }
        fn scope(&self) -> String {
            self.scope.into()
        }
        fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
            let answer = self.answer.map_err(str::to_owned).map(|total| SourceCatalog {
                tools: (0..total).map(|i| json!({ "name": format!("t{i}") })).collect(),
                ..Default::default()
            });
            Box::pin(async move { answer })
        }
        fn call<'a>(&'a self, _: &'a str, _: &'a Value) -> BoxFuture<'a, Result<Value, CallError>> {
            Box::pin(async { Err("sem chamada".into()) })
        }
    }

    /// Monta com uma fonte só e devolve o que foi para o log.
    async fn logged(notices: &Notices, id: &'static str, scope: &'static str, answer: Result<usize, &'static str>) -> Vec<String> {
        let toolbox = Toolbox::assemble_with(vec![Box::new(Flaky { id, scope, answer })], notices).await;
        // O log cala a repetição; a tarefa continua vendo o motivo em toda montagem.
        assert_eq!(toolbox.skipped.is_empty(), matches!(answer, Ok(total) if total <= MAX_TOOLS_PER_SOURCE));
        std::mem::take(&mut *notices.log.lock().unwrap())
    }

    #[tokio::test]
    async fn o_mesmo_motivo_e_avisado_uma_vez_ate_mudar_ou_a_fonte_voltar() {
        let notices = Notices::default();
        let down = "mcp:a: ferramentas indisponíveis: fora do ar";
        assert_eq!(logged(&notices, "mcp:a", "", Err("fora do ar")).await, [down]);
        for _ in 0..3 {
            assert!(logged(&notices, "mcp:a", "", Err("fora do ar")).await.is_empty());
        }
        assert_eq!(logged(&notices, "mcp:a", "", Err("sem login")).await, ["mcp:a: ferramentas indisponíveis: sem login"]);
        assert_eq!(logged(&notices, "mcp:a", "", Ok(1)).await, ["mcp:a: voltou"]);
        assert!(logged(&notices, "mcp:a", "", Ok(1)).await.is_empty(), "a volta é registrada uma vez");
        assert_eq!(logged(&notices, "mcp:a", "", Err("fora do ar")).await, [down], "caiu de novo");

        // O teto de ferramentas: uma vez, e de novo só quando o total muda.
        let over = |n: usize| [format!("mcp:b: a fonte passou de 128 ferramentas; excluídas: {n}")];
        assert!(logged(&notices, "mcp:b", "", Ok(92)).await.is_empty(), "um servidor grande entra inteiro");
        assert_eq!(logged(&notices, "mcp:b", "", Ok(134)).await, over(6));
        assert!(logged(&notices, "mcp:b", "", Ok(134)).await.is_empty());
        assert_eq!(logged(&notices, "mcp:b", "", Ok(135)).await, over(7));
        assert!(logged(&notices, "mcp:b", "", Ok(128)).await.is_empty());
        assert_eq!(logged(&notices, "mcp:b", "", Ok(135)).await, over(7));
    }

    #[tokio::test]
    async fn avisos_nao_misturam_escopos_nem_crescem_sem_limite() {
        let notices = Notices::default();
        // A mesma fonte falha num projeto e atende outro: um não apaga o aviso do outro.
        assert_eq!(logged(&notices, "plugin:x", "projeto 1", Err("sem preset")).await.len(), 1);
        for _ in 0..3 {
            assert!(logged(&notices, "plugin:x", "projeto 2", Ok(1)).await.is_empty());
            assert!(logged(&notices, "plugin:x", "projeto 1", Err("sem preset")).await.is_empty());
        }

        // Nomes repetidos dependem das outras fontes da tarefa: com e sem elas, também não alternam.
        let both = || vec![fixed("a", None, json!([{ "name": "ler" }])), fixed("b", None, json!([{ "name": "ler" }]))];
        Toolbox::assemble_with(both(), &notices).await;
        for _ in 0..3 {
            Toolbox::assemble_with(vec![fixed("b", None, json!([{ "name": "ler" }]))], &notices).await;
            Toolbox::assemble_with(both(), &notices).await;
        }
        assert_eq!(*notices.log.lock().unwrap(), ["b: ferramentas com nome já usado por outra fonte descartadas: ler"]);

        for key in 0..MAX_NOTICES as u64 * 2 {
            notices.update(key, Some("motivo"));
        }
        assert_eq!(notices.given.lock().unwrap().len(), MAX_NOTICES);
        assert_eq!(notices.update(MAX_NOTICES as u64 * 2 - 1, Some("motivo")), Change::Same, "sai o mais antigo");
        assert_eq!(notices.update(0, Some("motivo")), Change::New);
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

    /// Um servidor que aceita a conexão e nunca responde, com a conta de quantas recebeu.
    async fn mute_server() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = seen.clone();
        tokio::spawn(async move {
            let mut open = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                open.push(socket);
            }
        });
        (url, seen)
    }

    #[tokio::test]
    async fn a_chamada_so_consulta_quem_pode_ser_dono_do_nome() {
        let (url, seen) = mute_server().await;
        let registry = Arc::new(McpServers::default());
        let sources = || -> Vec<Box<dyn ToolSource>> {
            vec![
                Box::new(PlanSource),
                Box::new(HttpServer::new(registry.clone(), server("mudo", &url, None)).unwrap()),
                fixed("mcp:jira", Some("jira"), json!([{ "name": "ler" }])),
                fixed("mcp:jira_2", Some("jira_2"), json!([{ "name": "ler" }])),
            ]
        };
        let ids = |name: &str| owners(sources(), name).iter().map(|s| s.id()).collect::<Vec<_>>();
        assert_eq!(ids("update_plan"), ["plan"]);
        assert_eq!(ids("jira__ler"), ["plan", "mcp:jira"]);
        assert_eq!(ids("jira_2__ler"), ["plan", "mcp:jira_2"]);
        assert_eq!(ids("mudo__x"), ["plan", "mcp:mudo"]);

        let started = Instant::now();
        let toolbox = Toolbox::assemble(owners(sources(), "update_plan")).await;
        assert!(toolbox.route("update_plan").is_some() && started.elapsed() < Duration::from_secs(1));
        assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 0, "o servidor mudo nem foi procurado");
    }

    #[tokio::test]
    async fn o_que_ja_se_sabe_responde_enquanto_a_consulta_nova_demora() {
        let (url, seen) = mute_server().await;
        let count = || seen.load(std::sync::atomic::Ordering::SeqCst);
        let (cache, client) = (CatalogCache::default(), McpClient::default());
        let endpoint = Endpoint { url, auth: Auth::None, label: "teste".into() };
        let old = Instant::now().checked_sub(CATALOG_TTL).unwrap();
        let put = |entry| cache.state.lock().unwrap().entries.insert("k".into(), entry);

        put(Entry::Failed { at: old, message: "fora do ar".into() });
        let started = Instant::now();
        assert_eq!(cache.catalog(&client, "k", &endpoint).await.unwrap_err().message, "fora do ar");
        assert!(started.elapsed() < REFRESH_WAIT * 3, "{:?}", started.elapsed());
        // Quem chega no meio espera a mesma consulta.
        assert!(cache.catalog(&client, "k", &endpoint).await.is_err());
        assert_eq!(count(), 1);

        let catalog = SourceCatalog { tools: vec![json!({ "name": "ler" })], ..Default::default() };
        put(Entry::Ready { at: old, session: Session::default(), catalog });
        assert_eq!(cache.catalog(&client, "k", &endpoint).await.unwrap().1.tools.len(), 1, "o catálogo vencido ainda serve");

        // Esquecida no meio, a consulta não grava, e a próxima começa outra.
        cache.invalidate("k");
        cache.store("k", 1, &Ok((Session::default(), SourceCatalog::default())));
        assert!(cache.state.lock().unwrap().entries.is_empty());
        drop(cache.fetch(&client, "k", &endpoint));
        assert_eq!(cache.state.lock().unwrap().last_fetch, 2);
    }

    #[tokio::test]
    async fn a_consulta_que_passou_da_espera_termina_e_vale_para_a_proxima() {
        let (url, _) = fake_server(Mode::Sse, None, json!([{ "name": "ler" }])).await;
        let (cache, client) = (CatalogCache::default(), McpClient::default());
        let endpoint = Endpoint { url, auth: Auth::None, label: "teste".into() };
        // Quem pediu desiste na hora: a consulta segue sozinha.
        drop(cache.fetch(&client, "k", &endpoint));
        tokio::time::timeout(Duration::from_secs(5), async {
            while cache.get("k").is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a consulta não terminou");
        assert_eq!(cache.get("k").unwrap().unwrap().1.tools.len(), 1);
        assert!(cache.state.lock().unwrap().fetching.is_empty());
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
