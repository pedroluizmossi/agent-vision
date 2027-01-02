//! Testes das rotas pelo `Router`, divididos por assunto. Aqui ficam só os auxiliares de mais de um deles.

use super::*;
use av_core::AgentKind;
use serde_json::json;
use uuid::Uuid;

mod agents;
mod app_settings;
mod machine_grants;
mod projects;
mod security;
mod services;
mod tasks;
mod work;

async fn call(app: &Router, method: Method, uri: &str, body: Option<serde_json::Value>) -> (StatusCode, serde_json::Value) {
    call_with(app, method, uri, body, Some(TEST_TOKEN)).await
}

/// Como [`call`], com outro token (ou nenhum).
async fn call_with(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<serde_json::Value>,
    token: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    use tower::ServiceExt;
    let mut req = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "127.0.0.1:7317")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let req = req.body(axum::body::Body::from(body.map(|b| b.to_string()).unwrap_or_default())).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
}

/// O que os plugins oficiais pediram à rede: método, endereço e corpo.
type Sent = std::sync::Arc<std::sync::Mutex<Vec<(String, String, serde_json::Value)>>>;

/// O roteador com os plugins de verdade e a rede falsa: `net` responde cada pedido com o status e o corpo.
fn app_with_network(
    manager: &Manager,
    config: &Config,
    net: impl Fn(&str, &str, &serde_json::Value) -> (u16, Vec<u8>) + Send + Sync + 'static,
) -> (Router, Sent) {
    let sent = Sent::default();
    let log = sent.clone();
    let http: plugins::http::Sender = std::sync::Arc::new(move |call| {
        let auth = call.headers.iter().find(|(name, _)| name == "authorization").map(|(_, value)| value.to_str().unwrap().to_owned());
        assert_eq!(auth.as_deref(), Some("Bearer teste"), "todo pedido sai com o login");
        let body = call.body.as_deref().map(|b| serde_json::from_slice(b).unwrap()).unwrap_or_default();
        let (status, answer) = net(call.method.as_str(), call.url.as_str(), &body);
        log.lock().unwrap().push((call.method.to_string(), call.url.to_string(), body));
        Box::pin(async move { Ok(plugins::http::Answer { status, body: answer, ..Default::default() }) })
    });
    let options = plugins::host::HostOptions { http, login: Some("Bearer teste"), ..Default::default() };
    let app = router_parts(manager.clone(), config, services_for(manager, config), options).0;
    (app, sent)
}

fn ok(body: serde_json::Value) -> (u16, Vec<u8>) {
    (200, body.to_string().into_bytes())
}

fn repo_com_remote(path: PathBuf, remote: &str) -> PathBuf {
    std::fs::create_dir(&path).unwrap();
    for args in [&["init", "--quiet"][..], &["remote", "add", "origin", remote]] {
        let output = std::process::Command::new("git").args(args).current_dir(&path).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }
    path
}

/// Cria um token com escopo pelo token mestre e devolve `(id, valor)`.
async fn scoped_token(app: &Router, scopes: &[&str]) -> (String, String) {
    let (status, body) = call(app, Method::POST, "/api/tokens", Some(json!({ "name": "ci", "scopes": scopes }))).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    (body["id"].as_str().unwrap().to_owned(), body["token"].as_str().unwrap().to_owned())
}
