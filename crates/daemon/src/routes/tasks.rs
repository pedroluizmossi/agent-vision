//! Tarefas: lista, filtros, envio, ações, eventos, árvore, exportação, diff e worktree.

use av_core::{ManagerError, ProjectScope, SourceFilter, TaskFilter, TaskSpec};
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{BaseQuery, blocking, error, manager_error, respond};
use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/tasks", get(list_tasks).post(create_task))
        .route("/api/tasks/counts", get(task_counts))
        .route("/api/tasks/export.csv", get(export_tasks_csv))
        .route("/api/tasks/prune", post(prune_tasks))
        .route("/api/tasks/cancel-all", post(cancel_all))
        .route("/api/tasks/preview", post(preview_task))
        .route("/api/tasks/wait", post(wait_tasks))
        .route("/api/tasks/activity", get(task_activity))
        .route("/api/worktrees", get(worktrees))
        .route("/api/search", get(search))
        .route("/api/tasks/{id}", get(get_task).delete(delete_task))
        .route("/api/tasks/{id}/annotate", post(annotate_task))
        .route("/api/tasks/{id}/promote", post(promote_chat))
        .route("/api/tasks/{id}/events", get(task_events))
        .route("/api/tasks/{id}/export", get(export_task))
        .route("/api/tasks/{id}/tree", get(task_tree))
        .route("/api/tasks/{id}/cancel", post(cancel_task))
        .route("/api/tasks/{id}/start-now", post(start_now))
        .route("/api/tasks/{id}/retry", post(retry_task))
        .route("/api/tasks/{id}/messages", post(send_message))
        .route("/api/tasks/{id}/review", get(task_review))
        .route("/api/tasks/{id}/patch", get(task_patch))
        .route("/api/tasks/{id}/worktree/merge", post(merge_worktree))
        .route("/api/tasks/{id}/worktree/discard", post(discard_worktree))
        .route("/api/tasks/{id}/base", get(task_file_base))
}

#[derive(Deserialize)]
struct ListQuery {
    limit: Option<usize>,
    /// Id da última tarefa da página anterior.
    before: Option<Uuid>,
}

/// Filtros comuns da lista e da contagem, validados em [`FilterQuery::parse`] para que um
/// valor inválido responda com o mesmo JSON de erro das outras rotas.
#[derive(Deserialize, Default)]
struct FilterQuery {
    /// Id de um projeto, ou `none` para as tarefas fora de todos os projetos.
    project: Option<String>,
    agent: Option<String>,
    status: Option<String>,
    /// `true`: só as que aguardam revisão; `false`: sem elas.
    review: Option<String>,
    q: Option<String>,
    /// Data RFC 3339: esconde as tarefas paradas que terminaram antes dela.
    since: Option<String>,
    /// Só tarefas com esta etiqueta.
    label: Option<String>,
    /// Chats do painel: `true` só eles, `all` junto com as tarefas. Sem o parâmetro, ficam de fora.
    chat: Option<String>,
    /// `true`: só as tarefas principais (sem pai); `false`: só as subtarefas.
    roots: Option<String>,
    /// Provedor dos itens de origem (`github`, `azure_devops`); vale junto com `source_ids`.
    source: Option<String>,
    /// Ids dos itens de origem, separados por vírgula (até [`SOURCE_IDS`]).
    source_ids: Option<String>,
}

/// Quantos itens de origem um filtro aceita (a janela Work Items pede os da lista de uma vez).
const SOURCE_IDS: usize = 200;

impl FilterQuery {
    fn parse(self) -> Result<TaskFilter, ManagerError> {
        let invalid = |what: &str, value: &str| ManagerError::Invalid(format!("{what} inválido: {value}"));
        let project = match self.project.as_deref().filter(|p| !p.is_empty()) {
            None => None,
            Some("none") => Some(ProjectScope::Outside),
            Some(id) => Some(ProjectScope::Project(id.parse().map_err(|_| invalid("projeto", id))?)),
        };
        let parse = |value: Option<String>| value.filter(|v| !v.is_empty());
        Ok(TaskFilter {
            project,
            agent: parse(self.agent).map(|a| a.parse()).transpose().map_err(ManagerError::Invalid)?,
            status: parse(self.status).map(|s| s.parse()).transpose().map_err(ManagerError::Invalid)?,
            review: parse(self.review)
                .map(|r| r.parse::<bool>().map_err(|_| invalid("review", &r)))
                .transpose()?,
            text: parse(self.q),
            since: parse(self.since)
                .map(|d| {
                    chrono::DateTime::parse_from_rfc3339(&d)
                        .map(|d| d.to_utc())
                        .map_err(|_| invalid("since", &d))
                })
                .transpose()?,
            label: parse(self.label),
            chat: match parse(self.chat).as_deref() {
                None | Some("false") => Some(false),
                Some("true") => Some(true),
                Some("all") => None,
                Some(other) => return Err(invalid("chat", other)),
            },
            roots: parse(self.roots)
                .map(|r| r.parse::<bool>().map_err(|_| invalid("roots", &r)))
                .transpose()?,
            source: match (parse(self.source), parse(self.source_ids)) {
                (None, None) => None,
                (Some(provider), Some(ids)) => {
                    let ids: Vec<String> =
                        ids.split(',').map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned).collect();
                    if ids.is_empty() || ids.len() > SOURCE_IDS {
                        return Err(invalid("source_ids", &ids.len().to_string()));
                    }
                    Some(SourceFilter { provider: provider.parse().map_err(ManagerError::Invalid)?, ids })
                }
                _ => return Err(ManagerError::Invalid("source e source_ids vão juntos".into())),
            },
        })
    }
}

