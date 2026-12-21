//! Codex.

use super::*;
use crate::model::{Autonomy, Cumulative, PlanItem, PlanStatus, StopReason};

pub(super) struct Codex;

impl Adapter for Codex {
    fn missing_session(&self, line: &str, id: &str) -> bool {
        line == format!("Error: thread/resume: thread/resume failed: no rollout found for thread id {id} (code -32600)")
    }

    fn invocation(&self, spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
        codex_invocation(spec, program, turn)
    }

    fn parse(&self, v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
        parse_codex(v, state)
    }

    fn ignored(&self) -> &'static [&'static str] {
        CODEX_IGNORED
    }

    fn interactive_tools(&self, o: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
        mcp_args(o)
    }

    fn stream_name(&self, v: &Value) -> String {
        let kind = crate::formats::type_name(&v["type"]);
        if kind.starts_with("item.") { format!("{kind}/{}", crate::formats::type_name(&v["item"]["type"])) } else { kind }
    }

    /// O `apply_patch` que falha só aparece no stderr: nenhum item do stream conta.
    fn parse_stderr(&self, line: String) -> EventKind {
        match line.find("apply_patch verification failed") {
            Some(at) => EventKind::Error { message: line[at..].to_owned() },
            None => EventKind::Stderr { line },
        }
    }

    fn after_turn(&self, probe: &SessionProbe) -> Option<TurnExtras> {
        let home = probe.codex_home.as_deref()?;
        let mut extras = codex_session(probe).unwrap_or_default();
        if let Some(since) = probe.turn_started {
            extras.images = crate::sessions::codex_generated_images(home, &probe.session, since);
        }
        Some(extras)
    }

    /// Sem as imagens: só o total da sessão importa aqui.
    fn session_tokens(&self, probe: &SessionProbe) -> Option<TokenUsage> {
        codex_session(probe)?.session_tokens
    }

    fn login_status_args(&self) -> Option<&'static [&'static str]> {
        Some(&["login", "status"])
    }

    /// `Logged in using ChatGPT`, `Logged in using an API key - sk-…` (a chave sai mascarada, e mesmo
    /// assim não é lida) ou `Not logged in`, no stderr, depois de avisos.
    fn parse_login_status(&self, success: bool, output: &str) -> Option<(LoginState, Option<LoginMethod>)> {
        let line = output.lines().map(str::trim).find(|l| l.starts_with("Logged in") || l.starts_with("Not logged in"))?;
        if !success || line.starts_with("Not logged in") {
            return Some((LoginState::LoggedOut, None));
        }
        let method = if line.contains("ChatGPT") {
            LoginMethod::Subscription
        } else if line.contains("API key") {
            LoginMethod::ApiKey
        } else {
            LoginMethod::Other
        };
        Some((LoginState::LoggedIn, Some(method)))
    }
}

/// Tipos da saída `--json` do Codex que não viram evento (`tipo` ou `item.*/item.type`).
const CODEX_IGNORED: &[&str] = &[
    // Começo do turno: sem dados; o fim (`turn.completed`) traz o uso.
    "turn.started",
    // Itens que só interessam quando terminam (`item.completed`); a lista de tarefas vira `Plan` em qualquer fase.
    "item.started/*",
    "item.updated/*",
];

/// A lista de tarefas que o Codex mantém (`todo_list`), inteira: o plano dele. Ele só diz feito ou não; o primeiro
/// não feito depois de um feito é o passo em andamento.
/// Modelo, limites e tokens do fim do arquivo da sessão (procurado nos dias de hoje e de quando a tarefa começou).
fn codex_session(probe: &SessionProbe) -> Option<TurnExtras> {
    let now = chrono::Local::now();
    let started = probe.started.with_timezone(&chrono::Local);
    let day = chrono::Duration::days(1);
    let mut days: Vec<String> = Vec::new();
    for d in [now, now - day, started, started - day] {
        let d = d.format("%Y/%m/%d").to_string();
        if !days.contains(&d) {
            days.push(d);
        }
    }
    crate::sessions::codex_turn(probe.codex_home.as_deref()?, &probe.session, &days)
}

