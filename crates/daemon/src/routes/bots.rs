//! Cadastro, execuções e eventos dos bots (ADR 0034). Rotas só do token mestre.
//! - GET /api/bots/summary lista as execuções em andamento, a última e o próximo
//!   agendamento; `GET /api/bots` continua devolvendo só os bots.
//! - Vínculos (`/api/links*`) são cadastro próprio; apagar um em uso responde `409` com `code: "link_in_use"` e
//!   os nomes dos bots (`ManagerError::LinkInUse`).
//! - `POST /api/bots/{id}/run` abre a execução (`Manager::bot_run`) e devolve a tarefa com `201`; com `parent_id`
//!   (o `@bot` da conversa), ela nasce como subtarefa dessa tarefa e o resultado volta para ela.
use av_core::bots::{BotInput, BotLinkInput, BotRunInput};
use av_core::ManagerError;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use super::{ApiResult, blocking};
use crate::AppState;

/// Linhas do histórico quando o pedido não diz quantas.
const DEFAULT_EVENTS: usize = 100;
/// Execuções quando o pedido não diz quantas.
const DEFAULT_RUNS: usize = 50;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/bots", get(list).post(create))
        .route("/api/bots/summary", get(summary))
        .route("/api/bots/{id}", get(detail).put(update).delete(remove))
        .route("/api/bots/{id}/run", post(run))
        .route("/api/bots/{id}/runs", get(runs))
        .route("/api/links", get(links).post(create_link))
        .route("/api/links/{id}", get(link).put(update_link).delete(remove_link))
        .route("/api/bots/{id}/events", get(events))
}

// ---------------------------------------------------------------------- bots

async fn list(State(s): State<AppState>) -> ApiResult<Json<Vec<av_core::bots::Bot>>> {
    Ok(Json(blocking(&s.manager, |m| m.bots()).await?))
}

async fn create(State(s): State<AppState>, Json(input): Json<BotInput>) -> ApiResult {
    let bot = blocking(&s.manager, move |m| m.save_bot(None, input)).await?;
    Ok((StatusCode::CREATED, Json(bot)).into_response())
}

