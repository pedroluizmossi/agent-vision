//! Servidores MCP por stdio das conexões (decisão 0013).
//!
//! Regras:
//!
//! - **Roda como o usuário, sem sandbox**, com a mesma confiança de quando a CLI do agent o roda: só o
//!   token mestre cadastra uma conexão. O processo recebe o ambiente do daemon, as variáveis da conexão e
//!   a credencial (na variável que a conexão escolher), e roda na pasta da conexão ou no `HOME`.
//! - O programa do comando é procurado como o sistema procura (`av_core::process::resolve_program`): no
//!   Windows, com o `PATHEXT` (o `npx` é `npx.cmd`). Um `.cmd`/`.bat` roda pelo `cmd.exe`, e o `Command` do
//!   Rust recusa argumento que o `cmd.exe` leria como sintaxe; a mensagem diz isso, e a regra não é afrouxada.
//! - **Um processo por conexão**, compartilhado por todas as tarefas e pelo terminal. Mudou a definição
//!   ou o valor da credencial, o processo é trocado. Ocioso por mais que `idle` (`AV_STDIO_IDLE_SECS`),
//!   é encerrado; o próximo uso abre outro. Com uma chamada em andamento ou subindo, ele não está ocioso.
//! - **A subida corre à parte** ([`Server::state`]): quem pede o catálogo espera só o próprio prazo; um
//!   `npx` que baixa o pacote na primeira vez continua subindo, e o pedido seguinte já o acha pronto.
//! - **A subida que falhou vale por [`FAILURE_TTL`]**, como no HTTP: o catálogo é montado a cada mensagem, e sem isso um
//!   servidor quebrado abriria um processo e atrasaria toda chamada de ferramenta. Mudar a conexão tenta na hora.
//! - Fala JSON-RPC uma mensagem por linha pelo [`crate::plugins::rpc`] (o mesmo teto de linhas inválidas; o de linha é o das
//!   respostas HTTP, porque uma imagem passa do dos plugins). Pedidos do servidor: `ping` e `roots/list` (sem raízes); o resto recebe "método
//!   não suportado". `notifications/tools/list_changed` faz o catálogo ser relido.
//! - A saída de erro fica num buffer das últimas [`STDERR_LINES`] linhas, que entra na mensagem quando a
//!   subida falha.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use av_core::process::{CappedLines, Line};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::sync::watch;

use av_core::connections::ToolOutcome;

use crate::tool_calls::CallError;
use crate::plugins::rpc::{self, Handler, Peer, RpcError};
use crate::tool_sources::{FAILURE_TTL, SourceCatalog};

/// Prazo da subida (`initialize` e o primeiro `tools/list`), contando um `npx` que baixa o pacote.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(120);
/// Linhas da saída de erro guardadas por servidor.
const STDERR_LINES: usize = 40;
/// Teto de uma linha da saída de erro.
const STDERR_LINE: usize = 16 * 1024;
/// Quanto se espera o fim da saída de erro de um servidor que acabou de fechar.
const STDERR_WAIT: Duration = Duration::from_millis(50);
/// Páginas de `tools/list` lidas (cada uma com o `nextCursor` da anterior).
pub(crate) const MAX_PAGES: usize = 10;
/// Padrão de `AV_STDIO_IDLE_SECS`.
pub(crate) const DEFAULT_IDLE_SECS: u64 = 600;

/// O que define um processo: mudou, troca o processo.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Spec {
    pub command: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub cwd: Option<String>,
    /// Variável e valor da credencial.
    pub secret: Option<(String, String)>,
}

#[derive(Clone)]
enum State {
    Starting,
    Ready(SourceCatalog),
    /// `until`: até quando a falha vale sem tentar de novo; `None`, o próximo uso já abre outro processo.
    Failed { error: String, until: Option<Instant> },
}

struct Server {
    spec: Spec,
    peer: Mutex<Option<Peer>>,
    child: Mutex<Option<av_core::process::Spawned>>,
    state: watch::Sender<State>,
    last_used: Mutex<Instant>,
    stderr: Arc<Mutex<VecDeque<String>>>,
    listing: Mutex<Listing>,
    /// Chamadas de ferramenta em andamento.
    calls: AtomicUsize,
}

fn push_line(buffer: &Mutex<VecDeque<String>>, line: &str) {
    let mut buffer = buffer.lock().unwrap();
    if buffer.len() == STDERR_LINES {
        buffer.pop_front();
    }
    buffer.push_back(line.chars().take(500).collect());
}

