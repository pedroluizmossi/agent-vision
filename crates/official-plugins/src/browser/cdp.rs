//! O fio até o navegador: o HTTP de `/json/*` e a conexão WebSocket com uma aba.
//!
//! - **Um comando que chegou a sair não é repetido** ([`Failure`]): sem a resposta, não dá para saber se a página já o recebeu, e
//!   repetir daria dois cliques ou digitaria duas vezes.
//! - **O endereço do WebSocket é montado aqui**, no mesmo host e porta do endpoint: o que o outro lado escreve em
//!   `webSocketDebuggerUrl` não escolhe com quem o daemon fala.
//! - **Diálogos da página** (`alert`, `confirm`) travam a aba até alguém responder: são respondidos aqui, e cancelados sem uma resposta
//!   combinada antes ([`Session::answer`]). O texto fica em [`Session::dialog`].

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use av_plugin_sdk::Error;
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
/// Prazo de um comando comum. A navegação tem o próprio.
pub(super) const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
/// Teto de uma resposta de `/json/*`, com os cabeçalhos.
const MAX_HTTP_BYTES: u64 = 4 << 20;

/// O `host:porta` do CDP e o começo do caminho, se houver: o do app desktop é um segredo, e por isso não sai em erro nem no `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Endpoint {
    authority: String,
    base: String,
}

impl Endpoint {
    pub(super) fn local(port: u16) -> Self {
        Self { authority: format!("127.0.0.1:{port}"), base: String::new() }
    }

    pub(super) fn is_loopback(&self) -> bool {
        self.authority.starts_with("127.0.0.1:")
    }

    /// Lê `http://host:porta`, com ou sem um caminho.
    pub(super) fn parse(raw: &str) -> Result<Self, Error> {
        let rest = raw.trim().strip_prefix("http://").ok_or_else(|| Error::new("a URL CDP precisa começar com http://"))?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.is_empty() || authority.chars().any(|c| c == '@' || c.is_whitespace() || c.is_control()) {
            return Err(Error::new("a URL CDP é inválida: use http://host:porta"));
        }
        let base = rest[authority.len()..].split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
        if !base.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_')) {
            return Err(Error::new("a URL CDP é inválida: use http://host:porta"));
        }
        let has_port = authority.rsplit_once(':').is_some_and(|(_, port)| port.parse::<u16>().is_ok());
        let authority = if has_port { authority.to_owned() } else { format!("{authority}:80") };
        Ok(Self { authority, base: base.to_owned() })
    }

    fn dial(&self) -> Result<TcpStream, Error> {
        let addresses = self.authority.to_socket_addrs().map_err(|e| Error::new(format!("endereço CDP inválido ({}): {e}", self.authority)))?;
        let mut why = "sem endereço".to_owned();
        for address in addresses {
            match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
                Ok(stream) => {
                    let _ = stream.set_read_timeout(Some(HTTP_TIMEOUT));
                    let _ = stream.set_write_timeout(Some(HTTP_TIMEOUT));
                    return Ok(stream);
                }
                Err(e) => why = e.to_string(),
            }
        }
        Err(Error::new(format!("não deu para falar com o navegador em {}: {why}", self.authority)))
    }

    /// Um pedido a `/json/*`. `path` é sempre montado pelo plugin, com ids que o próprio navegador listou.
    pub(super) fn request(&self, method: &str, path: &str) -> Result<String, Error> {
        let mut stream = self.dial()?;
        let failed = |e: std::io::Error| Error::new(format!("falha ao falar com o navegador em {}: {e}", self.authority));
        // Num texto só: em pedaços, cada um seria um pacote.
        let head = format!("{method} {}{path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n", self.base, self.authority);
        stream.write_all(head.as_bytes()).map_err(failed)?;
        let (status, body) = read_response(&mut BufReader::new(stream.take(MAX_HTTP_BYTES))).map_err(failed)?;
        let text = String::from_utf8_lossy(&body).into_owned();
        if !(200..300).contains(&status) {
            return Err(Error::new(format!("o navegador respondeu HTTP {status}: {}", text.trim().chars().take(200).collect::<String>())));
        }
        Ok(text)
    }

    pub(super) fn answers(&self) -> bool {
        self.request("GET", "/json/version").is_ok()
    }

    /// Ninguém escuta na porta: quem atendia ali fechou. Uma falha de outro tipo pode ser passageira.
    pub(super) fn refused(&self) -> bool {
        self.authority.to_socket_addrs().is_ok_and(|mut addresses| {
            addresses.all(|address| TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionRefused))
        })
    }

    pub(super) fn socket(&self, path: &str) -> Result<WebSocket<TcpStream>, Error> {
        let stream = self.dial()?;
        let (socket, _) = tungstenite::client(format!("ws://{}{}{path}", self.authority, self.base), stream)
            .map_err(|e| Error::new(format!("não deu para conectar à aba do navegador: {e}")))?;
        Ok(socket)
    }

    /// Pede ao navegador inteiro para fechar, pelo caminho do WebSocket dele.
    pub(super) fn close_browser(&self, path: &str) -> Result<(), Error> {
        let mut socket = self.socket(path)?;
        socket.send(Message::text(json!({ "id": 1, "method": "Browser.close" }).to_string())).map_err(|e| Error::new(e.to_string()))
    }
}

