//! O lado do central: a porta das máquinas, a entrada pelo convite e as ligações abertas.
//!
//! A porta atende quem ainda não provou nada, então cada passo tem teto: [`MAX_OPEN`] conexões, [`MAX_OPEN_EACH`] de cada endereço,
//! [`HANDSHAKE`] para o TLS, [`REQUEST`] para uma delas virar ligação ou acabar, corpo de [`MAX_ENROLL`] e [`ATTEMPTS`] códigos errados por
//! minuto e endereço. O código certo sempre entra: ele tem 256 bits, e o limite só poupa o log. Pedido com `Origin` vem de um navegador e é
//! recusado. Aberta a ligação, ela sai dessa conta: fica uma por máquina.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use av_core::ManagerError;
use av_core::machines::{Certificate, Enrolled, Machine, SecretPlace};
use av_core::store::RemoteSource;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::extract::{DefaultBodyLimit, Extension, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Utc};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio_rustls::TlsAcceptor;
use uuid::Uuid;

use super::invite::InviteError;
use super::protocol::{
    Code, EnrollReply, EnrollRequest, FromCentral, FromMachine, Hello, MAX_MESSAGE, PROTOCOL, REPLACED, REVOKED, RpcError, SUBPROTOCOL, Status,
    UNKNOWN_PROTOCOL, WRONG_IDENTITY, protocol_of, text,
};
use super::remote::{Ask, Failed, Hints, Session, ask};
use super::secrets::Which;
use super::{MAX_NAME, Machines, STEP, hash, host_name, short, storage_warning, tidy, tls};
use crate::routes::blocking;
use crate::vault::Secret;

/// Conexões que ainda não viraram ligação.
const MAX_OPEN: usize = 64;
/// As de um endereço só: um computador não ocupa a porta inteira.
const MAX_OPEN_EACH: usize = 8;
/// Quanto uma conexão tem para completar o TLS. Abrir e ficar calado não custa nada a quem o faz.
const HANDSHAKE: Duration = Duration::from_secs(5);
/// Quanto uma conexão tem, com o TLS, para virar ligação ou acabar.
const REQUEST: Duration = Duration::from_secs(20);
const MAX_ENROLL: usize = 16 * 1024;
/// Códigos errados por minuto, de cada endereço, até a resposta mudar.
const ATTEMPTS: u32 = 10;
const WINDOW: Duration = Duration::from_secs(60);
/// Endereços lembrados no limite de tentativas.
const MAX_ADDRS: usize = 4096;
/// Quanto um pedido espera a resposta da máquina.
const ANSWER: Duration = Duration::from_secs(10);
/// De quanto em quanto tempo o último sinal vai para o banco.
const TOUCH: Duration = Duration::from_secs(60);

pub(super) struct Central {
    addr: Option<SocketAddr>,
    listening: Mutex<Listening>,
    links: Mutex<HashMap<Uuid, Link>>,
    serial: AtomicU64,
    misses: Mutex<HashMap<IpAddr, (u32, Instant)>>,
    open: Open,
}

/// De quem é a conta de um limite. No IPv6, a rede /64: quem tem um endereço dela costuma poder usar qualquer outro.
fn source(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6((u128::from(v6) >> 64 << 64).into()),
        v4 => v4,
    }
}

/// As conexões que ainda não viraram ligação, por [`source`].
#[derive(Clone, Default)]
struct Open(Arc<Mutex<HashMap<IpAddr, usize>>>);

/// O lugar de uma delas, devolvido ao sair.
struct Seat {
    open: Open,
    source: IpAddr,
}

impl Open {
    /// `None`: não cabe.
    fn enter(&self, ip: IpAddr) -> Option<Seat> {
        let source = source(ip);
        let mut open = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if open.values().sum::<usize>() >= MAX_OPEN || open.get(&source).is_some_and(|n| *n >= MAX_OPEN_EACH) {
            return None;
        }
        *open.entry(source).or_default() += 1;
        Some(Seat { open: self.clone(), source })
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut open = self.open.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(n) = open.get_mut(&self.source) {
            *n -= 1;
            if *n == 0 {
                open.remove(&self.source);
            }
        }
    }
}

enum Listening {
    Off,
    Starting,
    On { addr: SocketAddr, fingerprint: String },
    Failed(String),
}

/// Uma ligação aberta, para quem está fora dela.
struct Link {
    serial: u64,
    since: DateTime<Utc>,
    session: Session,
    end: watch::Sender<Option<&'static str>>,
}

