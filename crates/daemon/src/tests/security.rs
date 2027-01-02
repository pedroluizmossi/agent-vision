//! Token mestre, escopos, tokens externos, `Host` local, versão, saúde e desligamento.

use super::*;

#[test]
fn local_hosts() {
    let check = |h: &str| {
        let mut m = HeaderMap::new();
        m.insert(header::HOST, h.parse().unwrap());
        host_is_local(&m)
    };
    assert!(check("localhost:7317"));
    assert!(check("127.0.0.1:7317"));
    assert!(check("[::1]:7317"));
    assert!(check("localhost"));
    assert!(!check("evil.example:7317"));
    assert!(!check("localhost.evil.example"));
}

#[tokio::test]
async fn shutdown_pela_api_so_com_o_token_mestre_e_nunca_no_daemon_do_app() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let (app, _, stop, ..) = router_parts(manager.clone(), &Config::for_tests(), services_for(&manager, &Config::for_tests()), Default::default());
    let stop = stop.expect("aviso de parada");
    let (status, _) = call_with(&app, Method::POST, "/api/shutdown", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = call(&app, Method::POST, "/api/shutdown", None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    // O aviso fica guardado até o `serve` esperar por ele.
    tokio::time::timeout(std::time::Duration::from_secs(1), stop.notified()).await.expect("o serve seria avisado");

    let owned = Config { api_shutdown: false, ..Config::for_tests() };
    let (app, _, stop, ..) = router_parts(manager.clone(), &owned, services_for(&manager, &owned), Default::default());
    assert!(stop.is_none());
    let (status, body) = call(&app, Method::POST, "/api/shutdown", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body["error"].as_str().unwrap().contains("app"), "{body}");
}

#[tokio::test]
async fn a_recusa_do_axum_sai_no_json_das_outras() {
    let app = router(Manager::new(av_core::Store::in_memory().unwrap()).unwrap(), &Config::for_tests());
    for (method, uri, body, expected) in [
        (Method::GET, "/api/tasks?limit=abc", None, 400),
        (Method::GET, "/api/tasks/nao-e-uuid", None, 400),
        (Method::POST, "/api/projects", Some(json!({})), 422),
        (Method::POST, "/api/projects", Some(json!({ "path": "x".repeat(3 << 20) })), 413),
    ] {
        let (status, body) = call(&app, method, uri, body).await;
        assert_eq!(status.as_u16(), expected, "{uri}");
        assert!(body["error"].as_str().is_some_and(|e| !e.is_empty()), "{uri}: {body}");
    }
}

#[tokio::test]
async fn toda_resposta_traz_a_versao_do_daemon() {
    use tower::ServiceExt;
    let app = router(Manager::new(av_core::Store::in_memory().unwrap()).unwrap(), &Config::for_tests());
    // Até a recusa sem token: a CLI avisa da versão mesmo quando o token está errado.
    for uri in ["/api/health", "/api/tasks"] {
        let req = axum::http::Request::builder().uri(uri).header(header::HOST, "127.0.0.1:7317").body(axum::body::Body::empty()).unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.headers()[VERSION_HEADER], env!("CARGO_PKG_VERSION"), "{uri}");
    }
}

#[tokio::test]
async fn health_traz_tarefas_ouvintes_e_tamanho_do_banco() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config::for_tests();
    let app = router(manager.clone(), &config);
    let _listening = manager.subscribe();
    manager.note_bus_lag(3);
    let mut tally = av_core::formats::Tally::default();
    tally.line(Some("token_usage_v2".into()), &[]);
    tally.line(None, &[]);
    manager.note_formats(AgentKind::Codex, av_core::formats::FormatSource::Session, tally);
    let (status, body) = call(&app, Method::GET, "/api/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);
    assert_eq!(body["tasks"]["running"], 0);
    assert_eq!(body["tasks"]["queued"], 0);
    assert_eq!(body["subscribers"], 1);
    assert_eq!(body["bus_lagged"], 3);
    assert!(body["db_bytes"].as_u64().unwrap() > 0);
    assert!(body["uptime_secs"].is_number());
    assert_eq!(body["terminals"], 0);
    assert_eq!(body["unknown_lines"], 1);
    assert_eq!(body["formats"][0]["agent"], "codex");
    assert_eq!(body["formats"][0]["source"], "session");
    assert_eq!(body["formats"][0]["lines"], 2);
    assert_eq!(body["formats"][0]["unknown_types"][0]["name"], "token_usage_v2");
    let (_, system) = call(&app, Method::GET, "/api/system", None).await;
    assert_eq!(system["formats"][0]["unknown_lines"], 1);
}

