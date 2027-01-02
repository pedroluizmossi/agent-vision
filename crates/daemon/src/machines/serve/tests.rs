//! A máquina com um central escrito à mão do outro lado da ligação de verdade (TLS e WebSocket), e uma CLI falsa. O core tem os próprios
//! testes (`crates/core/tests/remote_inbox.rs`): aqui se confere o que passa pela rede.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use av_core::machines::{Central, Host, SecretPlace};
use av_core::remote::{ProjectGrant, RemotePermission};
use av_core::{AgentKind, EventKind, Limits, Store, TaskEvent};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

use super::super::protocol::SUBPROTOCOL;
use super::super::{Machines, Tuning, tls};
use super::*;
use crate::Config;
use crate::vault::Vault;
use crate::vault::fake::keyring_of;

/// `espera` segura o turno até `go`, e o arquivo `lento` faz o mesmo com a consulta dos modelos. `prompts` guarda uma linha por turno aberto.
const CLI: &str = r#"case " $* " in *" --safe-mode "*)
    if [ -f "$ctl/lento" ]; then
        : > "$ctl/consultou"
        while [ ! -f "$ctl/go" ]; do [ -d "$ctl" ] || exit 0; sleep 0.02; done
    fi
    exit 1 ;;
esac
prompt=$(cat)
printf '%s\n' "$prompt" >> "$ctl/prompts"
echo '{"type":"system","subtype":"init","session_id":"s","model":"fake"}'
case "$prompt" in *espera*) while [ ! -f "$ctl/go" ]; do [ -d "$ctl" ] || exit 0; sleep 0.02; done ;; esac
echo '{"type":"assistant","message":{"model":"fake","content":[{"type":"text","text":"feito"}]}}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"feito"}'"#;

/// A máquina, sem o servidor da API, e a porta do central.
struct Scene {
    dir: tempfile::TempDir,
    mgr: Manager,
    machines: Arc<Machines>,
    listener: TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
    central: Uuid,
    /// O dono das tarefas (`Central::owner`).
    owner: Uuid,
    project: Uuid,
}

/// Uma ligação, do lado do central.
struct Link {
    ws: WebSocketStream<tokio_rustls::server::TlsStream<TcpStream>>,
    next: u64,
    pushes: VecDeque<Value>,
}

impl Scene {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("agent-vision.db");
        let ctl = av_fake_cli::sh_path(dir.path());
        let mut bins: HashMap<AgentKind, PathBuf> = AgentKind::ALL.iter().map(|kind| (*kind, PathBuf::from("/nao/existe"))).collect();
        bins.insert(AgentKind::ClaudeCode, av_fake_cli::sh(&dir.path().join("claude"), &format!("ctl=\"{ctl}\"\n{CLI}")));
        let mgr = Manager::with_limits(Store::open(&db).unwrap(), bins, Limits::default()).unwrap();
        let folder = dir.path().join("projeto");
        std::fs::create_dir(&folder).unwrap();
        let project = mgr.add_project(folder.to_str().unwrap(), Some("app".into())).unwrap().id;

