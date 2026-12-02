//! Jobs (decisão 0017): a lista, o detalhe e o cancelamento das operações em segundo plano. Quem inicia
//! um job é a rota do assunto (diário, benchmarks, sessões, uso), que responde `202` com ele
//! ([`accepted`]).
//!
//! - Cada job leva o escopo exigido para vê-lo (`Job::scope`); `None` é só do token mestre. A lista, o
//!   detalhe e o WebSocket filtram por [`visible`]: um token com escopo nunca vê um job que a rota de
//!   origem não deixaria ele iniciar.
//! - Cancelar é só do token mestre (sem linha em `scopes.rs`).

use av_core::jobs::Job;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use uuid::Uuid;

use super::{ApiResult, respond};
use crate::AppState;
use crate::scopes::Caller;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/jobs", get(list))
        .route("/api/jobs/{id}", get(detail))
        .route("/api/jobs/{id}/cancel", post(cancel))
}

/// Se quem chama alcança o job.
pub(crate) fn visible(caller: &Caller, job: &Job) -> bool {
    caller.is_master() || job.scope.as_deref().is_some_and(|scope| caller.has_scope(scope))
}

/// Resposta de uma rota que iniciou (ou já tinha em andamento) um job.
pub(crate) fn accepted(job: Job) -> Response {
    (StatusCode::ACCEPTED, Json(job)).into_response()
}

async fn list(State(s): State<AppState>, caller: Caller) -> Json<Vec<Job>> {
    Json(s.manager.jobs().into_iter().filter(|job| visible(&caller, job)).collect())
}

async fn detail(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult<Json<Job>> {
    let job = s.manager.job(id)?;
    if !visible(&caller, &job) {
        return Err(av_core::ManagerError::JobNotFound(id).into());
    }
    Ok(Json(job))
}

async fn cancel(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.cancel_job(id))
}