fn read_response(reader: &mut impl BufRead) -> std::io::Result<(u16, Vec<u8>)> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let status = line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let (mut length, mut chunked) = (None, false);
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        let header = line.to_ascii_lowercase();
        if let Some(value) = header.strip_prefix("content-length:") {
            length = value.trim().parse::<u64>().ok();
        } else if header.starts_with("transfer-encoding:") {
            chunked = header.contains("chunked");
        }
    }
    let mut body = Vec::new();
    if chunked {
        read_chunks(reader, &mut body)?;
    } else {
        // Sem reservar o tamanho anunciado: ele vem do outro lado.
        let wanted = length.unwrap_or(u64::MAX);
        reader.take(wanted).read_to_end(&mut body)?;
        if length.is_some_and(|length| (body.len() as u64) < length) {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
    }
    Ok((status, body))
}

fn read_chunks(reader: &mut impl BufRead, out: &mut Vec<u8>) -> std::io::Result<()> {
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let size = u64::from_str_radix(line.split(';').next().unwrap_or_default().trim(), 16).map_err(|_| std::io::ErrorKind::InvalidData)?;
        if size == 0 {
            return Ok(());
        }
        if reader.by_ref().take(size).read_to_end(out)? as u64 != size {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        reader.read_line(&mut String::new())?;
    }
}

/// Por que um comando não deu certo.
#[derive(Debug)]
pub(super) enum Failure {
    /// O comando não chegou a sair: dá para tentar de novo.
    Unsent(String),
    /// Saiu, e a conexão caiu antes da resposta.
    Lost(String),
    /// Saiu, e a resposta não veio no prazo.
    Late(String),
    /// O navegador respondeu com um erro.
    Refused(String),
}

impl Failure {
    pub(super) fn message(self) -> String {
        match self {
            Failure::Unsent(why) | Failure::Lost(why) | Failure::Late(why) | Failure::Refused(why) => why,
        }
    }
}

/// Uma mensagem do navegador. Um texto que a página cortou no meio de um emoji chega com meia letra (`\ud83d`), que o JSON do Rust
/// recusa: ela vira `\ufffd`, em vez de a resposta se perder e o comando parecer sem resposta.
pub(super) fn message(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok().or_else(|| serde_json::from_str(&whole_letters(text)).ok())
}

/// Troca por `\ufffd` as metades de um par substituto que ficaram sozinhas.
fn whole_letters(json: &str) -> String {
    let unit = |at: usize| json.get(at..at + 6)?.strip_prefix("\\u").and_then(|hex| u16::from_str_radix(hex, 16).ok());
    let (mut out, mut copied, mut at) = (String::with_capacity(json.len()), 0, 0);
    while let Some(next) = json.get(at..).and_then(|rest| rest.find('\\')) {
        at += next;
        match unit(at) {
            Some(0xD800..=0xDBFF) if matches!(unit(at + 6), Some(0xDC00..=0xDFFF)) => at += 12,
            Some(0xD800..=0xDFFF) => {
                out.push_str(&json[copied..at]);
                out.push_str("\\ufffd");
                at += 6;
                copied = at;
            }
            // Outro escape, como `\\` ou `\"`: os dois bytes dele vão juntos.
            _ => at += 2,
        }
    }
    out.push_str(&json[copied..]);
    out
}

