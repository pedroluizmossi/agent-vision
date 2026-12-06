//! Rotas dos bots (ADR 0033 e 0034): bots, vínculos, execuções, pedidos, análises e lacunas. O job da análise e a
//! vigia (com os gatilhos de PR) ficam em [`crate::docbot`].
//!
//! - **Só o token mestre** (sem linha em `scopes.rs`): o bot lê os projetos vinculados, roda uma CLI de agent,
//!   abre tarefas de edição em outros projetos e publica PRs no GitHub com o login do usuário.
//! - `GET /api/bots/summary` é a lista da tela (`BotSummary`: execuções rodando, a última, pendências e o próximo
//!   agendamento); `GET /api/bots` continua devolvendo só os bots.
//! - Vínculos (`/api/links*`) são cadastro próprio; apagar um em uso responde `409` com `code: "link_in_use"` e
//!   os nomes dos bots (`ManagerError::LinkInUse`).
//! - `POST /api/bots/{id}/run` abre a execução (`Manager::bot_run`) e devolve a tarefa com `201`; com `parent_id`
//!   (o `@bot` da conversa), ela nasce como subtarefa dessa tarefa e o resultado volta para ela.
//! - Pedir a análise de um PR (`POST /api/bots/{id}/requests`) confere o endereço e lê o PR pelo `gh` antes de
//!   abrir o pedido: endereço inválido é `400` e falha do `gh` é `502`, sem pedido nem job.
//! - Publicar fora da política do vínculo (`state::publish_gate`) e sem `confirm` responde `409` com
//!   `code: "publish_warn"` e o motivo (`ManagerError::PublishWarn`), para o app pedir a confirmação.

use av_core::docbot::{BotInput, BotLinkInput, BotRunInput, Gap, pr};
use av_core::ManagerError;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{ApiResult, blocking, error};
use crate::AppState;
use crate::docbot::{analysis_running, analyze_if_needed, start_analysis};

/// Linhas do histórico quando o pedido não diz quantas.
const DEFAULT_EVENTS: usize = 100;
/// Execuções quando o pedido não diz quantas.
const DEFAULT_RUNS: usize = 50;

/// Corpo opcional: vazio vale o padrão; JSON inválido é `400`.
fn optional_body<T: serde::de::DeserializeOwned + Default>(body: &[u8]) -> Result<T, ManagerError> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(body).map_err(|e| ManagerError::Invalid(format!("corpo inválido: {e}")))
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/bots", get(list).post(create))
        .route("/api/bots/summary", get(summary))
        .route("/api/bots/{id}", get(detail).put(update).delete(remove))
        .route("/api/bots/{id}/run", post(run))
        .route("/api/bots/{id}/runs", get(runs))
        .route("/api/links", get(links).post(create_link))
        .route("/api/links/{id}", get(link).put(update_link).delete(remove_link))
        .route("/api/bots/{id}/requests", get(requests).post(open_request))
        .route("/api/bots/{id}/pending", get(pending))
        .route("/api/bots/{id}/events", get(events))
        .route("/api/bot-requests/{id}", get(request))
        .route("/api/bot-requests/{id}/analyze", post(analyze))
        .route("/api/bot-requests/{id}/refresh", post(refresh))
        .route("/api/bot-requests/{id}/released", post(released))
        .route("/api/bot-gaps/{id}/prepare", post(prepare))
        .route("/api/bot-gaps/{id}/ignore", post(ignore))
        .route("/api/bot-gaps/{id}/feedback", post(feedback))
        .route("/api/bot-gaps/{id}/publish", post(publish))
}

// ---------------------------------------------------------------------- bots

async fn list(State(s): State<AppState>) -> ApiResult<Json<Vec<av_core::docbot::Bot>>> {
    Ok(Json(blocking(&s.manager, |m| m.bots()).await?))
}

async fn create(State(s): State<AppState>, Json(input): Json<BotInput>) -> ApiResult {
    let bot = blocking(&s.manager, move |m| m.save_bot(None, input)).await?;
    Ok((StatusCode::CREATED, Json(bot)).into_response())
}

