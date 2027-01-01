//! Plugins (seção Plugins das Configurações): lista com o estado de execução, ligar com aprovação das
//! permissões, desligar, reiniciar, configuração e logs. Ligar, desligar e configurar já pedem ao hospedeiro
//! (`crate::plugins::host`) para reconciliar: o plugin sobe, para ou recebe `config_changed` logo em
//! seguida. Rotas só do token mestre, fora da tabela de escopos.

use std::sync::Arc;

use av_core::plugin_usage::PluginUsageReport;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Map, Value, json};

use super::{ApiError, ApiResult, manager_error, off_runtime};
use crate::AppState;
use crate::plugins::host::SecretError;
use crate::plugins::registry::EnableRequest;
use crate::plugins::{PluginError, PluginInfo};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/plugins/{id}/projects/{project}/items", post(write_item))
        .route("/api/plugins/{id}/actions/{action}", post(action))
        .route("/api/plugins/{id}/diagnostics", get(diagnostics))
        .route("/api/plugins/{id}/extensions", get(extensions).put(set_extensions))
        .route("/api/plugins", get(list))
        .route("/api/plugins/{id}/enable", post(enable))
        .route("/api/plugins/{id}/disable", post(disable))
        .route("/api/plugins/{id}/restart", post(restart))
        .route("/api/plugins/{id}/config", get(config).put(save_config))
        .route("/api/plugins/{id}/logs", get(logs))
        .route("/api/plugins/{id}/source", get(source))
        .route("/api/plugins/{id}/secrets", axum::routing::delete(forget_secrets))
        .route("/api/plugins/{id}/secrets/{name}", axum::routing::put(set_secret).delete(delete_secret))
        .route("/api/plugin-usage", get(usage).put(set_usage))
        .route("/api/diagnostics", get(diagnostics_export))
}

/// O estado e as contagens dos plugins ligados ([`crate::plugins::telemetry`]).
async fn usage(State(s): State<AppState>) -> ApiResult<Json<PluginUsageReport>> {
    s.plugin_hosts.usage_report().await.map(Json).map_err(|e| super::error(StatusCode::INTERNAL_SERVER_ERROR, &e).into())
}

