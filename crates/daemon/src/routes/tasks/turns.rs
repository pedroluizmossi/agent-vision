//! Ações sobre o turno e a sessão da CLI: mensagens, fila, cancelar, reenviar, permissões, segundo plano e subagentes.

use av_core::model::{MessageOrigin, MessagePart};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::routes::{ApiResult, blocking, error, respond};
use crate::scopes::Caller;
use crate::terminal::report::Taken;
use super::guards::plugin_limits_for_task;
use super::{origin_meta, plugin_task_limits};

#[derive(Deserialize, Default)]
pub(super) struct CancelAllBody {
    project: Option<Uuid>,
}

pub(super) async fn cancel_all(State(s): State<AppState>, Json(body): Json<CancelAllBody>) -> ApiResult<Json<serde_json::Value>> {
    let cancelled = blocking(&s.manager, move |m| m.cancel_all(body.project)).await?;
    Ok(Json(json!({ "cancelled": cancelled })))
}

pub(super) async fn start_now(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    // Começar agora põe o agent para rodar: vale o teto de quem continua a tarefa.
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id).await {
        return Err(denied.into());
    }
    blocking(&s.manager, move |m| m.start_now(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn cancel_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    blocking(&s.manager, move |m| m.cancel(id)).await?;
    Ok(StatusCode::ACCEPTED)
}

pub(super) async fn retry_task(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id).await {
        return Err(denied.into());
    }
    let extra = origin_meta(&caller).into_iter().collect();
    let from_user = caller.is_master();
    let task = blocking(&s.manager, move |m| m.retry_with(id, extra, from_user)).await?;
    Ok((StatusCode::CREATED, Json(task)).into_response())
}

#[derive(Deserialize)]
pub(super) struct MessageBody {
    #[serde(default)]
    text: String,
    /// Com a tarefa rodando, a mensagem espera o turno acabar (fila) em vez de ser recusada.
    #[serde(default)]
    queue: bool,
    /// Nomes devolvidos por `POST /api/tasks/{id}/attachments`.
    #[serde(default)]
    attachments: Vec<String>,
    /// Nova autonomia, do turno em diante (só no envio imediato).
    autonomy: Option<av_core::Autonomy>,
    /// Novo modelo, do turno em diante; vazio volta ao padrão da CLI (só no envio imediato).
    model: Option<String>,
    /// Novo esforço, desta mensagem em diante; vazio volta ao padrão do modelo. Vale também na fila.
    effort: Option<String>,
    /// O painel que esta mensagem responde (ADR 0066), para o app o mostrar travado.
    panel: Option<av_core::panels::PanelReply>,
    /// Com `queue` e um turno em andamento, entra nele em vez de esperar o fim (ADR 0073).
    #[serde(default)]
    enter_turn: bool,
    /// O `seq` da mensagem que esta repete: o texto, as partes e quem a escreveu saem do log, e `text` e `parts` daqui não valem (ADR 0114).
    resend: Option<u64>,
    #[serde(default)]
    parts: Vec<MessagePart>,
}

/// Um comando da CLI (`/compact`), que só vale sozinho. Um caminho (`/home/ana`) não é um.
fn is_cli_command(text: &str) -> bool {
    text.trim_start().strip_prefix('/').and_then(|rest| rest.split_whitespace().next()).is_some_and(|name| !name.contains('/'))
}