async fn list_tasks(
    State(s): State<AppState>,
    Query(q): Query<ListQuery>,
    Query(filter): Query<FilterQuery>,
) -> Response {
    let filter = match filter.parse() {
        Ok(f) => f,
        Err(e) => return manager_error(e),
    };
    let limit = q.limit.unwrap_or(200).min(1000);
    respond(blocking(&s.manager, move |m| m.list_tasks(limit, q.before, &filter)).await)
}

#[derive(Deserialize)]
struct CsvQuery {
    /// `,` (padrão) ou `;` (o do Excel em português, com vírgula decimal).
    sep: Option<String>,
    limit: Option<usize>,
}

/// As tarefas do filtro (mais recentes primeiro, até 5000) em CSV, como anexo.
async fn export_tasks_csv(State(s): State<AppState>, Query(q): Query<CsvQuery>, Query(filter): Query<FilterQuery>) -> Response {
    let filter = match filter.parse() {
        Ok(f) => f,
        Err(e) => return manager_error(e),
    };
    let sep = match q.sep.as_deref() {
        None | Some(",") => ',',
        Some(";") => ';',
        Some(other) => return error(StatusCode::BAD_REQUEST, &format!("separador inválido: {other}")),
    };
    let limit = q.limit.unwrap_or(5000).min(5000);
    let tasks = match blocking(&s.manager, move |m| m.list_tasks(limit, None, &filter)).await {
        Ok(tasks) => tasks,
        Err(e) => return manager_error(e),
    };
    let body = format!("\u{feff}{}", av_core::export::tasks_csv(&tasks, sep));
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"agent-vision-tarefas.csv\"".to_owned()),
        ],
        body,
    )
        .into_response()
}

async fn task_counts(State(s): State<AppState>, Query(q): Query<FilterQuery>) -> Response {
    match q.parse() {
        Ok(filter) => respond(blocking(&s.manager, move |m| m.task_counts(&filter)).await),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    limit: Option<usize>,
    project: Option<Uuid>,
}

async fn search(State(s): State<AppState>, Query(q): Query<SearchQuery>) -> Response {
    match blocking(&s.manager, move |m| m.search(&q.q, q.limit.unwrap_or(50), q.project)).await {
        Ok(results) => Json(results).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize, Default)]
struct CancelAllBody {
    project: Option<Uuid>,
}

async fn cancel_all(State(s): State<AppState>, Json(body): Json<CancelAllBody>) -> Response {
    match s.manager.cancel_all(body.project) {
        Ok(cancelled) => Json(json!({ "cancelled": cancelled })).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn worktrees(State(s): State<AppState>) -> Response {
    respond(s.manager.worktree_report().await)
}

#[derive(Deserialize)]
struct PruneBody {
    days: u32,
    #[serde(default)]
    include_review: bool,
    #[serde(default)]
    dry_run: bool,
}

async fn prune_tasks(State(s): State<AppState>, Json(body): Json<PruneBody>) -> Response {
    // Apaga muita coisa e compacta o banco: fora das threads do runtime.
    match blocking(&s.manager, move |m| m.prune(body.days, body.include_review, body.dry_run)).await {
        Ok(report) => Json(report).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct AnnotateBody {
    pinned: Option<bool>,
    notes: Option<String>,
    /// Substitui as etiquetas da tarefa.
    labels: Option<Vec<String>>,
}

/// Transforma um chat do painel numa tarefa comum (aparece no quadro e nas listas).
async fn promote_chat(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.promote_chat(id))
}

async fn annotate_task(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<AnnotateBody>) -> Response {
    respond(s.manager.annotate(id, body.pinned, body.notes, body.labels))
}

#[derive(Deserialize)]
struct WaitBody {
    ids: Vec<Uuid>,
    /// Quanto segurar a resposta, em segundos (até 300).
    #[serde(default = "default_wait")]
    timeout_secs: u64,
}

fn default_wait() -> u64 {
    30
}

/// Espera as tarefas pararem (ou o prazo) e devolve o estado delas: o `av wait` repete até acabar.
async fn wait_tasks(State(s): State<AppState>, Json(body): Json<WaitBody>) -> Response {
    if body.ids.is_empty() || body.ids.len() > 100 {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "informe de 1 a 100 tarefas"}))).into_response();
    }
    let timeout = std::time::Duration::from_secs(body.timeout_secs.min(300));
    respond(s.manager.wait_tasks(&body.ids, timeout).await)
}

