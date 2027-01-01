//! Cliente MCP genérico (Streamable HTTP), para o daemon consultar servidores MCP de fora: os das
//! conexões, os HTTP dos presets ([`av_core::McpServerRef`]) e o do serviço local de um plugin oficial (`plugins/local.rs`).
//!
//! - **Protocolo:** `initialize` seguido de `notifications/initialized`, depois `tools/list` e
//!   `tools/call`, cada um num POST com uma mensagem JSON-RPC. A resposta pode vir em
//!   `application/json` ou em `text/event-stream` (lido até a mensagem com o `id` do pedido; o resto do
//!   stream é ignorado). O `Mcp-Session-Id` que o servidor devolve no `initialize` vai em todos os
//!   pedidos seguintes, junto com `MCP-Protocol-Version`; um `404` com sessão vira
//!   [`ErrorKind::SessionExpired`], e quem chama abre outra.
//! - **Pedido largado:** o que vence o prazo, ou que quem chama abandona, vira `notifications/cancelled` no servidor, como no
//!   stdio. O `initialize` não, que o protocolo não deixa cancelar.
//! - **Token:** [`Auth::Env`] lê a variável de ambiente do daemon na hora de cada pedido; sem ela, o
//!   pedido nem sai. O valor vai só no `Authorization: Bearer`, nunca em log, URL ou mensagem de erro.
//! - **Limites:** tempo por pedido (quem chama escolhe) e teto de [`MAX_RESPONSE_BYTES`] na resposta,
//!   inclusive no SSE. Redirecionamento só para o mesmo esquema, host e porta (até 3). Servidor em
//!   loopback não passa pelo proxy do ambiente; os outros seguem a regra do `reqwest` (`HTTPS_PROXY`...),
//!   como o resto do daemon.
//! - [`read_body`] é a leitura de corpo HTTP com teto do daemon inteiro (benchmarks,
//!   imagens remotas, serviço local de um plugin): o tamanho declarado é conferido antes, e a leitura para no primeiro
//!   pedaço que passaria do teto, sem juntar o resto na memória.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderValue};
use serde_json::{Value, json};

/// Revisão do protocolo que o cliente pede no `initialize`.
pub(crate) const PROTOCOL_VERSION: &str = "2025-06-18";

/// Teto da resposta de um pedido (JSON ou o stream SSE inteiro até a resposta).
pub(crate) const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
/// Teto do corpo de um HTTP de erro, lido só pelo motivo.
const MAX_ERROR_BYTES: usize = 64 * 1024;

/// Quanto o aviso de que um pedido foi largado pode levar.
const CANCEL_TIMEOUT: Duration = Duration::from_secs(5);

/// Quantos redirecionamentos (no mesmo host) o cliente segue.
const MAX_REDIRECTS: usize = 3;

/// Como o cliente se identifica para o servidor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Auth {
    None,
    /// Token já resolvido por quem chama (a credencial de uma conexão ou o login do serviço de um plugin).
    Bearer(String),
    /// Nome da variável de ambiente do daemon com o token, lida a cada pedido.
    Env(String),
    /// Segredo já resolvido num cabeçalho com outro nome (`X-Api-Key: <segredo>`), de uma conexão.
    Header { name: String, value: String },
}

/// Um servidor MCP: URL completa do endpoint e credencial.
#[derive(Clone, Debug)]
pub(crate) struct Endpoint {
    pub url: String,
    pub auth: Auth,
    /// Como o servidor aparece nas mensagens de erro ("o servidor MCP jira").
    pub label: String,
}

