//! Pontes dos plugins oficiais. O sandbox escolhe entre transportes fechados. Só o daemon
//! resolve login, executável e escopo. A descoberta pode tentar outro transporte, a chamada não.
//! O catálogo pertence a uma tarefa e a uma configuração. Uma mudança exige nova descoberta.

use std::path::{Path, PathBuf};

use av_core::Autonomy;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::ai_memory::{self, AiMemorySource};
use crate::mcp_client::{Auth, Endpoint, McpClient, Session};
use crate::tool_sources::{CALL_TIMEOUT, CatalogCache, CodeIndexSource, LIST_TIMEOUT, SourceCatalog, ToolSource, text_result};

pub(crate) struct Integration {
    state: crate::AppState,
    id: String,
    context: Option<Value>,
    cwd: PathBuf,
    autonomy: Autonomy,
    selected: OnceCell<(Value, Backend, SourceCatalog)>,
}

enum Backend {
    MemoryCli(AiMemorySource),
    MemoryHttp { client: McpClient, endpoint: Endpoint, session: Session, workspace: String, project: String },
    IndexCli(PathBuf),
    IndexHttp(CodeIndexSource),
}

impl Integration {
    pub(crate) fn new(state: &crate::AppState, id: String, context: Value, cwd: PathBuf, autonomy: Autonomy) -> Self {
        Self { state: state.clone(), id, context: Some(context), cwd, autonomy, selected: OnceCell::new() }
    }

    /// Só descobre o catálogo, sem executar consultas ou escritas do agent.
    pub(crate) async fn probe(state: &crate::AppState, id: String) -> Result<Value, String> {
        if !matches!(id.as_str(), "ai-memory" | "code-index") {
            return Err("plugin sem teste de integração".into());
        }
        let mut source =
            Self::new(state, id, Value::Null, av_core::paths::home().ok_or("pasta do usuário indisponível")?, Autonomy::ReadOnly);
        source.context = None;
        let catalog =
            tokio::time::timeout(LIST_TIMEOUT, source.catalog()).await.map_err(|_| "prazo de descoberta esgotado")??;
        let transport = match &source.selected.get().ok_or("catálogo ausente")?.1 {
            Backend::MemoryCli(_) | Backend::IndexCli(_) => "cli",
            _ => "server",
        };
        Ok(json!({"transport": transport, "tools": catalog.tools.len()}))
    }

    fn memory(&self) -> AiMemorySource {
        AiMemorySource { service: self.state.ai_memory.clone(), cwd: self.cwd.clone(), autonomy: self.autonomy }
    }

    async fn discover(&self, config: &Value, plan: &Value, mode: &str) -> Result<(Backend, SourceCatalog), String> {
        match (self.id.as_str(), mode) {
            ("ai-memory", "cli") => {
                let source = self.memory();
                let catalog = source.catalog().await?;
                Ok((Backend::MemoryCli(source), catalog))
            }
            ("ai-memory", "server") => {
                let (endpoint, workspace, project) = if self.context.is_none() {
                    (tokio::task::spawn_blocking(installation).await.map_err(|e| e.to_string())??, String::new(), String::new())
                } else {
                    memory_endpoint(&self.cwd, config).await?
                };
                let client = McpClient::default();
                let (session, mut catalog) =
                    CatalogCache::default().catalog(&client, "memory", &endpoint).await.map_err(|e| e.to_string())?;
                let source = self.memory();
                catalog.tools = catalog
                    .tools
                    .iter()
                    .filter(|t| t["name"].as_str().is_some_and(|n| source.allowed(n)))
                    .map(ai_memory::without_scope)
                    .collect();
                Ok((Backend::MemoryHttp { client, endpoint, session, workspace, project }, catalog))
            }
            ("code-index", "server") => {
                let service = self.state.code_index.clone();
                let manager = self.state.manager.clone();
                let target = tokio::task::spawn_blocking(move || service.tools_target(&manager))
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or("code-index sem login ou desativado")?;
                let source = CodeIndexSource { service: self.state.code_index.clone(), target };
                let catalog = source.catalog().await?;
                Ok((Backend::IndexHttp(source), catalog))
            }
            ("code-index", "cli") => {
                let bin = std::env::var_os("CODE_INDEX_BIN")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| "code-index".into());
                let bin = tokio::task::spawn_blocking(move || which::which(bin))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|_| "CLI code-index ausente, confira CODE_INDEX_BIN ou PATH")?;
                if self.context.is_none() {
                    index_run(&bin, &["--help"], LIST_TIMEOUT).await?;
                }
                let tools = plan["tools"].as_array().ok_or("catálogo da CLI ausente")?.clone();
                Ok((Backend::IndexCli(bin), SourceCatalog { tools, ..Default::default() }))
            }
            _ => Err("transporte desconhecido".into()),
        }
    }
}