/// A conexão com uma aba.
pub(super) struct Session {
    pub(super) tab: String,
    socket: WebSocket<TcpStream>,
    next_id: u64,
    /// O último diálogo que a página abriu, já respondido.
    pub(super) dialog: Option<Dialog>,
    /// Como responder ao próximo: aceitar ou não, e o texto de um `prompt`. Vale uma vez.
    pub(super) answer: Option<(bool, String)>,
    /// O que a página começou a arrastar, se o arrasto está sendo interceptado.
    pub(super) drag: Option<Value>,
}

pub(super) struct Dialog {
    pub(super) text: String,
    pub(super) accepted: bool,
}

impl Session {
    pub(super) fn connect(endpoint: &Endpoint, tab: &str) -> Result<Self, Error> {
        let socket = endpoint.socket(&format!("/devtools/page/{tab}"))?;
        let mut session = Self { tab: tab.to_owned(), socket, next_id: 1, dialog: None, answer: None, drag: None };
        // Sem isto a página não conta que abriu um diálogo.
        session.send("Page.enable", json!({}), COMMAND_TIMEOUT).map_err(|e| Error::new(e.message()))?;
        Ok(session)
    }

    fn write(&mut self, method: &str, params: &Value) -> Result<u64, tungstenite::Error> {
        let id = self.next_id;
        self.next_id += 1;
        self.socket.send(Message::text(json!({ "id": id, "method": method, "params": params }).to_string()))?;
        Ok(id)
    }

    pub(super) fn send(&mut self, method: &str, params: Value, limit: Duration) -> Result<Value, Failure> {
        let id = self.write(method, &params).map_err(|e| Failure::Unsent(format!("falha ao enviar {method} ao navegador: {e}")))?;
        let deadline = Instant::now() + limit;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let late = || Failure::Late(format!("a página não respondeu a {method} em {} s", limit.as_secs()));
            if left.is_zero() {
                return Err(late());
            }
            let _ = self.socket.get_ref().set_read_timeout(Some(left));
            let text = match self.socket.read() {
                Ok(Message::Text(text)) => text,
                Ok(Message::Close(_)) => return Err(Failure::Lost("a aba foi fechada".into())),
                // O ping é respondido pelo próprio tungstenite.
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Err(late()),
                Err(e) => return Err(Failure::Lost(format!("a conexão com a aba caiu: {e}"))),
            };
            let Some(message) = self::message(&text) else { continue };
            if message["method"] == "Page.javascriptDialogOpening" {
                let params = &message["params"];
                let text = params["message"].as_str().unwrap_or_default().chars().take(500).collect();
                // Sair da página é o que foi pedido; o resto fica com a resposta combinada, ou com a segura, que é cancelar.
                let (accepted, typed) = if params["type"] == "beforeunload" { (true, String::new()) } else { self.answer.take().unwrap_or_default() };
                self.dialog = Some(Dialog { text, accepted });
                let mut answer = json!({ "accept": accepted });
                if !typed.is_empty() {
                    answer["promptText"] = json!(typed);
                }
                self.write("Page.handleJavaScriptDialog", &answer).map_err(|e| Failure::Lost(e.to_string()))?;
                continue;
            }
            if message["method"] == "Input.dragIntercepted" {
                self.drag = Some(message["params"]["data"].clone());
                continue;
            }
            if message["id"] != id {
                continue;
            }
            return match message["error"]["message"].as_str() {
                Some(why) => Err(Failure::Refused(format!("{method}: {why}"))),
                None => Ok(message["result"].clone()),
            };
        }
    }
}

