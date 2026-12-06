//! Testes do hospedeiro com processos de verdade no sandbox. Sem sandbox, pulam (menos com
//! `AV_REQUIRE_SANDBOX=1`, quando falham). O plugin de exemplo (`examples/plugin_exemplo.rs`) é compilado
//! pelo `cargo test`; os plugins que só precisam travar ou cair são scripts do `/bin/sh` do sistema.

use std::path::{Path, PathBuf};

use av_core::{AgentKind, Manager};
use axum::http::{Method, Request, header};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::*;
use crate::{Config, TEST_TOKEN};

/// O sandbox está pronto? Sem ele, o teste pula, menos com `AV_REQUIRE_SANDBOX=1`.
fn sandbox_ready() -> bool {
    match availability() {
        Availability::Ready { .. } => true,
        Availability::Unavailable { reason } => {
            if std::env::var("AV_REQUIRE_SANDBOX").as_deref() == Ok("1") {
                panic!("AV_REQUIRE_SANDBOX=1, mas o sandbox está indisponível: {reason}");
            }
            eprintln!("pulando o teste: sandbox indisponível ({reason})");
            false
        }
    }
}

/// O binário do plugin de exemplo, que o `cargo test` compila em `target/<perfil>/examples/`.
fn example_binary() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // O executável de teste fica em `target/<perfil>/deps/` ou, nas versões do cargo com a pasta de
    // build separada (o runner do CI), em `target/<perfil>/build/<crate>/<hash>/out/`: sobe até achar.
    if let Some(found) = exe.ancestors().skip(1).map(|dir| dir.join("examples/plugin_exemplo")).find(|p| p.is_file()) {
        return Some(found);
    }
    // Se o cargo não copiar o exemplo para `examples/` ao lado do executável de teste, ele ainda está em
    // algum lugar da pasta `target/` (cada versão do cargo arruma isso de um jeito): procura pelo nome.
    // Serve `plugin_exemplo` ou `plugin_exemplo-<hash>`, sem extensão, o mais novo.
    fn is_example(path: &std::path::Path) -> bool {
        path.file_name().and_then(|n| n.to_str()).is_some_and(|name| {
            (name == "plugin_exemplo" || name.starts_with("plugin_exemplo-")) && !name.contains('.')
        })
    }
    fn search(dir: &std::path::Path, depth: usize, found: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 0 {
                    search(&path, depth - 1, found);
                }
            } else if is_example(&path) {
                found.push(path);
            }
        }
    }
    let target = exe
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|n| n == "target"))
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let mut found = Vec::new();
    search(&target, 8, &mut found);
    let modified = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    found.sort_by_key(modified);
    if let Some(newest) = found.pop() {
        return Some(newest);
    }
    let path = exe.parent()?.parent()?.join("examples/plugin_exemplo");
    if std::env::var("AV_REQUIRE_SANDBOX").as_deref() == Ok("1") {
        panic!("falta {}: rode pelo `cargo test` (que compila os exemplos) ou `cargo build -p av-daemon --example plugin_exemplo`", path.display());
    }
    eprintln!("pulando o teste: plugin de exemplo não compilado ({})", path.display());
    None
}

fn fast() -> Timings {
    Timings {
        init: Duration::from_secs(3),
        shutdown: Duration::from_millis(500),
        stop_grace: Duration::from_millis(500),
        idle: Duration::from_secs(2),
        reconcile: Duration::from_millis(200),
        backoff: Duration::from_millis(100),
        backoff_max: Duration::from_millis(400),
        crash_window: Duration::from_secs(60),
        crash_limit: 3,
        events_poll: Duration::from_millis(200),
        events_retry: Duration::from_millis(300),
        changes: Duration::from_secs(5),
    }
}

/// Manifesto do exemplo com outro `id` e as contribuições pedidas.
fn manifesto(id: &str, events: bool, tools: bool) -> String {
    let base = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugin-exemplo/plugin.toml")).unwrap();
    base.replace("id = \"exemplo\"", &format!("id = \"{id}\""))
        .replace("events = true", &format!("events = {events}"))
        .replace("tools = true", &format!("tools = {tools}"))
}