pub(super) async fn send_message(
    State(s): State<AppState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(mut body): Json<MessageBody>,
) -> ApiResult {
    let said = if body.resend.is_none() { caller.accept_parts(std::mem::take(&mut body.parts))? } else { Vec::new() };
    // Como ao criar a tarefa: o anexo é arquivo gravado pelo daemon, e só o token mestre o usa.
    if !body.attachments.is_empty() && !caller.is_master() {
        return Err(crate::scopes::forbidden("só o token mestre anexa arquivos").into());
    }
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id).await {
        return Err(denied.into());
    }
    // A autonomia nova também respeita o teto do plugin.
    if let Some(autonomy) = body.autonomy
        && let Ok(task) = blocking(&s.manager, move |m| m.get_task(id)).await
        && let Some(denied) = plugin_task_limits(&s, &caller, autonomy, &task.spec.cwd).await
    {
        return Err(denied.into());
    }
    if body.resend.is_none() && body.panel.is_none()
        && let Some(task) = crate::chat_commands::intercept(&s, &caller, id, &body.text, !body.attachments.is_empty() || !said.is_empty(), body.autonomy).await?
    {
        return Ok((StatusCode::ACCEPTED, Json(task)).into_response());
    }
    if body.queue && (body.autonomy.is_some() || body.model.is_some()) {
        return Err(error(StatusCode::BAD_REQUEST, "autonomia e modelo valem só no envio imediato, não na fila").into());
    }
    if body.panel.as_ref().is_some_and(|panel| !panel.is_valid()) {
        return Err(error(StatusCode::BAD_REQUEST, "painel inválido").into());
    }
    let repeated = match body.resend {
        Some(seq) => {
            let found = blocking(&s.manager, move |m| m.sent_message(id, seq)).await?;
            let sent = found.ok_or_else(|| error(StatusCode::BAD_REQUEST, &format!("o evento {seq} não é uma mensagem desta conversa")))?;
            if !caller.may_repeat(&sent.parts) {
                return Err(crate::scopes::forbidden("esta mensagem leva partes que só o usuário ou outro plugin manda").into());
            }
            Some(sent)
        }
        None => None,
    };
    let (from_user, pending) = (caller.is_master(), s.terminals.reports.clone());
    let (origin, plugin) = (caller.origin(), caller.plugin());
    // Numa ida só, fora do runtime: se o cliente desistir, o que vem depois do envio ainda é feito.
    let send = move |m: &av_core::Manager| {
        let attachments = m.resolve_attachments(id, &body.attachments)?;
        let before = if body.panel.is_some() { m.get_task(id)?.queue.last().map(|q| q.id) } else { None };
        // Só uma mensagem do próprio usuário leva o resultado dos comandos que ele executou pela conversa (ADR 0068).
        let (text, mut parts, author, origin, plugin) = match repeated {
            // O usuário repete a mensagem como ela foi. Sem a origem no log, quem a escreveu a diz; senão, é de quem repete.
            Some(sent) if from_user => {
                let (origin, plugin) = if sent.origin.is_some() || sent.author.is_some() { (sent.origin, sent.plugin) } else { (origin, plugin) };
                (sent.text, sent.parts, sent.author, origin, plugin)
            }
            Some(sent) => (sent.text, sent.parts, sent.author, origin, plugin),
            None => (body.text, said, None, origin, plugin),
        };
        // Repetir o que o assistente, um agent ou um plugin escreveu não torna o pedido do usuário (`asked_by_user`), como no envio original.
        let from_user = from_user && author.is_none() && origin.is_none_or(|origin| origin == MessageOrigin::User);
        let taken = if from_user && body.panel.is_none() && !is_cli_command(&text) { pending.take(id) } else { None };
        parts.extend(taken.as_ref().map(Taken::part));
        let mut task = if body.queue {
            let options = av_core::MessageOptions { attachments, effort: body.effort, enter_turn: body.enter_turn, parts, origin, plugin, from_user, author, ..Default::default() };
            m.queue_message_opts(id, text, options)?
        } else {
            let options = av_core::MessageOptions { attachments, autonomy: body.autonomy, model: body.model, effort: body.effort, enter_turn: body.enter_turn, parts, origin, plugin, from_user, from: None, author };
            m.send_message_with(id, text, options)?
        };
        match taken {
            Some(taken) => taken.sent(&task.queue),
            None => pending.settle(id, &task.queue),
        }
        if let Some(panel) = body.panel {
            let queued = task.queue.last().map(|q| q.id).filter(|last| Some(*last) != before);
            task = m.record_panel_answer(id, panel, queued)?;
        }
        Ok(task)
    };
    Ok((StatusCode::ACCEPTED, Json(blocking(&s.manager, send).await?)).into_response())
}

/// Abre a sessão viva de uma tarefa ociosa antes da primeira mensagem (ADR 0028), para o app chamar quando o usuário
/// começa a digitar. Responde `200 {outcome}` mesmo quando não abre nada (teto cheio, tarefa ocupada, sem sessão):
/// não é erro, é só não aquecer. Um plugin segue o teto dele, como ao mandar mensagem.
pub(super) async fn warm_session(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id).await {
        return Err(denied.into());
    }
    let outcome = s.manager.warm_session(id).await?;
    Ok(Json(json!({ "outcome": outcome })).into_response())
}

