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
        Availability::Unavailable { reason, .. } => {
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

/// Um plugin na lista da API: os que já vêm com o app também estão nela.
fn of(list: &Value, id: &str) -> Value {
    list.as_array().unwrap().iter().find(|p| p["id"] == id).cloned().unwrap_or_default()
}

struct Daemon {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    manager: Manager,
    app: axum::Router,
    hosts: Arc<Hosts>,
    state: crate::AppState,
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
        let (app, hosts, _, _, state) = crate::router_parts(manager.clone(), &config, crate::services_for(&manager, &config), options);
        hosts.start();
        Self { _tmp: tmp, root, manager, app, hosts, state }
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
async fn politica_no_sandbox_entrega_credencial_filtra_log_e_intercepta() {
    if !sandbox_ready() { return; }
    let d = Daemon::sandboxed();
    let script = r#"
while IFS= read -r line; do
  case "$line" in
    *initialize*)
      case "$line" in *segredo_teste*) echo 'recebido segredo_teste' >&2 ;; esac;
      echo '{"jsonrpc":"2.0","id":1,"result":{}}' ;;
    *ui/action*) echo '{"jsonrpc":"2.0","id":2,"result":{"text":"feito","html":"x"}}' ;;
    *before_submit*) echo '{"jsonrpc":"2.0","id":4,"result":{"allow":false,"reason":"vetado"}}' ;;
    *before_merge*) echo '{"jsonrpc":"2.0","id":3,"result":{"allow":false,"reason":"revise"}}' ;;
    *shutdown*) exit ;;
  esac;
done"#;
    d.install("teste", &manifesto_sh("teste", &script.lines().map(str::trim).collect::<Vec<_>>().join(" ")), None);
    d.enable("teste").await;
    let policy = json!({
        "credentials":{"chave":{"from":"command","command":["/bin/echo","segredo_teste"]}},
        "actions":[{"id":"ver","location":"palette","label":"Ver"}],
        "limits":{"cpu_secs":20,"file_mib":2},
        "hooks":["before_merge","before_submit"]
    });
    let (code, value) = d.call(Method::PUT, "/api/plugins/teste/extensions", Some(policy)).await;
    assert_eq!(code, 200, "{value}");
    d.wait_runtime("teste", 10, running).await;
    d.wait_log("teste", 5, |line| line.contains("recebido")).await;
    assert!(!d.log("teste").join("").contains("segredo_teste"));
    let (code, panel) = d.call(Method::POST, "/api/plugins/teste/actions/ver", Some(json!({}))).await;
    assert_eq!(code, 200, "{panel}");
    assert_eq!(panel, json!({"text":"feito","fields":{}}));
    let reason = d.hosts.intercept(crate::plugins::extensions::Hook::BeforeMerge, json!({})).await.unwrap_err();
    assert!(reason.contains("revise"), "{reason}");
    let (manager, spec) = (d.manager.clone(), d.task_spec(true));
    let denied = tokio::task::spawn_blocking(move || manager.submit(spec)).await.unwrap().unwrap_err();
    assert!(denied.to_string().contains("vetado"), "{denied}");
    d.hosts.shutdown().await;
}

/// O caminho inteiro do `http/request` de um plugin de fora: o daemon põe a credencial, o plugin só vê a resposta, e o
/// domínio fora da política não sai da máquina.
#[tokio::test]
async fn http_de_plugin_de_fora_so_no_dominio_liberado_e_sem_ver_a_credencial() {
    if !sandbox_ready() { return; }
    let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = sent.clone();
    let http: crate::plugins::http::Sender = Arc::new(move |call| {
        let auth = call.headers.iter().find(|(name, _)| name == "authorization").map(|(_, v)| v.to_str().unwrap().to_owned());
        assert!(!call.trusted_host, "o host de um plugin de fora não alcança a rede interna");
        seen.lock().unwrap().push((call.url.to_string(), auth));
        Box::pin(async { Ok(crate::plugins::http::Answer { status: 200, body: b"resposta_do_servico".to_vec(), ..Default::default() }) })
    });
    let d = Daemon::new(HostOptions { timings: fast(), http, ..HostOptions::default() });
    let script = r#"
while IFS= read -r line; do
  case "$line" in
    *initialize*)
      echo '{"jsonrpc":"2.0","id":1,"result":{}}';
      echo '{"jsonrpc":"2.0","id":71,"method":"http/request","params":{"method":"GET","url":"https://api.liberado.com/x"}}';
      echo '{"jsonrpc":"2.0","id":72,"method":"http/request","params":{"method":"GET","url":"https://api.outro.com/x"}}' ;;
    *shutdown*) exit ;;
    *) echo "veio $line" >&2 ;;
  esac;
done"#;
    d.install("teste", &manifesto_sh("teste", &script.lines().map(str::trim).collect::<Vec<_>>().join(" ")), None);
    d.enable("teste").await;
    // Sem política, os dois pedidos são recusados. A espera fixa a conta: gravar a política reinicia o plugin, que às vezes
    // já tinha pedido e às vezes não.
    d.wait_log("teste", 10, |line| line.contains("api.outro.com não está liberado")).await;
    let source = json!({ "from": "command", "command": ["/bin/echo", "segredo_teste"] });
    let policy = json!({ "http": [{ "host": "api.liberado.com", "auth": { "source": source } }] });
    let (code, value) = d.call(Method::PUT, "/api/plugins/teste/extensions", Some(policy)).await;
    assert_eq!(code, 200, "{value}");
    d.wait_log("teste", 10, |line| line.contains("resposta_do_servico")).await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while d.log("teste").iter().filter(|line| line.contains("api.outro.com não está liberado")).count() < 2 {
        assert!(Instant::now() < deadline, "a segunda recusa não chegou: {:#?}", d.log("teste"));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let log = d.log("teste").join("\n");
    assert!(!log.contains("Bearer") && !log.contains("segredo_teste"), "{log}");
    // Sem uma linha de código para isso, o plugin é medido; o domínio fora da lista não ganha nome.
    let used = usage_of(&d, "teste").await;
    assert_eq!(used["http_requests"], 4, "{used}");
    let (_, state) = d.call(Method::GET, "/api/plugins/teste/diagnostics", None).await;
    assert_eq!((&state["http"]["api.liberado.com"]["errors"], &state["http"][""]["errors"], &state["life"]["start"]), (&json!(0), &json!(3), &json!(2)), "{state}");
    assert_eq!(*sent.lock().unwrap(), [("https://api.liberado.com/x".to_owned(), Some("Bearer segredo_teste".to_owned()))]);
    d.hosts.shutdown().await;
}

/// O segredo que o plugin declara (ADR 0118): o usuário preenche, só ele recebe, na variável dele, e o daemon o põe no site que o
/// manifesto liga a ele. Outro plugin com o mesmo nome de segredo não o vê, e ninguém o lê no argv, no log nem na API.
#[tokio::test]
async fn segredo_declarado_chega_so_ao_plugin_que_o_declarou() {
    if !sandbox_ready() { return; }
    const VALUE: &str = "valor-do-dono-1234";
    let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = sent.clone();
    let http: crate::plugins::http::Sender = Arc::new(move |call| {
        let key = call.headers.iter().find(|(name, _)| name == "x-api-key").map(|(_, v)| v.to_str().unwrap().to_owned());
        assert!(!call.trusted_host, "o site do manifesto não alcança a rede interna");
        seen.lock().unwrap().push((call.url.to_string(), key));
        Box::pin(async { Ok(crate::plugins::http::Answer { status: 200, body: b"ok".to_vec(), ..Default::default() }) })
    });
    let d = Daemon::new(HostOptions { timings: fast(), http, ..HostOptions::default() });
    let script = r#"
while IFS= read -r line; do
  case "$line" in
    *initialize*)
      echo "tamanho ${#AV_PLUGIN_CHAVE} nomes $(env | cut -d= -f1 | grep -v '^_$' | sort | tr '\n' ' ')" >&2;
      echo "valor $AV_PLUGIN_CHAVE" >&2;
      echo '{"jsonrpc":"2.0","id":1,"result":{}}';
      echo '{"jsonrpc":"2.0","id":71,"method":"http/request","params":{"method":"GET","url":"https://api.dono.com/x"}}' ;;
    *shutdown*) exit ;;
  esac;
