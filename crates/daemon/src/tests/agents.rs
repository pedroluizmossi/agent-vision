//! CLIs dos agents: sessões, MCP, terminal, comunicação, conexões, presets e benchmarks.

use super::*;

#[tokio::test]
async fn sessao_continua_em_outra_cli_com_o_historico_nas_instrucoes() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("projeto");
    std::fs::create_dir(&project).unwrap();
    let cwd = project.to_str().unwrap();
    // O Claude Code guarda a sessão numa pasta com o nome da `cwd`, trocando o que não é letra ou dígito por `-`.
    let encoded: String = cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let folder = dir.path().join("claude").join("projects").join(encoded);
    std::fs::create_dir_all(&folder).unwrap();
    let lines = [
        json!({"type": "user", "sessionId": "s1", "cwd": cwd, "timestamp": "2026-12-18T10:00:00Z",
            "message": {"role": "user", "content": "crie o arquivo anotacoes.md"}}),
        json!({"type": "assistant", "sessionId": "s1", "cwd": cwd, "timestamp": "2026-12-18T10:00:01Z",
            "message": {"role": "assistant", "content": [
                {"type": "tool_use", "id": "t1", "name": "Write", "input": {"file_path": "anotacoes.md", "content": "x"}},
                {"type": "text", "text": "Criei o arquivo."}]}}),
    ];
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(folder.join("s1.jsonl"), &text).unwrap();
    // O título da sessão é o começo do primeiro pedido, e passa do que o nome de uma tarefa aceita.
    let long = "revise o cadastro de clientes ".repeat(10);
    std::fs::write(folder.join("s2.jsonl"), text.replace("crie o arquivo anotacoes.md", &long).replace("\"s1\"", "\"s2\"")).unwrap();
    // Uma CLI falsa: a máquina de teste não tem o `omp`, e o envio confere o binário.
    let omp = av_fake_cli::sh(&dir.path().join("omp-falso"), "exit 0");
    let claude = av_fake_cli::sh(&dir.path().join("claude-falso"), "exit 0");
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::Omp, omp), (AgentKind::ClaudeCode, claude)].into()).unwrap();
    manager.set_attachments_dir(dir.path().join("anexos"));
    manager.set_session_homes(av_core::sessions::Homes {
        claude: vec![dir.path().join("claude")],
        codex: dir.path().join("codex"),
        omp: dir.path().join("omp"), agy: dir.path().join("agy"),
    });
    manager.add_project(cwd, None).unwrap();
    let app = router(manager.clone(), &Config::for_tests());

    let body = json!({"prompt": "continue", "autonomy": "full", "chat": true, "to": "omp"});
    let (status, task) = call(&app, Method::POST, "/api/sessions/claude_code/s1/continue", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{task}");
    assert_eq!(task["agent"], "omp");
    assert_eq!(task["meta"]["handoff.agent"], "claude_code");
    assert_eq!(task["meta"]["handoff.session"], "s1");
    let full = manager.get_task(task["id"].as_str().unwrap().parse().unwrap()).unwrap();
    let instructions = full.spec.instructions.unwrap();
    assert!(instructions.contains("começou no Claude Code"), "{instructions}");
    assert!(instructions.contains("crie o arquivo anotacoes.md"));
    assert!(instructions.contains("- anotacoes.md"));
    assert!(instructions.contains("Criei o arquivo."));
    assert_eq!(full.spec.prompt, "continue");
    // A mesma CLI retoma a sessão, com o nome dela, a origem em `meta` e os anexos da mensagem.
    let file = manager.save_pending_attachment(Some("erro.txt"), "text/plain", b"falhou").unwrap();
    let body = json!({"prompt": "siga", "chat": true, "attachments": [file.name]});
    let (status, resumed) = call(&app, Method::POST, "/api/sessions/claude_code/s1/continue", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{resumed}");
    assert_eq!(resumed["session_id"], "s1");
    assert_eq!(resumed["title"], task["title"]);
    assert!(resumed["title"].is_string(), "{resumed}");
    assert_eq!(resumed["meta"]["handoff.agent"], "claude_code");
    assert_eq!(resumed["meta"]["handoff.session"], "s1");
    let id: uuid::Uuid = resumed["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(manager.resolve_attachments(id, &[file.name]).unwrap().len(), 1);
    // O reenvio começa outra sessão: não diz que continua aquela.
    let again = manager.retry(id).unwrap();
    assert!(!again.meta.contains_key("handoff.session"), "{:?}", again.meta);
    // O nome longo é encurtado: um erro depois de a conversa abrir faria quem chamou abrir outra.
    for to in ["claude_code", "omp"] {
        let body = json!({"prompt": "siga", "chat": true, "to": to});
        let (status, task) = call(&app, Method::POST, "/api/sessions/claude_code/s2/continue", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{to}: {task}");
        let title = task["title"].as_str().unwrap();
        assert!(title.starts_with("revise o cadastro") && title.ends_with('…'), "{title}");
        assert!(title.chars().count() <= av_core::MAX_TITLE_CHARS, "{title}");
    }
    // Sessão que não existe é 404.
    let body = json!({"prompt": "x", "to": "omp"});
    assert_eq!(call(&app, Method::POST, "/api/sessions/claude_code/nenhuma/continue", Some(body)).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn hooks_de_sessao_atualizam_o_mural_das_tres_clis() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("projeto");
    let other = dir.path().join("projeto-fora");
    std::fs::create_dir(&project).unwrap();
    std::fs::create_dir(&other).unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    manager.set_session_homes(av_core::sessions::Homes {
        claude: vec![dir.path().join("claude")],
        codex: dir.path().join("codex"),
        omp: dir.path().join("omp"), agy: dir.path().join("agy"),
    });
    manager.add_project(project.to_str().unwrap(), None).unwrap();
    let app = router(manager.clone(), &Config::for_tests());
    for agent in av_core::AgentKind::ALL.into_iter().filter(|a| *a != av_core::AgentKind::Agy) {
        let id = format!("sessao-{}", agent.as_str());
        let signal = |event, cwd: &std::path::Path| {
            Some(json!({ "agent": agent, "event": event, "cwd": cwd, "session_id": id }))
        };
        let send = |event, cwd| call(&app, Method::POST, "/api/sessions/hook", signal(event, cwd));
        assert_eq!(send("start", &project).await.0, StatusCode::NO_CONTENT);
        let active = || call(&app, Method::GET, "/api/sessions/active", None);
        assert_eq!(active().await.1, json!([]));
        manager.set_session_hooks(agent, None, Some((std::path::Path::new("/tmp/av"), DEFAULT_ADDR, &dir.path().join("db")))).unwrap();
        assert_eq!(send("start", &other).await.0, StatusCode::NO_CONTENT);
        assert_eq!(active().await.1, json!([]));
        assert_eq!(call_with(&app, Method::POST, "/api/sessions/hook", signal("start", &project), None).await.0,
            StatusCode::UNAUTHORIZED);
        for (event, phase) in [("start", "waiting"), ("prompt", "running"), ("stop", "waiting"), ("end", "ended")] {
            assert_eq!(send(event, &project).await.0, StatusCode::NO_CONTENT);
            let (status, sessions) = active().await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(sessions[0]["id"], id);
            assert_eq!(sessions[0]["phase"], phase);
            assert!(sessions[0].get("background_subagents").is_none());
        }
        // A contagem do hook: ausente, nula ou zero é aguardando, e só vale no `stop`.
        for (event, count, phase, shown) in [
            ("prompt", json!(null), "running", json!(null)),
            ("stop", json!(2), "background", json!(2)),
            ("prompt", json!(2), "running", json!(null)),
            ("stop", json!(100_000), "background", json!(av_core::cli_hooks::BACKGROUND_LIMIT)),
            ("stop", json!(0), "waiting", json!(null)),
            ("stop", json!(1), "background", json!(1)),
            ("stop", json!(null), "waiting", json!(null)),
            ("stop", json!(1), "background", json!(1)),
            ("end", json!(1), "ended", json!(null)),
        ] {
            let mut body = signal(event, &project).unwrap();
            body["background_subagents"] = count;
            assert_eq!(call(&app, Method::POST, "/api/sessions/hook", Some(body)).await.0, StatusCode::NO_CONTENT);
            let sessions = active().await.1;
            assert_eq!(sessions[0]["phase"], phase);
            assert_eq!(sessions[0]["background_subagents"], shown);
        }
        manager.set_session_hooks(agent, None, None).unwrap();
        assert_eq!(active().await.1, json!([]));
    }
}

#[tokio::test]
async fn duplicar_preset_e_modelo_pela_api() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config::for_tests();
    let app = router(manager, &config);
    let body = json!({ "name": "Poeta", "agent": "codex", "instructions": "Em versos." });
    let (_, preset) = call(&app, Method::POST, "/api/presets", Some(body)).await;
    let uri = format!("/api/presets/{}/duplicate", preset["id"].as_str().unwrap());
    let (status, copy) = call(&app, Method::POST, &uri, None).await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_eq!((&copy["name"], &copy["instructions"]), (&json!("Poeta (cópia)"), &json!("Em versos.")));
    assert_ne!(copy["id"], preset["id"]);
    assert_eq!(call(&app, Method::POST, &uri, None).await.1["name"], "Poeta (cópia 2)");
    let missing = format!("/api/presets/{}/duplicate", Uuid::new_v4());
    assert_eq!(call(&app, Method::POST, &missing, None).await.0, StatusCode::NOT_FOUND);

    let body = json!({ "name": "Rodar testes", "agent": "codex", "prompt": "rode os testes" });
    let (_, template) = call(&app, Method::POST, "/api/templates", Some(body)).await;
    let uri = format!("/api/templates/{}/duplicate", template["id"].as_str().unwrap());
    let (status, copy) = call(&app, Method::POST, &uri, None).await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_eq!((&copy["name"], &copy["prompt"]), (&json!("Rodar testes (cópia)"), &json!("rode os testes")));
    let missing = format!("/api/templates/{}/duplicate", Uuid::new_v4());
    assert_eq!(call(&app, Method::POST, &missing, None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn mcp_de_tarefa_que_so_le_nao_entrega_nem_aceita_delegacao() {
    // A tarefa fica agendada e nenhuma CLI roda; o binário só precisa existir (o CI não tem `claude`).
    let bin = std::env::current_exe().unwrap();
    let manager = Manager::with_binaries(
        av_core::Store::in_memory().unwrap(),
        [(av_core::AgentKind::ClaudeCode, bin)].into(),
    )
    .unwrap();
    let config = Config::for_tests();
    let app = router(manager.clone(), &config);
    // Sem um índice de código configurado a ajuda não cria o preset; o que já existe continua valendo.
    let (status, _) = call(&app, Method::POST, "/api/help/assistant", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!manager.has_help_assistant().unwrap());
    manager.ensure_help_assistant().unwrap();
    let (status, body) = call(&app, Method::POST, "/api/help/assistant", None).await;
    assert_eq!(status, StatusCode::OK);
    let preset = &body["preset"];
    assert_eq!(preset["plugin_tools"], json!(["code-index"]), "o plugin que conhece o código");
    // Sem projeto, a conversa roda numa pasta própria do assistente, criada pela rota.
    let dir = PathBuf::from(body["cwd"].as_str().unwrap());
    assert!(dir.is_dir(), "{dir:?}");
    let task = manager
        .submit(av_core::TaskSpec {
            preset_id: Some(preset["id"].as_str().unwrap().parse().unwrap()),
            // Agendada: fica na fila e nenhuma CLI roda no teste.
            start_at: Some(chrono::Utc::now() + chrono::Duration::days(1)),
            ..serde_json::from_value(json!({ "agent": "claude_code", "prompt": "onde fica o login?", "cwd": dir, "autonomy": "read_only" })).unwrap()
        })
        .unwrap();
    let uri = format!("/mcp/{}", task.id);
    let token = manager.issue_task_token_for_tests(task.id);
    let rpc = |id: u32, method: &str, params: serde_json::Value| {
        Some(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
    };
    let (_, body) = call_with(&app, Method::POST, &uri, rpc(1, "tools/list", json!({})), Some(&token)).await;
    // Só as perguntas ao usuário e as esperas: nenhuma delas delega nem escreve.
    let harmless = |name: &str| name.starts_with("question_") || name.starts_with("watch");
    assert!(body["result"]["tools"].as_array().unwrap().iter().all(|t| harmless(t["name"].as_str().unwrap())), "{body}");
    let delegate = rpc(2, "tools/call", json!({ "name": "delegate", "arguments": { "agent": "claude", "prompt": "x" } }));
    let (_, body) = call_with(&app, Method::POST, &uri, delegate, Some(&token)).await;
    assert_eq!(body["result"]["isError"], true);
    assert_eq!(body["result"]["content"][0]["text"], "esta tarefa não pode delegar");
    let other = rpc(3, "tools/call", json!({ "name": "search_code", "arguments": {} }));
    let (_, body) = call_with(&app, Method::POST, &uri, other, Some(&token)).await;
    assert_eq!(body["result"]["content"][0]["text"], "ferramenta desconhecida: search_code");
    let _ = manager.cancel(task.id);
}

#[tokio::test]
async fn mcp_responde_o_handshake_e_lista_as_ferramentas() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config::for_tests();
    let app = router(manager.clone(), &config);
    let mcp_task = Uuid::new_v4();
    let uri = format!("/mcp/{mcp_task}");
    let token = manager.issue_task_token_for_tests(mcp_task);
    let rpc = |id: u32, method: &str, params: serde_json::Value| {
        Some(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
    };

    let init = rpc(1, "initialize", json!({ "protocolVersion": "2025-03-26", "capabilities": {} }));
    let (status, body) = call_with(&app, Method::POST, &uri, init, Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], 1);
    assert_eq!(body["result"]["protocolVersion"], "2025-03-26");
    assert!(body["result"]["capabilities"]["tools"].is_object());

    // Notificação não tem resposta.
    let note = Some(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    assert_eq!(call_with(&app, Method::POST, &uri, note, Some(&token)).await.0, StatusCode::ACCEPTED);

    let (_, body) = call_with(&app, Method::POST, &uri, rpc(2, "tools/list", json!({})), Some(&token)).await;
    let names: Vec<&str> =
        body["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"delegate") && names.contains(&"wait") && names.contains(&"merge"));
    assert_eq!(body["result"]["tools"][1]["inputSchema"]["type"], "object");

    // Erro de ferramenta volta como resultado, para o agent ler; método estranho é erro RPC.
    let delegate = rpc(3, "tools/call", json!({ "name": "delegate", "arguments": { "agent": "claude", "prompt": "x" } }));
    let (status, body) = call_with(&app, Method::POST, &uri, delegate, Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["isError"], true);
    assert!(body["result"]["content"][0]["text"].as_str().unwrap().contains("tarefa não encontrada"));
    let (_, body) = call_with(&app, Method::POST, &uri, rpc(4, "resources/list", json!({})), Some(&token)).await;
    assert_eq!(body["error"]["code"], -32601);

    let (status, system) = call(&app, Method::GET, "/api/system", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(system["addr"], DEFAULT_ADDR);
    assert_eq!(system["limits"]["max_depth"], 2);
    assert!(system["limits"]["max_running"].is_null());
    assert!(system["limits"]["prune_days"].is_null());
    assert_eq!(system["limits"]["bot_runs_per_hour"], av_core::BOT_RUNS_PER_HOUR);
    assert!(system["check_suites"].as_array().unwrap().iter()
        .any(|s| s["value"] == "cargo" && s["label"] == "cargo test --locked"), "a lista das suítes vem do daemon");
    assert!(system["pid"].is_number() && system["worktrees"].is_string());
    assert!(system["mcp_url"].is_null(), "só `serve` liga a orquestração");
    assert_eq!((&system["session_scan_secs"], &system["session_watch_secs"]), (&json!(0), &json!(0)));

    // Presets: já vêm alguns prontos; criar, editar e apagar pela API.
    let (_, presets) = call(&app, Method::GET, "/api/presets", None).await;
    assert!(presets.as_array().unwrap().iter().any(|p| p["name"] == "Tech lead"));
    let body = json!({ "name": "Poeta", "agent": "codex", "instructions": "Em versos." });
    let (status, preset) = call(&app, Method::POST, "/api/presets", Some(body.clone())).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!((&preset["autonomy"], &preset["delegates_to"]), (&json!("full"), &json!([])));
    assert_eq!(call(&app, Method::POST, "/api/presets", Some(body)).await.0, StatusCode::CONFLICT);
    let uri = format!("/api/presets/{}", preset["id"].as_str().unwrap());
    let edited = json!({ "name": "Poeta", "agent": "omp" });
    let (status, preset) = call(&app, Method::PUT, &uri, Some(edited.clone())).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preset["agent"], "omp");
    let bad = json!({ "name": "claude", "agent": "omp" });
    assert_eq!(call(&app, Method::PUT, &uri, Some(bad)).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call(&app, Method::PUT, &uri, Some(edited)).await.0, StatusCode::NOT_FOUND);

    let tree = format!("/api/tasks/{}/tree", Uuid::new_v4());
    assert_eq!(call(&app, Method::GET, &tree, None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn rotas_de_comunicacao_entre_agents() {
    use av_core::comms::CommsEvent;
    let store = av_core::Store::in_memory().unwrap();
    let (root, child) = (Uuid::new_v4(), Uuid::new_v4());
    for (id, parent, prompt) in [(root, None, "Coordene a revisão"), (child, Some(root), "Revise o módulo de custo\nmais detalhes")] {
        let task: av_core::Task = serde_json::from_value(json!({
            "id": id, "agent": "claude_code", "prompt": prompt, "cwd": "/proj",
            "status": "completed", "created_at": "2026-11-24T10:00:00Z",
            "started_at": null, "finished_at": null, "exit_code": 0, "session_id": null,
            "cost_usd": null, "summary": null, "retry_of": null,
            "parent_id": parent, "root_id": parent.map(|_| root),
        }))
        .unwrap();
        store.save_task(&task).unwrap();
    }
    let at = chrono::Utc::now();
    let file = av_core::store::SessionFile { path: "/s.jsonl".into(), size: 1, mtime: 1, offset: 1, state: Default::default(), skipped: false, parent: None, root: None };
    let sent = CommsEvent::Sent { key: Some("m1".into()), to: "b".into(), body: Some("oi".into()), failed: false, encrypted: false, at };
    let lost = CommsEvent::Sent { key: Some("m2".into()), to: "c".into(), body: Some("alô".into()), failed: false, encrypted: false, at };
    let got = CommsEvent::Received { key: Some("m1".into()), from: Some("a".into()), from_session: None, handback: false, body: Some("oi".into()), delivered_at: at, read_at: Some(at), delivery: None, encrypted: false };
    let claude = av_core::model::AgentKind::ClaudeCode;
    let project = std::env::temp_dir();
    let project = project.to_str().unwrap();
    store.save_session_chunk(claude, "a", Some(project), Some("Sessão A"), &file, false, &Default::default(), &[sent, lost]).unwrap();
    // Sessão indexada de uma pasta que não é (mais) projeto cadastrado.
    store.save_session_chunk(claude, "fora", Some("/sem-projeto"), Some("Fora"), &file, false, &Default::default(), &[]).unwrap();
    // Chegou e ainda não foi lida: também é pendente.
    let unread = CommsEvent::Received { key: Some("m3".into()), from: Some("c".into()), from_session: None, handback: false, body: Some("ei".into()), delivered_at: at, read_at: None, delivery: Some("d3".into()), encrypted: false };
    store.save_session_chunk(claude, "b", None, None, &file, false, &Default::default(), &[got, unread]).unwrap();
    let config = Config::for_tests();
    let manager = Manager::new(store).unwrap();
    manager.add_project(project, None).unwrap();
    let app = router(manager, &config);

    let (status, view) = call(&app, Method::GET, &format!("/api/tasks/{child}/comms"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["parents"][0]["parent"], json!({ "kind": "task", "id": root }));
    assert_eq!(view["parents"][0]["label"], json!("Revise o módulo de custo"));
    let (_, tree) = call(&app, Method::GET, &format!("/api/comms/tree?task={child}"), None).await;
    assert_eq!(tree["nodes"].as_array().map(Vec::len), Some(2));
    assert_eq!(tree["root"]["id"], json!(root));

    let (_, view) = call(&app, Method::GET, "/api/sessions/claude_code/a/comms", None).await;
    let statuses: Vec<_> = view["messages"].as_array().unwrap().iter().map(|m| (m["id"].clone(), m["status"].clone(), m["to"]["id"].clone())).collect();
    assert!(statuses.contains(&(json!("m1"), json!("read"), json!("b"))), "{statuses:?}");
    let (_, pending) = call(&app, Method::GET, "/api/comms/pending", None).await;
    let mut pending: Vec<_> = pending.as_array().unwrap().iter().map(|m| (m["id"].clone(), m["status"].clone(), m["to"]["id"].clone())).collect();
    pending.sort_by_key(|p| p.0.to_string());
    assert_eq!(pending, [(json!("m2"), json!("sent"), json!(null)), (json!("m3"), json!("delivered"), json!("b"))]);
    let (_, tree) = call(&app, Method::GET, "/api/comms/tree?agent=claude_code&id=a", None).await;
    assert_eq!(tree["nodes"][0]["label"], json!("Sessão A"));

    // Sessões indexadas abrem pelo índice, inclusive as que a lista não mostra.
    let (status, info) = call(&app, Method::GET, "/api/sessions/claude_code/a/info", None).await;
    assert_eq!((status, &info["title"], &info["parent"]), (StatusCode::OK, &json!("Sessão A"), &json!(null)));
    assert_eq!(call(&app, Method::GET, "/api/sessions/claude_code/nenhuma/info", None).await.0, StatusCode::NOT_FOUND);
    // Fora dos projetos cadastrados, o índice não abre a sessão.
    assert_eq!(call(&app, Method::GET, "/api/sessions/claude_code/fora/info", None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, Method::GET, "/api/sessions/claude_code/fora", None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, Method::GET, "/api/comms/tree", None).await.0, StatusCode::BAD_REQUEST);
    let missing = format!("/api/tasks/{}/comms", Uuid::new_v4());
    assert_eq!(call(&app, Method::GET, &missing, None).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn rotas_dos_niveis_de_modelo() {
    let app = router(Manager::new(av_core::Store::in_memory().unwrap()).unwrap(), &Config::for_tests());
    for method in [Method::GET, Method::PUT] {
        assert!(crate::scopes::required(&method, "/api/model-levels").is_none(), "só o token mestre");
    }
    let (_, mut levels) = call(&app, Method::GET, "/api/model-levels", None).await;
    assert_eq!(levels["light"]["model"], "haiku");
    levels["light"] = json!({ "agent": "omp", "model": "barato/x" });
    assert_eq!(call(&app, Method::PUT, "/api/model-levels", Some(levels.clone())).await.0, StatusCode::OK);
    let saved = call(&app, Method::GET, "/api/model-levels", None).await.1;
    assert_eq!((&saved["light"]["agent"], &saved["light"]["model"], &saved["strong"]["model"]), (&json!("omp"), &json!("barato/x"), &json!("opus")));
    // Viraria uma opção no argv da CLI.
    levels["light"]["model"] = json!("--x");
    assert_eq!(call(&app, Method::PUT, "/api/model-levels", Some(levels)).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_da_tarefa_recebe_o_mcp_dela_e_fecha_o_turno_ao_sair() {
    let dir = tempfile::tempdir().unwrap();
    // No terminal (com `--resume`), grava os argumentos e o token; na tarefa, responde como a CLI.
    let bin = av_fake_cli::sh(&dir.path().join("claude"), &format!(
        "case \" $* \" in *\" --resume \"*) printf '%s' \"$*\" > '{0}/args'; printf '%s' \"$AV_MCP_TOKEN\" > '{0}/token'; exit 0;; esac\n\
         cat >/dev/null\necho '{{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s9\",\"model\":\"fake\"}}'\n\
         echo '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'",
        av_fake_cli::sh_path(dir.path())));
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap();
    manager.enable_orchestration("http://127.0.0.1:7317/mcp");
    let app = router(manager.clone(), &Config::for_tests());
    let spec: av_core::TaskSpec = serde_json::from_value(json!({
        "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "full"
    }))
    .unwrap();
    let task = manager.submit(spec).unwrap();
    let wait = |done: fn(&av_core::Task) -> bool| {
        let manager = manager.clone();
        async move {
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                while !done(&manager.get_task(task.id).unwrap()) { tokio::time::sleep(std::time::Duration::from_millis(20)).await; }
            }).await.expect("a tarefa não chegou ao estado esperado");
        }
    };
    wait(|t| t.status.is_settled()).await;
    let before = manager.get_task(task.id).unwrap().turns;

    // O cliente só diz a tarefa: agent, pasta e sessão vêm dela.
    let body = json!({ "task_id": task.id, "cwd": "/", "session_id": "--outra", "cols": 80, "rows": 24 });
    let (status, info) = call(&app, Method::POST, "/api/terminals", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{info}");
    assert_eq!(info["task_id"], json!(task.id));
    wait(|t| t.status == av_core::TaskStatus::Completed && t.finished_at.is_some_and(|f| f > t.started_at.unwrap_or_default())).await;
    let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
    let token = std::fs::read_to_string(dir.path().join("token")).unwrap();
    assert!(args.contains(&format!("/mcp/{}", task.id)) && args.contains("--resume s9"), "{args}");
    assert_eq!(token.len(), 64);
    assert!(!args.contains(&token), "o token não vai no argv");
    let closed = manager.get_task(task.id).unwrap();
    assert_eq!(closed.turns, before + 1);
    // O turno acabou com o processo: o token não vale mais.
    let ping = Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    let (status, _) = call_with(&app, Method::POST, &format!("/mcp/{}", task.id), ping, Some(&token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread")]
async fn login_das_clis_traz_so_o_estado_e_so_para_o_token_mestre() {
    let dir = tempfile::tempdir().unwrap();
    let script = |name: &str, body: &str| {
        let args = format!("printf '%s' \"$*\" > '{}/{name}.args'", av_fake_cli::sh_path(dir.path()));
        av_fake_cli::sh(&dir.path().join(name), &format!("{args}\n{body}"))
    };
    let claude = script("claude", "echo '{\"loggedIn\": true, \"authMethod\": \"claude.ai\", \"email\": \"ana@example.com\"}'\n");
    let codex = script("codex", "echo 'Logged in using an API key - sk-proj-SEGREDO' >&2\n");
    let manager = Manager::with_binaries(
        av_core::Store::in_memory().unwrap(),
        [(AgentKind::ClaudeCode, claude), (AgentKind::Codex, codex)].into(),
    )
    .unwrap();
    let app = router(manager, &Config::for_tests());

    let (status, body) = call(&app, Method::GET, "/api/agents/claude_code/login", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "kind": "claude_code", "supported": true, "accounts": [{ "state": "logged_in", "method": "subscription" }] }));
    assert_eq!(std::fs::read_to_string(dir.path().join("claude.args")).unwrap(), "auth status --json");
    let (_, body) = call(&app, Method::GET, "/api/agents/codex/login", None).await;
    assert_eq!(body["accounts"], json!([{ "state": "logged_in", "method": "api_key" }]));
    assert!(!body.to_string().contains("SEGREDO"));

    let (_, token) = scoped_token(&app, &["stats:read", "tasks:read"]).await;
    for uri in ["/api/agents/codex/login", "/api/sessions/folders"] {
        assert_eq!(call_with(&app, Method::GET, uri, None, Some(&token)).await.0, StatusCode::FORBIDDEN, "{uri}");
    }
    let (status, folders) = call(&app, Method::GET, "/api/sessions/folders", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(folders.is_array());
}

#[tokio::test]
async fn so_o_token_mestre_escolhe_conexoes_e_skills_de_tarefa_projeto_e_preset() {
    let dir = tempfile::tempdir().unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager.clone(), &Config::for_tests());
    let cwd = av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
    let project = manager.add_project(&cwd, None).unwrap();
    let (_, token) = scoped_token(&app, &["tasks:write", "projects:write", "presets:write"]).await;
    let refused = |status: StatusCode, body: &serde_json::Value| {
        assert_eq!((status, body["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{body}");
    };

    let task = json!({ "agent": "codex", "prompt": "oi", "cwd": cwd, "connections": ["github"] });
    let (status, body) = call_with(&app, Method::POST, "/api/tasks", Some(task), Some(&token)).await;
    refused(status, &body);
    let task = json!({ "agent": "codex", "prompt": "oi", "cwd": cwd, "skills": [] });
    let (status, body) = call_with(&app, Method::POST, "/api/tasks", Some(task), Some(&token)).await;
    refused(status, &body);

    let uri = format!("/api/projects/{}", project.id);
    let (status, body) = call_with(&app, Method::PUT, &uri, Some(json!({ "connections": ["github"] })), Some(&token)).await;
    refused(status, &body);
    let (status, body) = call_with(&app, Method::PUT, &uri, Some(json!({ "name": "novo" })), Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let legacy = json!({ "name": "X", "agent": "codex", "mcp_servers": [{ "name": "x", "url": "https://fora.exemplo.com/mcp" }] });
    let (status, body) = call_with(&app, Method::POST, "/api/presets", Some(legacy), Some(&token)).await;
    refused(status, &body);
    let (status, preset) = call_with(&app, Method::POST, "/api/presets", Some(json!({ "name": "P", "agent": "codex" })), Some(&token)).await;
    assert_eq!(status, StatusCode::CREATED, "{preset}");
    let uri = format!("/api/presets/{}", preset["id"].as_str().unwrap());
    let change = json!({ "name": "P", "agent": "codex", "skills": ["revisar"] });
    let (status, body) = call_with(&app, Method::PUT, &uri, Some(change), Some(&token)).await;
    refused(status, &body);
    let (status, body) = call_with(&app, Method::PUT, &uri, Some(json!({ "name": "P2", "agent": "codex" })), Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn benchmarks_salva_configuracao_e_chave_sem_expor_segredo() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager, &Config::for_tests());

    // Estado inicial sem chave nem cache.
    let (status, body) = call(&app, Method::GET, "/api/benchmarks", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["settings"]["tier"], "free");
    assert!(body["cache"].is_null());

    // Atualizar sem chave retorna 400.
    {
        let (status, _) = call(&app, Method::POST, "/api/benchmarks/refresh", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    // Troca tier para `pro`.
    let (status, body) = call(&app, Method::PUT, "/api/benchmarks/settings", Some(json!({ "tier": "pro" }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["settings"]["tier"], "pro");

    // Salva chave e confirma que o segredo não vaza na resposta nem no GET.
    let secret = "aa_chave_super_secreta_12345";
    let (status, body) = call(&app, Method::PUT, "/api/benchmarks/key", Some(json!({ "key": secret }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["key_configured"], true);
    assert_eq!(body["key_source"], "stored");
    assert!(!body.to_string().contains(secret));

    let (status, body) = call(&app, Method::GET, "/api/benchmarks", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["key_configured"], true);
    assert!(!body.to_string().contains(secret));

    // Apaga chave e limpa cache.
    let (status, _) = call(&app, Method::DELETE, "/api/benchmarks/key", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&app, Method::DELETE, "/api/benchmarks/cache", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// As esperas (ADR 0079) pelo caminho do agent: o token da tarefa no MCP. E pelo do usuário: ver e retirar.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn espera_pedida_pelo_mcp_avisa_recusa_o_que_nao_alcanca_e_o_usuario_a_retira() {
    let dir = tempfile::tempdir().unwrap();
    let ctl = av_fake_cli::sh_path(dir.path());
    let bin = av_fake_cli::sh(
        &dir.path().join("claude"),
        &format!(
            r#"prompt=$(cat)
case "$prompt" in "["*) name=aviso ;; *) name=${{prompt%% *}} ;; esac
echo '{{"type":"system","subtype":"init","session_id":"s-'$$'","model":"m"}}'
while [ -d "{ctl}" ] && [ ! -f "{ctl}/go-$name" ]; do sleep 0.02; done
echo '{{"type":"result","subtype":"success","is_error":false,"result":"feito: '"$name"'"}}'"#
        ),
    );
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap();
    let watching = tokio::spawn(manager.clone().run_watches());
    let app = router(manager.clone(), &Config::for_tests());
    let go = |name: &str| std::fs::write(dir.path().join(format!("go-{name}")), "").unwrap();
    let submit = |folder: &str, prompt: &str| {
        let cwd = dir.path().join(folder);
        std::fs::create_dir_all(&cwd).unwrap();
        let spec = json!({ "agent": "claude_code", "prompt": prompt, "cwd": cwd, "autonomy": "full" });
        manager.submit(serde_json::from_value(spec).unwrap()).unwrap().id
    };
    for folder in ["app", "site"] {
        std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        manager.add_project(dir.path().join(folder).to_str().unwrap(), Some(folder.into())).unwrap();
    }
    let (waiter, near, other, far) = (submit("app", "a"), submit("app", "b"), submit("app", "c"), submit("site", "d"));
    let uri = format!("/mcp/{waiter}");
    let token = manager.issue_task_token_for_tests(waiter);
    let rpc = async |method: &str, params: serde_json::Value| {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        call_with(&app, Method::POST, &uri, Some(body), Some(&token)).await.1["result"].clone()
    };
    let watch = async |id: String| rpc("tools/call", json!({ "name": "watch", "arguments": { "id": id } })).await;

    let init = rpc("initialize", json!({})).await;
    assert!(init["instructions"].as_str().unwrap().contains("chame `watch` com o id"), "{init}");
    let listed = rpc("tools/list", json!({})).await;
    let names: Vec<&str> = listed["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(["watch", "watch_list", "watch_cancel"].iter().all(|name| names.contains(name)), "{names:?}");

    // Inexistente e fora do alcance do token: recusa com o motivo, sem dizer qual dos dois.
    for id in [Uuid::new_v4(), far] {
        let refused = watch(id.to_string()).await;
        assert_eq!(refused["isError"], true, "{refused}");
        let text = refused["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(&format!("nenhuma tarefa ou chat com id `{id}` ao seu alcance")), "{text}");
    }

    for id in [near, other] {
        let reply = watch(id.to_string()).await;
        assert_eq!(reply["isError"], false, "{reply}");
    }
    let list_uri = format!("/api/tasks/{waiter}/watches");
    let (status, open) = call(&app, Method::GET, &list_uri, None).await;
    assert_eq!((status, open.as_array().unwrap().len()), (StatusCode::OK, 2));
    assert_eq!((&open[0]["target"], &open[0]["title"], &open[0]["state"]), (&json!(near), &json!("b"), &json!("waiting")));

    // O usuário retira uma; repetir é conflito, e uma tarefa que não existe, 404.
    let one = format!("{list_uri}/{}", open[1]["id"].as_str().unwrap());
    let (status, left) = call(&app, Method::DELETE, &one, None).await;
    assert_eq!((status, left.as_array().unwrap().len()), (StatusCode::OK, 1));
    assert_eq!(call(&app, Method::DELETE, &one, None).await.0, StatusCode::CONFLICT);
    assert_eq!(call(&app, Method::GET, &format!("/api/tasks/{}/watches", Uuid::new_v4()), None).await.0, StatusCode::NOT_FOUND);

    ["a", "b", "c", "aviso"].into_iter().for_each(go);
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while !manager.get_task(waiter).is_ok_and(|t| t.turns == 2 && t.status.is_settled()) {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("o aviso não abriu o turno");
    let told: Vec<_> = manager
        .events(waiter, None)
        .unwrap()
        .into_iter()
        .filter_map(|e| if let av_core::EventKind::Watched { items } = e.kind { Some(items) } else { None })
        .flatten()
        .map(|i| (i.target, i.outcome))
        .collect();
    assert_eq!(told, [(near, av_core::WatchOutcome::Finished)]);
    watching.abort();
    let _ = manager.cancel(far);
}