fn codex_plan(item: &Value) -> EventKind {
    let mut items: Vec<PlanItem> = item["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let text = i["text"].as_str().map(str::trim).filter(|t| !t.is_empty())?.to_owned();
            let status = if i["completed"] == true { PlanStatus::Completed } else { PlanStatus::Pending };
            Some(PlanItem { text, status })
        })
        .collect();
    if items.iter().any(|i| i.status == PlanStatus::Completed)
        && let Some(next) = items.iter_mut().find(|i| i.status == PlanStatus::Pending)
    {
        next.status = PlanStatus::InProgress;
    }
    EventKind::Plan { items }
}


/// Os comandos do preset ([`TaskSpec::commands`]) na sandbox `workspace-write`. O Codex não tem lista de
/// comandos: a sandbox já roda qualquer um, só que sem rede e sem gravar fora da pasta. Com a lista, a rede liga
/// (`gh`, `az` e afins falam com a nuvem), e o `az` ganha a pasta `~/.azure`, onde renova o login. Só leitura comum
/// e `full` ficam como estão; a revisão com comandos roda na `workspace-write` (ver `codex_invocation`).
fn sandbox_for_commands(spec: &TaskSpec) -> Vec<String> {
    if !super::runs_commands(spec) {
        return Vec::new();
    }
    let mut args = vec!["-c".to_owned(), "sandbox_workspace_write.network_access=true".to_owned()];
    let any = spec.commands.iter().any(|c| c == crate::model::ANY_COMMAND);
    if (any || spec.commands.iter().any(|c| c == "az"))
        && let Some(home) = crate::paths::home()
    {
        let config = std::env::var_os("CODEX_HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| home.join(".codex"))
            .join("config.toml");
        let user = std::fs::read_to_string(config).ok();
        let roots = writable_roots(user.as_deref(), &home.join(".azure").display().to_string());
        args.extend(["-c".to_owned(), format!("sandbox_workspace_write.writable_roots={roots}")]);
    }
    args
}

/// A lista de `writable_roots` com `extra` somado às pastas que o `config.toml` do usuário já libera: o `-c`
/// troca a chave inteira, então sem somar elas sumiriam. Sai como array TOML (`["a","b"]`).
pub(crate) fn writable_roots(config: Option<&str>, extra: &str) -> String {
    let mut roots: Vec<String> = config
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|doc| {
            let list = doc.get("sandbox_workspace_write")?.get("writable_roots")?.as_array()?.clone();
            Some(list.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        })
        .unwrap_or_default();
    if !roots.iter().any(|r| r == extra) {
        roots.push(extra.to_owned());
    }
    let quoted: Vec<String> = roots.iter().map(|r| serde_json::to_string(r).unwrap_or_default()).collect();
    format!("[{}]", quoted.join(","))
}

fn codex_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    // `exec resume` não aceita -s nem -C: a sandbox vai por config e o
    // diretório vem do current_dir do processo.
    let mut args: Vec<String> = match &turn.resume {
        None => vec![
            "exec".into(),
            "--json".into(),
            "--skip-git-repo-check".into(),
            "-C".into(),
            spec.cwd.clone(),
        ],
        Some(_) => vec![
            "exec".into(),
            "resume".into(),
            "--json".into(),
            "--skip-git-repo-check".into(),
        ],
    };
    let sandbox = match spec.autonomy {
        // A revisão com comandos precisa gravar o que os testes gravam (`target/`, caches): `workspace-write`.
        Autonomy::ReadOnly if super::review_shell(spec) => Some("workspace-write"),
        Autonomy::ReadOnly => Some("read-only"),
        // `ask` é só do Claude Code e é recusado no envio (ADR 0028); se chegar, não passa de `edit`.
        Autonomy::Edit | Autonomy::Ask => Some("workspace-write"),
        Autonomy::Full => None,
    };
    match (sandbox, &turn.resume) {
        (None, _) => args.push("--dangerously-bypass-approvals-and-sandbox".into()),
        (Some(mode), None) => args.extend(["-s".into(), mode.into()]),
        (Some(mode), Some(_)) => args.extend(["-c".into(), format!("sandbox_mode=\"{mode}\"")]),
    }
    args.extend(sandbox_for_commands(spec));
    if let Some(model) = non_empty(&spec.model) {
        args.extend(["-m".into(), model.to_string()]);
    }
    if let Some(effort) = effort(spec) {
        args.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
    }
    let mut env = Vec::new();
    if let Some(o) = &turn.orchestration {
        let (mcp, token) = mcp_args(o);
        args.extend(mcp);
        env = token;
    }
    // `--image` aceita vários valores: com `=` e vírgula ele não engole os argumentos seguintes. SVG e AVIF vão pelo
    // caminho no prompt, como texto e PDF.
    let images: Vec<&str> = turn.attachments.iter().filter(|a| a.is_model_image()).map(|a| a.path.as_str()).collect();
    if !images.is_empty() {
        args.push(format!("--image={}", images.join(",")));
    }
    if let Some(session) = &turn.resume {
        args.push(session.clone());
    }
    // "-" = ler instruções do stdin.
    args.push("-".into());

    // O Codex não tem opção de texto de sistema: a função e as instruções abrem o primeiro prompt.
    let prompt = turn.prompt_with_paths(true);
    let stdin = match (persona(spec, turn), &turn.resume) {
        (Some(persona), None) => format!("{persona}\n\n{prompt}"),
        _ => prompt,
    };
    Invocation {
        program,
        args,
        stdin,
        env,
    }
}

