//! Ponte do método `api` do plugin para o roteador do daemon, em processo (decisão 0011: uma superfície
//! de API, dois transportes).
//!
//! O pedido `{method, path, query?, body?}` vira um `Request` entregue ao **mesmo** roteador que atende a
//! rede (`Router::oneshot`), com a extensão [`Caller::Plugin`] já posta: o `guard` aceita essa identidade
//! (extensão não vem da rede) e o `scopes::enforce` confere a rota contra os escopos aprovados, negando
//! por padrão. Antes de montar o pedido:
//!
//! - método só `GET`, `POST`, `PUT` ou `DELETE`;
//! - caminho só `/api/...`, sem `?`, `#`, `%`, `..`, `//` nem caractere fora de `[A-Za-z0-9/_.:~@-]`, até
//!   [`MAX_PATH`] bytes; nunca `/mcp/` (o MCP é das tarefas) e nada de WebSocket (`/api/ws` e qualquer
//!   caminho terminado em `/ws`);
//! - `query` é um objeto de textos, números ou booleanos (ou listas deles, que repetem a chave), codificado
//!   aqui;
//! - `body` vai como JSON.
//!
//! A resposta volta como `{status, body}` (JSON quando o corpo é JSON, texto quando não é, `null` quando
//! vazio), com teto de [`MAX_RESPONSE`] bytes (acima, erro para o plugin). O prazo de cada pedido,
//! [`TIMEOUT`], é maior que o `timeout_secs` máximo do `POST /api/tasks/wait` (300 s), que segura a
//! resposta de propósito; pedidos do mesmo plugin correm em paralelo (o limite de simultâneos fica no
//! `rpc.rs`).

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, header};
use serde::Deserialize;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::rpc::{INVALID_PARAMS, REFUSED, RpcError};
use crate::scopes::Caller;

/// Teto do corpo da resposta.
pub const MAX_RESPONSE: usize = 4 * 1024 * 1024;
/// Prazo de um pedido: o `wait` segura até 300 s.
pub const TIMEOUT: Duration = Duration::from_secs(330);
/// Teto do caminho.
pub const MAX_PATH: usize = 1024;

/// Os parâmetros do método `api`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiRequest {
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub query: Option<Value>,
    #[serde(default)]
    pub body: Option<Value>,
}

/// Tetos da ponte (os testes usam valores menores).
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_response: usize,
    pub timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self { max_response: MAX_RESPONSE, timeout: TIMEOUT }
    }
}

fn refused(message: impl Into<String>) -> RpcError {
    RpcError::new(REFUSED, message)
}

/// Repassa o pedido do plugin ao roteador com a identidade dele.
pub async fn call(router: Router, caller: Caller, params: Value, limits: Limits) -> Result<Value, RpcError> {
    let request: ApiRequest = serde_json::from_value(params)
        .map_err(|e| RpcError::new(INVALID_PARAMS, format!("parâmetros de api inválidos: {e}")))?;
    let method = parse_method(&request.method)?;
    check_path(&request.path)?;
    let query = match &request.query {
        None | Some(Value::Null) => String::new(),
        Some(Value::Object(pairs)) => encode_query(pairs)?,
        Some(_) => return Err(RpcError::new(INVALID_PARAMS, "query precisa ser um objeto")),
    };
    let uri = if query.is_empty() { request.path.clone() } else { format!("{}?{query}", request.path) };
    let mut builder = Request::builder().method(method).uri(&uri).header(header::HOST, "127.0.0.1");
    let body = match request.body {
        None => Body::empty(),
        Some(body) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
    };
    let mut req = builder.body(body).map_err(|e| refused(format!("pedido inválido: {e}")))?;
    req.extensions_mut().insert(caller);
    let response = tokio::time::timeout(limits.timeout, router.oneshot(req))
        .await
        .map_err(|_| refused(format!("a API não respondeu em {} s", limits.timeout.as_secs())))?
        .map_err(|e| RpcError::new(super::rpc::INTERNAL, format!("falha no roteador: {e}")))?;
    let status = response.status().as_u16();
    let json_body = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    let bytes = tokio::time::timeout(limits.timeout, axum::body::to_bytes(response.into_body(), limits.max_response))
        .await
        .map_err(|_| refused("a resposta da API não terminou a tempo"))?
        .map_err(|_| refused(format!("a resposta passou do teto de {} bytes", limits.max_response)))?;
    let body = if bytes.is_empty() {
        Value::Null
    } else if json_body {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    } else {
        Value::String(String::from_utf8_lossy(&bytes).into_owned())
    };
    Ok(json!({ "status": status, "body": body }))
}

