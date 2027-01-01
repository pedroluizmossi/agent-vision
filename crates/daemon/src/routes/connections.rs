//! Conexões, skills e o MCP do terminal (decisão 0013).
//!
//! **Tudo aqui é só do token mestre** (nenhuma linha na tabela de escopos), menos
//! `GET /api/tasks/{id}/tools`: uma conexão roda um comando como o usuário, uma skill vira instrução de
//! agent, ligar uma CLI escreve na configuração dela e o `/api/hub/mcp` entrega ferramentas com as
//! credenciais do usuário.

use av_core::connections::ConnectionInput;
use av_core::skills::SkillFlags;
use av_core::AgentKind;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use super::{blocking, error, manager_error, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/connections", get(list).post(create))
        .route("/api/connections/test", post(test))
        .route("/api/connections/import", get(import_candidates))
        .route("/api/connections/usage", get(usage))
        .route("/api/connections/{name}", axum::routing::put(update).delete(delete))
        .route("/api/skills", get(list_skills).post(create_skill))
        .route("/api/skills/import", get(skill_candidates).post(import_skill))
        .route("/api/skills/{name}", get(get_skill).put(update_skill).delete(delete_skill))
        .route("/api/skills/{name}/file", get(get_skill_file).put(put_skill_file))
        .route("/api/hub/mcp", post(crate::mcp::hub))
        .route("/api/hub/status", get(crate::mcp::hub_status))
        .route("/api/hub/delegation", get(delegation))
        .route("/api/hub/delegation/{project}", axum::routing::put(set_delegation))
        .route("/api/hub/services", get(service_prefs))
        .route("/api/hub/services/{project}", axum::routing::put(set_service_prefs))
        .route("/api/hub/av", post(crate::av_cli::install_job))
        .route("/api/hub/clis", get(cli_links))
        .route("/api/hub/clis/{agent}", post(link_cli).delete(unlink_cli))
        .route("/api/hub/clis/{agent}/skill", post(install_skill).delete(uninstall_skill))
        .route("/api/hub/clis/{agent}/hooks", post(install_hooks).delete(uninstall_hooks))
        .route("/api/tasks/{id}/tools", get(crate::mcp::task_tools))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct DelegationInput {
    /// O teto; `null` desliga. Obrigatório: um corpo vazio não desliga por engano.
    #[serde(deserialize_with = "Option::deserialize")]
    autonomy: Option<av_core::Autonomy>,
}

async fn delegation(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.terminal_delegation()).await)
}

/// Muda o teto ou desliga a delegação pelos terminais de um projeto (ADR 0020). Só o token mestre: dá até `full`.
async fn set_delegation(State(s): State<AppState>, Path(project): Path<uuid::Uuid>, Json(input): Json<DelegationInput>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_terminal_delegation(project, input.autonomy)).await)
}

async fn service_prefs(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.service_prefs()).await)
}

/// Troca o que um projeto mostra de serviços e se as conversas dele cadastram (ADR 0082). Só o token mestre: um serviço
/// roda fora de sandbox.
async fn set_service_prefs(State(s): State<AppState>, Path(project): Path<uuid::Uuid>, Json(input): Json<av_core::ServicePrefs>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_service_prefs(project, input)).await)
}

async fn list(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.connections()).await)
}

async fn create(State(s): State<AppState>, Json(input): Json<ConnectionInput>) -> Response {
    match blocking(&s.manager, move |m| m.save_connection(None, input)).await {
        Ok(connection) => (StatusCode::CREATED, Json(connection)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn update(State(s): State<AppState>, Path(name): Path<String>, Json(input): Json<ConnectionInput>) -> Response {
    let previous = name.clone();
    match blocking(&s.manager, move |m| m.save_connection(Some(&previous), input)).await {
        Ok(connection) => {
            // O processo stdio e os catálogos guardados eram da definição anterior.
            s.connections.forget(&name).await;
            Json(connection).into_response()
        }
        Err(e) => manager_error(e),
    }
}

async fn delete(State(s): State<AppState>, Path(name): Path<String>) -> Response {
    let target = name.clone();
    match blocking(&s.manager, move |m| m.delete_connection(&target)).await {
        Ok(()) => {
            s.connections.forget(&name).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => manager_error(e),
    }
}

async fn test(State(s): State<AppState>, Json(input): Json<ConnectionInput>) -> Response {
    Json(s.connections.test(input).await).into_response()
}

async fn import_candidates(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.connection_candidates()).await)
}

#[derive(Deserialize, Default)]
struct UsageQuery {
    days: Option<u32>,
}

async fn usage(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    // O mesmo recorte que o core aplica: a resposta diz os dias que de fato vieram.
    let days = q.days.unwrap_or(7).clamp(1, av_core::manager::TOOL_CALLS_DAYS as u32);
    match blocking(&s.manager, move |m| m.connection_tool_usage(days)).await {
        Ok(usage) => Json(json!({ "days": days, "usage": usage, "running": s.connections.running() })).into_response(),
        Err(e) => manager_error(e),
    }
}

// ------------------------------------------------------------------- skills

async fn list_skills(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.skills_detailed()).await)
}

