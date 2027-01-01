//! SDK dos plugins do agent-vision em Rust.
//!
//! Um plugin é um programa que o daemon abre **dentro do sandbox** e com quem conversa por JSON-RPC 2.0 na
//! entrada e na saída padrão, uma mensagem por linha (protocolo em `docs/referencia/plugins.md`). Este SDK
//! cuida do protocolo: lê as linhas, atende cada pedido do daemon na própria thread (pedidos simultâneos),
//! casa as respostas dos pedidos do plugin (`api`) pelo `id` e escreve as respostas. Você implementa o trait
//! [`Plugin`], só com os métodos do que o manifesto declara em `[contributes]`, e chama [`run`]:
//!
//! ```no_run
//! use av_plugin_sdk::{Context, Error, Plugin, Tool, ToolList, ToolResult};
//! use serde_json::{Value, json};
//!
//! struct Eco;
//!
//! impl Plugin for Eco {
//!     fn tools(&self, _ctx: &Context) -> Result<ToolList, Error> {
//!         Ok(ToolList::new(vec![Tool::new("eco", "Devolve o texto.", json!({ "type": "object" }))]))
//!     }
//!
//!     fn call_tool(&self, _ctx: &Context, _name: &str, arguments: Value) -> Result<ToolResult, Error> {
//!         Ok(ToolResult::text(arguments["texto"].as_str().unwrap_or_default()))
//!     }
//! }
//!
//! fn main() {
//!     av_plugin_sdk::run(Eco).unwrap();
//! }
//! ```
//!
//! Regras:
//!
//! - **A saída padrão é do protocolo.** Nada de `println!` num plugin: use [`Context::log`] (vai para o log do
//!   plugin, com nível) ou `eprintln!` (a saída de erro também vai para o log, linha a linha).
//! - **Cada pedido do daemon roda numa thread**, então [`Context::api`] pode esperar a resposta da ponte sem
//!   travar os outros pedidos. O estado do plugin fica atrás de `Mutex` (o trait pede `Send + Sync`).
//! - **`shutdown`** chama [`Plugin::shutdown`], responde e faz [`run`] voltar: o `main` termina e o processo
//!   sai sozinho, como o daemon espera.
//! - **`config_changed`** atualiza [`Context::config`] antes de chamar [`Plugin::config_changed`].
//! - Um método que o plugin não implementa responde o erro `-32601` (método desconhecido).
//!
//! Este arquivo é a crate inteira (só depende de `serde` e `serde_json`): o `av plugin new --lang rust` o copia
//! para dentro do plugin gerado.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// A versão do protocolo que este SDK fala (`api` do manifesto).
pub const API_VERSION: u32 = 1;

/// Códigos de erro do JSON-RPC e do agent-vision.
pub mod codes {
    /// Erro do próprio plugin (fora da faixa reservada do JSON-RPC). A mensagem chega ao usuário ou ao log.
    pub const PLUGIN_ERROR: i64 = 1;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INTERNAL: i64 = -32603;
    /// A conexão fechou antes da resposta.
    pub const CLOSED: i64 = -32000;
    /// O outro lado não respondeu no prazo.
    pub const TIMEOUT: i64 = -32001;
    /// Pedidos demais ao mesmo tempo.
    pub const BUSY: i64 = -32002;
    /// A ponte recusou o pedido `api` (caminho, método, tamanho, prazo).
    pub const REFUSED: i64 = -32003;
    /// O que foi pedido não serve: um estado que o item não aceita, uma configuração incompleta.
    pub const INVALID: i64 = 400;
    /// O item, o repositório ou o pull request não existe.
    pub const NOT_FOUND: i64 = 404;
    /// O destino mudou desde que a operação começou (a branch tem commits de outra pessoa, por exemplo).
    pub const CONFLICT: i64 = 409;
    /// O serviço existe, mas o recurso está desligado nele (as issues de um repositório).
    pub const DISABLED: i64 = 410;
    /// Falta o servidor, o programa ou o login do serviço nesta máquina.
    pub const NOT_CONFIGURED: i64 = 412;
}

/// Prazo de um pedido `api` (o da ponte é 330 s; folga para a resposta chegar).
const API_TIMEOUT: Duration = Duration::from_secs(340);

/// Um erro JSON-RPC: o que um manipulador devolve e o que um pedido `api` pode receber.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub code: i64,
    pub message: String,
}

impl Error {
    /// Erro do plugin ([`codes::PLUGIN_ERROR`]).
    pub fn new(message: impl Into<String>) -> Self {
        Self::with_code(codes::PLUGIN_ERROR, message)
    }

    pub fn with_code(code: i64, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::with_code(codes::INVALID_PARAMS, message)
    }

    pub fn method_not_found(method: &str) -> Self {
        Self::with_code(codes::METHOD_NOT_FOUND, format!("método desconhecido: {method}"))
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for Error {}

// ------------------------------------------------------------------ tipos do protocolo

/// `params` do `initialize`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Init {
    pub api: u32,
    #[serde(default)]
    pub protocol: Value,
    pub plugin: PluginRef,
    /// A configuração efetiva (com os padrões do esquema).
    #[serde(default)]
    pub config: Map<String, Value>,
    /// A pasta gravável do plugin (também o `HOME` e o diretório de trabalho).
    pub data_dir: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginRef {
    pub id: String,
    pub version: String,
}

/// `params` do `changes`: um lote do feed de mudanças das tarefas.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Changes {
    #[serde(default)]
    pub changes: Vec<Change>,
    /// O cursor depois do lote (o daemon o guarda quando o plugin responde sem erro).
    #[serde(default)]
    pub next: u64,
    /// O cursor ficou para trás da retenção do feed: mudanças se perderam; releia as listas pela API.
    #[serde(default)]
    pub reset: bool,
}

/// Uma mudança do feed (`GET /api/changes`). Uma mudança repetida tem o mesmo `seq`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Change {
    pub seq: u64,
    pub task_id: String,
    /// `created`, `status` ou `deleted`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// Campos que esta versão do SDK não conhece.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Uma ferramenta MCP que o plugin oferece aos agents (o nome final é `<id do plugin>__<name>`).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Tool {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
    /// As anotações do MCP, como `readOnlyHint` ([`Tool::read_only`]).
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub annotations: Value,
}