/// O que o `initialize` devolveu.
#[derive(Clone, Debug, Default)]
pub(crate) struct Session {
    pub id: Option<String>,
    pub protocol: String,
    pub instructions: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ErrorKind {
    /// Não conectou, ou a conexão caiu.
    Transport,
    /// Não respondeu a tempo.
    Timeout,
    /// A variável do token não existe no ambiente do daemon.
    MissingToken,
    /// HTTP fora de 2xx.
    Http,
    /// O servidor esqueceu a sessão (`404` com `Mcp-Session-Id`).
    SessionExpired,
    /// A resposta passou de [`MAX_RESPONSE_BYTES`].
    TooLarge,
    /// Resposta que não é JSON-RPC.
    Protocol,
    /// O servidor respondeu com `error`.
    Rpc,
}

#[derive(Debug, Clone)]
pub(crate) struct McpError {
    pub kind: ErrorKind,
    pub status: Option<u16>,
    pub message: String,
}

impl std::fmt::Display for McpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl McpError {
    fn new(kind: ErrorKind, message: String) -> Self {
        Self { kind, status: None, message }
    }
}

type EnvLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Cliente HTTP dos servidores MCP. Barato de clonar.
#[derive(Clone)]
pub(crate) struct McpClient {
    /// Para servidores de fora: segue o proxy do ambiente.
    remote: reqwest::Client,
    /// Para servidores em loopback: sem proxy.
    local: reqwest::Client,
    env: EnvLookup,
    next_id: Arc<AtomicU64>,
}

impl Default for McpClient {
    fn default() -> Self {
        Self::with_env(Arc::new(|key: &str| std::env::var(key).ok()))
    }
}

/// Segue só redirecionamentos para o mesmo esquema, host e porta.
fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let Some(first) = attempt.previous().first() else { return attempt.stop() };
        let same = attempt.url().scheme() == first.scheme()
            && attempt.url().host_str() == first.host_str()
            && attempt.url().port_or_known_default() == first.port_or_known_default();
        if same && attempt.previous().len() <= MAX_REDIRECTS { attempt.follow() } else { attempt.stop() }
    })
}

impl McpClient {
    /// Com outra fonte de variáveis de ambiente (os testes não mexem no ambiente do processo).
    pub(crate) fn with_env(env: EnvLookup) -> Self {
        let build = |proxy: bool| {
            let builder = reqwest::Client::builder().redirect(redirect_policy());
            let builder = if proxy { builder } else { builder.no_proxy() };
            builder.build().unwrap_or_default()
        };
        Self { remote: build(true), local: build(false), env, next_id: Arc::new(AtomicU64::new(1)) }
    }

    fn http(&self, url: &str) -> &reqwest::Client {
        if av_core::is_loopback_url(url) { &self.local } else { &self.remote }
    }

