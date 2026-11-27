//! Rotas das integrações: configuração (tela de configurações) e itens de trabalho dos projetos
//! (issues do GitHub, work items do Azure DevOps).

use std::path::PathBuf;

use av_core::integrations::{IntegrationError, IntegrationSettings, Provider};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::routes::{error, manager_error, respond};

#[derive(Deserialize)]
pub(crate) struct GithubStatusQuery {
    #[serde(default)]
    refresh: bool,
}

pub(crate) async fn github_status(State(s): State<AppState>, Query(q): Query<GithubStatusQuery>) -> Response {
    respond(s.manager.github_status(q.refresh).await)
}

/// Pasta do projeto, ou a resposta de erro pronta.
fn project_path(s: &AppState, id: Uuid) -> Result<PathBuf, Box<Response>> {
    let projects = s.manager.projects().map_err(|e| Box::new(manager_error(e)))?;
    projects
        .into_iter()
        .find(|p| p.id == id)
        .map(|p| PathBuf::from(p.path))
        .ok_or_else(|| Box::new(error(StatusCode::NOT_FOUND, &format!("projeto não encontrado: {id}"))))
}

/// Pasta do projeto e configuração atual.
fn context(s: &AppState, id: Uuid) -> Result<(PathBuf, IntegrationSettings), Box<Response>> {
    let path = project_path(s, id)?;
    let settings = s.manager.integration_settings().map_err(|e| Box::new(manager_error(e)))?;
    Ok((path, settings))
}

fn integration_error(e: IntegrationError) -> Response {
    let status = match &e {
        IntegrationError::NotConfigured(_) | IntegrationError::Missing(..) | IntegrationError::Invalid(_) => {
            StatusCode::BAD_REQUEST
        }
        IntegrationError::NotFound(_) => StatusCode::NOT_FOUND,
        // A CLI respondeu com erro: sem login, sem acesso ou fora do ar.
        IntegrationError::Cli(_) => StatusCode::BAD_GATEWAY,
        IntegrationError::Other(_) => {
            tracing::error!("erro na integração: {e}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    error(status, &e.to_string())
}

/// Configuração salva e onde estão `gh` e `az`.
pub(crate) async fn get_settings(State(s): State<AppState>) -> Response {
    match s.manager.integration_settings() {
        Ok(settings) => Json(json!({ "settings": settings, "clis": s.integrations.status() })).into_response(),
        Err(e) => manager_error(e),
    }
}

pub(crate) async fn save_settings(State(s): State<AppState>, Json(settings): Json<IntegrationSettings>) -> Response {
    match s.manager.save_integration_settings(settings) {
        Ok(saved) => Json(saved).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
pub(crate) struct TestBody {
    provider: Provider,
    /// A configuração da tela, ainda não salva.
    settings: IntegrationSettings,
}

pub(crate) async fn test_connection(State(s): State<AppState>, Json(body): Json<TestBody>) -> Response {
    match s.integrations.test(body.provider, body.settings).await {
        Ok(result) => Json(result).into_response(),
        Err(e) => integration_error(e),
    }
}

/// Fontes de itens que valem para o projeto (pode haver GitHub e Azure DevOps juntos).
pub(crate) async fn project_sources(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    let (path, settings) = match context(&s, id) {
        Ok(context) => context,
        Err(response) => return *response,
    };
    match s.integrations.sources(path, &settings).await {
        Ok(sources) => Json(sources).into_response(),
        Err(e) => integration_error(e),
    }
}

#[derive(Deserialize)]
pub(crate) struct WorkItemsQuery {
    provider: Provider,
    q: Option<String>,
    /// Ignora a lista guardada (1 minuto) e consulta a CLI de novo.
    #[serde(default)]
    refresh: bool,
    /// Troca, só nesta consulta, o "atribuídos a mim" da configuração (janela Work Items).
    mine: Option<bool>,
    /// Troca, só nesta consulta, o "sprint atual" do Azure DevOps (precisa do time configurado).
    sprint: Option<bool>,
}

pub(crate) async fn work_items(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<WorkItemsQuery>,
) -> Response {
    let (path, mut settings) = match context(&s, id) {
        Ok(context) => context,
        Err(response) => return *response,
    };
    if let Some(mine) = q.mine {
        settings.github.assigned_to_me = mine;
        settings.azure_devops.assigned_to_me = mine;
    }
    if let Some(sprint) = q.sprint {
        if sprint && settings.azure_devops.team.trim().is_empty() {
            return error(StatusCode::BAD_REQUEST, "a sprint atual depende do time (Configurações → Integrações)");
        }
        settings.azure_devops.current_sprint = sprint;
    }
    match s.integrations.list(path, q.provider, &settings, q.q.as_deref(), q.refresh).await {
        Ok(items) => Json(items).into_response(),
        Err(e) => integration_error(e),
    }
}

#[derive(Deserialize)]
pub(crate) struct ProviderQuery {
    provider: Provider,
}

pub(crate) async fn work_item(
    State(s): State<AppState>,
    Path((id, item)): Path<(Uuid, String)>,
    Query(q): Query<ProviderQuery>,
) -> Response {
    let (path, settings) = match context(&s, id) {
        Ok(context) => context,
        Err(response) => return *response,
    };
    match s.integrations.get(path, q.provider, &settings, &item).await {
        Ok(item) => Json(item).into_response(),
        Err(e) => integration_error(e),
    }
}

#[derive(Deserialize)]
pub(crate) struct CommentBody {
    body: String,
}

/// Comenta na issue ou work item de onde a tarefa saiu (o resultado, editado pelo usuário).
pub(crate) async fn comment_on_source(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<CommentBody>,
) -> Response {
    let task = match s.manager.get_task(id) {
        Ok(task) => task,
        Err(e) => return manager_error(e),
    };
    let Some(source) = task.spec.source.clone() else {
        return error(StatusCode::BAD_REQUEST, "a tarefa não saiu de uma issue nem de um work item");
    };
    let settings = match s.manager.integration_settings() {
        Ok(settings) => settings,
        Err(e) => return manager_error(e),
    };
    // A fonte vale para a pasta do projeto: a mesma regra de quando o item foi escolhido.
    let path = PathBuf::from(&task.spec.cwd);
    match s.integrations.comment(path, source.provider, &settings, &source.id, &body.body).await {
        Ok(()) => Json(json!({ "ok": true, "url": source.url })).into_response(),
        Err(e) => integration_error(e),
    }
}
