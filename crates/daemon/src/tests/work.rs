//! Trabalho planejado e work items dos provedores.

use super::*;

#[tokio::test]
async fn trabalho_continuo_grava_a_politica_e_so_o_token_mestre_alcanca() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let project = manager.add_project(dir.path().to_str().unwrap(), None).unwrap().id;
    manager.create_work_item(project, av_core::work::WorkKind::Task, av_core::work::WorkFields { title: "Antiga".into(), ..Default::default() }).unwrap();
    let app = router(manager, &Config::for_tests());
    let uri = format!("/api/projects/{project}/work/continuous");
    let (status, state) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{state}");
    assert_eq!((&state["policy"]["mode"], &state["policy"]["sources"], &state["clock"]), (&json!("off"), &json!(["local"]), &json!(false)));
    let (status, state) = call(&app, Method::PUT, &uri, Some(json!({ "mode": "simulate", "per_hour": 1, "since": "2020-01-01T00:00:00Z" }))).await;
    assert_eq!(status, StatusCode::OK, "{state}");
    assert_ne!(state["policy"]["since"], json!("2020-01-01T00:00:00Z"), "a data de início é do daemon");
    assert_eq!(state["decisions"][0]["reason"], json!("baseline"));
    assert_eq!(call(&app, Method::PUT, &uri, Some(json!({ "mode": "active", "per_hour": 0 }))).await.0, StatusCode::BAD_REQUEST);
    let missing = format!("/api/projects/{}/work/continuous", Uuid::new_v4());
    assert_eq!(call(&app, Method::GET, &missing, None).await.0, StatusCode::NOT_FOUND);
    let every: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
    let (_, token) = scoped_token(&app, &every).await;
    assert_eq!(call_with(&app, Method::GET, &uri, None, Some(&token)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call_with(&app, Method::PUT, &uri, Some(json!({ "mode": "active" })), Some(&token)).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn trabalho_planejado_salva_arvore_e_anexa_descendentes_atomicamente() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let project = manager.add_project(dir.path().to_str().unwrap(), None).unwrap();
    let app = router(manager, &Config::for_tests());
    let collection = format!("/api/projects/{}/work", project.id);

    let (status, body) = call(&app, Method::POST, &collection, Some(json!({
        "kind": "epic", "title": "Épico", "children": [
            {"kind": "feature", "title": "Válida"},
            {"kind": "feature", "title": "Inválida", "children": [{"kind": "task", "title": " "}]}
        ]
    }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(call(&app, Method::GET, &collection, None).await, (StatusCode::OK, json!([])));

    let (status, root) = call(&app, Method::POST, &collection, Some(json!({
        "kind": "epic", "title": "Épico", "children": [
            {"kind": "feature", "title": "Funcionalidade", "description": "Detalhes",
             "criteria": ["Conferir"], "children": [{"kind": "task", "title": "Tarefa"}]}
        ]
    }))).await;
    assert_eq!(status, StatusCode::OK, "{root}");
    assert_eq!(root["kind"], "epic");
    assert_eq!(root["title"], "Épico");
    assert!(root.get("children").is_none());
    let detail = format!("{collection}/{}", root["id"].as_str().unwrap());
    let (status, before) = call(&app, Method::GET, &collection, None).await;
    assert_eq!(status, StatusCode::OK, "{before}");
    let items = before.as_array().unwrap();
    assert_eq!(items.len(), 3, "{before}");
    let feature = items.iter().find(|item| item["kind"] == "feature").unwrap();
    let task = items.iter().find(|item| item["kind"] == "task").unwrap();
    assert_eq!(feature["parent_id"], root["id"]);
    assert_eq!(feature["description"], "Detalhes");
    assert_eq!(feature["criteria"], json!(["Conferir"]));
    assert_eq!(task["parent_id"], feature["id"]);
    assert_eq!(task["description"], "");
    assert_eq!(task["criteria"], json!([]));
    assert!(items.iter().all(|item| item["status"] == "open" && item["execution_id"].is_null()));

    let (status, body) = call(&app, Method::PUT, &detail, Some(json!({
        "title": "Edição recusada", "children": [
            {"kind": "feature", "title": "Válida"},
            {"kind": "task", "title": "Tarefa não é filha de épico"}
        ]
    }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(call(&app, Method::GET, &collection, None).await, (StatusCode::OK, before.clone()));

    let (status, updated) = call(&app, Method::PUT, &detail, Some(json!({
        "title": "Épico revisado", "children": [{"kind": "feature", "title": "Nova funcionalidade"}]
    }))).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["id"], root["id"]);
    assert_eq!(updated["title"], "Épico revisado");
    assert_eq!(updated["revision"], 2);
    let (status, after) = call(&app, Method::GET, &collection, None).await;
    assert_eq!(status, StatusCode::OK, "{after}");
    let items = after.as_array().unwrap();
    assert_eq!(items.len(), 4, "{after}");
    assert!(items.contains(feature) && items.contains(task));
    let child = items.iter().find(|item| item["title"] == "Nova funcionalidade").unwrap();
    assert_eq!(child["parent_id"], root["id"]);
}

#[tokio::test]
async fn trabalho_planejado_limita_descendentes_na_arvore_inteira() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let project = manager.add_project(dir.path().to_str().unwrap(), None).unwrap();
    let app = router(manager, &Config::for_tests());
    let collection = format!("/api/projects/{}/work", project.id);
    let plan = |tasks| json!({
        "kind": "epic", "title": "Épico", "children": [
            {"kind": "feature", "title": "Primeira", "children": vec![json!({"kind": "task", "title": "Tarefa"}); tasks]},
            {"kind": "feature", "title": "Segunda"}
        ]
    });
    let (status, body) = call(&app, Method::POST, &collection, Some(plan(99))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(call(&app, Method::GET, &collection, None).await, (StatusCode::OK, json!([])));

    let (status, root) = call(&app, Method::POST, &collection, Some(plan(98))).await;
    assert_eq!(status, StatusCode::OK, "{root}");
    let (status, items) = call(&app, Method::GET, &collection, None).await;
    assert_eq!(status, StatusCode::OK, "{items}");
    assert_eq!(items.as_array().unwrap().len(), 101);
}

#[tokio::test]
async fn estado_do_work_item_pelas_rotas_com_escopo() {
    let dir = tempfile::tempdir().unwrap();
    let manager = Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), av_core::Limits::default()).unwrap();
    let (app, sent) = app_with_network(&manager, &Config::for_tests(), |_, _, _| {
        ok(json!({ "data": { "repository": { "issueOrPullRequest": { "__typename": "Issue", "state": "OPEN" } } } }))
    });
    let closed = || sent.lock().unwrap().iter().filter(|(verb, url, _)| verb == "PATCH" && url == "https://api.github.com/repos/org/app/issues/7").count();
    let path = repo_com_remote(dir.path().join("app"), "https://github.com/org/app.git");
    let project = manager.add_project(path.to_str().unwrap(), None).unwrap();
    let states = format!("/api/projects/{}/work-items/7/states?provider=github", project.id);
    let state = format!("/api/projects/{}/work-items/7/state", project.id);
    let close = json!({ "provider": "github", "state": "closed" });

    let (_, reader) = scoped_token(&app, &["work_items:read"]).await;
    let (status, body) = call_with(&app, Method::GET, &states, None, Some(&reader)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!([{ "id": "open", "label": "Open", "current": true }, { "id": "closed", "label": "Closed", "current": false }]));
    let (status, body) = call_with(&app, Method::POST, &state, Some(close.clone()), Some(&reader)).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{body}");
    assert_eq!(closed(), 0);

    let (_, writer) = scoped_token(&app, &["work_items:write"]).await;
    assert_eq!(call_with(&app, Method::GET, &states, None, Some(&writer)).await.0, StatusCode::FORBIDDEN);
    let (status, body) = call_with(&app, Method::POST, &state, Some(close), Some(&writer)).await;
    assert_eq!((status, body), (StatusCode::OK, json!({ "ok": true })));
    assert_eq!(closed(), 1);
    // Estado fora da lista, fonte sem configuração e item fora do formato.
    let bad = json!({ "provider": "github", "state": "merged" });
    assert_eq!(call(&app, Method::POST, &state, Some(bad)).await.0, StatusCode::BAD_REQUEST);
    let jira = json!({ "provider": "jira", "state": "Done" });
    assert_eq!(call(&app, Method::POST, &state, Some(jira)).await.0, StatusCode::BAD_REQUEST);
    let uri = format!("/api/projects/{}/work-items/PROJ-1/states?provider=github", project.id);
    assert_eq!(call(&app, Method::GET, &uri, None).await.0, StatusCode::NOT_FOUND);
    let uri = format!("/api/projects/{}/work-items/7/states?provider=Jira!", project.id);
    assert_eq!(call(&app, Method::GET, &uri, None).await.0, StatusCode::BAD_REQUEST);

    // A lista dos escopos vem do daemon, só para o mestre.
    let (status, scopes) = call(&app, Method::GET, "/api/scopes", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(scopes.as_array().unwrap().len(), scopes::ALL.len());
    assert_eq!(scopes[0]["name"], scopes::ALL[0].0);
    assert!(scopes[0]["description"].is_string());
    assert_eq!(call_with(&app, Method::GET, "/api/scopes", None, Some(&writer)).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn imagem_do_work_item_so_com_o_token_mestre() {
    let dir = tempfile::tempdir().unwrap();
    let guid = "1ab2c3d4-0000-4000-8000-00000000000f";
    let url = format!("https://dev.azure.com/acme/_apis/wit/attachments/{guid}");
    let manager = Manager::with_limits(av_core::Store::in_memory().unwrap(), Default::default(), av_core::Limits::default()).unwrap();
    let text = format!("<img src={url}><img src=https://127.0.0.1/interno.png>");
    let (app, _) = app_with_network(&manager, &Config::for_tests(), move |_, url, _| {
        if url.contains("/attachments/") {
            (200, b"GIF89a...".to_vec())
        } else if url.contains("/comments") {
            ok(json!({ "comments": [] }))
        } else {
            ok(json!({ "id": 7, "fields": { "System.Title": "x", "System.Description": text } }))
        }
    });
    let path = repo_com_remote(dir.path().join("app"), "https://dev.azure.com/acme/Loja/_git/app");
    let project = manager.add_project(path.to_str().unwrap(), None).unwrap();
    let uri = |url: &str| format!("/api/projects/{}/work-items/7/image?provider=azure_devops&url={url}", project.id);

    let request = axum::http::Request::get(uri(&url))
        .header("host", "127.0.0.1:7317")
        .header("authorization", format!("Bearer {TEST_TOKEN}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = tower::ServiceExt::oneshot(app.clone(), request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "image/gif");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(response.headers()["content-security-policy"], crate::routes::FILE_CSP);
    assert_eq!(response.headers()["cache-control"], "private, max-age=3600");
    assert_eq!(axum::body::to_bytes(response.into_body(), 1024).await.unwrap().as_ref(), b"GIF89a...");

    // Fora do item nada é buscado; no item, endereço interno é recusado.
    assert_eq!(call(&app, Method::GET, &uri("https://e.example/a.png"), None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::GET, &uri("https://127.0.0.1/interno.png"), None).await.0, StatusCode::BAD_GATEWAY);
    let all: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
    let (_, scoped) = scoped_token(&app, &all).await;
    assert_eq!(call_with(&app, Method::GET, &uri(&url), None, Some(&scoped)).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn trazer_item_da_fonte_cria_o_vinculo_e_nao_escreve_nela() {
    let dir = tempfile::tempdir().unwrap();
    let store = av_core::Store::in_memory().unwrap();
    let task = uuid::Uuid::new_v4();
    let old: av_core::Task = serde_json::from_value(json!({
        "id": task, "agent": "codex", "prompt": "p", "cwd": dir.path().join("app"), "role": null, "model": null,
        "effort": null, "autonomy": "full", "isolated": false, "source": null, "status": "completed",
        "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": 0,
        "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
    })).unwrap();
    store.save_task(&old).unwrap();
    let manager = Manager::with_limits(store, Default::default(), av_core::Limits::default()).unwrap();
    let (app, sent) = app_with_network(&manager, &Config::for_tests(), |_, _, body| match body["variables"]["number"].as_u64() {
        Some(404) => ok(json!({ "data": { "repository": { "issueOrPullRequest": null } }, "errors": [{ "type": "NOT_FOUND", "message": "x" }] })),
        Some(500) => (502, Vec::new()),
        number => ok(json!({ "data": { "repository": { "issueOrPullRequest": { "__typename": "Issue", "number": number, "title": "Login quebra",
            "body": "A tela fica branca", "state": "OPEN", "url": format!("https://github.com/org/app/issues/{}", number.unwrap_or_default()) } } } })),
    });
    let path = repo_com_remote(dir.path().join("app"), "https://github.com/org/app.git");
    let project = manager.add_project(path.to_str().unwrap(), None).unwrap().id;
    let work = format!("/api/projects/{project}/work");
    let import = format!("{work}/import");
    let body = |item: &str| json!({ "provider": "github", "item": item, "kind": "task" });

    let (status, item) = call(&app, Method::POST, &import, Some(body("#7"))).await;
    assert_eq!(status, StatusCode::OK, "{item}");
    assert_eq!((&item["title"], &item["description"], &item["criteria"], &item["status"]),
        (&json!("Login quebra"), &json!("A tela fica branca"), &json!([]), &json!("open")));
    let id = item["id"].as_str().unwrap();
    let external = format!("{work}/{id}/external");
    let (_, link) = call(&app, Method::GET, &external, None).await;
    assert_eq!((&link["item"], &link["remote_state"]), (&json!("7"), &json!("open")));
    let (_, overview) = call(&app, Method::GET, "/api/work", None).await;
    assert_eq!(overview["links"], json!([{ "item_id": id, "provider": "github", "item": "7", "url": "https://github.com/org/app/issues/7" }]));

    // Uma tarefa que já existe, vinculada depois: o título e o endereço vêm da fonte.
    let source = format!("/api/tasks/{task}/source");
    let forged = json!({ "provider": "github", "id": "7", "title": "forjado", "url": "https://mal.example" });
    let (status, linked) = call(&app, Method::PUT, &source, Some(forged.clone())).await;
    assert_eq!(status, StatusCode::OK, "{linked}");
    assert_eq!(linked["source"], json!({ "provider": "github", "id": "7", "title": "Login quebra", "url": "https://github.com/org/app/issues/7" }));
    assert_eq!(call(&app, Method::PUT, &source, Some(json!({ "provider": "github", "id": "404" }))).await.0, StatusCode::NOT_FOUND);
    assert_eq!(manager.get_task(task).unwrap().spec.source.unwrap().id, "7");
    // PRs e issues da conversa: o provedor que falha não impede o vínculo, e só o token mestre mexe.
    let links = format!("/api/tasks/{task}/links");
    let link = |url: &str, linked: bool| Some(json!({ "url": url, "linked": linked }));
    let (status, with) = call(&app, Method::PUT, &links, link("https://github.com/outra/lib/pull/42", true)).await;
    assert_eq!((status, &with["links"][0]["number"], &with["links"][0]["origin"]), (StatusCode::OK, &json!(42), &json!("added")), "{with}");
    assert_eq!(call(&app, Method::PUT, &links, link("https://github.com/outra/lib", true)).await.0, StatusCode::BAD_REQUEST);
    let (_, without) = call(&app, Method::PUT, &links, link("https://github.com/outra/lib/pull/42", false)).await;
    assert_eq!(without["links"][0]["hidden"], json!(true), "{without}");
    assert_eq!(call(&app, Method::POST, &format!("{links}/refresh"), None).await.0, StatusCode::OK);
    let (_, token) = scoped_token(&app, &["tasks:read", "tasks:write"]).await;
    assert_eq!(call_with(&app, Method::PUT, &links, link("https://github.com/outra/lib/pull/42", true), Some(&token)).await.0, StatusCode::FORBIDDEN);
    // O texto do pull request: sem PR nem worktree não há o que revisar, e só o token mestre o lê e troca.
    let words = format!("/api/tasks/{task}/pull/text");
    let change = Some(json!({ "title": "x", "seen": { "title": "", "body": "" } }));
    assert_eq!(call(&app, Method::GET, &words, None).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call(&app, Method::PUT, &words, change.clone()).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(call_with(&app, Method::GET, &words, None, Some(&token)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call_with(&app, Method::PUT, &words, change, Some(&token)).await.0, StatusCode::FORBIDDEN);
    // Referências: promover uma troca de lugar com a origem, e a lista não repete.
    let related = format!("/api/tasks/{task}/related");
    for _ in 0..2 {
        let (status, with) = call(&app, Method::POST, &related, Some(json!({ "provider": "github", "id": "8" }))).await;
        assert_eq!((status, with["related"].as_array().map(Vec::len)), (StatusCode::OK, Some(1)), "{with}");
    }
    manager.mark_commented(task, &manager.get_task(task).unwrap().spec.source.unwrap()).unwrap();
    assert!(manager.get_task(task).unwrap().commented_at.is_some());
    let (_, swapped) = call(&app, Method::PUT, &source, Some(json!({ "provider": "github", "id": "8" }))).await;
    assert_eq!((&swapped["source"]["id"], &swapped["related"][0]["id"]), (&json!("8"), &json!("7")));
    assert!(swapped.get("commented_at").is_none());
    let (_, without) = call(&app, Method::DELETE, &format!("{related}?provider=github&id=7"), None).await;
    assert!(without.get("related").is_none(), "{without}");
    assert_eq!(call(&app, Method::PUT, &source, Some(json!({ "provider": "github", "id": "7" }))).await.0, StatusCode::OK);
    let (_, limited) = scoped_token(&app, &scopes::ALL.iter().map(|(name, _)| *name).collect::<Vec<_>>()).await;
    assert_eq!(call_with(&app, Method::PUT, &source, Some(forged), Some(&limited)).await.0, StatusCode::FORBIDDEN);
    let (status, unlinked) = call(&app, Method::DELETE, &source, None).await;
    assert_eq!((status, &unlinked["source"]), (StatusCode::OK, &json!(null)));
    // Concluir e reabrir não mexem no estado.
    let close = format!("/api/tasks/{task}/close");
    let (status, closed) = call(&app, Method::POST, &close, Some(json!({ "closed": true }))).await;
    assert_eq!((status, &closed["status"]), (StatusCode::OK, &json!("completed")));
    assert!(closed["closed_at"].is_string());
    let (_, reopened) = call(&app, Method::POST, &close, Some(json!({ "closed": false }))).await;
    assert!(reopened.get("closed_at").is_none());

    // Repetido, por trazer ou por vincular outro item.
    let (status, again) = call(&app, Method::POST, &import, Some(body("7"))).await;
    assert_eq!((status, &again["code"]), (StatusCode::CONFLICT, &json!("conflict")), "{again}");
    let (_, other) = call(&app, Method::POST, &work, Some(json!({ "kind": "task", "title": "Outro" }))).await;
    let other = format!("{work}/{}/external", other["id"].as_str().unwrap());
    let bind = json!({ "provider": "github", "item": "7" });
    assert_eq!(call(&app, Method::PUT, &other, Some(bind.clone())).await.0, StatusCode::CONFLICT);
    assert_eq!(call(&app, Method::PUT, &external, Some(bind)).await.0, StatusCode::OK);

    // Erros da fonte e do plano.
    assert_eq!(call(&app, Method::POST, &import, Some(body("404"))).await.0, StatusCode::NOT_FOUND);
    assert_eq!(call(&app, Method::POST, &import, Some(body("500"))).await.0, StatusCode::BAD_GATEWAY);
    let mut orphan = body("8");
    orphan["parent_id"] = json!(id);
    assert_eq!(call(&app, Method::POST, &import, Some(orphan)).await.0, StatusCode::BAD_REQUEST);
    let missing = format!("/api/projects/{}/work/import", uuid::Uuid::new_v4());
    assert_eq!(call(&app, Method::POST, &missing, Some(body("8"))).await.0, StatusCode::NOT_FOUND);
    assert_eq!(manager.work_items(project).unwrap().len(), 2);
    assert!(sent.lock().unwrap().iter().all(|(_, url, _)| url.ends_with("/graphql")), "nada é escrito na fonte");

    // O plano é só do token mestre; as colunas da fonte, de quem lê os work items.
    let every: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
    let (_, token) = scoped_token(&app, &every).await;
    for (method, uri) in [(Method::GET, "/api/work"), (Method::GET, &work), (Method::POST, &import), (Method::GET, &external)] {
        let sent = (method == Method::POST).then(|| body("9"));
        assert_eq!(call_with(&app, method, uri, sent, Some(&token)).await.0, StatusCode::FORBIDDEN, "{uri}");
    }
    let columns = format!("/api/projects/{project}/work-item-columns?provider=github");
    let (_, reader) = scoped_token(&app, &["work_items:read"]).await;
    assert_eq!(call_with(&app, Method::GET, &columns, None, Some(&reader)).await, (StatusCode::OK, json!([])));
    let (_, writer) = scoped_token(&app, &["work_items:write"]).await;
    assert_eq!(call_with(&app, Method::GET, &columns, None, Some(&writer)).await.0, StatusCode::FORBIDDEN);
    let azure = format!("/api/projects/{project}/work-item-columns?provider=azure_devops");
    assert_eq!(call(&app, Method::GET, &azure, None).await.0, StatusCode::BAD_REQUEST);
}
