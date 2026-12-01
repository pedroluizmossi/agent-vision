//! Sincronização de estado com o backlog externo, opt-in por projeto e provedor.

use av_core::{ManagerError, integrations::{ProjectRef, ProviderId}, work::{ExternalWork, SyncAuthority, SyncDirection, SyncMode, SyncPolicy, WorkKind, WorkStatus, import_kind}};
use axum::{Json, extract::{Path, State}, response::{IntoResponse, Response}};
use chrono::Utc;
use serde::Deserialize;
use uuid::Uuid;

use super::{blocking, manager_error, respond};
use crate::AppState;

type ItemPath = Path<(Uuid, Uuid)>;
type Result<T, E = ManagerError> = std::result::Result<T, E>;

fn conflict(message: impl Into<String>) -> ManagerError { ManagerError::Conflict(message.into()) }

pub(super) async fn policies(State(s): State<AppState>, Path(project): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.work_policies(project)).await)
}

pub(super) async fn update_policies(State(s): State<AppState>, Path(project): Path<Uuid>, Json(policies): Json<Vec<SyncPolicy>>) -> Response {
    let _guard = s.work_sync.lock().await;
    respond(blocking(&s.manager, move |m| m.set_work_policies(project, policies)).await)
}

pub(super) async fn get_link(State(s): State<AppState>, Path((project, id)): ItemPath) -> Response {
    respond(blocking(&s.manager, move |m| m.work_external(project, id)).await)
}

#[derive(Deserialize)]
pub(super) struct Bind { provider: ProviderId, item: String }

pub(super) async fn bind(State(s): State<AppState>, Path((project, id)): ItemPath, Json(body): Json<Bind>) -> Response {
    let _guard = s.work_sync.lock().await;
    respond(bind_link(&s, project, id, body).await)
}

async fn bind_link(s: &AppState, project: Uuid, id: Uuid, body: Bind) -> Result<ExternalWork> {
    let item = blocking(&s.manager, move |m| m.work_item(project, id)).await?;
    let (project_ref, settings) = context(s, project).await?;
    let remote = s.integrations.get(project_ref.clone(), body.provider.clone(), &settings, &body.item).await
        .map_err(|e| conflict(format!("não foi possível verificar o item remoto: {e}")))?;
    let remote_state = current_state(s, project_ref, body.provider.clone(), &settings, &remote.id).await;
    let link = ExternalWork { provider: body.provider, item: remote.id, url: remote.url,
        remote_state, synced_at: None, error: None, local_status: item.status };
    let saved = link.clone();
    blocking(&s.manager, move |m| m.set_work_external(project, id, Some(saved))).await?;
    Ok(link)
}

#[derive(Deserialize)]
pub(super) struct Import { provider: ProviderId, item: String, #[serde(default)] kind: Option<WorkKind>, #[serde(default)] parent_id: Option<Uuid>,
    /// Execução que já saiu do item e passa a responder por ele; só como tarefa.
    #[serde(default)]
    adopt: Option<Uuid> }

/// Traz um item da fonte: lê lá e cria o item já vinculado aqui. Não escreve na fonte.
pub(super) async fn import(State(s): State<AppState>, Path(project): Path<Uuid>, Json(body): Json<Import>) -> Response {
    let _guard = s.work_sync.lock().await;
    let (project_ref, settings) = match context(&s, project).await {
        Ok(context) => context,
        Err(e) => return manager_error(e),
    };
    let remote = match s.integrations.get(project_ref.clone(), body.provider.clone(), &settings, &body.item).await {
        Ok(remote) => remote,
        Err(e) => return crate::integrations::integration_error(e),
    };
    let state = current_state(&s, project_ref, body.provider, &settings, &remote.id).await;
    let imported = blocking(&s.manager, move |m| {
        let kind = match body.kind {
            Some(kind) => kind,
            None => import_kind(remote.kind.as_deref(), m.work_policies(project)?.iter().find(|p| p.provider == remote.provider)),
        };
        match body.adopt {
            Some(execution) if kind == WorkKind::Task => {
                m.import_work_item_with_execution(project, body.parent_id, &remote, state, execution)
            }
            Some(_) => Err(ManagerError::Invalid("uma execução só responde por uma tarefa".into())),
            None => m.import_work_item(project, kind, body.parent_id, &remote, state),
        }
    }).await;
    match imported {
        Ok(item) => Json(item).into_response(),
        Err(e) => manager_error(e),
    }
}

