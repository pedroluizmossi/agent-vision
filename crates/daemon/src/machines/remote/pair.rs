//! Os dois lados de verdade: dois daemons inteiros em loopback, cada um com o banco dele, e uma CLI falsa na máquina. A ligação passa por um
//! intermediário ([`Wire`]) que sabe perder uma resposta já dada e cair na hora em que o teste manda.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use av_core::questions::{AgentQuestion, QuestionInput};
use av_core::{AgentKind, Store};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use uuid::Uuid;

use crate::Config;
use crate::machines::tests::{Node, any, db_in, tuning};

mod code;
mod workflow;

/// `espera` segura o turno até o arquivo `go`, e `escreve` cria um arquivo na pasta. `prompts` ganha uma linha por turno aberto.
const CLI: &str = r#"case " $* " in *" --safe-mode "*) exit 1 ;; esac
prompt=$(cat)
printf '%s\n' "$prompt" | head -n 1 >> "$ctl/prompts"
echo '{"type":"system","subtype":"init","session_id":"s","model":"fake"}'
case "$prompt" in *espera*) while [ ! -f "$ctl/go" ]; do [ -d "$ctl" ] || exit 0; sleep 0.02; done ;; esac
case "$prompt" in *escreve*) echo novo > novo.txt ;; esac
echo '{"type":"assistant","message":{"model":"fake","content":[{"type":"text","text":"feito"}]}}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"feito"}'"#;

/// O caminho entre a máquina e o central.
struct Wire {
    addr: SocketAddr,
    /// O que a máquina diz se perde.
    deaf: Arc<AtomicBool>,
    cut: Arc<Notify>,
    to_machine: Gauge,
    to_central: Gauge,
}

/// Os bytes que passaram num sentido, e quantos podem passar até ele emperrar.
#[derive(Clone)]
struct Gauge {
    passed: Arc<AtomicU64>,
    limit: Arc<AtomicU64>,
}

impl Default for Gauge {
    fn default() -> Self {
        Self { passed: Arc::default(), limit: Arc::new(AtomicU64::new(u64::MAX)) }
    }
}

impl Gauge {
    /// Emperra depois de mais `bytes`.
    fn stall_after(&self, bytes: u64) {
        self.limit.store(self.passed.load(Ordering::SeqCst) + bytes, Ordering::SeqCst);
    }

    fn free(&self) {
        self.limit.store(u64::MAX, Ordering::SeqCst);
    }

    fn passed(&self) -> u64 {
        self.passed.load(Ordering::SeqCst)
    }

    async fn stalled(&self) {
        for _ in 0..1000 {
            if self.passed() >= self.limit.load(Ordering::SeqCst) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("o fio não emperrou: {}", self.passed());
    }

    /// Até o fim da conexão, ou para sempre se emperrar.
    async fn pass(&self, mut from: impl AsyncReadExt + Unpin, mut to: impl AsyncWriteExt + Unpin, deaf: &AtomicBool) {
        let mut buffer = vec![0; 16 * 1024];
        while let Ok(n @ 1..) = from.read(&mut buffer).await {
            if self.passed.fetch_add(n as u64, Ordering::SeqCst) + n as u64 >= self.limit.load(Ordering::SeqCst) {
                return std::future::pending().await;
            }
            if !deaf.load(Ordering::SeqCst) && to.write_all(&buffer[..n]).await.is_err() {
                return;
            }
        }
    }
}

impl Wire {
    async fn to(central: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let wire = Self { addr: listener.local_addr().unwrap(), deaf: Arc::default(), cut: Arc::default(), to_machine: Gauge::default(), to_central: Gauge::default() };
        let (deaf, cut, down, up) = (wire.deaf.clone(), wire.cut.clone(), wire.to_machine.clone(), wire.to_central.clone());
        tokio::spawn(async move {
            while let Ok((machine, _)) = listener.accept().await {
                let (deaf, cut, down, up) = (deaf.clone(), cut.clone(), down.clone(), up.clone());
                tokio::spawn(async move {
                    let Ok(central) = TcpStream::connect(central).await else { return };
                    let ((from_machine, to_machine), (from_central, to_central)) = (machine.into_split(), central.into_split());
                    let heard = AtomicBool::new(false);
                    tokio::select! {
                        _ = cut.notified() => {}
                        _ = up.pass(from_machine, to_central, &deaf) => {}
                        _ = down.pass(from_central, to_machine, &heard) => {}
                    }
                });
            }
        });
        wire
    }

