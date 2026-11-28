//! Plugins (seção Plugins das Configurações): lista com o estado de execução, ligar com aprovação das
//! permissões, desligar, configuração e logs. Ligar, desligar e configurar já pedem ao hospedeiro
//! (`crate::plugins::host`) para reconciliar: o plugin sobe, para ou recebe `config_changed` logo em
//! seguida. Rotas só do token mestre, fora da tabela de escopos.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Map, Value, json};

use super::manager_error;
use crate::AppState;
use crate::plugins::registry::EnableRequest;
use crate::plugins::{PluginError, PluginInfo};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/plugins", get(list))
        .route("/api/plugins/{id}/enable", post(enable))
        .route("/api/plugins/{id}/disable", post(disable))
        .route("/api/plugins/{id}/config", get(config).put(save_config))
        .route("/api/plugins/{id}/logs", get(logs))
}

/// Roda no pool de bloqueio: a varredura lê o disco e o estado vem do SQLite.
async fn blocking<T: Send + 'static>(
    s: &AppState,
    f: impl FnOnce(&crate::plugins::Registry, &av_core::Manager) -> Result<T, PluginError> + Send + 'static,
) -> Result<T, Box<Response>> {
    let (registry, manager) = (Arc::clone(&s.plugins), s.manager.clone());
    match tokio::task::spawn_blocking(move || f(&registry, &manager)).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(e)) => Err(Box::new(plugin_error(e))),
        Err(e) => Err(Box::new(super::error(StatusCode::INTERNAL_SERVER_ERROR, &format!("consulta interrompida: {e}")))),
    }
}

async fn run<T: serde::Serialize + Send + 'static>(
    s: &AppState,
    f: impl FnOnce(&crate::plugins::Registry, &av_core::Manager) -> Result<T, PluginError> + Send + 'static,
) -> Response {
    match blocking(s, f).await {
        Ok(value) => Json(value).into_response(),
        Err(response) => *response,
    }
}

/// O estado de execução que o hospedeiro conhece vai junto do que o registro leu do disco.
fn with_runtime(s: &AppState, mut info: PluginInfo) -> PluginInfo {
    if let Some(runtime) = s.plugin_hosts.runtime(&info.id) {
        info.set_runtime(&runtime);
    }
    info
}

/// Muda o estado no registro, reconcilia o hospedeiro e devolve o plugin com o estado de execução.
async fn change(
    s: &AppState,
    f: impl FnOnce(&crate::plugins::Registry, &av_core::Manager) -> Result<PluginInfo, PluginError> + Send + 'static,
) -> Response {
    match blocking(s, f).await {
        Ok(info) => {
            s.plugin_hosts.sync().await;
            Json(with_runtime(s, info)).into_response()
        }
        Err(response) => *response,
    }
}

