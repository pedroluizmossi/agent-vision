//! O controle das abas pelo plugin Navegador: o mesmo formato do CDP de um Chrome (`/json/*` e um WebSocket por aba), só em
//! `127.0.0.1` e com o que o plugin usa.
//!
//! - **O caminho começa por um segredo** sorteado a cada abertura do app, que só a UI recebe e entrega ao daemon. Sem ele, 404.
//! - **Um pedido com `Origin` é recusado:** quem fala aqui é o daemon, nunca uma página.
//! - **Só os comandos de [`ALLOWED`] passam**, e `Page.navigate` só abre o que uma aba pode abrir. O CDP inteiro alcançaria outras
//!   páginas do mesmo processo, como a da UI.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Url};
use tauri_runtime_cef::{WebviewCefExt, allocate_devtools_message_id};
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::{Message, WebSocket};

use av_official_plugins::browser::{UNDO, device_size};

use super::focus::Quiet;
use super::{Browser, Origin, Tab, changed, command, may_open, open, window_of};

const ALLOWED: [&str; 31] = [
    "Page.enable", "Page.navigate", "Page.reload", "Page.getNavigationHistory", "Page.navigateToHistoryEntry",
    "Page.captureScreenshot", "Page.bringToFront", "Page.handleJavaScriptDialog", "Runtime.evaluate", "Emulation.setFocusEmulationEnabled",
    "Input.dispatchMouseEvent", "Input.dispatchKeyEvent", "Input.insertText",
    "Runtime.enable", "Runtime.disable", "Log.enable", "Log.disable", "Network.enable", "Network.disable",
    "Input.setInterceptDrags", "Input.dispatchDragEvent", "Network.getResponseBody", "Network.emulateNetworkConditions", "Emulation.setEmulatedMedia",
    "Emulation.setTouchEmulationEnabled", "Fetch.enable", "Fetch.disable", "Fetch.continueRequest", "Fetch.fulfillRequest", "Fetch.failRequest", "Page.stopLoading",
];
/// Desfeito com os de [`UNDO`] quando a conexão acaba. Aqui elas dividem a mesma escuta do CEF: sem isto, a aba ficaria sem rede, ou com
/// respostas de mentira, depois de o plugin cair.
const DRAGS: (&str, &str, &str) = ("Input.setInterceptDrags", "Input.setInterceptDrags", r#"{"enabled":false}"#);

/// Os avisos que o plugin lê. Os que trazem cookies (`Network.*ExtraInfo`) ficam de fora.
const EVENTS: [&str; 10] = [
    "Page.javascriptDialogOpening", "Runtime.consoleAPICalled", "Runtime.exceptionThrown", "Log.entryAdded",
    "Network.requestWillBeSent", "Network.responseReceived", "Network.loadingFailed",
    "Network.loadingFinished", "Fetch.requestPaused", "Input.dragIntercepted",
];
/// Duas por aba em uso (os comandos e a escuta), e os pedidos avulsos.
const MAX_CONNECTIONS: usize = 32;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// De quanto em quanto tempo a conexão olha os dois lados.
const TICK: Duration = Duration::from_millis(8);
const MAX_HEAD: usize = 8 * 1024;

pub(super) fn start(app: AppHandle) -> std::io::Result<String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let secret = av_core::secret::random_token();
    let endpoint = format!("http://{}/{secret}", listener.local_addr()?);
    let open = Arc::new(AtomicUsize::new(0));
    std::thread::Builder::new().name("browser-cdp".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                open.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let (app, secret, open) = (app.clone(), secret.clone(), open.clone());
            std::thread::spawn(move || {
                if let Err(e) = serve(&app, &secret, stream) {
                    tracing::debug!("controle do navegador: {e}");
                }
                open.fetch_sub(1, Ordering::SeqCst);
            });
        }
    })?;
    Ok(endpoint)
}