/// O estado atual na fonte; sem ele, a primeira sincronização o lê.
async fn current_state(s: &AppState, project: ProjectRef, provider: ProviderId, settings: &av_core::integrations::IntegrationSettings, item: &str) -> Option<String> {
    s.integrations.states(project, provider, settings, item).await.ok()
        .and_then(|rows| rows.into_iter().find(|row| row.current).map(|row| row.id))
}

pub(super) async fn unlink(State(s): State<AppState>, Path((project, id)): ItemPath) -> Response {
    let _guard = s.work_sync.lock().await;
    respond(blocking(&s.manager, move |m| m.set_work_external(project, id, None)).await)
}

#[derive(Default, Deserialize)]
pub(super) struct SyncRequest { direction: Option<SyncDirection> }

pub(super) async fn sync(State(s): State<AppState>, Path((project, id)): ItemPath, body: Option<Json<SyncRequest>>) -> Response {
    let direction = body.and_then(|Json(body)| body.direction);
    respond(reconcile(&s, project, id, false, direction).await)
}

async fn context(s: &AppState, id: Uuid) -> Result<(ProjectRef, av_core::integrations::IntegrationSettings)> {
    blocking(&s.manager, move |m| {
        let project = m.projects()?.into_iter().find(|p| p.id == id).ok_or(ManagerError::ProjectNotFound(id))?;
        Ok((ProjectRef { id: Some(id), path: project.path.into(), name: project.name }, m.integration_settings()?))
    }).await
}

#[derive(Debug, Eq, PartialEq)]
enum Change<'a> { Observe, Pull(WorkStatus), Push(&'a str) }

fn plan<'a>(link: &ExternalWork, local: WorkStatus, current: &str, policy: &'a SyncPolicy,
    manual: bool, direction: SyncDirection) -> Result<Change<'a>> {
    let local_changed = local != link.local_status;
    let remote_changed = link.remote_state.as_deref().is_some_and(|saved| saved != current);
    let local_target = policy.states.get(&local).map(String::as_str);
    if local_target == Some(current) { return Ok(Change::Observe); }
    let inbound = matches!(direction, SyncDirection::Inbound | SyncDirection::Both);
    let outbound = matches!(direction, SyncDirection::Outbound | SyncDirection::Both);
    let remote_target = || policy.states.iter().find_map(|(local, remote)| (remote == current).then_some(*local));
    if manual && direction != SyncDirection::Both {
        if inbound { return remote_target().map(Change::Pull).ok_or_else(|| conflict("estado remoto não mapeado")); }
        return local_target.map(Change::Push).ok_or_else(|| conflict("estado local não mapeado"));
    }
    if remote_changed && inbound && (!local_changed || policy.authority == SyncAuthority::Remote) {
        return remote_target().map(Change::Pull).ok_or_else(|| conflict("estado remoto não mapeado"));
    }
    if local_changed && outbound {
        let Some(target) = local_target else { return Ok(Change::Observe); };
        if remote_changed && !(inbound && policy.authority == SyncAuthority::Local) {
            return Err(conflict("o estado remoto mudou; confira antes de publicar"));
        }
        if link.remote_state.is_none() {
            return Err(conflict("confirme o estado remoto antes da primeira escrita"));
        }
        return Ok(Change::Push(target));
    }
    if remote_changed && outbound && !inbound {
        return Err(conflict("o estado remoto mudou; confira antes de publicar"));
    }
    Ok(Change::Observe)
}

