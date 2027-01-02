//! Listas, filtros, contagens, busca e exportação em CSV das tarefas.

use av_core::model::OriginFilter;
use av_core::{ManagerError, ProjectScope, SourceFilter, TaskFilter};
use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use uuid::Uuid;

use crate::AppState;
use crate::routes::{ApiResult, blocking, download, error, respond};

#[derive(Deserialize)]
pub(super) struct ListQuery {
    limit: Option<usize>,
    /// Id da última tarefa da página anterior.
    before: Option<Uuid>,
}

/// Filtros comuns da lista e da contagem, validados em [`FilterQuery::parse`] para que um
/// valor inválido responda com o mesmo JSON de erro das outras rotas.
#[derive(Deserialize, Default)]
pub(super) struct FilterQuery {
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
    /// Quem pediu (`user,agent`; `unknown`: não se sabe).
    origin: Option<String>,
}

/// Quantos itens de origem um filtro aceita (a janela Work Items pede os da lista de uma vez).
pub(super) const SOURCE_IDS: usize = 200;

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
            origin: parse_origin(self.origin)?,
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

pub(super) async fn list_tasks(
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
pub(super) struct PrefixQuery {
    prefix: String,
}

pub(super) async fn resolve_task_prefix(State(s): State<AppState>, Query(q): Query<PrefixQuery>) -> ApiResult {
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
pub(super) struct CsvQuery {
    /// `,` (padrão) ou `;` (o do Excel em português, com vírgula decimal).
    sep: Option<String>,
    limit: Option<usize>,
}

/// As tarefas do filtro (mais recentes primeiro, até 5000) em CSV, como anexo.
pub(super) async fn export_tasks_csv(State(s): State<AppState>, Query(q): Query<CsvQuery>, Query(filter): Query<FilterQuery>) -> ApiResult {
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

pub(super) async fn dashboard_tasks(State(s): State<AppState>) -> ApiResult {
    Ok(respond(blocking(&s.manager, move |m| m.dashboard_tasks()).await))
}

pub(super) async fn task_counts(State(s): State<AppState>, Query(q): Query<FilterQuery>) -> ApiResult {
    let filter = q.parse()?;
    Ok(respond(blocking(&s.manager, move |m| m.task_counts(&filter)).await))
}

#[derive(Deserialize)]
pub(super) struct SearchQuery {
    q: String,
    limit: Option<usize>,
    project: Option<String>,
    /// Só o que estas origens pediram, como na lista.
    origin: Option<String>,
}

fn parse_origin(origin: Option<String>) -> Result<OriginFilter, ManagerError> {
    origin.unwrap_or_default().parse().map_err(ManagerError::Invalid)
}

pub(in crate::routes) fn project_scope(project: Option<String>) -> Result<Option<ProjectScope>, ManagerError> {
    Ok(FilterQuery { project, ..Default::default() }.parse()?.project)
}

pub(super) async fn search(State(s): State<AppState>, Query(q): Query<SearchQuery>) -> ApiResult {
    let scope = project_scope(q.project)?;
    let origin = parse_origin(q.origin)?;
    Ok(respond(
        blocking(&s.manager, move |m| m.search_scope(&q.q, q.limit.unwrap_or(50), scope, &origin)).await,
    ))
}

pub(super) async fn task_activity(State(s): State<AppState>) -> Json<Vec<av_core::TaskActivity>> {
    Json(s.manager.activity())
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
}