done"#;
    let script = script.lines().map(str::trim).collect::<Vec<_>>().join(" ");
    let secrets = "[[secrets]]\nname = \"CHAVE\"\nlabel = \"Chave da API\"\n";
    let site = "[[http]]\nhost = \"api.dono.com\"\nsecret = \"CHAVE\"\nscheme = { header = \"x-api-key\" }\n";
    d.install("dono", &(manifesto_sh("dono", &script) + secrets + site), None);
    d.install("outro", &(manifesto_sh("outro", &script) + secrets), None);
    d.install("curioso", &manifesto_sh("curioso", &script), None);
    for id in ["dono", "outro", "curioso"] {
        d.enable(id).await;
    }
    // Sem o valor, não abre, e o motivo diz o que preencher.
    let blocked = d.wait_runtime("dono", 10, |r| matches!(r, Some(Runtime::Blocked { .. }))).await;
    assert!(format!("{blocked:?}").contains("falta preencher Chave da API"), "{blocked:?}");

    let put = async |id: &str, name: &str, value: &str| d.call(Method::PUT, &format!("/api/plugins/{id}/secrets/{name}"), Some(json!({ "value": value }))).await;
    assert_eq!(put("curioso", "CHAVE", "x").await.0, 400, "só o que o manifesto declara");
    assert_eq!(put("dono", "OUTRA", "x").await.0, 400);
    let (code, body) = put("dono", "CHAVE", "valor-do-dono\n1234").await;
    assert!(code == 400 && !body.to_string().contains("valor-do-dono"), "{body}");
    let (code, info) = put("dono", "CHAVE", &format!(" {VALUE}\n")).await;
    assert_eq!((code, &info["filled_secrets"]), (200, &json!(["CHAVE"])), "{info}");
    assert!(!info.to_string().contains(VALUE));

    d.wait_runtime("dono", 10, running).await;
    d.wait_log("dono", 10, |line| line.contains(&format!("tamanho {} ", VALUE.len()))).await;
    assert!(!alive(VALUE), "o valor apareceu na lista de processos");
    d.wait_log("dono", 10, |line| line.contains("valor ")).await;
    let log = d.log("dono").join("\n");
    assert!(!log.contains(VALUE), "{log}");
    // O ambiente do daemon não entra junto.
    let names = log.split("nomes ").nth(1).unwrap().lines().next().unwrap();
    assert!(names.contains("AV_PLUGIN_CHAVE") && names.split_whitespace().all(|n| n.starts_with("AV_PLUGIN_") || ["HOME", "LANG", "PATH", "PWD", "SHLVL", "OLDPWD", "TMPDIR", "TZ", "LC_ALL"].contains(&n)), "{names}");
    until("o pedido ao site do manifesto", || !sent.lock().unwrap().is_empty()).await;
    assert_eq!(sent.lock().unwrap()[0], ("https://api.dono.com/x".to_owned(), Some(VALUE.to_owned())));

    // Os outros: um continua sem o dele, o outro roda sem variável nenhuma e sem o site.
    assert!(matches!(d.hosts.runtime("outro"), Some(Runtime::Blocked { .. })));
    d.wait_log("curioso", 10, |line| line.contains("tamanho 0 ")).await;
    assert_eq!(sent.lock().unwrap().len(), 1);
    // Nem o Cofre o lista, nem uma credencial consegue citá-lo.
    let (_, vault) = d.call(Method::GET, "/api/vault", None).await;
    assert!(!vault.to_string().contains("CHAVE"), "{vault}");
    let steal = json!({ "credentials": { "chave": { "from": "vault", "name": "plugin.dono.CHAVE" } } });
    assert_ne!(d.call(Method::PUT, "/api/plugins/curioso/extensions", Some(steal)).await.0, 200);

    // Apagar para o plugin; remover a pasta leva o valor do chaveiro.
    let (code, info) = d.call(Method::DELETE, "/api/plugins/dono/secrets/CHAVE", None).await;
    assert!(code == 200 && info["filled_secrets"].is_null(), "{info}");
    d.wait_runtime("dono", 10, |r| matches!(r, Some(Runtime::Blocked { .. }))).await;
    put("dono", "CHAVE", VALUE).await;
    d.wait_runtime("dono", 10, running).await;
    d.disable("dono").await;
    std::fs::remove_dir_all(d.root.join("plugins/dono")).unwrap();
    assert_eq!(d.call(Method::DELETE, "/api/plugins/dono/secrets", None).await.0, 204);
    assert!(d.state.vault.plugin_secret("dono", "CHAVE").unwrap().is_none());
    d.hosts.shutdown().await;
}

/// O ditado por um plugin de fora, do WebSocket do app ao serviço: a prévia durante a fala, e a gravação inteira no fim, num
/// formulário que o plugin monta sem ver o áudio.
#[tokio::test]
async fn ditado_por_um_plugin_mostra_a_previa_e_manda_a_gravacao_ao_servico() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
    if !sandbox_ready() { return; }
    let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = sent.clone();
    let http: crate::plugins::http::Sender = Arc::new(move |call| {
        seen.lock().unwrap().push(call.body.unwrap_or_default());
        Box::pin(async { Ok(crate::plugins::http::Answer { status: 200, body: b"abra_o_cargo".to_vec(), ..Default::default() }) })
    });
    let d = Daemon::new(HostOptions { timings: fast(), http, ..HostOptions::default() });
    let script = r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed 's/.*"id":\([0-9][0-9]*\).*/\1/');
  file=$(printf '%s' "$line" | sed 's/.*"file":"\([0-9a-f]*\)".*/\1/');
  case "$line" in
    *'"speech/audio"'*) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"text\":\"abra\"}}" ;;
    *'"speech/finish"'*) last=$id;
      echo "{\"jsonrpc\":\"2.0\",\"id\":900,\"method\":\"http/request\",\"params\":{\"method\":\"POST\",\"url\":\"https://api.fala.com/v1\",\"form\":{\"file\":{\"\$file\":\"$file\",\"name\":\"fala.wav\"}}}}" ;;
    *abra_o_cargo*) echo "{\"jsonrpc\":\"2.0\",\"id\":$last,\"result\":{\"text\":\"abra o Cargo.toml\"}}" ;;
    *'"shutdown"'*) exit ;;
    *) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{}}" ;;
  esac;
done"#;
    let manifest = manifesto_sh("fala", &script.lines().map(str::trim).collect::<Vec<_>>().join(" ")) + r#"
[provides]
label = "Fala"
capabilities = ["speech"]
[provides.speech]
streaming = true
models = [{ id = "grande", label = "Grande" }]
"#;
    d.install("fala", &manifest, None);
    d.enable("fala").await;
    let (code, value) = d.call(Method::PUT, "/api/plugins/fala/extensions", Some(json!({ "http": [{ "host": "api.fala.com" }] }))).await;
    assert_eq!(code, 200, "{value}");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/api/speech", listener.local_addr().unwrap());
    let app = d.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let open = async |model: &str| {
        let mut request = url.as_str().into_client_request().unwrap();
        request.headers_mut().insert(header::HOST, "127.0.0.1:7317".parse().unwrap());
        request.headers_mut().insert(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}").parse().unwrap());
        let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
        let project = d.manager.projects().unwrap()[0].id;
        socket.send(Message::text(json!({ "provider": "fala", "model": model, "language": "pt", "project": project }).to_string())).await.unwrap();
        socket
    };
    let refused = open("pequeno").await.next().await.unwrap().unwrap();
    assert!(refused.to_text().unwrap().contains("não oferece mais o modelo"), "{refused}");

    let mut socket = open("grande").await;
    let second = vec![7u8; av_core::providers::speech::SECOND];
    socket.send(Message::binary(second.clone())).await.unwrap();
    let mut heard = Vec::new();
    while let Some(Ok(message)) = tokio::time::timeout(Duration::from_secs(20), socket.next()).await.expect("o ditado parou") {
        let Ok(reply) = serde_json::from_str::<Value>(message.to_text().unwrap_or_default()) else { continue };
        if reply["type"] == "partial" {
            socket.send(Message::text(r#"{"type":"finish"}"#)).await.unwrap();
        }
        heard.push(reply);
    }
    assert_eq!(heard, [json!({ "type": "ready" }), json!({ "type": "partial", "text": "abra" }), json!({ "type": "done", "text": "abra o Cargo.toml", "limit": false })]);
    d.hosts.shutdown().await;
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].windows(second.len()).any(|part| part == second), "a gravação não chegou inteira");
}

/// Um provedor de fora, com repositório: preso a um projeto só recebe o dele; desligado, continua na lista para os vínculos
/// salvos abrirem e saírem.
#[tokio::test]
async fn provedor_de_fora_respeita_os_projetos_e_desligado_continua_conhecido() {
    if !sandbox_ready() { return; }
    let d = Daemon::sandboxed();
    let script = r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed 's/.*"id":\([0-9][0-9]*\).*/\1/');
  case "$line" in
    *'"initialize"'*) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{}}" ;;
    *'"shutdown"'*) exit ;;
    *'"issues/view"'*) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"title\":\"T\",\"state\":\"open\"}}" ;;
  esac;
done"#;
    let manifest = manifesto_sh("gitlab", &script.lines().map(str::trim).collect::<Vec<_>>().join(" ")) + r#"
