//! Vigia dos work items: de tempos em tempos relê a lista padrão de cada board das fontes e
//! avisa o que mudou (`BusMessage::WorkWatchChanged`). A comparação é do core (`av_core::work_watch`).
//!
//! Regras:
//! - **Uma leitura por board**, não por projeto: projetos com a mesma chave
//!   (`Integrations::board_key`) dividem a consulta. A leitura atualiza a lista guardada do core, e o app
//!   relê dela sem consultar a fonte de novo.
//! - Vale para toda fonte ligada, de qualquer plugin: uma leitura sobe o que roda sob demanda.
//! - **Tudo só em memória** (são dados da empresa e de clientes). Reiniciar o daemon esquece o que já foi
//!   visto; a primeira leitura de cada board serve só de referência e não avisa nada.
//! - Intervalo em `AV_WORK_WATCH_SECS` (padrão 300, mínimo 60, 0 desliga). Depois de um erro, o board espera
//!   em dobro a cada falha seguida, até uma hora; o resultado anterior continua valendo. Com o limite de uso do serviço
//!   esgotado, espera até a hora em que ele renova.
//! - O que o usuário faz pelo daemon (mudar o estado, comentar) entra na leitura guardada na hora, para não
//!   voltar como aviso. O que ele fez direto na fonte avisa como qualquer outra mudança.
//! - O aviso pelo barramento e as rotas só chegam a quem lê work items (`work_items:read`).
//! - Toda leitura que deu certo vai aos gatilhos `work_item_added` dos bots (`Manager::bot_work_board`), que guardam no
//!   banco o que viram em cada board e disparam uma vez por item criado depois da primeira leitura: nada dispara pelo
//!   que já estava no board, nem por item antigo que volta à lista.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use av_core::integrations::{IntegrationError, LIST_LIMIT, ProjectRef, ProviderId, WorkItem};
use av_core::work_watch::{self, WorkItemChange, WorkItemMention, WorkWatchBoard, WorkWatchStatus};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use chrono::Utc;
use serde::Deserialize;
use uuid::Uuid;

use crate::AppState;
use crate::routes::blocking;

pub(crate) const DEFAULT_SECS: u64 = 300;
/// Menos que isso pesa na cota da fonte (o Azure DevOps limita por usuário) sem ganho para quem olha.
pub(crate) const MIN_SECS: u64 = 60;
/// Quantas mudanças recentes a vigia guarda.
const CHANGES_LIMIT: usize = 200;
const BACKOFF_LIMIT: Duration = Duration::from_secs(60 * 60);

/// O intervalo de `AV_WORK_WATCH_SECS`: 0 desliga, abaixo do mínimo sobe para ele.
pub(crate) fn interval_from(value: Option<&str>) -> u64 {
    match value.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(0) => 0,
        Some(secs) => secs.max(MIN_SECS),
        None => DEFAULT_SECS,
    }
}

struct Board {
    provider: ProviderId,
    label: String,
    projects: Vec<Uuid>,
    /// Última lista lida; `None` até a primeira, que é só a referência.
    items: Option<Vec<WorkItem>>,
    mentions: Option<Vec<WorkItem>>,
    checked_at: Option<chrono::DateTime<Utc>>,
    error: Option<String>,
    failures: u32,
    retry_at: Option<Instant>,
}

#[derive(Default)]
struct WatchState {
    boards: HashMap<String, Board>,
    /// Da mais nova à mais antiga.
    changes: VecDeque<WorkItemChange>,
}

/// Estado da vigia, compartilhado pelo laço e pelas rotas.
pub(crate) struct WorkWatch {
    secs: u64,
    state: Mutex<WatchState>,
}

/// Uma leitura de board que falhou.
struct ReadError {
    message: String,
    /// O limite do serviço acabou, e as consultas automáticas voltam nesta hora.
    until: Option<chrono::DateTime<Utc>>,
}

impl WorkWatch {
    pub(crate) fn new(secs: u64) -> Self {
        Self { secs, state: Mutex::default() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, WatchState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn status(&self) -> WorkWatchStatus {
        let state = self.lock();
        let mut boards: Vec<WorkWatchBoard> = state
            .boards
            .values()
            .map(|b| WorkWatchBoard {
                provider: b.provider.clone(),
                label: b.label.clone(),
                projects: b.projects.clone(),
                checked_at: b.checked_at,
                error: b.error.clone(),
            })
            .collect();
        boards.sort_by(|a, b| (&a.provider, &a.label).cmp(&(&b.provider, &b.label)));
        let mut mentions: Vec<WorkItemMention> = state
            .boards
            .values()
            .flat_map(|b| b.mentions.iter().flatten().map(|item| WorkItemMention::new(item, b.projects.clone())))
            .collect();
        // O `dedup_by` só junta vizinhos: o desempate por provedor e id põe as cópias lado a lado.
        mentions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| (&a.provider, &a.id).cmp(&(&b.provider, &b.id))));
        mentions.dedup_by(|a, b| a.provider == b.provider && a.id == b.id);
        WorkWatchStatus { interval_secs: self.secs, boards, changes: state.changes.iter().cloned().collect(), mentions }
    }