async fn start_now(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.start_now(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn delete_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.delete_task(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn task_file_base(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<BaseQuery>) -> Response {
    respond(s.manager.task_file_base(id, q.path).await)
}

async fn task_activity(State(s): State<AppState>) -> Json<Vec<av_core::TaskActivity>> {
    Json(s.manager.activity())
}

async fn preview_task(State(s): State<AppState>, Json(spec): Json<TaskSpec>) -> Response {
    respond(s.manager.preview(spec))
}

async fn create_task(State(s): State<AppState>, Json(spec): Json<TaskSpec>) -> Response {
    match s.manager.submit(spec) {
        Ok(task) => (StatusCode::CREATED, Json(task)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn get_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.get_task(id))
}

/// A tarefa do usuário e todas as subtarefas delegadas a partir dela.
async fn task_tree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.tree(id))
}

#[derive(Deserialize)]
struct EventsQuery {
    after: Option<u64>,
    /// Só os últimos N eventos (ignora `after`).
    tail: Option<usize>,
}

#[derive(Deserialize)]
struct ExportQuery {
    #[serde(default = "yes")]
    tools: bool,
    #[serde(default)]
    thinking: bool,
}

fn yes() -> bool {
    true
}

/// A conversa em Markdown, como anexo `tarefa-<id curto>.md`.
async fn export_task(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<ExportQuery>) -> Response {
    let task = match s.manager.get_task(id) {
        Ok(task) => task,
        Err(e) => return manager_error(e),
    };
    let events = match s.manager.events(id, None) {
        Ok(events) => events,
        Err(e) => return manager_error(e),
    };
    let options = av_core::export::ExportOptions { tools: q.tools, thinking: q.thinking };
    let body = av_core::export::task_markdown(&task, &events, options);
    let name = format!("attachment; filename=\"tarefa-{}.md\"", &id.simple().to_string()[..8]);
    (
        [
            (axum::http::header::CONTENT_TYPE, "text/markdown; charset=utf-8".to_owned()),
            (axum::http::header::CONTENT_DISPOSITION, name),
        ],
        body,
    )
        .into_response()
}

async fn task_events(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<EventsQuery>,
) -> Response {
    match q.tail {
        Some(n) => respond(blocking(&s.manager, move |m| m.tail_events(id, n.min(1000))).await),
        None => respond(blocking(&s.manager, move |m| m.events(id, q.after)).await),
    }
}

async fn cancel_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.cancel(id) {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(e) => manager_error(e),
    }
}

async fn retry_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.retry(id) {
        Ok(task) => (StatusCode::CREATED, Json(task)).into_response(),
        Err(e) => manager_error(e),
    }
}

#[derive(Deserialize)]
struct MessageBody {
    text: String,
}

async fn send_message(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<MessageBody>,
) -> Response {
    match s.manager.send_message(id, body.text) {
        Ok(task) => (StatusCode::ACCEPTED, Json(task)).into_response(),
        Err(e) => manager_error(e),
    }
}

async fn task_review(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.task_review(id).await)
}

/// O diff da worktree como anexo `tarefa-<id curto>.patch`, para `git apply`.
async fn task_patch(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.task_patch(id).await {
        Ok(body) => (
            [
                (axum::http::header::CONTENT_TYPE, "text/x-diff; charset=utf-8".to_owned()),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"tarefa-{}.patch\"", &id.simple().to_string()[..8]),
                ),
            ],
            body,
        )
            .into_response(),
        Err(e) => manager_error(e),
    }
}

async fn merge_worktree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.merge_worktree(id).await)
}

async fn discard_worktree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.discard_worktree(id).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use av_core::integrations::Provider;

    fn source(provider: Option<&str>, ids: Option<&str>) -> Result<TaskFilter, ManagerError> {
        FilterQuery { source: provider.map(Into::into), source_ids: ids.map(Into::into), ..FilterQuery::default() }
            .parse()
    }

    #[test]
    fn filtro_por_item_de_origem() {
        let filter = source(Some("azure_devops"), Some("345, 346,,")).unwrap();
        assert_eq!(
            filter.source,
            Some(SourceFilter { provider: Provider::AzureDevops, ids: vec!["345".into(), "346".into()] })
        );
        assert_eq!(source(None, None).unwrap().source, None);
        assert!(source(Some("azure_devops"), None).is_err());
        assert!(source(Some("gitlab"), Some("1")).is_err());
        assert!(source(Some("github"), Some(",")).is_err());
        let many = (0..=SOURCE_IDS).map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        assert!(source(Some("github"), Some(&many)).is_err());
    }
}
