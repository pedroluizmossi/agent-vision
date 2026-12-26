//! Os painéis que o agent monta na conversa (ADR 0066): a opção que liga o recurso e a página isolada em que a prévia de
//! HTML roda.
//!
//! - **`GET /api/preview-frame` não tem credencial**, porque um iframe não manda cabeçalho. Ela devolve sempre a mesma
//!   página, sem nada do daemon, da tarefa ou do usuário. O HTML do agent chega depois, do app, por `postMessage`.
//! - **O isolamento vai no cabeçalho** ([`FRAME_CSP`]): `sandbox` sem `allow-same-origin` dá à página uma origem própria, sem
//!   cookies, armazenamento ou acesso ao app, e nenhuma diretiva libera a rede. Vale também para quem abrir o endereço à mão.
//!   Uma página dentro do app não serviria: ela herda a CSP dele, que barra o script escrito no arquivo.
//! - A página só ouve quem a abriu, uma vez, e só manda de volta a altura e o texto de um erro. **Nada nela manda mensagem ao
//!   agent.**

use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use super::{blocking, respond};
use crate::AppState;

/// `NONCE` muda a cada resposta. Só o script da página a tem: o do agent roda por ela (`unsafe-eval`), e um quadro que ele crie
/// não roda nada. A CSP não cobre o WebRTC (o Chrome 159 ignora a diretiva `webrtc`): a página o apaga antes de rodar qualquer coisa.
const FRAME_CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'nonce-NONCE' 'unsafe-eval'; style-src 'unsafe-inline'; \
    img-src data: blob:; font-src data:; base-uri 'none'; form-action 'none'";

const FRAME: &str = include_str!("preview-frame.html");

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/panels", put(set_panels)).route("/api/preview-frame", get(preview_frame))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PanelsBody {
    enabled: bool,
}

async fn set_panels(State(s): State<AppState>, Json(body): Json<PanelsBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_panels(body.enabled).map(|enabled| json!({ "enabled": enabled }))).await)
}

async fn preview_frame() -> Response {
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8".to_owned()),
            (header::CONTENT_SECURITY_POLICY, FRAME_CSP.replace("NONCE", &nonce)),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
            (header::REFERRER_POLICY, "no-referrer".to_owned()),
            (header::X_DNS_PREFETCH_CONTROL, "off".to_owned()),
            (header::CACHE_CONTROL, "no-cache".to_owned()),
        ],
        FRAME.replace("NONCE", &nonce),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Method, Request, StatusCode};
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;
    use crate::{Config, TEST_TOKEN, router};

    async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>, token: bool) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(uri).header(header::HOST, "127.0.0.1:7317").header(header::CONTENT_TYPE, "application/json");
        if token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"));
        }
        let response = app.clone().oneshot(request.body(body.map_or_else(Body::empty, |b| Body::from(b.to_string()))).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    fn app() -> Router {
        let manager = av_core::Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        router(manager, &Config::for_tests())
    }

    #[test]
    fn a_pagina_da_previa_nao_libera_rede_nem_a_origem_do_app() {
        assert!(!FRAME_CSP.contains("allow-same-origin") && !FRAME_CSP.contains("connect-src") && !FRAME_CSP.contains("http"));
        assert!(FRAME_CSP.contains("default-src 'none'"));
        let (scripts, _) = FRAME_CSP.split_once("style-src").unwrap();
        assert!(!scripts.contains("unsafe-inline"), "um quadro criado pelo agent rodaria script com WebRTC");
        assert!(FRAME.contains("nonce=\"NONCE\"") && FRAME.contains("RTCPeerConnection"));
        assert!(!FRAME.contains("http"), "a página é fixa e não busca nada");
    }

    #[tokio::test]
    async fn a_opcao_desliga_e_aparece_no_sistema() {
        let app = app();
        assert_eq!(call(&app, Method::GET, "/api/system", None, true).await.1["panels"], true);
        assert_eq!(call(&app, Method::PUT, "/api/panels", Some(json!({ "enabled": false })), true).await, (StatusCode::OK, json!({ "enabled": false })));
        assert_eq!(call(&app, Method::GET, "/api/system", None, true).await.1["panels"], false);
        assert!(call(&app, Method::PUT, "/api/panels", Some(json!({})), true).await.0.is_client_error());
    }

    #[tokio::test]
    async fn so_a_pagina_da_previa_dispensa_o_token() {
        let app = app();
        assert_eq!(call(&app, Method::GET, "/api/preview-frame", None, false).await.0, StatusCode::OK);
        for (method, uri) in [(Method::POST, "/api/preview-frame"), (Method::PUT, "/api/panels"), (Method::GET, "/api/preview-frame/x")] {
            assert_eq!(call(&app, method, uri, None, false).await.0, StatusCode::UNAUTHORIZED, "{uri}");
        }
    }
}