async fn detail(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<av_core::bots::Bot>> {
    Ok(Json(blocking(&s.manager, move |m| m.bot(id)).await?))
}

async fn update(State(s): State<AppState>, Path(id): Path<Uuid>, Json(input): Json<BotInput>) -> ApiResult<Json<av_core::bots::Bot>> {
    Ok(Json(blocking(&s.manager, move |m| m.save_bot(Some(id), input)).await?))
}

async fn remove(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    blocking(&s.manager, move |m| m.delete_bot(id)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn summary(State(s): State<AppState>) -> ApiResult<Json<Vec<av_core::bots::BotSummary>>> {
    Ok(Json(blocking(&s.manager, |m| m.bot_summaries()).await?))
}

/// Abre uma execução do bot com o pedido. `201` com a tarefa.
async fn run(State(s): State<AppState>, caller: crate::scopes::Caller, Path(id): Path<Uuid>, Json(mut input): Json<BotRunInput>) -> ApiResult {
    if let Some(client_ref) = &input.client_ref {
        av_core::client_ref_from_api(client_ref).map_err(ManagerError::Invalid)?;
    }
    input.parts = caller.accept_parts(input.parts)?;
    input.origin = caller.origin();
    let task = blocking(&s.manager, move |m| m.bot_run(id, input)).await?;
    Ok((StatusCode::CREATED, Json(task)).into_response())
}

#[derive(Deserialize)]
struct RunsQuery {
    #[serde(default)]
    limit: Option<usize>,
}

async fn runs(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<RunsQuery>) -> ApiResult<Json<Vec<av_core::Task>>> {
    let limit = q.limit.unwrap_or(DEFAULT_RUNS);
    Ok(Json(blocking(&s.manager, move |m| m.bot_runs(id, limit)).await?))
}

// ------------------------------------------------------------------ vínculos

async fn links(State(s): State<AppState>) -> ApiResult<Json<Vec<av_core::bots::LinkSummary>>> {
    Ok(Json(blocking(&s.manager, |m| m.links()).await?))
}

async fn create_link(State(s): State<AppState>, Json(input): Json<BotLinkInput>) -> ApiResult {
    let link = blocking(&s.manager, move |m| m.save_link(None, input)).await?;
    Ok((StatusCode::CREATED, Json(link)).into_response())
}

async fn link(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<av_core::bots::BotLink>> {
    Ok(Json(blocking(&s.manager, move |m| m.link(id)).await?))
}

async fn update_link(State(s): State<AppState>, Path(id): Path<Uuid>, Json(input): Json<BotLinkInput>) -> ApiResult<Json<av_core::bots::BotLink>> {
    Ok(Json(blocking(&s.manager, move |m| m.save_link(Some(id), input)).await?))
}

/// Apaga o vínculo; em uso por algum bot, `409` `link_in_use`.
async fn remove_link(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    blocking(&s.manager, move |m| m.delete_link(id)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Deserialize)]
struct EventsQuery {
    #[serde(default)]
    limit: Option<usize>,
}

async fn events(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<EventsQuery>) -> ApiResult<Json<Vec<av_core::bots::BotEvent>>> {
    let limit = q.limit.unwrap_or(DEFAULT_EVENTS);
    Ok(Json(blocking(&s.manager, move |m| m.bot_events(id, limit)).await?))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use av_core::{Manager, Store};
    use axum::Router;
    use axum::http::{Method, Request, header};
    use serde_json::{Value, json};
    use tower::ServiceExt;
    use uuid::Uuid;

    use crate::{Config, TEST_TOKEN, router};

    async fn call_with(app: &Router, method: Method, uri: &str, body: Option<Value>, token: Option<&str>) -> (u16, Value) {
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

    async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (u16, Value) {
        call_with(app, method, uri, body, Some(TEST_TOKEN)).await
    }

    /// Uma pasta de projeto; com `remote`, um repositório git com esse `origin`.
    fn folder(root: &Path, name: &str, remote: Option<&str>) -> PathBuf {
        let path = root.join(name);
        std::fs::create_dir(&path).unwrap();
        if let Some(remote) = remote {
            for args in [&["init", "--quiet"][..], &["remote", "add", "origin", remote]] {
                let output = std::process::Command::new("git").args(args).current_dir(&path).output().unwrap();
                assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            }
        }
        av_core::paths::canonicalize(&path).unwrap()
    }

    /// Origem `acme/api` (remote do GitHub), destino `docs` e o app, com um Claude Code falso.
    fn setup(root: &Path) -> (Router, Manager, Uuid, Uuid) {
        let claude = av_fake_cli::sh(&root.join("claude"), r#"echo '{"type":"result","subtype":"success","result":"ok"}'"#);
        let binaries = std::collections::HashMap::from([(av_core::AgentKind::ClaudeCode, claude)]);
        let manager = Manager::with_binaries(Store::in_memory().unwrap(), binaries).unwrap();
        let api = folder(root, "api", Some("https://github.com/acme/api.git"));
        let docs = folder(root, "docs", None);
        let source = manager.add_project(api.to_str().unwrap(), Some("api".into())).unwrap().id;
        let target = manager.add_project(docs.to_str().unwrap(), Some("docs".into())).unwrap().id;
        (router(manager.clone(), &Config::for_tests()), manager, source, target)
    }

    /// Cria o vínculo `source -> target` pela rota e devolve o id.
    async fn new_link(app: &Router, source: Uuid, target: Uuid) -> String {
        let body = json!({ "from_project": source, "to_project": target, "role": "portal" });
        let (status, link) = call(app, Method::POST, "/api/links", Some(body)).await;
        assert_eq!(status, 201, "{link}");
        link["id"].as_str().unwrap().to_owned()
    }

    async fn bot_body(app: &Router, name: &str, source: Uuid, target: Uuid) -> Value {
        json!({ "name": name, "link_ids": [new_link(app, source, target).await] })
    }

    #[tokio::test]
    async fn bot_cria_le_edita_e_apaga_so_com_o_token_mestre() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _, source, target) = setup(dir.path());

        let (status, _) = call_with(&app, Method::GET, "/api/bots", None, None).await;
        assert_eq!(status, 401, "sem token");
        let (_, system) = call(&app, Method::GET, "/api/system", None).await;
        assert_eq!(system["bot_pr_watch_secs"], 0, "os testes não sobem a vigia");

        let (status, bot) = call(&app, Method::POST, "/api/bots", Some(bot_body(&app, "Docs", source, target).await)).await;
        assert_eq!(status, 201, "{bot}");
        let id = bot["id"].as_str().unwrap().to_owned();
        assert!(bot["links"][0].get("publish").is_none());

        let (status, repetido) = call(&app, Method::POST, "/api/bots", Some(bot_body(&app, "docs", source, target).await)).await;
        assert_eq!((status, repetido["code"].as_str()), (409, Some("conflict")), "nome repetido sem diferenciar maiúsculas");

        let (status, bots) = call(&app, Method::GET, "/api/bots", None).await;
        assert_eq!((status, bots.as_array().map(Vec::len)), (200, Some(1)));

        let body = json!({ "name": "Docs", "paused": true, "link_ids": [bot["links"][0]["id"].clone()] });
        let (status, editado) = call(&app, Method::PUT, &format!("/api/bots/{id}"), Some(body)).await;
        assert_eq!((status, editado["paused"].as_bool()), (200, Some(true)), "{editado}");
        let (status, lido) = call(&app, Method::GET, &format!("/api/bots/{id}"), None).await;
        assert_eq!((status, lido["paused"].as_bool()), (200, Some(true)));

        let (status, _) = call(&app, Method::DELETE, &format!("/api/bots/{id}"), None).await;
        assert_eq!(status, 204);
        let (status, body) = call(&app, Method::GET, &format!("/api/bots/{id}"), None).await;
        assert_eq!((status, body["code"].as_str()), (404, Some("bot_not_found")));
    }

    #[tokio::test]
    async fn vinculo_em_uso_responde_link_in_use_e_lista_quem_usa() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _, source, target) = setup(dir.path());
        let (status, _) = call_with(&app, Method::GET, "/api/links", None, None).await;
        assert_eq!(status, 401, "sem token");
        let link = new_link(&app, source, target).await;
        let (status, bot) = call(&app, Method::POST, "/api/bots", Some(json!({ "name": "Docs", "link_ids": [link] }))).await;
        assert_eq!(status, 201, "{bot}");

        let (status, links) = call(&app, Method::GET, "/api/links", None).await;
        assert_eq!((status, links[0]["bots"][0]["name"].as_str()), (200, Some("Docs")), "{links}");
        let uri = format!("/api/links/{link}");
        let (status, body) = call(&app, Method::PUT, &uri, Some(json!({ "name": "Portal", "from_project": source, "to_project": target }))).await;
        assert_eq!((status, body["name"].as_str()), (200, Some("Portal")), "{body}");
        let (_, lido) = call(&app, Method::GET, &format!("/api/bots/{}", bot["id"].as_str().unwrap()), None).await;
        assert_eq!(lido["links"][0]["name"], "Portal", "editar o vínculo vale para o bot");

        let (status, body) = call(&app, Method::DELETE, &uri, None).await;
        assert_eq!((status, body["code"].as_str()), (409, Some("link_in_use")), "{body}");
        assert!(body["error"].as_str().unwrap().contains("Docs"), "{body}");
        let (status, _) = call(&app, Method::DELETE, &format!("/api/bots/{}", bot["id"].as_str().unwrap()), None).await;
        assert_eq!(status, 204);
        let (status, _) = call(&app, Method::DELETE, &uri, None).await;
        assert_eq!(status, 204);
        let (status, body) = call(&app, Method::GET, &uri, None).await;
        assert_eq!((status, body["code"].as_str()), (404, Some("bot_not_found")));
    }

    #[tokio::test]
    async fn pedir_ao_bot_abre_a_tarefa_e_aparece_nas_execucoes_e_no_resumo() {
        let dir = tempfile::tempdir().unwrap();
        let (app, manager, source, target) = setup(dir.path());
        let mut body = bot_body(&app, "Docs", source, target).await;
        body["instructions"] = json!("Confira a documentação.");
        body["paused"] = json!(true);
        let (_, bot) = call(&app, Method::POST, "/api/bots", Some(body)).await;
        let id = bot["id"].as_str().unwrap().to_owned();

        // Pausado: a agenda é recusada; o pedido do usuário vale.
        let uri = format!("/api/bots/{id}/run");
        let (status, body) = call(&app, Method::POST, &uri, Some(json!({ "source": "schedule" }))).await;
        assert_eq!((status, body["code"].as_str()), (400, Some("invalid")), "{body}");
        let (status, task) = call(&app, Method::POST, &uri, Some(json!({ "prompt": "Revise o README", "origin": "system",
            "parts": [{ "type": "reference", "kind": "git", "label": "", "text": "Git (local)" }] }))).await;
        assert_eq!(status, 201, "{task}");
        assert_eq!(task["title"], "Docs: Revise o README");
        // A origem sai de quem pede, nunca do corpo.
        assert_eq!((&task["parts"][0]["text"], &task["origin"]), (&json!("Git (local)"), &json!("user")));
        assert_eq!(task["meta"]["bot.source"], "manual");

        let (status, runs) = call(&app, Method::GET, &format!("/api/bots/{id}/runs?limit=5"), None).await;
        assert_eq!((status, runs[0]["id"].clone()), (200, task["id"].clone()), "{runs}");
        let (status, summary) = call(&app, Method::GET, "/api/bots/summary", None).await;
        assert_eq!((status, summary[0]["bot"]["id"].as_str()), (200, Some(id.as_str())), "{summary}");
        assert_eq!(summary[0]["last_run"], task["created_at"]);
        let (status, _) = call(&app, Method::GET, &format!("/api/bots/{}/runs", Uuid::new_v4()), None).await;
        assert_eq!(status, 404);

        let settled = |id: Uuid| {
            let manager = manager.clone();
            async move {
                let mut rx = manager.subscribe();
                tokio::time::timeout(std::time::Duration::from_secs(10), async {
                    while !manager.get_task(id).unwrap().status.is_settled() {
                        let _ = rx.recv().await;
                    }
                })
                .await
                .unwrap();
            }
        };
        let task_id: Uuid = task["id"].as_str().unwrap().parse().unwrap();
        settled(task_id).await;

        // Com a tarefa de origem (o `@bot` da conversa): a execução nasce como subtarefa dela e volta para ela.
        let (status, body) = call(&app, Method::POST, &uri, Some(json!({ "prompt": "Outra", "parent_id": Uuid::new_v4() }))).await;
        assert_eq!(status, 404, "{body}");
        let (status, child) = call(&app, Method::POST, &uri, Some(json!({ "prompt": "De novo", "parent_id": task_id }))).await;
        assert_eq!((status, child["parent_id"].as_str()), (201, task["id"].as_str()), "{child}");
        let child_id: Uuid = child["id"].as_str().unwrap().parse().unwrap();
        settled(child_id).await;
        // A entrega é da origem (a CLI falsa daqui não guarda sessão, então ela fica retida em vez de abrir turno).
        let deliveries = manager.deliveries(task_id).unwrap();
        assert_eq!(deliveries.iter().map(|d| d.child).collect::<Vec<_>>(), [child_id]);
    }

    #[tokio::test]
    async fn client_ref_com_prefixo_do_daemon_e_recusado_vindo_da_api() {
        let dir = tempfile::tempdir().unwrap();
        let (app, manager, source, target) = setup(dir.path());
        let cwd = manager.project(source).unwrap().path;
        for client_ref in ["bot:1", "BOT:x", "schedule:abc:1", "workflow-run:abc:1"] {
            let body = json!({ "agent": "claude_code", "prompt": "x", "cwd": cwd, "client_ref": client_ref });
            let (status, body) = call(&app, Method::POST, "/api/tasks", Some(body)).await;
            assert_eq!((status, body["code"].as_str()), (400, Some("invalid")), "{client_ref}: {body}");
        }
        let mut bot = bot_body(&app, "Docs", source, target).await;
        bot["instructions"] = json!("Revise.");
        let (_, bot) = call(&app, Method::POST, "/api/bots", Some(bot)).await;
        let uri = format!("/api/bots/{}/run", bot["id"].as_str().unwrap());
        let (status, body) = call(&app, Method::POST, &uri, Some(json!({ "client_ref": "bot:alheio" }))).await;
        assert_eq!((status, body["code"].as_str()), (400, Some("invalid")), "{body}");
        assert!(manager.list_tasks(10, None, &av_core::TaskFilter::default()).unwrap().is_empty());
    }
}