/// Plugin em `/bin/sh` (sem contribuições: sobe com o daemon).
fn manifesto_sh(id: &str, script: &str) -> String {
    format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1\"\napi = 1\ncommand = [\"/bin/sh\", \"-c\", {script:?}]\n")
}

struct Daemon {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    manager: Manager,
    app: axum::Router,
    hosts: Arc<Hosts>,
}

impl Daemon {
    fn new(options: HostOptions) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = av_core::paths::canonicalize(tmp.path()).unwrap();
        // Uma CLI falsa que responde e sai: as tarefas vão do começo ao fim.
        let cli = av_fake_cli::sh(
            &root.join("claude"),
            "read prompt\necho '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}'",
        );
        std::fs::create_dir_all(root.join("projeto")).unwrap();
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(AgentKind::ClaudeCode, cli)].into()).unwrap();
        manager.add_project(root.join("projeto").to_str().unwrap(), None).unwrap();
        let config = Config { db_path: root.join("agent-vision.db"), ..Config::for_tests() };
        let (app, hosts, ..) = crate::router_parts(manager.clone(), &config, crate::services_for(&manager, &config), options);
        hosts.start();
        Self { _tmp: tmp, root, manager, app, hosts }
    }

    fn sandboxed() -> Self {
        Self::new(HostOptions { timings: fast(), ..HostOptions::default() })
    }

    /// Instala o plugin na pasta dos plugins; com `binary`, copia para `bin/plugin`.
    fn install(&self, id: &str, manifest: &str, binary: Option<&Path>) -> PathBuf {
        let dir = self.root.join("plugins").join(id);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("plugin.toml"), manifest).unwrap();
        let schema = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugin-exemplo/settings.schema.json");
        std::fs::copy(schema, dir.join("settings.schema.json")).unwrap();
        match binary {
            Some(binary) => {
                std::fs::copy(binary, dir.join("bin/plugin")).unwrap();
            }
            None => std::fs::write(dir.join("bin/plugin"), "").unwrap(),
        }
        dir
    }

    async fn call(&self, method: Method, uri: &str, body: Option<Value>) -> (u16, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
            .body(axum::body::Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
            .unwrap();
        let resp = self.app.clone().oneshot(req).await.unwrap();
        let status = resp.status().as_u16();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// Liga pela API, aprovando o que o manifesto pede.
    async fn enable(&self, id: &str) -> Value {
        let (_, list) = self.call(Method::GET, "/api/plugins", None).await;
        let plugin = list.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap_or_else(|| panic!("{id} não está na lista: {list}"));
        let manifest = &plugin["manifest"];
        assert!(manifest.is_object(), "{plugin}");
        let mut body = manifest["permissions"].clone();
        body["command"] = manifest["command"].clone();
        let (status, info) = self.call(Method::POST, &format!("/api/plugins/{id}/enable"), Some(body)).await;
        assert_eq!(status, 200, "{info}");
        info
    }

    async fn disable(&self, id: &str) -> Value {
        let (status, info) = self.call(Method::POST, &format!("/api/plugins/{id}/disable"), None).await;
        assert_eq!(status, 200, "{info}");
        info
    }

    /// Espera o estado de execução satisfazer `ok` (até `secs`).
    async fn wait_runtime(&self, id: &str, secs: u64, ok: impl Fn(&Option<Runtime>) -> bool) -> Option<Runtime> {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let runtime = self.hosts.runtime(id);
            if ok(&runtime) {
                return runtime;
            }
            assert!(Instant::now() < deadline, "{id}: o estado ficou em {runtime:?}; log: {:#?}", self.log(id));
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn wait_log(&self, id: &str, secs: u64, ok: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while !self.log(id).iter().any(|l| ok(l)) {
            assert!(Instant::now() < deadline, "{id}: o log não chegou lá: {:#?}", self.log(id));
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn log(&self, id: &str) -> Vec<String> {
        self.hosts.logs(id).into_iter().map(|l| format!("[{}] {}", l.stream, l.line)).collect()
    }

    fn cursor(&self, id: &str) -> Option<u64> {
        self.manager.load_setting::<Option<u64>>(&format!("plugin-cursor:{id}")).unwrap()
    }

    fn task_spec(&self, scheduled: bool) -> av_core::TaskSpec {
        let start_at = scheduled.then(|| chrono::Utc::now() + chrono::Duration::days(1));
        av_core::TaskSpec {
            start_at,
            ..serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": self.root.join("projeto") })).unwrap()
        }
    }
}

fn running(r: &Option<Runtime>) -> bool {
    matches!(r, Some(Runtime::Running))
}

/// Algum processo da máquina tem `marca` no argv?
fn alive(marca: &str) -> bool {
    let out = std::process::Command::new("ps").args(["-A", "-o", "args="]).output().expect("ps");
    String::from_utf8_lossy(&out.stdout).lines().any(|l| l.contains(marca) && !l.contains("ps -A"))
}

async fn wait_gone(marca: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(marca) {
        assert!(Instant::now() < deadline, "processo com {marca} continua vivo");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn plugin_ligado_sobe_e_desligado_ou_alterado_para() {
    if !sandbox_ready() {
        return;
    }
    let Some(binary) = example_binary() else { return };
    let d = Daemon::sandboxed();
    let dir = d.install("exemplo", &manifesto("exemplo", true, true), Some(&binary));
    d.install("parado", &manifesto("parado", true, true), Some(&binary));
    let marca = dir.join("bin/plugin").display().to_string();

    // Instalado e não ligado: não sobe.
    d.hosts.sync().await;
    assert_eq!(d.hosts.runtime("exemplo"), None);
    assert!(!alive(&marca));

    let info = d.enable("exemplo").await;
    assert_eq!(info["status"], "enabled");
    d.wait_runtime("exemplo", 10, running).await;
    assert!(alive(&marca), "o processo do plugin está de pé");
    let (_, list) = d.call(Method::GET, "/api/plugins", None).await;
    let runtime = |list: &Value, id: &str| list.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["runtime"].clone();
    assert_eq!(runtime(&list, "exemplo"), "running");
    assert_eq!(runtime(&list, "parado"), "not_started");
    d.wait_log("exemplo", 5, |l| l.contains("[plugin] iniciado: \"exemplo\"")).await;
    d.wait_log("exemplo", 5, |l| l.starts_with("[stderr] plugin de exemplo no ar (AV_PLUGIN_ID=exemplo)")).await;
    let (status, logs) = d.call(Method::GET, "/api/plugins/exemplo/logs", None).await;
    assert_eq!(status, 200);
    assert!(logs.as_array().unwrap().iter().any(|l| l["stream"] == "plugin" && l["level"] == "info"), "{logs}");
    // O arquivo de log fica fora da pasta do plugin.
    assert!(d.root.join("plugin-logs/exemplo.log").is_file());
    assert!(!dir.join("data").read_dir().unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("log")));

    // Desligar encerra o processo.
    let info = d.disable("exemplo").await;
    assert_eq!(info["runtime"], "not_started");
    wait_gone(&marca).await;

    // Ligado de novo e com o manifesto alterado (pede rede): volta a pedir aprovação e para.
    d.enable("exemplo").await;
    d.wait_runtime("exemplo", 10, running).await;
    let alterado = manifesto("exemplo", true, true).replace("network = false", "network = true");
    std::fs::write(dir.join("plugin.toml"), alterado).unwrap();
    d.wait_runtime("exemplo", 10, Option::is_none).await;
    wait_gone(&marca).await;
    let (_, list) = d.call(Method::GET, "/api/plugins", None).await;
    let exemplo = list.as_array().unwrap().iter().find(|p| p["id"] == "exemplo").unwrap();
    assert_eq!(exemplo["status"], "needs_approval");
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn plugin_que_trava_no_initialize_fica_crashed() {
    if !sandbox_ready() {
        return;
    }
    let d = Daemon::new(HostOptions { timings: Timings { init: Duration::from_millis(500), ..fast() }, ..HostOptions::default() });
    let marca = "travado-no-initialize-7";
    d.install("travado", &manifesto_sh("travado", &format!("while read l; do :; done # {marca}")), None);
    d.enable("travado").await;
    let runtime = d.wait_runtime("travado", 10, |r| matches!(r, Some(Runtime::Crashed(_)))).await;
    let reason = runtime.unwrap().reason().unwrap().to_owned();
    assert!(reason.contains("initialize"), "{reason}");
    wait_gone(marca).await;
    // Fica assim: a reconciliação não sobe de novo.
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(matches!(d.hosts.runtime("travado"), Some(Runtime::Crashed(_))));
    let (_, list) = d.call(Method::GET, "/api/plugins", None).await;
    assert_eq!(list[0]["runtime"], "crashed");
    assert!(list[0]["runtime_reason"].as_str().unwrap().contains("initialize"));
    // Desligar e ligar tenta de novo.
    d.disable("travado").await;
    d.enable("travado").await;
    d.wait_runtime("travado", 5, |r| matches!(r, Some(Runtime::Starting))).await;
    d.hosts.shutdown().await;
    wait_gone(marca).await;
}

#[tokio::test]
async fn tres_quedas_param_de_reiniciar() {
    if !sandbox_ready() {
        return;
    }
    let d = Daemon::sandboxed();
    // Responde ao initialize (o primeiro pedido tem id 1) e cai logo depois.
    let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{}}'; sleep 0.3; exit 3"#;
    d.install("instavel", &manifesto_sh("instavel", script), None);
    d.enable("instavel").await;
    let runtime = d.wait_runtime("instavel", 15, |r| matches!(r, Some(Runtime::Crashed(_)))).await;
    let reason = runtime.unwrap().reason().unwrap().to_owned();
    assert!(reason.contains("3 quedas") && reason.contains("código 3"), "{reason}");
    let log = d.log("instavel");
    assert_eq!(log.iter().filter(|l| l.contains("estado: rodando")).count(), 3, "{log:#?}");
    assert_eq!(log.iter().filter(|l| l.contains("reiniciando em")).count(), 2, "{log:#?}");
    // Não reinicia mais.
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(d.log("instavel").iter().filter(|l| l.contains("estado: rodando")).count(), 3);
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn desligamento_do_daemon_nao_deixa_processo_vivo() {
    if !sandbox_ready() {
        return;
    }
    let Some(binary) = example_binary() else { return };
    let d = Daemon::sandboxed();
    let dir = d.install("exemplo", &manifesto("exemplo", true, false), Some(&binary));
    // Um que ignora o SIGTERM e deixa um neto em segundo plano.
    let marca = "neto-do-plugin-9";
    let script = format!(r#"trap '' TERM; sleep 999 & read l; echo '{{"jsonrpc":"2.0","id":1,"result":{{}}}}'; while :; do sleep 1; done # {marca}"#);
    d.install("teimoso", &manifesto_sh("teimoso", &script), None);
    d.enable("exemplo").await;
    d.enable("teimoso").await;
    d.wait_runtime("exemplo", 10, running).await;
    d.wait_runtime("teimoso", 10, running).await;
    let exemplo = dir.join("bin/plugin").display().to_string();
    assert!(alive(&exemplo) && alive(marca));

    d.hosts.shutdown().await;
    // `shutdown` só volta com tudo encerrado.
    assert!(!alive(&exemplo), "o plugin de exemplo sobreviveu");
    assert!(!alive(marca), "o plugin teimoso sobreviveu");
    assert!(!alive("sleep 999"), "o neto sobreviveu");
    // Depois do desligamento nada sobe.
    d.hosts.sync().await;
    assert_eq!(d.hosts.runtime("exemplo"), None);
}

#[tokio::test]
async fn sem_sandbox_fica_bloqueado_e_nada_roda() {
    fn indisponivel() -> Availability {
        Availability::Unavailable { reason: "bubblewrap ausente (teste)".into() }
    }
    let d = Daemon::new(HostOptions { timings: fast(), availability: indisponivel, ..HostOptions::default() });
    // Um programa que deixaria a marca se rodasse (programa próprio, e não `/bin/sh`: vale também no Windows,
    // onde os plugins ficam sempre bloqueados).
    let marca = d.root.join("rodou");
    let programa = av_fake_cli::sh(&d.root.join("bloqueado"), &format!("touch '{}'; sleep 30", av_fake_cli::sh_path(&marca)));
    let manifesto = format!("id = \"bloqueado\"\nname = \"bloqueado\"\nversion = \"1\"\napi = 1\ncommand = [{:?}]\n", programa.display().to_string());
    d.install("bloqueado", &manifesto, None);
    d.enable("bloqueado").await;
    let runtime = d.wait_runtime("bloqueado", 5, |r| matches!(r, Some(Runtime::Blocked(_)))).await;
    assert!(runtime.unwrap().reason().unwrap().contains("bubblewrap ausente (teste)"));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!marca.exists(), "o programa do plugin rodou sem sandbox");
    let (_, list) = d.call(Method::GET, "/api/plugins", None).await;
    assert_eq!(list[0]["runtime"], "blocked");
    let (_, system) = d.call(Method::GET, "/api/system", None).await;
    assert_eq!(system["plugin_sandbox"], json!({ "available": false, "reason": "bubblewrap ausente (teste)" }));
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn eventos_de_uma_tarefa_do_comeco_ao_fim() {
    if !sandbox_ready() {
        return;
    }
    let Some(binary) = example_binary() else { return };
    let d = Daemon::sandboxed();
    // Uma mudança de antes de ligar: a primeira vez começa no fim do feed, então ela não chega.
    let antiga = d.manager.submit(d.task_spec(true)).unwrap();
    d.install("exemplo", &manifesto("exemplo", true, false), Some(&binary));
    d.enable("exemplo").await;
    d.wait_runtime("exemplo", 10, running).await;
    let inicio = d.manager.last_change_seq().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while d.cursor("exemplo") != Some(inicio) {
        assert!(Instant::now() < deadline, "o cursor não começou no fim do feed");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let task = d.manager.submit(d.task_spec(false)).unwrap();
    let id = task.id.to_string();
    d.wait_log("exemplo", 15, |l| l.contains(&id) && l.contains("-> completed")).await;
    let log = d.log("exemplo");
    let mine: Vec<&String> = log.iter().filter(|l| l.contains(&id)).collect();
    assert!(mine[0].contains("created"), "{mine:#?}");
    assert!(mine.iter().any(|l| l.contains("queued -> running")), "{mine:#?}");
    assert!(!log.iter().any(|l| l.contains(&antiga.id.to_string())), "a mudança de antes chegou");
    // O cursor acompanha o que foi confirmado.
    let deadline = Instant::now() + Duration::from_secs(5);
    while d.cursor("exemplo") != Some(d.manager.last_change_seq().unwrap()) {
        assert!(Instant::now() < deadline, "o cursor não chegou ao fim");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn cursor_so_avanca_com_confirmacao_e_parado_nao_perde_nada() {
    if !sandbox_ready() {
        return;
    }
    let Some(binary) = example_binary() else { return };
    let d = Daemon::sandboxed();
    d.install("exemplo", &manifesto("exemplo", true, false), Some(&binary));
    let (status, _) = d.call(Method::PUT, "/api/plugins/exemplo/config", Some(json!({ "recusar_mudancas": true }))).await;
    assert_eq!(status, 200);
    d.enable("exemplo").await;
    d.wait_runtime("exemplo", 10, running).await;
    let deadline = Instant::now() + Duration::from_secs(5);
    while d.cursor("exemplo").is_none() {
        assert!(Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let antes = d.cursor("exemplo");

    let recusada = d.manager.submit(d.task_spec(true)).unwrap();
    d.wait_log("exemplo", 10, |l| l.contains("não confirmou")).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(d.cursor("exemplo"), antes, "o cursor avançou sem confirmação");

    // Muda a configuração: o plugin recebe `config_changed` e passa a confirmar.
    d.call(Method::PUT, "/api/plugins/exemplo/config", Some(json!({ "recusar_mudancas": false }))).await;
    d.wait_log("exemplo", 10, |l| l.contains(&recusada.id.to_string()) && l.contains("created")).await;

    // Parado, não perde: o que acontece com ele desligado chega quando volta.
    d.disable("exemplo").await;
    let perdida = d.manager.submit(d.task_spec(true)).unwrap();
    d.enable("exemplo").await;
    d.wait_runtime("exemplo", 10, running).await;
    d.wait_log("exemplo", 10, |l| l.contains(&perdida.id.to_string()) && l.contains("created")).await;
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn ferramentas_so_para_o_preset_que_lista_o_plugin() {
    if !sandbox_ready() {
        return;
    }
    let Some(binary) = example_binary() else { return };
    let d = Daemon::sandboxed();
    // Só ferramentas: sobe sob demanda.
    let dir = d.install("exemplo", &manifesto("exemplo", false, true), Some(&binary));
    d.enable("exemplo").await;
    d.hosts.sync().await;
    assert!(!matches!(d.hosts.runtime("exemplo"), Some(Runtime::Running)), "sob demanda não sobe sozinho");

    let preset = d
        .manager
        .create_preset(av_core::PresetInput {
            name: "Com plugin".into(),
            description: String::new(),
            agent: AgentKind::ClaudeCode,
            model: None,
            effort: None,
            autonomy: av_core::Autonomy::ReadOnly,
            isolated: false,
            instructions: String::new(),
            delegates_to: Vec::new(),
            max_cost_usd: None,
            code_index: false,
            ai_memory: false,
            mcp_servers: Vec::new(),
            plugin_tools: vec!["exemplo".into()],
            commands: Vec::new(),
            connections: Vec::new(),
            skills: Vec::new(),
            avatar: None,
        })
        .unwrap();
    let com = d.manager.submit(av_core::TaskSpec { preset_id: Some(preset.id), ..d.task_spec(true) }).unwrap();
    assert_eq!(com.spec.plugin_tools, ["exemplo"]);
    let sem = d.manager.submit(d.task_spec(true)).unwrap();

    let rpc = |task: uuid::Uuid, method: &'static str, params: Value| {
        let token = d.manager.issue_task_token_for_tests(task);
        let app = d.app.clone();
        async move {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
            let req = Request::post(format!("/mcp/{task}"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(axum::body::Body::from(body.to_string()))
                .unwrap();
            let resp = app.oneshot(req).await.unwrap();
            let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
            serde_json::from_slice::<Value>(&bytes).unwrap()
        }
    };
    let names = |list: &Value| -> Vec<String> {
        list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect()
    };
    // A pasta da tarefa é a de um projeto, então os serviços também vêm; aqui só contam as do plugin.
    let list = rpc(com.id, "tools/list", json!({})).await;
    let from_plugin: Vec<_> = names(&list).into_iter().filter(|n| n.starts_with("exemplo__")).collect();
    assert_eq!(from_plugin, ["exemplo__eco", "exemplo__contar_tarefas"], "{list}");
    assert!(matches!(d.hosts.runtime("exemplo"), Some(Runtime::Running)), "subiu na primeira chamada");
    let init = rpc(com.id, "initialize", json!({})).await;
    assert!(init["result"]["instructions"].as_str().unwrap().contains("Ferramentas exemplo__* (plugin exemplo;"));

    let eco = rpc(com.id, "tools/call", json!({ "name": "exemplo__eco", "arguments": { "texto": "olá" } })).await;
    assert_eq!(eco["result"]["content"][0]["text"], "olá");
    // O plugin chama a API pela ponte, com o escopo tasks:read.
    let contagem = rpc(com.id, "tools/call", json!({ "name": "exemplo__contar_tarefas", "arguments": {} })).await;
    assert!(contagem["result"]["content"][0]["text"].as_str().unwrap().starts_with("status 200"), "{contagem}");

    // A tarefa sem o preset não vê nem chama (fica só com as de orquestração).
    let outras = names(&rpc(sem.id, "tools/list", json!({})).await);
    assert!(!outras.is_empty() && !outras.iter().any(|n| n.starts_with("exemplo__")), "{outras:?}");
    let negada = rpc(sem.id, "tools/call", json!({ "name": "exemplo__eco", "arguments": { "texto": "x" } })).await;
    assert_eq!(negada["result"]["isError"], true);

    // Ocioso, o sob demanda para; a próxima chamada sobe de novo.
    d.wait_runtime("exemplo", 10, |r| matches!(r, Some(Runtime::Stopped))).await;
    wait_gone(&dir.join("bin/plugin").display().to_string()).await;
    let eco = rpc(com.id, "tools/call", json!({ "name": "exemplo__eco", "arguments": { "texto": "de novo" } })).await;
    assert_eq!(eco["result"]["content"][0]["text"], "de novo");
    d.hosts.shutdown().await;
}

/// As fontes do projeto pela API (`provider` de cada uma).
async fn providers(d: &Daemon, project: uuid::Uuid) -> Vec<String> {
    let (status, sources) = d.call(Method::GET, &format!("/api/projects/{project}/integrations"), None).await;
    assert_eq!(status, 200, "{sources}");
    sources.as_array().unwrap().iter().map(|s| s["provider"].as_str().unwrap().to_owned()).collect()
}

#[tokio::test]
async fn fonte_de_work_items_do_plugin_aparece_atende_e_some() {
    if !sandbox_ready() {
        return;
    }
    let Some(binary) = example_binary() else { return };
    let d = Daemon::sandboxed();
    let project = d.manager.projects().unwrap()[0].clone();
    let base = format!("/api/projects/{}", project.id);
    // Só a fonte de work items: sobe sob demanda.
    d.install("exemplo", &manifesto("exemplo", false, false), Some(&binary));
    assert!(providers(&d, project.id).await.is_empty(), "desligado, o plugin não é fonte");

    d.enable("exemplo").await;
    d.hosts.sync().await;
    assert!(!matches!(d.hosts.runtime("exemplo"), Some(Runtime::Running)), "sob demanda não sobe sozinho");
    let (_, sources) = d.call(Method::GET, &format!("{base}/integrations"), None).await;
    assert_eq!(sources, json!([{ "provider": "exemplo", "name": "Exemplo", "label": "Exemplo", "url": "", "binary": "", "available": true, "sprint": false }]));

    let (status, items) = d.call(Method::GET, &format!("{base}/work-items?provider=exemplo&q=segundo"), None).await;
    assert_eq!(status, 200, "{items}");
    assert_eq!(items.as_array().unwrap().len(), 1);
    assert_eq!((&items[0]["id"], &items[0]["provider"]), (&json!("EX-2"), &json!("exemplo")));
    assert!(matches!(d.hosts.runtime("exemplo"), Some(Runtime::Running)), "subiu no primeiro pedido");

    let (status, item) = d.call(Method::GET, &format!("{base}/work-items/EX-1?provider=exemplo"), None).await;
    assert_eq!(status, 200, "{item}");
    assert_eq!(item["body"], format!("Item de exemplo do projeto {}.", project.name));
    assert_eq!(item["url"], "https://exemplo.invalid/itens/EX-1");
    assert_eq!(d.call(Method::GET, &format!("{base}/work-items/EX-9?provider=exemplo"), None).await.0, 404);

    let (_, states) = d.call(Method::GET, &format!("{base}/work-items/EX-1/states?provider=exemplo"), None).await;
    let current: Vec<&str> = states.as_array().unwrap().iter().filter(|s| s["current"] == true).map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(current, ["todo"], "{states}");
    let set = |state: &str| json!({ "provider": "exemplo", "state": state });
    let (status, body) = d.call(Method::POST, &format!("{base}/work-items/EX-1/state"), Some(set("done"))).await;
    assert_eq!(status, 200, "{body}");
    let (_, item) = d.call(Method::GET, &format!("{base}/work-items/EX-1?provider=exemplo"), None).await;
    assert_eq!(item["state"], "done");
    // O erro do plugin chega como 502, com a mensagem dele.
    let (status, body) = d.call(Method::POST, &format!("{base}/work-items/EX-1/state"), Some(set("perdido"))).await;
    assert_eq!(status, 502, "{body}");
    assert!(body["error"].as_str().unwrap().contains("estado desconhecido"), "{body}");

    // Desligado, a fonte some e não atende mais.
    d.disable("exemplo").await;
    assert!(providers(&d, project.id).await.is_empty());
    assert_eq!(d.call(Method::GET, &format!("{base}/work-items?provider=exemplo"), None).await.0, 400);
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn resposta_fora_do_formato_da_fonte_do_plugin_e_descartada() {
    if !sandbox_ready() {
        return;
    }
    let d = Daemon::sandboxed();
    let project = d.manager.projects().unwrap()[0].id;
    let base = format!("/api/projects/{project}");
    // Responde a cada pedido pelo método, com o `id` numérico do pedido.
    let script = r#"while read l; do id=$(printf '%s' "$l" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p'); case "$l" in *'"initialize"'*) r='{}' ;; *'"work_items/list"'*) r='{"items":[{"id":"OK-1","title":"Bom","url":"http://inseguro.example/OK-1"},{"id":"mau id","title":"x"},{"title":"sem id"},"lixo",{"id":"OK-2","title":"Outro","url":"https://seguro.example/OK-2","script":"<x>"}]}' ;; *'"work_items/get"'*) r='{"item":{"id":"OK-1"}}' ;; *'"work_items/states"'*) r='{"states":"nao e lista"}' ;; *) r='{}' ;; esac; echo '{"jsonrpc":"2.0","id":'"$id"',"result":'"$r"'}'; done"#;
    let manifest = format!("{}\n[contributes]\nwork_items = {{ label = \"Ruim\" }}\n", manifesto_sh("ruim", script));
    d.install("ruim", &manifest, None);
    d.enable("ruim").await;
    assert_eq!(providers(&d, project).await, ["ruim"]);

    let (status, items) = d.call(Method::GET, &format!("{base}/work-items?provider=ruim"), None).await;
    assert_eq!(status, 200, "{items}; log: {:#?}", d.log("ruim"));
    let items = items.as_array().unwrap();
    assert_eq!(items.iter().map(|i| i["id"].as_str().unwrap()).collect::<Vec<_>>(), ["OK-1", "OK-2"]);
    assert_eq!(items[0]["url"], "", "url que não é https sai");
    assert_eq!(items[1]["url"], "https://seguro.example/OK-2");
    assert!(items[1].get("script").is_none());
    d.wait_log("ruim", 5, |l| l.contains("work_items/list: item 1 descartado")).await;
    assert_eq!(d.log("ruim").iter().filter(|l| l.contains("descartado")).count(), 3, "{:#?}", d.log("ruim"));

    let (status, body) = d.call(Method::GET, &format!("{base}/work-items/OK-1?provider=ruim"), None).await;
    assert_eq!(status, 502, "{body}");
    assert!(body["error"].as_str().unwrap().contains("fora do formato"), "{body}");
    let (status, _) = d.call(Method::GET, &format!("{base}/work-items/OK-1/states?provider=ruim"), None).await;
    assert_eq!(status, 502);
    d.wait_log("ruim", 5, |l| l.contains("resposta de work_items/states fora do formato")).await;
    d.hosts.shutdown().await;
}