/// Uma chamada em andamento: enquanto existe, o servidor não é recolhido.
struct InUse(Arc<Server>);

impl InUse {
    fn new(server: Arc<Server>) -> Self {
        server.calls.fetch_add(1, Ordering::Relaxed);
        Self(server)
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        self.0.touch();
        self.0.calls.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A leitura do catálogo: uma de cada vez, e o aviso que chega durante ela pede mais uma no fim.
struct Listing {
    busy: bool,
    again: bool,
}

impl Server {
    /// A lista de ferramentas mudou: relê, uma vez só para vários avisos juntos. As instruções vêm do `initialize` e não
    /// mudam com a lista.
    fn relist(self: &Arc<Self>) {
        {
            let mut listing = self.listing.lock().unwrap();
            if listing.busy {
                listing.again = true;
                return;
            }
            listing.busy = true;
        }
        let mut instructions = None;
        self.state.send_modify(|state| {
            if let State::Ready(catalog) = state {
                instructions = catalog.instructions.take();
                *state = State::Starting;
            }
        });
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            while let Some(server) = weak.upgrade()
                && let Some(peer) = server.peer()
            {
                let listed = list_tools(&peer).await;
                let mut listing = server.listing.lock().unwrap();
                if std::mem::take(&mut listing.again) {
                    continue;
                }
                listing.busy = false;
                server.state.send_replace(match listed {
                    Ok(tools) => State::Ready(SourceCatalog { tools, instructions, skipped: Vec::new() }),
                    Err(error) => State::Failed { error, until: None },
                });
                return;
            }
            // O processo fechou no meio: sem gravar a falha, quem pede o catálogo esperaria esta leitura para sempre.
            if let Some(server) = weak.upgrade() {
                server.listing.lock().unwrap().busy = false;
                server.state.send_replace(State::Failed { error: "o servidor fechou enquanto a lista de ferramentas era relida".into(), until: None });
            }
        });
    }

    fn touch(&self) {
        *self.last_used.lock().unwrap() = Instant::now();
    }

    fn peer(&self) -> Option<Peer> {
        self.peer.lock().unwrap().clone().filter(|p| !p.is_closed())
    }

    fn note(&self, line: String) {
        push_line(&self.stderr, &line);
    }

    /// As últimas linhas da saída de erro, para o fim de uma mensagem; vazio sem nenhuma.
    fn stderr_note(&self) -> String {
        let lines = self.stderr.lock().unwrap();
        let tail = lines.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join(" | ");
        if tail.is_empty() { tail } else { format!(" (saída de erro: {})", av_core::redaction::redact(&tail)) }
    }

    /// Serve ao próximo uso: subindo, de pé, ou com uma falha que ainda vale.
    fn usable(&self) -> bool {
        match &*self.state.borrow() {
            State::Starting => true,
            State::Ready(_) => self.peer().is_some(),
            State::Failed { until, .. } => until.is_some_and(|until| Instant::now() < until),
        }
    }

    fn idle_for(&self, idle: Duration) -> bool {
        self.calls.load(Ordering::Relaxed) == 0
            && !matches!(&*self.state.borrow(), State::Starting)
            && self.last_used.lock().unwrap().elapsed() > idle
    }

    async fn stop(&self) {
        if let Some(peer) = self.peer.lock().unwrap().take() {
            peer.close("encerrado pelo daemon");
        }
        let child = self.child.lock().unwrap().take();
        if let Some(mut child) = child {
            child.terminate(Duration::from_secs(2)).await;
        }
    }
}

/// Atende o que o servidor pede ao daemon.
struct ServerHandler {
    server: Mutex<Weak<Server>>,
}

impl Handler for ServerHandler {
    fn request(&self, method: String, _params: Value) -> BoxFuture<'static, Result<Value, RpcError>> {
        Box::pin(async move {
            match method.as_str() {
                "ping" => Ok(json!({})),
                "roots/list" => Ok(json!({ "roots": [] })),
                other => Err(RpcError::new(rpc::METHOD_NOT_FOUND, format!("método não suportado: {other}"))),
            }
        })
    }

    fn notification(&self, method: String, params: Value) {
        let Some(server) = self.server.lock().unwrap().upgrade() else { return };
        match method.as_str() {
            "notifications/tools/list_changed" => server.relist(),
            // O erro que o servidor conta pelo protocolo explica uma falha tanto quanto o da saída de erro.
            "notifications/message" if matches!(params["level"].as_str(), Some("error" | "critical" | "alert" | "emergency")) => {
                let data = &params["data"];
                server.note(data.as_str().or_else(|| data["message"].as_str()).map_or_else(|| data.to_string(), str::to_owned));
            }
            _ => {}
        }
    }

    /// Um servidor MCP usa `-32000` para o que quiser: sem trocar, a recusa dele pareceria uma conexão que fechou.
    fn remote_code(&self, code: i64) -> i64 {
        if matches!(code, rpc::CLOSED | rpc::TIMEOUT | rpc::BUSY | rpc::REFUSED) { rpc::INTERNAL } else { code }
    }

    fn max_line(&self) -> usize {
        crate::mcp_client::MAX_RESPONSE_BYTES
    }
}

