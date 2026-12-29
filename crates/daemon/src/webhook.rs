//! Webhook de fim de tarefa: um POST para uma URL configurada (Slack, ntfy, Discord, um script
//! seu) quando uma tarefa conclui, falha, é cancelada ou fica aguardando revisão.
//!
//! O seguidor ([`spawn`]) lê o feed durável de mudanças (`Manager::changes`) com um cursor guardado em
//! `settings` ([`CURSOR_KEY`]): o que terminou com o daemon parado, ou enquanto o barramento estava
//! atrasado, ainda é avisado. O barramento só acorda o seguidor, e só com aviso de tarefa (`TaskUpdated`,
//! `TaskDeleted`: os eventos da conversa não mudam o feed); sem aviso, ele relê o feed a cada poucos
//! segundos. Banco só fora do runtime (`spawn_blocking`): cada página do feed é lida e decidida de uma vez,
//! com a configuração lida uma vez por página. Regras:
//!
//! - Na primeira vez (sem cursor), começa no fim do feed: não reenvia o histórico.
//! - Mudança com mais de [`MAX_AGE`] é descartada (o daemon ficou parado muito tempo).
//! - Webhook desligado: o cursor anda do mesmo jeito, para que ligar depois não despeje o passado.
//! - Falha de rede, resposta 5xx ou 429: até 3 tentativas, com espera crescente (no 429, a do `Retry-After`, se cabe no
//!   prazo); outra resposta fora de 2xx não se repete. Um aviso segura os seguintes por no máximo [`DELIVERY_BUDGET`].
//! - A tarefa que o reinício interrompeu e o daemon retomou sozinho não avisa a falha: ela ainda não acabou ([`Resumed`]).
//! - O cursor é gravado depois de cada aviso mandado e no fim de cada página.

use std::collections::HashSet;
use std::time::Duration;

use av_core::{Manager, ManagerError, Task, TaskChange, TaskChangeKind, TaskFilter, TaskStatus};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::routes::{error, manager_error};

pub(crate) const KEY: &str = "webhook";

/// Chave de `settings` com o cursor do feed que o seguidor do webhook já tratou.
pub(crate) const CURSOR_KEY: &str = "webhook_cursor";

/// Mudanças mais velhas que isto não avisam.
pub const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// Quanto um aviso (com as novas tentativas) pode segurar os seguintes.
pub const DELIVERY_BUDGET: Duration = Duration::from_secs(60);

/// Limite de cada POST.
const POST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// JSON com `text` (lido pelo Slack e pelo Discord via `content`) e os dados da tarefa.
    #[default]
    Json,
    /// Só o texto, para serviços como o ntfy.
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebhookSettings {
    pub enabled: bool,
    pub url: String,
    pub format: Format,
    pub completed: bool,
    pub failed: bool,
    pub cancelled: bool,
    pub review: bool,
    /// Também as subtarefas delegadas por agents.
    pub subtasks: bool,
    /// Pastas de projetos: só avisa de tarefas dentro delas. Vazia: todas.
    pub projects: Vec<String>,
    /// Etiquetas: só avisa de tarefas com alguma delas. Vazia: todas.
    pub labels: Vec<String>,
}

impl Default for WebhookSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            url: String::new(),
            format: Format::Json,
            completed: true,
            failed: true,
            cancelled: false,
            review: true,
            subtasks: false,
            projects: Vec::new(),
            labels: Vec::new(),
        }
    }
}

