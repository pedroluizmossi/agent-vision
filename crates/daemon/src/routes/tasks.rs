//! Tarefas: lista, filtros, envio, ações, eventos, árvore, exportação, diff e worktree.

use std::collections::BTreeMap;

use av_core::providers::pulls::PullWords;
use av_core::task_pull::PullText;
use av_core::{ManagerError, ProjectScope, SourceFilter, SubmitOptions, TaskFilter, TaskSpec};
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{ApiResult, BaseQuery, blocking, download, error, respond};
use crate::AppState;
use crate::scopes::{Caller, forbidden};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/tasks", get(list_tasks).post(create_task))
        .route("/api/tasks/resolve/prefix", get(resolve_task_prefix))
        .route("/api/tasks/dashboard", get(dashboard_tasks))
        .route("/api/tasks/counts", get(task_counts))
        .route("/api/tasks/export.csv", get(export_tasks_csv))
        .route("/api/tasks/prune", post(prune_tasks))
        .route("/api/tasks/cancel-all", post(cancel_all))
        .route("/api/tasks/preview", post(preview_task))
        .route("/api/tasks/wait", post(wait_tasks))
        .route("/api/tasks/activity", get(task_activity))
        .route("/api/worktrees", get(worktrees))
        .route("/api/worktrees/checks", get(worktree_checks))
        .route("/api/search", get(search))
        .route("/api/tasks/{id}", get(get_task).delete(delete_task))
        .route("/api/tasks/{id}/annotate", post(annotate_task))
        .route("/api/tasks/{id}/meta", put(set_meta))
        .route("/api/tasks/{id}/close", post(close_task))
        .route("/api/tasks/{id}/promote", post(promote_chat))
        .route("/api/tasks/{id}/events", get(task_events))
        .route("/api/tasks/{id}/export", get(export_task))
        .route("/api/tasks/{id}/tree", get(task_tree))
        .route("/api/tasks/{id}/subagents", get(cli_subagents))
        .route("/api/tasks/{id}/subagents/{subagent}", get(cli_subagent_conversation))
        .route("/api/tasks/{id}/cancel", post(cancel_task))
        .route("/api/tasks/{id}/start-now", post(start_now))
        .route("/api/tasks/{id}/retry", post(retry_task))
        .route("/api/tasks/{id}/deliveries", get(task_deliveries))
        .route("/api/tasks/{id}/notes", get(task_notes))
        .route("/api/tasks/{id}/deliveries/retry", post(retry_deliveries))
        .route("/api/tasks/{id}/messages", post(send_message))
        .route("/api/tasks/{id}/warm", post(warm_session))
        // Os pedidos à sessão da CLI fora de um turno (ADR 0059): sem linha em `scopes.rs`, só o token mestre.
        .route("/api/tasks/{id}/mcp", get(task_mcp))
        .route("/api/tasks/{id}/aside", post(ask_aside))
        .route("/api/tasks/{id}/rewind/{seq}", get(rewind_preview).post(rewind_task))
        .route("/api/tasks/{id}/fork", post(fork_task))
        // Aprovar ou negar uma ferramenta (ADR 0028): sem linha em `scopes.rs`, só o token mestre responde.
        .route("/api/tasks/{id}/permissions/{request_id}", post(answer_permission))
        .route("/api/tasks/{id}/background", post(move_to_background))
        .route("/api/tasks/{id}/background/{task_id}", get(background_command))
        .route("/api/tasks/{id}/background/{task_id}/stop", post(stop_background))
        .route("/api/tasks/{id}/questions/{number}/answer", post(answer_question))
        .route("/api/tasks/{id}/queue/{item}", delete(unqueue_message))
        .route("/api/tasks/{id}/queue/{item}/send", post(send_queued_now))
        .route("/api/tasks/{id}/queue/{item}/move", post(move_queued))
        .route(
            "/api/tasks/{id}/attachments",
            post(upload_attachment).layer(axum::extract::DefaultBodyLimit::max(av_core::manager::MAX_ATTACHMENT_BYTES + 1024)),
        )
        .route("/api/tasks/{id}/attachments/{name}", get(get_attachment))
        // Imagem de fora citada numa resposta do agent (ADR 0030): sem linha em `scopes.rs`, só o token mestre.
        .route("/api/tasks/{id}/remote-image", get(remote_image))
        .route(
            "/api/attachments",
            post(upload_pending_attachment).layer(axum::extract::DefaultBodyLimit::max(av_core::manager::MAX_ATTACHMENT_BYTES + 1024)),
        )
        .route("/api/tasks/{id}/review", get(task_review))
        .route("/api/tasks/{id}/patch", get(task_patch))
        .route("/api/tasks/{id}/worktree/merge", post(merge_worktree))
        .route("/api/tasks/{id}/pull", post(publish_pull))
        .route("/api/tasks/{id}/pull/text", get(pull_draft).put(edit_pull))
        .route("/api/tasks/{id}/pull/candidates", get(pull_candidates))
        .route("/api/tasks/{id}/pull/link", post(link_pull))
        .route("/api/tasks/{id}/pull/refresh", post(refresh_pull))
        .route("/api/tasks/{id}/pull/fix", post(fix_pull))
        .route("/api/tasks/{id}/links", put(set_link))
        .route("/api/tasks/{id}/links/refresh", post(refresh_links))
        .route("/api/tasks/{id}/github-links", put(set_link))
        .route("/api/tasks/{id}/github-links/refresh", post(refresh_links))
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
    q: Option<String>,
    /// Data RFC 3339: esconde as tarefas que terminaram antes dela.
    since: Option<String>,
    /// Só tarefas com esta etiqueta.
    label: Option<String>,
    /// Chats do painel: `true` só eles, `all` junto com as tarefas. Sem o parâmetro, ficam de fora.
    chat: Option<String>,
    /// Origem dos chats (`panel`, `help`, `planning`); vale junto com `chat=true`.
    chat_kind: Option<String>,
    /// `true`: só as tarefas principais (sem pai); `false`: só as subtarefas.
    roots: Option<String>,
    /// `true`: só as tarefas cujo trabalho não acabou.
    active: Option<String>,
    /// Provedor dos itens de origem (`github`, `azure_devops`); vale junto com `source_ids`.
    source: Option<String>,
    /// Ids dos itens de origem, separados por vírgula (até [`SOURCE_IDS`]).
    source_ids: Option<String>,
    /// Endereço da fonte: só os itens que moram ali, em qualquer projeto.
    source_home: Option<String>,
    /// `true`: também as tarefas que citam o item como referência.
    source_related: Option<String>,
}

