//! Rotas dos serviços: configuração (no `Manager`, banco) e execução (`crate::service`, memória).
//! As respostas juntam a configuração ([`ServiceConfig`]) e o estado de execução ([`ServiceState`]).
//! Os perfis de linguagem (`av_core::service_profiles`) entram por três rotas: sugestões de serviço
//! (só sugerem; nada é salvo nem executado), os padrões de stack trace e a resolução de um símbolo de
//! stack trace num arquivo do projeto (conferido de novo aqui com as regras de `crate::files`).
//!
//! As rotas `/api/tasks/{id}/services*` (ADR 0037) rodam os mesmos serviços cadastrados na worktree de uma
//! tarefa isolada: a lista traz o estado da execução da tarefa, e subir, parar e o log valem só para ela. Como as
//! outras, mostram a configuração inteira só ao token mestre.
//!
//! **Quem tem `services:read` ou `services:control`** (ADR 0125) recebe o [`Summary`]: o nome e o estado. O comando, a pasta, o
//! ambiente, o endereço de saúde e o log não saem, nem dentro da mensagem de um erro ([`outcome`]). Cadastrar, mudar, apagar, preparar e
//! ver o log continuam só do mestre.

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
use crate::scopes::Caller;
use crate::service::{ServiceError, ServiceState, TaskPlace, run_id};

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
        .route("/api/tasks/{id}/services", get(list_task))
        .route("/api/tasks/{id}/services/{service}/start", post(task_start))
        .route("/api/tasks/{id}/services/{service}/stop", post(task_stop))
        .route("/api/tasks/{id}/services/{service}/restart", post(task_restart))
        .route("/api/tasks/{id}/services/{service}/ws", get(task_service_ws))
}