/// Os servidores MCP que a CLI da tarefa carregou, os que não conectaram primeiro.
pub(super) async fn task_mcp(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    Ok(Json(json!({ "servers": s.manager.task_mcp(id).await? })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TextBody {
    text: String,
}

/// Uma pergunta com o contexto da conversa, que não entra nela nem para o turno em andamento.
pub(super) async fn ask_aside(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<TextBody>) -> ApiResult {
    Ok(Json(json!({ "answer": s.manager.ask_aside(id, &body.text).await? })).into_response())
}

/// O que voltar à mensagem `seq` mudaria.
pub(super) async fn rewind_preview(State(s): State<AppState>, Path((id, seq)): Path<(Uuid, u64)>) -> ApiResult {
    Ok(Json(s.manager.rewind_preview(id, seq).await?).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RewindBody {
    /// Volta também os arquivos.
    #[serde(default)]
    files: bool,
}

pub(super) async fn rewind_task(State(s): State<AppState>, Path((id, seq)): Path<(Uuid, u64)>, Json(body): Json<RewindBody>) -> ApiResult {
    Ok(Json(s.manager.rewind(id, seq, body.files).await?).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ForkBody {
    text: String,
    #[serde(default)]
    parts: Vec<MessagePart>,
}

/// Uma tarefa nova com uma cópia da conversa.
pub(super) async fn fork_task(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>, Json(body): Json<ForkBody>) -> ApiResult {
    let parts = caller.accept_parts(body.parts)?;
    let asked = av_core::SubmitOptions { from_user: caller.is_master(), origin: caller.origin(), plugin: caller.plugin(), ..Default::default() };
    Ok((StatusCode::CREATED, Json(s.manager.fork_task_with(id, body.text, parts, asked).await?)).into_response())
}

/// A decisão sobre um pedido de permissão.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PermissionChoice {
    Allow,
    Deny,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PermissionBody {
    decision: PermissionChoice,
    /// O motivo que vai ao modelo, só em `deny`.
    message: Option<String>,
    /// O índice de uma das `suggestions` do pedido, liberada junto só nesta sessão; só em `allow`.
    suggestion: Option<usize>,
    /// As respostas a um `AskUserQuestion` (ADR 0030): o texto de cada pergunta e a escolha; só em `allow`.
    #[serde(default)]
    answers: std::collections::BTreeMap<String, String>,
}

/// Responde uma pergunta aberta do agent (ADR 0030). A decisão chega ao log como
/// `permission_decision`, gravada pelo turno; `409` com `permission_not_open` se o pedido já foi decidido ou não
/// existe. Só o token mestre: plugins e tokens com escopo não aprovam.
pub(super) async fn answer_permission(
    State(s): State<AppState>,
    Path((id, request_id)): Path<(Uuid, String)>,
    Json(body): Json<PermissionBody>,
) -> ApiResult<StatusCode> {
    let answer = av_core::PermissionAnswer {
        allow: matches!(body.decision, PermissionChoice::Allow),
        message: body.message,
        suggestion: body.suggestion,
        answers: body.answers,
    };
    s.manager.answer_permission(id, &request_id, answer).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A resposta e o que acompanha uma mensagem da conversa, com as regras de [`MessageBody`].
#[derive(Deserialize)]
pub(super) struct AnswerBody {
    #[serde(flatten)]
    answer: av_core::questions::QuestionAnswer,
    #[serde(default)]
    attachments: Vec<String>,
    autonomy: Option<av_core::Autonomy>,
    model: Option<String>,
    effort: Option<String>,
    #[serde(default)]
    enter_turn: bool,
    #[serde(default)]
    parts: Vec<MessagePart>,
}

/// Responde a uma pergunta que o agent deixou (`question_create`): `{option}` com a letra ou `{text}`. Devolve a tarefa. Só
/// o token mestre: quem responde é o usuário, e não um plugin nem outro agent.
pub(super) async fn answer_question(
    State(s): State<AppState>,
    caller: Caller,
    Path((id, number)): Path<(Uuid, u32)>,
    Json(body): Json<AnswerBody>,
) -> ApiResult {
    let said = caller.accept_parts(body.parts)?;
    let pending = s.terminals.reports.clone();
    let answer = move |m: &av_core::Manager| {
        let taken = pending.take(id);
        let parts = said.into_iter().chain(taken.as_ref().map(Taken::part)).collect();
        let attachments = m.resolve_attachments(id, &body.attachments)?;
        let options = av_core::MessageOptions { attachments, autonomy: body.autonomy, model: body.model, effort: body.effort, enter_turn: body.enter_turn, parts, origin: caller.origin(), plugin: None, from_user: true, from: None, author: None };
        let task = m.answer_question_with(id, number, &body.answer, options)?;
        match taken {
            Some(taken) => taken.sent(&task.queue),
            None => pending.settle(id, &task.queue),
        }
        Ok(task)
    };
    Ok(respond(blocking(&s.manager, answer).await))
}

/// O usuário não vai responder à pergunta. Devolve a tarefa. Só o token mestre, como em [`answer_question`].
pub(super) async fn ignore_question(State(s): State<AppState>, Path((id, number)): Path<(Uuid, u32)>) -> Response {
    respond(blocking(&s.manager, move |m| m.ignore_question(id, number)).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SuggestionBody {
    action: av_core::suggestions::SuggestionAction,
}

/// O que o usuário faz com uma tarefa que o agent sugeriu (`suggest_task`): `start`, `here`, `save` ou `dismiss`. Devolve a
/// tarefa que a guarda, com o id do que nasceu dela.
pub(super) async fn resolve_suggestion(State(s): State<AppState>, Path((id, number)): Path<(Uuid, u32)>, Json(body): Json<SuggestionBody>) -> Response {
    respond(blocking(&s.manager, move |m| m.resolve_suggestion(id, number, body.action)).await)
}

/// O usuário pediu que a conversa parada no limite do plano continue quando ele renovar, mesmo com a opção geral desligada.
pub(super) async fn ask_limit_resume(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.ask_limit_resume(id)).await)
}

/// A conversa parada no limite do plano não continua mais sozinha (ADR 0106).
pub(super) async fn cancel_limit_resume(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.cancel_limit_resume(id)).await)
}

/// Passa para o segundo plano o comando que segura o turno, para o agent voltar a responder. `204` quando a CLI recebeu o
/// pedido. Em algumas CLIs ele é uma mensagem na conversa, então um plugin segue o teto dele.
pub(super) async fn move_to_background(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id).await {
        return Err(denied.into());
    }
    s.manager.move_to_background(id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Os subagentes que a CLI abriu na tarefa, com o estado e a última ação. Vem do histórico dela, sem o índice.
pub(super) async fn cli_subagents(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.cli_subagents(id)).await)
}

/// A conversa de um subagente da tarefa, no formato da conversa de uma sessão.
pub(super) async fn cli_subagent_conversation(State(s): State<AppState>, Path((id, subagent)): Path<(Uuid, String)>) -> ApiResult {
    match blocking(&s.manager, move |m| m.cli_subagent_conversation(id, &subagent)).await? {
        Some(events) => Ok(Json(events).into_response()),
        None => Err(error(StatusCode::NOT_FOUND, "subagente não encontrado nesta tarefa").into()),
    }
}

/// O comando em segundo plano e o fim da saída dele (ADR 0063). Só o token mestre: a saída pode ter qualquer coisa.
pub(super) async fn background_command(State(s): State<AppState>, Path((id, task_id)): Path<(Uuid, String)>) -> Response {
    respond(blocking(&s.manager, move |m| m.background_command(id, &task_id)).await)
}

/// Encerra um comando que a CLI da tarefa deixou em segundo plano (ADR 0032). `204` quando a CLI recebeu o pedido;
/// o fim chega pelo evento `background_tasks`.
pub(super) async fn stop_background(State(s): State<AppState>, Path((id, task_id)): Path<(Uuid, String)>) -> ApiResult<StatusCode> {
    s.manager.stop_background(id, &task_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Tira uma mensagem da fila da tarefa sem enviá-la. O resultado dos comandos que ia com ela volta a esperar a próxima.
/// Mexer na fila é mexer na conversa: um plugin segue o teto dele, como ao mandar mensagem.
pub(super) async fn unqueue_message(State(s): State<AppState>, caller: Caller, Path((id, item)): Path<(Uuid, Uuid)>) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id).await {
        return Err(denied.into());
    }
    let reports = s.terminals.reports.clone();
    Ok(respond(blocking(&s.manager, move |m| {
        let task = m.unqueue_message(id, item)?;
        reports.unsent(id, item);
        Ok(task)
    }).await))
}

/// "Enviar agora" de uma mensagem da fila (ADR 0030): parada, a tarefa recebe já; no meio de um turno, ela vai para o
/// começo da fila e, na sessão viva do Claude Code, entra no turno em andamento.
/// Um plugin segue o teto dele, como ao mandar mensagem.
pub(super) async fn send_queued_now(State(s): State<AppState>, caller: Caller, Path((id, item)): Path<(Uuid, Uuid)>) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id).await {
        return Err(denied.into());
    }
    Ok(Json(blocking(&s.manager, move |m| m.send_queued_now(id, item)).await?).into_response())
}

#[derive(Deserialize)]
pub(super) struct MoveBody {
    /// A nova posição, contando do zero.
    to: usize,
}

/// Muda a posição de uma mensagem na fila. Um plugin segue o teto dele, como ao mandar mensagem.
pub(super) async fn move_queued(State(s): State<AppState>, caller: Caller, Path((id, item)): Path<(Uuid, Uuid)>, Json(body): Json<MoveBody>) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id).await {
        return Err(denied.into());
    }
    Ok(respond(blocking(&s.manager, move |m| m.move_queued(id, item, body.to)).await))
}
