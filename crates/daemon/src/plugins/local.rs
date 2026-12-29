//! O que só um plugin oficial pede ao daemon (ADR 0074): falar com o servidor do próprio usuário (`server/*`) e rodar a CLI
//! dele (`cli/run`), ou deixar um programa aberto (`process/*`, em [`super::programs`]). Um plugin de fora é recusado: tudo isso
//! sai do sandbox.
//!
//! - **O endereço e o login saem de [`av_official_plugins::Official::server`]**, com a configuração que o plugin manda no pedido.
//!   O plugin recebe o endereço, nunca o token.
//! - **Só leitura no REST:** `server/request` é um `GET` num caminho do servidor. O resto vai pelo MCP dele (`server/tools` e
//!   `server/call`), com a sessão e o catálogo guardados como os de qualquer servidor.
//! - **`server/post` manda um corpo ao endereço que o usuário escreveu** (o webhook), como ele está: com `http://`, com parâmetros e na
//!   rede dele. O endereço é a credencial do canal, e por isso não aparece em erro nem no log.
//! - **A CLI é só a do plugin**, sem shell. A pasta é a que o daemon pôs no contexto da chamada; sem ela, a do usuário.
//! - Falta do servidor, do programa ou do login é [`NOT_CONFIGURED`]: a tela a distingue de uma falha.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use av_official_plugins::{Machine, Official, Server};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::embedded::Embedded;
use super::rpc::{INTERNAL, INVALID_PARAMS, METHOD_NOT_FOUND, REFUSED, RpcError};
use crate::mcp_client::{Auth, BodyError, Endpoint, ErrorKind, McpClient, McpError, read_body};
use av_core::plugin_usage::UsageOutcome;

use crate::tool_sources::{CALL_TIMEOUT, CatalogCache, LIST_TIMEOUT};

/// O código do contrato para "falta configurar" (`codes::NOT_CONFIGURED` do SDK).
pub(crate) const NOT_CONFIGURED: i64 = 412;

/// Um erro cuja mensagem chega ao usuário (`codes::PLUGIN_ERROR` do SDK).
const FAILED: i64 = 1;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Teto da resposta de um pedido: a lista de repos de um índice grande cabe folgada.
const MAX_RESPONSE_BYTES: usize = 16 << 20;
/// Teto dos arquivos de configuração lidos para achar o servidor.
const MAX_FILE_BYTES: u64 = 1 << 20;
const MAX_ARGS: usize = 32;
const POST_TIMEOUT: Duration = Duration::from_secs(10);

/// As variáveis do ambiente do daemon. Os testes trocam.
pub(crate) type Env = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Nos testes, vazio: o que está instalado na máquina de quem os roda não muda o resultado.
pub(crate) fn daemon_env() -> Env {
    if cfg!(test) { Arc::new(|_| None) } else { Arc::new(|name| std::env::var(name).ok()) }
}

fn home() -> Option<PathBuf> {
    if cfg!(test) { None } else { av_core::paths::home() }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    #[serde(default)]
    config: Map<String, Value>,
    #[serde(default)]
    path: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    arguments: Value,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    program: PathBuf,
    #[serde(default)]
    folder: Option<PathBuf>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    content_type: String,
    #[serde(default)]
    body: String,
}

#[derive(Default)]
pub(crate) struct Local {
    http: reqwest::Client,
    mcp: McpClient,
    catalogs: CatalogCache,
    pub(crate) programs: super::programs::Programs,
}

fn missing(why: impl Into<String>) -> RpcError {
    RpcError::new(NOT_CONFIGURED, why)
}

/// O servidor do plugin. Lê arquivos: fora das threads do runtime.
fn server_of(official: &Official, config: &Map<String, Value>, env: &Env) -> Result<Server, String> {
    let find = official.server.ok_or("este plugin não fala com um servidor")?;
    let read = |path: &Path| {
        let small = path.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE_BYTES);
        small.then(|| std::fs::read_to_string(path).ok()).flatten()
    };
    find(config, &Machine { env: &**env, home: home(), read: &read })
}

