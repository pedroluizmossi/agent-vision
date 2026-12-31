//! Rotas das preferências do usuário (ADR 0108). As regras ficam no core ([`av_core::preferences`]).
//!
//! - **Só o token mestre** (sem linha em `scopes.rs`): o que entra aqui vai nas instruções de toda tarefa nova.
//! - Uma rota por item, e não a lista inteira: a tela e o assistente podem mexer juntos sem um apagar o do outro.

use av_core::preferences::{Preference, PreferenceSource};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use super::{ApiResult, blocking};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/preferences", get(list).post(create)).route("/api/preferences/{id}", put(update).delete(remove))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreferenceBody {
    text: String,
}

async fn list(State(s): State<AppState>) -> ApiResult<Json<Vec<Preference>>> {
    Ok(Json(blocking(&s.manager, |m| m.preferences()).await?))
}

async fn create(State(s): State<AppState>, Json(body): Json<PreferenceBody>) -> ApiResult {
    let made = blocking(&s.manager, move |m| m.add_preference(&body.text, PreferenceSource::User)).await?;
    Ok((StatusCode::CREATED, Json(made)).into_response())
}

async fn update(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<PreferenceBody>) -> ApiResult<Json<Preference>> {
    Ok(Json(blocking(&s.manager, move |m| m.edit_preference(id, &body.text, None)).await?))
}

async fn remove(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    blocking(&s.manager, move |m| m.remove_preference(id, None)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[cfg(test)]
mod tests {
    use av_core::{Manager, Store};
    use axum::Router;
    use axum::http::{Method, Request, header};
    use serde_json::{Value, json};
    use tower::ServiceExt;
    use uuid::Uuid;

    use crate::{Config, TEST_TOKEN, router};

    async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (u16, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(axum::body::Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn guarda_muda_apaga_e_diz_o_que_nao_vale() {
        let app = router(Manager::new(Store::in_memory().unwrap()).unwrap(), &Config::for_tests());
        assert_eq!(call(&app, Method::GET, "/api/preferences", None).await, (200, json!([])));
        let (status, made) = call(&app, Method::POST, "/api/preferences", Some(json!({ "text": " PR com imagens " }))).await;
        assert_eq!((status, &made["text"], &made["source"]), (201, &json!("PR com imagens"), &json!("user")));
        let uri = format!("/api/preferences/{}", made["id"].as_str().unwrap());
        let (status, edited) = call(&app, Method::PUT, &uri, Some(json!({ "text": "PR sempre com imagens" }))).await;
        assert_eq!((status, &edited["text"], &edited["created_at"]), (200, &json!("PR sempre com imagens"), &made["created_at"]));

        let (status, body) = call(&app, Method::POST, "/api/preferences", Some(json!({ "text": "pr sempre com imagens" }))).await;
        assert_eq!((status, body["code"].as_str()), (400, Some("invalid")));
        assert_eq!(call(&app, Method::POST, "/api/preferences", Some(json!({ "text": "x", "source": "assistant" }))).await.0, 422, "a origem não vem de fora");
        assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, 204);
        let (status, body) = call(&app, Method::PUT, &format!("/api/preferences/{}", Uuid::new_v4()), Some(json!({ "text": "x" }))).await;
        assert_eq!((status, body["code"].as_str()), (404, Some("preference_not_found")));
        assert_eq!(call(&app, Method::GET, "/api/preferences", None).await, (200, json!([])));
    }
}
