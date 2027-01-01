//! O cofre de segredos ([`crate::vault`]): listar os nomes, definir ou trocar um valor e apagar.
//!
//! **Tudo aqui é só do token mestre** (nenhuma linha na tabela de escopos): o valor vira a credencial de
//! conexões que rodam como o usuário. **Nenhuma resposta traz valor**; o corpo do `PUT` é lido à mão para
//! nem a mensagem de um corpo malformado repetir o que veio nele. Definir exige `confirm_name` igual ao nome
//! (a pessoa digita o nome), senão `422`. Trocar ou apagar um segredo esquece a credencial guardada e fecha o
//! processo stdio das conexões que o usam, para o próximo uso ler o valor novo. O histórico de cada nome
//! (`GET /api/vault/{name}/history`) traz só a ação e a hora.
//!
//! Nomes escopados (`<fonte>/<app>/<nome>`) vão no caminho com as barras codificadas (`%2F`).

use av_core::connections::CredentialSource;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use super::{ApiError, ApiResult, off_runtime};
use crate::AppState;
use crate::vault::{self, VaultError};

/// Teto do valor de um segredo, em caracteres.
const MAX_VALUE_CHARS: usize = 8192;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/vault", get(list))
        .route("/api/vault/{name}", axum::routing::put(set).delete(delete))
        .route("/api/vault/{name}/history", get(history))
}

/// O histórico de um nome: só a ação (`created`, `changed`, `deleted`) e a hora, do mais novo ao mais antigo.
async fn history(State(s): State<AppState>, Path(name): Path<String>) -> ApiResult {
    let vault = s.vault.clone();
    let events = off_runtime(move || vault.history(&name).map_err(vault_error)).await??;
    Ok(Json(json!({ "events": events })).into_response())
}

