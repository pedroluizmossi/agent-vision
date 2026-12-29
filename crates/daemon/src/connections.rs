//! Conexões e skills no MCP do daemon (decisão 0013): o serviço que fala com os servidores das conexões
//! (HTTP pelo [`crate::mcp_client`], stdio pelo [`crate::stdio_mcp`]), resolve as credenciais
//! ([`crate::credentials`]) e entrega as ferramentas como fontes do [`crate::tool_sources::Toolbox`].
//!
//! Regras:
//!
//! - **[`ConnectionSource`]:** prefixo `<nome>__`, conteúdo não confiável como qualquer fonte de fora. A
//!   lista de ferramentas da conexão (`tools`) filtra o catálogo; numa tarefa **só leitura**, só passam as
//!   ferramentas de leitura ([`av_core::connections::Connection::reads_only`]): a lista `read_tools` da
//!   conexão ou, sem ela, `annotations.readOnlyHint`. O que fica de fora vai com o motivo.
//! - **Credencial recusada** (HTTP 401/403): o valor guardado é esquecido e o próximo uso resolve de novo.
//! - **[`SkillsSource`]:** `skill_get` e `skill_file`, sem prefixo, só para as skills da tarefa ou da
//!   sessão; as instruções listam nome e descrição de cada uma. O conteúdo é da biblioteca do usuário.
//! - [`Connections::test`] fala com uma conexão ainda não salva (o botão Testar): `initialize` e
//!   `tools/list`, sem cache.

use std::sync::Arc;
use std::time::Duration;

use av_core::connections::{Connection, ConnectionInput, ConnectionTransport, Credential, CredentialTarget};
use futures_util::future::BoxFuture;
use serde::Serialize;
use serde_json::{Value, json};

use crate::credentials::Credentials;
use crate::mcp_client::{Auth, Endpoint, McpClient};
use crate::stdio_mcp::{Spec, StdioPool};
use av_core::connections::ToolOutcome;

use crate::tool_calls::CallError;
use crate::tool_sources::{CALL_TIMEOUT, CatalogCache, LIST_TIMEOUT, SourceCatalog, ToolSource, text_result};

/// O serviço das conexões. Fica no `AppState`.
pub(crate) struct Connections {
    client: McpClient,
    cache: CatalogCache,
    stdio: Arc<StdioPool>,
    pub credentials: Credentials,
    // A troca aguarda os usos em curso antes de invalidar o cache e o processo stdio.
    pub rotation: tokio::sync::RwLock<()>,
}

impl Connections {
    pub(crate) fn new(credential_ttl: Duration, stdio_idle: Duration) -> Self {
        Self {
            client: McpClient::default(),
            cache: CatalogCache::default(),
            stdio: Arc::new(StdioPool::new(stdio_idle)),
            rotation: Default::default(),
            credentials: Credentials::new(credential_ttl),
        }
    }

    /// Esquece catálogos e credenciais guardados e fecha o processo stdio da conexão (mudou ou foi apagada).
    pub(crate) async fn forget(&self, name: &str) {
        self.cache.clear();
        self.credentials.clear();
        self.stdio.stop(name).await;
    }

    pub(crate) async fn shutdown(&self) {
        self.stdio.stop_all().await;
    }

    /// Conexões stdio com processo aberto.
    pub(crate) fn running(&self) -> Vec<String> {
        self.stdio.running()
    }

    async fn secret(&self, credential: &Option<Credential>) -> Result<Option<(CredentialTarget, String)>, String> {
        match credential {
            None => Ok(None),
            Some(c) => Ok(Some((c.target.clone(), self.credentials.get(&c.source).await?))),
        }
    }

    fn http_endpoint(name: &str, url: &str, secret: Option<(CredentialTarget, String)>) -> Endpoint {
        let auth = match secret {
            None => Auth::None,
            Some((CredentialTarget::Header { name }, value)) => Auth::Header { name, value },
            Some((_, value)) => Auth::Bearer(value),
        };
        Endpoint { url: url.to_owned(), auth, label: format!("a conexão {name}") }
    }

    fn stdio_spec(transport: &ConnectionTransport, secret: Option<(CredentialTarget, String)>) -> Option<Spec> {
        let ConnectionTransport::Stdio { command, env, cwd } = transport else { return None };
        let secret = match secret {
            Some((CredentialTarget::Env { var }, value)) => Some((var, value)),
            _ => None,
        };
        Some(Spec { command: command.clone(), env: env.clone(), cwd: cwd.clone(), secret })
    }

    fn cache_key(connection: &Connection) -> String {
        format!("conn\n{}\n{:?}\n{:?}", connection.name, connection.transport, connection.credential)
    }