/// Quantos itens de origem um filtro aceita (a janela Work Items pede os da lista de uma vez).
const SOURCE_IDS: usize = 200;

impl FilterQuery {
    fn parse(self) -> Result<TaskFilter, ManagerError> {
        let invalid = |what: &str, value: &str| ManagerError::Invalid(format!("{what} inválido: {value}"));
        let project = match self.project.as_deref().filter(|p| !p.is_empty()) {
            None => None,
            Some("unassigned") => Some(ProjectScope::Unassigned),
            Some(value) if value.starts_with("workspace:") => Some(ProjectScope::Workspace(
                value["workspace:".len()..].parse().map_err(|_| invalid("espaço", value))?,
            )),
            Some("none") => Some(ProjectScope::Outside),
            Some(id) => Some(ProjectScope::Project(id.parse().map_err(|_| invalid("projeto", id))?)),
        };
        let parse = |value: Option<String>| value.filter(|v| !v.is_empty());
        Ok(TaskFilter {
            project,
            agent: parse(self.agent).map(|a| a.parse()).transpose().map_err(ManagerError::Invalid)?,
            status: parse(self.status).map(|s| s.parse()).transpose().map_err(ManagerError::Invalid)?,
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
            chat_kind: parse(self.chat_kind).map(|k| k.parse()).transpose().map_err(ManagerError::Invalid)?,
            roots: parse(self.roots)
                .map(|r| r.parse::<bool>().map_err(|_| invalid("roots", &r)))
                .transpose()?,
            active: parse(self.active)
                .map(|a| a.parse::<bool>().map_err(|_| invalid("active", &a)))
                .transpose()?
                .unwrap_or(false),
            source: match (parse(self.source), parse(self.source_ids)) {
                // Vazios contam como ausentes, como nos outros filtros (`parse`).
                (None, None) if parse(self.source_home.clone()).is_none() && parse(self.source_related.clone()).is_none() => None,
                (Some(provider), Some(ids)) => {
                    let ids: Vec<String> =
                        ids.split(',').map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned).collect();
                    if ids.is_empty() || ids.len() > SOURCE_IDS {
                        return Err(invalid("source_ids", &ids.len().to_string()));
                    }
                    Some(SourceFilter {
                        provider: provider.parse().map_err(ManagerError::Invalid)?,
                        ids,
                        home: parse(self.source_home),
                        related: parse(self.source_related)
                            .map(|r| r.parse::<bool>().map_err(|_| invalid("source_related", &r)))
                            .transpose()?
                            .unwrap_or(false),
                    })
                }
                _ => return Err(ManagerError::Invalid("source e source_ids vão juntos".into())),
            },
        })
    }
}

/// Prefixo dos filtros de `meta` na lista: `meta.<chave>=<valor>` (a chave já tem o namespace,
/// como em `meta.workflow.step=revisar`).
const META_FILTER: &str = "meta.";

/// Filtros de automação da lista: pares de `meta` e `client_ref`.
#[derive(Default)]
struct AutomationFilters {
    meta: Vec<(String, String)>,
    client_ref: Option<String>,
}

/// Os pares `meta.<chave>=<valor>` e o `client_ref` da query string da lista.
fn automation_filters(pairs: Vec<(String, String)>) -> Result<AutomationFilters, ManagerError> {
    let mut found = AutomationFilters::default();
    for (key, value) in pairs {
        if let Some(key) = key.strip_prefix(META_FILTER) {
            found.meta.push((key.to_owned(), value));
        } else if key == "client_ref" && !value.is_empty() && found.client_ref.replace(value).is_some() {
            return Err(ManagerError::Invalid("client_ref aparece mais de uma vez".into()));
        }
    }
    Ok(found)
}

