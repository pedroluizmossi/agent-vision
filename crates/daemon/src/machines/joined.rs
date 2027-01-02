//! O lado da máquina: entrar num central pelo convite, ficar ligada a ele e sair.
//!
//! A ligação é uma tarefa só, que vive enquanto o daemon vive. Ela distingue duas coisas: **perdeu** (rede, central desligado, protocolo
//! diferente), e aí tenta de novo de 1 a 30 s com variação; e **parou** ([`Stopped`]), quando só um convite novo resolve, e aí não insiste,
//! nem depois de reiniciar.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use av_core::ManagerError;
use av_core::machines::{Central, Identity, Stopped};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::TokioIo;
use serde::Serialize;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_util::sync::CancellationToken;

use super::invite::Invite;
use super::protocol::{
    Code, EnrollReply, EnrollRequest, FromCentral, FromMachine, Hello, MAX_MESSAGE, PROTOCOL, REVOKED, RpcError, SUBPROTOCOL, WRONG_IDENTITY, text,
};
use super::secrets::Which;
use super::{MAX_NAME, Machines, STEP, host_name, os_name, serve, storage_warning, tidy, tls};
use crate::routes::blocking;
use crate::vault::Secret;

/// Pedidos do central atendidos ao mesmo tempo.
const MAX_BUSY: usize = 8;
/// Quanto o `join` espera a primeira ligação antes de responder.
const FIRST_LINK: Duration = Duration::from_secs(5);
/// Uma ligação que durou isto zera a espera.
const STEADY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Connecting,
    Connected,
    /// Caiu ou não alcançou: vai tentar de novo.
    Waiting,
    /// Só um convite novo resolve.
    Stopped,
    /// Desligada por uma falha deste daemon.
    Failed,
}

#[derive(Debug, Clone)]
struct Now {
    state: State,
    /// Desde quando está (ou não) em contato.
    since: DateTime<Utc>,
    reason: Option<String>,
}

pub(super) struct Joined {
    now: watch::Sender<Now>,
    /// Encerra a tarefa da ligação atual.
    running: Mutex<Option<(CancellationToken, tokio::task::JoinHandle<()>)>>,
    /// Um `join` ou `leave` por vez.
    changing: tokio::sync::Mutex<()>,
}