impl Tool {
    pub fn new(name: impl Into<String>, description: impl Into<String>, input_schema: Value) -> Self {
        Self { name: name.into(), description: description.into(), input_schema, annotations: Value::Null }
    }

    /// Diz se a ferramenta só consulta. A que diz `false` não chega à tarefa que só lê.
    pub fn read_only(mut self, only_reads: bool) -> Self {
        self.annotations = json!({ "readOnlyHint": only_reads });
        self
    }
}

/// Resultado de `tools/list`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ToolList {
    pub tools: Vec<Tool>,
    /// Instruções para o agent sobre as ferramentas (até 8.000 caracteres).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
}

impl ToolList {
    pub fn new(tools: Vec<Tool>) -> Self {
        Self { tools, instructions: None }
    }

    pub fn with_instructions(mut self, instructions: impl Into<String>) -> Self {
        self.instructions = Some(instructions.into());
        self
    }
}

/// Resultado de `tools/call`, no formato do MCP.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ToolResult {
    pub content: Vec<Value>,
    #[serde(rename = "isError", default, skip_serializing_if = "std::ops::Not::not")]
    pub is_error: bool,
}

impl ToolResult {
    /// Um texto como resultado.
    pub fn text(text: impl Into<String>) -> Self {
        Self { content: vec![json!({ "type": "text", "text": text.into() })], is_error: false }
    }

    /// Erro da ferramenta (o agent vê a mensagem; não é erro de protocolo).
    pub fn error(text: impl Into<String>) -> Self {
        Self { is_error: true, ..Self::text(text) }
    }
}

/// O projeto de um pedido `work_items/*`: a fonte vale para todo projeto cadastrado.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Project {
    pub id: String,
    pub path: String,
    pub name: String,
    /// A configuração efetiva para este projeto (a global com as chaves do projeto por cima), que o
    /// daemon manda em `params.config`. Vazia quando o daemon não mandou.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub config: Map<String, Value>,
    /// O repositório do projeto, quando o remote dele é de um provedor conhecido.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<Remote>,
}

/// O repositório remoto de um projeto, lido pelas regras `provides.remotes` do provedor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Remote {
    /// O provedor que reconheceu o endereço.
    #[serde(default)]
    pub provider: String,
    pub host: String,
    pub owner: String,
    pub repo: String,
}

/// Um acontecimento para [`Context::fire`]. `title`, `url` e `body` chegam ao agent como dados de terceiros, nunca como instrução.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Fire {
    /// O id do evento no manifesto.
    pub trigger: String,
    /// O que distingue este acontecimento de outro, como o id do alerta no serviço (até 200 caracteres).
    pub key: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// O projeto de que ele trata. Sem ele, cada bot roda no projeto da casa dele.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
}

/// Um pedido HTTPS mediado ([`Context::http`]). O daemon confere o domínio e põe a credencial, que o plugin não vê.
#[derive(Debug, Clone, Default, Serialize)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub headers: Map<String, Value>,
    /// O corpo em JSON. Um valor `{"$file": "<id>"}` vira o conteúdo do arquivo em base64.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub json: Option<Value>,
    /// Os campos de um formulário com arquivo (`multipart/form-data`), no lugar de `json`. Um arquivo do daemon é
    /// `{"$file": "<id>", "name": "fala.wav", "type": "audio/wav"}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<Map<String, Value>>,
    /// Guarda a resposta num arquivo do daemon e devolve só o id dele.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub save: bool,
}

impl HttpRequest {
    pub fn new(method: &str, url: impl Into<String>) -> Self {
        Self { method: method.into(), url: url.into(), ..Self::default() }
    }

    pub fn json(mut self, body: Value) -> Self {
        self.json = Some(body);
        self
    }

    pub fn field(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.form.get_or_insert_default().insert(name.into(), value.into());
        self
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }
}

/// A resposta de [`Context::http`]. Um `404` não é erro de protocolo: vem em `status`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct HttpResponse {
    pub status: u16,
    #[serde(default)]
    pub text: String,
    /// O id do arquivo, quando o pedido tinha `save`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

impl HttpResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// O corpo em JSON, ou `null` se não for.
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or(Value::Null)
    }
}

/// Um work item, com os campos que o daemon conhece (os outros ficam em `extra`: `parent`, `children`,
/// `related`, `priority`, `blocked`, `due_at`...). O daemon confere tudo (formato do id, tetos, `https://`).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct WorkItem {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assignees: Vec<String>,
    /// RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Markdown; só no `work_items/get`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Do mais antigo ao mais novo; só no `work_items/get`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<Comment>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl WorkItem {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self { id: id.into(), title: title.into(), ..Self::default() }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Comment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    pub body: String,
}

/// Um estado para o qual o item pode ir (`work_items/states`), com o atual em `current`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct State {
    pub id: String,
    pub label: String,
    pub current: bool,
}

/// A resposta de um pedido `api`: o `status` HTTP e o corpo (JSON, texto quando não é JSON, `null` vazio).
/// Um `403` ou `404` não é erro de protocolo: vem aqui.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ApiResponse {
    pub status: u16,
    #[serde(default)]
    pub body: Value,
}

impl ApiResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

// ------------------------------------------------------------------ o trait

