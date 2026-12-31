//! O console e a rede de uma aba, para os agents, e as condições que eles simulam: uma conexão com uma thread que lê sem parar.
//!
//! - **Separada da conexão dos comandos:** os avisos de uma página movimentada encheriam uma conexão que ninguém lê entre um comando
//!   e outro.
//! - **A lista leva só o resumo** (texto, endereço, status), com teto. O detalhe de uma requisição sai um por vez, com o que parece
//!   credencial mascarado ([`super::mask`]), e o corpo da resposta é pedido ao navegador na hora.
//! - **O que é simulado vale enquanto esta conexão existir.** As respostas de mentira saem daqui: só os endereços pedidos param aqui.
//! - **Repõe o ponteiro do agent** ([`Monitor::keep`]) numa página que abriu depois do comando: um clique num link não espera por ela.
//! - **Começa no primeiro comando de um agent na aba.** O navegador conta de novo o console de antes; as requisições, não.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use av_plugin_sdk::Error;
use serde_json::{Value, json};
use tungstenite::Message;

use super::cdp::Endpoint;
use super::mask;

const DOMAINS: [&str; 3] = ["Runtime", "Log", "Network"];
const TICK: Duration = Duration::from_millis(50);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const READY_TIMEOUT: Duration = Duration::from_secs(1);
const ASK_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_ENTRIES: usize = 300;
const MAX_TEXT: usize = 1000;
const MAX_URL: usize = 500;
/// Até onde vai o corpo de uma requisição ou resposta no detalhe.
const MAX_BODY: usize = 20_000;
/// Uma requisição aberta há mais tempo que isto não segura a espera pela rede: é uma conexão que fica (long polling).
const STUCK: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Seen {
    pub(super) console: VecDeque<Value>,
    network: VecDeque<Request>,
    /// Quantas requisições já passaram: numera as próximas.
    count: u64,
    /// Quando a rede deu o último sinal.
    last: Option<Instant>,
}

struct Request {
    /// O id no navegador. Um redirecionamento o repete.
    id: String,
    shown: Value,
    sent: Value,
    received: Value,
    body: Option<String>,
    since: Instant,
    done: bool,
}

/// Uma resposta de mentira para os endereços que casam com `url` (`*` vale qualquer trecho).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Mock {
    pub(super) url: String,
    /// 0: a rede falha.
    pub(super) status: u16,
    pub(super) body: String,
    pub(super) mime: String,
}

type Answer = Result<Value, String>;
type Question = (String, Value, Sender<Answer>);

pub(super) struct Monitor {
    pub(super) tab: String,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    seen: Arc<Mutex<Seen>>,
    /// O script que uma página nova recebe.
    kept: Arc<Mutex<Option<String>>>,
    questions: Sender<Question>,
    mocks: Arc<Mutex<Vec<Mock>>>,
    /// O que está sendo simulado, como a ferramenta conta.
    pub(super) simulated: Value,
}

