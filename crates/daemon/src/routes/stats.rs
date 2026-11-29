//! Estatísticas: uso, ferramentas, horas, tarefas mais caras, presets, estimativa e etiquetas.

use av_core::AgentKind;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use super::{blocking, error, manager_error, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/stats/usage", get(usage_stats))
        .route("/api/stats/tools", get(tool_stats))
        .route("/api/stats/hours", get(hour_stats))
        .route("/api/stats/top-tasks", get(top_task_stats))
        .route("/api/stats/presets", get(preset_stats))
        .route("/api/stats/estimate", get(estimate_stats))
        .route("/api/labels", get(labels))
}

#[derive(Deserialize)]
struct UsageQuery {
    /// Quantos dias, contando hoje (padrão 30, máximo 366).
    days: Option<u32>,
    /// Minutos do fuso do cliente em relação ao UTC (UTC-3 = -180).
    #[serde(default)]
    tz_offset: i32,
    /// `tasks` (padrão), `sessions`, `journal` ou `all`; `GET /api/stats/usage`, `/hours` e `/tools` usam
    /// (o diário só aparece no uso: ele não tem horas nem ferramentas).
    #[serde(default)]
    source: Option<String>,
    /// Quantas linhas (`GET /api/stats/top-tasks`; padrão 5, máximo 50).
    limit: Option<usize>,
}

/// Quais origens a query pede: (tarefas, sessões, diário); `None` numa origem desconhecida.
fn usage_sources(source: Option<&str>) -> Option<(bool, bool, bool)> {
    match source.unwrap_or("tasks") {
        "tasks" => Some((true, false, false)),
        "sessions" => Some((false, true, false)),
        "journal" => Some((false, false, true)),
        "all" => Some((true, true, true)),
        _ => None,
    }
}

fn unknown_source(source: Option<&str>) -> Response {
    error(StatusCode::BAD_REQUEST, &format!("origem desconhecida: {} (use tasks, sessions, journal ou all)", source.unwrap_or_default()))
}

async fn hour_stats(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    let Some((tasks, sessions, _)) = usage_sources(q.source.as_deref()) else {
        return unknown_source(q.source.as_deref());
    };
    respond(blocking(&s.manager, move |m| m.hour_activity(q.days.unwrap_or(30), q.tz_offset, tasks, sessions)).await)
}

async fn top_task_stats(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.costliest_tasks(q.days.unwrap_or(30), q.tz_offset, q.limit.unwrap_or(5))).await)
}

async fn tool_stats(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    let Some((tasks, sessions, _)) = usage_sources(q.source.as_deref()) else {
        return unknown_source(q.source.as_deref());
    };
    respond(blocking(&s.manager, move |m| m.tool_usage(q.days.unwrap_or(30), tasks, sessions)).await)
}

async fn preset_stats(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.preset_usage(q.days.unwrap_or(30))).await)
}

async fn usage_stats(State(s): State<AppState>, Query(q): Query<UsageQuery>) -> Response {
    let days = q.days.unwrap_or(30);
    let Some((tasks, sessions, journal)) = usage_sources(q.source.as_deref()) else {
        return unknown_source(q.source.as_deref());
    };
    let mut rows = Vec::new();
    if tasks {
        match blocking(&s.manager, move |m| m.usage(days, q.tz_offset)).await {
            Ok(list) => rows.extend(list),
            Err(e) => return manager_error(e),
        }
    }
    if sessions {
        match s.manager.session_usage(days, q.tz_offset).await {
            Ok(list) => rows.extend(list),
            Err(e) => return manager_error(e),
        }
    }
    if journal {
        match blocking(&s.manager, move |m| m.journal_usage(days, q.tz_offset)).await {
            Ok(list) => rows.extend(list),
            Err(e) => return manager_error(e),
        }
    }
    Json(rows).into_response()
}

/// Parâmetros de `GET /api/stats/estimate`; vazios não filtram.
#[derive(Deserialize)]
struct EstimateParams {
    agent: Option<AgentKind>,
    model: Option<String>,
    preset_id: Option<Uuid>,
    project: Option<Uuid>,
}

/// Custo e duração típicos das tarefas parecidas já terminadas.
async fn estimate_stats(State(s): State<AppState>, Query(q): Query<EstimateParams>) -> Response {
    let query = av_core::manager::EstimateQuery { agent: q.agent, model: q.model, preset_id: q.preset_id, project: q.project };
    respond(blocking(&s.manager, move |m| m.estimate(&query)).await)
}

/// Etiquetas em uso, com quantas tarefas têm cada uma.
async fn labels(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.labels()).await)
}