/// O que um token com escopo ou um plugin vê de um serviço.
#[derive(Serialize)]
struct Summary {
    id: Uuid,
    project_id: Uuid,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    task_id: Option<Uuid>,
    status: crate::service::ServiceStatus,
    exit_code: Option<i32>,
    port: Option<u16>,
    started_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// O serviço como quem chama pode vê-lo.
fn shown(caller: &Caller, config: ServiceConfig, state: ServiceState, task: Option<Uuid>) -> serde_json::Value {
    let value = if !caller.is_master() {
        let ServiceState { status, exit_code, port, started_at, .. } = state;
        serde_json::to_value(Summary { id: config.id, project_id: config.project_id, name: config.input.name, task_id: task, status, exit_code, port, started_at })
    } else if let Some(task_id) = task {
        serde_json::to_value(TaskServiceView { config, state, task_id })
    } else {
        serde_json::to_value(ServiceView { config, state })
    };
    value.unwrap_or_default()
}

/// A resposta de uma operação. O motivo de um serviço não abrir cita variáveis e pastas: só o mestre o lê.
fn outcome(caller: &Caller, config: ServiceConfig, done: Result<ServiceState, ServiceError>, task: Option<Uuid>) -> Response {
    match done {
        Ok(state) => Json(shown(caller, config, state, task)).into_response(),
        Err(ServiceError::Invalid(_) | ServiceError::Internal(_)) if !caller.is_master() => {
            error(StatusCode::UNPROCESSABLE_ENTITY, "o serviço não abriu: o motivo aparece ao subi-lo pelo app")
        }
        Err(e) => service_error(e),
    }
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

pub(super) fn service_error(e: ServiceError) -> Response {
    match e {
        ServiceError::Invalid(msg) => error(StatusCode::BAD_REQUEST, &msg),
        ServiceError::Conflict(msg) => error(StatusCode::CONFLICT, &msg),
        ServiceError::Internal(err) => {
            tracing::error!("falha no serviço: {err:#}");
            error(StatusCode::INTERNAL_SERVER_ERROR, &format!("falha no serviço: {err}"))
        }
    }
}

/// A exclusão bloqueia novas operações antes da leitura no banco. A operação continua se o
/// cliente fechar a conexão enquanto o PTY estiver sendo aberto ou encerrado.
pub(super) async fn lifecycle<F, Fut>(s: AppState, exclusive: bool, action: F) -> Response
where
    F: FnOnce(AppState) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Response> + Send + 'static,
{
    let result = tokio::spawn(async move {
        let services = s.services.clone();
        if exclusive {
            let _guard = services.lifecycle().write().await;
            action(s).await
        } else {
            let _guard = services.lifecycle().read().await;
            action(s).await
        }
    })
    .await;
    match result {
        Ok(response) => response,
        Err(e) => service_error(ServiceError::Internal(e.into())),
    }
}

async fn list_all(State(s): State<AppState>, caller: Caller) -> Response {
    match blocking(&s.manager, |m| m.services(None)).await {
        Ok(list) => Json(all(&s, &caller, list)).into_response(),
        Err(e) => manager_error(e),
    }
}

fn all(s: &AppState, caller: &Caller, list: Vec<ServiceConfig>) -> Vec<serde_json::Value> {
    list.into_iter().map(|config| { let state = s.services.state(config.id); shown(caller, config, state, None) }).collect()
}

async fn list_project(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> Response {
    match blocking(&s.manager, move |m| m.services(Some(id))).await {
        Ok(list) => Json(all(&s, &caller, list)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn get_one(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> Response {
    match blocking(&s.manager, move |m| m.service(id)).await {
        Ok(config) => {
            let state = s.services.state(config.id);
            Json(shown(&caller, config, state, None)).into_response()
        }
        Err(e) => manager_error(e),
    }
}

async fn create(State(s): State<AppState>, Path(id): Path<Uuid>, Json(input): Json<ServiceInput>) -> Response {
    lifecycle(s, false, move |s| async move {
        match blocking(&s.manager, move |m| m.create_service(id, input)).await {
            Ok(config) => (StatusCode::CREATED, Json(view(&s, config))).into_response(),
            Err(e) => manager_error(e),
        }
    })
    .await
}

/// Editar não reinicia: a configuração nova vale no próximo start.
async fn update(State(s): State<AppState>, Path(id): Path<Uuid>, Json(input): Json<ServiceInput>) -> Response {
    lifecycle(s, false, move |s| async move {
        match blocking(&s.manager, move |m| m.update_service(id, input)).await {
            Ok(config) => Json(view(&s, config)).into_response(),
            Err(e) => manager_error(e),
        }
    })
    .await
}

/// Para o processo (se roda) antes de apagar a configuração.
async fn delete(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    lifecycle(s, true, move |s| async move {
        if let Err(e) = blocking(&s.manager, move |m| m.service(id)).await {
            return manager_error(e);
        }
        if let Err(e) = s.services.stop_for_delete(id).await {
            return service_error(e);
        }
        match blocking(&s.manager, move |m| m.delete_service(id)).await {
            Ok(()) => {
                s.services.forget(id);
                StatusCode::NO_CONTENT.into_response()
            }
            Err(e) => manager_error(e),
        }
    })
    .await
}

async fn start(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> Response {
    run_action(s, caller, id, Run::Start).await
}

async fn restart(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> Response {
    run_action(s, caller, id, Run::Restart).await
}

/// Só a preparação: termina em `exited` com o código dela, sem subir o serviço.
async fn prepare(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> Response {
    run_action(s, caller, id, Run::Prepare).await
}

#[derive(Clone, Copy)]
enum Run {
    Start,
    Restart,
    Prepare,
}

async fn run_action(s: AppState, caller: Caller, id: Uuid, run: Run) -> Response {
    lifecycle(s, false, move |s| async move {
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
            Run::Start => s.services.start(&config, &dir, None).await,
            Run::Restart => s.services.restart(&config, &dir, None).await,
            Run::Prepare => s.services.prepare(&config, &dir).await,
        };
        outcome(&caller, config, started, None)
    })
    .await
}

async fn stop(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> Response {
    lifecycle(s, false, move |s| async move {
        let config = match blocking(&s.manager, move |m| m.service(id)).await {
            Ok(config) => config,
            Err(e) => return manager_error(e),
        };
        let state = s.services.stop(id).await;
        Json(shown(&caller, config, state, None)).into_response()
    })
    .await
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
    #[serde(default)]
    cwd: String,
}

#[derive(Serialize)]
struct Resolved {
    path: String,
}

/// Arquivo do projeto de um símbolo de stack trace (`{"path": "api/src/main/java/com/x/A.java"}`), ou
/// 404 (classe de biblioteca, por exemplo). O caminho achado pelo perfil ainda precisa abrir pelas
/// regras do editor de arquivos (sem links, fora de `.git`).
async fn resolve_source(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<ResolveQuery>) -> Response {
    if q.profile.len() > 64 || q.symbol.len() > 1024 || q.file.len() > 1024 || q.cwd.len() > 500 {
        return error(StatusCode::BAD_REQUEST, "consulta grande demais");
    }
    let found = blocking(&s.manager, move |m| {
        let root = m.project_path(id)?;
        let Some(path) = m.resolve_source(id, &q.cwd, &q.profile, &q.symbol, &q.file)? else {
            return Ok(None);
        };
        Ok(crate::files::regular_file_inside(&root, &path).then_some(path))
    })
    .await;
    match found {
        Ok(Some(path)) => Json(Resolved { path }).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "arquivo não encontrado no projeto"),
        Err(e) => manager_error(e),
    }
}

/// Um serviço do projeto com o estado da execução da tarefa.
#[derive(Serialize)]
struct TaskServiceView {
    #[serde(flatten)]
    config: ServiceConfig,
    #[serde(flatten)]
    state: ServiceState,
    task_id: Uuid,
}

async fn list_task(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> Response {
    match blocking(&s.manager, move |m| m.task_services(id)).await {
        Ok(found) => Json(
            found
                .services
                .into_iter()
                .map(|config| {
                    let state = s.services.state(run_id(config.id, Some(id)));
                    shown(&caller, config, state, Some(id))
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => manager_error(e),
    }
}

async fn task_start(State(s): State<AppState>, caller: Caller, Path((id, service)): Path<(Uuid, Uuid)>) -> Response {
    task_action(s, caller, id, service, Run::Start).await
}

async fn task_restart(State(s): State<AppState>, caller: Caller, Path((id, service)): Path<(Uuid, Uuid)>) -> Response {
    task_action(s, caller, id, service, Run::Restart).await
}

async fn task_stop(State(s): State<AppState>, caller: Caller, Path((id, service)): Path<(Uuid, Uuid)>) -> Response {
    lifecycle(s, false, move |s| async move {
        let config = match task_service(&s, id, service).await {
            Ok((config, ..)) => config,
            Err(e) => return manager_error(e),
        };
        let state = s.services.stop(run_id(service, Some(id))).await;
        Json(shown(&caller, config, state, Some(id))).into_response()
    })
    .await
}

/// O serviço `service` do projeto da tarefa, a pasta do projeto na worktree dela e os irmãos.
pub(crate) async fn task_service(s: &AppState, task: Uuid, service: Uuid) -> Result<(ServiceConfig, std::path::PathBuf, TaskPlace), av_core::ManagerError> {
    blocking(&s.manager, move |m| {
        let found = m.task_services(task)?;
        let siblings = found.services.iter().map(|c| (c.input.name.clone(), c.id)).collect();
        let config = found.services.into_iter().find(|c| c.id == service).ok_or(av_core::ManagerError::ServiceNotFound(service))?;
        Ok((config, found.root, TaskPlace { task, siblings }))
    })
    .await
}

async fn task_action(s: AppState, caller: Caller, id: Uuid, service: Uuid, run: Run) -> Response {
    lifecycle(s, false, move |s| async move {
        let (config, root, place) = match task_service(&s, id, service).await {
            Ok(found) => found,
            Err(e) => return manager_error(e),
        };
        let started = match run {
            Run::Restart => s.services.restart_for_task(&config, &root, &place, None).await,
            _ => s.services.start_for_task(&config, &root, &place, None).await,
        };
        outcome(&caller, config, started, Some(id))
    })
    .await
}

/// O log da execução da tarefa, com o protocolo de `/api/services/{id}/ws`.
async fn task_service_ws(State(s): State<AppState>, Path((id, service)): Path<(Uuid, Uuid)>, ws: WebSocketUpgrade) -> Response {
    if let Err(e) = task_service(&s, id, service).await {
        return manager_error(e);
    }
    match s.services.pty(run_id(service, Some(id))) {
        Some(pty) => ws.protocols([crate::WS_PROTOCOL]).on_upgrade(move |socket| pipe_pty(socket, pty)),
        None => error(StatusCode::CONFLICT, "o serviço ainda não rodou para esta tarefa"),
    }
}
