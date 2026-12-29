//! O plugin inteiro contra um navegador falso, que fala o HTTP e o WebSocket do CDP e anota o que recebeu.

use std::io::{Read, Write};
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
}

struct Fake {
    url: String,
    /// Os comandos e os pedidos HTTP, na ordem.
    seen: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Fake {
    fn start(reply: impl Fn(&str, &Value) -> Option<Reply> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/segredo", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (log, reply) = (seen.clone(), Arc::new(reply));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (log, reply) = (log.clone(), reply.clone());
                thread::spawn(move || serve(stream, &log, &*reply));
            }
        });
        Self { url, seen }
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

fn serve(mut stream: TcpStream, log: &Mutex<Vec<(String, Value)>>, reply: &(dyn Fn(&str, &Value) -> Option<Reply> + Send + Sync)) {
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
    let path = path.strip_prefix("/segredo").expect("o caminho do endpoint vai em todo pedido");
    if !path.starts_with("/devtools/") {
        let _ = stream.read(&mut [0; 2048]);
        log.lock().unwrap().push((path.to_owned(), Value::Null));
        let tab = json!({ "id": "ABC-1", "type": "page", "title": "Teste", "url": "https://a.com/" });
        let body = match path {
            "/json/list" => json!([{ "id": "../fora", "type": "page" }, { "id": "W", "type": "worker" }, tab]),
            _ => tab,
        }.to_string();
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
        let reads = ["tabs", "read_page", "screenshot", "app_state"].contains(&name);
        assert_eq!(tool["annotations"]["readOnlyHint"], reads, "{name}");
    }
}