    /// O catálogo cru do servidor (sem os filtros da conexão).
    async fn raw_catalog(&self, connection: &Connection, timeout: Duration) -> Result<SourceCatalog, String> {
        let _guard = self.rotation.read().await;
        let secret = self.secret(&connection.credential).await?;
        match &connection.transport {
            ConnectionTransport::Http { url } => {
                let endpoint = Self::http_endpoint(&connection.name, url, secret);
                let key = Self::cache_key(connection);
                match self.cache.catalog(&self.client, &key, &endpoint).await {
                    Ok((_, catalog)) => Ok(catalog),
                    Err(e) => {
                        if matches!(e.status, Some(401 | 403))
                            && let Some(c) = &connection.credential
                        {
                            self.credentials.invalidate(&c.source);
                            self.cache.invalidate(&key);
                        }
                        Err(e.message)
                    }
                }
            }
            transport @ ConnectionTransport::Stdio { .. } => {
                let spec = Self::stdio_spec(transport, secret).expect("stdio");
                self.stdio.catalog(&connection.name, spec, timeout).await
            }
        }
    }

    async fn call(&self, connection: &Connection, tool: &str, arguments: &Value) -> Result<Value, CallError> {
        let _guard = self.rotation.read().await;
        let secret = self.secret(&connection.credential).await.map_err(|e| CallError::new(ToolOutcome::Login, e))?;
        match &connection.transport {
            ConnectionTransport::Http { url } => {
                let endpoint = Self::http_endpoint(&connection.name, url, secret);
                let key = Self::cache_key(connection);
                self.cache.call(&self.client, &key, &endpoint, tool, arguments).await.map_err(|e| {
                    if matches!(e.status, Some(401 | 403))
                        && let Some(c) = &connection.credential
                    {
                        self.credentials.invalidate(&c.source);
                    }
                    e.into()
                })
            }
            transport @ ConnectionTransport::Stdio { .. } => {
                let spec = Self::stdio_spec(transport, secret).expect("stdio");
                self.stdio.call(&connection.name, spec, tool, arguments, CALL_TIMEOUT).await
            }
        }
    }

    /// Chama uma ferramenta da conexão a partir de um MCP App (respeitando a lista de ferramentas da conexão).
    pub(crate) async fn call_app_tool(&self, connection: &Connection, tool: &str, arguments: &Value) -> Result<Value, CallError> {
        if !connection.enabled {
            return Err(CallError::new(ToolOutcome::ToolError, "a conexão está desligada"));
        }
        if !connection.offers(tool) {
            return Err(CallError::new(ToolOutcome::ToolError, format!("a ferramenta {tool} não está liberada nesta conexão")));
        }
        let catalog = self.raw_catalog(connection, crate::tool_sources::LIST_TIMEOUT).await.map_err(|e| CallError::new(ToolOutcome::Transport, e))?;
        if !crate::tool_sources::app_may_call(&catalog.tools, tool) {
            return Err(CallError::new(ToolOutcome::ToolError, format!("a conexão não oferece a ferramenta {tool} à interface")));
        }
        self.call(connection, tool, arguments).await
    }

    /// Lê um recurso `ui://` de uma conexão MCP para renderização em iframe isolado.
    pub(crate) async fn read_resource(&self, connection: &Connection, uri: &str) -> Result<Value, String> {
        if !connection.enabled {
            return Err("a conexão está desligada".into());
        }
        let _guard = self.rotation.read().await;
        let secret = self.secret(&connection.credential).await?;
        match &connection.transport {
            ConnectionTransport::Http { url } => {
                let endpoint = Self::http_endpoint(&connection.name, url, secret);
                let key = Self::cache_key(connection);
                self.cache.read_resource(&self.client, &key, &endpoint, uri).await.map_err(|e| {
                    if matches!(e.status, Some(401 | 403))
                        && let Some(c) = &connection.credential
                    {
                        self.credentials.invalidate(&c.source);
                    }
                    e.message
                })
            }
            transport @ ConnectionTransport::Stdio { .. } => {
                let spec = Self::stdio_spec(transport, secret).expect("stdio");
                self.stdio.read_resource(&connection.name, spec, uri, LIST_TIMEOUT).await.map_err(|e| e.message)
            }
        }
    }

