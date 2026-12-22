//! Rotas das integrações: configuração (tela de configurações) e itens de trabalho dos projetos
//! (issues do GitHub, work items do Azure DevOps e as fontes dos plugins, `plugins/work_items.rs`): lista,
//! detalhe, comentário e mudança de estado. O provedor é um id de texto (`ProviderId`); depois de mudar o
//! estado, o core descarta as listas guardadas da fonte.

use std::path::PathBuf;

use av_core::integrations::{IntegrationError, IntegrationSettings, ProjectRef, Provider, ProviderId};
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
pub(crate) struct GithubStatusQuery {
    #[serde(default)]
    refresh: bool,
}

pub(crate) async fn github_status(State(s): State<AppState>, Query(q): Query<GithubStatusQuery>) -> Response {
    respond(s.manager.github_status(q.refresh).await)
}

/// O projeto (id, pasta e nome), ou a resposta de erro pronta.
fn project_ref(s: &AppState, id: Uuid) -> ApiResult<ProjectRef> {
    let p = s.manager.project(id)?;
    Ok(ProjectRef { id: Some(p.id), path: PathBuf::from(p.path), name: p.name })
}

/// Projeto e configuração atual.
fn context(s: &AppState, id: Uuid) -> ApiResult<(ProjectRef, IntegrationSettings)> {
    let project = project_ref(s, id)?;
    let settings = s.manager.integration_settings()?;
    Ok((project, settings))
}

/// O projeto cadastrado que contém a pasta (o mais específico); fora deles, só a pasta (valem só as
/// fontes embutidas, que dependem do remote).
fn project_for_dir(s: &AppState, dir: &str) -> ApiResult<ProjectRef> {
    let projects = s.manager.projects()?;
    let path = std::path::Path::new(dir);
    Ok(projects
        .into_iter()
        .filter(|p| path.starts_with(&p.path))
        .max_by_key(|p| p.path.len())
        .map(|p| ProjectRef { id: Some(p.id), path: PathBuf::from(dir), name: p.name })
        .unwrap_or_else(|| PathBuf::from(dir).into()))
}