    /// Daqui até [`Self::heal`], a máquina recebe e faz os pedidos, e as respostas não chegam.
    fn lose_answers(&self) {
        self.deaf.store(true, Ordering::SeqCst);
    }

    /// Cai, e nenhuma ligação nova passa até [`Self::on`].
    fn off(&self) {
        self.to_machine.stall_after(0);
        self.to_central.stall_after(0);
        self.cut.notify_waiters();
    }

    fn on(&self) {
        self.to_machine.free();
        self.to_central.free();
        self.heal();
    }

    /// Cai e volta.
    fn heal(&self) {
        self.cut.notify_waiters();
        self.deaf.store(false, Ordering::SeqCst);
    }
}

struct Pair {
    dir: tempfile::TempDir,
    /// O endereço da porta das máquinas, para o central subir de novo no mesmo.
    addr: SocketAddr,
    wire: Wire,
    machine_id: Uuid,
    project: Uuid,
}

impl Pair {
    async fn central(&self) -> Node {
        let node = Node::start(&self.dir.path().join("central"), "a", Some(self.addr)).await;
        node.until("a porta", |o| o["listener"]["addr"].is_string()).await;
        node
    }

    async fn machine(&self) -> Node {
        start_machine(self.dir.path()).await
    }

    /// Cada linha é um turno que a CLI abriu na máquina.
    fn turns(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join("prompts")).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    fn go(&self) {
        std::fs::write(self.dir.path().join("go"), "").unwrap();
    }

    fn spec(&self, prompt: &str) -> Value {
        json!({ "project_id": self.project, "prompt": prompt, "agent": "claude_code", "autonomy": "read_only" })
    }

    async fn submit(&self, central: &Node, spec: Value) -> Uuid {
        let id = Uuid::new_v4();
        let (status, task) = central.call("POST", "/api/remote-tasks", json!({ "id": id, "machine_id": self.machine_id, "spec": spec })).await;
        assert_eq!(status, 201, "{task}");
        id
    }

    async fn share(&self, machine: &Node, permissions: &[&str], full: bool) {
        let (status, grant) = machine.call("PUT", &format!("/api/machine-grants/{}", self.project), json!({ "permissions": permissions, "full": full })).await;
        assert_eq!(status, 200, "{grant}");
    }