    /// Marca como vistas as mudanças do item. `true` se alguma mudou.
    pub(crate) fn mark_seen(&self, provider: &ProviderId, id: &str) -> bool {
        let mut state = self.lock();
        let mut changed = false;
        for change in state.changes.iter_mut().filter(|c| &c.provider == provider && c.id == id && !c.seen) {
            change.seen = true;
            changed = true;
        }
        changed
    }

    /// O usuário mudou o estado pelo daemon: a leitura guardada já fica com o estado novo.
    pub(crate) fn note_state(&self, provider: &ProviderId, id: &str, new_state: &str) {
        self.edit_items(provider, id, |item| item.state = Some(new_state.to_owned()));
    }

    /// O usuário comentou pelo daemon.
    pub(crate) fn note_comment(&self, provider: &ProviderId, id: &str) {
        self.edit_items(provider, id, |item| item.comment_count = item.comment_count.map(|n| n.saturating_add(1)));
    }

    fn edit_items(&self, provider: &ProviderId, id: &str, mut edit: impl FnMut(&mut WorkItem)) {
        let mut state = self.lock();
        for board in state.boards.values_mut().filter(|b| &b.provider == provider) {
            for item in board.items.iter_mut().flatten().filter(|item| item.id == id) {
                edit(item);
            }
        }
    }

    /// Guarda uma leitura do board e devolve o que mudou desde a anterior.
    fn record(
        &self,
        key: &str,
        read: Result<(Vec<WorkItem>, Option<Vec<WorkItem>>), ReadError>,
    ) -> Vec<WorkItemChange> {
        let mut state = self.lock();
        let Some(board) = state.boards.get_mut(key) else { return Vec::new() };
        let now = Utc::now();
        let (items, mentions) = match read {
            Ok(read) => read,
            // O serviço disse quando volta: nem o recuo nem a contagem de falhas valem.
            Err(ReadError { message, until: Some(until) }) => {
                board.retry_at = Some(Instant::now() + (until - now).to_std().unwrap_or_default());
                board.error = Some(message);
                return Vec::new();
            }
            Err(ReadError { message: error, until: None }) => {
                board.failures = board.failures.saturating_add(1);
                let wait = Duration::from_secs(self.secs.max(MIN_SECS)).saturating_mul(1 << board.failures.min(6));
                board.retry_at = Some(Instant::now() + wait.min(BACKOFF_LIMIT));
                board.error = Some(error);
                return Vec::new();
            }
        };
        let mut changes = match &board.items {
            Some(before) => work_watch::diff(before, &items, LIST_LIMIT, now),
            None => Vec::new(),
        };
        if let Some(mentions) = &mentions
            && let Some(before) = &board.mentions
        {
            changes.extend(work_watch::new_mentions(before, mentions, now));
        }
        for change in &mut changes {
            change.projects = board.projects.clone();
        }
        board.items = Some(items);
        if mentions.is_some() {
            board.mentions = mentions;
        }
        board.checked_at = Some(now);
        board.error = None;
        board.failures = 0;
        board.retry_at = None;
        for change in changes.iter().cloned() {
            state.changes.push_front(change);
        }
        state.changes.truncate(CHANGES_LIMIT);
        changes
    }

    /// Acerta a lista de boards com a de agora: entra o que é novo, sai o que nenhum projeto usa mais. Devolve
    /// os que estão na hora de ler.
    fn plan(&self, found: HashMap<String, (ProviderId, String, Vec<ProjectRef>)>) -> Vec<(String, ProviderId, ProjectRef)> {
        let mut state = self.lock();
        state.boards.retain(|key, _| found.contains_key(key));
        let now = Instant::now();
        let mut due = Vec::new();
        for (key, (provider, label, projects)) in found {
            let ids: Vec<Uuid> = projects.iter().filter_map(|p| p.id).collect();
            let board = state.boards.entry(key.clone()).or_insert_with(|| Board {
                provider: provider.clone(),
                label: label.clone(),
                projects: Vec::new(),
                items: None,
                mentions: None,
                checked_at: None,
                error: None,
                failures: 0,
                retry_at: None,
            });
            board.label = label;
            board.projects = ids;
            if board.retry_at.is_none_or(|at| at <= now)
                && let Some(project) = projects.into_iter().next()
            {
                due.push((key, provider, project));
            }
        }
        due
    }
}