async fn list_tasks(
    State(s): State<AppState>,
    Query(q): Query<ListQuery>,
    Query(filter): Query<FilterQuery>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> ApiResult {
    let filter = filter.parse()?;
    let AutomationFilters { meta, client_ref } = automation_filters(pairs)?;
    let limit = q.limit.unwrap_or(200).min(1000);
    if meta.is_empty() && client_ref.is_none() {
        return Ok(respond(blocking(&s.manager, move |m| m.list_tasks(limit, q.before, &filter)).await));
    }
    Ok(respond(
        blocking(&s.manager, move |m| m.list_tasks_with_meta(limit, q.before, &filter, &meta, client_ref.as_deref()))
            .await,
    ))
}

#[derive(Deserialize)]
struct PrefixQuery {
    prefix: String,
}

async fn resolve_task_prefix(State(s): State<AppState>, Query(q): Query<PrefixQuery>) -> ApiResult {
    let prefix = q.prefix.trim().to_string();
    // Prefixo vazio casaria com toda tarefa: com uma só no banco, `av show ""` abriria essa.
    if prefix.is_empty() {
        return Err(error(StatusCode::BAD_REQUEST, "informe o começo do id da tarefa").into());
    }
    let lookup = prefix.clone();
    let (id, count) = blocking(&s.manager, move |m| m.task_prefix_matches(&lookup)).await?;
    Ok(match (id, count) {
        (Some(id), 1) => Json(id).into_response(),
        (_, 0) => error(StatusCode::NOT_FOUND, &format!("nenhuma tarefa com id começando por `{prefix}`")),
        _ => error(StatusCode::CONFLICT, &format!("prefixo `{prefix}` é ambíguo ({count} tarefas)")),
    })
}

#[derive(Deserialize)]
struct CsvQuery {
    /// `,` (padrão) ou `;` (o do Excel em português, com vírgula decimal).
    sep: Option<String>,
    limit: Option<usize>,
}

/// As tarefas do filtro (mais recentes primeiro, até 5000) em CSV, como anexo.
async fn export_tasks_csv(State(s): State<AppState>, Query(q): Query<CsvQuery>, Query(filter): Query<FilterQuery>) -> ApiResult {
    let filter = filter.parse()?;
    let sep = match q.sep.as_deref() {
        None | Some(",") => ',',
        Some(";") => ';',
        Some(other) => return Err(error(StatusCode::BAD_REQUEST, &format!("separador inválido: {other}")).into()),
    };
    let limit = q.limit.unwrap_or(5000).min(5000);
    let tasks = blocking(&s.manager, move |m| m.list_tasks(limit, None, &filter)).await?;
    let body = format!("\u{feff}{}", av_core::export::tasks_csv(&tasks, sep));
    Ok(download("text/csv; charset=utf-8", "agent-vision-tarefas.csv", body))
}

async fn dashboard_tasks(State(s): State<AppState>) -> ApiResult {
    Ok(respond(blocking(&s.manager, move |m| m.dashboard_tasks()).await))
}

async fn task_counts(State(s): State<AppState>, Query(q): Query<FilterQuery>) -> ApiResult {
    let filter = q.parse()?;
    Ok(respond(blocking(&s.manager, move |m| m.task_counts(&filter)).await))
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    limit: Option<usize>,
    project: Option<String>,
}

pub(super) fn project_scope(project: Option<String>) -> Result<Option<ProjectScope>, ManagerError> {
    Ok(FilterQuery { project, ..Default::default() }.parse()?.project)
}

async fn search(State(s): State<AppState>, Query(q): Query<SearchQuery>) -> ApiResult {
    let scope = project_scope(q.project)?;
    Ok(respond(
        blocking(&s.manager, move |m| m.search_scope(&q.q, q.limit.unwrap_or(50), scope)).await,
    ))
}

#[derive(Deserialize, Default)]
struct CancelAllBody {
    project: Option<Uuid>,
}

async fn cancel_all(State(s): State<AppState>, Json(body): Json<CancelAllBody>) -> ApiResult<Json<serde_json::Value>> {
    let cancelled = s.manager.cancel_all(body.project)?;
    Ok(Json(json!({ "cancelled": cancelled })))
}

async fn worktrees(State(s): State<AppState>) -> Response {
    respond(s.manager.worktree_report().await)
}

async fn worktree_checks(State(s): State<AppState>) -> Response {
    respond(s.manager.worktree_checks().await)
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
    respond(s.manager.promote_chat(id))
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

async fn start_now(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    s.manager.start_now(id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    s.manager.delete_task(id)?;
    Ok(StatusCode::NO_CONTENT)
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

/// Se o namespace de `meta` é de um plugin instalado: um token externo não grava nele (o plugin grava
/// só no dele, e o usuário, pelo token mestre, em todos). O namespace de um plugin é o id dele, que é
/// o nome da pasta: vale para todo plugin instalado, ligado ou não, para ninguém plantar chaves que
/// ele leria como suas ao ser ligado. O namespace já passou pela regra das chaves de `meta`
/// (`[a-z0-9_-]`, sem ponto nem barra); fora dela a resposta é `false`, e a consulta não sai da pasta.
pub(crate) fn reserved_namespace(state: &AppState, namespace: &str) -> bool {
    // Esta checagem pode rodar antes de o core validar a chave: confere os caracteres aqui também.
    let plain = !namespace.is_empty()
        && namespace.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'));
    plain && state.plugins.dir().is_some_and(|dir| dir.join(namespace).join("plugin.toml").is_file())
}

/// Namespaces de `meta` que só o daemon (e o token mestre) grava: a origem das execuções de bots e agendamentos, o passo
/// de workflow que a tarefa executa (e a worktree cujo diff ela lê), e o papel, o nível e a origem das conversas do
/// assistente (ADR 0039), que é o que dá a uma tarefa o poder de mudar o agent-vision. O papel da orquestração direta (ADR
/// 0076) entra pelo mesmo motivo: tirá-lo soltaria a conversa antes de o usuário aprovar o plano.
const DAEMON_META_NAMESPACES: [&str; 6] =
    ["bot", "schedule", "continuous", "workflow-run", av_core::assistant::META_NAMESPACE, av_core::direct::META_NAMESPACE];

/// Confere se `caller` pode gravar estas chaves de `meta`: o plugin só no próprio namespace (menos a
/// marca de origem, [`ORIGIN_KEY`], que é do daemon), o token externo fora dos namespaces de plugins, o
/// mestre em todos. As outras regras da chave (formato, tamanho) ficam com o core.
/// Devolve a recusa (403) da primeira chave proibida, se houver.
fn check_meta_keys<'a>(state: &AppState, caller: &Caller, keys: impl IntoIterator<Item = &'a String>) -> Option<Response> {
    let origin = origin_meta(caller).map(|(key, _)| key);
    keys.into_iter()
        .find(|key| {
            let namespace = av_core::meta_namespace(key);
            match caller {
                Caller::Master => false,
                // `bot.*` e `schedule.*` dizem quem abriu a tarefa e quem a alcança pelo terminal (ADR 0034):
                // fora do token mestre, só o daemon grava, mesmo um plugin cujo id fosse `bot`.
                _ if DAEMON_META_NAMESPACES.contains(&namespace) => true,
                Caller::Plugin { .. } => caller.meta_namespace() != Some(namespace) || origin.as_ref() == Some(*key),
                Caller::External { .. } => reserved_namespace(state, namespace),
            }
        })
        .map(|key| forbidden_meta(key))
}

/// Sufixo da chave de `meta` que marca a tarefa criada (ou reenviada) por um plugin: `<id>.by = "plugin"`,
/// no namespace dele. Só o daemon grava essa chave; o plugin não a muda nem apaga.
pub(crate) const ORIGIN_KEY: &str = "by";

/// A marca de origem que o daemon põe nas tarefas de um plugin.
pub(crate) fn origin_meta(caller: &Caller) -> Option<(String, String)> {
    match caller {
        Caller::Plugin { id, .. } => Some((format!("{id}.{ORIGIN_KEY}"), "plugin".to_owned())),
        _ => None,
    }
}

/// O teto das tarefas que um plugin cria ou continua (decisão 0011): a autonomia não passa da aprovada
/// (`max_autonomy`) e a pasta fica dentro de um projeto cadastrado. Vale no envio, no reenvio, na
/// mensagem que continua uma tarefa, no modelo e na sessão continuada. Para as outras identidades,
/// nada muda. Devolve a recusa (403).
pub(crate) fn plugin_task_limits(s: &AppState, caller: &Caller, autonomy: av_core::Autonomy, cwd: &str) -> Option<Response> {
    let Caller::Plugin { id, max_autonomy, .. } = caller else { return None };
    if autonomy > *max_autonomy {
        return Some(forbidden(&format!(
            "o plugin {id} só cria ou continua tarefas com autonomia até {} (pedida: {})",
            autonomy_name(*max_autonomy),
            autonomy_name(autonomy)
        )));
    }
    if !inside_project(s, cwd) {
        return Some(forbidden(&format!("o plugin {id} só cria ou continua tarefas dentro de um projeto cadastrado")));
    }
    None
}

fn autonomy_name(autonomy: av_core::Autonomy) -> &'static str {
    match autonomy {
        av_core::Autonomy::ReadOnly => "read_only",
        av_core::Autonomy::Full => "full",
    }
}

/// `cwd` (caminho absoluto, seguido até o fim) fica dentro de um projeto cadastrado?
fn inside_project(s: &AppState, cwd: &str) -> bool {
    let path = std::path::Path::new(cwd);
    let Ok(cwd) = path.canonicalize().map_err(|_| ()).and_then(|p| if path.is_absolute() { Ok(p) } else { Err(()) }) else {
        return false;
    };
    s.manager.projects().is_ok_and(|projects| {
        projects
            .iter()
            .filter_map(|p| std::path::Path::new(&p.path).canonicalize().ok())
            .any(|root| cwd.starts_with(root))
    })
}

/// Para as rotas que continuam uma tarefa existente (`/retry`, `/messages`): o teto do plugin vale para
/// a tarefa como ela está. Tarefa que não existe segue para o handler, que responde 404.
///
/// A conversa do assistente (ADR 0039) só é continuada pelo token mestre: quem fala com ela dirige um agent que
/// muda o agent-vision, então um token com `tasks:write` não manda mensagem, não reenvia nem fura a fila dela. A orquestração
/// direta (ADR 0076) segue a mesma regra: a autonomia dela sobe com a aprovação, e não com o teto de quem escreve.
fn plugin_limits_for_task(s: &AppState, caller: &Caller, id: Uuid) -> Option<Response> {
    if caller.is_master() {
        return None;
    }
    let task = s.manager.get_task(id).ok()?;
    if av_core::Manager::uses_assistant_tools(&task) {
        return Some(forbidden("a conversa do assistente só é continuada pelo token mestre"));
    }
    if av_core::direct::is_direct(&task) {
        return Some(forbidden("a orquestração direta só é continuada pelo token mestre"));
    }
    if !matches!(caller, Caller::Plugin { .. }) {
        return None;
    }
    plugin_task_limits(s, caller, task.spec.autonomy, &task.spec.cwd)
}

fn forbidden_meta(key: &str) -> Response {
    forbidden(&format!("sem permissão para gravar a chave de meta \"{key}\""))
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
    let spec: TaskSpec = serde_json::from_value(body)
        .map_err(|e| error(StatusCode::UNPROCESSABLE_ENTITY, &format!("corpo inválido: {e}")))?;
    if let Some(denied) = check_meta_keys(&s, &caller, meta.keys()) {
        return Err(denied.into());
    }
    if let Some(denied) = plugin_task_limits(&s, &caller, spec.autonomy, &spec.cwd) {
        return Err(denied.into());
    }
    // Sem lista, a tarefa recebe as camadas que o usuário configurou; com lista, só o mestre.
    if let Some(denied) = super::tools_need_master(&caller, spec.connections.is_some() || spec.skills.is_some()) {
        return Err(denied.into());
    }
    if let Some((key, value)) = origin_meta(&caller) {
        meta.insert(key, value);
    }
    let options = SubmitOptions { meta, client_ref, attachments, work_id, ..SubmitOptions::default() };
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

async fn cancel_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    s.manager.cancel(id)?;
    Ok(StatusCode::ACCEPTED)
}

async fn task_deliveries(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.deliveries(id)).await)
}