impl WebhookSettings {
    fn validate(mut self) -> Result<Self, String> {
        self.url = self.url.trim().to_owned();
        self.projects = self.projects.iter().map(|p| av_core::paths::trim_end(p.trim()).to_owned()).filter(|p| !p.is_empty()).collect();
        self.labels = av_core::normalize_labels(&self.labels)?;
        if self.enabled && !(self.url.starts_with("https://") || self.url.starts_with("http://")) {
            return Err("a URL do webhook precisa começar com http:// ou https://".into());
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Completed,
    Failed,
    Cancelled,
    Review,
}

/// Se a mudança de `before` para o estado atual da tarefa merece aviso, e qual.
pub fn decide(before: Option<TaskStatus>, task: &Task, settings: &WebhookSettings) -> Option<Event> {
    if !settings.enabled || settings.url.is_empty() || before.is_some_and(TaskStatus::is_settled) {
        return None;
    }
    if task.parent_id.is_some() && !settings.subtasks {
        return None;
    }
    let cwd = task.spec.cwd.as_str();
    if !settings.projects.is_empty() && !settings.projects.iter().any(|p| av_core::paths::is_within(cwd, p)) {
        return None;
    }
    if !settings.labels.is_empty() && !task.labels.iter().any(|l| settings.labels.contains(l)) {
        return None;
    }
    let event = match task.status {
        TaskStatus::Review => Event::Review,
        TaskStatus::Completed => Event::Completed,
        TaskStatus::Failed => Event::Failed,
        TaskStatus::Cancelled => Event::Cancelled,
        _ => return None,
    };
    let wanted = match event {
        Event::Completed => settings.completed,
        Event::Failed => settings.failed,
        Event::Cancelled => settings.cancelled,
        Event::Review => settings.review,
    };
    wanted.then_some(event)
}

fn text(event: Event, task: &Task) -> String {
    let what = match event {
        Event::Completed => "concluiu",
        Event::Failed => "falhou",
        Event::Cancelled => "foi cancelada",
        Event::Review => "terminou e aguarda revisão",
    };
    let title = task
        .spec
        .role
        .clone()
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| task.spec.prompt.lines().next().unwrap_or("").chars().take(80).collect());
    let mut out = format!("Tarefa do {} {what}: {title}", task.spec.agent.label());
    if let (Event::Failed, Some(kind)) = (event, task.failure) {
        let cause = match kind {
            av_core::FailureKind::RateLimit => "limite de uso",
            av_core::FailureKind::Auth => "CLI sem login",
            av_core::FailureKind::Network => "rede",
            av_core::FailureKind::Context => "contexto esgotado",
            av_core::FailureKind::Timeout => "tempo máximo",
        };
        out.push_str(&format!(" [causa: {cause}]"));
    }
    if let Some(cost) = task.cost_usd {
        out.push_str(&format!(" (US$ {cost:.2})"));
    }
    if let Some(summary) = task.summary.as_deref().filter(|s| !s.trim().is_empty()) {
        let short: String = av_core::panels::to_text(summary).trim().chars().take(400).collect();
        out.push_str(&format!("\n{short}"));
    }
    out
}

/// Corpo e tipo do POST.
pub fn payload(event: Event, task: &Task, format: Format) -> (&'static str, String) {
    let message = text(event, task);
    match format {
        Format::Text => ("text/plain; charset=utf-8", message),
        Format::Json => (
            "application/json",
            json!({
                "text": message,
                "content": message,
                "event": event,
                "task": {
                    "id": task.id,
                    "agent": task.spec.agent,
                    "role": task.spec.role,
                    "prompt": task.spec.prompt,
                    "cwd": task.spec.cwd,
                    "status": task.status,
                    "cost_usd": task.cost_usd,
                    "summary": task.summary.as_deref().map(av_core::panels::to_text),
                    "branch": task.worktree.as_ref().map(|w| w.branch.clone()),
                },
            })
            .to_string(),
        ),
    }
}

/// Por que um POST falhou.
#[derive(Debug, thiserror::Error)]
pub enum PostError {
    /// Sem o endereço, que é a credencial do webhook e sairia no log.
    #[error("{0}")]
    Network(reqwest::Error),
    /// O segundo campo é a espera que o serviço pediu (`Retry-After` em segundos).
    #[error("o webhook respondeu {0}")]
    Status(reqwest::StatusCode, Option<Duration>),
}

impl From<reqwest::Error> for PostError {
    fn from(e: reqwest::Error) -> Self {
        PostError::Network(e.without_url())
    }
}

impl PostError {
    /// Vale tentar de novo: erro de rede (inclui o tempo esgotado), resposta 5xx ou limite de pedidos (429).
    fn retryable(&self) -> bool {
        match self {
            PostError::Network(_) => true,
            PostError::Status(status, _) => status.is_server_error() || *status == reqwest::StatusCode::TOO_MANY_REQUESTS,
        }
    }

    /// Quanto esperar antes de tentar de novo: `delay`, ou mais, se o serviço pediu.
    fn wait(&self, delay: Duration) -> Duration {
        match self {
            PostError::Status(_, Some(asked)) => delay.max(*asked),
            _ => delay,
        }
    }
}

async fn post(client: &reqwest::Client, url: &str, event: Event, task: &Task, format: Format) -> Result<(), PostError> {
    let (content_type, body) = payload(event, task, format);
    let resp = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, content_type)
        .body(body)
        .timeout(POST_TIMEOUT)
        .send()
        .await?;
    if !resp.status().is_success() {
        let asked = resp.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok());
        return Err(PostError::Status(resp.status(), asked.map(Duration::from_secs)));
    }
    Ok(())
}