/// Como [`server_of`], para juntar um caminho: sem usuário, parâmetros nem `/` no fim.
fn rest_server(official: &Official, config: &Map<String, Value>, env: &Env) -> Result<Server, String> {
    let mut server = server_of(official, config, env)?;
    server.url = av_core::normalize_http_url(&server.url, "do servidor")?;
    Ok(server)
}

/// O executável da CLI, se ele existe nesta máquina.
fn program(official: &Official, env: &Env) -> Option<PathBuf> {
    let cli = official.cli?;
    let requested = env(cli.env_var).filter(|v| !v.trim().is_empty());
    if cfg!(test) && requested.is_none() {
        return None;
    }
    which::which(requested.as_deref().unwrap_or(cli.binary)).ok()
}

/// Há por onde falar com o serviço do plugin? Só olha a máquina, sem rede nem processo. Quem não tem servidor nem CLI próprios
/// (o login é de um site) está sempre pronto.
pub(crate) fn ready(official: &Official, config: &Map<String, Value>, env: &Env) -> bool {
    official.server.is_none() || server_of(official, config, env).is_ok() || official.runs_cli && program(official, env).is_some()
}

impl Local {
    /// A configuração ou o login podem ter mudado.
    pub(crate) fn forget(&self) {
        self.catalogs.clear();
    }

    pub(crate) async fn request(&self, embedded: &'static Embedded, env: &Env, method: &str, params: Value) -> Result<Value, RpcError> {
        let params: Params = serde_json::from_value(params).map_err(|e| RpcError::new(INVALID_PARAMS, format!("pedido inválido: {e}")))?;
        let limit = |max: Duration| params.timeout_ms.map_or(max, |ms| Duration::from_millis(ms).min(max));
        if method.starts_with("process/") {
            return self.program(embedded, method, &params).await;
        }
        if method == "cli/run" {
            let limit = limit(CALL_TIMEOUT);
            return run(embedded, env, params.args, params.folder, limit).await;
        }
        let (env, config, official, sends) = (env.clone(), params.config, embedded.official, method == "server/post");
        let server = tokio::task::spawn_blocking(move || if sends { server_of(official, &config, &env) } else { rest_server(official, &config, &env) })
            .await
            .map_err(|_| RpcError::new(INTERNAL, "a leitura da configuração parou"))?
            .map_err(missing)?;
        let name = &embedded.manifest.name;
        let endpoint = || Endpoint { url: format!("{}/mcp", server.url), auth: Auth::Bearer(server.token.clone()), label: format!("o {name} ({})", server.url) };
        let key = format!("{}\n{}", embedded.manifest.id, server.url);
        let refused = |e: McpError| match e.status {
            Some(401 | 403) => RpcError::new(INTERNAL, format!("o {name} recusou o login: rode `{}` de novo", embedded.official.cli.map_or("", |cli| cli.login))).because(UsageOutcome::Login),
            _ if e.kind == ErrorKind::Timeout => RpcError::new(INTERNAL, e.message).because(UsageOutcome::Timeout),
            _ if e.kind == ErrorKind::Transport => RpcError::new(INTERNAL, e.message).because(UsageOutcome::Network),
            _ => RpcError::new(INTERNAL, e.message),
        };
        match method {
            "server/info" => Ok(json!({ "url": server.url })),
            "server/post" => self.post(&server, params.content_type, params.body).await,
            "server/request" => self.get(name, &server, &params.path).await,
            "server/tools" => {
                let limit = limit(LIST_TIMEOUT);
                let endpoint = endpoint();
                let listed = tokio::time::timeout(limit, self.catalogs.catalog(&self.mcp, &key, &endpoint)).await;
                let (_, catalog) = listed.map_err(|_| RpcError::new(INTERNAL, format!("o {name} não respondeu a tempo")).because(UsageOutcome::Timeout))?.map_err(refused)?;
                Ok(json!({ "tools": catalog.tools, "instructions": catalog.instructions }))
            }
            "server/call" => self.catalogs.call(&self.mcp, &key, &endpoint(), &params.name, &params.arguments).await.map_err(refused),
            _ => Err(RpcError::new(METHOD_NOT_FOUND, "método desconhecido")),
        }
    }