    async fn turned(&self, count: usize) {
        for _ in 0..1000 {
            if self.turns().len() >= count {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("esperava {count} turnos: {:?}", self.turns());
    }
}

async fn start_machine(dir: &std::path::Path) -> Node {
    let mut binaries: HashMap<AgentKind, PathBuf> = AgentKind::ALL.iter().map(|kind| (*kind, PathBuf::from("/nao/existe"))).collect();
    binaries.insert(AgentKind::ClaudeCode, av_fake_cli::program(&dir.join("claude")));
    let config = Config { db_path: db_in(&dir.join("machine")), machines_tuning: tuning("b"), binaries: Some(binaries), ..Config::for_tests() };
    Node::start_config(config).await
}

/// Dois daemons ligados, com um projeto git cadastrado na máquina e ainda fechado.
async fn pair() -> (Pair, Node, Node) {
    pair_with(|config| config).await
}

/// Como [`pair`], com a configuração do central mudada por `change`.
async fn pair_with(change: impl FnOnce(Config) -> Config) -> (Pair, Node, Node) {
    let dir = tempfile::tempdir().unwrap();
    for name in ["central", "machine", "projeto"] {
        std::fs::create_dir(dir.path().join(name)).unwrap();
    }
    let folder = dir.path().join("projeto");
    std::fs::write(folder.join("a.txt"), "a\n").unwrap();
    for args in [&["init", "--quiet"][..], &["config", "user.name", "x"], &["config", "user.email", "x@example.com"], &["add", "."], &["commit", "--quiet", "-m", "um"]] {
        let output = Command::new("git").args(args).current_dir(&folder).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }
    av_fake_cli::sh(&dir.path().join("claude"), &format!("ctl=\"{}\"\n{CLI}", av_fake_cli::sh_path(dir.path())));

    let config = Config { db_path: db_in(&dir.path().join("central")), machines_addr: any(), machines_tuning: tuning("a"), ..Config::for_tests() };
    let central = Node::start_config(change(config)).await;
    let addr = central.machines_addr().await;
    let wire = Wire::to(addr).await;
    let machine = start_machine(dir.path()).await;
    join(&central, &machine, &wire).await;
    let (status, project) = machine.call("POST", "/api/projects", json!({ "path": folder, "name": "site" })).await;
    assert!(status < 300, "{project}");
    let project = serde_json::from_value(project["id"].clone()).unwrap();
    let machine_id = serde_json::from_value(central.overview().await["machines"][0]["id"].clone()).unwrap();
    (Pair { dir, addr, wire, machine_id, project }, central, machine)
}

/// A máquina entra pelo endereço do intermediário.
async fn join(central: &Node, machine: &Node, wire: &Wire) {
    let (status, invite) = central.call("POST", "/api/machines/invites", json!({ "addr": wire.addr.to_string() })).await;
    assert_eq!(status, 201, "{invite}");
    let (status, joined) = machine.call("POST", "/api/machines/central", json!({ "invite": invite["invite"] })).await;
    assert_eq!((status, joined["state"].as_str()), (200, Some("connected")), "{joined}");
}

async fn get(node: &Node, id: Uuid) -> Value {
    node.call("GET", &format!("/api/remote-tasks/{id}"), json!({})).await.1
}

async fn until(node: &Node, id: Uuid, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..1000 {
        let now = get(node, id).await;
        if ok(&now) {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("esperava {what}: {:#}", get(node, id).await);
}

fn is(status: &'static str) -> impl Fn(&Value) -> bool {
    move |task| task["task"]["status"] == status && task["pending"] == json!([])
}

async fn act(node: &Node, id: Uuid, action: Value) -> (u16, Value) {
    node.call("POST", &format!("/api/remote-tasks/{id}/actions"), json!({ "id": Uuid::new_v4(), "action": action })).await
}

/// As tarefas que existem na máquina.
async fn there(machine: &Node) -> Vec<Value> {
    machine.call("GET", "/api/tasks", json!({})).await.1.as_array().unwrap().clone()
}

/// A conversa copiada é a da máquina: os mesmos eventos, na mesma ordem, uma vez cada.
async fn same_log(central: &Node, machine: &Node, id: Uuid, there: &Value) {
    let (_, original) = machine.call("GET", &format!("/api/tasks/{}/events", there["id"].as_str().unwrap()), json!({})).await;
    let list = |events: &Value| events.as_array().unwrap().iter().map(|e| (e["seq"].as_u64().unwrap(), e["type"].clone())).collect::<Vec<_>>();
    let last = original.as_array().unwrap().last().unwrap()["seq"].as_u64();
    until(central, id, "a conversa inteira", |t| t["last_seq"].as_u64() == last).await;
    let (_, copy) = central.call("GET", &format!("/api/remote-tasks/{id}/events"), json!({})).await;
    assert_eq!(list(&copy), list(&original));
    assert!(copy.as_array().unwrap().iter().all(|e| e["task_id"] == json!(id)));
}

#[tokio::test(flavor = "multi_thread")]
async fn cria_acompanha_ate_o_fim_e_recusa_o_que_nao_foi_liberado() {
    let (p, central, machine) = pair().await;
    let closed = p.submit(&central, p.spec("fechado")).await;
    let now = until(&central, closed, "a recusa", |t| t["delivery"] == "rejected").await;
    assert!(now["error"].is_string() && p.turns().is_empty(), "{now}");

    p.share(&machine, &["talk"], false).await;
    let id = p.submit(&central, p.spec("espera um pouco")).await;
    // O catálogo novo vem por um aviso à parte, e aqui ninguém esperou por ele para pedir.
    let now = until(&central, id, "o começo", |t| t["task"]["status"] == "running" && t["project_name"] != "").await;
    assert_eq!((now["project_name"].as_str(), now["permissions"].as_array().map(Vec::len)), (Some("site"), Some(1)), "{now}");
    p.go();
    let now = until(&central, id, "o fim", is("completed")).await;
    assert_eq!((now["task"]["summary"].as_str(), &now["task"]["id"]), (Some("feito"), &json!(id)));
    let tasks = there(&machine).await;
    assert_eq!(tasks.len(), 1);
    same_log(&central, &machine, id, &tasks[0]).await;
    assert_eq!(central.call("GET", "/api/tasks", json!({})).await.1, json!([]));

    // `full` é à parte.
    let mut full = p.spec("tudo");
    full["autonomy"] = json!("full");
    let refused = p.submit(&central, full.clone()).await;
    let now = until(&central, refused, "a recusa", |t| t["delivery"] == "rejected").await;
    assert!(now["error"].is_string() && p.turns().len() == 1, "{now}");
    p.share(&machine, &[], true).await;
    let allowed = p.submit(&central, full).await;
    until(&central, allowed, "o fim", is("completed")).await;
    let (status, error) = act(&central, id, json!({ "type": "merge" })).await;
    assert_eq!((status, error["code"].as_str()), (409, Some("denied")), "{error}");
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn com_a_maquina_desligada_o_pedido_espera_e_roda_uma_vez_so() {
    let (p, central, machine) = pair().await;
    p.share(&machine, &["talk"], false).await;
    machine.stop().await;
    let id = p.submit(&central, p.spec("quando voltar")).await;
    let cancelled = p.submit(&central, p.spec("desisti")).await;
    assert_eq!(act(&central, cancelled, json!({ "type": "cancel" })).await.1["delivery"], "cancelled");
    act(&central, id, json!({ "type": "message", "text": "e mais isto" })).await;
    central.stop().await;
    let central = p.central().await;
    assert_eq!(get(&central, id).await["delivery"], "waiting");

    let machine = p.machine().await;
    until(&central, id, "o fim dos dois turnos", |t| is("completed")(t) && t["task"]["turns"] == 2).await;
    assert_eq!(p.turns(), ["quando voltar", "e mais isto"]);
    let tasks = there(&machine).await;
    assert_eq!(tasks.len(), 1);
    same_log(&central, &machine, id, &tasks[0]).await;
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_fim_com_o_central_desligado_chega_na_volta() {
    let (p, central, machine) = pair().await;
    p.share(&machine, &[], false).await;
    let id = p.submit(&central, p.spec("espera o central sair")).await;
    until(&central, id, "o começo", |t| t["task"]["status"] == "running").await;
    p.turned(1).await;
    central.stop().await;
    p.go();
    for _ in 0..1000 {
        if there(&machine).await[0]["status"] == "completed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let central = p.central().await;
    let now = until(&central, id, "o resultado", is("completed")).await;
    assert_eq!(now["task"]["summary"], "feito");
    same_log(&central, &machine, id, &there(&machine).await[0]).await;
    assert_eq!(p.turns().len(), 1);
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn com_a_resposta_perdida_nada_se_repete() {
    let (p, central, machine) = pair().await;
    p.share(&machine, &["talk"], false).await;
    p.wire.lose_answers();
    let id = p.submit(&central, p.spec("criada sem resposta")).await;
    p.turned(1).await;
    assert_eq!(get(&central, id).await["delivery"], "sent");
    p.wire.heal();
    until(&central, id, "o fim", is("completed")).await;

    p.wire.lose_answers();
    act(&central, id, json!({ "type": "message", "text": "mensagem sem resposta" })).await;
    p.turned(2).await;
    assert_eq!(get(&central, id).await["pending"].as_array().unwrap().len(), 1);
    p.wire.heal();
    until(&central, id, "a mensagem", |t| is("completed")(t) && t["task"]["turns"] == 2).await;

    // Uma pergunta do agent, posta no banco com a máquina parada: a CLI falsa não fala MCP.
    machine.stop().await;
    {
        let store = Store::open(&db_in(&p.dir.path().join("machine"))).unwrap();
        let input = QuestionInput { text: "Qual cor?".into(), options: vec!["azul".into(), "verde".into()], ..Default::default() };
        let task = store.list_tasks(1, None, &Default::default()).unwrap().remove(0);
        store
            .update_task(task.id, |task| {
                task.questions.push(AgentQuestion::new(1, input).unwrap());
                true
            })
            .unwrap();
    }
    let machine = p.machine().await;
    until(&central, id, "a pergunta", |t| t["task"]["questions"][0]["state"] == "open" && t["online"] == true).await;
    p.wire.lose_answers();
    act(&central, id, json!({ "type": "answer", "number": 1, "option": "B" })).await;
    p.turned(3).await;
    p.wire.heal();
    until(&central, id, "a resposta", |t| is("completed")(t) && t["task"]["questions"][0]["state"] == "answered").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let turns = p.turns();
    assert_eq!(turns.len(), 3, "{turns:?}");
    assert!(turns[2].contains("verde"), "{turns:?}");
    let tasks = there(&machine).await;
    assert_eq!(tasks.len(), 1);
    same_log(&central, &machine, id, &tasks[0]).await;
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancela_revisa_mescla_descarta_e_apaga() {
    let (p, central, machine) = pair().await;
    p.share(&machine, &["review", "worktree"], false).await;
    let running = p.submit(&central, p.spec("espera para sempre")).await;
    p.turned(1).await;
    assert_eq!(act(&central, running, json!({ "type": "cancel" })).await.0, 200);
    until(&central, running, "o cancelamento", is("cancelled")).await;
    assert_eq!(act(&central, running, json!({ "type": "cancel" })).await.0, 200);
    until(&central, running, "o segundo, sem erro", is("cancelled")).await;

    let isolated = |prompt: &str| {
        let mut spec = p.spec(prompt);
        spec["isolated"] = json!(true);
        spec
    };
    let (kept, dropped) = (p.submit(&central, isolated("escreve e fica")).await, p.submit(&central, isolated("escreve e sai")).await);
    for id in [kept, dropped] {
        until(&central, id, "a revisão", is("review")).await;
        let (status, diff) = central.call("GET", &format!("/api/remote-tasks/{id}/review"), json!({})).await;
        assert_eq!((status, diff["review"]["files"][0]["path"].as_str()), (200, Some("novo.txt")), "{diff}");
    }
    let file = p.dir.path().join("projeto/novo.txt");
    assert!(!file.exists());
    // A resposta da mescla se perde: o pedido sai de novo e não mescla outra vez.
    p.wire.lose_answers();
    let (answer, _) = tokio::join!(act(&central, kept, json!({ "type": "merge" })), async {
        while !file.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        p.wire.heal();
    });
    assert_eq!((answer.0, answer.1["task"]["worktree"]["state"].as_str()), (200, Some("merged")), "{}", answer.1);
    let (status, now) = act(&central, dropped, json!({ "type": "discard" })).await;
    assert_eq!((status, now["task"]["worktree"]["state"].as_str()), (200, Some("discarded")), "{now}");
    let log = Command::new("git").args(["rev-list", "--count", "HEAD"]).current_dir(p.dir.path().join("projeto")).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&log.stdout).trim(), "2", "um commit a mais");

    assert_eq!(central.call("DELETE", &format!("/api/remote-tasks/{dropped}"), json!({})).await.0, 204);
    assert_eq!(get(&central, dropped).await["code"], "remote_task_not_found");
    assert_eq!(there(&machine).await.len(), 2);
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_projeto_fechado_e_a_saida_do_central_nao_perdem_a_copia() {
    let (p, central, machine) = pair().await;
    p.share(&machine, &["talk"], false).await;
    let id = p.submit(&central, p.spec("um")).await;
    let done = until(&central, id, "o fim", is("completed")).await;
    let count = async |node: &Node| node.call("GET", &format!("/api/remote-tasks/{id}/events"), json!({})).await.1.as_array().unwrap().len();
    let (_, tasks) = (done, there(&machine).await);
    same_log(&central, &machine, id, &tasks[0]).await;
    let copied = count(&central).await;

    let grant = format!("/api/machine-grants/{}", p.project);
    assert_eq!(machine.call("DELETE", &grant, json!({})).await.0, 204);
    until(&central, id, "a permissão sair", |t| t["permissions"] == json!([]) && t["withheld"] == true).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    let now = get(&central, id).await;
    assert_eq!((now["task"]["summary"].as_str(), count(&central).await), (Some("feito"), copied), "a cópia fica: {now}");
    act(&central, id, json!({ "type": "message", "text": "fechado" })).await;
    let now = until(&central, id, "a recusa", |t| t["pending"][0]["error"].is_string()).await;
    let pending = now["pending"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(central.call("DELETE", &format!("/api/remote-tasks/{id}/actions/{pending}"), json!({})).await.0, 200);
    p.share(&machine, &["talk"], false).await;
    until(&central, id, "a permissão voltar", |t| t["permissions"] == json!(["talk"]) && t["withheld"] == false).await;
    act(&central, id, json!({ "type": "message", "text": "dois" })).await;
    until(&central, id, "o segundo turno", |t| is("completed")(t) && t["task"]["turns"] == 2).await;

    // Sai e entra de novo: nada vem liberado, e o que se pediu antes espera sem se perder.
    assert_eq!(machine.call("DELETE", "/api/machines/central", json!({})).await.0, 204);
    until(&central, id, "a saída", |t| t["online"] == false).await;
    act(&central, id, json!({ "type": "message", "text": "três" })).await;
    join(&central, &machine, &p.wire).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    let now = get(&central, id).await;
    assert!(now["pending"][0]["error"].is_null() && now["task"]["summary"] == "feito", "{now}");
    p.share(&machine, &["talk"], false).await;
    until(&central, id, "o terceiro turno", |t| is("completed")(t) && t["task"]["turns"] == 3 && t["detached"] == false).await;
    assert_eq!(p.turns(), ["um", "dois", "três"]);
    let tasks = there(&machine).await;
    assert_eq!(tasks.len(), 1);
    same_log(&central, &machine, id, &tasks[0]).await;
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_aceite_perdido_com_o_projeto_fechado_volta_quando_ele_e_liberado() {
    let (p, central, machine) = pair().await;
    p.share(&machine, &[], false).await;
    p.wire.lose_answers();
    let id = p.submit(&central, p.spec("aceita sem resposta")).await;
    p.turned(1).await;
    assert_eq!(machine.call("DELETE", &format!("/api/machine-grants/{}", p.project), json!({})).await.0, 204);
    p.wire.heal();
    let now = until(&central, id, "a recusa da repetição", |t| t["delivery"] == "rejected").await;
    assert!(now["error"].as_str().unwrap().contains("já tinha aceitado"), "{now}");

    p.share(&machine, &[], false).await;
    let now = until(&central, id, "a tarefa", is("completed")).await;
    assert_eq!((now["delivery"].as_str(), now["error"].is_null(), p.turns().len()), (Some("accepted"), true, 1), "{now}");
    same_log(&central, &machine, id, &there(&machine).await[0]).await;
    machine.stop().await;
    central.stop().await;
}