#[tokio::test]
async fn toda_rota_exige_o_token_mestre_menos_a_saude() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config { allowed_origins: vec!["http://localhost:1420".into()], ..Config::for_tests() };
    let app = router(manager, &config);
    let unauthorized = (StatusCode::UNAUTHORIZED, json!({ "error": "credencial ausente ou inválida", "code": "unauthorized" }));
    assert_eq!(call_with(&app, Method::GET, "/api/tasks", None, None).await, unauthorized);
    assert_eq!(call_with(&app, Method::GET, "/api/tasks", None, Some("errado")).await, unauthorized);
    let quase = &TEST_TOKEN[..TEST_TOKEN.len() - 1];
    assert_eq!(call_with(&app, Method::GET, "/api/tasks", None, Some(quase)).await.0, StatusCode::UNAUTHORIZED);
    let terminal = json!({ "cwd": "/tmp", "agent": "" });
    assert_eq!(call_with(&app, Method::POST, "/api/terminals", Some(terminal), None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&app, Method::GET, "/api/tasks", None).await.0, StatusCode::OK);

    // A saúde é livre, mas sem o token só diz que está no ar.
    let (status, health) = call_with(&app, Method::GET, "/api/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(health, json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }));
    let (_, health) = call(&app, Method::GET, "/api/health", None).await;
    assert!(health["uptime_secs"].is_number() && health["tasks"].is_object(), "{health}");

    // Origem permitida não dispensa o token, e o token não dispensa a origem.
    use tower::ServiceExt;
    let request = |origin: &str, token: Option<&str>| {
        let mut req = Request::builder().uri("/api/tasks").header(header::HOST, "127.0.0.1:7317").header(header::ORIGIN, origin);
        if let Some(token) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        req.body(axum::body::Body::empty()).unwrap()
    };
    let status = |req: Request| async { app.clone().oneshot(req).await.unwrap().status() };
    assert_eq!(status(request("http://localhost:1420", None)).await, StatusCode::UNAUTHORIZED);
    assert_eq!(status(request("http://localhost:1420", Some(TEST_TOKEN))).await, StatusCode::OK);
    assert_eq!(status(request("https://example.com", Some(TEST_TOKEN))).await, StatusCode::FORBIDDEN);

    // O preflight do navegador passa sem credencial e libera o cabeçalho `Authorization`.
    let preflight = Request::builder()
        .method(Method::OPTIONS)
        .uri("/api/tasks")
        .header(header::HOST, "127.0.0.1:7317")
        .header(header::ORIGIN, "http://localhost:1420")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
        .body(axum::body::Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(preflight).await.unwrap();
    assert!(resp.status().is_success(), "{}", resp.status());
    let allowed = resp.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS].to_str().unwrap().to_ascii_lowercase();
    assert!(allowed.contains("authorization"), "{allowed}");

    // O token não aparece em `GET /api/system`.
    let (_, system) = call(&app, Method::GET, "/api/system", None).await;
    assert!(!system.to_string().contains(TEST_TOKEN));
}

