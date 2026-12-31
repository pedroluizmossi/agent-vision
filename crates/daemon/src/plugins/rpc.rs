//! JSON-RPC 2.0 entre o daemon e um plugin, uma mensagem por linha, nos dois sentidos (decisão 0011).
//!
//! Regras:
//!
//! - **Pedidos simultâneos** nos dois sentidos, casados pelo `id`. Os pedidos do daemon ficam num mapa de
//!   pendentes (cada um com um `oneshot`) e têm prazo; quando a conexão fecha (o processo morreu, a saída
//!   fechou ou o protocolo foi violado), **todo pendente recebe erro** na hora, e pedido novo falha sem
//!   esperar.
//! - **Teto de linha** de [`MAX_LINE`] bytes (ou o de [`Handler::max_line`]), lido com [`CappedLines`]: o que passa disso é descartado sem
//!   ir para a memória e vira um aviso no log do plugin (a linha conta como inválida).
//! - **Linha que não é JSON-RPC** é registrada (cortada) e ignorada; depois de [`MAX_BAD_LINES`] seguidas,
//!   a conexão fecha e o hospedeiro encerra o plugin. Resposta a um `id` desconhecido (um pedido que já
//!   passou do prazo) só é registrada.
//! - **Pedidos do plugin** vão para o [`Handler`], cada um na própria tarefa, até [`MAX_INCOMING`] ao
//!   mesmo tempo; acima disso a resposta é o erro [`BUSY`] na hora. Notificações (sem `id`) não têm
//!   resposta.
//!
//! O transporte é qualquer par leitor/escritor: no hospedeiro, a saída e a entrada padrão do processo; nos
//! testes, um `tokio::io::duplex`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use av_core::plugin_usage::UsageOutcome;
use av_core::process::{CappedLines, Line};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Semaphore, mpsc, oneshot, watch};

/// Teto de uma linha que o plugin manda.
pub const MAX_LINE: usize = 1024 * 1024;
/// Linhas inválidas seguidas antes de a conexão fechar.
pub const MAX_BAD_LINES: usize = 20;
/// Pedidos do plugin atendidos ao mesmo tempo (a ponte para a API é o único método com espera).
pub const MAX_INCOMING: usize = 8;
/// Mensagens do daemon na fila de escrita (o plugin que não lê a entrada trava quem manda).
const OUTGOING_QUEUE: usize = 256;
/// Caracteres da mensagem de erro do plugin, que chega ao usuário.
const ERROR_CHARS: usize = 1000;

/// Códigos de erro do JSON-RPC (os de -32000 a -32099 são do agent-vision).
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL: i64 = -32603;
/// A conexão fechou antes da resposta.
pub const CLOSED: i64 = -32000;
/// O outro lado não respondeu no prazo.
pub const TIMEOUT: i64 = -32001;
/// Pedidos demais ao mesmo tempo.
pub const BUSY: i64 = -32002;
/// A ponte recusou o pedido (caminho, tamanho, prazo).
pub const REFUSED: i64 = -32003;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    /// A causa que o daemon viu, para a medição ([`super::telemetry`]). Não vai ao plugin.
    pub cause: Option<UsageOutcome>,
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), cause: None }
    }

    pub(crate) fn because(self, cause: UsageOutcome) -> Self {
        Self { cause: Some(cause), ..self }
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

/// Quem atende o que o plugin pede.
pub trait Handler: Send + Sync + 'static {
    /// Um pedido (com `id`); o resultado vira a resposta.
    fn request(&self, method: String, params: Value) -> BoxFuture<'static, Result<Value, RpcError>>;
    /// Uma notificação (sem `id`).
    fn notification(&self, method: String, params: Value);
    /// Pedidos do plugin atendidos ao mesmo tempo; o que passa leva [`BUSY`].
    fn max_incoming(&self) -> usize {
        MAX_INCOMING
    }
    /// O código de erro de uma resposta, como o daemon o entende. Quem não segue os códigos deste módulo pode usar os mesmos
    /// números com outro sentido.
    fn remote_code(&self, code: i64) -> i64 {
        code
    }
    /// Teto de uma linha que o outro lado manda.
    fn max_line(&self) -> usize {
        MAX_LINE
    }
}

/// Para onde vão os avisos da conexão (linhas inválidas, linha longa demais...).
pub type Logger = Arc<dyn Fn(String) + Send + Sync>;

type Pending = HashMap<u64, oneshot::Sender<Result<Value, RpcError>>>;