/// Os nomes registrados e os citados, com onde cada um é usado e se tem valor.
async fn list(State(s): State<AppState>) -> ApiResult {
    let plugins = s.plugins.clone();
    let (manager, vault) = (s.manager.clone(), s.vault.clone());
    let overview = off_runtime(move || -> Result<_, ApiError> {
        let uses = vault::uses(&manager, &plugins)?;
        vault.overview(&uses).map_err(vault_error)
    })
    .await??;
    Ok(Json(overview).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetInput {
    value: String,
    /// O nome digitado pela pessoa: precisa ser igual ao do caminho.
    confirm_name: String,
}

/// Define ou troca o valor. Responde a entrada do segredo, sem o valor.
async fn set(State(s): State<AppState>, Path(name): Path<String>, body: Bytes) -> ApiResult {
    // Sem repetir o motivo do serde: ele pode citar um pedaço do valor.
    let input: SetInput = serde_json::from_slice(&body)
        .map_err(|_| super::error(StatusCode::BAD_REQUEST, "corpo inválido: envie {value, confirm_name}"))?;
    if input.confirm_name != name {
        return Err(coded(StatusCode::UNPROCESSABLE_ENTITY, "confirm_name", "o nome digitado não confere com o do segredo").into());
    }
    if input.value.chars().count() > MAX_VALUE_CHARS {
        return Err(coded(StatusCode::BAD_REQUEST, "invalid", &format!("o valor passa de {MAX_VALUE_CHARS} caracteres")).into());
    }
    change(s, name, Some(input.value)).await
}

async fn delete(State(s): State<AppState>, Path(name): Path<String>) -> ApiResult {
    change(s, name, None).await
}

// A desconexão do cliente não pode interromper a invalidação após a escrita no chaveiro.
async fn change(s: AppState, name: String, value: Option<String>) -> ApiResult {
    tokio::spawn(async move {
        let plugins = s.plugins.clone();
        let rotation = s.connections.rotation.write().await;
        let (manager, vault, target) = (s.manager.clone(), s.vault.clone(), name.clone());
        let (result, uses) = off_runtime(move || -> Result<_, ApiError> {
            let uses = vault::uses(&manager, &plugins)?;
            let result = match value {
                Some(value) => vault.set(&target, &value).and_then(|_| vault.entry(&target, &uses)).map(Some),
                None => vault.delete(&target).map(|_| None),
            };
            Ok((result, uses.get(&target).cloned().unwrap_or_default()))
        }).await??;
        // A escrita pode ter dado certo antes de falhar a atualização do índice ou a releitura.
        if !matches!(result, Err(VaultError::InvalidName(_) | VaultError::EmptyValue | VaultError::NulValue)) {
            let source = CredentialSource::Vault { name: name.clone() };
            s.connections.credentials.invalidate(&source);
            s.plugin_hosts.forget_credential(&source);
            for used in uses.iter().filter(|u| u.kind == vault::USE_CONNECTION) {
                s.connections.forget(&used.name).await;
            }
            drop(rotation);
            for used in uses.iter().filter(|u| u.kind == "plugin") {
                s.plugin_hosts.restart(&used.name).await;
            }
        }
        Ok(match result.map_err(vault_error)? {
            Some(entry) => Json(entry).into_response(),
            None => Json(json!({ "name": name, "used_by": uses })).into_response(),
        })
    }).await.map_err(|_| super::error(StatusCode::INTERNAL_SERVER_ERROR, "operação do cofre interrompida"))?
}

fn coded(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": message, "code": code }))).into_response()
}

/// O erro do cofre na resposta. As mensagens nunca levam valor ([`VaultError`]).
fn vault_error(error: VaultError) -> ApiError {
    let (status, code) = match &error {
        VaultError::InvalidName(_) | VaultError::EmptyValue | VaultError::NulValue => (StatusCode::BAD_REQUEST, "invalid"),
        VaultError::Missing(_) => (StatusCode::NOT_FOUND, "vault_not_found"),
        VaultError::Locked => (StatusCode::LOCKED, "vault_locked"),
        VaultError::NoKeyring(_) => (StatusCode::SERVICE_UNAVAILABLE, "vault_unavailable"),
        VaultError::Keyring(_) => (StatusCode::BAD_GATEWAY, "vault_failed"),
        VaultError::Names(why) => {
            tracing::error!("cofre: {why}");
            (StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    };
    coded(status, code, &error.to_string()).into()
}

#[cfg(test)]
mod tests {
    use av_core::connections::ConnectionInput;
    use av_core::{Manager, Store};
    use axum::Router;
    use axum::http::{Method, Request, header};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use crate::{Config, TEST_TOKEN, router};

    const VALUE: &str = "valor-super-secreto-123";

    async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (u16, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(axum::body::Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status().as_u16();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains(VALUE), "o valor apareceu na resposta de {uri}: {text}");
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// Um daemon com a conexão `jira`, cuja credencial é o segredo `jira` do cofre (chaveiro falso).
    fn app() -> Router {
        let manager = Manager::new(Store::in_memory().unwrap()).unwrap();
        let input: ConnectionInput = serde_json::from_value(json!({
            "name": "jira",
            "transport": { "kind": "http", "url": "https://jira.example.com/mcp" },
            "credential": { "source": { "from": "vault", "name": "jira" }, "target": { "to": "bearer" } },
        }))
        .unwrap();
        manager.save_connection(None, input).unwrap();
        router(manager, &Config::for_tests())
    }

    #[tokio::test]
    async fn lista_sem_valor_com_usos_e_faltando() {
        let app = app();
        let (status, body) = call(&app, Method::GET, "/api/vault", None).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["keyring"], true);
        assert_eq!(body["missing"], json!(["jira"]), "citado pela conexão e sem valor");
        assert_eq!(body["secrets"][0]["name"], "jira");
        assert_eq!(body["secrets"][0]["defined"], false);
        assert_eq!(body["secrets"][0]["used_by"], json!([{ "kind": "connection", "name": "jira" }]));

        let (status, entry) = call(&app, Method::PUT, "/api/vault/jira", Some(json!({ "value": VALUE, "confirm_name": "jira" }))).await;
        assert_eq!(status, 200, "{entry}");
        assert_eq!(entry["defined"], true);
        assert!(entry["created_at"].is_string());
        call(&app, Method::PUT, "/api/vault/loja%2Fdify%2Fapi_key", Some(json!({ "value": VALUE, "confirm_name": "loja/dify/api_key" }))).await;

        let (_, body) = call(&app, Method::GET, "/api/vault", None).await;
        assert_eq!(body["missing"], json!([]));
        let names: Vec<&str> = body["secrets"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["jira", "loja/dify/api_key"]);
        assert!(body["secrets"].as_array().unwrap().iter().all(|s| s["defined"] == true && s.get("value").is_none()));
        assert_eq!(body["secrets"][1]["used_by"], json!([]));
    }

    #[tokio::test]
    async fn put_sem_confirmacao_e_recusado() {
        let app = app();
        let (status, body) = call(&app, Method::PUT, "/api/vault/jira", Some(json!({ "value": VALUE, "confirm_name": "Jira" }))).await;
        assert_eq!((status, body["code"].as_str()), (422, Some("confirm_name")));
        let (status, _) = call(&app, Method::PUT, "/api/vault/jira", Some(json!({ "value": VALUE }))).await;
        assert_eq!(status, 400, "sem confirm_name");
        // Um corpo malformado não repete o que veio nele (a checagem do valor fica no `call`).
        let (status, _) = call(&app, Method::PUT, "/api/vault/jira", Some(json!({ "value": [VALUE], "confirm_name": "jira" }))).await;
        assert_eq!(status, 400);
        let (status, body) = call(&app, Method::PUT, "/api/vault/1jira", Some(json!({ "value": VALUE, "confirm_name": "1jira" }))).await;
        assert_eq!((status, body["code"].as_str()), (400, Some("invalid")));
        let (status, _) = call(&app, Method::PUT, "/api/vault/jira", Some(json!({ "value": "  ", "confirm_name": "jira" }))).await;
        assert_eq!(status, 400, "valor vazio");

        let (_, body) = call(&app, Method::GET, "/api/vault", None).await;
        assert_eq!(body["secrets"][0]["defined"], false, "nada foi gravado");
    }

    #[tokio::test]
    async fn delete_devolve_os_usos() {
        let app = app();
        call(&app, Method::PUT, "/api/vault/jira", Some(json!({ "value": VALUE, "confirm_name": "jira" }))).await;
        let (status, body) = call(&app, Method::DELETE, "/api/vault/jira", None).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body, json!({ "name": "jira", "used_by": [{ "kind": "connection", "name": "jira" }] }));

        let (_, body) = call(&app, Method::GET, "/api/vault", None).await;
        assert_eq!(body["missing"], json!(["jira"]), "a conexão continua citando o nome");
        assert!(body["secrets"][0]["created_at"].is_null(), "o nome saiu do registro");
    }

    #[tokio::test]
    async fn historico_so_com_acao_e_hora() {
        let app = app();
        let (status, body) = call(&app, Method::GET, "/api/vault/jira/history", None).await;
        assert_eq!((status, body), (200, json!({ "events": [] })), "nunca definido");
        for _ in 0..2 {
            call(&app, Method::PUT, "/api/vault/jira", Some(json!({ "value": VALUE, "confirm_name": "jira" }))).await;
        }
        let (_, body) = call(&app, Method::GET, "/api/vault", None).await;
        assert!(body["secrets"][0]["changed_at"].is_string(), "a troca aparece na lista: {body}");
        call(&app, Method::DELETE, "/api/vault/jira", None).await;
        let (status, body) = call(&app, Method::GET, "/api/vault/jira/history", None).await;
        assert_eq!(status, 200, "{body}");
        let events = body["events"].as_array().unwrap();
        let actions: Vec<&str> = events.iter().map(|e| e["action"].as_str().unwrap()).collect();
        assert_eq!(actions, ["deleted", "changed", "created"]);
        assert!(events.iter().all(|e| e.as_object().unwrap().len() == 2 && e["at"].is_string()), "só a ação e a hora: {body}");
        // Nome escopado, com as barras codificadas, e nome inválido.
        let (status, _) = call(&app, Method::GET, "/api/vault/loja%2Fdify%2Fapi_key/history", None).await;
        assert_eq!(status, 200);
        let (status, _) = call(&app, Method::GET, "/api/vault/1jira/history", None).await;
        assert_eq!(status, 400);
    }
}
