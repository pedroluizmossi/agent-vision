//! Webhook de fim de tarefa: um POST para uma URL configurada (Slack, ntfy, Discord, um script
//! seu) quando uma tarefa conclui, falha, é cancelada ou fica aguardando revisão.

use std::collections::HashMap;
use std::time::Duration;

use av_core::{BusMessage, Manager, Task, TaskStatus, WorktreeState};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::AppState;
use crate::routes::{error, manager_error};

pub(crate) const KEY: &str = "webhook";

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
        self.projects = self.projects.iter().map(|p| p.trim().trim_end_matches('/').to_owned()).filter(|p| !p.is_empty()).collect();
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
    if !settings.enabled || settings.url.is_empty() || before.is_some_and(TaskStatus::is_terminal) {
        return None;
    }
    if task.parent_id.is_some() && !settings.subtasks {
        return None;
    }
    let cwd = task.spec.cwd.as_str();
    if !settings.projects.is_empty() && !settings.projects.iter().any(|p| cwd == p || cwd.starts_with(&format!("{p}/"))) {
        return None;
    }
    if !settings.labels.is_empty() && !task.labels.iter().any(|l| settings.labels.contains(l)) {
        return None;
    }
    let event = match task.status {
        TaskStatus::Completed if task.worktree.as_ref().is_some_and(|w| w.state == WorktreeState::Active) => Event::Review,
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
        let short: String = summary.trim().chars().take(400).collect();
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
                    "summary": task.summary,
                    "branch": task.worktree.as_ref().map(|w| w.branch.clone()),
                },
            })
            .to_string(),
        ),
    }
}

async fn post(client: &reqwest::Client, url: &str, event: Event, task: &Task, format: Format) -> anyhow::Result<()> {
    let (content_type, body) = payload(event, task, format);
    let resp = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, content_type)
        .body(body)
        .timeout(Duration::from_secs(10))
        .send()
        .await?;
    anyhow::ensure!(resp.status().is_success(), "o webhook respondeu {}", resp.status());
    Ok(())
}

/// Acompanha o barramento e dispara o webhook nas transições para um estado final.
pub fn spawn(manager: Manager) {
    tokio::spawn(async move {
        let client = reqwest::Client::new();
        let mut bus = manager.subscribe();
        let mut last: HashMap<uuid::Uuid, TaskStatus> = HashMap::new();
        loop {
            let task = match bus.recv().await {
                Ok(BusMessage::TaskUpdated(task)) => task,
                Ok(_) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(missed)) => {
                    manager.note_bus_lag(missed);
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            let before = last.insert(task.id, task.status);
            if task.status.is_terminal() {
                last.remove(&task.id);
            }
            let settings: WebhookSettings = manager.load_setting(KEY).unwrap_or_default();
            let Some(event) = decide(before, &task, &settings) else { continue };
            let client = client.clone();
            tokio::spawn(async move {
                if let Err(e) = post(&client, &settings.url, event, &task, settings.format).await {
                    tracing::warn!(task = %task.id, "webhook falhou: {e:#}");
                }
            });
        }
    });
}

pub(crate) async fn get_settings(State(s): State<AppState>) -> Response {
    match s.manager.load_setting::<WebhookSettings>(KEY) {
        Ok(settings) => Json(settings).into_response(),
        Err(e) => manager_error(e),
    }
}

pub(crate) async fn save_settings(State(s): State<AppState>, Json(settings): Json<WebhookSettings>) -> Response {
    let settings = match settings.validate() {
        Ok(settings) => settings,
        Err(message) => return error(StatusCode::BAD_REQUEST, &message),
    };
    match s.manager.save_setting(KEY, &settings) {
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
        Err(e) => error(StatusCode::BAD_GATEWAY, &format!("{e:#}")),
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
        assert_eq!(decide(Some(TaskStatus::Running), &task("completed", false, Some("active")), &s), Some(Event::Review));
        // Já terminada antes: uma atualização (ex.: anotação) não avisa de novo.
        assert_eq!(decide(Some(TaskStatus::Completed), &task("completed", false, None), &s), None);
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
}