/// O servidor MCP da tarefa no Codex, pelo `-c`, e o token no ambiente.
fn mcp_args(o: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
    let args = vec![
        "-c".into(),
        format!("mcp_servers.{MCP_SERVER}.url=\"{}\"", o.url),
        // O Codex lê o token da variável e manda `Authorization: Bearer`.
        "-c".into(),
        format!("mcp_servers.{MCP_SERVER}.bearer_token_env_var=\"{MCP_TOKEN_ENV}\""),
        // `wait` segura a chamada até as subtarefas terminarem; o padrão do Codex é 60 s.
        "-c".into(),
        format!("mcp_servers.{MCP_SERVER}.tool_timeout_sec=600"),
        // Sem terminal ninguém aprova a chamada, e o `exec` recusa o que pede aprovação.
        "-c".into(),
        format!("mcp_servers.{MCP_SERVER}.default_tools_approval_mode=\"approve\""),
    ];
    (args, vec![token_env(o)])
}

/// `None` quando a linha não é de um tipo que o parser lê.
fn parse_codex(v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let mut out = Vec::new();
    let item = &v["item"];
    if item["type"] == "todo_list" && matches!(v["type"].as_str(), Some("item.started" | "item.updated" | "item.completed")) {
        return Some(vec![codex_plan(item)]);
    }
    match v["type"].as_str() {
        Some("thread.started") => {
            if let Some(id) = v["thread_id"].as_str() {
                out.push(EventKind::SessionStarted {
                    session_id: id.to_string(),
                    model: None,
                    commands: Vec::new(),
                });
            }
        }
        Some("item.started") => match item["type"].as_str() {
            Some("command_execution") => out.push(EventKind::ToolCall {
                id: str_field(&item["id"]),
                name: "shell".into(),
                input: json!({ "command": item["command"] }),
                parent: None,
            }),
            Some("mcp_tool_call") => out.push(EventKind::ToolCall {
                id: str_field(&item["id"]),
                name: format!(
                    "{}.{}",
                    item["server"].as_str().unwrap_or("mcp"),
                    item["tool"].as_str().unwrap_or("tool")
                ),
                input: item["arguments"].clone(),
                parent: None,
            }),
            _ => return None,
        },
        Some("item.completed") => match item["type"].as_str() {
            Some("agent_message") => {
                if let Some(text) = item["text"].as_str() {
                    state.last_message = Some(text.to_string());
                }
                push_text(&mut out, item["text"].as_str(), false);
            }
            Some("reasoning") => push_text(&mut out, item["text"].as_str(), true),
            Some("command_execution") => out.push(tool_result(
                str_field(&item["id"]),
                item["aggregated_output"].as_str().unwrap_or_default(),
                item["exit_code"].as_i64().is_some_and(|c| c != 0) || item["status"] == "failed",
                None,
                Vec::new(),
            )),
            Some("mcp_tool_call") => {
                let failed = item["status"] == "failed" || !item["error"].is_null();
                let payload = if failed { &item["error"] } else { &item["result"] };
                out.push(tool_result_of(str_field(&item["id"]), payload, failed, None));
            }
            Some("file_change") => out.push(EventKind::ToolCall {
                id: None,
                name: "file_change".into(),
                input: item["changes"].clone(),
                parent: None,
            }),
            Some("web_search") => out.push(EventKind::ToolCall {
                id: None,
                name: "web_search".into(),
                input: json!({ "query": item["query"] }),
                parent: None,
            }),
            Some("error") => out.push(EventKind::Error {
                message: item["message"].as_str().unwrap_or("erro").to_string(),
            }),
            _ => return None,
        },
        Some("turn.completed") => out.push(EventKind::Result {
            text: state.last_message.clone(),
            is_error: false,
            cost_usd: None,
            duration_ms: None,
            tokens: codex_tokens(&v["usage"]),
            model: None,
            stop: None,
            by_model: Vec::new(),
            // O `usage` do fim do turno é o total da sessão.
            cumulative: Cumulative { cost: false, tokens: true },
        }),
        Some("turn.failed") => out.push(EventKind::Result {
            text: v["error"]["message"].as_str().map(String::from),
            is_error: true,
            cost_usd: None,
            duration_ms: None,
            tokens: None,
            model: None,
            stop: Some(StopReason::Error),
            by_model: Vec::new(),
            cumulative: Cumulative::default(),
        }),
        Some("error") => out.push(EventKind::Error {
            message: v["message"].as_str().unwrap_or("erro").to_string(),
        }),
        _ => return None,
    }
    Some(out)
}


