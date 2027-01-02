//! Tarefas: lista, filtros, envio, limpeza, anexos, fila, permissões e o feed de mudanças.

use super::*;

/// Inicia um job pela rota (que responde `202`) e espera ele terminar por `GET /api/jobs/{id}`.
async fn run_job(app: &Router, method: Method, uri: &str, body: Option<serde_json::Value>) -> serde_json::Value {
    let (status, job) = call(app, method, uri, body).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    let id = job["id"].as_str().unwrap().to_owned();
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let (_, job) = call(app, Method::GET, &format!("/api/jobs/{id}"), None).await;
            if job["status"] != "running" {
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("o job não terminou")
}

#[tokio::test]
async fn a_triagem_e_o_descarte_seguem_o_escopo_das_worktrees_e_o_laudo_e_do_token_mestre() {
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), std::collections::HashMap::new()).unwrap();
    let app = router(manager, &Config::for_tests());
    let token = async |scope: &str| {
        let (_, created) = call(&app, Method::POST, "/api/tokens", Some(json!({ "name": scope, "scopes": [scope] }))).await;
        created["token"].as_str().unwrap().to_owned()
    };
    let (owner, reader) = (token("worktrees:write").await, token("tasks:read").await);
    let (list, discard, ask) = ("/api/worktrees/triage", "/api/worktrees/triage/discard", "/api/worktrees/triage/opinions");
    let (status, body) = call_with(&app, Method::GET, list, None, Some(&owner)).await;
    assert_eq!((status, &body["items"]), (StatusCode::OK, &json!([])));
    assert_eq!(call_with(&app, Method::GET, list, None, Some(&reader)).await.0, StatusCode::FORBIDDEN);

    // Uma que não existe não é erro do pedido: o motivo vem nela.
    let picks = json!({ "picks": [{ "id": Uuid::new_v4(), "stamp": "x" }] });
    let (status, body) = call_with(&app, Method::POST, discard, Some(picks.clone()), Some(&owner)).await;
    assert!(status == StatusCode::OK && body[0]["error"].is_string() && body[0]["patch"].is_null(), "{body}");
    assert_eq!(call_with(&app, Method::POST, discard, Some(picks), Some(&reader)).await.0, StatusCode::FORBIDDEN);

    let asking = |level: &str| Some(json!({ "ids": [Uuid::new_v4()], "level": level }));
    assert_eq!(call_with(&app, Method::POST, ask, asking("light"), Some(&owner)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&app, Method::POST, ask, asking("light")).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, Method::POST, ask, asking("strong")).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn resolve_prefixo_acima_de_mil_tarefas_com_visibilidade_e_escopo() {
    let store = av_core::Store::in_memory().unwrap();
    let antigo = uuid::Uuid::parse_str("deadbeef-aaaa-4000-8000-000000000001").unwrap();
    let recente = uuid::Uuid::parse_str("deadbeef-bbbb-4000-8000-000000000002").unwrap();
    let chat = uuid::Uuid::parse_str("deadbeef-aaaa-4000-8000-000000000003").unwrap();
    let save = |id, created_at, chat| {
        let task = serde_json::from_value(json!({
            "id": id, "agent": "codex", "prompt": "p", "cwd": "/p", "status": "completed",
            "created_at": created_at, "started_at": null, "finished_at": null,
            "exit_code": null, "session_id": null, "cost_usd": null, "summary": null,
            "retry_of": null, "chat": chat,
        })).unwrap();
        store.save_task(&task).unwrap();
    };
    let dia_antigo = "2026-11-24T10:00:00Z";
    let dia_recente = "2026-11-25T10:00:00Z";
    for id in 0..1000 {
        save(uuid::Uuid::from_u128(id), dia_recente, false);
    }
    save(recente, dia_recente, false);
    save(antigo, dia_antigo, false);
    save(chat, dia_antigo, true);
    let app = router(Manager::new(store).unwrap(), &Config::for_tests());
    let (_, reader) = call(&app, Method::POST, "/api/tokens", Some(json!({
        "name": "leitor", "scopes": ["tasks:read"],
    }))).await;
    let (_, stats) = call(&app, Method::POST, "/api/tokens", Some(json!({
        "name": "estatísticas", "scopes": ["stats:read"],
    }))).await;
    let reader = reader["token"].as_str().unwrap();

    const PREFIXO: &str = "/api/tasks/resolve/prefix?prefix=";
    let lookup = |prefix: &str| {
        let uri = format!("{PREFIXO}{prefix}");
        let app = &app;
        async move { call_with(app, Method::GET, &uri, None, Some(reader)).await }
    };
    assert_eq!(lookup("DEADBEEF-AAAA").await, (StatusCode::OK, json!(antigo)));
    assert_eq!(lookup("deadbeef").await, (StatusCode::CONFLICT, json!({
        "error": "prefixo `deadbeef` é ambíguo (2 tarefas)",
    })));
    assert_eq!(lookup("ffff").await, (StatusCode::NOT_FOUND, json!({
        "error": "nenhuma tarefa com id começando por `ffff`",
    })));
    assert_eq!(call_with(
        &app, Method::GET, &format!("{PREFIXO}deadbeef"), None, stats["token"].as_str(),
    ).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn limpeza_automatica_apaga_as_tarefas_antigas_ao_subir() {
    let store = av_core::Store::in_memory().unwrap();
    let old: av_core::Task = serde_json::from_value(json!({
        "id": Uuid::new_v4(), "agent": "codex", "prompt": "antiga", "cwd": "/tmp", "status": "completed",
        "created_at": "2020-01-01T00:00:00Z", "started_at": null, "finished_at": "2020-01-01T00:00:00Z",
        "exit_code": 0, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null
    }))
    .unwrap();
    store.save_task(&old).unwrap();
    let limits = av_core::Limits { prune_days: Some(30), ..av_core::Limits::default() };
    let manager = Manager::with_limits(store, Default::default(), limits).unwrap();
    spawn_auto_prune(manager.clone());
    for _ in 0..50 {
        if manager.get_task(old.id).is_err() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(manager.get_task(old.id).is_err(), "a tarefa antiga deveria ter sido apagada");
}

#[tokio::test]
async fn rotas_de_busca_uso_limpeza_e_exportacao() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config::for_tests();
    let app = router(manager, &config);
    assert_eq!(call(&app, Method::GET, "/api/search?q=login", None).await, (StatusCode::OK, json!([])));
    // Sem projetos cadastrados, a busca nas sessões locais nem lê o histórico.
    assert_eq!(call(&app, Method::GET, "/api/sessions/search?q=login&limit=5", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/sessions/search", None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::GET, "/api/stats/usage?days=7&tz_offset=-180", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/limits", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/stats/usage?source=all", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/stats/usage?source=x", None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::GET, "/api/sessions/stats", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/sessions/active?minutes=5", None).await, (StatusCode::OK, json!([])));
    let scan = run_job(&app, Method::POST, "/api/sessions/scan", None).await;
    assert_eq!((scan["kind"].as_str(), scan["status"].as_str()), (Some("sessions.scan"), Some("done")));
    assert_eq!(scan["result"], json!({ "files": 0, "updated": 0 }));
    assert_eq!(call(&app, Method::GET, "/api/sessions/codex/x/stats", None).await.0, StatusCode::NOT_FOUND);
    let empty = json!({ "tasks": [], "more_tasks": false, "turns": [] });
    assert_eq!(call(&app, Method::GET, "/api/stats/context?from=2027-01-01T00:00:00Z&to=2027-02-01T00:00:00Z&limit=5", None).await, (StatusCode::OK, empty.clone()));
    let one = format!("/api/stats/context?task={id}&project={id}", id = uuid::Uuid::nil());
    assert_eq!(call(&app, Method::GET, &one, None).await, (StatusCode::OK, empty.clone()));
    assert_eq!(call(&app, Method::GET, &format!("{one}&parts=last"), None).await, (StatusCode::OK, empty));
    assert_eq!(call(&app, Method::GET, &format!("{one}&parts=x"), None).await.0, StatusCode::BAD_REQUEST);
    // O recorte da barra de projetos, como na lista de tarefas.
    assert_eq!(call(&app, Method::GET, &format!("/api/stats/context?project=workspace:{}", uuid::Uuid::nil()), None).await.0, StatusCode::OK);
    assert_eq!(call(&app, Method::GET, "/api/stats/context?project=none", None).await.0, StatusCode::OK);
    assert_eq!(call(&app, Method::GET, "/api/stats/context?origin=agent,unknown", None).await.0, StatusCode::OK);
    assert_eq!(call(&app, Method::GET, "/api/stats/context?origin=x", None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::GET, "/api/stats/context?project=x", None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::GET, "/api/stats/context?from=2027-02-01T00:00:00Z&to=2027-01-01T00:00:00Z", None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::GET, "/api/stats/tools?days=7", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/stats/tools?days=7&source=all", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/stats/tools?source=x", None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::GET, "/api/stats/hours?days=7&source=all", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/stats/hours?source=x", None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::GET, "/api/stats/top-tasks?days=30&limit=3", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/stats/presets?days=30", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/tasks/export.csv?sep=;", None).await.0, StatusCode::OK);
    assert_eq!(call(&app, Method::GET, "/api/tasks/export.csv?sep=x", None).await.0, StatusCode::BAD_REQUEST);
    let (status, body) = call(&app, Method::GET, "/api/stats/estimate?agent=codex&model=gpt-5", None).await;
    assert_eq!((status, &body["basis"], &body["samples"]), (StatusCode::OK, &json!("agent"), &json!(0)));
    assert_eq!(call(&app, Method::GET, "/api/stats/estimate", None).await.0, StatusCode::BAD_REQUEST);
    let (status, report) = call(&app, Method::POST, "/api/tasks/prune", Some(json!({ "days": 30, "dry_run": true }))).await;
    assert_eq!((status, report["tasks"].clone()), (StatusCode::OK, json!(0)));
    let unknown = format!("/api/tasks/{}/export", Uuid::new_v4());
    assert_eq!(call(&app, Method::GET, &unknown, None).await.0, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, Method::POST, "/api/sessions/codex/nao-existe/continue", Some(json!({ "prompt": "oi" }))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, Method::POST, "/api/tasks/wait", Some(json!({ "ids": [] }))).await.0, StatusCode::BAD_REQUEST);
    let wait = json!({ "ids": [Uuid::new_v4()], "timeout_secs": 1 });
    assert_eq!(call(&app, Method::POST, "/api/tasks/wait", Some(wait)).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, Method::GET, "/api/tasks/activity", None).await, (StatusCode::OK, json!([])));
    assert_eq!(call(&app, Method::GET, "/api/prompts/favorites", None).await, (StatusCode::OK, json!([])));
    let saved = call(&app, Method::PUT, "/api/prompts/favorites", Some(json!([" revise o PR ", "Revise  o pr", "", "rode os testes"]))).await;
    assert_eq!(saved, (StatusCode::OK, json!(["revise o PR", "rode os testes"])));
    assert_eq!(call(&app, Method::GET, "/api/prompts/favorites", None).await.1, json!(["revise o PR", "rode os testes"]));
    let patch = format!("/api/tasks/{}/patch", Uuid::new_v4());
    assert_eq!(call(&app, Method::GET, &patch, None).await.0, StatusCode::NOT_FOUND);
    let start = format!("/api/tasks/{}/start-now", Uuid::new_v4());
    assert_eq!(call(&app, Method::POST, &start, None).await.0, StatusCode::NOT_FOUND);
    let index = format!("/api/projects/{}/file-index", Uuid::new_v4());
    assert_eq!(call(&app, Method::GET, &index, None).await.0, StatusCode::NOT_FOUND);
    let annotate = format!("/api/tasks/{}/annotate", Uuid::new_v4());
    assert_eq!(call(&app, Method::POST, &annotate, Some(json!({ "pinned": true }))).await.0, StatusCode::NOT_FOUND);
    let (status, report) = call(&app, Method::GET, "/api/worktrees", None).await;
    assert_eq!((status, report["open"].clone()), (StatusCode::OK, json!([])));
    let comment = format!("/api/tasks/{}/source/comment", Uuid::new_v4());
    assert_eq!(call(&app, Method::POST, &comment, Some(json!({ "body": "oi" }))).await.0, StatusCode::NOT_FOUND);
    let (status, bundle) = call(&app, Method::GET, "/api/config/export", None).await;
    assert_eq!((status, bundle["version"].clone()), (StatusCode::OK, json!(1)));
    let (status, report) = call(&app, Method::POST, "/api/config/import", Some(bundle)).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    let (status, _) = call(&app, Method::POST, "/api/config/import", Some(json!({ "version": 9 }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn projects_and_task_routes() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config::for_tests();
    let app = router(manager, &config);
    let dir = av_core::paths::canonicalize(std::env::temp_dir()).unwrap().display().to_string();

    let (status, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": dir }))).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(project["path"], dir);
    let (status, _) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": dir }))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, list) = call(&app, Method::GET, "/api/projects", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let uri = format!("/api/projects/{}", project["id"].as_str().unwrap());
    let (status, git) = call(&app, Method::GET, &format!("{uri}/git"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(git.is_null() || git["root"].is_string());
    // A pasta temporária não tem remote; sem board configurado, nenhuma fonte de itens.
    let (status, sources) = call(&app, Method::GET, &format!("{uri}/integrations"), None).await;
    assert_eq!((status, sources), (StatusCode::OK, json!([])));
    let (status, body) = call(&app, Method::GET, &format!("{uri}/work-items?provider=github&q=x"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("GitHub"), "{body}");
    let unknown = format!("/api/projects/{}/work-items?provider=github", Uuid::new_v4());
    assert_eq!(call(&app, Method::GET, &unknown, None).await.0, StatusCode::NOT_FOUND);

    // Os provedores já vêm ligados, e a configuração de cada um é a do plugin.
    let (status, providers) = call(&app, Method::GET, "/api/providers", None).await;
    assert_eq!(status, StatusCode::OK);
    let on: Vec<_> = providers.as_array().unwrap().iter().map(|p| (p["id"].as_str().unwrap(), p["enabled"].as_bool().unwrap())).collect();
    assert_eq!(on, [("github", true), ("azure_devops", true), ("webhook", true)]);
    let config = "/api/plugins/azure-devops/config";
    let board = json!({ "organization": "contoso", "project": "Projeto Exemplo", "team": "EQUIPE", "backlog": "requirements" });
    let (status, saved) = call(&app, Method::PUT, config, Some(board)).await;
    assert_eq!((status, &saved["values"]["team"]), (StatusCode::OK, &json!("EQUIPE")), "{saved}");
    // Com o board salvo, o Azure DevOps vale para qualquer projeto.
    let (_, sources) = call(&app, Method::GET, &format!("{uri}/integrations"), None).await;
    assert_eq!((&sources[0]["provider"], &sources[0]["label"], &sources[0]["sprint"]),
        (&json!("azure_devops"), &json!("contoso/Projeto Exemplo/EQUIPE"), &json!(true)), "{sources}");
    let bad = json!({ "backlog": "outro" });
    assert_eq!(call(&app, Method::PUT, config, Some(bad)).await.0, StatusCode::BAD_REQUEST);
    // O que o esquema não vê, o plugin recusa ao salvar, com o motivo; o que valia continua.
    for bad in [json!({ "organization": "contoso" }), json!({ "board": "https://dev.azure.com/contoso" }), json!({ "current_sprint": true })] {
        let (status, why) = call(&app, Method::PUT, config, Some(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad} {why}");
    }
    assert_eq!(call(&app, Method::GET, config, None).await.1["values"]["team"], "EQUIPE");
    // Desligado, a fonte some e o motivo é dito; não tem pasta para remover nem as extensões do sandbox.
    assert_eq!(call(&app, Method::POST, "/api/plugins/azure-devops/disable", None).await.0, StatusCode::OK);
    assert_eq!(call(&app, Method::GET, &format!("{uri}/integrations"), None).await.1, json!([]));
    let (status, off) = call(&app, Method::GET, &format!("{uri}/work-items?provider=azure_devops"), None).await;
    assert_eq!((status, &off["code"]), (StatusCode::CONFLICT, &json!("provider_off")));
    assert_eq!(call(&app, Method::PUT, "/api/plugins/github/extensions", Some(json!({ "interval_secs": 90 }))).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call(&app, Method::GET, &format!("{uri}/git"), None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NOT_FOUND);

    let (status, counts) = call(&app, Method::GET, "/api/tasks/counts", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(counts["completed"], 0);
    assert_eq!(counts["review"], 0);

    // Filtros do quadro: válidos respondem, inválidos dão 400 e projeto desconhecido 404.
    let filtered = "/api/tasks?limit=5&project=none&agent=codex&status=review&q=x&since=2026-01-01T00:00:00Z";
    let (status, list) = call(&app, Method::GET, filtered, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list, json!([]));
    assert_eq!(call(&app, Method::GET, "/api/tasks/counts?project=none&q=x", None).await.0, StatusCode::OK);
    for bad in ["agent=gpt", "status=parada", "since=ontem", "project=abc"] {
        let (status, body) = call(&app, Method::GET, &format!("/api/tasks?{bad}"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert!(body["error"].is_string());
    }
    let unknown = format!("/api/tasks/counts?project={}", Uuid::new_v4());
    assert_eq!(call(&app, Method::GET, &unknown, None).await.0, StatusCode::NOT_FOUND);
    let missing = format!("/api/tasks/{}", Uuid::new_v4());
    assert_eq!(call(&app, Method::DELETE, &missing, None).await.0, StatusCode::NOT_FOUND);
    let page = format!("/api/tasks?before={}", Uuid::new_v4());
    assert_eq!(call(&app, Method::GET, &page, None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn entregas_da_tarefa_listam_e_tentam_de_novo() {
    let store = av_core::Store::in_memory().unwrap();
    let task: av_core::Task = serde_json::from_value(json!({
        "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/tmp", "status": "blocked",
        "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
        "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
    }))
    .unwrap();
    store.save_task(&task).unwrap();
    let app = router(Manager::new(store).unwrap(), &Config::for_tests());
    let uri = format!("/api/tasks/{}/deliveries", task.id);
    assert_eq!(call(&app, Method::GET, &uri, None).await, (StatusCode::OK, json!([])));
    // Nada em aberto: tentar de novo só acerta o estado.
    assert_eq!(call(&app, Method::POST, &format!("{uri}/retry"), None).await, (StatusCode::OK, json!([])));
    let (_, after) = call(&app, Method::GET, &format!("/api/tasks/{}", task.id), None).await;
    assert_eq!(after["status"], "completed");
    let missing = format!("/api/tasks/{}/deliveries/retry", Uuid::new_v4());
    assert_eq!(call(&app, Method::POST, &missing, None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn filtro_roots_conta_so_as_tarefas_principais() {
    let store = av_core::Store::in_memory().unwrap();
    let task = |parent: Option<Uuid>| {
        let id = Uuid::new_v4();
        serde_json::from_value::<av_core::Task>(json!({
            "id": id, "agent": "claude_code", "prompt": "p", "cwd": "/proj", "status": "completed",
            "created_at": chrono::Utc::now().to_rfc3339(), "started_at": null, "finished_at": null, "exit_code": 0,
            "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
            "parent_id": parent, "root_id": parent.unwrap_or(id)
        }))
        .unwrap()
    };
    let root = task(None);
    store.save_task(&root).unwrap();
    store.save_task(&task(Some(root.id))).unwrap();
    store.save_task(&task(Some(root.id))).unwrap();
    let config = Config::for_tests();
    let app = router(Manager::new(store).unwrap(), &config);
    let completed = |uri: &'static str| {
        let app = app.clone();
        async move { call(&app, Method::GET, uri, None).await.1["completed"].clone() }
    };
    assert_eq!(completed("/api/tasks/counts").await, 3);
    assert_eq!(completed("/api/tasks/counts?roots=true").await, 1);
    assert_eq!(completed("/api/tasks/counts?roots=false").await, 2);
    let (_, list) = call(&app, Method::GET, "/api/tasks?roots=true", None).await;
    assert_eq!(list.as_array().unwrap().iter().map(|t| t["id"].clone()).collect::<Vec<_>>(), [json!(root.id)]);
    assert_eq!(call(&app, Method::GET, "/api/tasks/counts?roots=talvez", None).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn chats_ficam_fora_da_lista_e_o_shell_so_abre_em_pastas_conhecidas() {
    let project = std::env::temp_dir().join(format!("av-painel-{}", Uuid::new_v4()));
    std::fs::create_dir_all(project.join("sub")).unwrap();
    let project = av_core::paths::canonicalize(project).unwrap();
    let store = av_core::Store::in_memory().unwrap();
    let mut chat = serde_json::from_value::<av_core::Task>(json!({
        "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "oi", "cwd": project, "status": "completed",
        "created_at": chrono::Utc::now().to_rfc3339(), "started_at": null, "finished_at": null, "exit_code": 0,
        "session_id": null, "cost_usd": null, "summary": null, "retry_of": null, "chat": true
    }))
    .unwrap();
    store.save_task(&chat).unwrap();
    let manager = Manager::new(store).unwrap();
    manager.add_project(project.to_str().unwrap(), None).unwrap();
    let config = Config::for_tests();
    let app = router(manager, &config);
    let ids = |body: &serde_json::Value| body.as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let (_, list) = call(&app, Method::GET, "/api/tasks", None).await;
    assert!(ids(&list).is_empty());
    let (_, counts) = call(&app, Method::GET, "/api/tasks/counts", None).await;
    assert_eq!(counts["completed"], 0);
    let (_, chats) = call(&app, Method::GET, "/api/tasks?chat=true", None).await;
    assert_eq!(ids(&chats), vec![chat.id.to_string()]);
    assert_eq!(call(&app, Method::GET, "/api/tasks?chat=talvez", None).await.0, StatusCode::BAD_REQUEST);

    let (status, promoted) = call(&app, Method::POST, &format!("/api/tasks/{}/promote", chat.id), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(promoted.get("chat").is_none());
    let (_, list) = call(&app, Method::GET, "/api/tasks", None).await;
    chat.spec.chat = false;
    assert_eq!(ids(&list), vec![chat.id.to_string()]);

    let shell = |cwd: &std::path::Path| Some(json!({ "agent": null, "cwd": cwd, "session_id": null, "cols": 80, "rows": 24 }));
    let (status, _) = call(&app, Method::POST, "/api/terminals", shell(&std::env::temp_dir())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, info) = call(&app, Method::POST, "/api/terminals", shell(&project.join("sub"))).await;
    assert_eq!(status, StatusCode::CREATED, "{info}");
    assert!(info["agent"].is_null());
    let id = info["id"].as_str().unwrap();
    assert_eq!(call(&app, Method::POST, &format!("/api/terminals/{id}/close"), None).await.0, StatusCode::NO_CONTENT);
    std::fs::remove_dir_all(project).ok();
}

#[tokio::test]
async fn etiquetas_contam_e_filtram_a_lista() {
    let store = av_core::Store::in_memory().unwrap();
    for (i, labels) in [json!(["bug", "sprint-12"]), json!(["bug"]), json!([])].into_iter().enumerate() {
        let task: av_core::Task = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/proj",
            "status": "completed", "created_at": format!("2026-11-24T10:0{i}:00Z"),
            "started_at": null, "finished_at": null, "exit_code": 0, "session_id": null,
            "cost_usd": null, "summary": null, "retry_of": null, "labels": labels,
        }))
        .unwrap();
        store.save_task(&task).unwrap();
    }
    let manager = Manager::new(store).unwrap();
    let config = Config::for_tests();
    let app = router(manager, &config);
    let (status, labels) = call(&app, Method::GET, "/api/labels", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(labels, json!([{ "label": "bug", "count": 2 }, { "label": "sprint-12", "count": 1 }]));
    let (_, list) = call(&app, Method::GET, "/api/tasks?label=Sprint-12", None).await;
    assert_eq!(list.as_array().map(Vec::len), Some(1));
    let (_, counts) = call(&app, Method::GET, "/api/tasks/counts?label=bug", None).await;
    assert_eq!(counts["completed"], json!(2));
    let (status, _) = call(&app, Method::GET, "/api/tasks?label=a/b", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rotas_das_regras_de_etiqueta() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config::for_tests();
    let app = router(manager, &config);
    assert_eq!(call(&app, Method::GET, "/api/label-rules", None).await, (StatusCode::OK, json!([])));
    let rules = json!([{ "label": "Testes", "prompt_contains": " teste ", "agent": "codex" }]);
    let saved = call(&app, Method::PUT, "/api/label-rules", Some(rules)).await;
    let expected = json!([{ "label": "testes", "prompt_contains": "teste", "agent": "codex" }]);
    assert_eq!(saved, (StatusCode::OK, expected.clone()));
    assert_eq!(call(&app, Method::GET, "/api/label-rules", None).await, (StatusCode::OK, expected));
    // Regra sem condição é recusada com a mensagem do daemon.
    let (status, body) = call(&app, Method::PUT, "/api/label-rules", Some(json!([{ "label": "x" }]))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

fn manager_with_fake_claude(dir: &std::path::Path) -> Manager {
    let bin = av_fake_cli::sh(
        &dir.join("claude"),
        "read prompt\necho '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}'",
    );
    Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap()
}

/// Repetir a mensagem do assistente não a torna do usuário, e o cliente não escolhe o autor (ADR 0114).
#[tokio::test(flavor = "multi_thread")]
async fn a_mensagem_repetida_continua_de_quem_a_escreveu() {
    let dir = tempfile::tempdir().unwrap();
    let bin = av_fake_cli::sh(&dir.path().join("claude"), "read prompt\necho '{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s1\"}'\necho '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}'");
    // A conversa já traz uma mensagem do assistente.
    let store = av_core::Store::in_memory().unwrap();
    let id = Uuid::new_v4();
    store.save_task(&serde_json::from_value(json!({
        "id": id, "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "full", "status": "completed", "created_at": "2026-12-31T10:00:00Z",
        "started_at": null, "finished_at": null, "exit_code": null, "session_id": "s1", "cost_usd": null, "summary": null, "retry_of": null,
    })).unwrap()).unwrap();
    let author = json!({ "kind": "assistant", "task": Uuid::new_v4(), "name": "Assistente", "approved": true });
    let parts = json!([{ "type": "reference", "kind": "git", "label": "", "text": "Git (estado local)" }]);
    let event = json!({ "task_id": id, "seq": 1, "ts": "2026-12-31T10:00:00Z", "type": "user_message", "text": "mescle", "parts": parts, "author": author });
    store.append_event(&serde_json::from_value(event).unwrap()).unwrap();
    let others = [
        json!({ "text": "investigue", "origin": "plugin", "plugin": "sentry" }), json!({ "text": "com partes", "parts": parts, "origin": "user" }),
        json!({ "text": "sem partes", "origin": "user" }),
    ];
    for (seq, said) in (2..).zip(others) {
        let mut event = json!({ "task_id": id, "seq": seq, "ts": "2026-12-31T10:00:00Z", "type": "user_message" });
        event.as_object_mut().unwrap().extend(said.as_object().unwrap().clone());
        store.append_event(&serde_json::from_value(event).unwrap()).unwrap();
    }
    let manager = Manager::with_binaries(store, [(AgentKind::ClaudeCode, bin)].into()).unwrap();
    let app = router(manager.clone(), &Config::for_tests());
    let idle = async || {
        for _ in 0..500 {
            if manager.get_task(id).unwrap().status.is_idle() { return }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("o turno não acabou");
    };

    let uri = format!("/api/tasks/{id}/messages");
    let last = || serde_json::to_value(manager.events(id, None).unwrap().into_iter().rfind(|e| matches!(e.kind, av_core::EventKind::UserMessage { .. })).unwrap()).unwrap();
    for (body, expected) in [
        (json!({ "text": "mescle", "resend": 1 }), author.clone()),
        (json!({ "text": "", "resend": 1 }), author.clone()),
        // O texto do corpo não vale: a mensagem é a do log.
        (json!({ "text": "outra coisa", "resend": 1 }), author.clone()),
        (json!({ "text": "mescle", "author": author }), json!(null)),
    ] {
        let (status, answer) = call(&app, Method::POST, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
        idle().await;
        assert_eq!((&last()["author"], &last()["text"]), (&expected, &json!("mescle")));
        // O que ia junto volta com ela, e quem pediu sai do pedido ou do log, nunca do corpo.
        assert_eq!(last()["parts"], if expected.is_null() { json!(null) } else { parts.clone() });
        assert_eq!(last()["origin"], if expected.is_null() { "user" } else { "agent" });
        // Só o que o usuário escreveu conta como pedido dele, que é o que libera cadastrar um serviço.
        assert_eq!(manager.get_task(id).unwrap().asked_by_user, expected.is_null());
    }
    let (status, answer) = call(&app, Method::POST, &uri, Some(json!({ "text": "x", "resend": 999 }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");

    // O usuário repete a mensagem de um plugin como ela foi, e isso não a torna um pedido dele.
    assert_eq!(call(&app, Method::POST, &uri, Some(json!({ "text": "", "resend": 2 }))).await.0, StatusCode::ACCEPTED);
    idle().await;
    assert_eq!((&last()["text"], &last()["origin"], &last()["plugin"]), (&json!("investigue"), &json!("plugin"), &json!("sentry")));
    assert!(!manager.get_task(id).unwrap().asked_by_user);

    // Um token com escopo repete em nome dele, e só o que ele mesmo poderia mandar.
    let (_, token) = scoped_token(&app, &["tasks:write"]).await;
    let repeat = async |seq: u64| call_with(&app, Method::POST, &uri, Some(json!({ "text": "", "resend": seq })), Some(&token)).await;
    assert_eq!(repeat(3).await.0, StatusCode::FORBIDDEN);
    let (status, answer) = repeat(4).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    idle().await;
    assert_eq!(last()["text"], "sem partes");
    assert_ne!(last()["origin"], "user", "a origem é a de quem repete");
}

/// As partes que o usuário manda chegam ao agent, e a referência longa vai cortada quando a conversa está cheia e a opção, ligada.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn partes_na_mensagem_e_a_referencia_encurtada() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("recebido");
    let bin = av_fake_cli::sh(&dir.path().join("claude"), &format!(
        "cat > '{}'\necho '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s1\"}}'\necho '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'", log.display()));
    let store = av_core::Store::in_memory().unwrap();
    let id = Uuid::new_v4();
    store.save_task(&serde_json::from_value(json!({
        "id": id, "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "full", "status": "completed", "created_at": "2026-12-31T10:00:00Z",
        "started_at": null, "finished_at": null, "exit_code": null, "session_id": "s1", "cost_usd": null, "summary": null, "retry_of": null, "origin": "agent",
        "context": { "used": 90, "window": 100 },
    })).unwrap()).unwrap();
    let manager = Manager::with_binaries(store, [(AgentKind::ClaudeCode, bin)].into()).unwrap();
    let app = router(manager.clone(), &Config::for_tests());
    let uri = format!("/api/tasks/{id}/messages");
    let reference = json!([{ "type": "reference", "kind": "git", "label": "", "text": "é".repeat(2000), "shortened": 7 }]);
    let send = async || {
        let (status, answer) = call(&app, Method::POST, &uri, Some(json!({ "text": "veja", "parts": reference }))).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
        for _ in 0..500 {
            if manager.get_task(id).unwrap().status.is_idle() { break }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let said = manager.events(id, None).unwrap().into_iter().rfind(|e| matches!(e.kind, av_core::EventKind::UserMessage { .. })).unwrap();
        let sent = std::fs::read_to_string(&log).unwrap();
        (serde_json::to_value(said).unwrap()["parts"][0].clone(), sent)
    };
    // Desligada, vai inteira, e a marca do cliente não vale.
    let (said, sent) = send().await;
    assert!(said["shortened"].is_null() && sent.contains(&"é".repeat(2000)), "{said}");
    for bad in [49, 96] {
        assert_eq!(call(&app, Method::PUT, "/api/agent-helpers", Some(json!({ "shorten_references_at": bad }))).await.0, StatusCode::BAD_REQUEST);
    }
    let (status, helpers) = call(&app, Method::PUT, "/api/agent-helpers", Some(json!({ "shorten_references": true }))).await;
    assert_eq!((status, &helpers["shorten_references_at"]), (StatusCode::OK, &json!(80)));
    let (said, sent) = send().await;
    assert_eq!((&said["shortened"], said["text"].as_str().unwrap().chars().count()), (&json!(2000), 2000), "o log guarda o texto inteiro");
    assert!(sent.contains("encurtado: o texto inteiro tem 2000 caracteres") && !sent.contains(&"é".repeat(1501)), "{sent}");
    // Abaixo do limite, inteira de novo.
    call(&app, Method::PUT, "/api/agent-helpers", Some(json!({ "shorten_references_at": 95 }))).await;
    assert!(send().await.0["shortened"].is_null());

    // Quem pediu recorta a lista e a busca.
    let count = async |uri: &str| { let (status, body) = call(&app, Method::GET, uri, None).await; (status.as_u16(), body.as_array().map(Vec::len)) };
    assert_eq!(count("/api/tasks?chat=all&origin=agent,unknown").await, (200, Some(1)));
    assert_eq!(count("/api/tasks?chat=all&origin=user").await, (200, Some(0)));
    assert_eq!(count("/api/tasks?origin=marciano").await.0, 400);
    let (_, found) = call(&app, Method::GET, "/api/search?q=veja&origin=user", None).await;
    assert_eq!(found[0]["hits"][0]["origin"], "user", "{found}");
    assert_eq!(count("/api/search?q=veja&origin=agent").await, (200, Some(0)));
    assert_eq!(count("/api/stats/usage/history?origin=marciano").await.0, 400);
    assert_eq!(call(&app, Method::GET, "/api/stats/usage?origin=user", None).await.0, StatusCode::OK);

    // A parte que só o agent-vision escreve é recusada em toda rota que aceita partes.
    let notice = json!([{ "type": "notice", "kind": "notice", "subject": "x" }]);
    for uri in [uri.clone(), format!("/api/tasks/{id}/fork"), format!("/api/tasks/{id}/questions/1/answer"), format!("/api/bots/{id}/run"), "/api/sessions/codex/s/continue".into()] {
        let (status, answer) = call(&app, Method::POST, &uri, Some(json!({ "text": "x", "prompt": "x", "parts": notice }))).await;
        // O fork recusa campos que não conhece.
        if uri.ends_with("/fork") { assert!(status.is_client_error(), "{uri}"); continue }
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {answer}");
    }
    assert_eq!(call(&app, Method::POST, &format!("/api/tasks/{id}/fork"), Some(json!({ "text": "x", "parts": notice }))).await.0, StatusCode::FORBIDDEN);
}

/// O comando executado pela conversa chega ao agent com a próxima mensagem do usuário (ADR 0068, issue #263).
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn comando_da_conversa_vai_com_a_proxima_mensagem() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("p");
    std::fs::create_dir(&project).unwrap();
    let (received, hold) = (dir.path().join("recebido.txt"), dir.path().join("segura"));
    let bin = av_fake_cli::sh(&dir.path().join("claude"), &format!(
        "cat >> '{0}'; echo '=== fim' >> '{0}'\necho '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s1\"}}'\n\
         while [ -f '{1}' ]; do sleep 0.05; done\n\
         echo '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\",\"session_id\":\"s1\"}}'",
        received.display(), hold.display()
    ));
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap();
    manager.add_project(&project.display().to_string(), None).unwrap();
    let app = router(manager.clone(), &Config::for_tests());
    let spec = json!({ "agent": "claude_code", "prompt": "oi", "cwd": project, "autonomy": "full" });
    let task = manager.submit(serde_json::from_value(spec).unwrap()).unwrap();
    let idle = async || {
        for _ in 0..500 {
            if manager.get_task(task.id).unwrap().status.is_idle() { return }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("o turno não acabou");
    };
    // O que a CLI recebeu no último turno.
    let last = || std::fs::read_to_string(&received).unwrap().trim_end().trim_end_matches("=== fim").rsplit("=== fim").next().unwrap().to_owned();
    idle().await;

    let run = |command: &str, task: Uuid| json!({
        "cwd": project, "command": command, "cols": 80, "rows": 24, "report": { "task_id": task, "max_chars": 1_000 }
    });
    assert_eq!(call(&app, Method::POST, "/api/terminals/run", Some(run("true", Uuid::new_v4()))).await.0, StatusCode::NOT_FOUND);
    let command = "echo saida-do-comando; seq 1 2000; (exit 3)";
    let (status, info) = call(&app, Method::POST, "/api/terminals/run", Some(run(command, task.id))).await;
    assert_eq!(status, StatusCode::CREATED, "{info}");
    let commands = format!("/api/tasks/{}/commands", task.id);
    let mut list = json!([]);
    for _ in 0..1000 {
        list = call(&app, Method::GET, &commands, None).await.1;
        if list[0]["state"] != "running" { break }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!((&list[0]["state"], &list[0]["exit_code"], &list[0]["truncated"]), (&json!("done"), &json!(3), &json!(true)), "{list}");

    // Um comando da CLI vai sozinho, e o resultado continua esperando.
    let messages = format!("/api/tasks/{}/messages", task.id);
    assert_eq!(call(&app, Method::POST, &messages, Some(json!({ "text": "/compact" }))).await.0, StatusCode::ACCEPTED);
    idle().await;
    assert!(!last().contains("saida-do-comando"), "{}", last());

    let (status, body) = call(&app, Method::POST, &messages, Some(json!({ "text": "e agora?" }))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    idle().await;
    let got = last();
    assert!(got.trim_start().starts_with("e agora?"), "{got}");
    for part in ["<command-results>", command, "\"status\": \"failed\"", "\"exit_code\": 3", "saida-do-comando", "cortada", "2000\"", "\"truncated\": true"] {
        assert!(got.contains(part), "faltou {part}: {got}");
    }
    assert!(got.contains(&format!("\"cwd\": \"{}\"", project.display())) && !got.contains("\\n1000\\n") && got.len() < 3_000, "{got}");
    // O log guarda o resultado à parte do que o usuário escreveu.
    let events = call(&app, Method::GET, &format!("/api/tasks/{}/events", task.id), None).await.1.to_string();
    assert!(events.contains("\"text\":\"e agora?\",\"parts\":[{\"type\":\"commands\"") && !events.contains("<command-results>"), "{events}");

    // Uma vez só, e nunca o que o usuário tirou ou segurou.
    let list = call(&app, Method::GET, &commands, None).await.1;
    assert_eq!((list.as_array().unwrap().len(), &list[0]["sent"]), (1, &json!(true)), "o que foi continua à vista: {list}");
    let sent = format!("{commands}/{}", list[0]["id"].as_str().unwrap());
    assert_eq!(call(&app, Method::PUT, &sent, Some(json!({ "send": false }))).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, Method::POST, &format!("{sent}/stop"), None).await.0, StatusCode::CONFLICT);
    assert_eq!(call(&app, Method::DELETE, &sent, None).await.0, StatusCode::NO_CONTENT);
    call(&app, Method::POST, "/api/terminals/run", Some(run("echo segurado", task.id))).await;
    let list = call(&app, Method::GET, &commands, None).await.1;
    let held = format!("{commands}/{}", list[0]["id"].as_str().unwrap());
    assert_eq!(call(&app, Method::PUT, &held, Some(json!({ "send": false }))).await.0, StatusCode::NO_CONTENT);
    call(&app, Method::POST, "/api/terminals/run", Some(run("echo tirado", task.id))).await;
    let list = call(&app, Method::GET, &commands, None).await.1;
    let item = format!("{commands}/{}", list[1]["id"].as_str().unwrap());
    assert_eq!(call(&app, Method::DELETE, &item, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call(&app, Method::DELETE, &item, None).await.0, StatusCode::NOT_FOUND);
    call(&app, Method::POST, &messages, Some(json!({ "text": "de novo" }))).await;
    idle().await;
    assert_eq!(last().trim(), "de novo");
    assert_eq!(call(&app, Method::DELETE, &held, None).await.0, StatusCode::NO_CONTENT);

    // Tirada da fila, a mensagem devolve o resultado que levava.
    std::fs::write(&hold, "").unwrap();
    call(&app, Method::POST, &messages, Some(json!({ "text": "ocupada" }))).await;
    call(&app, Method::POST, "/api/terminals/run", Some(run("echo na-fila", task.id))).await;
    let (_, queued) = call(&app, Method::POST, &messages, Some(json!({ "text": "veja", "queue": true }))).await;
    let item = &queued["queue"][0];
    assert_eq!((&item["text"], &item["parts"][0]["results"][0]["command"]), (&json!("veja"), &json!("echo na-fila")), "{queued}");
    let (status, _) = call(&app, Method::DELETE, &format!("/api/tasks/{}/queue/{}", task.id, item["id"].as_str().unwrap()), None).await;
    assert_eq!(status, StatusCode::OK);
    let list = call(&app, Method::GET, &commands, None).await.1;
    assert_eq!((&list[0]["command"], &list[0]["told"]), (&json!("echo na-fila"), &json!(false)), "{list}");
    std::fs::remove_file(&hold).unwrap();
    idle().await;
}

/// Com o envio automático, o resultado abre um turno ou entra na fila sem mensagem do usuário, uma vez só (issue #292).
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn comando_da_conversa_vai_sozinho_quando_acaba() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("p");
    std::fs::create_dir(&project).unwrap();
    let (received, hold) = (dir.path().join("recebido.txt"), dir.path().join("segura"));
    let bin = av_fake_cli::sh(&dir.path().join("claude"), &format!(
        "cat >> '{0}'; echo '=== fim' >> '{0}'\necho '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s1\"}}'\n\
         while [ -f '{1}' ]; do sleep 0.05; done\n\
         echo '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\",\"session_id\":\"s1\"}}'",
        received.display(), hold.display()
    ));
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap();
    manager.add_project(&project.display().to_string(), None).unwrap();
    let config = Config::for_tests();
    let (app, .., state) = crate::router_parts(manager.clone(), &config, crate::services_for(&manager, &config), Default::default());
    let sender = crate::terminal::auto_send::spawn(manager.clone(), state.terminals.reports.clone());
    let spec = json!({ "agent": "claude_code", "prompt": "oi", "cwd": project, "autonomy": "full" });
    let task = manager.submit(serde_json::from_value(spec).unwrap()).unwrap();
    let until = async |what: &str, ok: &dyn Fn(&av_core::Task) -> bool| {
        for _ in 0..1000 {
            if ok(&manager.get_task(task.id).unwrap()) { return }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("não chegou a tempo: {what}");
    };
    let run = async |command: &str| {
        let body = json!({ "cwd": project, "command": command, "cols": 80, "rows": 24, "report": { "task_id": task.id, "auto": true } });
        let (status, info) = call(&app, Method::POST, "/api/terminals/run", Some(body)).await;
        assert!(status.is_success(), "{info}");
    };
    let commands = format!("/api/tasks/{}/commands", task.id);
    let turns = || std::fs::read_to_string(&received).unwrap().matches("=== fim").count();
    until("o primeiro turno", &|t| t.status.is_idle()).await;

    // Parado: abre um turno, com os dois que acabaram perto um do outro.
    run("echo primeiro; (exit 3)").await;
    run("echo segundo").await;
    until("o turno do resultado", &|t| t.turns == 2 && t.status.is_idle()).await;
    let got = std::fs::read_to_string(&received).unwrap();
    let last = got.trim_end().trim_end_matches("=== fim").rsplit("=== fim").next().unwrap();
    assert!(last.trim_start().starts_with("<command-results>") && last.contains("\"exit_code\": 3") && last.contains("segundo"), "{last}");
    let list = call(&app, Method::GET, &commands, None).await.1;
    assert!(list.as_array().unwrap().iter().all(|item| item["sent"] == true && item["sends_in_ms"].is_null()), "{list}");

    // Trabalhando: espera na fila, sem interromper, e sai no fim do turno.
    std::fs::write(&hold, "").unwrap();
    manager.send_message(task.id, "ocupada".into()).unwrap();
    run("echo na-fila").await;
    until("a fila", &|t| t.queue.first().is_some_and(|q| q.text.is_empty() && q.composed().contains("na-fila"))).await;
    assert_eq!(manager.get_task(task.id).unwrap().turns, 3);
    std::fs::remove_file(&hold).unwrap();
    until("o turno da fila", &|t| t.turns == 4 && t.status.is_idle() && t.queue.is_empty()).await;
    assert_eq!(turns(), 4, "cada resultado foi uma vez");

    // Cancelada, a conversa não volta sozinha: o resultado fica para a próxima mensagem.
    std::fs::write(&hold, "").unwrap();
    manager.send_message(task.id, "cancele".into()).unwrap();
    until("o turno", &|t| t.status == av_core::TaskStatus::Running).await;
    manager.cancel(task.id).unwrap();
    until("o cancelamento", &|t| t.status == av_core::TaskStatus::Cancelled).await;
    run("echo depois").await;
    let mut list = json!([]);
    for _ in 0..500 {
        list = call(&app, Method::GET, &commands, None).await.1;
        list = list.as_array().unwrap().iter().filter(|item| item["sent"] == false).cloned().collect();
        if list[0]["auto"] == false { break }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!((&list[0]["auto"], &list[0]["state"], manager.get_task(task.id).unwrap().turns), (&json!(false), &json!("done"), 5), "{list}");
    // Com uma pergunta aberta, o resultado vai com a resposta.
    let mut asking = manager.get_task(task.id).unwrap();
    asking.status = av_core::TaskStatus::Completed;
    assert!(crate::terminal::auto_send::receives(&asking));
    asking.asking = true;
    assert!(!crate::terminal::auto_send::receives(&asking));
    sender.abort();
}

/// Manda bytes crus (o corpo de um anexo) com o `Content-Type` dado.
async fn call_bytes(app: &Router, uri: &str, mime: &str, body: &'static [u8], token: &str) -> (StatusCode, Vec<u8>, Option<String>) {
    use tower::ServiceExt;
    let req = axum::http::Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::HOST, "127.0.0.1:7317")
        .header(header::CONTENT_TYPE, mime)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(axum::body::Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let kind = resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(String::from);
    (status, axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap().to_vec(), kind)
}

#[tokio::test]
async fn so_o_token_mestre_responde_um_pedido_de_permissao() {
    let dir = tempfile::tempdir().unwrap();
    let manager = manager_with_fake_claude(dir.path());
    let app = router(manager.clone(), &Config::for_tests());
    let spec: av_core::TaskSpec =
        serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "full" })).unwrap();
    let task = manager.submit(spec).unwrap();
    let uri = format!("/api/tasks/{}/permissions/pedido-1", task.id);
    let allow = json!({ "decision": "allow" });

    // O mestre alcança a rota: sem pedido aberto, `409` com o código próprio.
    let (status, body) = call(&app, Method::POST, &uri, Some(allow.clone())).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("permission_not_open")), "{body}");
    let (status, body) = call(&app, Method::POST, &format!("/api/tasks/{}/permissions/x", Uuid::new_v4()), Some(allow.clone())).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::NOT_FOUND, Some("task_not_found")), "{body}");
    // Corpo fora do formato e combinações sem sentido: `400`.
    for bad in [json!({ "decision": "talvez" }), json!({ "decision": "deny", "suggestion": 0 }), json!({ "decision": "allow", "message": "x" })] {
        let (status, body) = call(&app, Method::POST, &uri, Some(bad.clone())).await;
        assert!(status.is_client_error() && status != StatusCode::CONFLICT, "{bad}: {status} {body}");
    }

    // Um token com todos os escopos não aprova: a recusa de sempre.
    let all: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
    let (_, token) = scoped_token(&app, &all).await;
    let (status, body) = call_with(&app, Method::POST, &uri, Some(allow), Some(&token)).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{body}");
    assert!(scopes::required(&Method::POST, "/api/tasks/{id}/permissions/{request_id}").is_none());
}

#[tokio::test]
async fn aquecer_e_de_tasks_write_e_o_prazo_do_cache_so_do_mestre() {
    let dir = tempfile::tempdir().unwrap();
    let manager = manager_with_fake_claude(dir.path());
    let app = router(manager.clone(), &Config::for_tests());
    let spec: av_core::TaskSpec =
        serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "full" })).unwrap();
    let task = manager.submit(spec).unwrap();
    let warm = format!("/api/tasks/{}/warm", task.id);

    // Sem a sessão viva (o construtor dos testes a desliga), aquecer não faz nada e diz por quê.
    let (status, body) = call(&app, Method::POST, &warm, None).await;
    assert_eq!((status, body["outcome"].as_str()), (StatusCode::OK, Some("unsupported")), "{body}");
    let (status, _) = call(&app, Method::POST, &format!("/api/tasks/{}/warm", Uuid::new_v4()), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Como mandar mensagem: `tasks:write` alcança, outro escopo não.
    let (_, writer) = scoped_token(&app, &["tasks:write"]).await;
    let (status, _) = call_with(&app, Method::POST, &warm, None, Some(&writer)).await;
    assert_eq!(status, StatusCode::OK);
    let (_, reader) = scoped_token(&app, &["tasks:read"]).await;
    let (status, _) = call_with(&app, Method::POST, &warm, None, Some(&reader)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // O prazo do cache é configuração da conta: só o mestre, e só de conta que o daemon conhece.
    let ttl = "/api/accounts/claude/nao-existe/cache-ttl";
    let (status, body) = call(&app, Method::PUT, ttl, Some(json!({ "ttl": "1h" }))).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid")), "{body}");
    let (status, _) = call(&app, Method::PUT, ttl, Some(json!({ "ttl": "2h" }))).await;
    assert!(status.is_client_error());
    let all: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
    let (_, token) = scoped_token(&app, &all).await;
    let (status, _) = call_with(&app, Method::PUT, ttl, Some(json!({ "ttl": null })), Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn anexos_e_fila_da_conversa_pela_api() {
    let dir = tempfile::tempdir().unwrap();
    let manager = manager_with_fake_claude(dir.path());
    manager.set_attachments_dir(dir.path().join("anexos"));
    let app = router(manager.clone(), &Config::for_tests());
    let spec: av_core::TaskSpec = serde_json::from_value(json!({
        "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "full"
    }))
    .unwrap();
    let task = manager.submit(spec).unwrap();
    let uri = format!("/api/tasks/{}/attachments", task.id);

    // Qualquer arquivo não vazio. O nome vem do daemon e o arquivo volta pelo GET.
    let (status, _, _) = call_bytes(&app, &uri, "application/zip", b"", TEST_TOKEN).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Binário, e o que tem nome de imagem sem ser uma, só se baixa: nunca sai com o tipo do nome.
    let html = b"<!DOCTYPE html><script>alert(1)</script>";
    for (file, mime, bytes) in [
        ("dados.zip", "application/zip", &b"PK\x03\x04\x00"[..]),
        ("latin1.csv", "text/csv", b"a\xe7\xe3o;1"),
        ("tela.png", "image/png", html),
        ("pagina.svg", "image/svg+xml", html),
        ("falso.pdf", "application/pdf", html),
    ] {
        use tower::ServiceExt;
        let (status, body, _) = call_bytes(&app, &format!("{uri}?name={file}"), mime, bytes, TEST_TOKEN).await;
        assert_eq!(status, StatusCode::CREATED, "{file}");
        let saved: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(saved["mime"], "application/octet-stream", "{file}");
        let req = axum::http::Request::builder()
            .uri(format!("{uri}/{}", saved["name"].as_str().unwrap()))
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()[header::CONTENT_TYPE], "application/octet-stream");
        assert_eq!(resp.headers()[header::CONTENT_DISPOSITION], format!("attachment; filename=\"{file}\""));
        assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(resp.headers()[header::CONTENT_SECURITY_POLICY], crate::routes::FILE_CSP);
        assert_eq!(axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(), bytes);
    }
    let (status, body, _) = call_bytes(&app, &format!("{uri}?name=build.log"), "", b"falhou", TEST_TOKEN).await;
    assert_eq!(status, StatusCode::CREATED);
    let log: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(log["name"].as_str().unwrap().ends_with("-build.log"), "{log}");
    let (status, body, _) = call_bytes(&app, &uri, "image/png", b"\x89PNG\r\n\x1a\n", TEST_TOKEN).await;
    assert_eq!(status, StatusCode::CREATED);
    let attachment: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let name = attachment["name"].as_str().unwrap().to_owned();
    let (status, bytes, kind) = {
        use tower::ServiceExt;
        let req = axum::http::Request::builder()
            .uri(format!("{uri}/{name}"))
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let kind = resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(String::from);
        (resp.status(), axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap(), kind)
    };
    assert_eq!((status, &bytes[..], kind.as_deref()), (StatusCode::OK, &b"\x89PNG\r\n\x1a\n"[..], Some("image/png")));
    // SVG (com script) entra como imagem e volta com `nosniff` e a política que isola quem abrir a URL direto.
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
    let (status, body, _) = call_bytes(&app, &format!("{uri}?name=diagrama.svg"), "image/svg+xml", svg, TEST_TOKEN).await;
    assert_eq!(status, StatusCode::CREATED);
    let attachment: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(attachment["mime"], "image/svg+xml");
    {
        use tower::ServiceExt;
        let req = axum::http::Request::builder()
            .uri(format!("{uri}/{}", attachment["name"].as_str().unwrap()))
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/svg+xml");
        assert!(!resp.headers().contains_key(header::CONTENT_DISPOSITION));
        assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(resp.headers()[header::CONTENT_SECURITY_POLICY], crate::routes::FILE_CSP);
        assert!(crate::routes::FILE_CSP.starts_with("sandbox;") && crate::routes::FILE_CSP.contains("default-src 'none'"));
        // A imagem da pasta da tarefa que o agent citou sai do mesmo jeito.
        std::fs::write(dir.path().join("diagrama.svg"), svg).unwrap();
        let req = axum::http::Request::builder()
            .uri(format!("/api/tasks/{}/file-image?path=diagrama.svg", task.id))
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(axum::body::Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/svg+xml");
        assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(resp.headers()[header::CONTENT_SECURITY_POLICY], crate::routes::FILE_CSP);
    }
    // O que o agent copiou para a pasta de anexos aparece com qualquer nome, só dali, e nunca por link.
    let anexos = manager.attachments_dir(task.id);
    std::fs::write(anexos.join("fila.gif"), b"GIF89a").unwrap();
    std::fs::write(dir.path().join("anexos/fora.gif"), b"GIF89a").unwrap();
    let image = format!("/api/tasks/{}/file-image?attachments=true&path=", task.id);
    let (status, _) = call(&app, Method::GET, &format!("{image}fila.gif"), None).await;
    assert_eq!(status, StatusCode::OK);
    for bad in ["..%2Ffora.gif", "sumiu.gif", "%2Fetc%2Fpasswd"] {
        let (status, _) = call(&app, Method::GET, &format!("{image}{bad}"), None).await;
        assert!(status.is_client_error(), "{bad}: {status}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path().join("anexos/fora.gif"), anexos.join("link.gif")).unwrap();
        let (status, _) = call(&app, Method::GET, &format!("{image}link.gif"), None).await;
        assert!(!status.is_success(), "{status}");
    }

    let (status, _) = call(&app, Method::GET, &format!("{uri}/..%2F..%2Fetc%2Fpasswd"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Anexo de fora da tarefa não passa; fila com autonomia é recusada.
    let messages = format!("/api/tasks/{}/messages", task.id);
    let (status, _) = call(&app, Method::POST, &messages, Some(json!({ "text": "x", "attachments": ["/etc/passwd"] }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(&app, Method::POST, &messages, Some(json!({ "text": "x", "queue": true, "autonomy": "full" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Sem turno em andamento não há comando a soltar.
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while !manager.get_task(task.id).unwrap().status.is_settled() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a tarefa não terminou");
    let (status, body) = call(&app, Method::POST, &format!("/api/tasks/{}/background", task.id), None).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("task_not_running")));

    // Token com escopo de tarefas não guarda anexo (grava arquivo no daemon), mas mexe na fila.
    let (_, token) = scoped_token(&app, &["tasks:write"]).await;
    let (status, _, _) = call_bytes(&app, &uri, "image/png", b"\x89PNG\r\n\x1a\n", &token).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Nem cita numa mensagem o anexo que o usuário guardou, como ao criar uma tarefa ou continuar uma sessão.
    let attached = json!({ "text": "x", "queue": true, "attachments": [log["name"]] });
    let (status, body) = call_with(&app, Method::POST, &messages, Some(attached), Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _) = call_with(&app, Method::DELETE, &format!("/api/tasks/{}/queue/{}", task.id, Uuid::new_v4()), None, Some(&token)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let item = Uuid::new_v4();
    let (status, _) = call_with(&app, Method::POST, &format!("/api/tasks/{}/queue/{item}/send", task.id), None, Some(&token)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call_with(&app, Method::POST, &format!("/api/tasks/{}/queue/{item}/move", task.id), Some(json!({ "to": 0 })), Some(&token)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Imagem de fora só se o agent a citou numa resposta, e só com o token mestre.
    let remote = format!("/api/tasks/{}/remote-image?url=https%3A%2F%2Fexemplo.com%2Fa.png", task.id);
    let (status, body) = call(&app, Method::GET, &remote, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, _) = call_with(&app, Method::GET, &remote, None, Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Imagem antes da tarefa: guardada à parte e citada no envio; só o mestre anexa.
    let (status, body, _) = call_bytes(&app, "/api/attachments", "image/png", b"\x89PNG\r\n\x1a\n", TEST_TOKEN).await;
    assert_eq!(status, StatusCode::CREATED);
    let pending: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let new_task = json!({ "agent": "claude_code", "prompt": "veja", "cwd": dir.path(), "attachments": [pending["name"]] });
    let (_, writer) = scoped_token(&app, &["tasks:write"]).await;
    let (status, _) = call_with(&app, Method::POST, "/api/tasks", Some(new_task.clone()), Some(&writer)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, created) = call(&app, Method::POST, "/api/tasks", Some(new_task)).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");

    // Nome da tarefa pelo `annotate`.
    let (status, body) = call(&app, Method::POST, &format!("/api/tasks/{}/annotate", task.id), Some(json!({ "title": "Meu chat" }))).await;
    assert_eq!((status, body["title"].as_str()), (StatusCode::OK, Some("Meu chat")));

    // O plano dispensado também: fica na tarefa, e vazio volta a mostrá-lo.
    let annotate = format!("/api/tasks/{}/annotate", task.id);
    let (status, body) = call(&app, Method::POST, &annotate, Some(json!({ "dismissed_plan": "a-12" }))).await;
    assert_eq!((status, body["dismissed_plan"].as_str(), body["title"].as_str()), (StatusCode::OK, Some("a-12"), Some("Meu chat")));
    let (status, _) = call(&app, Method::POST, &annotate, Some(json!({ "title": "Outro", "dismissed_plan": "x".repeat(101) }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, body) = call(&app, Method::GET, &format!("/api/tasks/{}", task.id), None).await;
    assert_eq!((body["dismissed_plan"].as_str(), body["title"].as_str()), (Some("a-12"), Some("Meu chat")));
    let (_, body) = call(&app, Method::POST, &annotate, Some(json!({ "dismissed_plan": "" }))).await;
    assert!(body.get("dismissed_plan").is_none(), "{body}");
}

#[tokio::test]
async fn token_externo_nao_grava_meta_no_namespace_de_um_plugin_instalado() {
    let dir = tempfile::tempdir().unwrap();
    // Um plugin instalado (ligado ou não) reserva o próprio id como namespace.
    let plugin = dir.path().join("plugins/fluxo");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(plugin.join("plugin.toml"), "id = \"fluxo\"\n").unwrap();
    let manager = manager_with_fake_claude(dir.path());
    let config = Config { db_path: dir.path().join("agent-vision.db"), ..Config::for_tests() };
    let app = router(manager, &config);
    let cwd = av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
    let (_, writer) = scoped_token(&app, &["tasks:read", "tasks:write"]).await;
    let body = |key: &str| {
        json!({ "agent": "claude_code", "prompt": "oi", "cwd": cwd, "autonomy": "read_only", "meta": { key: "1" } })
    };
    let (status, refused) = call_with(&app, Method::POST, "/api/tasks", Some(body("fluxo.etapa")), Some(&writer)).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{refused}");
    // Outro namespace passa, e o usuário (token mestre) grava em qualquer um.
    let (status, task) = call_with(&app, Method::POST, "/api/tasks", Some(body("ci.run")), Some(&writer)).await;
    assert_eq!(status, StatusCode::CREATED, "{task}");
    let uri = format!("/api/tasks/{}/meta", task["id"].as_str().unwrap());
    let change = json!({ "set": { "fluxo.etapa": "2" } });
    assert_eq!(call_with(&app, Method::PUT, &uri, Some(change.clone()), Some(&writer)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&app, Method::PUT, &uri, Some(change)).await.0, StatusCode::OK);
}

#[tokio::test]
async fn envio_com_client_ref_meta_filtros_e_put_meta() {
    let dir = tempfile::tempdir().unwrap();
    let manager = manager_with_fake_claude(dir.path());
    let app = router(manager.clone(), &Config::for_tests());
    let cwd = av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
    let (_, writer) = scoped_token(&app, &["tasks:read", "tasks:write"]).await;
    let body = |client_ref: &str| {
        json!({
            "agent": "claude_code", "prompt": "oi", "cwd": cwd, "autonomy": "read_only",
            "meta": { "ci.run": "42", "workflow.step": "revisar" }, "client_ref": client_ref
        })
    };
    let (status, first) = call_with(&app, Method::POST, "/api/tasks", Some(body("ci:42")), Some(&writer)).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(first["meta"], json!({ "ci.run": "42", "workflow.step": "revisar" }));
    assert_eq!(first["client_ref"], "ci:42");
    let (status, again) = call_with(&app, Method::POST, "/api/tasks", Some(body("ci:42")), Some(&writer)).await;
    assert_eq!((status, &again["id"]), (StatusCode::OK, &first["id"]));
    // Sem `meta` nem `client_ref`, o corpo de sempre continua valendo (201).
    let plain = json!({ "agent": "claude_code", "prompt": "outra", "cwd": cwd, "autonomy": "read_only" });
    let (status, other) = call(&app, Method::POST, "/api/tasks", Some(plain)).await;
    assert_eq!(status, StatusCode::CREATED, "{other}");
    // Erros de formato: meta fora da regra (400) e corpo que não é tarefa (422).
    let bad = json!({ "agent": "claude_code", "prompt": "x", "cwd": cwd, "meta": { "SemPonto": "1" } });
    assert_eq!(call(&app, Method::POST, "/api/tasks", Some(bad)).await.0, StatusCode::BAD_REQUEST);
    let bad = json!({ "agent": "claude_code", "prompt": "x", "cwd": cwd, "client_ref": "com espaço" });
    assert_eq!(call(&app, Method::POST, "/api/tasks", Some(bad)).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::POST, "/api/tasks", Some(json!({ "prompt": "x" }))).await.0, StatusCode::UNPROCESSABLE_ENTITY);

    // Filtros `meta.*` e `client_ref` na lista, junto com os de sempre.
    let ids = |uri: String| {
        let (app, writer) = (app.clone(), writer.clone());
        async move {
            let (status, list) = call_with(&app, Method::GET, &uri, None, Some(&writer)).await;
            assert_eq!(status, StatusCode::OK, "{uri}: {list}");
            list.as_array().unwrap().iter().map(|t| t["id"].clone()).collect::<Vec<_>>()
        }
    };
    let id = first["id"].clone();
    assert_eq!(ids("/api/tasks?meta.workflow.step=revisar".into()).await, vec![id.clone()]);
    assert_eq!(ids("/api/tasks?meta.workflow.step=revisar&meta.ci.run=42&agent=claude_code".into()).await, vec![id.clone()]);
    assert!(ids("/api/tasks?meta.workflow.step=revisar&meta.ci.run=43".into()).await.is_empty());
    assert!(ids("/api/tasks?meta.workflow.step=revisar&agent=codex".into()).await.is_empty());
    assert_eq!(ids("/api/tasks?client_ref=ci:42".into()).await, vec![id.clone()]);
    assert!(ids("/api/tasks?client_ref=ci:43".into()).await.is_empty());
    assert_eq!(ids("/api/tasks".into()).await.len(), 2);
    assert_eq!(call(&app, Method::GET, "/api/tasks?meta.Ruim=1", None).await.0, StatusCode::BAD_REQUEST);

    // PUT meta: grava e apaga numa operação; chave em set e unset é erro; tarefa desconhecida 404.
    let uri = format!("/api/tasks/{}/meta", id.as_str().unwrap());
    let change = json!({ "set": { "workflow.step": "mesclar", "ci.status": "ok" }, "unset": ["ci.run"] });
    let (status, task) = call_with(&app, Method::PUT, &uri, Some(change), Some(&writer)).await;
    assert_eq!(status, StatusCode::OK, "{task}");
    assert_eq!(task["meta"], json!({ "ci.status": "ok", "workflow.step": "mesclar" }));
    let both = json!({ "set": { "ci.status": "x" }, "unset": ["ci.status"] });
    assert_eq!(call(&app, Method::PUT, &uri, Some(both)).await.0, StatusCode::BAD_REQUEST);
    let missing = format!("/api/tasks/{}/meta", Uuid::new_v4());
    assert_eq!(call(&app, Method::PUT, &missing, Some(json!({ "set": { "a.b": "c" } }))).await.0, StatusCode::NOT_FOUND);
    assert!(ids("/api/tasks?meta.ci.run=42".into()).await.is_empty());
    let (_, reader) = scoped_token(&app, &["tasks:read"]).await;
    let only_read = call_with(&app, Method::PUT, &uri, Some(json!({ "unset": ["ci.status"] })), Some(&reader)).await;
    assert_eq!(only_read.0, StatusCode::FORBIDDEN);

    // Um plugin (identidade posta dentro do processo) só grava no próprio namespace.
    use tower::ServiceExt;
    let plugin_put = |body: serde_json::Value| {
        let mut req = Request::builder()
            .method(Method::PUT)
            .uri(&uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        req.extensions_mut().insert(scopes::Caller::Plugin {
            id: "workflow".into(), name: "Plugin de teste".into(),
            scopes: vec!["tasks:write".into()],
            max_autonomy: av_core::Autonomy::ReadOnly,
        });
        app.clone().oneshot(req)
    };
    let own = plugin_put(json!({ "set": { "workflow.step": "feito" } })).await.unwrap();
    assert_eq!(own.status(), StatusCode::OK);
    let other = plugin_put(json!({ "set": { "ci.status": "x" } })).await.unwrap();
    assert_eq!(other.status(), StatusCode::FORBIDDEN);
    assert_eq!(manager.get_task(id.as_str().unwrap().parse().unwrap()).unwrap().meta["workflow.step"], "feito");
}

#[tokio::test]
async fn feed_de_mudancas_com_cursor_next_e_reset() {
    let store = av_core::Store::in_memory().unwrap();
    let task = |prompt: &str| -> av_core::Task {
        serde_json::from_value(json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": prompt, "cwd": "/tmp", "status": "completed",
            "created_at": "2026-11-28T00:00:00Z", "started_at": null, "finished_at": "2026-11-28T00:00:00Z",
            "exit_code": 0, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null
        }))
        .unwrap()
    };
    let (a, b) = (task("a"), task("b"));
    store.save_task(&a).unwrap();
    store.save_task(&b).unwrap();
    let manager = Manager::new(store).unwrap();
    let app = router(manager.clone(), &Config::for_tests());
    let (_, feed) = scoped_token(&app, &["events:read"]).await;
    let get = |uri: String| {
        let (app, feed) = (app.clone(), feed.clone());
        async move {
            let (status, body) = call_with(&app, Method::GET, &uri, None, Some(&feed)).await;
            assert_eq!(status, StatusCode::OK, "{uri}: {body}");
            body
        }
    };
    let page = get("/api/changes?limit=1".into()).await;
    assert_eq!(page["changes"].as_array().unwrap().len(), 1);
    assert_eq!(page["changes"][0]["task_id"], json!(a.id));
    assert_eq!(page["changes"][0]["kind"], "created");
    assert_eq!(page["reset"], false);
    let next = page["next"].as_u64().unwrap();
    let page = get(format!("/api/changes?after={next}")).await;
    assert_eq!(page["changes"].as_array().unwrap().len(), 1);
    assert_eq!(page["changes"][0]["task_id"], json!(b.id));
    let last = page["next"].as_u64().unwrap();
    // Nada novo: a mesma posição, sem reset.
    let page = get(format!("/api/changes?after={last}")).await;
    assert_eq!((page["changes"].as_array().unwrap().len(), &page["next"], &page["reset"]), (0, &json!(last), &json!(false)));
    // Mudança nova aparece depois do cursor.
    manager.delete_task(a.id).unwrap();
    let page = get(format!("/api/changes?after={last}")).await;
    assert_eq!(page["changes"][0]["kind"], "deleted");
    // Cursor que não é deste banco: reset e recomeça do que existe.
    let page = get("/api/changes?after=999999".into()).await;
    assert_eq!(page["reset"], true);
    assert_eq!(page["changes"].as_array().unwrap().len(), 3);
    // Sem `events:read`, nada.
    let (_, reader) = scoped_token(&app, &["tasks:read"]).await;
    assert_eq!(call_with(&app, Method::GET, "/api/changes", None, Some(&reader)).await.0, StatusCode::FORBIDDEN);
}