async fn task_notes(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.task_notes(id)).await)
}

async fn retry_deliveries(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.retry_deliveries(id)).await)
}

async fn retry_task(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id) {
        return Err(denied.into());
    }
    let extra = origin_meta(&caller).into_iter().collect();
    let task = s.manager.retry_with(id, extra)?;
    Ok((StatusCode::CREATED, Json(task)).into_response())
}

#[derive(Deserialize)]
struct MessageBody {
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
}

async fn send_message(
    State(s): State<AppState>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(body): Json<MessageBody>,
) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id) {
        return Err(denied.into());
    }
    // A autonomia nova também respeita o teto do plugin.
    if let Some(autonomy) = body.autonomy
        && let Ok(task) = s.manager.get_task(id)
        && let Some(denied) = plugin_task_limits(&s, &caller, autonomy, &task.spec.cwd)
    {
        return Err(denied.into());
    }
    if body.queue && (body.autonomy.is_some() || body.model.is_some()) {
        return Err(error(StatusCode::BAD_REQUEST, "autonomia e modelo valem só no envio imediato, não na fila").into());
    }
    if body.panel.as_ref().is_some_and(|panel| !panel.is_valid()) {
        return Err(error(StatusCode::BAD_REQUEST, "painel inválido").into());
    }
    // O tipo do anexo sai do conteúdo: ler os arquivos fica fora do runtime.
    let names = body.attachments;
    let attachments = blocking(&s.manager, move |m| m.resolve_attachments(id, &names)).await?;
    let before = if body.panel.is_some() { s.manager.get_task(id)?.queue.last().map(|q| q.id) } else { None };
    let mut task = if body.queue {
        let options = av_core::MessageOptions { attachments, effort: body.effort, enter_turn: body.enter_turn, ..Default::default() };
        s.manager.queue_message_opts(id, body.text, options)?
    } else {
        let options = av_core::MessageOptions { attachments, autonomy: body.autonomy, model: body.model, effort: body.effort, enter_turn: body.enter_turn };
        s.manager.send_message_with(id, body.text, options)?
    };
    if let Some(panel) = body.panel {
        let queued = task.queue.last().map(|q| q.id).filter(|last| Some(*last) != before);
        task = s.manager.record_panel_answer(id, panel, queued)?;
    }
    Ok((StatusCode::ACCEPTED, Json(task)).into_response())
}

