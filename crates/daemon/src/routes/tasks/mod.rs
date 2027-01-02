//! Tarefas: lista, filtros, envio, ações, eventos, árvore, exportação, diff e worktree.

use std::collections::BTreeMap;

use av_core::{ManagerError, SubmitOptions, TaskSpec};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{ApiResult, blocking, download, error, respond};
use crate::AppState;
use crate::scopes::{Caller, forbidden};

mod attachments;
mod brief;
mod guards;
mod list;
mod turns;
mod worktree;

pub(super) use list::project_scope;
pub(crate) use guards::{origin_meta, plugin_task_limits};
use guards::check_meta_keys;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/tasks", get(list::list_tasks).post(create_task))
        .route("/api/tasks/resolve/prefix", get(list::resolve_task_prefix))
        .route("/api/tasks/dashboard", get(list::dashboard_tasks))
        .route("/api/tasks/counts", get(list::task_counts))
        .route("/api/tasks/export.csv", get(list::export_tasks_csv))
        .route("/api/tasks/prune", post(prune_tasks))
        .route("/api/tasks/cancel-all", post(turns::cancel_all))
        .route("/api/tasks/preview", post(preview_task))
        .route("/api/tasks/wait", post(wait_tasks))
        .route("/api/tasks/activity", get(list::task_activity))
        .route("/api/worktrees", get(worktree::worktrees))
        .route("/api/worktrees/checks", get(worktree::worktree_checks))
        .route("/api/worktrees/triage", get(worktree::worktree_triage))
        .route("/api/worktrees/triage/discard", post(worktree::bury_worktrees))
        .route("/api/worktrees/triage/opinions", post(worktree::request_opinions))
        .route("/api/search", get(list::search))
        .route("/api/tasks/{id}", get(get_task).delete(delete_task))
        .route("/api/tasks/{id}/brief", get(brief::get))
        .route("/api/tasks/{id}/annotate", post(annotate_task))
        .route("/api/tasks/{id}/meta", put(set_meta))
        .route("/api/tasks/{id}/close", post(close_task))
        .route("/api/tasks/{id}/promote", post(promote_chat))
        .route("/api/tasks/{id}/events", get(task_events))
        .route("/api/tasks/{id}/export", get(export_task))
        .route("/api/tasks/{id}/tree", get(task_tree))
        .route("/api/tasks/{id}/subagents", get(turns::cli_subagents))
        .route("/api/tasks/{id}/subagents/{subagent}", get(turns::cli_subagent_conversation))
        .route("/api/tasks/{id}/cancel", post(turns::cancel_task))
        .route("/api/tasks/{id}/start-now", post(turns::start_now))
        .route("/api/tasks/{id}/retry", post(turns::retry_task))
        .route("/api/tasks/{id}/deliveries", get(task_deliveries))
        .route("/api/tasks/{id}/notes", get(task_notes))
        .route("/api/tasks/{id}/watches", get(task_watches))
        .route("/api/tasks/{id}/watches/{watch}", delete(cancel_watch))
        .route("/api/tasks/{id}/deliveries/retry", post(retry_deliveries))
        .route("/api/tasks/{id}/messages", post(turns::send_message))
        .route("/api/tasks/{id}/warm", post(turns::warm_session))
        // Os pedidos à sessão da CLI fora de um turno (ADR 0059): sem linha em `scopes.rs`, só o token mestre.
        .route("/api/tasks/{id}/mcp", get(turns::task_mcp))
        .route("/api/tasks/{id}/aside", post(turns::ask_aside))
        .route("/api/tasks/{id}/rewind/{seq}", get(turns::rewind_preview).post(turns::rewind_task))
        .route("/api/tasks/{id}/fork", post(turns::fork_task))
        // Aprovar ou negar uma ferramenta (ADR 0028): sem linha em `scopes.rs`, só o token mestre responde.
        .route("/api/tasks/{id}/permissions/{request_id}", post(turns::answer_permission))
        .route("/api/tasks/{id}/background", post(turns::move_to_background))
        .route("/api/tasks/{id}/background/{task_id}", get(turns::background_command))
        .route("/api/tasks/{id}/background/{task_id}/stop", post(turns::stop_background))
        .route("/api/tasks/{id}/questions/{number}/answer", post(turns::answer_question))
        .route("/api/tasks/{id}/questions/{number}/ignore", post(turns::ignore_question))
        // O clique do usuário numa sugestão do agent e na volta depois do limite: sem linha em `scopes.rs`, só o token mestre.
        .route("/api/tasks/{id}/suggestions/{number}", post(turns::resolve_suggestion))
        .route("/api/tasks/{id}/limit-resume", put(turns::ask_limit_resume).delete(turns::cancel_limit_resume))
        .route("/api/tasks/{id}/queue/{item}", delete(turns::unqueue_message))
        .route("/api/tasks/{id}/queue/{item}/send", post(turns::send_queued_now))
        .route("/api/tasks/{id}/queue/{item}/move", post(turns::move_queued))
        .route(
            "/api/tasks/{id}/attachments",
            post(attachments::upload_attachment).layer(axum::extract::DefaultBodyLimit::max(av_core::manager::MAX_ATTACHMENT_BYTES + 1024)),
        )
        .route("/api/tasks/{id}/attachments/{name}", get(attachments::get_attachment))
        // Imagem de fora citada numa resposta do agent (ADR 0030): sem linha em `scopes.rs`, só o token mestre.
        .route("/api/tasks/{id}/remote-image", get(attachments::remote_image))
        .route(
            "/api/attachments",
            post(attachments::upload_pending_attachment).layer(axum::extract::DefaultBodyLimit::max(av_core::manager::MAX_ATTACHMENT_BYTES + 1024)),
        )
        .route("/api/tasks/{id}/review", get(worktree::task_review))
        .route("/api/tasks/{id}/patch", get(worktree::task_patch))
        .route("/api/tasks/{id}/worktree/merge", post(worktree::merge_worktree))
        // As conferências de plugins no diff: sem linha em `scopes.rs`, porque perguntar manda o diff a eles.
        .route("/api/tasks/{id}/review-checks", get(worktree::review_checks))
        .route("/api/tasks/{id}/pull", get(worktree::task_pull).post(worktree::publish_pull))
        .route("/api/tasks/{id}/pull/text", get(worktree::pull_draft).put(worktree::edit_pull))
        .route("/api/tasks/{id}/pull/candidates", get(worktree::pull_candidates))
        .route("/api/tasks/{id}/pull/link", post(worktree::link_pull))
        .route("/api/tasks/{id}/pull/refresh", post(worktree::refresh_pull))
        .route("/api/tasks/{id}/pull/fix", post(worktree::fix_pull))
        .route("/api/tasks/{id}/links", put(worktree::set_link))
        .route("/api/tasks/{id}/links/refresh", post(worktree::refresh_links))
        .route("/api/tasks/{id}/github-links", put(worktree::set_link))
        .route("/api/tasks/{id}/github-links/refresh", post(worktree::refresh_links))
        .route("/api/tasks/{id}/worktree/discard", post(worktree::discard_worktree))
        .route("/api/tasks/{id}/base", get(worktree::task_file_base))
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
    respond(blocking(&s.manager, move |m| m.prune(body.days, body.include_review, body.dry_run)).await)
}

