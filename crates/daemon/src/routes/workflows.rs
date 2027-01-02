//! Rotas dos workflows: a biblioteca (criar, ler, gravar, apagar, conferir), as execuções e a resposta às confirmações. As
//! regras ficam no core (`manager/workflows.rs` executa, `manager/workflows/library.rs` guarda os arquivos).
//!
//! - **Escopos** (`scopes.rs`): `workflows:read` lê a lista, o texto, os modelos e as execuções, e confere um texto;
//!   `workflows:run` roda, cancela e retoma. Gravar e apagar são só do token mestre: o que está na biblioteca roda com o
//!   acesso que o próprio arquivo pede.
//! - **Só a pessoa responde uma confirmação** (`/answer`, token mestre): nenhum token com escopo e nenhum plugin a alcança.
//! - **Quem roda:** o token (mestre ou com escopo) roda como o usuário; o plugin, com o teto de acesso aprovado dele. O plugin
//!   limitado a alguns projetos não chega a estas rotas (`plugins/access.rs`).
//! - **Anexos** do pedido só com o token mestre, como os de uma tarefa. A rota dos
//!   anexos de uma tarefa também serve os da execução, pelo id dela. As partes do pedido (`parts`) seguem a regra de `Caller`.
//! - As ferramentas que um passo `tool` pode chamar (`/api/workflow-tools`) sobem os plugins para perguntar: só o mestre.

use std::collections::HashMap;

use av_core::manager::{ConfirmAnswer, WorkflowFile, WorkflowInfo, WorkflowOrigin, WorkflowRequest, WorkflowRunDetail};
use av_core::model::MessagePart;
use av_core::store::WorkflowRunFilter;
use av_core::workflows::templates::{self, TemplateLanguage, WorkflowTemplate};
use av_core::workflows::{Diagnostic, WorkflowRun, WorkflowRunItem, WorkflowRunStatus};
use av_core::Manager;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{ApiResult, blocking, error};
use crate::AppState;
use crate::scopes::{Caller, forbidden};
use crate::tool_sources::Skipped;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/workflows", get(list).post(create))
        .route("/api/workflows/{name}", get(read).put(save).delete(remove))
        .route("/api/workflows/{name}/run", post(run))
        .route("/api/workflow-check", post(check))
        .route("/api/workflow-templates", get(list_templates))
        .route("/api/workflow-tools", get(tools))
        .route("/api/workflow-runs", get(runs))
        .route("/api/workflow-runs/{id}", get(run_detail))
        .route("/api/workflow-runs/{id}/cancel", post(cancel))
        .route("/api/workflow-runs/{id}/resume", post(resume))
        .route("/api/workflow-runs/{id}/answer", post(answer))
}

/// Quem pede a execução, a partir de quem chama a rota.
fn origin(caller: &Caller) -> WorkflowOrigin {
    match caller {
        Caller::Plugin { max_autonomy, .. } => WorkflowOrigin::Plugin(*max_autonomy),
        Caller::Master | Caller::External { .. } => WorkflowOrigin::User,
    }
}

/// A execução como quem chama pode vê-la: o trecho da conversa que um comando leva (ADR 0125) é só do mestre.
fn shown(caller: &Caller, run: WorkflowRun) -> WorkflowRun {
    if caller.is_master() { run } else { run.without_conversation() }
}

/// O texto de um workflow com os problemas dele. `hash` volta em `base` ao gravar.
#[derive(Serialize)]
struct WorkflowText {
    name: String,
    source: String,
    hash: String,
    diagnostics: Vec<Diagnostic>,
}

fn text_of(m: &Manager, file: WorkflowFile) -> WorkflowText {
    let diagnostics = m.check_workflow(Some(&file.name), &file.source);
    WorkflowText { hash: file.hash(), name: file.name, source: file.source, diagnostics }
}

