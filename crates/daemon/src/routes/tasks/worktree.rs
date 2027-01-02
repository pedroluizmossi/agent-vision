//! Worktree da tarefa: diff, merge, descarte, pull request e os itens ligados à conversa.

use av_core::providers::pulls::PullWords;
use av_core::task_pull::PullText;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use uuid::Uuid;

use crate::AppState;
use crate::routes::{ApiResult, BaseQuery, blocking, download, error, respond};
use super::short_id;

pub(super) async fn worktrees(State(s): State<AppState>) -> Response {
    respond(s.manager.worktree_report().await)
}

pub(super) async fn worktree_checks(State(s): State<AppState>) -> Response {
    respond(s.manager.worktree_checks().await)
}

/// O Coveiro (ADR 0124): o que há nas worktrees em revisão.
pub(super) async fn worktree_triage(State(s): State<AppState>) -> Response {
    respond(s.manager.worktree_triage().await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BuryBody {
    picks: Vec<av_core::model::TriagePick>,
}

/// Descarta as marcadas, cada uma com a cópia salva antes. Responde 200 mesmo com alguma recusada: o motivo vem em cada uma.
pub(super) async fn bury_worktrees(State(s): State<AppState>, Json(body): Json<BuryBody>) -> Response {
    respond(s.manager.bury_worktrees(body.picks).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OpinionsBody {
    ids: Vec<Uuid>,
    level: av_core::levels::ModelLevel,
}

/// Abre a tarefa de cada laudo. Gasta do plano do usuário: sem linha na tabela de escopos, só o token mestre.
pub(super) async fn request_opinions(State(s): State<AppState>, Json(body): Json<OpinionsBody>) -> Response {
    respond(s.manager.request_opinions(body.ids, body.level).await)
}

pub(super) async fn task_file_base(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<BaseQuery>) -> Response {
    if let Some(refused) = q.check() {
        return refused;
    }
    respond(s.manager.task_file_base(id, q.path).await)
}

#[derive(Deserialize)]
pub(super) struct ReviewQuery {
    scope: Option<String>,
}

pub(super) async fn task_review(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<ReviewQuery>) -> Response {
    let last_turn = q.scope.as_deref() == Some("last_turn");
    respond(s.manager.task_review_scope(id, last_turn).await)
}

#[derive(Deserialize)]
pub(super) struct ChecksQuery {
    /// Pergunta de novo aos plugins, mesmo sem o diff ter mudado.
    #[serde(default)]
    refresh: bool,
}

/// O que os plugins com `review_checks` acharam no diff da tarefa (ADR 0125).
pub(super) async fn review_checks(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<ChecksQuery>) -> Response {
    respond(s.manager.review_checks(id, q.refresh).await.map(|checks| serde_json::json!({ "checks": checks })))
}

/// O pull request da tarefa como o daemon o viu por último, sem consultar o serviço. `null`: ela não tem um.
pub(super) async fn task_pull(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| Ok(serde_json::json!({ "pull": m.get_task(id)?.pull }))).await)
}

/// O diff da worktree como anexo `tarefa-<id curto>.patch`, para `git apply`.
pub(super) async fn task_patch(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    let body = s.manager.task_patch(id).await?;
    Ok(download("text/x-diff; charset=utf-8", &format!("tarefa-{}.patch", short_id(id)), body))
}

pub(super) async fn merge_worktree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.merge_worktree(id).await)
}

#[derive(Deserialize, Default)]
struct PublishPullBody {
    #[serde(default)]
    rebuild: bool,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    body: Option<String>,
}

