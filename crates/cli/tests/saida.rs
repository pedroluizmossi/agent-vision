//! A saída padrão do binário `av` contra um daemon falso: o que um script lê com `--json` e o texto de sempre
//! sem ele.

use std::collections::HashMap;
use std::process::Output;
use std::sync::{Arc, Mutex};

use axum::extract::{Query, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};

const ID: &str = "1f81aaaa-0000-4000-8000-000000000001";
const NEW: &str = "2c92bbbb-0000-4000-8000-000000000002";
const PROJECT: &str = "3d03cccc-0000-4000-8000-000000000003";

fn task(id: &str, status: &str) -> Value {
    json!({
        "id": id, "agent": "codex", "prompt": "corrige o login", "cwd": "/w/web", "status": status, "turns": 2,
        "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
        "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
    })
}

fn event(seq: u64, kind: Value) -> Value {
    let mut event = json!({ "task_id": ID, "seq": seq, "ts": "2026-11-24T10:00:00Z" });
    event.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
    event
}

/// Dez eventos: mensagens, com um erro no segundo e no quarto.
fn events() -> Vec<Value> {
    (1..=10)
        .map(|seq| match seq {
            2 | 4 => event(seq, json!({ "type": "stderr", "line": format!("erro {seq}") })),
            _ => event(seq, json!({ "type": "message", "text": format!("linha {seq}") })),
        })
        .collect()
}

type Queries = Arc<Mutex<Vec<HashMap<String, String>>>>;

struct Daemon {
    addr: String,
    /// As consultas a `/api/tasks`.
    lists: Queries,
}

