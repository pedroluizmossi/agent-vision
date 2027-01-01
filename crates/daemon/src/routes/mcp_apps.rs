//! Host de MCP Apps (`ui://`): página isolada do iframe e ponte autenticada para recursos e ferramentas.
//!
//! - **`GET /api/mcp-app-frame` não exige credencial**, porque um iframe não envia cabeçalho `Authorization`.
//!   Ela devolve sempre a mesma casca fixa, sem nenhum dado do daemon, do usuário ou de plugins.
//! - **Isolamento no cabeçalho (`APP_FRAME_CSP`)**: `sandbox allow-scripts` sem `allow-same-origin` garante
//!   origem opaca, sem acesso a `window.__TAURI__`, token mestre, cookies ou rede (`connect-src 'none'`).
//! - **Leitura de recursos e chamadas de ferramentas (`/api/mcp-apps/...`)**: exigem o token mestre (fora de
//!   `scopes.rs`) e restringem cada chamada estritamente à fonte (`plugin` ou `connection`) que serviu a UI.

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiResult, blocking};
use crate::AppState;

/// CSP da casca isolada de MCP Apps: origem opaca, sem rede (`connect-src 'none'`), com fontes e imagens embutidas
/// (`data:` e `blob:`) para bundles offline como o Excalidraw. **Sem `blob:` em `script-src`:** um quadro criado pelo app rodaria
/// script com o WebRTC, que a casca apaga e a CSP não cobre.
const APP_FRAME_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'nonce-NONCE' 'unsafe-eval' 'wasm-unsafe-eval'; \
    style-src 'unsafe-inline'; img-src data: blob:; font-src data: blob:; worker-src blob:; connect-src 'none'; base-uri 'none'; form-action 'none'";

const FRAME: &str = include_str!("mcp-app-frame.html");

/// Teto do corpo JSON de resposta de uma ferramenta chamada por um MCP App (ex.: cena Excalidraw).
const MAX_APP_TOOL_BYTES: usize = 4 * 1024 * 1024;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/mcp-app-frame", get(app_frame))
        .route("/api/mcp-apps/plugin/{id}/resource", get(plugin_resource))
        .route("/api/mcp-apps/plugin/{id}/call", post(plugin_call))
        .route("/api/mcp-apps/connection/{name}/resource", get(connection_resource))
        .route("/api/mcp-apps/connection/{name}/call", post(connection_call))
}

async fn app_frame() -> Response {
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8".to_owned()),
            (header::CONTENT_SECURITY_POLICY, APP_FRAME_CSP.replace("NONCE", &nonce)),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
            (header::REFERRER_POLICY, "no-referrer".to_owned()),
            (header::X_DNS_PREFETCH_CONTROL, "off".to_owned()),
            (header::CACHE_CONTROL, "no-cache".to_owned()),
        ],
        FRAME.replace("NONCE", &nonce),
    )
        .into_response()
}

