//! "Executar no terminal" de ponta a ponta pela API: o shell do daemon roda o comando uma vez, na pasta pedida, e segue
//! vivo. A escolha do terminal é testada em `terminal/run/tests.rs`. Fica fora dos testes de unidade do daemon para rodar também no CI do Windows, com o PowerShell.

use std::time::{Duration, Instant};

use av_core::shell::{Shell, ShellKind};
use axum::Router;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let req = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "127.0.0.1:7317")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {}", av_daemon::TEST_TOKEN))
        .body(axum::body::Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test(flavor = "multi_thread")]
async fn roda_uma_vez_na_pasta_e_recusa_o_comando_ruim_e_a_pasta_desconhecida() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("loja de ação");
    let outside = dir.path().join("fora");
    std::fs::create_dir_all(project.join("sub")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let manager = av_core::Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = av_daemon::router(manager, &av_daemon::Config::for_tests());
    let (status, _) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project, "name": "loja" }))).await;
    assert_eq!(status, StatusCode::CREATED);

    let command = match Shell::current().kind {
        ShellKind::PowerShell => "Add-Content -Path vezes.txt -Value 'a \"b\"'\nAdd-Content -Path vezes.txt -Value 'fim'\n",
        ShellKind::Cmd => "(echo a \"b\"& echo fim)>> vezes.txt\n",
        ShellKind::Posix => "echo 'a \"b\"' >> vezes.txt\necho fim >> vezes.txt\n",
    };
    let open = |extra: Value| {
        let mut body = json!({ "cwd": project.join("sub"), "cols": 80, "rows": 24, "command": command });
        body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        call(&app, Method::POST, "/api/terminals/run", Some(body))
    };
    for (extra, expected) in [
        (json!({ "command": " \n" }), StatusCode::BAD_REQUEST),
        (json!({ "command": "echo \u{1b}[31m" }), StatusCode::BAD_REQUEST),
        (json!({ "cwd": outside }), StatusCode::FORBIDDEN),
        (json!({ "cwd": project.join("sumiu") }), StatusCode::FORBIDDEN),
    ] {
        let (status, body) = open(extra.clone()).await;
        assert_eq!(status, expected, "{extra} {body}");
    }
    assert_eq!(call(&app, Method::GET, "/api/terminals", None).await.1, json!([]), "uma recusa abriu um terminal");

    let (status, info) = open(json!({})).await;
    assert_eq!(status, StatusCode::CREATED, "{info}");
    assert!(info.get("command").is_none(), "{info}");
    let file = project.join("sub/vezes.txt");
    let read = || std::fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
    let deadline = Instant::now() + Duration::from_secs(60);
    while !read().contains("fim") {
        assert!(Instant::now() < deadline, "o comando não rodou: {:?}", read());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(read(), "a \"b\"\nfim\n");
    let (_, list) = call(&app, Method::GET, "/api/terminals", None).await;
    assert!(list[0]["exit_code"].is_null() && list[0].get("command").is_none(), "{list}");
    let id = info["id"].as_str().unwrap();
    assert_eq!(call(&app, Method::POST, &format!("/api/terminals/{id}/close"), None).await.0, StatusCode::NO_CONTENT);
}