    async fn program(&self, embedded: &Embedded, method: &str, params: &Params) -> Result<Value, RpcError> {
        if !embedded.official.runs_process {
            return Err(RpcError::new(REFUSED, "este plugin não abre um programa"));
        }
        let id = &embedded.manifest.id;
        match method {
            "process/start" => {
                if params.args.len() > MAX_ARGS {
                    return Err(RpcError::new(INVALID_PARAMS, "argumentos demais"));
                }
                let pid = self.programs.start(id, &params.program, &params.args).await.map_err(|e| RpcError::new(FAILED, e))?;
                Ok(json!({ "pid": pid }))
            }
            "process/status" => Ok(json!({ "running": self.programs.running(id) })),
            "process/stop" => {
                self.programs.stop(id).await;
                Ok(json!({}))
            }
            _ => Err(RpcError::new(METHOD_NOT_FOUND, "método desconhecido")),
        }
    }

    async fn post(&self, server: &Server, content_type: String, body: String) -> Result<Value, RpcError> {
        // `without_url`: o endereço do canal sairia no erro.
        let failed = |e: reqwest::Error| {
            let cause = if e.is_timeout() { UsageOutcome::Timeout } else { UsageOutcome::Network };
            RpcError::new(INTERNAL, e.without_url().to_string()).because(cause)
        };
        let mut request = self.http.post(&server.url).header(reqwest::header::CONTENT_TYPE, content_type).body(body).timeout(POST_TIMEOUT);
        if !server.token.is_empty() {
            request = request.bearer_auth(&server.token);
        }
        let reply = request.send().await.map_err(failed)?;
        let retry_after = reply.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok());
        Ok(json!({ "status": reply.status().as_u16(), "retry_after": retry_after }))
    }

    async fn get(&self, name: &str, server: &Server, path: &str) -> Result<Value, RpcError> {
        if !path.starts_with('/') || path.starts_with("//") || path.contains(['\\', '#']) || path.split(['/', '?']).any(|part| part == "..") {
            return Err(RpcError::new(INVALID_PARAMS, "caminho inválido no servidor"));
        }
        let failed = |why: &str| RpcError::new(INTERNAL, format!("{why} {name} ({})", server.url));
        let request = self.http.get(format!("{}{path}", server.url)).bearer_auth(&server.token).timeout(REQUEST_TIMEOUT);
        // Sem o texto do reqwest, que traz o endereço inteiro do pedido.
        let mut reply = request.send().await.map_err(|e| match e.is_timeout() {
            true => failed("sem resposta a tempo do").because(UsageOutcome::Timeout),
            false => failed("não deu para falar com o").because(UsageOutcome::Network),
        })?;
        let status = reply.status().as_u16();
        let body = read_body(&mut reply, MAX_RESPONSE_BYTES).await.map_err(|e| match e {
            BodyError::TooLarge => failed("resposta grande demais do"),
            BodyError::Transport(_) => failed("resposta interrompida do"),
        })?;
        Ok(json!({ "status": status, "text": String::from_utf8_lossy(&body) }))
    }
}

