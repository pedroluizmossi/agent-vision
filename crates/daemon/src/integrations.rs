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

use crate::{AppState, error, manager_error};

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
}

pub(crate) async fn work_items(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<WorkItemsQuery>,
) -> Response {
    let (path, settings) = match context(&s, id) {
        Ok(context) => context,
        Err(response) => return *response,
    };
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