    /// Fala com uma conexão (salva ou não) e devolve o que ela oferece.
    pub(crate) async fn test(&self, input: ConnectionInput) -> TestResult {
        let input = match av_core::connections::validate(input) {
            Ok(input) => input,
            Err(e) => return TestResult::failed(e),
        };
        let now = chrono::Utc::now();
        let connection = Connection {
            name: input.name,
            description: input.description,
            transport: input.transport,
            credential: input.credential,
            tools: input.tools,
            read_tools: input.read_tools,
            everywhere: false,
            terminal: false,
            enabled: true,
            note: None,
            created_at: now,
            updated_at: now,
        };
        // Sem cache: o teste reflete a configuração da tela.
        if let Some(c) = &connection.credential {
            self.credentials.invalidate(&c.source);
        }
        self.cache.invalidate(&Self::cache_key(&connection));
        if matches!(connection.transport, ConnectionTransport::Stdio { .. }) {
            self.stdio.stop(&format!("teste:{}", connection.name)).await;
        }
        let tested = Connection { name: connection.name.clone(), ..connection.clone() };
        let raw = match &tested.transport {
            ConnectionTransport::Stdio { .. } => {
                // Processo à parte do da conexão salva, encerrado no fim.
                let name = format!("teste:{}", tested.name);
                let _guard = self.rotation.read().await;
                let secret = match self.secret(&tested.credential).await {
                    Ok(s) => s,
                    Err(e) => return TestResult::failed(e),
                };
                let spec = Self::stdio_spec(&tested.transport, secret).expect("stdio");
                let result = self.stdio.catalog(&name, spec, Duration::from_secs(90)).await;
                self.stdio.stop(&name).await;
                result
            }
            ConnectionTransport::Http { .. } => self.raw_catalog(&tested, LIST_TIMEOUT).await,
        };
        match raw {
            Err(e) => TestResult::failed(e),
            Ok(catalog) => TestResult {
                ok: true,
                error: None,
                instructions: catalog.instructions.map(|i| i.chars().take(2_000).collect()),
                tools: catalog
                    .tools
                    .iter()
                    .filter_map(|t| {
                        let name = t["name"].as_str()?.to_owned();
                        Some(TestedTool {
                            read_only: tested.reads_only(&name, read_only_hint(t)),
                            read_only_hint: read_only_hint(t),
                            offered: tested.offers(&name),
                            description: t["description"].as_str().map(|d| d.chars().take(300).collect()),
                            name,
                        })
                    })
                    .collect(),
            },
        }
    }
}

/// O que o botão Testar mostra.
#[derive(Debug, Serialize)]
pub(crate) struct TestResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    pub tools: Vec<TestedTool>,
}