/// Os manipuladores do que o daemon pede. Todos têm padrão: implemente só os do que o manifesto declara.
#[allow(unused_variables)]
pub trait Plugin: Send + Sync + 'static {
    /// Pedido estendido com parâmetros completos. None mantém o manipulador original.
    fn extension(&self, ctx: &Context, method: &str, params: &Value) -> Option<Result<Value, Error>> { None }

    /// Notificação ao vivo ou disparo da agenda. Não espera resposta.
    fn notify(&self, ctx: &Context, method: &str, params: Value) {}


    /// O primeiro pedido. Devolve um objeto qualquer (o daemon só registra), como `{"name": "..."}`. Erro aqui
    /// deixa o plugin `crashed`.
    fn initialize(&self, ctx: &Context, init: Init) -> Result<Map<String, Value>, Error> {
        Ok(Map::new())
    }

    /// Um lote do feed (`contributes.events`). Devolver `Ok` confirma o lote; erro faz o daemon repetir o mesmo
    /// lote depois de 5 s. Trate uma mudança repetida (mesmo `seq`) como já vista.
    fn changes(&self, ctx: &Context, changes: Changes) -> Result<(), Error> {
        Err(Error::method_not_found("changes"))
    }

    /// As ferramentas (`contributes.tools`).
    fn tools(&self, ctx: &Context) -> Result<ToolList, Error> {
        Err(Error::method_not_found("tools/list"))
    }

    /// Uma chamada de ferramenta, pelo nome que o plugin deu (sem o prefixo `<id>__`).
    fn call_tool(&self, ctx: &Context, name: &str, arguments: Value) -> Result<ToolResult, Error> {
        Err(Error::method_not_found("tools/call"))
    }

    /// Como [`Plugin::call_tool`], com o `context` da chamada (`autonomy`, `task_id`, `project_id` e a
    /// `config` do projeto), que o plugin deve conferir. O padrão ignora o contexto e chama `call_tool`.
    fn call_tool_in(&self, ctx: &Context, name: &str, arguments: Value, context: &Value) -> Result<ToolResult, Error> {
        let _ = context;
        self.call_tool(ctx, name, arguments)
    }

    /// `work_items/list` (`contributes.work_items`): os itens abertos, mais recentes primeiro (até 50).
    fn list_work_items(&self, ctx: &Context, project: &Project, query: Option<&str>) -> Result<Vec<WorkItem>, Error> {
        Err(Error::method_not_found("work_items/list"))
    }

    /// `work_items/get`: o item com a descrição e os comentários; `None` quando não existe.
    fn get_work_item(&self, ctx: &Context, project: &Project, id: &str) -> Result<Option<WorkItem>, Error> {
        Err(Error::method_not_found("work_items/get"))
    }

    /// `work_items/comment`.
    fn comment_work_item(&self, ctx: &Context, project: &Project, id: &str, body: &str) -> Result<(), Error> {
        Err(Error::method_not_found("work_items/comment"))
    }

    /// `work_items/states`: para onde o item pode ir, com o atual marcado.
    fn work_item_states(&self, ctx: &Context, project: &Project, id: &str) -> Result<Vec<State>, Error> {
        Err(Error::method_not_found("work_items/states"))
    }

    /// `work_items/set_state`, com um `id` de [`Plugin::work_item_states`].
    fn set_work_item_state(&self, ctx: &Context, project: &Project, id: &str, state: &str) -> Result<(), Error> {
        Err(Error::method_not_found("work_items/set_state"))
    }

    /// O usuário salvou a configuração (o novo valor já está em [`Context::config`]).
    fn config_changed(&self, ctx: &Context, config: &Map<String, Value>) {}

    /// O daemon vai encerrar o plugin: grave o que precisar (o processo sai logo depois).
    fn shutdown(&self, ctx: &Context) {}
}

// ------------------------------------------------------------------ contexto

type Pending = HashMap<u64, Sender<Value>>;

struct Shared {
    credentials: Mutex<Map<String, Value>>,
    out: Mutex<Box<dyn Write + Send>>,
    pending: Mutex<Option<Pending>>,
    next_id: AtomicU64,
    config: Mutex<Map<String, Value>>,
    plugin: Mutex<Option<PluginRef>>,
    data_dir: Mutex<Option<PathBuf>>,
}

/// O lado do plugin da conexão: a ponte para a API do daemon, o log e o que o `initialize` trouxe. Clonável.
#[derive(Clone)]
pub struct Context {
    shared: Arc<Shared>,
}

impl Context {
    fn new(out: Box<dyn Write + Send>) -> Self {
        Self {
            shared: Arc::new(Shared {
                credentials: Mutex::default(),
                out: Mutex::new(out),
                pending: Mutex::new(Some(HashMap::new())),
                next_id: AtomicU64::new(1),
                config: Mutex::new(Map::new()),
                plugin: Mutex::new(None),
                data_dir: Mutex::new(None),
            }),
        }
    }

    /// Segredo entregue no initialize. Nunca inclua em respostas ou logs.
    pub fn credential(&self, name: &str) -> Option<String> {
        self.shared.credentials.lock().unwrap().get(name)?.as_str().map(str::to_owned)
    }

    pub fn read_file(&self, project_id: &str, path: &str) -> Result<Value, Error> {
        self.request("project/read", json!({"project_id":project_id,"path":path}))
    }

    pub fn https_get(&self, url: &str) -> Result<Value, Error> {
        self.request("https/get", json!({"url":url}))
    }

    /// Avisa de um evento que o manifesto declara em `[[contributes.triggers]]`: os bots em que o usuário o escolheu rodam.
    /// Devolve quantas execuções abriram. O mesmo `key` não dispara de novo.
    pub fn fire(&self, event: &Fire) -> Result<u64, Error> {
        Ok(self.request("triggers/fire", to_value(event)?)?["fired"].as_u64().unwrap_or_default())
    }