impl ToolSource for Integration {
    fn id(&self) -> String {
        format!("plugin:{}", self.id)
    }
    /// Além do projeto, a pasta: é por ela que o ai-memory acha o servidor.
    fn scope(&self) -> String {
        let context = self.context.as_ref().map(crate::tool_sources::plugin_scope).unwrap_or_default();
        format!("{context} {}", self.cwd.display())
    }
    fn prefix(&self) -> Option<&str> {
        Some(&self.id)
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            let (config, plan) = self.state.plugin_hosts.integration(&self.id, self.context.as_ref()).await?;
            if self.id == "code-index" {
                let manager = self.state.manager.clone();
                let settings = tokio::task::spawn_blocking(move || {
                    manager.load_setting::<crate::code_index::CodeIndexSettings>(crate::code_index::KEY)
                })
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
                if !settings.enabled {
                    return Err("code-index desativado".into());
                }
            }
            let selected = self
                .selected
                .get_or_try_init(|| async {
                    let mut errors = Vec::new();
                    for transport in plan["transports"].as_array().ok_or("plugin sem transportes")? {
                        let mode = transport.as_str().ok_or("transporte inválido")?;
                        let budget =
                            if mode == "server" && config["transport"] == "auto" { LIST_TIMEOUT / 2 } else { LIST_TIMEOUT };
                        match tokio::time::timeout(budget, self.discover(&config, &plan, mode))
                            .await
                            .unwrap_or_else(|_| Err("prazo de descoberta esgotado".into()))
                        {
                            Ok((backend, mut catalog)) => {
                                if let Some(text) = plan["instructions"].as_str() {
                                    catalog.instructions = Some(text.to_owned());
                                }
                                return Ok::<_, String>((config.clone(), backend, catalog));
                            }
                            Err(e) => errors.push(format!("{mode}: {e}")),
                        }
                    }
                    Err(errors.join(" / "))
                })
                .await?;
            if selected.0 != config {
                return Err("configuração alterada".into());
            }
            Ok(selected.2.clone())
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            if self.context.is_none() {
                return Err("sondagem sem acesso às ferramentas".into());
            }
            let (config, _) = self.state.plugin_hosts.integration(&self.id, self.context.as_ref()).await?;
            let (original, backend, catalog) = self.selected.get().ok_or("catálogo ausente")?;
            if original != &config || !catalog.tools.iter().any(|t| t["name"] == tool) {
                return Err("ferramenta indisponível ou configuração alterada".into());
            }
            match backend {
                Backend::MemoryCli(source) => source.call(tool, arguments).await,
                Backend::IndexHttp(source) => source.call(tool, arguments).await,
                Backend::MemoryHttp { client, endpoint, session, workspace, project } => {
                    let args = memory_arguments(arguments, workspace, project);
                    client
                        .request(endpoint, session, "tools/call", json!({"name":tool,"arguments":args}), CALL_TIMEOUT)
                        .await
                        .map_err(|e| e.to_string())
                }
                Backend::IndexCli(bin) => {
                    let args = index_args(tool, arguments)?;
                    let args: Vec<_> = args.iter().map(String::as_str).collect();
                    Ok(text_result(index_run(bin, &args, CALL_TIMEOUT).await?, false))
                }
            }
        })
    }
}

fn memory_arguments(arguments: &Value, workspace: &str, project: &str) -> Value {
    let mut args = ai_memory::scoped_arguments(arguments);
    if args["global"] != true {
        args["workspace"] = json!(workspace);
        args["project"] = json!(project);
    }
    args
}

/// A URL vem exclusivamente da instalação do usuário. O marcador de um repositório
/// nunca pode redirecionar a credencial do servidor padrão.
fn installation() -> Result<Endpoint, String> {
    let dir = std::env::var_os("AI_MEMORY_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(|p| PathBuf::from(p).join("ai-memory")))
        .or_else(|| av_core::paths::home().map(|p| p.join(".local/share/ai-memory")))
        .ok_or("sem diretório do ai-memory")?;
    let config = std::fs::read_to_string(dir.join("config.toml")).map_err(|_| "config.toml do ai-memory ausente")?;
    let settings: toml::Table = toml::from_str(&config).map_err(|_| "config.toml do ai-memory inválido")?;
    let value = |name: &str| {
        std::env::var(format!("AI_MEMORY_{}", name.to_uppercase()))
            .ok()
            .or_else(|| settings.get(name)?.as_str().map(str::to_owned))
            .filter(|s| !s.is_empty())
    };
    let url =
        value("server_url").unwrap_or_else(|| format!("http://{}", value("bind").unwrap_or_else(|| "127.0.0.1:49374".into())));
    let url = url.trim_end_matches('/');
    let parsed = reqwest::Url::parse(url).map_err(|_| "URL inválida do ai-memory")?;
    if !(parsed.scheme() == "https" || (parsed.scheme() == "http" && av_core::is_loopback_url(url)))
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("URL inválida do ai-memory".into());
    }
    let token = std::env::var("AI_MEMORY_AUTH_TOKEN")
        .ok()
        .or_else(|| settings.get("auth")?.get("bearer_token")?.as_str().map(String::from))
        .or_else(|| std::fs::read_to_string(dir.join("auth-tokens/default")).ok())
        .or_else(|| std::fs::read_to_string(dir.join("auth-token")).ok())
        .filter(|t| !t.trim().is_empty())
        .ok_or("credencial do ai-memory ausente")?;
    Ok(Endpoint { url: format!("{url}/mcp"), auth: Auth::Bearer(token.trim().to_owned()), label: "ai-memory".into() })
}