/// O que desfaz cada condição simulada. O app repete isto se a conexão cair sem se despedir (`browser/server.rs`).
pub const UNDO: [(&str, &str, &str); 4] = [
    ("Fetch.enable", "Fetch.disable", "{}"),
    ("Network.emulateNetworkConditions", "Network.emulateNetworkConditions", r#"{"offline":false,"latency":0,"downloadThroughput":-1,"uploadThroughput":-1}"#),
    ("Emulation.setEmulatedMedia", "Emulation.setEmulatedMedia", r#"{"features":[]}"#),
    ("Emulation.setTouchEmulationEnabled", "Emulation.setTouchEmulationEnabled", r#"{"enabled":false}"#),
];

/// Quando repor, contando da resposta da página: assim que há onde desenhar, e de novo se ela se montou depois.
const RESTORE: [Duration; 2] = [Duration::from_millis(250), Duration::from_millis(1200)];

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn cut(value: &Value, max: usize) -> String {
    value.as_str().unwrap_or_default().chars().take(max).collect()
}

fn push<T>(list: &mut VecDeque<T>, item: T) {
    if list.len() >= MAX_ENTRIES {
        list.pop_front();
    }
    list.push_back(item);
}

/// O que o console mostraria de um argumento.
fn argument(arg: &Value) -> String {
    // De um objeto, o navegador manda só o começo das propriedades.
    if let Some(properties) = arg["preview"]["properties"].as_array() {
        let list = arg["subtype"] == "array";
        let shown: Vec<_> = properties.iter().map(|p| {
            let value = p["value"].as_str().unwrap_or_default();
            if list { value.to_owned() } else { format!("{}: {value}", p["name"].as_str().unwrap_or_default()) }
        }).collect();
        let more = if arg["preview"]["overflow"] == true { ", …" } else { "" };
        let shown = shown.join(", ") + more;
        // Um erro também tem propriedades, e o que interessa é a descrição.
        if arg["subtype"] != "error" {
            return if list { format!("[{shown}]") } else { format!("{{{shown}}}") };
        }
    }
    match &arg["value"] {
        Value::String(text) => text.clone(),
        Value::Null => ["description", "unserializableValue", "type"].iter().find_map(|key| arg[*key].as_str()).unwrap_or("null").to_owned(),
        other => other.to_string(),
    }
}

impl Seen {
    fn log(&mut self, level: &str, text: &str, url: &Value, line: &Value) {
        let mut entry = json!({ "level": level, "text": text.chars().take(MAX_TEXT).collect::<String>() });
        let url = cut(url, MAX_URL);
        if !url.is_empty() {
            entry["url"] = json!(url);
        }
        if let Some(line) = line.as_u64() {
            // O CDP conta do zero; o editor, do um.
            entry["line"] = json!(line + 1);
        }
        push(&mut self.console, entry);
    }

    fn request(&mut self, id: &Value) -> Option<&mut Request> {
        let id = id.as_str()?;
        self.last = Some(Instant::now());
        self.network.iter_mut().rev().find(|request| request.id == id)
    }

    /// Um aviso do navegador.
    pub(super) fn read(&mut self, message: &Value) {
        let params = &message["params"];
        match message["method"].as_str().unwrap_or_default() {
            "Runtime.consoleAPICalled" => {
                let level = match params["type"].as_str().unwrap_or("log") {
                    "error" | "assert" => "error",
                    "warning" => "warning",
                    "debug" => "debug",
                    "info" => "info",
                    _ => "log",
                };
                let text = params["args"].as_array().map(|args| args.iter().map(argument).collect::<Vec<_>>().join(" ")).unwrap_or_default();
                let at = &params["stackTrace"]["callFrames"][0];
                self.log(level, &text, &at["url"], &at["lineNumber"]);
            }
            "Runtime.exceptionThrown" => {
                let details = &params["exceptionDetails"];
                let text = details["exception"]["description"].as_str().or_else(|| details["text"].as_str()).unwrap_or("erro no JavaScript");
                self.log("error", text, &details["url"], &details["lineNumber"]);
            }
            "Log.entryAdded" => {
                let entry = &params["entry"];
                let level = match entry["level"].as_str().unwrap_or("info") {
                    "error" => "error",
                    "warning" => "warning",
                    "verbose" => "debug",
                    _ => "info",
                };
                self.log(level, entry["text"].as_str().unwrap_or_default(), &entry["url"], &entry["lineNumber"]);
            }
            "Network.requestWillBeSent" => {
                // O redirecionamento repete o id: a primeira parte termina aqui.
                if let Some(status) = params["redirectResponse"]["status"].as_u64()
                    && let Some(request) = self.request(&params["requestId"])
                {
                    request.shown["status"] = json!(status);
                    request.received = params["redirectResponse"]["headers"].clone();
                    request.done = true;
                }
                self.last = Some(Instant::now());
                self.count += 1;
                let asked = &params["request"];
                let shown = json!({
                    "id": format!("r{}", self.count), "method": cut(&asked["method"], 20), "url": mask::url(&cut(&asked["url"], MAX_URL)), "type": cut(&params["type"], 40),
                });
                push(&mut self.network, Request {
                    id: params["requestId"].as_str().unwrap_or_default().to_owned(),
                    shown, sent: asked["headers"].clone(), received: Value::Null,
                    body: asked["postData"].as_str().map(|body| mask::text(body).chars().take(MAX_BODY).collect()),
                    since: Instant::now(), done: false,
                });
            }
            "Network.responseReceived" => {
                let response = &params["response"];
                if let Some(request) = self.request(&params["requestId"]) {
                    request.shown["status"] = response["status"].clone();
                    request.shown["mime"] = json!(cut(&response["mimeType"], 80));
                    request.received = response["headers"].clone();
                }
            }
            "Network.loadingFinished" => {
                if let Some(request) = self.request(&params["requestId"]) {
                    request.done = true;
                    request.shown["ms"] = json!(request.since.elapsed().as_millis() as u64);
                }
            }
            "Network.loadingFailed" => {
                let why = cut(&params["errorText"], 200);
                let canceled = params["canceled"] == true;
                if let Some(request) = self.request(&params["requestId"]) {
                    request.done = true;
                    request.shown["error"] = json!(why);
                    if canceled {
                        request.shown["canceled"] = json!(true);
                    }
                }
            }
            _ => {}
        }
    }

    /// As requisições, da mais antiga para a mais nova. `failed`: sem resposta ou com status de erro.
    pub(super) fn requests(&self, failed: bool) -> Vec<Value> {
        let bad = |entry: &Value| entry["error"].is_string() && entry["canceled"] != true || entry["status"].as_u64().is_some_and(|status| status >= 400);
        self.network.iter().map(|request| &request.shown).filter(|entry| !failed || bad(entry)).cloned().collect()
    }

    /// O detalhe de uma requisição, sem o corpo da resposta, e o id dela no navegador.
    pub(super) fn detail(&self, id: &str) -> Option<(String, Value)> {
        let request = self.network.iter().find(|request| request.shown["id"] == id)?;
        let mut out = request.shown.clone();
        out["request_headers"] = mask::headers(&request.sent);
        out["response_headers"] = mask::headers(&request.received);
        if let Some(body) = &request.body {
            out["request_body"] = json!(body);
        }
        Some((request.id.clone(), out))
    }

    /// A rede parou há pelo menos `quiet`?
    pub(super) fn idle(&self, quiet: Duration) -> bool {
        let stays = |request: &Request| matches!(request.shown["type"].as_str(), Some("EventSource" | "WebSocket" | "Ping" | "Media"));
        let open = self.network.iter().any(|request| !request.done && !stays(request) && request.since.elapsed() < STUCK);
        !open && self.last.is_none_or(|last| last.elapsed() >= quiet)
    }
}

/// O corpo de uma resposta, como o agent o lê.
pub(super) fn body_of(answer: &Value) -> Value {
    let body = answer["body"].as_str().unwrap_or_default();
    if answer["base64Encoded"] == true {
        return json!(format!("(binário, {} KB)", body.len() * 3 / 4 / 1024));
    }
    // Cortado antes, um JSON deixaria de ser um, e as credenciais dele sairiam como texto.
    let body = mask::text(body);
    let text: String = body.chars().take(MAX_BODY).collect();
    json!(if text.len() < body.len() { format!("{text}\n… (cortado em {MAX_BODY} caracteres)") } else { text })
}

/// `*` vale qualquer trecho, como no navegador.
fn matches(pattern: &str, url: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(mut rest) = url.strip_prefix(parts.next().unwrap_or_default()) else { return false };
    let mut parts = parts.peekable();
    if parts.peek().is_none() {
        return rest.is_empty();
    }
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return rest.ends_with(part);
        }
        let Some(at) = rest.find(part) else { return false };
        rest = &rest[at + part.len()..];
    }
    true
}

/// O comando que responde a uma requisição parada.
fn answer_for(params: &Value, mocks: &[Mock]) -> (&'static str, Value) {
    let id = &params["requestId"];
    let request = &params["request"];
    let Some(mock) = mocks.iter().find(|mock| matches(&mock.url, request["url"].as_str().unwrap_or_default())) else {
        return ("Fetch.continueRequest", json!({ "requestId": id }));
    };
    if mock.status == 0 {
        return ("Fetch.failRequest", json!({ "requestId": id, "errorReason": "ConnectionFailed" }));
    }
    let origin = ["Origin", "origin"].iter().find_map(|name| request["headers"][*name].as_str()).unwrap_or("*");
    // De outra origem, a página só lê a resposta com a permissão que o servidor de verdade daria.
    let headers = [
        ("Content-Type", mock.mime.as_str()), ("Access-Control-Allow-Origin", origin), ("Access-Control-Allow-Credentials", "true"),
        ("Access-Control-Allow-Headers", "authorization, content-type, x-requested-with, *"), ("Access-Control-Allow-Methods", "GET, POST, PUT, PATCH, DELETE, OPTIONS"),
    ];
    let preflight = request["method"] == "OPTIONS";
    ("Fetch.fulfillRequest", json!({
        "requestId": id,
        "responseCode": if preflight { 204 } else { mock.status },
        "responseHeaders": headers.map(|(name, value)| json!({ "name": name, "value": value })),
        "body": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, if preflight { "" } else { &mock.body }),
    }))
}