/// Ritmo do seguidor. Os testes encurtam tudo.
#[derive(Debug, Clone)]
pub struct Follow {
    /// Espera antes da 2.ª e da 3.ª tentativa.
    pub retry_delays: [Duration; 2],
    /// Sem mensagem no barramento, de quanto em quanto tempo relê o feed.
    pub poll: Duration,
    /// Mudanças mais velhas que isto são descartadas.
    pub max_age: Duration,
    pub resumed: Resumed,
}

impl Default for Follow {
    fn default() -> Self {
        Self {
            retry_delays: [Duration::from_secs(2), Duration::from_secs(8)],
            poll: Duration::from_secs(5),
            max_age: MAX_AGE,
            resumed: Resumed::default(),
        }
    }
}

/// As tarefas que o reinício interrompeu e já voltaram a trabalhar, e até onde o feed conta essa interrupção.
#[derive(Debug, Clone, Default)]
pub struct Resumed {
    tasks: HashSet<Uuid>,
    until: u64,
}

/// Continua as interrompidas (`Manager::resume_interrupted`) e devolve quantas foram, com o que o webhook deixa passar.
pub fn resume_interrupted(manager: &Manager) -> (usize, Resumed) {
    if !manager.limits().resume_interrupted {
        return (0, Resumed::default());
    }
    let until = manager.last_change_seq().unwrap_or(0);
    let failed = TaskFilter { status: Some(TaskStatus::Failed), roots: Some(true), ..TaskFilter::default() };
    let before = manager.list_tasks(1000, None, &failed).unwrap_or_default();
    let count = manager.resume_interrupted();
    // A que não voltou continua marcada como interrompida, e a falha dela é avisada.
    let back = |task: &Task| task.interrupted && manager.get_task(task.id).is_ok_and(|now| !now.interrupted);
    (count, Resumed { tasks: before.iter().filter(|t| back(t)).map(|t| t.id).collect(), until })
}

/// Manda o aviso, com até 3 tentativas nas falhas que valem repetir, dentro de [`DELIVERY_BUDGET`].
async fn deliver(client: &reqwest::Client, settings: &WebhookSettings, event: Event, task: &Task, follow: &Follow) {
    let started = std::time::Instant::now();
    let attempts = async {
        for attempt in 0..=follow.retry_delays.len() {
            match post(client, &settings.url, event, task, settings.format).await {
                Ok(()) => return,
                // Esperar mais do que cabe no prazo só seguraria os outros avisos.
                Err(e) if e.retryable()
                    && attempt < follow.retry_delays.len()
                    && started.elapsed().saturating_add(e.wait(follow.retry_delays[attempt])) < DELIVERY_BUDGET =>
                {
                    tracing::debug!(task = %task.id, "webhook falhou (tentativa {}): {e}; tentando de novo", attempt + 1);
                    tokio::time::sleep(e.wait(follow.retry_delays[attempt])).await;
                }
                Err(e) => {
                    tracing::warn!(task = %task.id, "webhook falhou: {e}");
                    return;
                }
            }
        }
    };
    if tokio::time::timeout(DELIVERY_BUDGET, attempts).await.is_err() {
        tracing::warn!(task = %task.id, "webhook desistiu: as tentativas passaram de {}s", DELIVERY_BUDGET.as_secs());
    }
}

/// O aviso que a mudança merece, com a tarefa como ela está agora mas no estado da mudança. `None`:
/// mudança velha, sem estado final, de tarefa apagada ou fora da configuração.
fn wanted(manager: &Manager, change: &TaskChange, settings: &WebhookSettings, follow: &Follow) -> Option<(Event, Task)> {
    if change.kind != TaskChangeKind::Status || !settings.enabled {
        return None;
    }
    if change.to_status == Some(TaskStatus::Failed) && change.seq <= follow.resumed.until && follow.resumed.tasks.contains(&change.task_id) {
        return None;
    }
    let age = chrono::Utc::now().signed_duration_since(change.at);
    if age.to_std().is_ok_and(|age| age > follow.max_age) {
        tracing::debug!(task = %change.task_id, "webhook: mudança de {} min atrás descartada", age.num_minutes());
        return None;
    }
    let mut task = manager.get_task(change.task_id).ok()?;
    task.status = change.to_status?;
    let event = decide(change.from_status, &task, settings)?;
    Some((event, task))
}

