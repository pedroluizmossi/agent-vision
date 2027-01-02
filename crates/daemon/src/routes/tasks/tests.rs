use serde_json::json;

use crate::scopes::Caller;

/// Daemon com um projeto cadastrado e uma CLI que nunca roda (as tarefas ficam agendadas).
fn daemon(tmp: &std::path::Path) -> (axum::Router, av_core::Manager, std::path::PathBuf) {
    let projeto = tmp.join("projeto");
    std::fs::create_dir_all(&projeto).unwrap();
    std::fs::create_dir_all(tmp.join("fora")).unwrap();
    let bin = std::env::current_exe().unwrap();
    let manager = av_core::Manager::with_binaries(
        av_core::Store::in_memory().unwrap(),
        [(av_core::AgentKind::ClaudeCode, bin)].into(),
    )
    .unwrap();
    manager.add_project(projeto.to_str().unwrap(), None).unwrap();
    (crate::router(manager.clone(), &crate::Config::for_tests()), manager, projeto)
}

#[tokio::test]
async fn meta_de_bot_e_agendamento_so_o_daemon_grava() {
    use crate::plugins::bridge;
    let tmp = tempfile::tempdir().unwrap();
    let (app, _manager, projeto) = daemon(&tmp.path().canonicalize().unwrap());
    // Um plugin cujo id fosse `bot` também não grava `bot.*`: é o que liga a tarefa a uma sessão do terminal.
    for id in ["bot", "fluxo"] {
        let caller = Caller::Plugin {
            id: id.into(), name: "Plugin de teste".into(),
            scopes: vec!["tasks:read".into(), "tasks:write".into()],
            max_autonomy: av_core::Autonomy::Full,
        };
        // `assistant.*` é o que faz de uma tarefa a conversa do assistente (ADR 0039), e `orchestration.*`, a orquestração direta.
        for meta in [json!({ "bot.terminal": "x" }), json!({ "schedule.id": "x" }), json!({ "continuous.project": "x" }), json!({ "workflow-run.worktree": "x" }), json!({ "assistant.role": "conversation" }), json!({ "assistant.level": "full" }), json!({ "orchestration.role": "direct" })] {
            let body = json!({ "agent": "claude_code", "prompt": "x", "cwd": projeto, "autonomy": "full",
                "start_at": (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339(), "meta": meta });
            let params = json!({ "method": "POST", "path": "/api/tasks", "body": body });
            let r = bridge::call(app.clone(), caller.clone(), params, bridge::Limits::default()).await.unwrap();
            assert_eq!(r["status"], 403, "{id}: {r}");
        }
    }
}

#[tokio::test]
async fn plugin_tem_teto_de_autonomia_pasta_de_projeto_e_meta_no_namespace() {
    use crate::plugins::bridge;
    let tmp = tempfile::tempdir().unwrap();
    let (app, manager, projeto) = daemon(&tmp.path().canonicalize().unwrap());
    let caller = Caller::Plugin {
        id: "fluxo".into(), name: "Plugin de teste".into(),
        scopes: vec!["tasks:read".into(), "tasks:write".into()],
        max_autonomy: av_core::Autonomy::ReadOnly,
    };
    let api = |method: &str, path: String, body: serde_json::Value| {
        let (app, caller) = (app.clone(), caller.clone());
        let params = json!({ "method": method, "path": path, "body": body });
        async move { bridge::call(app, caller, params, bridge::Limits::default()).await.unwrap() }
    };
    let amanha = (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339();
    let spec = |autonomy: &str, cwd: &std::path::Path| {
        json!({ "agent": "claude_code", "prompt": "x", "cwd": cwd, "autonomy": autonomy, "start_at": amanha })
    };
    let recusa = |r: &serde_json::Value, trecho: &str| {
        assert_eq!(r["status"], 403, "{r}");
        assert_eq!(r["body"]["code"], "forbidden");
        assert!(r["body"]["error"].as_str().unwrap().contains(trecho), "{r}");
    };

    // Autonomia acima do teto e pasta fora de projeto: 403.
    recusa(&api("POST", "/api/tasks".into(), spec("full", &projeto)).await, "autonomia até read_only");
    recusa(&api("POST", "/api/tasks".into(), spec("read_only", &tmp.path().join("fora"))).await, "projeto cadastrado");
    let mut relativa = spec("read_only", &projeto);
    relativa["cwd"] = json!("projeto");
    recusa(&api("POST", "/api/tasks".into(), relativa).await, "projeto cadastrado");
    // Meta fora do namespace, ou a marca de origem: 403.
    for meta in [json!({ "outro.passo": "a" }), json!({ "fluxo.by": "eu" })] {
        let mut body = spec("read_only", &projeto);
        body["meta"] = meta;
        recusa(&api("POST", "/api/tasks".into(), body).await, "chave de meta");
    }

    // Dentro do teto: criada, com a marca de origem no namespace do plugin; a worktree é escolha dele.
    let mut body = spec("read_only", &projeto.join("."));
    body["meta"] = json!({ "fluxo.passo": "a" });
    let criada = api("POST", "/api/tasks".into(), body).await;
    assert_eq!(criada["status"], 201, "{criada}");
    assert_eq!(criada["body"]["meta"], json!({ "fluxo.by": "plugin", "fluxo.passo": "a" }));
    assert_eq!((&criada["body"]["origin"], &criada["body"]["origin_plugin"]), (&json!("plugin"), &json!("fluxo")));
    // Ele só manda partes dele, e o id é o de quem chama.
    let mut body = spec("read_only", &projeto);
    body["parts"] = json!([{ "type": "plugin", "plugin": "outro", "name": "Fluxo", "title": "Passo", "text": "a" }]);
    let com_parte = api("POST", "/api/tasks".into(), body.clone()).await;
    assert_eq!((&com_parte["status"], &com_parte["body"]["parts"][0]["plugin"]), (&json!(201), &json!("fluxo")), "{com_parte}");
    body["parts"] = json!([{ "type": "reference", "kind": "git", "label": "", "text": "Git" }]);
    recusa(&api("POST", "/api/tasks".into(), body).await, "só manda partes do tipo plugin");
    let id = criada["body"]["id"].as_str().unwrap().to_owned();
    for change in [json!({ "set": { "fluxo.by": "x" } }), json!({ "unset": ["fluxo.by"] })] {
        recusa(&api("PUT", format!("/api/tasks/{id}/meta"), change).await, "chave de meta");
    }
    let reenviada = api("POST", format!("/api/tasks/{id}/retry"), json!(null)).await;
    assert_eq!(reenviada["status"], 201, "{reenviada}");
    assert_eq!(reenviada["body"]["meta"]["fluxo.by"], "plugin");

    // Tarefa do usuário acima do teto: o plugin não reenvia nem continua.
    let alta = manager
        .submit(av_core::TaskSpec {
            autonomy: av_core::Autonomy::Full,
            ..serde_json::from_value(spec("full", &projeto)).unwrap()
        })
        .unwrap();
    recusa(&api("POST", format!("/api/tasks/{}/retry", alta.id), json!(null)).await, "autonomia até read_only");
    recusa(&api("POST", format!("/api/tasks/{}/messages", alta.id), json!({ "text": "oi" })).await, "autonomia até read_only");
    // Nem adianta a que o usuário agendou: começar agora também põe o agent para rodar.
    recusa(&api("POST", format!("/api/tasks/{}/start-now", alta.id), json!(null)).await, "autonomia até read_only");
    assert_eq!(manager.get_task(alta.id).unwrap().status, av_core::TaskStatus::Queued);
    // Fora de projeto, também não.
    let solta = manager.submit(serde_json::from_value(spec("read_only", &tmp.path().join("fora"))).unwrap()).unwrap();
    recusa(&api("POST", format!("/api/tasks/{}/retry", solta.id), json!(null)).await, "projeto cadastrado");
}

/// Só o token mestre fala pelo usuário: é o que libera o cadastro de serviços pela conversa (ADR 0082).
#[tokio::test]
async fn so_o_token_mestre_marca_o_pedido_como_do_usuario() {
    use crate::plugins::bridge;
    use tower::ServiceExt;
    let tmp = tempfile::tempdir().unwrap();
    let projeto = tmp.path().canonicalize().unwrap();
    let claude = av_fake_cli::sh(&projeto.join("claude"), "sleep 30");
    let manager = av_core::Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, claude)].into()).unwrap();
    manager.add_project(projeto.to_str().unwrap(), None).unwrap();
    let app = crate::router(manager.clone(), &crate::Config::for_tests());
    let http = |token: String, path: String, body: serde_json::Value| {
        let req = axum::http::Request::post(path)
            .header("host", "127.0.0.1:7317")
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        let app = app.clone();
        async move {
            let body = app.oneshot(req).await.unwrap().into_body();
            serde_json::from_slice::<serde_json::Value>(&axum::body::to_bytes(body, usize::MAX).await.unwrap()).unwrap()
        }
    };
    let plugin = |path: String, body: serde_json::Value| {
        let caller = Caller::Plugin { id: "fluxo".into(), name: "Plugin de teste".into(), scopes: vec!["tasks:write".into()], max_autonomy: av_core::Autonomy::Full };
        let params = json!({ "method": "POST", "path": path, "body": body });
        let app = app.clone();
        async move { bridge::call(app, caller, params, bridge::Limits::default()).await.unwrap()["body"].clone() }
    };
    let master = crate::TEST_TOKEN.to_owned();
    let created = http(master.clone(), "/api/tokens".into(), json!({ "name": "ci", "scopes": ["tasks:write"] })).await;
    let external = created["token"].as_str().unwrap().to_owned();

    let spec = json!({ "agent": "claude_code", "prompt": "x", "cwd": projeto, "autonomy": "full" });
    let mine = http(master.clone(), "/api/tasks".into(), spec.clone()).await;
    assert_eq!(mine["asked_by_user"], true, "{mine}");
    for other in [http(external.clone(), "/api/tasks".into(), spec.clone()).await, plugin("/api/tasks".into(), spec).await] {
        assert!(other["id"].is_string() && other["asked_by_user"].is_null(), "{other}");
    }
    // Na conversa do usuário, a mensagem de fora continua sendo de fora.
    let path = format!("/api/tasks/{}/messages", mine["id"].as_str().unwrap());
    let message = json!({ "text": "oi", "queue": true });
    http(master, path.clone(), message.clone()).await;
    http(external, path.clone(), message.clone()).await;
    let task = plugin(path, message).await;
    let from: Vec<bool> = task["queue"].as_array().unwrap().iter().map(|q| q["from_user"] == true).collect();
    assert_eq!(from, [true, false, false], "{task}");
    manager.cancel_all(None).unwrap();
}