/// O erro de um pedido da subida ou da lista, sem as palavras do protocolo dos plugins.
fn reason(e: RpcError) -> String {
    match e.code {
        // Quem fechou foi o daemon (log no stdout, linha grande demais): o motivo é a pista de quem escreve o servidor.
        rpc::CLOSED if e.message.contains("linhas inválidas") => {
            e.message.rsplit_once("conectado: ").map_or(e.message.as_str(), |(_, why)| why).replace("plugin", "servidor")
        }
        rpc::CLOSED => "o processo fechou a conexão".into(),
        rpc::TIMEOUT => "não respondeu a tempo".into(),
        _ => e.message,
    }
}

async fn list_tools(peer: &Peer) -> Result<Vec<Value>, String> {
    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let params = match &cursor {
            Some(c) => json!({ "cursor": c }),
            None => json!({}),
        };
        let page = peer.request("tools/list", params, STARTUP_TIMEOUT).await.map_err(reason)?;
        tools.extend(page["tools"].as_array().cloned().unwrap_or_default());
        match page["nextCursor"].as_str() {
            Some(next) if !next.is_empty() => cursor = Some(next.to_owned()),
            _ => break,
        }
    }
    Ok(tools)
}

fn home() -> PathBuf {
    av_core::paths::home().unwrap_or_else(|| PathBuf::from("/"))
}

fn expand(path: &str) -> PathBuf {
    av_core::paths::expand_home_in(path, Some(&home()))
}

/// A subida falhou.
fn failed(error: String) -> State {
    State::Failed { error, until: Some(Instant::now() + FAILURE_TTL) }
}

/// Abre o processo e conversa até ter o catálogo.
async fn start(server: Arc<Server>, label: String) {
    let spec = &server.spec;
    let (first, args) = spec.command.split_first().expect("comando validado");
    let cwd = spec.cwd.as_deref().map_or_else(home, expand);
    // No Windows, `npx` é `npx.cmd`: o programa é procurado com o `PATHEXT`.
    let program = av_core::process::resolve_program(&expand(first), &cwd);
    let mut command = tokio::process::Command::new(&program);
    command
        .args(args)
        .envs(&spec.env)
        .current_dir(&cwd)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    if let Some((var, value)) = &spec.secret {
        command.env(var, value);
    }
    // Árvore própria, como as outras CLIs abertas pelo daemon (grupo de processos, ou Job Object no Windows).
    let mut child = match av_core::process::spawn(&mut command) {
        Ok(child) => child,
        Err(e) => {
            server.state.send_replace(failed(format!(
                "não deu para abrir {label} ({first}): {}",
                av_core::process::spawn_error(&program, &e)
            )));
            return;
        }
    };
    let stdout = child.stdout.take().expect("stdout com pipe");
    let stdin = child.stdin.take().expect("stdin com pipe");
    if let Some(stderr) = child.stderr.take() {
        let buffer = server.stderr.clone();
        tokio::spawn(async move {
            // Texto fora de UTF-8 ou uma linha enorme não param a leitura: com o pipe fechado, o servidor cairia.
            let mut lines = CappedLines::new(stderr, STDERR_LINE);
            while let Ok(Some(line)) = lines.next_line().await {
                let line = match line {
                    Line::Text(line) => line,
                    Line::TooLong(bytes) => format!("(linha de {bytes} bytes)"),
                };
                push_line(&buffer, &line);
            }
        });
    }
    let handler = Arc::new(ServerHandler { server: Mutex::new(Arc::downgrade(&server)) });
    let log_label = label.clone();
    let peer = rpc::start(stdout, stdin, handler, Arc::new(move |line| tracing::debug!(server = %log_label, "{line}")));
    *server.child.lock().unwrap() = Some(child);
    *server.peer.lock().unwrap() = Some(peer.clone());
    let started = tokio::time::timeout(STARTUP_TIMEOUT, async {
        let init = peer
            .request(
                "initialize",
                json!({
                    "protocolVersion": crate::mcp_client::PROTOCOL_VERSION,
                    "capabilities": {
                        "roots": { "listChanged": false },
                        "extensions": {
                            "io.modelcontextprotocol/ui": { "mimeTypes": ["text/html;profile=mcp-app"] }
                        }
                    },
                    "clientInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") },
                }),
                STARTUP_TIMEOUT,
            )
            .await
            .map_err(reason)?;
        let _ = peer.notify("notifications/initialized", json!({}));
        let tools = list_tools(&peer).await?;
        Ok::<_, String>(SourceCatalog { tools, instructions: init["instructions"].as_str().map(str::to_owned), skipped: Vec::new() })
    })
    .await;
    let state = match started {
        Ok(Ok(catalog)) => State::Ready(catalog),
        Ok(Err(e)) => {
            if peer.is_closed() {
                // Como nas chamadas: a saída de erro vem por outro pipe.
                tokio::time::sleep(STDERR_WAIT).await;
            }
            failed(format!("{label} não subiu: {e}{}", server.stderr_note()))
        }
        Err(_) => failed(format!("{label} não respondeu em {} s ao subir", STARTUP_TIMEOUT.as_secs())),
    };
    if matches!(state, State::Failed { .. }) {
        server.stop().await;
    }
    let again = {
        let mut listing = server.listing.lock().unwrap();
        listing.busy = false;
        std::mem::take(&mut listing.again)
    };
    let ready = matches!(state, State::Ready(_));
    server.state.send_replace(state);
    // A lista mudou enquanto o servidor subia.
    if again && ready {
        server.relist();
    }
}