async fn memory_endpoint(cwd: &Path, config: &Value) -> Result<(Endpoint, String, String), String> {
    let endpoint = tokio::task::spawn_blocking(installation).await.map_err(|e| e.to_string())??;
    if let Some(project) = config["project"].as_str().filter(|s| !s.is_empty()) {
        let workspace = config["workspace"].as_str().filter(|s| !s.is_empty()).unwrap_or("default");
        return Ok((endpoint, workspace.into(), project.into()));
    }
    let report = ai_memory::run(&ai_memory::bin(), cwd, &["doctor", "--json"], LIST_TIMEOUT).await?;
    let report: Value = serde_json::from_str(&report).map_err(|_| "diagnóstico inválido do ai-memory")?;
    let field = |k: &str| report[k].as_str().filter(|s| !s.is_empty()).ok_or("escopo do ai-memory ausente");
    if field("server")?.trim_end_matches('/') != endpoint.url.trim_end_matches("/mcp") {
        return Err("perfil de servidor diferente, use a CLI".into());
    }
    Ok((endpoint, field("workspace")?.into(), field("project")?.into()))
}

fn index_args(tool: &str, args: &Value) -> Result<Vec<String>, String> {
    let (command, key) = match tool {
        "search_code" => ("search", "query"),
        "find_symbol" => ("symbol", "name"),
        "grep" => ("grep", "pattern"),
        "find_callers" => ("graph callers", "target"),
        "find_callees" => ("graph callees", "target"),
        "find_implementations" => ("graph impls", "target"),
        _ => return Err("operação do code-index não permitida".into()),
    };
    let mut out: Vec<_> = command.split_whitespace().map(String::from).collect();
    out.push("--json".into());
    if let Some(repo) = args["repo"].as_str() {
        out.push(format!("--repo={repo}"));
    }
    out.push("--".into());
    out.push(args[key].as_str().filter(|s| !s.trim().is_empty()).ok_or("consulta ausente")?.into());
    Ok(out)
}

async fn index_run(bin: &Path, args: &[&str], timeout: std::time::Duration) -> Result<String, String> {
    // Não carrega .env nem módulos Python do repositório.
    let home = av_core::paths::home().ok_or("pasta do usuário indisponível")?;
    ai_memory::run(bin, &home, args, timeout)
        .await
        .map_err(|_| "falha na CLI code-index, confira CODE_INDEX_BIN e o login".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escopo_http_ignora_projeto_e_pasta_dos_argumentos() {
        let args = json!({"project":"x", "workspace":"y", "project_id":"z", "cwd":"/", "query":"oi"});
        assert_eq!(memory_arguments(&args, "padrao", "repo"), json!({"workspace":"padrao","project":"repo","query":"oi"}));
        assert_eq!(memory_arguments(&json!({"global":true,"project":"x"}), "a", "b"), json!({"global":true}));
    }

    #[test]
    fn cli_do_indice_nao_aceita_comandos_ou_opcoes_do_agent() {
        let args = json!({"target":"--help", "repo":"--url=outro", "command":"scan"});
        assert_eq!(
            index_args("find_callers", &args).unwrap(),
            ["graph", "callers", "--json", "--repo=--url=outro", "--", "--help"]
        );
        assert!(index_args("scan", &args).is_err());
        assert!(index_args("search_code", &args).is_err());
    }

    #[tokio::test]
    #[ignore = "usa a instalação local do ai-memory em modo leitura"]
    async fn servidor_local_resolve_o_projeto_e_lista_ferramentas() {
        let (endpoint, workspace, project) = memory_endpoint(&std::env::current_dir().unwrap(), &json!({})).await.unwrap();
        let client = McpClient::default();
        let (session, catalog) = CatalogCache::default().catalog(&client, "local", &endpoint).await.unwrap();
        assert!(catalog.tools.iter().any(|tool| tool["name"] == "memory_status"));
        let result = client
            .request(
                &endpoint,
                &session,
                "tools/call",
                json!({"name":"memory_status",
            "arguments":memory_arguments(&json!({}), &workspace, &project)}),
                CALL_TIMEOUT,
            )
            .await
            .unwrap();
        assert_ne!(result["isError"], true);
    }
}
