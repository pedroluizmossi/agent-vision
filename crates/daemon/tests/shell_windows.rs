//! Serviços pelo shell do daemon (`av_core::shell`), de ponta a ponta pela API: preparação, porta achada no
//! log e parada que encerra a árvore. No Windows passa pelo PowerShell (o roteiro fixo `WINDOWS_RUNNER` com
//! a preparação); no Unix, pelo `$SHELL -lc` de sempre. Fica fora dos testes de unidade do daemon para rodar
//! também no CI do Windows.

use std::path::Path;
use std::time::{Duration, Instant};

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

fn app() -> Router {
    let manager = av_core::Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    av_daemon::router(manager, &av_daemon::Config::for_tests())
}

/// Cadastra o projeto e um serviço nele; devolve o id do serviço.
async fn service(app: &Router, dir: &Path, input: Value) -> String {
    let (status, project) = call(app, Method::POST, "/api/projects", Some(json!({ "path": dir.display().to_string(), "name": "loja" }))).await;
    assert_eq!(status, StatusCode::CREATED, "{project}");
    let uri = format!("/api/projects/{}/services", project["id"].as_str().unwrap());
    let (status, created) = call(app, Method::POST, &uri, Some(input)).await;
    assert!(status.is_success(), "{status} {created}");
    created["id"].as_str().unwrap().to_owned()
}

async fn state(app: &Router, id: &str) -> Value {
    let (_, list) = call(app, Method::GET, "/api/services", None).await;
    list.as_array().unwrap().iter().find(|s| s["id"] == id).cloned().unwrap_or_else(|| panic!("serviço sumiu: {list}"))
}

async fn wait_for(app: &Router, id: &str, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let current = state(app, id).await;
        if ok(&current) {
            return current;
        }
        assert!(Instant::now() < deadline, "{what}: {current}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Os comandos na sintaxe do shell do daemon: preparação, principal (grava o próprio PID, anuncia a porta
/// e fica rodando) e uma preparação que falha.
fn commands() -> (&'static str, &'static str, &'static str) {
    match av_core::shell::Shell::current().kind {
        av_core::shell::ShellKind::PowerShell => (
            "Set-Content -Path preparado.txt -Value ok",
            "Set-Content -Path pid.txt -Value $PID; Write-Output 'Tomcat started on port 8123 (http)'; Start-Sleep -Seconds 120",
            "Write-Output 'falhou'; exit 3",
        ),
        av_core::shell::ShellKind::Cmd => (
            "echo ok> preparado.txt",
            "echo Tomcat started on port 8123 (http) && ping -n 120 127.0.0.1 > nul",
            "echo falhou & exit /b 3",
        ),
        av_core::shell::ShellKind::Posix => (
            "echo ok > preparado.txt",
            "echo $$ > pid.txt; echo 'Tomcat started on port 8123 (http)'; sleep 120",
            "echo falhou; exit 3",
        ),
    }
}

fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("kill").args(["-0", &pid.to_string()]).status().is_ok_and(|s| s.success())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn servico_com_preparacao_sobe_acha_a_porta_e_parar_encerra_a_arvore() {
    let dir = tempfile::tempdir().unwrap();
    // Pasta com espaço e acento: chega intacta ao shell.
    let project = dir.path().join("loja de ação");
    std::fs::create_dir_all(&project).unwrap();
    let (prepare, main, _) = commands();
    let app = app();
    let id = service(&app, &project, json!({
        "name": "api", "command": main, "cwd": "", "prepare": { "command": prepare, "cwd": "", "every_start": true },
    })).await;

    let (status, started) = call(&app, Method::POST, &format!("/api/services/{id}/start"), None).await;
    assert!(status.is_success(), "{status} {started}");
    let running = wait_for(&app, &id, "o serviço não subiu com a porta", |s| {
        matches!(s["status"].as_str(), Some("running" | "ready")) && s["port"] == 8123
    }).await;
    assert!(running["pid"].as_u64().is_some(), "{running}");
    assert_eq!(std::fs::read_to_string(project.join("preparado.txt")).unwrap().trim(), "ok");

    // O PID do processo do comando (neto do PTY no Windows): parar precisa alcançá-lo.
    let pid_file = project.join("pid.txt");
    let deadline = Instant::now() + Duration::from_secs(30);
    while !pid_file.exists() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let pid: Option<u32> = std::fs::read_to_string(&pid_file).ok().and_then(|t| t.trim().parse().ok());
    if let Some(pid) = pid {
        assert!(alive(pid), "o comando não está rodando");
    }

    let (status, stopped) = call(&app, Method::POST, &format!("/api/services/{id}/stop"), None).await;
    assert!(status.is_success(), "{status} {stopped}");
    assert_eq!(stopped["status"], "stopped", "{stopped}");
    if let Some(pid) = pid {
        assert!(!alive(pid), "o comando {pid} continuou rodando depois de parar");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn preparacao_que_falha_sai_com_o_codigo_dela_e_o_comando_nao_roda() {
    let dir = tempfile::tempdir().unwrap();
    let (_, main, failing) = commands();
    let app = app();
    let id = service(&app, dir.path(), json!({
        "name": "api", "command": main, "cwd": "", "prepare": { "command": failing, "cwd": "", "every_start": true },
    })).await;
    let (status, _) = call(&app, Method::POST, &format!("/api/services/{id}/start"), None).await;
    assert!(status.is_success());
    let exited = wait_for(&app, &id, "a preparação não terminou", |s| s["status"] == "exited").await;
    assert_eq!(exited["exit_code"], 3, "{exited}");
    assert!(!dir.path().join("pid.txt").exists(), "o comando principal rodou");
}