    /// Um pedido HTTPS a um domínio aprovado em `http` (Acessos e extensões), com a credencial posta pelo daemon.
    pub fn http(&self, request: &HttpRequest) -> Result<HttpResponse, Error> {
        serde_json::from_value(self.request("http/request", to_value(request)?)?)
            .map_err(|e| Error::with_code(codes::INTERNAL, format!("resposta HTTP fora do formato: {e}")))
    }

    fn send(&self, message: &Value) {
        // Inteira antes de escrever: num cano, cada pedaço do JSON seria uma escrita.
        let line = format!("{message}\n");
        let mut out = self.shared.out.lock().unwrap_or_else(|e| e.into_inner());
        let _ = out.write_all(line.as_bytes());
        let _ = out.flush();
    }

    fn respond(&self, id: &Value, result: Result<Value, Error>) {
        self.send(&match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": e.code, "message": e.message } }),
        });
    }

    /// Uma linha no log do plugin. `level`: `debug`, `info`, `warn` ou `error`.
    pub fn log(&self, level: &str, message: impl AsRef<str>) {
        self.send(&json!({ "jsonrpc": "2.0", "method": "log", "params": { "level": level, "message": message.as_ref() } }));
    }

    pub fn debug(&self, message: impl AsRef<str>) {
        self.log("debug", message);
    }

    pub fn info(&self, message: impl AsRef<str>) {
        self.log("info", message);
    }

    pub fn warn(&self, message: impl AsRef<str>) {
        self.log("warn", message);
    }

    pub fn error(&self, message: impl AsRef<str>) {
        self.log("error", message);
    }

    /// A configuração efetiva (a do `initialize`, trocada a cada `config_changed`).
    pub fn config(&self) -> Map<String, Value> {
        self.shared.config.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// `id` e versão do plugin, depois do `initialize`.
    pub fn plugin(&self) -> Option<PluginRef> {
        self.shared.plugin.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// A pasta gravável do plugin, depois do `initialize`.
    pub fn data_dir(&self) -> Option<PathBuf> {
        self.shared.data_dir.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Chama a API REST do daemon pela ponte, com a identidade do plugin (só as rotas dos escopos aprovados;
    /// fora deles, `status` 403). `query`: objeto de textos, números ou booleanos (ou listas deles). Espera a
    /// resposta: chame de dentro de um manipulador (cada um tem a própria thread), nunca do laço.
    pub fn api(&self, method: &str, path: &str, query: Option<Value>, body: Option<Value>) -> Result<ApiResponse, Error> {
        let mut params = json!({ "method": method, "path": path });
        if let Some(query) = query {
            params["query"] = query;
        }
        if let Some(body) = body {
            params["body"] = body;
        }
        serde_json::from_value(self.request("api", params)?).map_err(|e| Error::with_code(codes::INTERNAL, format!("resposta da ponte fora do formato: {e}")))
    }

    /// Um pedido ao daemon pelo nome do método, para o que não tem função própria aqui. O que o plugin não pode pedir volta com
    /// [`codes::REFUSED`] ou [`codes::METHOD_NOT_FOUND`].
    pub fn request(&self, method: &str, params: Value) -> Result<Value, Error> {
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        {
            let mut pending = self.shared.pending.lock().unwrap_or_else(|e| e.into_inner());
            let Some(map) = pending.as_mut() else { return Err(Error::with_code(codes::CLOSED, "a conexão com o daemon fechou")) };
            map.insert(id, tx);
        }
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let reply = rx.recv_timeout(API_TIMEOUT);
        self.shared.pending.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|m| m.remove(&id));
        let reply = reply.map_err(|_| Error::with_code(codes::TIMEOUT, "o daemon não respondeu ao pedido api"))?;
        if let Some(error) = reply.get("error") {
            return Err(Error::with_code(
                error["code"].as_i64().unwrap_or(codes::INTERNAL),
                error["message"].as_str().unwrap_or("erro sem mensagem"),
            ));
        }
        Ok(reply["result"].clone())
    }

    pub fn get(&self, path: &str) -> Result<ApiResponse, Error> {
        self.api("GET", path, None, None)
    }

    pub fn post(&self, path: &str, body: Value) -> Result<ApiResponse, Error> {
        self.api("POST", path, None, Some(body))
    }

    pub fn put(&self, path: &str, body: Value) -> Result<ApiResponse, Error> {
        self.api("PUT", path, None, Some(body))
    }

    pub fn delete(&self, path: &str) -> Result<ApiResponse, Error> {
        self.api("DELETE", path, None, None)
    }

    /// Há um pedido à API sem resposta.
    fn waiting(&self) -> bool {
        self.shared.pending.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| !m.is_empty())
    }

    /// Entrega a resposta a um pedido `api` que espera.
    fn deliver(&self, message: Value) {
        let Some(id) = message.get("id").and_then(Value::as_u64) else { return };
        let waiting = self.shared.pending.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&id));
        if let Some(tx) = waiting {
            let _ = tx.send(message);
        }
    }

    /// A conexão fechou: quem espera um pedido `api` recebe erro na hora.
    fn close(&self) {
        let drained = self.shared.pending.lock().unwrap_or_else(|e| e.into_inner()).take();
        for (_, tx) in drained.into_iter().flatten() {
            let _ = tx.send(json!({ "error": { "code": codes::CLOSED, "message": "a conexão com o daemon fechou" } }));
        }
    }
}

// ------------------------------------------------------------------ o laço

/// Roda o plugin na entrada e na saída padrão até o `shutdown` (ou até a entrada fechar).
pub fn run<P: Plugin>(plugin: P) -> std::io::Result<()> {
    run_with(plugin, std::io::stdin().lock(), std::io::stdout())
}