impl Monitor {
    pub(super) fn start(endpoint: &Endpoint, tab: &str) -> Result<Self, Error> {
        let mut socket = endpoint.socket(&format!("/devtools/page/{tab}"))?;
        let _ = socket.get_ref().set_read_timeout(Some(TICK));
        let _ = socket.get_ref().set_write_timeout(Some(WRITE_TIMEOUT));
        let command = |id: usize, domain: &str, action: &str| Message::text(json!({ "id": id, "method": format!("{domain}.{action}"), "params": {} }).to_string());
        for (at, domain) in DOMAINS.iter().enumerate() {
            socket.send(command(at + 1, domain, "enable")).map_err(|e| Error::new(format!("não deu para escutar a aba: {e}")))?;
        }
        let mut first = Seen::default();
        // A escuta vale a partir da resposta: sem esperar, as primeiras requisições de uma navegação ficariam de fora.
        let deadline = Instant::now() + READY_TIMEOUT;
        while Instant::now() < deadline {
            let text = match socket.read() {
                Ok(Message::Text(text)) => text,
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                Err(e) => return Err(Error::new(format!("não deu para escutar a aba: {e}"))),
            };
            let Ok(message) = serde_json::from_str::<Value>(&text) else { continue };
            if message["id"] == DOMAINS.len() {
                break;
            }
            first.read(&message);
        }
        let (questions, asked): (Sender<Question>, Receiver<Question>) = channel();
        let monitor = Self { tab: tab.to_owned(), stop: Arc::default(), alive: Arc::new(AtomicBool::new(true)), seen: Arc::new(Mutex::new(first)), kept: Arc::default(), questions, mocks: Arc::default(), simulated: json!({}) };
        let (stop, alive, seen, kept) = (monitor.stop.clone(), monitor.alive.clone(), monitor.seen.clone(), monitor.kept.clone());
        let mocks = monitor.mocks.clone();
        thread::Builder::new()
            .name("browser-monitor".into())
            .spawn(move || {
                let mut due: Vec<Instant> = Vec::new();
                let mut next_id: u64 = 100;
                let mut waiting: HashMap<u64, Sender<Answer>> = HashMap::new();
                let mut changes: Vec<(&str, &str, &str)> = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    while let Ok((method, params, back)) = asked.try_recv() {
                        next_id += 1;
                        if let Some(undo) = UNDO.iter().find(|(made, ..)| *made == method)
                            && !changes.contains(undo)
                        {
                            changes.push(*undo);
                        }
                        match socket.send(Message::text(json!({ "id": next_id, "method": method, "params": params }).to_string())) {
                            Ok(()) => drop(waiting.insert(next_id, back)),
                            Err(e) => drop(back.send(Err(e.to_string()))),
                        }
                    }
                    if due.first().is_some_and(|at| Instant::now() >= *at) {
                        due.remove(0);
                        let script = kept.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        if let Some(script) = script {
                            next_id += 1;
                            let _ = socket.send(Message::text(json!({ "id": next_id, "method": "Runtime.evaluate", "params": { "expression": script } }).to_string()));
                        }
                    }
                    match socket.read() {
                        Ok(Message::Text(text)) => {
                            if let Ok(message) = serde_json::from_str::<Value>(&text) {
                                if let Some(back) = message["id"].as_u64().and_then(|id| waiting.remove(&id)) {
                                    let _ = back.send(match message["error"]["message"].as_str() {
                                        Some(why) => Err(why.to_owned()),
                                        None => Ok(message["result"].clone()),
                                    });
                                    continue;
                                }
                                if message["method"] == "Fetch.requestPaused" {
                                    let (method, params) = answer_for(&message["params"], &mocks.lock().unwrap_or_else(|e| e.into_inner()));
                                    next_id += 1;
                                    let _ = socket.send(Message::text(json!({ "id": next_id, "method": method, "params": params }).to_string()));
                                    continue;
                                }
                                if message["method"] == "Network.responseReceived" && message["params"]["type"] == "Document" {
                                    due = RESTORE.map(|after| Instant::now() + after).into();
                                }
                                seen.lock().unwrap_or_else(|e| e.into_inner()).read(&message);
                            }
                        }
                        Ok(Message::Close(_)) => break,
                        Ok(_) => {}
                        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                        Err(_) => break,
                    }
                }
                // Antes de desligar a escuta: com a rede desligada, o navegador continuaria dizendo à página que ela está sem conexão.
                for (at, (_, method, params)) in changes.iter().enumerate() {
                    let params: Value = serde_json::from_str(params).expect("texto fixo");
                    let _ = socket.send(Message::text(json!({ "id": at + 20, "method": method, "params": params }).to_string()));
                }
                // Nas abas do app a escuta é da aba, não desta conexão: sem desligar, a próxima não receberia o console de antes.
                for (at, domain) in DOMAINS.iter().enumerate() {
                    let _ = socket.send(command(at + 10, domain, "disable"));
                }
                let _ = socket.close(None);
                alive.store(false, Ordering::Relaxed);
            })
            .map_err(|e| Error::new(format!("não deu para escutar a aba: {e}")))?;
        Ok(monitor)
    }

    /// Um comando por esta conexão: o que ela liga acaba com ela, e só ela lê o corpo das respostas que viu.
    pub(super) fn ask(&self, method: &str, params: Value) -> Result<Value, Error> {
        let (back, answer) = channel();
        let gone = || Error::new("a escuta da aba caiu: tente de novo");
        self.questions.send((method.to_owned(), params, back)).map_err(|_| gone())?;
        answer.recv_timeout(ASK_TIMEOUT).map_err(|_| gone())?.map_err(|why| Error::new(format!("{method}: {why}")))
    }

    /// As respostas de mentira passam a ser estas.
    pub(super) fn mock(&self, mocks: Vec<Mock>) -> Result<(), Error> {
        let patterns: Vec<Value> = mocks.iter().map(|mock| json!({ "urlPattern": mock.url })).collect();
        *self.mocks.lock().unwrap_or_else(|e| e.into_inner()) = mocks;
        if patterns.is_empty() { self.ask("Fetch.disable", json!({})) } else { self.ask("Fetch.enable", json!({ "patterns": patterns })) }.map(drop)
    }

    pub(super) fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    pub(super) fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// O que uma página nova deve rodar. O próximo comando troca.
    pub(super) fn keep(&self, script: String) {
        *self.kept.lock().unwrap_or_else(|e| e.into_inner()) = Some(script);
    }

    pub(super) fn forget_kept(&self) {
        *self.kept.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Uma página nova começa sem o que a anterior disse.
    pub(super) fn clear(&self) {
        *self.seen() = Seen::default();
    }
}