/// Segue o feed de mudanças e dispara o webhook nas transições para um estado final.
pub fn spawn(manager: Manager, resumed: Resumed) {
    spawn_with(manager, Follow { resumed, ..Follow::default() });
}

/// Uma página do feed já decidida: o `seq` de cada mudança e o aviso que ela merece.
struct Page {
    reset: bool,
    next: u64,
    changes: Vec<(u64, Option<(Event, Task)>)>,
    settings: WebhookSettings,
}

/// Lê a página depois de `cursor` e decide os avisos, com a configuração lida uma vez. Bloqueia.
fn read_page(manager: &Manager, cursor: u64, follow: &Follow) -> Result<Page, ManagerError> {
    let page = manager.changes(cursor, 100)?;
    let settings: WebhookSettings = manager.load_setting(KEY).unwrap_or_default();
    let changes = page.changes.iter().map(|change| (change.seq, wanted(manager, change, &settings, follow))).collect();
    Ok(Page { reset: page.reset, next: page.next, changes, settings })
}

pub(crate) fn spawn_with(manager: Manager, follow: Follow) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        let client = reqwest::Client::new();
        // Assina antes de ler o feed: nada que mude entre a leitura e a espera fica sem acordar o laço.
        let mut bus = manager.subscribe();
        let start = crate::routes::blocking(&manager, |m| {
            let saved: Option<u64> = m.load_setting(CURSOR_KEY).unwrap_or_default();
            Ok(match saved {
                Some(cursor) => cursor,
                None => {
                    let end = m.last_change_seq().unwrap_or(0);
                    save_cursor(m, end);
                    end
                }
            })
        });
        let mut cursor = start.await.unwrap_or(0);
        loop {
            loop {
                let page = {
                    let follow = follow.clone();
                    crate::routes::blocking(&manager, move |m| read_page(m, cursor, &follow)).await
                };
                let page = match page {
                    Ok(page) => page,
                    Err(e) => {
                        tracing::warn!("webhook: falha ao ler o feed de mudanças: {e}");
                        break;
                    }
                };
                if page.reset {
                    tracing::warn!("webhook: o feed perdeu mudanças depois do cursor {cursor}; seguindo de {}", page.next);
                }
                if page.changes.is_empty() {
                    if page.next != cursor {
                        cursor = page.next;
                        store_cursor(&manager, cursor).await;
                    }
                    break;
                }
                let mut saved = true;
                for (seq, wanted) in page.changes {
                    cursor = seq;
                    saved = false;
                    if let Some((event, task)) = wanted {
                        deliver(&client, &page.settings, event, &task, &follow).await;
                        store_cursor(&manager, cursor).await;
                        saved = true;
                    }
                }
                if !saved {
                    store_cursor(&manager, cursor).await;
                }
            }
            // Espera um aviso de tarefa ou o tempo de reler o feed.
            let closed = tokio::select! {
                closed = async {
                    loop {
                        match bus.recv().await {
                            Ok(av_core::BusMessage::TaskUpdated(_) | av_core::BusMessage::TaskDeleted(_)) => return false,
                            Ok(_) => {}
                            Err(RecvError::Lagged(missed)) => {
                                manager.note_bus_lag(missed);
                                return false;
                            }
                            Err(RecvError::Closed) => return true,
                        }
                    }
                } => closed,
                _ = tokio::time::sleep(follow.poll) => false,
            };
            if closed {
                break;
            }
            // Junta o que chegou de uma vez antes de reler o feed.
            while bus.try_recv().is_ok() {}
        }
    })
}

async fn store_cursor(manager: &Manager, cursor: u64) {
    let _ = crate::routes::blocking(manager, move |m| {
        save_cursor(m, cursor);
        Ok(())
    })
    .await;
}

fn save_cursor(manager: &Manager, cursor: u64) {
    if let Err(e) = manager.save_setting(CURSOR_KEY, &cursor) {
        tracing::warn!("webhook: falha ao gravar o cursor do feed: {e}");
    }
}