/// Uma passada: descobre os boards dos projetos, lê os que estão na hora e avisa pelo barramento.
async fn run_once(s: &AppState) {
    let manager = s.manager.clone();
    let projects = match blocking(&manager, |m| m.projects()).await {
        Ok(read) => read,
        Err(e) => return tracing::warn!("vigia dos work items: não deu para ler os projetos: {e}"),
    };
    let mut found: HashMap<String, (ProviderId, String, Vec<ProjectRef>)> = HashMap::new();
    for project in projects {
        let project = ProjectRef { id: Some(project.id), path: PathBuf::from(&project.path), name: project.name };
        let Ok(sources) = s.integrations.sources(project.clone()).await else { continue };
        for source in sources.into_iter().filter(|source| source.available) {
            let Ok(key) = s.integrations.board_key(project.clone(), source.provider.clone()).await else {
                continue;
            };
            found.entry(key).or_insert_with(|| (source.provider, source.label, Vec::new())).2.push(project.clone());
        }
    }
    // Os projetos de cada board, para os gatilhos dos bots (o `plan` devolve um só, o que faz a leitura).
    let board_projects: HashMap<String, Vec<Uuid>> =
        found.iter().map(|(key, (_, _, projects))| (key.clone(), projects.iter().filter_map(|p| p.id).collect())).collect();
    let mut changes = Vec::new();
    let mut reads: Vec<(String, Vec<WorkItem>)> = Vec::new();
    for (key, provider, project) in s.work_watch.plan(found) {
        let items = s.integrations.list(project.clone(), provider.clone(), Default::default(), None, true).await;
        let read = match items {
            Ok(items) => {
                // Menções são um extra: sem elas a leitura da lista continua valendo.
                let mentions = match s.integrations.mentions(project, provider.clone()).await {
                    Ok(mentions) => Some(mentions),
                    Err(e) => {
                        tracing::debug!(%provider, "vigia dos work items: menções: {e}");
                        None
                    }
                };
                Ok((items, mentions))
            }
            // Esperado: o board sai das fontes na próxima passada.
            Err(e @ IntegrationError::IssuesDisabled(_)) => {
                tracing::info!(%provider, "vigia dos work items: {e}");
                continue;
            }
            Err(e) => {
                tracing::warn!(%provider, "vigia dos work items: {e}");
                let plugin = manager.providers().get(&provider).map(|info| info.plugin);
                let until = plugin.and_then(|id| s.plugin_hosts.telemetry.paused(&id, |method| method.starts_with("work_items/")));
                Err(ReadError { message: e.to_string(), until })
            }
        };
        if let Ok((items, _)) = &read {
            reads.push((key.clone(), items.clone()));
        }
        changes.extend(s.work_watch.record(&key, read));
    }
    // Os gatilhos `work_item_added` dos bots (ADR 0034): toda leitura que deu certo, também a primeira, vai ao core,
    // que lembra o que cada gatilho viu no board e abre uma execução por item criado depois.
    for (key, items) in reads {
        let projects = board_projects.get(&key).cloned().unwrap_or_default();
        match blocking(&manager, move |m| m.bot_work_board(&key, &projects, &items)).await {
            Ok(fires) => crate::bots::log_fires(&fires),
            Err(e) => tracing::warn!("vigia dos work items: gatilhos dos bots: {e}"),
        }
    }
    s.manager.notify_work_watch(changes);
}

/// O laço da vigia (nada com o intervalo 0).
pub(crate) fn spawn(s: AppState) -> Option<tokio::task::JoinHandle<()>> {
    let secs = s.work_watch.secs;
    if secs == 0 {
        return None;
    }
    Some(tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(secs));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            av_core::origin::scope(av_core::plugin_usage::UsageOrigin::Watch, run_once(&s)).await;
        }
    }))
}

pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/api/work-watch", get(status))
        .route("/api/work-watch/seen", post(seen))
}

async fn status(State(s): State<AppState>) -> Response {
    Json(s.work_watch.status()).into_response()
}

#[derive(Deserialize)]
struct SeenBody {
    provider: ProviderId,
    id: String,
}