pub(crate) fn integration_error(e: IntegrationError) -> Response {
    let status = match &e {
        // O app relê as fontes do projeto ao ver este código: o GitHub já não está entre elas.
        IntegrationError::IssuesDisabled(_) => {
            let body = json!({ "error": e.to_string(), "code": "issues_disabled" });
            return (StatusCode::CONFLICT, Json(body)).into_response();
        }
        IntegrationError::NotConfigured(_) | IntegrationError::Missing(..) | IntegrationError::Invalid(_) => {
            StatusCode::BAD_REQUEST
        }
        IntegrationError::NotFound(_) => StatusCode::NOT_FOUND,
        // A CLI respondeu com erro: sem login, sem acesso ou fora do ar.
        IntegrationError::Cli(_) => StatusCode::BAD_GATEWAY,
        IntegrationError::Other(_) => {
            tracing::error!("erro na integração: {e}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    error(status, &e.to_string())
}

/// Configuração salva e onde estão `gh` e `az`.
pub(crate) async fn get_settings(State(s): State<AppState>) -> ApiResult {
    let settings = s.manager.integration_settings()?;
    Ok(Json(json!({ "settings": settings, "clis": s.integrations.status() })).into_response())
}

pub(crate) async fn save_settings(State(s): State<AppState>, Json(settings): Json<IntegrationSettings>) -> Response {
    s.integrations.forget_issues_off();
    respond(s.manager.save_integration_settings(settings))
}

#[derive(Deserialize)]
pub(crate) struct TestBody {
    provider: Provider,
    /// A configuração da tela, ainda não salva.
    settings: IntegrationSettings,
}

pub(crate) async fn test_connection(State(s): State<AppState>, Json(body): Json<TestBody>) -> ApiResult {
    Ok(Json(s.integrations.test(body.provider, body.settings).await?).into_response())
}

/// Fontes de itens que valem para o projeto (pode haver GitHub e Azure DevOps juntos).
pub(crate) async fn project_sources(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    let (project, settings) = context(&s, id)?;
    Ok(Json(s.integrations.sources(project, &settings).await?).into_response())
}

#[derive(Deserialize)]
pub(crate) struct WorkItemsQuery {
    provider: ProviderId,
    q: Option<String>,
    /// Ignora a lista guardada (1 minuto) e consulta a CLI de novo.
    #[serde(default)]
    refresh: bool,
    /// Troca, só nesta consulta, o "atribuídos a mim" da configuração (janela Work Items).
    mine: Option<bool>,
    /// Troca, só nesta consulta, o "sprint atual" do Azure DevOps (precisa do time configurado).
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
    let (project, mut settings) = context(&s, id)?;
    if let Some(mine) = q.mine {
        settings.github.assigned_to_me = mine;
        settings.azure_devops.assigned_to_me = mine;
    }
    if let Some(sprint) = q.sprint {
        if sprint && settings.azure_devops.team.trim().is_empty() {
            return Err(error(StatusCode::BAD_REQUEST, "a sprint atual depende do time (Configurações → Integrações)").into());
        }
        settings.azure_devops.current_sprint = sprint;
    }
    let provider = q.provider.clone();
    let items = s.integrations.list(project, q.provider, &settings, q.q.as_deref(), q.refresh).await?;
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
    let (project, settings) = context(&s, id)?;
    Ok(Json(s.integrations.columns(project, q.provider, &settings).await?).into_response())
}

pub(crate) async fn work_item(
    State(s): State<AppState>,
    Path((id, item)): Path<(Uuid, String)>,
    Query(q): Query<ProviderQuery>,
) -> ApiResult {
    let (project, settings) = context(&s, id)?;
    Ok(Json(s.integrations.get(project, q.provider, &settings, &item).await?).into_response())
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
    let (project, settings) = context(&s, id)?;
    // Anexo da fonte sai por ela, com o login; imagem de fora, direto, se estiver no item.
    let image = match s.integrations.owns_image(project.clone(), q.provider.clone(), &settings, &item, &q.url).await {
        Err(e) => Err(e),
        Ok(true) => s.integrations.image(project, q.provider, &settings, &item, &q.url).await,
        Ok(false) => match s.integrations.item_text(project, q.provider, &settings, &item).await {
            Err(e) => Err(e),
            Ok(text) if !crate::remote_image::mentions(&text, &q.url) => {
                Err(IntegrationError::Invalid("a imagem não está neste item, ou não é https".into()))
            }
            Ok(_) => crate::remote_image::fetch(&q.url)
                .await
                .map(|(bytes, mime)| av_core::integrations::ItemImage { mime, bytes })
                .map_err(IntegrationError::Cli),
        },
    };
    let image = image?;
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
    let (project, settings) = context(&s, id)?;
    Ok(Json(s.integrations.states(project, q.provider, &settings, &item).await?).into_response())
}

#[derive(Deserialize)]
pub(crate) struct StateBody {
    provider: ProviderId,
    /// Um `id` de `GET .../states`.
    state: String,
}

/// Muda o estado do item na origem (`gh issue close`/`reopen`, `az boards work-item update --state` ou o
/// plugin da fonte).
pub(crate) async fn set_work_item_state(
    State(s): State<AppState>,
    Path((id, item)): Path<(Uuid, String)>,
    Json(body): Json<StateBody>,
) -> ApiResult {
    let (project, settings) = context(&s, id)?;
    s.integrations.set_state(project, body.provider.clone(), &settings, &item, &body.state).await?;
    s.work_watch.note_state(&body.provider, &item, body.state.trim());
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
    let task = s.manager.get_task(id)?;
    let settings = s.manager.integration_settings()?;
    let project = project_for_dir(s, &task.spec.cwd)?;
    let item = s.integrations.get(project, body.provider, &settings, &body.id).await?;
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
    let task = s.manager.get_task(id)?;
    let Some(source) = task.spec.source.clone() else {
        return Err(error(StatusCode::BAD_REQUEST, "a tarefa não saiu de uma issue nem de um work item").into());
    };
    let settings = s.manager.integration_settings()?;
    // A fonte vale para a pasta do projeto: a mesma regra de quando o item foi escolhido.
    let project = project_for_dir(&s, &task.spec.cwd)?;
    s.integrations.comment(project, source.provider.clone(), &settings, &source.id, &body.body).await?;
    s.work_watch.note_comment(&source.provider, &source.id);
    // O comentário já saiu: falhar ao registrar não pode virar um erro que convide a publicar de novo.
    let item = source.clone();
    if let Err(e) = blocking(&s.manager, move |m| m.mark_commented(id, &item)).await {
        tracing::warn!(task = %id, "comentário publicado, mas não registrado: {e}");
    }
    Ok(Json(json!({ "ok": true, "url": source.url })).into_response())
}