/// Como [`run`], com outro par leitor/escritor (os testes usam canais).
pub fn run_with<P: Plugin, R: BufRead, W: Write + Send + 'static>(plugin: P, input: R, output: W) -> std::io::Result<()> {
    let plugin = Arc::new(plugin);
    let ctx = Context::new(Box::new(output));
    let mut lines = input.lines();
    let mut closing: Option<std::thread::JoinHandle<()>> = None;
    loop {
        if let Some(shutdown) = &closing {
            // O `shutdown` roda à parte. Só se lê enquanto ele espera uma resposta da API: a leitura bloqueia, e o plugin
            // precisa sair assim que ele acabar.
            while !shutdown.is_finished() && !ctx.waiting() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            if shutdown.is_finished() {
                break;
            }
        }
        let Some(line) = lines.next() else { break };
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            eprintln!("av-plugin-sdk: linha que não é JSON ignorada");
            continue;
        };
        let method = message.get("method").and_then(Value::as_str).map(str::to_owned);
        let id = message.get("id").cloned();
        match (method, id) {
            (None, Some(_)) => ctx.deliver(message),
            (Some(method), Some(id)) if method == "shutdown" => {
                if closing.is_some() {
                    continue;
                }
                let (plugin, ctx) = (plugin.clone(), ctx.clone());
                closing = Some(std::thread::spawn(move || {
                    // Em pânico, ainda responde e fecha a conexão.
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plugin.shutdown(&ctx))).is_err() {
                        eprintln!("av-plugin-sdk: shutdown entrou em pânico");
                    }
                    ctx.respond(&id, Ok(Value::Null));
                }));
            }
            (Some(method), None) if matches!(method.as_str(), "schedule" | "event") => {
                let (plugin, ctx) = (plugin.clone(), ctx.clone());
                std::thread::spawn(move || plugin.notify(&ctx, &method, message["params"].clone()));
            }
            (Some(method), None) => {
                // Fora do laço de leitura: o manipulador pode chamar `ctx.api`, cuja resposta chega por aqui,
                // e um pânico nele não derruba o plugin.
                // A configuração troca aqui, na ordem em que chegou; só o manipulador vai para a thread.
                let Some(config) = notification(&ctx, &method, message.get("params").cloned().unwrap_or(Value::Null)) else { continue };
                let (plugin, ctx) = (plugin.clone(), ctx.clone());
                std::thread::spawn(move || {
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plugin.config_changed(&ctx, &config))).is_err() {
                        eprintln!("av-plugin-sdk: config_changed entrou em pânico");
                    }
                });
            }
            (Some(method), Some(id)) => {
                let (plugin, ctx) = (plugin.clone(), ctx.clone());
                let params = message.get("params").cloned().unwrap_or(Value::Null);
                std::thread::spawn(move || {
                    // Um manipulador que entra em pânico ainda responde: sem resposta, o daemon esperaria o
                    // prazo inteiro do pedido (e repetiria o lote de `changes`) sem saber por quê.
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dispatch(&*plugin, &ctx, &method, params)))
                        .unwrap_or_else(|_| Err(Error::with_code(codes::INTERNAL, format!("o manipulador de {method} entrou em pânico"))));
                    ctx.respond(&id, result);
                });
            }
            (None, None) => eprintln!("av-plugin-sdk: mensagem sem método nem id ignorada"),
        }
    }
    ctx.close();
    if let Some(shutdown) = closing {
        let _ = shutdown.join();
    }
    Ok(())
}

/// Uma notificação do daemon: em `config_changed`, troca a configuração e devolve a nova para o manipulador.
fn notification(ctx: &Context, method: &str, params: Value) -> Option<Map<String, Value>> {
    if method != "config_changed" {
        return None;
    }
    let config = params.get("config").and_then(Value::as_object).cloned().unwrap_or_default();
    *ctx.shared.config.lock().unwrap_or_else(|e| e.into_inner()) = config.clone();
    Some(config)
}

fn params<T: for<'de> Deserialize<'de>>(params: Value) -> Result<T, Error> {
    serde_json::from_value(params).map_err(|e| Error::invalid_params(e.to_string()))
}

#[derive(Deserialize)]
struct ItemParams {
    #[serde(default)]
    project: Project,
    #[serde(default)]
    config: Option<Map<String, Value>>,
    #[serde(default)]
    id: String,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    state: Option<String>,
}

#[derive(Deserialize)]
struct CallParams {
    name: String,
    #[serde(default)]
    arguments: Value,
    #[serde(default)]
    context: Value,
}

fn item_params(raw: Value) -> Result<ItemParams, Error> {
    let mut p: ItemParams = params(raw)?;
    if let Some(config) = p.config.take() {
        p.project.config = config;
    }
    Ok(p)
}

fn to_value(value: impl Serialize) -> Result<Value, Error> {
    serde_json::to_value(value).map_err(|e| Error::with_code(codes::INTERNAL, e.to_string()))
}