/// O usuário abriu o item: as mudanças dele deixam de contar como novas, para todos os clientes.
async fn seen(State(s): State<AppState>, Json(body): Json<SeenBody>) -> Response {
    if s.work_watch.mark_seen(&body.provider, &body.id) {
        s.manager.notify_work_watch(Vec::new());
    }
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, state: &str) -> WorkItem {
        serde_json::from_value(serde_json::json!({
            "provider": "azure_devops", "id": id, "title": format!("item {id}"), "kind": "Bug", "state": state,
            "url": format!("https://dev.azure.com/o/p/_workitems/edit/{id}"), "labels": [], "assignees": [],
            "updated_at": "2026-12-01T10:00:00Z", "body": null, "comment_count": 1
        }))
        .unwrap()
    }

    fn azure() -> ProviderId {
        ProviderId::new("azure_devops").unwrap()
    }

    fn watch_with_board() -> WorkWatch {
        let watch = WorkWatch::new(300);
        let project = ProjectRef { id: Some(Uuid::new_v4()), path: PathBuf::from("/p"), name: "p".into() };
        let found = HashMap::from([("k".to_owned(), (azure(), "org/proj".to_owned(), vec![project]))]);
        assert_eq!(watch.plan(found).len(), 1);
        watch
    }

    #[test]
    fn intervalo_padrao_minimo_e_desligado() {
        assert_eq!(interval_from(None), DEFAULT_SECS);
        assert_eq!(interval_from(Some("0")), 0);
        assert_eq!(interval_from(Some("5")), MIN_SECS);
        assert_eq!(interval_from(Some(" 900 ")), 900);
        assert_eq!(interval_from(Some("x")), DEFAULT_SECS);
    }

    #[test]
    fn primeira_leitura_so_referencia_e_a_seguinte_avisa() {
        let watch = watch_with_board();
        assert!(watch.record("k", Ok((vec![item("1", "Active")], Some(vec![])))).is_empty());
        let changes = watch.record("k", Ok((vec![item("1", "Resolved")], Some(vec![item("9", "Active")]))));
        let kinds: Vec<_> = changes.iter().map(|c| (c.id.as_str(), c.kind)).collect();
        assert_eq!(
            kinds,
            [("1", work_watch::WorkItemChangeKind::State), ("9", work_watch::WorkItemChangeKind::Mentioned)]
        );
        assert_eq!(changes[0].projects.len(), 1);
        let status = watch.status();
        assert_eq!(status.changes.len(), 2);
        assert_eq!(status.mentions.len(), 1);
        assert!(status.boards[0].checked_at.is_some());
    }

    #[test]
    fn ver_o_item_marca_as_mudancas_dele() {
        let watch = watch_with_board();
        watch.record("k", Ok((vec![item("1", "Active")], None)));
        watch.record("k", Ok((vec![item("1", "Resolved")], None)));
        assert!(watch.mark_seen(&azure(), "1"));
        assert!(!watch.mark_seen(&azure(), "1"));
        assert!(watch.status().changes.iter().all(|c| c.seen));
    }

    #[test]
    fn o_que_o_usuario_fez_pelo_daemon_nao_volta_como_aviso() {
        let watch = watch_with_board();
        watch.record("k", Ok((vec![item("1", "Active")], None)));
        watch.note_state(&azure(), "1", "Resolved");
        watch.note_comment(&azure(), "1");
        let mut after = item("1", "Resolved");
        after.comment_count = Some(2);
        assert!(watch.record("k", Ok((vec![after], None))).is_empty());
    }

    #[test]
    fn erro_guarda_o_resultado_anterior_e_espera_para_tentar_de_novo() {
        let watch = watch_with_board();
        watch.record("k", Ok((vec![item("1", "Active")], None)));
        // Com o limite do serviço esgotado, o board volta na hora dele, e não no recuo de uma falha.
        let until = Some(Utc::now() + chrono::Duration::seconds(90));
        watch.record("k", Err(ReadError { message: "limite".into(), until }));
        {
            let state = watch.lock();
            let board = &state.boards["k"];
            let wait = board.retry_at.unwrap().saturating_duration_since(Instant::now()).as_secs();
            assert!(board.failures == 0 && (80..=90).contains(&wait), "{wait}");
        }
        assert!(watch.record("k", Err(ReadError { message: "429".into(), until: None })).is_empty());
        let status = watch.status();
        assert_eq!(status.boards[0].error.as_deref(), Some("429"));
        assert!(status.boards[0].checked_at.is_some());
        let project = ProjectRef { id: Some(Uuid::new_v4()), path: PathBuf::from("/p"), name: "p".into() };
        let found = HashMap::from([("k".to_owned(), (azure(), "org/proj".to_owned(), vec![project]))]);
        assert!(watch.plan(found).is_empty(), "o board espera antes de tentar de novo");
    }
}