    fn token(&self, endpoint: &Endpoint) -> Result<Option<String>, McpError> {
        match &endpoint.auth {
            Auth::None | Auth::Header { .. } => Ok(None),
            Auth::Bearer(token) => Ok(Some(token.clone())),
            Auth::Env(var) => match (self.env)(var).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
                Some(token) => Ok(Some(token)),
                None => Err(McpError::new(
                    ErrorKind::MissingToken,
                    format!("a variável {var} (token de {}) não está definida no ambiente do daemon", endpoint.label),
                )),
            },
        }
    }

    /// `initialize` + `notifications/initialized`.
    pub(crate) async fn initialize(&self, endpoint: &Endpoint, timeout: Duration) -> Result<Session, McpError> {
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {
                "extensions": {
                    "io.modelcontextprotocol/ui": { "mimeTypes": ["text/html;profile=mcp-app"] }
                }
            },
            "clientInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") },
        });
        let blank = Session { protocol: PROTOCOL_VERSION.to_owned(), ..Session::default() };
        let (result, session_id) = self.send(endpoint, &blank, "initialize", Some(params), timeout).await?;
        let session = Session {
            id: session_id,
            protocol: result["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION).to_owned(),
            instructions: result["instructions"].as_str().map(str::to_owned),
        };
        self.send(endpoint, &session, "notifications/initialized", None, timeout).await?;
        Ok(session)
    }

    /// Um pedido JSON-RPC na sessão; devolve o `result`.
    pub(crate) async fn request(
        &self,
        endpoint: &Endpoint,
        session: &Session,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, McpError> {
        Ok(self.send(endpoint, session, method, Some(params), timeout).await?.0)
    }

    /// O POST de uma mensagem, com a sessão e a credencial, e o token que vai nele.
    fn post(
        &self,
        endpoint: &Endpoint,
        session: &Session,
        message: &Value,
        timeout: Duration,
    ) -> Result<(reqwest::RequestBuilder, Option<String>), McpError> {
        let token = self.token(endpoint)?;
        let mut req = self
            .http(&endpoint.url)
            .post(&endpoint.url)
            .header(ACCEPT, "application/json, text/event-stream")
            .header(CONTENT_TYPE, "application/json")
            .timeout(timeout)
            .body(message.to_string());
        if message["method"] != "initialize" {
            req = req.header("MCP-Protocol-Version", &session.protocol);
        }
        if let Some(sid) = &session.id {
            req = req.header("Mcp-Session-Id", sid);
        }
        if let Some(token) = &token {
            let mut value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
                McpError::new(ErrorKind::MissingToken, format!("o token de {} tem caracteres inválidos", endpoint.label))
            })?;
            value.set_sensitive(true);
            req = req.header(reqwest::header::AUTHORIZATION, value);
        }
        if let Auth::Header { name, value } = &endpoint.auth {
            let name = reqwest::header::HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| McpError::new(ErrorKind::MissingToken, format!("cabeçalho inválido em {}", endpoint.label)))?;
            let mut value = HeaderValue::from_str(value.trim()).map_err(|_| {
                McpError::new(ErrorKind::MissingToken, format!("a credencial de {} tem caracteres inválidos", endpoint.label))
            })?;
            value.set_sensitive(true);
            req = req.header(name, value);
        }
        Ok((req, token))
    }

    /// Manda um pedido (com `params`) ou uma notificação (sem). Devolve o `result` e o
    /// `Mcp-Session-Id` da resposta.
    async fn send(
        &self,
        endpoint: &Endpoint,
        session: &Session,
        method: &str,
        params: Option<Value>,
        timeout: Duration,
    ) -> Result<(Value, Option<String>), McpError> {
        let id = params.as_ref().map(|_| self.next_id.fetch_add(1, Ordering::Relaxed));
        let message = match (&params, id) {
            (Some(params), Some(id)) => json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
            _ => json!({ "jsonrpc": "2.0", "method": method }),
        };
        let (req, token) = self.post(endpoint, session, &message, timeout)?;
        let mut waiting = Waiting { client: self, endpoint, session, id: id.filter(|_| method != "initialize") };
        let reply = Self::exchange(req, token, endpoint, session, method, id).await;
        if !matches!(&reply, Err(e) if e.kind == ErrorKind::Timeout) {
            waiting.id = None;
        }
        reply
    }

    /// Manda o POST e lê a resposta ao pedido `id`.
    async fn exchange(
        req: reqwest::RequestBuilder,
        token: Option<String>,
        endpoint: &Endpoint,
        session: &Session,
        method: &str,
        id: Option<u64>,
    ) -> Result<(Value, Option<String>), McpError> {
        // Sem o texto do reqwest: ele inclui a URL. O token nunca aparece.
        let mut resp = req.send().await.map_err(|e| transport_error(endpoint, &e))?;
        let status = resp.status();
        if !status.is_success() {
            let code = status.as_u16();
            let header_secret = if let Auth::Header { value, .. } = &endpoint.auth { Some(value.as_str()) } else { None };
            let (kind, message) = match code {
                404 if session.id.is_some() => (ErrorKind::SessionExpired, format!("{} encerrou a sessão MCP", endpoint.label)),
                401 => (ErrorKind::Http, format!("{} recusou o token (HTTP 401)", endpoint.label)),
                403 => (ErrorKind::Http, format!("{} negou o acesso (HTTP 403)", endpoint.label)),
                300..=399 => (ErrorKind::Http, format!("{} redirecionou para outro endereço (HTTP {code}); o daemon não segue", endpoint.label)),
                _ => {
                    let reason = refusal(&mut resp, [token.as_deref(), header_secret]).await;
                    (ErrorKind::Http, format!("{} respondeu HTTP {code}{reason}", endpoint.label))
                }
            };
            return Err(McpError { kind, status: Some(code), message });
        }
        let session_id = resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .filter(|v| !v.is_empty() && v.len() <= 256 && v.bytes().all(|b| (0x21..=0x7e).contains(&b)))
            .map(str::to_owned);
        let Some(id) = id else {
            // Notificação: 202 sem corpo.
            return Ok((Value::Null, session_id));
        };
        let is_sse = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.trim_start().to_ascii_lowercase().starts_with("text/event-stream"));
        let reply = if is_sse {
            read_sse(&mut resp, id, endpoint).await?
        } else {
            let body = read_limited(&mut resp, endpoint).await?;
            let value: Value = serde_json::from_slice(&body).map_err(|_| {
                McpError::new(ErrorKind::Protocol, format!("{} devolveu uma resposta que não é JSON", endpoint.label))
            })?;
            find_reply(value, id).ok_or_else(|| {
                McpError::new(ErrorKind::Protocol, format!("{} não respondeu ao pedido {method}", endpoint.label))
            })?
        };
        if let Some(error) = reply.get("error").filter(|e| !e.is_null()) {
            let text = error["message"].as_str().unwrap_or("erro sem mensagem");
            let text: String = text.chars().take(300).collect();
            return Err(McpError::new(ErrorKind::Rpc, format!("{} recusou a chamada: {text}", endpoint.label)));
        }
        Ok((reply.get("result").cloned().unwrap_or(Value::Null), session_id))
    }
}