/// Os processos das conexões stdio.
pub(crate) struct StdioPool {
    idle: Duration,
    servers: Mutex<HashMap<String, Arc<Server>>>,
    reaper: std::sync::Once,
}

impl StdioPool {
    pub(crate) fn new(idle: Duration) -> Self {
        Self { idle, servers: Mutex::default(), reaper: std::sync::Once::new() }
    }

    /// O servidor da conexão `name` com esta definição, aberto se preciso.
    fn server(self: &Arc<Self>, name: &str, spec: Spec) -> Arc<Server> {
        self.reaper.call_once(|| {
            let pool = Arc::downgrade(self);
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_secs(30));
                loop {
                    tick.tick().await;
                    let Some(pool) = pool.upgrade() else { return };
                    pool.reap().await;
                }
            });
        });
        let mut servers = self.servers.lock().unwrap();
        if let Some(server) = servers.get(name)
            && server.spec == spec
            && server.usable()
        {
            server.touch();
            return server.clone();
        }
        let server = Arc::new(Server {
            spec,
            peer: Mutex::new(None),
            child: Mutex::new(None),
            state: watch::channel(State::Starting).0,
            last_used: Mutex::new(Instant::now()),
            stderr: Arc::default(),
            // A subida lê a primeira lista.
            listing: Mutex::new(Listing { busy: true, again: false }),
            calls: AtomicUsize::new(0),
        });
        if let Some(old) = servers.insert(name.to_owned(), server.clone()) {
            tokio::spawn(async move { old.stop().await });
        }
        tokio::spawn(start(server.clone(), format!("o servidor MCP {name}")));
        server
    }

    async fn reap(&self) {
        let idle: Vec<Arc<Server>> = {
            let mut servers = self.servers.lock().unwrap();
            let stale: Vec<String> = servers
                .iter()
                .filter(|(_, s)| s.idle_for(self.idle))
                .map(|(name, _)| name.clone())
                .collect();
            stale.iter().filter_map(|name| servers.remove(name)).collect()
        };
        for server in idle {
            server.stop().await;
        }
    }

    /// O catálogo do servidor (espera a subida até `timeout`).
    pub(crate) async fn catalog(self: &Arc<Self>, name: &str, spec: Spec, timeout: Duration) -> Result<SourceCatalog, String> {
        self.ready(name, spec, timeout, SourceCatalog::clone).await
    }

    /// Espera a subida até `timeout` e devolve o que `read` tira do catálogo: uma chamada não precisa da cópia dele.
    async fn ready<T>(self: &Arc<Self>, name: &str, spec: Spec, timeout: Duration, read: impl Fn(&SourceCatalog) -> T) -> Result<T, String> {
        let server = self.server(name, spec);
        let mut rx = server.state.subscribe();
        // Num bloco: a referência do `watch` não pode atravessar o `stop().await` lá embaixo.
        let failure = {
            let waited = tokio::time::timeout(timeout, rx.wait_for(|s| !matches!(s, State::Starting))).await;
            match waited {
                Ok(Ok(state)) => match &*state {
                    State::Ready(catalog) => return Ok(read(catalog)),
                    State::Failed { error, until } => (error.clone(), until.is_some()),
                    State::Starting => unreachable!("esperou sair de Starting"),
                },
                Ok(Err(_)) => ("o servidor foi encerrado".to_owned(), false),
                Err(_) => return Err(format!("o servidor MCP {name} ainda está subindo; tente de novo em instantes")),
            }
        };
        match failure {
            // A subida que falhou já parou o processo, e fica guardada até o prazo dela.
            (error, true) => Err(error),
            (error, false) => {
                // A próxima tentativa abre outro processo. Só sai do mapa se ainda for este servidor (outra chamada
                // pode já ter posto um novo), e é parado: a falha pode vir de uma releitura com o processo vivo.
                let removed = {
                    let mut servers = self.servers.lock().unwrap();
                    match servers.get(name) {
                        Some(current) if Arc::ptr_eq(current, &server) => servers.remove(name),
                        _ => None,
                    }
                };
                if let Some(removed) = removed {
                    removed.stop().await;
                }
                Err(error)
            }
        }
    }

    /// `tools/call` no servidor.
    pub(crate) async fn call(
        self: &Arc<Self>,
        name: &str,
        spec: Spec,
        tool: &str,
        arguments: &Value,
        timeout: Duration,
    ) -> Result<Value, CallError> {
        let closed = |message| CallError::new(ToolOutcome::Transport, message);
        self.ready(name, spec.clone(), timeout, |_| ()).await.map_err(closed)?;
        let server = self.server(name, spec);
        let Some(peer) = server.peer() else { return Err(closed(format!("o servidor MCP {name} não está mais aberto"))) };
        let _in_use = InUse::new(server.clone());
        let e = match peer.request_cancellable("tools/call", json!({ "name": tool, "arguments": arguments }), timeout).await {
            Ok(result) => return Ok(result),
            Err(e) => e,
        };
        let message = match e.code {
            rpc::TIMEOUT => format!("o servidor MCP {name} não respondeu a {tool} em {} s", timeout.as_secs()),
            rpc::CLOSED => {
                // A saída de erro vem por outro pipe: um instante para o fim dela chegar.
                tokio::time::sleep(STDERR_WAIT).await;
                format!("o servidor MCP {name} fechou durante a chamada{}", server.stderr_note())
            }
            _ => e.message.clone(),
        };
        Err(CallError { message, ..e.into() })
    }

    /// `resources/read` no servidor (para MCP Apps `ui://`).
    pub(crate) async fn read_resource(
        self: &Arc<Self>,
        name: &str,
        spec: Spec,
        uri: &str,
        timeout: Duration,
    ) -> Result<Value, CallError> {
        let closed = |message| CallError::new(ToolOutcome::Transport, message);
        self.ready(name, spec.clone(), timeout, |_| ()).await.map_err(closed)?;
        let server = self.server(name, spec);
        let Some(peer) = server.peer() else { return Err(closed(format!("o servidor MCP {name} não está mais aberto"))) };
        let _in_use = InUse::new(server.clone());
        let e = match peer.request_cancellable("resources/read", json!({ "uri": uri }), timeout).await {
            Ok(result) => return Ok(result),
            Err(e) => e,
        };
        let message = match e.code {
            rpc::TIMEOUT => format!("o servidor MCP {name} não respondeu a resources/read em {} s", timeout.as_secs()),
            rpc::CLOSED => {
                tokio::time::sleep(STDERR_WAIT).await;
                format!("o servidor MCP {name} fechou ao ler o recurso{}", server.stderr_note())
            }
            _ => e.message.clone(),
        };
        Err(CallError { message, ..e.into() })
    }

    /// Encerra o processo de uma conexão (apagada ou mudada).
    pub(crate) async fn stop(&self, name: &str) {
        let server = self.servers.lock().unwrap().remove(name);
        if let Some(server) = server {
            server.stop().await;
        }
    }

    /// Encerra todos (desligamento do daemon).
    pub(crate) async fn stop_all(&self) {
        let all: Vec<Arc<Server>> = self.servers.lock().unwrap().drain().map(|(_, s)| s).collect();
        for server in all {
            server.stop().await;
        }
    }

    /// Nomes das conexões com processo aberto.
    pub(crate) fn running(&self) -> Vec<String> {
        let servers = self.servers.lock().unwrap();
        let mut names: Vec<String> = servers.iter().filter(|(_, s)| s.peer().is_some()).map(|(n, _)| n.clone()).collect();
        names.sort();
        names
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// O laço do servidor MCP stdio de mentira em shell: responde `initialize`, `tools/list` e ecoa o `tools/call`.
    const FAKE_SERVER: &str = r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"instructions":"use bem","serverInfo":{"name":"fake"}}}\n' "$id" ;;
    *'"method":"tools/list"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"ler","annotations":{"readOnlyHint":true}},{"name":"gravar"}]}}\n' "$id" ;;
    *'"method":"tools/call"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"segredo=%s"}]}}\n' "$id" "$MEU_SEGREDO" ;;
  esac