struct Shared {
    out: mpsc::Sender<String>,
    /// `None` depois de fechada: ninguém mais entra.
    pending: Mutex<Option<Pending>>,
    next_id: AtomicU64,
    /// Motivo do fechamento (`None` enquanto aberta).
    closed: watch::Sender<Option<String>>,
}

/// O lado do daemon de uma conexão: faz pedidos e notificações ao plugin. Clonável.
#[derive(Clone)]
pub struct Peer {
    pub(super) usage: Option<super::telemetry::Recorder>,
    pub protocol: Value,
    pub pid: Option<u32>,
    shared: Arc<Shared>,
}

impl Peer {
    /// Pede `method` ao plugin e espera a resposta até `timeout`.
    pub async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, RpcError> {
        let span = self.usage.as_ref().map(|usage| usage.request(method));
        let reply = self.send_request(method, params, timeout, false).await;
        if let Some(span) = span {
            span.finish(&reply);
        }
        reply
    }

    /// Como [`request`](Self::request), para um servidor MCP: se o prazo vence ou quem pediu desiste, ele recebe
    /// `notifications/cancelled` e pode parar o trabalho.
    pub(crate) async fn request_cancellable(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, RpcError> {
        self.send_request(method, params, timeout, true).await
    }

    pub fn supports(&self, name: &str) -> bool {
        self.protocol["capabilities"].as_array().is_some_and(|c|c.iter().any(|v|v==name))
    }

    async fn send_request(&self, method: &str, params: Value, timeout: Duration, tell: bool) -> Result<Value, RpcError> {
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.shared.pending.lock().unwrap();
            let Some(map) = pending.as_mut() else { return Err(self.closed_error()) };
            map.insert(id, tx);
        }
        // Garante remoção de `pending` mesmo quando a future é cancelada/dropada (ex.: abort ou select!).
        struct Forget<'a> {
            peer: &'a Peer,
            id: u64,
            tell: bool,
        }
        impl Drop for Forget<'_> {
            fn drop(&mut self) {
                if self.peer.forget(self.id) && self.tell {
                    let _ = self.peer.notify("notifications/cancelled", json!({ "requestId": self.id, "reason": "sem resposta a tempo ou pedido largado" }));
                }
            }
        }
        let _guard = Forget { peer: self, id, tell };
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
        // O prazo inclui o envio. Um processo que parou de ler não pode travar a fila.
        let wait = async {
            self.shared.out.send(line).await.map_err(|_| self.closed_error())?;
            rx.await.map_err(|_| self.closed_error())?
        };
        match tokio::time::timeout(timeout, wait).await {
            Ok(result) => result,
            Err(_) => {
                Err(RpcError::new(TIMEOUT, format!("o plugin não respondeu a {method} em {} s", timeout.as_secs_f32())))
            }
        }
    }

    /// Notificação ao plugin (sem resposta). Falha se a conexão fechou ou a fila de escrita está cheia.
    pub fn notify(&self, method: &str, params: Value) -> Result<(), RpcError> {
        if self.is_closed() {
            return Err(self.closed_error());
        }
        let line = json!({ "jsonrpc": "2.0", "method": method, "params": params }).to_string();
        self.shared
            .out
            .try_send(line)
            .map_err(|_| RpcError::new(BUSY, "a fila de mensagens para o plugin está cheia"))
    }

    pub fn is_closed(&self) -> bool {
        self.shared.closed.borrow().is_some()
    }

    /// Espera a conexão fechar e devolve o motivo.
    pub async fn closed(&self) -> String {
        let mut rx = self.shared.closed.subscribe();
        loop {
            if let Some(reason) = rx.borrow_and_update().clone() {
                return reason;
            }
            if rx.changed().await.is_err() {
                return "conexão encerrada".into();
            }
        }
    }

    /// Fecha a conexão: os pendentes recebem erro e a leitura para. O primeiro motivo vale.
    pub fn close(&self, reason: impl Into<String>) {
        let reason = reason.into();
        let drained = self.shared.pending.lock().unwrap().take();
        self.shared.closed.send_if_modified(|current| {
            if current.is_some() {
                return false;
            }
            *current = Some(reason.clone());
            true
        });
        let error = self.closed_error();
        for (_, tx) in drained.into_iter().flatten() {
            let _ = tx.send(Err(error.clone()));
        }
    }

    /// `true` se o pedido ainda esperava a resposta.
    fn forget(&self, id: u64) -> bool {
        self.shared.pending.lock().unwrap().as_mut().is_some_and(|map| map.remove(&id).is_some())
    }

    fn closed_error(&self) -> RpcError {
        let reason = self.shared.closed.borrow().clone().unwrap_or_else(|| "conexão encerrada".into());
        RpcError::new(CLOSED, format!("o plugin não está mais conectado: {reason}"))
    }

    /// Entrega a resposta `id`; `false` se ninguém esperava por ela.
    fn resolve(&self, id: u64, result: Result<Value, RpcError>) -> bool {
        let tx = self.shared.pending.lock().unwrap().as_mut().and_then(|map| map.remove(&id));
        tx.is_some_and(|tx| tx.send(result).is_ok())
    }
}