/// `usage` do `turn.completed` do Codex (`cached_input_tokens` já está dentro de `input_tokens`).
pub(crate) fn codex_tokens(usage: &serde_json::Value) -> Option<TokenUsage> {
    Some(TokenUsage {
        input: usage["input_tokens"].as_u64()?,
        output: usage["output_tokens"].as_u64().unwrap_or(0),
        cached: usage["cached_input_tokens"].as_u64().unwrap_or(0),
        cache_write: usage["cache_write_input_tokens"].as_u64().unwrap_or(0),
    })
}

// ------------------------------------------------------------------------------------------------- sessão viva (app-server)

/// Estado da sessão viva do `codex app-server`: guarda o `threadId` aberto na conexão, o `turnId` do turno
/// em andamento (para `turn/interrupt`), o modelo e o uso acumulado de tokens informado pelo servidor.
#[derive(Default, Debug)]
pub(crate) struct CodexLiveState {
    pub(crate) thread_id: Option<String>,
    pub(crate) turn_id: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) last_tokens: Option<TokenUsage>,
    pub(crate) partial: String,
}

fn codex_sandbox_mode(spec: &TaskSpec) -> &'static str {
    match spec.autonomy {
        Autonomy::ReadOnly if super::review_shell(spec) => "workspace-write",
        Autonomy::ReadOnly => "read-only",
        Autonomy::Edit | Autonomy::Ask => "workspace-write",
        Autonomy::Full => "danger-full-access",
    }
}

