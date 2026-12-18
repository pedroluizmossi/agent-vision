//! Prova opcional da conversa até a proposta MCP, em um daemon e projeto descartáveis.
use std::time::Duration;
use av_core::{Limits, Manager, SubmitOptions, TaskSpec, assistant};
use av_daemon::Config;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "usa o Codex instalado e pode gerar custo"]
async fn codex_propoe_plano_por_mcp_e_espera_aprovacao() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("demo");
    std::fs::create_dir(&path).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = Config::for_tests();
    config.addr = listener.local_addr().unwrap();
    config.token = uuid::Uuid::new_v4().to_string();
    config.db_path = temp.path().join("test.db");
    let mgr = Manager::open_with_limits(&config.db_path, Limits::default()).unwrap();
    let project = mgr.add_project(path.to_str().unwrap(), Some("Demo".into())).unwrap();
    mgr.enable_orchestration(&format!("http://{}/mcp", config.addr));
    let app = av_daemon::router(mgr.clone(), &config);
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
    let spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent":"codex", "chat":true, "cwd":temp.path(), "autonomy":"read_only", "timeout_secs":90,
        "prompt":"No projeto Demo, proponha uma feature Login pelo task_delegate com plan, uma única vez. Use títulos API, Tela e Integração para as tarefas. Integração depende de API e Tela. Todas com critérios. Use autonomia edit, sem isolamento. Aguarde aprovação, sem chamar outras ferramentas nem executar comandos."
    })).unwrap();
    let options = SubmitOptions { meta: [
        (assistant::META_ROLE.to_owned(), assistant::ROLE_CONVERSATION.to_owned()),
        (assistant::META_LEVEL.to_owned(), "ask".to_owned()),
    ].into(), ..Default::default() };
    let id = mgr.submit_with(spec, options).unwrap().0.id;
    let result = tokio::time::timeout(Duration::from_secs(110), async {
        while !mgr.get_task(id).unwrap().status.is_settled() { tokio::time::sleep(Duration::from_millis(100)).await; }
    }).await;
    mgr.shutdown().await;
    server.abort();
    result.unwrap();
    let actions = mgr.assistant_actions(id).unwrap();
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].state, assistant::ActionState::Pending);
    assert_eq!(actions[0].arguments["plan"].as_array().unwrap().len(), 4);
    assert!(mgr.work_items(project.id).unwrap().is_empty());
}
