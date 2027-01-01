//! O plugin inteiro contra um navegador falso, que fala o HTTP e o WebSocket do CDP e anota o que recebeu.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use tungstenite::Message;

use super::*;
use crate::testing::ask_configured;

/// O que o navegador responde a um comando.
enum Reply {
    Result(Value),
    Error(&'static str),
    /// Avisa de um diálogo e só responde depois de ele ser dispensado.
    Dialog(&'static str),
    /// Fecha a conexão sem responder.
    Drop,
    /// Responde e manda um quadro do screencast.
    Frame(String),
    /// O `result` escrito à mão, como o Chrome o manda, quando um `Value` não o representa.
    Raw(&'static str),
}

struct Fake {
    url: String,
    /// Os comandos e os pedidos HTTP, na ordem.
    seen: Arc<Mutex<Vec<(String, Value)>>>,
    state: Arc<State>,
}

struct State {
    tabs: Mutex<Vec<Value>>,
    /// Aceita a conexão e desliga sem responder, como o app com todas as vagas ocupadas.
    down: AtomicBool,
}

impl Fake {
    fn start(reply: impl Fn(&str, &Value) -> Option<Reply> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/segredo", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let tab = json!({ "id": "ABC-1", "type": "page", "title": "Teste", "url": "https://a.com/" });
        let state = Arc::new(State { tabs: Mutex::new(vec![tab]), down: AtomicBool::new(false) });
        let (log, reply, shared) = (seen.clone(), Arc::new(reply), state.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (log, reply, state) = (log.clone(), reply.clone(), shared.clone());
                if !state.down.load(Ordering::SeqCst) {
                    thread::spawn(move || serve(stream, &log, &state, &*reply));
                }
            }
        });
        Self { url, seen, state }
    }

    fn count(&self, method: &str) -> usize {
        self.seen.lock().unwrap().iter().filter(|(name, _)| name == method).count()
    }

    fn params(&self, method: &str) -> Vec<Value> {
        self.seen.lock().unwrap().iter().filter(|(name, _)| name == method).map(|(_, params)| params.clone()).collect()
    }

    /// Chama as ferramentas numa sessão ligada a este navegador.
    fn call(&self, calls: &[(&str, Value)]) -> Vec<Value> {
        let asked: Vec<_> = calls.iter().map(|(name, arguments)| ("tools/call", json!({ "name": name, "arguments": arguments }))).collect();
        ask_configured(&OFFICIAL, json!({ "cdp_url": self.url }), &asked, |method, _| panic!("o navegador é de fora: {method}"))
    }
}

fn serve(mut stream: TcpStream, log: &Mutex<Vec<(String, Value)>>, state: &State, reply: &(dyn Fn(&str, &Value) -> Option<Reply> + Send + Sync)) {
    let mut head = [0; 2048];
    let head = loop {
        let n = stream.peek(&mut head).unwrap();
        let text = String::from_utf8_lossy(&head[..n]).into_owned();
        if n == 0 || text.contains("\r\n\r\n") {
            break text;
        }
    };
    let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
    if path.is_empty() {
        return;
    }
    // O navegador próprio não tem caminho; o endpoint de fora e o do app têm.
    let path = path.strip_prefix("/segredo").unwrap_or(&path);
    if !path.starts_with("/devtools/") {
        let _ = stream.read(&mut [0; 2048]);
        log.lock().unwrap().push((path.to_owned(), Value::Null));
        let mut tabs = state.tabs.lock().unwrap();
        let body = match path {
            "/json/list" => [json!({ "id": "../fora", "type": "page" }), json!({ "id": "W", "type": "worker" })].into_iter().chain(tabs.iter().cloned()).collect(),
            "/json/new?about:blank" => {
                let tab = json!({ "id": format!("NOVA-{}", tabs.len()), "type": "page", "title": "", "url": "about:blank" });
                tabs.insert(0, tab.clone());
                tab
            }
            // Como o app: a aba de uma tarefa nasce atrás, e é ele quem guarda de quem ela é.
            "/json/new?about:blank&background" => {
                let tab = json!({ "id": format!("NOVA-{}", tabs.len()), "type": "page", "title": "", "url": "about:blank", "active": false, "agent": true, "tasks": [] });
                tabs.push(tab.clone());
                tab
            }
            _ => {
                if let Some((id, task)) = path.strip_prefix("/json/task/").and_then(|rest| rest.split_once('/')) {
                    for tab in tabs.iter_mut() {
                        tab["tasks"] = if tab["id"] == id { json!([task]) } else { json!([]) };
                    }
                }
                if let Some(id) = path.strip_prefix("/json/close/") {
                    tabs.retain(|tab| tab["id"] != id);
                }
                json!({})
            }
        }.to_string();
        drop(tabs);
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        return;
    }
    let mut socket = tungstenite::accept(stream).unwrap();
    let mut held = None;
    while let Ok(message) = socket.read() {
        let Message::Text(text) = message else { continue };
        let asked: Value = serde_json::from_str(&text).unwrap();
        let method = asked["method"].as_str().unwrap().to_owned();
        log.lock().unwrap().push((method.clone(), asked["params"].clone()));
        let mut send = |value: Value| socket.send(Message::text(value.to_string())).unwrap();
        if method == "Page.handleJavaScriptDialog" {
            if let Some(id) = held.take() {
                send(json!({ "id": id, "result": {} }));
            }
            continue;
        }
        match reply(&method, &asked["params"]).unwrap_or_else(|| Reply::Result(usual(&method, &asked["params"]))) {
            Reply::Result(result) => send(json!({ "id": asked["id"], "result": result })),
            Reply::Error(why) => send(json!({ "id": asked["id"], "error": { "message": why } })),
            Reply::Dialog(message) => {
                send(json!({ "method": "Page.javascriptDialogOpening", "params": { "type": "confirm", "message": message } }));
                held = Some(asked["id"].clone());
            }
            Reply::Drop => return,
            Reply::Frame(data) => {
                send(json!({ "id": asked["id"], "result": {} }));
                send(json!({ "method": "Page.screencastFrame", "params": { "data": data, "sessionId": 1, "metadata": { "deviceWidth": 700, "deviceHeight": 400 } } }));
            }
            Reply::Raw(result) => socket.send(Message::text(format!(r#"{{"id":{},"result":{result}}}"#, asked["id"]))).unwrap(),
        }
    }
}

fn usual(method: &str, params: &Value) -> Value {
    match method {
        "Runtime.evaluate" if params["expression"] == "[innerWidth, innerHeight]" => json!({ "result": { "value": [900, 500] } }),
        "Runtime.evaluate" => json!({ "result": { "value": "complete" } }),
        "Page.captureScreenshot" => json!({ "data": "AAAA" }),
        _ => json!({}),
    }
}

fn text(reply: &Value) -> &str {
    reply["content"][0]["text"].as_str().unwrap_or_default()
}

#[test]
fn um_clique_que_saiu_nunca_se_repete() {
    let fake = Fake::start(|method, params| (method == "Input.dispatchMouseEvent" && params["type"] == "mousePressed").then_some(Reply::Drop));
    let replies = fake.call(&[("click", json!({ "x": 1, "y": 2 })), ("tabs", json!({}))]);
    assert_eq!(replies[0]["isError"], true, "{}", replies[0]);
    let pressed = fake.params("Input.dispatchMouseEvent").iter().filter(|p| p["type"] == "mousePressed").count();
    assert_eq!(pressed, 1);
    assert_eq!(replies[1]["isError"], false, "a sessão seguinte funciona");
}

#[test]
fn a_leitura_volta_a_tentar_quando_a_conexao_caiu() {
    let drops = AtomicBool::new(true);
    let fake = Fake::start(move |method, _| (method == "Page.captureScreenshot" && drops.swap(false, Ordering::SeqCst)).then_some(Reply::Drop));
    let replies = fake.call(&[("scroll", json!({ "direction": "down" })), ("screenshot", json!({}))]);
    assert_eq!(replies[1]["isError"], false, "{}", replies[1]);
    assert_eq!(fake.count("Page.captureScreenshot"), 2);
    assert_eq!(fake.params("Input.dispatchMouseEvent")[0]["x"], 450.0, "rola no meio da área de verdade");
}

#[test]
fn um_dialogo_da_pagina_e_dispensado_e_contado_ao_agent() {
    let fake = Fake::start(|method, params| (params["type"] == "mouseReleased" && method == "Input.dispatchMouseEvent").then_some(Reply::Dialog("Apagar tudo?")));
    let reply = fake.call(&[("click", json!({ "x": 1, "y": 2 }))]).remove(0);
    assert_eq!(reply["structuredContent"]["dismissed_dialog"], "Apagar tudo?", "{reply}");
    assert_eq!(fake.params("Page.handleJavaScriptDialog"), [json!({ "accept": false })]);
}

#[test]
fn um_texto_cortado_no_meio_de_um_emoji_nao_perde_a_resposta() {
    // `page.js` corta por unidade UTF-16: a metade que sobra chega como `\ud83d`. A barra escrita na página continua sendo barra.
    let fake = Fake::start(|method, _| (method == "Runtime.evaluate").then_some(Reply::Raw(r#"{"result":{"value":{"text":"oi \ud83d \\ud83d \ud83d\ude00"}}}"#)));
    let reply = fake.call(&[("read_page", json!({}))]).remove(0);
    assert_eq!(reply["structuredContent"]["text"], "oi \u{fffd} \\ud83d \u{1f600}", "{reply}");
}

#[test]
fn a_pagina_que_nao_abre_e_um_erro_com_o_motivo() {
    let fake = Fake::start(|method, _| (method == "Page.navigate").then(|| Reply::Result(json!({ "errorText": "net::ERR_CONNECTION_REFUSED" }))));
    let replies = fake.call(&[("navigate", json!({ "url": "localhost:1" })), ("navigate", json!({ "url": "file:///etc/passwd" })), ("navigate", json!({}))]);
    assert!(text(&replies[0]).contains("ERR_CONNECTION_REFUSED"), "{}", replies[0]);
    assert!(replies.iter().all(|r| r["isError"] == true));
    assert_eq!(fake.params("Page.navigate"), [json!({ "url": "http://localhost:1" })], "o esquema recusado não chega ao navegador");
}

#[test]
fn a_captura_que_nao_cabe_no_resultado_vira_jpeg() {
    let fake = Fake::start(|method, params| {
        (method == "Page.captureScreenshot").then(|| Reply::Result(json!({ "data": "A".repeat(match params["quality"].as_u64() {
            Some(quality) if quality < 80 => 1000,
            _ => MAX_IMAGE + 1,
        }) })))
    });
    let reply = fake.call(&[("screenshot", json!({}))]).remove(0);
    assert_eq!((&reply["content"][0]["mimeType"], reply["content"][0]["data"].as_str().unwrap().len()), (&json!("image/jpeg"), 1000));
    assert!(reply["content"][1]["text"].as_str().unwrap().contains("900x500"));
}

#[test]
fn ids_e_referencias_de_fora_nao_entram_em_caminho_nem_em_script() {
    let fake = Fake::start(|_, _| None);
    let replies = fake.call(&[
        ("tab_close", json!({ "id": "x\r\nHost: y" })), ("app_tab_select", json!({ "id": "../fora" })),
        ("click", json!({ "ref": "e1\"], a[href=\"x" })), ("press", json!({ "key": "Explodir" })),
    ]);
    assert!(replies.iter().all(|r| r["isError"] == true), "{replies:?}");
    assert!(fake.seen.lock().unwrap().iter().all(|(path, _)| !path.starts_with("/json/close") && !path.starts_with("/json/activate")));
    assert_eq!(fake.count("Runtime.evaluate"), 0);
}

#[test]
fn o_erro_do_javascript_traz_a_mensagem_dele() {
    let fake = Fake::start(|method, _| (method == "Runtime.evaluate").then(|| Reply::Result(json!({
        "exceptionDetails": { "text": "Uncaught", "exception": { "description": "ReferenceError: x is not defined" } }
    }))));
    assert!(text(&fake.call(&[("eval", json!({ "expression": "x" }))])[0]).contains("ReferenceError"));
    let refused = Fake::start(|method, _| (method == "Input.insertText").then_some(Reply::Error("sem foco")));
    assert!(text(&refused.call(&[("type", json!({ "text": "oi" }))])[0]).contains("sem foco"));
}

#[test]
fn sem_navegador_nada_abre_sozinho_e_o_motivo_chega_ao_agent() {
    let call = |name: &str, arguments: Value| ("tools/call", json!({ "name": name, "arguments": arguments }));
    let asked = [call("app_state", json!({})), call("tabs", json!({})), call("read_page", json!({})), call("app_click", json!({ "x": 1, "y": 1 }))];
    let replies = ask_configured(&OFFICIAL, json!({}), &asked, |method, _| panic!("não devia pedir {method}"));
    assert_eq!(replies[0]["structuredContent"]["running"], false);
    assert_eq!(replies[1]["structuredContent"]["tabs"], json!([]));
    assert!(text(&replies[2]).contains("fechado") && text(&replies[3]).contains("fechado"));
    let missing = ask_configured(&OFFICIAL, json!({ "browser_path": "/nao/existe" }), &[call("navigate", json!({ "url": "a.com" }))], |method, _| panic!("não devia pedir {method}"));
    assert!(text(&missing[0]).contains("/nao/existe"), "o caminho errado não cai no navegador de outro lugar: {}", missing[0]);
}

#[test]
fn enderecos_sem_esquema_e_os_que_nao_sao_da_web() {
    for (raw, url) in [
        ("example.com", "https://example.com"), ("example.com/a:b", "https://example.com/a:b"), ("HTTPS://a.com", "https://a.com"),
        ("localhost:3000/x", "http://localhost:3000/x"), ("127.0.0.1", "http://127.0.0.1"), ("[::1]:8080", "http://[::1]:8080"),
        ("app.localhost", "http://app.localhost"), ("about:blank", "about:blank"),
    ] {
        assert_eq!(normalize_url(raw).unwrap(), url);
    }
    for bad in ["file:///etc/passwd", "javascript:alert(1)", "data:text/html,x", "chrome://settings", "view-source:http://a", "ftp://a", "http://", "http:///x", "user@a.com", "a.com\r\nX", ""] {
        assert!(normalize_url(bad).is_err(), "{bad}");
    }
}

#[test]
fn as_ferramentas_do_painel_sao_so_dele_e_as_de_leitura_nao_escrevem() {
    let list = BrowserPlugin::tools_list();
    for tool in list["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        assert_eq!(tool["_meta"]["ui"]["visibility"] == json!(["app"]), name.starts_with("app_"), "{name}");
        let reads = READS.contains(&name) || ["app_state", "app_history", "app_icon", "app_recording"].contains(&name);
        assert_eq!(tool["annotations"]["readOnlyHint"], reads, "{name}");
    }
}

// ------------------------------------------------------------------ o painel, numa sessão que continua

/// O plugin numa sessão aberta, com pasta de dados e um daemon que "abre" o navegador falso: cada pedido pode depender da resposta anterior.
struct Live {
    link: TcpStream,
    lines: std::io::Lines<BufReader<TcpStream>>,
    plugin: Option<thread::JoinHandle<()>>,
    dir: PathBuf,
    /// A porta do navegador que `process/start` abre.
    port: String,
    next_id: u64,
}

impl Live {
    fn start(fake: &Fake, config: Value) -> Self {
        static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("av-browser-{}-{}", std::process::id(), DIRS.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&dir).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (inside, _) = listener.accept().unwrap();
        let (input, output) = (BufReader::new(inside.try_clone().unwrap()), inside);
        let plugin = Some(thread::spawn(move || drop(OFFICIAL.run(Box::new(input), Box::new(output)))));
        let lines = BufReader::new(link.try_clone().unwrap()).lines();
        let port = fake.url.trim_start_matches("http://127.0.0.1:").trim_end_matches("/segredo").to_owned();
        let mut live = Self { link, lines, plugin, dir, port, next_id: 1 };
        let data_dir = live.dir.clone();
        live.ask("initialize", json!({ "api": 1, "plugin": { "id": "teste", "version": "1" }, "config": config, "data_dir": data_dir }));
        live
    }

    fn send(&mut self, value: &Value) {
        self.link.write_all(format!("{value}\n").as_bytes()).unwrap();
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let message: Value = serde_json::from_str(&self.lines.next().unwrap().unwrap()).unwrap();
            let Some(asked) = message["method"].as_str() else {
                if message["id"] == id {
                    return message["result"].clone();
                }
                continue;
            };
            if asked == "process/start" {
                std::fs::write(self.dir.join("profile").join(PORT_FILE), format!("{}\n/devtools/browser/x\n", self.port)).unwrap();
            }
            if !message["id"].is_null() {
                self.send(&json!({ "jsonrpc": "2.0", "id": message["id"], "result": { "running": true } }));
            }
        }
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        self.ask("tools/call", json!({ "name": name, "arguments": arguments }))
    }

    fn call_as(&mut self, task: &str, name: &str, arguments: Value) -> Value {
        self.ask("tools/call", json!({ "name": name, "arguments": arguments, "context": { "task_id": task } }))
    }

    /// As abas como a tarefa as vê: em qual trabalha e qual o usuário vê.
    fn tabs_of(&mut self, task: &str) -> (Option<String>, Option<String>) {
        let tabs = self.call_as(task, "tabs", json!({}))["structuredContent"]["tabs"].clone();
        let with = |key: &str| tabs.as_array().unwrap().iter().find(|tab| tab[key] == true).map(|tab| tab["id"].as_str().unwrap().to_owned());
        (with("active"), with("shown"))
    }

    /// O que o painel recebe tendo a imagem `since`.
    fn poll(&mut self, since: u64) -> Value {
        self.call("app_state", json!({ "stream": true, "since": since }))["structuredContent"].clone()
    }

    /// Pergunta como o painel, sempre com o último número, até a imagem ser `frame`. Devolve o número dela.
    fn until(&mut self, mut since: u64, frame: &str) -> u64 {
        for _ in 0..20 {
            let state = self.poll(since);
            since = state["seq"].as_u64().unwrap_or(since);
            if state["frame_jpeg"] == frame {
                return since;
            }
        }
        panic!("a imagem {frame} não chegou");
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.link.shutdown(std::net::Shutdown::Both);
        let _ = self.plugin.take().unwrap().join();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Cada stream manda um quadro só, com o número dele.
fn one_frame_per_stream() -> Fake {
    let streams = std::sync::atomic::AtomicUsize::new(0);
    Fake::start(move |method, _| (method == "Page.startScreencast").then(|| Reply::Frame(format!("Q{}", streams.fetch_add(1, Ordering::SeqCst) + 1))))
}

#[test]
fn a_imagem_da_aba_nova_chega_a_quem_ja_tinha_a_da_antiga() {
    let fake = one_frame_per_stream();
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    let old = live.until(0, "Q1");
    let same = live.poll(old);
    assert_eq!((&same["unchanged"], &same["width"]), (&json!(true), &Value::Null), "sem novidade, vale o tamanho do quadro anterior: {same}");
    live.call("tab_new", json!({}));
    assert!(live.until(old, "Q2") > old, "a numeração continua de um stream para o outro");
    live.until(u64::MAX, "Q2");
}

#[test]
fn a_pagina_parada_num_stream_novo_e_capturada_uma_vez() {
    let first = AtomicBool::new(true);
    let fake = Fake::start(move |method, _| (method == "Page.startScreencast" && first.swap(false, Ordering::SeqCst)).then(|| Reply::Frame("Q1".into())));
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    let old = live.until(0, "Q1");
    live.call("tab_new", json!({}));
    let before = fake.count("Page.captureScreenshot");
    let captured = live.until(old, "AAAA");
    assert_eq!(live.poll(captured)["unchanged"], true);
    assert_eq!(fake.count("Page.captureScreenshot") - before, 1);
}

#[test]
fn nas_abas_do_app_o_painel_espera_entre_as_capturas() {
    let fake = Fake::start(|_, _| None);
    let mut live = Live::start(&fake, json!({}));
    live.call("app_attach", json!({ "endpoint": fake.url }));
    let start = Instant::now();
    for _ in 0..2 {
        assert_eq!(live.poll(0)["frame_jpeg"], "AAAA");
    }
    assert!(start.elapsed() >= CAPTURE_PAUSE * 2, "{:?}", start.elapsed());
    assert_eq!(fake.count("Page.startScreencast"), 0);
}

#[test]
fn o_quadro_grande_demais_recomeca_o_stream_com_menos_qualidade() {
    let too_big = |params: &Value| params["quality"].as_u64().is_some_and(|quality| quality > 45);
    let fake = Fake::start(move |method, params| (method == "Page.startScreencast").then(|| Reply::Frame(if too_big(params) { "A".repeat(MAX_IMAGE + 1) } else { "LEVE".into() })));
    Live::start(&fake, json!({ "cdp_url": fake.url })).until(0, "LEVE");
    let asked: Vec<_> = fake.params("Page.startScreencast").iter().map(|p| p["quality"].clone()).collect();
    assert_eq!(asked, [65, 45]);

    let fake = Fake::start(move |method, params| {
        (method == "Page.captureScreenshot").then(|| Reply::Result(json!({ "data": if too_big(params) { "A".repeat(MAX_IMAGE + 1) } else { "LEVE".into() } })))
    });
    let reply = fake.call(&[("app_state", json!({}))]).remove(0);
    assert_eq!(reply["structuredContent"]["frame_jpeg"], "LEVE", "a captura avulsa segue a mesma escada");
}

#[test]
fn nenhuma_resposta_chega_ao_teto_da_linha_do_daemon() {
    let fake = Fake::start(|method, params| match method {
        "Runtime.evaluate" if params["expression"] == "tudo" => Some(Reply::Result(json!({ "result": { "value": "\"".repeat(MAX_VALUE) } }))),
        "Runtime.evaluate" if params["expression"] == "parte" => Some(Reply::Result(json!({ "result": { "value": "\"".repeat(MAX_VALUE / 2 - 1) } }))),
        "Runtime.evaluate" if params["expression"].as_str().is_some_and(|e| e.contains(".read(")) => Some(Reply::Result(json!({ "result": { "value": { "text": "é".repeat(150_000) } } }))),
        "Runtime.evaluate" if params["expression"].as_str().is_some_and(|e| e.contains(".measure(")) => Some(Reply::Result(json!({ "result": { "value": { "text": "é".repeat(300_000) } } }))),
        "Page.captureScreenshot" => Some(Reply::Result(json!({ "data": "A".repeat(MAX_IMAGE) }))),
        _ => None,
    });
    fake.state.tabs.lock().unwrap()[0] = json!({ "id": "ABC-1", "type": "page", "title": "t".repeat(400_000), "url": format!("https://a.com/{}", "x".repeat(400_000)) });
    let replies = fake.call(&[("eval", json!({ "expression": "tudo" })), ("eval", json!({ "expression": "parte" })), ("tabs", json!({})), ("app_state", json!({})), ("read_page", json!({})), ("measure", json!({}))]);
    for refused in [&replies[0], &replies[5]] {
        assert!(refused["isError"] == true && text(refused).contains("grande demais"), "{}", preview(refused));
    }
    assert!(replies[1..5].iter().all(|r| r["isError"] == false));
    assert!(replies[4]["structuredContent"].is_null() && text(&replies[4]).contains("éé"), "grande demais em dobro, vai só o texto");
    // O teto de um resultado no daemon (`MAX_RESULT_BYTES`), abaixo do da linha.
    assert!(replies.iter().all(|r| r.to_string().len() <= 512 * 1024), "{:?}", replies.iter().map(|r| r.to_string().len()).collect::<Vec<_>>());
    let tab = &replies[2]["structuredContent"]["tabs"][0];
    assert_eq!((tab["title"].as_str().unwrap().len(), tab["url"].as_str().unwrap().len()), (MAX_TITLE, MAX_URL));
}

fn preview(reply: &Value) -> String {
    reply.to_string().chars().take(300).collect()
}

#[test]
fn o_navegador_do_usuario_nao_muda_de_tamanho_nem_fica_sem_abas() {
    let fake = one_frame_per_stream();
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    // O app aberto entrega as abas dele, e o endereço de fora continua valendo.
    let app = Fake::start(|_, _| None);
    live.call("app_attach", json!({ "endpoint": app.url }));
    live.poll(0);
    live.call("app_resize", json!({ "width": 700, "height": 400 }));
    live.until(0, "Q2");
    assert_eq!(fake.count("Emulation.setDeviceMetricsOverride"), 0);
    assert_eq!(fake.params("Page.startScreencast")[1]["maxWidth"], 700, "só a imagem acompanha o painel");
    live.call("tab_close", json!({}));
    assert_eq!(fake.count("/json/new?about:blank"), 1, "a última aba levaria a janela junto");
    assert!(app.seen.lock().unwrap().is_empty());
}

#[test]
fn o_navegador_sem_janela_acompanha_o_painel() {
    let fake = one_frame_per_stream();
    let program = std::env::current_exe().unwrap();
    let mut live = Live::start(&fake, json!({ "browser_path": program }));
    assert_eq!(live.call("navigate", json!({ "url": "a.com" }))["isError"], false);
    live.call("app_resize", json!({ "width": 700, "height": 400 }));
    assert_eq!(fake.params("Emulation.setDeviceMetricsOverride").last().unwrap()["width"], 700);
}

#[test]
fn uma_falha_do_app_nao_desfaz_a_ligacao_e_o_app_fechado_sim() {
    let fake = Fake::start(|_, _| None);
    let mut live = Live::start(&fake, json!({}));
    let saved = live.dir.join("app-endpoint");
    let tabs = |live: &mut Live| live.call("tabs", json!({}))["structuredContent"]["tabs"].as_array().unwrap().len();
    live.call("app_attach", json!({ "endpoint": fake.url }));
    fake.state.down.store(true, Ordering::SeqCst);
    assert_eq!(tabs(&mut live), 0);
    fake.state.down.store(false, Ordering::SeqCst);
    assert_eq!(tabs(&mut live), 1, "a próxima chamada volta às abas do app");
    fake.state.down.store(true, Ordering::SeqCst);
    for left in (0..APP_MISSES).rev() {
        tabs(&mut live);
        assert_eq!(saved.exists(), left > 0, "quem não responde nunca é esquecido");
    }
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    live.call("app_attach", json!({ "endpoint": format!("http://{closed}/segredo") }));
    assert!(saved.exists());
    tabs(&mut live);
    assert!(!saved.exists(), "a porta fechada é o app fechado");
}

#[test]
fn o_clique_do_usuario_conta_o_dialogo_que_foi_cancelado() {
    let fake = Fake::start(|method, params| (params["type"] == "mouseReleased" && method == "Input.dispatchMouseEvent").then_some(Reply::Dialog("Apagar tudo?")));
    let replies = fake.call(&[("app_click", json!({ "x": 1, "y": 2 })), ("app_key", json!({ "key": "a" }))]);
    assert_eq!(replies[0]["structuredContent"], json!({ "ok": true, "dismissed_dialog": "Apagar tudo?" }));
    assert_eq!(replies[1]["structuredContent"], json!({ "ok": true }), "um diálogo é contado uma vez");
}

#[test]
fn um_script_tem_prazo_menor_que_o_do_comando() {
    let fake = Fake::start(|_, _| None);
    fake.call(&[("eval", json!({ "expression": "1" })), ("read_page", json!({}))]);
    let limits: Vec<_> = fake.params("Runtime.evaluate").iter().map(|p| p["timeout"].as_u64().unwrap_or(u64::MAX)).collect();
    assert!(limits.len() == 2 && limits.iter().all(|limit| u128::from(*limit) < COMMAND_TIMEOUT.as_millis()), "{limits:?}");
}

#[test]
fn cada_tarefa_navega_na_propria_aba_e_a_do_usuario_fica_onde_estava() {
    let fake = Fake::start(|_, _| None);
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    live.poll(0);
    let mine = Some("ABC-1".to_owned());
    assert_eq!(live.tabs_of("t1"), (mine.clone(), mine.clone()), "sem aba própria, vale a que o usuário vê");
    assert_eq!(live.call_as("t1", "navigate", json!({ "url": "a.com" }))["isError"], false);
    assert_eq!(live.call_as("t2", "navigate", json!({ "url": "b.com" }))["isError"], false);
    let (one, shown) = live.tabs_of("t1");
    let (two, _) = live.tabs_of("t2");
    assert!(one != two && one != mine && two != mine, "{one:?} {two:?}");
    assert_eq!(shown, mine);
    assert_eq!(live.poll(0)["active_tab"], "ABC-1");
    live.call_as("t1", "navigate", json!({ "url": "a.com/2" }));
    assert_eq!(live.tabs_of("t1").0, one, "a tarefa continua na mesma aba");
}

#[test]
fn nas_abas_do_app_a_tarefa_abre_a_dela_atras_e_ele_guarda_de_quem_ela_e() {
    let fake = Fake::start(|_, _| None);
    fake.state.tabs.lock().unwrap()[0]["active"] = json!(true);
    let mut live = Live::start(&fake, json!({}));
    live.call("app_attach", json!({ "endpoint": fake.url }));
    live.call_as("t1", "navigate", json!({ "url": "a.com" }));
    assert_eq!((fake.count("/json/new?about:blank&background"), fake.count("/json/task/NOVA-1/t1")), (1, 1));
    // O plugin que parou por falta de uso volta sem saber de nada: vale o que o app diz.
    let mut again = Live::start(&fake, json!({}));
    again.call("app_attach", json!({ "endpoint": fake.url }));
    assert_eq!(again.tabs_of("t1"), (Some("NOVA-1".into()), Some("ABC-1".into())));
    again.call_as("t1", "resize", json!({ "device": "mobile" }));
    assert_eq!((fake.count("/json/device/NOVA-1/390x844"), fake.count("Emulation.setDeviceMetricsOverride")), (1, 0), "no app, quem muda o tamanho é ele");
}

#[test]
fn a_tarefa_cuja_aba_fechou_e_avisada_e_nao_age_na_do_usuario() {
    let fake = Fake::start(|_, _| None);
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    live.poll(0);
    live.call_as("t1", "navigate", json!({ "url": "a.com" }));
    let own = live.tabs_of("t1").0.unwrap();
    live.call("app_tab_close", json!({ "id": own }));
    let reply = live.call_as("t1", "click", json!({ "x": 1, "y": 1 }));
    assert!(text(&reply).contains("foi fechada"), "{reply}");
    assert_eq!(fake.count("Input.dispatchMouseEvent"), 0);
}

#[test]
fn uma_tarefa_so_mexe_na_aba_de_outra_se_a_escolher() {
    let fake = Fake::start(|_, _| None);
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    live.poll(0);
    live.call_as("t1", "tab_select", json!({ "id": "ABC-1" }));
    let click = json!({ "x": 1, "y": 1 });
    assert!(text(&live.call_as("t2", "click", click.clone())).contains("de outra tarefa"));
    assert!(text(&live.call_as("t2", "tab_close", json!({ "id": "ABC-1" }))).contains("de outra tarefa"));
    assert!(text(&live.call_as("t2", "tab_close", json!({}))).contains("de outra tarefa"));
    assert_eq!(live.call_as("t2", "read_page", json!({}))["isError"], false, "ler a que o usuário vê não atrapalha ninguém");
    live.call_as("t2", "tab_select", json!({ "id": "ABC-1" }));
    assert_eq!(live.call_as("t2", "click", click)["isError"], false);
}

#[test]
fn fechar_outra_aba_nao_tira_da_tarefa_a_dela() {
    let fake = Fake::start(|_, _| None);
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    live.poll(0);
    live.call_as("t1", "navigate", json!({ "url": "a.com" }));
    let own = live.tabs_of("t1").0;
    live.call("app_tab_new", json!({}));
    assert_eq!(live.call_as("t1", "tab_close", json!({ "id": "ABC-1" }))["isError"], false);
    assert_eq!(live.tabs_of("t1").0, own);
}

#[test]
fn a_gravacao_do_usuario_continua_dele_e_a_do_agent_nao_aparece_no_painel() {
    let fake = Fake::start(|_, _| None);
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    live.poll(0);
    let status = |live: &mut Live| live.call("app_record", json!({ "id": "ABC-1", "action": "status" }))["structuredContent"]["recording"].clone();
    assert!(status(&mut live).is_null());
    live.call("app_record", json!({ "id": "ABC-1", "action": "start" }));
    assert!(status(&mut live).is_u64());
    live.call("app_record", json!({ "id": "ABC-1", "action": "stop" }));
    live.call("record", json!({ "action": "start" }));
    assert!(status(&mut live).is_null());
}

#[test]
fn as_abas_dos_agents_tem_teto_e_a_do_usuario_nunca_fecha() {
    let fake = Fake::start(|_, _| None);
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    live.poll(0);
    for n in 0..MAX_AGENT_TABS + 3 {
        assert_eq!(live.call_as(&format!("t{n}"), "tab_new", json!({}))["isError"], false);
    }
    let tabs = fake.state.tabs.lock().unwrap().clone();
    assert_eq!(tabs.len(), MAX_AGENT_TABS + 1);
    assert!(tabs.iter().any(|tab| tab["id"] == "ABC-1"));
}

#[test]
fn o_elemento_apontado_vem_com_a_imagem_e_so_com_os_campos_esperados() {
    let picked = json!({
        "selector": "#ok", "name": "button#ok", "text": "x".repeat(9000), "html": "<button>", "url": "https://a.com/", "title": "A", "cookie": "segredo",
        "viewport": [900, 500], "scroll": [0, 100], "rect": { "x": 5, "y": 580, "width": 50, "height": 200 }
    });
    let answers = Mutex::new(vec![Value::Null, json!({ "result": picked, "cancelled": false }), json!({ "result": null, "cancelled": true }), json!({ "result": null, "cancelled": false })]);
    let fake = Fake::start(move |method, params| {
        let asks = method == "Runtime.evaluate" && params["expression"].as_str().is_some_and(|e| e.starts_with("(() => { const p = window.__avPick"));
        asks.then(|| Reply::Result(json!({ "result": { "value": answers.lock().unwrap().pop() } })))
    });
    let poll = || ("app_pick", json!({ "id": "ABC-1", "action": "poll" }));
    let replies: Vec<Value> = fake.call(&[poll(), poll(), poll(), poll()]).iter().map(|r| r["structuredContent"].clone()).collect();
    assert_eq!(replies.iter().map(|r| r["state"].as_str().unwrap()).collect::<Vec<_>>(), ["waiting", "cancelled", "done", "gone"]);
    assert_eq!((replies[2]["element"]["text"].as_str().unwrap().len(), &replies[2]["image"]["data"]), (200, &json!("AAAA")));
    assert!(!replies[2].to_string().contains("segredo"));
    assert_eq!(fake.params("Page.captureScreenshot")[0]["clip"], json!({ "x": 0.0, "y": 564.0, "width": 71.0, "height": 36.0, "scale": 1 }), "só o que está à vista");
}

#[test]
fn as_paginas_visitadas_ficam_no_disco_ate_o_usuario_apagar_ou_desligar() {
    let fake = Fake::start(|_, _| None);
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    live.call("app_visit", json!({ "url": "https://b.com/", "title": "B" }));
    live.call_as("t1", "navigate", json!({ "url": "a.com" }));
    let pages = live.call("app_history", json!({ "query": "b.com" }))["structuredContent"]["pages"].clone();
    assert_eq!((pages.as_array().unwrap().len(), &pages[0]["title"]), (1, &json!("B")));
    let saved = live.dir.join("history.json");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&saved).unwrap().permissions()) & 0o777, 0o600);
    live.call("app_history_clear", json!({}));
    assert!(!saved.exists());
    let mut off = Live::start(&fake, json!({ "cdp_url": fake.url, "history": false }));
    off.call("app_visit", json!({ "url": "https://b.com/", "title": "B" }));
    assert!(!off.dir.join("history.json").exists());
}

#[test]
fn o_ponteiro_mostra_o_agent_so_na_aba_que_o_usuario_ve_e_so_se_ele_quiser() {
    let drawn = |fake: &Fake| fake.params("Runtime.evaluate").iter().filter(|p| p["expression"].as_str().unwrap().contains("__avPointer = {") && !p["expression"].as_str().unwrap().contains(r#"("rest", "#)).count();
    let click = json!({ "x": 3, "y": 4 });
    let fake = Fake::start(|_, _| None);
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    live.poll(0);
    live.call("app_click", click.clone());
    assert_eq!(drawn(&fake), 0, "o clique do próprio usuário não precisa de aviso");
    live.call_as("t1", "click", click.clone());
    assert_eq!(drawn(&fake), 1);
    let script = fake.params("Runtime.evaluate").iter().find_map(|p| p["expression"].as_str().filter(|e| e.contains("__avPointer = {")).map(str::to_owned)).unwrap();
    assert!(script.ends_with(r#"("click", 3.0, 4.0, "clicando", null)"#), "{}", &script[script.len() - 60..]);
    live.call_as("t1", "navigate", json!({ "url": "a.com" }));
    live.call_as("t1", "click", click.clone());
    assert_eq!(drawn(&fake), 1, "a aba atrás não perde tempo com desenho");
    let mut off = Live::start(&fake, json!({ "cdp_url": fake.url, "show_pointer": false }));
    off.call("click", click);
    assert_eq!(drawn(&fake), 1);
}

#[test]
fn o_ponteiro_espera_onde_parou_e_volta_numa_pagina_nova() {
    let fake = Fake::start(|method, params| {
        let draws = method == "Runtime.evaluate" && params["expression"].as_str().is_some_and(|e| e.contains("__avPointer = {"));
        draws.then(|| Reply::Result(json!({ "result": { "value": [30, 40] } })))
    });
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    live.poll(0);
    let scripts = |end: &str| fake.params("Runtime.evaluate").iter().filter(|p| p["expression"].as_str().unwrap().ends_with(end)).count();
    live.call("read_page", json!({}));
    assert_eq!(scripts(r#"("rest", 30.0, 40.0)"#), 0, "sem ação ainda, não há o que mostrar");
    live.call("click", json!({ "x": 30, "y": 40 }));
    live.call("navigate", json!({ "url": "a.com" }));
    live.call("read_page", json!({}));
    assert_eq!(scripts(r#"("rest", 30.0, 40.0)"#), 3);
    live.call("click", json!({ "x": 1, "y": 2 }));
    assert_eq!(scripts(r#"("click", 1.0, 2.0, "clicando", [30.0,40.0])"#), 1, "o próximo gesto sai de onde ele parou");
}

#[test]
fn a_resposta_combinada_vale_para_um_dialogo_so() {
    let fake = Fake::start(|method, params| (params["type"] == "mouseReleased" && method == "Input.dispatchMouseEvent").then_some(Reply::Dialog("Apagar tudo?")));
    let click = || ("click", json!({ "x": 1, "y": 2 }));
    let replies = fake.call(&[("answer_dialog", json!({ "accept": true, "text": "oi" })), click(), click()]);
    assert_eq!(replies[1]["structuredContent"]["accepted_dialog"], "Apagar tudo?", "{}", replies[1]);
    assert_eq!(replies[2]["structuredContent"]["dismissed_dialog"], "Apagar tudo?", "sem combinar de novo, volta a cancelar");
    assert_eq!(fake.params("Page.handleJavaScriptDialog"), [json!({ "accept": true, "promptText": "oi" }), json!({ "accept": false })]);
}

#[test]
fn a_espera_acaba_quando_a_condicao_vale_e_o_prazo_nao_e_um_erro() {
    let looks = std::sync::atomic::AtomicUsize::new(0);
    let fake = Fake::start(move |method, params| {
        let checks = method == "Runtime.evaluate" && params["expression"].as_str().is_some_and(|e| e.contains(".check("));
        checks.then(|| Reply::Result(json!({ "result": { "value": looks.fetch_add(1, Ordering::SeqCst) == 2 } })))
    });
    let replies = fake.call(&[("wait", json!({ "text": "Pronto" })), ("wait", json!({ "gone": "Carregando", "timeout_ms": 200 })), ("wait", json!({}))]);
    assert_eq!((&replies[0]["structuredContent"]["met"], &replies[1]["structuredContent"]["met"]), (&json!(true), &json!(false)));
    assert_eq!(replies[1]["isError"], false);
    assert!(text(&replies[2]).contains("diga o que esperar"));
}

#[test]
fn um_arrasto_nunca_fica_solto_para_o_mouse_do_usuario() {
    let fake = Fake::start(|method, params| (method == "Input.dispatchMouseEvent" && params["type"] == "mouseMoved" && params["buttons"] == 1).then_some(Reply::Error("quebrou")));
    let reply = fake.call(&[("drag", json!({ "x": 1, "y": 1, "to_x": 50, "to_y": 1 }))]).remove(0);
    assert_eq!(reply["isError"], true);
    assert_eq!(fake.params("Input.setInterceptDrags"), [json!({ "enabled": true }), json!({ "enabled": false })], "mesmo com uma falha no meio");
}

#[test]
fn o_botao_e_o_duplo_clique_chegam_ao_navegador() {
    let fake = Fake::start(|_, _| None);
    fake.call(&[("click", json!({ "x": 1, "y": 2, "button": "right" })), ("click", json!({ "x": 1, "y": 2, "count": 2 }))]);
    let pressed: Vec<_> = fake.params("Input.dispatchMouseEvent").into_iter().filter(|p| p["type"] == "mousePressed").map(|p| (p["button"].clone(), p["clickCount"].clone())).collect();
    assert_eq!(pressed, [(json!("right"), json!(1)), (json!("left"), json!(1)), (json!("left"), json!(2))]);
}

#[test]
fn a_simulacao_muda_so_o_que_veio_e_o_reset_desfaz_tudo() {
    let fake = Fake::start(|_, _| None);
    let replies = fake.call(&[
        ("simulate", json!({ "network": "offline" })), ("simulate", json!({ "color_scheme": "dark" })), ("simulate", json!({ "mocks": [{ "url": "*/api/*", "status": 500 }] })),
        ("simulate", json!({ "reset": true })), ("simulate", json!({ "mocks": [{ "url": "*", "status": 99 }] })),
    ]);
    assert_eq!(replies[2]["structuredContent"]["simulating"], json!({ "network": "offline", "color_scheme": "dark", "mocks": [{ "url": "*/api/*", "status": 500 }] }));
    assert_eq!((replies[3]["structuredContent"]["simulating"].clone(), replies[4]["isError"].clone()), (json!({}), json!(true)));
    let network: Vec<_> = fake.params("Network.emulateNetworkConditions").iter().map(|p| p["offline"].clone()).collect();
    assert_eq!(network, [true, false]);
    assert_eq!((fake.count("Fetch.enable"), fake.count("Fetch.disable")), (1, 1));
    let wrong = fake.call(&[("simulate", json!({ "network": "offline", "mocks": [{ "url": "*", "status": 99 }] }))]).remove(0);
    // Só os que desligam a rede: ao fim de cada sessão a escuta manda desfazer, sem hora certa.
    let offline = fake.params("Network.emulateNetworkConditions").iter().filter(|p| p["offline"] == true).count();
    assert_eq!((wrong["isError"].clone(), offline), (json!(true), 1), "um pedido errado não muda nada");
}

#[test]
fn o_arquivo_vem_do_daemon_e_sem_ele_nada_e_enviado() {
    let fake = Fake::start(|method, params| {
        let sends = method == "Runtime.evaluate" && params["expression"].as_str().is_some_and(|e| e.contains(".attach("));
        sends.then(|| Reply::Result(json!({ "result": { "value": { "files": ["a.txt"] } } })))
    });
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    let args = json!({ "path": "docs/a.txt", "selector": "#f" });
    let file = json!({ "name": "a.txt", "mime_type": "text/plain", "data": "b2k=" });
    assert!(text(&live.call_as("t1", "upload", args.clone())).contains("o arquivo não chegou"));
    let sent = |fake: &Fake| fake.params("Runtime.evaluate").iter().filter(|p| p["expression"].as_str().unwrap().contains(".attach(")).count();
    assert_eq!(sent(&fake), 0);
    let reply = live.ask("tools/call", json!({ "name": "upload", "arguments": args, "context": { "task_id": "t1", "files": { "path": file } } }));
    assert_eq!((reply["structuredContent"]["files"].clone(), sent(&fake)), (json!(["a.txt"]), 1));
}

#[test]
fn um_atalho_leva_os_modificadores_e_nao_escreve_no_campo() {
    let fake = Fake::start(|_, _| None);
    let keys = ["Control+K", "Shift+Tab", "ctrl+shift+p", "Control++", "F5", "/", "?", "a", "é"];
    let replies = fake.call(&keys.map(|key| ("press", json!({ "key": key }))));
    assert!(replies.iter().all(|r| r["isError"] == false), "{replies:?}");
    let down: Vec<Value> = fake.params("Input.dispatchKeyEvent").into_iter().filter(|p| p["type"] != "keyUp").map(|p| json!([p["key"], p["code"], p["modifiers"], p["text"]])).collect();
    assert_eq!(down, [
        json!(["k", "KeyK", 2, null]), json!(["Tab", "Tab", 8, null]), json!(["P", "KeyP", 10, null]), json!(["+", "Equal", 2, null]),
        json!(["F5", "F5", 0, null]), json!(["/", "Slash", 0, "/"]), json!(["?", "Slash", 0, "?"]), json!(["a", "KeyA", 0, "a"]),
    ]);
    assert_eq!(fake.params("Input.insertText"), [json!({ "text": "é" })], "a letra sem tecla própria entra como texto");
    assert!(fake.call(&[("press", json!({ "key": "Control+Explodir" })), ("press", json!({ "key": "Hyper+k" }))]).iter().all(|r| r["isError"] == true));
}

/// Um navegador em que `page.js` acha o elemento em (10, 20).
fn with_element() -> Fake {
    Fake::start(|method, params| {
        let asks = |name: &str| method == "Runtime.evaluate" && params["expression"].as_str().is_some_and(|e| e.contains(&format!("}})().{name}(")));
        let value = if asks("point") {
            json!({ "x": 10, "y": 20, "rect": { "x": 100, "y": 900, "width": 50, "height": 30 }, "scroll": [0, 700], "viewport": [900, 500], "was": [0, 40] })
        } else if asks("grab") {
            json!({ "ok": true })
        } else {
            return None;
        };
        Some(Reply::Result(json!({ "result": { "value": value } })))
    })
}

#[test]
fn digitar_acha_o_campo_pelo_seletor_e_com_clear_troca_o_que_ele_tinha() {
    let fake = with_element();
    let replies = fake.call(&[("type", json!({ "text": "novo", "selector": "#nome", "clear": true })), ("type", json!({ "text": "mais" }))]);
    assert!(replies.iter().all(|r| r["isError"] == false), "{replies:?}");
    let steps: Vec<String> = fake.seen.lock().unwrap().iter()
        .filter(|(method, p)| method.starts_with("Input.") && p["type"] != "keyUp" && p["type"] != "mouseMoved" && p["type"] != "mouseReleased")
        .map(|(_, p)| p["key"].as_str().or(p["text"].as_str()).unwrap_or("clique").to_owned()).collect();
    assert_eq!(steps, ["clique", "Delete", "novo", "mais"]);
}

#[test]
fn a_captura_de_um_elemento_so_traz_ele_e_devolve_a_rolagem() {
    let fake = with_element();
    let reply = fake.call(&[("screenshot", json!({ "selector": "#nota" }))]).remove(0);
    assert_eq!(reply["isError"], false, "{reply}");
    assert_eq!(fake.params("Page.captureScreenshot")[0]["clip"], json!({ "x": 84.0, "y": 884.0, "width": 82.0, "height": 62.0, "scale": 1 }));
    assert!(fake.params("Runtime.evaluate").iter().any(|p| p["expression"].as_str().unwrap().contains("scrollTo({ left: 0, top: 40")), "quem só lê não muda a página de lugar");
    assert!(reply["content"][1]["text"].as_str().unwrap().contains("Só o elemento"));
}

#[test]
fn o_painel_le_as_abas_uma_vez_por_volta() {
    let fake = one_frame_per_stream();
    let mut live = Live::start(&fake, json!({ "cdp_url": fake.url }));
    let first = live.call("app_state", json!({ "stream": true, "since": 0 }));
    let seq = first["structuredContent"]["seq"].clone();
    let before = fake.count("/json/list");
    let next = live.call("app_state", json!({ "stream": true, "since": seq }));
    assert_eq!((&next["structuredContent"]["unchanged"], fake.count("/json/list") - before), (&json!(true), 1), "{next}");
}
