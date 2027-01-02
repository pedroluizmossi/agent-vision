//! A ligação de ponta a ponta: daemons inteiros (`serve`) no mesmo processo, em loopback, cada um com o banco e o chaveiro falso dele.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use av_core::machines::{Central, Host, Identity, SecretPlace};
use av_core::store::Store;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use uuid::Uuid;

use super::invite::Invite;
use super::protocol::{EnrollRequest, SUBPROTOCOL};
use super::{Tuning, tls};
use crate::vault::fake::{FakeSecrets, keyring_of, set_keyring};
use crate::vault::{Secret, SecretStore, VaultError};
use crate::{Config, TEST_TOKEN};

pub(super) fn tuning(host: &str) -> Tuning {
    Tuning {
        ping: Duration::from_millis(100),
        lost: Duration::from_secs(3),
        retry_min: Duration::from_millis(50),
        retry_max: Duration::from_millis(200),
        retry_secret: Duration::from_millis(200),
        poll: Duration::from_millis(300),
        host: Some(Host::Known(host.into())),
        desk: Default::default(),
    }
}

/// Um endereço de loopback que ninguém mais usa: a porta das máquinas que o sistema escolheu continua livre entre duas subidas do central.
/// Em `127.0.0.1`, outro teste ou uma conexão de saída pode ficar com ela.
fn own_loopback() -> SocketAddr {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let (pid, n) = (std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    SocketAddr::from(([127, 16 + (pid % 200) as u8, (pid / 200 % 250) as u8, n as u8], 0))
}

pub(super) fn db_in(dir: &Path) -> PathBuf {
    dir.join("agent-vision.db")
}

/// Os segredos sem chaveiro, ao lado de [`db_in`].
const TOKEN_FILE: &str = "machine-token-agent-vision.db";
const KEY_FILE: &str = "machine-key-agent-vision.db";

/// Um daemon de pé.
pub(super) struct Node {
    pub(super) addr: SocketAddr,
    pub(super) http: reqwest::Client,
    stop: tokio::sync::oneshot::Sender<()>,
    served: tokio::task::JoinHandle<anyhow::Result<()>>,
}

impl Node {
    pub(super) async fn start(dir: &Path, host: &str, machines: Option<SocketAddr>) -> Self {
        Self::start_with(dir, tuning(host), machines).await
    }

    pub(super) async fn start_with(dir: &Path, machines_tuning: Tuning, machines_addr: Option<SocketAddr>) -> Self {
        Self::start_config(Config { db_path: db_in(dir), machines_addr, machines_tuning, ..Config::for_tests() }).await
    }

    pub(super) async fn start_config(config: Config) -> Self {
        // Aberta aqui e entregue aberta: entre achar uma porta livre e abri-la de novo, outro processo ficaria com ela.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let config = Config { addr, ..config };
        let (stop, stopped) = tokio::sync::oneshot::channel();
        // Um runtime por daemon, que acaba com ele: os laços de fundo do `serve` seguram o banco até o fim do processo.
        let served = tokio::task::spawn_blocking(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
            let served = runtime.block_on(async move {
                crate::serve_on(TcpListener::from_std(listener)?, config, async move {
                    let _ = stopped.await;
                })
                .await
            });
            runtime.shutdown_timeout(Duration::from_secs(5));
            served
        });
        let node = Self { addr, http: reqwest::Client::builder().no_proxy().build().unwrap(), stop, served };
        for _ in 0..500 {
            if node.http.get(format!("http://{addr}/api/health")).send().await.is_ok() {
                return node;
            }
            assert!(!node.served.is_finished(), "o daemon não subiu: {:?}", node.served.await);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("o daemon não respondeu");
    }

    pub(super) async fn stop(self) {
        let _ = self.stop.send(());
        tokio::time::timeout(Duration::from_secs(20), self.served).await.expect("parou").unwrap().unwrap();
    }

    pub(super) async fn call(&self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let method = reqwest::Method::from_bytes(method.as_bytes()).unwrap();
        let response = self.http.request(method, format!("http://{}{path}", self.addr)).header("host", "127.0.0.1").bearer_auth(TEST_TOKEN).json(&body).send().await.unwrap();
        (response.status().as_u16(), response.json().await.unwrap_or_default())
    }

    pub(super) async fn overview(&self) -> Value {
        self.call("GET", "/api/machines", json!({})).await.1
    }

    /// Espera o retrato passar em `ok`.
    pub(super) async fn until(&self, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..750 {
            let now = self.overview().await;
            if ok(&now) {
                return now;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("esperava {what}: {:#}", self.overview().await);
    }

    pub(super) async fn machines_addr(&self) -> SocketAddr {
        self.until("a porta das máquinas", |o| o["listener"]["addr"].is_string()).await["listener"]["addr"].as_str().unwrap().parse().unwrap()
    }

    pub(super) async fn invite(&self) -> String {
        self.machines_addr().await;
        let (status, body) = self.call("POST", "/api/machines/invites", json!({})).await;
        assert_eq!(status, 201, "{body}");
        body["invite"].as_str().unwrap().to_owned()
    }

    async fn join(&self, invite: &str) -> (u16, Value) {
        self.call("POST", "/api/machines/central", json!({ "invite": invite })).await
    }
}

pub(super) fn any() -> Option<SocketAddr> {
    Some(own_loopback())
}

fn connected(overview: &Value) -> bool {
    overview["machines"][0]["connected"] == true
}

fn state(overview: &Value) -> &str {
    overview["central"]["state"].as_str().unwrap_or_default()
}

/// Uma tarefa com este id no banco de `dir`, antes de o daemon subir.
fn plant(dir: &Path, id: Uuid, status: &str, prompt: &str) {
    let task = serde_json::from_value(json!({
        "id": id, "agent": "codex", "prompt": prompt, "cwd": "/p", "status": status,
        "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": "2026-11-24T10:01:00Z",
        "exit_code": null, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
    }))
    .unwrap();
    Store::open(&db_in(dir)).unwrap().save_task(&task).unwrap();
}

/// Um central e uma máquina já ligados.
async fn pair(central_dir: &Path, machine_dir: &Path) -> (Node, Node) {
    let central = Node::start(central_dir, "a", any()).await;
    let machine = Node::start(machine_dir, "b", None).await;
    let (status, body) = machine.join(&central.invite().await).await;
    assert_eq!((status, body["state"].as_str()), (200, Some("connected")), "{body}");
    (central, machine)
}

// -------------------------------------------------------- uma máquina escrita à mão

pub(super) type Ws = WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>;

/// Entra com a identidade dada e devolve o token.
pub(super) async fn enroll(invite: &str, identity: Identity) -> Result<String, String> {
    let invite = Invite::parse(invite).unwrap();
    super::joined::enroll(&invite, identity).await.map(|reply| reply.token.0)
}

pub(super) fn identity() -> Identity {
    Identity { machine_id: Uuid::new_v4(), generation: Uuid::new_v4() }
}

pub(super) async fn open(invite: &str, token: &str) -> Result<Ws, WsError> {
    let invite = Invite::parse(invite).unwrap();
    let tls = tls::connect(&invite.addr, &invite.fingerprint).await.unwrap();
    let mut request = format!("wss://{}/machines/v1/link", invite.addr).into_client_request().unwrap();
    request.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    request.headers_mut().insert("sec-websocket-protocol", SUBPROTOCOL.parse().unwrap());
    tokio_tungstenite::client_async(request, tls).await.map(|(ws, _)| ws)
}

pub(super) fn hello(identity: Identity, protocol: u64) -> Message {
    let hello = json!({
        "type": "hello", "protocol": protocol, "version": "9", "machine_id": identity.machine_id, "generation": identity.generation,
        "name": "feita\u{1b}[31m à mão", "os": "linux", "campo_novo": [1, 2],
    });
    Message::Text(hello.to_string().into())
}

/// A próxima mensagem de texto; `None` se a conexão acabou.
pub(super) async fn next(ws: &mut Ws) -> Option<Value> {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => return serde_json::from_str(&text).ok(),
                Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
                Some(Ok(_)) => {}
            }
        }
    })
    .await
    .expect("uma mensagem ou o fim")
}

