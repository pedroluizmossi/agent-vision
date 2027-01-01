//! Servidor MCP (Streamable HTTP, sem sessão) com as ferramentas de cada tarefa.
//!
//! Cada tarefa recebe a URL `/mcp/<id>`: é o id no caminho que diz quem chama, e o `guard` (`lib.rs`)
//! só deixa passar o token daquela tarefa, criado quando o turno abre ([`Manager::task_token_matches`];
//! o token mestre é recusado aqui). As ferramentas vêm das fontes da tarefa ([`crate::tool_sources`]):
//! - as de orquestração, com as dos bots (`BOT_TOOLS`), se pode delegar (`Manager::can_delegate`);
//! - a `changes`, se a tarefa revisa a worktree de outra ou é um passo de workflow que começa numa com o trabalho de outros
//!   (`Manager::uses_review`);
//! - a `notify_parent` e a `report_finding`, se a tarefa foi delegada por outra (`Manager::uses_parent_tools` e
//!   `Manager::uses_findings`: a revisão pedida só recebe a segunda), com as que falam com as irmãs (`Manager::uses_sibling_tools`);
//! - as `question_*`, se ela fala com o usuário (`Manager::asks_user`);
//! - a `suggest_task` e a `wrap_up`, se ela fala com o usuário e ele deixou cada uma ligada (`Manager::closing_tools`);
//! - as `watch*`, se ela pode acompanhar tarefas que não delegou (`Manager::uses_watches`, ADR 0079);
//! - as de propor o plano, se é uma orquestração direta sem plano aprovado (`Manager::uses_direct_tools`, ADR 0076);
//! - a `approval_request`, se é a execução de um bot que ninguém pediu (`Manager::uses_approval_requests`, ADR 0109);
//! - a `update_plan`, se a CLI usa a do agent-vision (`Manager::uses_plan_tool`);
//! - as dos servidores MCP HTTP do preset (`TaskSpec::mcp_servers`, `Manager::uses_mcp_servers`), com
//!   o prefixo `<nome>__`. O token de cada um sai de uma variável de ambiente do daemon e também nunca
//!   chega à CLI.
//!
//! - as dos plugins autorizados no envio, pelo preset ou pela política sem preset (`TaskSpec::plugin_tools`, `Manager::uses_plugin_tools`), com o
//!   prefixo `<id do plugin>__`, se o plugin está ligado, aprovado e tem `contributes.tools` (o
//!   hospedeiro o sobe sob demanda).
//!
//! - as dos serviços do projeto da pasta da tarefa (`service_tools.rs`, ADR 0032), também nas sessões do terminal.
//!
//! O Oh My Pi só recebe direto as de orquestração: a extensão dele só conhece a tabela `TOOLS` (o resto do
//! catálogo ele alcança por `av_call`).
//!
//! A checagem vale também na chamada: `tools/call` só atende nome que está no catálogo da tarefa, então
//! uma tarefa que só lê não delega nem sabendo o nome da ferramenta. Toda requisição é um POST com uma
//! mensagem JSON-RPC e a resposta volta no próprio corpo; não há stream do servidor para o cliente.

use av_core::Manager;
use av_core::orchestration::TOOLS;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use uuid::Uuid;

use av_core::connections::{Connection, ToolOutcome};

use crate::AppState;
use crate::tool_calls::{Measure, UNKNOWN, json_bytes};
use crate::service_tools::ServicesSource;
use crate::routes::{ApiResult, blocking, off_runtime};
use crate::connections::{ConnectionSource, SkillsSource};
use crate::tool_sources::{ClosingSource, HttpServer, Orchestration, ParentSource, PlanSource, PluginTools, QuestionSource, ReviewSource, Skipped, TerminalOrchestration, ToolSource, Toolbox, WatchSource, text_result};

/// Revisão do protocolo usada quando o cliente não diz qual quer.
const PROTOCOL_VERSION: &str = "2025-06-18";

/// Um resultado maior que isto vira um aviso no log.
const LARGE_RESULT_BYTES: u64 = 64 * 1024;

/// As fontes de ferramentas de uma tarefa ou sessão, com o que ficou de fora antes de virar fonte.
pub(crate) struct Assembled {
    pub sources: Vec<Box<dyn ToolSource>>,
    pub delegate: bool,
    pub skipped: Vec<Skipped>,
}

impl Assembled {
    /// Só com as fontes que podem ser donas da ferramenta que `method` chama: uma chamada não espera o catálogo das outras.
    fn for_call(mut self, method: &str, params: &Value) -> Self {
        if let ("tools/call", Some(name)) = (method, params["name"].as_str()) {
            self.sources = crate::tool_sources::owners(self.sources, name);
        }
        self
    }

    pub(crate) async fn toolbox(self) -> (Toolbox, bool) {
        let delegate = self.delegate;
        (Toolbox::assemble(self.sources).await.with_skipped(self.skipped), delegate)
    }
}

/// O cadastro das conexões, lido só quando a tarefa ou sessão pede alguma.
fn read_connections(manager: &Manager, names: &[String]) -> Result<Vec<Connection>, av_core::ManagerError> {
    if names.is_empty() { Ok(Vec::new()) } else { manager.connections() }
}

/// As fontes das conexões `names` (na ordem) e o que ficou de fora: desligada, que não existe mais ou,
/// se o cadastro não pôde ser lido, o erro da leitura (e não um "não existe" que não é verdade).
fn connection_sources(
    s: &AppState,
    names: &[String],
    all: &Result<Vec<Connection>, av_core::ManagerError>,
    read_only: bool,
    out: &mut Assembled,
) {
    let all = match all {
        Ok(all) => all,
        Err(e) => {
            tracing::warn!("conexões não lidas: {e}");
            for name in names {
                out.skipped.push(Skipped {
                    source: format!("mcp:{name}"),
                    tool: None,
                    reason: format!("não foi possível ler as conexões: {e}"),
                });
            }
            return;
        }
    };
    for name in names {
        let skip = |reason: &str| Skipped { source: format!("mcp:{name}"), tool: None, reason: reason.to_owned() };
        match all.iter().find(|c| &c.name == name) {
            None => out.skipped.push(skip("a conexão não existe mais")),
            Some(c) if !c.enabled => out.skipped.push(skip("a conexão está desligada")),
            Some(c) => out.sources.push(Box::new(ConnectionSource {
                service: s.connections.clone(),
                connection: c.clone(),
                read_only,
            })),
        }
    }
}

fn skills_source(s: &AppState, names: &[String], out: &mut Assembled) {
    if !names.is_empty() {
        out.sources.push(Box::new(SkillsSource { manager: s.manager.clone(), names: names.to_vec() }));
    }
}

/// O que as fontes de uma tarefa precisam ler do banco, lido de uma vez fora do runtime.
struct TaskRead {
    task: av_core::Task,
    work_scope: Option<(Uuid, bool)>,
    coordinates: Option<av_core::work::WorkItem>,
    delegate: bool,
    /// Orquestração direta à espera da aprovação do plano.
    direct: bool,
    watches: bool,
    /// `Manager::closing_tools`.
    closing: (bool, bool),
    /// As conexões que a tarefa usa, com a definição de agora.
    connections: Result<Vec<Connection>, av_core::ManagerError>,
    /// O projeto da pasta da tarefa, dono dos serviços que ela alcança (ADR 0032).
    project: Option<Uuid>,
}

/// Lê a tarefa e o que as fontes dela pedem. Só a falta da tarefa é erro; o resto que falhar fica de fora.
fn read_task(manager: &Manager, id: Uuid) -> Result<TaskRead, av_core::ManagerError> {
    let task = manager.get_task(id)?;
    let names = if Manager::uses_connections(&task) { task.spec.connections.as_deref().unwrap_or_default() } else { &[] };
    Ok(TaskRead {
        work_scope: manager.work_tools_scope(&task).ok().flatten(),
        coordinates: manager.work_coordinated(task.id).ok().flatten(),
        delegate: manager.can_delegate(&task),
        direct: manager.uses_direct_tools(&task),
        watches: manager.uses_watches(&task),
        closing: manager.closing_tools(&task),
        connections: read_connections(manager, names),
        project: manager.project_for_dir(&task.spec.cwd).ok().flatten().map(|p| p.id),
        task,
    })
}

/// As fontes de ferramentas da tarefa do caminho, na ordem de prioridade dos nomes. Tarefa que não
/// existe fica com as ferramentas de orquestração, que respondem "tarefa não encontrada" na chamada.
pub(crate) async fn sources(s: &AppState, id: Uuid, token: Option<String>) -> Assembled {
    let manager = s.manager.clone();
    match off_runtime(move || read_task(&manager, id)).await {
        Ok(Ok(read)) => assemble(s, id, read, token),
        _ => Assembled {
            sources: vec![Box::new(Orchestration { manager: s.manager.clone(), task: id })],
            delegate: true,
            skipped: Vec::new(),
        },
    }
}

