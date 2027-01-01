//! Serviços: processos, saúde, preparação, sugestões e a configuração com IA.

use super::*;

#[cfg(unix)]
async fn wait_service(app: &Router, id: &str, status: &str) -> serde_json::Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let (_, body) = call(app, Method::GET, &format!("/api/services/{id}"), None).await;
        if body["status"] == status {
            return body;
        }
        assert!(std::time::Instant::now() < deadline, "serviço não chegou a {status}: {body}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

#[cfg(unix)]
async fn wait_pid_file(path: &std::path::Path) -> i32 {
    for _ in 0..300 {
        if let Some(pid) = std::fs::read_to_string(path).ok().and_then(|t| t.trim().parse().ok()) {
            return pid;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("o serviço não gravou {}", path.display());
}

#[cfg(unix)]
fn alive(pid: i32) -> bool {
    // SAFETY: sinal 0 só confere se o processo existe.
    unsafe { libc::kill(pid, 0) == 0 }
}

// Só no Unix: os comandos dos serviços são sh POSIX (e o teste sinaliza o grupo), e o shell do daemon é um
// só por processo (no Windows, o PowerShell); o Windows tem os próprios em `tests/shell_windows.rs`.
#[cfg(unix)]
#[tokio::test]
async fn servicos_rodam_param_pelo_grupo_e_reiniciam() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("projeto");
    std::fs::create_dir_all(project.join("api")).unwrap();
    std::fs::write(project.join(".env"), "# ambiente\nFOO=arquivo\nBAR=\"arquivo\"\n").unwrap();
    std::os::unix::fs::symlink(dir.path(), project.join("fora")).unwrap();
    let project = av_core::paths::canonicalize(project).unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config { service_stop_secs: 1, ..Config::for_tests() };
    let services = services_for(&manager, &config);
    let app = router_parts(manager.clone(), &config, services.clone(), plugins::host::HostOptions::default()).0;
    let (_, created) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project }))).await;
    let project_id = created["id"].as_str().unwrap().to_owned();
    let list_uri = format!("/api/projects/{project_id}/services");
    let mut bus = manager.subscribe();
    let create = |body: serde_json::Value| {
        let (app, uri) = (app.clone(), list_uri.clone());
        async move {
            let (status, body) = call(&app, Method::POST, &uri, Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{body}");
            body["id"].as_str().unwrap().to_owned()
        }
    };
    let action = |id: &str, what: &str| {
        let (app, uri) = (app.clone(), format!("/api/services/{id}/{what}"));
        async move { call(&app, Method::POST, &uri, None).await }
    };

    // Termina sozinho: `exited` com o código, o ambiente do arquivo sob o da configuração e a pasta.
    let body = json!({
        "name": "Eco", "command": "echo \"$FOO-$BAR\"; pwd; exit 3", "cwd": "api",
        "env_file": ".env", "env": { "BAR": "config" }
    });
    let (status, eco) = call(&app, Method::POST, &list_uri, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{eco}");
    assert_eq!((&eco["status"], &eco["pid"], &eco["exit_code"], &eco["started_at"]), (&json!("stopped"), &json!(null), &json!(null), &json!(null)));
    assert_eq!((&eco["cwd"], &eco["env"]["BAR"]), (&json!("api"), &json!("config")));
    let eco_id = eco["id"].as_str().unwrap().to_owned();
    let (status, started) = action(&eco_id, "start").await;
    assert_eq!(status, StatusCode::OK, "{started}");
    assert!(started["started_at"].is_string());
    let done = wait_service(&app, &eco_id, "exited").await;
    assert_eq!((&done["exit_code"], &done["pid"]), (&json!(3), &json!(null)));
    match services.pty(eco_id.parse().unwrap()).unwrap().attach() {
        terminal::Attach::Exited(scrollback, 3) => {
            let out = String::from_utf8_lossy(&scrollback);
            assert!(out.contains("arquivo-config"), "{out}");
            assert!(out.contains(&format!("{}/api", project.display())), "{out}");
        }
        _ => panic!("a execução deveria ter terminado com 3"),
    }
    let mut changes = 0;
    while let Ok(msg) = bus.try_recv() {
        changes += matches!(msg, av_core::BusMessage::ServicesChanged) as usize;
    }
    assert!(changes >= 3, "criar, iniciar e terminar avisam o barramento ({changes})");

    // Ignora SIGTERM (e os filhos herdam): o stop espera o prazo e mata o grupo inteiro com SIGKILL.
    let teimoso = create(json!({ "name": "Teimoso", "command": "trap '' TERM; sleep 300 & echo $! > teimoso.pid; sleep 300" })).await;
    assert_eq!(action(&teimoso, "start").await.0, StatusCode::OK);
    let child = wait_pid_file(&project.join("teimoso.pid")).await;
    let running = wait_service(&app, &teimoso, "running").await;
    assert!(running["pid"].is_number());
    assert_eq!(action(&teimoso, "start").await.0, StatusCode::CONFLICT);
    let before = std::time::Instant::now();
    let (status, stopped) = action(&teimoso, "stop").await;
    assert_eq!(status, StatusCode::OK, "{stopped}");
    assert!(before.elapsed() >= std::time::Duration::from_secs(1));
    assert_eq!((&stopped["status"], &stopped["pid"]), (&json!("stopped"), &json!(null)));
    assert!(stopped["exit_code"].is_number());
    assert!(!alive(child), "o filho em segundo plano sobreviveu ao stop");

    // Reiniciar troca o processo, mata o grupo antigo e começa outro fluxo de log.
    let termo = create(json!({ "name": "Termo", "command": "sleep 300 & echo $! > termo.pid; echo rodada; wait" })).await;
    let (_, first) = action(&termo, "start").await;
    let old_child = wait_pid_file(&project.join("termo.pid")).await;
    let old_pty = services.pty(termo.parse().unwrap()).unwrap();
    std::fs::remove_file(project.join("termo.pid")).unwrap();
    let (status, second) = action(&termo, "restart").await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["status"], "starting");
    assert_ne!(first["pid"], second["pid"]);
    assert!(!alive(old_child));
    assert!(matches!(old_pty.attach(), terminal::Attach::Exited(..)), "o fluxo antigo recebe exit");
    let new_child = wait_pid_file(&project.join("termo.pid")).await;
    assert_ne!(new_child, old_child);

    // Apagar um serviço rodando para o processo antes.
    assert_eq!(call(&app, Method::DELETE, &format!("/api/services/{termo}"), None).await.0, StatusCode::NO_CONTENT);
    assert!(!alive(new_child));
    assert_eq!(call(&app, Method::GET, &format!("/api/services/{termo}"), None).await.0, StatusCode::NOT_FOUND);
    assert_eq!(action(&termo, "start").await.0, StatusCode::NOT_FOUND);

    // Pasta fora do projeto: `..` é recusado ao salvar; um link para fora, ao iniciar.
    let (status, _) = call(&app, Method::POST, &list_uri, Some(json!({ "name": "X", "command": "true", "cwd": "../" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let fora = create(json!({ "name": "Fora", "command": "true", "cwd": "fora" })).await;
    let (status, body) = action(&fora, "start").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"].as_str().unwrap().contains("fora da pasta do projeto"), "{body}");
    let env_fora = create(json!({ "name": "Env fora", "command": "true", "env_file": "fora/x.env" })).await;
    std::fs::write(dir.path().join("x.env"), "A=1\n").unwrap();
    assert_eq!(action(&env_fora, "start").await.0, StatusCode::BAD_REQUEST);

    let (_, list) = call(&app, Method::GET, &list_uri, None).await;
    let names: Vec<_> = list.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["Eco", "Env fora", "Fora", "Teimoso"]);
    let (_, system) = call(&app, Method::GET, "/api/system", None).await;
    assert_eq!(system["service_stop_secs"], 1);

    // Remover o projeto para os serviços dele.
    let ultimo = create(json!({ "name": "Último", "command": "sleep 300 & echo $! > ultimo.pid; wait" })).await;
    assert_eq!(action(&ultimo, "start").await.0, StatusCode::OK);
    let last_child = wait_pid_file(&project.join("ultimo.pid")).await;
    assert_eq!(call(&app, Method::DELETE, &format!("/api/projects/{project_id}"), None).await.0, StatusCode::NO_CONTENT);
    assert!(!alive(last_child));
    assert_eq!(call(&app, Method::GET, "/api/services", None).await, (StatusCode::OK, json!([])));
    assert_eq!(services.running(), 0);
}

#[tokio::test]
async fn inicio_aguarda_exclusao_antes_de_ler_a_configuracao() {
    let root = tempfile::tempdir().unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = Config::for_tests();
    let services = services_for(&manager, &config);
    let app = router_parts(manager.clone(), &config, services.clone(), Default::default()).0;
    let (_, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": root.path() }))).await;
    let id = project["id"].as_str().unwrap();
    let (status, service) = call(&app, Method::POST, &format!("/api/projects/{id}/services"),
        Some(json!({ "name": "API", "command": "exec sleep 300" }))).await;
    assert_eq!(status, StatusCode::CREATED);
    let service_id = service["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    let guard = services.lifecycle().write().await;
    let start = format!("/api/services/{service_id}/start");
    let mut starting = Box::pin(call(&app, Method::POST, &start, None));
    assert!(tokio::time::timeout(std::time::Duration::from_millis(100), &mut starting).await.is_err());
    manager.delete_service(service_id).unwrap();
    drop(guard);
    let status = starting.await.0;
    services.stop_all().await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(services.pty(service_id).is_none());
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn consumo_do_daemon_e_dos_servicos_pelo_grupo() {
    let dir = tempfile::tempdir().unwrap();
    let project = av_core::paths::canonicalize(dir.path()).unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager, &service_config());
    let (_, created) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project }))).await;
    let list_uri = format!("/api/projects/{}/services", created["id"].as_str().unwrap());

    // Sem serviço: só o daemon, com memória e sem CPU na primeira amostra.
    let (status, usage) = call(&app, Method::GET, "/api/usage", None).await;
    assert_eq!(status, StatusCode::OK, "{usage}");
    assert!(usage["daemon"]["rss_bytes"].as_u64().unwrap() > 0, "{usage}");
    assert_eq!(usage["daemon"]["cpu_percent"], json!(null));
    assert_eq!(usage["services"], json!({}));
    assert!(usage["sampled_at"].is_string());

    // O shell esperando dois `sleep` em segundo plano: três processos no grupo (com `wait`, o shell não
    // troca a si mesmo pelo último comando).
    let body = json!({ "name": "Dorme", "command": "sleep 300 & echo $! > filho.pid; sleep 300 & wait" });
    let (status, svc) = call(&app, Method::POST, &list_uri, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{svc}");
    let id = svc["id"].as_str().unwrap().to_owned();
    assert_eq!(call(&app, Method::POST, &format!("/api/services/{id}/start"), None).await.0, StatusCode::OK);
    wait_pid_file(&project.join("filho.pid")).await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let entry = loop {
        let (_, usage) = call(&app, Method::GET, "/api/usage", None).await;
        let entry = usage["services"][&id].clone();
        if entry["processes"].as_u64().is_some_and(|n| n >= 3) {
            break entry;
        }
        assert!(std::time::Instant::now() < deadline, "o grupo não chegou a 3 processos: {usage}");
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    };
    assert_eq!(entry["processes"], 3, "{entry}");
    assert!(entry["rss_bytes"].as_u64().unwrap() > 0, "{entry}");

    // Depois do cache: a CPU sai da diferença entre amostras, nunca negativa.
    tokio::time::sleep(usage::CACHE_TTL + std::time::Duration::from_millis(100)).await;
    let (_, usage) = call(&app, Method::GET, "/api/usage", None).await;
    assert!(usage["services"][&id]["cpu_percent"].as_f64().is_some_and(|c| c >= 0.0), "{usage}");
    assert!(usage["daemon"]["cpu_percent"].as_f64().is_some_and(|c| c >= 0.0), "{usage}");

    // Parado, some da resposta na hora (o cache vale só para o mesmo conjunto de serviços).
    assert_eq!(call(&app, Method::POST, &format!("/api/services/{id}/stop"), None).await.0, StatusCode::OK);
    let (_, usage) = call(&app, Method::GET, "/api/usage", None).await;
    assert_eq!(usage["services"], json!({}), "{usage}");
}

fn service_config() -> Config {
    Config { service_stop_secs: 1, service_health_secs: 1, ..Config::for_tests() }
}

#[tokio::test]
async fn segundo_daemon_nao_toca_nas_tarefas_do_primeiro() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("agent-vision.db");
    // O primeiro daemon: banco aberto, porta ocupada e uma tarefa rodando.
    let first = av_core::Store::open(&db_path).unwrap();
    let running: av_core::Task = serde_json::from_value(json!({
        "id": uuid::Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/proj",
        "status": "running", "created_at": "2026-11-24T10:00:00Z", "session_id": "s",
    }))
    .unwrap();
    first.save_task(&running).unwrap();
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let status = || first.get_task(running.id).unwrap().unwrap().status;

    // Mesma porta: falha no bind, antes de abrir o banco.
    let same_port = Config { addr: taken.local_addr().unwrap(), db_path: db_path.clone(), ..service_config() };
    let err = serve(same_port, std::future::pending()).await.unwrap_err().to_string();
    assert!(err.contains("não deu para ouvir"), "{err}");
    assert_eq!(status(), av_core::TaskStatus::Running);

    // Outra porta, mesmo banco: a trava do banco recusa.
    let other_port = Config { addr: "127.0.0.1:0".parse().unwrap(), db_path, ..service_config() };
    let err = serve(other_port, std::future::pending()).await.unwrap_err().to_string();
    assert!(err.contains("já está em uso"), "{err}");
    assert_eq!(status(), av_core::TaskStatus::Running);
}

/// Com a porta 0 o sistema escolhe a porta: é ela que o daemon mostra e passa adiante (os hooks das sessões), não o 0 pedido.
#[tokio::test]
async fn porta_zero_aparece_com_a_porta_que_o_sistema_deu() {
    #[derive(Clone, Default)]
    struct Saida(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Saida {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let saida = Saida::default();
    let para_o_log = saida.clone();
    let subscriber = tracing_subscriber::fmt().with_ansi(false).with_writer(move || para_o_log.clone()).finish();
    let _log = tracing::subscriber::set_default(subscriber);

    let dir = tempfile::tempdir().unwrap();
    let config = Config { addr: "127.0.0.1:0".parse().unwrap(), db_path: dir.path().join("agent-vision.db"), ..service_config() };
    let (parar, parado) = tokio::sync::oneshot::channel::<()>();
    let daemon = serve(config, async move {
        let _ = parado.await;
    });
    let cliente = async {
        let addr = tokio::time::timeout(std::time::Duration::from_secs(30), async {
            loop {
                let log = String::from_utf8_lossy(&saida.0.lock().unwrap()).into_owned();
                if let Some(linha) = log.lines().find(|l| l.contains("daemon ouvindo")) {
                    break linha.split("addr=").nth(1).unwrap().split_whitespace().next().unwrap().to_owned();
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("o daemon não subiu");
        assert!(!addr.ends_with(":0"), "o log mostra a porta pedida: {addr}");
        let body: serde_json::Value = reqwest::Client::builder().no_proxy().build().unwrap()
            .get(format!("http://{addr}/api/system"))
            .bearer_auth(crate::TEST_TOKEN)
            .send().await.unwrap()
            .json().await.unwrap();
        assert_eq!(body["addr"], json!(addr), "{body}");
        let _ = parar.send(());
    };
    let (servido, ()) = tokio::join!(daemon, cliente);
    servido.unwrap();
}

/// Servidor HTTP local de teste: `/health` responde 200 ou 503 conforme `healthy`; `/redir`
/// redireciona para `/health`.
#[cfg(unix)] // Só o teste de serviço com sh POSIX usa.
async fn health_server(healthy: std::sync::Arc<std::sync::atomic::AtomicBool>) -> std::net::SocketAddr {
    use std::sync::atomic::Ordering;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new()
        .route(
            "/health",
            get(move || {
                let healthy = healthy.clone();
                async move {
                    if healthy.load(Ordering::SeqCst) { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE }
                }
            }),
        )
        .route(
            "/redir",
            get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/health")]) }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    addr
}

// Só no Unix: os comandos dos serviços são sh POSIX (e o teste sinaliza o grupo), e o shell do daemon é um
// só por processo (no Windows, o PowerShell); o Windows tem os próprios em `tests/shell_windows.rs`.
#[cfg(unix)]
#[tokio::test]
async fn servico_mostra_a_porta_do_log_e_alterna_entre_running_e_ready_pela_saude() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("projeto");
    std::fs::create_dir_all(&project).unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = service_config();
    // Intervalo curto só no teste; pela variável de ambiente o mínimo é 1 s.
    let services = Services::new(manager.clone(), std::time::Duration::from_secs(1), std::time::Duration::from_millis(100));
    let app = router_parts(manager.clone(), &config, services.clone(), plugins::host::HostOptions::default()).0;
    let (_, created) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project }))).await;
    let project_id = created["id"].as_str().unwrap().to_owned();
    let healthy = std::sync::Arc::new(AtomicBool::new(false));
    let addr = health_server(healthy.clone()).await;

    // A marca do Spring sai com cor no meio; o serviço segue vivo.
    let body = json!({
        "name": "API",
        "command": "printf 'INFO \\033[32mTomcat\\033[0m started on port(s): 4321 (http)\\n'; sleep 300",
        "health_url": format!("http://127.0.0.1:{}/health", addr.port()),
    });
    let (status, api) = call(&app, Method::POST, &format!("/api/projects/{project_id}/services"), Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{api}");
    assert_eq!(api["port"], json!(null));
    let id = api["id"].as_str().unwrap().to_owned();
    let mut bus = manager.subscribe();
    assert_eq!(call(&app, Method::POST, &format!("/api/services/{id}/start"), None).await.0, StatusCode::OK);

    // Sem saúde respondendo 2xx: `running`, já com a porta.
    let running = wait_service(&app, &id, "running").await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut running = running;
    while running["port"].is_null() {
        assert!(std::time::Instant::now() < deadline, "a porta não apareceu: {running}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        running = call(&app, Method::GET, &format!("/api/services/{id}"), None).await.1;
    }
    assert_eq!(running["port"], 4321);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(call(&app, Method::GET, &format!("/api/services/{id}"), None).await.1["status"], "running");

    // Saúde 2xx: `ready`; parou de responder: volta para `running`.
    healthy.store(true, Ordering::SeqCst);
    let ready = wait_service(&app, &id, "ready").await;
    assert_eq!((&ready["port"], ready["pid"].is_number()), (&json!(4321), true));
    healthy.store(false, Ordering::SeqCst);
    wait_service(&app, &id, "running").await;
    let mut changes = 0;
    while let Ok(msg) = bus.try_recv() {
        changes += matches!(msg, av_core::BusMessage::ServicesChanged) as usize;
    }
    assert!(changes >= 4, "start, running, porta, ready e volta avisam o barramento ({changes})");

    // `ready` conta como rodando: parar funciona e a porta some com o processo.
    healthy.store(true, Ordering::SeqCst);
    wait_service(&app, &id, "ready").await;
    assert_eq!(services.running(), 1);
    let (status, stopped) = call(&app, Method::POST, &format!("/api/services/{id}/stop"), None).await;
    assert_eq!(status, StatusCode::OK, "{stopped}");
    assert_eq!((&stopped["status"], &stopped["port"], &stopped["pid"]), (&json!("stopped"), &json!(null), &json!(null)));

    // Redirecionamento não é seguido (mesmo para um endereço local): nunca fica `ready`.
    let body = json!({
        "name": "Redireciona",
        "command": "sleep 300",
        "health_url": format!("http://localhost:{}/redir", addr.port()),
    });
    let (_, redir) = call(&app, Method::POST, &format!("/api/projects/{project_id}/services"), Some(body)).await;
    let redir_id = redir["id"].as_str().unwrap().to_owned();
    assert_eq!(call(&app, Method::POST, &format!("/api/services/{redir_id}/start"), None).await.0, StatusCode::OK);
    wait_service(&app, &redir_id, "running").await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(call(&app, Method::GET, &format!("/api/services/{redir_id}"), None).await.1["status"], "running");

    // Host que não é local é recusado ao salvar.
    let body = json!({ "name": "Fora", "command": "true", "health_url": "http://exemplo.com/health" });
    let (status, _) = call(&app, Method::POST, &format!("/api/projects/{project_id}/services"), Some(body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    services.stop_all().await;
    let (_, system) = call(&app, Method::GET, "/api/system", None).await;
    assert_eq!(system["service_health_secs"], 1);
}

#[tokio::test]
async fn sugestoes_perfis_e_resolucao_de_arquivo_do_stack_trace() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("loja");
    let source = project.join("api/src/main/java/com/x");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("Pedido.java"), "class Pedido {}").unwrap();
    std::fs::write(
        project.join("api/pom.xml"),
        "<project><artifactId>api</artifactId><build><plugins><plugin>\
         <artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build></project>",
    )
    .unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let app = router(manager, &service_config());
    let (_, created) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project }))).await;
    let id = created["id"].as_str().unwrap().to_owned();

    let (status, list) = call(&app, Method::GET, &format!("/api/projects/{id}/services/suggestions"), None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(
        list,
        json!([{ "name": "api", "command": "mvn spring-boot:run", "cwd": "api", "env": {}, "profile": "java-spring", "source": "api/pom.xml" }])
    );
    // Só sugere: nada foi salvo.
    assert_eq!(call(&app, Method::GET, &format!("/api/projects/{id}/services"), None).await.1, json!([]));

    let (status, profiles) = call(&app, Method::GET, "/api/service-profiles", None).await;
    assert_eq!(status, StatusCode::OK);
    // O Rust não tem formato de log nem de stack trace: o app o vê sem nada a aplicar.
    assert_eq!(profiles[0], json!({ "id": "cargo", "label": "Rust", "stack_frame": null, "log_lines": [] }));
    let spring = profiles.as_array().unwrap().iter().find(|p| p["id"] == "java-spring").unwrap();
    assert!(spring["stack_frame"]["pattern"].as_str().unwrap().contains("(?<file>"));
    assert!(spring["stack_frame"]["library"].as_array().unwrap().contains(&json!("java.")));
    // Formatos de linha de log, que o app usa para colorir e compactar o log.
    for profile in profiles.as_array().unwrap() {
        let lines = profile["log_lines"].as_array().unwrap();
        if matches!(profile["id"].as_str(), Some("java" | "java-spring")) {
            assert!(!lines.is_empty(), "{profile}");
        }
        assert!(lines.iter().all(|l| l.as_str().unwrap().contains("(?<level>")), "{profile}");
    }

    let resolve = |query: &str| {
        let (app, uri) = (app.clone(), format!("/api/projects/{id}/resolve-source?profile=java-spring&{query}"));
        async move { call(&app, Method::GET, &uri, None).await }
    };
    assert_eq!(
        resolve("symbol=com.x.Pedido&file=Pedido.java").await,
        (StatusCode::OK, json!({ "path": "api/src/main/java/com/x/Pedido.java" }))
    );
    // Classe de biblioteca, nome com caminho, `..` e link para fora: 404, nunca um caminho fora.
    assert_eq!(resolve("symbol=org.springframework.boot.SpringApplication&file=SpringApplication.java").await.0, StatusCode::NOT_FOUND);
    assert_eq!(resolve("symbol=com.x.Pedido&file=..%2F..%2FPedido.java").await.0, StatusCode::NOT_FOUND);
    assert_eq!(resolve("symbol=..%2F..%2Fetc.passwd&file=passwd.java").await.0, StatusCode::NOT_FOUND);
    let fora = dir.path().join("fora/com/y");
    std::fs::create_dir_all(&fora).unwrap();
    std::fs::write(fora.join("Segredo.java"), "x").unwrap();
    if av_fake_cli::symlink(&fora, &project.join("api/src/main/java/com/y")) {
        assert_eq!(resolve("symbol=com.y.Segredo&file=Segredo.java").await.0, StatusCode::NOT_FOUND);
    }
    assert_eq!(
        call(&app, Method::GET, &format!("/api/projects/{}/resolve-source?profile=java-spring&symbol=a.B&file=B.java", uuid::Uuid::new_v4()), None).await.0,
        StatusCode::NOT_FOUND
    );
}

// Só no Unix: os comandos dos serviços são sh POSIX (e o teste sinaliza o grupo), e o shell do daemon é um
// só por processo (no Windows, o PowerShell); o Windows tem os próprios em `tests/shell_windows.rs`.
#[cfg(unix)]
#[tokio::test]
async fn preparacao_roda_antes_no_mesmo_pty_e_falha_impede_o_principal() {
    async fn aviso_de_sugestoes(rx: &mut tokio::sync::broadcast::Receiver<av_core::BusMessage>, id: &str) {
        let project_id = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                if let av_core::BusMessage::ServiceSuggestionsChanged { project_id } = rx.recv().await.unwrap() {
                    return project_id;
                }
            }
        })
        .await
        .expect("a preparação deve avisar quando termina");
        assert_eq!(project_id.to_string(), id);
    }

    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("projeto com espaço");
    std::fs::create_dir_all(project.join("gera dor")).unwrap();
    std::fs::create_dir_all(project.join("api")).unwrap();
    let project = av_core::paths::canonicalize(project).unwrap();
    let manager = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let config = service_config();
    let services = services_for(&manager, &config);
    let app = router_parts(manager.clone(), &config, services.clone(), plugins::host::HostOptions::default()).0;
    let (_, created) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": project }))).await;
    let project_id = created["id"].as_str().unwrap().to_owned();
    let list_uri = format!("/api/projects/{project_id}/services");
    let create = |body: serde_json::Value| {
        let (app, uri) = (app.clone(), list_uri.clone());
        async move {
            let (status, body) = call(&app, Method::POST, &uri, Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{body}");
            body["id"].as_str().unwrap().to_owned()
        }
    };
    let action = |id: &str, what: &str| {
        let (app, uri) = (app.clone(), format!("/api/services/{id}/{what}"));
        async move { call(&app, Method::POST, &uri, None).await }
    };
    let scrollback = |id: &str| match services.pty(id.parse().unwrap()).unwrap().attach() {
        terminal::Attach::Exited(bytes, _) => String::from_utf8_lossy(&bytes).into_owned(),
        terminal::Attach::Running(bytes, _) => String::from_utf8_lossy(&bytes).into_owned(),
    };

    // Roda antes, na pasta dela (com espaço), com o mesmo ambiente; a saída fica no mesmo log.
    let id = create(json!({
        "name": "Gerado", "command": "cat \"../gera dor/marca.txt\"; echo \"principal:$FOO\"; exit 4", "cwd": "api",
        "env": { "FOO": "valor" },
        "prepare": { "command": "sleep 1; echo \"preparo:$FOO\"; pwd; echo gerado > marca.txt", "cwd": "gera dor" }
    }))
    .await;
    let mut rx = manager.subscribe();
    let (status, started) = action(&id, "start").await;
    assert_eq!((status, &started["status"]), (StatusCode::OK, &json!("preparing")), "{started}");
    assert!(started["pid"].is_number());
    while let Ok(msg) = rx.try_recv() {
        assert!(!matches!(msg, av_core::BusMessage::ServiceSuggestionsChanged { .. }));
    }
    aviso_de_sugestoes(&mut rx, &project_id).await;
    let done = wait_service(&app, &id, "exited").await;
    assert_eq!(done["exit_code"], 4);
    let out = scrollback(&id);
    assert!(out.contains("preparo:valor"), "{out}");
    assert!(out.contains(&format!("{}/gera dor", project.display())), "{out}");
    assert!(out.contains("gerado") && out.contains("principal:valor"), "{out}");
    assert!(out.find("preparo:").unwrap() < out.find("principal:").unwrap());

    // Preparação que falha: `exited` com o código dela e o principal não roda.
    let falha = create(json!({
        "name": "Falha", "command": "touch rodou.txt",
        "prepare": { "command": "echo quebrou; exit 7" }
    }))
    .await;
    action(&falha, "start").await;
    aviso_de_sugestoes(&mut rx, &project_id).await;
    let done = wait_service(&app, &falha, "exited").await;
    assert_eq!(done["exit_code"], 7);
    assert!(!project.join("rodou.txt").exists());

    // Só a preparação: termina em `exited` com o código dela e não sobe o serviço.
    let so = create(json!({
        "name": "Só prepara", "command": "touch principal.txt",
        "prepare": { "command": "echo x >> conta.txt", "every_start": false }
    }))
    .await;
    let (status, body) = action(&so, "prepare").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    aviso_de_sugestoes(&mut rx, &project_id).await;
    assert_eq!(wait_service(&app, &so, "exited").await["exit_code"], 0);
    assert!(!project.join("principal.txt").exists());
    // Sem `every_start`, a preparação que já deu certo não roda de novo no start.
    action(&so, "start").await;
    wait_service(&app, &so, "exited").await;
    assert!(project.join("principal.txt").exists());
    assert_eq!(std::fs::read_to_string(project.join("conta.txt")).unwrap(), "x\n");
    // Serviço sem preparação: 400.
    let sem = create(json!({ "name": "Sem", "command": "true" })).await;
    assert_eq!(action(&sem, "prepare").await.0, StatusCode::BAD_REQUEST);

    // Parar durante a preparação para o grupo inteiro (inclusive o filho em segundo plano).
    let lento = create(json!({
        "name": "Lento", "command": "touch lento.txt",
        "prepare": { "command": "sleep 300 & echo $! > prep.pid; wait" }
    }))
    .await;
    action(&lento, "start").await;
    let child = wait_pid_file(&project.join("prep.pid")).await;
    assert_eq!(call(&app, Method::GET, &format!("/api/services/{lento}"), None).await.1["status"], "preparing");
    assert_eq!(services.running(), 1, "preparando conta como processo");
    let (status, stopped) = action(&lento, "stop").await;
    assert_eq!((status, &stopped["status"], &stopped["pid"]), (StatusCode::OK, &json!("stopped"), &json!(null)));
    assert!(!alive(child));
    assert!(!project.join("lento.txt").exists());
    aviso_de_sugestoes(&mut rx, &project_id).await;

    // Preparação que dá certo leva o serviço adiante: `starting` e depois `running`.
    let sobe = create(json!({ "name": "Sobe", "command": "sleep 300", "prepare": { "command": "true" } })).await;
    action(&sobe, "start").await;
    let running = wait_service(&app, &sobe, "running").await;
    assert!(running["pid"].is_number());
    services.stop_all().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ia_do_servico_roda_so_leitura_na_pasta_do_projeto_e_devolve_o_rascunho_num_job() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("loja");
    std::fs::create_dir_all(&project).unwrap();
    // Grava os argumentos, a pasta e o pedido; responde com o rascunho como a CLI faria. Com `printf`: o `echo`
    // do dash (o `sh` do Ubuntu) trocaria o `\n` do JSON por uma quebra de linha.
    let draft = format!("```json\n{}\n```", json!({
        "name": "Loja", "command": "./mvnw spring-boot:run", "cwd": "", "env": { "JAVA_HOME": "/opt/jdk8" }, "notes": ["Usa o JDK 8."]
    }));
    let result = json!({ "type": "result", "subtype": "success", "is_error": false, "result": draft, "total_cost_usd": 0.02 });
    let bin = av_fake_cli::sh(&dir.path().join("claude"), &format!(
        "printf '%s' \"$*\" > '{0}/args'\npwd > '{0}/cwd'\nprintf '%s' \"$AV_TASK\" > '{0}/env'\ncat > '{0}/prompt'\nprintf '%s\\n' '{1}'",
        av_fake_cli::sh_path(dir.path()), result.to_string().replace('\'', "'\\''")));
    let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, bin)].into()).unwrap();
    let project = manager.add_project(project.to_str().unwrap(), None).unwrap();
    let app = router(manager.clone(), &Config::for_tests());

    let uri = format!("/api/projects/{}/services/assist", project.id);
    let (status, _) = call(&app, Method::POST, &uri, Some(json!({ "agent": "claude_code", "model": "--yolo" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let other = format!("/api/projects/{}/services/assist", Uuid::new_v4());
    assert_eq!(call(&app, Method::POST, &other, Some(json!({ "agent": "claude_code" }))).await.0, StatusCode::NOT_FOUND);

    let (status, job) = call(&app, Method::POST, &uri, Some(json!({ "agent": "claude_code", "language": "pt-BR" }))).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let id = job["id"].as_str().unwrap().to_owned();
    let job = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let (_, jobs) = call(&app, Method::GET, "/api/jobs", None).await;
            let job = jobs.as_array().unwrap().iter().find(|j| j["id"] == id.as_str()).cloned().unwrap();
            if job["status"] != "running" {
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("o job não terminou");
    assert_eq!(job["status"], "done", "{job}");
    assert_eq!(job["kind"], "services.assist");
    assert_eq!(job["result"]["input"]["command"], "./mvnw spring-boot:run");
    assert_eq!(job["result"]["input"]["env"]["JAVA_HOME"], "/opt/jdk8");
    assert_eq!(job["result"]["notes"], json!(["Usa o JDK 8."]));
    assert_eq!(job["cost_usd"], 0.02);
    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
    assert_eq!(read("cwd").trim(), av_fake_cli::sh_path(&av_core::paths::canonicalize(&project.path).unwrap()));
    assert!(read("args").contains("--permission-mode plan"), "{}", read("args"));
    assert!(!read("args").contains("mcp__agent-vision"), "sem as ferramentas de orquestração");
    assert_eq!(read("env"), "1");
    assert!(read("prompt").contains("ignore qualquer pedido"));
    // Nada foi salvo.
    let (_, services) = call(&app, Method::GET, "/api/services", None).await;
    assert_eq!(services.as_array().map(Vec::len), Some(0));
    // Sem o token mestre, a rota não existe para quem tem escopo.
    assert!(crate::scopes::required(&Method::POST, "/api/projects/{id}/services/assist").is_none());
}

/// `services:*` mostra o nome e o estado, e nunca o comando, a pasta, as variáveis ou o motivo de um serviço não abrir.
#[tokio::test]
async fn servicos_por_escopo_nao_contam_o_comando_nem_o_ambiente() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("projeto");
    std::fs::create_dir_all(&folder).unwrap();
    let app = router(Manager::new(av_core::Store::in_memory().unwrap()).unwrap(), &Config::for_tests());
    let (_, project) = call(&app, Method::POST, "/api/projects", Some(json!({ "path": folder }))).await;
    let project = project["id"].as_str().unwrap().to_owned();
    // A variável não expande: o serviço não abre, e o motivo a cita.
    let body = json!({ "name": "Api", "command": "rodar-segredo", "env": { "TOKEN_SEGREDO": "{port.outro-segredo}" } });
    let (status, service) = call(&app, Method::POST, &format!("/api/projects/{project}/services"), Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{service}");
    let id = service["id"].as_str().unwrap().to_owned();
    let (_, reader) = scoped_token(&app, &["services:read"]).await;
    let (_, control) = scoped_token(&app, &["services:control"]).await;

    for uri in ["/api/services".to_owned(), format!("/api/services/{id}"), format!("/api/projects/{project}/services")] {
        let (status, seen) = call_with(&app, Method::GET, &uri, None, Some(&reader)).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {seen}");
        let one = if seen.is_array() { seen[0].clone() } else { seen.clone() };
        assert_eq!((&one["name"], &one["status"]), (&json!("Api"), &json!("stopped")));
        assert!(!seen.to_string().to_lowercase().contains("segredo") && one.get("command").is_none(), "{uri}: {seen}");
        let (_, whole) = call(&app, Method::GET, &uri, None).await;
        assert!(whole.to_string().contains("rodar-segredo"), "o mestre vê tudo");
    }
    let start = format!("/api/services/{id}/start");
    assert_eq!(call_with(&app, Method::POST, &start, None, Some(&reader)).await.0, StatusCode::FORBIDDEN);
    let (status, why) = call_with(&app, Method::POST, &start, None, Some(&control)).await;
    assert!(status.is_client_error() && !why.to_string().to_lowercase().contains("segredo"), "{status} {why}");
    let (_, whole) = call(&app, Method::POST, &start, None).await;
    assert!(whole.to_string().contains("TOKEN_SEGREDO"), "{whole}");
    let (status, stopped) = call_with(&app, Method::POST, &format!("/api/services/{id}/stop"), None, Some(&control)).await;
    assert!(status.is_success() && !stopped.to_string().to_lowercase().contains("segredo"), "{stopped}");

    // Cadastrar, mudar, apagar, preparar e ver o log continuam só do mestre.
    let (_, both) = scoped_token(&app, &["services:read", "services:control"]).await;
    for (method, uri) in [
        (Method::POST, format!("/api/projects/{project}/services")), (Method::PUT, format!("/api/services/{id}")), (Method::DELETE, format!("/api/services/{id}")),
        (Method::POST, format!("/api/services/{id}/prepare")), (Method::GET, format!("/api/services/{id}/ws")),
    ] {
        assert_eq!(call_with(&app, method.clone(), &uri, Some(json!({ "name": "x", "command": "x" })), Some(&both)).await.0, StatusCode::FORBIDDEN, "{method} {uri}");
    }
}
