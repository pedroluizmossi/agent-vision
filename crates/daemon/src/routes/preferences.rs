//! Rotas das regras do usuário, das que os agents sugerem e das opções da memória (ADRs 0108 e 0115). As regras ficam no core ([`av_core::preferences`]).
//!
//! - **Só o token mestre** (sem linha em `scopes.rs`): o que entra aqui vai nas instruções das tarefas novas do dono.
//! - Uma rota por item, e não a lista inteira: a tela e o assistente podem mexer juntos sem um apagar o do outro.

use av_core::preferences::{MemorySettings, Preference, PreferenceInput, PreferenceSource, PreferenceSuggestion, RuleOwner};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use super::{ApiResult, blocking};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/preferences", get(list).post(create))
        .route("/api/preferences/{id}", put(update).delete(remove))
        .route("/api/preferences/suggestions", get(suggestions))
        .route("/api/preferences/suggestions/{id}", delete(dismiss))
        .route("/api/preferences/suggestions/{id}/accept", post(accept))
        .route("/api/memory", get(memory).put(set_memory))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditBody {
    text: String,
    owner: Option<RuleOwner>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AcceptBody {
    text: Option<String>,
    owner: Option<RuleOwner>,
}

async fn list(State(s): State<AppState>) -> ApiResult<Json<Vec<Preference>>> {
    Ok(Json(blocking(&s.manager, |m| m.preferences()).await?))
}

async fn create(State(s): State<AppState>, Json(body): Json<PreferenceInput>) -> ApiResult {
    let made = blocking(&s.manager, move |m| m.add_rule(body, PreferenceSource::User)).await?;
    Ok((StatusCode::CREATED, Json(made)).into_response())
}

async fn update(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<EditBody>) -> ApiResult<Json<Preference>> {
    Ok(Json(blocking(&s.manager, move |m| m.edit_preference(id, &body.text, body.owner, None)).await?))
}

async fn remove(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    blocking(&s.manager, move |m| m.remove_preference(id, None)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn suggestions(State(s): State<AppState>) -> ApiResult<Json<Vec<PreferenceSuggestion>>> {
    Ok(Json(blocking(&s.manager, |m| m.rule_suggestions()).await?))
}

async fn accept(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<AcceptBody>) -> ApiResult<Json<Preference>> {
    Ok(Json(blocking(&s.manager, move |m| m.accept_rule(id, body.text, body.owner)).await?))
}

async fn dismiss(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    blocking(&s.manager, move |m| m.dismiss_rule(id)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn memory(State(s): State<AppState>) -> ApiResult<Json<MemorySettings>> {
    Ok(Json(blocking(&s.manager, |m| m.memory_settings()).await?))
}

async fn set_memory(State(s): State<AppState>, Json(settings): Json<MemorySettings>) -> ApiResult<Json<MemorySettings>> {
    Ok(Json(blocking(&s.manager, move |m| m.set_memory_settings(settings)).await?))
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

    #[tokio::test]
    async fn dono_sugestoes_e_opcoes_da_memoria() {
        let app = router(Manager::new(Store::in_memory().unwrap()).unwrap(), &Config::for_tests());
        let body = json!({ "text": "Seja breve", "owner": { "kind": "assistant" }, "said": "seja breve", "task_id": Uuid::nil() });
        let (status, made) = call(&app, Method::POST, "/api/preferences", Some(body)).await;
        assert_eq!((status, &made["owner"], &made["said"]), (201, &json!({ "kind": "assistant" }), &json!("seja breve")));
        let uri = format!("/api/preferences/{}", made["id"].as_str().unwrap());
        let (_, edited) = call(&app, Method::PUT, &uri, Some(json!({ "text": "Seja breve", "owner": { "kind": "everywhere" } }))).await;
        assert_eq!(edited["owner"], json!({ "kind": "everywhere" }));

        assert_eq!(call(&app, Method::GET, "/api/preferences/suggestions", None).await, (200, json!([])));
        let gone = format!("/api/preferences/suggestions/{}", Uuid::new_v4());
        assert_eq!(call(&app, Method::POST, &format!("{gone}/accept"), Some(json!({}))).await.0, 404);
        assert_eq!(call(&app, Method::DELETE, &gone, None).await.0, 404);

        assert_eq!(call(&app, Method::GET, "/api/memory", None).await, (200, json!({ "start": true, "suggestions": true })));
        let off = json!({ "start": true, "suggestions": false });
        assert_eq!(call(&app, Method::PUT, "/api/memory", Some(off.clone())).await, (200, off.clone()));
        assert_eq!(call(&app, Method::GET, "/api/memory", None).await, (200, off));
    }
}
