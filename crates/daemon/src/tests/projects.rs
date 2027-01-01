//! Projetos, pastas, repositórios, espaços de trabalho, contexto e jobs.

use super::*;

#[tokio::test]
async fn estado_dos_repositorios_filtra_projetos_e_atualiza_o_cache() {
    use tower::ServiceExt;

    let dir = tempfile::tempdir().unwrap();
    let config = Config {
        limits: av_core::Limits { repo_status_secs: 42, ..av_core::Limits::default() },
        ..Config::for_tests()
    };
    let manager = Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), config.limits).unwrap();
    let (app, sent) = app_with_network(&manager, &config, |_, _, _| {
        ok(json!({ "data": {
            "viewer": { "login": "alguem" },
            "r0": { "defaultBranchRef": { "name": "main", "target": { "statusCheckRollup": { "state": "SUCCESS" } } },
                    "pullRequests": { "totalCount": 3 }, "issues": { "totalCount": 0 } },
            "r0_mine": { "issueCount": 0 },
            "r0_failing": { "issueCount": 0 },
            "r0_review": { "issueCount": 0 },
            "r1": null
        } }))
    });
    let sem_remote = dir.path().join("sem-remote");
    std::fs::create_dir(&sem_remote).unwrap();
    manager.add_project(sem_remote.to_str().unwrap(), None).unwrap();
    let sem_provedor = repo_com_remote(dir.path().join("sem-provedor"), "https://bitbucket.org/org/repo.git");
    manager.add_project(sem_provedor.to_str().unwrap(), None).unwrap();
    let consultas = || sent.lock().unwrap().len();
    let rota = "/api/repos/status";
    let refresh = "/api/repos/status?refresh=true";
    assert_eq!(call(&app, Method::GET, rota, None).await, (StatusCode::OK, json!([])));
    assert_eq!(consultas(), 0);

    let projeto = repo_com_remote(dir.path().join("primeiro"), "https://github.com/org/primeiro.git");
    let primeiro = manager.add_project(projeto.to_str().unwrap(), None).unwrap();
    let outro = repo_com_remote(dir.path().join("outro"), "https://github.com/org/outro.git");
    for (header, value) in [(header::HOST, "example.com"), (header::ORIGIN, "https://example.com")] {
        let req = Request::builder().uri(rota).header(header, value).body(axum::body::Body::empty()).unwrap();
        assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);
    }
    assert_eq!(consultas(), 0);

    let (status, body) = call(&app, Method::GET, rota, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["project"]["id"], json!(primeiro.id));
    assert_eq!(body[0]["git"]["root"], primeiro.path);
    assert_eq!(body[0]["remote"]["repo"], "org/primeiro");
    assert_eq!(body[0]["remote"]["project_id"], json!(primeiro.id));
    assert_eq!(body[0]["remote"]["ci"], "success");
    assert_eq!(body[0]["remote"]["open_prs"], 3);
    assert_eq!(call(&app, Method::GET, rota, None).await, (status, body.clone()));
    assert_eq!(consultas(), 1);

    let (a, b) = tokio::join!(call(&app, Method::GET, refresh, None), call(&app, Method::GET, refresh, None));
    assert_eq!(a, (status, body));
    assert_eq!(b, a);
    assert_eq!(consultas(), 2);

    let segundo = manager.add_project(outro.to_str().unwrap(), None).unwrap();
    let (_, body) = call(&app, Method::GET, rota, None).await;
    let projetos = body.as_array().unwrap();
    assert_eq!(projetos.len(), 2);
    assert!(projetos.iter().any(|p| p["project"]["id"] == json!(segundo.id)));
    assert_eq!(projetos.iter().filter(|p| p["remote"]["error"].is_string()).count(), 1);
    assert_eq!(call(&app, Method::GET, rota, None).await, (StatusCode::OK, body));
    assert_eq!(consultas(), 3);
    manager.remove_project(primeiro.id).unwrap();
    let (_, body) = call(&app, Method::GET, rota, None).await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["project"]["id"], json!(segundo.id));
    assert_eq!(consultas(), 4);
    // Cada servidor é consultado numa task própria, e o pedido continua sendo da tela.
    let (_, usage) = call(&app, Method::GET, "/api/plugin-usage", None).await;
    let github = usage["plugins"].as_array().unwrap().iter().find(|p| p["plugin"] == "github").unwrap();
    assert_eq!(github["origins"], json!([{ "origin": "app", "calls": 4 }]), "{github}");

    // Desligado, o provedor não é consultado e o projeto sai da lista.
    assert_eq!(call(&app, Method::POST, "/api/plugins/github/disable", None).await.0, StatusCode::OK);
    assert_eq!(call(&app, Method::GET, rota, None).await, (StatusCode::OK, json!([])));
    assert_eq!(consultas(), 4);

    let (status, system) = call(&app, Method::GET, "/api/system", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(system["limits"]["repo_status_secs"], 42);
}