impl TestResult {
    fn failed(error: String) -> Self {
        Self { ok: false, error: Some(error), instructions: None, tools: Vec::new() }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct TestedTool {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// O servidor marca como leitura (`annotations.readOnlyHint`).
    pub read_only_hint: bool,
    /// Conta como leitura para a conexão (lista dela ou marcação do servidor).
    pub read_only: bool,
    /// Passa na lista de ferramentas da conexão.
    pub offered: bool,
}

fn read_only_hint(tool: &Value) -> bool {
    tool["annotations"]["readOnlyHint"].as_bool() == Some(true)
}

// ------------------------------------------------------------------ fonte

/// As ferramentas de uma conexão para uma tarefa ou sessão.
pub(crate) struct ConnectionSource {
    pub service: Arc<Connections>,
    pub connection: Connection,
    /// A tarefa só lê: só as ferramentas de leitura passam.
    pub read_only: bool,
}

impl ToolSource for ConnectionSource {
    fn id(&self) -> String {
        format!("mcp:{}", self.connection.name)
    }

    fn prefix(&self) -> Option<&str> {
        Some(&self.connection.name)
    }

    fn label(&self) -> String {
        match self.connection.description.as_str() {
            "" => format!("conexão {}", self.connection.name),
            description => format!("conexão {}: {description}", self.connection.name),
        }
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async move {
            let raw = self.service.raw_catalog(&self.connection, LIST_TIMEOUT).await?;
            let mut out = SourceCatalog { instructions: raw.instructions, ..Default::default() };
            for tool in raw.tools {
                let Some(name) = tool["name"].as_str().map(str::to_owned) else { continue };
                if !self.connection.offers(&name) {
                    out.skipped.push((name, "fora da lista de ferramentas da conexão".into()));
                } else if self.read_only && !self.connection.reads_only(&name, read_only_hint(&tool)) {
                    out.skipped.push((name, "a tarefa só lê e a ferramenta não está marcada como leitura".into()));
                } else {
                    out.tools.push(tool);
                }
            }
            Ok(out)
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, crate::tool_calls::CallError>> {
        Box::pin(async move { self.service.call(&self.connection, tool, arguments).await })
    }
}

/// Instruções que acompanham as skills.
const SKILLS_INSTRUCTIONS: &str = "Skills do usuário (instruções prontas para tarefas recorrentes). Quando uma \
combinar com o que você vai fazer, leia com skill_get antes de começar e siga o que ela diz; os arquivos \
citados nela saem por skill_file.";

/// As skills de uma tarefa ou sessão: `skill_get` e `skill_file`.
pub(crate) struct SkillsSource {
    pub manager: av_core::Manager,
    pub names: Vec<String>,
}

impl SkillsSource {
    fn allowed(&self, name: &str) -> Result<(), String> {
        if self.names.iter().any(|n| n == name) {
            Ok(())
        } else {
            Err(format!("skill desconhecida: {name}. Disponíveis: {}", self.names.join(", ")))
        }
    }
}

impl ToolSource for SkillsSource {
    fn id(&self) -> String {
        "skills".into()
    }

    fn scope(&self) -> String {
        self.names.join("\n")
    }

    fn label(&self) -> String {
        "skills do usuário".into()
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async move {
            let manager = self.manager.clone();
            let names = self.names.clone();
            let skills = tokio::task::spawn_blocking(move || manager.skills())
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?
                .into_iter()
                .filter(|s| names.contains(&s.name))
                .collect::<Vec<_>>();
            if skills.is_empty() {
                return Err("nenhuma das skills da tarefa existe na biblioteca".into());
            }
            let list: Vec<String> = skills
                .iter()
                .map(|s| match s.description.as_str() {
                    "" => format!("- {}", s.name),
                    d => format!("- {}: {d}", s.name),
                })
                .collect();
            let names: Vec<Value> = skills.iter().map(|s| Value::String(s.name.clone())).collect();
            Ok(SourceCatalog {
                tools: vec![
                    json!({
                        "name": "skill_get",
                        "description": "Lê uma skill do usuário: o SKILL.md e a lista dos arquivos dela.",
                        "inputSchema": { "type": "object", "properties": {
                            "name": { "type": "string", "enum": names, "description": "Nome da skill." }
                        }, "required": ["name"] },
                        "annotations": { "readOnlyHint": true },
                    }),
                    json!({
                        "name": "skill_file",
                        "description": "Lê um arquivo de uma skill (caminho relativo, como listado por skill_get).",
                        "inputSchema": { "type": "object", "properties": {
                            "name": { "type": "string", "enum": names, "description": "Nome da skill." },
                            "path": { "type": "string", "description": "Caminho relativo do arquivo na skill." }
                        }, "required": ["name", "path"] },
                        "annotations": { "readOnlyHint": true },
                    }),
                ],
                instructions: Some(format!("{SKILLS_INSTRUCTIONS}\n{}", list.join("\n"))),
                skipped: Vec::new(),
            })
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, crate::tool_calls::CallError>> {
        Box::pin(async move {
            let name = arguments["name"].as_str().unwrap_or_default().to_owned();
            if let Err(e) = self.allowed(&name) {
                return Ok(text_result(e, true));
            }
            let manager = self.manager.clone();
            let path = arguments["path"].as_str().map(str::to_owned);
            let tool = tool.to_owned();
            let outcome = tokio::task::spawn_blocking(move || -> Result<String, String> {
                let library = manager.skill_library();
                match tool.as_str() {
                    "skill_get" => {
                        let text = library.read(&name).map_err(|e| e.to_string())?;
                        let files = manager.skill(&name).map(|s| s.files).unwrap_or_default();
                        Ok(if files.is_empty() {
                            text
                        } else {
                            format!("{text}\n\n---\nArquivos da skill (leia com skill_file):\n{}", files.join("\n"))
                        })
                    }
                    "skill_file" => {
                        let path = path.ok_or("falta o caminho do arquivo")?;
                        library.read_file(&name, &path).map_err(|e| e.to_string())
                    }
                    other => Err(format!("ferramenta desconhecida: {other}")),
                }
            })
            .await
            .map_err(|e| e.to_string())?;
            Ok(match outcome {
                Ok(text) => text_result(text, false),
                Err(e) => text_result(e, true),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool_sources::Toolbox;
    use av_core::connections::{ConnectionInput, CredentialSource};

    fn stdio_connection(script: &std::path::Path, read_tools: Option<Vec<String>>) -> Connection {
        let now = chrono::Utc::now();
        Connection {
            name: "fake".into(),
            description: String::new(),
            transport: ConnectionTransport::Stdio { command: vec![script.display().to_string()], env: Default::default(), cwd: None },
            credential: Some(Credential {
                source: CredentialSource::Command { command: vec![crate::stdio_mcp::tests::fake_credential(script.parent().unwrap())] },
                target: CredentialTarget::Env { var: "MEU_SEGREDO".into() },
            }),
            tools: Vec::new(),
            read_tools,
            everywhere: false,
            terminal: false,
            enabled: true,
            note: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[tokio::test]
    async fn conexao_stdio_com_credencial_por_comando_e_filtro_de_leitura() {
        let dir = tempfile::tempdir().unwrap();
        let script = crate::stdio_mcp::tests::fake_server_script(dir.path());
        let service = Arc::new(Connections::new(Duration::from_secs(60), Duration::from_secs(600)));
        // A primeira montagem pode pegar o servidor subindo; espera ficar pronto.
        let _ = service.raw_catalog(&stdio_connection(&script, None), Duration::from_secs(10)).await.unwrap();

        let source = |read_only, read_tools| -> Vec<Box<dyn ToolSource>> {
            vec![Box::new(ConnectionSource { service: service.clone(), connection: stdio_connection(&script, read_tools), read_only })]
        };
        let toolbox = Toolbox::assemble(source(false, None)).await;
        let names: Vec<&str> = toolbox.tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["fake__ler", "fake__gravar"]);
        let result = toolbox.call("fake__gravar", &json!({})).await.unwrap();
        assert_eq!(result["content"][0]["text"], "segredo=s3");

        let read_only = Toolbox::assemble(source(true, None)).await;
        let names: Vec<&str> = read_only.tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["fake__ler"]);
        assert_eq!(read_only.skipped[0].tool.as_deref(), Some("fake__gravar"));
        assert!(read_only.call("fake__gravar", &json!({})).await.is_none(), "fora do catálogo não chega ao servidor");

        // A lista da conexão ganha da marcação do servidor.
        let listed = Toolbox::assemble(source(true, Some(vec!["gravar".into()]))).await;
        let names: Vec<&str> = listed.tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["fake__gravar"]);
        service.shutdown().await;
    }

    #[tokio::test]
    async fn testar_mostra_as_ferramentas_e_os_erros() {
        let dir = tempfile::tempdir().unwrap();
        let script = crate::stdio_mcp::tests::fake_server_script(dir.path());
        let service = Connections::new(Duration::from_secs(60), Duration::from_secs(600));
        let input = ConnectionInput { read_tools: None, ..stdio_connection(&script, None).input() };
        let result = service.test(input).await;
        assert!(result.ok, "{:?}", result.error);
        assert_eq!(result.tools.len(), 2);
        assert!(result.tools[0].read_only_hint && !result.tools[1].read_only);
        assert!(service.running().is_empty(), "o processo do teste é encerrado");

        let bad = ConnectionInput { name: "a__b".into(), ..stdio_connection(&script, None).input() };
        assert!(!service.test(bad).await.ok);
        let failing = ConnectionInput {
            credential: Some(Credential {
                source: CredentialSource::Command { command: vec!["false".into()] },
                target: CredentialTarget::Env { var: "X".into() },
            }),
            ..stdio_connection(&script, None).input()
        };
        let result = service.test(failing).await;
        assert!(!result.ok && result.error.unwrap().contains("credencial"));
    }

    #[tokio::test]
    async fn skills_so_as_da_tarefa() {
        let dir = tempfile::tempdir().unwrap();
        let manager = av_core::Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        manager.set_skills_dir(dir.path().join("skills"));
        manager.save_skill("revisar", Some("---\ndescription: Revisa o diff.\n---\nPasso 1"), None).unwrap();
        manager.save_skill("outra", Some("---\ndescription: Outra.\n---\nx"), None).unwrap();
        manager.skill_library().write_file("revisar", "refs/guia.md", "guia").unwrap();
        let toolbox = Toolbox::assemble(vec![Box::new(SkillsSource { manager, names: vec!["revisar".into()] })]).await;
        assert!(toolbox.instructions[0].contains("revisar: Revisa o diff."));
        assert!(!toolbox.instructions[0].contains("outra"));
        let got = toolbox.call("skill_get", &json!({ "name": "revisar" })).await.unwrap();
        let text = got["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("Passo 1") && text.contains("refs/guia.md"));
        let file = toolbox.call("skill_file", &json!({ "name": "revisar", "path": "refs/guia.md" })).await.unwrap();
        assert_eq!(file["content"][0]["text"], "guia");
        let denied = toolbox.call("skill_get", &json!({ "name": "outra" })).await.unwrap();
        assert_eq!(denied["isError"], true);
        let escape = toolbox.call("skill_file", &json!({ "name": "revisar", "path": "../outra/SKILL.md" })).await.unwrap();
        assert_eq!(escape["isError"], true);
    }
}