/// O uso de plugins e ferramentas sem nomes do usuário, para mandar junto de um relato de problema.
async fn diagnostics_export(State(s): State<AppState>) -> ApiResult<Json<av_core::diagnostics::Diagnostics>> {
    s.plugin_hosts.diagnostics_export().await.map(Json).map_err(|e| super::error(StatusCode::INTERNAL_SERVER_ERROR, &e).into())
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct UsageSettings {
    keep_days: u32,
}

/// Por quantos dias guardar as contagens. `0` desliga a medição e apaga o que há.
async fn set_usage(State(s): State<AppState>, Json(body): Json<UsageSettings>) -> ApiResult<Json<PluginUsageReport>> {
    let telemetry = s.plugin_hosts.telemetry.clone();
    off_runtime(move || telemetry.set_days(body.keep_days)).await??;
    s.manager.notify_plugins_changed();
    usage(State(s)).await
}

use crate::plugins::extensions::Extensions;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteItem {
    id: Option<String>,
    title: String,
    body: Option<String>,
}

async fn write_item(State(s): State<AppState>, Path((id, project)): Path<(String, uuid::Uuid)>, Json(input): Json<WriteItem>) -> ApiResult<Json<av_core::integrations::WorkItem>> {
    use av_core::integrations::{ProviderId, untrusted};
    if input.title.trim().is_empty() || input.title.len() > 512 || input.body.as_ref().is_some_and(|s| s.len() > 65536)
        || input.id.as_ref().is_some_and(|v| v.trim().is_empty() || v.len()>256 || v.chars().any(char::is_control)) {
        return Err(super::error(StatusCode::BAD_REQUEST, "campos do item inválidos").into());
    }
    let provider = ProviderId::new(id.clone()).map_err(PluginError::Invalid)?;
    let project = blocking(&s, move |_, m| Ok(m.project(project)?)).await?;
    let method = if input.id.is_some() { "work_items/update" } else { "work_items/create" };
    let params = json!({"project":{"id":project.id,"path":project.path,"name":project.name},
        "id":input.id,"title":input.title,"body":input.body});
    let value = s.plugin_hosts.provider_request(&id, method, params, crate::plugins::providers::TIMEOUT)
        .await.map_err(|e| match e.code {
            // Recusado antes de chegar ao plugin (desligado, sem a contribuição, projeto fora da política).
            crate::plugins::rpc::REFUSED => super::error(StatusCode::CONFLICT, &e.message),
            _ => super::error(StatusCode::BAD_GATEWAY, "falha na gravação do item"),
        })?;
    let item = untrusted::item(&provider, &value["item"]).map_err(|why|super::error(StatusCode::BAD_GATEWAY,&why))?;
    if input.id.is_some_and(|id| id != item.id) {
        return Err(super::error(StatusCode::BAD_GATEWAY, "item devolvido com outro identificador").into());
    }
    Ok(Json(item))
}

use crate::plugins::panels::ActionInput;

async fn action(State(s): State<AppState>, Path((id, action)): Path<(String, String)>, Json(input): Json<ActionInput>) -> ApiResult<Json<Value>> {
    if input.interaction.as_ref().is_some_and(|i|!i.valid()) {
        return Err(super::error(StatusCode::BAD_REQUEST,"interação inválida").into());
    }
    let value = s.plugin_hosts.action(&id, &action, input).await
        .map_err(|(status, e)| super::error(status, &e))?;
    Ok(Json(crate::plugins::extensions::panel(&value)))
}

async fn diagnostics(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let known = id.clone();
    blocking(&s, move |registry, _| registry.exists(&known)).await?;
    s.plugin_hosts.diagnostics(id).await.map(Json).map_err(|e|super::error(StatusCode::BAD_REQUEST,&e).into())
}

async fn extensions(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Extensions>> {
    Ok(Json(blocking(&s, move |r, m| r.extensions(m, &id, None)).await?))
}

async fn set_extensions(State(s): State<AppState>, Path(id): Path<String>, Json(policy): Json<Extensions>) -> ApiResult<Json<Extensions>> {
    let saved = blocking(&s, move |r, m| r.extensions(m, &id, Some(policy))).await?;
    s.plugin_hosts.sync().await;
    Ok(Json(saved))
}

/// Roda no pool de bloqueio: a varredura lê o disco e o estado vem do SQLite.
async fn blocking<T: Send + 'static>(
    s: &AppState,
    f: impl FnOnce(&crate::plugins::Registry, &av_core::Manager) -> Result<T, PluginError> + Send + 'static,
) -> ApiResult<T> {
    let (registry, manager) = (Arc::clone(&s.plugins), s.manager.clone());
    Ok(off_runtime(move || f(&registry, &manager)).await??)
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
) -> ApiResult<Json<PluginInfo>> {
    let info = blocking(s, f).await?;
    s.plugin_hosts.sync().await;
    Ok(Json(with_runtime(s, info)))
}

impl From<PluginError> for ApiError {
    fn from(e: PluginError) -> Self {
        plugin_error(e).into()
    }
}

fn plugin_error(e: PluginError) -> Response {
    let status = match &e {
        PluginError::NotFound(_) => StatusCode::NOT_FOUND,
        PluginError::Invalid(_) | PluginError::Embedded(_) => StatusCode::BAD_REQUEST,
        PluginError::ManifestInvalid(_)
        | PluginError::ApprovalMismatch
        | PluginError::NotEnabled(_)
        | PluginError::NotFromStore(_)
        | PluginError::Revoked(_) => StatusCode::CONFLICT,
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

async fn list(State(s): State<AppState>) -> ApiResult<Json<Vec<PluginInfo>>> {
    let list = blocking(&s, |registry, manager| registry.list(manager)).await?;
    Ok(Json(list.into_iter().map(|info| with_runtime(&s, info)).collect()))
}

async fn enable(State(s): State<AppState>, Path(id): Path<String>, Json(body): Json<EnableRequest>) -> ApiResult<Json<PluginInfo>> {
    if let Some(why) = s.packages.revoked_plugin(&id).await {
        return Err(PluginError::Revoked(why).into());
    }
    let plugin = id.clone();
    let info = change(&s, move |registry, manager| registry.enable(manager, &id, body)).await?;
    // A versão aprovada pode pedir menos segredos do que a anterior.
    if let Err(e) = s.plugin_hosts.forget_leftover_secrets(&plugin).await {
        tracing::warn!("plugins: segredos que {plugin} não usa mais ficaram no chaveiro: {e}");
    }
    Ok(info)
}

async fn disable(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<PluginInfo>> {
    change(&s, move |registry, manager| registry.disable(manager, &id)).await
}

/// Reinicia o processo de um plugin ligado e aprovado (também tira do `crashed`). Responde depois de o
/// processo antigo encerrar.
async fn restart(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<PluginInfo>> {
    let check = id.clone();
    let info = blocking(&s, move |registry, manager| {
        if registry.approved_plugin(manager, &check)?.is_none() {
            return Err(PluginError::NotEnabled(crate::plugins::manifest::clip(&check, 64)));
        }
        registry.get(manager, &check)
    })
    .await?;
    s.plugin_hosts.restart(&id).await;
    Ok(Json(with_runtime(&s, info)))
}

async fn config(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult {
    Ok(Json(blocking(&s, move |registry, manager| registry.config(manager, &id)).await?).into_response())
}

async fn save_config(State(s): State<AppState>, Path(id): Path<String>, Json(values): Json<Map<String, Value>>) -> ApiResult {
    crate::plugins::providers::check_config(&s.plugin_hosts, &id, &values).await?;
    let config = blocking(&s, move |registry, manager| registry.set_config(manager, &id, values)).await?;
    // O plugin rodando recebe `config_changed`.
    s.plugin_hosts.sync().await;
    Ok(Json(config).into_response())
}

impl From<SecretError> for ApiError {
    fn from(e: SecretError) -> Self {
        match e {
            SecretError::Plugin(e) => e.into(),
            SecretError::Vault(e) => super::vault::vault_error(e),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SecretInput {
    value: String,
}

/// O valor de um segredo que o plugin declarou. Nenhuma resposta o traz, nem a de um corpo malformado.
async fn set_secret(State(s): State<AppState>, Path((id, name)): Path<(String, String)>, body: axum::body::Bytes) -> ApiResult<Json<PluginInfo>> {
    let bad = |why: &str| ApiError::from(super::error(StatusCode::BAD_REQUEST, why));
    let input: SecretInput = serde_json::from_slice(&body).map_err(|_| bad("corpo inválido: envie {value}"))?;
    let value = input.value.trim();
    // Ele vai numa variável de ambiente e num cabeçalho HTTP.
    if value.is_empty() || value.chars().count() > super::vault::MAX_VALUE_CHARS || value.chars().any(char::is_control) {
        return Err(bad("o valor precisa ser uma linha só, sem caracteres de controle"));
    }
    s.plugin_hosts.set_secret(&id, &name, Some(value.to_owned())).await?;
    plugin_info(&s, id).await
}

async fn delete_secret(State(s): State<AppState>, Path((id, name)): Path<(String, String)>) -> ApiResult<Json<PluginInfo>> {
    s.plugin_hosts.set_secret(&id, &name, None).await?;
    plugin_info(&s, id).await
}

/// Apaga o que o plugin não declara mais. O `av plugin rm` chama depois de apagar a pasta, e aí vão todos.
async fn forget_secrets(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    s.plugin_hosts.forget_leftover_secrets(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn plugin_info(s: &AppState, id: String) -> ApiResult<Json<PluginInfo>> {
    let info = blocking(s, move |registry, manager| registry.get(manager, &id)).await?;
    Ok(Json(with_runtime(s, info)))
}

/// Os arquivos do plugin, para o usuário ler antes de ligar.
async fn source(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult {
    Ok(Json(blocking(&s, move |registry, _| registry.source(&id)).await?).into_response())
}

/// As últimas linhas do log do plugin (memória do hospedeiro; vazio se ele nunca rodou).
async fn logs(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult {
    let check = id.clone();
    blocking(&s, move |registry, _| registry.exists(&check)).await?;
    Ok(Json(s.plugin_hosts.logs(&id)).into_response())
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

    fn fluxo(list: &Value) -> &Value {
        list.as_array().unwrap().iter().find(|p| p["id"] == "fluxo").unwrap()
    }

    #[tokio::test]
    async fn rotas_de_plugins_exigem_o_token_mestre() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let aprovado = json!({ "network": true, "scopes": ["tasks:read"], "command": ["bin/plugin"], "actions": ["resumo"] });
        let scopes: Vec<_> = crate::scopes::ALL.iter().map(|(name, _)| *name).collect();
        let (status, token) = call(
            &app, Method::POST, "/api/tokens", Some(json!({"name": "teste", "scopes": scopes})), Some(TEST_TOKEN),
        ).await;
        assert_eq!(status, 201);
        let scoped = token["token"].as_str().unwrap();
        for (method, uri, body) in [
            (Method::GET, "/api/plugins", None),
            (Method::GET, "/api/plugins/fluxo/extensions", None),
            (Method::GET, "/api/plugins/fluxo/diagnostics", None),
            (Method::PUT, "/api/plugins/fluxo/extensions", Some(json!({}))),
            (Method::POST, "/api/plugins/fluxo/actions/revisar", Some(json!({}))),
            (Method::POST, "/api/plugins/fluxo/projects/p/items", Some(json!({}))),
            (Method::POST, "/api/plugins/fluxo/enable", Some(aprovado.clone())),
            (Method::POST, "/api/plugins/fluxo/disable", None),
            (Method::POST, "/api/plugins/fluxo/restart", None),
            (Method::GET, "/api/plugins/fluxo/config", None),
            (Method::PUT, "/api/plugins/fluxo/config", Some(json!({}))),
            (Method::GET, "/api/plugins/fluxo/logs", None),
        ] {
            for (token, expected) in [(None, 401), (Some("errado"), 401), (Some(scoped), 403)] {
                let (status, _) = call(&app, method.clone(), uri, body.clone(), token).await;
                assert_eq!(status, expected, "{method} {uri}");
            }
        }
        // Nada mudou sem credencial.
        let (_, list) = call(&app, Method::GET, "/api/plugins", None, Some(TEST_TOKEN)).await;
        assert_eq!(fluxo(&list)["status"], "disabled");
    }

    #[tokio::test]
    async fn concessoes_exigem_aprovacao_e_nao_sobrevivem_ao_desligamento() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let t = Some(TEST_TOKEN);
        let uri = "/api/plugins/fluxo/extensions";
        let approval = json!({"network":true,"scopes":["tasks:read"],"command":["bin/plugin"]});
        let policy = json!({"credentials":{"api":{"from":"env","var":"API_TOKEN"}},
            "actions":[{"id":"resumo","label":"Resumo","location":"screen"}],
            "interval_secs":90,"limits":{"cpu_secs":20},"hooks":["before_merge"]});
        assert_eq!(call(&app, Method::PUT, uri, Some(policy.clone()), t).await.0, 409);
        for round in 0..2 {
            assert_eq!(call(&app, Method::POST, "/api/plugins/fluxo/enable", Some(approval.clone()), t).await.0, 200);
            let (_, empty) = call(&app, Method::GET, uri, None, t).await;
            assert_eq!(empty["credentials"], json!({}));
            assert_eq!(empty["actions"], json!([]));
            if round == 1 { break; }
            for invalid in [json!({"interval_secs":1}),json!({"limits":{"file_mib":0}}),json!({"actions":[policy["actions"][0],policy["actions"][0]]})] {
                assert_eq!(call(&app, Method::PUT, uri, Some(invalid), t).await.0, 400);
            }
            let (status, saved) = call(&app, Method::PUT, uri, Some(policy.clone()), t).await;
            assert_eq!(status, 200, "{saved}");
            let (_, read) = call(&app, Method::GET, uri, None, t).await;
            assert_eq!(read,saved);
            let (_, list) = call(&app, Method::GET, "/api/plugins", None, t).await;
            assert_eq!(fluxo(&list)["actions"],policy["actions"]);
            assert!(!list.to_string().contains("API_TOKEN"));
            assert_eq!(call(&app, Method::POST, "/api/plugins/fluxo/disable", None, t).await.0,200);
        }
    }

    #[tokio::test]
    async fn ligar_configurar_e_desligar_pela_api() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let t = Some(TEST_TOKEN);

        let (status, list) = call(&app, Method::GET, "/api/plugins", None, t).await;
        assert_eq!(status, 200);
        assert_eq!(fluxo(&list)["id"], "fluxo");
        assert_eq!(fluxo(&list)["status"], "disabled");
        assert_eq!(fluxo(&list)["runtime"], "not_started");
        assert_eq!(fluxo(&list)["manifest"]["permissions"], json!({ "network": true, "scopes": ["tasks:read"], "max_autonomy": null }));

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
        // Reiniciar vale para o ligado (o roteador dos testes não sobe plugin nenhum).
        let (status, info) = call(&app, Method::POST, "/api/plugins/fluxo/restart", None, t).await;
        assert_eq!((status, info["status"].as_str()), (200, Some("enabled")));
        let (status, info) = call(&app, Method::POST, "/api/plugins/fluxo/disable", None, t).await;
        assert_eq!((status, info["status"].as_str()), (200, Some("disabled")));
        let (status, body) = call(&app, Method::POST, "/api/plugins/fluxo/restart", None, t).await;
        assert_eq!((status, body["code"].as_str()), (409, Some("plugin_not_enabled")));
        assert_eq!(call(&app, Method::POST, "/api/plugins/nada/restart", None, t).await.0, 404);

        let (status, _) = call(&app, Method::GET, "/api/plugins/nada/logs", None, t).await;
        assert_eq!(status, 404);
    }
}
