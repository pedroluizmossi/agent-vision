//! Handlers HTTP do daemon, separados por assunto. Cada submódulo expõe `routes()`, que o
//! [`crate::router`] junta antes de aplicar as camadas de segurança e o estado.

use av_core::integrations::IntegrationError;
use av_core::{Manager, ManagerError};
use axum::http::{StatusCode, header};
use axum::Json;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::AppState;

pub(super) mod app_settings;
pub(super) mod avatars;
pub(super) mod changes;
pub(crate) mod code;
pub(super) mod connections;
pub(super) mod bots;
pub(super) mod jobs;
pub(super) mod machine_grants;
pub(super) mod machines;
pub(super) mod mcp_apps;
pub(super) mod panels;
pub(super) mod plugins;
pub(super) mod preferences;
pub(super) mod presets;
pub(super) mod remote_tasks;
pub(super) mod schedules;
pub(super) mod projects;
pub(super) mod assistant;
pub(super) mod services;
pub(super) mod sessions;
pub(super) mod settings;
pub(super) mod speech;
pub(super) mod stats;
pub(super) mod store;
pub(super) mod system;
pub(super) mod tasks;
pub(super) mod terminals;
pub(super) mod tokens;
pub(super) mod vault;
pub(super) mod work;
pub(super) mod work_sync;
pub(super) mod workflows;
pub(super) mod ws;

// ------------------------------------------------------------ compartilhados

#[derive(Deserialize)]
struct BaseQuery {
    path: String,
}

impl BaseQuery {
    /// O git não lê um caminho com NUL, e a falha dele sairia como 500: é pedido errado (400), como em `/file`.
    fn check(&self) -> Option<Response> {
        self.path.contains('\0').then(|| error(StatusCode::BAD_REQUEST, "caminho de arquivo inválido"))
    }
}

/// Pastas dos projetos cadastrados: só sessões dentro delas são lidas.
async fn project_paths(s: &AppState) -> Result<Vec<String>, ManagerError> {
    blocking(&s.manager, |m| Ok(m.projects()?.into_iter().map(|p| p.path).collect())).await
}

// ------------------------------------------------------------------- helpers

/// Roda uma consulta do SQLite (síncrona) fora das threads do runtime: uma busca ou um relatório
/// longo não pode segurar o WebSocket e as outras rotas.
pub(crate) async fn blocking<T: Send + 'static>(
    manager: &Manager,
    f: impl FnOnce(&Manager) -> Result<T, ManagerError> + Send + 'static,
) -> Result<T, ManagerError> {
    let manager = manager.clone();
    let origin = av_core::origin::current();
    tokio::task::spawn_blocking(move || av_core::origin::sync_scope(origin, || f(&manager)))
        .await
        .unwrap_or_else(|e| Err(ManagerError::Internal(anyhow::anyhow!("consulta interrompida: {e}"))))
}

/// Roda um trabalho síncrono (disco, processo, SQLite fora do `Manager`) no pool de bloqueio. A tarefa
/// interrompida (pânico) vira `500` aqui, num lugar só.
pub(crate) async fn off_runtime<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, ApiError> {
    let origin = av_core::origin::current();
    tokio::task::spawn_blocking(move || av_core::origin::sync_scope(origin, f))
        .await
        .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, &format!("consulta interrompida: {e}")).into())
}

/// Roda `work` até o fim mesmo se o cliente fechar a conexão, para o que não pode parar no meio.
pub(crate) async fn to_the_end<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> Result<T, ApiError> {
    tokio::spawn(av_core::origin::carry(work))
        .await
        .map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, &format!("a operação falhou: {e}")).into())
}

/// Erro de um handler, já como a resposta que vai ao cliente: deixa os handlers usarem `?`. Cada `From`
/// usa o mapeamento de sempre ([`manager_error`], [`crate::integrations::integration_error`]...), então
/// status, corpo e `code` são os mesmos de antes.
pub(crate) struct ApiError(Box<Response>);

/// O resultado de um handler que usa `?`.
pub(crate) type ApiResult<T = Response> = Result<T, ApiError>;

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        *self.0
    }
}