fn parse_method(method: &str) -> Result<Method, RpcError> {
    match method.to_ascii_uppercase().as_str() {
        "GET" => Ok(Method::GET),
        "POST" => Ok(Method::POST),
        "PUT" => Ok(Method::PUT),
        "DELETE" => Ok(Method::DELETE),
        _ => Err(refused(format!("método HTTP não aceito: {}", super::logs_safe(method)))),
    }
}

/// O caminho passa nas regras do módulo?
pub fn check_path(path: &str) -> Result<(), RpcError> {
    let shown = super::logs_safe(path);
    if path.len() > MAX_PATH {
        return Err(refused("caminho longo demais"));
    }
    if !path.starts_with("/api/") {
        return Err(refused(format!("só caminhos /api/... passam pela ponte: {shown}")));
    }
    let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'.' | b':' | b'~' | b'@' | b'-');
    if !path.bytes().all(allowed) || path.contains("..") || path.contains("//") {
        return Err(refused(format!("caminho fora do formato aceito: {shown}")));
    }
    if path == "/api/ws" || path.ends_with("/ws") {
        return Err(refused("WebSocket não passa pela ponte: siga o feed com o método changes ou GET /api/changes"));
    }
    Ok(())
}

/// `a=1&b=x&b=y`, com tudo fora de `[A-Za-z0-9-._~]` em `%XX`.
fn encode_query(pairs: &serde_json::Map<String, Value>) -> Result<String, RpcError> {
    let mut out = Vec::new();
    for (key, value) in pairs {
        let values: Vec<&Value> = match value {
            Value::Array(items) => items.iter().collect(),
            other => vec![other],
        };
        for value in values {
            let text = match value {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => return Err(RpcError::new(INVALID_PARAMS, format!("valor de query inválido em {key}"))),
            };
            out.push(format!("{}={}", percent(key), percent(&text)));
        }
    }
    Ok(out.join("&"))
}

