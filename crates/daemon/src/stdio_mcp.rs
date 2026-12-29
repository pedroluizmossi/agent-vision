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
//!   é encerrado; o próximo uso abre outro.
//! - **A subida corre à parte** ([`Server::state`]): quem pede o catálogo espera só o próprio prazo; um
//!   `npx` que baixa o pacote na primeira vez continua subindo, e o pedido seguinte já o acha pronto.
//! - Fala JSON-RPC uma mensagem por linha pelo [`crate::plugins::rpc`] (os mesmos tetos de linha e de
//!   linhas inválidas). Pedidos do servidor: `ping` e `roots/list` (sem raízes); o resto recebe "método
//!   não suportado". `notifications/tools/list_changed` faz o catálogo ser relido.
//! - A saída de erro fica num buffer das últimas [`STDERR_LINES`] linhas, que entra na mensagem quando a
//!   subida falha.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use av_core::process::{CappedLines, Line};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::sync::watch;

use av_core::connections::ToolOutcome;

use crate::tool_calls::CallError;
use crate::plugins::rpc::{self, Handler, Peer, RpcError};
use crate::tool_sources::SourceCatalog;

/// Prazo da subida (`initialize` e o primeiro `tools/list`), contando um `npx` que baixa o pacote.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(120);
/// Linhas da saída de erro guardadas por servidor.
const STDERR_LINES: usize = 40;
/// Teto de uma linha da saída de erro.
const STDERR_LINE: usize = 16 * 1024;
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
    Failed(String),
}

struct Server {
    spec: Spec,
    peer: Mutex<Option<Peer>>,
    child: Mutex<Option<av_core::process::Spawned>>,
    state: watch::Sender<State>,
    last_used: Mutex<Instant>,
    stderr: Arc<Mutex<VecDeque<String>>>,
    listing: Mutex<Listing>,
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
                    Err(e) => State::Failed(e),
                });
                return;
            }
        });
    }

    fn touch(&self) {
        *self.last_used.lock().unwrap() = Instant::now();
    }

    fn peer(&self) -> Option<Peer> {
        self.peer.lock().unwrap().clone().filter(|p| !p.is_closed())
    }

    fn stderr_tail(&self) -> String {
        let lines = self.stderr.lock().unwrap();
        lines.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join(" | ")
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

    fn notification(&self, method: String, _params: Value) {
        if method == "notifications/tools/list_changed"
            && let Some(server) = self.server.lock().unwrap().upgrade()
        {
            server.relist();
        }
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
        let page = peer.request("tools/list", params, STARTUP_TIMEOUT).await.map_err(|e| e.message)?;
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
            server.state.send_replace(State::Failed(format!(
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
                let mut buffer = buffer.lock().unwrap();
                if buffer.len() == STDERR_LINES {
                    buffer.pop_front();
                }
                buffer.push_back(line.chars().take(500).collect());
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
                    "capabilities": { "roots": { "listChanged": false } },
                    "clientInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") },
                }),
                STARTUP_TIMEOUT,
            )
            .await
            .map_err(|e| e.message)?;
        let _ = peer.notify("notifications/initialized", json!({}));
        let tools = list_tools(&peer).await?;
        Ok::<_, String>(SourceCatalog { tools, instructions: init["instructions"].as_str().map(str::to_owned), skipped: Vec::new() })
    })
    .await;
    let state = match started {
        Ok(Ok(catalog)) => State::Ready(catalog),
        Ok(Err(e)) => {
            let tail = server.stderr_tail();
            let detail = if tail.is_empty() { String::new() } else { format!(" (saída de erro: {tail})") };
            State::Failed(format!("{label} não subiu: {e}{detail}"))
        }
        Err(_) => State::Failed(format!("{label} não respondeu em {} s ao subir", STARTUP_TIMEOUT.as_secs())),
    };
    if matches!(state, State::Failed(_)) {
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
            && !matches!(&*server.state.borrow(), State::Failed(_))
            && (matches!(&*server.state.borrow(), State::Starting) || server.peer().is_some())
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
                .filter(|(_, s)| s.last_used.lock().unwrap().elapsed() > self.idle)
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
        let server = self.server(name, spec);
        let mut rx = server.state.subscribe();
        // Num bloco: a referência do `watch` não pode atravessar o `stop().await` lá embaixo.
        let state = {
            let waited = tokio::time::timeout(timeout, rx.wait_for(|s| !matches!(s, State::Starting))).await;
            match waited {
                Ok(Ok(state)) => state.clone(),
                Ok(Err(_)) => State::Failed("o servidor foi encerrado".into()),
                Err(_) => return Err(format!("o servidor MCP {name} ainda está subindo; tente de novo em instantes")),
            }
        };
        match state {
            State::Ready(catalog) => Ok(catalog),
            State::Failed(e) => {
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
                Err(e)
            }
            State::Starting => unreachable!("esperou sair de Starting"),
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
        self.catalog(name, spec.clone(), timeout).await.map_err(closed)?;
        let server = self.server(name, spec);
        let Some(peer) = server.peer() else { return Err(closed(format!("o servidor MCP {name} não está mais aberto"))) };
        server.touch();
        peer.request("tools/call", json!({ "name": tool, "arguments": arguments }), timeout).await.map_err(|e| {
            let message = match e.code {
                rpc::TIMEOUT => format!("o servidor MCP {name} não respondeu a {tool} em {} s", timeout.as_secs()),
                rpc::CLOSED => format!("o servidor MCP {name} fechou durante a chamada"),
                _ => e.message.clone(),
            };
            CallError { message, ..e.into() }
        })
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
        assert!(error.contains("não subiu"), "{error}");
    }

    fn plain_spec(script: std::path::PathBuf) -> Spec {
        Spec { command: vec![script.display().to_string()], env: BTreeMap::new(), cwd: None, secret: None }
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