#[derive(Deserialize)]
struct ResourceQuery {
    uri: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallBody {
    tool: String,
    #[serde(default)]
    arguments: Value,
    #[serde(default)]
    project_id: Option<uuid::Uuid>,
}

async fn plugin_resource(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ResourceQuery>,
) -> ApiResult<Json<Value>> {
    let resource = s
        .plugin_hosts
        .read_ui_resource(&id, &q.uri)
        .await
        .map_err(|(status, msg)| super::error(status, &msg))?;
    Ok(Json(resource))
}

async fn plugin_call(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<CallBody>,
) -> ApiResult<Json<Value>> {
    let args = if body.arguments.is_null() { json!({}) } else { body.arguments };
    let result = s
        .plugin_hosts
        .call_app_tool(&id, &body.tool, &args, body.project_id)
        .await
        .map_err(|(status, msg)| super::error(status, &msg))?;
    if serde_json::to_vec(&result).map_or(true, |b| b.len() > MAX_APP_TOOL_BYTES) {
        return Err(super::error(StatusCode::PAYLOAD_TOO_LARGE, "resposta da ferramenta passou do limite").into());
    }
    Ok(Json(result))
}

async fn find_connection(s: &AppState, name: String) -> ApiResult<av_core::connections::Connection> {
    let all = blocking(&s.manager, |m| m.connections()).await?;
    all.into_iter()
        .find(|c| c.name == name)
        .ok_or_else(|| super::error(StatusCode::NOT_FOUND, "conexão não encontrada").into())
}

async fn connection_resource(
    State(s): State<AppState>,
    Path(name): Path<String>,
    Query(q): Query<ResourceQuery>,
) -> ApiResult<Json<Value>> {
    if !crate::plugins::panels::valid_ui_uri(&q.uri) {
        return Err(super::error(StatusCode::BAD_REQUEST, "URI ui:// inválida").into());
    }
    let conn = find_connection(&s, name).await?;
    let reply = s
        .connections
        .read_resource(&conn, &q.uri)
        .await
        .map_err(|e| super::error(StatusCode::BAD_GATEWAY, &e))?;
    let item = reply["contents"]
        .as_array()
        .and_then(|arr| arr.first())
        .ok_or_else(|| super::error(StatusCode::BAD_GATEWAY, "recurso ui:// vazio"))?;
    let mime = item["mimeType"].as_str().unwrap_or("");
    if mime != "text/html;profile=mcp-app" && mime != "text/html" {
        return Err(super::error(StatusCode::BAD_GATEWAY, "tipo de recurso ui:// não suportado").into());
    }
    let html = resource_html(item).ok_or_else(|| super::error(StatusCode::BAD_GATEWAY, "recurso ui:// sem conteúdo HTML"))?;
    if html.len() > crate::plugins::panels::MAX_UI_BYTES {
        return Err(super::error(StatusCode::PAYLOAD_TOO_LARGE, "recurso ui:// passou do limite").into());
    }
    Ok(Json(json!({ "uri": q.uri, "mimeType": "text/html;profile=mcp-app", "html": html })))
}

/// O HTML de um recurso: `text` ou, como o MCP também permite, `blob` em base64.
fn resource_html(item: &Value) -> Option<std::borrow::Cow<'_, str>> {
    use base64::Engine;
    if let Some(text) = item["text"].as_str() {
        return Some(text.into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(item["blob"].as_str()?).ok()?;
    String::from_utf8(bytes).ok().map(Into::into)
}

async fn connection_call(
    State(s): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<CallBody>,
) -> ApiResult<Json<Value>> {
    if !crate::tool_sources::valid_tool_name(&body.tool) {
        return Err(super::error(StatusCode::BAD_REQUEST, "nome de ferramenta inválido").into());
    }
    let conn = find_connection(&s, name).await?;
    let args = if body.arguments.is_null() { json!({}) } else { body.arguments };
    let result = s
        .connections
        .call_app_tool(&conn, &body.tool, &args)
        .await
        .map_err(|e| super::error(StatusCode::BAD_GATEWAY, &e.message))?;
    if serde_json::to_vec(&result).map_or(true, |b| b.len() > MAX_APP_TOOL_BYTES) {
        return Err(super::error(StatusCode::PAYLOAD_TOO_LARGE, "resposta da ferramenta passou do limite").into());
    }
    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;

    use super::*;
    use crate::{Config, router};

    #[test]
    fn interface_vem_em_texto_ou_em_base64() {
        assert_eq!(resource_html(&json!({ "text": "<p>oi</p>" })).as_deref(), Some("<p>oi</p>"));
        assert_eq!(resource_html(&json!({ "blob": "PHA+b2k8L3A+" })).as_deref(), Some("<p>oi</p>"));
        assert!(resource_html(&json!({ "blob": "/w==" })).is_none() && resource_html(&json!({})).is_none());
    }

    async fn status_of(app: &Router, method: Method, uri: &str) -> StatusCode {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(req).await.unwrap().status()
    }

    #[test]
    fn a_casca_do_mcp_app_isola_origem_e_rede() {
        assert!(!APP_FRAME_CSP.contains("allow-same-origin"));
        assert!(APP_FRAME_CSP.contains("connect-src 'none'"));
        assert!(APP_FRAME_CSP.contains("default-src 'none'"));
        assert!(FRAME.contains("nonce=\"NONCE\"") && FRAME.contains("RTCPeerConnection"));
        assert!(!FRAME.contains("http"));
        assert!(FRAME.contains("zoomWheel") && FRAME.contains("zoomKey"));
        let (scripts, _) = APP_FRAME_CSP.split_once("style-src").unwrap();
        assert!(!scripts.contains("blob:") && !scripts.contains("unsafe-inline"), "um quadro criado pelo app rodaria script com WebRTC");
    }

    async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {}", crate::TEST_TOKEN))
            .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// Com o Navegador, que vem com o app e roda sem sandbox: a ponte inteira, da rota ao plugin.
    #[tokio::test]
    async fn a_ponte_le_a_interface_do_plugin_e_so_chama_o_que_ele_oferece() {
        let manager = av_core::Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let app = router(manager, &Config::for_tests());
        let resource = |uri: &str| format!("/api/mcp-apps/plugin/browser/resource?uri={uri}");
        let (status, body) = call(&app, Method::GET, &resource(av_official_plugins::browser::UI_URI), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["mimeType"], "text/html;profile=mcp-app");
        assert!(body["html"].as_str().is_some_and(|html| html.contains("<script")), "{body}");
        for (uri, expected) in [
            ("ui://browser/outra.html", StatusCode::BAD_GATEWAY),
            ("ui://browser/../view.html", StatusCode::BAD_REQUEST),
            ("file:///etc/passwd", StatusCode::BAD_REQUEST),
        ] {
            assert_eq!(call(&app, Method::GET, &resource(uri), None).await.0, expected, "{uri}");
        }
        let uri = "/api/mcp-apps/plugin/nao-existe/resource?uri=ui://nao-existe/tela.html";
        assert_eq!(call(&app, Method::GET, uri, None).await.0, StatusCode::CONFLICT);

        let route = "/api/mcp-apps/plugin/browser/call";
        for (body, expected) in [
            (json!({ "tool": "inventada" }), StatusCode::FORBIDDEN),
            (json!({ "tool": "nome inválido" }), StatusCode::BAD_REQUEST),
            (json!({ "tool": "tabs", "outro": 1 }), StatusCode::UNPROCESSABLE_ENTITY),
        ] {
            assert_eq!(call(&app, Method::POST, route, Some(body.clone())).await.0, expected, "{body}");
        }
    }

    #[tokio::test]
    async fn so_a_casca_mcp_app_dispensa_token() {
        let manager = av_core::Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let app = router(manager, &Config::for_tests());
        assert_eq!(status_of(&app, Method::GET, "/api/mcp-app-frame").await, StatusCode::OK);
        for (method, uri) in [
            (Method::POST, "/api/mcp-app-frame"),
            (Method::GET, "/api/mcp-apps/plugin/excalidraw/resource?uri=ui://excalidraw/board.html"),
            (Method::POST, "/api/mcp-apps/plugin/excalidraw/call"),
            (Method::GET, "/api/mcp-apps/connection/ext/resource?uri=ui://ext/app.html"),
            (Method::POST, "/api/mcp-apps/connection/ext/call"),
        ] {
            assert_eq!(status_of(&app, method, uri).await, StatusCode::UNAUTHORIZED, "{uri}");
        }
    }
}