#[test]
fn o_resumo_junta_os_avisos_de_cada_requisicao_e_deixa_os_cabecalhos_de_fora() {
    let mut seen = Seen::default();
    let sent = |id: &str, url: &str| json!({ "method": "Network.requestWillBeSent", "params": { "requestId": id, "type": "Fetch", "request": { "method": "POST", "url": url, "headers": { "Authorization": "segredo" }, "postData": "senha" } } });
    seen.read(&sent("1", "http://a/ok"));
    seen.read(&sent("2", "http://a/quebrou"));
    seen.read(&sent("3", "http://a/fora"));
    seen.read(&sent("4", "http://a/desistiu"));
    seen.read(&json!({ "method": "Network.responseReceived", "params": { "requestId": "1", "response": { "status": 200, "mimeType": "text/html" } } }));
    seen.read(&json!({ "method": "Network.responseReceived", "params": { "requestId": "2", "response": { "status": 500 } } }));
    seen.read(&json!({ "method": "Network.loadingFailed", "params": { "requestId": "3", "errorText": "net::ERR_FAILED" } }));
    seen.read(&json!({ "method": "Network.loadingFailed", "params": { "requestId": "4", "errorText": "net::ERR_ABORTED", "canceled": true } }));
    let failed = seen.requests(true);
    assert_eq!(failed.iter().map(|r| r["url"].as_str().unwrap()).collect::<Vec<_>>(), ["http://a/quebrou", "http://a/fora"]);
    let all = json!(seen.requests(false)).to_string();
    assert!(!all.contains("segredo") && !all.contains("senha"), "{all}");
    let (id, detail) = seen.detail("r2").unwrap();
    assert_eq!((id.as_str(), &detail["request_body"], &detail["request_headers"]["Authorization"]), ("2", &json!("senha"), &json!(mask::HIDDEN)));
    assert!(seen.detail("r9").is_none());
}