impl From<Response> for ApiError {
    fn from(response: Response) -> Self {
        Self(Box::new(response))
    }
}

impl From<ManagerError> for ApiError {
    fn from(e: ManagerError) -> Self {
        manager_error(e).into()
    }
}

impl From<IntegrationError> for ApiError {
    fn from(e: IntegrationError) -> Self {
        crate::integrations::integration_error(e).into()
    }
}

/// `Content-Security-Policy` das respostas que servem imagem ou anexo (que pode ser SVG, com script dentro). O app
/// mostra esses bytes num `<img>`, onde o navegador já não roda script nem busca nada; a política vale para quem
/// abrir a URL direto: origem isolada, sem script, sem formulário e sem buscar nada fora do próprio arquivo.
/// Vai sempre com `x-content-type-options: nosniff`.
pub(crate) const FILE_CSP: &str = "sandbox; default-src 'none'; img-src data:; style-src 'unsafe-inline'";

/// Um arquivo para baixar: o corpo com o tipo e o nome sugerido (`Content-Disposition: attachment`).
pub(crate) fn download(mime: &str, filename: &str, body: impl IntoResponse) -> Response {
    (
        [
            (header::CONTENT_TYPE, mime.to_owned()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{filename}\"")),
        ],
        body,
    )
        .into_response()
}

pub(crate) fn respond<T: serde::Serialize>(r: Result<T, ManagerError>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => manager_error(e),
    }
}

pub(crate) fn manager_error(e: ManagerError) -> Response {
    let status = match &e {
        ManagerError::NotFound(_)
        | ManagerError::ProjectNotFound(_)
        | ManagerError::PresetNotFound(_)
        | ManagerError::ServiceNotFound(_)
        | ManagerError::JobNotFound(_)
        | ManagerError::ConnectionNotFound(_)
        | ManagerError::SkillNotFound(_)
        | ManagerError::BotNotFound(_)
        | ManagerError::ScheduleNotFound(_)
        | ManagerError::PreferenceNotFound(_)
        | ManagerError::WorkflowNotFound(_) => {
            StatusCode::NOT_FOUND
        }
        ManagerError::Invalid(_) | ManagerError::Refused(..) => StatusCode::BAD_REQUEST,
        ManagerError::NotRunning(_)
        | ManagerError::Busy(_)
        | ManagerError::Conflict(_)
        | ManagerError::PermissionNotOpen(_)
        | ManagerError::PublishWarn(_)
        | ManagerError::StartUnknown(_)
        | ManagerError::LinkInUse(_)
        | ManagerError::ModelBlocked(_) => {
            StatusCode::CONFLICT
        }
        ManagerError::Internal(err) => {
            tracing::error!("erro interno: {err:#}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    (status, Json(json!({ "error": e.to_string(), "code": e.code() }))).into_response()
}

pub(crate) fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// Escolher conexões e skills (de uma tarefa, projeto ou preset) é só do token mestre (decisão 0013):
/// uma conexão roda o comando de credencial como o usuário, e o escopo de tarefas, projetos ou presets
/// não pode servir de atalho para isso. `touches` diz se o pedido escolhe alguma.
pub(crate) fn tools_need_master(caller: &crate::scopes::Caller, touches: bool) -> Option<Response> {
    (touches && !caller.is_master()).then(|| crate::scopes::forbidden("só o token mestre escolhe conexões, skills e a recusa de provedor externo"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn o_pool_de_bloqueio_mantem_a_origem_do_pedido() {
        use av_core::{origin, plugin_usage::UsageOrigin};
        let seen = origin::scope(UsageOrigin::Agent, async { off_runtime(origin::current).await.ok() }).await;
        assert_eq!(seen, Some(UsageOrigin::Agent));
    }

    #[tokio::test]
    async fn quem_desconecta_no_meio_nao_interrompe_a_operacao() {
        let (done, finished) = tokio::sync::oneshot::channel();
        let work = to_the_end(async move {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            done.send(()).unwrap();
        });
        assert!(tokio::time::timeout(std::time::Duration::from_millis(10), work).await.is_err());
        tokio::time::timeout(std::time::Duration::from_secs(5), finished).await.unwrap().expect("a operação parou no meio");
    }
}