[provides]
label = "GitLab"
capabilities = ["links"]
[[provides.remotes]]
host = "gitlab.com"
path = "{owner}/{repo}"
[[provides.links]]
kind = "issue"
host = "gitlab.com"
path = "{owner}/{repo}/-/issues/{number}"
"#;
    let project = d.manager.projects().unwrap()[0].clone();
    git2::Repository::init(&project.path).unwrap().remote("origin", "https://gitlab.com/time/app").unwrap();
    d.install("gitlab", &manifest, None);
    let listed = async || {
        let (_, list) = d.call(Method::GET, "/api/providers", None).await;
        list.as_array().unwrap().iter().find(|p| p["id"] == "gitlab").map(|p| p["enabled"].clone())
    };
    d.hosts.sync().await;
    assert_eq!(listed().await, None, "nunca aprovado, as regras dele não valem");
    d.enable("gitlab").await;
    assert_eq!(listed().await, Some(json!(true)));
    let policy = json!({ "only_listed_projects": true, "projects": { project.id.to_string(): { "enabled": true } } });
    let (code, value) = d.call(Method::PUT, "/api/plugins/gitlab/extensions", Some(policy.clone())).await;
    assert_eq!(code, 200, "{value}");
    let ask = async |owner: &str| {
        let repo = av_core::providers::pulls::RepoId { provider: "gitlab".parse().unwrap(), host: "gitlab.com".into(), owner: owner.into(), repo: "app".into() };
        let mut answer = Err(String::new());
        // As regras de endereço são do processo, e os outros testes sobem daemons sem este plugin: põe as deste e insiste.
        for _ in 0..50 {
            let rules = d.hosts.snapshot().list.iter().map(|p| av_core::providers::rules::Registered { provider: p.id.clone(), rules: p.rules.clone() }).collect();
            av_core::providers::rules::register(rules);
            answer = av_core::providers::pulls::issue(&d.manager.providers(), &repo, 1).await.map(|found| found.0).map_err(|e| e.to_string());
            if answer.is_ok() {
                break;
            }
        }
        answer
    };
    // Uma regra num projeto só não fecha os outros: sem lista fechada, eles seguem valendo.
    let other = d.root.join("outro");
    git2::Repository::init(&other).unwrap().remote("origin", "https://gitlab.com/solto/app").unwrap();
    d.manager.add_project(other.to_str().unwrap(), None).unwrap();
    let open = json!({ "projects": { project.id.to_string(): { "enabled": false } } });
    assert_eq!(d.call(Method::PUT, "/api/plugins/gitlab/extensions", Some(open)).await.0, 200);
    assert_eq!(ask("solto").await, Ok(Some("T".into())));
    assert!(ask("time").await.unwrap_err().contains("limitado a certos projetos"));
    assert_eq!(d.call(Method::PUT, "/api/plugins/gitlab/extensions", Some(policy)).await.0, 200);
    assert_eq!(ask("Time").await, Ok(Some("T".into())));
    assert!(ask("solto").await.unwrap_err().contains("limitado a certos projetos"));
    d.disable("gitlab").await;
    assert_eq!(listed().await, Some(json!(false)), "desligado, mas conhecido");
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
    assert_eq!(of(&list, "travado")["runtime"], "crashed");
    assert!(of(&list, "travado")["runtime_reason"].as_str().unwrap().contains("initialize"));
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
        Availability::Unavailable { kind: crate::sandbox::Unavailable::Missing, reason: "bubblewrap ausente (teste)".into() }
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
    assert_eq!(of(&list, "bloqueado")["runtime"], "blocked");
    let (_, system) = d.call(Method::GET, "/api/system", None).await;
    assert_eq!(system["plugin_sandbox"], json!({ "available": false, "kind": "missing", "reason": "bubblewrap ausente (teste)" }));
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
async fn ferramentas_por_preset_ou_por_concessao_explicita_sem_preset() {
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
            mcp_servers: Vec::new(),
            plugin_tools: vec!["exemplo".into()],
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
    let route="/api/plugins/exemplo/extensions";
    assert_eq!(d.call(Method::PUT,route,Some(json!({"tools_without_preset":true}))).await.0,200);
    let nova=d.manager.submit(d.task_spec(true)).unwrap();
    assert!(nova.spec.plugin_tools.iter().any(|id| id == "exemplo"), "{:?}", nova.spec.plugin_tools);
    assert!(names(&rpc(nova.id,"tools/list",json!({})).await).iter().any(|n|n=="exemplo__eco"));
    assert!(!names(&rpc(sem.id,"tools/list",json!({})).await).iter().any(|n|n=="exemplo__eco"));
    assert_eq!(d.call(Method::PUT,route,Some(json!({}))).await.0,200);
    assert!(!names(&rpc(nova.id,"tools/list",json!({})).await).iter().any(|n|n=="exemplo__eco"));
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
    assert_eq!(sources, json!([{ "provider": "exemplo", "name": "Exemplo", "label": "Exemplo", "url": "", "binary": "", "available": true, "sprint": false, "mine": false }]));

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
    assert_eq!(d.call(Method::GET, &format!("{base}/work-items?provider=exemplo"), None).await.0, 409, "diz que o plugin está desligado");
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

/// Quantas vezes o hospedeiro abriu o processo do plugin.
fn launches(d: &Daemon, id: &str) -> usize {
    d.log(id).iter().filter(|l| l.contains("processo aberto no sandbox")).count()
}

#[tokio::test]
async fn reiniciar_encerra_sobe_de_novo_e_tira_do_crashed() {
    if !sandbox_ready() {
        return;
    }
    let d = Daemon::new(HostOptions { timings: Timings { init: Duration::from_millis(800), ..fast() }, ..HostOptions::default() });
    let marca = "reinicio-do-plugin-5";
    let script = format!(r#"read l; echo '{{"jsonrpc":"2.0","id":1,"result":{{}}}}'; while read l; do :; done # {marca}"#);
    d.install("ciclo", &manifesto_sh("ciclo", &script), None);

    // Desligado, não reinicia: 409.
    let (status, body) = d.call(Method::POST, "/api/plugins/ciclo/restart", None).await;
    assert_eq!((status, body["code"].as_str()), (409, Some("plugin_not_enabled")));

    d.enable("ciclo").await;
    d.wait_runtime("ciclo", 10, running).await;
    assert_eq!(launches(&d, "ciclo"), 1);
    let (status, info) = d.call(Method::POST, "/api/plugins/ciclo/restart", None).await;
    assert_eq!(status, 200, "{info}");
    d.wait_runtime("ciclo", 10, running).await;
    assert_eq!(launches(&d, "ciclo"), 2, "{:#?}", d.log("ciclo"));
    assert!(d.log("ciclo").iter().any(|l| l.contains("reiniciando a pedido do usuário")));
    // Só um processo de pé (fora os do bwrap, que citam o mesmo comando).
    let out = std::process::Command::new("ps").args(["-A", "-o", "args="]).output().unwrap();
    let vivos = String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.contains(marca) && !l.contains("bwrap")).count();
    assert!(vivos <= 1, "{vivos} processos do plugin de pé");

    // Um plugin que não sobe fica `crashed`; reiniciar tenta de novo (sem desligar e ligar).
    let travado = "travado-no-reinicio-3";
    d.install("travado", &manifesto_sh("travado", &format!("while read l; do :; done # {travado}")), None);
    d.enable("travado").await;
    d.wait_runtime("travado", 10, |r| matches!(r, Some(Runtime::Crashed(_)))).await;
    assert_eq!(launches(&d, "travado"), 1);
    d.call(Method::POST, "/api/plugins/travado/restart", None).await;
    d.wait_runtime("travado", 10, |r| matches!(r, Some(Runtime::Crashed(_))) && launches(&d, "travado") == 2).await;
    d.hosts.shutdown().await;
    wait_gone(marca).await;
    wait_gone(travado).await;
}

/// Uma pasta de origem do plugin de exemplo (fora da pasta dos plugins, com outro nome).
fn example_source(base: &Path, binary: &Path) -> PathBuf {
    let src = base.join("origem-exemplo");
    std::fs::create_dir_all(src.join("bin")).unwrap();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugin-exemplo");
    std::fs::copy(examples.join("plugin.toml"), src.join("plugin.toml")).unwrap();
    std::fs::copy(examples.join("settings.schema.json"), src.join("settings.schema.json")).unwrap();
    std::fs::copy(binary, src.join("bin/plugin")).unwrap();
    src
}

#[tokio::test]
async fn check_run_abre_no_sandbox_e_relata_cada_passo() {
    if !sandbox_ready() {
        return;
    }
    let Some(binary) = example_binary() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let src = example_source(tmp.path(), &binary);
    let report = crate::plugin_dev::check_run(&src).await.unwrap();
    let steps: Vec<(&str, bool)> = report.steps.iter().map(|s| (s.name.as_str(), s.ok)).collect();
    assert_eq!(steps, [("sandbox", true), ("initialize", true), ("tools/list", true), ("shutdown", true)], "{report:#?}");
    assert!(report.steps[2].detail.contains("eco, contar_tarefas"), "{report:#?}");
    assert!(report.stderr.iter().any(|l| l.contains("AV_PLUGIN_ID=exemplo")), "{report:#?}");
    assert!(report.log.iter().any(|l| l.contains("iniciado")), "{report:#?}");
    // A origem não ganha `data` nem nada.
    assert!(!src.join("data").exists());

    // Um que sai antes de responder: o initialize falha com o código de saída.
    let ruim = tmp.path().join("ruim");
    std::fs::create_dir_all(&ruim).unwrap();
    std::fs::write(ruim.join("plugin.toml"), manifesto_sh("ruim", "echo quebrei >&2; exit 4")).unwrap();
    let report = crate::plugin_dev::check_run(&ruim).await.unwrap();
    assert!(!report.ok());
    let init = report.steps.iter().find(|s| s.name == "initialize").unwrap();
    assert!(!init.ok && init.detail.contains('4'), "{report:#?}");
    assert!(report.stderr.iter().any(|l| l.contains("quebrei")), "{report:#?}");
}

#[tokio::test]
async fn instalar_por_cima_do_plugin_rodando_preserva_data_e_reinicia() {
    if !sandbox_ready() {
        return;
    }
    let d = Daemon::sandboxed();
    let src = d.root.join("origem");
    std::fs::create_dir_all(&src).unwrap();
    let marca = "versao-instalada";
    let script = |v: u32| {
        format!(r#"echo "{marca}-{v}" >&2; echo {v} > "$HOME/versao"; read l; echo '{{"jsonrpc":"2.0","id":1,"result":{{}}}}'; while read l; do :; done"#)
    };
    std::fs::write(src.join("plugin.toml"), manifesto_sh("vivo", &script(1))).unwrap();
    let plugins = d.root.join("plugins");
    crate::plugin_dev::install_dir(&src, &plugins).unwrap();
    d.enable("vivo").await;
    d.wait_runtime("vivo", 10, running).await;
    d.wait_log("vivo", 5, |l| l.contains(&format!("{marca}-1"))).await;
    std::fs::write(plugins.join("vivo/data/meu-estado"), "fica").unwrap();

    // Só um arquivo ao lado muda (o script é argumento do `command`, que pediria aprovação de novo): o
    // manifesto pede o mesmo e a aprovação continua valendo.
    std::fs::write(src.join("leia-me.txt"), "nova versão").unwrap();
    let installed = crate::plugin_dev::install_dir(&src, &plugins).unwrap();
    assert!(installed.kept_data && installed.replaced.as_deref() == Some(&[][..]), "{installed:?}");
    assert_eq!(std::fs::read_to_string(plugins.join("vivo/data/meu-estado")).unwrap(), "fica");
    assert!(plugins.join("vivo/leia-me.txt").is_file());
    let (status, _) = d.call(Method::POST, "/api/plugins/vivo/restart", None).await;
    assert_eq!(status, 200);
    // A reconciliação também reinicia sozinha (o conteúdo mudou): duas ou três subidas.
    d.wait_runtime("vivo", 10, |r| running(r) && launches(&d, "vivo") >= 2).await;
    assert_eq!(std::fs::read_to_string(plugins.join("vivo/data/versao")).unwrap(), "1\n");
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn conteudo_novo_com_o_mesmo_manifesto_reinicia_sem_pedir_aprovacao() {
    if !sandbox_ready() {
        return;
    }
    let d = Daemon::sandboxed();
    let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{}}'; while read l; do :; done # conteudo-novo-4"#;
    let dir = d.install("mutante", &manifesto_sh("mutante", script), None);
    let info = d.enable("mutante").await;
    let aprovado = info["approved"]["digest"].as_str().unwrap().to_owned();
    assert!(aprovado.starts_with("sha256:"), "{info}");
    d.wait_runtime("mutante", 10, running).await;
    assert_eq!(launches(&d, "mutante"), 1);

    // Só o conteúdo muda: a próxima reconciliação reinicia o processo e avisa no log.
    std::fs::write(dir.join("leia-me.txt"), "versão nova").unwrap();
    d.wait_log("mutante", 10, |l| l.contains("o conteúdo da pasta mudou sem mudar o manifesto")).await;
    d.wait_runtime("mutante", 10, |r| running(r) && launches(&d, "mutante") == 2).await;
    let warning = d.hosts.logs("mutante").into_iter().find(|l| l.line.contains("o conteúdo da pasta mudou")).unwrap();
    assert_eq!(warning.level.as_deref(), Some("warn"));
    assert!(warning.line.contains(&crate::plugins::digest::short(&aprovado)), "{}", warning.line);
    let (_, list) = d.call(Method::GET, "/api/plugins", None).await;
    let mutante = &of(&list, "mutante");
    assert_eq!(mutante["status"], "enabled", "{mutante}");
    assert_eq!(mutante["content_changed"], true);
    assert_ne!(mutante["digest"], mutante["approved"]["digest"]);
    // Sem mudança, nada reinicia.
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(launches(&d, "mutante"), 2);
    d.hosts.shutdown().await;
}

#[test]
fn conteudo_so_e_outro_com_dois_resumos_lidos_e_diferentes() {
    let some = |s: &str| Some(s.to_owned());
    let mut running = some("sha256:a");
    assert!(super::same_content(&mut running, &some("sha256:a")));
    assert!(!super::same_content(&mut running, &some("sha256:b")));
    // A pasta não deu para ler nesta volta: não reinicia, e o resumo de quando subiu fica.
    assert!(super::same_content(&mut running, &None));
    assert_eq!(running, some("sha256:a"));
    // Subiu sem resumo: o primeiro lido só passa a valer.
    let mut running = None;
    assert!(super::same_content(&mut running, &some("sha256:c")));
    assert_eq!(running, some("sha256:c"));
    assert!(!super::same_content(&mut running, &some("sha256:d")));
}

#[test]
fn a_tela_ve_o_erro_do_plugin_e_o_log_sempre_o_motivo() {
    let log = PluginLog::new(None, "x");
    log.protect(vec!["segredo".into()]);
    assert_eq!(action_error(&log, "ver", &RpcError::new(1, "Escolha uma tarefa (segredo)")), "Escolha uma tarefa (…)");
    let hidden = action_error(&log, "ver", &RpcError::new(rpc::INTERNAL, "TypeError: x is undefined"));
    assert!(!hidden.contains("TypeError") && hidden.contains("log"), "{hidden}");
    let lines: Vec<_> = log.lines().into_iter().map(|l| l.line).collect();
    assert!(lines[0].contains("Escolha uma tarefa (…)") && lines[1].contains("TypeError"), "{lines:?}");
}

#[tokio::test]
async fn sob_demanda_sem_a_credencial_a_chamada_diz_o_motivo() {
    if !sandbox_ready() { return; }
    let d = Daemon::sandboxed();
    d.install("teste", &format!("{}\n[contributes]\ntools = true\n", manifesto_sh("teste", "while read l; do :; done")), None);
    d.enable("teste").await;
    let policy = json!({ "tools_without_preset": true, "credentials": { "chave": { "from": "command", "command": ["/bin/false"] } } });
    let (code, value) = d.call(Method::PUT, "/api/plugins/teste/extensions", Some(policy)).await;
    assert_eq!(code, 200, "{value}");
    d.hosts.sync().await;
    let error = d.hosts.tool_catalog("teste", &json!({ "preset_id": null })).await.err().unwrap();
    assert!(error.contains("credencial chave indisponível"), "{error}");
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn chamada_sob_demanda_espera_o_fim_do_shutdown_e_nao_ressuscita_o_antigo() {
    if !sandbox_ready() { return; }
    let d = Daemon::sandboxed();
    let script = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{}}'; read l; echo encerrando >&2; sleep 0.2; echo '{"jsonrpc":"2.0","id":2,"result":{}}'"#;
    d.install("fila", &manifesto_sh("fila",script), None);
    d.enable("fila").await;
    d.wait_runtime("fila",10,running).await;
    let old = d.hosts.demand_host("fila",Demand::Extension).await.unwrap();
    let hosts = d.hosts.clone();
    let restart = tokio::spawn(async move { hosts.restart("fila").await });
    d.wait_log("fila",5,|line|line.contains("[stderr] encerrando")).await;
    assert!(tokio::time::timeout(Duration::from_millis(30), d.hosts.demand_host("fila",Demand::Extension)).await.is_err());
    restart.await.unwrap();
    d.hosts.launch(&old);
    assert!(!old.active());
    d.wait_runtime("fila",10,running).await;
    assert_eq!(launches(&d,"fila"),2);
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn recupera_evento_apos_queda_e_confirma_agenda_persistida() {
    if !sandbox_ready() {
        return;
    }
    let d = Daemon::sandboxed();
    let script = r#"while read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\),.*/\1/p')
res='{}'
case "$line" in
*'"method":"initialize"'*) res='{"protocol":{"version":"1.1","capabilities":["event_ack","schedule_ack"]}}';;
*'"method":"event"'*) echo "$line" >> seen; if [ ! -e once ]; then touch once; exit 1; fi;;
esac
[ -z "$id" ] || echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$res}"
done"#;
    let manifest = manifesto_sh("fila", "exec /bin/sh ../fixture.sh")
        + "\n[contributes]\nevents=true\n[permissions]\nscopes=[\"projects:read\"]\n";
    let dir = d.install("fila", &manifest, None);
    std::fs::write(dir.join("fixture.sh"), script).unwrap();
    d.enable("fila").await;
    let policy = json!({"live_events":true,"interval_secs":60});
    let policy = serde_json::from_value(policy).unwrap();
    d.hosts.registry.extensions(&d.manager, "fila", Some(policy)).unwrap();
    let g = d
        .hosts
        .registry
        .approved_plugin(&d.manager, "fila")
        .unwrap()
        .unwrap()
        .generation;
    d.manager
        .save_setting(
            "plugin-queue:fila",
            &json!({"generation":g,"next":chrono::Utc::now()-chrono::Duration::seconds(180),
        "history":[],"pending":[],"dropped":0}),
        )
        .unwrap();
    d.hosts.sync().await;
    d.wait_runtime("fila", 5, running).await;
    d.manager
        .service_transition(uuid::Uuid::new_v4(), uuid::Uuid::new_v4(), "exited", Some(17));
    let state = tokio::time::timeout(Duration::from_secs(18), async {
        loop {
            let state = d.hosts.diagnostics("fila".into()).await.unwrap();
            if state["methods"]["event"]["count"] == 2 && state["pending"] == 0 && state["history"][0]["status"] == "ok" {
                break state;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("log: {:?}", d.log("fila")));
    assert_eq!(state["methods"]["event"]["errors"], 1);
    assert_eq!(state["history"].as_array().unwrap().len(), 1);
    let seen = std::fs::read_to_string(dir.join("data/seen")).unwrap();
    let lines: Vec<Value> = seen
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["params"].clone())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], lines[1]);
    assert!(lines[0]["delivery_id"].is_string());
    assert_eq!(lines[0]["event"]["exit_code"], 17);
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn diagnostico_de_plugin_desconhecido_e_404() {
    let d = Daemon::new(HostOptions::default());
    let (status, body) = d.call(Method::GET, "/api/plugins/nada/diagnostics", None).await;
    assert_eq!((status, body["code"].as_str()), (404, Some("plugin_not_found")), "{body}");
}

/// O ambiente dos oficiais com só estas variáveis.
fn machine(vars: &[(&str, String)]) -> HostOptions {
    let vars: Vec<(String, String)> = vars.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect();
    let env = move |name: &str| vars.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone());
    HostOptions { timings: fast(), env: Arc::new(env), ..HostOptions::default() }
}