/// O caminho depois do segredo.
fn inside<'a>(path: &'a str, secret: &str) -> Option<&'a str> {
    let rest = path.strip_prefix('/')?;
    let (given, rest) = (rest.get(..secret.len())?, rest.get(secret.len()..)?);
    (!secret.is_empty() && av_core::secret::constant_time_eq(given, secret) && rest.starts_with('/')).then_some(rest)
}

/// O método e o caminho, sem tirar nada da conexão: o WebSocket lê o pedido inteiro de novo.
fn first_line(stream: &TcpStream) -> std::io::Result<(String, String)> {
    let mut head = [0; 1024];
    let deadline = std::time::Instant::now() + IO_TIMEOUT;
    loop {
        let n = stream.peek(&mut head)?;
        if let Some(end) = head[..n].windows(2).position(|w| w == b"\r\n") {
            let line = String::from_utf8_lossy(&head[..end]).into_owned();
            let mut words = line.split(' ');
            return Ok((words.next().unwrap_or_default().into(), words.next().unwrap_or_default().into()));
        }
        if n == 0 || n == head.len() || std::time::Instant::now() > deadline {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn serve(app: &AppHandle, secret: &str, stream: TcpStream) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    stream.set_read_timeout(Some(IO_TIMEOUT)).map_err(text)?;
    stream.set_write_timeout(Some(IO_TIMEOUT)).map_err(text)?;
    let (method, path) = first_line(&stream).map_err(text)?;
    let route = inside(&path, secret);
    let browser = app.state::<Browser>();
    if let Some(id) = route.and_then(|r| r.strip_prefix("/devtools/page/")) {
        let tab = browser.tab(id).ok_or("aba desconhecida")?;
        // O tipo do erro é do tungstenite.
        #[allow(clippy::result_large_err)]
        let check = |request: &Request, response: Response| {
            if request.headers().contains_key("origin") { Err(ErrorResponse::new(None)) } else { Ok(response) }
        };
        let socket = tungstenite::accept_hdr(stream, check).map_err(|e| e.to_string())?;
        return session(app, &tab, socket);
    }
    let mut reader = BufReader::new(stream.try_clone().map_err(text)?.take(MAX_HEAD as u64));
    let mut from_page = false;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).map_err(text)? == 0 || line.trim().is_empty() {
            break;
        }
        from_page |= line.to_ascii_lowercase().starts_with("origin:");
    }
    let (status, body) = match route.filter(|_| !from_page) {
        Some(route) => answer(app, &method, route),
        None => (404, json!({ "error": "não encontrado" })),
    };
    let body = body.to_string();
    let mut stream = stream;
    write!(stream, "HTTP/1.1 {status} -\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).map_err(text)
}

fn answer(app: &AppHandle, method: &str, route: &str) -> (u16, Value) {
    let browser = app.state::<Browser>();
    let item = |tab: super::TabState| json!({ "id": tab.id, "type": "page", "title": tab.title, "url": tab.url, "active": tab.active, "tasks": tab.tasks, "agent": tab.agent, "device": tab.device });
    let done = |result: Result<(), String>| match result {
        Ok(()) => {
            changed(app);
            (200, json!({}))
        }
        Err(why) => (404, json!({ "error": why })),
    };
    match (method, route) {
        ("GET", "/json/version") => (200, json!({ "Browser": "agent-vision" })),
        ("GET", "/json/list") => (200, browser.tabs(false).into_iter().map(item).collect()),
        // A aba nasce vazia; quem pediu navega depois.
        ("PUT", "/json/new?about:blank") => created(open(app, None, Origin::User)),
        ("PUT", "/json/new?about:blank&background") => created(open(app, None, Origin::Agent)),
        ("PUT", _) if route.starts_with("/json/task/") => match route["/json/task/".len()..].split_once('/') {
            Some((id, task)) if valid_task(task) => done(browser.assign(id, task)),
            _ => (404, json!({ "error": "não encontrado" })),
        },
        ("PUT", _) if route.starts_with("/json/device/") => match route["/json/device/".len()..].split_once('/').and_then(|(id, size)| Some((id, size_of(size)?))) {
            Some((id, size)) => done(browser.set_device(id, size)),
            None => (404, json!({ "error": "não encontrado" })),
        },
        ("GET", _) if route.starts_with("/json/close/") => done(browser.close(&route["/json/close/".len()..])),
        ("GET", _) if route.starts_with("/json/activate/") => done(browser.select(&route["/json/activate/".len()..])),
        _ => (404, json!({ "error": "não encontrado" })),
    }
}

fn created(result: Result<String, String>) -> (u16, Value) {
    match result {
        Ok(id) => (200, json!({ "id": id, "type": "page", "title": "", "url": "about:blank" })),
        Err(why) => (503, json!({ "error": why })),
    }
}

fn valid_task(task: &str) -> bool {
    !task.is_empty() && task.len() <= 64 && task.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// `390x844`, ou `auto` para o tamanho da janela. `None`: não é um tamanho.
fn size_of(text: &str) -> Option<Option<(u32, u32)>> {
    if text == "auto" {
        return Some(None);
    }
    let (width, height) = text.split_once('x')?;
    device_size(width.parse().ok()?, height.parse().ok()?).map(Some)
}

/// Por que um comando não passa.
fn refusal(method: &str, params: &Value) -> Option<&'static str> {
    if !ALLOWED.contains(&method) {
        return Some("comando não permitido");
    }
    let opens = || params["url"].as_str().and_then(|url| Url::parse(url).ok()).is_some_and(|url| may_open(&url));
    if method == "Page.navigate" && !opens() {
        return Some("este endereço não abre no navegador");
    }
    // Nada disto o plugin usa: mandar o pedido a outro endereço, ou parar na resposta, que mostra os cookies.
    let on_response = || params["patterns"].as_array().is_some_and(|list| list.iter().any(|p| !p["requestStage"].is_null() && p["requestStage"] != "Request"));
    let elsewhere = method == "Fetch.continueRequest" && !params["url"].is_null();
    (elsewhere || method == "Fetch.enable" && on_response()).then_some("este comando só passa sem trocar o endereço nem parar na resposta")
}

/// Liga a conexão à aba e a mantém desenhada enquanto durar.
fn session(app: &AppHandle, tab: &Tab, mut socket: WebSocket<TcpStream>) -> Result<(), String> {
    let browser = app.state::<Browser>();
    let (tx, rx) = channel();
    tab.listeners.lock().unwrap_or_else(|e| e.into_inner()).push(tx);
    browser.layout();
    let result = relay(&browser, tab, &mut socket, &rx);
    // O lado que envia sai da lista no próximo aviso da aba; sem ele, a aba volta a dormir agora.
    drop(rx);
    forget_closed(tab);
    browser.layout();
    let _ = socket.close(None);
    let _ = socket.flush();
    result
}

/// Uma mensagem vazia não chega a ninguém: só tira da lista quem já foi embora.
pub(super) fn forget_closed(tab: &Tab) {
    tab.listeners.lock().unwrap_or_else(|e| e.into_inner()).retain(|to| to.send(Vec::new()).is_ok());
}

fn relay(browser: &Browser, tab: &Tab, socket: &mut WebSocket<TcpStream>, rx: &Receiver<Vec<u8>>) -> Result<(), String> {
    socket.get_ref().set_read_timeout(Some(TICK)).map_err(|e| e.to_string())?;
    // O id de cada comando no CEF, e o que quem pediu espera de volta.
    let mut waiting: HashMap<i64, Value> = HashMap::new();
    // Todas as conexões ouvem a mesma aba, e cada uma só quer o que ligou: a dos comandos, que ninguém lê entre um e outro, encheria.
    let mut enabled: HashSet<String> = HashSet::new();
    // O que esta conexão ligou na aba, desfeito quando ela acabar, seja como for.
    let mut changes = Changes { webview: &tab.webview, made: Vec::new() };
    // O clique em curso, que não pode tirar o foco da janela do usuário.
    let mut window = None;
    let mut pressing: Option<(i64, Quiet)> = None;
    loop {
        match socket.read() {
            Ok(Message::Text(text)) => {
                let Ok(asked) = serde_json::from_str::<Value>(&text) else { continue };
                let method = asked["method"].as_str().unwrap_or_default();
                if let Some(why) = refusal(method, &asked["params"]) {
                    write(socket, &json!({ "id": asked["id"], "error": { "message": why } }))?;
                    continue;
                }
                changes.note(method);
                match method.split_once('.') {
                    // Este domínio não tem `enable`.
                    Some(("Input", "setInterceptDrags")) => drop(enabled.insert("Input".into())),
                    Some((domain, "enable")) => drop(enabled.insert(domain.to_owned())),
                    Some((domain, "disable")) => drop(enabled.remove(domain)),
                    _ => {}
                }
                let id = allocate_devtools_message_id().map_err(|e| e.to_string())?;
                waiting.insert(id.into(), asked["id"].clone());
                if method == "Input.dispatchMouseEvent" && asked["params"]["type"] == "mousePressed" {
                    let window = *window.get_or_insert_with(|| window_of(&tab.webview));
                    // O anterior acaba antes: o fim dele desfaria o aviso deste.
                    if let Some((_, quiet)) = pressing.take() {
                        quiet.end();
                    }
                    pressing = Quiet::start(window).map(|quiet| (id.into(), quiet));
                }
                let message = json!({ "id": id, "method": method, "params": on_drawing(method, asked["params"].clone(), browser.scale(&tab.id)) }).to_string();
                tab.webview.send_dev_tools_message(message.as_bytes()).map_err(|e| e.to_string())?;
            }
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => return Ok(()),
            Err(e) => return Err(e.to_string()),
        }
        loop {
            let message = match rx.try_recv() {
                Ok(message) => message,
                Err(TryRecvError::Empty) => break,
                // A aba fechou.
                Err(TryRecvError::Disconnected) => return Ok(()),
            };
            let Ok(mut message) = serde_json::from_slice::<Value>(&message) else { continue };
            if pressing.as_ref().is_some_and(|(id, _)| message["id"] == *id) {
                pressing = None;
            }
            if let Some(asked) = message["id"].as_i64().and_then(|id| waiting.remove(&id)) {
                message["id"] = asked;
            } else if !message["method"].as_str().is_some_and(|method| wants(&enabled, method)) {
                continue;
            }
            write(socket, &message)?;
        }
    }
}

struct Changes<'a> {
    webview: &'a tauri::Webview,
    made: Vec<&'static str>,
}