        let pair = tls::generate().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let central = Uuid::new_v4();
        let joined = Central {
            addr: listener.local_addr().unwrap().to_string(),
            fingerprint: tls::fingerprint(&pair.cert),
            id: central,
            name: "à mão".into(),
            joined_at: chrono::Utc::now(),
            token: SecretPlace::Keyring,
            stopped: None,
        };
        let owner = joined.owner();
        mgr.set_machine_central(Some(&joined)).unwrap();
        keyring_of(&db).put("machines.token", "t");
        let tuning = Tuning {
            ping: Duration::from_millis(100),
            lost: Duration::from_secs(5),
            retry_min: Duration::from_millis(20),
            retry_max: Duration::from_millis(100),
            retry_secret: Duration::from_millis(100),
            poll: Duration::from_secs(30),
            host: Some(Host::Known("m".into())),
            desk: Default::default(),
        };
        let config = Config { db_path: db.clone(), machines_tuning: tuning, ..Config::for_tests() };
        let machines = Machines::new(mgr.clone(), Arc::new(Vault::system(&db)), &config);
        machines.start().await;
        let scene = Self { dir, mgr, machines, listener, acceptor: tls::acceptor(pair.cert, pair.key).unwrap(), central, owner, project };
        scene.share(&[RemotePermission::Talk]);
        scene
    }

    fn share(&self, permissions: &[RemotePermission]) {
        self.mgr.set_machine_grant(ProjectGrant { project_id: self.project, permissions: permissions.to_vec(), full: false }).unwrap().unwrap();
    }

    fn spec(&self, prompt: &str) -> Value {
        json!({ "project_id": self.project, "prompt": prompt, "autonomy": "read_only" })
    }

    fn turns(&self) -> usize {
        std::fs::read_to_string(self.dir.path().join("prompts")).unwrap_or_default().lines().count()
    }

    fn go(&self) {
        std::fs::write(self.dir.path().join("go"), "").unwrap();
    }

    /// A próxima ligação da máquina, já aceita.
    async fn link(&self) -> Link {
        let accepted = async {
            let (stream, _) = self.listener.accept().await.unwrap();
            let tls = self.acceptor.accept(stream).await.unwrap();
            #[allow(clippy::result_large_err, reason = "a assinatura é da biblioteca")]
            let echo = |_: &Request, mut response: Response| {
                response.headers_mut().insert("sec-websocket-protocol", SUBPROTOCOL.parse().unwrap());
                Ok(response)
            };
            let mut ws = tokio_tungstenite::accept_hdr_async(tls, echo).await.unwrap();
            let hello = ws.next().await.unwrap().unwrap();
            assert!(hello.to_text().unwrap().contains("hello"));
            let welcome = json!({ "type": "welcome", "protocol": 1, "central_id": self.central, "generation": Uuid::new_v4() });
            ws.send(Message::Text(welcome.to_string().into())).await.unwrap();
            Link { ws, next: 0, pushes: VecDeque::new() }
        };
        tokio::time::timeout(Duration::from_secs(10), accepted).await.expect("a máquina liga")
    }
}

impl Link {
    async fn send(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        let request = json!({ "type": "request", "id": self.next, "method": method, "params": params });
        self.ws.send(Message::Text(request.to_string().into())).await.unwrap();
        self.next
    }

    /// A próxima mensagem. Devolve a resposta, ou guarda o aviso e devolve `None`.
    async fn step(&mut self) -> Option<Value> {
        let message = tokio::time::timeout(Duration::from_secs(10), self.ws.next()).await.expect("a máquina fala").unwrap().unwrap();
        let Message::Text(text) = message else { return None };
        let value: Value = serde_json::from_str(&text).unwrap();
        if value["type"] == "push" {
            self.pushes.push_back(value);
            return None;
        }
        Some(value)
    }

    async fn answer(&mut self, id: u64) -> Result<Value, String> {
        loop {
            if let Some(mut reply) = self.step().await
                && reply["id"] == id
            {
                return match reply["error"]["code"].as_str() {
                    Some(code) => Err(code.to_owned()),
                    None => Ok(reply["result"].take()),
                };
            }
        }
    }