#[derive(Deserialize)]
struct SkillBody {
    name: String,
    content: String,
    #[serde(default)]
    everywhere: bool,
    #[serde(default)]
    terminal: bool,
}

async fn create_skill(State(s): State<AppState>, Json(body): Json<SkillBody>) -> Response {
    let result = blocking(&s.manager, move |m| {
        if m.skill_library().exists(body.name.trim()) {
            return Err(av_core::ManagerError::Conflict(format!("já existe uma skill chamada {}", body.name.trim())));
        }
        m.save_skill(&body.name, Some(&body.content), Some(SkillFlags { everywhere: body.everywhere, terminal: body.terminal }))
    })
    .await;
    match result {
        Ok(skill) => (StatusCode::CREATED, Json(skill)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn get_skill(State(s): State<AppState>, Path(name): Path<String>) -> Response {
    match blocking(&s.manager, move |m| Ok((m.skill(&name)?, m.skill_content(&name)?))).await {
        Ok((skill, content)) => Json(json!({ "skill": skill, "content": content })).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct SkillUpdate {
    /// Nome novo: renomeia antes do resto.
    rename: Option<String>,
    content: Option<String>,
    everywhere: Option<bool>,
    terminal: Option<bool>,
}

async fn update_skill(State(s): State<AppState>, Path(name): Path<String>, Json(body): Json<SkillUpdate>) -> Response {
    respond(
        blocking(&s.manager, move |m| {
            // Antes de renomear: o conteúdo recusado não pode deixar só o nome novo gravado.
            if let Some(content) = &body.content {
                av_core::skills::check_content(content).map_err(|e| av_core::ManagerError::Invalid(e.to_string()))?;
            }
            let name = match body.rename.as_deref().map(str::trim).filter(|n| *n != name) {
                Some(to) => m.rename_skill(&name, to)?.name,
                None => name,
            };
            let current = m.skill(&name)?;
            let flags = (body.everywhere.is_some() || body.terminal.is_some()).then(|| SkillFlags {
                everywhere: body.everywhere.unwrap_or(current.everywhere),
                terminal: body.terminal.unwrap_or(current.terminal),
            });
            m.save_skill(&name, body.content.as_deref(), flags)
        })
        .await,
    )
}

async fn delete_skill(State(s): State<AppState>, Path(name): Path<String>) -> Response {
    match blocking(&s.manager, move |m| m.delete_skill(&name)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct FilePath {
    path: String,
}

async fn get_skill_file(State(s): State<AppState>, Path(name): Path<String>, Query(q): Query<FilePath>) -> Response {
    match blocking(&s.manager, move |m| m.skill_file(&name, &q.path).map(|content| (q.path, content))).await {
        Ok((path, content)) => Json(json!({ "path": path, "content": content })).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct SkillFile {
    path: String,
    content: String,
}

async fn put_skill_file(State(s): State<AppState>, Path(name): Path<String>, Json(body): Json<SkillFile>) -> Response {
    match blocking(&s.manager, move |m| m.save_skill_file(&name, &body.path, &body.content)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn skill_candidates(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.skill_candidates()).await)
}

#[derive(Deserialize)]
struct ImportSkill {
    origin: String,
    name: String,
    /// A pasta, quando o nome aparece em mais de uma pasta da mesma CLI.
    path: Option<String>,
    /// Nome na biblioteca, para importar sem trocar a que já existe.
    target: Option<String>,
}

async fn import_skill(State(s): State<AppState>, Json(body): Json<ImportSkill>) -> Response {
    match blocking(&s.manager, move |m| m.import_skill(&body.origin, &body.name, body.path.as_deref(), body.target.as_deref())).await {
        Ok(skill) => (StatusCode::CREATED, Json(skill)).into_response(),
        Err(e) => manager_error(e),
    }
}

// ---------------------------------------------------------------- terminal

async fn cli_links(State(s): State<AppState>) -> Response {
    match blocking(&s.manager, |m| m.cli_links()).await {
        Ok(links) => Json(json!({ "av": av_binary().map(|p| p.display().to_string()), "clis": links })).into_response(),
        Err(e) => manager_error(e),
    }
}

use av_core::cli_link::av_binary;

/// A conta do Claude Code (`?account=claude-work`); sem ela, a principal.
#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct AccountQuery {
    account: Option<String>,
}

fn links_response(links: av_core::manager::Result<Vec<av_core::cli_link::CliLink>>) -> Response {
    match links {
        Ok(links) => Json(json!({ "av": av_binary().map(|p| p.display().to_string()), "clis": links })).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn set_link(s: AppState, agent: String, account: Option<String>, on: bool) -> Response {
    let Ok(agent) = agent.parse::<AgentKind>() else {
        return error(StatusCode::NOT_FOUND, "agent desconhecido");
    };
    // Desligar não abre o `av`: sem ele no PATH, ainda dá para desfazer uma ligação antiga.
    let av = match av_binary() {
        Some(av) => av,
        None if !on => std::path::PathBuf::new(),
        None => return error(StatusCode::BAD_REQUEST, "o daemon não achou o `av`; instale-o para ligar as CLIs"),
    };
    links_response(blocking(&s.manager, move |m| m.set_cli_link(agent, account.as_deref(), on, &av)).await)
}

async fn set_skill(s: AppState, agent: String, account: Option<String>, on: bool) -> Response {
    let Ok(agent) = agent.parse::<AgentKind>() else {
        return error(StatusCode::NOT_FOUND, "agent desconhecido");
    };
    links_response(blocking(&s.manager, move |m| m.set_cli_skill(agent, account.as_deref(), on)).await)
}

async fn install_hooks(State(s): State<AppState>, Path(agent): Path<AgentKind>, Query(q): Query<AccountQuery>) -> Response {
    let Some(av) = av_binary() else {
        return error(StatusCode::BAD_REQUEST, "o daemon não achou o `av`");
    };
    let addr = s.addr.to_string();
    let db = s.system.db_path.clone();
    links_response(blocking(&s.manager, move |m| m.set_session_hooks(agent, q.account.as_deref(), Some((&av, &addr, &db)))).await)
}

async fn uninstall_hooks(State(s): State<AppState>, Path(agent): Path<AgentKind>, Query(q): Query<AccountQuery>) -> Response {
    links_response(blocking(&s.manager, move |m| m.set_session_hooks(agent, q.account.as_deref(), None)).await)
}

async fn install_skill(State(s): State<AppState>, Path(agent): Path<String>, Query(q): Query<AccountQuery>) -> Response {
    set_skill(s, agent, q.account, true).await
}

async fn uninstall_skill(State(s): State<AppState>, Path(agent): Path<String>, Query(q): Query<AccountQuery>) -> Response {
    set_skill(s, agent, q.account, false).await
}

async fn link_cli(State(s): State<AppState>, Path(agent): Path<String>, Query(q): Query<AccountQuery>) -> Response {
    set_link(s, agent, q.account, true).await
}

async fn unlink_cli(State(s): State<AppState>, Path(agent): Path<String>, Query(q): Query<AccountQuery>) -> Response {
    set_link(s, agent, q.account, false).await
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::http::{Method, Request, header};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use crate::{Config, TEST_TOKEN, router};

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
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// Baixar um executável e saber o que há no computador são só do token mestre.
    #[tokio::test]
    async fn o_assistente_ve_os_programas_e_so_o_token_mestre_instala_o_av() {
        let app = router(av_core::Manager::new(av_core::Store::in_memory().unwrap()).unwrap(), &Config::for_tests());
        let (status, tools) = call(&app, Method::GET, "/api/setup/tools", None).await;
        assert_eq!((status, tools["os"].as_str()), (200, Some(std::env::consts::OS)));
        // Os testes de outras rotas já chamam o `git` pelo nome.
        assert!(tools["git"]["path"].is_string() && tools["git"]["needs_restart"] == false, "{tools}");
        for uri in ["/api/setup/tools", "/api/hub/av"] {
            assert!(!crate::scopes::ROUTES.iter().any(|route| format!("{route:?}").contains(uri)), "{uri}");
        }
    }

    #[tokio::test]
    async fn skill_renomeia_e_le_e_grava_arquivos() {
        let dir = tempfile::tempdir().unwrap();
        let manager = av_core::Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        manager.set_skills_dir(dir.path().join("skills"));
        let app = router(manager, &Config::for_tests());
        let (status, _) = call(&app, Method::POST, "/api/skills", Some(json!({ "name": "revisar", "content": "---\ndescription: R.\n---\n" }))).await;
        assert_eq!(status, 201);

        let (status, _) = call(&app, Method::PUT, "/api/skills/revisar/file", Some(json!({ "path": "refs/guia.md", "content": "guia" }))).await;
        assert_eq!(status, 204);
        let (status, file) = call(&app, Method::GET, "/api/skills/revisar/file?path=refs/guia.md", None).await;
        assert_eq!((status, file["content"].as_str()), (200, Some("guia")));
        let (status, _) = call(&app, Method::GET, "/api/skills/revisar/file?path=../../fora", None).await;
        assert_eq!(status, 400);

        let (status, skill) = call(&app, Method::PUT, "/api/skills/revisar", Some(json!({ "rename": "revisar-pr", "terminal": true }))).await;
        assert_eq!(status, 200, "{skill}");
        assert_eq!((skill["name"].as_str(), skill["terminal"].as_bool()), (Some("revisar-pr"), Some(true)));
        assert_eq!(skill["files"], json!(["refs/guia.md"]));
        let (status, _) = call(&app, Method::GET, "/api/skills/revisar", None).await;
        assert_eq!(status, 404);
    }
}