#[derive(Deserialize)]
struct AnnotateBody {
    pinned: Option<bool>,
    notes: Option<String>,
    /// Substitui as etiquetas da tarefa.
    labels: Option<Vec<String>>,
    /// Nome da tarefa; vazio volta a usar a primeira linha do pedido.
    title: Option<String>,
    /// O plano do agent dispensado na conversa; vazio volta a mostrá-lo.
    dismissed_plan: Option<String>,
}

#[derive(Deserialize)]
struct CloseBody {
    closed: bool,
}

/// Conclui (`closed: true`) ou reabre a tarefa, sem mudar o estado dela.
async fn close_task(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<CloseBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_closed(id, body.closed)).await)
}

/// Transforma um chat do painel numa tarefa comum (aparece no quadro e nas listas).
async fn promote_chat(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.promote_chat(id)).await)
}

async fn annotate_task(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<AnnotateBody>) -> Response {
    respond(
        blocking(&s.manager, move |m| {
            // Notas e etiquetas são conferidas antes de renomear: uma inválida (400) não pode deixar o título trocado.
            // O nome longo demais o `rename_task` recusa antes de gravar.
            av_core::Manager::check_annotation(body.notes.as_deref(), body.labels.as_deref())?;
            av_core::Manager::check_dismissed_plan(body.dismissed_plan.as_deref().unwrap_or_default())?;
            if let Some(title) = body.title {
                m.rename_task(id, Some(title))?;
            }
            if let Some(plan) = body.dismissed_plan {
                m.dismiss_plan(id, &plan)?;
            }
            m.annotate(id, body.pinned, body.notes, body.labels)
        })
        .await,
    )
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

async fn delete_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    blocking(&s.manager, move |m| m.delete_task(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn preview_task(State(s): State<AppState>, Json(spec): Json<TaskSpec>) -> Response {
    respond(blocking(&s.manager, move |m| m.preview(spec)).await)
}

/// Um campo opcional do corpo de `POST /api/tasks`, fora do `TaskSpec`: ausente ou `null` vira `None`;
/// fora do formato, `422` com o nome do campo.
fn body_field<T: serde::de::DeserializeOwned>(value: Option<serde_json::Value>, name: &str) -> ApiResult<Option<T>> {
    value
        .filter(|v| !v.is_null())
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| error(StatusCode::UNPROCESSABLE_ENTITY, &format!("{name} inválido: {e}")).into())
}

/// `POST /api/tasks`: o `TaskSpec` com, ao lado, `meta` (mapa inicial), `client_ref` (envio
/// idempotente) e `attachments` (arquivos da primeira mensagem, de `POST /api/attachments`). Responde
/// 201 quando criou e 200 quando devolveu a tarefa que já usava o `client_ref`.
async fn create_task(
    State(s): State<AppState>,
    caller: Caller,
    Json(mut body): Json<serde_json::Value>,
) -> ApiResult {
    let (meta, client_ref, attachments, work_id) = match body.as_object_mut() {
        Some(object) => (object.remove("meta"), object.remove("client_ref"), object.remove("attachments"), object.remove("work_id")),
        None => (None, None, None, None),
    };
    let attachments: Vec<String> = body_field(attachments, "attachments")?.unwrap_or_default();
    // Anexo é arquivo gravado pelo daemon: só o token mestre os guarda, e só ele os usa.
    if !attachments.is_empty() && !matches!(caller, Caller::Master) {
        return Err(forbidden("só o token mestre anexa arquivos").into());
    }
    let mut meta: BTreeMap<String, String> = body_field(meta, "meta")?.unwrap_or_default();
    let client_ref: Option<String> = body_field(client_ref, "client_ref")?;
    // `bot:` e `schedule:` são do daemon: ninguém de fora ocupa antes o envio de um agendamento ou gatilho.
    if let Some(client_ref) = &client_ref {
        av_core::client_ref_from_api(client_ref).map_err(ManagerError::Invalid)?;
    }
    let work_id: Option<Uuid> = body_field(work_id, "work_id")?;
    if work_id.is_some() && !caller.is_master() {
        return Err(forbidden("só o token mestre atribui uma execução a um item").into());
    }
    let mut spec: TaskSpec = serde_json::from_value(body)
        .map_err(|e| error(StatusCode::UNPROCESSABLE_ENTITY, &format!("corpo inválido: {e}")))?;
    spec.parts = caller.accept_parts(spec.parts)?;
    // Um comando nosso trabalha sobre uma conversa, e a CLI não o conhece.
    if av_core::adapters::split_command(&spec.prompt).and_then(|(name, _)| av_core::chat_commands::split_name(name)).is_some_and(|(prefix, _)| prefix == av_core::chat_commands::PREFIX) {
        return Err(error(StatusCode::BAD_REQUEST, "um comando do agent-vision roda numa conversa que já começou: mande uma mensagem antes").into());
    }
    if let Some(denied) = check_meta_keys(&s, &caller, meta.keys()) {
        return Err(denied.into());
    }
    if let Some(denied) = plugin_task_limits(&s, &caller, spec.autonomy, &spec.cwd).await {
        return Err(denied.into());
    }
    // Sem lista, a tarefa recebe as camadas que o usuário configurou; com lista, só o mestre.
    if let Some(denied) = super::tools_need_master(&caller, spec.connections.is_some() || spec.skills.is_some()) {
        return Err(denied.into());
    }
    if let Some((key, value)) = origin_meta(&caller) {
        meta.insert(key, value);
    }
    let options = SubmitOptions { meta, client_ref, attachments, work_id, from_user: caller.is_master(), origin: caller.origin(), plugin: caller.plugin(), ..SubmitOptions::default() };
    let (task, created) = super::off_runtime(move || s.manager.submit_with(spec, options)).await??;
    let status = if created { StatusCode::CREATED } else { StatusCode::OK };
    Ok((status, Json(task)).into_response())
}

#[derive(Deserialize)]
struct MetaBody {
    /// Chaves a gravar.
    #[serde(default)]
    set: BTreeMap<String, String>,
    /// Chaves a apagar.
    #[serde(default)]
    unset: Vec<String>,
}

/// `PUT /api/tasks/{id}/meta`: grava `set` e apaga `unset` numa operação só; devolve a tarefa.
async fn set_meta(
    State(s): State<AppState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(body): Json<MetaBody>,
) -> ApiResult {
    if let Some(key) = body.unset.iter().find(|key| body.set.contains_key(*key)) {
        return Err(ManagerError::Invalid(format!("a chave de meta \"{key}\" está em set e em unset")).into());
    }
    if let Some(denied) = check_meta_keys(&s, &caller, body.set.keys().chain(&body.unset)) {
        return Err(denied.into());
    }
    let mut changes: BTreeMap<String, Option<String>> = body.set.into_iter().map(|(k, v)| (k, Some(v))).collect();
    changes.extend(body.unset.into_iter().map(|k| (k, None)));
    let namespace = caller.meta_namespace().map(str::to_owned);
    Ok(respond(blocking(&s.manager, move |m| m.set_meta(id, changes, namespace.as_deref())).await))
}

async fn get_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.get_task(id)).await)
}