#[tokio::test]
async fn mcp_so_aceita_o_token_da_propria_tarefa() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager.clone(), &Config::for_tests());
    let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
    let (token_a, token_b) = (manager.issue_task_token_for_tests(a), manager.issue_task_token_for_tests(b));
    let ping = || Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    let mcp = |id: Uuid| format!("/mcp/{id}");
    assert_eq!(call_with(&app, Method::POST, &mcp(a), ping(), Some(&token_a)).await.0, StatusCode::OK);
    assert_eq!(call_with(&app, Method::POST, &mcp(b), ping(), Some(&token_b)).await.0, StatusCode::OK);
    // O mestre não vale no MCP, nem o token de outra tarefa, nem nenhum.
    let recusado = |r: (StatusCode, serde_json::Value)| r.0 == StatusCode::UNAUTHORIZED && r.1["code"] == "unauthorized";
    assert!(recusado(call(&app, Method::POST, &mcp(a), ping()).await));
    assert!(recusado(call_with(&app, Method::POST, &mcp(b), ping(), Some(&token_a)).await));
    assert!(recusado(call_with(&app, Method::POST, &mcp(a), ping(), None).await));
    assert!(recusado(call_with(&app, Method::POST, "/mcp/nao-e-uuid", ping(), Some(&token_a)).await));
    // E o token da tarefa não abre o resto da API.
    assert!(recusado(call_with(&app, Method::GET, "/api/tasks", None, Some(&token_a)).await));
}

#[tokio::test]
async fn token_de_tarefa_terminada_e_recusado_no_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let seen = dir.path().join("token");
    let bin = av_fake_cli::sh(
        &dir.path().join("claude"),
        &format!(
            "read prompt\nprintf '%s' \"$AV_MCP_TOKEN\" > '{}'\necho '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'",
            av_fake_cli::sh_path(&seen)
        ),
    );
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap();
    manager.enable_orchestration("http://127.0.0.1:7317/mcp");
    let app = router(manager.clone(), &Config::for_tests());
    let spec: av_core::TaskSpec = serde_json::from_value(json!({
        "agent": "claude_code", "prompt": "oi", "cwd": dir.path(), "autonomy": "full"
    }))
    .unwrap();
    let task = manager.submit(spec).unwrap();
    let mut bus = manager.subscribe();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while !manager.get_task(task.id).unwrap().status.is_settled() {
            let _ = bus.recv().await;
        }
    })
    .await
    .expect("a tarefa não terminou");
    let token = std::fs::read_to_string(&seen).unwrap();
    assert_eq!(token.len(), 64);
    let ping = Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    let uri = format!("/mcp/{}", task.id);
    // O token some logo depois do fim do turno.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let (status, _) = call_with(&app, Method::POST, &uri, ping.clone(), Some(&token)).await;
        if status == StatusCode::UNAUTHORIZED {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "token da tarefa terminada ainda vale");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// Manda um pedido de upgrade cru e devolve o cabeçalho da resposta.
async fn ws_handshake(addr: SocketAddr, protocols: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut request = format!(
        "GET /api/ws HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n",
        addr.port()
    );
    if !protocols.is_empty() {
        request.push_str(&format!("Sec-WebSocket-Protocol: {protocols}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 4096];
    let mut read = 0;
    while !buf[..read].windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut buf[read..]).await.unwrap();
        assert!(n > 0, "conexão fechada: {}", String::from_utf8_lossy(&buf[..read]));
        read += n;
    }
    String::from_utf8_lossy(&buf[..read]).to_ascii_lowercase()
}

#[tokio::test]
async fn websocket_aceita_o_token_no_subprotocolo_e_responde_av_v1() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager, &Config::for_tests());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let ok = ws_handshake(addr, &format!("av.v1, av.token.{TEST_TOKEN}")).await;
    assert!(ok.starts_with("http/1.1 101"), "{ok}");
    assert!(ok.contains("sec-websocket-protocol: av.v1\r\n"), "{ok}");
    let sem = ws_handshake(addr, "av.v1").await;
    assert!(sem.starts_with("http/1.1 401"), "{sem}");
    let errado = ws_handshake(addr, "av.v1, av.token.errado").await;
    assert!(errado.starts_with("http/1.1 401"), "{errado}");
}