/// Abre a sessão viva de uma tarefa ociosa antes da primeira mensagem (ADR 0028), para o app chamar quando o usuário
/// começa a digitar. Responde `200 {outcome}` mesmo quando não abre nada (teto cheio, tarefa ocupada, sem sessão):
/// não é erro, é só não aquecer. Um plugin segue o teto dele, como ao mandar mensagem.
async fn warm_session(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id) {
        return Err(denied.into());
    }
    let outcome = s.manager.warm_session(id).await?;
    Ok(Json(json!({ "outcome": outcome })).into_response())
}

/// Os servidores MCP que a CLI da tarefa carregou, os que não conectaram primeiro.
async fn task_mcp(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    Ok(Json(json!({ "servers": s.manager.task_mcp(id).await? })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextBody {
    text: String,
}

/// Uma pergunta com o contexto da conversa, que não entra nela nem para o turno em andamento.
async fn ask_aside(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<TextBody>) -> ApiResult {
    Ok(Json(json!({ "answer": s.manager.ask_aside(id, &body.text).await? })).into_response())
}

/// O que voltar à mensagem `seq` mudaria.
async fn rewind_preview(State(s): State<AppState>, Path((id, seq)): Path<(Uuid, u64)>) -> ApiResult {
    Ok(Json(s.manager.rewind_preview(id, seq).await?).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RewindBody {
    /// Volta também os arquivos.
    #[serde(default)]
    files: bool,
}

async fn rewind_task(State(s): State<AppState>, Path((id, seq)): Path<(Uuid, u64)>, Json(body): Json<RewindBody>) -> ApiResult {
    Ok(Json(json!({ "text": s.manager.rewind(id, seq, body.files).await? })).into_response())
}

/// Uma tarefa nova com uma cópia da conversa.
async fn fork_task(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<TextBody>) -> ApiResult {
    Ok((StatusCode::CREATED, Json(s.manager.fork_task(id, body.text).await?)).into_response())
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
struct PermissionBody {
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
async fn answer_permission(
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
struct AnswerBody {
    #[serde(flatten)]
    answer: av_core::questions::QuestionAnswer,
    #[serde(default)]
    attachments: Vec<String>,
    autonomy: Option<av_core::Autonomy>,
    model: Option<String>,
    effort: Option<String>,
    #[serde(default)]
    enter_turn: bool,
}

/// Responde a uma pergunta que o agent deixou (`question_create`): `{option}` com a letra ou `{text}`. Devolve a tarefa. Só
/// o token mestre: quem responde é o usuário, e não um plugin nem outro agent.
async fn answer_question(
    State(s): State<AppState>,
    Path((id, number)): Path<(Uuid, u32)>,
    Json(body): Json<AnswerBody>,
) -> Response {
    let answer = move |m: &av_core::Manager| {
        let attachments = m.resolve_attachments(id, &body.attachments)?;
        let options = av_core::MessageOptions { attachments, autonomy: body.autonomy, model: body.model, effort: body.effort, enter_turn: body.enter_turn };
        m.answer_question_with(id, number, &body.answer, options)
    };
    respond(blocking(&s.manager, answer).await)
}

/// Passa para o segundo plano o comando que segura o turno, para o agent voltar a responder. `204` quando a CLI recebeu o
/// pedido. Em algumas CLIs ele é uma mensagem na conversa, então um plugin segue o teto dele.
async fn move_to_background(State(s): State<AppState>, caller: Caller, Path(id): Path<Uuid>) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id) {
        return Err(denied.into());
    }
    s.manager.move_to_background(id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Os subagentes que a CLI abriu na tarefa, com o estado e a última ação. Vem do histórico dela, sem o índice.
async fn cli_subagents(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.cli_subagents(id)).await)
}

/// A conversa de um subagente da tarefa, no formato da conversa de uma sessão.
async fn cli_subagent_conversation(State(s): State<AppState>, Path((id, subagent)): Path<(Uuid, String)>) -> ApiResult {
    match blocking(&s.manager, move |m| m.cli_subagent_conversation(id, &subagent)).await? {
        Some(events) => Ok(Json(events).into_response()),
        None => Err(error(StatusCode::NOT_FOUND, "subagente não encontrado nesta tarefa").into()),
    }
}

/// O comando em segundo plano e o fim da saída dele (ADR 0063). Só o token mestre: a saída pode ter qualquer coisa.
async fn background_command(State(s): State<AppState>, Path((id, task_id)): Path<(Uuid, String)>) -> Response {
    respond(blocking(&s.manager, move |m| m.background_command(id, &task_id)).await)
}

/// Encerra um comando que a CLI da tarefa deixou em segundo plano (ADR 0032). `204` quando a CLI recebeu o pedido;
/// o fim chega pelo evento `background_tasks`.
async fn stop_background(State(s): State<AppState>, Path((id, task_id)): Path<(Uuid, String)>) -> ApiResult<StatusCode> {
    s.manager.stop_background(id, &task_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Tira uma mensagem da fila da tarefa sem enviá-la.
async fn unqueue_message(State(s): State<AppState>, Path((id, item)): Path<(Uuid, Uuid)>) -> Response {
    respond(s.manager.unqueue_message(id, item))
}

#[derive(Deserialize)]
struct RemoteImageQuery {
    url: String,
}

/// Uma imagem de fora (`https`) que o agent pôs numa resposta da tarefa, baixada pelo daemon com as regras de
/// [`crate::remote_image`] (endereço público, sem credencial, tipo pelos bytes), para o app mostrar quando o usuário
/// pede. Só baixa a URL que está numa mensagem do agent desta tarefa: o daemon não busca endereço qualquer.
async fn remote_image(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<RemoteImageQuery>) -> ApiResult {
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
            (header::CONTENT_SECURITY_POLICY, super::FILE_CSP),
        ],
        bytes,
    )
        .into_response())
}

/// "Enviar agora" de uma mensagem da fila (ADR 0030): parada, a tarefa recebe já; no meio de um turno, ela vai para o
/// começo da fila e, na sessão viva do Claude Code, entra no turno em andamento.
/// Um plugin segue o teto dele, como ao mandar mensagem.
async fn send_queued_now(State(s): State<AppState>, caller: Caller, Path((id, item)): Path<(Uuid, Uuid)>) -> ApiResult {
    if let Some(denied) = plugin_limits_for_task(&s, &caller, id) {
        return Err(denied.into());
    }
    Ok(Json(s.manager.send_queued_now(id, item)?).into_response())
}

#[derive(Deserialize)]
struct MoveBody {
    /// A nova posição, contando do zero.
    to: usize,
}

/// Muda a posição de uma mensagem na fila.
async fn move_queued(State(s): State<AppState>, Path((id, item)): Path<(Uuid, Uuid)>, Json(body): Json<MoveBody>) -> Response {
    respond(s.manager.move_queued(id, item, body.to))
}

/// `?name=`: o nome do arquivo no cliente, que vira parte do nome guardado (limpo pelo daemon).
#[derive(Deserialize)]
struct AttachmentQuery {
    name: Option<String>,
}

/// Guarda um arquivo de qualquer tipo para anexar a uma mensagem: o corpo é o arquivo; o tipo sai
/// da extensão e do conteúdo. Devolve o anexo; a mensagem cita o `name` devolvido.
async fn upload_attachment(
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
async fn upload_pending_attachment(
    State(s): State<AppState>,
    Query(q): Query<AttachmentQuery>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult {
    let mime = content_type(&headers);
    let attachment = blocking(&s.manager, move |m| m.save_pending_attachment(q.name.as_deref(), &mime, &body)).await?;
    Ok((StatusCode::CREATED, Json(attachment)).into_response())
}

/// Um anexo de mensagem da tarefa, pelo nome que o daemon gerou.
async fn get_attachment(State(s): State<AppState>, Path((id, name)): Path<(Uuid, String)>) -> ApiResult {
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
            (header::CONTENT_SECURITY_POLICY, super::FILE_CSP),
        ],
        body,
    )
        .into_response())
}

#[derive(Deserialize)]
struct ReviewQuery {
    scope: Option<String>,
}

async fn task_review(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<ReviewQuery>) -> Response {
    let last_turn = q.scope.as_deref() == Some("last_turn");
    respond(s.manager.task_review_scope(id, last_turn).await)
}

/// O diff da worktree como anexo `tarefa-<id curto>.patch`, para `git apply`.
async fn task_patch(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    let body = s.manager.task_patch(id).await?;
    Ok(download("text/x-diff; charset=utf-8", &format!("tarefa-{}.patch", short_id(id)), body))
}

async fn merge_worktree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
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
async fn publish_pull(State(s): State<AppState>, Path(id): Path<Uuid>, body: axum::body::Bytes) -> Response {
    let body = if body.iter().all(u8::is_ascii_whitespace) {
        PublishPullBody::default()
    } else {
        match serde_json::from_slice::<PublishPullBody>(&body) {
            Ok(body) => body,
            Err(e) => return error(StatusCode::BAD_REQUEST, &format!("corpo inválido: {e}")),
        }
    };
    let manager = s.manager.clone();
    match tokio::spawn(async move { manager.publish_task_with(id, body.rebuild, PullText { title: body.title, body: body.body }).await }).await {
        Ok(result) => respond(result),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &format!("a publicação falhou: {e}")),
    }
}

/// O título e a descrição para revisar antes de abrir, ou os que estão no serviço. Como as demais rotas de PR, só com o token
/// mestre: a consulta usa o login do provedor.
async fn pull_draft(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.task_pull_draft(id).await)
}

#[derive(Deserialize)]
struct EditPullBody {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    body: Option<String>,
    /// O texto que o usuário viu ao editar: se o do serviço já é outro, a troca é recusada.
    seen: PullWords,
}

async fn edit_pull(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<EditPullBody>) -> Response {
    respond(s.manager.edit_task_pull(id, PullText { title: body.title, body: body.body }, body.seen).await)
}

/// Só o token mestre pode consultar o provedor e escolher o destino das próximas publicações.
async fn pull_candidates(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.find_task_pulls(id).await)
}

#[derive(Deserialize)]
struct LinkPullBody {
    reference: String,
}

async fn link_pull(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<LinkPullBody>) -> Response {
    respond(s.manager.link_task_pull(id, &body.reference).await)
}

/// Consulta o estado e os checks do pull request da tarefa agora.
async fn refresh_pull(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.refresh_task_pull(id).await)
}