/// Um pedido sem resposta. Largado com o `id`, avisa o servidor, que pode parar o trabalho.
struct Waiting<'a> {
    client: &'a McpClient,
    endpoint: &'a Endpoint,
    session: &'a Session,
    id: Option<u64>,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let Some(id) = self.id else { return };
        let params = json!({ "requestId": id, "reason": "sem resposta a tempo ou pedido largado" });
        let message = json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": params });
        if let Ok((req, _)) = self.client.post(self.endpoint, self.session, &message, CANCEL_TIMEOUT)
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            runtime.spawn(req.send());
        }
    }
}

/// O motivo que veio com um HTTP de erro (`error.message` do JSON-RPC, ou `message`), sem as credenciais; vazio sem ele.
async fn refusal(resp: &mut reqwest::Response, secrets: [Option<&str>; 2]) -> String {
    let Ok(body) = read_body(resp, MAX_ERROR_BYTES).await else { return String::new() };
    let Ok(value) = serde_json::from_slice::<Value>(&body) else { return String::new() };
    let Some(text) = value["error"]["message"].as_str().or_else(|| value["message"].as_str()) else { return String::new() };
    let mut text = av_core::redaction::redact(text);
    for secret in secrets.into_iter().flatten().filter(|s| !s.trim().is_empty()) {
        text = text.replace(secret.trim(), "…");
    }
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(300).collect();
    if text.trim().is_empty() { String::new() } else { format!(": {}", text.trim()) }
}

fn transport_error(endpoint: &Endpoint, e: &reqwest::Error) -> McpError {
    let message = if e.is_timeout() {
        format!("{} não respondeu a tempo", endpoint.label)
    } else if e.is_redirect() {
        format!("{} redirecionou para outro endereço; o daemon não segue", endpoint.label)
    } else {
        format!("não foi possível falar com {}", endpoint.label)
    };
    McpError::new(if e.is_timeout() { ErrorKind::Timeout } else { ErrorKind::Transport }, message)
}

fn too_large(endpoint: &Endpoint) -> McpError {
    McpError::new(
        ErrorKind::TooLarge,
        format!("a resposta de {} passou do limite de {} bytes", endpoint.label, MAX_RESPONSE_BYTES),
    )
}