/// A próxima mensagem que não é um pedido: o central consulta as tarefas assim que a máquina liga.
async fn next_but_asks(ws: &mut Ws) -> Option<Value> {
    loop {
        let message = next(ws).await?;
        if message["type"] != "request" {
            return Some(message);
        }
    }
}

// ------------------------------------------------------------------------ os testes

#[tokio::test(flavor = "multi_thread")]
async fn pareia_responde_status_e_ids_iguais_nao_se_misturam() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let id = Uuid::new_v4();
    plant(a.path(), id, "completed", "do central");
    plant(b.path(), id, "failed", "da máquina");
    let (central, machine) = pair(a.path(), b.path()).await;

    let list = central.overview().await;
    let entry = &list["machines"][0];
    assert!(connected(&list), "{list}");
    assert_eq!(entry["id"], machine.overview().await["identity"]["machine_id"]);
    assert_ne!(entry["id"], list["identity"]["machine_id"]);

    let path = format!("/api/machines/{}/status", entry["id"].as_str().unwrap());
    let (status, answer) = central.call("GET", &path, json!({})).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!((&answer["machine_id"], &answer["generation"]), (&entry["id"], &entry["generation"]));
    assert_eq!((&answer["status"]["tasks"]["failed"], &answer["status"]["tasks"]["completed"]), (&json!(1), &json!(0)), "as da máquina");
    assert_eq!(answer["status"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(answer["status"]["agents"].as_array().unwrap().len(), av_core::AgentKind::ALL.len());
    let raw = answer.to_string();
    assert!(!raw.contains("da máquina") && !raw.contains(b.path().to_str().unwrap()) && !raw.contains("/p"), "{raw}");

    for (node, prompt, state) in [(&central, "do central", "completed"), (&machine, "da máquina", "failed")] {
        let (_, tasks) = node.call("GET", "/api/tasks", json!({})).await;
        assert_eq!(tasks.as_array().unwrap().len(), 1, "{tasks}");
        assert_eq!((tasks[0]["prompt"].as_str(), tasks[0]["status"].as_str()), (Some(prompt), Some(state)));
    }

    // O segredo está no chaveiro de cada um, e em mais lugar nenhum.
    let token = keyring_of(&db_in(b.path())).get("machines.token").unwrap().unwrap();
    for dir in [a.path(), b.path()] {
        for file in std::fs::read_dir(dir).unwrap().flatten().filter(|f| f.path().is_file()) {
            // No Windows, a trava do banco não deixa ninguém ler o arquivo dela, que é vazio.
            if file.path().extension().is_some_and(|e| e == "lock") {
                continue;
            }
            let bytes = std::fs::read(file.path()).unwrap();
            assert!(!bytes.windows(64).any(|w| w == token.expose().as_bytes()), "{:?}", file.path());
        }
    }

    let (status, body) = machine.join("avm1.x").await;
    assert_eq!((status, body["code"].as_str()), (400, Some("bad_invite")));
    let (status, body) = machine.join(&central.invite().await).await;
    assert_eq!((status, body["code"].as_str()), (409, Some("already_joined")));
    let (status, body) = central.join(&central.invite().await).await;
    assert_eq!((status, body["code"].as_str()), (409, Some("own_invite")));

    assert_eq!(machine.call("DELETE", "/api/machines/central", json!({})).await.0, 204);
    assert!(machine.overview().await["central"].is_null());
    assert!(keyring_of(&db_in(b.path())).get("machines.token").unwrap().is_none());
    central.until("a máquina fora de contato", |o| !connected(o)).await;
    let (status, body) = central.call("GET", &path, json!({})).await;
    assert_eq!((status, body["code"].as_str()), (409, Some("machine_offline")));
    assert!(body["error"].as_str().unwrap().contains("sem contato desde"), "{body}");
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn convite_usado_vencido_e_errado_dao_a_mesma_recusa_e_as_tentativas_tem_limite() {
    let dir = tempfile::tempdir().unwrap();
    let expired = av_core::secret::random_token();
    {
        let manager = av_core::Manager::open(&db_in(dir.path())).unwrap();
        manager.add_machine_invite(&super::hash(&expired), chrono::Utc::now() - chrono::Duration::seconds(1)).unwrap();
    }
    let central = Node::start(dir.path(), "a", any()).await;
    let used = central.invite().await;
    let parsed = Invite::parse(&used).unwrap();
    let with = |code: String| Invite { addr: parsed.addr.clone(), fingerprint: parsed.fingerprint.clone(), code: Secret::new(code) }.encode();
    enroll(&used, identity()).await.unwrap();

    let mut refusals = Vec::new();
    for invite in [used.clone(), with(expired), with(av_core::secret::random_token())] {
        refusals.push(enroll(&invite, identity()).await.unwrap_err());
    }
    assert!(refusals[0].contains("não vale"), "{refusals:?}");
    assert!(refusals.iter().all(|r| r == &refusals[0]), "{refusals:?}");
    assert_eq!(central.overview().await["machines"].as_array().unwrap().len(), 1);

    for _ in 0..7 {
        enroll(&used, identity()).await.unwrap_err();
    }
    assert!(enroll(&used, identity()).await.unwrap_err().contains("tentativas demais"));
    // O limite é dos códigos errados: um vizinho que erra não barra quem tem o convite.
    enroll(&central.invite().await, identity()).await.expect("o convite bom entra");
    assert_eq!(enroll(&used, identity()).await.unwrap_err(), refusals[0], "e a conta recomeça");
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn um_endereco_com_conexoes_ociosas_nao_impede_outro_de_entrar() {
    let dir = tempfile::tempdir().unwrap();
    let central = Node::start(dir.path(), "a", any()).await;
    let (invite, addr) = (central.invite().await, central.machines_addr().await);
    let begun = std::time::Instant::now();
    let mut idle = Vec::new();
    for _ in 0..80 {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        // Este teste entra por outro endereço de origem, o que o sistema escolher.
        socket.bind("127.0.0.2:0".parse().unwrap()).unwrap();
        idle.push(socket.connect(addr).await.unwrap());
    }
    enroll(&invite, identity()).await.expect("há lugar para outro endereço");

    // As que ficaram também não duram: o prazo do TLS é bem menor que o do pedido.
    for mut stream in idle {
        let closed = tokio::time::timeout(Duration::from_secs(15).saturating_sub(begun.elapsed()), stream.read(&mut [0; 1])).await;
        assert!(matches!(closed, Ok(Ok(0) | Err(_))), "{closed:?}");
    }
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sair_com_o_chaveiro_trancado_deixa_a_ligacao_como_estava() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let ring = keyring_of(&db_in(b.path()));
    let (central, machine) = pair(a.path(), b.path()).await;
    let id = central.overview().await["machines"][0]["id"].as_str().unwrap().to_owned();
    ring.trouble(Some(|| VaultError::Locked));
    let (status, body) = machine.call("DELETE", "/api/machines/central", json!({})).await;
    assert_eq!((status, body["code"].as_str()), (409, Some("secret_unavailable")), "{body}");
    let message = body["error"].as_str().unwrap();
    assert!(message.contains("não saiu do central") && message.contains("bloqueado"), "{message}");

    // Ligada de verdade, e não só no que ela diz: o central ainda fala com ela.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(state(&machine.overview().await), "connected");
    let (status, body) = central.call("GET", &format!("/api/machines/{id}/status"), json!({})).await;
    assert_eq!(status, 200, "{body}");

    ring.trouble(None);
    assert_eq!(machine.call("DELETE", "/api/machines/central", json!({})).await.0, 204);
    assert!(machine.overview().await["central"].is_null());
    machine.stop().await;
    central.stop().await;
}

/// Quem atende no lugar do central: conta as conexões e os bytes que conseguiu ler depois do aperto de mão.
struct Impostor {
    seen: Arc<AtomicUsize>,
    read: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}

impl Impostor {
    fn start(listener: TcpListener, acceptor: tokio_rustls::TlsAcceptor) -> Self {
        let (seen, read) = (Arc::<AtomicUsize>::default(), Arc::<AtomicUsize>::default());
        let (count, bytes) = (seen.clone(), read.clone());
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                if let Ok(mut tls) = acceptor.accept(stream).await {
                    let mut buffer = [0; 1024];
                    bytes.fetch_add(tls.read(&mut buffer).await.unwrap_or(0), Ordering::SeqCst);
                }
                count.fetch_add(1, Ordering::SeqCst);
            }
        });
        Self { seen, read, task }
    }
}