async fn reconcile(s: &AppState, project: Uuid, id: Uuid, automatic: bool, direction: Option<SyncDirection>) -> Result<Option<ExternalWork>> {
    let _guard = s.work_sync.lock().await;
    let (item, link, policies) = blocking(&s.manager, move |m| {
        Ok((m.work_item(project, id)?, m.work_external(project, id)?, m.work_policies(project)?))
    }).await?;
    let mut link = link.ok_or_else(|| conflict("item sem vínculo remoto"))?;
    let policy = policies.iter().find(|p| p.provider == link.provider);
    if automatic && !policy.is_some_and(|p| p.mode == SyncMode::Automatic) { return Ok(Some(link)); }
    let result = async {
        let (project_ref, settings) = context(s, project).await?;
        let remote = s.integrations.get(project_ref.clone(), link.provider.clone(), &settings, &link.item).await
            .map_err(|e| conflict(format!("falha ao consultar o item remoto: {e}")))?;
        if remote.url != link.url { return Err(conflict("o destino remoto mudou; refaça o vínculo")); }
        let states = s.integrations.states(project_ref.clone(), link.provider.clone(), &settings, &link.item).await
            .map_err(|e| conflict(format!("falha ao consultar o estado remoto: {e}")))?;
        let observed = states.iter().find(|state| state.current).ok_or_else(|| conflict("estado remoto não verificável"))?;
        let decision = match policy {
            Some(policy) => plan(&link, item.status, &observed.id, policy, !automatic, direction.unwrap_or(policy.direction))?,
            None if direction.is_none() => Change::Observe,
            None => return Err(conflict("configure o mapeamento de estados antes de sincronizar")),
        };
        match decision {
            Change::Observe => Ok((item.status, observed.id.clone())),
            Change::Pull(status) => {
                blocking(&s.manager, move |m| m.apply_remote_work_status(project, id, item.revision, status)).await?;
                Ok((status, observed.id.clone()))
            }
            Change::Push(target) => {
                if !states.iter().any(|state| state.id == target) { return Err(conflict("transição indisponível na origem")); }
                blocking(&s.manager, move |m| {
                    if m.work_item(project, id)?.revision != item.revision { return Err(conflict("item mudou antes da publicação")); }
                    Ok(())
                }).await?;
                s.integrations.set_state(project_ref.clone(), link.provider.clone(), &settings, &link.item, target).await
                    .map_err(|e| conflict(format!("falha ao publicar o estado remoto: {e}")))?;
                let verified = s.integrations.states(project_ref, link.provider.clone(), &settings, &link.item).await
                    .map_err(|e| conflict(format!("não foi possível verificar a publicação: {e}")))?;
                if !verified.iter().any(|state| state.current && state.id == target) {
                    return Err(conflict("o provedor não confirmou o estado publicado"));
                }
                Ok((item.status, target.to_owned()))
            }
        }
    }.await;
    let error = match result {
        Ok((local, remote)) => {
            link.local_status = local;
            link.remote_state = Some(remote);
            link.synced_at = Some(Utc::now());
            link.error = None;
            None
        }
        Err(err) => {
            link.error = Some(err.to_string());
            Some(err)
        }
    };
    let known = blocking(&s.manager, move |m| m.set_work_external(project, id, Some(link))).await?;
    if !automatic && let Some(error) = error { return Err(error); }
    Ok(known)
}

pub(crate) fn spawn(s: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match blocking(&s.manager, |m| m.automatic_work_links()).await {
                Ok(links) => for (project, id) in links {
                    if let Err(error) = reconcile(&s, project, id, true, None).await {
                        tracing::warn!(%project, %id, %error, "sincronização de item interrompida");
                    }
                },
                Err(error) => tracing::warn!(%error, "falha ao ler vínculos para sincronizar"),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(direction: SyncDirection, authority: SyncAuthority) -> (ExternalWork, SyncPolicy) {
        let provider = ProviderId::new("github").unwrap();
        (ExternalWork { provider: provider.clone(), item: "1".into(), url: "https://example.invalid/1".into(),
            remote_state: Some("open".into()), local_status: WorkStatus::Open, synced_at: None, error: None },
         SyncPolicy { provider, mode: SyncMode::Automatic, direction, authority, import: Default::default(),
            states: [(WorkStatus::Open, "open".into()), (WorkStatus::Accepted, "closed".into())].into() })
    }

    #[test]
    fn planejado_sync_publica_aceite_sem_repetir_escrita() {
        let (link, policy) = policy(SyncDirection::Outbound, SyncAuthority::Local);
        assert_eq!(plan(&link, WorkStatus::Accepted, "open", &policy, false, policy.direction).unwrap(), Change::Push("closed"));
        assert_eq!(plan(&link, WorkStatus::Accepted, "closed", &policy, false, policy.direction).unwrap(), Change::Observe);
        assert!(plan(&link, WorkStatus::Accepted, "outro", &policy, false, policy.direction).is_err());
    }

    #[test]
    fn planejado_sync_respeita_autoridade_e_nao_publica_estado_nao_mapeado() {
        let (link, policy) = policy(SyncDirection::Both, SyncAuthority::Remote);
        assert_eq!(plan(&link, WorkStatus::InProgress, "closed", &policy, false, policy.direction).unwrap(),
            Change::Pull(WorkStatus::Accepted));
        assert_eq!(plan(&link, WorkStatus::InReview, "open", &policy, false, policy.direction).unwrap(), Change::Observe);
    }
}