/// A tarefa do usuário e todas as subtarefas delegadas a partir dela.
async fn task_tree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.tree(id)).await)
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
async fn export_task(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<ExportQuery>) -> ApiResult {
    // Lê todos os eventos e monta o Markdown: fora das threads do runtime.
    let options = av_core::export::ExportOptions { tools: q.tools, thinking: q.thinking };
    let body = blocking(&s.manager, move |m| {
        let task = m.get_task(id)?;
        let events = m.events(id, None)?;
        Ok(av_core::export::task_markdown(&task, &events, options))
    })
    .await?;
    Ok(download("text/markdown; charset=utf-8", &format!("tarefa-{}.md", short_id(id)), body))
}

/// Os 8 primeiros caracteres do id, para nomes de arquivo.
fn short_id(id: Uuid) -> String {
    id.simple().to_string()[..8].to_owned()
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

async fn task_deliveries(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.deliveries(id)).await)
}

async fn task_notes(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.task_notes(id)).await)
}

async fn task_watches(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.watches(id)).await)
}

async fn cancel_watch(State(s): State<AppState>, Path((id, watch)): Path<(Uuid, Uuid)>) -> Response {
    respond(blocking(&s.manager, move |m| m.cancel_watch(id, watch)).await)
}

async fn retry_deliveries(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.retry_deliveries(id)).await)
}

#[cfg(test)]
mod tests;