#[derive(Debug, Serialize)]
pub(super) struct ListenerView {
    /// O `AV_MACHINES_ADDR`; `null`: desligado.
    configured: Option<SocketAddr>,
    /// Onde está ouvindo.
    addr: Option<SocketAddr>,
    fingerprint: Option<String>,
    error: Option<String>,
    warning: Option<&'static str>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum AskError {
    #[error("nenhuma máquina com este id")]
    NotFound,
    #[error("{name} está {}", contact(.last_seen_at))]
    Offline { name: String, last_seen_at: Option<DateTime<Utc>> },
    #[error("{0} não respondeu a tempo")]
    Timeout(String),
    #[error("{name} recusou o pedido: {message}")]
    Refused { name: String, message: String },
    #[error(transparent)]
    Manager(#[from] ManagerError),
}

fn contact(last: &Option<DateTime<Utc>>) -> String {
    match last {
        Some(at) => format!("sem contato desde {}", at.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M:%S")),
        None => "sem contato desde que entrou".into(),
    }
}

/// O estado de uma máquina, com de quem ele é.
#[derive(Debug, Serialize)]
pub(crate) struct MachineStatus {
    machine_id: Uuid,
    generation: Uuid,
    name: String,
    status: Status,
}

impl Central {
    pub(super) fn new(addr: Option<SocketAddr>) -> Self {
        Self {
            addr,
            listening: Mutex::new(if addr.is_some() { Listening::Starting } else { Listening::Off }),
            links: Mutex::default(),
            serial: AtomicU64::new(1),
            misses: Mutex::default(),
            open: Open::default(),
        }
    }

    fn set(&self, listening: Listening) {
        *self.listening.lock().unwrap_or_else(|p| p.into_inner()) = listening;
    }

    /// Só muda quem devia estar ouvindo.
    pub(super) fn failed(&self, reason: &str) {
        if self.addr.is_some() {
            self.set(Listening::Failed(reason.to_owned()));
        }
    }

    pub(super) fn listening(&self) -> Result<(SocketAddr, String), InviteError> {
        match &*self.listening.lock().unwrap_or_else(|p| p.into_inner()) {
            Listening::On { addr, fingerprint } => Ok((*addr, fingerprint.clone())),
            Listening::Off => Err(InviteError::Off),
            Listening::Starting => Err(InviteError::NotListening("o daemon ainda está subindo; tente de novo".into())),
            Listening::Failed(reason) => Err(InviteError::NotListening(reason.clone())),
        }
    }

    pub(super) fn listener(&self, key: Option<SecretPlace>) -> ListenerView {
        let mut view = ListenerView { configured: self.addr, addr: None, fingerprint: None, error: None, warning: None };
        match &*self.listening.lock().unwrap_or_else(|p| p.into_inner()) {
            Listening::On { addr, fingerprint } => {
                view.addr = Some(*addr);
                view.fingerprint = Some(fingerprint.clone());
                view.warning = key.and_then(storage_warning);
            }
            Listening::Failed(reason) => view.error = Some(reason.clone()),
            Listening::Off | Listening::Starting => {}
        }
        view
    }

    fn links(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Link>> {
        self.links.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(super) fn connected_since(&self, id: Uuid) -> Option<DateTime<Utc>> {
        self.links().get(&id).map(|link| link.since)
    }

    /// A ligação aberta com a máquina.
    pub(super) fn session(&self, id: Uuid) -> Option<Session> {
        self.links().get(&id).map(|link| link.session.clone())
    }

    /// Encerra a ligação aberta da máquina, com o motivo.
    fn close(&self, id: Uuid, why: &'static str) {
        if let Some(link) = self.links().remove(&id) {
            link.end.send_replace(Some(why));
        }
    }

    /// Conta um código errado de `ip` e diz se ele ainda cabe no limite.
    fn miss(&self, ip: IpAddr) -> bool {
        let mut misses = self.misses.lock().unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        let source = source(ip);
        if misses.len() >= MAX_ADDRS && !misses.contains_key(&source) {
            misses.retain(|_, (_, since)| now.duration_since(*since) < WINDOW);
            if misses.len() >= MAX_ADDRS {
                return false;
            }
        }
        let entry = misses.entry(source).or_insert((0, now));
        if now.duration_since(entry.1) >= WINDOW {
            *entry = (0, now);
        }
        entry.0 = entry.0.saturating_add(1);
        entry.0 <= ATTEMPTS
    }

    fn forgive(&self, ip: IpAddr) {
        self.misses.lock().unwrap_or_else(|p| p.into_inner()).remove(&source(ip));
    }
}

// ------------------------------------------------------------------------------- a porta

impl Machines {
    /// Abre a porta, se `AV_MACHINES_ADDR` pede uma. Uma falha (porta ocupada, chaveiro trancado) não derruba o daemon: aparece no estado e
    /// é tentada de novo.
    pub(super) fn spawn_central(self: Arc<Self>) {
        let Some(addr) = self.central.addr else { return };
        let this = self.clone();
        self.spawn(async move {
            let (listener, acceptor) = loop {
                match this.open(addr).await {
                    Ok(open) => break open,
                    Err(reason) => {
                        tracing::error!("máquinas: a porta {addr} não abriu: {reason}");
                        this.central.set(Listening::Failed(reason));
                    }
                }
                tokio::select! {
                    _ = this.stop.cancelled() => return,
                    _ = tokio::time::sleep(this.tuning.retry_secret) => {}
                }
            };
            this.accept(listener, acceptor).await;
        });
    }

    async fn open(&self, addr: SocketAddr) -> Result<(TcpListener, TlsAcceptor), String> {
        // A porta antes do certificado: sem ela, nada nasce.
        let listener = TcpListener::bind(addr).await.map_err(|e| format!("não deu para ouvir em {addr}: {e}"))?;
        let bound = listener.local_addr().map_err(|e| e.to_string())?;
        self.identity().await.map_err(|e| format!("{e:#}"))?;
        let (cert, key) = self.certificate().await?;
        let fingerprint = tls::fingerprint(&cert);
        let acceptor = tls::acceptor(cert, key).map_err(|e| format!("o certificado guardado não serve: {e}"))?;
        tracing::info!("máquinas: ouvindo em {bound}");
        self.central.set(Listening::On { addr: bound, fingerprint });
        Ok((listener, acceptor))
    }

    /// O certificado e a chave guardados, criados na primeira vez.
    async fn certificate(&self) -> Result<(Vec<u8>, Vec<u8>), String> {
        let stored = blocking(&self.manager, |m| m.machines_certificate()).await.map_err(|e| format!("{e:#}"))?;
        if let Some(certificate) = stored {
            let key = self.secrets.get(Which::Key, certificate.key).await.map_err(|e| format!("a chave do certificado não pôde ser lida: {e}"))?;
            if let Some(key) = key {
                let decode = |text: &str| STANDARD.decode(text).map_err(|_| "o certificado guardado está corrompido".to_owned());
                return Ok((decode(&certificate.der)?, decode(key.expose())?));
            }
            tracing::warn!("máquinas: a chave do certificado sumiu de onde estava; um novo foi criado, e as máquinas precisam de um convite novo");
        }
        let new = tls::generate().map_err(|e| format!("não deu para criar o certificado: {e:#}"))?;
        let place = self.secrets.put(Which::Key, Secret::new(STANDARD.encode(&new.key))).await.map_err(|e| format!("a chave do certificado não pôde ser guardada: {e}"))?;
        let certificate = Certificate { der: STANDARD.encode(&new.cert), key: place };
        blocking(&self.manager, move |m| m.set_machines_certificate(&certificate)).await.map_err(|e| format!("{e:#}"))?;
        Ok((new.cert, new.key))
    }

    async fn accept(self: Arc<Self>, listener: TcpListener, acceptor: TlsAcceptor) {
        let app = router(self.clone());
        loop {
            let (stream, peer) = tokio::select! {
                _ = self.stop.cancelled() => return,
                accepted = listener.accept() => match accepted {
                    Ok(accepted) => accepted,
                    // Sem descritores livres, por exemplo: insistir na hora só gira em falso.
                    Err(e) => {
                        tracing::warn!("máquinas: uma conexão não foi aceita: {e}");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        continue;
                    }
                },
            };
            // Cheio: fecha sem responder.
            let Some(seat) = self.central.open.enter(peer.ip()) else { continue };
            let (app, acceptor, stop) = (app.clone().layer(Extension(peer.ip())), acceptor.clone(), self.stop.clone());
            tokio::spawn(async move {
                let _seat = seat;
                tokio::select! {
                    _ = stop.cancelled() => {}
                    _ = tokio::time::timeout(REQUEST, connection(stream, acceptor, app)) => {}
                }
            });
        }
    }
}

/// Um pedido por conexão. Quando ele vira WebSocket, esta função acaba e a ligação segue em [`Machines::link`].
async fn connection(stream: TcpStream, acceptor: TlsAcceptor, app: Router) {
    let _ = stream.set_nodelay(true);
    let Ok(Ok(tls)) = tokio::time::timeout(HANDSHAKE, acceptor.accept(stream)).await else { return };
    let served = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(STEP)
        .max_buf_size(MAX_ENROLL)
        .keep_alive(false)
        .serve_connection(TokioIo::new(tls), TowerToHyperService::new(app))
        .with_upgrades()
        .await;
    if let Err(e) = served {
        tracing::debug!("máquinas: uma conexão acabou com erro: {e}");
    }
}

fn router(machines: Arc<Machines>) -> Router {
    Router::new()
        .route("/machines/v1/enroll", post(enroll))
        .route("/machines/v1/link", get(link))
        .layer(DefaultBodyLimit::max(MAX_ENROLL))
        .layer(middleware::from_fn(no_browser))
        .with_state(machines)
}

async fn no_browser(req: Request, next: Next) -> Response {
    if req.headers().contains_key(header::ORIGIN) {
        return refuse(StatusCode::FORBIDDEN, "origin", "esta porta não atende navegadores");
    }
    next.run(req).await
}

fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": message, "code": code }))).into_response()
}

fn internal(e: &ManagerError) -> Response {
    tracing::error!("máquinas: {e:#}");
    refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal", "erro no daemon central")
}

// --------------------------------------------------------------------------- a entrada

async fn enroll(State(s): State<Arc<Machines>>, Extension(ip): Extension<IpAddr>, body: axum::body::Bytes) -> Response {
    // O motivo do serde citaria o corpo, que tem o código.
    let Ok(request) = serde_json::from_slice::<EnrollRequest>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid", "pedido inválido");
    };
    let own = match s.identity().await {
        Ok(own) => own,
        Err(e) => return internal(&e),
    };
    if request.machine_id == own.machine_id {
        return refuse(StatusCode::CONFLICT, "self", "este convite é deste mesmo daemon");
    }
    let machine = Machine {
        id: request.machine_id,
        entry: Uuid::new_v4(),
        generation: request.generation,
        name: Some(tidy(&request.name, MAX_NAME)).filter(|name| !name.is_empty()).unwrap_or_else(|| "sem nome".into()),
        os: tidy(&request.os, MAX_NAME),
        version: tidy(&request.version, MAX_NAME),
        created_at: Utc::now(),
        last_seen_at: None,
    };
    let (id, name) = (machine.id, machine.name.clone());
    let token = av_core::secret::random_token();
    let (code, digest) = (hash(&request.code.0), hash(&token));
    match blocking(&s.manager, move |m| m.enroll_machine(&code, &digest, &machine)).await {
        Ok(Enrolled::Done) => {}
        Ok(Enrolled::BadCode) => {
            if !s.central.miss(ip) {
                let mut refused = refuse(StatusCode::TOO_MANY_REQUESTS, "too_many_attempts", "tentativas demais; confira o convite e espere um minuto");
                refused.headers_mut().insert(header::RETRY_AFTER, WINDOW.as_secs().into());
                return refused;
            }
            tracing::warn!("máquinas: {ip} tentou entrar com um convite que não vale");
            return refuse(StatusCode::FORBIDDEN, "bad_invite", "o convite não vale: errado, vencido ou já usado");
        }
        Ok(Enrolled::Full) => {
            return refuse(StatusCode::CONFLICT, "full", "o central já tem o máximo de máquinas; remova uma com `av machine remove`");
        }
        Err(e) => return internal(&e),
    }
    s.central.forgive(ip);
    // A ligação aberta com o token de antes.
    s.central.close(id, REVOKED);
    s.machines_changed();
    tracing::info!("máquinas: {name} ({}) entrou", short(id));
    Json(EnrollReply { token: Code(token), central_id: own.machine_id, central_name: host_name() }).into_response()
}

// --------------------------------------------------------------------------- a ligação

async fn link(State(s): State<Arc<Machines>>, headers: HeaderMap, ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>) -> Response {
    let Some(digest) = crate::bearer(&headers).map(hash) else {
        return refuse(StatusCode::UNAUTHORIZED, "unauthorized", "token ausente ou desconhecido");
    };
    let lookup = digest.clone();
    let machine = match blocking(&s.manager, move |m| m.machine_by_token(&lookup)).await {
        Ok(Some(machine)) => machine,
        Ok(None) => return refuse(StatusCode::UNAUTHORIZED, "unauthorized", "token ausente ou desconhecido"),
        Err(e) => return internal(&e),
    };
    let ws = match ws {
        Ok(ws) => ws.protocols([SUBPROTOCOL]).max_message_size(MAX_MESSAGE).max_frame_size(MAX_MESSAGE),
        Err(rejection) => return rejection.into_response(),
    };
    if ws.selected_protocol().is_none() {
        return refuse(StatusCode::BAD_REQUEST, "subprotocol", "falta o subprotocolo av.machines.v1");
    }
    ws.on_upgrade(move |socket| async move {
        let this = s.clone();
        // A tarefa fica na conta das que a parada espera.
        if let Some(task) = s.spawn(async move { this.link(socket, machine, digest).await }) {
            let _ = task.await;
        }
    })
}

async fn send(socket: &mut WebSocket, message: Message) -> bool {
    matches!(tokio::time::timeout(STEP, socket.send(message)).await, Ok(Ok(())))
}

async fn bye(socket: &mut WebSocket, code: &'static str, message: &str) {
    let refused = FromCentral::Refused { code: code.into(), message: message.into() };
    if send(socket, Message::Text(text(&refused).into())).await {
        let _ = send(socket, Message::Close(Some(CloseFrame { code: close_code::POLICY, reason: code.into() }))).await;
    }
}

fn why(code: &str) -> &'static str {
    match code {
        REPLACED => "outra ligação com a identidade desta máquina tomou o lugar desta",
        _ => "esta máquina foi removida do central; peça um convite novo",
    }
}

impl Machines {
    /// O `hello` da máquina, ou o motivo da recusa.
    async fn hello(&self, socket: &mut WebSocket, machine: &Machine) -> Result<Hello, Option<(&'static str, String)>> {
        let first = tokio::time::timeout(STEP, async {
            loop {
                match socket.recv().await {
                    Some(Ok(Message::Text(text))) => return Some(text),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    _ => return None,
                }
            }
        });
        let Ok(Some(first)) = first.await else { return Err(None) };
        match protocol_of(&first) {
            Some(PROTOCOL) => {}
            Some(other) => {
                let message = format!("o central fala o protocolo {PROTOCOL} e a máquina, o {other}; atualize o `av` do lado mais antigo");
                return Err(Some((UNKNOWN_PROTOCOL, message)));
            }
            None => return Err(None),
        }
        match serde_json::from_str(&first) {
            Ok(FromMachine::Hello(hello)) if hello.machine_id == machine.id => Ok(hello),
            Ok(FromMachine::Hello(_)) => Err(Some((WRONG_IDENTITY, "o token é de outra máquina; peça um convite novo".into()))),
            _ => Err(None),
        }
    }