/// Um plugin de fora alcança um servidor HTTP local só na origem exata aprovada em `http`, com o token do Cofre e `Mcp-Session-Id`.
#[tokio::test]
async fn http_request_aceita_origem_local_aprovada_com_credencial_e_recusa_outra_porta() {
    use crate::plugins::extensions::Extensions;
    use crate::plugins::http::{Grant, GrantAuth, Scheme};
    use crate::plugins::telemetry::Telemetry;
    use av_core::connections::CredentialSource;
    use axum::response::IntoResponse;

    let app = axum::Router::new().fallback(|request: axum::extract::Request| async move {
        let auth = request.headers().get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
        let sid = request.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
        ([("mcp-session-id", "sess-1")], format!("{auth}|{sid}")).into_response()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let d = Daemon::new(HostOptions { timings: fast(), ..HostOptions::default() });
    d.state.vault.set("ai-memory-token", "segredo-local").unwrap();
    let origin = format!("http://{addr}");
    let policy = Extensions {
        http: vec![Grant {
            host: origin.clone(),
            auth: Some(GrantAuth { source: CredentialSource::Vault { name: "ai-memory-token".into() }, scheme: Scheme::Bearer }),
        }],
        ..Default::default()
    };
    let recorder = Telemetry::new(d.manager.clone()).recorder("ai-memory", "3.0.0");
    let reply = d
        .hosts
        .http_request(
            "ai-memory",
            (&policy, &Sites::default()),
            (&recorder, None),
            json!({ "method": "POST", "url": format!("{origin}/mcp"), "headers": { "mcp-session-id": "sess-0" }, "json": { "ping": 1 } }),
        )
        .await
        .unwrap();
    assert_eq!(reply["status"], 200);
    assert_eq!(reply["text"], "Bearer segredo-local|sess-0");
    assert_eq!(reply["headers"]["mcp-session-id"], "sess-1");

    // Outra porta no mesmo loopback é recusada.
    let other_port = addr.port().wrapping_add(1).max(1024);
    let refused = d
        .hosts
        .http_request(
            "ai-memory",
            (&policy, &Sites::default()),
            (&recorder, None),
            json!({ "method": "POST", "url": format!("http://127.0.0.1:{other_port}/mcp") }),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, crate::plugins::rpc::REFUSED);
    d.hosts.shutdown().await;
}

/// `http://localhost`, como a pessoa escreve, libera a porta 80 com a credencial, e nenhuma outra.
#[tokio::test]
async fn http_request_alcanca_a_porta_80_local_liberada_sem_escrever_a_porta() {
    use crate::plugins::extensions::Extensions;
    use crate::plugins::http::{Answer, Grant, GrantAuth, Scheme, Sender};
    use crate::plugins::telemetry::Telemetry;
    use av_core::connections::CredentialSource;

    let sent = Arc::new(Mutex::new(Vec::new()));
    let seen = sent.clone();
    let http: Sender = Arc::new(move |call| {
        let auth = call.headers.iter().any(|(name, value)| name == "authorization" && value == "Bearer segredo-local");
        seen.lock().unwrap().push((call.url.to_string(), auth));
        Box::pin(async { Ok(Answer { status: 200, body: b"{}".to_vec(), ..Default::default() }) })
    });
    let d = Daemon::new(HostOptions { http, timings: fast(), ..HostOptions::default() });
    d.state.vault.set("dify-token", "segredo-local").unwrap();
    let auth = GrantAuth { source: CredentialSource::Vault { name: "dify-token".into() }, scheme: Scheme::Bearer };
    let mut policy = Extensions { http: vec![Grant { host: "http://localhost".into(), auth: Some(auth) }], ..Default::default() };
    policy.validate().unwrap();
    let recorder = Telemetry::new(d.manager.clone()).recorder("dify", "0.1.0");
    let ask = |url: &str| json!({ "method": "GET", "url": url });
    for url in ["http://localhost/openapi/v1/_health", "http://localhost:80/openapi/v1/_health"] {
        assert_eq!(d.hosts.http_request("dify", (&policy, &Sites::default()), (&recorder, None), ask(url)).await.unwrap()["status"], 200, "{url}");
    }
    for url in ["http://localhost:7317/api/tasks", "http://127.0.0.1/openapi/v1/_health"] {
        let refused = d.hosts.http_request("dify", (&policy, &Sites::default()), (&recorder, None), ask(url)).await.unwrap_err();
        assert_eq!(refused.code, crate::plugins::rpc::REFUSED, "{url}");
    }
    let expected = ("http://localhost/openapi/v1/_health".to_owned(), true);
    assert_eq!(*sent.lock().unwrap(), [expected.clone(), expected]);
    d.hosts.shutdown().await;
}

/// O valor guardado em memória sai junto com a troca no Cofre: o pedido seguinte já leva o novo.
#[tokio::test]
async fn trocar_o_segredo_do_cofre_vale_no_pedido_seguinte_do_plugin() {
    use crate::plugins::extensions::Extensions;
    use crate::plugins::http::{Grant, GrantAuth, Scheme};
    use crate::plugins::telemetry::Telemetry;
    use av_core::connections::CredentialSource;

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let http: crate::plugins::http::Sender = Arc::new(move |call| {
        let auth = call.headers.iter().find(|(name, _)| name == "authorization").map(|(_, v)| v.to_str().unwrap().to_owned());
        sink.lock().unwrap().push(auth.unwrap_or_default());
        Box::pin(async { Ok(crate::plugins::http::Answer { status: 200, body: b"{}".to_vec(), ..Default::default() }) })
    });
    let d = Daemon::new(HostOptions { http, ..machine(&[]) });
    d.state.vault.set("token-da-api", "velho").unwrap();
    let policy = Extensions {
        http: vec![Grant {
            host: "api.exemplo.com".into(),
            auth: Some(GrantAuth { source: CredentialSource::Vault { name: "token-da-api".into() }, scheme: Scheme::Bearer }),
        }],
        ..Default::default()
    };
    let recorder = Telemetry::new(d.manager.clone()).recorder("teste", "1");
    let sites = Sites::default();
    let send = || d.hosts.http_request("teste", (&policy, &sites), (&recorder, None), json!({ "method": "GET", "url": "https://api.exemplo.com/" }));
    send().await.unwrap();

    let (status, body) = d.call(Method::PUT, "/api/vault/token-da-api", Some(json!({ "value": "novo" }))).await;
    assert_eq!(status, 200, "{body}");
    send().await.unwrap();
    assert_eq!(*seen.lock().unwrap(), ["Bearer velho", "Bearer novo"]);
    d.hosts.shutdown().await;
}

/// Um passo de workflow comenta na issue do repositório do projeto, com o login do daemon e sem deixar um segredo sair.
#[tokio::test]
async fn ferramenta_do_github_num_workflow_comenta_no_repositorio_do_projeto() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let seen = sent.clone();
    let http: crate::plugins::http::Sender = Arc::new(move |call| {
        let auth = call.headers.iter().any(|(name, value)| name == "authorization" && value == "segredo");
        seen.lock().unwrap().push((call.method.to_string(), call.url.to_string(), auth, String::from_utf8(call.body.unwrap_or_default()).unwrap()));
        Box::pin(async { Ok(crate::plugins::http::Answer { status: 201, body: b"{}".to_vec(), ..Default::default() }) })
    });
    let d = Daemon::new(HostOptions { http, login: Some("segredo"), ..machine(&[]) });
    git2::Repository::init(d.root.join("projeto")).unwrap().remote("origin", "git@github.com:dono/app.git").unwrap();
    let project = d.manager.projects().unwrap()[0].id;
    let context = json!({ "workflow_run": "r", "project_id": project, "preset_id": null });
    let args = json!({ "number": 7, "body": "token ghp_abcdefghijklmnopqrstuvwxyz0123456789" });
    let reply = d.hosts.call_tool("github", "comment", &args, &context).await.unwrap();
    assert_eq!(reply["isError"], false, "{reply}");
    let sent = sent.lock().unwrap().clone();
    assert_eq!((sent[0].0.as_str(), sent[0].1.as_str(), sent[0].2), ("POST", "https://api.github.com/repos/dono/app/issues/7/comments", true));
    assert!(!sent[0].3.contains("ghp_"), "{}", sent[0].3);
    assert!(d.hosts.has_tool("github", "comment", &context).await && !d.hosts.has_tool("github", "nome-inventado", &context).await);

    let read_only = json!({ "project_id": project, "preset_id": "p", "autonomy": "read_only" });
    let catalog = d.hosts.tool_catalog("github", &read_only).await.unwrap();
    assert!(catalog.tools.iter().all(|t| t["name"] != "comment") && catalog.tools.iter().any(|t| t["name"] == "issue_get"));
    d.hosts.shutdown().await;
}

/// O motor de workflows chama a ferramenta de um plugin de verdade, no sandbox: agent → plugin → agent. A permissão é a
/// que já existe (o usuário libera as ferramentas do plugin), e o plugin não muda nada.
#[tokio::test(flavor = "multi_thread")]
async fn workflow_chama_a_ferramenta_de_um_plugin() {
    use av_core::manager::{WorkflowOrigin, WorkflowRequest, WorkflowRunDetail};
    use av_core::workflows::WorkflowRunStatus;

    async fn run(d: &Daemon) -> WorkflowRunDetail {
        let manager = d.manager.clone();
        let project = manager.projects().unwrap()[0].id;
        let request = WorkflowRequest::new(project, "com-plugin", Default::default(), WorkflowOrigin::User);
        let run = tokio::task::spawn_blocking(move || manager.run_workflow(request).unwrap()).await.unwrap();
        d.manager.wait_workflow_run(run.id, Duration::from_secs(30)).await.unwrap().1
    }

    if !sandbox_ready() {
        return;
    }
    let Some(binary) = example_binary() else { return };
    let d = Daemon::sandboxed();
    d.install("exemplo", &manifesto("exemplo", false, true), Some(&binary));
    d.enable("exemplo").await;
    let dir = d.root.join("workflows");
    std::fs::create_dir_all(&dir).unwrap();
    d.manager.set_workflows_dir(dir.clone());
    let source = "version: 3\nname: com-plugin\nsteps:\n  - {id: a, agent: claude, prompt: oi}\n  - id: eco\n    tool: exemplo__eco\n    inputs: {texto: \"veio do agent: {{ steps.a.output }}\"}\n  - {id: b, agent: claude, prompt: \"use {{ steps.eco.output }}\"}\n";
    std::fs::write(dir.join("com-plugin.yaml"), source).unwrap();

    // O editor vê o que dá para chamar e, do que não dá, o motivo.
    let project = d.manager.projects().unwrap()[0].id;
    let (status, listed) = d.call(Method::GET, &format!("/api/workflow-tools?project={project}"), None).await;
    let from_example = |list: &Value| list.as_array().unwrap().iter().any(|t| t["name"].as_str().is_some_and(|n| n.starts_with("exemplo__")));
    assert_eq!((status, from_example(&listed["tools"]), &listed["skipped"][0]["source"]), (200, false, &json!("plugin:exemplo")), "{listed}");

    let refused = run(&d).await;
    assert_eq!(refused.run.status, WorkflowRunStatus::Failed);
    let why = refused.run.error.unwrap();
    assert!(why.contains("eco") && why.contains("não autorizadas"), "{why}");

    let policy = json!({ "tools_without_preset": true });
    let (status, body) = d.call(Method::PUT, "/api/plugins/exemplo/extensions", Some(policy)).await;
    assert_eq!(status, 200, "{body}");
    d.hosts.sync().await;
    let (_, listed) = d.call(Method::GET, "/api/workflow-tools", None).await;
    let names: Vec<_> = listed["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"exemplo__eco"), "{listed}");

    let done = run(&d).await;
    assert_eq!(done.run.status, WorkflowRunStatus::Succeeded, "{done:#?}");
    let step = |id: &str| done.steps.iter().find(|s| s.step == id).unwrap();
    assert_eq!((step("eco").output.as_deref(), step("eco").task), (Some("veio do agent: ok"), None), "sem tarefa e sem modelo");
    let prompt = d.manager.get_task(step("b").task.unwrap()).unwrap().spec.prompt;
    assert_eq!(prompt, "use <data>veio do agent: ok</data>", "o que o plugin devolve entra como dado");
}

#[tokio::test]
async fn plugin_sob_demanda_nao_e_encerrado_por_ociosidade_durante_chamada_em_curso() {
    if !sandbox_ready() {
        return;
    }
    let d = Daemon::new(HostOptions {
        timings: Timings { idle: Duration::from_millis(200), ..fast() },
        ..HostOptions::default()
    });
    let script = r#"while read l; do id=$(printf '%s' "$l" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p'); case "$l" in *'"initialize"'*) echo '{"jsonrpc":"2.0","id":'"$id"',"result":{}}' ;; *'"tools/call"'*) sleep 0.5; echo '{"jsonrpc":"2.0","id":'"$id"',"result":{"content":[{"type":"text","text":"pronto"}]}}' ;; *'"shutdown"'*) exit 0 ;; esac; done"#;
    let manifest = format!("{}\n[contributes]\ntools = true\n", manifesto_sh("lento", script));
    d.install("lento", &manifest, None);
    d.enable("lento").await;
    let (status, body) = d.call(Method::PUT, "/api/plugins/lento/extensions", Some(json!({ "tools_without_preset": true }))).await;
    assert_eq!(status, 200, "{body}");
    d.hosts.sync().await;

    let reply = d.hosts.call_tool("lento", "demorar", &json!({}), &json!({ "preset_id": null })).await.unwrap();
    assert_eq!(reply["content"][0]["text"], "pronto");
    d.hosts.shutdown().await;
}

/// O plugin não lê o disco: o daemon troca o caminho que o agent deu pela imagem, só no argumento marcado e só da pasta da tarefa.
#[tokio::test]
async fn a_ferramenta_recebe_a_imagem_da_pasta_da_tarefa_e_nada_de_fora() {
    if !sandbox_ready() {
        return;
    }
    let d = Daemon::new(HostOptions { timings: fast(), ..HostOptions::default() });
    // Devolve o pedido que recebeu, dentro de um texto.
    let script = r#"while read -r l; do id=$(printf '%s' "$l" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p'); case "$l" in *'"initialize"'*) echo '{"jsonrpc":"2.0","id":'"$id"',"result":{}}' ;; *'"tools/list"'*) echo '{"jsonrpc":"2.0","id":'"$id"',"result":{"tools":[{"name":"ver","inputSchema":{"type":"object","properties":{"foto":{"type":"string","x-av-image":true},"nota":{"type":"string"},"doc":{"type":"string","x-av-file":true}}}}]}}' ;; *'"tools/call"'*) echo '{"jsonrpc":"2.0","id":'"$id"',"result":{"content":[],"recebido":'"$l"'}}' ;; *'"shutdown"'*) exit 0 ;; esac; done"#;
    d.install("fotos", &format!("{}\n[contributes]\ntools = true\n", manifesto_sh("fotos", script)), None);
    d.enable("fotos").await;
    let (status, body) = d.call(Method::PUT, "/api/plugins/fotos/extensions", Some(json!({ "tools_without_preset": true }))).await;
    assert_eq!(status, 200, "{body}");
    d.hosts.sync().await;

    let folder = tempfile::tempdir().unwrap();
    let cwd = av_core::paths::canonicalize(folder.path()).unwrap();
    std::fs::write(cwd.join("a.png"), b"\x89PNG\r\n\x1a\nabc").unwrap();
    std::fs::write(cwd.join("a.txt"), b"texto").unwrap();
    let task = d.manager.submit(av_core::TaskSpec { cwd: cwd.display().to_string(), ..d.task_spec(true) }).unwrap().id;
    let context = json!({ "preset_id": null, "task_id": task });
    let ver = |arguments: Value, context: Value| {
        let hosts = d.hosts.clone();
        async move { hosts.call_tool("fotos", "ver", &arguments, &context).await }
    };
    // Um arquivo qualquer é só para os oficiais: pedir com a marca não basta.
    let got = ver(json!({ "doc": "a.txt" }), context.clone()).await.unwrap();
    assert!(got["recebido"]["params"]["context"]["files"].is_null(), "{got}");
    let got = ver(json!({ "foto": "a.png", "nota": "a.png" }), context.clone()).await.unwrap();
    let params = &got["recebido"]["params"];
    assert_eq!(params["context"]["images"], json!({ "foto": { "mime_type": "image/png", "data": "iVBORw0KGgphYmM=" } }));
    assert_eq!(params["arguments"]["nota"], "a.png");

    for (path, reason) in [("../fora.png", "dentro da pasta"), ("/etc/hostname", "dentro da pasta"), ("sumiu.png", "dentro da pasta"), ("a.txt", "não é PNG")] {
        let error = ver(json!({ "foto": path }), context.clone()).await.unwrap_err();
        assert!(error.message.contains(reason), "{path}: {error}");
    }
    // Sem a tarefa, o pedido segue sem imagem.
    let got = ver(json!({ "foto": "a.png" }), json!({ "preset_id": null })).await.unwrap();
    assert!(got["recebido"]["params"]["context"]["images"].is_null());
    d.hosts.shutdown().await;
}

/// Um plugin em `GET /api/plugin-usage`.
async fn usage_of(d: &Daemon, id: &str) -> Value {
    let (status, report) = d.call(Method::GET, "/api/plugin-usage", None).await;
    assert_eq!(status, 200, "{report}");
    report["plugins"].as_array().unwrap().iter().find(|p| p["plugin"] == id).cloned().unwrap_or_else(|| panic!("{report}"))
}

/// O que a tela diz de um oficial em cada situação, pelo caminho inteiro: API → plugin → `http/request` → rede.
#[tokio::test]
async fn o_uso_diz_se_o_problema_e_o_login_a_rede_ou_o_limite() {
    use crate::plugins::http::{Answer, Failure};
    use av_core::plugin_usage::UsageOutcome;
    use reqwest::header::HeaderName;

    let now = Arc::new(Mutex::new("ok"));
    let mode = now.clone();
    let reset = (chrono::Utc::now().timestamp() + 1800).to_string();
    let http: crate::plugins::http::Sender = Arc::new(move |_| {
        let left = |n: &str| [("x-ratelimit-limit", "5000"), ("x-ratelimit-remaining", n), ("x-ratelimit-reset", &reset), ("x-ratelimit-resource", "core")]
            .iter().map(|(k, v)| (HeaderName::from_static(k), v.parse().unwrap())).collect();
        let body = br#"{"login":"conta-privada"}"#.to_vec();
        let answer = match *mode.lock().unwrap() {
            "ok" => Ok(Answer { status: 200, headers: left("4200"), body }),
            "baixo" => Ok(Answer { status: 200, headers: left("340"), body }),
            "limite" => Ok(Answer { status: 403, headers: left("0"), body: b"{}".to_vec() }),
            "login" => Ok(Answer { status: 401, body: b"{}".to_vec(), ..Default::default() }),
            _ => Err(Failure { message: "não deu para falar com segredo.interno".into(), cause: UsageOutcome::Network }),
        };
        Box::pin(async { answer })
    });
    let d = Daemon::new(HostOptions { http, login: Some("Bearer teste"), ..machine(&[]) });
    assert_eq!(usage_of(&d, "github").await["health"], "unused");
    let steps = [
        ("ok", "ok", Value::Null),
        ("login", "attention", json!("login")),
        ("rede", "attention", json!("network")),
        ("limite", "attention", json!("rate_limited")),
        ("ok", "ok", Value::Null),
    ];
    for (mode, health, outcome) in steps {
        *now.lock().unwrap() = mode;
        let (_, tested) = d.call(Method::POST, "/api/providers/github/test", Some(json!({}))).await;
        let used = usage_of(&d, "github").await;
        assert_eq!((&used["health"], &used["problem"]["outcome"]), (&json!(health), &outcome), "{mode}: {used} {tested}");
    }
    *now.lock().unwrap() = "baixo";
    d.call(Method::POST, "/api/providers/github/test", Some(json!({}))).await;
    let used = usage_of(&d, "github").await;
    assert_eq!((&used["problem"]["kind"], &used["limits"][0]["remaining"], &used["limits"][0]["host"]), (&json!("limit_low"), &json!(340), &json!("api.github.com")), "{used}");
    assert_eq!(used["origins"][0]["origin"], "app", "{used}");
    let causes: Vec<_> = used["failures"].as_array().unwrap().iter().map(|f| f["outcome"].as_str().unwrap()).collect();
    assert_eq!(causes, ["login", "rate_limited", "network"], "a causa vem do HTTP, não do texto do plugin");

    let (status, exported) = d.call(Method::GET, "/api/diagnostics", None).await;
    let github = exported["plugins"].as_array().unwrap().iter().find(|p| p["name"] == "github").unwrap();
    assert_eq!((status, &github["hosts"][0]["name"], &github["limits"][0]["remaining"]), (200, &json!("api.github.com"), &json!(340)), "{exported}");

    // Vai para o banco ao desligar, e nada do que passou no pedido vai junto.
    d.hosts.shutdown().await;
    let saved = format!("{:?}", d.manager.plugin_usage_of("github").unwrap());
    assert!(saved.contains("api.github.com") && saved.contains("account/test"), "{saved}");
    for private in ["conta-privada", "segredo.interno", "Bearer", "/user"] {
        assert!(!saved.contains(private), "{private}: {saved}");
    }

    let (status, off) = d.call(Method::PUT, "/api/plugin-usage", Some(json!({ "keep_days": 0 }))).await;
    assert_eq!((status, &off["keep_days"]), (200, &json!(0)));
    assert!(d.manager.plugin_usage_of("github").unwrap().is_empty());
    assert_eq!(d.call(Method::PUT, "/api/plugin-usage", Some(json!({ "keep_days": 500 }))).await.0, 400);
}

/// Com o limite esgotado, a vigia não gasta pedidos, e a tela continua podendo tentar.
#[tokio::test]
async fn limite_esgotado_segura_a_vigia_e_nao_a_tela() {
    use av_core::plugin_usage::UsageOrigin;
    use reqwest::header::HeaderName;
    let (sent, left) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new("0")));
    let (count, now) = (sent.clone(), left.clone());
    let http: crate::plugins::http::Sender = Arc::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        let reset = (chrono::Utc::now().timestamp() + 900).to_string();
        let headers = [("x-ratelimit-limit", "5000"), ("x-ratelimit-remaining", *now.lock().unwrap()), ("x-ratelimit-reset", &reset)]
            .iter().map(|(k, v)| (HeaderName::from_static(k), v.parse().unwrap())).collect();
        Box::pin(async { Ok(crate::plugins::http::Answer { status: 200, headers, body: br#"{"login":"ana"}"#.to_vec() }) })
    });
    let d = Daemon::new(HostOptions { http, login: Some("Bearer teste"), ..machine(&[]) });
    let ask = |origin| av_core::origin::scope(origin, d.hosts.provider_request("github", "account/test", json!({}), Duration::from_secs(10)));
    ask(UsageOrigin::Watch).await.unwrap();
    for origin in [UsageOrigin::Watch, UsageOrigin::Sync, UsageOrigin::Bot] {
        let refused = ask(origin).await.unwrap_err();
        assert!(refused.message.contains("as consultas automáticas voltam às"), "{refused}");
    }
    assert_eq!(sent.load(Ordering::SeqCst), 1, "nada saiu para a rede");
    assert!(usage_of(&d, "github").await["paused_until"].is_string());

    *left.lock().unwrap() = "4999";
    ask(UsageOrigin::App).await.unwrap();
    ask(UsageOrigin::Watch).await.unwrap();
    assert_eq!(sent.load(Ordering::SeqCst), 3, "o pedido da tela mostrou que o limite renovou");
    assert_eq!(usage_of(&d, "github").await["paused_until"], Value::Null);
    d.hosts.shutdown().await;
}

/// O GraphQL do GitHub recusa por limite com status 200: a causa é o limite, e não "o serviço respondeu com erro".
#[tokio::test]
async fn limite_do_graphql_com_status_200_aparece_como_limite() {
    use reqwest::header::HeaderName;
    let http: crate::plugins::http::Sender = Arc::new(move |_| {
        let reset = (chrono::Utc::now().timestamp() + 900).to_string();
        let headers = [("x-ratelimit-limit", "5000"), ("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", &reset), ("x-ratelimit-resource", "graphql")]
            .iter().map(|(k, v)| (HeaderName::from_static(k), v.parse().unwrap())).collect();
        let body = br#"{"errors":[{"type":"RATE_LIMITED","message":"API rate limit exceeded"}]}"#.to_vec();
        Box::pin(async { Ok(crate::plugins::http::Answer { status: 200, headers, body }) })
    });
    let d = Daemon::new(HostOptions { http, login: Some("Bearer teste"), ..machine(&[]) });
    let list = |origin| {
        let params = json!({ "repo": { "host": "github.com", "owner": "dono", "repo": "app" }, "state": "open", "limit": 5 });
        av_core::origin::scope(origin, d.hosts.provider_request("github", "pulls/list", params, Duration::from_secs(10)))
    };
    use av_core::plugin_usage::UsageOrigin;
    list(UsageOrigin::App).await.unwrap_err();
    let used = usage_of(&d, "github").await;
    assert_eq!((&used["problem"]["outcome"], &used["failures"][0]["outcome"]), (&json!("rate_limited"), &json!("rate_limited")), "{used}");
    assert_eq!(used["paused_until"], Value::Null, "nenhuma consulta automática pediu isto ainda");
    assert!(list(UsageOrigin::Watch).await.unwrap_err().message.contains("voltam às"), "o que a tela esgotou já segura a vigia");
    d.hosts.shutdown().await;
}

/// Um serviço que recebe avisos: devolve o endereço e o que chegou.
async fn hook_server() -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let app = axum::Router::new().route("/canal", axum::routing::post(move |body: String| async move { tx.send(body).unwrap(); }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/canal", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, rx)
}

async fn until(what: &str, ok: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

/// O webhook é um plugin oficial como outro: recebe as mudanças pelo feed, lê a tarefa pela API e manda pela porta do daemon.
#[tokio::test]
async fn webhook_avisa_o_fim_da_tarefa_e_ligar_depois_nao_despeja_o_passado() {
    let (url, mut hooks) = hook_server().await;
    let d = Daemon::new(machine(&[]));
    d.wait_runtime("webhook", 10, running).await;
    until("o cursor começa no fim do feed", || d.cursor("webhook").is_some()).await;
    let run = async |prompt: &str| {
        d.manager.submit(av_core::TaskSpec { prompt: prompt.into(), ..d.task_spec(false) }).unwrap();
        until("a tarefa termina e o plugin confirma", || {
            let active = av_core::TaskFilter { active: true, ..Default::default() };
            d.manager.list_tasks(10, None, &active).unwrap().is_empty() && d.cursor("webhook") == Some(d.manager.last_change_seq().unwrap())
        }).await;
    };
    run("com o webhook desligado").await;
    let (status, refused) = d.call(Method::PUT, "/api/plugins/webhook/config", Some(json!({ "enabled": true, "url": "slack.com/x" }))).await;
    assert_eq!((status, refused.to_string().contains("http://")), (400, true), "{refused}");
    let project = d.manager.projects().unwrap()[0].id;
    let config = json!({ "enabled": true, "url": url, "format": "text", "projects": [project] });
    let (status, body) = d.call(Method::PUT, "/api/plugins/webhook/config", Some(config.clone())).await;
    assert_eq!(status, 200, "{body}");
    run("ligado").await;
    assert_eq!(hooks.try_recv().unwrap(), "Tarefa do Claude Code concluiu: ligado\nok");
    assert!(hooks.try_recv().is_err(), "um aviso só, e nada de antes de ligar");

    let (status, tested) = d.call(Method::POST, "/api/providers/webhook/test", Some(json!({ "config": config }))).await;
    assert_eq!((status, tested["note"].is_string()), (200, true), "{tested}");
    assert!(hooks.try_recv().unwrap().contains("o webhook funciona"));
    // Outro projeto: a tarefa não interessa.
    let other = json!({ "enabled": true, "url": url, "projects": [uuid::Uuid::new_v4()] });
    assert_eq!(d.call(Method::PUT, "/api/plugins/webhook/config", Some(other)).await.0, 200);
    run("de outro projeto").await;
    assert!(hooks.try_recv().is_err());
    d.hosts.shutdown().await;
}

/// O que espera o usuário: cada pergunta avisa uma vez, também com o daemon reiniciado, e a já respondida não avisa.
#[tokio::test]
async fn webhook_avisa_a_pergunta_uma_vez_mesmo_depois_de_reiniciar() {
    let (url, mut hooks) = hook_server().await;
    let mut d = Daemon::new(machine(&[]));
    d.wait_runtime("webhook", 10, running).await;
    until("o cursor começa no fim do feed", || d.cursor("webhook").is_some()).await;
    let task = d.manager.submit(d.task_spec(true)).unwrap().id;
    let ask = |text: &str| d.manager.create_question(task, av_core::questions::QuestionInput { text: text.into(), ..Default::default() }).unwrap().0.number;
    let caught_up = async |d: &Daemon| until("o plugin confirma", || d.cursor("webhook") == Some(d.manager.last_change_seq().unwrap())).await;
    let config = json!({ "enabled": true, "url": url, "format": "text" });
    assert_eq!(d.call(Method::PUT, "/api/plugins/webhook/config", Some(config.clone())).await.0, 200);
    ask("Com a opção desligada?");
    caught_up(&d).await;
    assert!(hooks.try_recv().is_err(), "desligada por padrão");
    let on = json!({ "enabled": true, "url": url, "format": "text", "question": true });
    assert_eq!(d.call(Method::PUT, "/api/plugins/webhook/config", Some(on)).await.0, 200);
    ask("Uso a chave sk-ant-api03-abcdefghijklmnop?");
    caught_up(&d).await;
    assert_eq!(hooks.try_recv().unwrap(), "Claude Code perguntou: oi\nUso a chave [segredo removido]?");
    assert!(hooks.try_recv().is_err());

    // Com o daemon parado chegam duas perguntas, e uma é retirada antes de ele voltar.
    d.hosts.shutdown().await;
    let gone = ask("Já resolvida?");
    ask("Ainda de pé?");
    d.manager.cancel_question(task, gone, None).unwrap();
    let config = Config { db_path: d.root.join("agent-vision.db"), ..Config::for_tests() };
    let (app, hosts, _, _, state) = crate::router_parts(d.manager.clone(), &config, crate::services_for(&d.manager, &config), machine(&[]));
    hosts.start();
    (d.app, d.hosts, d.state) = (app, hosts, state);
    d.wait_runtime("webhook", 10, running).await;
    caught_up(&d).await;
    assert_eq!(hooks.try_recv().unwrap(), "Claude Code perguntou: oi\nAinda de pé?");
    assert!(hooks.try_recv().is_err(), "nem a resolvida, nem as de antes de reiniciar");
    d.hosts.shutdown().await;
}

/// O plugin que não pede as esperas continua recebendo o feed de sempre.
#[tokio::test]
async fn plugin_que_nao_pede_as_esperas_nao_as_recebe() {
    if !sandbox_ready() {
        return;
    }
    let Some(binary) = example_binary() else { return };
    let d = Daemon::sandboxed();
    d.install("exemplo", &manifesto("exemplo", true, false), Some(&binary));
    d.enable("exemplo").await;
    d.wait_runtime("exemplo", 10, running).await;
    until("o cursor começa no fim do feed", || d.cursor("exemplo").is_some()).await;
    let task = d.manager.submit(d.task_spec(true)).unwrap().id;
    d.manager.create_question(task, av_core::questions::QuestionInput { text: "Sigo?".into(), ..Default::default() }).unwrap();
    until("o cursor passa pela espera", || d.cursor("exemplo") == Some(d.manager.last_change_seq().unwrap())).await;
    let seen = d.log("exemplo").into_iter().filter(|l| l.contains(&task.to_string())).collect::<Vec<_>>();
    assert!(seen.len() == 1 && seen[0].contains("created"), "{seen:#?}");
    d.hosts.shutdown().await;
}

#[tokio::test]
async fn a_configuracao_do_que_era_fixo_passa_para_o_plugin_uma_vez() {
    use av_core::benchmarks::{BenchmarkCache, CACHE_KEY};
    let d = Daemon::new(machine(&[]));
    let project = d.manager.projects().unwrap()[0].clone();
    let save = |key: &str, value: Value| d.manager.save_setting(key, &value).unwrap();
    save("webhook", json!({ "enabled": true, "url": "https://ntfy.sh/x", "format": "text", "completed": true, "failed": true, "cancelled": true,
        "review": true, "subtasks": false, "projects": [project.path, "/apagado"], "labels": ["urgente"] }));
    save("model_benchmarks_settings", json!({ "tier": "pro" }));
    save("model_benchmarks_cache", json!({ "fetched_at": "2026-12-01T00:00:00Z", "tier": "pro", "truncated": false,
        "quota": { "limit": 100, "remaining": 97 }, "models": [{ "slug": "x", "name": "X" }] }));
    // O cursor do hospedeiro já pode existir (ele subiu com o daemon): o antigo não anda para trás.
    until("o hospedeiro grava o cursor", || d.cursor("webhook").is_some()).await;
    save("webhook_cursor", json!(1));
    d.state.plugins.adopt_old_settings(&d.manager);
    let config = async |id: &str| d.call(Method::GET, &format!("/api/plugins/{id}/config"), None).await.1["values"].clone();
    let hook = config("webhook").await;
    assert_eq!((&hook["enabled"], &hook["cancelled"], &hook["labels"]), (&json!(true), &json!(true), &json!(["urgente"])));
    assert_eq!(hook["projects"], json!([project.id, "/apagado"]), "a pasta sem projeto não vira 'todos'");
    let cache: BenchmarkCache = d.manager.load_setting::<Option<_>>(CACHE_KEY).unwrap().unwrap();
    assert_eq!((cache.provider.as_str(), cache.config.as_str(), cache.models.len()), ("artificial-analysis", r#"{"tier":"pro"}"#, 1));

    // Depois, vale o que o usuário mudou no plugin.
    d.call(Method::PUT, "/api/plugins/webhook/config", Some(json!({ "enabled": false }))).await;
    d.state.plugins.adopt_old_settings(&d.manager);
    assert_eq!(config("webhook").await["enabled"], false);
    d.hosts.shutdown().await;
}

/// Sem nenhum provedor da capacidade `models` ligado, `/api/benchmarks` devolve `provider: null` e recusa refresh.
#[tokio::test]
async fn benchmarks_sem_provedor_ligado_recusa_refresh() {
    let d = Daemon::new(machine(&[]));
    d.hosts.sync().await;
    let (status, off) = d.call(Method::GET, "/api/benchmarks", None).await;
    assert_eq!((status, &off["provider"], &off["takes_key"]), (200, &Value::Null, &json!(false)), "{off}");
    assert_eq!(d.call(Method::POST, "/api/benchmarks/refresh", None).await.0, 400);
    d.hosts.shutdown().await;
}

/// O evento que o plugin declara abre a execução do bot que o escolheu, uma vez; o que ele não declara é recusado.
#[tokio::test]
async fn evento_do_plugin_dispara_o_bot_que_o_escolheu() {
    use av_core::bots::{BotInput, BotTriggerInput, PluginTrigger, TriggerAction, TriggerEvent};
    if !sandbox_ready() { return; }
    let d = Daemon::sandboxed();
    let script = r#"
while IFS= read -r line; do
  case "$line" in
    *initialize*)
      echo '{"jsonrpc":"2.0","id":1,"result":{}}';
      for id in 71 72; do echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"method\":\"triggers/fire\",\"params\":{\"trigger\":\"alerta\",\"key\":\"42\",\"title\":\"Login quebrou\",\"url\":\"https://sentry.io/42\"}}"; done;
      echo '{"jsonrpc":"2.0","id":73,"method":"triggers/fire","params":{"trigger":"outro","key":"1","title":"x"}}' ;;
    *shutdown*) exit ;;
    *) echo "veio $line" >&2 ;;
  esac;
done"#;
    let project = d.manager.projects().unwrap()[0].id;
    let source = PluginTrigger { plugin: "sentry".into(), trigger: "alerta".into() };
    let trigger = BotTriggerInput { id: None, event: TriggerEvent::PluginEvent, enabled: None, action: TriggerAction::Run, prompt: String::new(), source: Some(source), workflow: None };
    let bot = d.manager.save_bot(None, BotInput { name: "Plantão".into(), home_project: Some(project), triggers: vec![trigger], ..BotInput::default() }).unwrap();
    let manifest = manifesto_sh("sentry", &script.lines().map(str::trim).collect::<Vec<_>>().join(" "));
    d.install("sentry", &format!("{manifest}\n[[contributes.triggers]]\nid = \"alerta\"\nlabel = \"Alerta novo\"\n"), None);
    d.enable("sentry").await;
    d.wait_log("sentry", 10, |line| line.contains("não está em `[[contributes.triggers]]`")).await;
    until("o bot roda", || !d.manager.bot_runs(bot.id, 10).unwrap().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let runs = d.manager.bot_runs(bot.id, 10).unwrap();
    assert_eq!((runs.len(), runs[0].title.as_deref()), (1, Some("Plantão: sentry: Alerta novo")), "a mesma chave não abre outra");
    d.hosts.shutdown().await;
}

/// `confirmed`: o plugin tratou só parte do lote, e o resto volta sem contar como erro.
#[tokio::test]
async fn confirmacao_parcial_repete_so_o_que_faltou() {
    if !sandbox_ready() { return; }
    let d = Daemon::sandboxed();
    let script = r#"
n=1;
while IFS= read -r line; do
  case "$line" in
    *initialize*) echo '{"jsonrpc":"2.0","id":1,"result":{}}' ;;
    *'"method":"changes"'*)
      echo "veio $line" >&2; n=$((n+1)); r='{}'; [ $n = 2 ] && r='{"confirmed":0}';
      echo "{\"jsonrpc\":\"2.0\",\"id\":$n,\"result\":$r}" ;;
    *shutdown*) exit ;;
  esac;
done"#;
    let manifest = manifesto_sh("lento", &script.lines().map(str::trim).collect::<Vec<_>>().join(" "));
    d.install("lento", &format!("{manifest}\n[contributes]\nevents = true\n"), None);
    d.enable("lento").await;
    until("o cursor começa", || d.cursor("lento").is_some()).await;
    let task = d.manager.submit(d.task_spec(true)).unwrap();
    until("o cursor chega ao fim", || d.cursor("lento") == Some(d.manager.last_change_seq().unwrap())).await;
    let log = d.log("lento");
    assert_eq!(log.iter().filter(|l| l.contains(&task.id.to_string())).count(), 2, "{log:#?}");
    assert!(!log.iter().any(|l| l.contains("não confirmou")), "{log:#?}");
    d.hosts.shutdown().await;
}

/// O `file` de um `resources/read` só sai de dentro da pasta do plugin, mesmo por um link.
#[test]
fn o_arquivo_de_interface_fica_na_pasta_do_plugin() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("plugin");
    std::fs::create_dir_all(dir.join("ui")).unwrap();
    std::fs::write(dir.join("ui/board.html"), "<p>quadro</p>").unwrap();
    let outside = tmp.path().join("segredo.html");
    std::fs::write(&outside, "fora").unwrap();
    assert_eq!(read_ui_file(&dir, "ui/board.html").unwrap(), "<p>quadro</p>");
    for rel in ["", "../segredo.html", "ui/../../segredo.html", "./ui/board.html", outside.to_str().unwrap()] {
        assert_eq!(read_ui_file(&dir, rel).unwrap_err().0, StatusCode::BAD_GATEWAY, "{rel}");
    }
    assert_eq!(read_ui_file(&dir, "ui/nada.html").unwrap_err().0, StatusCode::NOT_FOUND);
    assert_eq!(read_ui_file(&dir, "ui").unwrap_err().0, StatusCode::FORBIDDEN, "uma pasta não é um arquivo");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, dir.join("ui/link.html")).unwrap();
        assert_eq!(read_ui_file(&dir, "ui/link.html").unwrap_err().0, StatusCode::FORBIDDEN, "um link para fora da pasta");
    }
    std::fs::write(dir.join("ui/binario.html"), [0xff, 0xfe]).unwrap();
    assert_eq!(read_ui_file(&dir, "ui/binario.html").unwrap_err().0, StatusCode::BAD_GATEWAY);
}
