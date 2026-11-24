#![cfg(unix)]

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use av_core::{AgentKind, Autonomy, BusMessage, EventKind, Manager, Store, TaskSpec, TaskStatus};
use uuid::Uuid;

/// Cria um executável que imita `claude -p --output-format stream-json`.
fn fake_claude(body: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("claude");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn manager(bin: PathBuf) -> Manager {
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin)]);
    Manager::with_binaries(Store::in_memory().unwrap(), bins).unwrap()
}

fn spec() -> TaskSpec {
    TaskSpec {
        agent: AgentKind::ClaudeCode,
        prompt: "diga oi".into(),
        cwd: std::env::temp_dir().display().to_string(),
        role: Some("tester".into()),
        model: None,
        autonomy: Autonomy::ReadOnly,
    }
}

async fn wait_terminal(mgr: &Manager, id: Uuid) -> av_core::Task {
    let mut rx = mgr.subscribe();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let task = mgr.get_task(id).unwrap();
            if task.status.is_terminal() {
                return task;
            }
            let _ = rx.recv().await;
        }
    })
    .await
    .expect("tarefa não terminou a tempo")
}

#[tokio::test]
async fn runs_task_and_records_events() {
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"sess-1","model":"fake"}'
echo "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"recebi: $prompt\"}]}}"
echo 'aviso qualquer' >&2
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.5}'"#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;

    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.session_id.as_deref(), Some("sess-1"));
    assert_eq!(done.summary.as_deref(), Some("ok"));
    assert_eq!(done.cost_usd, Some(0.5));
    assert_eq!(done.exit_code, Some(0));

    let events = mgr.events(task.id, None).unwrap();
    let kinds: Vec<_> = events.iter().map(|e| &e.kind).collect();
    assert!(kinds.contains(&&EventKind::Message { text: "recebi: diga oi".into() }));
    assert!(kinds.iter().any(|k| matches!(k, EventKind::Stderr { .. })));
    assert_eq!(
        kinds.last(),
        Some(&&EventKind::Status { status: TaskStatus::Completed })
    );
    // seq é contínuo e crescente.
    assert!(events.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    // `after` filtra o histórico.
    assert_eq!(mgr.events(task.id, Some(2)).unwrap().len(), events.len() - 2);
}

#[tokio::test]
async fn nonzero_exit_marks_failed() {
    let mgr = manager(fake_claude("echo 'quebrou' >&2; exit 3"));
    let task = mgr.submit(spec()).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Failed);
    assert_eq!(done.exit_code, Some(3));
}

#[tokio::test]
async fn cancel_kills_process() {
    let mgr = manager(fake_claude("sleep 30"));
    let task = mgr.submit(spec()).unwrap();
    // Espera chegar em Running.
    let mut rx = mgr.subscribe();
    while mgr.get_task(task.id).unwrap().status != TaskStatus::Running {
        let _ = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await;
    }
    mgr.cancel(task.id).unwrap();
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Cancelled);
    assert!(mgr.cancel(task.id).is_err());
}

#[tokio::test]
async fn retry_creates_linked_task() {
    let mgr = manager(fake_claude("echo '{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"x\"}'"));
    let first = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, first.id).await;
    let second = mgr.retry(first.id).unwrap();
    assert_eq!(second.retry_of, Some(first.id));
    assert_eq!(second.spec.prompt, first.spec.prompt);
    wait_terminal(&mgr, second.id).await;
    assert_eq!(mgr.list_tasks(10).unwrap().len(), 2);
}

#[tokio::test]
async fn rejects_invalid_specs() {
    let mgr = manager(fake_claude("true"));
    let mut bad = spec();
    bad.cwd = "/nao/existe/mesmo".into();
    assert!(mgr.submit(bad).is_err());
    let mut empty = spec();
    empty.prompt = "  ".into();
    assert!(mgr.submit(empty).is_err());
}

#[tokio::test]
async fn bus_carries_updates() {
    let mgr = manager(fake_claude("true"));
    let mut rx = mgr.subscribe();
    let task = mgr.submit(spec()).unwrap();
    let first = rx.recv().await.unwrap();
    assert!(matches!(first, BusMessage::TaskUpdated(t) if t.id == task.id));
}
