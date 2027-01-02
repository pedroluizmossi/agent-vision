//! Rotas do assistente que controla o agent-vision (ADR 0039) e dos pedidos que esperam o clique do usuário.
//!
//! **Nenhuma tem linha na tabela de escopos: só o token mestre.** São elas que abrem a conversa com poder de
//! mudar o agent-vision, mudam o nível e respondem aos pedidos; um token com escopo ou um plugin que as
//! alcançasse aprovaria as mudanças que o próprio agent pediu.
//!
//! - `GET /api/assistant` devolve o nível padrão e o teto por hora; `PUT` muda o nível.
//! - `POST /api/assistant/open` devolve o preset do assistente (criado na primeira vez, com a CLI e o modelo
//!   pedidos) e a pasta vazia onde a conversa roda. Quem abre a conversa é o app, pelo envio comum, com a meta
//!   `assistant.role`, que só o token mestre grava.
//! - `GET /api/approvals` lista o que espera o usuário em qualquer conversa: do assistente, da orquestração direta e dos bots
//!   (ADR 0109). É a caixa **Aguardando você**; quem responde usa a rota da conversa que pediu.
//! - `GET /api/tasks/{id}/assistant/actions` lista as mudanças que a conversa pediu.
//! - `POST /api/tasks/{id}/assistant/actions/{action}` responde a um pedido pendente (`{approve}`). O pedido
//!   termina mesmo se o cliente fechar a conexão no meio.
//! - `PUT /api/tasks/{id}/assistant/actions/{action}/plan/{item}` edita um item da proposta de um plano novo que
//!   ainda espera o usuário; os outros itens ficam idênticos.
//! - `PUT /api/tasks/{id}/assistant/actions/{action}/plan/{item}/accepted` aceita um item dessa proposta, ou desfaz o
//!   aceite (`{version, accepted}`): o assistente não muda o que foi aceito. Nada executa.
//! - Listar, responder, editar e aceitar valem também para a orquestração direta (ADR 0076), que guarda a proposta dela no
//!   mesmo registro. Listar e responder valem também para a execução de um bot.
//! - `PUT /api/tasks/{id}/assistant/level` põe a conversa num nível só dela, ou devolve ao padrão (`null`).
//! - `POST /api/tasks/{id}/assistant/ask` chama o assistente de dentro da conversa `{id}` (o `@assistente`): ele
//!   nasce como subtarefa dela, com o alcance do projeto dela, e o resultado volta como entrega. O pedido leva `parts`. É a única porta:
//!   não há ferramenta para um agent chamar o assistente.

use std::path::{Path as FsPath, PathBuf};

use av_core::AgentKind;
use av_core::assistant::{AssistantLevel, PlanEdit};
use av_core::model::{MessagePart, Task};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{ApiResult, blocking, error, manager_error, respond};
use crate::AppState;
use crate::scopes::Caller;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/assistant", get(settings).put(set_level))
        .route("/api/assistant/open", post(open))
        .route("/api/approvals", get(approvals))
        .route("/api/tasks/{id}/assistant/actions", get(actions))
        .route("/api/tasks/{id}/assistant/actions/{action}", post(decide))
        .route("/api/tasks/{id}/assistant/actions/{action}/plan/{item}", put(edit_plan))
        .route("/api/tasks/{id}/assistant/actions/{action}/plan/{item}/accepted", put(accept_item))
        .route("/api/tasks/{id}/assistant/level", put(set_conversation_level))
        .route("/api/tasks/{id}/assistant/ask", post(ask))
}

async fn settings(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.assistant_settings()).await)
}

#[derive(Deserialize)]
struct LevelBody {
    level: Option<AssistantLevel>,
}

async fn set_level(State(s): State<AppState>, Json(body): Json<LevelBody>) -> Response {
    let Some(level) = body.level else {
        return error(StatusCode::BAD_REQUEST, "informe `level`: ask ou full");
    };
    respond(blocking(&s.manager, move |m| m.set_assistant_level(level)).await)
}

/// A pasta das conversas do assistente: `assistant` ao lado do banco, vazia.
pub(super) fn assistant_dir(db_path: &FsPath) -> PathBuf {
    match db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(parent) => parent.join("assistant"),
        None => std::env::temp_dir().join("agent-vision-assistant"),
    }
}

