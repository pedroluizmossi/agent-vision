//! O lado do central contra uma máquina de mentira, que fala o protocolo de verdade (convite, TLS, WebSocket) e responde como o teste manda.

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use av_core::machines::Identity;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

use crate::machines::tests::{Node, any, db_in, enroll, hello, identity, next, open, tuning};
use crate::{Config, TEST_TOKEN};

/// Uma tarefa na máquina.
#[derive(Clone)]
struct There {
    id: Uuid,
    status: &'static str,
    last_seq: u64,
    /// Em que ponto do feed ela mudou.
    version: u64,
    deleted: bool,
}

/// O que a máquina guarda, e continua guardado entre duas ligações.
#[derive(Default)]
struct Brain {
    /// Pela referência.
    tasks: BTreeMap<Uuid, There>,
    version: u64,
    created: Vec<Uuid>,
    actions: Vec<(Uuid, Value)>,
    calls: Vec<String>,
    /// Faz o pedido e derruba a ligação sem responder, uma vez.
    drop_on: Option<&'static str>,
    /// Faz o pedido e não responde.
    silent: Option<&'static str>,
    refuse: HashMap<&'static str, (&'static str, &'static str)>,
    /// A próxima sincronização diz que o cursor não vale mais.
    reset: bool,
    /// Responde `tasks.sync` com isto a mais.
    extra: Vec<Value>,
    /// De projetos que deixaram de ser liberados, pela referência.
    withheld: Vec<Uuid>,
    /// Eventos por página.
    page: usize,
    strange_event: Option<u64>,
    /// Este evento vai sem o `seq`.
    lost_seq: Option<u64>,
    /// A tarefa destas referências vai num formato que o central não entende.
    garbled: Vec<Uuid>,
}

impl Brain {
    fn touch(&mut self, client_ref: Uuid, change: impl FnOnce(&mut There)) {
        self.version += 1;
        let version = self.version;
        let task = self.tasks.get_mut(&client_ref).unwrap();
        change(task);
        task.version = version;
    }

    fn task(task: &There) -> Value {
        json!({
            "id": task.id, "agent": "codex", "prompt": "p", "cwd": "/longe", "status": task.status, "created_at": "2026-12-01T10:00:00Z", "started_at": null,
            "finished_at": null, "exit_code": null, "session_id": "segredo-da-cli", "cost_usd": 1.5, "summary": format!("fim {}", task.status), "retry_of": null,
            "parent_id": Uuid::new_v4(), "meta": { "x.y": "z" }, "campo_novo": 1,
        })
    }

    fn by_id(&self, params: &Value) -> Result<Uuid, (&'static str, &'static str)> {
        self.tasks.iter().find(|(_, t)| json!(t.id) == params["task_id"] && !t.deleted).map(|(r, _)| *r).ok_or(("not_found", "não existe"))
    }

    fn answer(&mut self, method: &str, params: &Value) -> Result<Value, (&'static str, &'static str)> {
        self.calls.push(method.to_owned());
        if let Some(refusal) = self.refuse.get(method) {
            return Err(*refusal);
        }
        match method {
            "catalog" => Ok(json!({
                "projects": [{ "id": Uuid::nil(), "name": "site\u{1b}[31m", "git": true, "permissions": ["talk", "review", "worktree"], "full": false }],
                "agents": [], "presets": [],
            })),
            "task.create" => {
                let client_ref: Uuid = serde_json::from_value(params["client_ref"].clone()).unwrap();
                if !self.tasks.contains_key(&client_ref) {
                    self.version += 1;
                    self.created.push(client_ref);
                    self.tasks.insert(client_ref, There { id: Uuid::new_v4(), status: "running", last_seq: 2, version: self.version, deleted: false });
                }
                let task = &self.tasks[&client_ref];
                Ok(json!({ "task_id": task.id, "task": Self::task(task) }))
            }
            "tasks.sync" => {
                let reset = std::mem::take(&mut self.reset);
                let after: u64 = if reset { 0 } else { params["cursor"].as_str().map_or(0, |c| c.parse().unwrap()) };
                let mut tasks: Vec<Value> = self
                    .tasks
                    .iter()
                    .filter(|(r, t)| t.version > after && !(reset && t.deleted) && !self.withheld.contains(r))
                    .map(|(r, t)| json!({ "task_id": t.id, "client_ref": r, "last_seq": t.last_seq,
                        "task": if self.garbled.contains(r) { json!({ "status": 7 }) } else { json!((!t.deleted).then(|| Self::task(t))) } }))
                    .collect();
                tasks.extend(self.extra.clone());
                Ok(json!({ "tasks": tasks, "cursor": self.version.to_string(), "more": false, "reset": reset,
                    "withheld": self.withheld.iter().map(|r| self.tasks[r].id).collect::<Vec<_>>() }))
            }
            "task.events" => {
                let task = &self.tasks[&self.by_id(params)?];
                let first = params["after"].as_u64().unwrap() + 1;
                let last = task.last_seq.min(first + self.page.max(1) as u64 - 1);
                let event = |seq: u64| match self.strange_event {
                    _ if self.lost_seq == Some(seq) => json!({ "task_id": task.id, "ts": "2026-12-01T10:00:00Z", "type": "message", "text": "sem lugar" }),
                    Some(strange) if strange == seq => json!({ "task_id": task.id, "seq": seq, "ts": "2026-12-01T10:00:00Z", "type": "do_futuro", "x": {} }),
                    _ => json!({ "task_id": task.id, "seq": seq, "ts": "2026-12-01T10:00:00Z", "type": "message", "text": format!("evento {seq}") }),
                };
                Ok(json!({ "events": (first..=last).map(event).collect::<Vec<_>>(), "more": last < task.last_seq }))
            }
            "task.act" => {
                let client_ref = self.by_id(params)?;
                let action_id = serde_json::from_value(params["action_id"].clone()).unwrap();
                if !self.actions.iter().any(|(id, _)| *id == action_id) {
                    self.actions.push((action_id, params["action"].clone()));
                    match params["action"]["type"].as_str().unwrap() {
                        "delete" => self.touch(client_ref, |t| t.deleted = true),
                        "cancel" => self.touch(client_ref, |t| t.status = "cancelled"),
                        "merge" => self.touch(client_ref, |t| t.status = "completed"),
                        _ => {}
                    }
                }
                let task = &self.tasks[&client_ref];
                Ok(json!({ "task_id": task.id, "task": (!task.deleted).then(|| Self::task(task)) }))
            }
            "task.review" => {
                self.by_id(params)?;
                Ok(json!({ "review": { "files": [], "omitted": 0, "additions": 3, "deletions": 1, "target_branch": "main" } }))
            }
            _ => Err(("unknown_method", "não sei")),
        }
    }
}