/// Monta as fontes a partir do que [`read_task`] leu.
fn assemble(s: &AppState, id: Uuid, read: TaskRead, token: Option<String>) -> Assembled {
    let TaskRead { task, work_scope, coordinates, delegate, direct, watches, closing, connections, project } = read;
    let mut out = Assembled { sources: Vec::new(), delegate, skipped: Vec::new() };
    if delegate {
        out.sources.push(Box::new(Orchestration { manager: s.manager.clone(), task: id }));
    }
    if let Some((project, assigned)) = work_scope {
        out.sources.push(Box::new(crate::routes::work::WorkTools {
            manager: s.manager.clone(), task: id, project, assigned, token,
            coordinates: coordinates.filter(|_| assigned && delegate).map(|item| item.id),
        }));
    }
    let (changes, form) = (Manager::uses_review(&task), Manager::uses_review_form(&task));
    if changes || form {
        out.sources.push(Box::new(ReviewSource { manager: s.manager.clone(), task: id, changes, form }));
    }
    // A conversa do assistente (ADR 0039): a marca é do daemon e a tarefa não tem mãe.
    if Manager::uses_assistant_tools(&task) {
        out.sources.push(Box::new(crate::assistant_tools::AssistantSource { manager: s.manager.clone(), task: id }));
    }
    // O bot que ninguém chamou (ADR 0109): o que ele não faz sozinho vira um pedido ao usuário.
    if Manager::uses_approval_requests(&task) {
        out.sources.push(Box::new(crate::assistant_tools::ApprovalSource { manager: s.manager.clone(), task: id }));
    }
    // A orquestração direta que ainda não tem plano aprovado (ADR 0076). Depois, as de delegação acima.
    if direct {
        out.sources.push(Box::new(crate::direct_tools::DirectSource { manager: s.manager.clone(), task: id }));
    }
    let (notices, findings) = (Manager::uses_parent_tools(&task), Manager::uses_findings(&task));
    if notices || findings {
        out.sources.push(Box::new(ParentSource { manager: s.manager.clone(), task: id, notices, findings, siblings: Manager::uses_sibling_tools(&task) }));
    }
    if Manager::asks_user(&task) {
        out.sources.push(Box::new(QuestionSource { manager: s.manager.clone(), task: id }));
    }
    if let (suggest, wrap_up) = closing
        && (suggest || wrap_up)
    {
        out.sources.push(Box::new(ClosingSource { manager: s.manager.clone(), task: id, suggest, wrap_up }));
    }
    if watches {
        out.sources.push(Box::new(WatchSource { manager: s.manager.clone(), task: id }));
    }
    if Manager::uses_plan_tool(&task) {
        out.sources.push(Box::new(PlanSource));
    }
    if Manager::uses_mcp_servers(&task) {
        for server in task.spec.mcp_servers.clone() {
            let name = server.name.clone();
            match HttpServer::new(s.mcp_servers.clone(), server) {
                Some(source) => out.sources.push(Box::new(source)),
                None => tracing::warn!(task = %id, server = %name, "servidor MCP com URL inválida ignorado"),
            }
        }
    }
    if Manager::uses_connections(&task) {
        let read_only = task.spec.autonomy == av_core::Autonomy::ReadOnly;
        connection_sources(s, task.spec.connections.as_deref().unwrap_or_default(), &connections, read_only, &mut out);
    }
    if Manager::uses_skills(&task) {
        skills_source(s, task.spec.skills.as_deref().unwrap_or_default(), &mut out);
    }
    if let Some(project) = project {
        let control_off = if task.spec.autonomy == av_core::Autonomy::ReadOnly {
            Some("a tarefa só lê")
        } else if task.spec.review_of.is_some() {
            // Roda na worktree de outra tarefa: o que ela subisse seria o serviço do projeto.
            Some("a revisão não mexe nos serviços")
        } else if Manager::reviewed_task(&task).is_some_and(|owner| owner != id) {
            // O passo de workflow que continua na worktree de outro: idem.
            Some("o passo roda na worktree de outra tarefa")
        } else if task.worktree.is_some() && !crate::service::worktree_open(&task) {
            Some("a worktree da tarefa foi encerrada")
        } else {
            None
        };
        // Isolada, com a worktree aberta: as ferramentas valem para a execução da tarefa (ADR 0037).
        let worktree = crate::service::worktree_open(&task);
        let watch_off = (!s.manager.uses_watches(&task)).then_some("só a conversa que fala com o usuário espera por um serviço");
        let add_off = (!s.manager.adds_services(&task)).then_some("só a conversa que fala com o usuário cadastra; as outras propõem");
        out.sources.push(Box::new(ServicesSource {
            manager: s.manager.clone(),
            services: s.services.clone(),
            project,
            add_off,
            caller: Some(id),
            control_off,
            watch_off,
            worktree,
        }));
    }
    if Manager::uses_plugin_tools(&task) {
        let context = json!({
            "task_id": task.id, "project_id": project, "preset_id": task.spec.preset_id, "agent": task.spec.agent,
            "autonomy": task.spec.autonomy, "folder": task.spec.cwd
        });
        for id in task.spec.plugin_tools {
            out.sources.push(Box::new(PluginTools { context: context.clone(), hosts: s.plugin_hosts.clone(), id }));
        }
    }
    out
}

/// As fontes de uma sessão do terminal na pasta `cwd` (`av mcp`): conexões e skills marcadas para o
/// terminal mais as do projeto da pasta, sem filtro de autonomia (quem aprova cada ferramenta é a CLI do
/// usuário), e a orquestração, se o projeto deixa os terminais delegarem (`manager/hub.rs`, ADR 0020).
pub(crate) async fn terminal_sources(s: &AppState, query: &HubQuery) -> (Assembled, Option<av_core::Project>) {
    let cwd = query.cwd.clone().filter(|c| av_core::paths::is_absolute(c));
    let (session, client) = (query.session.clone(), query.client.clone().unwrap_or_default());
    let manager = s.manager.clone();
    // Uma ida ao pool só: quem chama, as conexões e skills da pasta e o cadastro das conexões.
    let read = off_runtime(move || {
        let caller = match (session, cwd.as_deref()) {
            (Some(session), Some(dir)) => manager.terminal_caller(&session, &client, dir).ok().flatten(),
            _ => None,
        };
        let (connections, skills, project) = manager.terminal_tools(cwd.as_deref()).unwrap_or_default();
        let all = read_connections(&manager, &connections);
        (caller, connections, skills, project, all)
    })
    .await;
    let (caller, connections, skills, project, all) =
        read.unwrap_or_else(|_| (None, Vec::new(), Vec::new(), None, Ok(Vec::new())));
    let mut out = Assembled { sources: Vec::new(), delegate: caller.is_some(), skipped: Vec::new() };
    if let Some(caller) = caller {
        out.sources.push(Box::new(TerminalOrchestration { manager: s.manager.clone(), caller }));
    }
    connection_sources(s, &connections, &all, false, &mut out);
    skills_source(s, &skills, &mut out);
    if let Some(project) = &project {
        out.sources.push(Box::new(ServicesSource {
            manager: s.manager.clone(),
            services: s.services.clone(),
            project: project.id,
            caller: None,
            control_off: None,
            add_off: None,
            watch_off: Some("o agent-vision não abre turnos numa sessão do terminal"),
            worktree: false,
        }));
    }
    (out, project)
}

/// O id e o método de uma mensagem JSON-RPC que pede resposta. `None` para notificações e respostas do
/// cliente, que não têm o que responder (`202`).
fn envelope(message: &Value) -> Option<(Value, &str)> {
    let id = message.get("id").filter(|id| !id.is_null()).cloned()?;
    Some((id, message["method"].as_str()?))
}

/// Atende `initialize`, `tools/list` e `tools/call` com o catálogo. `measure`: a chamada, medida desde antes de ele ser montado.
async fn serve(method: &str, params: &Value, toolbox: &Toolbox, delegate: bool, measure: Option<Measure>) -> Result<Value, (i64, String)> {
    match (method, measure) {
        ("tools/call", Some(measure)) => call(params, toolbox, delegate, measure).await,
        _ => handle(method, params, toolbox),
    }
}

pub(crate) async fn post(
    State(s): State<AppState>,
    Path(task): Path<Uuid>,
    headers: axum::http::HeaderMap,
    Json(message): Json<Value>,
) -> Response {
    let Some((id, method)) = envelope(&message) else {
        return StatusCode::ACCEPTED.into_response();
    };
    let params = &message["params"];
    let result = match method {
        "ping" => Ok(json!({})),
        "initialize" | "tools/list" | "tools/call" => {
            let measure = (method == "tools/call").then(|| Measure::start(&s.manager, "task", Some(task)));
            let token = crate::bearer(&headers).map(str::to_owned);
            let (toolbox, delegate) = sources(&s, task, token).await.for_call(method, params).toolbox().await;
            serve(method, params, &toolbox, delegate, measure).await
        }
        other => Err((-32601, format!("método não suportado: {other}"))),
    };
    reply(id, result)
}