impl Changes<'_> {
    fn note(&mut self, method: &str) {
        if let Some((made, ..)) = UNDO.iter().chain([&DRAGS]).find(|(made, ..)| *made == method)
            && !self.made.contains(made)
        {
            self.made.push(made);
        }
    }
}

impl Drop for Changes<'_> {
    fn drop(&mut self) {
        for (made, method, params) in UNDO.into_iter().chain([DRAGS]) {
            if self.made.contains(&made) {
                let _ = command(self.webview, method, &serde_json::from_str(params).expect("texto fixo"));
            }
        }
    }
}

/// Numa aba com o desenho encolhido, o navegador conta o ponteiro no desenho, e quem pede, na página.
fn on_drawing(method: &str, mut params: Value, scale: f64) -> Value {
    if matches!(method, "Input.dispatchMouseEvent" | "Input.dispatchDragEvent") && scale != 1.0 {
        for side in ["x", "y"] {
            if let Some(at) = params[side].as_f64() {
                params[side] = json!(at * scale);
            }
        }
    }
    params
}

fn wants(enabled: &HashSet<String>, event: &str) -> bool {
    EVENTS.contains(&event) && event.split_once('.').is_some_and(|(domain, _)| enabled.contains(domain))
}

fn write(socket: &mut WebSocket<TcpStream>, message: &Value) -> Result<(), String> {
    socket.send(Message::text(message.to_string())).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sem_o_segredo_nada_responde() {
        assert_eq!(inside("/abc/json/list", "abc"), Some("/json/list"));
        for bad in ["/json/list", "/abd/json/list", "/abc", "/abcd/json/list", "abc/json", "/", ""] {
            assert_eq!(inside(bad, "abc"), None, "{bad}");
        }
        assert_eq!(inside("//json/list", ""), None);
    }

    #[test]
    fn cada_conexao_ouve_so_o_que_ligou_e_nunca_os_cookies() {
        let enabled = HashSet::from(["Page".to_owned(), "Network".to_owned()]);
        assert!(wants(&enabled, "Page.javascriptDialogOpening") && wants(&enabled, "Network.responseReceived"));
        assert!(!wants(&enabled, "Runtime.consoleAPICalled") && !wants(&enabled, "Network.requestWillBeSentExtraInfo"));
    }

    #[test]
    fn o_ponteiro_acompanha_o_desenho_encolhido() {
        let at = json!({ "type": "mouseWheel", "x": 100.0, "y": 50, "deltaY": 10 });
        assert_eq!(on_drawing("Input.dispatchMouseEvent", at.clone(), 0.5), json!({ "type": "mouseWheel", "x": 50.0, "y": 25.0, "deltaY": 10 }));
        assert_eq!(on_drawing("Input.dispatchMouseEvent", at.clone(), 1.0), at);
        assert_eq!(on_drawing("Runtime.evaluate", at.clone(), 0.5), at);
    }

    #[test]
    fn o_que_se_liga_tem_como_desfazer_so_com_comandos_permitidos() {
        for (made, undo, params) in UNDO.into_iter().chain([DRAGS]) {
            assert!(ALLOWED.contains(&made) && ALLOWED.contains(&undo), "{made}");
            assert!(serde_json::from_str::<Value>(params).unwrap().is_object());
        }
        // Ler o disco pelo navegador continua fora: o arquivo chega pelo daemon.
        assert!(!ALLOWED.iter().any(|method| method.starts_with("DOM.") || method.contains("Cookies") || method.starts_with("Target.")));
    }

    #[test]
    fn o_tamanho_de_tela_e_a_tarefa_vem_do_caminho_com_limites() {
        assert_eq!((size_of("390x844"), size_of("auto")), (Some(Some((390, 844))), Some(None)));
        for bad in ["", "390", "x", "1x1", "99999x800", "-5x800", "390x844x2"] {
            assert_eq!(size_of(bad), None, "{bad}");
        }
        assert!(valid_task("0abf3ed7-bfb6") && !valid_task("") && !valid_task("a/b") && !valid_task("a b"));
    }

    #[test]
    fn o_cdp_nao_alcanca_outras_paginas_nem_os_enderecos_do_app() {
        assert!(refusal("Runtime.evaluate", &json!({})).is_none());
        assert!(refusal("Fetch.enable", &json!({ "patterns": [{ "urlPattern": "*" }] })).is_none() && refusal("Fetch.continueRequest", &json!({ "requestId": "1" })).is_none());
        assert!(refusal("Page.navigate", &json!({ "url": "https://example.com" })).is_none());
        for (method, params) in [
            ("Target.getTargets", json!({})), ("Browser.close", json!({})), ("Network.getAllCookies", json!({})), ("", json!({})),
            ("Fetch.continueRequest", json!({ "requestId": "1", "url": "http://tauri.localhost/" })),
            ("Fetch.enable", json!({ "patterns": [{ "urlPattern": "*", "requestStage": "Response" }] })),
            ("Page.navigate", json!({ "url": "http://tauri.localhost/" })), ("Page.navigate", json!({ "url": "file:///etc/passwd" })), ("Page.navigate", json!({})),
        ] {
            assert!(refusal(method, &params).is_some(), "{method} {params}");
        }
    }
}
