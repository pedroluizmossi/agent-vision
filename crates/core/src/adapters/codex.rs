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

