//! O que os plugins sabem do código (capacidade `code_insights`, ADR 0074): a visão do projeto.
//!
//! O core confere a resposta (`av_core::providers::code`). Aqui ficam a escolha do provedor, o cache de [`TTL`] por projeto
//! (`?refresh=true` ignora) e o que muda sem o índice mudar, calculado a cada pedido e sem rede: a distância entre o HEAD local e o
//! commit indexado, e quais dependentes são projetos daqui. Só o token mestre.

use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use av_core::integrations::{IntegrationError, ProjectRef};
use av_core::providers::code::{self, CodeOverview, ProjectCode};
use av_core::providers::{Capability, Remote, detect};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use super::{ApiResult, blocking, error, off_runtime};
use crate::AppState;

const TTL: Duration = Duration::from_secs(5 * 60);

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/projects/{id}/code", get(project))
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
    off_runtime(move || {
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
    .await
}
