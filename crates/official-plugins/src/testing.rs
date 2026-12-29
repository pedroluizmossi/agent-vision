//! Um daemon falso para os testes: fala o protocolo com o plugin por canais e responde os pedidos HTTPS.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{Receiver, Sender, channel};

use serde_json::{Value, json};

use crate::Official;

struct Pipe(Receiver<Vec<u8>>, VecDeque<u8>);

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.1.is_empty() {
            match self.0.recv() {
                Ok(bytes) => self.1.extend(bytes),
                Err(_) => return Ok(0),
            }
        }
        self.1.read(buf)
    }
}

struct End(Sender<Vec<u8>>);

impl Write for End {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.send(buf.to_vec()).map_err(|_| std::io::ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// O que o plugin pediu à rede: método, endereço e corpo.
pub(crate) type Sent = (String, String, Value);

/// Faz um pedido ao plugin. `net` responde cada chamada HTTPS com o status e o corpo. Devolve o resultado (ou o erro, em
/// `error`) e as chamadas, na ordem.
pub(crate) fn ask(official: &'static Official, method: &str, params: Value, mut net: impl FnMut(&str, &str, &Value) -> (u16, Value)) -> (Value, Vec<Sent>) {
    let mut sent = Vec::new();
    let reply = ask_daemon(official, method, params, |asked, p| {
        assert_eq!(asked, "http/request");
        let (verb, url) = (p["method"].as_str().unwrap().to_owned(), p["url"].as_str().unwrap().to_owned());
        let (status, body) = net(&verb, &url, &p["json"]);
        sent.push((verb, url, p["json"].clone()));
        let mut result = json!({ "status": status, "text": if body.is_null() { String::new() } else { body.to_string() } });
        if p["save"] == true {
            result["file"] = json!("arquivo");
        }
        Ok(result)
    });
    (reply, sent)
}

/// Como [`ask`], com o daemon inteiro nas mãos do teste: `daemon` responde cada pedido, ou o recusa com código e mensagem.
pub(crate) fn ask_daemon(
    official: &'static Official,
    method: &str,
    params: Value,
    daemon: impl FnMut(&str, &Value) -> Result<Value, (i64, &'static str)>,
) -> Value {
    ask_configured(official, json!({}), &[(method, params)], daemon).remove(0)
}

/// Uma sessão com a configuração do `initialize` e um pedido depois do outro: o plugin lembra o que fez entre eles.
pub(crate) fn ask_configured(
    official: &'static Official,
    config: Value,
    asked: &[(&str, Value)],
    mut daemon: impl FnMut(&str, &Value) -> Result<Value, (i64, &'static str)>,
) -> Vec<Value> {
    let (to_plugin, plugin_in) = channel();
    let (plugin_out, from_plugin) = channel();
    let plugin = std::thread::spawn(move || official.run(Box::new(BufReader::new(Pipe(plugin_in, VecDeque::new()))), Box::new(End(plugin_out))));
    let mut lines = BufReader::new(Pipe(from_plugin, VecDeque::new())).lines();
    let send = |value: Value| to_plugin.send(format!("{value}\n").into_bytes()).unwrap();
    send(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "api": 1, "plugin": { "id": "teste", "version": "1" }, "config": config, "data_dir": "" } }));
    lines.next().unwrap().unwrap();
    let replies = asked.iter().enumerate().map(|(at, (method, params))| {
        let id = at + 2;
        send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let message: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
            if let Some(asked) = message["method"].as_str().filter(|_| !message["id"].is_null()) {
                send(match daemon(asked, &message["params"]) {
                    Ok(result) => json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }),
                    Err((code, why)) => json!({ "jsonrpc": "2.0", "id": message["id"], "error": { "code": code, "message": why } }),
                });
            } else if message["id"] == id && message["method"].is_null() {
                break if message["error"].is_null() { message["result"].clone() } else { json!({ "error": message["error"] }) };
            }
        }
    }).collect();
    drop(to_plugin);
    plugin.join().unwrap().unwrap();
    replies
}