/// O número do último quadro, um só para todos os streams e capturas: o painel diz qual já tem, e um stream novo (outra aba, outro
/// tamanho) que recomeçasse do zero pareceria sempre mais velho.
static SEQ: AtomicU64 = AtomicU64::new(0);

pub(super) fn next_seq() -> u64 {
    SEQ.fetch_add(1, Ordering::SeqCst) + 1
}

pub(super) fn last_seq() -> u64 {
    SEQ.load(Ordering::SeqCst)
}

/// Um quadro JPEG recebido via `Page.startScreencast`.
#[derive(Debug, Clone)]
pub(super) struct ScreencastFrame {
    pub(super) seq: u64,
    pub(super) jpeg: String,
    pub(super) width: f64,
    pub(super) height: f64,
}

struct StreamShared {
    frame: Option<ScreencastFrame>,
    active: bool,
    last_poll: Instant,
}

/// Leitor dedicado de `Page.startScreencast` numa conexão CDP própria, sem travar a sessão de comandos.
#[derive(Clone)]
pub(super) struct Screencast {
    pub(super) tab: String,
    pub(super) size: (u32, u32),
    /// O último número antes deste stream: quem parou nele, ou antes, não tem nenhuma imagem daqui.
    pub(super) base: u64,
    stop: Arc<AtomicBool>,
    shared: Arc<(Mutex<StreamShared>, Condvar)>,
}

/// Encerra o screencast sozinho se o painel parar de pedir quadros (ex.: aba do app fechada).
const STREAM_IDLE: Duration = Duration::from_secs(10);
const STREAM_READ_TICK: Duration = Duration::from_millis(200);
/// A qualidade do JPEG, da melhor para a que cabe: um quadro acima do teto recomeça o stream na seguinte.
pub(super) const JPEG_QUALITIES: [u32; 3] = [65, 45, 30];

fn start_screencast(id: u64, quality: u32, (width, height): (u32, u32)) -> Message {
    let params = json!({ "format": "jpeg", "quality": quality, "maxWidth": width, "maxHeight": height, "everyNthFrame": 1 });
    Message::text(json!({ "id": id, "method": "Page.startScreencast", "params": params }).to_string())
}