pub(crate) async fn get_settings(State(s): State<AppState>) -> Response {
    crate::routes::respond(crate::routes::blocking(&s.manager, |m| m.load_setting::<WebhookSettings>(KEY)).await)
}

pub(crate) async fn save_settings(State(s): State<AppState>, Json(settings): Json<WebhookSettings>) -> Response {
    let settings = match settings.validate() {
        Ok(settings) => settings,
        Err(message) => return error(StatusCode::BAD_REQUEST, &message),
    };
    let saved = settings.clone();
    match crate::routes::blocking(&s.manager, move |m| m.save_setting(KEY, &saved)).await {
        Ok(()) => Json(settings).into_response(),
        Err(e) => manager_error(e),
    }
}

/// Manda um aviso de exemplo com a configuração da tela (ainda não salva).
pub(crate) async fn test(Json(settings): Json<WebhookSettings>) -> Response {
    let settings = match (WebhookSettings { enabled: true, ..settings }).validate() {
        Ok(settings) => settings,
        Err(message) => return error(StatusCode::BAD_REQUEST, &message),
    };
    let sample: Task = serde_json::from_value(json!({
        "id": uuid::Uuid::nil(), "agent": "claude_code", "prompt": "Teste do webhook do agent-vision",
        "cwd": "/", "role": "teste", "status": "completed", "created_at": chrono::Utc::now(),
        "started_at": null, "finished_at": null, "exit_code": 0, "session_id": null,
        "cost_usd": 0.01, "summary": "Se você está lendo isto, o webhook funciona.", "retry_of": null
    }))
    .expect("tarefa de exemplo válida");
    match post(&reqwest::Client::new(), &settings.url, Event::Completed, &sample, settings.format).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => error(StatusCode::BAD_GATEWAY, &e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(status: &str, parent: bool, worktree: Option<&str>) -> Task {
        serde_json::from_value(json!({
            "id": uuid::Uuid::new_v4(), "agent": "codex", "prompt": "corrigir o login\nmais", "cwd": "/p",
            "status": status, "created_at": "2026-11-24T00:00:00Z", "started_at": null, "finished_at": null,
            "exit_code": null, "session_id": null, "cost_usd": 0.5, "summary": "feito", "retry_of": null,
            "parent_id": if parent { Some(uuid::Uuid::new_v4()) } else { None },
            "worktree": worktree.map(|state| json!({
                "repo": "/p", "name": "x", "path": "/w", "dir": "/w", "branch": "av/x", "base": "a", "state": state
            })),
        }))
        .unwrap()
    }

    fn on() -> WebhookSettings {
        WebhookSettings { enabled: true, url: "http://127.0.0.1:1/x".into(), ..WebhookSettings::default() }
    }

    #[test]
    fn decide_so_avisa_na_transicao_e_respeita_as_escolhas() {
        let s = on();
        assert_eq!(decide(Some(TaskStatus::Running), &task("completed", false, None), &s), Some(Event::Completed));
        assert_eq!(decide(None, &task("failed", false, None), &s), Some(Event::Failed));
        assert_eq!(decide(Some(TaskStatus::Running), &task("review", false, Some("active")), &s), Some(Event::Review));
        // Já terminada antes: uma atualização (ex.: anotação) não avisa de novo.
        assert_eq!(decide(Some(TaskStatus::Completed), &task("completed", false, None), &s), None);
        // Mesclar o que estava em revisão não é outro fim; esperar subtarefas não é fim nenhum.
        assert_eq!(decide(Some(TaskStatus::Review), &task("completed", false, None), &s), None);
        assert_eq!(decide(Some(TaskStatus::Running), &task("waiting", false, None), &s), None);
        assert_eq!(decide(Some(TaskStatus::Running), &task("blocked", false, None), &s), None);
        assert_eq!(decide(Some(TaskStatus::Waiting), &task("completed", false, None), &s), Some(Event::Completed));
        assert_eq!(decide(Some(TaskStatus::Running), &task("cancelled", false, None), &s), None);
        assert_eq!(decide(Some(TaskStatus::Running), &task("completed", true, None), &s), None);
        let subtasks = WebhookSettings { subtasks: true, ..on() };
        assert_eq!(decide(Some(TaskStatus::Running), &task("completed", true, None), &subtasks), Some(Event::Completed));
        assert_eq!(decide(Some(TaskStatus::Running), &task("running", false, None), &s), None);
        let only_p = WebhookSettings { projects: vec!["/p".into()], ..on() };
        assert_eq!(decide(Some(TaskStatus::Running), &task("failed", false, None), &only_p), Some(Event::Failed));
        let other = WebhookSettings { projects: vec!["/outro".into(), "/p2".into()], ..on() };
        assert_eq!(decide(Some(TaskStatus::Running), &task("failed", false, None), &other), None);
        let labeled = WebhookSettings { labels: vec!["urgente".into()], ..on() };
        assert_eq!(decide(Some(TaskStatus::Running), &task("failed", false, None), &labeled), None);
        let mut urgent = task("failed", false, None);
        urgent.labels = vec!["urgente".into()];
        assert_eq!(decide(Some(TaskStatus::Running), &urgent, &labeled), Some(Event::Failed));
        urgent.failure = Some(av_core::FailureKind::RateLimit);
        let (_, body) = payload(Event::Failed, &urgent, Format::Text);
        assert!(body.starts_with("Tarefa do Codex falhou: corrigir o login [causa: limite de uso]"), "{body}");
        let off = WebhookSettings { enabled: false, ..on() };
        assert_eq!(decide(Some(TaskStatus::Running), &task("completed", false, None), &off), None);
    }

    #[test]
    fn payload_em_json_tem_texto_para_slack_e_dados_da_tarefa() {
        let t = task("completed", false, None);
        let (kind, body) = payload(Event::Completed, &t, Format::Json);
        assert_eq!(kind, "application/json");
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["text"], "Tarefa do Codex concluiu: corrigir o login (US$ 0.50)\nfeito");
        assert_eq!(value["event"], "completed");
        assert_eq!(value["task"]["status"], "completed");
        let (kind, body) = payload(Event::Failed, &t, Format::Text);
        assert_eq!(kind, "text/plain; charset=utf-8");
        assert!(body.starts_with("Tarefa do Codex falhou: corrigir o login"));
    }

    #[test]
    fn url_precisa_ser_http() {
        assert!(WebhookSettings { url: "ftp://x".into(), ..on() }.validate().is_err());
        assert!(WebhookSettings { enabled: false, url: "".into(), ..on() }.validate().is_ok());
        assert_eq!(WebhookSettings { url: " https://a/b ".into(), ..on() }.validate().unwrap().url, "https://a/b");
    }

    #[tokio::test]
    async fn dispara_o_post_quando_a_tarefa_termina() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/hook", listener.local_addr().unwrap());
        let received = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let mut data = Vec::new();
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                data.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&data);
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text[..end]
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ").map(|v| v.trim().parse::<usize>().unwrap()))
                        .unwrap_or(0);
                    if data.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            socket.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n").await.unwrap();
            String::from_utf8(data).unwrap()
        });
        let t = task("completed", false, None);
        post(&reqwest::Client::new(), &url, Event::Completed, &t, Format::Text).await.unwrap();
        let request = received.await.unwrap();
        assert!(request.starts_with("POST /hook"));
        assert!(request.contains("Tarefa do Codex concluiu"));
    }

    /// Servidor de webhook de teste: responde cada pedido com o próximo status da lista (depois, 200)
    /// e manda o pedido inteiro pelo canal.
    async fn hook_server(statuses: Vec<u16>) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/hook", listener.local_addr().unwrap());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            for n in 0.. {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let mut buf = vec![0u8; 8192];
                let mut data = Vec::new();
                loop {
                    let read = socket.read(&mut buf).await.unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    data.extend_from_slice(&buf[..read]);
                    let text = String::from_utf8_lossy(&data);
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len = text[..end]
                            .lines()
                            .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ").map(|v| v.trim().parse::<usize>().unwrap()))
                            .unwrap_or(0);
                        if data.len() >= end + 4 + len {
                            break;
                        }
                    }
                }
                let status = statuses.get(n).copied().unwrap_or(200);
                let wait = if status == 429 { "retry-after: 1\r\n" } else { "" };
                let reply = format!("HTTP/1.1 {status} X\r\n{wait}content-length: 0\r\nconnection: close\r\n\r\n");
                let _ = socket.write_all(reply.as_bytes()).await;
                let _ = tx.send(String::from_utf8_lossy(&data).into_owned());
            }
        });
        (url, rx)
    }

    /// Manager com uma CLI falsa do Claude que conclui na hora, e o webhook ligado para `url`.
    fn hooked_manager(dir: &std::path::Path, url: &str) -> Manager {
        let bin = av_fake_cli::sh(
            &dir.join("claude"),
            "read prompt\necho '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}'",
        );
        let manager =
            Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, bin)].into()).unwrap();
        let settings = WebhookSettings { enabled: true, url: url.into(), format: Format::Text, ..WebhookSettings::default() };
        manager.save_setting(KEY, &settings).unwrap();
        manager
    }

    /// Envia uma tarefa e espera ela terminar.
    async fn run_task(manager: &Manager, dir: &std::path::Path, prompt: &str) -> Task {
        let spec: av_core::TaskSpec =
            serde_json::from_value(json!({ "agent": "claude_code", "prompt": prompt, "cwd": dir, "autonomy": "read_only" })).unwrap();
        let task = manager.submit(spec).unwrap();
        for _ in 0..500 {
            let current = manager.get_task(task.id).unwrap();
            if current.status.is_settled() {
                return current;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("a tarefa {prompt} não terminou");
    }

    fn fast() -> Follow {
        Follow { retry_delays: [Duration::from_millis(10), Duration::from_millis(20)], poll: Duration::from_millis(20), ..Follow::default() }
    }

    /// Espera o cursor do seguidor chegar ao fim do feed.
    async fn caught_up(manager: &Manager) {
        let end = manager.last_change_seq().unwrap();
        for _ in 0..500 {
            if manager.load_setting::<Option<u64>>(CURSOR_KEY).unwrap() == Some(end) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("o seguidor não chegou ao fim do feed ({end})");
    }

    #[tokio::test]
    async fn avisa_o_que_terminou_com_o_seguidor_parado_e_comeca_no_fim_na_primeira_vez() {
        let dir = tempfile::tempdir().unwrap();
        let (url, mut hooks) = hook_server(Vec::new()).await;
        let manager = hooked_manager(dir.path(), &url);
        run_task(&manager, dir.path(), "antiga").await;
        // Primeira subida: começa no fim, sem reenviar a tarefa que já tinha terminado.
        let follower = spawn_with(manager.clone(), fast());
        caught_up(&manager).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(hooks.try_recv().is_err(), "reenviou o histórico");
        follower.abort();
        let _ = follower.await;

        // Termina com o seguidor parado e é avisada quando ele volta.
        run_task(&manager, dir.path(), "feita com o seguidor parado").await;
        assert!(hooks.try_recv().is_err());
        let follower = spawn_with(manager.clone(), fast());
        let request = tokio::time::timeout(Duration::from_secs(5), hooks.recv()).await.unwrap().unwrap();
        assert!(request.contains("concluiu: feita com o seguidor parado"), "{request}");
        caught_up(&manager).await;

        // Com o seguidor no ar, a próxima chega também, uma vez só.
        run_task(&manager, dir.path(), "ao vivo").await;
        let request = tokio::time::timeout(Duration::from_secs(5), hooks.recv()).await.unwrap().unwrap();
        assert!(request.contains("concluiu: ao vivo"), "{request}");
        caught_up(&manager).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(hooks.try_recv().is_err(), "avisou duas vezes");
        follower.abort();
    }

    #[tokio::test]
    async fn tenta_de_novo_em_500_ate_tres_vezes() {
        let dir = tempfile::tempdir().unwrap();
        let (url, mut hooks) = hook_server(vec![500, 200]).await;
        let manager = hooked_manager(dir.path(), &url);
        manager.save_setting(CURSOR_KEY, &manager.last_change_seq().unwrap()).unwrap();
        run_task(&manager, dir.path(), "instável").await;
        let follower = spawn_with(manager.clone(), fast());
        for _ in 0..2 {
            let request = tokio::time::timeout(Duration::from_secs(5), hooks.recv()).await.unwrap().unwrap();
            assert!(request.contains("concluiu: instável"), "{request}");
        }
        caught_up(&manager).await;
        assert!(hooks.try_recv().is_err());
        follower.abort();

        // Sempre 503: três tentativas e desiste; 404 não se repete.
        for (statuses, expected) in [(vec![503; 5], 3), (vec![404, 200], 1)] {
            let dir = tempfile::tempdir().unwrap();
            let (url, mut hooks) = hook_server(statuses).await;
            let manager = hooked_manager(dir.path(), &url);
            manager.save_setting(CURSOR_KEY, &manager.last_change_seq().unwrap()).unwrap();
            run_task(&manager, dir.path(), "fora do ar").await;
            let follower = spawn_with(manager.clone(), fast());
            caught_up(&manager).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            let mut got = 0;
            while hooks.try_recv().is_ok() {
                got += 1;
            }
            assert_eq!(got, expected);
            follower.abort();
        }
    }

    #[tokio::test]
    async fn no_limite_de_pedidos_espera_o_que_o_servico_pediu() {
        let dir = tempfile::tempdir().unwrap();
        let (url, mut hooks) = hook_server(vec![429, 200]).await;
        let manager = hooked_manager(dir.path(), &url);
        manager.save_setting(CURSOR_KEY, &manager.last_change_seq().unwrap()).unwrap();
        run_task(&manager, dir.path(), "limitada").await;
        let follower = spawn_with(manager.clone(), fast());
        tokio::time::timeout(Duration::from_secs(5), hooks.recv()).await.unwrap().unwrap();
        let refused = std::time::Instant::now();
        let request = tokio::time::timeout(Duration::from_secs(5), hooks.recv()).await.unwrap().unwrap();
        assert!(request.contains("concluiu: limitada"), "{request}");
        assert!(refused.elapsed() >= Duration::from_millis(900), "não esperou o Retry-After: {:?}", refused.elapsed());
        follower.abort();
    }

    #[tokio::test]
    async fn a_falha_de_quem_a_subida_retomou_nao_avisa() {
        let dir = tempfile::tempdir().unwrap();
        let manager = hooked_manager(dir.path(), "http://127.0.0.1:1/x");
        let task = run_task(&manager, dir.path(), "retomada").await;
        let settings: WebhookSettings = manager.load_setting(KEY).unwrap();
        let failed = |seq| TaskChange {
            seq,
            task_id: task.id,
            kind: TaskChangeKind::Status,
            from_status: Some(TaskStatus::Running),
            to_status: Some(TaskStatus::Failed),
            at: chrono::Utc::now(),
        };
        let follow = Follow { resumed: Resumed { tasks: [task.id].into(), until: 5 }, ..fast() };
        assert!(wanted(&manager, &failed(5), &settings, &follow).is_none());
        let (event, _) = wanted(&manager, &failed(6), &settings, &follow).expect("a falha depois de retomada é de verdade");
        assert_eq!(event, Event::Failed);
    }

    #[tokio::test]
    async fn descarta_mudanca_velha_e_anda_com_o_webhook_desligado() {
        let dir = tempfile::tempdir().unwrap();
        let (url, mut hooks) = hook_server(Vec::new()).await;
        let manager = hooked_manager(dir.path(), &url);
        manager.save_setting(CURSOR_KEY, &manager.last_change_seq().unwrap()).unwrap();
        run_task(&manager, dir.path(), "velha").await;
        // Idade máxima zero: toda mudança já é velha.
        let follower = spawn_with(manager.clone(), Follow { max_age: Duration::ZERO, ..fast() });
        caught_up(&manager).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(hooks.try_recv().is_err(), "avisou de mudança velha");
        follower.abort();
        let _ = follower.await;

        // Desligado, o cursor anda e ligar depois não despeja o passado.
        let off = WebhookSettings { enabled: false, ..manager.load_setting::<WebhookSettings>(KEY).unwrap() };
        manager.save_setting(KEY, &off).unwrap();
        let follower = spawn_with(manager.clone(), fast());
        run_task(&manager, dir.path(), "desligado").await;
        caught_up(&manager).await;
        manager.save_setting(KEY, &WebhookSettings { enabled: true, ..off }).unwrap();
        run_task(&manager, dir.path(), "religado").await;
        let request = tokio::time::timeout(Duration::from_secs(5), hooks.recv()).await.unwrap().unwrap();
        assert!(request.contains("concluiu: religado"), "{request}");
        assert!(hooks.try_recv().is_err());
        follower.abort();
    }

    #[tokio::test]
    async fn falha_de_rede_nao_leva_o_endereco_que_e_a_credencial() {
        let url = "http://127.0.0.1:1/services/T000/TOKENSECRETO";
        let error = post(&reqwest::Client::new(), url, Event::Completed, &task("completed", false, None), Format::Text).await.unwrap_err();
        assert!(error.retryable());
        for text in [error.to_string(), format!("{error:?}")] {
            assert!(!text.contains("TOKENSECRETO") && !text.contains("services"), "o endereço apareceu no erro");
        }
    }
}