struct Fake {
    invite: String,
    me: Identity,
    token: String,
    brain: Arc<Mutex<Brain>>,
}

/// A ligação, que cai com ele.
struct Live {
    push: mpsc::UnboundedSender<Value>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Live {
    fn push(&self, kind: &str, data: Value) {
        let mut message = json!({ "type": "push", "push": kind });
        if !data.is_null() {
            message["data"] = data;
        }
        let _ = self.push.send(message);
    }
}

impl Fake {
    async fn join(central: &Node) -> Self {
        let (invite, me) = (central.invite().await, identity());
        let token = enroll(&invite, me).await.unwrap();
        Self { invite, me, token, brain: Arc::new(Mutex::new(Brain { page: 100, ..Default::default() })) }
    }

    fn brain(&self) -> std::sync::MutexGuard<'_, Brain> {
        self.brain.lock().unwrap()
    }

    fn count(&self, method: &str) -> usize {
        self.brain().calls.iter().filter(|m| *m == method).count()
    }

    async fn connect(&self) -> Live {
        let mut ws = open(&self.invite, &self.token).await.unwrap();
        ws.send(hello(self.me, 1)).await.unwrap();
        assert_eq!(next(&mut ws).await.unwrap()["type"], "welcome");
        let brain = self.brain.clone();
        let (push, mut pushes) = mpsc::unbounded_channel::<Value>();
        let task = tokio::spawn(async move {
            loop {
                let out = tokio::select! {
                    Some(push) = pushes.recv() => push,
                    message = ws.next() => {
                        let text = match message {
                            Some(Ok(Message::Text(text))) => text,
                            Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                            Some(Ok(_)) => continue,
                        };
                        let request: Value = serde_json::from_str(&text).unwrap();
                        if request["type"] != "request" {
                            return;
                        }
                        let method = request["method"].as_str().unwrap();
                        let mut brain = brain.lock().unwrap();
                        let answer = brain.answer(method, &request["params"]);
                        if brain.drop_on.take_if(|m| *m == method).is_some() {
                            return;
                        }
                        if brain.silent == Some(method) {
                            continue;
                        }
                        match answer {
                            Ok(result) => json!({ "type": "response", "id": request["id"], "result": result }),
                            Err((code, message)) => json!({ "type": "response", "id": request["id"], "error": { "code": code, "message": message } }),
                        }
                    }
                };
                if ws.send(Message::Text(out.to_string().into())).await.is_err() {
                    return;
                }
            }
        });
        Live { push, task }
    }
}

async fn central(dir: &Path, addr: Option<SocketAddr>) -> Node {
    Node::start(dir, "a", addr).await
}

/// Com uma consulta periódica que não chega a tempo: só os avisos movem a cópia.
async fn without_poll(dir: &Path) -> Node {
    Node::start_with(dir, crate::machines::Tuning { poll: Duration::from_secs(600), ..tuning("a") }, any()).await
}

fn body(id: Uuid, fake: &Fake, prompt: &str) -> Value {
    json!({ "id": id, "machine_id": fake.me.machine_id, "spec": { "project_id": Uuid::nil(), "prompt": prompt, "autonomy": "read_only" } })
}

async fn submit(node: &Node, fake: &Fake) -> Uuid {
    let id = Uuid::new_v4();
    let (status, task) = node.call("POST", "/api/remote-tasks", body(id, fake, "p")).await;
    assert_eq!(status, 201, "{task}");
    id
}