#[tokio::test]
async fn estado_dos_repositorios_recupera_de_falha_geral_sem_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::for_tests();
    let manager = Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), av_core::Limits::default()).unwrap();
    let first = std::sync::atomic::AtomicBool::new(true);
    let (app, _) = app_with_network(&manager, &config, move |_, _, _| {
        if first.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return (502, Vec::new());
        }
        ok(json!({ "data": {
            "viewer": { "login": "alguem" },
            "r0": { "nameWithOwner": "org/projeto", "pullRequests": { "totalCount": 3 }, "issues": { "totalCount": 0 } },
            "r0_mine": { "issueCount": 0 }, "r0_failing": { "issueCount": 0 }, "r0_review": { "issueCount": 0 }
        } }))
    });
    let projeto = repo_com_remote(dir.path().join("projeto"), "https://github.com/org/projeto.git");
    manager.add_project(projeto.to_str().unwrap(), None).unwrap();
    let rota = "/api/repos/status";

    let (status, body) = call(&app, Method::GET, rota, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert!(body[0]["remote"]["error"].is_string());

    let (status, body) = call(&app, Method::GET, rota, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert!(body[0]["remote"]["error"].is_null());
    assert_eq!(body[0]["remote"]["open_prs"], 3);
}

#[tokio::test]
async fn arquivos_do_projeto_e_da_worktree_isolada_nao_se_misturam() {
    let tmp = tempfile::tempdir().unwrap();
    let root = av_core::paths::canonicalize(tmp.path()).unwrap();
    let project = root.join("projeto");
    let repo = git2::Repository::init(&project).unwrap();
    let author = git2::Signature::now("Teste", "teste@example.org").unwrap();
    let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
    repo.commit(Some("HEAD"), &author, &author, "início", &tree, &[]).unwrap();
    let mut task = context_task(&project, "isolada", None, false);
    let wt = root.join("isolada");
    task.worktree = Some(av_core::git::create_worktree(&project, &wt, &task.id.to_string()).unwrap());
    std::fs::write(project.join("texto"), "projeto").unwrap();
    std::fs::write(wt.join("texto"), "tarefa").unwrap();
    let store = av_core::Store::in_memory().unwrap();
    store.save_task(&task).unwrap();
    let manager = Manager::new(store).unwrap();
    let id = manager.add_project(project.to_str().unwrap(), None).unwrap().id;
    let app = router(manager, &Config::for_tests());
    for (scope, expected) in [(format!("projects/{id}"), "projeto"), (format!("tasks/{}", task.id), "tarefa")] {
        let uri = format!("/api/{scope}/file?path=texto");
        // Sem a revisão lida, gravar só cria: o arquivo que já existe fica como está.
        assert_eq!(call(&app, Method::PUT, &uri, Some(json!({"text":"outra"}))).await.0, StatusCode::CONFLICT);
        let (status, body) = call(&app, Method::GET, &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["text"], expected);
        let novo = json!({"text": format!("{expected} novo"), "revision": body["revision"]});
        assert_eq!(call(&app, Method::PUT, &uri, Some(novo)).await.0, StatusCode::OK);
    }
    assert_eq!(std::fs::read_to_string(project.join("texto")).unwrap(), "projeto novo");
    assert_eq!(std::fs::read_to_string(wt.join("texto")).unwrap(), "tarefa novo");
    // Caminho com NUL é pedido errado, e não uma falha do daemon.
    for scope in [format!("projects/{id}"), format!("tasks/{}", task.id)] {
        let (status, body) = call(&app, Method::GET, &format!("/api/{scope}/base?path=a%00b"), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{scope}: {body}");
    }
}

#[tokio::test]
async fn abrir_no_editor_usa_o_editor_configurado_e_so_pastas_conhecidas() {
    let dir = std::env::temp_dir().join(format!("av-editor-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("args.txt");
    let script = av_fake_cli::sh(&dir.join("editor"), &format!("printf '%s ' \"$@\" > '{}'", av_fake_cli::sh_path(&log)));
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config { editor: vec![script.display().to_string(), "-n".into()], ..Config::for_tests() };
    let app = router(manager, &config);
    let project_dir = av_core::paths::canonicalize(&dir).unwrap().display().to_string();
    let (_, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project_dir }))).await;
    let uri = format!("/api/projects/{}/open-editor", project["id"].as_str().unwrap());
    let (status, body) = call(&app, Method::POST, &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut written = String::new();
    for _ in 0..50 {
        written = std::fs::read_to_string(&log).unwrap_or_default();
        if !written.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(written.trim(), format!("-n {project_dir}"));
    let unknown = format!("/api/projects/{}/open-editor", Uuid::new_v4());
    assert_eq!(call(&app, Method::POST, &unknown, None).await.0, StatusCode::NOT_FOUND);
    let (_, system) = call(&app, Method::GET, "/api/system", None).await;
    let name = script.file_name().unwrap().to_string_lossy();
    assert!(system["editor"].as_str().unwrap().ends_with(&format!("{name} -n")), "{system}");
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn navegador_de_pastas_lista_subpastas_com_o_token_mestre() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config::for_tests();
    let app = router(manager, &config);
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("app")).unwrap();
    std::fs::create_dir(root.path().join(".git-oculto")).unwrap();
    let path = root.path().display().to_string();
    let uri = format!("/api/projects/browse?path={}", path.replace(' ', "%20"));

    let (status, listing) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{listing}");
    assert_eq!(listing["dirs"], json!([{ "name": "app", "path": av_core::paths::canonicalize(root.path().join("app")).unwrap().display().to_string() }]));
    assert_eq!(listing["path"], av_core::paths::canonicalize(root.path()).unwrap().display().to_string());

    // Caminho que não existe é recusado com a mesma mensagem do cadastro.
    let (status, body) = call(&app, Method::GET, "/api/projects/browse?path=/nao/existe/av", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    // Sem o token mestre, nenhuma pasta do host.
    let (status, _) = call_with(&app, Method::GET, &uri, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn workspace_so_mestre_muda_vinculos_origem_e_ferramentas() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager, &Config::for_tests());
    let (_, token) = scoped_token(&app, &["projects:read", "projects:write"]).await;
    let (_, project) = call(
        &app,
        Method::POST,
        "/api/projects",
        Some(json!({ "path": std::env::temp_dir() })),
    )
    .await;
    let id = project["id"].as_str().unwrap();
    let body = json!({"name":"Loja", "projects":[id]});
    let path = "/api/workspaces";
    let (status, _) = call_with(&app, Method::POST, path, Some(body.clone()), Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, mut space) = call(&app, Method::POST, path, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{space}");
    assert_eq!(space["primary_for"], json!([id]));
    let uri = format!("{path}/{}", space["id"].as_str().unwrap());
    let (status, _) = call_with(&app, Method::POST, &format!("{uri}/chats"), Some(json!({})), Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call_with(&app, Method::GET, "/api/projects/discover?path=.", None, Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let folder = tempfile::tempdir().unwrap();
    let file = json!({ "path": folder.path() });
    for uri in [format!("{uri}/export"), format!("{path}/import")] {
        assert_eq!(call_with(&app, Method::POST, &uri, Some(file.clone()), Some(&token)).await.0, StatusCode::FORBIDDEN);
    }
    let (status, out) = call(&app, Method::POST, &format!("{uri}/export"), Some(file.clone())).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(call(&app, Method::POST, &format!("{uri}/export"), Some(file)).await.0, StatusCode::CONFLICT);
    // O mesmo arquivo de volta acha o espaço pelo nome e não repete o projeto.
    let (status, back) = call(&app, Method::POST, &format!("{path}/import"), Some(out)).await;
    assert_eq!(status, StatusCode::OK, "{back}");
    assert_eq!((&back["workspace"]["id"], &back["added"], &back["missing"]), (&space["id"], &json!(0), &json!([])));
    space = back["workspace"].clone();
    space["name"] = json!("Loja nova");
    let (status, saved) = call_with(&app, Method::PUT, &uri, Some(space), Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    for (field, value) in [("projects", json!([])), ("skills", json!(["x"])), ("shared_folders", json!(true)),
        ("connections", json!(["x"]))] {
        let mut update = saved.clone();
        update[field] = value;
        let (status, _) = call_with(&app, Method::PUT, &uri, Some(update), Some(&token)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{field}");
    }
    let (status, _) = call_with(&app, Method::DELETE, &format!("/api/projects/{id}"), None, Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let source = format!("/api/projects/{id}/workspace-source");
    let (status, _) = call_with(&app, Method::PUT, &source, Some(json!(null)), Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call_with(&app, Method::DELETE, &uri, None, Some(&token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::OK);
    let (_, projects) = call(&app, Method::GET, "/api/projects", None).await;
    assert_eq!(projects[0]["id"], id);
}

fn context_task(cwd: &std::path::Path, prompt: &str, summary: Option<&str>, chat: bool) -> av_core::Task {
    serde_json::from_value(json!({
        "id": Uuid::new_v4(), "agent": "claude_code", "prompt": prompt, "cwd": cwd, "status": "completed",
        "created_at": chrono::Utc::now().to_rfc3339(), "started_at": null, "finished_at": null, "exit_code": 0,
        "session_id": "sessao-secreta", "cost_usd": null, "summary": summary, "retry_of": null, "chat": chat
    }))
    .unwrap()
}

/// Repositório sem commits montado à mão: o teste não depende do binário `git`.
fn context_repo(dir: &std::path::Path) {
    std::fs::create_dir_all(dir.join(".git/objects")).unwrap();
    std::fs::create_dir_all(dir.join(".git/refs/heads")).unwrap();
    std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(dir.join(".git/config"), "[core]\n\trepositoryformatversion = 0\n\tbare = false\n").unwrap();
}

#[tokio::test]
async fn contexto_cita_tarefas_do_projeto_e_o_git_da_pasta() {
    let tmp = tempfile::tempdir().unwrap();
    let root = av_core::paths::canonicalize(tmp.path()).unwrap();
    let (proj, outro) = (root.join("proj"), root.join("outro"));
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&outro).unwrap();
    context_repo(&proj);
    std::fs::write(proj.join("novo.rs"), "fn conteudo_privado() {}\n").unwrap();

    let store = av_core::Store::in_memory().unwrap();
    let citada = context_task(&proj, "Arrumar o login\ncom detalhes", Some("Feito. api_key=abc123segredo"), false);
    let chat = context_task(&proj, "oi", None, true);
    let alvo = context_task(&proj, "alvo", None, false);
    let fora = context_task(&outro, "de fora", Some("x"), false);
    let mut fechada = context_task(&proj, "isolada", None, false);
    fechada.worktree = Some(
        serde_json::from_value(json!({
            "repo": proj, "name": "x", "path": root.join("wt"), "dir": root.join("wt"),
            "branch": "av/x", "base": "0000000", "state": "merged"
        }))
        .unwrap(),
    );
    let mut ativa = context_task(&proj, "outra pasta", None, false);
    ativa.worktree = fechada.worktree.clone();
    ativa.worktree.as_mut().unwrap().state = av_core::WorktreeState::Active;
    context_repo(&root.join("wt"));
    std::fs::write(root.join("wt/isolado.rs"), "restrito").unwrap();
    for t in [&citada, &chat, &alvo, &fora, &fechada, &ativa] {
        store.save_task(t).unwrap();
    }
    let manager = av_core::Manager::new(store).unwrap();
    let id = manager.add_project(proj.to_str().unwrap(), None).unwrap().id;
    let other = manager.add_project(outro.to_str().unwrap(), None).unwrap().id;
    let app = router(manager, &Config::for_tests());
    let uri = format!("/api/projects/{id}/context");
    let pedir = |body: serde_json::Value| {
        let (app, uri) = (app.clone(), uri.clone());
        async move { call(&app, Method::POST, &uri, Some(body)).await }
    };

    // Na ordem pedida; o git é o da pasta da tarefa de destino (sem worktree: a do projeto).
    let (status, body) = pedir(json!({ "task_id": alvo.id, "refs": [
        { "kind": "git" }, { "kind": "task", "id": citada.id }, { "kind": "task", "id": chat.id }
    ] }))
    .await;
    assert_eq!(status, 200, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    let git = items[0]["text"].as_str().unwrap();
    assert!(git.contains("Branch: main") && git.contains("A novo.rs"), "{git}");
    assert!(!git.contains("conteudo_privado") && !git.contains(root.to_str().unwrap()), "{git}");
    let citado = items[1]["text"].as_str().unwrap();
    assert!(citado.starts_with(&format!("Tarefa {}: Arrumar o login", &citada.id.to_string()[..8])), "{citado}");
    assert!(citado.contains("Estado: completed") && citado.contains("Resposta final:\nFeito."), "{citado}");
    assert!(!citado.contains("abc123segredo") && !citado.contains("sessao-secreta"), "{citado}");
    assert!(items[2]["text"].as_str().unwrap().starts_with("Chat "));

    let (status, body) = pedir(json!({ "task_id": ativa.id, "refs": [{ "kind": "git" }] })).await;
    assert_eq!(status, 200, "{body}");
    let git = body["items"][0]["text"].as_str().unwrap();
    assert!(git.contains("isolado.rs") && !git.contains("novo.rs"), "{git}");

    // Sem tarefa de destino, o git é o do projeto.
    let (status, _) = pedir(json!({ "refs": [{ "kind": "git" }] })).await;
    assert_eq!(status, 200);

    let task_ref = |id: Uuid| json!({ "kind": "task", "id": id });
    let muitas: Vec<serde_json::Value> = (0..6).map(|_| task_ref(Uuid::new_v4())).collect();
    for (body, esperado) in [
        (json!({ "refs": [] }), 400),
        (json!({ "refs": muitas }), 400),
        (json!({ "refs": [task_ref(citada.id), task_ref(citada.id)] }), 400),
        (json!({ "refs": [{ "kind": "git" }, { "kind": "git" }] }), 400),
        (json!({ "refs": [task_ref(fora.id)] }), 400),
        (json!({ "task_id": alvo.id, "refs": [task_ref(alvo.id)] }), 400),
        (json!({ "task_id": fora.id, "refs": [{ "kind": "git" }] }), 400),
        (json!({ "task_id": fechada.id, "refs": [{ "kind": "git" }] }), 400),
        (json!({ "refs": [task_ref(Uuid::new_v4())] }), 404),
        (json!({ "refs": [{ "kind": "arquivo" }] }), 422),
    ] {
        let (status, resposta) = pedir(body.clone()).await;
        assert_eq!(status.as_u16(), esperado, "{body} -> {resposta}");
    }
    let desconhecido = format!("/api/projects/{}/context", Uuid::new_v4());
    let (status, _) = call(&app, Method::POST, &desconhecido, Some(json!({ "refs": [{ "kind": "git" }] }))).await;
    assert_eq!(status, 404);

    // Pasta fora de um repositório: erro explícito.
    let outro_id = format!("/api/projects/{other}/context");
    let (status, _) = call(&app, Method::POST, &outro_id, Some(json!({ "refs": [{ "kind": "git" }] }))).await;
    assert_eq!(status, 400);
}

#[tokio::test]
async fn contexto_do_projeto_exige_token_mestre_e_recusa_lista_vazia() {
    let dir = tempfile::tempdir().unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let project = manager.add_project(dir.path().to_str().unwrap(), None).unwrap();
    let app = router(manager, &Config::for_tests());
    let uri = format!("/api/projects/{}/context", project.id);
    let (_, reader) = scoped_token(&app, &["projects:read", "tasks:read"]).await;
    let refs = json!({ "refs": [{ "kind": "git" }] });
    let denied = call_with(&app, Method::POST, &uri, Some(refs), Some(&reader)).await;
    assert_eq!(denied.0, StatusCode::FORBIDDEN);
    let empty = call(&app, Method::POST, &uri, Some(json!({ "refs": [] }))).await;
    assert_eq!(empty.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn jobs_listam_cancelam_e_ficam_fora_do_alcance_de_token_sem_o_escopo() {
    use av_core::jobs::JobSpec;
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager.clone(), &Config::for_tests());
    let job = manager.start_job(JobSpec::new("teste.espera", "x").cancellable(), |handle| async move {
        while !handle.is_cancelled() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        handle.check_cancelled()?;
        Ok(None)
    });
    let (status, list) = call(&app, Method::GET, "/api/jobs", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list[0]["id"], job.id.to_string());
    assert_eq!(list[0]["status"], "running");

    // Job sem escopo é só do mestre: o token com `events:read` não o vê nem o cancela.
    let (_, token) = scoped_token(&app, &["events:read"]).await;
    let (status, list) = call_with(&app, Method::GET, "/api/jobs", None, Some(&token)).await;
    assert_eq!((status, list), (StatusCode::OK, json!([])));
    let detail = format!("/api/jobs/{}", job.id);
    assert_eq!(call_with(&app, Method::GET, &detail, None, Some(&token)).await.0, StatusCode::NOT_FOUND);
    let cancel = format!("/api/jobs/{}/cancel", job.id);
    assert_eq!(call_with(&app, Method::POST, &cancel, None, Some(&token)).await.0, StatusCode::FORBIDDEN);

    let (status, asked) = call(&app, Method::POST, &cancel, None).await;
    assert_eq!(status, StatusCode::OK, "{asked}");
    assert_eq!(asked["cancel_requested"], true);
    let finished = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let (_, job) = call(&app, Method::GET, &detail, None).await;
            if job["status"] != "running" {
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(finished["status"], "cancelled");
    assert_eq!(call(&app, Method::POST, &cancel, None).await.0, StatusCode::CONFLICT);
    assert_eq!(call(&app, Method::GET, &format!("/api/jobs/{}", uuid::Uuid::new_v4()), None).await.1["code"], "job_not_found");
}

#[tokio::test]
async fn clonar_por_token_so_dos_servidores_liberados() {
    let dir = tempfile::tempdir().unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    manager.set_clone_dirs(dir.path().join("projetos"), dir.path().join("git"));
    // A porta 1 recusa a conexão na hora: o job falha sem sair da máquina.
    let config = Config { clone_hosts: vec!["127.0.0.1".into()], ..Config::for_tests() };
    let app = router(manager, &config);
    let (_, token) = scoped_token(&app, &["projects:clone", "events:read"]).await;
    let (_, writer) = scoped_token(&app, &["projects:write"]).await;
    let url = "http://127.0.0.1:1/dono/app.git";
    let clone = |body: serde_json::Value, token: Option<&str>| {
        let (app, token) = (app.clone(), token.map(str::to_owned));
        async move { call_with(&app, Method::POST, "/api/projects/clone", Some(body), token.as_deref()).await }
    };
    for (body, token) in [
        (json!({ "url": "https://github.com/a/b" }), &token),
        (json!({ "url": url, "into": dir.path() }), &token),
        (json!({ "url": url }), &writer),
    ] {
        let (status, answer) = clone(body, Some(token)).await;
        assert_eq!((status, &answer["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{answer}");
    }
    for bad in ["file:///etc", "ext::id", "https://eu:senha@127.0.0.1/a"] {
        assert_eq!(clone(json!({ "url": bad }), Some(TEST_TOKEN)).await.0, StatusCode::BAD_REQUEST, "{bad}");
    }

    let (status, job) = clone(json!({ "url": url, "recent": true }), Some(&token)).await;
    assert_eq!((status, &job["kind"], &job["subject"]), (StatusCode::ACCEPTED, &json!("projects.clone"), &json!("app")), "{job}");
    let detail = format!("/api/jobs/{}", job["id"].as_str().unwrap());
    let finished = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let (status, job) = call_with(&app, Method::GET, &detail, None, Some(&token)).await;
            assert_eq!(status, StatusCode::OK, "quem clona acompanha o job");
            if job["status"] != "running" {
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!((&finished["status"], &finished["error"]), (&json!("failed"), &json!("não deu para falar com o servidor do repositório")));

    // Apagar a pasta é só do mestre, e só do que foi clonado.
    let (_, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": dir.path() }))).await;
    let uri = format!("/api/projects/{}", project["id"].as_str().unwrap());
    let files = format!("{uri}?files=true");
    assert_eq!(call_with(&app, Method::DELETE, &files, None, Some(&writer)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&app, Method::DELETE, &files, None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::POST, &format!("{uri}/fetch"), None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call_with(&app, Method::DELETE, &uri, None, Some(&writer)).await.0, StatusCode::NO_CONTENT);
    assert!(dir.path().is_dir());
}

#[tokio::test]
async fn arquivos_do_projeto_por_escopo_listam_nomes_e_mudam_sem_dar_o_conteudo() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    let repo = git2::Repository::init(&root).unwrap();
    std::fs::create_dir(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/a.txt"), "a").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("sub/a.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &who, &who, "inicial", &tree, &[]).unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let project = manager.add_project(root.to_str().unwrap(), None).unwrap();
    // Uma pasta do repositório cadastrada como projeto: os caminhos partem dela.
    let sub = manager.add_project(root.join("sub").to_str().unwrap(), None).unwrap();
    let app = router(manager, &Config::for_tests());
    let at = |id: uuid::Uuid, rest: &str| format!("/api/projects/{id}/{rest}");
    let (_, reader) = scoped_token(&app, &["files:read"]).await;
    let (_, writer) = scoped_token(&app, &["files:write"]).await;

    let entries = at(project.id, "entries");
    let novo = json!({ "path": "sub/novo.txt" });
    assert_eq!(call_with(&app, Method::POST, &entries, Some(novo.clone()), Some(&reader)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call_with(&app, Method::POST, &entries, Some(novo.clone()), Some(&writer)).await.0, StatusCode::OK);
    assert_eq!(call_with(&app, Method::POST, &entries, Some(novo), Some(&writer)).await.0, StatusCode::CONFLICT);
    let rename = json!({ "from": "sub/novo.txt", "to": "sub/b.txt" });
    assert_eq!(call_with(&app, Method::PUT, &entries, Some(rename), Some(&writer)).await.0, StatusCode::OK);
    std::fs::write(root.join("sub/a.txt"), "mudou").unwrap();

    let (_, status) = call_with(&app, Method::GET, &at(project.id, "file-status"), None, Some(&reader)).await;
    assert_eq!(status, json!({ "git": true, "truncated": false, "files": [
        { "path": "sub/a.txt", "status": "modified" }, { "path": "sub/b.txt", "status": "untracked" },
    ] }));
    let (_, status) = call_with(&app, Method::GET, &at(sub.id, "file-status"), None, Some(&reader)).await;
    assert_eq!(status["files"][0]["path"], "a.txt");
    assert_eq!(call_with(&app, Method::GET, &at(project.id, "files"), None, Some(&reader)).await.0, StatusCode::OK);
    // O histórico é do escopo do projeto; os nomes de arquivos de um commit, do de arquivos.
    let (_, projects) = scoped_token(&app, &["projects:read"]).await;
    let (_, history) = call_with(&app, Method::GET, &at(project.id, "history"), None, Some(&projects)).await;
    let commit = history["commits"][0]["id"].as_str().unwrap();
    assert_eq!((history["head"].as_str(), history["more"].as_bool()), (Some(commit), Some(false)));
    let again = at(project.id, &format!("history?known={}", history["tips"].as_str().unwrap()));
    assert!(call_with(&app, Method::GET, &again, None, Some(&projects)).await.1["commits"].is_null());
    let detail = at(sub.id, &format!("commits/{commit}"));
    assert_eq!(call_with(&app, Method::GET, &detail, None, Some(&projects)).await.0, StatusCode::FORBIDDEN);
    let (_, detail) = call_with(&app, Method::GET, &detail, None, Some(&reader)).await;
    assert_eq!(detail["files"], json!([{ "path": "a.txt", "status": "added" }]));
    assert_eq!(call_with(&app, Method::GET, &at(project.id, "commits/HEAD"), None, Some(&reader)).await.0, StatusCode::BAD_REQUEST);
    // O conteúdo não vem com o escopo de nomes.
    for rest in ["file?path=sub/a.txt", "base?path=sub/a.txt", "changes"] {
        assert_eq!(call_with(&app, Method::GET, &at(project.id, rest), None, Some(&reader)).await.0, StatusCode::FORBIDDEN, "{rest}");
    }
}

#[tokio::test]
async fn gravar_e_so_do_mestre_e_a_pesquisa_tem_escopos_proprios() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    std::fs::write(dir.path().join(".gitignore"), ".env\n").unwrap();
    std::fs::write(dir.path().join(".env"), "SENHA=velho").unwrap();
    std::fs::write(dir.path().join("a.txt"), "velho\noutro velho\n").unwrap();
    drop(repo);
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let project = manager.add_project(dir.path().to_str().unwrap(), None).unwrap();
    let app = router(manager, &Config::for_tests());
    let at = |rest: &str| format!("/api/projects/{}/{rest}", project.id);
    let (_, searcher) = scoped_token(&app, &["files:search", "files:write"]).await;
    let (_, replacer) = scoped_token(&app, &["files:replace"]).await;

    // O texto inteiro: só o mestre, e só por cima da versão que leu.
    let file = at("file?path=a.txt");
    let (_, read) = call(&app, Method::GET, &file, None).await;
    let body = json!({ "text": "velho\n", "revision": read["revision"] });
    assert_eq!(call_with(&app, Method::PUT, &file, Some(body.clone()), Some(&searcher)).await.0, StatusCode::FORBIDDEN);
    let (status, saved) = call(&app, Method::PUT, &file, Some(body.clone())).await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(saved["revision"], read["revision"]);
    assert_eq!(call(&app, Method::PUT, &file, Some(body)).await.0, StatusCode::CONFLICT);

    // A pesquisa não chega ao que o git ignora, e a troca pede o outro escopo.
    let query = json!({ "text": "velho" });
    let search = json!({ "search": query });
    assert_eq!(call_with(&app, Method::POST, &at("search"), Some(search.clone()), Some(&replacer)).await.0, StatusCode::FORBIDDEN);
    let (_, found) = call_with(&app, Method::POST, &at("search"), Some(search), Some(&searcher)).await;
    assert_eq!(found["files"].as_array().unwrap().len(), 1);
    assert_eq!(found["files"][0]["matches"][0], json!({ "line": 1, "before": "", "hit": "velho", "after": "" }));
    let target = |path: &str| json!({
        "search": query, "replacement": { "text": "novo" },
        "files": [{ "path": path, "revision": found["files"][0]["revision"], "matches": [0] }],
    });
    assert_eq!(call_with(&app, Method::POST, &at("replace"), Some(target("a.txt")), Some(&searcher)).await.0, StatusCode::FORBIDDEN);
    let (_, done) = call_with(&app, Method::POST, &at("replace"), Some(target("a.txt")), Some(&replacer)).await;
    assert_eq!(done, json!({ "files": 1, "matches": 1, "failed": [] }));
    let (_, done) = call_with(&app, Method::POST, &at("replace"), Some(target(".env")), Some(&replacer)).await;
    assert_eq!(done["failed"][0]["path"], ".env");
    assert_eq!(std::fs::read_to_string(dir.path().join("a.txt")).unwrap(), "novo\n");
    // Nada do que estes escopos alcançam mostra à pesquisa o que o git ignora.
    let entries = at("entries");
    for (method, path, body) in [
        (Method::PUT, entries.clone(), json!({ "from": ".env", "to": "env.txt" })),
        (Method::POST, format!("{entries}/trash"), json!({ "path": ".gitignore" })),
    ] {
        assert_eq!(call_with(&app, method, &path, Some(body), Some(&searcher)).await.0, StatusCode::FORBIDDEN);
    }
    let rules = json!({ "text": ".env" });
    let (_, found) = call(&app, Method::POST, &at("search"), Some(json!({ "search": rules }))).await;
    assert_eq!(found["files"][0]["path"], ".gitignore");
    let body = json!({
        "search": rules, "replacement": { "text": "" },
        "files": [{ "path": ".gitignore", "revision": found["files"][0]["revision"], "matches": [0] }],
    });
    let (_, done) = call_with(&app, Method::POST, &at("replace"), Some(body), Some(&replacer)).await;
    assert_eq!(done["failed"][0]["path"], ".gitignore");
    assert_eq!(std::fs::read_to_string(dir.path().join(".gitignore")).unwrap(), ".env\n");
    let bad = json!({ "search": { "text": "(", "regex": true } });
    assert_eq!(call_with(&app, Method::POST, &at("search"), Some(bad), Some(&searcher)).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn pedido_recusado_nao_grava_a_metade_que_valia() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("app");
    std::fs::create_dir(&folder).unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    manager.set_skills_dir(dir.path().join("skills"));
    let project = manager.add_project(folder.to_str().unwrap(), Some("loja".into())).unwrap();
    let app = router(manager.clone(), &Config::for_tests());

    let body = json!({ "name": "outro", "connections": ["nome inválido!"] });
    let (status, _) = call(&app, Method::PUT, &format!("/api/projects/{}", project.id), Some(body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(manager.project(project.id).unwrap().name, "loja");

    manager.save_skill("revisar", Some("# Revisar"), None).unwrap();
    let (status, _) = call(&app, Method::PUT, "/api/skills/revisar", Some(json!({ "rename": "conferir", "content": " " }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(manager.skill("revisar").is_ok(), "a skill mudou de nome num pedido recusado");

    // Nome que o sistema de arquivos não aceita não é falta de permissão.
    let (status, answer) = call(&app, Method::GET, &format!("/api/projects/{}/file?path={}", project.id, "n".repeat(300)), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
}