fn reply(id: Value, result: Result<Value, (i64, String)>) -> Response {
    Json(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
        }
    })
    .into_response()
}

fn handle(method: &str, params: &Value, toolbox: &Toolbox) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") },
            "instructions": toolbox.instructions.join("\n\n"),
        })),
        "tools/list" => Ok(json!({ "tools": toolbox.tools })),
        _ => unreachable!("métodos filtrados em `post` e `hub`"),
    }
}

/// `tools/call`: toda saída daqui passa pelo `measure`.
async fn call(params: &Value, toolbox: &Toolbox, delegate: bool, mut measure: Measure) -> Result<Value, (i64, String)> {
    let Some(name) = params["name"].as_str() else {
        measure.ready(UNKNOWN, "");
        measure.finish(ToolOutcome::Refused, None, false);
        return Err((-32602, "falta o nome da ferramenta".to_owned()));
    };
    let Some((source, tool)) = toolbox.route(name) else {
        // Só um nome que o daemon conhece é gravado: o resto é texto do modelo.
        let ours = (!delegate).then(|| TOOLS.iter().chain(av_core::orchestration::BOT_TOOLS).find(|t| t.name == name)).flatten();
        let (source, tool, outcome, text) = match ours {
            Some(tool) => ("orchestration", tool.name, ToolOutcome::Refused, "esta tarefa não pode delegar".to_owned()),
            None => (UNKNOWN, "", ToolOutcome::Unknown, format!("ferramenta desconhecida: {name}")),
        };
        measure.ready(source, tool);
        measure.finish(outcome, None, false);
        return Ok(text_result(text, true));
    };
    measure.ready(&source, &tool);
    let empty = json!({});
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => &empty,
        Some(args) if args.is_object() => args,
        Some(_) => {
            measure.finish(ToolOutcome::Refused, None, false);
            return Err((-32602, "arguments precisa ser um objeto".to_owned()));
        }
    };
    let Some(called) = toolbox.call(name, arguments).await else {
        measure.finish(ToolOutcome::Unknown, None, false);
        return Ok(text_result(format!("ferramenta desconhecida: {name}"), true));
    };
    let bytes = (called.bytes > 0).then_some(called.bytes);
    if called.bytes > LARGE_RESULT_BYTES {
        tracing::warn!(source = %source, tool = %tool, bytes = called.bytes, "resultado de ferramenta grande: ocupa o contexto do agent");
    }
    measure.finish(called.outcome, bytes, called.cut);
    Ok(called.result)
}

// ------------------------------------------------------------ terminal

#[derive(serde::Deserialize, Default)]
pub(crate) struct HubQuery {
    /// Pasta da sessão do terminal (escolhe o projeto).
    cwd: Option<String>,
    /// Identifica a sessão, para ela só alcançar o que delegou (`av mcp` antigo não manda).
    session: Option<String>,
    /// O nome que a CLI deu de si.
    client: Option<String>,
}

/// `POST /api/hub/mcp`: o MCP das sessões do terminal, que o `av mcp` repassa (token mestre).
pub(crate) async fn hub(State(s): State<AppState>, Query(query): Query<HubQuery>, Json(message): Json<Value>) -> Response {
    let Some((id, method)) = envelope(&message) else {
        return StatusCode::ACCEPTED.into_response();
    };
    let params = &message["params"];
    let cwd = query.cwd.clone().filter(|c| av_core::paths::is_absolute(c));
    let result = match method {
        "ping" => Ok(json!({})),
        "initialize" => {
            let (assembled, project) = terminal_sources(&s, &query).await;
            let (toolbox, _) = assembled.toolbox().await;
            let mut instructions = toolbox.instructions.clone();
            if let Some(project) = project {
                instructions.insert(0, format!("Sessão no projeto {} do agent-vision.", project.name));
            }
            Ok(json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION),
                "capabilities": { "tools": { "listChanged": false }, "prompts": { "listChanged": false } },
                "serverInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") },
                "instructions": instructions.join("\n\n"),
            }))
        }
        "tools/list" | "tools/call" => {
            let measure = (method == "tools/call").then(|| Measure::start(&s.manager, "terminal", None));
            let (toolbox, _) = terminal_sources(&s, &query).await.0.for_call(method, params).toolbox().await;
            serve(method, params, &toolbox, true, measure).await
        }
        "prompts/list" | "prompts/get" => hub_prompts(&s, cwd, method == "prompts/get", params).await,
        other => Err((-32601, format!("método não suportado: {other}"))),
    };
    reply(id, result)
}

/// As skills do terminal como prompts MCP (no Claude Code, comandos de barra). A resposta é JSON-RPC:
/// a falha vira erro `-32603`, não um status HTTP, por isso não passa por `off_runtime`.
async fn hub_prompts(s: &AppState, cwd: Option<String>, get: bool, params: &Value) -> Result<Value, (i64, String)> {
    let manager = s.manager.clone();
    // Lista ou um prompt pelo método, não pela presença do nome: `prompts/get` sem nome é erro de parâmetro.
    let wanted = match (get, params["name"].as_str()) {
        (true, None) => return Err((-32602, "falta o nome do prompt".into())),
        (true, Some(name)) => Some(name.to_owned()),
        (false, _) => None,
    };
    tokio::task::spawn_blocking(move || -> Result<Value, (i64, String)> {
        let internal = |e: av_core::ManagerError| (-32603, e.to_string());
        let (_, names, _) = manager.terminal_tools(cwd.as_deref()).map_err(internal)?;
        let skills: Vec<_> = manager.skills().map_err(internal)?.into_iter().filter(|s| names.contains(&s.name)).collect();
        match wanted {
            None => Ok(json!({ "prompts": skills.iter().map(|s| json!({
                "name": s.name,
                "description": s.description,
            })).collect::<Vec<_>>() })),
            Some(name) => {
                let Some(skill) = skills.iter().find(|s| s.name == name) else {
                    return Err((-32602, format!("prompt desconhecido: {name}")));
                };
                let text = manager.skill_library().read(&skill.name).map_err(|e| (-32603, e.to_string()))?;
                let text = if skill.files.is_empty() {
                    text
                } else {
                    format!("{text}\n\n---\nArquivos da skill (pasta {}):\n{}", manager.skill_library().dir().join(&skill.name).display(), skill.files.join("\n"))
                };
                Ok(json!({
                    "description": skill.description,
                    "messages": [{ "role": "user", "content": { "type": "text", "text": text } }],
                }))
            }
        }
    })
    .await
    .map_err(|e| (-32603, e.to_string()))?
}

/// Quanto uma fonte pesa no catálogo, em bytes de JSON.
#[derive(Default, serde::Serialize)]
struct SourceWeight {
    source: String,
    tools: u64,
    bytes: u64,
    /// O que entra no contexto já na abertura; `None`: não se sabe qual CLI vai receber.
    loaded_bytes: Option<u64>,
    instructions_bytes: u64,
}

/// O que uma tarefa ou sessão recebe: ferramentas (com a fonte e o peso) e o que ficou de fora. `agent`: a CLI da tarefa, que
/// decide o que entra no contexto na abertura e o que só é lido quando o modelo procura.
fn describe(toolbox: &Toolbox, agent: Option<av_core::AgentKind>) -> Value {
    let mut sources: Vec<SourceWeight> = Vec::new();
    fn of<'a>(sources: &'a mut Vec<SourceWeight>, source: &str, known: bool) -> &'a mut SourceWeight {
        let index = sources.iter().position(|s| s.source == source).unwrap_or_else(|| {
            sources.push(SourceWeight { source: source.to_owned(), loaded_bytes: known.then_some(0), ..Default::default() });
            sources.len() - 1
        });
        &mut sources[index]
    }
    let mut tools = Vec::new();
    for tool in &toolbox.tools {
        let Some((name, (source, _))) = tool["name"].as_str().and_then(|name| Some((name, toolbox.route(name)?))) else { continue };
        let bytes = json_bytes(tool);
        let loaded = agent.map(|a| av_core::adapters::of(a).loads_tool(&source, tool["_meta"]["anthropic/alwaysLoad"] == true));
        let weight = of(&mut sources, &source, agent.is_some());
        weight.tools += 1;
        weight.bytes += bytes;
        if loaded == Some(true) {
            weight.loaded_bytes = weight.loaded_bytes.map(|sum| sum + bytes);
        }
        let mut entry = json!({ "name": name, "source": source, "description": tool["description"], "bytes": bytes, "loaded": loaded });
        if let Some(uri) = tool["_meta"]["ui"]["resourceUri"].as_str() {
            entry["ui_uri"] = json!(uri);
        }
        tools.push(entry);
    }
    for (source, bytes) in &toolbox.instruction_bytes {
        of(&mut sources, source, agent.is_some()).instructions_bytes += bytes;
    }
    sources.sort_by(|a, b| (b.bytes + b.instructions_bytes).cmp(&(a.bytes + a.instructions_bytes)).then_with(|| a.source.cmp(&b.source)));
    json!({ "tools": tools, "sources": sources, "skipped": toolbox.skipped })
}