#[tokio::test]
async fn token_com_escopo_alcanca_so_as_rotas_do_escopo_e_revogado_da_401() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager, &Config::for_tests());
    let (id, token) = scoped_token(&app, &["tasks:read"]).await;
    assert!(token.starts_with("avt_") && token.len() == 68, "{token}");
    let with = |method: Method, uri: &'static str, body: Option<serde_json::Value>| {
        let (app, token) = (app.clone(), token.clone());
        async move { call_with(&app, method, uri, body, Some(&token)).await }
    };
    assert_eq!(with(Method::GET, "/api/tasks", None).await, (StatusCode::OK, json!([])));
    assert_eq!(with(Method::GET, "/api/tasks/counts", None).await.0, StatusCode::OK);
    let spec = json!({ "agent": "codex", "prompt": "oi", "cwd": "/tmp" });
    let (status, body) = with(Method::POST, "/api/tasks", Some(spec)).await;
    assert_eq!((status, &body["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{body}");
    assert!(body["error"].as_str().unwrap().contains("tasks:write"), "{body}");
    // Sem escopo para terminais, tokens nem sistema: só o mestre.
    for uri in ["/api/terminals", "/api/tokens", "/api/system", "/api/changes"] {
        let (status, body) = with(Method::GET, uri, None).await;
        assert_eq!((status, &body["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{uri}: {body}");
    }
    // A saúde responde, mas só o mínimo: o detalhe é do mestre.
    let (status, health) = with(Method::GET, "/api/health", None).await;
    assert_eq!((status, health), (StatusCode::OK, json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })));

    // A lista mostra o token sem o valor nem o hash.
    let (status, list) = call(&app, Method::GET, "/api/tokens", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!((&list[0]["id"], &list[0]["name"], &list[0]["scopes"]), (&json!(id), &json!("ci"), &json!(["tasks:read"])));
    assert!(list[0].get("hash").is_none() && list[0].get("token").is_none(), "{list}");
    assert!(!list.to_string().contains(&token[4..]));
    // O uso ficou marcado (gravado fora do pedido).
    for _ in 0..50 {
        if !call(&app, Method::GET, "/api/tokens", None).await.1[0]["last_used_at"].is_null() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(call(&app, Method::GET, "/api/tokens", None).await.1[0]["last_used_at"].is_string());

    // Validação na criação.
    let bad = |body: serde_json::Value| {
        let app = app.clone();
        async move { call(&app, Method::POST, "/api/tokens", Some(body)).await.0 }
    };
    assert_eq!(bad(json!({ "name": "x", "scopes": ["admin"] })).await, StatusCode::BAD_REQUEST);
    assert_eq!(bad(json!({ "name": " ", "scopes": ["tasks:read"] })).await, StatusCode::BAD_REQUEST);
    assert_eq!(bad(json!({ "name": "x".repeat(65), "scopes": ["tasks:read"] })).await, StatusCode::BAD_REQUEST);
    assert_eq!(bad(json!({ "name": "x", "scopes": [] })).await, StatusCode::BAD_REQUEST);

    // Revogado, o token deixa de valer; revogar de novo dá 404.
    let uri = format!("/api/tokens/{id}");
    assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NO_CONTENT);
    let (status, body) = with(Method::GET, "/api/tasks", None).await;
    assert_eq!((status, &body["code"]), (StatusCode::UNAUTHORIZED, &json!("unauthorized")));
    assert_eq!(call(&app, Method::DELETE, &uri, None).await.0, StatusCode::NOT_FOUND);
    // Um `avt_` qualquer também não vale.
    let fake = format!("avt_{}", "0".repeat(64));
    assert_eq!(call_with(&app, Method::GET, "/api/tasks", None, Some(&fake)).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn so_o_hash_do_token_fica_no_banco() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("agent-vision.db");
    let manager = Manager::open_with_limits(&db, av_core::Limits::default()).unwrap();
    let app = router(manager.clone(), &Config::for_tests());
    let (_, token) = scoped_token(&app, &["tasks:read", "events:read"]).await;
    assert_eq!(call_with(&app, Method::GET, "/api/tasks", None, Some(&token)).await.0, StatusCode::OK);
    drop(app);
    drop(manager);
    // Banco, WAL e o que mais houver na pasta: o valor não aparece em lugar nenhum; o hash, sim.
    let mut bytes = Vec::new();
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        bytes.extend(std::fs::read(entry.unwrap().path()).unwrap_or_default());
    }
    let contains = |needle: &str| bytes.windows(needle.len()).any(|w| w == needle.as_bytes());
    assert!(!contains(&token), "o valor do token foi gravado");
    assert!(!contains(&token[4..]), "o valor do token (sem o prefixo) foi gravado");
    assert!(contains(&routes::tokens::hash(&token)), "o hash do token não está no banco");
}

/// Os padrões de rota do código (o texto de cada `.route(...)` fora dos testes), como o teste de
/// `tests/docs.rs` os acha.
fn route_patterns() -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            // As rotas de servidores falsos dos testes não são do daemon.
            if path.file_stem().is_some_and(|n| n == "tests") {
                continue;
            }
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    let mut out = Vec::new();
    for file in files {
        // Sem CRLF (checkout do Windows de antes do `eol=lf`): a busca do fim é por `\n#[cfg(test)]\nmod `.
        let code = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
        let code = match code.find("\n#[cfg(test)]\nmod ") {
            Some(end) => &code[..end],
            None => &code[..],
        };
        for (i, _) in code.match_indices(".route(") {
            let rest = code[i + ".route(".len()..].trim_start();
            if let Some(text) = rest.strip_prefix('"')
                && let Some(end) = text.find('"')
            {
                out.push(text[..end].to_owned());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

#[tokio::test]
async fn toda_rota_da_tabela_existe_e_o_resto_e_so_do_mestre() {
    use tower::ServiceExt;
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager, &Config::for_tests());
    let patterns = route_patterns();
    assert!(patterns.len() > 50, "achei só {} rotas", patterns.len());
    let concrete = |pattern: &str| {
        pattern
            .split('/')
            .map(|seg| if seg.starts_with('{') { "00000000-0000-0000-0000-000000000001" } else { seg })
            .collect::<Vec<_>>()
            .join("/")
    };
    // Um plugin sem escopo nenhum descobre o que existe sem alcançar handler: rota que existe
    // responde 403 (a tabela nega), método que não existe 405.
    let mut registered = Vec::new();
    // As rotas da porta das máquinas (`machines/central.rs`) são de outro servidor: aqui não podem existir.
    let (machines, patterns): (Vec<_>, Vec<_>) = patterns.into_iter().partition(|p| p.starts_with("/machines/"));
    assert!(!machines.is_empty());
    for pattern in &machines {
        for method in [Method::GET, Method::POST] {
            assert_eq!(call(&app, method, pattern, None).await.0, StatusCode::NOT_FOUND, "{pattern}");
        }
    }
    for pattern in patterns.iter().filter(|p| !p.starts_with("/mcp/")) {
        for method in [Method::GET, Method::POST, Method::PUT, Method::DELETE] {
            let mut req = Request::builder().method(method.clone()).uri(concrete(pattern)).body(axum::body::Body::empty()).unwrap();
            req.extensions_mut().insert(scopes::Caller::Plugin {
                id: "sonda".into(),
                scopes: Vec::new(),
                max_autonomy: av_core::Autonomy::ReadOnly,
            });
            let status = app.clone().oneshot(req).await.unwrap().status();
            match status {
                StatusCode::FORBIDDEN => registered.push((method.as_str().to_owned(), pattern.clone())),
                StatusCode::METHOD_NOT_ALLOWED => {}
                StatusCode::OK if scopes::is_public(&method, pattern) => {}
                other => panic!("{method} {pattern}: {other} inesperado para um plugin sem escopo"),
            }
        }
    }
    for (method, pattern, scope) in scopes::ROUTES {
        assert!(
            registered.iter().any(|(m, p)| m == method && p == pattern),
            "{method} {pattern} ({scope}) está na tabela de escopos, mas não é uma rota do daemon"
        );
    }
    // Um token com todos os escopos recebe 403 em toda rota fora da tabela.
    let all: Vec<&str> = scopes::ALL.iter().map(|(name, _)| *name).collect();
    let (_, token) = scoped_token(&app, &all).await;
    let mut outside = 0;
    for (method, pattern) in &registered {
        let method: Method = method.parse().unwrap();
        if scopes::required(&method, pattern).is_some() {
            continue;
        }
        outside += 1;
        let (status, body) = call_with(&app, method.clone(), &concrete(pattern), None, Some(&token)).await;
        assert_eq!((status, &body["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{method} {pattern}: {body}");
    }
    assert!(outside > 30, "só {outside} rotas fora da tabela?");
}

#[tokio::test]
async fn websocket_do_barramento_pede_events_read() {
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager, &Config::for_tests());
    let (_, feed) = scoped_token(&app, &["events:read"]).await;
    let (_, reader) = scoped_token(&app, &["tasks:read"]).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let ok = ws_handshake(addr, &format!("av.v1, av.token.{feed}")).await;
    assert!(ok.starts_with("http/1.1 101"), "{ok}");
    let sem = ws_handshake(addr, &format!("av.v1, av.token.{reader}")).await;
    assert!(sem.starts_with("http/1.1 403"), "{sem}");
}

/// Abre `/api/ws` com `token` num servidor de verdade.
async fn open_bus(addr: std::net::SocketAddr, token: &str) -> tokio::net::TcpStream {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "GET /api/ws HTTP/1.1\r\nHost: {addr}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Protocol: av.v1, av.token.{token}\r\n\r\n"
    );
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(socket.read_u8().await.unwrap());
    }
    assert!(head.starts_with(b"HTTP/1.1 101"), "a conexão não abriu");
    socket
}

/// O que chega até `text` aparecer ou a conexão fechar (`true`).
async fn read_bus(socket: &mut tokio::net::TcpStream, text: &str) -> (String, bool) {
    use tokio::io::AsyncReadExt;
    let mut all = Vec::new();
    let read = async {
        loop {
            let mut buf = [0u8; 4096];
            match socket.read(&mut buf).await {
                Ok(0) | Err(_) => return true,
                Ok(n) => all.extend_from_slice(&buf[..n]),
            }
            if String::from_utf8_lossy(&all).contains(text) {
                return false;
            }
        }
    };
    let closed = tokio::time::timeout(std::time::Duration::from_secs(5), read).await.expect("nada chegou nem a conexão fechou");
    (String::from_utf8_lossy(&all).into_owned(), closed)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revogar_o_token_fecha_so_as_conexoes_dele() {
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = router(manager.clone(), &Config { addr, ..Config::for_tests() });
    let server = app.clone();
    tokio::spawn(async move { axum::serve(listener, server).await });
    let new = |name: &'static str| {
        let app = app.clone();
        async move {
            let (status, body) = call(&app, Method::POST, "/api/tokens", Some(json!({ "name": name, "scopes": ["events:read"] }))).await;
            assert_eq!(status, StatusCode::CREATED);
            (body["id"].as_str().unwrap().to_owned(), body["token"].as_str().unwrap().to_owned())
        }
    };
    let ((id, gone), (_, kept)) = (new("sai").await, new("fica").await);
    let (mut revoked, mut other, mut master) = (open_bus(addr, &gone).await, open_bus(addr, &kept).await, open_bus(addr, TEST_TOKEN).await);
    // As três já recebem antes de revogar.
    let dir = tempfile::tempdir().unwrap();
    let add = |name: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        manager.add_project(path.to_str().unwrap(), None).unwrap();
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    add("um");
    for socket in [&mut revoked, &mut other, &mut master] {
        assert!(!read_bus(socket, "projects_changed").await.1);
    }
    assert_eq!(call(&app, Method::DELETE, &format!("/api/tokens/{id}"), None).await.0, StatusCode::NO_CONTENT);
    add("dois");
    let (text, closed) = read_bus(&mut revoked, "projects_changed").await;
    assert!(closed, "o token revogado ainda recebe o barramento: {text}");
    for socket in [&mut other, &mut master] {
        assert!(!read_bus(socket, "projects_changed").await.1);
    }
}

#[tokio::test]
async fn os_logs_saem_so_com_o_token_mestre_e_so_os_arquivos_da_pasta() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config { db_path: dir.path().join("agent-vision.db"), ..Config::for_tests() };
    let app = router(Manager::new(av_core::Store::in_memory().unwrap()).unwrap(), &config);
    let (status, body) = call(&app, Method::GET, "/api/logs", None).await;
    assert_eq!((status, body["file"].as_str(), body["files"].as_array().map(Vec::len)), (StatusCode::OK, None, Some(0)), "ainda sem log: {body}");

    let logs = dir.path().join("logs");
    std::fs::create_dir(&logs).unwrap();
    std::fs::write(logs.join("app.log"), "2026-12-31T15:00:00Z  INFO av: abriu\n2026-12-31T15:00:01Z ERROR av: caiu a rede\n").unwrap();
    std::fs::write(logs.join("cef.log"), "[1:2:1231/150000.1:WARNING:gpu.cc:9] limite\n").unwrap();
    let (_, body) = call(&app, Method::GET, "/api/logs", None).await;
    assert_eq!(body["entries"].as_array().unwrap().len(), 2, "o Chromium só sai pelo nome: {body}");
    std::fs::write(logs.join("daemon.log"), "2026-12-31T15:00:00.5Z  WARN av: a tarefa falhou\n").unwrap();
    let (_, body) = call(&app, Method::GET, "/api/logs", None).await;
    assert_eq!(body["entries"][1]["text"], "a tarefa falhou", "o do daemon entra no meio do do app: {body}");
    let (_, body) = call(&app, Method::GET, "/api/logs?level=warn&q=REDE", None).await;
    assert_eq!(body["entries"][0]["text"], "caiu a rede", "{body}");
    let (_, body) = call(&app, Method::GET, "/api/logs?file=cef", None).await;
    assert_eq!((&body["entries"][0]["level"], &body["entries"][0]["at"]), (&json!("warn"), &json!(null)), "{body}");

    for bad in ["/api/logs?file=../token", "/api/logs?level=tudo"] {
        assert_eq!(call(&app, Method::GET, bad, None).await.0, StatusCode::BAD_REQUEST, "{bad}");
    }
    let secret = call(&app, Method::POST, "/api/tokens", Some(json!({ "name": "fora", "scopes": ["tasks:read"] }))).await.1["token"].as_str().unwrap().to_owned();
    assert_eq!(call_with(&app, Method::GET, "/api/logs", None, Some(&secret)).await.0, StatusCode::FORBIDDEN);
}

/// Só o usuário roda um comando do agent-vision, e a CLI nunca recebe o que era para nós (ADR 0125).
#[tokio::test]
async fn comando_da_conversa_e_so_do_mestre_e_nao_chega_a_cli() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("projeto");
    std::fs::create_dir_all(&folder).unwrap();
    git2::Repository::init(&folder).unwrap();
    std::fs::write(folder.join("novo.txt"), "mudança").unwrap();
    let cli = av_fake_cli::sh(&dir.path().join("claude"), "read prompt\necho '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}'");
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, cli)].into()).unwrap();
    manager.set_workflows_dir(dir.path().join("workflows"));
    let app = router(manager.clone(), &Config::for_tests());
    call(&app, Method::POST, "/api/projects", Some(json!({ "path": folder }))).await;
    let spec = |prompt: &str| json!({ "agent": "claude_code", "prompt": prompt, "cwd": folder, "chat": true, "autonomy": "read_only" });
    let (status, body) = call(&app, Method::POST, "/api/tasks", Some(spec("/av:fix o login"))).await;
    assert!(status == StatusCode::BAD_REQUEST && body["error"].as_str().unwrap().contains("já começou"), "{body}");

    let (_, chat) = call(&app, Method::POST, "/api/tasks", Some(spec("oi"))).await;
    let id: uuid::Uuid = chat["id"].as_str().unwrap().parse().unwrap();
    let uri = format!("/api/tasks/{id}/messages");
    for _ in 0..500 {
        if manager.get_task(id).unwrap().status.is_idle() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let (_, token) = scoped_token(&app, &["tasks:read", "tasks:write", "workflows:run"]).await;
    let (status, body) = call_with(&app, Method::POST, &uri, Some(json!({ "text": "/av:review" })), Some(&token)).await;
    assert_eq!((status, &body["code"]), (StatusCode::FORBIDDEN, &json!("forbidden")), "{body}");
    assert_eq!(call_with(&app, Method::GET, "/api/chat-commands", None, Some(&token)).await.0, StatusCode::FORBIDDEN);

    let (_, commands) = call(&app, Method::GET, &format!("/api/chat-commands?task={id}"), None).await;
    let names: Vec<&str> = commands.as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["av:fix", "av:optimize", "av:review"]);
    // O recusado e o desconhecido com o nosso prefixo não viram mensagem.
    for text in ["/av:fix o login", "/av:nada"] {
        let (status, body) = call(&app, Method::POST, &uri, Some(json!({ "text": text }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    assert_eq!(manager.get_task(id).unwrap().turns, 1);
    let (status, body) = call(&app, Method::POST, &uri, Some(json!({ "text": "/av:review o cache", "queue": true }))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let logged = manager.events(id, None).unwrap().into_iter().find_map(|e| match e.kind { av_core::EventKind::ChatCommand { command, text, run, .. } => Some((command, text, run.is_some())), _ => None });
    assert_eq!(logged, Some(("av:review".into(), "o cache".into(), true)));

    // Quem lê workflows não lê a conversa: o trecho que o comando levou só sai para o mestre.
    let source = "version: 3\nname: leva\ncommand: {name: leva, conversation: fala}\ninputs: [{id: fala, type: text, default: \"\"}]\nsteps:\n  - {id: ok, type: confirm, message: Segue?}\n";
    manager.create_workflow("leva", source).unwrap();
    for _ in 0..500 {
        if call(&app, Method::POST, &uri, Some(json!({ "text": "/av:leva" }))).await.0 == StatusCode::ACCEPTED {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let (_, reader) = scoped_token(&app, &["workflows:read"]).await;
    let (_, runs) = call_with(&app, Method::GET, "/api/workflow-runs", None, Some(&reader)).await;
    let run = runs.as_array().unwrap().iter().find(|run| run["workflow"] == "leva").unwrap_or_else(|| panic!("{runs}"));
    let detail = format!("/api/workflow-runs/{}", run["id"].as_str().unwrap());
    let (_, seen) = call_with(&app, Method::GET, &detail, None, Some(&reader)).await;
    assert!(run["inputs"].get("fala").is_none() && seen["run"]["inputs"].get("fala").is_none(), "{seen}");
    assert!(call(&app, Method::GET, &detail, None).await.1["run"]["inputs"]["fala"].as_str().unwrap().contains("Usuário: oi"));
}