    async fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.send(method, params).await;
        self.answer(id).await
    }

    async fn push(&mut self, ok: impl Fn(&Value) -> bool) -> Value {
        loop {
            while let Some(push) = self.pushes.pop_front() {
                if ok(&push) {
                    return push;
                }
            }
            self.step().await;
        }
    }

    /// Os avisos que chegam durante `span`.
    async fn pushes_for(&mut self, span: Duration) -> Vec<Value> {
        let until = tokio::time::Instant::now() + span;
        while let Ok(message) = tokio::time::timeout_at(until, self.ws.next()).await {
            if let Message::Text(text) = message.unwrap().unwrap() {
                self.pushes.push_back(serde_json::from_str(&text).unwrap());
            }
        }
        self.pushes.drain(..).collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cria_acompanha_conversa_e_a_revogacao_cala_a_maquina() {
    let s = Scene::new().await;
    let mut link = s.link().await;
    let catalog = link.ask("catalog", json!({})).await.unwrap();
    assert_eq!((&catalog["projects"][0]["name"], &catalog["projects"][0]["git"]), (&json!("app"), &json!(false)));
    assert_eq!(link.ask("arquivos", json!({})).await.unwrap_err(), "unknown_method");
    assert_eq!(link.ask("task.create", json!({ "spec": 1 })).await.unwrap_err(), "invalid");
    assert!(link.ask("status", Value::Null).await.unwrap()["version"].is_string());

    // Uma tarefa da máquina não gera aviso nenhum.
    let local = json!({ "agent": "claude_code", "prompt": "local", "cwd": s.dir.path().join("projeto") });
    let local = s.mgr.submit(serde_json::from_value(local).unwrap()).unwrap().id;
    let quiet = link.pushes_for(Duration::from_millis(900)).await;
    assert!(quiet.iter().all(|push| push["push"] == "catalog" || push["push"] == "tasks") && quiet.len() <= 2, "{quiet:?}");

    let reference = Uuid::new_v4();
    let created = link.ask("task.create", json!({ "client_ref": reference, "spec": s.spec("espera") })).await.unwrap();
    let task: Uuid = serde_json::from_value(created["task_id"].clone()).unwrap();
    let id = json!(task);
    link.push(|push| push["push"] == "tasks").await;
    let events = link.push(|push| push["push"] == "events").await;
    assert_eq!(events["data"]["task_id"], id);
    let sync = link.ask("tasks.sync", json!({ "cursor": null })).await.unwrap();
    assert_eq!((sync["tasks"].as_array().unwrap().len(), &sync["tasks"][0]["client_ref"]), (1, &json!(reference)));
    assert!(!sync.to_string().contains(&local.to_string()));
    let page = link.ask("task.events", json!({ "task_id": id, "after": 0 })).await.unwrap();
    assert!(page["events"].as_array().unwrap().iter().any(|e| e["type"] == "user_message" && e["text"] == "espera"));
    let act = json!({ "task_id": id, "action_id": Uuid::new_v4(), "action": { "type": "message", "text": "mais" } });
    assert_eq!(link.ask("task.act", act).await.unwrap()["task"]["queue"][0]["text"], "mais");
    assert_eq!(link.ask("task.review", json!({ "task_id": id })).await.unwrap_err(), "denied");

    // Revogado no meio do turno: o que a tarefa faz daqui em diante não sai.
    s.mgr.remove_machine_grant(s.project).unwrap();
    link.pushes.clear();
    s.go();
    let after = link.pushes_for(Duration::from_millis(1200)).await;
    assert!(s.mgr.get_task(task).unwrap().status.is_idle(), "o turno terminou");
    assert!(!after.iter().any(|push| push["push"] == "events" || push["push"] == "partial"), "{after:?}");
    assert!(after.iter().any(|push| push["push"] == "catalog"), "mas o central sabe que algo mudou: {after:?}");
    assert_eq!(link.ask("task.events", json!({ "task_id": id, "after": 0 })).await.unwrap_err(), "denied");
    let sync = link.ask("tasks.sync", json!({ "cursor": null })).await.unwrap();
    assert_eq!((&sync["tasks"], &sync["withheld"]), (&json!([]), &json!([id])));
    assert_eq!(s.turns(), 2, "a local e a primeira: a mensagem da fila não abriu turno");
    s.machines.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_leitura_em_andamento_quando_a_liberacao_sai_nao_e_respondida() {
    let s = Scene::new().await;
    std::fs::write(s.dir.path().join("lento"), "").unwrap();
    let mut link = s.link().await;
    let id = link.send("catalog", json!({})).await;
    // A máquina já leu os projetos e espera os modelos da CLI.
    let asked = s.dir.path().join("consultou");
    for _ in 0..400 {
        if asked.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(asked.exists(), "a consulta começou");
    s.mgr.remove_machine_grant(s.project).unwrap();
    s.go();
    assert_eq!(link.answer(id).await.unwrap_err(), "busy");
    assert_eq!(link.ask("catalog", json!({})).await.unwrap()["projects"], json!([]));
    s.machines.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ligacao_que_cai_depois_do_pedido_nao_o_faz_duas_vezes() {
    let s = Scene::new().await;
    s.go();
    let create = json!({ "client_ref": Uuid::new_v4(), "spec": s.spec("oi") });
    let mut link = s.link().await;
    link.send("task.create", create.clone()).await;
    // A tarefa nasceu, e a resposta dela se perde com a ligação.
    for _ in 0..500 {
        if s.turns() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    drop(link);
    let mut link = s.link().await;
    let again = link.ask("task.create", create).await.unwrap();
    let id: Uuid = serde_json::from_value(again["task_id"].clone()).unwrap();
    let settled = async || {
        for _ in 0..500 {
            let task = s.mgr.get_task(id).unwrap();
            if task.status.is_settled() {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("a tarefa não terminou");
    };
    settled().await;
    assert_eq!(s.turns(), 1);

    // A mensagem, com a queda logo depois de ela sair: a máquina termina o que começou.
    let act = json!({ "task_id": id, "action_id": Uuid::new_v4(), "action": { "type": "message", "text": "mais" } });
    link.send("task.act", act.clone()).await;
    for _ in 0..500 {
        if s.turns() > 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    drop(link);
    let mut link = s.link().await;
    link.ask("task.act", act).await.unwrap();
    assert_eq!((settled().await.turns, s.turns()), (2, 2));

    // O que mudou com a ligação caída está na sincronização, sem aviso nenhum.
    let cursor = link.ask("tasks.sync", json!({ "cursor": null })).await.unwrap()["cursor"].clone();
    drop(link);
    s.mgr.rename_task(id, Some("outro nome".into())).unwrap();
    let mut link = s.link().await;
    let sync = link.ask("tasks.sync", json!({ "cursor": cursor })).await.unwrap();
    assert_eq!(sync["tasks"][0]["task"]["title"], "outro nome");
    s.machines.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn os_avisos_vao_em_lotes_e_quem_nao_le_nao_os_acumula() {
    let s = Scene::new().await;
    s.go();
    let params = serde_json::from_value(json!({ "client_ref": Uuid::new_v4(), "spec": s.spec("oi") })).unwrap();
    let task = s.mgr.inbox_create(s.owner, params).await.unwrap().task_id;
    let (bus, feed) = broadcast::channel(64);
    let (tx, mut batches) = mpsc::channel(1);
    let watcher = tokio::spawn(watch(s.mgr.clone(), s.owner, feed, tx));
    let event = |seq| BusMessage::TaskEvent(TaskEvent { task_id: task, seq, ts: chrono::Utc::now(), kind: EventKind::Notice { text: "x".into() } });
    bus.send(event(1)).unwrap();
    let first = batches.recv().await.unwrap().allowed(&s.mgr);
    assert!(matches!(first[..], [LinkPush::Events { last_seq: 1, .. }]), "{first:?}");

    // Uma rajada dentro do intervalo vira um aviso, com o último número.
    let begun = std::time::Instant::now();
    for seq in 2..=40 {
        bus.send(event(seq)).unwrap();
    }
    let burst = batches.recv().await.unwrap().allowed(&s.mgr);
    assert!(matches!(burst[..], [LinkPush::Events { last_seq: 40, .. }]), "{burst:?}");
    assert!(begun.elapsed() >= GAP / 2, "{:?}", begun.elapsed());

    // Ninguém lê: milhares de mensagens depois, há poucos lotes, e a perda virou "releia".
    for seq in 41..5000 {
        bus.send(event(seq)).unwrap();
        if seq % 500 == 0 {
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    }
    tokio::time::sleep(GAP * 3).await;
    let mut left = Vec::new();
    while let Ok(Some(batch)) = tokio::time::timeout(GAP * 3, batches.recv()).await {
        left.extend(batch.allowed(&s.mgr));
    }
    assert!(left.len() < 12 && left.iter().any(|push| matches!(push, LinkPush::Tasks)), "{}", left.len());

    // O lote conferido antes de uma liberação sair não leva mais nada da conversa.
    bus.send(event(6000)).unwrap();
    let late = batches.recv().await.unwrap();
    s.mgr.remove_machine_grant(s.project).unwrap();
    let late = late.allowed(&s.mgr);
    assert!(matches!(late[..], [LinkPush::Catalog, LinkPush::Tasks]), "{late:?}");
    drop(batches);
    tokio::time::timeout(Duration::from_secs(5), watcher).await.expect("a vigia acaba com a ligação").unwrap();
    s.machines.shutdown().await;
}