/// `GET /api/tasks/{id}/tools`: as ferramentas que a tarefa recebe agora e o que ficou de fora. A tarefa
/// é lida uma vez só: a que não existe responde 404.
pub(crate) async fn task_tools(State(s): State<AppState>, Path(task): Path<Uuid>) -> ApiResult<Json<Value>> {
    let read = blocking(&s.manager, move |m| read_task(m, task)).await?;
    let agent = read.task.spec.agent;
    let (toolbox, _) = assemble(&s, task, read, None).toolbox().await;
    Ok(Json(describe(&toolbox, Some(agent))))
}

/// `GET /api/hub/status?cwd=`: o que uma sessão do terminal naquela pasta recebe.
pub(crate) async fn hub_status(State(s): State<AppState>, Query(mut query): Query<HubQuery>) -> Response {
    // Consulta, não sessão: o catálogo é o mesmo para qualquer uma.
    query.session.get_or_insert_with(|| "consulta".into());
    let (assembled, project) = terminal_sources(&s, &query).await;
    let manager = s.manager.clone();
    let delegation = off_runtime(move || manager.terminal_delegation()).await.ok().and_then(Result::ok).unwrap_or_default();
    let (toolbox, _) = assembled.toolbox().await;
    let mut out = describe(&toolbox, None);
    out["project"] = project.map_or(Value::Null, |p| json!({ "id": p.id, "name": p.name, "path": p.path, "delegation": delegation.get(&p.id) }));
    Json(out).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_client::{Mode, fake_server};
    use crate::{Config, router};
    use axum::body::Body;
    use axum::http::{Request, header};
    use tower::ServiceExt;

    /// A orquestração direta (ADR 0076) planeja pelo MCP com as três ferramentas da proposta. O token da tarefa não alcança as
    /// do assistente, a delegação nem a rota que aprova, e a aprovação troca a lista.
    #[tokio::test]
    async fn orquestracao_direta_so_ve_as_da_proposta_ate_o_usuario_aprovar() {
        use av_core::direct::{META_ROLE, ROLE_DIRECT};
        let dir = tempfile::tempdir().unwrap();
        let cli = av_fake_cli::sh(&dir.path().join("claude"), r#"echo '{"type":"system","subtype":"init","session_id":"s","model":"m"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#);
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, cli)].into()).unwrap();
        let project = dir.path().join("loja");
        std::fs::create_dir_all(&project).unwrap();
        manager.add_project(project.to_str().unwrap(), None).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let body = json!({ "agent": "claude_code", "prompt": "Faça o login", "cwd": project, "autonomy": "full", "chat": true, "meta": { META_ROLE: ROLE_DIRECT } });
        let created = http(&app, "POST", "/api/tasks", crate::TEST_TOKEN, body).await;
        assert_eq!(created.0, 201, "{}", created.1);
        let id: uuid::Uuid = created.1["id"].as_str().unwrap().parse().unwrap();
        let idle = |turns: u32| {
            let manager = manager.clone();
            async move {
                for _ in 0..200 {
                    let task = manager.get_task(id).unwrap();
                    if task.turns == turns && task.status.is_settled() { return; }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                panic!("a conversa não terminou o turno {turns}");
            }
        };
        idle(1).await;
        let (uri, token) = (format!("/mcp/{id}"), manager.issue_task_token_for_tests(id));
        let names = |listed: Value| -> Vec<String> {
            listed["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str().map(str::to_owned)).collect()
        };
        let before = names(rpc(&app, &uri, &token, "tools/list", json!({})).await);
        for tool in av_core::direct::TOOLS {
            assert!(before.iter().any(|n| n == tool.name), "{before:?}");
        }
        let forbidden = av_core::assistant::TOOLS.iter().filter(|t| !t.name.starts_with("plan_")).chain(TOOLS).chain(av_core::orchestration::BOT_TOOLS);
        for tool in forbidden {
            assert!(!before.iter().any(|n| n == tool.name), "{} apareceu", tool.name);
            let called = rpc(&app, &uri, &token, "tools/call", json!({ "name": tool.name, "arguments": { "project": "loja", "prompt": "x", "agent": "claude_code" } })).await;
            assert_eq!(called["result"]["isError"], true, "{}: {called}", tool.name);
        }
        let plan = json!({ "kind": "feature", "title": "Login", "criteria": ["Entra"], "children": [{ "kind": "task", "title": "API", "criteria": ["Autentica"] }] });
        let proposed = rpc(&app, &uri, &token, "tools/call", json!({ "name": "plan_propose", "arguments": { "plan": plan.to_string() } })).await;
        assert_eq!(proposed["result"]["isError"], false, "{proposed}");

        // O token da tarefa não lista nem responde os pedidos, e não regrava a marca que segura a conversa.
        let actions = format!("/api/tasks/{id}/assistant/actions");
        let action = http(&app, "GET", &actions, crate::TEST_TOKEN, json!(null)).await.1[0]["id"].as_str().unwrap().to_owned();
        let decide = format!("{actions}/{action}");
        for (method, path, body) in [
            ("GET", &actions, json!(null)),
            ("POST", &decide, json!({ "approve": true })),
            ("PUT", &format!("/api/tasks/{id}/meta"), json!({ "unset": [META_ROLE] })),
            ("POST", &"/api/tasks".to_owned(), json!({ "agent": "claude_code", "prompt": "x", "cwd": project })),
        ] {
            assert!(matches!(http(&app, method, path, &token, body).await.0, 401 | 403), "{method} {path}");
        }
        assert_eq!(manager.list_tasks(100, None, &Default::default()).unwrap().len(), 1);

        let done = http(&app, "POST", &decide, crate::TEST_TOKEN, json!({ "approve": true })).await;
        assert_eq!(done.1["state"], "done", "{}", done.1);
        idle(2).await;
        let after = names(rpc(&app, &uri, &manager.issue_task_token_for_tests(id), "tools/list", json!({})).await);
        assert!(after.iter().any(|n| n == "delegate") && after.iter().any(|n| n == "finish_work_item"), "{after:?}");
        assert!(!after.iter().any(|n| n == "plan_propose"), "{after:?}");
        assert!(av_core::assistant::TOOLS.iter().all(|t| !after.iter().any(|n| n == t.name)), "{after:?}");
    }

    /// O bot que ninguém chamou (ADR 0109) recebe a ferramenta que pede o clique e nenhuma do assistente. O token da execução dele não
    /// lista a caixa nem responde ao próprio pedido: só o mestre.
    #[tokio::test]
    async fn bot_pede_pelo_mcp_e_so_o_token_mestre_responde() {
        use av_core::bots::{BotInput, BotRunInput, RunSource};
        let dir = tempfile::tempdir().unwrap();
        let cli = av_fake_cli::sh(&dir.path().join("claude"), r#"cat > /dev/null
echo '{"type":"system","subtype":"init","session_id":"s","model":"m"}'
echo '{"type":"result","subtype":"success","result":"ok"}'"#);
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, cli)].into()).unwrap();
        let folder = dir.path().join("loja");
        std::fs::create_dir_all(&folder).unwrap();
        let project = manager.add_project(folder.to_str().unwrap(), None).unwrap();
        let bot = manager.save_bot(None, BotInput { name: "Cuida do CI".into(), home_project: Some(project.id), ..BotInput::default() }).unwrap();
        let run = manager.bot_run(bot.id, BotRunInput { prompt: "olhe".into(), source: RunSource::Schedule, ..BotRunInput::default() }).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let (uri, token) = (format!("/mcp/{}", run.id), manager.issue_task_token_for_tests(run.id));

        let listed = rpc(&app, &uri, &token, "tools/list", json!({})).await;
        let names: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"approval_request"), "{names:?}");
        assert!(av_core::assistant::TOOLS.iter().all(|t| !names.contains(&t.name)), "{names:?}");

        let ask = json!({ "action": "task_delegate", "why": "O teste de login falha desde ontem.", "prompt": "Conserte o teste de login" });
        let asked = rpc(&app, &uri, &token, "tools/call", json!({ "name": "approval_request", "arguments": ask })).await;
        assert_eq!(asked["result"]["isError"], false, "{asked}");
        let again = rpc(&app, &uri, &token, "tools/call", json!({ "name": "approval_request", "arguments": ask })).await;
        assert_eq!(again["result"]["isError"], true, "{again}");
        assert_eq!(manager.list_tasks(100, None, &Default::default()).unwrap().len(), 1, "nada executa antes do clique");

        let (status, inbox) = http(&app, "GET", "/api/approvals", crate::TEST_TOKEN, json!(null)).await;
        assert_eq!((status, inbox.as_array().map(Vec::len), inbox[0]["task"]["id"].as_str()), (200, Some(1), Some(run.id.to_string().as_str())), "{inbox}");
        let action = &inbox[0]["actions"][0];
        assert_eq!((action["tool"].as_str(), action["reason"].as_str()), (Some("task_delegate"), ask["why"].as_str()), "{action}");
        assert!(action["expires_at"].is_string(), "{action}");

        let actions = format!("/api/tasks/{}/assistant/actions", run.id);
        let decide = format!("{actions}/{}", action["id"].as_str().unwrap());
        for (method, path) in [("GET", "/api/approvals"), ("GET", &actions), ("POST", &decide)] {
            assert!(matches!(http(&app, method, path, &token, json!({ "approve": true })).await.0, 401 | 403), "{method} {path}");
        }
        let done = http(&app, "POST", &decide, crate::TEST_TOKEN, json!({ "approve": true })).await;
        assert_eq!((done.0, done.1["state"].as_str(), done.1["decided_by"].as_str()), (200, Some("done"), Some("user")), "{}", done.1);
        assert_eq!(manager.list_tasks(100, None, &Default::default()).unwrap().len(), 2);
        assert_eq!(http(&app, "GET", "/api/approvals", crate::TEST_TOKEN, json!(null)).await.1, json!([]));
    }

    async fn http(app: &axum::Router, method: &str, path: &str, token: &str, body: Value) -> (u16, Value) {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(axum::body::Body::from(if body.is_null() { String::new() } else { body.to_string() }))
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        let status = response.status().as_u16();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn rpc(app: &axum::Router, uri: &str, token: &str, method: &str, params: Value) -> Value {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let req = Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn hub_so_entrega_orquestracao_no_projeto_ligado() {
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap().display().to_string();
        let project = manager.add_project(&path, None).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let send = |method: &'static str, uri: String, token: String, body: Value| {
            let app = app.clone();
            async move {
                let req = Request::builder()
                    .method(method)
                    .uri(uri)
                    .header(header::HOST, "127.0.0.1:7317")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::from(body.to_string()))
                    .unwrap();
                let resp = app.oneshot(req).await.unwrap();
                let status = resp.status();
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
                (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
            }
        };
        let master = crate::TEST_TOKEN.to_owned();
        let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        let hub = format!("/api/hub/mcp?cwd={path}&client=kiro-cli");
        // Os serviços do projeto vêm sempre (ADR 0032); a conta abaixo é a das ferramentas de orquestração.
        // Menos a espera, que abriria um turno: a sessão do terminal não é uma conversa do agent-vision.
        let services: Vec<_> = av_core::orchestration::SERVICE_TOOLS.iter().filter(|t| t.name != "service_watch").collect();
        let tools = |body: Value| {
            let all = body["result"]["tools"].as_array().unwrap().clone();
            assert!(services.iter().all(|s| all.iter().any(|t| t["name"] == s.name)), "{all:?}");
            all.into_iter().filter(|t| !services.iter().any(|s| t["name"] == s.name)).collect::<Vec<_>>()
        };

        // As dos bots (ADR 0034) vêm junto.
        let terminal_count = TOOLS.len() + av_core::orchestration::BOT_TOOLS.len();
        assert_eq!(tools(send("POST", format!("{hub}&session=sessao-um"), master.clone(), list.clone()).await.1).len(), terminal_count);
        let uri = format!("/api/hub/delegation/{}", project.id);
        // Nem um token com todos os escopos muda a delegação, e um corpo vazio não a desliga.
        let scopes = crate::scopes::ALL.iter().map(|(name, _)| name.to_string()).collect::<Vec<_>>();
        let (status, created) = send("POST", "/api/tokens".into(), master.clone(), json!({ "name": "ci", "scopes": scopes })).await;
        assert!(status.is_success(), "{created}");
        let scoped = created["token"].as_str().unwrap().to_owned();
        assert!(!send("PUT", uri.clone(), scoped.clone(), json!({ "autonomy": "full" })).await.0.is_success());
        // Nem liga o cadastro de serviços pelas conversas (ADR 0082).
        let access = format!("/api/hub/services/{}", project.id);
        assert!(!send("PUT", access.clone(), scoped.clone(), json!({ "shown": null, "create": true })).await.0.is_success());
        assert!(!send("PUT", access.clone(), master.clone(), json!({})).await.0.is_success());
        assert_eq!(send("PUT", access, master.clone(), json!({ "shown": null, "create": true })).await, (StatusCode::OK, json!({})));
        assert!(!send("POST", format!("{hub}&session=sessao-um"), scoped, list.clone()).await.0.is_success());
        assert!(!send("PUT", uri.clone(), master.clone(), json!({})).await.0.is_success());
        assert!(send("PUT", uri.clone(), master.clone(), json!({ "autonomy": "full" })).await.0.is_success());

        let found = tools(send("POST", format!("{hub}&session=sessao-um"), master.clone(), list.clone()).await.1);
        assert_eq!(found.len(), terminal_count);
        assert!(found.iter().any(|t| t["name"] == "ask_bot") && found.iter().any(|t| t["name"] == "list_bots"));
        let delegate = found.iter().find(|t| t["name"] == "delegate").unwrap();
        assert!(delegate["inputSchema"]["properties"]["notify"].is_null() && delegate["inputSchema"]["properties"]["work_item"].is_null());
        assert_eq!(delegate["annotations"]["readOnlyHint"], false);
        assert_eq!(found.iter().find(|t| t["name"] == "wait").unwrap()["annotations"]["readOnlyHint"], true);
        // Um `av mcp` antigo, sem sessão, fica sem as ferramentas.
        assert!(tools(send("POST", hub.clone(), master.clone(), list.clone()).await.1).is_empty());
        assert!(send("PUT", uri, master.clone(), json!({ "autonomy": null })).await.0.is_success());
        assert!(tools(send("POST", format!("{hub}&session=sessao-um"), master, list).await.1).is_empty());
    }

    /// A tarefa que fala com o usuário recebe as `question_*`, nenhuma delas responde, e a rota da resposta é só do token
    /// mestre.
    #[tokio::test]
    async fn pergunta_pelo_mcp_e_resposta_so_com_o_token_mestre() {
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(),
            [(av_core::AgentKind::ClaudeCode, std::env::current_exe().unwrap())].into()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let spec = serde_json::from_value(json!({
            "agent": "claude_code", "prompt": "avulsa", "cwd": dir.path(), "autonomy": "full",
            "start_at": chrono::Utc::now() + chrono::Duration::days(1)
        })).unwrap();
        let run = manager.submit(spec).unwrap();
        let (uri, token) = (format!("/mcp/{}", run.id), manager.issue_task_token_for_tests(run.id));
        let listed = rpc(&app, &uri, &token, "tools/list", json!({})).await;
        let names: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).filter(|n| n.starts_with("question_")).collect();
        assert_eq!(names, ["question_create", "question_recommend", "question_status", "question_wait", "question_cancel"]);
        // Para delegar, o agent não depende do `ToolSearch`; o resto da orquestração ele busca quando precisa.
        let loaded = |name: &str| listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["_meta"]["anthropic/alwaysLoad"] == true;
        assert!(loaded("delegate") && loaded("list_agents") && !loaded("merge"));
        assert!(loaded("question_create") && !loaded("question_status"));
        // O plano: sempre carregado no Claude Code, com o pedido errado recusado.
        let plan = listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "update_plan").unwrap();
        assert_eq!(plan["_meta"]["anthropic/alwaysLoad"], true);
        // A só leitura que já tem o MCP por outro motivo não a recebe.
        let reader = manager.submit(serde_json::from_value(json!({
            "agent": "claude_code", "prompt": "leia", "cwd": dir.path(), "autonomy": "read_only",
            "start_at": chrono::Utc::now() + chrono::Duration::days(1)
        })).unwrap()).unwrap();
        let seen = rpc(&app, &format!("/mcp/{}", reader.id), &manager.issue_task_token_for_tests(reader.id), "tools/list", json!({})).await;
        let seen = seen["result"]["tools"].as_array().unwrap();
        assert!(seen.iter().any(|t| t["name"] == "question_create") && !seen.iter().any(|t| t["name"] == "update_plan"));
        for (arguments, error) in [(json!({ "steps": ["ler", "mudar"] }), false), (json!({}), true)] {
            let done = rpc(&app, &uri, &token, "tools/call", json!({ "name": "update_plan", "arguments": arguments })).await;
            assert_eq!(done["result"]["isError"], error, "{done}");
        }
        let asked = rpc(&app, &uri, &token, "tools/call", json!({ "name": "question_create", "arguments": { "text": "Qual porta?", "options": ["8080", "9090"] } })).await;
        assert_eq!(asked["result"]["isError"], false, "{asked}");
        assert!(crate::scopes::required(&axum::http::Method::POST, "/api/tasks/{id}/questions/{number}/answer").is_none());

        let answer = |token: String, body: Value| {
            let app = app.clone();
            let uri = format!("/api/tasks/{}/questions/1/answer", run.id);
            async move {
                let req = axum::http::Request::post(uri).header("host", "127.0.0.1:7317").header("content-type", "application/json")
                    .header("authorization", format!("Bearer {token}")).body(axum::body::Body::from(body.to_string())).unwrap();
                tower::ServiceExt::oneshot(app, req).await.unwrap().status()
            }
        };
        assert_eq!(answer(token, json!({ "option": "A" })).await, StatusCode::UNAUTHORIZED);
        let master = crate::TEST_TOKEN.to_owned();
        assert_eq!(answer(master.clone(), json!({ "option": "C" })).await, StatusCode::BAD_REQUEST);
        assert!(answer(master.clone(), json!({ "option": "B" })).await.is_success());
        assert_eq!(answer(master, json!({ "option": "A" })).await, StatusCode::CONFLICT);
        assert_eq!(manager.get_task(run.id).unwrap().questions[0].answer.as_deref(), Some("B) 9090"));

        // Ignorar também é só do usuário: nem o token da tarefa nem uma ferramenta chegam lá.
        assert!(crate::scopes::required(&axum::http::Method::POST, "/api/tasks/{id}/questions/{number}/ignore").is_none());
        let token = manager.issue_task_token_for_tests(run.id);
        rpc(&app, &uri, &token, "tools/call", json!({ "name": "question_create", "arguments": { "text": "E o nome?" } })).await;
        let ignore = |token: String| {
            let app = app.clone();
            let uri = format!("/api/tasks/{}/questions/2/ignore", run.id);
            async move {
                let req = axum::http::Request::post(uri).header("host", "127.0.0.1:7317").header("authorization", format!("Bearer {token}")).body(axum::body::Body::empty()).unwrap();
                tower::ServiceExt::oneshot(app, req).await.unwrap().status()
            }
        };
        assert_eq!(ignore(token.clone()).await, StatusCode::UNAUTHORIZED);
        let tried = rpc(&app, &uri, &token, "tools/call", json!({ "name": "question_ignore", "arguments": { "id": 2 } })).await;
        assert!(tried["error"].is_object() || tried["result"]["isError"] == true, "{tried}");
        assert!(manager.get_task(run.id).unwrap().questions[1].is_open());
        assert!(ignore(crate::TEST_TOKEN.to_owned()).await.is_success());
        assert_eq!(manager.get_task(run.id).unwrap().questions[1].state, av_core::questions::QuestionState::Ignored);
        assert_eq!(ignore(crate::TEST_TOKEN.to_owned()).await, StatusCode::CONFLICT);
    }

    /// A tarefa sugerida e o fecho: o agent só os registra, e as opções tiram as ferramentas da lista.
    #[tokio::test]
    async fn sugestao_e_fecho_pelo_mcp_so_registram() {
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(),
            [(av_core::AgentKind::ClaudeCode, std::env::current_exe().unwrap())].into()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let run = manager.submit(serde_json::from_value(json!({
            "agent": "claude_code", "prompt": "avulsa", "cwd": dir.path(), "autonomy": "full",
            "start_at": chrono::Utc::now() + chrono::Duration::days(1)
        })).unwrap()).unwrap();
        let (uri, token) = (format!("/mcp/{}", run.id), manager.issue_task_token_for_tests(run.id));
        let closing = || async {
            let listed = rpc(&app, &uri, &token, "tools/list", json!({})).await;
            listed["result"]["tools"].as_array().unwrap().iter()
                .filter_map(|t| Some((t["name"].as_str()?.to_owned(), t["_meta"]["anthropic/alwaysLoad"] == true)))
                .filter(|(name, _)| name == "suggest_task" || name == "wrap_up")
                .collect::<Vec<_>>()
        };
        assert_eq!(closing().await, [("suggest_task".to_owned(), false), ("wrap_up".to_owned(), true)]);
        let suggestion = json!({ "title": "Trocar o parser", "reason": "Falha com aspas.", "prompt": "Troque o parser de src/a.rs." });
        for (name, arguments, error) in [
            ("suggest_task", suggestion.clone(), false),
            ("suggest_task", suggestion, true),
            ("wrap_up", json!({ "summary": "Os testes passam.", "next_steps": ["Abra o PR"] }), false),
        ] {
            let done = rpc(&app, &uri, &token, "tools/call", json!({ "name": name, "arguments": arguments })).await;
            assert_eq!(done["result"]["isError"], error, "{done}");
        }
        let task = manager.get_task(run.id).unwrap();
        assert!(task.suggestions.len() == 1 && task.suggestions[0].is_open(), "{:?}", task.suggestions);
        assert_eq!(task.wrap_up.unwrap().next_steps, ["Abra o PR"]);
        assert!(task.suggestions[0].task.is_none(), "sugerir não abre tarefa");

        let off = av_core::manager::AgentHelpersPatch { suggest_tasks: Some(false), wrap_up: Some(false), ..Default::default() };
        manager.set_agent_helpers(off).unwrap();
        assert!(closing().await.is_empty());
    }

    #[tokio::test]
    async fn planejado_mcp_le_backlog_do_projeto_sem_autorizar_escrita_avulsa() {
        use av_core::work::{WorkFields, WorkKind};
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(),
            [(av_core::AgentKind::ClaudeCode, std::env::current_exe().unwrap())].into()).unwrap();
        let roots = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let one = manager.add_project(roots[0].path().to_str().unwrap(), None).unwrap();
        let two = manager.add_project(roots[1].path().to_str().unwrap(), None).unwrap();
        let new = |project, title: &str| manager.create_work_item(project, WorkKind::Task,
            WorkFields { title: title.into(), ..Default::default() }).unwrap();
        let long_desc = "x".repeat(10_000);
        let visible = manager.create_work_item(one.id, WorkKind::Task,
            WorkFields { title: "Tarefa visível".into(), description: long_desc.clone(), ..Default::default() }).unwrap();
        let hidden = new(two.id, "Tarefa privada");
        let app = router(manager.clone(), &Config::for_tests());
        let spec = serde_json::from_value(json!({
            "agent": "claude_code", "prompt": "consulta avulsa", "cwd": one.path, "autonomy": "read_only",
            "start_at": chrono::Utc::now() + chrono::Duration::days(1)
        })).unwrap();
        let run = manager.submit(spec).unwrap();
        let uri = format!("/mcp/{}", run.id);
        let token = manager.issue_task_token_for_tests(run.id);
        let listed = rpc(&app, &uri, &token, "tools/call", json!({"name":"list_work_items","arguments":{}})).await;
        let result: Value = serde_json::from_str(listed["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        assert_eq!(result["items"][0]["id"], visible.id.to_string());
        let detail = rpc(&app, &uri, &token, "tools/call", json!({"name":"get_work_item","arguments":{"id":visible.id}})).await;
        let detail: Value = serde_json::from_str(detail["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(detail["truncated"], json!(["description"]));
        let desc = detail["description"].as_str().unwrap();
        assert!(desc.ends_with('…') && desc.chars().count() <= 8_001);
        assert_eq!(manager.work_item(one.id, visible.id).unwrap().fields.description.len(), long_desc.len());
        let hidden = rpc(&app, &uri, &token, "tools/call", json!({"name":"get_work_item","arguments":{"id":hidden.id}})).await;
        assert_eq!(hidden["result"]["isError"], true);
        let finish = rpc(&app, &uri, &token, "tools/call", json!({"name":"finish_work_item","arguments":{"evidence":["x"]}})).await;
        assert_eq!(finish["result"]["isError"], true);
    }

    #[tokio::test]
    async fn tarefa_recebe_as_ferramentas_dos_servidores_do_preset() {
        let tools = json!([
            { "name": "buscar", "description": "busca", "inputSchema": { "type": "object" } },
            { "name": "nome inválido" },
            { "name": "delegate" },
        ]);
        let (url, seen) = fake_server(Mode::Sse, None, tools).await;
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let down = format!("http://{}/mcp", closed.local_addr().unwrap());
        drop(closed);

        // Agendada e só leitura: nenhuma CLI roda e a tarefa não delega.
        let bin = std::env::current_exe().unwrap();
        let manager =
            Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, bin)].into()).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let server = |name: &str, url: &str| av_core::McpServerRef { name: name.into(), url: url.into(), token_env: None };
        let preset = manager
            .create_preset(av_core::PresetInput {
                name: "Com MCP".into(),
                description: String::new(),
                agent: av_core::AgentKind::ClaudeCode,
                model: None,
                effort: None,
                autonomy: av_core::Autonomy::ReadOnly,
                isolated: false,
                instructions: String::new(),
                delegates_to: Vec::new(),
                mcp_servers: vec![server("fora", &down), server("docs", &url)],
                plugin_tools: Vec::new(),
                connections: Vec::new(),
                skills: Vec::new(),
                avatar: None,
            })
            .unwrap();
        let task = manager
            .submit(av_core::TaskSpec {
                preset_id: Some(preset.id),
                start_at: Some(chrono::Utc::now() + chrono::Duration::days(1)),
                ..serde_json::from_value(json!({ "agent": "claude_code", "prompt": "x", "cwd": std::env::temp_dir() })).unwrap()
            })
            .unwrap();
        let uri = format!("/mcp/{}", task.id);
        let token = manager.issue_task_token_for_tests(task.id);

        let init = rpc(&app, &uri, &token, "initialize", json!({})).await;
        assert!(init["result"]["instructions"].as_str().unwrap().contains("Ferramentas docs__*"));
        let list = rpc(&app, &uri, &token, "tools/list", json!({})).await;
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).filter(|n| !n.starts_with("question_") && !n.starts_with("watch") && !["update_plan", "suggest_task", "wrap_up"].contains(n)).collect();
        // O servidor fora do ar não derruba os outros; nome inválido fica de fora; com prefixo, `delegate`
        // não colide com a orquestração (que esta tarefa nem recebe).
        assert_eq!(names, ["docs__buscar", "docs__delegate"]);

        let call = rpc(&app, &uri, &token, "tools/call", json!({ "name": "docs__buscar", "arguments": { "q": "a" } })).await;
        assert_eq!(call["result"]["content"][0]["text"], "eco {\"q\":\"a\"}");
        // Sem `arguments`: normaliza para objeto vazio `{}`; tipo inválido vira erro JSON-RPC -32602.
        let omitted = rpc(&app, &uri, &token, "tools/call", json!({ "name": "docs__buscar" })).await;
        assert_eq!(omitted["result"]["content"][0]["text"], "eco {}");
        let invalid = rpc(&app, &uri, &token, "tools/call", json!({ "name": "docs__buscar", "arguments": "texto" })).await;
        assert_eq!(invalid["error"]["code"], -32602, "{invalid}");
        let invalid_arr = rpc(&app, &uri, &token, "tools/call", json!({ "name": "docs__buscar", "arguments": [1] })).await;
        assert_eq!(invalid_arr["error"]["code"], -32602, "{invalid_arr}");
        let before = seen.lock().unwrap().len();
        for name in ["docs__nome inválido", "docs__outra", "buscar"] {
            let call = rpc(&app, &uri, &token, "tools/call", json!({ "name": name, "arguments": {} })).await;
            assert_eq!(call["result"]["isError"], true);
            assert_eq!(call["result"]["content"][0]["text"], format!("ferramenta desconhecida: {name}"));
        }
        let call = rpc(&app, &uri, &token, "tools/call", json!({ "name": "delegate", "arguments": {} })).await;
        assert_eq!(call["result"]["content"][0]["text"], "esta tarefa não pode delegar");
        assert_eq!(seen.lock().unwrap().len(), before, "nome fora do catálogo não chega ao servidor");
        let _ = manager.cancel(task.id);
    }

    async fn api(app: &axum::Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {}", crate::TEST_TOKEN))
            .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// O passo de workflow que continua na worktree de outro lê o diff dela mesmo em só leitura, e não mexe nos serviços:
    /// o que subisse seria o do projeto, não o código da worktree.
    #[tokio::test]
    async fn passo_na_worktree_de_outro_recebe_o_diff_e_nao_opera_servicos() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("projeto");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("a.txt"), "antes\n").unwrap();
        let repo = git2::Repository::init(&project).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("a.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
        repo.commit(Some("HEAD"), &who, &who, "um", &tree, &[]).unwrap();

        let bin = std::env::current_exe().unwrap();
        let manager =
            Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, bin)].into()).unwrap();
        manager.add_project(&project.display().to_string(), None).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        // Agendadas, para não abrir a CLI.
        let later = chrono::Utc::now() + chrono::Duration::days(1);
        let spec = |cwd: &str, extra: Value| -> av_core::TaskSpec {
            let mut spec = json!({ "agent": "claude_code", "prompt": "x", "cwd": cwd, "start_at": later });
            spec.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            serde_json::from_value(spec).unwrap()
        };
        let owner = manager.submit(spec(&project.display().to_string(), json!({ "isolated": true }))).unwrap();
        let folder = owner.worktree.as_ref().unwrap().dir.clone();
        std::fs::write(std::path::Path::new(&folder).join("a.txt"), "depois\n").unwrap();
        let step = |autonomy: &str, meta: Option<String>| {
            let meta = meta.map(|owner| ("workflow-run.worktree".to_owned(), owner)).into_iter().collect();
            let options = av_core::SubmitOptions { meta, ..Default::default() };
            manager.submit_with(spec(&folder, json!({ "autonomy": autonomy })), options).unwrap().0
        };
        let call = |task: Uuid, method: &'static str, params: Value| {
            let (app, token) = (app.clone(), manager.issue_task_token_for_tests(task));
            async move { rpc(&app, &format!("/mcp/{task}"), &token, method, params).await }
        };

        let reader = step("read_only", Some(owner.id.to_string()));
        let diff = call(reader.id, "tools/call", json!({ "name": "changes", "arguments": {} })).await;
        let text = diff["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("-antes") && text.contains("+depois"), "{diff}");
        // O passo não é uma revisão: não registra ficha. Quem revisa recebe as duas, e o erro volta como resposta da ferramenta.
        let refused = call(reader.id, "tools/call", json!({ "name": "finish_review", "arguments": {} })).await;
        assert_eq!(refused["result"]["isError"], true, "{refused}");
        let review = crate::tool_sources::ReviewSource { manager: manager.clone(), task: reader.id, changes: true, form: true };
        let tools = review.catalog().await.unwrap().tools;
        assert_eq!(tools.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), ["changes", "finish_review"]);
        assert_eq!(tools[1]["inputSchema"]["properties"]["findings"]["items"]["required"], json!(["severity", "problem"]));
        let incomplete = json!({ "approved": false, "checked": ["li"] });
        let answer = review.call("finish_review", &incomplete).await.unwrap();
        assert!(answer["isError"] == true && answer["content"][0]["text"].as_str().unwrap().contains("`findings`"), "{answer}");
        // A revisão pedida manda achados a quem espera, mas não avisa nem pergunta (ADR 0093).
        let to_parent = crate::tool_sources::ParentSource { manager: manager.clone(), task: reader.id, notices: false, findings: true, siblings: false };
        let offered = to_parent.catalog().await.unwrap();
        assert_eq!(offered.tools.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), ["report_finding"]);
        assert!(offered.instructions.unwrap().contains("assim que o confirmar") && to_parent.call("notify_parent", &json!({ "text": "x" })).await.is_err());
        // Sem a marca do motor, a ferramenta nem existe.
        let other = step("read_only", None);
        let denied = call(other.id, "tools/call", json!({ "name": "changes", "arguments": {} })).await;
        assert_eq!(denied["result"]["isError"], true, "{denied}");

        let starts = |list: Value| list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "service_start");
        assert!(starts(call(step("full", None).id, "tools/list", json!({})).await));
        let writer = step("full", Some(owner.id.to_string()));
        assert!(!starts(call(writer.id, "tools/list", json!({})).await));
        let (_, seen) = api(&app, "GET", &format!("/api/tasks/{}/tools", writer.id), None).await;
        assert!(seen.to_string().contains("o passo roda na worktree de outra tarefa"), "{seen}");
    }

    /// O que a tabela de uso guarda de cada fim: o catálogo à parte, a chamada abandonada e o nome que o modelo inventou.
    #[tokio::test]
    async fn uso_conta_o_abandono_a_recusa_e_o_desconhecido_sem_guardar_o_nome() {
        const SLOW: &str = r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"lento"}}}\n' "$id" ;;
    *'"method":"tools/list"'*) sleep 2; printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"rapida"},{"name":"lenta"},{"name":"erro"}]}}\n' "$id" ;;
    *'"name":"lenta"'*) sleep 5; printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[]}}\n' "$id" ;;
    *'"name":"erro"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"isError":true,"content":[{"type":"text","text":"falhou"}]}}\n' "$id" ;;
    *'"method":"tools/call"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"ok"}]}}\n' "$id" ;;
  esac