/// Liga a conexão: `reader` é o que o plugin escreve (a saída dele), `writer` o que ele lê.
pub fn start<R, W>(reader: R, writer: W, handler: Arc<dyn Handler>, log: Logger) -> Peer
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (out, rx) = mpsc::channel(OUTGOING_QUEUE);
    let (closed, _) = watch::channel(None);
    let peer = Peer {
        usage: None, protocol: Value::Null, pid: None,
        shared: Arc::new(Shared { out, pending: Mutex::new(Some(HashMap::new())), next_id: AtomicU64::new(1), closed }),
    };
    tokio::spawn(write_loop(writer, rx, peer.clone()));
    tokio::spawn(read_loop(reader, peer.clone(), handler, log));
    peer
}

async fn write_loop<W: AsyncWrite + Unpin>(mut writer: W, mut rx: mpsc::Receiver<String>, peer: Peer) {
    let mut closed = peer.shared.closed.subscribe();
    loop {
        let line = tokio::select! {
            line = rx.recv() => line,
            _ = closed.wait_for(Option::is_some) => None,
        };
        let Some(mut line) = line else { break };
        line.push('\n');
        if let Err(e) = async {
            writer.write_all(line.as_bytes()).await?;
            writer.flush().await
        }
        .await
        {
            peer.close(format!("não deu para escrever na entrada do plugin: {e}"));
            break;
        }
    }
    let _ = writer.shutdown().await;
}

async fn read_loop<R: AsyncRead + Unpin>(reader: R, peer: Peer, handler: Arc<dyn Handler>, log: Logger) {
    let max_line = handler.max_line();
    let mut lines = CappedLines::new(reader, max_line);
    let mut closed = peer.shared.closed.subscribe();
    let incoming = Arc::new(Semaphore::new(handler.max_incoming()));
    let bad = AtomicUsize::new(0);
    let reason = loop {
        let line = tokio::select! {
            line = lines.next_line() => line,
            _ = closed.wait_for(Option::is_some) => return,
        };
        let text = match line {
            Ok(Some(Line::Text(text))) => text,
            Ok(Some(Line::TooLong(size))) => {
                log(format!("linha de {size} bytes passou do teto de {max_line} bytes e foi descartada"));
                if bad.fetch_add(1, Ordering::Relaxed) + 1 >= MAX_BAD_LINES {
                    break format!("{MAX_BAD_LINES} linhas inválidas seguidas na saída do plugin");
                }
                continue;
            }
            Ok(None) => break "o plugin fechou a saída".into(),
            Err(e) => break format!("falha ao ler a saída do plugin: {e}"),
        };
        if text.trim().is_empty() {
            continue;
        }
        match dispatch(&text, &peer, &handler, &incoming) {
            Ok(()) => bad.store(0, Ordering::Relaxed),
            Err(Dispatch::Late(id)) => {
                bad.store(0, Ordering::Relaxed);
                log(format!("resposta do plugin para um pedido que não espera mais (id {id})"));
            }
            Err(Dispatch::Invalid(why)) => {
                // O logger tira as credenciais antes de cortar a linha: cortar aqui primeiro deixaria o
                // começo de uma credencial que caísse no meio do corte.
                log(format!("linha ignorada ({why}): {}", for_log(&text)));
                if bad.fetch_add(1, Ordering::Relaxed) + 1 >= MAX_BAD_LINES {
                    break format!("{MAX_BAD_LINES} linhas inválidas seguidas na saída do plugin");
                }
            }
        }
    };
    peer.close(reason);
}

