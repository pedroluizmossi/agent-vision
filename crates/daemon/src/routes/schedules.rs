//! Rotas dos agendamentos (ADR 0034). As regras ficam no core (`av_core::schedules`, `manager/schedules.rs`); o
//! relógio, em [`crate::scheduler`].
//!
//! - **Só o token mestre** (sem linha em `scopes.rs`): um agendamento abre tarefas e execuções de bots sozinho.
//! - `POST /api/schedules/preview` (corpo `{ recurrence }`) devolve as próximas [`PREVIEW_COUNT`] datas pela hora do
//!   computador, sem gravar nada, para a tela mostrar "próximas execuções" enquanto o usuário edita.
//! - `GET /api/schedules/agenda?days=N` (1 a [`MAX_AGENDA_DAYS`], padrão 7) devolve as execuções dos agendamentos
//!   ligados nos próximos N dias, para a linha do tempo da Agenda.

use av_core::ManagerError;
use av_core::schedules::{AgendaEntry, MAX_AGENDA_DAYS, PREVIEW_COUNT, Recurrence, Schedule, ScheduleInput};
use av_core::Task;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use uuid::Uuid;

use super::{ApiResult, blocking};
use crate::AppState;

/// Execuções listadas quando o pedido não diz quantas.
const DEFAULT_RUNS: usize = 50;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/schedules", get(list).post(create))
        .route("/api/schedules/preview", post(preview))
        .route("/api/schedules/agenda", get(agenda))
        .route("/api/schedules/{id}", get(detail).put(update).delete(remove))
        .route("/api/schedules/{id}/run", post(run_now))
        .route("/api/schedules/{id}/runs", get(runs))
}

async fn list(State(s): State<AppState>) -> ApiResult<Json<Vec<Schedule>>> {
    Ok(Json(blocking(&s.manager, |m| m.schedules()).await?))
}

async fn create(State(s): State<AppState>, Json(input): Json<ScheduleInput>) -> ApiResult {
    let schedule = blocking(&s.manager, move |m| m.save_schedule(None, input)).await?;
    Ok((StatusCode::CREATED, Json(schedule)).into_response())
}

