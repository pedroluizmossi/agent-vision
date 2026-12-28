//! Teste opcional com as CLIs instaladas. Usa apenas projeto e banco temporários.
//! A primeira execução prepara a atribuição. Só o ID no banco de teste simula a sessão perdida.
use std::{collections::HashMap, time::Duration};
use av_core::{AgentKind, Limits, Manager, Store, SubmitOptions, TaskSpec, TaskStatus};
use av_core::work::{WorkAction, WorkFields, WorkKind};
use uuid::Uuid;

async fn run(agent: AgentKind, binary: &str, live: usize) {
    let root = tempfile::tempdir().unwrap();
    let db = root.path().join("test.db");
    let project_dir = root.path().join("project");
    std::fs::create_dir(&project_dir).unwrap();
    let open = |path, sessions| Manager::with_limits(Store::open(&db).unwrap(), HashMap::from([(agent, path)]),
        Limits { live_sessions: sessions, ..Default::default() }).unwrap();
    let mgr = open(av_fake_cli::sh(&root.path().join("seed"), "exit 0"), 0);
    let p = mgr.add_project(project_dir.to_str().unwrap(), None).unwrap().id;
    let create = |kind, title: &str, parent_id, dependencies| mgr.create_work_item(p, kind, WorkFields {
        title: title.into(), parent_id, dependencies, ..Default::default()
    }).unwrap().id;
    let feature = create(WorkKind::Feature, "Teste de retomada", None, vec![]);
    let a = create(WorkKind::Task, "Preparação", Some(feature), vec![]);
    create(WorkKind::Task, "Responda AV_OK sem usar ferramentas", Some(feature), vec![a]);
    let spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent":agent,"cwd":project_dir,"prompt":"Teste sem MCP. Não use ferramentas, não altere nada. Responda apenas AV_OK.",
        "autonomy": "full","timeout_secs":if agent == AgentKind::Omp { 210 } else { 65 }, "effort": (agent == AgentKind::Omp).then_some("low")
    })).unwrap();
    let id = mgr.submit_with(spec, SubmitOptions { work_id: Some(feature), ..Default::default() }).unwrap().0.id;
    let wait = |mgr: Manager| async move {
        tokio::time::timeout(Duration::from_secs(440), async {
            loop {
                let task = mgr.get_task(id).unwrap();
                if task.status.is_settled() { break task; }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }).await.unwrap()
    };
    let mut seed = wait(mgr.clone()).await;
    assert!(seed.status.succeeded());
    mgr.shutdown().await;
    drop(mgr);
    let missing = Uuid::new_v4().to_string();
    seed.session_id = Some(missing.clone());
    Store::open(&db).unwrap().save_task_state(&mut seed).unwrap();
    let mgr = open(binary.into(), live);
    mgr.transition_work_item(p, a, WorkAction::Accept, false).unwrap();
    let done = wait(mgr.clone()).await;
    let events = mgr.events(id, None).unwrap();
    mgr.shutdown().await;
    let recovered = events.iter().filter(|e| matches!(&e.kind, av_core::EventKind::Notice {text} if text.contains("Retomando o plano"))).count();
    eprintln!("{agent:?} status={:?} retomadas={recovered} sessão nova={}",done.status,done.session_id.as_ref().is_some_and(|s| s != &missing));
    assert_eq!(recovered, 1);
    assert_eq!(done.status, TaskStatus::Completed);
    assert!(done.session_id.is_some_and(|s| s != missing));
    assert_eq!(done.turns, 2);
}

#[tokio::test]
#[ignore = "usa a conta da CLI e pode gerar custo"]
async fn claude_real() { run(AgentKind::ClaudeCode, "claude", 0).await }
#[tokio::test]
#[ignore = "usa a conta da CLI e pode gerar custo"]
async fn claude_vivo_real() { run(AgentKind::ClaudeCode, "claude", 1).await }
#[tokio::test]
#[ignore = "usa a conta da CLI e pode gerar custo"]
async fn codex_real() { run(AgentKind::Codex, "codex", 0).await }
#[tokio::test]
#[ignore = "usa a conta da CLI e pode gerar custo"]
async fn omp_real() { run(AgentKind::Omp, "omp", 0).await }
#[tokio::test]
#[ignore = "usa a conta da CLI e pode gerar custo"]
async fn agy_real() { run(AgentKind::Agy, "agy", 0).await }