/// Processo persistente do Codex (`codex app-server`), falando JSON-RPC 2.0 sobre stdio.
pub(crate) fn live_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    let mut args: Vec<String> = vec!["app-server".into()];
    args.extend(sandbox_for_commands(spec));
    if let Some(model) = non_empty(&spec.model) {
        args.extend(["-c".into(), format!("model=\"{model}\"")]);
    }
    if let Some(effort) = effort(spec) {
        args.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
    }
    let mut env = Vec::new();
    if let Some(o) = &turn.orchestration {
        let (mcp, token) = mcp_args(o);
        args.extend(mcp);
        env = token;
    }
    Invocation { program, args, stdin: String::new(), env }
}

/// O processo `app-server` serve para o próximo turno se os argumentos de processo (`-c`, MCP, sandbox) e o
/// ambiente não mudaram.
pub(crate) fn live_reconcile(current: &Invocation, next: &Invocation) -> claude::session::Reconcile {
    if current.args == next.args && current.env == next.env && current.program == next.program {
        claude::session::Reconcile::Keep(Vec::new())
    } else {
        claude::session::Reconcile::Reopen
    }
}

pub(crate) fn live_initialize_line(id: &str) -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "clientInfo": { "name": "agent-vision", "version": env!("CARGO_PKG_VERSION") }
        }
    })
    .to_string()
}

pub(crate) fn live_initialized_line() -> String {
    serde_json::json!({ "jsonrpc": "2.0", "method": "initialized" }).to_string()
}

/// Abre uma thread nova (`thread/start`) ou retoma uma existente (`thread/resume`) no `codex app-server`.
pub(crate) fn live_thread_line(id: &str, spec: &TaskSpec, turn: &Turn) -> String {
    let mut params = serde_json::Map::new();
    params.insert("cwd".into(), serde_json::json!(spec.cwd));
    params.insert("sandbox".into(), serde_json::json!(codex_sandbox_mode(spec)));
    params.insert("approvalPolicy".into(), serde_json::json!("never"));
    if let Some(model) = non_empty(&spec.model) {
        params.insert("model".into(), serde_json::json!(model));
    }
    let method = if let Some(thread_id) = &turn.resume {
        params.insert("threadId".into(), serde_json::json!(thread_id));
        "thread/resume"
    } else {
        if let Some(persona) = persona(spec, turn) {
            params.insert("developerInstructions".into(), serde_json::json!(persona));
        }
        "thread/start"
    };
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    })
    .to_string()
}

/// Inicia um turno (`turn/start`) na thread aberta do `codex app-server`.
pub(crate) fn live_turn_message(spec: &TaskSpec, turn: &Turn, thread_id: &str, id: &str) -> String {
    let prompt = turn.prompt_with_paths(true);
    let mut input = vec![serde_json::json!({ "type": "text", "text": prompt })];
    for a in turn.attachments.iter().filter(|a| a.is_model_image()) {
        input.push(serde_json::json!({ "type": "localImage", "path": a.path }));
    }
    let mut params = serde_json::Map::new();
    params.insert("threadId".into(), serde_json::json!(thread_id));
    params.insert("input".into(), serde_json::Value::Array(input));
    if let Some(model) = non_empty(&spec.model) {
        params.insert("model".into(), serde_json::json!(model));
    }
    if let Some(effort) = effort(spec) {
        params.insert("effort".into(), serde_json::json!(effort));
    }
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "turn/start",
        "params": params,
    })
    .to_string()
}

pub(crate) fn live_interrupt(id: &str, thread_id: &str, turn_id: &str) -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "turn/interrupt",
        "params": { "threadId": thread_id, "turnId": turn_id }
    })
    .to_string()
}