/// Abre o pull request com o trabalho da worktree, ou leva para ele o que mudou (ADR 0038). Sem linha na tabela de
/// escopos, como as demais rotas de PR: publicar no provedor é só do token mestre. A publicação termina mesmo se o cliente
/// fechar a conexão no meio. Se o branch do PR tem commits que não saíram daqui, responde `409` com
/// `code: "publish_warn"`; com `{"rebuild": true}` o branch é refeito. `title` e `body` são o texto que o usuário revisou; sem eles, sai o
/// padrão ao abrir, e nada muda num PR já aberto.
pub(super) async fn publish_pull(State(s): State<AppState>, Path(id): Path<Uuid>, body: axum::body::Bytes) -> Response {
    let body = if body.iter().all(u8::is_ascii_whitespace) {
        PublishPullBody::default()
    } else {
        match serde_json::from_slice::<PublishPullBody>(&body) {
            Ok(body) => body,
            Err(e) => return error(StatusCode::BAD_REQUEST, &format!("corpo inválido: {e}")),
        }
    };
    let manager = s.manager.clone();
    match tokio::spawn(av_core::origin::carry(async move { manager.publish_task_with(id, body.rebuild, PullText { title: body.title, body: body.body }).await })).await {
        Ok(result) => respond(result),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &format!("a publicação falhou: {e}")),
    }
}

/// O título e a descrição para revisar antes de abrir, ou os que estão no serviço. Como as demais rotas de PR, só com o token
/// mestre: a consulta usa o login do provedor.
pub(super) async fn pull_draft(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.task_pull_draft(id).await)
}

#[derive(Deserialize)]
pub(super) struct EditPullBody {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    body: Option<String>,
    /// O texto que o usuário viu ao editar: se o do serviço já é outro, a troca é recusada.
    seen: PullWords,
}

pub(super) async fn edit_pull(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<EditPullBody>) -> Response {
    respond(s.manager.edit_task_pull(id, PullText { title: body.title, body: body.body }, body.seen).await)
}

/// Só o token mestre pode consultar o provedor e escolher o destino das próximas publicações.
pub(super) async fn pull_candidates(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.find_task_pulls(id).await)
}

#[derive(Deserialize)]
pub(super) struct LinkPullBody {
    reference: String,
}

pub(super) async fn link_pull(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<LinkPullBody>) -> Response {
    respond(s.manager.link_task_pull(id, &body.reference).await)
}

/// Consulta o estado e os checks do pull request da tarefa agora.
pub(super) async fn refresh_pull(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.refresh_task_pull(id).await)
}

/// Manda ao agent, na conversa da tarefa, os checks do pull request que falharam.
pub(super) async fn fix_pull(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.fix_task_pull(id).await)
}

#[derive(Deserialize)]
pub(super) struct LinkBody {
    /// O endereço. Para tirar, basta `target`.
    #[serde(default)]
    url: String,
    linked: bool,
    #[serde(default)]
    target: Option<LinkTarget>,
}

#[derive(Deserialize)]
struct LinkTarget {
    kind: av_core::providers::LinkKind,
    host: String,
    owner: String,
    repo: String,
    number: u32,
}

/// Liga um PR ou issue à conversa, ou o tira dela (ADR 0069). Sem linha na tabela de escopos, como as demais
/// rotas de PR: a consulta usa o login do provedor.
pub(super) async fn set_link(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<LinkBody>) -> ApiResult {
    let linked = body.linked;
    if let (false, Some(t)) = (linked, body.target) {
        let task = blocking(&s.manager, move |m| m.hide_link(id, t.kind, &t.host, &t.owner, &t.repo, t.number)).await?;
        return Ok(Json(task).into_response());
    }
    let task = blocking(&s.manager, move |m| m.set_link(id, &body.url, linked)).await?;
    // Sem resposta do provedor, o vínculo fica, só sem o estado.
    let task = if linked { s.manager.refresh_links(id).await.unwrap_or(task) } else { task };
    Ok(Json(task).into_response())
}

/// Consulta agora o estado dos PRs e das issues ligados à conversa.
pub(super) async fn refresh_links(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.refresh_links(id).await)
}

pub(super) async fn discard_worktree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.discard_worktree(id).await)
}