async fn get(node: &Node, id: Uuid) -> Value {
    node.call("GET", &format!("/api/remote-tasks/{id}"), json!({})).await.1
}

async fn until(node: &Node, id: Uuid, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..750 {
        let now = get(node, id).await;
        if ok(&now) {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("esperava {what}: {:#}", get(node, id).await);
}

async fn wait_for(what: &str, ok: impl Fn() -> bool) {
    for _ in 0..750 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("esperava {what}");
}

async fn act(node: &Node, id: Uuid, action: Value) -> (u16, Value) {
    node.call("POST", &format!("/api/remote-tasks/{id}/actions"), json!({ "id": Uuid::new_v4(), "action": action })).await
}

async fn seqs(node: &Node, id: Uuid) -> Vec<u64> {
    let (_, events) = node.call("GET", &format!("/api/remote-tasks/{id}/events"), json!({})).await;
    assert!(events.as_array().unwrap().iter().all(|e| e["task_id"] == json!(id)), "o id é o daqui");
    events.as_array().unwrap().iter().map(|e| e["seq"].as_u64().unwrap()).collect()
}

fn delivery(task: &Value) -> &str {
    task["delivery"].as_str().unwrap_or_default()
}

/// Ouve o barramento do daemon, como o app.
async fn bus(node: &Node) -> mpsc::UnboundedReceiver<Value> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut request = format!("ws://{}/api/ws", node.addr).into_client_request().unwrap();
    request.headers_mut().insert("authorization", format!("Bearer {TEST_TOKEN}").parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(Ok(message)) = ws.next().await {
            if let Message::Text(text) = message {
                let _ = tx.send(serde_json::from_str(&text).unwrap());
            }
        }
    });
    rx
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queda_logo_apos_o_aceite_nao_cria_outra_tarefa() {
    let dir = tempfile::tempdir().unwrap();
    let node = central(dir.path(), any()).await;
    let fake = Fake::join(&node).await;
    let id = submit(&node, &fake).await;
    let waiting = get(&node, id).await;
    assert_eq!((delivery(&waiting), &waiting["online"]), ("waiting", &json!(false)), "fora do ar não é erro");

    fake.brain().drop_on = Some("task.create");
    let first = fake.connect().await;
    wait_for("a criação", || fake.brain().created.len() == 1).await;
    let sent = until(&node, id, "a ligação caída", |t| t["online"] == false).await;
    assert_eq!(delivery(&sent), "sent");
    drop(first);
    let _live = fake.connect().await;
    let now = until(&node, id, "o aceite e a conversa", |t| delivery(t) == "accepted" && t["last_seq"] == 2).await;
    assert_eq!(fake.brain().created, [id]);
    assert_eq!(now["task"]["id"], json!(id));
    assert!(now["task"]["session_id"].is_null() && now["task"]["parent_id"].is_null() && now["task"]["meta"].is_null(), "{now}");
    assert_eq!((now["project_name"].as_str(), now["permissions"][0].as_str()), (Some("site[31m"), Some("talk")));
    assert!(now["confirmed_at"].is_string() && now["online"] == true);
    assert_eq!(seqs(&node, id).await, [1, 2]);

    // Fora do que é daqui: nem na lista, nem nas contagens, nem nos custos.
    assert_eq!(node.call("GET", "/api/tasks", json!({})).await.1, json!([]));
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pedidos_concorrentes_com_o_mesmo_id_sao_um_so() {
    let dir = tempfile::tempdir().unwrap();
    let node = central(dir.path(), any()).await;
    let fake = Fake::join(&node).await;
    let _live = fake.connect().await;
    let id = Uuid::new_v4();
    let asked = futures_util::future::join_all((0..20).map(|_| node.call("POST", "/api/remote-tasks", body(id, &fake, "p")))).await;
    assert_eq!(asked.iter().filter(|(status, _)| *status == 201).count(), 1);
    assert!(asked.iter().all(|(status, _)| matches!(status, 200 | 201)));
    until(&node, id, "o aceite", |t| delivery(t) == "accepted").await;
    assert_eq!(fake.brain().created, [id]);
    let (status, error) = node.call("POST", "/api/remote-tasks", body(id, &fake, "outro")).await;
    assert_eq!((status, error["code"].as_str()), (409, Some("conflict")));
    let (status, error) = node.call("POST", "/api/remote-tasks", body(Uuid::new_v4(), &fake, &"x".repeat(400 * 1024))).await;
    assert_eq!((status, error["code"].as_str()), (400, Some("invalid")), "não caberia numa mensagem");
    let mut unknown = body(Uuid::new_v4(), &fake, "p");
    unknown["machine_id"] = json!(Uuid::new_v4());
    assert_eq!(node.call("POST", "/api/remote-tasks", unknown).await.0, 404);

    // Cancelar a mesma de dois painéis: um cancelamento.
    let (one, two) = tokio::join!(act(&node, id, json!({ "type": "cancel" })), act(&node, id, json!({ "type": "cancel" })));
    assert_eq!((one.0, two.0), (200, 200));
    until(&node, id, "o cancelamento", |t| t["task"]["status"] == "cancelled" && t["pending"] == json!([])).await;
    assert_eq!(act(&node, id, json!({ "type": "cancel" })).await.0, 200, "cancelar o que já acabou não é erro");
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_enquanto_a_maquina_liga_ou_impede_o_envio_ou_cancela_la() {
    let dir = tempfile::tempdir().unwrap();
    let node = central(dir.path(), any()).await;
    let fake = Fake::join(&node).await;
    let mut asked = Vec::new();
    for _ in 0..30 {
        asked.push(submit(&node, &fake).await);
    }
    let (_live, _) = tokio::join!(fake.connect(), futures_util::future::join_all(asked.iter().rev().map(|id| act(&node, *id, json!({ "type": "cancel" })))));
    for id in asked {
        let now = until(&node, id, "o fim", |t| delivery(t) == "cancelled" || t["task"]["status"] == "cancelled").await;
        assert_eq!(fake.brain().created.contains(&id), delivery(&now) == "accepted", "a cancelada aqui nunca saiu: {now}");
    }
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_central_reiniciado_com_a_fila_cheia_manda_cada_pedido_uma_vez_e_em_ordem() {
    let dir = tempfile::tempdir().unwrap();
    let addr = any();
    let node = central(dir.path(), addr).await;
    let fake = Fake::join(&node).await;
    let addr: SocketAddr = node.overview().await["listener"]["addr"].as_str().unwrap().parse().unwrap();
    let mut asked = Vec::new();
    for _ in 0..25 {
        asked.push(submit(&node, &fake).await);
    }
    for text in ["um", "dois", "três"] {
        let (status, task) = act(&node, asked[0], json!({ "type": "message", "text": text })).await;
        assert_eq!((status, delivery(&task)), (200, "waiting"));
    }
    node.stop().await;
    let node = central(dir.path(), Some(addr)).await;
    node.until("a porta", |o| o["listener"]["addr"].is_string()).await;
    // Cai no meio da fila, com um pedido sem resposta.
    fake.brain().drop_on = Some("task.act");
    let first = fake.connect().await;
    wait_for("a primeira mensagem", || !fake.brain().actions.is_empty()).await;
    drop(first);
    let _live = fake.connect().await;
    until(&node, asked[0], "as mensagens", |t| delivery(t) == "accepted" && t["pending"] == json!([])).await;
    for id in &asked {
        until(&node, *id, "o aceite", |t| delivery(t) == "accepted").await;
    }
    assert_eq!(fake.brain().created, asked);
    let said: Vec<String> = fake.brain().actions.iter().map(|(_, a)| a["text"].as_str().unwrap().to_owned()).collect();
    assert_eq!(said, ["um", "dois", "três"]);
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_fim_com_o_central_desligado_chega_quando_ele_volta() {
    let dir = tempfile::tempdir().unwrap();
    let node = central(dir.path(), any()).await;
    let addr: SocketAddr = {
        let overview = node.until("a porta", |o| o["listener"]["addr"].is_string()).await;
        overview["listener"]["addr"].as_str().unwrap().parse().unwrap()
    };
    let fake = Fake::join(&node).await;
    let live = fake.connect().await;
    let id = submit(&node, &fake).await;
    until(&node, id, "a conversa", |t| t["last_seq"] == 2).await;
    node.stop().await;
    drop(live);
    fake.brain().touch(id, |t| (t.status, t.last_seq) = ("completed", 250));

    let node = central(dir.path(), Some(addr)).await;
    node.until("a porta", |o| o["listener"]["addr"].is_string()).await;
    assert_eq!(get(&node, id).await["task"]["status"], "running", "o último estado conhecido");
    assert_eq!(seqs(&node, id).await, [1, 2], "a cópia se lê sem a máquina");
    let (status, catalog) = node.call("GET", &format!("/api/machines/{}/catalog", fake.me.machine_id), json!({})).await;
    assert_eq!((status, &catalog["online"]), (200, &json!(false)), "{catalog}");
    let _live = fake.connect().await;
    let now = until(&node, id, "o fim", |t| t["task"]["status"] == "completed" && t["last_seq"] == 250).await;
    assert_eq!(now["task"]["summary"], "fim completed");
    assert_eq!(seqs(&node, id).await, (1..=250).collect::<Vec<_>>());
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn uma_rajada_de_avisos_nao_duplica_nem_deixa_lacuna() {
    let dir = tempfile::tempdir().unwrap();
    let node = without_poll(dir.path()).await;
    let fake = Fake::join(&node).await;
    let live = fake.connect().await;
    let id = submit(&node, &fake).await;
    until(&node, id, "a conversa", |t| t["last_seq"] == 2).await;
    fake.brain().page = 7;
    let mut bus = bus(&node).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let there = fake.brain().tasks[&id].id;
    for seq in 3..=600u64 {
        fake.brain().touch(id, |t| t.last_seq = seq);
        live.push("events", json!({ "task_id": there, "last_seq": seq }));
        live.push("partial", json!({ "task_id": there, "seq": seq, "thinking": false, "text": format!("parte {seq}") }));
        if seq % 50 == 0 {
            live.push("tasks", Value::Null);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    // O que não se conhece, mesmo com conteúdo, não derruba a ligação nem vira tarefa.
    live.push("novidade", json!({ "x": [1] }));
    live.push("events", json!({ "task_id": "não é um id" }));
    live.push("events", json!({ "task_id": Uuid::new_v4(), "last_seq": 9 }));
    until(&node, id, "a conversa inteira", |t| t["last_seq"] == 600).await;
    assert_eq!(seqs(&node, id).await, (1..=600).collect::<Vec<_>>());
    assert_eq!(get(&node, id).await["online"], true);

    live.push("partial", json!({ "task_id": there, "seq": 600, "thinking": false, "text": "a última" }));
    let (mut seen, mut partial) = (Vec::new(), false);
    while !partial {
        let message = tokio::time::timeout(Duration::from_secs(10), bus.recv()).await.expect("o último pedaço").unwrap();
        match message["kind"].as_str().unwrap() {
            "remote_task_events" => {
                assert_eq!(message["data"]["id"], json!(id));
                seen.extend(message["data"]["events"].as_array().unwrap().iter().map(|e| e["seq"].as_u64().unwrap()));
            }
            "remote_task_partial" => {
                assert_eq!(message["data"]["task_id"], json!(id));
                partial = message["data"]["text"] == "a última";
            }
            _ => {}
        }
    }
    assert_eq!(seen, (3..=600).collect::<Vec<_>>(), "cada evento uma vez, na ordem");
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sem_avisos_a_consulta_periodica_traz_tudo() {
    let dir = tempfile::tempdir().unwrap();
    let node = central(dir.path(), any()).await;
    let fake = Fake::join(&node).await;
    let _live = fake.connect().await;
    let id = submit(&node, &fake).await;
    until(&node, id, "a conversa", |t| t["last_seq"] == 2).await;
    // Só a conversa andou: o feed de tarefas não diz nada.
    (fake.brain().tasks.get_mut(&id).unwrap().last_seq, fake.brain().strange_event) = (5, Some(4));
    until(&node, id, "os eventos", |t| t["last_seq"] == 5).await;
    let (_, events) = node.call("GET", &format!("/api/remote-tasks/{id}/events?after=3"), json!({})).await;
    assert_eq!((events.as_array().unwrap().len(), events[0]["type"].as_str()), (2, Some("notice")), "o evento desconhecido não some: {events}");
    fake.brain().touch(id, |t| t.status = "completed");
    until(&node, id, "o fim", |t| t["task"]["status"] == "completed").await;
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_reset_refaz_a_fotografia_sem_apagar_os_envios_nem_aceitar_o_que_nao_foi_pedido() {
    let dir = tempfile::tempdir().unwrap();
    let node = without_poll(dir.path()).await;
    let fake = Fake::join(&node).await;
    let live = fake.connect().await;
    let (kept, gone, closed) = (submit(&node, &fake).await, submit(&node, &fake).await, submit(&node, &fake).await);
    for id in [kept, gone, closed] {
        until(&node, id, "a conversa", |t| t["last_seq"] == 2).await;
    }
    fake.brain().refuse.insert("task.create", ("busy", "ocupada"));
    let sent = submit(&node, &fake).await;
    let held = until(&node, sent, "o motivo da espera", |t| t["error"].is_string()).await;
    assert_eq!((delivery(&held), held["error"].as_str()), ("sent", Some("ocupada")), "ocupada não é recusa");
    {
        let mut brain = fake.brain();
        brain.tasks.remove(&gone);
        brain.withheld = vec![closed];
        brain.touch(kept, |t| t.status = "completed");
        brain.reset = true;
        let strange = There { id: Uuid::new_v4(), status: "running", last_seq: 3, version: 1, deleted: false };
        brain.extra = vec![
            json!({ "task_id": strange.id, "client_ref": Uuid::new_v4(), "task": Brain::task(&strange), "last_seq": 3 }),
            json!({ "task_id": Uuid::new_v4(), "client_ref": 7 }),
        ];
    }
    live.push("tasks", Value::Null);
    until(&node, gone, "a que sumiu", |t| t["code"] == "remote_task_not_found").await;
    assert_eq!(get(&node, kept).await["task"]["status"], "completed");
    assert_eq!(delivery(&get(&node, sent).await), "sent");
    fake.brain().refuse.clear();
    until(&node, sent, "o aceite", |t| delivery(t) == "accepted").await;
    let (_, all) = node.call("GET", "/api/remote-tasks", json!({})).await;
    assert_eq!(all.as_array().unwrap().iter().map(|t| t["id"].clone()).collect::<Vec<_>>(), [json!(sent), json!(closed), json!(kept)], "as mais novas antes, e a do projeto fechado fica");

    // Apagada na máquina, a cópia sai.
    fake.brain().touch(kept, |t| t.deleted = true);
    live.push("tasks", Value::Null);
    until(&node, kept, "a exclusão", |t| t["code"] == "remote_task_not_found").await;
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn remover_a_maquina_no_meio_deixa_a_copia_e_a_duvida_para_o_usuario() {
    let dir = tempfile::tempdir().unwrap();
    let node = central(dir.path(), any()).await;
    let fake = Fake::join(&node).await;
    let mut bus = bus(&node).await;
    let live = fake.connect().await;
    let done = submit(&node, &fake).await;
    until(&node, done, "a conversa", |t| t["last_seq"] == 2).await;
    fake.brain().silent = Some("task.create");
    let sent = submit(&node, &fake).await;
    wait_for("a criação sem resposta", || fake.brain().created.len() == 2).await;
    let waiting = submit(&node, &fake).await;
    assert_eq!(node.call("DELETE", &format!("/api/machines/{}", fake.me.machine_id), json!({})).await.0, 204);
    drop(live);

    let [done_now, sent_now, waiting_now] = [get(&node, done).await, get(&node, sent).await, get(&node, waiting).await];
    assert_eq!([delivery(&done_now), delivery(&sent_now), delivery(&waiting_now)], ["accepted", "unsure", "cancelled"]);
    assert!(done_now["detached"] == true && done_now["online"] == false && done_now["machine_name"].is_string(), "{done_now}");
    assert_eq!(seqs(&node, done).await, [1, 2]);
    let (status, error) = act(&node, done, json!({ "type": "message", "text": "oi" })).await;
    assert_eq!((status, error["code"].as_str()), (409, Some("detached")));
    let mut kinds = Vec::new();
    while let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(300), bus.recv()).await {
        kinds.push((message["kind"].as_str().unwrap().to_owned(), message["data"]["id"].clone(), message["data"]["delivery"].clone()));
    }
    assert!(kinds.contains(&("remote_task_updated".into(), json!(sent), json!("unsure"))), "{kinds:?}");
    assert!(kinds.iter().filter(|(kind, ..)| kind == "machines_changed").count() >= 2);

    // Volta com um convite novo: nada sai sozinho.
    fake.brain().silent = None;
    fake.brain().refuse.insert("tasks.sync", ("internal", "x"));
    let invite = node.invite().await;
    let fake = Fake { token: enroll(&invite, fake.me).await.unwrap(), invite, me: fake.me, brain: fake.brain.clone() };
    let creates = fake.count("task.create");
    let _live = fake.connect().await;
    wait_for("uma consulta", || fake.count("catalog") >= 2).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(fake.count("task.create"), creates);
    let (status, new) = node.call("POST", &format!("/api/remote-tasks/{sent}/resolve"), json!({ "resend": true })).await;
    assert_eq!(status, 200, "{new}");
    assert_ne!(new["id"], json!(sent));
    until(&node, new["id"].as_str().unwrap().parse().unwrap(), "o envio novo", |t| delivery(t) == "accepted").await;
    let (status, error) = node.call("POST", &format!("/api/remote-tasks/{sent}/resolve"), json!({ "resend": true })).await;
    assert_eq!((status, error["code"].as_str()), (409, Some("not_unsure")));
    assert_eq!(node.call("DELETE", &format!("/api/remote-tasks/{done}"), json!({})).await.0, 204, "a cópia solta sai sem a máquina");
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn acoes_diretas_pedem_a_maquina_e_trazem_o_erro_dela() {
    let dir = tempfile::tempdir().unwrap();
    let node = central(dir.path(), any()).await;
    let fake = Fake::join(&node).await;
    let live = fake.connect().await;
    let id = submit(&node, &fake).await;
    until(&node, id, "o aceite", |t| delivery(t) == "accepted").await;
    let review = format!("/api/remote-tasks/{id}/review");
    let (status, diff) = node.call("GET", &review, json!({})).await;
    assert_eq!((status, &diff["review"]["additions"], &diff["truncated"]), (200, &json!(3), &json!(false)), "{diff}");

    fake.brain().refuse.insert("task.act", ("denied", "o projeto não libera\u{202e} isso"));
    let (status, error) = act(&node, id, json!({ "type": "merge" })).await;
    assert_eq!((status, error["code"].as_str()), (409, Some("denied")));
    assert!(error["error"].as_str().unwrap().contains("não libera isso"), "{error}");
    let (status, _) = act(&node, id, json!({ "type": "message", "text": "oi" })).await;
    assert_eq!(status, 200);
    let now = until(&node, id, "a recusa da mensagem", |t| t["pending"][0]["error"].is_string()).await;
    let (status, error) = node.call("DELETE", &format!("/api/remote-tasks/{id}"), json!({})).await;
    assert_eq!((status, error["code"].as_str()), (409, Some("machine_refused")), "{error}");
    let path = format!("/api/remote-tasks/{id}/actions/{}", now["pending"][0]["id"].as_str().unwrap());
    let (status, now) = node.call("DELETE", &path, json!({})).await;
    assert_eq!((status, now["pending"].as_array().unwrap().len()), (200, 1), "fica a exclusão recusada");
    fake.brain().refuse.clear();
    let (status, now) = act(&node, id, json!({ "type": "merge" })).await;
    assert_eq!((status, now["task"]["status"].as_str()), (200, Some("completed")), "{now}");

    // Mesclou, e a ligação caiu antes da resposta: o pedido se repete com a mesma referência e não mescla de novo.
    let before = fake.brain().actions.len();
    fake.brain().drop_on = Some("task.act");
    let asks = fake.count("task.act");
    let (answer, live) = tokio::join!(act(&node, id, json!({ "type": "merge" })), async {
        wait_for("a mescla sem resposta", || fake.brain().actions.len() > before).await;
        drop(live);
        fake.connect().await
    });
    assert_eq!(answer.0, 200, "{}", answer.1);
    assert_eq!(fake.brain().actions.len(), before + 1);
    assert_eq!(fake.count("task.act"), asks + 2);

    // A ligação não voltou a tempo: `offline`. O cliente repete com o mesmo id, e vem o resultado da primeira.
    fake.brain().drop_on = Some("task.act");
    let (merge, path) = (json!({ "id": Uuid::new_v4(), "action": { "type": "merge" } }), format!("/api/remote-tasks/{id}/actions"));
    let (status, error) = node.call("POST", &path, merge.clone()).await;
    assert_eq!((status, error["code"].as_str()), (409, Some("offline")), "{error}");
    drop(live);
    let live = fake.connect().await;
    for _ in 0..2 {
        let (status, now) = node.call("POST", &path, merge.clone()).await;
        assert_eq!((status, now["task"]["status"].as_str()), (200, Some("completed")), "{now}");
    }
    assert_eq!(fake.brain().actions.len(), before + 2, "feita uma vez só");

    // O código da máquina chega inteiro a quem pediu.
    fake.brain().refuse.insert("task.act", ("publish_warn", "o PR tem commits de fora"));
    let (status, error) = act(&node, id, json!({ "type": "publish" })).await;
    assert_eq!((status, error["code"].as_str()), (409, Some("publish_warn")), "{error}");
    assert!(error["error"].as_str().unwrap().contains("commits de fora"));
    fake.brain().refuse.clear();

    drop(live);
    until(&node, id, "a queda", |t| t["online"] == false).await;
    for (status, error) in [act(&node, id, json!({ "type": "publish" })).await, node.call("GET", &review, json!({})).await] {
        assert_eq!((status, error["code"].as_str()), (409, Some("offline")), "{error}");
    }
    // Apagar espera a máquina, e a cópia fica até ela confirmar.
    assert_eq!(node.call("DELETE", &format!("/api/remote-tasks/{id}"), json!({})).await.0, 204);
    assert_eq!(get(&node, id).await["pending"][0]["action"]["type"], "delete");
    let _live = fake.connect().await;
    until(&node, id, "a exclusão", |t| t["code"] == "remote_task_not_found").await;
    assert!(fake.brain().tasks[&id].deleted);

    // Recusada na criação: o motivo aparece, e ela não insiste.
    fake.brain().refuse.insert("task.create", ("denied", "projeto não liberado"));
    let id = submit(&node, &fake).await;
    let now = until(&node, id, "a recusa", |t| delivery(t) == "rejected").await;
    assert_eq!(now["error"], "projeto não liberado");
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn so_o_token_mestre_alcanca_as_rotas() {
    let dir = tempfile::tempdir().unwrap();
    let node = central(dir.path(), None).await;
    let (status, created) = node.call("POST", "/api/tokens", json!({ "name": "leitor", "scopes": ["tasks:read", "tasks:write", "tasks:delete", "events:read"] })).await;
    assert!(status < 300, "{created}");
    let token = created["token"].as_str().unwrap();
    let id = Uuid::new_v4();
    for (method, path) in [
        ("GET", "/api/remote-tasks".to_owned()),
        ("POST", "/api/remote-tasks".into()),
        ("GET", format!("/api/remote-tasks/{id}")),
        ("DELETE", format!("/api/remote-tasks/{id}")),
        ("GET", format!("/api/remote-tasks/{id}/events")),
        ("POST", format!("/api/remote-tasks/{id}/actions")),
        ("DELETE", format!("/api/remote-tasks/{id}/actions/{id}")),
        ("POST", format!("/api/remote-tasks/{id}/resolve")),
        ("GET", format!("/api/remote-tasks/{id}/review")),
        ("GET", format!("/api/machines/{id}/catalog")),
    ] {
        let request = node.http.request(method.parse().unwrap(), format!("http://{}{path}", node.addr)).header("host", "127.0.0.1").bearer_auth(token);
        assert_eq!(request.json(&json!({})).send().await.unwrap().status(), 403, "{method} {path}");
    }
    assert_eq!(node.call("GET", &format!("/api/machines/{id}/catalog"), json!({})).await.0, 404);
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_limite_de_espaco_corta_a_conversa_antiga() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config { db_path: db_in(dir.path()), machines_addr: any(), machines_tuning: tuning("a"), remote_cache_mb: 1, ..Config::for_tests() };
    let node = Node::start_config(config).await;
    let fake = Fake::join(&node).await;
    let _live = fake.connect().await;
    fake.brain().page = 1000;
    let id = submit(&node, &fake).await;
    until(&node, id, "o aceite", |t| delivery(t) == "accepted").await;
    // A conversa inteira chega antes do fim da tarefa: a que ainda roda não é cortada, e a que assentou é, sem nenhum evento novo.
    fake.brain().touch(id, |t| t.last_seq = 9000);
    let now = until(&node, id, "a conversa inteira", |t| t["last_seq"] == 9000).await;
    assert_eq!(now["trimmed"], false);
    fake.brain().touch(id, |t| t.status = "completed");
    let now = until(&node, id, "o corte", |t| t["trimmed"] == true).await;
    assert_eq!((now["last_seq"].as_u64(), now["task"]["summary"].as_str()), (Some(9000), Some("fim completed")));
    assert_eq!(seqs(&node, id).await, [9000]);
    node.stop().await;
}

#[test]
fn so_o_nulo_explicito_apaga_e_a_linha_ilegivel_segura_a_copia() {
    let (there, id) = (Uuid::new_v4(), Uuid::new_v4());
    let read = |tasks: Value| super::page(Default::default(), json!({ "tasks": tasks, "cursor": "c", "more": false, "reset": true }));
    let gone = read(json!([{ "task_id": there, "client_ref": id, "task": null, "last_seq": 1, "rev": 4 }])).unwrap();
    assert!(gone.tasks.len() == 1 && gone.tasks[0].task.is_none() && gone.tasks[0].rev == Some(4) && gone.withheld.is_empty() && gone.kept.is_empty());
    for (line, kept) in [
        (json!({ "task_id": there, "client_ref": id, "last_seq": 1 }), vec![there, id]),
        (json!({ "task_id": there, "client_ref": id, "task": { "status": 7 }, "last_seq": 1 }), vec![there, id]),
        (json!({ "task_id": there, "client_ref": id, "task": null }), vec![there, id]),
        (json!({ "task_id": there, "task": null, "last_seq": 1 }), vec![there]),
        (json!({ "task_id": 3, "client_ref": id, "task": null, "last_seq": 1 }), vec![id]),
    ] {
        let page = read(json!([line])).unwrap();
        assert_eq!((page.tasks.len(), page.withheld.len(), page.kept), (0, 0, kept), "{line}");
    }
    for bad in [json!([{ "task": null, "last_seq": 1 }]), json!([7]), json!({})] {
        assert!(read(bad.clone()).is_none(), "{bad}");
    }
    let withheld = |ids: Value| super::page(Default::default(), json!({ "tasks": [], "withheld": ids, "cursor": "c", "more": false, "reset": true }));
    assert!(withheld(json!([there])).is_some() && withheld(json!([there, 7])).is_none() && withheld(json!("x")).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fotografia_que_o_central_nao_entende_nao_apaga_a_copia() {
    let dir = tempfile::tempdir().unwrap();
    let node = central(dir.path(), any()).await;
    let fake = Fake::join(&node).await;
    let live = fake.connect().await;
    let id = submit(&node, &fake).await;
    until(&node, id, "a conversa", |t| t["last_seq"] == 2).await;
    // Com a linha ilegível, e depois com uma que não diz de qual tarefa é no lugar dela.
    for blind in [false, true] {
        {
            let mut brain = fake.brain();
            brain.reset = true;
            brain.garbled = vec![id];
            brain.touch(id, |t| t.status = "completed");
            if blind {
                brain.garbled.clear();
                brain.extra = vec![json!({ "task": null })];
            }
        }
        let before = fake.count("tasks.sync");
        live.push("tasks", Value::Null);
        wait_for("a fotografia", || fake.count("tasks.sync") > before + 1).await;
        let now = get(&node, id).await;
        assert_eq!((now["task"]["status"].as_str(), seqs(&node, id).await.len()), (Some("running"), 2), "{now}");
    }
    fake.brain().extra.clear();
    live.push("tasks", Value::Null);
    until(&node, id, "o estado, com o cursor de antes", |t| t["task"]["status"] == "completed").await;
    node.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conversa_com_um_evento_sem_lugar_espera_e_as_outras_seguem() {
    let dir = tempfile::tempdir().unwrap();
    let node = central(dir.path(), any()).await;
    let fake = Fake::join(&node).await;
    let live = fake.connect().await;
    let (broken, fine) = (submit(&node, &fake).await, submit(&node, &fake).await);
    for id in [broken, fine] {
        until(&node, id, "a conversa", |t| t["last_seq"] == 2).await;
    }
    fake.brain().lost_seq = Some(4);
    fake.brain().touch(broken, |t| t.last_seq = 5);
    live.push("tasks", Value::Null);
    let before = fake.count("task.events");
    wait_for("a consulta", || fake.count("task.events") > before).await;
    fake.brain().touch(fine, |t| t.last_seq = 3);
    live.push("tasks", Value::Null);
    until(&node, fine, "a outra conversa", |t| t["last_seq"] == 3).await;
    assert_eq!(seqs(&node, broken).await, [1, 2], "nada entra, nem o 3");
    fake.brain().lost_seq = None;
    until(&node, broken, "a conversa inteira", |t| t["last_seq"] == 5).await;
    assert_eq!(seqs(&node, broken).await, [1, 2, 3, 4, 5]);
    node.stop().await;
}
