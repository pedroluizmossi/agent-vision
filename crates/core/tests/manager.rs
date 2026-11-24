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
        isolated: false,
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
    assert_eq!(mgr.list_tasks(10, None).unwrap().len(), 2);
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

#[tokio::test]
async fn send_message_resumes_the_session() {
    // Ecoa os argumentos para provar que o segundo turno usa --resume.
    let bin = fake_claude(
        r#"read prompt
echo '{"type":"system","subtype":"init","session_id":"sess-1"}'
echo "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"args: $*\"}]}}"
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok: $prompt\",\"total_cost_usd\":0.25}""#,
    );
    let mgr = manager(bin);
    let task = mgr.submit(spec()).unwrap();
    wait_terminal(&mgr, task.id).await;
    let first_turn = mgr.events(task.id, None).unwrap().len() as u64;

    let resumed = mgr.send_message(task.id, "e agora?".into()).unwrap();
    assert_eq!(resumed.turns, 2);
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.summary.as_deref(), Some("ok: e agora?"));
    assert_eq!(done.cost_usd, Some(0.5));

    let events = mgr.events(task.id, None).unwrap();
    assert!(events.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    let second: Vec<_> = events.iter().filter(|e| e.seq > first_turn).map(|e| &e.kind).collect();
    assert_eq!(second[0], &EventKind::UserMessage { text: "e agora?".into() });
    assert!(second.iter().any(
        |k| matches!(k, EventKind::Message { text } if text.contains("--resume sess-1"))
    ));
    let user_messages = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::UserMessage { .. }))
        .count();
    assert_eq!(user_messages, 2);
}

#[tokio::test]
async fn send_message_requires_idle_task_with_session() {
    let mgr = manager(fake_claude(
        r#"echo '{"type":"system","subtype":"init","session_id":"s"}'; sleep 30"#,
    ));
    let task = mgr.submit(spec()).unwrap();
    let mut rx = mgr.subscribe();
    while mgr.get_task(task.id).unwrap().session_id.is_none() {
        let _ = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await;
    }
    assert!(matches!(
        mgr.send_message(task.id, "oi".into()),
        Err(av_core::ManagerError::Busy(_))
    ));
    mgr.cancel(task.id).unwrap();
    wait_terminal(&mgr, task.id).await;

    let no_session = manager(fake_claude("true"));
    let t = no_session.submit(spec()).unwrap();
    wait_terminal(&no_session, t.id).await;
    assert!(matches!(
        no_session.send_message(t.id, "oi".into()),
        Err(av_core::ManagerError::Invalid(_))
    ));
}

#[tokio::test]
async fn pages_tasks_from_newest_to_oldest() {
    let mgr = manager(fake_claude("true"));
    let mut ids = Vec::new();
    for _ in 0..5 {
        let task = mgr.submit(spec()).unwrap();
        wait_terminal(&mgr, task.id).await;
        ids.push(task.id);
    }
    ids.reverse();
    let first = mgr.list_tasks(2, None).unwrap();
    let second = mgr.list_tasks(2, Some(first[1].id)).unwrap();
    let last = mgr.list_tasks(2, Some(second[1].id)).unwrap();
    let seen: Vec<Uuid> = first.iter().chain(&second).chain(&last).map(|t| t.id).collect();
    assert_eq!(seen, ids);
    assert!(mgr.list_tasks(2, Some(last[0].id)).unwrap().is_empty());
    assert_eq!(mgr.task_counts().unwrap().completed, 5);
    assert!(matches!(
        mgr.list_tasks(2, Some(Uuid::new_v4())),
        Err(av_core::ManagerError::NotFound(_))
    ));
}

#[tokio::test]
async fn deletes_only_stopped_tasks_with_their_events() {
    let mgr = manager(fake_claude("sleep 30"));
    let task = mgr.submit(spec()).unwrap();
    assert!(matches!(mgr.delete_task(task.id), Err(av_core::ManagerError::Busy(_))));

    mgr.cancel(task.id).unwrap();
    wait_terminal(&mgr, task.id).await;
    assert!(!mgr.events(task.id, None).unwrap().is_empty());
    let mut rx = mgr.subscribe();
    mgr.delete_task(task.id).unwrap();
    assert!(matches!(rx.recv().await.unwrap(), BusMessage::TaskDeleted(id) if id == task.id));
    assert!(matches!(mgr.get_task(task.id), Err(av_core::ManagerError::NotFound(_))));
    assert!(matches!(mgr.events(task.id, None), Err(av_core::ManagerError::NotFound(_))));
    assert!(matches!(mgr.delete_task(task.id), Err(av_core::ManagerError::NotFound(_))));
}