/// Manda ao agent, na conversa da tarefa, os checks do pull request que falharam.
async fn fix_pull(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.fix_task_pull(id).await)
}

#[derive(Deserialize)]
struct LinkBody {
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
async fn set_link(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<LinkBody>) -> ApiResult {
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
async fn refresh_links(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.refresh_links(id).await)
}

async fn discard_worktree(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(s.manager.discard_worktree(id).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(provider: Option<&str>, ids: Option<&str>) -> Result<TaskFilter, ManagerError> {
        FilterQuery { source: provider.map(Into::into), source_ids: ids.map(Into::into), ..FilterQuery::default() }
            .parse()
    }

    #[test]
    fn filtro_por_item_de_origem() {
        let filter = source(Some("azure_devops"), Some("345, 346,,")).unwrap();
        assert_eq!(
            filter.source,
            Some(SourceFilter {
                provider: "azure_devops".parse().unwrap(), ids: vec!["345".into(), "346".into()], home: None, related: false,
            })
        );
        assert_eq!(source(None, None).unwrap().source, None);
        assert!(source(Some("azure_devops"), None).is_err());
        // Uma fonte de plugin vale (id de texto); fora do formato, não.
        assert_eq!(source(Some("jira"), Some("PROJ-1")).unwrap().source.unwrap().provider.as_str(), "jira");
        assert!(source(Some("GitLab!"), Some("1")).is_err());
        assert!(source(Some("github"), Some(",")).is_err());
        let many = (0..=SOURCE_IDS).map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        assert!(source(Some("github"), Some(&many)).is_err());
        let with = |ids: Option<&str>, related: &str| {
            FilterQuery {
                source: ids.map(|_| "github".into()), source_ids: ids.map(Into::into), source_related: Some(related.into()),
                source_home: Some("https://github.com/dono/app".into()), ..FilterQuery::default()
            }
            .parse()
        };
        let found = with(Some("1"), "true").unwrap().source.unwrap();
        assert_eq!((found.home.as_deref(), found.related), (Some("https://github.com/dono/app"), true));
        assert!(with(Some("1"), "sim").is_err());
        assert!(with(None, "true").is_err());
    }

    #[test]
    fn filtro_de_ativas() {
        let active = |value: Option<&str>| FilterQuery { active: value.map(Into::into), ..FilterQuery::default() }.parse();
        assert!(!active(None).unwrap().active);
        assert!(active(Some("true")).unwrap().active);
        assert!(!active(Some("false")).unwrap().active);
        assert!(active(Some("sim")).is_err());
    }

    /// Daemon com um projeto cadastrado e uma CLI que nunca roda (as tarefas ficam agendadas).
    fn daemon(tmp: &std::path::Path) -> (axum::Router, av_core::Manager, std::path::PathBuf) {
        let projeto = tmp.join("projeto");
        std::fs::create_dir_all(&projeto).unwrap();
        std::fs::create_dir_all(tmp.join("fora")).unwrap();
        let bin = std::env::current_exe().unwrap();
        let manager = av_core::Manager::with_binaries(
            av_core::Store::in_memory().unwrap(),
            [(av_core::AgentKind::ClaudeCode, bin)].into(),
        )
        .unwrap();
        manager.add_project(projeto.to_str().unwrap(), None).unwrap();
        (crate::router(manager.clone(), &crate::Config::for_tests()), manager, projeto)
    }

    #[tokio::test]
    async fn meta_de_bot_e_agendamento_so_o_daemon_grava() {
        use crate::plugins::bridge;
        let tmp = tempfile::tempdir().unwrap();
        let (app, _manager, projeto) = daemon(&tmp.path().canonicalize().unwrap());
        // Um plugin cujo id fosse `bot` também não grava `bot.*`: é o que liga a tarefa a uma sessão do terminal.
        for id in ["bot", "fluxo"] {
            let caller = Caller::Plugin {
                id: id.into(),
                scopes: vec!["tasks:read".into(), "tasks:write".into()],
                max_autonomy: av_core::Autonomy::Full,
            };
            // `assistant.*` é o que faz de uma tarefa a conversa do assistente (ADR 0039), e `orchestration.*`, a orquestração direta.
            for meta in [json!({ "bot.terminal": "x" }), json!({ "schedule.id": "x" }), json!({ "workflow-run.worktree": "x" }), json!({ "assistant.role": "conversation" }), json!({ "assistant.level": "full" }), json!({ "orchestration.role": "direct" })] {
                let body = json!({ "agent": "claude_code", "prompt": "x", "cwd": projeto, "autonomy": "full",
                    "start_at": (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339(), "meta": meta });
                let params = json!({ "method": "POST", "path": "/api/tasks", "body": body });
                let r = bridge::call(app.clone(), caller.clone(), params, bridge::Limits::default()).await.unwrap();
                assert_eq!(r["status"], 403, "{id}: {r}");
            }
        }
    }

    #[tokio::test]
    async fn plugin_tem_teto_de_autonomia_pasta_de_projeto_e_meta_no_namespace() {
        use crate::plugins::bridge;
        let tmp = tempfile::tempdir().unwrap();
        let (app, manager, projeto) = daemon(&tmp.path().canonicalize().unwrap());
        let caller = Caller::Plugin {
            id: "fluxo".into(),
            scopes: vec!["tasks:read".into(), "tasks:write".into()],
            max_autonomy: av_core::Autonomy::ReadOnly,
        };
        let api = |method: &str, path: String, body: serde_json::Value| {
            let (app, caller) = (app.clone(), caller.clone());
            let params = json!({ "method": method, "path": path, "body": body });
            async move { bridge::call(app, caller, params, bridge::Limits::default()).await.unwrap() }
        };
        let amanha = (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339();
        let spec = |autonomy: &str, cwd: &std::path::Path| {
            json!({ "agent": "claude_code", "prompt": "x", "cwd": cwd, "autonomy": autonomy, "start_at": amanha })
        };
        let recusa = |r: &serde_json::Value, trecho: &str| {
            assert_eq!(r["status"], 403, "{r}");
            assert_eq!(r["body"]["code"], "forbidden");
            assert!(r["body"]["error"].as_str().unwrap().contains(trecho), "{r}");
        };

        // Autonomia acima do teto e pasta fora de projeto: 403.
        recusa(&api("POST", "/api/tasks".into(), spec("full", &projeto)).await, "autonomia até read_only");
        recusa(&api("POST", "/api/tasks".into(), spec("read_only", &tmp.path().join("fora"))).await, "projeto cadastrado");
        let mut relativa = spec("read_only", &projeto);
        relativa["cwd"] = json!("projeto");
        recusa(&api("POST", "/api/tasks".into(), relativa).await, "projeto cadastrado");
        // Meta fora do namespace, ou a marca de origem: 403.
        for meta in [json!({ "outro.passo": "a" }), json!({ "fluxo.by": "eu" })] {
            let mut body = spec("read_only", &projeto);
            body["meta"] = meta;
            recusa(&api("POST", "/api/tasks".into(), body).await, "chave de meta");
        }

        // Dentro do teto: criada, com a marca de origem no namespace do plugin; a worktree é escolha dele.
        let mut body = spec("read_only", &projeto.join("."));
        body["meta"] = json!({ "fluxo.passo": "a" });
        let criada = api("POST", "/api/tasks".into(), body).await;
        assert_eq!(criada["status"], 201, "{criada}");
        assert_eq!(criada["body"]["meta"], json!({ "fluxo.by": "plugin", "fluxo.passo": "a" }));
        let id = criada["body"]["id"].as_str().unwrap().to_owned();
        for change in [json!({ "set": { "fluxo.by": "x" } }), json!({ "unset": ["fluxo.by"] })] {
            recusa(&api("PUT", format!("/api/tasks/{id}/meta"), change).await, "chave de meta");
        }
        let reenviada = api("POST", format!("/api/tasks/{id}/retry"), json!(null)).await;
        assert_eq!(reenviada["status"], 201, "{reenviada}");
        assert_eq!(reenviada["body"]["meta"]["fluxo.by"], "plugin");

        // Tarefa do usuário acima do teto: o plugin não reenvia nem continua.
        let alta = manager
            .submit(av_core::TaskSpec {
                autonomy: av_core::Autonomy::Full,
                ..serde_json::from_value(spec("full", &projeto)).unwrap()
            })
            .unwrap();
        recusa(&api("POST", format!("/api/tasks/{}/retry", alta.id), json!(null)).await, "autonomia até read_only");
        recusa(&api("POST", format!("/api/tasks/{}/messages", alta.id), json!({ "text": "oi" })).await, "autonomia até read_only");
        // Fora de projeto, também não.
        let solta = manager.submit(serde_json::from_value(spec("read_only", &tmp.path().join("fora"))).unwrap()).unwrap();
        recusa(&api("POST", format!("/api/tasks/{}/retry", solta.id), json!(null)).await, "projeto cadastrado");

        // Modelo com autonomia acima do teto: recusado antes de criar a tarefa.
        let project = manager.projects().unwrap()[0].id;
        let modelo = manager
            .save_template(
                None,
                serde_json::from_value(json!({ "name": "m", "agent": "claude_code", "prompt": "p", "project_id": project, "autonomy": "full" }))
                    .unwrap(),
            )
            .unwrap();
        let antes = manager.list_tasks(100, None, &TaskFilter::default()).unwrap().len();
        recusa(&api("POST", format!("/api/templates/{}/run", modelo.id), json!({})).await, "autonomia até read_only");
        assert_eq!(manager.list_tasks(100, None, &TaskFilter::default()).unwrap().len(), antes);
    }
}