async fn daemon() -> Daemon {
    let lists = Queries::default();
    let app = Router::new()
        .route("/api/ws", get(|upgrade: WebSocketUpgrade| async {
            upgrade.on_upgrade(|mut socket| async move { while let Some(Ok(_)) = socket.recv().await {} })
        }))
        .route("/api/agents", get(|| async {
            Json(json!([{ "kind": "codex", "label": "Codex", "binary": "codex", "available": true, "path": "/bin/codex" }]))
        }))
        .route("/api/agents/{kind}/models", get(|| async {
            Json(json!([{ "id": "gpt", "name": "GPT", "description": null, "provider": null, "default": true }]))
        }))
        .route("/api/presets", get(|| async {
            Json(json!([{
                "id": NEW, "name": "Revisor", "agent": "codex", "autonomy": "full",
                "created_at": "2026-11-24T10:00:00Z", "updated_at": "2026-11-24T10:00:00Z",
            }]))
        }))
        .route("/api/projects", get(|| async {
            Json(json!([{ "id": PROJECT, "name": "Web", "path": "/w/web", "created_at": "2026-11-24T10:00:00Z" }]))
        }))
        .route("/api/tasks", get({
            let lists = lists.clone();
            move |Query(query): Query<HashMap<String, String>>| async move {
                lists.lock().unwrap().push(query);
                Json(vec![task(ID, "failed")])
            }
        }))
        .route("/api/tasks/{id}", get(|| async { Json(task(ID, "completed")) }).delete(|| async { StatusCode::NO_CONTENT }))
        .route("/api/tasks/{id}/events", get(|Query(query): Query<HashMap<String, usize>>| async move {
            let all = events();
            Json(match (query.get("tail"), query.get("after")) {
                (Some(n), _) => all[all.len().saturating_sub(*n)..].to_vec(),
                (None, after) => all[(*after.unwrap_or(&0)).min(all.len())..].to_vec(),
            })
        }))
        .route("/api/tasks/{id}/cancel", post(|| async { StatusCode::ACCEPTED }))
        .route("/api/tasks/{id}/start-now", post(|| async { StatusCode::ACCEPTED }))
        .route("/api/tasks/{id}/messages", post(|| async { Json(task(ID, "running")) }))
        .route("/api/tasks/{id}/retry", post(|| async { Json(task(NEW, "queued")) }))
        .route("/api/health", get(|| async { Json(json!({ "ok": true })) }))
        .route("/api/connections", get(|| async {
            Json(json!([{
                "name": "docs", "transport": { "kind": "http", "url": "http://127.0.0.1:1/mcp" },
                "created_at": "2026-11-24T10:00:00Z", "updated_at": "2026-11-24T10:00:00Z",
            }]))
        }))
        .route("/api/connections/test", post(|| async { Json(json!({ "ok": false, "error": "sem resposta" })) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async { axum::serve(listener, app).await.unwrap() });
    Daemon { addr, lists }
}

impl Daemon {
    /// Endereço e token próprios: nunca o daemon nem o arquivo de token de quem roda o teste.
    async fn av(&self, args: &[&str]) -> Output {
        tokio::process::Command::new(env!("CARGO_BIN_EXE_av"))
            .args(args)
            .env("AV_ADDR", &self.addr)
            .env("AV_TOKEN", "teste")
            .output()
            .await
            .unwrap()
    }

    /// O que sai no stderr de um `av` cuja saída ninguém lê (`| head` que já saiu), e se ele terminou bem.
    async fn closed_stdout(&self, args: &[&str]) -> (bool, String) {
        let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_av"))
            .args(args)
            .env("AV_ADDR", &self.addr)
            .env("AV_TOKEN", "teste")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        let output = child.wait_with_output().await.unwrap();
        (output.status.success(), String::from_utf8(output.stderr).unwrap())
    }

    async fn text(&self, args: &[&str]) -> String {
        let output = self.av(args).await;
        assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    }

    async fn json(&self, args: &[&str]) -> Value {
        let text = self.text(args).await;
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?} não é JSON ({e}): {text}"))
    }

    /// O `seq` de cada evento de uma saída em JSONL.
    async fn seqs(&self, args: &[&str]) -> Vec<u64> {
        let text = self.text(args).await;
        text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()["seq"].as_u64().unwrap()).collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn os_oito_comandos_saem_em_json() {
    let av = daemon().await;
    assert_eq!(av.json(&["agents", "--json"]).await[0]["kind"], "codex");
    assert_eq!(av.json(&["models", "codex", "--json"]).await[0]["id"], "gpt");
    assert_eq!(av.json(&["presets", "--json"]).await[0]["name"], "Revisor");
    assert_eq!(av.json(&["kill", ID, "--json"]).await, json!({ "id": ID, "cancel_requested": true }));
    assert_eq!(av.json(&["start", ID, "--json"]).await, json!({ "id": ID, "start_requested": true }));
    assert_eq!(av.json(&["rm", ID, "--json"]).await, json!({ "id": ID, "deleted": true }));
    assert_eq!(av.json(&["send", ID, "oi", "--json"]).await["id"], ID);
    assert_eq!(av.json(&["retry", ID, "--json"]).await["id"], NEW);
    // Com `-f`, só eventos: um por linha.
    let all: Vec<u64> = (1..=10).collect();
    assert_eq!(av.seqs(&["send", ID, "oi", "-f", "--json"]).await, all);
    assert_eq!(av.seqs(&["retry", ID, "-f", "--json"]).await, all);
}

/// Um script confia no código de saída: a conexão que não responde falha com e sem `--json`.
#[tokio::test(flavor = "multi_thread")]
async fn teste_de_conexao_que_falha_sai_com_erro_tambem_em_json() {
    let av = daemon().await;
    let output = av.av(&["connections", "test", "docs", "--json"]).await;
    assert_eq!(output.status.code(), Some(1), "{}", String::from_utf8_lossy(&output.stdout));
    assert_eq!(serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"], "sem resposta");
    assert_eq!(av.av(&["connections", "test", "docs"]).await.status.code(), Some(1));
}

#[tokio::test(flavor = "multi_thread")]
async fn sem_json_o_texto_e_o_de_sempre() {
    let av = daemon().await;
    assert_eq!(av.text(&["kill", ID]).await, "cancelamento solicitado para 1f81aaaa\n");
    assert_eq!(av.text(&["start", ID]).await, "tarefa 1f81aaaa começando agora\n");
    assert_eq!(av.text(&["rm", ID]).await, "tarefa 1f81aaaa apagada\n");
    assert_eq!(av.text(&["send", ID, "oi"]).await, "mensagem enviada (2º turno)\n");
    assert!(av.text(&["retry", ID]).await.contains("delegada a Codex"));
    assert!(av.text(&["agents"]).await.contains("/bin/codex"));
    assert!(av.text(&["models", "codex"]).await.contains("(padrão)"));
    assert!(av.text(&["presets"]).await.contains("Revisor"));
}

#[tokio::test(flavor = "multi_thread")]
async fn ps_manda_os_filtros_juntos_e_o_status_mostra_as_encerradas() {
    let av = daemon().await;
    let args = ["ps", "--project", "web", "--agent", "codex", "--status", "failed", "--label", "Bug", "--json"];
    assert_eq!(av.json(&args).await[0]["status"], "failed");
    let expected = [("limit", "30"), ("project", PROJECT), ("agent", "codex"), ("status", "failed"), ("label", "bug")];
    let expected: HashMap<String, String> = expected.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    assert_eq!(av.lists.lock().unwrap().pop().unwrap(), expected);
    // Sem status, só as ativas, como antes: a que falhou fica de fora.
    assert_eq!(av.json(&["ps", "--project", "3d03", "--json"]).await, json!([]));
    assert_eq!(av.lists.lock().unwrap().pop().unwrap()["active"], "true");
    assert_eq!(av.json(&["ps", "--project", "/w/web", "--all", "--json"]).await.as_array().unwrap().len(), 1);

    let output = av.av(&["ps", "--project", "nada"]).await;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("nenhum projeto casa com `nada`"));
}

#[tokio::test(flavor = "multi_thread")]
async fn logs_corta_a_cauda_antes_ou_depois_do_filtro() {
    let av = daemon().await;
    let seqs = |events: Value| events.as_array().unwrap().iter().map(|e| e["seq"].as_u64().unwrap()).collect::<Vec<_>>();
    assert_eq!(seqs(av.json(&["logs", ID, "-n", "3", "--json"]).await), [8, 9, 10]);
    assert_eq!(av.text(&["logs", ID, "-n", "3"]).await.lines().count(), 3);
    assert_eq!(seqs(av.json(&["logs", ID, "--json"]).await).len(), 10);
    // Os últimos N dos que passam no filtro, mesmo fora dos últimos N eventos.
    assert_eq!(seqs(av.json(&["logs", ID, "-n", "1", "--only", "error", "--json"]).await), [4]);
    assert_eq!(av.json(&["logs", ID, "-n", "5", "--since", "10m", "--json"]).await, json!([]), "eventos antigos");
    assert_eq!(av.seqs(&["logs", ID, "-n", "2", "-f", "--json"]).await, [9, 10]);
}

#[tokio::test(flavor = "multi_thread")]
async fn redirecionada_a_saida_nao_tem_cor() {
    let av = daemon().await;
    for args in [&["ps", "-a"][..], &["show", ID], &["logs", ID], &["presets"], &["agents"], &["models", "codex"], &["retry", ID]] {
        let text = av.text(args).await;
        assert!(!text.is_empty() && !text.contains('\x1b'), "{args:?}: {text:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn leitor_que_fecha_a_saida_nao_e_erro() {
    let av = daemon().await;
    for args in [&["logs", ID][..], &["logs", ID, "--json"], &["watch", "--all", "--json"]] {
        let (ok, stderr) = av.closed_stdout(args).await;
        assert!(ok && !stderr.contains("panic") && !stderr.contains("erro"), "{args:?}: {stderr}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn proxy_do_ambiente_nao_recebe_o_que_e_do_daemon() {
    let av = daemon().await;
    // Uma porta em que ninguém escuta: pelo proxy, o pedido falharia.
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_av"))
        .args(["projects", "--json"])
        .env("AV_ADDR", &av.addr)
        .env("AV_TOKEN", "teste")
        .env("http_proxy", format!("http://{proxy}"))
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .output()
        .await
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// O daemon de verdade, num banco próprio. Um pedido sem resposta (como o `av wait`) segura a trava do banco por uns 2 s
/// depois de a porta fechar, e o daemon novo precisa esperar por ela.
#[cfg(unix)]
#[test]
fn daemon_restart_com_pedido_longo_aberto() {
    use std::io::Write;

    struct Av {
        dir: tempfile::TempDir,
        addr: String,
    }
    impl Av {
        fn daemon(&self, action: &str) -> Output {
            std::process::Command::new(env!("CARGO_BIN_EXE_av"))
                .args(["daemon", action])
                .env("AV_ADDR", &self.addr)
                .env("AV_DB", self.dir.path().join("av.db"))
                .env("AV_UPDATE_URL", "0")
                .env("HOME", self.dir.path())
                .env("XDG_DATA_HOME", self.dir.path().join("dados"))
                .env_remove("AV_TOKEN")
                .output()
                .unwrap()
        }
    }
    impl Drop for Av {
        fn drop(&mut self) {
            let _ = self.daemon("stop");
        }
    }
    let addr = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    let av = Av { dir: tempfile::tempdir().unwrap(), addr };
    let ok = |output: Output| assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    ok(av.daemon("restart"));
    let token = std::fs::read_to_string(av.dir.path().join("token")).unwrap();
    // O corpo nunca chega: o pedido fica aberto até o daemon desistir dele.
    let mut open = std::net::TcpStream::connect(&av.addr).unwrap();
    write!(
        open,
        "POST /api/tasks/wait HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n",
        av.addr,
        token.trim()
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    ok(av.daemon("restart"));
    ok(av.daemon("status"));
}

/// O processo de verdade, porque o que se confere é o sinal: sem daemon, o `av watch` espera, e o Ctrl+C sai na
/// hora e com 0. A reconexão em si é testada em `src/watch.rs`.
#[cfg(unix)]
#[test]
fn watch_sai_com_ctrl_c_enquanto_espera_o_daemon() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let av = runtime.block_on(daemon());
    /// Se o teste falhar no meio, o `av watch` não fica rodando para sempre.
    struct Kill(std::process::Child);
    impl Drop for Kill {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let child = Command::new(env!("CARGO_BIN_EXE_av"))
        .args(["watch", "--all", "--json"])
        .env("AV_ADDR", &av.addr)
        .env("AV_TOKEN", "teste")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut guard = Kill(child);
    let child = &mut guard.0;
    let mut first = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut first).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&first).unwrap()["id"], ID);
    runtime.shutdown_timeout(Duration::from_secs(2));

    // O leitor fica aberto até o fim: com o stderr fechado, o próximo aviso derrubaria o `av`.
    let mut stderr = BufReader::new(child.stderr.take().unwrap()).lines();
    assert!(stderr.any(|line| line.unwrap().contains("tentando de novo")), "não avisou da queda");
    assert!(child.try_wait().unwrap().is_none(), "continua de pé sem o daemon");
    assert!(Command::new("kill").args(["-INT", &child.id().to_string()]).status().unwrap().success());
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "o Ctrl+C não encerrou o watch");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success(), "{status}");
}