async fn detail(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Json<Schedule>> {
    Ok(Json(blocking(&s.manager, move |m| m.schedule(id)).await?))
}

async fn update(State(s): State<AppState>, Path(id): Path<Uuid>, Json(input): Json<ScheduleInput>) -> ApiResult<Json<Schedule>> {
    Ok(Json(blocking(&s.manager, move |m| m.save_schedule(Some(id), input)).await?))
}

async fn remove(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    blocking(&s.manager, move |m| m.delete_schedule(id)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// "Rodar agora": abre a execução já e devolve a tarefa, ou a execução de workflow no alvo `workflow` (`201`).
async fn run_now(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    let opened = blocking(&s.manager, move |m| m.run_schedule_now(id)).await?;
    Ok((StatusCode::CREATED, Json(opened)).into_response())
}

#[derive(Deserialize)]
struct RunsQuery {
    #[serde(default)]
    limit: Option<usize>,
}

async fn runs(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<RunsQuery>) -> ApiResult<Json<Vec<Task>>> {
    let limit = q.limit.unwrap_or(DEFAULT_RUNS);
    Ok(Json(blocking(&s.manager, move |m| m.schedule_runs(id, limit)).await?))
}

#[derive(Deserialize)]
struct PreviewBody {
    recurrence: Recurrence,
}

/// As próximas datas da recorrência a partir de agora; a recorrência inválida é `400` com o motivo.
async fn preview(Json(body): Json<PreviewBody>) -> ApiResult<Json<Vec<DateTime<Utc>>>> {
    let recurrence = body.recurrence.normalized().map_err(ManagerError::Invalid)?;
    Ok(Json(av_core::schedules::upcoming(&recurrence, Utc::now(), &chrono::Local, PREVIEW_COUNT)))
}

#[derive(Deserialize)]
struct AgendaQuery {
    days: Option<u32>,
}

async fn agenda(State(s): State<AppState>, Query(query): Query<AgendaQuery>) -> ApiResult<Json<Vec<AgendaEntry>>> {
    let days = query.days.unwrap_or(7);
    if !(1..=MAX_AGENDA_DAYS).contains(&days) {
        return Err(ManagerError::Invalid(format!("a agenda vai de 1 a {MAX_AGENDA_DAYS} dias")).into());
    }
    let schedules = blocking(&s.manager, |m| m.schedules()).await?;
    let until = Utc::now() + chrono::Duration::days(i64::from(days));
    Ok(Json(av_core::schedules::agenda(&schedules, until, &chrono::Local)))
}

#[cfg(test)]
mod tests {
    use av_core::{Manager, Store};
    use axum::Router;
    use axum::http::{Method, Request, header};
    use serde_json::{Value, json};
    use tower::ServiceExt;
    use uuid::Uuid;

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

    #[tokio::test]
    async fn previa_cadastro_e_erros_dos_agendamentos() {
        let manager = Manager::new(Store::in_memory().unwrap()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let project = manager.add_project(dir.path().to_str().unwrap(), Some("Portal".into())).unwrap();
        let app = router(manager, &Config::for_tests());

        let (status, next) = call(&app, Method::POST, "/api/schedules/preview", Some(json!({ "recurrence": { "every": "daily", "time": "09:00", "weekdays": [1, 2, 3, 4, 5] } }))).await;
        assert_eq!(status, 200);
        assert_eq!(next.as_array().unwrap().len(), 5);
        let (status, body) = call(&app, Method::POST, "/api/schedules/preview", Some(json!({ "recurrence": { "every": "interval", "minutes": 5 } }))).await;
        assert_eq!((status, body["code"].as_str()), (400, Some("invalid")));

        let input = json!({
            "name": "Relatório", "recurrence": { "every": "interval", "minutes": 60 },
            "target": { "kind": "task", "project_id": project.id, "prompt": "Resuma o dia." },
        });
        let (status, created) = call(&app, Method::POST, "/api/schedules", Some(input.clone())).await;
        assert_eq!(status, 201, "{created}");
        assert_eq!(created["enabled"], true);
        assert!(created["next_run"].is_string());
        let id = created["id"].as_str().unwrap().to_owned();
        let (status, list) = call(&app, Method::GET, "/api/schedules", None).await;
        assert_eq!((status, list.as_array().unwrap().len()), (200, 1));
        // A agenda de um dia: de hora em hora, 24 execuções (a primeira é a `next_run`).
        let (status, agenda) = call(&app, Method::GET, "/api/schedules/agenda?days=1", None).await;
        assert_eq!(status, 200, "{agenda}");
        let entries = agenda.as_array().unwrap();
        assert_eq!(entries.len(), 24);
        assert_eq!(entries[0]["at"], created["next_run"]);
        assert!(entries.iter().all(|e| e["schedule_id"] == created["id"]));
        let (status, body) = call(&app, Method::GET, "/api/schedules/agenda?days=40", None).await;
        assert_eq!((status, body["code"].as_str()), (400, Some("invalid")));
        let mut off = input.clone();
        off["enabled"] = json!(false);
        let (status, edited) = call(&app, Method::PUT, &format!("/api/schedules/{id}"), Some(off)).await;
        assert_eq!((status, edited["enabled"].clone(), edited["next_run"].clone()), (200, json!(false), Value::Null));
        let (_, agenda) = call(&app, Method::GET, "/api/schedules/agenda", None).await;
        assert_eq!(agenda, json!([]), "desligado não entra na agenda");
        let (status, runs) = call(&app, Method::GET, &format!("/api/schedules/{id}/runs"), None).await;
        assert_eq!((status, runs), (200, json!([])));

        let missing = Uuid::new_v4();
        let (status, body) = call(&app, Method::GET, &format!("/api/schedules/{missing}"), None).await;
        assert_eq!((status, body["code"].as_str()), (404, Some("schedule_not_found")));
        let (status, body) = call(&app, Method::POST, &format!("/api/schedules/{missing}/run"), None).await;
        assert_eq!((status, body["code"].as_str()), (404, Some("schedule_not_found")));
        let no_project = json!({ "name": "X", "recurrence": { "every": "interval", "minutes": 60 }, "target": { "kind": "task", "project_id": missing, "prompt": "oi" } });
        let (status, body) = call(&app, Method::POST, "/api/schedules", Some(no_project)).await;
        assert_eq!((status, body["code"].as_str()), (404, Some("project_not_found")));

        let (status, _) = call(&app, Method::DELETE, &format!("/api/schedules/{id}"), None).await;
        assert_eq!(status, 204);
        let (_, system) = call(&app, Method::GET, "/api/system", None).await;
        assert_eq!(system["schedules_enabled"], false, "os testes não sobem o relógio");
    }
}
