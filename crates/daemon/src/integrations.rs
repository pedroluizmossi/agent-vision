//! Rotas dos provedores (`av_core::providers`): quais há e o que cada um atende, o teste da conexão, o resumo dos
//! repositórios e os itens de trabalho dos projetos (lista, detalhe, comentário e mudança de estado). A configuração de
//! um provedor é a do plugin dele (`/api/plugins/{id}/config`).

use std::path::PathBuf;

use av_core::integrations::{Filters, IntegrationError, ProjectRef, ProviderId};
use av_core::model::WorkItemRef;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::routes::{ApiResult, blocking, error, respond};

#[derive(Deserialize)]
pub(crate) struct StatusQuery {
    #[serde(default)]
    refresh: bool,
}

/// O resumo do repositório de cada projeto cujo provedor sabe dizer.
pub(crate) async fn repo_status(State(s): State<AppState>, Query(q): Query<StatusQuery>) -> Response {
    respond(s.manager.repo_status(q.refresh).await)
}

/// Os provedores, ligados ou não, com as capacidades e as regras de endereço de cada um.
pub(crate) async fn providers(State(s): State<AppState>) -> Response {
    Json(s.manager.providers().all().as_ref()).into_response()
}

#[derive(Deserialize)]
pub(crate) struct TestBody {
    /// A configuração da tela, ainda não salva. Sem ela, a salva.
    config: Option<serde_json::Map<String, serde_json::Value>>,
}

/// Confere o login (e a configuração) de um provedor. Só o token mestre.
pub(crate) async fn test_provider(State(s): State<AppState>, Path(id): Path<ProviderId>, Json(body): Json<TestBody>) -> ApiResult {
    use av_core::providers::Capability;
    let info = s.manager.providers().get(&id).ok_or_else(|| IntegrationError::NotConfigured(id.to_string()))?;
    if !info.enabled {
        return Err(IntegrationError::Off(info.label, info.plugin).into());
    }
    if !info.offers(Capability::Account) {
        return Err(IntegrationError::Unsupported(info.label).into());
    }
    Ok(Json(crate::plugins::providers::test(&s.plugin_hosts, &info.plugin, body.config).await?).into_response())
}

/// O projeto (id, pasta e nome), ou a resposta de erro pronta.
async fn project_ref(s: &AppState, id: Uuid) -> ApiResult<ProjectRef> {
    let p = blocking(&s.manager, move |m| m.project(id)).await?;
    Ok(ProjectRef { id: Some(p.id), path: PathBuf::from(p.path), name: p.name })
}

/// O projeto da tarefa, também quando ela roda na worktree de outra; fora dos cadastrados, só a pasta (valem só as fontes que
/// saem do remote).
fn project_of(m: &av_core::Manager, task: &av_core::Task) -> Result<ProjectRef, av_core::ManagerError> {
    let path = PathBuf::from(&task.spec.cwd);
    Ok(match m.project_for_dir(task.origin())? {
        Some(p) => ProjectRef { id: Some(p.id), path, name: p.name },
        None => path.into(),
    })
}