enum Dispatch {
    Invalid(&'static str),
    Late(u64),
}

/// Uma mensagem do plugin: resposta a um pedido do daemon, pedido ou notificação.
fn dispatch(text: &str, peer: &Peer, handler: &Arc<dyn Handler>, incoming: &Arc<Semaphore>) -> Result<(), Dispatch> {
    let Ok(Value::Object(mut msg)) = serde_json::from_str::<Value>(text) else {
        return Err(Dispatch::Invalid("não é um objeto JSON"));
    };
    if msg.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(Dispatch::Invalid("falta \"jsonrpc\": \"2.0\""));
    }
    let params = msg.remove("params").unwrap_or(Value::Null);
    match (msg.remove("method"), msg.remove("id")) {
        (Some(Value::String(method)), None) => {
            handler.notification(method, params);
            Ok(())
        }
        (Some(Value::String(method)), Some(id @ (Value::Number(_) | Value::String(_)))) => {
            let Ok(permit) = incoming.clone().try_acquire_owned() else {
                let error = RpcError::new(BUSY, format!("o plugin passou de {} pedidos ao mesmo tempo", handler.max_incoming()));
                // Sem vaga, sem tarefa: com a fila de escrita cheia, a resposta é descartada.
                let _ = peer.shared.out.try_send(reply(id, Err(error)));
                return Ok(());
            };
            let (peer, future) = (peer.clone(), handler.request(method, params));
            tokio::spawn(async move {
                let result = future.await;
                // A vaga só sai depois de a resposta entrar na fila: um plugin que não lê a entrada não
                // acumula respostas sem teto.
                let _ = peer.shared.out.send(reply(id, result)).await;
                drop(permit);
            });
            Ok(())
        }
        (Some(_), _) => Err(Dispatch::Invalid("método ou id com tipo errado")),
        (None, Some(Value::Number(id))) => {
            let Some(id) = id.as_u64() else { return Err(Dispatch::Invalid("id de resposta fora do formato")) };
            // Há quem mande `"error": null` junto do `result`.
            let result = match (msg.remove("result"), msg.remove("error").filter(|e| !e.is_null())) {
                (Some(result), None) => Ok(result),
                (None, Some(error)) => Err(RpcError::new(
                    handler.remote_code(error["code"].as_i64().unwrap_or(INTERNAL)),
                    error["message"].as_str().map_or_else(|| "erro sem mensagem".to_owned(), cut),
                )),
                _ => return Err(Dispatch::Invalid("resposta sem result nem error")),
            };
            if peer.resolve(id, result) { Ok(()) } else { Err(Dispatch::Late(id)) }
        }
        (None, _) => Err(Dispatch::Invalid("nem pedido nem resposta")),
    }
}

/// A linha de resposta a um pedido do plugin.
fn reply(id: Value, result: Result<Value, RpcError>) -> String {
    let message = match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": e.code, "message": e.message } }),
    };
    message.to_string()
}

/// Um trecho da linha para o log, folgado: o logger tira as credenciais e só depois corta no teto dele.
fn for_log(text: &str) -> String {
    text.chars().take(2 * super::logs::MAX_LINE_CHARS).collect()
}