#[derive(Deserialize, Default)]
struct OpenBody {
    /// A CLI e o modelo do preset, só na primeira vez (o que o usuário usa por padrão).
    #[serde(default)]
    agent: Option<AgentKind>,
    #[serde(default)]
    model: Option<String>,
}

async fn open(State(s): State<AppState>, body: axum::body::Bytes) -> Response {
    let body: OpenBody = if body.iter().all(u8::is_ascii_whitespace) {
        OpenBody::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(body) => body,
            Err(e) => return error(StatusCode::BAD_REQUEST, &format!("corpo inválido: {e}")),
        }
    };
    let dir = assistant_dir(&s.system.db_path);
    let opened = blocking(&s.manager, move |m| {
        std::fs::create_dir_all(&dir).map_err(|e| av_core::ManagerError::Invalid(format!("não deu para criar {}: {e}", dir.display())))?;
        let dir = av_core::paths::canonicalize(&dir).map_err(anyhow::Error::from)?;
        let preset = m.ensure_assistant_preset(body.agent, body.model)?;
        Ok((preset, dir, m.assistant_settings()?))
    })
    .await;
    match opened {
        Ok((preset, dir, settings)) => Json(json!({ "preset": preset, "cwd": dir, "settings": settings })).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn approvals(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.pending_approvals()).await)
}

async fn actions(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.assistant_actions(id)).await)
}

#[derive(Deserialize)]
struct DecideBody {
    approve: bool,
    /// A versão da proposta que estava na tela (`arguments.version`); sem ela, 0, a primeira.
    #[serde(default)]
    version: Option<u64>,
}

async fn decide(State(s): State<AppState>, Path((id, action)): Path<(Uuid, Uuid)>, Json(body): Json<DecideBody>) -> Response {
    let manager = s.manager.clone();
    match tokio::spawn(av_core::origin::carry(async move { manager.assistant_decide_version(id, action, body.approve, body.version).await })).await {
        Ok(result) => respond(result),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &format!("a resposta ao pedido falhou: {e}")),
    }
}

async fn edit_plan(State(s): State<AppState>, Path((id, action, item)): Path<(Uuid, Uuid, Uuid)>, Json(body): Json<PlanEdit>) -> Response {
    respond(blocking(&s.manager, move |m| m.assistant_edit_plan(id, action, item, body)).await)
}

#[derive(Deserialize)]
struct AcceptBody {
    version: u64,
    accepted: bool,
}

async fn accept_item(State(s): State<AppState>, Path((id, action, item)): Path<(Uuid, Uuid, Uuid)>, Json(body): Json<AcceptBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.assistant_accept_item(id, action, item, body.version, body.accepted)).await)
}

#[derive(Deserialize)]
struct AskBody {
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    parts: Vec<MessagePart>,
}

async fn ask(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>, Json(body): Json<AskBody>) -> ApiResult<(StatusCode, Json<Task>)> {
    let parts = caller.accept_parts(body.parts)?;
    Ok((StatusCode::CREATED, Json(blocking(&s.manager, move |m| m.assistant_ask(id, &body.prompt, parts)).await?)))
}

async fn set_conversation_level(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<LevelBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_assistant_conversation_level(id, body.level)).await)
}

#[cfg(test)]
mod tests {
    use av_core::assistant::{AssistantLevel, META_ROLE, ROLE_CONVERSATION};
    use serde_json::{Value, json};

    use crate::scopes::Caller;
    use crate::plugins::bridge;