async fn list(State(s): State<AppState>) -> ApiResult<Json<Vec<WorkflowInfo>>> {
    Ok(Json(blocking(&s.manager, |m| m.workflows()).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateBody {
    name: String,
    /// O texto de partida: o de um modelo (`GET /api/workflow-templates`) ou o de outro workflow. O `name:` é trocado.
    source: String,
}

async fn create(State(s): State<AppState>, Json(body): Json<CreateBody>) -> ApiResult<(StatusCode, Json<WorkflowText>)> {
    let text = blocking(&s.manager, move |m| Ok(text_of(m, m.create_workflow(&body.name, &body.source)?))).await?;
    Ok((StatusCode::CREATED, Json(text)))
}

async fn read(State(s): State<AppState>, Path(name): Path<String>) -> ApiResult<Json<WorkflowText>> {
    Ok(Json(blocking(&s.manager, move |m| Ok(text_of(m, m.workflow_file(&name)?))).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveBody {
    source: String,
    /// O `hash` do texto que a pessoa abriu; sem ele, grava por cima do que houver.
    #[serde(default)]
    base: Option<String>,
}

async fn save(State(s): State<AppState>, Path(name): Path<String>, Json(body): Json<SaveBody>) -> ApiResult<Json<WorkflowText>> {
    Ok(Json(blocking(&s.manager, move |m| Ok(text_of(m, m.save_workflow(&name, &body.source, body.base.as_deref())?))).await?))
}

async fn remove(State(s): State<AppState>, Path(name): Path<String>) -> ApiResult<StatusCode> {
    blocking(&s.manager, move |m| m.delete_workflow(&name)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckBody {
    source: String,
    /// O nome do arquivo, para conferir o `name:` de dentro.
    #[serde(default)]
    name: Option<String>,
}

async fn check(State(s): State<AppState>, Json(body): Json<CheckBody>) -> ApiResult<Json<Vec<Diagnostic>>> {
    Ok(Json(blocking(&s.manager, move |m| Ok(m.check_workflow(body.name.as_deref(), &body.source))).await?))
}

#[derive(Deserialize)]
struct TemplatesQuery {
    #[serde(default)]
    language: TemplateLanguage,
}

async fn list_templates(Query(q): Query<TemplatesQuery>) -> Json<Vec<WorkflowTemplate>> {
    Json(templates::templates(q.language))
}

#[derive(Deserialize)]
struct ToolsQuery {
    #[serde(default)]
    project: Option<Uuid>,
}

/// As ferramentas de plugin que um passo `tool` pode chamar, e o que ficou de fora com o motivo.
#[derive(Serialize)]
struct WorkflowTools {
    tools: Vec<Value>,
    skipped: Vec<Skipped>,
}

async fn tools(State(s): State<AppState>, Query(q): Query<ToolsQuery>) -> Json<WorkflowTools> {
    let toolbox = s.plugin_hosts.workflow_tools(q.project).await;
    Json(WorkflowTools { tools: toolbox.tools, skipped: toolbox.skipped })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunBody {
    project: Uuid,
    #[serde(default)]
    inputs: HashMap<String, String>,
    /// Arquivos do pedido, de `POST /api/attachments`. Só com o token mestre.
    #[serde(default)]
    attachments: Vec<String>,
    /// As partes do pedido (referências, resultados de comandos): o core as compõe na única entrada de texto obrigatória.
    #[serde(default)]
    parts: Vec<MessagePart>,
}

async fn run(
    State(s): State<AppState>,
    caller: Caller,
    Path(name): Path<String>,
    Json(body): Json<RunBody>,
) -> ApiResult<(StatusCode, Json<WorkflowRun>)> {
    if !body.attachments.is_empty() && !caller.is_master() {
        return Err(forbidden("só o token mestre anexa arquivos").into());
    }
    let parts = caller.accept_parts(body.parts)?;
    let request = WorkflowRequest { attachments: body.attachments, parts, ..WorkflowRequest::new(body.project, name, body.inputs, origin(&caller)) };
    Ok((StatusCode::CREATED, Json(blocking(&s.manager, move |m| m.run_workflow(request)).await?)))
}

#[derive(Deserialize)]
struct RunsQuery {
    #[serde(default)]
    project: Option<Uuid>,
    #[serde(default)]
    status: Option<WorkflowRunStatus>,
    /// Só as que ainda não acabaram.
    #[serde(default)]
    open: bool,
    /// Só as pedidas por este agendamento ou bot.
    #[serde(default)]
    origin: Option<Uuid>,
    #[serde(default)]
    limit: Option<usize>,
}

async fn runs(State(s): State<AppState>, Query(q): Query<RunsQuery>) -> ApiResult<Json<Vec<WorkflowRunItem>>> {
    let filter = WorkflowRunFilter { project: q.project, status: q.status, open: q.open, origin: q.origin, limit: q.limit };
    Ok(Json(blocking(&s.manager, move |m| m.workflow_run_items(&filter)).await?))
}

async fn run_detail(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult<Json<WorkflowRunDetail>> {
    let detail = blocking(&s.manager, move |m| m.workflow_run_report(id)).await?;
    Ok(Json(WorkflowRunDetail { run: shown(&caller, detail.run), ..detail }))
}

async fn cancel(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult<Json<WorkflowRun>> {
    Ok(Json(shown(&caller, blocking(&s.manager, move |m| m.cancel_workflow_run(id)).await?)))
}

/// Uma execução nova, que reaproveita os passos que terminaram bem.
async fn resume(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult<(StatusCode, Json<WorkflowRun>)> {
    let origin = origin(&caller);
    let run = blocking(&s.manager, move |m| m.resume_workflow_run(id, origin)).await?;
    Ok((StatusCode::CREATED, Json(shown(&caller, run))))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswerBody {
    /// O passo `confirm` que espera.
    step: String,
    decision: Decision,
    #[serde(default)]
    comment: Option<String>,
    /// Ao aprovar, a resposta do passo revisado como a pessoa a deixou (JSON), no lugar da do agent.
    #[serde(default)]
    edited: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Approve,
    Redo,
    Reject,
}

async fn answer(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<AnswerBody>) -> ApiResult<Json<WorkflowRunDetail>> {
    let answer = match (body.decision, body.edited) {
        (Decision::Approve, Some(answer)) => ConfirmAnswer::ApproveEdited { comment: body.comment, answer },
        (_, Some(_)) => return Err(error(StatusCode::BAD_REQUEST, "`edited` só vale ao aprovar").into()),
        (Decision::Approve, None) => ConfirmAnswer::Approve(body.comment),
        (Decision::Redo, None) => ConfirmAnswer::Redo(body.comment.unwrap_or_default()),
        (Decision::Reject, None) => ConfirmAnswer::Reject(body.comment),
    };
    Ok(Json(blocking(&s.manager, move |m| {
        m.answer_workflow(id, &body.step, answer)?;
        m.workflow_run_report(id)
    })
    .await?))
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Method, Request, header};
    use av_core::{Manager, Store};
    use serde_json::{Value, json};
    use tower::ServiceExt;
    use uuid::Uuid;

    use crate::{Config, TEST_TOKEN, router};

    async fn send(app: &Router, method: Method, uri: &str, body: Value, token: &str) -> (u16, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status().as_u16();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn call(app: &Router, method: Method, uri: &str, body: Value) -> (u16, Value) {
        send(app, method, uri, body, TEST_TOKEN).await
    }

    /// Um daemon com um projeto, a biblioteca vazia e um token que lê e roda workflows.
    async fn setup() -> (Router, Uuid, String, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("projeto")).unwrap();
        let manager = Manager::new(Store::in_memory().unwrap()).unwrap();
        manager.set_workflows_dir(dir.path().join("workflows"));
        let project = manager.add_project(&dir.path().join("projeto").to_string_lossy(), Some("p".into())).unwrap().id;
        let app = router(manager, &Config::for_tests());
        let scopes = json!({ "name": "ci", "scopes": ["workflows:read", "workflows:run"] });
        let (status, created) = call(&app, Method::POST, "/api/tokens", scopes).await;
        assert_eq!(status, 201, "{created}");
        (app, project, created["token"].as_str().unwrap().to_owned(), dir)
    }

    #[tokio::test]
    async fn so_o_mestre_grava_e_nada_e_substituido_em_silencio() {
        let (app, _, reader, _dir) = setup().await;
        let (_, models) = call(&app, Method::GET, "/api/workflow-templates?language=en", Value::Null).await;
        assert_eq!((&models[0]["id"], &models[0]["title"]), (&json!("blank"), &json!("New workflow")));
        let new = json!({ "name": "meu-fluxo", "source": models[0]["source"] });
        assert_eq!(send(&app, Method::POST, "/api/workflows", new.clone(), &reader).await.0, 403);
        let (status, created) = call(&app, Method::POST, "/api/workflows", new.clone()).await;
        assert_eq!((status, &created["diagnostics"]), (201, &json!([])), "{created}");
        let (status, refused) = call(&app, Method::POST, "/api/workflows", new).await;
        assert_eq!((status, &refused["code"]), (409, &json!("conflict")), "{refused}");

        let uri = "/api/workflows/meu-fluxo";
        let (status, text) = send(&app, Method::GET, uri, Value::Null, &reader).await;
        assert_eq!((status, &text["hash"]), (200, &created["hash"]));
        let edited = json!({ "source": "version: 3\nname: meu-fluxo\nsteps: []\n", "base": text["hash"] });
        assert_eq!(send(&app, Method::PUT, uri, edited.clone(), &reader).await.0, 403);
        let (status, saved) = call(&app, Method::PUT, uri, edited.clone()).await;
        assert!(status == 200 && !saved["diagnostics"].as_array().unwrap().is_empty(), "grava com erro e diz qual: {saved}");
        assert_eq!(call(&app, Method::PUT, uri, edited).await.0, 409, "o texto mudou desde a leitura");
        let (_, list) = send(&app, Method::GET, "/api/workflows", Value::Null, &reader).await;
        assert_eq!((&list[0]["name"], list[0]["errors"].as_array().unwrap().is_empty()), (&json!("meu-fluxo"), false), "{list}");

        assert_eq!(send(&app, Method::DELETE, uri, Value::Null, &reader).await.0, 403);
        assert_eq!(send(&app, Method::GET, "/api/workflow-tools", Value::Null, &reader).await.0, 403);
        assert_eq!(call(&app, Method::DELETE, uri, Value::Null).await.0, 204);
        let (status, gone) = call(&app, Method::GET, uri, Value::Null).await;
        assert_eq!((status, &gone["code"]), (404, &json!("workflow_not_found")));

        // O que este daemon ainda não executa aparece na conferência, e não no meio de uma execução.
        let http = "version: 3\nname: x\nsteps:\n  - {id: a, type: http, url: \"https://api.github.com/x\", effects: {network: [api.github.com]}}\n";
        let (_, problems) = send(&app, Method::POST, "/api/workflow-check", json!({ "source": http, "name": "x" }), &reader).await;
        assert_eq!((&problems[0]["code"], &problems[0]["line"]), (&json!("step_unavailable"), &json!(4)), "{problems}");
    }

    #[tokio::test]
    async fn roda_acompanha_e_so_a_pessoa_responde() {
        let (app, project, reader, _dir) = setup().await;
        let source = "version: 3\nname: x\ninputs: [{id: alvo, required: true}]\nsteps:\n  - {id: ok, type: confirm, message: \"Mexo em {{ inputs.alvo }}?\"}\n";
        assert_eq!(call(&app, Method::POST, "/api/workflows", json!({ "name": "pergunta", "source": source })).await.0, 201);
        let run_uri = "/api/workflows/pergunta/run";
        let (status, missing) = send(&app, Method::POST, run_uri, json!({ "project": project }), &reader).await;
        assert!(status == 400 && missing["error"].as_str().unwrap().contains("alvo"), "{missing}");
        let inputs = json!({ "project": project, "inputs": { "alvo": "README" } });
        let (status, run) = send(&app, Method::POST, run_uri, inputs, &reader).await;
        assert_eq!(status, 201, "{run}");

        let uri = format!("/api/workflow-runs/{}", run["id"].as_str().unwrap());
        let (_, open) = send(&app, Method::GET, &format!("/api/workflow-runs?open=true&project={project}"), Value::Null, &reader).await;
        assert_eq!((&open[0]["id"], &open[0]["status"]), (&run["id"], &json!("waiting_human")), "{open}");
        assert!(open[0].get("source").is_none(), "a lista não leva o texto do workflow");
        let (_, detail) = send(&app, Method::GET, &uri, Value::Null, &reader).await;
        assert_eq!(detail["steps"][0]["ask"], json!({ "message": "Mexo em README?" }));
        assert!(detail["run"]["source"].as_str().unwrap().contains("name: pergunta"));

        let answer = |decision: &str| json!({ "step": "ok", "decision": decision });
        let answer_uri = format!("{uri}/answer");
        assert_eq!(send(&app, Method::POST, &answer_uri, answer("approve"), &reader).await.0, 403, "nenhum token com escopo responde");
        assert_eq!(
            call(&app, Method::POST, &answer_uri, json!({ "step": "ok", "decision": "redo", "feedback": "corrige" })).await.0,
            422,
            "campo desconhecido no corpo de resposta não pode descartar o comentário em silêncio"
        );
        assert_eq!(call(&app, Method::POST, &answer_uri, answer("redo")).await.0, 400, "não há passo a refazer");
        let (status, done) = call(&app, Method::POST, &answer_uri, answer("approve")).await;
        assert_eq!((status, &done["run"]["status"]), (200, &json!("succeeded")), "{done}");
        assert_eq!(call(&app, Method::POST, &answer_uri, answer("approve")).await.0, 409, "já foi respondida");

        // Cancelar o que acabou e retomar o que terminou bem são recusados; o que não existe é 404.
        assert_eq!(send(&app, Method::POST, &format!("{uri}/cancel"), Value::Null, &reader).await.0, 409);
        assert_eq!(send(&app, Method::POST, &format!("{uri}/resume"), Value::Null, &reader).await.0, 400);
        let (_, open) = send(&app, Method::GET, "/api/workflow-runs?open=true", Value::Null, &reader).await;
        assert_eq!(open, json!([]));
        let unknown = format!("/api/workflow-runs/{}", Uuid::new_v4());
        assert_eq!(send(&app, Method::GET, &unknown, Value::Null, &reader).await.0, 404);
    }

    /// Os anexos são só do mestre, a lista filtra por quem pediu, e aprovar com a resposta mudada é conferido no core.
    #[tokio::test]
    async fn anexos_origem_e_resposta_editada() {
        let (app, project, reader, _dir) = setup().await;
        let source = "version: 3\nname: x\nsteps:\n  - {id: ok, type: confirm, message: Pode?}\n";
        assert_eq!(call(&app, Method::POST, "/api/workflows", json!({ "name": "pergunta", "source": source })).await.0, 201);
        let run_uri = "/api/workflows/pergunta/run";
        let body = json!({ "project": project, "attachments": ["x.txt"] });
        assert_eq!(send(&app, Method::POST, run_uri, body.clone(), &reader).await.0, 403);
        assert_eq!(call(&app, Method::POST, run_uri, body).await.0, 400, "o arquivo não foi guardado antes");
        let parts = json!({ "project": project, "parts": [{ "type": "reference", "kind": "item", "label": "#1", "text": "o item" }] });
        assert_eq!(send(&app, Method::POST, run_uri, parts.clone(), &reader).await.0, 403, "token com escopo não manda partes");
        let (status, refused) = call(&app, Method::POST, run_uri, parts).await;
        assert!(status == 400 && refused["error"].as_str().unwrap().contains("partes do pedido"), "{refused}");

        let schedule = json!({ "name": "Toda hora", "recurrence": { "every": "interval", "minutes": 60 },
            "target": { "kind": "workflow", "project_id": project, "workflow": "pergunta" } });
        let (status, schedule) = call(&app, Method::POST, "/api/schedules", schedule).await;
        assert_eq!(status, 201, "{schedule}");
        let id = schedule["id"].as_str().unwrap();
        let (status, run) = call(&app, Method::POST, &format!("/api/schedules/{id}/run"), Value::Null).await;
        assert_eq!((status, &run["workflow"], &run["origin"]), (201, &json!("pergunta"), &json!("schedule")), "{run}");
        let (_, list) = send(&app, Method::GET, &format!("/api/workflow-runs?origin={id}"), Value::Null, &reader).await;
        assert_eq!((list.as_array().unwrap().len(), &list[0]["id"]), (1, &run["id"]));
        let (_, none) = send(&app, Method::GET, &format!("/api/workflow-runs?origin={}", Uuid::new_v4()), Value::Null, &reader).await;
        assert_eq!(none, json!([]));

        let answer = format!("/api/workflow-runs/{}/answer", run["id"].as_str().unwrap());
        let edited = |decision: &str| json!({ "step": "ok", "decision": decision, "edited": { "a": 1 } });
        assert_eq!(call(&app, Method::POST, &answer, edited("reject")).await.0, 400);
        let (status, refused) = call(&app, Method::POST, &answer, edited("approve")).await;
        assert!(status == 400 && refused["error"].as_str().unwrap().contains("não há o que editar"), "{refused}");
        assert_eq!(call(&app, Method::POST, &answer, json!({ "step": "ok", "decision": "approve" })).await.0, 200);
    }
}