/// O certificado verdadeiro, que é público, com a chave de outro.
fn stolen_cert(cert: Vec<u8>) -> tokio_rustls::TlsAcceptor {
    use rustls::crypto::aws_lc_rs;
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(tls::generate().unwrap().key);
    let key = aws_lc_rs::sign::any_supported_type(&key.into()).unwrap();
    let pair = rustls::sign::CertifiedKey::new(vec![cert.into()], key);
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(pair)));
    Arc::new(config).into()
}

#[tokio::test(flavor = "multi_thread")]
async fn impressao_trocada_e_recusada_antes_de_mandar_segredo() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let real = tls::generate().unwrap();
    let other = tls::generate().unwrap();
    for acceptor in [tls::acceptor(other.cert, other.key).unwrap(), stolen_cert(real.cert.clone())] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let impostor = Impostor::start(listener, acceptor);
        let invite = Invite { addr, fingerprint: tls::fingerprint(&real.cert), code: Secret::new(av_core::secret::random_token()) };
        enroll(&invite.encode(), identity()).await.unwrap_err();
        for _ in 0..500 {
            if impostor.seen.load(Ordering::SeqCst) > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!((impostor.seen.load(Ordering::SeqCst), impostor.read.load(Ordering::SeqCst)), (1, 0), "nenhum byte do pedido");
        impostor.task.abort();
    }

    // A máquina já ligada, com outro no endereço do central: insiste, diz o motivo e não entrega o token.
    let (central, machine) = pair(a.path(), b.path()).await;
    let addr = central.machines_addr().await;
    central.stop().await;
    let listener = loop {
        match TcpListener::bind(addr).await {
            Ok(listener) => break listener,
            Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    };
    let other = tls::generate().unwrap();
    let impostor = Impostor::start(listener, tls::acceptor(other.cert, other.key).unwrap());
    let now = machine.until("a recusa do certificado", |o| o["central"]["reason"].as_str().is_some_and(|r| r.contains("não tem o certificado"))).await;
    assert!(state(&now) == "waiting" || state(&now) == "connecting", "{now}");
    while impostor.seen.load(Ordering::SeqCst) < 2 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(impostor.read.load(Ordering::SeqCst), 0);
    machine.stop().await;
    impostor.task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn remover_derruba_a_ligacao_e_a_maquina_para_de_insistir() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (central, machine) = pair(a.path(), b.path()).await;
    let id = central.overview().await["machines"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(central.call("DELETE", &format!("/api/machines/{id}"), json!({})).await.0, 204);
    assert_eq!(central.call("DELETE", &format!("/api/machines/{id}"), json!({})).await.0, 404);
    assert_eq!(central.call("GET", &format!("/api/machines/{id}/status"), json!({})).await.0, 404);
    let now = machine.until("parada", |o| state(o) == "stopped").await;
    assert!(now["central"]["reason"].as_str().unwrap().contains("convite novo"), "{now}");
    assert!(keyring_of(&db_in(b.path())).get("machines.token").unwrap().is_none(), "o token recusado saiu");

    machine.stop().await;
    let machine = Node::start(b.path(), "b", None).await;
    assert_eq!(state(&machine.until("o estado", |o| state(o) != "connecting").await), "stopped", "nem depois de reiniciar");
    let (status, body) = machine.join(&central.invite().await).await;
    assert_eq!((status, body["state"].as_str()), (200, Some("connected")), "{body}");
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_token_so_abre_a_propria_porta() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (central, machine) = pair(a.path(), b.path()).await;
    let token = keyring_of(&db_in(b.path())).get("machines.token").unwrap().unwrap();
    for node in [&central, &machine] {
        for path in ["/api/system", "/api/machines", "/api/tasks"] {
            let response = node.http.get(format!("http://{}{path}", node.addr)).header("host", "127.0.0.1").bearer_auth(token.expose()).send().await.unwrap();
            assert_eq!(response.status(), 401, "{path}");
        }
    }
    let invite = central.invite().await;
    for wrong in [TEST_TOKEN, "", "x"] {
        assert!(matches!(open(&invite, wrong).await, Err(WsError::Http(r)) if r.status() == 401), "{wrong}");
    }
    // Nem as rotas de um lado existem no outro.
    assert_eq!(central.call("GET", "/machines/v1/link", json!({})).await.0, 404);
    assert_eq!(central.call("POST", "/machines/v1/enroll", json!({})).await.0, 404);
    let parsed = Invite::parse(&invite).unwrap();
    for (method, path, origin, expected) in [
        ("GET", "/api/health", false, 404),
        ("GET", "/api/system", false, 404),
        ("GET", "/machines/v1/link", true, 403),
        ("POST", "/machines/v1/enroll", false, 400),
    ] {
        let tls = tls::connect(&parsed.addr, &parsed.fingerprint).await.unwrap();
        let (mut sender, connection) = hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(tls)).await.unwrap();
        tokio::spawn(connection);
        let mut request = axum::http::Request::builder().method(method).uri(path).header("host", "x").header("authorization", format!("Bearer {TEST_TOKEN}"));
        if origin {
            request = request.header("origin", "https://exemplo.com");
        }
        let response = sender.send_request(request.body(axum::body::Body::from("{\"code\":\"x\"}")).unwrap()).await.unwrap();
        assert_eq!(response.status(), expected, "{method} {path}");
    }
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queda_do_central_e_a_da_maquina_voltam_sozinhas() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (central, machine) = pair(a.path(), b.path()).await;
    let before = central.overview().await;
    let addr = central.machines_addr().await;
    central.stop().await;
    let now = machine.until("a queda", |o| state(o) == "waiting").await;
    assert!(now["central"]["reason"].is_string() && now["central"]["since"].is_string(), "{now}");

    let central = Node::start(a.path(), "a", Some(addr)).await;
    machine.until("a volta", |o| state(o) == "connected").await;
    let after = central.until("a máquina de volta", connected).await;
    assert_eq!(after["identity"], before["identity"], "reiniciar não muda a identidade");
    assert_eq!(after["listener"]["fingerprint"], before["listener"]["fingerprint"], "nem o certificado");

    machine.stop().await;
    central.until("a máquina fora", |o| !connected(o)).await;
    let machine = Node::start(b.path(), "b", None).await;
    let back = central.until("a máquina de novo", connected).await;
    assert_eq!((&back["machines"][0]["id"], &back["machines"][0]["generation"]), (&before["machines"][0]["id"], &before["machines"][0]["generation"]));
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn protocolo_desconhecido_identidade_trocada_e_ligacao_substituida() {
    let dir = tempfile::tempdir().unwrap();
    let central = Node::start(dir.path(), "a", any()).await;
    let (invite, me) = (central.invite().await, identity());
    let token = enroll(&invite, me).await.unwrap();

    let mut ws = open(&invite, &token).await.unwrap();
    ws.send(hello(me, 99)).await.unwrap();
    let refused = next(&mut ws).await.unwrap();
    assert_eq!((refused["type"].as_str(), refused["code"].as_str()), (Some("refused"), Some("unknown_protocol")));
    assert!(refused["message"].as_str().unwrap().contains("99"), "{refused}");
    assert!(next(&mut ws).await.is_none());

    let mut ws = open(&invite, &token).await.unwrap();
    ws.send(hello(identity(), 1)).await.unwrap();
    assert_eq!(next(&mut ws).await.unwrap()["code"], "wrong_identity");

    let mut first = open(&invite, &token).await.unwrap();
    first.send(hello(me, 1)).await.unwrap();
    let welcome = next(&mut first).await.unwrap();
    assert_eq!((welcome["type"].as_str(), welcome["protocol"].as_u64()), (Some("welcome"), Some(1)));
    first.send(Message::Text(r#"{"type":"novidade"}"#.into())).await.unwrap();
    let list = central.overview().await;
    assert!(connected(&list));
    assert_eq!(list["machines"][0]["name"], "feita[31m à mão", "sem o caractere de controle");

    // A primeira continua lendo: calada, num computador ocupado, ela cairia pelo prazo antes de ser substituída.
    let (told, mut second) = tokio::join!(next_but_asks(&mut first), async {
        let mut second = open(&invite, &token).await.unwrap();
        second.send(hello(me, 1)).await.unwrap();
        assert_eq!(next(&mut second).await.unwrap()["type"], "welcome");
        second
    });
    assert_eq!(told.unwrap()["code"], "replaced");
    assert!(connected(&central.overview().await), "a nova continua");

    // Uma resposta que não é a esperada vira recusa, e não pânico nem dado cru.
    let path = format!("/api/machines/{}/status", me.machine_id);
    let (answer, _) = tokio::join!(central.call("GET", &path, json!({})), async {
        let request = loop {
            let request = next(&mut second).await.unwrap();
            assert_eq!(request["type"], "request");
            if request["method"] == "status" {
                break request;
            }
        };
        let reply = json!({ "type": "response", "id": request["id"], "result": { "x": 1 } });
        second.send(Message::Text(reply.to_string().into())).await.unwrap();
    });
    assert_eq!((answer.0, answer.1["code"].as_str()), (409, Some("machine_refused")));

    // Grande demais: a ligação acaba.
    let _ = second.send(Message::Text("x".repeat(super::protocol::MAX_MESSAGE + 1).into())).await;
    assert!(next_but_asks(&mut second).await.is_none());
    central.until("a ligação encerrada", |o| !connected(o)).await;

    // Calada: o central desiste sem esperar o TCP.
    let mut quiet = open(&invite, &token).await.unwrap();
    quiet.send(hello(me, 1)).await.unwrap();
    central.until("a ligação calada", connected).await;
    central.until("a desistência", |o| !connected(o)).await;
    central.stop().await;
}

/// Um central escrito à mão, que manda uma mensagem por ligação e fecha.
async fn scripted(listener: TcpListener, acceptor: tokio_rustls::TlsAcceptor, script: Vec<Value>) {
    for message in script {
        let (stream, _) = listener.accept().await.unwrap();
        let tls = acceptor.accept(stream).await.unwrap();
        #[allow(clippy::result_large_err, reason = "a assinatura é da biblioteca")]
        let echo = |_: &tokio_tungstenite::tungstenite::handshake::server::Request,
                    mut response: tokio_tungstenite::tungstenite::handshake::server::Response| {
            response.headers_mut().insert("sec-websocket-protocol", SUBPROTOCOL.parse().unwrap());
            Ok(response)
        };
        let mut ws = tokio_tungstenite::accept_hdr_async(tls, echo).await.unwrap();
        ws.next().await.unwrap().unwrap();
        ws.send(Message::Text(message.to_string().into())).await.unwrap();
        while let Some(Ok(_)) = ws.next().await {}
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_maquina_insiste_com_protocolo_diferente_e_para_com_outro_central() {
    let dir = tempfile::tempdir().unwrap();
    let pair = tls::generate().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let central = Central {
        addr: listener.local_addr().unwrap().to_string(),
        fingerprint: tls::fingerprint(&pair.cert),
        id: Uuid::new_v4(),
        name: "à mão".into(),
        joined_at: chrono::Utc::now(),
        token: SecretPlace::Keyring,
        stopped: None,
    };
    av_core::Manager::open(&db_in(dir.path())).unwrap().set_machine_central(Some(&central)).unwrap();
    keyring_of(&db_in(dir.path())).put("machines.token", "t");
    let script = vec![
        json!({ "type": "refused", "code": "unknown_protocol", "message": "fale o 7" }),
        json!({ "type": "welcome", "protocol": 7, "central_id": central.id, "generation": Uuid::new_v4() }),
        json!({ "type": "welcome", "protocol": 1, "central_id": Uuid::new_v4(), "generation": Uuid::new_v4() }),
    ];
    let server = tokio::spawn(scripted(listener, tls::acceptor(pair.cert, pair.key).unwrap(), script));
    let machine = Node::start(dir.path(), "b", None).await;
    let now = machine.until("parada pelo outro central", |o| state(o) == "stopped").await;
    assert!(now["central"]["reason"].as_str().unwrap().contains("não é mais o central"), "{now}");
    server.await.unwrap();
    machine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sem_a_variavel_nada_escuta_nem_nasce() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node::start(dir.path(), "a", None).await;
    let overview = node.overview().await;
    assert!(overview["listener"]["configured"].is_null() && overview["listener"]["addr"].is_null() && overview["identity"].is_null(), "{overview}");
    let (status, body) = node.call("POST", "/api/machines/invites", json!({ "addr": "10.0.0.1" })).await;
    assert_eq!((status, body["code"].as_str()), (409, Some("machines_off")));
    assert!(body["error"].as_str().unwrap().contains("AV_MACHINES_ADDR"));
    node.stop().await;
    let machine_files: Vec<_> =
        std::fs::read_dir(dir.path()).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).filter(|n| n.contains("machine")).collect();
    assert!(machine_files.is_empty(), "{machine_files:?}");
    let manager = av_core::Manager::open(&db_in(dir.path())).unwrap();
    assert!(manager.machines_certificate().unwrap().is_none());
    assert!(keyring_of(&db_in(dir.path())).get("machines.key").unwrap().is_none());

    for (text, ok) in [(None, true), (Some(" "), true), (Some("0.0.0.0:7318"), true), (Some("7318"), false), (Some("casa:7318"), false)] {
        assert_eq!(crate::machines_addr_from(text).is_ok(), ok, "{text:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ouvindo_em_todas_as_redes_o_convite_pede_o_endereco() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node::start(dir.path(), "a", Some("0.0.0.0:0".parse().unwrap())).await;
    let port = node.machines_addr().await.port();
    for body in [json!({}), json!({ "addr": "0.0.0.0" })] {
        let (status, body) = node.call("POST", "/api/machines/invites", body).await;
        assert_eq!((status, body["code"].as_str()), (400, Some("addr_needed")), "{body}");
        assert!(body["error"].as_str().unwrap().contains("--host"));
    }
    let (status, body) = node.call("POST", "/api/machines/invites", json!({ "addr": "127.0.0.1" })).await;
    assert_eq!((status, body["addr"].as_str()), (201, Some(format!("127.0.0.1:{port}").as_str())));
    node.stop().await;
}

/// Troca o banco parado de `dir` pela cópia, sem o WAL do que sai.
fn restore(backup: &Path, dir: &Path) {
    for side in ["agent-vision.db-wal", "agent-vision.db-shm"] {
        let _ = std::fs::remove_file(dir.join(side));
    }
    std::fs::copy(backup, db_in(dir)).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn banco_restaurado_troca_a_geracao_e_segue_ligado() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (central, machine) = pair(a.path(), b.path()).await;
    let before = central.overview().await["machines"][0].clone();
    machine.stop().await;
    let backup = b.path().join("backup");
    Store::open(&db_in(b.path())).unwrap().compact().unwrap();
    std::fs::copy(db_in(b.path()), &backup).unwrap();
    Node::start(b.path(), "b", None).await.stop().await;
    restore(&backup, b.path());

    let machine = Node::start(b.path(), "b", None).await;
    let after = central.until("a máquina com outra geração", |o| connected(o) && o["machines"][0]["generation"] != before["generation"]).await;
    assert_eq!(after["machines"][0]["id"], before["id"]);
    assert_eq!(after["machines"].as_array().unwrap().len(), 1);
    machine.stop().await;
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pasta_copiada_para_outro_computador_fica_suspensa_ate_um_convite_novo() {
    let (a, b, c) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // Sem chaveiro o token vai junto na cópia: é o caso em que dois responderiam pelo mesmo nome.
    for dir in [&b, &c] {
        set_keyring(&db_in(dir.path()), FakeSecrets::without_keyring());
    }
    let (central, machine) = pair(a.path(), b.path()).await;
    let now = machine.overview().await;
    assert!(now["central"]["warning"].as_str().unwrap().contains("arquivo"), "{now}");
    let original = now["identity"].clone();
    machine.stop().await;
    Store::open(&db_in(b.path())).unwrap().compact().unwrap();
    for name in ["agent-vision.db", "machine-mark-agent-vision.db", TOKEN_FILE] {
        std::fs::copy(b.path().join(name), c.path().join(name)).unwrap();
    }

    let machine = Node::start(b.path(), "b", None).await;
    let copy = Node::start(c.path(), "c", None).await;
    let copied = copy.until("a cópia suspensa", |o| state(o) == "stopped").await;
    assert!(copied["central"]["reason"].as_str().unwrap().contains("veio de outro lugar"), "{copied}");
    assert_ne!(copied["identity"]["machine_id"], original["machine_id"]);
    assert_ne!(copied["identity"]["generation"], original["generation"]);
    for _ in 0..500 {
        if !c.path().join(TOKEN_FILE).exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!c.path().join(TOKEN_FILE).exists(), "o token que veio junto saiu");
    let list = central.until("a original", connected).await;
    assert_eq!((list["machines"].as_array().unwrap().len(), &list["machines"][0]["id"]), (1, &original["machine_id"]));

    let (status, body) = copy.join(&central.invite().await).await;
    assert_eq!((status, body["state"].as_str()), (200, Some("connected")), "{body}");
    let list = central.overview().await;
    assert!(list["machines"].as_array().unwrap().len() == 2 && list["machines"].as_array().unwrap().iter().all(|m| m["connected"] == true), "{list}");
    for node in [machine, copy, central] {
        node.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn chaveiro_trancado_e_erro_e_nao_gasta_o_convite() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    set_keyring(&db_in(b.path()), FakeSecrets::locked());
    let central = Node::start(a.path(), "a", any()).await;
    let machine = Node::start(b.path(), "b", None).await;
    let invite = central.invite().await;
    let (status, body) = machine.join(&invite).await;
    assert_eq!((status, body["code"].as_str()), (409, Some("secret_unavailable")), "{body}");
    assert!(!b.path().join(TOKEN_FILE).exists());
    enroll(&invite, identity()).await.expect("o convite ainda vale");
    machine.stop().await;
    central.stop().await;

    // No central, a porta não abre.
    set_keyring(&db_in(a.path()), FakeSecrets::locked());
    let central = Node::start(a.path(), "a", any()).await;
    let now = central.until("a falha da porta", |o| o["listener"]["error"].is_string()).await;
    assert!(now["listener"]["error"].as_str().unwrap().contains("bloqueado"), "{now}");
    central.stop().await;
}

/// O mesmo banco, ora aberto pela sessão normal do Windows, ora por SSH, que não alcança o chaveiro.
#[tokio::test(flavor = "multi_thread")]
async fn a_sessao_sem_chaveiro_usa_o_arquivo_e_nao_grava_por_cima_do_que_esta_no_chaveiro() {
    let no_session = Some((|| VaultError::NoSession) as fn() -> VaultError);
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ring_a, ring_b) = (keyring_of(&db_in(a.path())), keyring_of(&db_in(b.path())));

    // Gravado no chaveiro e aberto por SSH: diz onde está, nos dois lados, e não mexe em nada.
    let (central, machine) = pair(a.path(), b.path()).await;
    let addr = central.machines_addr().await;
    let fingerprint = central.overview().await["listener"]["fingerprint"].clone();
    for node in [central, machine] {
        node.stop().await;
    }
    ring_a.trouble(no_session);
    ring_b.trouble(no_session);
    let central = Node::start(a.path(), "a", Some(addr)).await;
    let machine = Node::start(b.path(), "b", None).await;
    let now = machine.until("o aviso do token", |o| o["central"]["reason"].is_string()).await;
    assert!(now["central"]["reason"].as_str().unwrap().contains("esta sessão não alcança"), "{now}");
    assert_eq!(state(&now), "waiting", "continua pareada");
    let now = central.until("o aviso da chave", |o| o["listener"]["error"].is_string()).await;
    assert!(now["listener"]["error"].as_str().unwrap().contains("esta sessão não alcança"), "{now}");
    assert!(!a.path().join(KEY_FILE).exists() && !b.path().join(TOKEN_FILE).exists());

    // O chaveiro volta a atender: tudo segue, com o mesmo certificado e o mesmo token.
    ring_a.trouble(None);
    ring_b.trouble(None);
    let now = central.until("a máquina de volta", connected).await;
    assert_eq!(now["listener"]["fingerprint"], fingerprint);

    // Gravado por SSH, no arquivo, e aberto depois com o chaveiro.
    assert_eq!(machine.call("DELETE", "/api/machines/central", json!({})).await.0, 204);
    ring_b.trouble(no_session);
    let (status, body) = machine.join(&central.invite().await).await;
    assert_eq!((status, body["state"].as_str()), (200, Some("connected")), "{body}");
    assert!(b.path().join(TOKEN_FILE).exists());
    machine.stop().await;
    ring_b.trouble(None);
    let machine = Node::start(b.path(), "b", None).await;
    machine.until("ligada pelo arquivo", |o| state(o) == "connected").await;
    machine.stop().await;
    central.stop().await;
}

#[test]
fn o_pedido_de_entrada_ignora_campo_novo() {
    let request = json!({ "code": "c", "machine_id": Uuid::nil(), "generation": Uuid::nil(), "name": "n", "os": "o", "version": "v", "novo": 1 });
    assert_eq!(serde_json::from_value::<EnrollRequest>(request).unwrap().code.0, "c");
}