    async fn link(self: Arc<Self>, mut socket: WebSocket, machine: Machine, digest: String) {
        let id = machine.id;
        let hello = match self.hello(&mut socket, &machine).await {
            Ok(hello) => hello,
            Err(reason) => {
                if let Some((code, message)) = reason {
                    tracing::warn!("máquinas: {} ({}) foi recusada: {message}", machine.name, short(id));
                    bye(&mut socket, code, &message).await;
                }
                return;
            }
        };
        let Ok(own) = self.identity().await else { return };

        let serial = self.central.serial.fetch_add(1, Ordering::Relaxed);
        let (ask, mut asks) = mpsc::channel(16);
        let source = RemoteSource { machine: id, entry: machine.entry, generation: hello.generation };
        let session = Session { source, ask, hints: Arc::new(Hints::default()), outbox: Arc::new(Notify::new()) };
        let (end, mut ended) = watch::channel(None);
        let replaced = self.central.links().insert(id, Link { serial, since: Utc::now(), session: session.clone(), end });
        if let Some(old) = replaced {
            old.end.send_replace(Some(REPLACED));
        }
        // Depois de se registrar: a remoção feita até aqui já tirou o token do banco, e a de daqui em diante acha a ligação.
        let (told, lookup) = (hello.clone(), digest.clone());
        let known = blocking(&self.manager, move |m| {
            m.update_machine(&lookup, |machine| {
                machine.generation = told.generation;
                machine.version = tidy(&told.version, MAX_NAME);
                machine.os = tidy(&told.os, MAX_NAME);
                let name = tidy(&told.name, MAX_NAME);
                if !name.is_empty() {
                    machine.name = name;
                }
                machine.last_seen_at = Some(Utc::now());
            })
        })
        .await;
        match known {
            Ok(true) => {}
            Ok(false) => {
                self.unregister(id, serial);
                return bye(&mut socket, REVOKED, why(REVOKED)).await;
            }
            Err(e) => {
                tracing::error!("máquinas: {e:#}");
                return self.unregister(id, serial);
            }
        }
        if machine.generation != hello.generation {
            tracing::warn!("máquinas: {} ({}) voltou com outra geração: o banco dela foi restaurado de um backup", machine.name, short(id));
        }
        tracing::info!("máquinas: {} ({}) ligada", machine.name, short(id));
        let welcome = FromCentral::Welcome { protocol: PROTOCOL, central_id: own.machine_id, generation: own.generation };
        if self.tasks_link_up(source).await && send(&mut socket, Message::Text(text(&welcome).into())).await {
            self.machines_changed();
            let hints = session.hints.clone();
            tokio::select! {
                _ = self.converse(&mut socket, &digest, &mut asks, &mut ended, &hints) => {}
                // Os laços das tarefas acabam com a ligação. O que eles já mandaram gravar termina e é publicado.
                _ = async { self.follow_tasks(session).await; std::future::pending::<()>().await } => {}
            }
        }
        self.unregister(id, serial);
        self.touch(&digest).await;
        tracing::info!("máquinas: a ligação com {} ({}) acabou", machine.name, short(id));
    }