done"#;
        let dir = tempfile::tempdir().unwrap();
        let script = av_fake_cli::sh(&dir.path().join("lento"), SLOW);
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, std::env::current_exe().unwrap())].into()).unwrap();
        let app = router(manager.clone(), &Config::for_tests());
        let connection = json!({ "name": "s", "terminal": true, "transport": { "kind": "stdio", "command": [script.display().to_string()] } });
        assert_eq!(api(&app, "POST", "/api/connections", Some(connection)).await.0, StatusCode::CREATED);
        let hub = |name: &str, args: Value| {
            let message = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
            let app = app.clone();
            async move { api(&app, "POST", "/api/hub/mcp?cwd=/tmp", Some(message)).await.1 }
        };
        assert_eq!(hub("s__rapida", json!({})).await["result"]["content"][0]["text"], "ok");
        assert_eq!(hub("s__erro", json!({})).await["result"]["isError"], true);
        assert_eq!(hub("s__rapida", json!([])).await["error"]["code"], -32602);
        assert_eq!(hub("segredo-do-modelo", json!({})).await["result"]["isError"], true);
        // A CLI desiste: o pedido é largado no meio.
        let gave_up = tokio::time::timeout(std::time::Duration::from_millis(150), hub("s__lenta", json!({}))).await;
        assert!(gave_up.is_err());

        let mut usage = Value::Null;
        for _ in 0..40 {
            usage = api(&app, "GET", "/api/connections/usage", None).await.1["usage"].clone();
            if usage.as_array().unwrap().iter().map(|u| u["calls"].as_u64().unwrap()).sum::<u64>() == 5 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let of = |source: &str, tool: &str| usage.as_array().unwrap().iter().find(|u| u["source"] == source && u["tool"] == tool).cloned().unwrap_or_else(|| panic!("{source} {tool}: {usage}"));
        let fast = of("mcp:s", "rapida");
        assert_eq!((&fast["calls"], &fast["failures"]), (&json!(2), &json!([{ "outcome": "refused", "calls": 1 }])), "{fast}");
        // O limite é a própria espera do catálogo: com ela na conta, a chamada passaria de 2 s. Um limite menor falha no
        // Windows do CI, onde abrir o shell e o `sed` já leva centenas de milissegundos.
        assert!(fast["avg_catalog_ms"].as_u64().unwrap() >= 1000 && fast["max_ms"].as_u64().unwrap() < 2000, "o catálogo não entra na chamada: {fast}");
        assert_eq!(fast["avg_bytes"], json!(json!({ "content": [{ "type": "text", "text": "ok" }] }).to_string().len()));
        assert_eq!(of("mcp:s", "erro")["failures"][0]["outcome"], "tool_error");
        let slow = of("mcp:s", "lenta");
        assert_eq!((&slow["failures"][0]["outcome"], &slow["avg_bytes"]), (&json!("canceled"), &Value::Null));
        assert!(slow["max_ms"].as_u64().unwrap() >= 80, "{slow}");
        assert_eq!(of("unknown", "")["failures"][0]["outcome"], "unknown");
        assert!(!usage.to_string().contains("segredo-do-modelo"));
    }

    #[tokio::test]
    async fn conexao_chega_a_tarefa_e_ao_terminal_com_diagnostico() {
        let dir = tempfile::tempdir().unwrap();
        let script = crate::stdio_mcp::tests::fake_server_script(dir.path());
        let bin = std::env::current_exe().unwrap();
        let manager =
            Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, bin)].into()).unwrap();
        manager.set_skills_dir(dir.path().join("skills"));
        let app = router(manager.clone(), &Config::for_tests());

        let connection = json!({
            "name": "fake",
            "transport": { "kind": "stdio", "command": [script.display().to_string()] },
            "credential": { "source": { "from": "command", "command": [crate::stdio_mcp::tests::fake_credential(dir.path())] }, "target": { "to": "env", "var": "MEU_SEGREDO" } },
            "terminal": true,
        });
        let (status, created) = api(&app, "POST", "/api/connections", Some(connection)).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        api(&app, "POST", "/api/connections", Some(json!({ "name": "desligada", "enabled": false,
            "transport": { "kind": "http", "url": "https://exemplo.com/mcp" } }))).await;
        let (status, _) = api(&app, "POST", "/api/skills", Some(json!({ "name": "revisar",
            "content": "---\ndescription: Revisa.\n---\nPasso", "terminal": true }))).await;
        assert_eq!(status, StatusCode::CREATED);
        let (_, tested) = api(&app, "POST", "/api/connections/test", Some(json!({ "name": "x",
            "transport": { "kind": "stdio", "command": [script.display().to_string()] } }))).await;
        assert_eq!(tested["ok"], true, "{tested}");

        // Tarefa só leitura, agendada para não abrir a CLI, com as conexões e a skill escolhidas no envio.
        let task = manager
            .submit(av_core::TaskSpec {
                autonomy: av_core::Autonomy::ReadOnly,
                start_at: Some(chrono::Utc::now() + chrono::Duration::days(1)),
                connections: Some(vec!["fake".into(), "desligada".into()]),
                skills: Some(vec!["revisar".into()]),
                ..serde_json::from_value(json!({ "agent": "claude_code", "prompt": "x", "cwd": std::env::temp_dir() })).unwrap()
            })
            .unwrap();
        let uri = format!("/mcp/{}", task.id);
        let token = manager.issue_task_token_for_tests(task.id);
        // O servidor stdio pode estar subindo no primeiro pedido.
        let mut names: Vec<String> = Vec::new();
        for _ in 0..50 {
            let list = rpc(&app, &uri, &token, "tools/list", json!({})).await;
            names = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).filter(|n| !n.starts_with("question_") && !n.starts_with("watch") && n != "suggest_task" && n != "wrap_up").collect();
            if names.iter().any(|n| n.starts_with("fake__")) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert_eq!(names, ["fake__ler", "skill_get", "skill_file"], "só leitura: sem fake__gravar");
        let call = rpc(&app, &uri, &token, "tools/call", json!({ "name": "fake__ler", "arguments": {} })).await;
        assert_eq!(call["result"]["content"][0]["text"], "segredo=s3");

        let (status, tools) = api(&app, "GET", &format!("/api/tasks/{}/tools", task.id), None).await;
        assert_eq!(status, StatusCode::OK);
        let skipped = tools["skipped"].as_array().unwrap();
        assert!(skipped.iter().any(|s| s["source"] == "mcp:desligada" && s["reason"].as_str().unwrap().contains("desligada")));
        assert!(skipped.iter().any(|s| s["tool"] == "fake__gravar"));
        // O peso: a do servidor fica atrás do `ToolSearch` do Claude Code, e a `question_create` entra direto.
        let weight = |source: &str| tools["sources"].as_array().unwrap().iter().find(|s| s["source"] == source).cloned().unwrap();
        let fake = weight("mcp:fake");
        assert_eq!((&fake["tools"], &fake["loaded_bytes"]), (&json!(1), &json!(0)), "{fake}");
        assert!(fake["bytes"].as_u64().unwrap() > 20 && fake["instructions_bytes"].as_u64().unwrap() > "use bem".len() as u64, "{fake}");
        let questions = weight("questions");
        assert!(questions["loaded_bytes"].as_u64().unwrap() > 0 && questions["loaded_bytes"].as_u64() < questions["bytes"].as_u64(), "{questions}");
        let sum: u64 = tools["tools"].as_array().unwrap().iter().filter(|t| t["source"] == "questions").map(|t| t["bytes"].as_u64().unwrap()).sum();
        assert_eq!(Some(sum), questions["bytes"].as_u64());

        // O uso da chamada ficou guardado (a gravação corre à parte).
        let mut usage = Value::Null;
        for _ in 0..20 {
            usage = api(&app, "GET", "/api/connections/usage", None).await.1;
            if usage["usage"].as_array().is_some_and(|u| !u.is_empty()) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(usage["usage"][0]["source"], "mcp:fake");
        assert_eq!(usage["usage"][0]["tool"], "ler");

        // O terminal recebe a conexão marcada para ele, sem filtro de leitura, e a skill como prompt.
        let hub = |method: &str, params: Value| {
            api(&app, "POST", "/api/hub/mcp?cwd=/tmp", Some(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })))
        };
        let (_, list) = hub("tools/list", json!({})).await;
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["fake__ler", "fake__gravar", "skill_get", "skill_file"]);
        let (_, status) = api(&app, "GET", "/api/hub/status?cwd=/tmp", None).await;
        assert_eq!(status["sources"][0]["loaded_bytes"], Value::Null, "não se sabe qual CLI vai abrir: {status}");
        let (_, prompts) = hub("prompts/list", json!({})).await;
        assert_eq!(prompts["result"]["prompts"][0]["name"], "revisar");
        let (_, prompt) = hub("prompts/get", json!({ "name": "revisar" })).await;
        assert!(prompt["result"]["messages"][0]["content"]["text"].as_str().unwrap().contains("Passo"));
        // O MCP do terminal é só do token mestre.
        let req = Request::post("/api/hub/mcp")
            .header(header::HOST, "127.0.0.1:7317")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string()))
            .unwrap();
        assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::UNAUTHORIZED);
        let _ = manager.cancel(task.id);
    }
}