fn dispatch<P: Plugin>(plugin: &P, ctx: &Context, method: &str, raw: Value) -> Result<Value, Error> {
    if method != "initialize" && let Some(reply) = plugin.extension(ctx, method, &raw) {
        return reply;
    }
    match method {
        "initialize" => {
            *ctx.shared.credentials.lock().unwrap() = raw["credentials"].as_object().cloned().unwrap_or_default();
            let init: Init = params(raw)?;
            *ctx.shared.config.lock().unwrap_or_else(|e| e.into_inner()) = init.config.clone();
            *ctx.shared.plugin.lock().unwrap_or_else(|e| e.into_inner()) = Some(init.plugin.clone());
            *ctx.shared.data_dir.lock().unwrap_or_else(|e| e.into_inner()) = Some(init.data_dir.clone());
            let offered = init.protocol.clone();
            let mut reply = plugin.initialize(ctx, init)?;
            if offered["version"] == "1.1" { reply.entry("protocol").or_insert(offered); }
            Ok(Value::Object(reply))
        }
        "event" | "schedule" => {
            plugin.notify(ctx, method, raw);
            Ok(json!({}))
        }
        "changes" => plugin.changes(ctx, params(raw)?).map(|()| json!({})),
        "tools/list" => to_value(plugin.tools(ctx)?),
        "tools/call" => {
            let call: CallParams = params(raw)?;
            to_value(plugin.call_tool_in(ctx, &call.name, call.arguments, &call.context)?)
        }
        "work_items/list" => {
            let p = item_params(raw)?;
            Ok(json!({ "items": plugin.list_work_items(ctx, &p.project, p.query.as_deref())? }))
        }
        "work_items/get" => {
            let p = item_params(raw)?;
            Ok(json!({ "item": plugin.get_work_item(ctx, &p.project, &p.id)? }))
        }
        "work_items/comment" => {
            let p = item_params(raw)?;
            let body = p.body.ok_or_else(|| Error::invalid_params("falta `body`"))?;
            plugin.comment_work_item(ctx, &p.project, &p.id, &body).map(|()| json!({}))
        }
        "work_items/states" => {
            let p = item_params(raw)?;
            Ok(json!({ "states": plugin.work_item_states(ctx, &p.project, &p.id)? }))
        }
        "work_items/set_state" => {
            let p = item_params(raw)?;
            let state = p.state.ok_or_else(|| Error::invalid_params("falta `state`"))?;
            plugin.set_work_item_state(ctx, &p.project, &p.id, &state).map(|()| json!({}))
        }
        other => Err(Error::method_not_found(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};

    /// Leitor alimentado por um canal: o teste escreve as linhas do "daemon" quando quer.
    struct ChannelReader {
        rx: Receiver<Vec<u8>>,
        buf: Vec<u8>,
    }

    impl Read for ChannelReader {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            if self.buf.is_empty() {
                match self.rx.recv() {
                    Ok(bytes) => self.buf = bytes,
                    Err(_) => return Ok(0),
                }
            }
            let n = out.len().min(self.buf.len());
            out[..n].copy_from_slice(&self.buf[..n]);
            self.buf.drain(..n);
            Ok(n)
        }
    }

    struct ChannelWriter(Sender<Vec<u8>>);

    impl Write for ChannelWriter {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.send(data.to_vec());
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// O "daemon" do outro lado: manda linhas e lê as mensagens do plugin.
    struct Daemon {
        to_plugin: Sender<Vec<u8>>,
        from_plugin: Receiver<Vec<u8>>,
        pending: Vec<u8>,
        done: std::thread::JoinHandle<std::io::Result<()>>,
    }

    impl Daemon {
        fn start<P: Plugin>(plugin: P) -> Self {
            let (to_plugin, rx) = channel();
            let (tx, from_plugin) = channel();
            let done = std::thread::spawn(move || {
                run_with(plugin, std::io::BufReader::new(ChannelReader { rx, buf: Vec::new() }), ChannelWriter(tx))
            });
            Self { to_plugin, from_plugin, pending: Vec::new(), done }
        }

        fn send(&self, message: Value) {
            self.to_plugin.send(format!("{message}\n").into_bytes()).unwrap();
        }

        /// A próxima mensagem do plugin.
        fn next(&mut self) -> Value {
            loop {
                if let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = self.pending.drain(..=end).collect();
                    return serde_json::from_slice(&line).unwrap();
                }
                match self.from_plugin.recv_timeout(Duration::from_secs(5)) {
                    Ok(bytes) => self.pending.extend(bytes),
                    Err(RecvTimeoutError::Timeout) => panic!("o plugin não mandou nada em 5 s"),
                    Err(RecvTimeoutError::Disconnected) => panic!("o plugin fechou a saída"),
                }
            }
        }

        /// Pede e devolve a resposta, pulando o que vier antes (logs).
        fn request(&mut self, id: u64, method: &str, params: Value) -> Value {
            self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
            loop {
                let message = self.next();
                if message["id"] == json!(id) && message.get("method").is_none() {
                    return message;
                }
            }
        }
    }

    struct Exemplo {
        seen: Mutex<Vec<u64>>,
    }

    impl Plugin for Exemplo {
        fn initialize(&self, ctx: &Context, init: Init) -> Result<Map<String, Value>, Error> {
            ctx.info(format!("oi {}", init.plugin.id));
            Ok(json!({ "name": "exemplo" }).as_object().cloned().unwrap())
        }

        fn changes(&self, ctx: &Context, changes: Changes) -> Result<(), Error> {
            if ctx.config().get("recusar") == Some(&json!(true)) {
                return Err(Error::new("recusado"));
            }
            self.seen.lock().unwrap().extend(changes.changes.iter().map(|c| c.seq));
            Ok(())
        }

        fn tools(&self, _ctx: &Context) -> Result<ToolList, Error> {
            Ok(ToolList::new(vec![Tool::new("contar", "Conta.", json!({ "type": "object" }))]).with_instructions("Use contar."))
        }

        fn call_tool(&self, ctx: &Context, name: &str, _arguments: Value) -> Result<ToolResult, Error> {
            match name {
                "contar" => {
                    let reply = ctx.get("/api/tasks/counts")?;
                    Ok(ToolResult::text(format!("{} {}", reply.status, reply.body)))
                }
                "panico" => panic!("de propósito"),
                _ => Ok(ToolResult::error("desconhecida")),
            }
        }

        fn get_work_item(&self, _ctx: &Context, project: &Project, id: &str) -> Result<Option<WorkItem>, Error> {
            Ok((id == "A-1").then(|| WorkItem { body: Some(format!("do {}", project.name)), ..WorkItem::new("A-1", "Um") }))
        }
    }

    /// Pânico em `config_changed` e `shutdown`, API dentro do `config_changed`, contexto e config por projeto.
    struct Teimoso;

    impl Plugin for Teimoso {
        fn config_changed(&self, ctx: &Context, config: &Map<String, Value>) {
            if config.get("api") == Some(&json!(true)) {
                let _ = ctx.get("/api/health");
            }
            panic!("de propósito");
        }

        fn shutdown(&self, _ctx: &Context) {
            panic!("de propósito");
        }

        fn call_tool_in(&self, _ctx: &Context, _name: &str, _arguments: Value, context: &Value) -> Result<ToolResult, Error> {
            Ok(ToolResult::text(context["autonomy"].as_str().unwrap_or("?")))
        }

        fn list_work_items(&self, _ctx: &Context, project: &Project, _query: Option<&str>) -> Result<Vec<WorkItem>, Error> {
            Ok(vec![WorkItem::new("A-1", project.config["board"].as_str().unwrap_or("?"))])
        }
    }

    #[test]
    fn config_changed_fora_do_laco_e_shutdown_em_panico_ainda_respondem() {
        let mut d = Daemon::start(Teimoso);
        d.request(1, "initialize", init());
        // O manipulador pede à API: o laço segue lendo, então a resposta chega e nada trava.
        d.send(json!({ "jsonrpc": "2.0", "method": "config_changed", "params": { "config": { "api": true } } }));
        let api = loop {
            let message = d.next();
            if message["method"] == "api" {
                break message;
            }
        };
        d.send(json!({ "jsonrpc": "2.0", "id": api["id"], "result": { "status": 200, "body": {} } }));
        let reply = d.request(2, "tools/call", json!({ "name": "x", "arguments": {}, "context": { "autonomy": "full" } }));
        assert_eq!(reply["result"]["content"][0]["text"], "full", "{reply}");
        let reply = d.request(3, "work_items/list", json!({ "project": { "id": "p", "path": "/p", "name": "p" }, "config": { "board": "b" }, "query": null }));
        assert_eq!(reply["result"]["items"][0]["title"], "b", "{reply}");
        let reply = d.request(4, "shutdown", json!({}));
        assert_eq!(reply["result"], Value::Null, "{reply}");
    }

    fn init() -> Value {
        json!({ "api": 1, "plugin": { "id": "ex", "version": "1.0" }, "config": { "recusar": false }, "data_dir": "/d" })
    }

    #[test]
    fn protocol_nulo_nao_derruba_o_initialize_e_o_1_1_volta_como_veio() {
        for (protocol, expected) in [(Value::Null, Value::Null), (json!({ "version": "1.1", "capabilities": [] }), json!({ "version": "1.1", "capabilities": [] }))] {
            let mut d = Daemon::start(Teimoso);
            let mut params = init();
            params["protocol"] = protocol;
            let reply = d.request(1, "initialize", params);
            assert!(reply["result"].is_object() && reply["result"]["protocol"] == expected, "{reply}");
        }
    }

    #[test]
    fn manipulador_em_panico_responde_com_erro_e_o_laco_continua() {
        let mut d = Daemon::start(Exemplo { seen: Mutex::new(Vec::new()) });
        d.request(1, "initialize", init());
        let reply = d.request(2, "tools/call", json!({ "name": "panico", "arguments": {} }));
        assert_eq!(reply["error"]["code"], json!(codes::INTERNAL), "{reply}");
        assert!(reply["error"]["message"].as_str().unwrap().contains("tools/call"), "{reply}");
        // O laço segue atendendo.
        let reply = d.request(3, "tools/list", json!({}));
        assert_eq!(reply["result"]["tools"][0]["name"], json!("contar"));
    }

    #[test]
    fn a_ferramenta_diz_se_grava_e_cada_mensagem_sai_numa_escrita_so() {
        let tool = |tool: Tool| serde_json::to_value(tool).unwrap();
        assert!(tool(Tool::new("a", "b", json!({}))).get("annotations").is_none());
        assert_eq!(tool(Tool::new("a", "b", json!({})).read_only(false))["annotations"], json!({ "readOnlyHint": false }));
        let mut d = Daemon::start(Exemplo { seen: Mutex::new(Vec::new()) });
        d.request(1, "initialize", init());
        d.send(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }));
        let written = d.from_plugin.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(written.starts_with(b"{") && written.ends_with(b"}\n"), "{}", String::from_utf8_lossy(&written));
    }

    #[test]
    fn initialize_ferramentas_e_ponte_para_a_api() {
        let mut d = Daemon::start(Exemplo { seen: Mutex::new(Vec::new()) });
        let reply = d.request(1, "initialize", init());
        assert_eq!(reply["result"], json!({ "name": "exemplo" }));

        let list = d.request(2, "tools/list", json!({}));
        assert_eq!(list["result"]["tools"][0]["inputSchema"], json!({ "type": "object" }));
        assert_eq!(list["result"]["instructions"], "Use contar.");

        // A ferramenta chama a ponte; o "daemon" responde o pedido `api` do plugin.
        d.send(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "contar", "arguments": {} } }));
        let api = loop {
            let message = d.next();
            if message["method"] == "api" {
                break message;
            }
        };
        assert_eq!(api["params"], json!({ "method": "GET", "path": "/api/tasks/counts" }));
        d.send(json!({ "jsonrpc": "2.0", "id": api["id"], "result": { "status": 200, "body": { "running": 1 } } }));
        let called = loop {
            let message = d.next();
            if message["id"] == json!(3) {
                break message;
            }
        };
        assert_eq!(called["result"]["content"][0]["text"], "200 {\"running\":1}");
        assert!(called["result"].get("isError").is_none());

        let other = d.request(4, "tools/call", json!({ "name": "x", "arguments": {} }));
        assert_eq!(other["result"]["isError"], true);
        let shutdown = d.request(5, "shutdown", Value::Null);
        assert_eq!(shutdown["result"], Value::Null);
        d.done.join().unwrap().unwrap();
    }

    #[test]
    fn mudancas_configuracao_work_items_e_metodo_que_falta() {
        let mut d = Daemon::start(Exemplo { seen: Mutex::new(Vec::new()) });
        d.request(1, "initialize", init());
        let batch = json!({ "changes": [{ "seq": 7, "task_id": "t", "kind": "created", "novo": 1 }], "next": 7, "reset": false });
        assert_eq!(d.request(2, "changes", batch.clone())["result"], json!({}));
        d.send(json!({ "jsonrpc": "2.0", "method": "config_changed", "params": { "config": { "recusar": true } } }));
        let refused = d.request(3, "changes", batch);
        assert_eq!(refused["error"], json!({ "code": codes::PLUGIN_ERROR, "message": "recusado" }));

        let item = d.request(4, "work_items/get", json!({ "project": { "id": "p", "path": "/p", "name": "app" }, "id": "A-1" }));
        assert_eq!(item["result"]["item"], json!({ "id": "A-1", "title": "Um", "body": "do app" }));
        let missing = d.request(5, "work_items/get", json!({ "project": { "id": "p", "path": "/p", "name": "app" }, "id": "B" }));
        assert_eq!(missing["result"], json!({ "item": null }));
        // Não implementado: -32601.
        let list = d.request(6, "work_items/list", json!({ "project": { "id": "p", "path": "/p", "name": "app" }, "query": null }));
        assert_eq!(list["error"]["code"], codes::METHOD_NOT_FOUND);
        let unknown = d.request(7, "outra/coisa", json!({}));
        assert_eq!(unknown["error"]["code"], codes::METHOD_NOT_FOUND);
        let bad = d.request(8, "changes", json!({ "changes": "lista" }));
        assert_eq!(bad["error"]["code"], codes::INVALID_PARAMS);
        // A entrada fecha: `run` volta.
        drop(d.to_plugin);
        d.done.join().unwrap().unwrap();
    }

    /// Grava pela API ao desligar, como a documentação pede.
    struct GravaNoFim;

    impl Plugin for GravaNoFim {
        fn shutdown(&self, ctx: &Context) {
            ctx.put("/api/x", json!({ "estado": 1 })).expect("a API respondeu");
            let _ = ctx.get("/api/y");
        }
    }

    #[test]
    fn shutdown_pode_chamar_a_api() {
        let mut d = Daemon::start(GravaNoFim);
        d.request(1, "initialize", init());
        d.send(json!({ "jsonrpc": "2.0", "id": 2, "method": "shutdown", "params": {} }));
        for path in ["/api/x", "/api/y"] {
            let api = d.next();
            assert_eq!((&api["method"], &api["params"]["path"]), (&json!("api"), &json!(path)), "{api}");
            d.send(json!({ "jsonrpc": "2.0", "id": api["id"], "result": { "status": 200, "body": {} } }));
        }
        let reply = d.next();
        assert_eq!((&reply["id"], &reply["result"]), (&json!(2), &Value::Null), "{reply}");
        // O `run` volta com a entrada ainda aberta.
        d.done.join().unwrap().unwrap();
    }

    /// A de Python escreve o mesmo que a de Rust. Sem `python3` na máquina, não há o que conferir.
    #[test]
    fn a_ferramenta_do_sdk_de_python_e_igual() {
        let code = "import sys, json; sys.path.insert(0, sys.argv[1])\nimport av_plugin_sdk as sdk\n\
                    print(json.dumps([sdk.tool('a', 'b', {}), sdk.tool('a', 'b', {}, read_only=False)]))";
        let run = std::process::Command::new("python3").args(["-B", "-c", code, concat!(env!("CARGO_MANIFEST_DIR"), "/python")]).output();
        let Some(run) = run.ok().filter(|run| run.status.success()) else { return };
        let same = [Tool::new("a", "b", json!({})), Tool::new("a", "b", json!({})).read_only(false)];
        assert_eq!(serde_json::from_slice::<Value>(&run.stdout).unwrap(), serde_json::to_value(same).unwrap());
    }

    /// O SDK de Python segue a mesma regra. Sem `python3` na máquina, não há o que conferir.
    #[cfg(unix)]
    #[test]
    fn shutdown_do_sdk_de_python_pode_chamar_a_api() {
        let code = "import sys; sys.path.insert(0, sys.argv[1])\nimport av_plugin_sdk as sdk\n\
                    class P(sdk.Plugin):\n    def shutdown(self, ctx):\n        ctx.get('/api/x')\n        ctx.get('/api/y')\nsdk.run(P())\n";
        let child = std::process::Command::new("python3")
            .args(["-B", "-c", code, concat!(env!("CARGO_MANIFEST_DIR"), "/python")])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn();
        let Ok(mut child) = child else { return };
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
                let _ = tx.send(serde_json::from_str::<Value>(&line).unwrap());
            }
        });
        let next = || rx.recv_timeout(std::time::Duration::from_secs(5)).expect("o plugin não respondeu");
        writeln!(stdin, "{}", json!({ "jsonrpc": "2.0", "id": 2, "method": "shutdown", "params": {} })).unwrap();
        for _ in 0..2 {
            let api = next();
            assert_eq!(api["method"], "api", "{api}");
            writeln!(stdin, "{}", json!({ "jsonrpc": "2.0", "id": api["id"], "result": { "status": 200, "body": {} } })).unwrap();
        }
        assert_eq!(next()["id"], 2);
        // Sai com a entrada ainda aberta.
        assert!(child.wait().unwrap().success());
        drop(stdin);
    }
}