/// O começo da mensagem, sem caracteres de controle.
fn cut(text: &str) -> String {
    let mut out: String = text.chars().take(ERROR_CHARS).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if text.chars().count() > ERROR_CHARS {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader, DuplexStream};

    /// Atende `soma` (pedido) e guarda as notificações.
    struct Soma {
        notes: Mutex<Vec<String>>,
    }

    impl Handler for Soma {
        fn request(&self, method: String, params: Value) -> BoxFuture<'static, Result<Value, RpcError>> {
            Box::pin(async move {
                match method.as_str() {
                    "soma" => {
                        // Demora o tempo pedido: pedidos simultâneos terminam fora de ordem.
                        tokio::time::sleep(Duration::from_millis(params["ms"].as_u64().unwrap_or(0))).await;
                        Ok(json!(params["a"].as_i64().unwrap() + params["b"].as_i64().unwrap()))
                    }
                    _ => Err(RpcError::new(METHOD_NOT_FOUND, "não existe")),
                }
            })
        }
        fn notification(&self, method: String, _: Value) {
            self.notes.lock().unwrap().push(method);
        }
    }

    struct Conexao {
        peer: Peer,
        handler: Arc<Soma>,
        logs: Arc<Mutex<Vec<String>>>,
        /// Lado do "plugin": o que o daemon escreve chega em `de_daemon`; `para_daemon` é a saída dele.
        de_daemon: tokio::io::Lines<BufReader<tokio::io::ReadHalf<DuplexStream>>>,
        para_daemon: tokio::io::WriteHalf<DuplexStream>,
    }

    fn conectar() -> Conexao {
        let (daemon, plugin) = tokio::io::duplex(4 * MAX_LINE);
        let (leitura, escrita) = tokio::io::split(daemon);
        let handler = Arc::new(Soma { notes: Mutex::new(Vec::new()) });
        let logs = Arc::new(Mutex::new(Vec::new()));
        let sink = logs.clone();
        let peer = start(leitura, escrita, handler.clone(), Arc::new(move |l| sink.lock().unwrap().push(l)));
        let (p_leitura, p_escrita) = tokio::io::split(plugin);
        Conexao { peer, handler, logs, de_daemon: BufReader::new(p_leitura).lines(), para_daemon: p_escrita }
    }

    impl Conexao {
        async fn enviar(&mut self, v: Value) {
            self.para_daemon.write_all(format!("{v}\n").as_bytes()).await.unwrap();
        }
        async fn receber(&mut self) -> Value {
            let line = tokio::time::timeout(Duration::from_secs(5), self.de_daemon.next_line()).await.unwrap().unwrap().unwrap();
            serde_json::from_str(&line).unwrap()
        }
    }

    #[tokio::test]
    async fn pedidos_simultaneos_nos_dois_sentidos() {
        let mut c = conectar();
        let segundo = Duration::from_secs(5);
        // O daemon pede duas coisas; o plugin responde fora de ordem.
        let (p1, p2) = (c.peer.clone(), c.peer.clone());
        let a = tokio::spawn(async move { p1.request("a", json!(1), segundo).await });
        let b = tokio::spawn(async move { p2.request("b", json!(2), segundo).await });
        let (m1, m2) = (c.receber().await, c.receber().await);
        // Enquanto isso, o plugin pede duas somas (a primeira mais lenta) e manda uma notificação.
        c.enviar(json!({ "jsonrpc": "2.0", "id": "x", "method": "soma", "params": { "a": 1, "b": 2, "ms": 200 } })).await;
        c.enviar(json!({ "jsonrpc": "2.0", "id": 7, "method": "soma", "params": { "a": 3, "b": 4 } })).await;
        c.enviar(json!({ "jsonrpc": "2.0", "method": "log", "params": {} })).await;
        for m in [&m2, &m1] {
            c.enviar(json!({ "jsonrpc": "2.0", "id": m["id"], "result": m["method"] })).await;
        }
        assert_eq!(a.await.unwrap().unwrap(), json!("a"));
        assert_eq!(b.await.unwrap().unwrap(), json!("b"));
        let (r1, r2) = (c.receber().await, c.receber().await);
        assert_eq!((r1["id"].clone(), r1["result"].clone()), (json!(7), json!(7)), "a rápida volta primeiro");
        assert_eq!((r2["id"].clone(), r2["result"].clone()), (json!("x"), json!(3)));
        assert_eq!(*c.handler.notes.lock().unwrap(), ["log"]);
        // Método desconhecido: erro com o mesmo id.
        c.enviar(json!({ "jsonrpc": "2.0", "id": 9, "method": "nada" })).await;
        let r = c.receber().await;
        assert_eq!((r["id"].clone(), r["error"]["code"].clone()), (json!(9), json!(METHOD_NOT_FOUND)));
    }

    #[tokio::test]
    async fn conexao_fechada_da_erro_a_todos_os_pendentes() {
        let mut c = conectar();
        let pedidos: Vec<_> = (0..5)
            .map(|i| {
                let peer = c.peer.clone();
                tokio::spawn(async move { peer.request("espera", json!(i), Duration::from_secs(30)).await })
            })
            .collect();
        for _ in 0..5 {
            c.receber().await;
        }
        // O "processo" morre: a saída dele fecha.
        c.para_daemon.shutdown().await.unwrap();
        for pedido in pedidos {
            let erro = tokio::time::timeout(Duration::from_secs(5), pedido).await.unwrap().unwrap().unwrap_err();
            assert_eq!(erro.code, CLOSED);
            assert!(erro.message.contains("fechou a saída"), "{erro}");
        }
        assert!(c.peer.is_closed());
        let erro = c.peer.request("depois", json!(null), Duration::from_secs(1)).await.unwrap_err();
        assert_eq!(erro.code, CLOSED);
        assert!(c.peer.notify("depois", json!(null)).is_err());
    }

    #[tokio::test]
    async fn resposta_com_error_nulo_vale_pelo_result() {
        let mut c = conectar();
        let peer = c.peer.clone();
        let pedido = tokio::spawn(async move { peer.request("x", json!(null), Duration::from_secs(5)).await });
        let id = c.receber().await["id"].clone();
        c.enviar(json!({ "jsonrpc": "2.0", "id": id, "result": { "ok": 1 }, "error": null })).await;
        assert_eq!(pedido.await.unwrap().unwrap()["ok"], 1);
    }

    #[tokio::test]
    async fn prazo_vencido_libera_o_pendente() {
        let mut c = conectar();
        let erro = c.peer.request("lento", json!(null), Duration::from_millis(50)).await.unwrap_err();
        assert_eq!(erro.code, TIMEOUT);
        // A resposta atrasada só vai para o log.
        let pedido = c.receber().await;
        c.enviar(json!({ "jsonrpc": "2.0", "id": pedido["id"], "result": 1 })).await;
        c.enviar(json!({ "jsonrpc": "2.0", "id": 1, "method": "soma", "params": { "a": 1, "b": 1 } })).await;
        assert_eq!(c.receber().await["result"], 2);
        assert!(c.logs.lock().unwrap().iter().any(|l| l.contains("não espera mais")));
        assert!(!c.peer.is_closed());
    }

    #[tokio::test]
    async fn linha_gigante_e_descartada_sem_fechar() {
        let mut c = conectar();
        let gigante = format!("{{\"jsonrpc\":\"2.0\",\"method\":\"log\",\"params\":\"{}\"}}\n", "x".repeat(MAX_LINE + 10));
        c.para_daemon.write_all(gigante.as_bytes()).await.unwrap();
        c.enviar(json!({ "jsonrpc": "2.0", "id": 1, "method": "soma", "params": { "a": 2, "b": 2 } })).await;
        assert_eq!(c.receber().await["result"], 4);
        assert!(c.logs.lock().unwrap().iter().any(|l| l.contains("passou do teto")), "{:?}", c.logs.lock().unwrap());
        assert!(c.handler.notes.lock().unwrap().is_empty(), "a linha gigante não chegou ao handler");
        assert!(!c.peer.is_closed());
    }

    #[tokio::test]
    async fn lixo_e_ignorado_e_lixo_demais_fecha() {
        let mut c = conectar();
        c.para_daemon.write_all(b"isto nao e json\n{\"id\":1}\n\n[1,2]\n").await.unwrap();
        c.enviar(json!({ "jsonrpc": "2.0", "id": 1, "method": "soma", "params": { "a": 5, "b": 5 } })).await;
        assert_eq!(c.receber().await["result"], 10);
        assert!(!c.peer.is_closed());
        assert_eq!(c.logs.lock().unwrap().iter().filter(|l| l.starts_with("linha ignorada")).count(), 3);
        for _ in 0..MAX_BAD_LINES {
            c.para_daemon.write_all(b"lixo\n").await.unwrap();
        }
        let motivo = tokio::time::timeout(Duration::from_secs(5), c.peer.closed()).await.unwrap();
        assert!(motivo.contains("linhas inválidas"), "{motivo}");
    }

    #[tokio::test]
    async fn pedidos_demais_do_plugin_levam_busy() {
        let mut c = conectar();
        for i in 0..MAX_INCOMING + 2 {
            c.enviar(json!({ "jsonrpc": "2.0", "id": i, "method": "soma", "params": { "a": 0, "b": 0, "ms": 300 } })).await;
        }
        let mut busy = 0;
        for _ in 0..MAX_INCOMING + 2 {
            if c.receber().await["error"]["code"] == BUSY {
                busy += 1;
            }
        }
        assert_eq!(busy, 2);
    }

    #[tokio::test]
    async fn cancelar_future_remove_pedido_de_pending() {
        let mut c = conectar();
        let peer = c.peer.clone();
        let task = tokio::spawn(async move { peer.request("lento", json!(null), Duration::from_secs(30)).await });
        let _pedido = c.receber().await;
        assert_eq!(c.peer.shared.pending.lock().unwrap().as_ref().unwrap().len(), 1);
        task.abort();
        let _ = task.await;
        assert_eq!(
            c.peer.shared.pending.lock().unwrap().as_ref().unwrap().len(),
            0,
            "pedido cancelado não pode vazar em pending"
        );
    }
}
