//! Anexos das mensagens e as imagens de fora citadas nas respostas.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use uuid::Uuid;

use crate::AppState;
use crate::routes::{ApiResult, blocking, download, error};

#[derive(Deserialize)]
pub(super) struct RemoteImageQuery {
    url: String,
}

/// Uma imagem de fora (`https`) que o agent pôs numa resposta da tarefa, baixada pelo daemon com as regras de
/// [`crate::remote_image`] (endereço público, sem credencial, tipo pelos bytes), para o app mostrar quando o usuário
/// pede. Só baixa a URL que está numa mensagem do agent desta tarefa: o daemon não busca endereço qualquer.
pub(super) async fn remote_image(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<RemoteImageQuery>) -> ApiResult {
    let url = q.url.clone();
    let mentioned = blocking(&s.manager, move |m| {
        Ok(m.events(id, None)?.into_iter().any(|e| match &e.kind {
            av_core::EventKind::Message { text } | av_core::EventKind::Result { text: Some(text), .. } => {
                crate::remote_image::mentions(text, &url)
            }
            _ => false,
        }))
    })
    .await?;
    if !mentioned {
        return Err(error(StatusCode::BAD_REQUEST, "a imagem não está numa resposta desta tarefa, ou não é https").into());
    }
    let (bytes, mime) = crate::remote_image::fetch(&q.url).await.map_err(|e| error(StatusCode::BAD_GATEWAY, &e))?;
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "private, max-age=3600"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, crate::routes::FILE_CSP),
        ],
        bytes,
    )
        .into_response())
}

/// `?name=`: o nome do arquivo no cliente, que vira parte do nome guardado (limpo pelo daemon).
#[derive(Deserialize)]
pub(super) struct AttachmentQuery {
    name: Option<String>,
}

/// Guarda um arquivo de qualquer tipo para anexar a uma mensagem: o corpo é o arquivo; o tipo sai
/// da extensão e do conteúdo. Devolve o anexo; a mensagem cita o `name` devolvido.
pub(super) async fn upload_attachment(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<AttachmentQuery>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult {
    let mime = content_type(&headers);
    let attachment = blocking(&s.manager, move |m| m.save_attachment(id, q.name.as_deref(), &mime, &body)).await?;
    Ok((StatusCode::CREATED, Json(attachment)).into_response())
}

/// O tipo do corpo (`Content-Type` sem parâmetros, em minúsculas); vazio sem o cabeçalho.
fn content_type(headers: &axum::http::HeaderMap) -> String {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or_default().trim().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Guarda um arquivo para a primeira mensagem de uma tarefa ainda não enviada: o `POST /api/tasks`
/// cita o `name` em `attachments`. O que não for usado some em 24 horas.
pub(super) async fn upload_pending_attachment(
    State(s): State<AppState>,
    Query(q): Query<AttachmentQuery>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult {
    let mime = content_type(&headers);
    let attachment = blocking(&s.manager, move |m| m.save_pending_attachment(q.name.as_deref(), &mime, &body)).await?;
    Ok((StatusCode::CREATED, Json(attachment)).into_response())
}

/// Um anexo de mensagem da tarefa, ou do pedido de uma execução de workflow, pelo nome que o daemon gerou.
pub(super) async fn get_attachment(State(s): State<AppState>, Path((id, name)): Path<(Uuid, String)>) -> ApiResult {
    // Sem o prefixo do daemon; `read_attachment` só aceita nome com letras, números, `.`, `_` e `-`, que cabe no
    // cabeçalho sem escapar.
    let label = name.get(33..).filter(|_| name.as_bytes()[32] == b'-').unwrap_or(&name).to_owned();
    let (bytes, mime) = blocking(&s.manager, move |m| m.read_attachment(id, &name)).await?;
    // Binário (e o que diz ser imagem ou PDF e não é) só se baixa, nunca abre no navegador.
    let body = if mime == av_core::manager::BINARY_MIME { download(mime, &label, bytes) } else { ([(header::CONTENT_TYPE, mime)], bytes).into_response() };
    // Texto sai como texto puro e `nosniff` impede o navegador de tratá-lo como HTML ou script; a política isola
    // quem abrir a URL direto (um anexo SVG leva script).
    Ok((
        [
            (header::CACHE_CONTROL, "private, max-age=86400"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, crate::routes::FILE_CSP),
        ],
        body,
    )
        .into_response())
}