impl Screencast {
    pub(super) fn start(endpoint: &Endpoint, tab: &str, max_width: u32, max_height: u32, max_image: usize) -> Result<Self, Error> {
        let mut socket = endpoint.socket(&format!("/devtools/page/{tab}"))?;
        let _ = socket.get_ref().set_read_timeout(Some(STREAM_READ_TICK));
        let _ = socket.get_ref().set_write_timeout(Some(HTTP_TIMEOUT));
        let base = last_seq();
        socket
            .send(start_screencast(1, JPEG_QUALITIES[0], (max_width, max_height)))
            .map_err(|e| Error::new(format!("não deu para iniciar screencast: {e}")))?;

        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new((Mutex::new(StreamShared { frame: None, active: true, last_poll: Instant::now() }), Condvar::new()));
        let stop_bg = Arc::clone(&stop);
        let shared_bg = Arc::clone(&shared);

        thread::Builder::new()
            .name("browser-screencast".into())
            .spawn(move || {
                let mut next_id: u64 = 2;
                let mut lower = JPEG_QUALITIES[1..].iter();
                loop {
                    let idle = shared_bg.0.lock().unwrap_or_else(|e| e.into_inner()).last_poll.elapsed() > STREAM_IDLE;
                    if stop_bg.load(Ordering::Relaxed) || idle {
                        let _ = socket.send(Message::text(json!({ "id": next_id, "method": "Page.stopScreencast", "params": {} }).to_string()));
                        break;
                    }
                    match socket.read() {
                        Ok(Message::Text(text)) => {
                            let Ok(msg) = serde_json::from_str::<Value>(&text) else { continue };
                            if msg["method"] != "Page.screencastFrame" {
                                continue;
                            }
                            let params = &msg["params"];
                            if let Some(session_id) = params["sessionId"].as_i64() {
                                let ack = json!({
                                    "id": next_id,
                                    "method": "Page.screencastFrameAck",
                                    "params": { "sessionId": session_id }
                                });
                                next_id += 1;
                                if socket.send(Message::text(ack.to_string())).is_err() {
                                    break;
                                }
                            }
                            let Some(data) = params["data"].as_str().filter(|d| !d.is_empty()) else { continue };
                            if data.len() > max_image {
                                // Descartar só este deixaria o painel parado na imagem de antes.
                                if let Some(quality) = lower.next() {
                                    let stop = Message::text(json!({ "id": next_id, "method": "Page.stopScreencast", "params": {} }).to_string());
                                    let start = start_screencast(next_id + 1, *quality, (max_width, max_height));
                                    next_id += 2;
                                    if socket.send(stop).and_then(|()| socket.send(start)).is_err() {
                                        break;
                                    }
                                }
                            } else {
                                let meta = &params["metadata"];
                                let width = meta["deviceWidth"].as_f64().filter(|n| *n > 0.0).unwrap_or(max_width as f64);
                                let height = meta["deviceHeight"].as_f64().filter(|n| *n > 0.0).unwrap_or(max_height as f64);
                                let mut guard = shared_bg.0.lock().unwrap_or_else(|e| e.into_inner());
                                guard.frame = Some(ScreencastFrame { seq: next_seq(), jpeg: data.to_owned(), width, height });
                                shared_bg.1.notify_all();
                            }
                        }
                        Ok(Message::Close(_)) => break,
                        Ok(_) => continue,
                        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                        Err(_) => break,
                    }
                }
                let mut guard = shared_bg.0.lock().unwrap_or_else(|e| e.into_inner());
                guard.active = false;
                shared_bg.1.notify_all();
            })
            .map_err(|e| Error::new(format!("não deu para abrir thread de screencast: {e}")))?;

        Ok(Self { tab: tab.to_owned(), size: (max_width, max_height), base, stop, shared })
    }

    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.shared.1.notify_all();
    }

    pub(super) fn is_active(&self) -> bool {
        !self.stop.load(Ordering::Relaxed) && self.shared.0.lock().unwrap_or_else(|e| e.into_inner()).active
    }

    pub(super) fn latest(&self) -> Option<ScreencastFrame> {
        let mut guard = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.last_poll = Instant::now();
        guard.frame.clone()
    }

    /// Espera um quadro com `seq > since` até o prazo (sem segurar nenhum lock do `Engine`).
    pub(super) fn wait_frame(&self, since: u64, timeout: Duration) -> (Option<ScreencastFrame>, bool) {
        let deadline = Instant::now() + timeout;
        let mut guard = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.last_poll = Instant::now();
        loop {
            if let Some(frame) = &guard.frame
                && frame.seq > since
            {
                return (Some(frame.clone()), guard.active);
            }
            if !guard.active {
                return (None, false);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return (None, guard.active);
            }
            let (next, _) = self.shared.1.wait_timeout(guard, left).unwrap_or_else(|e| e.into_inner());
            guard = next;
        }
    }
}

#[test]
fn le_a_resposta_com_tamanho_em_pedacos_e_sem_confiar_no_anuncio() {
    let read = |text: &str| read_response(&mut BufReader::new(text.as_bytes()));
    assert_eq!(read("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\noi!").unwrap(), (200, b"oi".to_vec()));
    assert_eq!(read("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n").unwrap().1, b"Wikipedia");
    assert!(read("HTTP/1.1 200 OK\r\nContent-Length: 99999999999999\r\n\r\noi").is_err(), "nada é reservado pelo tamanho anunciado");
    assert!(read("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffff\r\noi").is_err());
}

#[test]
fn o_endereco_cdp_so_aceita_http_e_um_host() {
    assert!(Endpoint::parse(" http://127.0.0.1:9222/ ").unwrap() == Endpoint::local(9222));
    for bad in ["https://a:1", "file:///x", "http://", "http://u:p@a:1", "http://a b:1", "http://a\r\nX: 1"] {
        assert!(Endpoint::parse(bad).is_err(), "{bad}");
    }
}