    /// Até a ligação cair, ser encerrada ou o daemon parar.
    async fn converse(
        &self,
        socket: &mut WebSocket,
        digest: &str,
        asks: &mut mpsc::Receiver<Ask>,
        ended: &mut watch::Receiver<Option<&'static str>>,
        hints: &Hints,
    ) {
        let mut ping = tokio::time::interval(self.tuning.ping);
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let (mut heard, mut touched) = (tokio::time::Instant::now(), Instant::now());
        let mut waiting: HashMap<u64, oneshot::Sender<Result<Value, RpcError>>> = HashMap::new();
        let mut next = 1u64;
        loop {
            tokio::select! {
                // O fim antes de tudo: removida, nem o que já estava na fila sai.
                biased;
                _ = self.stop.cancelled() => {
                    let _ = send(socket, Message::Close(Some(CloseFrame { code: close_code::AWAY, reason: "".into() }))).await;
                    return;
                }
                code = async { ended.wait_for(|end| end.is_some()).await.ok().and_then(|end| *end) } => {
                    let code = code.unwrap_or(REPLACED);
                    return bye(socket, code, why(code)).await;
                }
                _ = tokio::time::sleep_until(heard + self.tuning.lost) => return,
                _ = ping.tick() => {
                    waiting.retain(|_, reply| !reply.is_closed());
                    if !send(socket, Message::Ping(Default::default())).await {
                        return;
                    }
                    if touched.elapsed() >= TOUCH {
                        touched = Instant::now();
                        self.touch(digest).await;
                    }
                }
                Some(ask) = asks.recv() => {
                    let request = FromCentral::Request { id: next, method: ask.method.into(), params: ask.params };
                    waiting.insert(next, ask.reply);
                    next += 1;
                    if !send(socket, Message::Text(text(&request).into())).await {
                        return;
                    }
                }
                incoming = socket.recv() => {
                    let message = match incoming {
                        Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                        Some(Ok(message)) => message,
                    };
                    heard = tokio::time::Instant::now();
                    let Message::Text(message) = message else { continue };
                    match serde_json::from_str(&message) {
                        Ok(FromMachine::Response { id, result, error }) => {
                            if let Some(reply) = waiting.remove(&id) {
                                let _ = reply.send(match error {
                                    Some(error) => Err(error),
                                    None => Ok(result.unwrap_or_default()),
                                });
                            }
                        }
                        Ok(FromMachine::Push { push }) => hints.push(push),
                        Ok(_) => {}
                        // Um aviso de uma versão mais nova, com um conteúdo que esta não entende: a consulta periódica o cobre.
                        Err(_) if serde_json::from_str::<Value>(&message).is_ok_and(|value| value["type"] == "push") => {}
                        Err(_) => {
                            tracing::warn!("máquinas: uma mensagem que não é do protocolo encerrou a ligação");
                            return;
                        }
                    }
                }
            }
        }
    }