fn percent(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use av_core::{Autonomy, Manager};

    use crate::{Config, router};

    fn plugin(scopes: &[&str]) -> Caller {
        Caller::Plugin {
            id: "fluxo".into(), name: "Plugin de teste".into(),
            scopes: scopes.iter().map(|s| s.to_string()).collect(),
            max_autonomy: Autonomy::Full,
        }
    }

    /// Daemon com uma CLI que nunca roda (as tarefas ficam agendadas).
    fn app() -> (Router, Manager) {
        let bin = std::env::current_exe().unwrap();
        let manager =
            Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, bin)].into()).unwrap();
        (router(manager.clone(), &Config::for_tests()), manager)
    }

    fn agendada(manager: &Manager, prompt: &str) -> av_core::Task {
        manager
            .submit(av_core::TaskSpec {
                start_at: Some(chrono::Utc::now() + chrono::Duration::days(1)),
                ..serde_json::from_value(json!({ "agent": "claude_code", "prompt": prompt, "cwd": std::env::temp_dir() })).unwrap()
            })
            .unwrap()
    }

    async fn api(app: &Router, caller: Caller, params: Value) -> Result<Value, RpcError> {
        call(app.clone(), caller, params, Limits::default()).await
    }

    #[tokio::test]
    async fn rota_do_escopo_responde_e_o_resto_e_recusado() {
        let (app, manager) = app();
        let task = agendada(&manager, "x");
        let leitor = plugin(&["tasks:read"]);
        let ok = api(&app, leitor.clone(), json!({ "method": "GET", "path": "/api/tasks", "query": { "limit": 5, "chat": "all" } }))
            .await
            .unwrap();
        assert_eq!(ok["status"], 200);
        assert_eq!(ok["body"][0]["id"], json!(task.id));
        let um = api(&app, leitor.clone(), json!({ "method": "get", "path": format!("/api/tasks/{}", task.id) })).await.unwrap();
        assert_eq!(um["body"]["prompt"], "x");

        // Fora do escopo e só do mestre: 403 do `enforce`, como resposta (não erro de protocolo).
        for (method, path) in [("GET", "/api/terminals"), ("POST", "/api/tasks"), ("GET", "/api/plugins"), ("GET", "/api/system")] {
            let r = api(&app, leitor.clone(), json!({ "method": method, "path": path, "body": {} })).await.unwrap();
            assert_eq!(r["status"], 403, "{method} {path}: {r}");
            assert_eq!(r["body"]["code"], "forbidden");
        }
        // Recusado antes de chegar ao roteador.
        for path in [
            format!("/mcp/{}", task.id),
            "/api/ws".into(),
            "/api/terminals/abc/ws".into(),
            "/api/tasks?limit=1".into(),
            "/api/../mcp/x".into(),
            "/api/tasks%2F".into(),
            "api/tasks".into(),
        ] {
            let e = api(&app, leitor.clone(), json!({ "method": "GET", "path": path })).await.unwrap_err();
            assert_eq!(e.code, REFUSED, "{path}");
        }
        let e = api(&app, leitor.clone(), json!({ "method": "PATCH", "path": "/api/tasks" })).await.unwrap_err();
        assert_eq!(e.code, REFUSED);
        let e = api(&app, leitor, json!({ "method": "GET", "path": "/api/tasks", "extra": 1 })).await.unwrap_err();
        assert_eq!(e.code, INVALID_PARAMS);
    }

    #[tokio::test]
    async fn wait_segura_sem_travar_os_outros_pedidos() {
        let (app, manager) = app();
        let task = agendada(&manager, "esperar");
        let caller = plugin(&["tasks:read"]);
        let wait = {
            let (app, caller) = (app.clone(), caller.clone());
            tokio::spawn(async move {
                let started = std::time::Instant::now();
                let r = api(&app, caller, json!({ "method": "POST", "path": "/api/tasks/wait", "body": { "ids": [task.id], "timeout_secs": 2 } }))
                    .await
                    .unwrap();
                (r, started.elapsed())
            })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        let started = std::time::Instant::now();
        let r = api(&app, caller, json!({ "method": "GET", "path": "/api/tasks/counts" })).await.unwrap();
        assert_eq!(r["status"], 200);
        assert!(started.elapsed() < Duration::from_secs(1), "o outro pedido esperou o wait");
        assert!(!wait.is_finished(), "o wait ainda segura");
        let (r, elapsed) = wait.await.unwrap();
        assert_eq!(r["status"], 200);
        assert!(elapsed >= Duration::from_secs(2), "o wait segurou o prazo pedido");
        assert!(TIMEOUT > Duration::from_secs(300));
    }

    #[tokio::test]
    async fn resposta_acima_do_teto_vira_erro() {
        let (app, manager) = app();
        let task = agendada(&manager, &"p".repeat(4096));
        let caller = plugin(&["tasks:read"]);
        let params = json!({ "method": "GET", "path": format!("/api/tasks/{}", task.id) });
        let small = Limits { max_response: 1024, ..Limits::default() };
        let e = call(app.clone(), caller.clone(), params.clone(), small).await.unwrap_err();
        assert_eq!(e.code, REFUSED);
        assert!(e.message.contains("teto"), "{e}");
        assert_eq!(call(app, caller, params, Limits::default()).await.unwrap()["status"], 200);
        assert_eq!(MAX_RESPONSE, 4 * 1024 * 1024);
    }

    #[test]
    fn query_e_codificada() {
        let pairs = json!({ "q": "a b&c", "n": 3, "ids": ["x", "y"], "ok": true });
        let mut encoded: Vec<String> = encode_query(pairs.as_object().unwrap()).unwrap().split('&').map(str::to_owned).collect();
        encoded.sort();
        assert_eq!(encoded, ["ids=x", "ids=y", "n=3", "ok=true", "q=a%20b%26c"]);
        assert!(encode_query(json!({ "x": { "y": 1 } }).as_object().unwrap()).is_err());
    }
}