pub(crate) fn integration_error(e: IntegrationError) -> Response {
    let status = match &e {
        // O app relê as fontes do projeto ao ver este código: esta já não está entre elas.
        IntegrationError::IssuesDisabled(_) => {
            let body = json!({ "error": e.to_string(), "code": "issues_disabled" });
            return (StatusCode::CONFLICT, Json(body)).into_response();
        }
        IntegrationError::NotConfigured(_) | IntegrationError::NotReady(_) | IntegrationError::Invalid(_) | IntegrationError::Unsupported(_) => StatusCode::BAD_REQUEST,
        IntegrationError::Off(..) => {
            let body = json!({ "error": e.to_string(), "code": "provider_off" });
            return (StatusCode::CONFLICT, Json(body)).into_response();
        }
        IntegrationError::Conflict(_) => StatusCode::CONFLICT,
        IntegrationError::NotFound(_) => StatusCode::NOT_FOUND,
        // O serviço respondeu com erro: sem login, sem acesso ou fora do ar.
        IntegrationError::Service(_) => StatusCode::BAD_GATEWAY,
        IntegrationError::Other(_) => {
            tracing::error!("erro na integração: {e}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    error(status, &e.to_string())
}

/// Fontes de itens que valem para o projeto (pode haver mais de uma).
pub(crate) async fn project_sources(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    let project = project_ref(&s, id).await?;
    Ok(Json(s.integrations.sources(project).await?).into_response())
}

#[derive(Deserialize)]
pub(crate) struct WorkItemsQuery {
    provider: ProviderId,
    q: Option<String>,
    /// Ignora a lista guardada (1 minuto) e consulta a fonte de novo.
    #[serde(default)]
    refresh: bool,
    /// Troca, só nesta consulta, o "atribuídos a mim" da configuração (janela Work Items).
    mine: Option<bool>,
    /// Troca, só nesta consulta, o "sprint atual" (a fonte precisa saber o time).
    sprint: Option<bool>,
}

/// Um item da lista, com o nível em que ele entra no planejamento deste projeto.
#[derive(serde::Serialize)]
struct ListedItem {
    #[serde(flatten)]
    item: av_core::integrations::WorkItem,
    plan_kind: av_core::work::WorkKind,
}

pub(crate) async fn work_items(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<WorkItemsQuery>,
) -> ApiResult {
    let project = project_ref(&s, id).await?;
    let filters = Filters { mine: q.mine, sprint: q.sprint };
    let provider = q.provider.clone();
    let items = s.integrations.list(project, q.provider, filters, q.q.as_deref(), q.refresh).await?;
    let policies = blocking(&s.manager, move |m| m.work_policies(id)).await?;
    let policy = policies.iter().find(|p| p.provider == provider);
    let listed: Vec<_> = items.into_iter()
        .map(|item| ListedItem { plan_kind: av_core::work::import_kind(item.kind.as_deref(), policy), item })
        .collect();
    Ok(Json(listed).into_response())
}

#[derive(Deserialize)]
pub(crate) struct ProviderQuery {
    provider: ProviderId,
}

/// As colunas do board da fonte, na ordem dela; vazio quando ela não tem board.
pub(crate) async fn work_item_columns(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<ProviderQuery>,
) -> ApiResult {
    let project = project_ref(&s, id).await?;
    Ok(Json(s.integrations.columns(project, q.provider).await?).into_response())
}

pub(crate) async fn work_item(
    State(s): State<AppState>,
    Path((id, item)): Path<(Uuid, String)>,
    Query(q): Query<ProviderQuery>,
) -> ApiResult {
    let project = project_ref(&s, id).await?;
    Ok(Json(s.integrations.get(project, q.provider, &item).await?).into_response())
}

#[derive(Deserialize)]
pub(crate) struct ImageQuery {
    provider: ProviderId,
    url: String,
}

/// Uma imagem do corpo ou dos comentários do item que precisa do login da fonte. Fica fora da tabela de escopos
/// (só o token mestre), por trazer bytes da fonte.
pub(crate) async fn work_item_image(
    State(s): State<AppState>,
    Path((id, item)): Path<(Uuid, String)>,
    Query(q): Query<ImageQuery>,
) -> ApiResult {
    let project = project_ref(&s, id).await?;
    // Só o que está no item. Anexo da fonte sai por ela, com o login; imagem de fora, direto.
    let text = s.integrations.item_text(project.clone(), q.provider.clone(), &item).await?;
    if !crate::remote_image::mentions(&text, &q.url) {
        return Err(IntegrationError::Invalid("a imagem não está neste item, ou não é https".into()).into());
    }
    let image = match s.integrations.image(project, q.provider, &item, &q.url).await? {
        Some(image) => image,
        None => {
            let (bytes, mime) = crate::remote_image::fetch(&q.url).await.map_err(IntegrationError::Service)?;
            av_core::integrations::ItemImage { mime, bytes }
        }
    };
    Ok((
        [
            (header::CONTENT_TYPE, image.mime),
            (header::CACHE_CONTROL, "private, max-age=3600"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, crate::routes::FILE_CSP),
        ],
        image.bytes,
    )
        .into_response())
}

/// Os estados para os quais o item pode ir, com o atual marcado.
pub(crate) async fn work_item_states(
    State(s): State<AppState>,
    Path((id, item)): Path<(Uuid, String)>,
    Query(q): Query<ProviderQuery>,
) -> ApiResult {
    let project = project_ref(&s, id).await?;
    Ok(Json(s.integrations.states(project, q.provider, &item).await?).into_response())
}

#[derive(Deserialize)]
pub(crate) struct StateBody {
    provider: ProviderId,
    /// Um `id` de `GET .../states`.
    state: String,
}

/// Muda o estado do item na origem.
pub(crate) async fn set_work_item_state(
    State(s): State<AppState>,
    Path((id, item)): Path<(Uuid, String)>,
    Json(body): Json<StateBody>,
) -> ApiResult {
    let project = project_ref(&s, id).await?;
    s.integrations.set_state(project, body.provider.clone(), &item, &body.state).await?;
    s.work_watch.note_state(&body.provider, Some(id), &item, body.state.trim());
    Ok(Json(json!({ "ok": true })).into_response())
}

#[derive(Deserialize)]
pub(crate) struct SourceBody {
    provider: ProviderId,
    id: String,
}

/// Vincula a tarefa a um item. O título e o endereço vêm da fonte do projeto da tarefa, nunca do pedido. Lê a
/// fonte e muda para onde o comentário vai: só o token mestre.
pub(crate) async fn set_task_source(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<SourceBody>,
) -> ApiResult {
    let source = read_item(&s, id, body).await?;
    Ok(respond(blocking(&s.manager, move |m| m.set_source(id, Some(source))).await))
}

/// O item como a fonte do projeto da tarefa o descreve.
async fn read_item(s: &AppState, id: Uuid, body: SourceBody) -> ApiResult<WorkItemRef> {
    let project = blocking(&s.manager, move |m| project_of(m, &m.get_task(id)?)).await?;
    let item = s.integrations.get(project, body.provider, &body.id).await?;
    Ok(WorkItemRef { provider: item.provider, id: item.id, title: item.title, url: item.url })
}

/// Acrescenta um item de referência, lido na fonte como em [`set_task_source`].
pub(crate) async fn add_task_related(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<SourceBody>,
) -> ApiResult {
    let item = read_item(&s, id, body).await?;
    Ok(respond(blocking(&s.manager, move |m| m.set_related(id, item, true)).await))
}

/// Tira um item de referência; não lê a fonte, que pode nem existir mais.
pub(crate) async fn remove_task_related(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Query(q): Query<SourceBody>,
) -> Response {
    let item = WorkItemRef { provider: q.provider, id: q.id, title: String::new(), url: String::new() };
    respond(blocking(&s.manager, move |m| m.set_related(id, item, false)).await)
}

/// Desvincula a tarefa do item de origem.
pub(crate) async fn clear_task_source(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.set_source(id, None)).await)
}

#[derive(Deserialize)]
pub(crate) struct CommentBody {
    body: String,
}

/// Comenta na issue ou work item de onde a tarefa saiu (o resultado, editado pelo usuário).
pub(crate) async fn comment_on_source(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<CommentBody>,
) -> ApiResult {
    // A fonte vale para a pasta do projeto: a mesma regra de quando o item foi escolhido.
    let (task, project) = blocking(&s.manager, move |m| {
        let task = m.get_task(id)?;
        let project = project_of(m, &task)?;
        Ok((task, project))
    })
    .await?;
    let Some(source) = task.spec.source.clone() else {
        return Err(error(StatusCode::BAD_REQUEST, "a tarefa não saiu de uma issue nem de um work item").into());
    };
    let project_id = project.id;
    s.integrations.comment(project, source.provider.clone(), &source.id, &body.body).await?;
    s.work_watch.note_comment(&source.provider, project_id, &source.id);
    // O comentário já saiu: falhar ao registrar não pode virar um erro que convide a publicar de novo.
    let item = source.clone();
    if let Err(e) = blocking(&s.manager, move |m| m.mark_commented(id, &item)).await {
        tracing::warn!(task = %id, "comentário publicado, mas não registrado: {e}");
    }
    Ok(Json(json!({ "ok": true, "url": source.url })).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tarefa_na_worktree_de_outra_continua_no_projeto() {
        let dir = tempfile::tempdir().unwrap();
        let [app, worktree] = ["app", "wt"].map(|name| {
            std::fs::create_dir(dir.path().join(name)).unwrap();
            dir.path().join(name)
        });
        let manager = av_core::Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let project = manager.add_project(app.to_str().unwrap(), Some("loja".into())).unwrap();
        let task: av_core::Task = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": worktree, "origin_dir": project.path, "role": null,
            "model": null, "effort": null, "autonomy": "full", "isolated": false, "source": null, "status": "completed",
            "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": 0,
            "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
        })).unwrap();
        let found = project_of(&manager, &task).unwrap();
        assert_eq!((found.id, found.name.as_str()), (Some(project.id), "loja"));
    }
}