/// Tirar ou reordenar uma mensagem da fila também é mexer na conversa: na do assistente e na orquestração direta, só o token mestre.
#[tokio::test]
async fn fila_da_orquestracao_direta_nao_se_mexe_de_fora() {
    use crate::plugins::bridge;
    use tower::ServiceExt;
    let tmp = tempfile::tempdir().unwrap();
    let projeto = tmp.path().canonicalize().unwrap();
    let claude = av_fake_cli::sh(&projeto.join("claude"), "sleep 30");
    let manager = av_core::Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, claude)].into()).unwrap();
    manager.add_project(projeto.to_str().unwrap(), None).unwrap();
    let app = crate::router(manager.clone(), &crate::Config::for_tests());
    let http = |token: String, method: &'static str, path: String, body: serde_json::Value| {
        let req = axum::http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", "127.0.0.1:7317")
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        let app = app.clone();
        async move {
            let response = app.oneshot(req).await.unwrap();
            let status = response.status().as_u16();
            let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
            (status, serde_json::from_slice::<serde_json::Value>(&body).unwrap_or_default())
        }
    };
    let master = crate::TEST_TOKEN.to_owned();
    let (_, created) = http(master.clone(), "POST", "/api/tokens".into(), json!({ "name": "ci", "scopes": ["tasks:write"] })).await;
    let external = created["token"].as_str().unwrap().to_owned();
    let spec = json!({ "agent": "claude_code", "prompt": "x", "cwd": projeto, "autonomy": "full", "meta": { "orchestration.role": "direct" } });
    let (status, task) = http(master.clone(), "POST", "/api/tasks".into(), spec).await;
    assert_eq!(status, 201, "{task}");
    let base = format!("/api/tasks/{}", task["id"].as_str().unwrap());
    let mut queue = serde_json::Value::Null;
    for text in ["primeira", "segunda"] {
        let (status, body) = http(master.clone(), "POST", format!("{base}/messages"), json!({ "text": text, "queue": true })).await;
        assert_eq!(status, 202, "{body}");
        queue = body["queue"].clone();
    }
    let last = queue[1]["id"].as_str().unwrap().to_owned();

    let (status, body) = http(external.clone(), "POST", format!("{base}/queue/{last}/move"), json!({ "to": 0 })).await;
    assert_eq!(status, 403, "{body}");
    let (status, body) = http(external, "DELETE", format!("{base}/queue/{last}"), json!(null)).await;
    assert_eq!(status, 403, "{body}");
    let caller = Caller::Plugin { id: "fluxo".into(), name: "Plugin de teste".into(), scopes: vec!["tasks:write".into()], max_autonomy: av_core::Autonomy::Full };
    for params in [
        json!({ "method": "POST", "path": format!("{base}/queue/{last}/move"), "body": { "to": 0 } }),
        json!({ "method": "DELETE", "path": format!("{base}/queue/{last}") }),
    ] {
        let reply = bridge::call(app.clone(), caller.clone(), params, bridge::Limits::default()).await.unwrap();
        assert_eq!(reply["status"], 403, "{reply}");
    }
    let (_, now) = http(master.clone(), "GET", base.clone(), json!(null)).await;
    assert_eq!(now["queue"], queue, "a fila do usuário mudou");
    // O mestre segue podendo.
    assert_eq!(http(master.clone(), "POST", format!("{base}/queue/{last}/move"), json!({ "to": 0 })).await.0, 200);
    assert_eq!(http(master, "DELETE", format!("{base}/queue/{last}"), json!(null)).await.0, 200);
    manager.cancel_all(None).unwrap();
}