impl Default for Joined {
    fn default() -> Self {
        Self {
            now: watch::channel(Now { state: State::Connecting, since: Utc::now(), reason: None }).0,
            running: Mutex::default(),
            changing: tokio::sync::Mutex::default(),
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct CentralView {
    addr: String,
    id: uuid::Uuid,
    name: String,
    fingerprint: String,
    joined_at: DateTime<Utc>,
    state: State,
    since: DateTime<Utc>,
    reason: Option<String>,
    warning: Option<&'static str>,
}

fn explain(stopped: Stopped) -> &'static str {
    match stopped {
        Stopped::Refused => "o central não aceita mais o token desta máquina; peça um convite novo",
        Stopped::Copied => "esta pasta de dados veio de outro lugar, e a ligação era da original; peça um convite novo",
        Stopped::OtherCentral => "quem atende no endereço não é mais o central do convite; peça um convite novo",
    }
}

impl Joined {
    /// Troca o estado; `since` só muda quando o contato começa ou acaba.
    fn set(&self, state: State, reason: Option<String>) {
        self.now.send_modify(|now| {
            if (now.state == State::Connected) != (state == State::Connected) {
                now.since = Utc::now();
            }
            now.state = state;
            now.reason = reason;
        });
    }

    pub(super) fn failed(&self, reason: &str) {
        self.set(State::Failed, Some(reason.to_owned()));
    }

    pub(super) fn view(&self, central: Central) -> CentralView {
        let now = self.now.borrow().clone();
        CentralView {
            addr: central.addr,
            id: central.id,
            name: central.name,
            fingerprint: central.fingerprint,
            joined_at: central.joined_at,
            state: now.state,
            since: now.since,
            reason: now.reason,
            // Parada, o token já foi apagado.
            warning: storage_warning(central.token).filter(|_| central.stopped.is_none()),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum JoinError {
    #[error("{0}")]
    Invite(&'static str),
    #[error("esta máquina já está ligada a {0}; para trocar, rode antes `av machine leave`")]
    Already(String),
    #[error("este convite é deste mesmo daemon: rode o `join` na outra máquina")]
    Own,
    #[error("o token não teria onde ficar: {0}")]
    Secret(String),
    #[error("esta máquina não saiu do central, porque o token dela não pôde ser apagado: {0}. Nada mudou; rode `av machine leave` de novo depois de resolver isso")]
    Leave(String),
    #[error("{0}")]
    Central(String),
    #[error(transparent)]
    Manager(#[from] ManagerError),
}

/// Como uma ligação acabou.
enum End {
    Lost(String),
    Stop(Stopped),
}

type Ws = WebSocketStream<TlsStream<TcpStream>>;

impl Machines {
    /// Na subida: liga, se esta máquina entrou num central.
    pub(super) async fn resume_joined(self: &Arc<Self>) {
        let _one = self.joined.changing.lock().await;
        match blocking(&self.manager, |m| m.machine_central()).await {
            Ok(Some(Central { stopped: Some(stopped), .. })) => {
                tracing::warn!("máquinas: {}", explain(stopped));
                self.joined.set(State::Stopped, Some(explain(stopped).into()));
            }
            Ok(Some(central)) => self.follow(central),
            Ok(None) => {}
            Err(e) => {
                tracing::error!("máquinas: {e:#}");
                self.joined.failed("não deu para ler o central no banco");
            }
        }
    }

    /// Troca o código do convite por um token e liga.
    pub(crate) async fn join(self: &Arc<Self>, text: &str) -> Result<CentralView, JoinError> {
        let invite = Invite::parse(text).map_err(JoinError::Invite)?;
        let _one = self.joined.changing.lock().await;
        let current = blocking(&self.manager, |m| m.machine_central()).await?;
        if let Some(central) = current.filter(|central| central.stopped.is_none()) {
            return Err(JoinError::Already(central.name));
        }
        if self.central.listening().is_ok_and(|(_, own)| own == invite.fingerprint) {
            return Err(JoinError::Own);
        }
        // A ligação que parou ainda pode estar apagando o token dela: o novo não pode ir junto.
        self.unfollow().await;
        let identity = self.identity().await?;
        // Antes de gastar o convite: um chaveiro trancado o jogaria fora.
        self.secrets.probe().await.map_err(JoinError::Secret)?;
        let reply = enroll(&invite, identity).await.map_err(JoinError::Central)?;
        let token = self.secrets.put(Which::Token, Secret::new(reply.token.0)).await.map_err(JoinError::Secret)?;
        let central = Central {
            addr: invite.addr.clone(),
            fingerprint: invite.fingerprint.clone(),
            id: reply.central_id,
            name: tidy(&reply.central_name, MAX_NAME),
            joined_at: Utc::now(),
            token,
            stopped: None,
        };
        let saved = central.clone();
        blocking(&self.manager, move |m| m.set_machine_central(Some(&saved))).await?;
        tracing::info!("máquinas: esta máquina entrou no central {} ({})", central.name, central.addr);
        self.follow(central.clone());
        let mut now = self.joined.now.subscribe();
        let _ = tokio::time::timeout(FIRST_LINK, now.wait_for(|now| !matches!(now.state, State::Connecting))).await;
        Ok(self.joined.view(central))
    }

    /// Desliga e esquece o central. `false` se não havia um.
    pub(crate) async fn leave(self: &Arc<Self>) -> Result<bool, JoinError> {
        let _one = self.joined.changing.lock().await;
        let Some(central) = blocking(&self.manager, |m| m.machine_central()).await? else { return Ok(false) };
        // Antes de desligar: com o chaveiro trancado, a ligação continua como estava.
        self.secrets.delete(Which::Token).await.map_err(JoinError::Leave)?;
        self.unfollow().await;
        if let Err(e) = blocking(&self.manager, |m| m.set_machine_central(None)).await {
            // O banco ainda aponta para o central: a ligação volta a dizer como está, e não o último estado de quando vivia.
            if central.stopped.is_none() {
                self.follow(central);
            }
            return Err(e.into());
        }
        tracing::info!("máquinas: esta máquina saiu do central {}", central.name);
        Ok(true)
    }

    fn follow(self: &Arc<Self>, central: Central) {
        self.joined.now.send_replace(Now { state: State::Connecting, since: Utc::now(), reason: None });
        let stop = self.stop.child_token();
        let (this, cancel) = (self.clone(), stop.clone());
        if let Some(task) = self.spawn(async move { this.keep(central, cancel).await }) {
            *self.joined.running.lock().unwrap_or_else(|p| p.into_inner()) = Some((stop, task));
        }
    }

    async fn unfollow(&self) {
        let running = self.joined.running.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some((stop, mut task)) = running {
            stop.cancel();
            if tokio::time::timeout(STEP, &mut task).await.is_err() {
                task.abort();
            }
        }
    }

    /// Mantém a ligação até o cancelamento ou até só um convite novo resolver.
    async fn keep(&self, central: Central, stop: CancellationToken) {
        let mut wait = self.tuning.retry_min;
        let token = loop {
            let found = tokio::select! {
                _ = stop.cancelled() => return,
                found = self.secrets.get(Which::Token, central.token) => found,
            };
            let reason = match found {
                Ok(Some(token)) => break token,
                Ok(None) => "o token desta máquina não está mais onde foi guardado; rode `av machine leave` e entre com um convite novo".to_owned(),
                Err(e) => format!("o token desta máquina não pôde ser lido: {e}"),
            };
            tracing::error!("máquinas: {reason}");
            self.joined.set(State::Waiting, Some(reason));
            tokio::select! {
                _ = stop.cancelled() => return,
                _ = tokio::time::sleep(self.tuning.retry_secret) => {}
            }
        };
        loop {
            let begun = Instant::now();
            let end = tokio::select! {
                end = self.session(&central, &token, &stop) => end,
                // No meio da abertura não há de quem se despedir; aberta, a própria sessão vê o cancelamento antes.
                _ = async { stop.cancelled().await; tokio::time::sleep(super::GOODBYE).await } => return,
            };
            if stop.is_cancelled() {
                return;
            }
            let reason = match end {
                End::Stop(stopped) => return self.stopped(central, stopped).await,
                End::Lost(reason) => reason,
            };
            let first = self.joined.now.borrow().reason.as_deref() != Some(reason.as_str());
            if first {
                tracing::warn!("máquinas: sem ligação com o central {}: {reason}", central.name);
            }
            self.joined.set(State::Waiting, Some(reason));
            if begun.elapsed() >= STEADY {
                wait = self.tuning.retry_min;
            }
            tokio::select! {
                _ = stop.cancelled() => return,
                _ = tokio::time::sleep(vary(wait, self.tuning.retry_min)) => {}
            }
            wait = (wait * 2).min(self.tuning.retry_max);
        }
    }

    async fn stopped(&self, mut central: Central, stopped: Stopped) {
        tracing::warn!("máquinas: {}", explain(stopped));
        central.stopped = Some(stopped);
        if let Err(e) = blocking(&self.manager, move |m| m.set_machine_central(Some(&central))).await {
            tracing::error!("máquinas: {e:#}");
        }
        // O token não serve para mais nada.
        if let Err(e) = self.secrets.discard(Which::Token).await {
            tracing::warn!("máquinas: o token recusado não foi apagado: {e}");
        }
        // Por último: quem vê "parada" já pode entrar de novo.
        self.joined.set(State::Stopped, Some(explain(stopped).into()));
    }

    /// Uma ligação, do começo ao fim.
    async fn session(&self, central: &Central, token: &Secret, stop: &CancellationToken) -> End {
        let mut ws = match open(central, token).await {
            Ok(ws) => ws,
            Err(end) => return end,
        };
        let identity = match self.identity().await {
            Ok(identity) => identity,
            Err(e) => return End::Lost(format!("{e:#}")),
        };
        let hello = FromMachine::Hello(Hello {
            protocol: PROTOCOL,
            version: env!("CARGO_PKG_VERSION").into(),
            machine_id: identity.machine_id,
            generation: identity.generation,
            name: host_name(),
            os: os_name(),
        });
        if !send(&mut ws, Message::Text(text(&hello).into())).await {
            return End::Lost("a conexão caiu na apresentação".into());
        }

        let mut ping = tokio::time::interval(self.tuning.ping);
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut heard = tokio::time::Instant::now();
        let mut welcomed = false;
        // Os pedidos rodam ao lado, para um lento não segurar os pings; ao sair, os que sobraram são abandonados.
        let (done, mut answers) = mpsc::channel::<(u64, Result<serde_json::Value, RpcError>)>(MAX_BUSY);
        let mut busy = tokio::task::JoinSet::new();
        // A vigia dos avisos começa com o `welcome` e acaba com a ligação. Um lote por vez: os avisos nunca fazem fila aqui.
        let (found, mut batches) = mpsc::channel::<serve::Batch>(1);
        let mut watching = tokio::task::JoinSet::new();
        loop {
            let patience = if welcomed { self.tuning.lost } else { STEP.min(self.tuning.lost) };
            tokio::select! {
                biased;
                _ = stop.cancelled() => {
                    let _ = tokio::time::timeout(super::GOODBYE / 2, ws.close(None)).await;
                    return End::Lost("encerrada".into());
                }
                _ = tokio::time::sleep_until(heard + patience) => return End::Lost("o central parou de responder".into()),
                _ = ping.tick() => {
                    if !send(&mut ws, Message::Ping(Default::default())).await {
                        return End::Lost("a conexão caiu".into());
                    }
                }
                Some(_) = busy.join_next() => {}
                Some((id, outcome)) = answers.recv() => {
                    let (result, error) = match outcome {
                        Ok(result) => (Some(result), None),
                        Err(error) => (None, Some(error)),
                    };
                    if !send(&mut ws, Message::Text(text(&FromMachine::Response { id, result, error }).into())).await {
                        return End::Lost("a conexão caiu".into());
                    }
                }
                Some(batch) = batches.recv() => {
                    for push in batch.allowed(&self.manager) {
                        if !send(&mut ws, Message::Text(text(&FromMachine::Push { push }).into())).await {
                            return End::Lost("a conexão caiu".into());
                        }
                    }
                }
                incoming = ws.next() => {
                    let message = match incoming {
                        Some(Ok(Message::Close(_))) | None => return End::Lost("o central encerrou a conexão".into()),
                        Some(Err(_)) => return End::Lost("a conexão caiu".into()),
                        Some(Ok(message)) => message,
                    };
                    // Antes do `welcome`, o prazo é do passo inteiro: pings não o esticam.
                    if welcomed {
                        heard = tokio::time::Instant::now();
                    }
                    let Message::Text(message) = message else { continue };
                    match serde_json::from_str(&message) {
                        Ok(FromCentral::Welcome { protocol, central_id, .. }) if !welcomed => {
                            if protocol != PROTOCOL {
                                return End::Lost(format!("o central fala o protocolo {protocol} e esta máquina, o {PROTOCOL}; atualize o `av` do lado mais antigo"));
                            }
                            if central_id != central.id {
                                return End::Stop(Stopped::OtherCentral);
                            }
                            welcomed = true;
                            watching.spawn(serve::watch(self.manager.clone(), central.owner(), self.manager.subscribe(), found.clone()));
                            heard = tokio::time::Instant::now();
                            self.joined.set(State::Connected, None);
                            tracing::info!("máquinas: ligada ao central {}", central.name);
                        }
                        Ok(FromCentral::Refused { code, .. }) if code == REVOKED || code == WRONG_IDENTITY => return End::Stop(Stopped::Refused),
                        Ok(FromCentral::Refused { message, .. }) => return End::Lost(tidy(&message, 300)),
                        Ok(FromCentral::Request { id, method, params }) if welcomed => {
                            let done = done.clone();
                            if busy.len() >= MAX_BUSY {
                                let error = RpcError { code: "busy".into(), message: "a máquina já atende pedidos demais".into() };
                                let _ = done.try_send((id, Err(error)));
                                continue;
                            }
                            let (manager, asker, uptime) = (self.manager.clone(), central.owner(), self.started.elapsed().as_secs());
                            busy.spawn(async move {
                                let outcome = serve::answer(&manager, asker, uptime, &method, params).await;
                                let _ = done.send((id, outcome)).await;
                            });
                        }
                        Ok(_) => {}
                        Err(_) => return End::Lost("o central mandou uma mensagem que não é do protocolo".into()),
                    }
                }
            }
        }
    }
}

async fn send(ws: &mut Ws, message: Message) -> bool {
    matches!(tokio::time::timeout(STEP, ws.send(message)).await, Ok(Ok(())))
}

/// Entre a metade de `wait` e ele inteiro, nunca menos que o mínimo: várias máquinas não voltam todas no mesmo instante.
fn vary(wait: Duration, min: Duration) -> Duration {
    // O acaso do sistema, sem dependência nova.
    let dice = uuid::Uuid::new_v4().as_u128() as u32;
    // Na primeira volta `wait` é o mínimo: a variação vai para cima.
    let (from, span) = if wait <= min { (min, min) } else { ((wait / 2).max(min), wait - (wait / 2).max(min)) };
    from + span.mul_f64(f64::from(dice) / f64::from(u32::MAX))
}

/// `POST /machines/v1/enroll`, numa conexão já conferida.
pub(super) async fn enroll(invite: &Invite, identity: Identity) -> Result<EnrollReply, String> {
    let tls = tls::connect(&invite.addr, &invite.fingerprint).await?;
    let request = EnrollRequest {
        code: Code(invite.code.expose().to_owned()),
        machine_id: identity.machine_id,
        generation: identity.generation,
        name: host_name(),
        os: os_name(),
        version: env!("CARGO_PKG_VERSION").into(),
    };
    let request = Request::post("/machines/v1/enroll")
        .header(header::HOST, &invite.addr)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(text(&request)))
        .map_err(|_| "o endereço do convite não serve".to_owned())?;
    let exchange = async {
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(tls)).await?;
        let connection = tokio::spawn(connection);
        let response = sender.send_request(request).await;
        let (parts, body) = match response {
            Ok(response) => response.into_parts(),
            Err(e) => {
                connection.abort();
                return Err(e);
            }
        };
        let body = axum::body::to_bytes(Body::new(body), MAX_MESSAGE).await.unwrap_or_default();
        connection.abort();
        Ok((parts.status, body))
    };
    let (status, body) = match tokio::time::timeout(STEP, exchange).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(_)) => return Err(format!("a conexão com {} caiu no meio do pedido; se o convite não valer mais, peça outro", invite.addr)),
        Err(_) => return Err(format!("{} não respondeu a tempo; se o convite não valer mais, peça outro", invite.addr)),
    };
    if status == StatusCode::OK {
        return serde_json::from_slice(&body).map_err(|_| "o central respondeu algo que esta versão não entende; atualize o `av` dos dois lados".into());
    }
    let error = serde_json::from_slice::<serde_json::Value>(&body).ok().and_then(|body| Some(tidy(body["error"].as_str()?, 300)));
    Err(error.unwrap_or_else(|| format!("o central respondeu {status}")))
}

/// Conecta, confere a impressão e abre o WebSocket.
async fn open(central: &Central, token: &Secret) -> Result<Ws, End> {
    let tls = tls::connect(&central.addr, &central.fingerprint).await.map_err(End::Lost)?;
    let bad = |_| End::Lost("o endereço do central não serve".into());
    let mut request = format!("wss://{}/machines/v1/link", central.addr).into_client_request().map_err(|_| bad(()))?;
    let mut bearer: axum::http::HeaderValue = format!("Bearer {}", token.expose()).parse().map_err(|_| End::Lost("o token guardado não serve".into()))?;
    bearer.set_sensitive(true);
    request.headers_mut().insert(header::AUTHORIZATION, bearer);
    request.headers_mut().insert(header::SEC_WEBSOCKET_PROTOCOL, axum::http::HeaderValue::from_static(SUBPROTOCOL));
    let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    match tokio::time::timeout(STEP, tokio_tungstenite::client_async_with_config(request, tls, Some(config))).await {
        Ok(Ok((ws, _))) => Ok(ws),
        Ok(Err(WsError::Http(response))) if response.status() == StatusCode::UNAUTHORIZED => Err(End::Stop(Stopped::Refused)),
        Ok(Err(WsError::Http(response))) => Err(End::Lost(format!("o central respondeu {}", response.status()))),
        Ok(Err(_)) => Err(End::Lost("o central não abriu a ligação".into())),
        Err(_) => Err(End::Lost("o central não abriu a ligação a tempo".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_espera_varia_dentro_da_faixa() {
        let (min, max) = (Duration::from_secs(1), Duration::from_secs(30));
        for wait in [1, 2, 8, 30] {
            let wait = Duration::from_secs(wait);
            let waits: Vec<Duration> = (0..200).map(|_| vary(wait, min)).collect();
            assert!(waits.iter().all(|w| (min..=max).contains(w) && *w <= wait.max(min * 2)), "{wait:?}");
            assert!(waits.iter().any(|w| *w != waits[0]), "{wait:?} varia");
        }
    }
}
