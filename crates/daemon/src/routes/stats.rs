//! Estatísticas: uso, ferramentas, horas, tarefas mais caras, presets, estimativa e etiquetas.

use av_core::AgentKind;
use av_core::store::{HistoryFilter, HistorySource, UsagePurge};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use super::{blocking, error, manager_error, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/stats/usage", get(usage_stats))
        .route("/api/projects/{id}/health", get(project_health))
        .route("/api/stats/usage/history", get(usage_history))
        .route("/api/stats/usage/export", get(usage_export))
        .route("/api/stats/usage/forecast", get(usage_forecast))
        // Sem entrada em scopes::ROUTES: exportar, recalcular ou apagar histórico requer o token mestre.
        .route("/api/stats/usage/purge", post(usage_purge))
        .route("/api/stats/usage/recalculate", post(usage_recalculate))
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
    from: Option<chrono::DateTime<chrono::Utc>>,
    to: Option<chrono::DateTime<chrono::Utc>>,
    project: Option<Uuid>,
    agent: Option<AgentKind>,
    model: Option<String>,
    preset: Option<Uuid>,
    result: Option<av_core::TaskStatus>,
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

#[derive(Deserialize)]
struct HealthQuery {
    /// Tamanho do período (padrão 30, máximo 183); o anterior tem o mesmo.
    days: Option<u32>,
    #[serde(default)]
    tz_offset: i32,
    #[serde(default)]
    cost: av_core::health::HealthCost,
}

async fn project_health(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<HealthQuery>) -> Response {
    respond(blocking(&s.manager, move |m| m.project_health(id, q.days.unwrap_or(30), q.tz_offset, q.cost)).await)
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
    if q.from.zip(q.to).is_some_and(|(from, to)| from >= to) {
        return error(StatusCode::BAD_REQUEST, "período de uso inválido");
    }
    let history = HistoryFilter {
        source: match (tasks, sessions) { (true, false) => HistorySource::Tasks, (false, true) => HistorySource::Sessions, _ => HistorySource::All },
        from: q.from.or_else(|| Some(usage_since(days, q.tz_offset))),
        to: q.to, project: q.project, agent: q.agent, model: q.model, preset: q.preset, result: q.result,
        tz_offset: Some(q.tz_offset), ..Default::default()
    };
    respond(blocking(&s.manager, move |m| {
        let mut rows = if tasks || sessions { m.durable_usage(&history)? } else { Vec::new() };
        if journal && q.from.is_none() && q.to.is_none() && history.project.is_none() && history.agent.is_none()
            && history.model.is_none() && history.preset.is_none() && history.result.is_none() {
            rows.extend(m.journal_usage(days, q.tz_offset)?);
        }
        Ok(rows)
    }).await)
}

async fn usage_forecast(State(s): State<AppState>, Query(q): Query<av_core::forecast::ForecastQuery>) -> Response {
    if q.budget.is_some_and(|b| !b.is_finite() || b < 0.0) {
        return error(StatusCode::BAD_REQUEST, "orçamento inválido");
    }
    respond(blocking(&s.manager, move |m| m.usage_forecast(&q)).await)
}

fn usage_since(days: u32, tz_offset: i32) -> chrono::DateTime<chrono::Utc> {
    let tz = chrono::TimeDelta::minutes(i64::from(tz_offset.clamp(-840, 840)));
    let local = (chrono::Utc::now() + tz).date_naive() - chrono::Days::new(u64::from(days.clamp(1, 366) - 1));
    local.and_hms_opt(0, 0, 0).expect("meia-noite existe").and_utc() - tz
}

async fn usage_history(State(s): State<AppState>, Query(q): Query<HistoryFilter>) -> Response {
    if q.from.zip(q.to).is_some_and(|(from, to)| from >= to) {
        return error(StatusCode::BAD_REQUEST, "período de uso inválido");
    }
    respond(blocking(&s.manager, move |m| m.usage_history(&q)).await)
}

async fn usage_export(State(s): State<AppState>, Query(q): Query<HistoryFilter>) -> Response {
    let sep = q.sep.unwrap_or(',');
    if !matches!(sep, ',' | ';') || q.from.zip(q.to).is_some_and(|(from, to)| from >= to) {
        return error(StatusCode::BAD_REQUEST, "período ou separador de CSV inválido");
    }
    match blocking(&s.manager, move |m| m.usage_export(&q, sep)).await {
        Ok(csv) => ([
            (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (axum::http::header::CONTENT_DISPOSITION, "attachment; filename=\"uso.csv\""),
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ], csv).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn usage_purge(State(s): State<AppState>, Json(purge): Json<UsagePurge>) -> Response {
    if !purge.confirm || purge.from >= purge.to {
        return error(StatusCode::BAD_REQUEST, "confirme o escopo e informe um período válido");
    }
    respond(blocking(&s.manager, move |m| m.purge_usage(&purge)).await)
}

#[derive(Deserialize)]
struct UsageRecalculateRequest {
    confirm: bool,
}

async fn usage_recalculate(State(s): State<AppState>, Json(body): Json<UsageRecalculateRequest>) -> Response {
    if !body.confirm {
        return error(StatusCode::BAD_REQUEST, "confirme o recálculo do histórico de uso");
    }
    // Num job (`usage.recalculate`, decisão 0017): reprecifica o histórico inteiro.
    let manager = s.manager.clone();
    super::jobs::accepted(s.manager.start_job(av_core::jobs::JobSpec::new("usage.recalculate", ""), move |_| async move {
        let result = blocking(&manager, |m| m.recalculate_usage()).await?;
        Ok(serde_json::to_value(result).ok())
    }))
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