done"#;

    /// O servidor de mentira ([`FAKE_SERVER`]), com uma linha na saída de erro ao subir.
    pub(crate) fn fake_server_script(dir: &std::path::Path) -> PathBuf {
        av_fake_cli::sh(&dir.join("srv"), &format!("echo \"subindo\" >&2\n{FAKE_SERVER}"))
    }

    /// Um comando de credencial que imprime `s3`, na pasta `dir` (o `echo s3`, que no Windows não é programa).
    pub(crate) fn fake_credential(dir: &std::path::Path) -> String {
        let path = dir.join("credencial");
        let program = av_fake_cli::program(&path);
        let program = if program.exists() { program } else { av_fake_cli::sh(&path, "echo s3") };
        program.display().to_string()
    }

    fn spec(script: &std::path::Path, secret: &str) -> Spec {
        Spec {
            command: vec![script.display().to_string()],
            env: BTreeMap::new(),
            cwd: None,
            secret: Some(("MEU_SEGREDO".into(), secret.into())),
        }
    }

    #[tokio::test]
    async fn sobe_lista_chama_e_troca_quando_a_credencial_muda() {
        let dir = tempfile::tempdir().unwrap();
        let script = fake_server_script(dir.path());
        let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
        let catalog = pool.catalog("fake", spec(&script, "a"), Duration::from_secs(10)).await.unwrap();
        assert_eq!(catalog.tools.len(), 2);
        assert_eq!(catalog.instructions.as_deref(), Some("use bem"));
        let result = pool.call("fake", spec(&script, "a"), "ler", &json!({}), Duration::from_secs(10)).await.unwrap();
        assert_eq!(result["content"][0]["text"], "segredo=a");
        assert_eq!(pool.running(), ["fake"]);
        let result = pool.call("fake", spec(&script, "b"), "ler", &json!({}), Duration::from_secs(10)).await.unwrap();
        assert_eq!(result["content"][0]["text"], "segredo=b", "credencial nova abre outro processo");
        pool.stop_all().await;
        assert!(pool.running().is_empty());
    }

    #[tokio::test]
    async fn servidor_que_nao_sobe_diz_o_motivo() {
        let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
        let bad = Spec { command: vec!["/nao/existe".into()], env: BTreeMap::new(), cwd: None, secret: None };
        let error = pool.catalog("ruim", bad.clone(), Duration::from_secs(10)).await.unwrap_err();
        assert!(error.contains("não deu para abrir"), "{error}");
        let dir = tempfile::tempdir().unwrap();
        let quits = av_fake_cli::sh(&dir.path().join("sai"), "echo 'falta a chave' >&2\nexit 1");
        let spec = Spec { command: vec![quits.display().to_string()], env: BTreeMap::new(), cwd: None, secret: None };
        let error = pool.catalog("sai", spec, Duration::from_secs(10)).await.unwrap_err();
        assert!(error.contains("não subiu: o processo fechou a conexão") && !error.contains("plugin"), "{error}");
        // A saída fecha antes de o motivo chegar.
        let late = av_fake_cli::sh(&dir.path().join("tarde"), "exec 0<&- 1>&-\nsleep 0.02\necho 'falta a chave' >&2\nexit 1");
        let error = pool.catalog("tarde", plain_spec(late), Duration::from_secs(10)).await.unwrap_err();
        assert!(error.contains("falta a chave"), "{error}");
        // Log no stdout: quem fecha é o daemon.
        let noisy = av_fake_cli::sh(&dir.path().join("log"), "i=0\nwhile [ $i -lt 25 ]; do echo iniciando; i=$((i+1)); done\nsleep 5");
        let error = pool.catalog("log", plain_spec(noisy), Duration::from_secs(10)).await.unwrap_err();
        assert!(error.contains("linhas inválidas seguidas na saída do servidor"), "{error}");
    }

    fn plain_spec(script: std::path::PathBuf) -> Spec {
        Spec { command: vec![script.display().to_string()], env: BTreeMap::new(), cwd: None, secret: None }
    }

    /// O [`FAKE_SERVER`] em que o `tools/call` faz `before` antes de responder.
    fn slow_call(dir: &std::path::Path, before: &str) -> Spec {
        let call = "*'\"method\":\"tools/call\"'*)";
        let server = FAKE_SERVER.replace(call, &format!("{call} {before}"));
        assert_ne!(server, FAKE_SERVER);
        plain_spec(av_fake_cli::sh(&dir.join("srv"), &server))
    }

    #[tokio::test]
    async fn subida_que_falhou_nao_abre_um_processo_a_cada_pedido() {
        let dir = tempfile::tempdir().unwrap();
        let count = av_fake_cli::sh_path(&dir.path().join("n"));
        let spec = plain_spec(av_fake_cli::sh(&dir.path().join("sai"), &format!("echo x >> '{count}'\nexit 1")));
        let opened = || std::fs::read_to_string(dir.path().join("n")).unwrap().lines().count();
        let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
        let first = pool.catalog("x", spec.clone(), Duration::from_secs(10)).await.unwrap_err();
        assert_eq!(pool.catalog("x", spec.clone(), Duration::from_secs(10)).await.unwrap_err(), first);
        assert_eq!(opened(), 1);
        // Editar a conexão para o servidor, e o próximo uso tenta de novo.
        pool.stop("x").await;
        pool.catalog("x", spec, Duration::from_secs(10)).await.unwrap_err();
        assert_eq!(opened(), 2);
    }

    #[tokio::test]
    async fn resposta_maior_que_a_linha_dos_plugins_chega_inteira() {
        let dir = tempfile::tempdir().unwrap();
        let size = rpc::MAX_LINE + 1000;
        let big = format!(
            "printf '{{\"jsonrpc\":\"2.0\",\"id\":%s,\"result\":{{\"text\":\"' \"$id\"; head -c {size} /dev/zero | tr '\\0' x; printf '\"}}}}\\n'; continue;"
        );
        let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
        let result = pool.call("x", slow_call(dir.path(), &big), "ler", &json!({}), Duration::from_secs(10)).await.unwrap();
        assert_eq!(result["text"].as_str().map(str::len), Some(size));
    }

    #[tokio::test]
    async fn chamada_em_andamento_nao_conta_como_ociosidade() {
        let dir = tempfile::tempdir().unwrap();
        let spec = slow_call(dir.path(), "sleep 1;");
        let pool = Arc::new(StdioPool::new(Duration::from_millis(100)));
        pool.catalog("x", spec.clone(), Duration::from_secs(10)).await.unwrap();
        let calling = tokio::spawn({
            let pool = pool.clone();
            async move { pool.call("x", spec, "ler", &json!({}), Duration::from_secs(10)).await }
        });
        tokio::time::sleep(Duration::from_millis(500)).await;
        pool.reap().await;
        assert!(calling.await.unwrap().is_ok());
        tokio::time::sleep(Duration::from_millis(200)).await;
        pool.reap().await;
        assert!(pool.running().is_empty(), "parado, é recolhido");
    }

    #[tokio::test]
    async fn servidor_que_fecha_na_chamada_diz_o_que_escreveu() {
        let dir = tempfile::tempdir().unwrap();
        let spec = slow_call(dir.path(), "echo 'sem memoria' >&2; exit 1;");
        let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
        let error = pool.call("x", spec, "ler", &json!({}), Duration::from_secs(10)).await.unwrap_err().message;
        assert!(error.contains("fechou durante a chamada") && error.contains("sem memoria"), "{error}");
    }

    #[tokio::test]
    async fn chamada_que_vence_ou_e_largada_avisa_o_servidor() {
        let dir = tempfile::tempdir().unwrap();
        let seen = av_fake_cli::sh_path(&dir.path().join("visto"));
        // Não responde: guarda a próxima linha que chegar.
        let spec = slow_call(dir.path(), &format!("IFS= read -r line; printf '%s\\n' \"$line\" >> '{seen}'; continue;"));
        let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
        pool.catalog("x", spec.clone(), Duration::from_secs(10)).await.unwrap();
        pool.call("x", spec.clone(), "ler", &json!({}), Duration::from_millis(200)).await.unwrap_err();
        let none = json!({});
        let dropped = pool.call("x", spec, "ler", &none, Duration::from_secs(30));
        assert!(tokio::time::timeout(Duration::from_millis(200), dropped).await.is_err());
        let lines = || std::fs::read_to_string(dir.path().join("visto")).unwrap_or_default();
        for _ in 0..200 {
            if lines().lines().count() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let told = lines();
        let ids: Vec<Value> = told.lines().map(|line| {
            let message: Value = serde_json::from_str(line).unwrap();
            assert_eq!(message["method"], "notifications/cancelled", "{message}");
            message["params"]["requestId"].clone()
        }).collect();
        assert!(ids.len() == 2 && ids[0].is_u64() && ids[0] != ids[1], "{ids:?}");
    }

    #[tokio::test]
    async fn recusa_do_servidor_com_codigo_do_daemon_chega_como_ele_disse() {
        let dir = tempfile::tempdir().unwrap();
        for code in [rpc::CLOSED, rpc::TIMEOUT] {
            let refuse = format!(r#"printf '{{"jsonrpc":"2.0","id":%s,"error":{{"code":{code},"message":"cota esgotada"}}}}\n' "$id"; continue;"#);
            let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
            let error = pool.call("x", slow_call(dir.path(), &refuse), "ler", &json!({}), Duration::from_secs(10)).await.unwrap_err();
            assert_eq!((error.message.as_str(), error.outcome), ("cota esgotada", ToolOutcome::ToolError));
        }
    }

    #[tokio::test]
    async fn erro_que_o_servidor_avisa_entra_no_motivo_da_falha() {
        let dir = tempfile::tempdir().unwrap();
        let warn = r#"printf '%s\n' '{"jsonrpc":"2.0","method":"notifications/message","params":{"level":"error","data":{"message":"cota esgotada"}}}'; exit 1;"#;
        let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
        let error = pool.call("x", slow_call(dir.path(), warn), "ler", &json!({}), Duration::from_secs(10)).await.unwrap_err().message;
        assert!(error.contains("cota esgotada"), "{error}");
    }

    #[tokio::test]
    async fn servidor_que_cai_ao_avisar_lista_nova_nao_fica_subindo_para_sempre() {
        let dir = tempfile::tempdir().unwrap();
        let warn = r#"aviso='{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}'; printf '%s\n%s\n{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$aviso" "$aviso" "$id"; exit 0;"#;
        let spec = slow_call(dir.path(), warn);
        let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
        pool.call("x", spec.clone(), "ler", &json!({}), Duration::from_secs(10)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        pool.catalog("x", spec, Duration::from_secs(5)).await.expect("o uso seguinte abre outro processo");
    }

    #[tokio::test]
    async fn stderr_fora_de_utf8_nao_derruba_o_servidor() {
        let dir = tempfile::tempdir().unwrap();
        let call = "*'\"method\":\"tools/call\"'*)";
        let server = FAKE_SERVER.replace(call, &format!("{call} sleep 0.3; echo chamada >&2 || exit 1;"));
        assert_ne!(server, FAKE_SERVER);
        let body = format!("printf 'configura\\347\\343o\\n' >&2\n{server}");
        let script = av_fake_cli::sh(&dir.path().join("latin1"), &body);
        let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
        let result = pool.call("x", plain_spec(script), "ler", &json!({}), Duration::from_secs(10)).await;
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test]
    async fn avisos_seguidos_de_lista_nova_guardam_as_instrucoes() {
        let dir = tempfile::tempdir().unwrap();
        // Cada `tools/list` traz um número maior; o `tools/call` manda dois avisos juntos.
        let script = av_fake_cli::sh(&dir.path().join("avisos"), r#"n=0
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{},"instructions":"use bem"}}\n' "$id" ;;
    *'"method":"tools/list"'*) n=$((n+1)); printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"t%s"}]}}\n' "$id" "$n" ;;
    *'"method":"tools/call"'*)
      aviso='{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}'
      printf '%s\n%s\n{"jsonrpc":"2.0","id":%s,"result":{"content":[]}}\n' "$aviso" "$aviso" "$id" ;;
  esac
done"#);
        let pool = Arc::new(StdioPool::new(Duration::from_secs(600)));
        let spec = plain_spec(script);
        pool.call("x", spec.clone(), "t1", &json!({}), Duration::from_secs(10)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let catalog = pool.catalog("x", spec, Duration::from_secs(10)).await.unwrap();
        assert_eq!(catalog.instructions.as_deref(), Some("use bem"));
        assert_ne!(catalog.tools[0]["name"], "t1", "a lista nova foi lida");
    }
}
