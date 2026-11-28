//! Rotas dos serviços: configuração (no `Manager`, banco) e execução (`crate::service`, memória).
//! As respostas juntam a configuração ([`ServiceConfig`]) e o estado de execução ([`ServiceState`]).
//! Os perfis de linguagem (`av_core::service_profiles`) entram por três rotas: sugestões de serviço
//! (só sugerem; nada é salvo nem executado), os padrões de stack trace e a resolução de um símbolo de
//! stack trace num arquivo do projeto (conferido de novo aqui com as regras de `crate::files`).

use av_core::{ServiceConfig, ServiceInput};
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::terminals::pipe_pty;
use super::{blocking, error, manager_error};
use crate::AppState;
use crate::service::{ServiceError, ServiceState};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/services", get(list_all))
        .route("/api/projects/{id}/services", get(list_project).post(create))
        .route("/api/services/{id}", get(get_one).put(update).delete(delete))
        .route("/api/services/{id}/start", post(start))
        .route("/api/services/{id}/stop", post(stop))
        .route("/api/services/{id}/restart", post(restart))
        .route("/api/services/{id}/prepare", post(prepare))
        .route("/api/services/{id}/ws", get(service_ws))
        .route("/api/projects/{id}/services/suggestions", get(suggestions))
        .route("/api/projects/{id}/resolve-source", get(resolve_source))
        .route("/api/service-profiles", get(profiles))
}

/// Configuração e estado de execução num objeto só.
#[derive(Serialize)]
struct ServiceView {
    #[serde(flatten)]
    config: ServiceConfig,
    #[serde(flatten)]
    state: ServiceState,
}

fn view(s: &AppState, config: ServiceConfig) -> ServiceView {
    let state = s.services.state(config.id);
    ServiceView { config, state }
}

fn service_error(e: ServiceError) -> Response {
    match e {
        ServiceError::Invalid(msg) => error(StatusCode::BAD_REQUEST, &msg),
        ServiceError::Conflict(msg) => error(StatusCode::CONFLICT, &msg),
        ServiceError::Internal(err) => {
            tracing::error!("falha no serviço: {err:#}");
            error(StatusCode::INTERNAL_SERVER_ERROR, &format!("falha no serviço: {err}"))
        }
    }
}

async fn list_all(State(s): State<AppState>) -> Response {
    match blocking(&s.manager, |m| m.services(None)).await {
        Ok(list) => Json(list.into_iter().map(|c| view(&s, c)).collect::<Vec<_>>()).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn list_project(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match blocking(&s.manager, move |m| m.services(Some(id))).await {
        Ok(list) => Json(list.into_iter().map(|c| view(&s, c)).collect::<Vec<_>>()).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn get_one(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match blocking(&s.manager, move |m| m.service(id)).await {
        Ok(config) => Json(view(&s, config)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn create(State(s): State<AppState>, Path(id): Path<Uuid>, Json(input): Json<ServiceInput>) -> Response {
    match blocking(&s.manager, move |m| m.create_service(id, input)).await {
        Ok(config) => (StatusCode::CREATED, Json(view(&s, config))).into_response(),
        Err(e) => manager_error(e),
    }
}

/// Editar não reinicia: a configuração nova vale no próximo start.
async fn update(State(s): State<AppState>, Path(id): Path<Uuid>, Json(input): Json<ServiceInput>) -> Response {
    match blocking(&s.manager, move |m| m.update_service(id, input)).await {
        Ok(config) => Json(view(&s, config)).into_response(),
        Err(e) => manager_error(e),
    }
}

/// Para o processo (se roda) antes de apagar a configuração.
async fn delete(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    if let Err(e) = blocking(&s.manager, move |m| m.service(id)).await {
        return manager_error(e);
    }
    s.services.remove(id).await;
    match blocking(&s.manager, move |m| m.delete_service(id)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn start(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    run_action(s, id, Run::Start).await
}

async fn restart(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    run_action(s, id, Run::Restart).await
}

/// Só a preparação: termina em `exited` com o código dela, sem subir o serviço.
async fn prepare(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    run_action(s, id, Run::Prepare).await
}

#[derive(Clone, Copy)]
enum Run {
    Start,
    Restart,
    Prepare,
}

async fn run_action(s: AppState, id: Uuid, run: Run) -> Response {
    let found = blocking(&s.manager, move |m| {
        let config = m.service(id)?;
        let dir = m.project_path(config.project_id)?;
        Ok((config, dir))
    })
    .await;
    let (config, dir) = match found {
        Ok(found) => found,
        Err(e) => return manager_error(e),
    };
    let started = match run {
        Run::Start => s.services.start(&config, &dir).await,
        Run::Restart => s.services.restart(&config, &dir).await,
        Run::Prepare => s.services.prepare(&config, &dir).await,
    };
    match started {
        Ok(state) => Json(ServiceView { config, state }).into_response(),
        Err(e) => service_error(e),
    }
}

async fn stop(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    let config = match blocking(&s.manager, move |m| m.service(id)).await {
        Ok(config) => config,
        Err(e) => return manager_error(e),
    };
    let state = s.services.stop(id).await;
    Json(ServiceView { config, state }).into_response()
}

/// Mesmo protocolo de `/api/terminals/{id}/ws`, na execução atual (ou na última, já terminada).
async fn service_ws(State(s): State<AppState>, Path(id): Path<Uuid>, ws: WebSocketUpgrade) -> Response {
    if let Err(e) = blocking(&s.manager, move |m| m.service(id)).await {
        return manager_error(e);
    }
    match s.services.pty(id) {
        Some(pty) => ws.protocols([crate::WS_PROTOCOL]).on_upgrade(move |socket| pipe_pty(socket, pty)),
        None => error(StatusCode::CONFLICT, "o serviço ainda não rodou desde que o daemon subiu"),
    }
}

/// Sugestões dos perfis de linguagem para o projeto, menos as já cadastradas.
async fn suggestions(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match blocking(&s.manager, move |m| m.service_suggestions(id)).await {
        Ok(list) => Json(list).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn profiles() -> Response {
    Json(av_core::service_profiles::profiles_info()).into_response()
}

#[derive(Deserialize)]
struct ResolveQuery {
    profile: String,
    symbol: String,
    file: String,
}

#[derive(Serialize)]
struct Resolved {
    path: String,
}

/// Arquivo do projeto de um símbolo de stack trace (`{"path": "api/src/main/java/com/x/A.java"}`), ou
/// 404 (classe de biblioteca, por exemplo). O caminho achado pelo perfil ainda precisa abrir pelas
/// regras do editor de arquivos (sem links, fora de `.git`) e ficar dentro da pasta canonicalizada.
async fn resolve_source(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<ResolveQuery>) -> Response {
    if q.profile.len() > 64 || q.symbol.len() > 300 || q.file.len() > 120 {
        return error(StatusCode::BAD_REQUEST, "consulta grande demais");
    }
    let found = blocking(&s.manager, move |m| {
        let root = m.project_path(id)?;
        let Some(path) = m.resolve_source(id, &q.profile, &q.symbol, &q.file)? else {
            return Ok(None);
        };
        let inside = root
            .canonicalize()
            .ok()
            .zip(root.join(&path).canonicalize().ok())
            .is_some_and(|(root, file)| file.starts_with(root));
        Ok((inside && crate::files::regular_file_inside(&root, &path)).then_some(path))
    })
    .await;
    match found {
        Ok(Some(path)) => Json(Resolved { path }).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "arquivo não encontrado no projeto"),
        Err(e) => manager_error(e),
    }
}
