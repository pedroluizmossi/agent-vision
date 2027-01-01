//! A loja e os pacotes instalados (ADR 0099). As regras estão em `crate::packages`. Rotas só do token mestre, fora da tabela de escopos.

use av_core::packages::{InstalledPackage, PackageContent, PackageInstall, PackagePlan, PackageRef, StoreView};
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;

use super::{ApiError, ApiResult, error, to_the_end};
use crate::AppState;
use crate::packages::StoreError;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/store", get(view))
        .route("/api/store/try", post(try_out))
        .route("/api/store/plan", post(plan))
        .route("/api/store/install", post(install))
        .route("/api/store/media/{sha256}", get(media))
        .route("/api/packages", get(installed))
        .route("/api/packages/{id}", delete(remove))
        .route("/api/packages/{id}/content", get(content))
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        let status = match e {
            StoreError::NotFound(_) => StatusCode::NOT_FOUND,
            StoreError::Conflict(_) => StatusCode::CONFLICT,
            StoreError::Network(_) | StoreError::Refused(_) => StatusCode::BAD_GATEWAY,
            StoreError::Disk(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        error(status, &e.to_string()).into()
    }
}

#[derive(Deserialize)]
struct ViewQuery {
    #[serde(default)]
    refresh: bool,
}

async fn view(State(s): State<AppState>, Query(query): Query<ViewQuery>) -> ApiResult<Json<StoreView>> {
    Ok(Json(s.packages.view(query.refresh).await?))
}

async fn try_out(State(s): State<AppState>, Json(wanted): Json<PackageRef>) -> ApiResult<Json<PackageContent>> {
    Ok(Json(s.packages.try_out(&wanted).await?))
}

/// O que instalar faria aqui, com os textos inteiros. Não muda nada.
async fn plan(State(s): State<AppState>, Json(wanted): Json<PackageInstall>) -> ApiResult<Json<PackagePlan>> {
    Ok(Json(s.packages.plan(&wanted).await?))
}

/// Uma imagem da vitrine. O endereço é o resumo dela, então ela nunca muda.
async fn media(State(s): State<AppState>, Path(sha256): Path<String>) -> ApiResult<impl IntoResponse> {
    let headers = [(header::CONTENT_TYPE, "image/webp"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff"), (header::CACHE_CONTROL, "private, max-age=31536000, immutable")];
    Ok((headers, s.packages.media(&sha256).await?))
}

async fn install(State(s): State<AppState>, Json(wanted): Json<PackageInstall>) -> ApiResult<Json<InstalledPackage>> {
    // Largada no meio, a instalação deixaria o plugin parado ou a pasta sem o registro.
    let installed = to_the_end(async move {
        let installed = s.packages.install(&wanted).await?;
        s.manager.notify_packages_changed();
        Ok::<_, StoreError>(installed)
    })
    .await??;
    Ok(Json(installed))
}

async fn installed(State(s): State<AppState>) -> ApiResult<Json<Vec<InstalledPackage>>> {
    Ok(Json(s.packages.installed().await?))
}

async fn content(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<PackageContent>> {
    Ok(Json(s.packages.content(&id).await?))
}

async fn remove(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    to_the_end(async move {
        s.packages.remove(&id).await?;
        s.manager.notify_packages_changed();
        Ok::<_, StoreError>(StatusCode::NO_CONTENT)
    })
    .await?
    .map_err(ApiError::from)
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Method, Request, header};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use crate::{Config, TEST_TOKEN};

    async fn call(app: &axum::Router, method: Method, uri: &str, body: Option<Value>, token: Option<&str>) -> (u16, Value) {
        let mut request = Request::builder().method(method).uri(uri).header(header::HOST, "127.0.0.1:7317").header(header::CONTENT_TYPE, "application/json");
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let response = app.clone().oneshot(request.body(Body::from(body.map(|b| b.to_string()).unwrap_or_default())).unwrap()).await.unwrap();
        let status = response.status().as_u16();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn so_o_token_mestre_chega_a_loja() {
        let manager = av_core::Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let app = crate::router(manager, &Config::for_tests());
        let scopes: Vec<_> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (_, token) = call(&app, Method::POST, "/api/tokens", Some(json!({ "name": "ci", "scopes": scopes })), Some(TEST_TOKEN)).await;
        let wanted = json!({ "id": "snow-theme", "sha256": "0" });
        for (method, uri, body) in [
            (Method::GET, "/api/store", None),
            (Method::POST, "/api/store/try", Some(wanted.clone())),
            (Method::POST, "/api/store/plan", Some(wanted.clone())),
            (Method::POST, "/api/store/install", Some(wanted)),
            (Method::GET, "/api/store/media/abc", None),
            (Method::GET, "/api/packages", None),
            (Method::GET, "/api/packages/snow-theme/content", None),
            (Method::DELETE, "/api/packages/snow-theme", None),
        ] {
            for (token, expected) in [(None, 401), (Some(token["token"].as_str().unwrap()), 403)] {
                assert_eq!(call(&app, method.clone(), uri, body.clone(), token).await.0, expected, "{method} {uri}");
            }
        }
        assert_eq!(call(&app, Method::GET, "/api/packages", None, Some(TEST_TOKEN)).await, (200, json!([])));
    }
}