    /// Sai do mapa, se a ligação de lá ainda é esta.
    fn unregister(&self, id: Uuid, serial: u64) {
        {
            let mut links = self.central.links();
            if links.get(&id).is_none_or(|link| link.serial != serial) {
                return;
            }
            links.remove(&id);
        }
        self.machines_changed();
    }

    async fn touch(&self, digest: &str) {
        let digest = digest.to_owned();
        if let Err(e) = blocking(&self.manager, move |m| m.update_machine(&digest, |machine| machine.last_seen_at = Some(Utc::now()))).await {
            tracing::warn!("máquinas: o último contato não foi gravado: {e:#}");
        }
    }

    /// Apaga a máquina e derruba a ligação dela. `false` se ela não existia.
    pub(crate) async fn remove(self: &Arc<Self>, id: Uuid) -> Result<bool, ManagerError> {
        let removed = blocking(&self.manager, move |m| m.remove_machine(id)).await?;
        self.central.close(id, REVOKED);
        let Some(changed) = removed else { return Ok(false) };
        self.announce_tasks(changed).await;
        self.machines_changed();
        Ok(true)
    }

    /// Pergunta à máquina como ela está.
    pub(crate) async fn machine_status(&self, id: Uuid) -> Result<MachineStatus, AskError> {
        let machine = blocking(&self.manager, move |m| m.machine(id)).await?.ok_or(AskError::NotFound)?;
        let name = machine.name.clone();
        let offline = || AskError::Offline { name: name.clone(), last_seen_at: machine.last_seen_at };
        let session = self.central.session(id).ok_or_else(offline)?;
        let refused = |message: &str| AskError::Refused { name: name.clone(), message: tidy(message, 300) };
        let value = ask(&session.ask, "status", json!({}), ANSWER).await.map_err(|e| match e {
            Failed::Offline => offline(),
            Failed::Timeout => AskError::Timeout(name.clone()),
            Failed::Refused(e) => refused(&format!("{} ({})", e.message, e.code)),
        })?;
        let status = serde_json::from_value::<Status>(value).map_err(|_| refused("a resposta não é a esperada; atualize o `av` dos dois lados"))?;
        Ok(MachineStatus { machine_id: id, generation: machine.generation, name, status: status.tidied() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn os_codigos_errados_contam_por_endereco_e_a_entrada_zera() {
        let central = Central::new(None);
        // No IPv6 a conta é da rede /64, tanto para contar quanto para zerar.
        for (one, same, other) in [("10.0.0.2", "::ffff:10.0.0.2", "10.0.0.3"), ("2001:db8::1", "2001:db8::ffff", "2001:db8:0:1::1")] {
            assert!((0..ATTEMPTS).all(|_| central.miss(ip(one))));
            assert!(!central.miss(ip(one)) && !central.miss(ip(same)), "{same} é o mesmo que {one}");
            assert!(central.miss(ip(other)));
            central.forgive(ip(same));
            assert!(central.miss(ip(one)));
        }
    }

    #[test]
    fn um_endereco_lotado_nao_ocupa_o_lugar_dos_outros() {
        let open = Open::default();
        for (one, same, other) in [("10.0.0.2", "::ffff:10.0.0.2", "10.0.0.3"), ("2001:db8::1", "2001:db8::ffff", "2001:db8:0:1::1")] {
            let mut seats: Vec<Seat> = (0..MAX_OPEN_EACH).map(|_| open.enter(ip(one)).unwrap()).collect();
            assert!(open.enter(ip(one)).is_none() && open.enter(ip(same)).is_none());
            assert!(open.enter(ip(other)).is_some());
            seats.pop();
            assert!(open.enter(ip(same)).is_some(), "quem sai devolve o lugar");
        }
        assert!(open.0.lock().unwrap().is_empty(), "ninguém fica na conta");

        let seats: Vec<Seat> = (0..MAX_OPEN).map(|n| open.enter(ip(&format!("10.0.1.{n}"))).unwrap()).collect();
        assert!(open.enter(ip("10.0.2.1")).is_none(), "o total também tem teto");
        drop(seats);
    }
}