#[tokio::test]
async fn registers_projects_once_by_canonical_path() {
    let mgr = manager(fake_claude("true"));
    let dir = std::env::temp_dir().join(format!("av-proj-{}", Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let mut rx = mgr.subscribe();

    let project = mgr.add_project(&dir.join("sub/..").display().to_string(), None).unwrap();
    assert!(matches!(rx.recv().await.unwrap(), BusMessage::ProjectsChanged));
    assert_eq!(project.path, dir.canonicalize().unwrap().display().to_string());
    assert_eq!(project.name, dir.file_name().unwrap().to_string_lossy());
    assert!(matches!(
        mgr.add_project(&project.path, Some("outro".into())),
        Err(av_core::ManagerError::Conflict(_))
    ));
    assert!(mgr.add_project("/nao/existe/mesmo", None).is_err());
    assert_eq!(mgr.projects().unwrap(), vec![project.clone()]);

    mgr.remove_project(project.id).unwrap();
    assert!(mgr.projects().unwrap().is_empty());
    assert!(matches!(
        mgr.remove_project(project.id),
        Err(av_core::ManagerError::ProjectNotFound(_))
    ));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Repositório com um commit, para as tarefas isoladas.
fn git_project() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-proj-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let repo = git2::Repository::init(&dir).unwrap();
    repo.set_head("refs/heads/main").unwrap();
    std::fs::write(dir.join("a.txt"), "original\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("a.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "primeiro", &tree, &[]).unwrap();
    dir
}

const WRITES_FILE: &str = r#"read prompt
echo "$prompt" > feito.txt
echo '{"type":"system","subtype":"init","session_id":"sess-wt","model":"fake"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'"#;

#[tokio::test]
async fn tarefa_isolada_roda_na_worktree_e_o_merge_traz_o_resultado() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let task = mgr
        .submit(TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() })
        .unwrap();
    let wt = task.worktree.clone().expect("worktree criada no submit");
    assert_eq!(task.spec.cwd, project.display().to_string());
    let done = wait_terminal(&mgr, task.id).await;
    assert_eq!(done.status, TaskStatus::Completed);

    // O agent escreveu na worktree, não na pasta do projeto.
    assert!(std::path::Path::new(&wt.dir).join("feito.txt").exists());
    assert!(!project.join("feito.txt").exists());

    let review = mgr.task_review(task.id).await.unwrap();
    assert_eq!(review.files.len(), 1);
    assert_eq!(review.files[0].path, "feito.txt");
    assert_eq!(review.target_branch.as_deref(), Some("main"));

    let merged = mgr.merge_worktree(task.id).await.unwrap();
    let merged_wt = merged.worktree.unwrap();
    assert_eq!(merged_wt.state, av_core::WorktreeState::Merged);
    assert!(project.join("feito.txt").exists());
    assert!(!std::path::Path::new(&wt.path).exists());
    // O diff continua disponível depois do merge.
    assert_eq!(mgr.task_review(task.id).await.unwrap().files.len(), 1);
    // Sem a worktree não há onde retomar a sessão, nem o que mesclar de novo.
    assert!(matches!(mgr.send_message(task.id, "mais".into()), Err(av_core::ManagerError::Invalid(_))));
    assert!(matches!(mgr.merge_worktree(task.id).await, Err(av_core::ManagerError::Invalid(_))));
    std::fs::remove_dir_all(project).unwrap();
}

#[tokio::test]
async fn descartar_ou_apagar_a_tarefa_remove_a_worktree() {
    let project = git_project();
    let mgr = manager(fake_claude(WRITES_FILE));
    let isolated = || TaskSpec { cwd: project.display().to_string(), isolated: true, ..spec() };

    let first = mgr.submit(isolated()).unwrap();
    wait_terminal(&mgr, first.id).await;
    let discarded = mgr.discard_worktree(first.id).await.unwrap().worktree.unwrap();
    assert_eq!(discarded.state, av_core::WorktreeState::Discarded);
    assert!(!std::path::Path::new(&discarded.path).exists());
    assert!(mgr.task_review(first.id).await.is_err());

    let second = mgr.submit(isolated()).unwrap();
    let path = second.worktree.clone().unwrap().path;
    wait_terminal(&mgr, second.id).await;
    mgr.delete_task(second.id).unwrap();
    assert!(!std::path::Path::new(&path).exists());
    assert!(!project.join("feito.txt").exists());
    assert_eq!(git2::Repository::open(&project).unwrap().branches(None).unwrap().count(), 1);
    std::fs::remove_dir_all(project).unwrap();
}

#[tokio::test]
async fn tarefa_isolada_fora_de_repositorio_e_recusada() {
    let dir = std::env::temp_dir().join(format!("av-plain-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mgr = manager(fake_claude(WRITES_FILE));
    let err = mgr.submit(TaskSpec { cwd: dir.display().to_string(), isolated: true, ..spec() });
    assert!(matches!(err, Err(av_core::ManagerError::Invalid(_))));
    std::fs::remove_dir_all(dir).unwrap();
}
