//! O que os plugins sabem do código (capacidade `code_insights`, ADR 0074): a visão do projeto e o assistente de ajuda.
//!
//! O core confere a resposta (`av_core::providers::code`). Aqui ficam a escolha do provedor, o cache de [`TTL`] por projeto
//! (`?refresh=true` ignora) e o que muda sem o índice mudar, calculado a cada pedido e sem rede: a distância entre o HEAD local e o
//! commit indexado, e quais dependentes são projetos daqui. Só o token mestre.

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use av_core::integrations::{IntegrationError, ProjectRef};
use av_core::providers::code::{self, CodeOverview, ProjectCode};
use av_core::providers::{Capability, Remote, detect};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{ApiResult, blocking, error, off_runtime};
use crate::AppState;

const TTL: Duration = Duration::from_secs(5 * 60);

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/projects/{id}/code", get(project)).route("/api/help/assistant", get(assistant_ready).post(assistant))
}

/// Projeto, provedor, configuração dele e repositório.
type Key = (Uuid, String);

/// As visões guardadas. `None`: o repositório não está no índice.
#[derive(Default)]
pub(crate) struct CodeCache(Mutex<HashMap<Key, (Instant, Option<CodeOverview>)>>);

impl CodeCache {
    fn get(&self, key: &Key) -> Option<Option<CodeOverview>> {
        self.0.lock().unwrap().get(key).filter(|(at, _)| at.elapsed() < TTL).map(|(_, found)| found.clone())
    }

    fn put(&self, key: Key, found: Option<CodeOverview>) {
        let mut all = self.0.lock().unwrap();
        all.retain(|_, (at, _)| at.elapsed() < TTL);
        all.insert(key, (Instant::now(), found));
    }
}

#[derive(Deserialize)]
struct ProjectQuery {
    #[serde(default)]
    refresh: bool,
}

async fn project(State(s): State<AppState>, Path(id): Path<Uuid>, Query(q): Query<ProjectQuery>) -> ApiResult {
    let project: ProjectRef = blocking(&s.manager, move |m| m.project(id)).await?.into();
    let providers = s.manager.providers();
    let sources: Vec<_> = providers.with(Capability::CodeInsights).into_iter().filter(|p| providers.serves(&p.id, id)).collect();
    if sources.is_empty() {
        return Ok(Json(ProjectCode::Disabled).into_response());
    }
    let path = project.path.clone();
    let remote = off_runtime(move || detect(&path)).await?;
    let remote = match remote {
        Ok(Some(remote)) => remote,
        Ok(None) => return Ok(Json(ProjectCode::NoRemote).into_response()),
        Err(e) => return Err(error(StatusCode::INTERNAL_SERVER_ERROR, &format!("não foi possível ler o git do projeto: {e:#}")).into()),
    };
    // O primeiro que conhece o repositório; sem nenhum, o motivo do primeiro.
    let mut without = None;
    for source in sources {
        let config = s.plugin_hosts.effective_config(&source.plugin, id);
        let place = av_core::providers::remote_value(&remote).to_string().to_lowercase();
        let key: Key = (id, format!("{} {} {place}", source.id, serde_json::Value::Object(config)));
        let found = match s.code.get(&key).filter(|_| !q.refresh) {
            Some(found) => Ok(found),
            None => code::overview(&providers, &source.id, &project, &remote).await.inspect(|found| s.code.put(key, found.clone())),
        };
        let reason = match found {
            Ok(Some(overview)) => return Ok(Json(ProjectCode::Indexed(Box::new(local(&s, project, overview).await?))).into_response()),
            Ok(None) => ProjectCode::NotIndexed { provider: source.label, remote: remote.label.clone() },
            Err(IntegrationError::NotReady(problem)) => ProjectCode::NotConfigured { provider: source.label, problem },
            // O plugin não oferece a visão neste projeto (a CLI do índice não a tem).
            Err(IntegrationError::IssuesDisabled(_) | IntegrationError::Unsupported(_)) => ProjectCode::Disabled,
            Err(e) => return Err(e.into()),
        };
        without.get_or_insert(reason);
    }
    Ok(Json(without.unwrap_or(ProjectCode::Disabled)).into_response())
}

async fn local(s: &AppState, project: ProjectRef, mut overview: CodeOverview) -> ApiResult<CodeOverview> {
    let manager = s.manager.clone();
    Ok(off_runtime(move || {
        overview.local = overview.repo.commit.as_ref().and_then(|commit| {
            av_core::git::distance_to(&project.path, commit).unwrap_or_else(|e| {
                tracing::warn!("comparar o HEAD com o commit indexado falhou: {e:#}");
                None
            })
        });
        let others = manager.projects().unwrap_or_default().into_iter();
        let remotes: Vec<(Uuid, String, Remote)> =
            others.filter_map(|p| Some((p.id, p.name, detect(FsPath::new(&p.path)).ok()??))).collect();
        code::link_projects(&mut overview.used_by, &remotes, project.id.unwrap_or_default());
        overview
    })
    .await?)
}

fn index_ready(s: &AppState) -> bool {
    s.manager.providers().with(Capability::CodeInsights).iter().any(|p| s.plugin_hosts.ready(&p.plugin))
}

/// Há um índice de código para a ajuda consultar? Só olha a máquina, sem perguntar ao serviço.
async fn assistant_ready(State(s): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let ready = off_runtime(move || index_ready(&s)).await?;
    Ok(Json(json!({ "ready": ready })))
}

/// O agent de ajuda: devolve o que existe ou cria, se há um índice de código para ele consultar.
///
/// Junto vai `cwd`, a pasta do assistente quando a conversa não é sobre um projeto: vazia, ao lado do banco, criada aqui.
async fn assistant(State(s): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let dir = help_dir(&s.system.db_path);
    let state = s.clone();
    let ready = off_runtime(move || index_ready(&state)).await?;
    let bad = |message: String| error(StatusCode::BAD_REQUEST, &message);
    let folder = dir.clone();
    let made = off_runtime(move || std::fs::create_dir_all(&folder)).await?;
    made.map_err(|e| bad(format!("não foi possível criar {}: {e}", dir.display())))?;
    let preset = blocking(&s.manager, move |m| Ok(if ready || m.has_help_assistant()? { Some(m.ensure_help_assistant()?) } else { None })).await?;
    let preset = preset.ok_or_else(|| bad("nenhum índice de código está configurado".into()))?;
    Ok(Json(json!({ "preset": preset, "cwd": dir })))
}

/// Pasta das conversas do assistente sem projeto: `help` ao lado do banco.
fn help_dir(db_path: &FsPath) -> PathBuf {
    match db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(parent) => parent.join("help"),
        None => std::env::temp_dir().join("agent-vision-help"),
    }
}
