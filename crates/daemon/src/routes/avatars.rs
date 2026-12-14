//! Imagens de avatar de presets e bots (`av_core::Avatar::Image`).
//!
//! Regras:
//! - Só o token mestre: as rotas não têm linha em `scopes.rs`.
//! - O envio é o corpo cru, com `Content-Type` `image/png`, `image/jpeg` ou `image/webp`, até
//!   `av_core::manager::MAX_AVATAR_BYTES`. Quem confere o tipo pelos bytes e grava em `<dados>/avatars` é o
//!   `Manager::save_avatar`; aqui só se lê o cabeçalho.
//! - A leitura é pelo `Uuid` que o envio devolveu, nunca por caminho. A imagem não muda (trocar é enviar
//!   outra), então vai com cache longo, `nosniff` e `FILE_CSP`.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use uuid::Uuid;

use super::{ApiResult, blocking, error};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/avatars",
            post(upload).layer(axum::extract::DefaultBodyLimit::max(av_core::manager::MAX_AVATAR_BYTES + 1024)),
        )
        .route("/api/avatars/{id}", get(read))
}

/// Guarda a imagem do corpo e devolve `{ "id": "<uuid>" }`.
async fn upload(State(s): State<AppState>, headers: HeaderMap, body: axum::body::Bytes) -> ApiResult {
    let mime = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let id = blocking(&s.manager, move |m| m.save_avatar(&mime, &body)).await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

async fn read(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    let manager = s.manager.clone();
    let found = super::off_runtime(move || {
        manager.avatar_file(id).map(|(path, mime)| std::fs::read(path).map(|bytes| (bytes, mime)))
    })
    .await?;
    let (bytes, mime) = match found {
        Some(Ok(found)) => found,
        Some(Err(e)) => return Err(error(StatusCode::INTERNAL_SERVER_ERROR, &format!("não deu para ler a imagem: {e}")).into()),
        None => return Err(error(StatusCode::NOT_FOUND, "imagem de avatar não encontrada").into()),
    };
    Ok(response(bytes, mime))
}

fn response(bytes: Vec<u8>, mime: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "private, max-age=31536000, immutable"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, super::FILE_CSP),
        ],
        bytes,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use tower::ServiceExt;

    use crate::{Config, TEST_TOKEN, router};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    async fn body_bytes(res: axum::response::Response) -> axum::body::Bytes {
        axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap()
    }

    fn app() -> (axum::Router, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let manager = av_core::Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap();
        manager.set_avatars_dir(dir.path().join("avatars"));
        (router(manager, &Config::for_tests()), dir)
    }

    fn upload(mime: &str, body: &[u8], token: Option<&str>) -> Request<Body> {
        let mut req = Request::post("/api/avatars").header(header::HOST, "127.0.0.1:7317").header(header::CONTENT_TYPE, mime);
        if let Some(token) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        req.body(Body::from(body.to_vec())).unwrap()
    }

    #[tokio::test]
    async fn avatar_envia_e_le_com_o_tipo_e_o_cache() {
        let (app, _dir) = app();
        let res = app.clone().oneshot(upload("image/png", PNG, Some(TEST_TOKEN))).await.unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        let body: serde_json::Value = serde_json::from_slice(&body_bytes(res).await).unwrap();
        let id = body["id"].as_str().unwrap().to_owned();

        let get = Request::get(format!("/api/avatars/{id}"))
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(get).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(res.headers()[header::CACHE_CONTROL], "private, max-age=31536000, immutable");
        assert_eq!(res.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(res.headers()[header::CONTENT_SECURITY_POLICY], crate::routes::FILE_CSP);
        assert_eq!(&body_bytes(res).await[..], PNG);

        let missing = Request::get(format!("/api/avatars/{}", uuid::Uuid::new_v4()))
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(app.oneshot(missing).await.unwrap().status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn avatar_recusa_bytes_que_nao_batem_com_o_tipo_e_sem_token() {
        let (app, _dir) = app();
        let res = app.clone().oneshot(upload("image/jpeg", PNG, Some(TEST_TOKEN))).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        // SVG não vira avatar, nem bem formado.
        for svg in [&b"<svg/>"[..], br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#] {
            let res = app.clone().oneshot(upload("image/svg+xml", svg, Some(TEST_TOKEN))).await.unwrap();
            assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        }
        let res = app.clone().oneshot(upload("image/png", PNG, None)).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        let mut big = PNG.to_vec();
        big.resize(av_core::manager::MAX_AVATAR_BYTES + 1, 0);
        let res = app.oneshot(upload("image/png", &big, Some(TEST_TOKEN))).await.unwrap();
        assert!(res.status() == StatusCode::BAD_REQUEST || res.status() == StatusCode::PAYLOAD_TOO_LARGE);
    }
}