#[test]
fn o_console_vira_texto_e_tem_teto() {
    let mut seen = Seen::default();
    seen.read(&json!({ "method": "Runtime.consoleAPICalled", "params": { "type": "warning", "args": [{ "type": "string", "value": "oi" }, { "type": "number", "value": 3 }, { "type": "undefined" }, { "type": "object", "description": "Object" }, { "type": "object", "preview": { "overflow": true, "properties": [{ "name": "a", "value": "1" }] } }], "stackTrace": { "callFrames": [{ "url": "http://a/x.js", "lineNumber": 4 }] } } }));
    assert_eq!(seen.console[0], json!({ "level": "warning", "text": "oi 3 undefined Object {a: 1, …}", "url": "http://a/x.js", "line": 5 }));
    for _ in 0..MAX_ENTRIES + 5 {
        seen.read(&json!({ "method": "Runtime.exceptionThrown", "params": { "exceptionDetails": { "text": "Uncaught", "exception": { "description": "x".repeat(5000) } } } }));
    }
    assert_eq!((seen.console.len(), seen.console[0]["text"].as_str().unwrap().len()), (MAX_ENTRIES, MAX_TEXT));
}

#[test]
fn a_rede_so_para_quando_nada_que_termina_esta_aberto() {
    let mut seen = Seen::default();
    assert!(seen.idle(Duration::ZERO), "uma página sem requisição está parada");
    let sent = |id: &str, kind: &str| json!({ "method": "Network.requestWillBeSent", "params": { "requestId": id, "type": kind, "request": { "method": "GET", "url": "http://a/" } } });
    seen.read(&sent("1", "Fetch"));
    seen.read(&sent("2", "EventSource"));
    assert!(!seen.idle(Duration::ZERO));
    seen.read(&json!({ "method": "Network.loadingFinished", "params": { "requestId": "1" } }));
    assert!(seen.idle(Duration::ZERO) && !seen.idle(Duration::from_secs(5)));
}