async fn run(embedded: &Embedded, env: &Env, args: Vec<String>, folder: Option<PathBuf>, limit: Duration) -> Result<Value, RpcError> {
    let official = embedded.official;
    let Some(cli) = official.cli.filter(|_| official.runs_cli) else {
        return Err(RpcError::new(REFUSED, "este plugin não roda a CLI"));
    };
    let name = cli.binary;
    if args.len() > MAX_ARGS {
        return Err(RpcError::new(INVALID_PARAMS, "argumentos demais"));
    }
    let program = program(official, env)
        .ok_or_else(|| missing(format!("`{name}` não foi encontrado no PATH do daemon; instale-o ou defina {}", cli.env_var)))?;
    let cwd = folder.or_else(av_core::paths::home).filter(|dir| dir.is_absolute() && dir.is_dir());
    let cwd = cwd.ok_or_else(|| RpcError::new(INVALID_PARAMS, "a pasta não existe"))?;
    let done = super::cli::run(name, &program, &cwd, &args, limit).await.map_err(|e| RpcError::new(INTERNAL, e))?;
    Ok(json!({ "ok": done.ok, "stdout": done.stdout, "stderr": done.stderr }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::embedded;

    fn env(vars: &[(&str, &str)]) -> Env {
        let vars: Vec<(String, String)> = vars.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        Arc::new(move |name| vars.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone()))
    }

    /// Um servidor que devolve o caminho e o `Authorization` recebidos.
    async fn echo() -> String {
        let app = axum::Router::new().fallback(|request: axum::extract::Request| async move {
            let auth = request.headers().get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default();
            format!("{} {auth}", request.uri())
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    #[tokio::test]
    async fn o_servidor_recebe_o_token_e_o_plugin_so_o_endereco() {
        let url = echo().await;
        let env = env(&[("CODE_INDEX_URL", &url), ("CODE_INDEX_TOKEN", "cix_teste"), ("CODE_INDEX_CREDENTIALS", "/nao/existe")]);
        let (local, index) = (Local::default(), embedded::get("code-index").unwrap());
        assert_eq!(local.request(index, &env, "server/info", json!({})).await.unwrap(), json!({ "url": url }));
        let reply = local.request(index, &env, "server/request", json!({ "path": "/api/v1/me?x=1" })).await.unwrap();
        assert_eq!(reply, json!({ "status": 200, "text": "/api/v1/me?x=1 Bearer cix_teste" }));
        for path in ["", "x", "//outro.com/", "/a/../b", "/a#b"] {
            let refused = local.request(index, &env, "server/request", json!({ "path": path })).await.unwrap_err();
            assert_eq!(refused.code, INVALID_PARAMS, "{path}");
        }
        let elsewhere = local.request(index, &env, "server/info", json!({ "config": { "url": "https://u:p@x.com" } })).await.unwrap_err();
        assert_eq!(elsewhere.code, NOT_CONFIGURED, "endereço com usuário");
    }

    #[tokio::test]
    async fn o_post_vai_ao_endereco_como_foi_escrito_e_a_falha_nao_o_mostra() {
        let app = axum::Router::new().fallback(|request: axum::extract::Request| async move {
            let kind = request.headers()["content-type"].to_str().unwrap().to_owned();
            let status = if request.uri() == "/canal?token=x" && kind == "text/plain" { 429 } else { 500 };
            (axum::http::StatusCode::from_u16(status).unwrap(), [("retry-after", "7")])
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (local, hook) = (Local::default(), embedded::get("webhook").unwrap());
        let none = env(&[]);
        let ask = |url: String| local.request(hook, &none, "server/post", json!({ "config": { "url": url }, "content_type": "text/plain", "body": "oi" }));
        assert_eq!(ask(format!("http://{address}/canal?token=x")).await.unwrap(), json!({ "status": 429, "retry_after": 7 }));
        let failed = ask("http://127.0.0.1:1/services/TOKENSECRETO".into()).await.unwrap_err();
        assert!(!format!("{failed:?}").contains("TOKENSECRETO"), "{failed:?}");
        assert_eq!(ask(String::new()).await.unwrap_err().code, NOT_CONFIGURED);
    }

    #[tokio::test]
    async fn sem_servidor_nem_programa_a_falta_tem_codigo_proprio_e_so_quem_declara_roda_a_cli() {
        let env = env(&[("CODE_INDEX_CREDENTIALS", "/nao/existe"), ("CODE_INDEX_BIN", "/nao/existe")]);
        let (local, index, github) = (Local::default(), embedded::get("code-index").unwrap(), embedded::get("github").unwrap());
        for (method, params) in [("server/info", json!({})), ("cli/run", json!({ "args": ["--help"] }))] {
            assert_eq!(local.request(index, &env, method, params).await.unwrap_err().code, NOT_CONFIGURED, "{method}");
        }
        assert!(!ready(index.official, &Map::new(), &env));
        assert!(ready(github.official, &Map::new(), &env));
        assert_eq!(local.request(github, &env, "cli/run", json!({ "args": ["auth", "token"] })).await.unwrap_err().code, REFUSED);
        assert_eq!(local.request(github, &env, "process/start", json!({ "program": "/bin/sh" })).await.unwrap_err().code, REFUSED);
        assert_eq!(local.request(github, &env, "server/info", json!({})).await.unwrap_err().code, NOT_CONFIGURED);
    }
}