async fn detail(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<av_core::docbot::Bot>> {
    Ok(Json(blocking(&s.manager, move |m| m.bot(id)).await?))
}

async fn update(State(s): State<AppState>, Path(id): Path<Uuid>, Json(input): Json<BotInput>) -> ApiResult<Json<av_core::docbot::Bot>> {
    Ok(Json(blocking(&s.manager, move |m| m.save_bot(Some(id), input)).await?))
}

async fn remove(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    blocking(&s.manager, move |m| m.delete_bot(id)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn summary(State(s): State<AppState>) -> ApiResult<Json<Vec<av_core::docbot::BotSummary>>> {
    Ok(Json(blocking(&s.manager, |m| m.bot_summaries()).await?))
}

/// Abre uma execução do bot com o pedido. `201` com a tarefa.
async fn run(State(s): State<AppState>, Path(id): Path<Uuid>, Json(input): Json<BotRunInput>) -> ApiResult {
    if let Some(client_ref) = &input.client_ref {
        av_core::client_ref_from_api(client_ref).map_err(ManagerError::Invalid)?;
    }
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

async fn links(State(s): State<AppState>) -> ApiResult<Json<Vec<av_core::docbot::LinkSummary>>> {
    Ok(Json(blocking(&s.manager, |m| m.links()).await?))
}

async fn create_link(State(s): State<AppState>, Json(input): Json<BotLinkInput>) -> ApiResult {
    let link = blocking(&s.manager, move |m| m.save_link(None, input)).await?;
    Ok((StatusCode::CREATED, Json(link)).into_response())
}

async fn link(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<av_core::docbot::BotLink>> {
    Ok(Json(blocking(&s.manager, move |m| m.link(id)).await?))
}

async fn update_link(State(s): State<AppState>, Path(id): Path<Uuid>, Json(input): Json<BotLinkInput>) -> ApiResult<Json<av_core::docbot::BotLink>> {
    Ok(Json(blocking(&s.manager, move |m| m.save_link(Some(id), input)).await?))
}

/// Apaga o vínculo; em uso por algum bot, `409` `link_in_use`.
async fn remove_link(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    blocking(&s.manager, move |m| m.delete_link(id)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ------------------------------------------------------------------- pedidos

async fn requests(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<Vec<av_core::docbot::DocRequest>>> {
    Ok(Json(blocking(&s.manager, move |m| m.docbot_requests(id)).await?))
}

#[derive(Deserialize)]
struct OpenBody {
    url: String,
    #[serde(default)]
    force: bool,
}

/// Abre (ou reencontra) o pedido do PR e inicia a análise. `202` com `{request, job}`.
async fn open_request(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<OpenBody>) -> ApiResult {
    let pull = pr::parse_url(&body.url).map_err(ManagerError::Invalid)?;
    // O que dá para conferir sem rede vem antes do `gh`: o bot e o projeto de origem.
    let checked = pull.clone();
    blocking(&s.manager, move |m| {
        m.bot(id)?;
        m.docbot_source_project(&checked)
    })
    .await?;
    let info = pr::fetch(&pr::gh_program(), &pull).await.map_err(|e| {
        error(StatusCode::BAD_GATEWAY, &format!("não deu para ler o PR {} pelo gh: {e:#}", pull.label()))
    })?;
    let request = blocking(&s.manager, move |m| m.docbot_open_request(id, pull, &info.title)).await?;
    let job = start_analysis(&s.manager, &request, body.force);
    Ok((StatusCode::ACCEPTED, Json(json!({ "request": request, "job": job }))).into_response())
}

async fn pending(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<Vec<av_core::docbot::BotPending>>> {
    Ok(Json(blocking(&s.manager, move |m| m.docbot_pending(id)).await?))
}

#[derive(Deserialize)]
struct EventsQuery {
    #[serde(default)]
    request: Option<Uuid>,
    #[serde(default)]
    limit: Option<usize>,
}

async fn events(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<EventsQuery>) -> ApiResult<Json<Vec<av_core::docbot::BotEvent>>> {
    let limit = q.limit.unwrap_or(DEFAULT_EVENTS);
    Ok(Json(blocking(&s.manager, move |m| m.docbot_events(id, q.request, limit)).await?))
}

async fn request(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<av_core::docbot::RequestDetail>> {
    Ok(Json(blocking(&s.manager, move |m| m.docbot_request(id)).await?))
}

#[derive(Deserialize, Default)]
struct AnalyzeBody {
    #[serde(default)]
    force: bool,
}

/// Analisa de novo o pedido (o head atual do PR). `202` com `{job}`; `job` é `null` quando o PR foi fechado sem
/// merge e o pedido não traz `force`.
async fn analyze(State(s): State<AppState>, Path(id): Path<Uuid>, body: Bytes) -> ApiResult {
    let force = optional_body::<AnalyzeBody>(&body)?.force;
    let detail = blocking(&s.manager, move |m| m.docbot_request(id)).await?;
    let job = start_analysis(&s.manager, &detail.request, force);
    Ok((StatusCode::ACCEPTED, Json(json!({ "job": job }))).into_response())
}

/// Relê o PR e as edições agora, como a vigia faz, e abre a análise que o head atual precisa
/// (`crate::docbot::analyze_if_needed`). Com a análise do pedido rodando não relê nada: o head visto agora ficaria
/// para trás, e a análise em curso já é a do head que ela leu.
async fn refresh(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<av_core::docbot::RequestDetail>> {
    if !analysis_running(&s.manager, id) {
        s.manager.docbot_refresh(id).await?;
        analyze_if_needed(&s.manager, id).await?;
    }
    Ok(Json(blocking(&s.manager, move |m| m.docbot_request(id)).await?))
}

async fn released(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<av_core::docbot::DocRequest>> {
    Ok(Json(blocking(&s.manager, move |m| m.docbot_mark_released(id)).await?))
}

// ------------------------------------------------------------------- lacunas

async fn prepare(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<Gap>> {
    Ok(Json(blocking(&s.manager, move |m| m.docbot_prepare_gap(id)).await?))
}

#[derive(Deserialize)]
struct IgnoreBody {
    reason: String,
}

async fn ignore(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<IgnoreBody>) -> ApiResult<Json<Gap>> {
    Ok(Json(blocking(&s.manager, move |m| m.docbot_ignore_gap(id, &body.reason)).await?))
}

#[derive(Deserialize)]
struct FeedbackBody {
    useful: bool,
}

async fn feedback(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<FeedbackBody>) -> ApiResult<Json<Gap>> {
    Ok(Json(blocking(&s.manager, move |m| m.docbot_gap_feedback(id, body.useful)).await?))
}

#[derive(Deserialize, Default)]
struct PublishBody {
    #[serde(default)]
    confirm: bool,
}

/// Publica a edição pronta como PR no destino. Fora da política do vínculo e sem `confirm`: `409` `publish_warn`.
async fn publish(State(s): State<AppState>, Path(id): Path<Uuid>, body: Bytes) -> ApiResult<Json<Gap>> {
    let confirm = optional_body::<PublishBody>(&body)?.confirm;
    // O aviso da política (`ManagerError::PublishWarn`) sai como `409` com `code: "publish_warn"`.
    Ok(Json(s.manager.docbot_publish_gap(id, confirm).await?))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use av_core::docbot::{Bot, DocRequest, GapState, PullRef, RequestState};
    use av_core::{Manager, Store};
    use axum::Router;
    use axum::http::{Method, Request, header};
    use chrono::Utc;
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
        assert_eq!(system["docbot_watch_secs"], 0, "os testes não sobem a vigia");

        let (status, bot) = call(&app, Method::POST, "/api/bots", Some(bot_body(&app, "Docs", source, target).await)).await;
        assert_eq!(status, 201, "{bot}");
        let id = bot["id"].as_str().unwrap().to_owned();
        assert_eq!(bot["links"][0]["publish"], "on_source_release");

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
        assert_eq!((status, body["code"].as_str()), (404, Some("docbot_not_found")));
    }

    #[tokio::test]
    async fn pedido_com_endereco_invalido_e_recusado_antes_do_gh() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _, source, target) = setup(dir.path());
        let (_, bot) = call(&app, Method::POST, "/api/bots", Some(bot_body(&app, "Docs", source, target).await)).await;
        let uri = format!("/api/bots/{}/requests", bot["id"].as_str().unwrap());
        for url in ["https://gitlab.com/acme/api/pull/1", "acme/api", "https://github.com/acme/api/issues/3", ""] {
            let (status, body) = call(&app, Method::POST, &uri, Some(json!({ "url": url }))).await;
            assert_eq!((status, body["code"].as_str()), (400, Some("invalid")), "{url}: {body}");
        }
        // Repositório que nenhum projeto tem como remote: também antes do `gh`.
        let (status, body) = call(&app, Method::POST, &uri, Some(json!({ "url": "outra/coisa#7" }))).await;
        assert_eq!(status, 400, "{body}");
        let (_, pedidos) = call(&app, Method::GET, &uri, None).await;
        assert_eq!(pedidos, json!([]));
    }

    fn gap(bot: &Bot, request: &DocRequest, state: GapState) -> av_core::docbot::Gap {
        let link = bot.links[0].clone();
        av_core::docbot::Gap {
            id: Uuid::new_v4(),
            request_id: request.id,
            bot_id: bot.id,
            target_project: link.to_project,
            link,
            path: "content/auth.md".into(),
            start_line: 3,
            end_line: 3,
            quote: "O access token é válido por 24 horas.".into(),
            subject: "Validade do access token".into(),
            fingerprint: "fp-auth".into(),
            why: "Contradiz o novo TTL de 1 h.".into(),
            proposal: "O access token é válido por 1 hora.".into(),
            derived: false,
            state,
            first_analysis: Uuid::new_v4(),
            last_analysis: Uuid::new_v4(),
            last_sha: "abcdef1234567".into(),
            target_sha: "a17e0c4a17e0c4".into(),
            work_item_id: None,
            task_id: None,
            after_gap: None,
            published: None,
            files: Vec::new(),
            prepared: 0,
            note: None,
            feedback: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            version: 0,
        }
    }

    #[tokio::test]
    async fn publicar_fora_da_politica_sem_confirmar_responde_publish_warn() {
        let dir = tempfile::tempdir().unwrap();
        let (app, manager, source, target) = setup(dir.path());
        let (_, bot) = call(&app, Method::POST, "/api/bots", Some(bot_body(&app, "Docs", source, target).await)).await;
        let bot: Bot = serde_json::from_value(bot).unwrap();
        let pull = PullRef { owner: "acme".into(), repo: "api".into(), number: 42 };
        let request = manager.docbot_open_request(bot.id, pull, "Token de 1 hora").unwrap();
        let pronta = gap(&bot, &request, GapState::Ready);
        manager.docbot_save_gaps(std::slice::from_ref(&pronta)).unwrap();

        // PR aberto e vínculo "depois do release": publicar avisa e não chama o `gh`.
        let uri = format!("/api/bot-gaps/{}/publish", pronta.id);
        let (status, body) = call(&app, Method::POST, &uri, Some(json!({}))).await;
        assert_eq!((status, body["code"].as_str()), (409, Some("publish_warn")), "{body}");
        assert!(body["error"].as_str().unwrap().contains("acme/api#42"), "{body}");

        let (status, detalhe) = call(&app, Method::GET, &format!("/api/bot-requests/{}", request.id), None).await;
        assert_eq!((status, detalhe["gaps"][0]["state"].as_str()), (200, Some("ready")), "{detalhe}");
        let (status, pendentes) = call(&app, Method::GET, &format!("/api/bots/{}/pending", bot.id), None).await;
        assert_eq!((status, pendentes[0]["gaps"].as_array().map(Vec::len)), (200, Some(1)), "{pendentes}");
        let (status, eventos) = call(&app, Method::GET, &format!("/api/bots/{}/events?request={}&limit=5", bot.id, request.id), None).await;
        assert_eq!((status, eventos[0]["kind"].as_str()), (200, Some("request_opened")), "{eventos}");

        let (status, avaliada) = call(&app, Method::POST, &format!("/api/bot-gaps/{}/feedback", pronta.id), Some(json!({ "useful": true }))).await;
        assert_eq!((status, avaliada["feedback"].as_bool()), (200, Some(true)), "{avaliada}");
        let (status, ignorada) = call(&app, Method::POST, &format!("/api/bot-gaps/{}/ignore", pronta.id), Some(json!({ "reason": "já corrigido à mão" }))).await;
        assert_eq!((status, ignorada["state"].as_str()), (200, Some("ignored")), "{ignorada}");
    }

    #[tokio::test]
    async fn atualizar_nao_rele_o_pr_com_a_analise_do_pedido_rodando() {
        let dir = tempfile::tempdir().unwrap();
        let (app, manager, source, target) = setup(dir.path());
        // Um `gh` que não existe: reler o PR falha na hora, sem rede.
        manager.set_docbot_gh(Some(dir.path().join("gh-inexistente")));
        let (_, bot) = call(&app, Method::POST, "/api/bots", Some(bot_body(&app, "Docs", source, target).await)).await;
        let bot: Bot = serde_json::from_value(bot).unwrap();
        let pull = PullRef { owner: "acme".into(), repo: "api".into(), number: 9 };
        let request = manager.docbot_open_request(bot.id, pull, "Token").unwrap();
        let uri = format!("/api/bot-requests/{}/refresh", request.id);

        let (status, body) = call(&app, Method::POST, &uri, None).await;
        assert_ne!(status, 200, "sem análise rodando, relê o PR pelo gh: {body}");

        // Com o job da análise do pedido rodando, devolve o pedido como está, sem tocar no gh.
        let (release, wait) = tokio::sync::oneshot::channel::<()>();
        let spec = av_core::jobs::JobSpec::new(crate::docbot::JOB, request.id.to_string());
        manager.start_job(spec, move |_| async move {
            let _ = wait.await;
            Ok(None)
        });
        let (status, body) = call(&app, Method::POST, &uri, None).await;
        assert_eq!((status, body["request"]["id"].as_str()), (200, Some(request.id.to_string().as_str())), "{body}");
        let _ = release.send(());
    }

    #[tokio::test]
    async fn pr_fechado_sem_merge_nao_abre_analise_sem_force() {
        let dir = tempfile::tempdir().unwrap();
        let (app, manager, source, target) = setup(dir.path());
        let (_, bot) = call(&app, Method::POST, "/api/bots", Some(bot_body(&app, "Docs", source, target).await)).await;
        let bot: Bot = serde_json::from_value(bot).unwrap();
        let pull = PullRef { owner: "acme".into(), repo: "api".into(), number: 7 };
        let mut request = manager.docbot_open_request(bot.id, pull, "Fechado").unwrap();
        request.state = RequestState::ClosedUnmerged;
        manager.docbot_save_request(&request).unwrap();

        let (status, body) = call(&app, Method::POST, &format!("/api/bot-requests/{}/analyze", request.id), None).await;
        assert_eq!((status, &body["job"]), (202, &Value::Null), "{body}");
        let (status, _) = call(&app, Method::POST, &format!("/api/bot-requests/{}/analyze", Uuid::new_v4()), Some(json!({}))).await;
        assert_eq!(status, 404);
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
        assert_eq!((status, body["code"].as_str()), (404, Some("docbot_not_found")));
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
        let (status, task) = call(&app, Method::POST, &uri, Some(json!({ "prompt": "Revise o README" }))).await;
        assert_eq!(status, 201, "{task}");
        assert_eq!(task["title"], "Docs: Revise o README");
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
        for client_ref in ["bot:1", "BOT:x", "schedule:abc:1"] {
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