#[test]
fn a_resposta_de_mentira_so_vale_para_o_endereco_pedido() {
    for (pattern, url, hit) in [("*/api/*", "http://a/api/x", true), ("*/api/x", "http://a/api/x?1", false), ("http://a/x", "http://a/x", true), ("*b*c", "abxbc", true), ("a*", "ba", false), ("*", "", true)] {
        assert_eq!(matches(pattern, url), hit, "{pattern} {url}");
    }
    let mocks = [Mock { url: "*/api/*".into(), status: 500, body: "{}".into(), mime: "application/json".into() }, Mock { url: "*/fora".into(), status: 0, body: String::new(), mime: String::new() }];
    let paused = |url: &str, method: &str| json!({ "requestId": "1", "request": { "url": url, "method": method, "headers": { "Origin": "http://b" } } });
    let (method, params) = answer_for(&paused("http://a/api/x", "GET"), &mocks);
    assert_eq!((method, &params["responseCode"], &params["body"], &params["responseHeaders"][1]["value"]), ("Fetch.fulfillRequest", &json!(500), &json!("e30="), &json!("http://b")));
    assert_eq!(answer_for(&paused("http://a/api/x", "OPTIONS"), &mocks).1["responseCode"], 204);
    assert_eq!(answer_for(&paused("http://a/fora", "GET"), &mocks).0, "Fetch.failRequest");
    assert_eq!(answer_for(&paused("http://a/outra", "GET"), &mocks).0, "Fetch.continueRequest");
}

#[test]
fn o_corpo_grande_sai_cortado_e_ainda_mascarado() {
    let body = json!({ "access_token": "segredo", "itens": "x".repeat(MAX_BODY) }).to_string();
    let shown = body_of(&json!({ "body": body }));
    let shown = shown.as_str().unwrap();
    assert!(!shown.contains("segredo") && shown.contains(mask::HIDDEN) && shown.contains("cortado em"), "{}", &shown[..80]);
    let mut seen = Seen::default();
    seen.read(&json!({ "method": "Network.requestWillBeSent", "params": { "requestId": "1", "request": { "method": "POST", "url": "http://a", "headers": {}, "postData": body } } }));
    let sent = seen.detail("r1").unwrap().1["request_body"].as_str().unwrap().to_owned();
    assert!(!sent.contains("segredo") && sent.contains(mask::HIDDEN), "{}", &sent[..80]);
}