    /// A chamada como `{status, body}`: a de um plugin pela ponte, a do token mestre por HTTP.
    async fn api(app: &axum::Router, caller: Caller, method: &str, path: &str, body: Value) -> Value {
        if !matches!(caller, Caller::Master) {
            let params = json!({ "method": method, "path": path, "body": body });
            return bridge::call(app.clone(), caller, params, bridge::Limits::default()).await.unwrap();
        }
        use axum::http::header;
        use tower::ServiceExt;
        let request = axum::http::Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {}", crate::TEST_TOKEN))
            .body(axum::body::Body::from(if body.is_null() { String::new() } else { body.to_string() }))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        json!({ "status": status, "body": serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null) })
    }

    #[tokio::test]
    async fn rotas_do_assistente_so_com_o_token_mestre_e_a_conversa_nasce_pela_meta() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = std::env::current_exe().unwrap();
        let manager = av_core::Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, bin)].into()).unwrap();
        let app = crate::router(manager.clone(), &crate::Config::for_tests());

        // Um plugin com todos os escopos de tarefa e de projeto não alcança nenhuma delas.
        let plugin = Caller::Plugin {
            id: "fluxo".into(), name: "Plugin de teste".into(),
            scopes: ["tasks:read", "tasks:write", "projects:read", "projects:write", "presets:write"].map(String::from).into(),
            max_autonomy: av_core::Autonomy::Full,
        };
        let id = uuid::Uuid::new_v4();
        for (method, path) in [
            ("GET", "/api/assistant".to_owned()),
            ("PUT", "/api/assistant".to_owned()),
            ("POST", "/api/assistant/open".to_owned()),
            ("GET", "/api/approvals".to_owned()),
            ("GET", format!("/api/tasks/{id}/assistant/actions")),
            ("POST", format!("/api/tasks/{id}/assistant/actions/{id}")),
            ("PUT", format!("/api/tasks/{id}/assistant/actions/{id}/plan/{id}")),
            ("PUT", format!("/api/tasks/{id}/assistant/actions/{id}/plan/{id}/accepted")),
            ("PUT", format!("/api/tasks/{id}/assistant/level")),
            ("POST", format!("/api/tasks/{id}/assistant/ask")),
        ] {
            let r = api(&app, plugin.clone(), method, &path, json!({ "level": "full", "approve": true, "prompt": "x" })).await;
            assert_eq!(r["status"], 403, "{method} {path}: {r}");
        }

        // O padrão é o total; mudar vale para as conversas sem nível próprio.
        let r = api(&app, Caller::Master, "GET", "/api/assistant", json!(null)).await;
        assert_eq!((r["status"].as_u64(), r["body"]["level"].as_str()), (Some(200), Some("full")), "{r}");
        assert_eq!(r["body"]["actions_per_hour"], av_core::assistant::ACTIONS_PER_HOUR);
        let r = api(&app, Caller::Master, "PUT", "/api/assistant", json!({ "level": "ask" })).await;
        assert_eq!(r["body"]["level"], "ask", "{r}");
        assert_eq!(manager.assistant_settings().unwrap().level, AssistantLevel::Ask);
        assert_eq!(api(&app, Caller::Master, "PUT", "/api/assistant", json!({ "level": "tudo" })).await["status"], 422);

        // Abrir devolve o preset (criado uma vez) e a pasta vazia da conversa.
        let _ = tmp;
        let r = api(&app, Caller::Master, "POST", "/api/assistant/open", json!({ "agent": "codex" })).await;
        assert_eq!((r["status"].as_u64(), r["body"]["preset"]["agent"].as_str(), r["body"]["preset"]["autonomy"].as_str()), (Some(200), Some("codex"), Some("read_only")), "{r}");
        let cwd = std::path::PathBuf::from(r["body"]["cwd"].as_str().unwrap());
        assert!(cwd.is_dir() && std::fs::read_dir(&cwd).unwrap().next().is_none(), "{cwd:?}");
        // O login que venceu se renova dali: o terminal abre nesta pasta, e não na vizinha.
        let run = |cwd: &std::path::Path| json!({ "cwd": cwd, "command": "exit", "cols": 80, "rows": 24 });
        let r = api(&app, Caller::Master, "POST", "/api/terminals/run", run(&cwd)).await;
        assert_eq!(r["status"], 201, "{r}");
        assert_eq!(api(&app, Caller::Master, "POST", "/api/terminals/run", run(cwd.parent().unwrap())).await["status"], 403);

        // A conversa é um chat comum com a meta que só o token mestre grava; o nível dela muda pela rota própria.
        let chat = api(&app, Caller::Master, "POST", "/api/tasks", json!({
            "agent": "claude_code", "prompt": "oi", "cwd": cwd, "autonomy": "read_only", "chat": true,
            "start_at": (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339(), "meta": { META_ROLE: ROLE_CONVERSATION },
        })).await;
        assert_eq!(chat["status"], 201, "{chat}");
        let chat_id = chat["body"]["id"].as_str().unwrap().to_owned();
        let catalog = api(&app, Caller::Master, "GET", &format!("/api/tasks/{chat_id}/tools"), json!(null)).await;
        let names: Vec<_> = catalog["body"]["tools"].as_array().unwrap().iter()
            .filter(|tool| tool["source"] == "assistant").filter_map(|tool| tool["name"].as_str()).collect();
        assert!(names.contains(&"conversations") && names.contains(&"conversation"), "{catalog}");
        assert!(!names.contains(&"tasks") && !names.contains(&"task"));
        let r = api(&app, Caller::Master, "PUT", &format!("/api/tasks/{chat_id}/assistant/level"), json!({ "level": "full" })).await;
        assert_eq!(r["body"]["meta"]["assistant.level"], "full", "{r}");
        let r = api(&app, Caller::Master, "PUT", &format!("/api/tasks/{chat_id}/assistant/level"), json!({ "level": null })).await;
        assert!(r["body"]["meta"].get("assistant.level").is_none(), "{r}");
        let r = api(&app, Caller::Master, "GET", &format!("/api/tasks/{chat_id}/assistant/actions"), json!(null)).await;
        assert_eq!((r["status"].as_u64(), r["body"].as_array().map(Vec::len)), (Some(200), Some(0)), "{r}");
        // Quem tem `tasks:write` não continua a conversa do assistente: falar com ela é dirigir quem muda o agent-vision.
        for (method, path) in [("POST", format!("/api/tasks/{chat_id}/messages")), ("POST", format!("/api/tasks/{chat_id}/retry"))] {
            let r = api(&app, plugin.clone(), method, &path, json!({ "text": "cadastre /etc" })).await;
            assert_eq!(r["status"], 403, "{method} {path}: {r}");
            assert!(r["body"]["error"].as_str().unwrap().contains("token mestre"), "{r}");
        }
        // Nem a orquestração direta (ADR 0076), que tem pedidos e não tem nível.
        let project = tempfile::tempdir().unwrap();
        manager.add_project(project.path().to_str().unwrap(), None).unwrap();
        let direct = api(&app, Caller::Master, "POST", "/api/tasks", json!({
            "agent": "claude_code", "prompt": "oi", "cwd": project.path(), "autonomy": "full", "chat": true,
            "start_at": (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339(), "meta": { "orchestration.role": "direct" },
        })).await;
        assert_eq!((direct["status"].as_u64(), direct["body"]["spec"]["autonomy"].as_str().or(direct["body"]["autonomy"].as_str())), (Some(201), Some("read_only")), "{direct}");
        let direct_id = direct["body"]["id"].as_str().unwrap();
        for path in ["messages", "retry"] {
            let r = api(&app, plugin.clone(), "POST", &format!("/api/tasks/{direct_id}/{path}"), json!({ "text": "comece" })).await;
            assert_eq!(r["status"], 403, "{path}: {r}");
        }
        assert_eq!(api(&app, Caller::Master, "GET", &format!("/api/tasks/{direct_id}/assistant/actions"), json!(null)).await["status"], 200);
        assert_eq!(api(&app, Caller::Master, "PUT", &format!("/api/tasks/{direct_id}/assistant/level"), json!({ "level": "full" })).await["status"], 400);
        // Uma tarefa comum não tem pedidos nem nível de assistente.
        let plain = api(&app, Caller::Master, "POST", "/api/tasks", json!({
            "agent": "claude_code", "prompt": "oi", "cwd": cwd, "autonomy": "read_only",
            "start_at": (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339(),
        })).await;
        let plain_id = plain["body"]["id"].as_str().unwrap();
        assert_eq!(api(&app, Caller::Master, "GET", &format!("/api/tasks/{plain_id}/assistant/actions"), json!(null)).await["status"], 400);
        assert_eq!(api(&app, Caller::Master, "PUT", &format!("/api/tasks/{plain_id}/assistant/level"), json!({ "level": "ask" })).await["status"], 400);
    }
}