async fn read_limited(resp: &mut reqwest::Response, endpoint: &Endpoint) -> Result<Vec<u8>, McpError> {
    read_body(resp, MAX_RESPONSE_BYTES).await.map_err(|e| match e {
        BodyError::TooLarge => too_large(endpoint),
        BodyError::Transport(e) => transport_error(endpoint, &e),
    })
}

/// Falha de [`read_body`].
#[derive(Debug)]
pub(crate) enum BodyError {
    /// O corpo passa do teto (pelo tamanho declarado ou pelo que chegou).
    TooLarge,
    /// Sem a URL (`without_url`): ela pode levar caminho com nome de repositório.
    Transport(reqwest::Error),
}

impl std::fmt::Display for BodyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => f.write_str("a resposta passou do limite de tamanho"),
            Self::Transport(e) => write!(f, "falha ao ler a resposta: {e}"),
        }
    }
}

impl std::error::Error for BodyError {}

/// Lê o corpo de `resp` até `max` bytes; passou disso, [`BodyError::TooLarge`] sem ler o resto.
pub(crate) async fn read_body(resp: &mut reqwest::Response, max: usize) -> Result<Vec<u8>, BodyError> {
    if resp.content_length().is_some_and(|len| len > max as u64) {
        return Err(BodyError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| BodyError::Transport(e.without_url()))? {
        if body.len() + chunk.len() > max {
            return Err(BodyError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// A resposta ao pedido `id` numa mensagem ou num lote JSON-RPC.
fn find_reply(value: Value, id: u64) -> Option<Value> {
    let matches = |m: &Value| m["id"].as_u64() == Some(id) && (m.get("result").is_some() || m.get("error").is_some());
    match value {
        Value::Array(batch) => batch.into_iter().find(matches),
        message if matches(&message) => Some(message),
        _ => None,
    }
}

/// Lê o stream SSE até o evento com a resposta ao pedido `id`. Pedidos e notificações do servidor
/// no meio do caminho são ignorados.
async fn read_sse(resp: &mut reqwest::Response, id: u64, endpoint: &Endpoint) -> Result<Value, McpError> {
    let mut parser = SseParser::default();
    let mut total = 0usize;
    while let Some(chunk) = resp.chunk().await.map_err(|e| transport_error(endpoint, &e))? {
        total += chunk.len();
        if total > MAX_RESPONSE_BYTES {
            return Err(too_large(endpoint));
        }
        for data in parser.push(&chunk) {
            if let Some(reply) = serde_json::from_str(&data).ok().and_then(|v| find_reply(v, id)) {
                return Ok(reply);
            }
        }
    }
    for data in parser.finish() {
        if let Some(reply) = serde_json::from_str(&data).ok().and_then(|v| find_reply(v, id)) {
            return Ok(reply);
        }
    }
    Err(McpError::new(ErrorKind::Protocol, format!("o stream de {} terminou sem a resposta", endpoint.label)))
}

/// Junta os campos `data:` de cada evento SSE (separados por linha em branco).
#[derive(Default)]
struct SseParser {
    pending: Vec<u8>,
    data: Vec<String>,
}

impl SseParser {
    /// Acrescenta bytes e devolve o `data` de cada evento que fechou.
    fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        // O que ficou da vez anterior não tem fim de linha: a busca começa no que chegou agora.
        let mut from = self.pending.len();
        let mut start = 0;
        self.pending.extend_from_slice(bytes);
        let mut events = Vec::new();
        while let Some(found) = self.pending[from..].iter().position(|b| *b == b'\n') {
            let line = String::from_utf8_lossy(&self.pending[start..from + found]).into_owned();
            self.line(line.trim_end_matches('\r'), &mut events);
            start = from + found + 1;
            from = start;
        }
        self.pending.drain(..start);
        events
    }

    fn line(&mut self, line: &str, events: &mut Vec<String>) {
        if line.is_empty() {
            if !self.data.is_empty() {
                events.push(std::mem::take(&mut self.data).join("\n"));
            }
        } else if let Some(rest) = line.strip_prefix("data:") {
            self.data.push(rest.strip_prefix(' ').unwrap_or(rest).to_owned());
        }
        // `event:`, `id:`, `retry:` e comentários (`:`) não mudam nada aqui.
    }

    fn finish(mut self) -> Vec<String> {
        let mut events = Vec::new();
        if !self.pending.is_empty() {
            let rest = String::from_utf8_lossy(&std::mem::take(&mut self.pending)).into_owned();
            self.line(rest.trim_end_matches('\r'), &mut events);
        }
        self.line("", &mut events);
        events
    }
}

/// Servidor MCP falso dos testes, usado também por `tool_sources.rs` e `mcp.rs`.
#[cfg(test)]
pub(crate) use tests::{Mode, env_with, fake_server};

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Json;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::{IntoResponse, Response};
    use axum::routing::post;
    use std::sync::Mutex;

    /// Como o servidor falso responde.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Mode {
        Json,
        Sse,
    }

    /// Servidor MCP falso: exige `Bearer <token>` (se houver), dá uma sessão no `initialize` e a
    /// confere depois, e responde `tools/list` com `tools` e `tools/call` com o eco dos argumentos
    /// (ou um texto de `size` bytes, se pedirem `big`).
    pub(crate) async fn fake_server(mode: Mode, token: Option<&'static str>, tools: Value) -> (String, Arc<Mutex<Vec<Value>>>) {
        let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
        let log = seen.clone();
        let app = axum::Router::new().route(
            "/mcp",
            post(move |h: HeaderMap, Json(m): Json<Value>| {
                let log = log.clone();
                let tools = tools.clone();
                async move {
                    let auth = h.get("authorization").and_then(|v| v.to_str().ok()).map(str::to_owned);
                    let sid = h.get("mcp-session-id").and_then(|v| v.to_str().ok()).map(str::to_owned);
                    log.lock().unwrap().push(json!({ "method": m["method"], "auth": auth, "session": sid }));
                    if let Some(token) = token
                        && auth.as_deref() != Some(&format!("Bearer {token}"))
                    {
                        return StatusCode::UNAUTHORIZED.into_response();
                    }
                    let method = m["method"].as_str().unwrap_or_default();
                    if method != "initialize" && sid.as_deref() != Some("sessao-1") {
                        return (StatusCode::BAD_REQUEST, "sem sessão").into_response();
                    }
                    if m.get("id").is_none() {
                        return StatusCode::ACCEPTED.into_response();
                    }
                    let result = match method {
                        "initialize" => json!({ "protocolVersion": PROTOCOL_VERSION, "instructions": "Use as ferramentas." }),
                        "tools/list" => json!({ "tools": tools }),
                        "tools/call" => match m["params"]["arguments"]["big"].as_u64() {
                            Some(size) => json!({ "content": [{ "type": "text", "text": "x".repeat(size as usize) }] }),
                            None => json!({ "content": [{ "type": "text", "text": format!("eco {}", m["params"]["arguments"]) }] }),
                        },
                        _ => json!({}),
                    };
                    // Há servidores que mandam o `error` nulo junto do `result`.
                    let reply = json!({ "jsonrpc": "2.0", "id": m["id"], "result": result, "error": null });
                    let mut resp: Response = match mode {
                        Mode::Json => Json(reply).into_response(),
                        Mode::Sse => {
                            // Uma notificação antes da resposta, como servidores de verdade fazem.
                            let note = json!({ "jsonrpc": "2.0", "method": "notifications/message", "params": {} });
                            let body = format!(": oi\nevent: message\ndata: {note}\n\nevent: message\ndata: {reply}\n\n");
                            ([(CONTENT_TYPE, "text/event-stream")], body).into_response()
                        }
                    };
                    if method == "initialize" {
                        resp.headers_mut().insert("mcp-session-id", HeaderValue::from_static("sessao-1"));
                    }
                    resp
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, seen)
    }

    pub(crate) fn env_with(pairs: &[(&'static str, &'static str)]) -> EnvLookup {
        let pairs = pairs.to_vec();
        Arc::new(move |key: &str| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_owned()))
    }

    const T: Duration = Duration::from_secs(5);

    #[tokio::test]
    async fn http_de_erro_conta_o_motivo_sem_a_credencial() {
        let app = axum::Router::new()
            .route("/rpc", post(|| async { (StatusCode::BAD_REQUEST, Json(json!({ "error": { "code": -1, "message": "projeto inexistente para segredo-9" } }))) }))
            .route("/html", post(|| async { (StatusCode::BAD_GATEWAY, "<h1>fora do ar</h1>") }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        for (path, expected) in [("rpc", "x respondeu HTTP 400: projeto inexistente para …"), ("html", "x respondeu HTTP 502")] {
            for auth in [Auth::Bearer("segredo-9".into()), Auth::Header { name: "X-Api-Key".into(), value: "segredo-9".into() }] {
                let endpoint = Endpoint { url: format!("{base}/{path}"), auth, label: "x".into() };
                assert_eq!(McpClient::default().initialize(&endpoint, T).await.unwrap_err().message, expected);
            }
        }
    }

    #[tokio::test]
    async fn fala_com_servidor_em_json_e_em_sse_reenviando_a_sessao() {
        for mode in [Mode::Json, Mode::Sse] {
            let (url, seen) = fake_server(mode, Some("segredo"), json!([{ "name": "buscar" }])).await;
            let client = McpClient::with_env(env_with(&[("MEU_TOKEN", "segredo")]));
            let endpoint = Endpoint { url, auth: Auth::Env("MEU_TOKEN".into()), label: "o servidor MCP teste".into() };
            let session = client.initialize(&endpoint, T).await.unwrap();
            assert_eq!(session.id.as_deref(), Some("sessao-1"));
            assert_eq!(session.instructions.as_deref(), Some("Use as ferramentas."));
            let list = client.request(&endpoint, &session, "tools/list", json!({}), T).await.unwrap();
            assert_eq!(list["tools"][0]["name"], "buscar");
            let call = json!({ "name": "buscar", "arguments": { "q": 1 } });
            let result = client.request(&endpoint, &session, "tools/call", call, T).await.unwrap();
            assert_eq!(result["content"][0]["text"], "eco {\"q\":1}");
            let seen = seen.lock().unwrap();
            let methods: Vec<&str> = seen.iter().map(|s| s["method"].as_str().unwrap()).collect();
            assert_eq!(methods, ["initialize", "notifications/initialized", "tools/list", "tools/call"]);
            assert!(seen.iter().all(|s| s["auth"] == "Bearer segredo"));
            assert!(seen.iter().skip(1).all(|s| s["session"] == "sessao-1"));
        }
    }

    #[tokio::test]
    async fn sem_a_variavel_do_token_nem_chama_o_servidor() {
        let (url, seen) = fake_server(Mode::Json, Some("segredo"), json!([])).await;
        let client = McpClient::with_env(env_with(&[]));
        let endpoint = Endpoint { url: url.clone(), auth: Auth::Env("FALTA_TOKEN".into()), label: "o servidor MCP x".into() };
        let err = client.initialize(&endpoint, T).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::MissingToken);
        assert!(err.message.contains("FALTA_TOKEN"), "{}", err.message);
        assert!(seen.lock().unwrap().is_empty());

        // Token errado: 401, sem o valor na mensagem.
        let client = McpClient::with_env(env_with(&[("OUTRO", "errado")]));
        let endpoint = Endpoint { url, auth: Auth::Env("OUTRO".into()), label: "o servidor MCP x".into() };
        let err = client.initialize(&endpoint, T).await.unwrap_err();
        assert_eq!(err.status, Some(401));
        assert!(!err.message.contains("errado"));
    }

    #[tokio::test]
    async fn pedido_que_vence_ou_e_largado_avisa_o_servidor() {
        let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
        let log = seen.clone();
        let app = axum::Router::new().route("/mcp", post(move |h: HeaderMap, Json(m): Json<Value>| {
            let log = log.clone();
            async move {
                let sid = h.get("mcp-session-id").and_then(|v| v.to_str().ok()).map(str::to_owned);
                log.lock().unwrap().push(json!({ "message": m, "session": sid }));
                if m.get("id").is_none() {
                    return StatusCode::ACCEPTED.into_response();
                }
                if m["params"]["name"] != "rapida" {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
                Json(json!({ "jsonrpc": "2.0", "id": m["id"], "result": {} })).into_response()
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Endpoint { url: format!("http://{}/mcp", listener.local_addr().unwrap()), auth: Auth::None, label: "x".into() };
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (client, short) = (McpClient::default(), Duration::from_millis(200));
        let session = Session { id: Some("s1".into()), protocol: PROTOCOL_VERSION.into(), instructions: None };
        client.request(&endpoint, &session, "tools/call", json!({ "name": "rapida" }), T).await.unwrap();
        let late = client.request(&endpoint, &session, "tools/call", json!({ "name": "a" }), short).await.unwrap_err();
        assert_eq!(late.kind, ErrorKind::Timeout);
        let dropped = client.request(&endpoint, &session, "tools/call", json!({ "name": "b" }), T);
        assert!(tokio::time::timeout(short, dropped).await.is_err());
        // O `initialize` não se cancela.
        assert_eq!(client.initialize(&endpoint, short).await.unwrap_err().kind, ErrorKind::Timeout);
        let told = || seen.lock().unwrap().iter().filter(|m| m["message"]["method"] == "notifications/cancelled").cloned().collect::<Vec<_>>();
        for _ in 0..200 {
            if told().len() >= 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let asked = |name: &str| seen.lock().unwrap().iter().find(|m| m["message"]["params"]["name"] == name).unwrap()["message"]["id"].clone();
        let ids: Vec<Value> = told().iter().map(|m| m["message"]["params"]["requestId"].clone()).collect();
        assert_eq!(ids, [asked("a"), asked("b")]);
        assert!(told().iter().all(|m| m["session"] == "s1"));
    }

    #[tokio::test]
    async fn resposta_grande_demais_e_recusada() {
        let (url, _) = fake_server(Mode::Sse, None, json!([])).await;
        let client = McpClient::default();
        let endpoint = Endpoint { url, auth: Auth::None, label: "o servidor MCP x".into() };
        let session = client.initialize(&endpoint, T).await.unwrap();
        let call = json!({ "name": "x", "arguments": { "big": MAX_RESPONSE_BYTES + 10 } });
        let err = client.request(&endpoint, &session, "tools/call", call, T).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::TooLarge);
    }

    #[test]
    fn sse_junta_linhas_de_data_e_aceita_crlf() {
        let mut parser = SseParser::default();
        assert!(parser.push(b"data: {\"a\":\r\n").is_empty());
        assert_eq!(parser.push(b"data: 1}\r\n\r\n: comentario\n"), vec!["{\"a\":\n1}".to_owned()]);
        assert_eq!(parser.push(b"data: a\n\ndata: b\n\nda"), vec!["a".to_owned(), "b".to_owned()]);
        assert_eq!(parser.push(b"ta: c\n\n"), vec!["c".to_owned()]);
        assert!(parser.push(b"data:2").is_empty());
        assert_eq!(parser.finish(), vec!["2".to_owned()]);
        assert_eq!(find_reply(json!([{ "id": 3, "result": 1 }, { "id": 4, "result": 2 }]), 4).unwrap()["result"], 2);
        assert!(find_reply(json!({ "id": 4, "method": "x" }), 4).is_none());
    }
}