fn plugin_error(e: PluginError) -> Response {
    let status = match &e {
        PluginError::NotFound(_) => StatusCode::NOT_FOUND,
        PluginError::Invalid(_) => StatusCode::BAD_REQUEST,
        PluginError::ManifestInvalid(_) | PluginError::ApprovalMismatch => StatusCode::CONFLICT,
        PluginError::Io(message) => {
            tracing::error!("plugins: {message}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
        PluginError::Manager(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    if let PluginError::Manager(e) = e {
        return manager_error(e);
    }
    (status, Json(json!({ "error": e.to_string(), "code": e.code() }))).into_response()
}

async fn list(State(s): State<AppState>) -> Response {
    match blocking(&s, |registry, manager| registry.list(manager)).await {
        Ok(list) => Json(list.into_iter().map(|info| with_runtime(&s, info)).collect::<Vec<_>>()).into_response(),
        Err(response) => *response,
    }
}

async fn enable(State(s): State<AppState>, Path(id): Path<String>, Json(body): Json<EnableRequest>) -> Response {
    change(&s, move |registry, manager| registry.enable(manager, &id, body)).await
}

async fn disable(State(s): State<AppState>, Path(id): Path<String>) -> Response {
    change(&s, move |registry, manager| registry.disable(manager, &id)).await
}

async fn config(State(s): State<AppState>, Path(id): Path<String>) -> Response {
    run(&s, move |registry, manager| registry.config(manager, &id)).await
}

async fn save_config(State(s): State<AppState>, Path(id): Path<String>, Json(values): Json<Map<String, Value>>) -> Response {
    match blocking(&s, move |registry, manager| registry.set_config(manager, &id, values)).await {
        Ok(config) => {
            // O plugin rodando recebe `config_changed`.
            s.plugin_hosts.sync().await;
            Json(config).into_response()
        }
        Err(response) => *response,
    }
}

/// As últimas linhas do log do plugin (memória do hospedeiro; vazio se ele nunca rodou).
async fn logs(State(s): State<AppState>, Path(id): Path<String>) -> Response {
    let check = id.clone();
    match blocking(&s, move |registry, _| registry.exists(&check)).await {
        Ok(()) => Json(s.plugin_hosts.logs(&id)).into_response(),
        Err(response) => *response,
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::http::{Method, Request, header};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use crate::{Config, TEST_TOKEN, router};

    const MANIFESTO: &str = r#"
id = "fluxo"
name = "Fluxo"
version = "1.0.0"
api = 1
command = ["bin/plugin"]

[contributes]
settings = "settings.schema.json"

[permissions]
network = true
scopes = ["tasks:read"]
"#;

    /// Daemon com o banco em memória e a pasta de plugins em `<tmp>/plugins` (ao lado do "banco").
    fn app(tmp: &std::path::Path) -> Router {
        let dir = tmp.join("plugins/fluxo");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin/plugin"), "").unwrap();
        std::fs::write(dir.join("plugin.toml"), MANIFESTO).unwrap();
        std::fs::write(
            dir.join("settings.schema.json"),
            r#"{"fields": [{"key": "dry", "label": "Simular", "type": "boolean", "default": false}]}"#,
        )
        .unwrap();
        let config = Config { db_path: tmp.join("agent-vision.db"), ..Config::for_tests() };
        router(av_core::Manager::new(av_core::Store::in_memory().unwrap()).unwrap(), &config)
    }

    async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>, token: Option<&str>) -> (u16, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(token) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let req = req.body(axum::body::Body::from(body.map(|b| b.to_string()).unwrap_or_default())).unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status().as_u16();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn rotas_de_plugins_exigem_o_token_mestre() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let aprovado = json!({ "network": true, "scopes": ["tasks:read"], "command": ["bin/plugin"] });
        for (method, uri, body) in [
            (Method::GET, "/api/plugins", None),
            (Method::POST, "/api/plugins/fluxo/enable", Some(aprovado.clone())),
            (Method::POST, "/api/plugins/fluxo/disable", None),
            (Method::GET, "/api/plugins/fluxo/config", None),
            (Method::PUT, "/api/plugins/fluxo/config", Some(json!({}))),
            (Method::GET, "/api/plugins/fluxo/logs", None),
        ] {
            for token in [None, Some("errado")] {
                let (status, _) = call(&app, method.clone(), uri, body.clone(), token).await;
                assert_eq!(status, 401, "{method} {uri} com {token:?}");
            }
        }
        // Nada mudou sem credencial.
        let (_, list) = call(&app, Method::GET, "/api/plugins", None, Some(TEST_TOKEN)).await;
        assert_eq!(list[0]["status"], "disabled");
    }

    #[tokio::test]
    async fn ligar_configurar_e_desligar_pela_api() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let t = Some(TEST_TOKEN);

        let (status, list) = call(&app, Method::GET, "/api/plugins", None, t).await;
        assert_eq!(status, 200);
        assert_eq!(list[0]["id"], "fluxo");
        assert_eq!(list[0]["status"], "disabled");
        assert_eq!(list[0]["runtime"], "not_started");
        assert_eq!(list[0]["manifest"]["permissions"], json!({ "network": true, "scopes": ["tasks:read"], "max_autonomy": null }));

        // Permissões que não batem: 409, e continua desligado.
        let errado = json!({ "network": false, "scopes": ["tasks:read"], "command": ["bin/plugin"] });
        let (status, body) = call(&app, Method::POST, "/api/plugins/fluxo/enable", Some(errado), t).await;
        assert_eq!((status, body["code"].as_str()), (409, Some("approval_mismatch")));

        let certo = json!({ "network": true, "scopes": ["tasks:read"], "command": ["bin/plugin"] });
        let (status, info) = call(&app, Method::POST, "/api/plugins/fluxo/enable", Some(certo), t).await;
        assert_eq!((status, info["status"].as_str()), (200, Some("enabled")));
        assert!(tmp.path().join("plugins/fluxo/data").is_dir());

        let (status, config) = call(&app, Method::GET, "/api/plugins/fluxo/config", None, t).await;
        assert_eq!(status, 200);
        assert_eq!(config["values"], json!({ "dry": false }));
        assert_eq!(config["schema"]["fields"][0]["type"], "boolean");
        let (status, _) = call(&app, Method::PUT, "/api/plugins/fluxo/config", Some(json!({ "dry": "sim" })), t).await;
        assert_eq!(status, 400);
        let (status, config) = call(&app, Method::PUT, "/api/plugins/fluxo/config", Some(json!({ "dry": true })), t).await;
        assert_eq!((status, &config["values"]), (200, &json!({ "dry": true })));

        assert_eq!(call(&app, Method::GET, "/api/plugins/fluxo/logs", None, t).await, (200, json!([])));
        let (status, info) = call(&app, Method::POST, "/api/plugins/fluxo/disable", None, t).await;
        assert_eq!((status, info["status"].as_str()), (200, Some("disabled")));

        let (status, _) = call(&app, Method::GET, "/api/plugins/nada/logs", None, t).await;
        assert_eq!(status, 404);
    }
}