fn app_server_tokens(usage: &serde_json::Value) -> Option<TokenUsage> {
    Some(TokenUsage {
        input: usage["inputTokens"].as_u64()?,
        output: usage["outputTokens"].as_u64().unwrap_or(0),
        cached: usage["cachedInputTokens"].as_u64().unwrap_or(0),
        cache_write: usage["cacheWriteInputTokens"].as_u64().unwrap_or(0),
    })
}

/// Interpreta uma linha JSON-RPC do `codex app-server` em eventos do domínio e quadros da sessão viva.
pub(crate) fn read_live_line(text: &str, state: &mut ParseState, live: &mut CodexLiveState) -> claude::session::Line {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return claude::session::Line { events: vec![EventKind::Raw { line: text.to_owned() }], frame: None };
    };
    // Resposta a um pedido nosso (`id` sem `method`).
    if v.get("method").is_none() && v.get("id").is_some() {
        let request_id = v["id"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| v["id"].as_u64().map(|n| n.to_string()))
            .unwrap_or_default();
        if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
            let message = err["message"].as_str().unwrap_or("erro no codex app-server").to_owned();
            // Falha no `turn/start` (ids de turno começam com `turn-`): encerra o turno como erro.
            if request_id.starts_with("turn-") {
                return claude::session::Line {
                    events: vec![
                        EventKind::Error { message: message.clone() },
                        EventKind::Result {
                            text: Some(message),
                            is_error: true,
                            cost_usd: None,
                            duration_ms: None,
                            tokens: None,
                            model: live.model.clone(),
                            stop: Some(StopReason::Error),
                            by_model: Vec::new(),
                            cumulative: Cumulative::default(),
                        },
                    ],
                    frame: Some(claude::session::Frame::TurnEnded(claude::session::TurnEnd::default())),
                };
            }
            return claude::session::Line {
                events: Vec::new(),
                frame: Some(claude::session::Frame::Response {
                    request_id,
                    outcome: Err(claude::session::ControlError { message, code: None }),
                }),
            };
        }
        let result = v.get("result").cloned().unwrap_or(serde_json::Value::Null);
        if let Some(tid) = result["thread"]["id"].as_str() {
            live.thread_id = Some(tid.to_owned());
        }
        if let Some(model) = result["model"].as_str().filter(|m| !m.is_empty()) {
            live.model = Some(model.to_owned());
        }
        if let Some(turn_id) = result["turn"]["id"].as_str() {
            live.turn_id = Some(turn_id.to_owned());
        }
        return claude::session::Line {
            events: Vec::new(),
            frame: Some(claude::session::Frame::Response { request_id, outcome: Ok(result) }),
        };
    }

    let Some(method) = v["method"].as_str() else {
        return claude::session::Line { events: Vec::new(), frame: None };
    };
    let params = &v["params"];
    let mut events = Vec::new();
    let mut frame = None;
    match method {
        "thread/started" => {
            if let Some(tid) = params["thread"]["id"].as_str() {
                live.thread_id = Some(tid.to_owned());
                events.push(EventKind::SessionStarted {
                    session_id: tid.to_owned(),
                    model: live.model.clone(),
                    commands: Vec::new(),
                });
            }
        }
        "turn/started" => {
            if let Some(turn_id) = params["turn"]["id"].as_str() {
                live.turn_id = Some(turn_id.to_owned());
            }
            live.partial.clear();
            live.last_tokens = None;
            frame = Some(claude::session::Frame::TurnStarted { session_id: live.thread_id.clone() });
        }
        "item/agentMessage/delta" => {
            if let Some(delta) = params["delta"].as_str().filter(|d| !d.is_empty()) {
                live.partial.push_str(delta);
                events.push(EventKind::Partial { thinking: false, text: live.partial.clone() });
            }
        }
        "thread/tokenUsage/updated" => {
            let tu = &params["tokenUsage"];
            if let Some(last) = app_server_tokens(&tu["last"]) {
                let window = tu["modelContextWindow"].as_u64();
                events.push(EventKind::Context { used: Some(last.input + last.output), window });
                live.last_tokens = Some(last);
            }
        }
        "item/completed" => {
            let item = &params["item"];
            let id = item["id"].as_str().map(str::to_owned);
            match item["type"].as_str() {
                Some("agentMessage") => {
                    live.partial.clear();
                    if let Some(text) = item["text"].as_str().filter(|t| !t.trim().is_empty()) {
                        state.last_message = Some(text.to_owned());
                        events.push(EventKind::Message { text: text.to_owned() });
                    }
                }
                Some("reasoning") => {
                    let summary = item["summary"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|s| s.as_str()).collect::<Vec<_>>().join("\n"))
                        .unwrap_or_default();
                    if !summary.trim().is_empty() {
                        events.push(EventKind::Thinking { text: summary });
                    }
                }
                Some("commandExecution") => {
                    let cmd = item["command"].as_str().unwrap_or("");
                    events.push(EventKind::ToolCall {
                        id: id.clone(),
                        name: "shell".into(),
                        input: serde_json::json!({ "command": cmd }),
                        parent: None,
                    });
                    let exit = item["exitCode"].as_i64();
                    let failed = item["status"].as_str() == Some("failed") || exit.is_some_and(|c| c != 0);
                    let output = item["aggregatedOutput"].as_str().unwrap_or("");
                    events.push(tool_result_of(id, &serde_json::Value::String(output.to_owned()), failed, None));
                }
                Some("fileChange") => {
                    let changes = &item["changes"];
                    let failed = item["status"].as_str() == Some("failed");
                    events.push(EventKind::ToolCall {
                        id: id.clone(),
                        name: "file_change".into(),
                        input: changes.clone(),
                        parent: None,
                    });
                    events.push(tool_result_of(id, changes, failed, None));
                }
                Some("mcpToolCall") => {
                    let server = item["server"].as_str().unwrap_or("mcp");
                    let tool = item["tool"].as_str().unwrap_or("call");
                    events.push(EventKind::ToolCall {
                        id: id.clone(),
                        name: format!("{server}/{tool}"),
                        input: item["arguments"].clone(),
                        parent: None,
                    });
                    let failed = item["status"].as_str() == Some("failed") || !item["error"].is_null();
                    let payload = if failed { &item["error"] } else { &item["result"] };
                    events.push(tool_result_of(id, payload, failed, None));
                }
                Some("webSearch") => {
                    events.push(EventKind::ToolCall {
                        id: id.clone(),
                        name: "web_search".into(),
                        input: serde_json::json!({ "query": item["query"] }),
                        parent: None,
                    });
                    events.push(tool_result_of(id, &item["results"], false, None));
                }
                _ => {}
            }
        }
        "turn/completed" => {
            let turn = &params["turn"];
            let status = turn["status"].as_str().unwrap_or("completed");
            let is_error = status != "completed";
            let stop = match status {
                "completed" => None,
                "interrupted" => Some(StopReason::Aborted),
                _ => Some(StopReason::Error),
            };
            let error = turn["error"]["message"].as_str().map(str::to_owned);
            let duration_ms = turn["durationMs"].as_u64();
            live.turn_id = None;
            live.partial.clear();
            events.push(EventKind::Result {
                text: error.filter(|_| is_error).or_else(|| state.last_message.take()),
                is_error,
                cost_usd: None,
                duration_ms,
                tokens: live.last_tokens.take(),
                model: live.model.clone(),
                stop,
                by_model: Vec::new(),
                cumulative: Cumulative::default(),
            });
            frame = Some(claude::session::Frame::TurnEnded(claude::session::TurnEnd::default()));
        }
        _ => {}
    }
    claude::session::Line { events, frame }
}

