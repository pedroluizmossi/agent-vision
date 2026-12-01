//! Tradução entre o modelo do orquestrador e cada CLI de agent:
//! como montar a invocação e como normalizar a saída JSONL em [`EventKind`].

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::model::{AgentKind, Attachment, Autonomy, EventKind, LimitStatus, TaskSpec, UsageLimit};

/// Limite de caracteres guardado por saída de ferramenta, para não inflar o banco.
const MAX_TOOL_OUTPUT: usize = 4_000;

/// Processo a ser executado. O prompt vai por stdin para não depender de
/// escaping de argumentos (e para prompts que começam com `-`).
#[derive(Debug, Clone)]
pub struct Invocation {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub stdin: String,
    /// Variáveis de ambiente a mais para o processo.
    pub env: Vec<(String, String)>,
}

/// Nome do servidor MCP de orquestração dentro das CLIs (`mcp__agent_vision__delegate`...).
pub const MCP_SERVER: &str = "agent_vision";

/// Ferramentas do Claude Code que uma tarefa só leitura com MCP mantém (`--tools`).
const READ_TOOLS: &str = "Read,Grep,Glob";

/// Como a CLI alcança as ferramentas de orquestração (delegar, esperar, mesclar) desta tarefa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Orchestration {
    /// Endpoint MCP (HTTP) do daemon já com o id da tarefa.
    pub url: String,
    /// Extensão que expõe as mesmas ferramentas no Oh My Pi, que não aceita MCP por execução.
    pub omp_extension: Option<PathBuf>,
    /// Token desta tarefa no `/mcp/{id}`, criado quando o turno abre. Vai para a CLI só pela
    /// variável [`MCP_TOKEN_ENV`], nunca no argv (que qualquer usuário da máquina lê no `ps`).
    pub token: String,
    /// A tarefa pode delegar: no Oh My Pi, a extensão só registra as ferramentas de orquestração com isto.
    pub delegate: bool,
}

/// Variável de ambiente com o token da tarefa no servidor MCP do daemon (as três CLIs).
pub const MCP_TOKEN_ENV: &str = "AV_MCP_TOKEN";

/// Marca toda CLI que o daemon abre para um agent, com ou sem MCP: é por ela que o `av mcp` da configuração
/// do usuário sabe que está numa tarefa e não oferece as ferramentas do terminal (ADR 0020).
pub const TASK_ENV: &str = "AV_TASK";

/// Liga ou desliga o Code Mode (experimental) do Claude Code.
pub const CODE_MODE_ENV: &str = "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE";

/// Valor de `--settings` que fixa o Code Mode. Com `-p`, o Claude Code só o liga por aqui (a variável do
/// processo não basta), e o que vem aqui vale sobre o `settings.json` do usuário.
pub fn code_mode_settings(on: bool) -> String {
    json!({ "env": { CODE_MODE_ENV: if on { "1" } else { "0" } } }).to_string()
}

/// Variáveis que levam o token da tarefa à CLI.
fn token_env(turn: &Turn) -> Vec<(String, String)> {
    turn.orchestration.iter().map(|o| (MCP_TOKEN_ENV.to_owned(), o.token.clone())).collect()
}

/// Um turno da conversa: a instrução e, a partir do segundo, a sessão a retomar.
#[derive(Debug, Clone)]
pub struct Turn {
    pub prompt: String,
    pub resume: Option<String>,
    /// `None`: a tarefa roda sem as ferramentas de orquestração.
    pub orchestration: Option<Orchestration>,
    /// Quanto a tarefa ainda pode gastar, em dólares, se ela tiver teto de custo.
    pub budget_usd: Option<f64>,
    /// Arquivos anexados à mensagem (imagens, PDF, texto). As imagens vão ao Codex por `--image`; o
    /// resto, e tudo no Claude Code e no Oh My Pi, vai pelo caminho no fim do prompt (lido pela ferramenta
    /// de leitura da CLI), com a pasta liberada no Claude.
    pub attachments: Vec<Attachment>,
    /// Entregas de subtarefas que este turno leva: foi o daemon que o abriu, não o usuário.
    pub deliveries: Vec<crate::model::DeliveryItem>,
    /// A sessão retomada é do Code Mode do Claude Code, que recusa continuá-la com ele desligado.
    pub code_mode: bool,
}

impl Turn {
    pub fn first(spec: &TaskSpec) -> Self {
        Self {
            prompt: spec.prompt.clone(),
            resume: None,
            orchestration: None,
            budget_usd: None,
            attachments: Vec::new(),
            deliveries: Vec::new(),
            code_mode: false,
        }
    }

    /// O prompt com a lista dos anexos no fim, para as CLIs que leem o arquivo pelo caminho. Com
    /// `skip_images`, as imagens ficam de fora (o Codex as recebe por `--image`).
    fn prompt_with_paths(&self, skip_images: bool) -> String {
        let list: Vec<String> = self
            .attachments
            .iter()
            .filter(|a| !(skip_images && a.is_image()))
            .map(|a| format!("- {}", a.path))
            .collect();
        if list.is_empty() {
            return self.prompt.clone();
        }
        format!("{}\n\nArquivos anexados (leia cada um):\n{}", self.prompt, list.join("\n"))
    }

    /// Pastas dos anexos, sem repetir, na ordem.
    fn attachment_dirs(&self) -> Vec<String> {
        let mut dirs: Vec<String> = Vec::new();
        for a in &self.attachments {
            if let Some(dir) = std::path::Path::new(&a.path).parent().map(|d| d.display().to_string())
                && !dirs.contains(&dir)
            {
                dirs.push(dir);
            }
        }
        dirs
    }
}

pub fn build_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    match spec.agent {
        AgentKind::ClaudeCode => claude_invocation(spec, program, turn),
        AgentKind::Codex => codex_invocation(spec, program, turn),
        AgentKind::Omp => omp_invocation(spec, program, turn),
    }
}

/// Estado mantido entre linhas de um mesmo processo.
#[derive(Debug, Default)]
pub struct ParseState {
    last_message: Option<String>,
    omp_cost: Option<f64>,
    omp_tokens: Option<crate::model::TokenUsage>,
    /// Modelo da última resposta do Oh My Pi (`message_end`).
    omp_model: Option<String>,
    /// Linhas JSON lidas e as que nenhum parser reconheceu; o `Runner` entrega ao `Manager`.
    pub tally: crate::formats::Tally,
    /// Bloco da resposta sendo gerado: se é raciocínio e o texto acumulado.
    partial: Option<(bool, String)>,
}

impl ParseState {
    /// Junta um pedaço ao bloco atual (outro tipo de bloco começa um novo) e devolve o acumulado.
    fn push_partial(&mut self, thinking: bool, piece: Option<&str>) -> Option<EventKind> {
        let piece = piece.filter(|p| !p.is_empty())?;
        let block = match &mut self.partial {
            Some((kind, text)) if *kind == thinking => {
                text.push_str(piece);
                text
            }
            slot => &mut slot.insert((thinking, piece.to_owned())).1,
        };
        Some(EventKind::Partial { thinking, text: block.clone() })
    }
}

/// Tipos da saída `stream-json` do Claude Code que não viram evento.
const CLAUDE_IGNORED: &[&str] = &[
    // Mensagens de sistema além do `init` (hooks, status, compactação, nova tentativa da API):
    // informativas, sem resultado nem uso.
    "system/*",
];

/// Tipos da saída `--json` do Codex que não viram evento (`tipo` ou `item.*/item.type`).
const CODEX_IGNORED: &[&str] = &[
    // Começo do turno: sem dados; o fim (`turn.completed`) traz o uso.
    "turn.started",
    // Itens que só interessam quando terminam (`item.completed`), e o andamento da lista de tarefas.
    "item.started/*",
    "item.updated/*",
    // Lista de tarefas que o agent mantém: plano dele, não uma ação.
    "item.completed/todo_list",
];

/// Tipos da saída `--mode json` do Oh My Pi que não viram evento.
const OMP_IGNORED: &[&str] = &[
    // Marcos do laço do agent; o resultado e o uso vêm de `message_end` e `agent_end`.
    "agent_start",
    "turn_start",
    "turn_end",
    // Começo da mensagem; os pedaços (`message_update`) viram resposta parcial e a completa vem em
    // `message_end`.
    "message_start",
    // Saída parcial de uma ferramenta; a final vem em `tool_execution_end`.
    "tool_execution_update",
    // Compactação do contexto e nova tentativa automática: avisos da CLI, sem uso próprio.
    "auto_compaction_start",
    "auto_compaction_end",
    "auto_retry_start",
    "auto_retry_end",
];

pub fn parse_line(agent: AgentKind, line: &str, state: &mut ParseState) -> Vec<EventKind> {
    let line = line.trim();
    if line.is_empty() {
        return vec![];
    }
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return vec![EventKind::Raw {
            line: line.to_string(),
        }];
    };
    let (events, ignored) = match agent {
        AgentKind::ClaudeCode => (parse_claude(&value, state), CLAUDE_IGNORED),
        AgentKind::Codex => (parse_codex(&value, state), CODEX_IGNORED),
        AgentKind::Omp => (parse_omp(&value, state), OMP_IGNORED),
    };
    let unhandled = events.is_none().then(|| stream_name(agent, &value));
    state.tally.line(unhandled, ignored);
    events.unwrap_or_default()
}

/// Nome de uma linha do stream para a contagem de formato: o `type`, com o subtipo quando ele decide
/// o que a linha é (`system/<subtype>` no Claude, `item.completed/<item.type>` no Codex).
fn stream_name(agent: AgentKind, v: &Value) -> String {
    let kind = crate::formats::type_name(&v["type"]);
    match (agent, v["type"].as_str()) {
        (AgentKind::ClaudeCode, Some("system")) => format!("{kind}/{}", crate::formats::type_name(&v["subtype"])),
        (AgentKind::Codex, Some(t)) if t.starts_with("item.") => format!("{kind}/{}", crate::formats::type_name(&v["item"]["type"])),
        _ => kind,
    }
}

/// Argumentos e variáveis que levam o MCP da tarefa a uma CLI **interativa** (o terminal da tarefa,
/// ADR 0019): o mesmo servidor do modo não interativo, sem tocar no modo de permissão nem no modelo,
/// que ficam com quem digita. Os argumentos vão antes do `--resume`/`resume` da sessão. O token vai só
/// pela variável [`MCP_TOKEN_ENV`].
pub fn interactive_tools(agent: AgentKind, orchestration: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
    let o = orchestration;
    let token = (MCP_TOKEN_ENV.to_owned(), o.token.clone());
    match agent {
        AgentKind::ClaudeCode => {
            let config = json!({ "mcpServers": { MCP_SERVER: {
                "type": "http",
                "url": o.url,
                "headers": { "Authorization": format!("Bearer ${{{MCP_TOKEN_ENV}}}") },
            } } });
            (vec!["--mcp-config".into(), config.to_string(), "--allowedTools".into(), format!("mcp__{MCP_SERVER}")], vec![token])
        }
        AgentKind::Codex => (
            vec![
                "-c".into(), format!("mcp_servers.{MCP_SERVER}.url=\"{}\"", o.url),
                "-c".into(), format!("mcp_servers.{MCP_SERVER}.bearer_token_env_var=\"{MCP_TOKEN_ENV}\""),
                "-c".into(), format!("mcp_servers.{MCP_SERVER}.tool_timeout_sec=600"),
                "-c".into(), format!("mcp_servers.{MCP_SERVER}.default_tools_approval_mode=\"approve\""),
            ],
            vec![token],
        ),
        AgentKind::Omp => {
            let Some(extension) = &o.omp_extension else { return (Vec::new(), Vec::new()) };
            let mut env = vec![(crate::orchestration::OMP_URL_ENV.to_owned(), o.url.clone()), token];
            if o.delegate {
                env.push((crate::orchestration::OMP_DELEGATE_ENV.to_owned(), "1".to_owned()));
            }
            (vec![format!("--extension={}", extension.display())], env)
        }
    }
}

// ---------------------------------------------------------------- Claude Code

fn claude_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    // `--include-partial-messages`: os pedaços da resposta enquanto ela é gerada (`stream_event`),
    // que o app mostra ao vivo; a resposta completa continua vindo em `assistant`.
    let mut args: Vec<String> = ["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages"]
        .map(String::from)
        .to_vec();
    if let Some(session) = &turn.resume {
        args.extend(["--resume".into(), session.clone()]);
    }
    // Fixo nos dois sentidos: o modo não muda com a configuração do usuário, só com a sessão retomada.
    args.extend(["--settings".into(), code_mode_settings(turn.code_mode)]);
    for dir in turn.attachment_dirs() {
        args.extend(["--add-dir".into(), dir]);
    }
    // Só lê e recebe o MCP do daemon (code-index): o modo `plan` bloqueia as ferramentas MCP, então
    // vai `dontAsk` (nega o que não foi liberado) com só as ferramentas de leitura.
    let read_only_mcp = spec.autonomy == Autonomy::ReadOnly && turn.orchestration.is_some();
    match spec.autonomy {
        Autonomy::ReadOnly if read_only_mcp => args.extend(
            ["--permission-mode", "dontAsk", "--tools", READ_TOOLS].map(String::from),
        ),
        // No Code Mode, o script alcança as ferramentas por dentro: `--tools` tira as de escrita e o shell
        // (conferido com a CLI real), sem depender do que o modo `plan` barra ali.
        Autonomy::ReadOnly if turn.code_mode => args.extend(
            ["--permission-mode", "dontAsk", "--tools", READ_TOOLS, "--allowedTools", READ_TOOLS, "--strict-mcp-config"].map(String::from),
        ),
        Autonomy::ReadOnly => args.extend(["--permission-mode".into(), "plan".into()]),
        Autonomy::Edit => args.extend(["--permission-mode".into(), "acceptEdits".into()]),
        Autonomy::Full => args.push("--dangerously-skip-permissions".into()),
    }
    if let Some(model) = non_empty(&spec.model) {
        args.extend(["--model".into(), model.to_string()]);
    }
    if let Some(effort) = effort(spec) {
        args.extend(["--effort".into(), effort.to_string()]);
    }
    if let Some(persona) = persona(spec) {
        args.extend(["--append-system-prompt".into(), persona]);
    }
    if let Some(budget) = turn.budget_usd {
        args.extend(["--max-budget-usd".into(), format!("{budget:.4}")]);
    }
    if let Some(o) = &turn.orchestration {
        // O Claude Code expande `${VAR}` nos cabeçalhos do `--mcp-config` (conferido com a CLI real):
        // o argv leva só o nome da variável, e o token fica no ambiente do processo.
        let config = json!({ "mcpServers": { MCP_SERVER: {
            "type": "http",
            "url": o.url,
            "headers": { "Authorization": format!("Bearer ${{{MCP_TOKEN_ENV}}}") },
        } } });
        // Sem terminal ninguém aprova a chamada; as ferramentas do servidor já saem liberadas.
        args.extend([
            "--mcp-config".into(),
            config.to_string(),
            "--allowedTools".into(),
            if read_only_mcp { format!("mcp__{MCP_SERVER},{READ_TOOLS}") } else { format!("mcp__{MCP_SERVER}") },
        ]);
        // Um `code-index` nas configurações do usuário teria as mesmas ferramentas com outro prefixo;
        // o agent escolheria esse, negado aqui. Só o servidor do daemon fica visível.
        if read_only_mcp {
            args.push("--strict-mcp-config".into());
        }
    }
    Invocation {
        program,
        args,
        stdin: turn.prompt_with_paths(false),
        env: token_env(turn),
    }
}

/// `None` quando a linha não é de um tipo que o parser lê.
fn parse_claude(v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let mut out = Vec::new();
    match v["type"].as_str() {
        Some("system") if v["subtype"] == "init" => {
            if let Some(id) = v["session_id"].as_str() {
                out.push(EventKind::SessionStarted {
                    session_id: id.to_string(),
                    model: v["model"].as_str().map(String::from),
                });
            }
        }
        Some("assistant") => {
            for block in v["message"]["content"].as_array().into_iter().flatten() {
                match block["type"].as_str() {
                    Some("text") => push_text(&mut out, block["text"].as_str(), false),
                    Some("thinking") => push_text(&mut out, block["thinking"].as_str(), true),
                    Some("tool_use") => out.push(EventKind::ToolCall {
                        id: str_field(&block["id"]),
                        name: block["name"].as_str().unwrap_or("tool").to_string(),
                        input: block["input"].clone(),
                    }),
                    _ => {}
                }
            }
        }
        Some("user") => {
            for block in v["message"]["content"].as_array().into_iter().flatten() {
                if block["type"] == "tool_result" {
                    out.push(EventKind::ToolResult {
                        id: str_field(&block["tool_use_id"]),
                        output: truncate(&content_to_string(&block["content"])),
                        is_error: block["is_error"].as_bool().unwrap_or(false),
                    });
                }
            }
        }
        Some("result") => out.push(EventKind::Result {
            text: v["result"].as_str().map(String::from),
            is_error: v["is_error"].as_bool().unwrap_or(false)
                || v["subtype"].as_str().is_some_and(|s| s != "success"),
            cost_usd: v["total_cost_usd"].as_f64(),
            duration_ms: v["duration_ms"].as_u64(),
            tokens: claude_tokens(&v["usage"]),
            model: None,
        }),
        Some("rate_limit_event") => {
            let limits = claude_limits(&v["rate_limit_info"]);
            if !limits.is_empty() {
                out.push(EventKind::RateLimit { limits });
            }
        }
        // Pedaços da resposta (`--include-partial-messages`). Os de subagentes (`parent_tool_use_id`)
        // ficam de fora: a conversa mostra só a resposta da própria tarefa.
        Some("stream_event") => {
            if v["parent_tool_use_id"].is_null() {
                let event = &v["event"];
                match event["type"].as_str() {
                    Some("content_block_start") | Some("message_start") => state.partial = None,
                    Some("content_block_delta") => {
                        let delta = &event["delta"];
                        match delta["type"].as_str() {
                            Some("text_delta") => out.extend(state.push_partial(false, delta["text"].as_str())),
                            Some("thinking_delta") => out.extend(state.push_partial(true, delta["thinking"].as_str())),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => return None,
    }
    Some(out)
}

// ---------------------------------------------------------------------- Codex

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
        Autonomy::ReadOnly => Some("read-only"),
        Autonomy::Edit => Some("workspace-write"),
        Autonomy::Full => None,
    };
    match (sandbox, &turn.resume) {
        (None, _) => args.push("--dangerously-bypass-approvals-and-sandbox".into()),
        (Some(mode), None) => args.extend(["-s".into(), mode.into()]),
        (Some(mode), Some(_)) => args.extend(["-c".into(), format!("sandbox_mode=\"{mode}\"")]),
    }
    if let Some(model) = non_empty(&spec.model) {
        args.extend(["-m".into(), model.to_string()]);
    }
    if let Some(effort) = effort(spec) {
        args.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
    }
    if let Some(o) = &turn.orchestration {
        args.extend([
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
        ]);
    }
    // `--image` aceita vários valores: com `=` e vírgula ele não engole os argumentos seguintes.
    let images: Vec<&str> = turn.attachments.iter().filter(|a| a.is_image()).map(|a| a.path.as_str()).collect();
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
    let stdin = match (persona(spec), &turn.resume) {
        (Some(persona), None) => format!("{persona}\n\n{prompt}"),
        _ => prompt,
    };
    Invocation {
        program,
        args,
        stdin,
        env: token_env(turn),
    }
}

/// `None` quando a linha não é de um tipo que o parser lê.
fn parse_codex(v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let mut out = Vec::new();
    let item = &v["item"];
    match v["type"].as_str() {
        Some("thread.started") => {
            if let Some(id) = v["thread_id"].as_str() {
                out.push(EventKind::SessionStarted {
                    session_id: id.to_string(),
                    model: None,
                });
            }
        }
        Some("item.started") => match item["type"].as_str() {
            Some("command_execution") => out.push(EventKind::ToolCall {
                id: str_field(&item["id"]),
                name: "shell".into(),
                input: json!({ "command": item["command"] }),
            }),
            Some("mcp_tool_call") => out.push(EventKind::ToolCall {
                id: str_field(&item["id"]),
                name: format!(
                    "{}.{}",
                    item["server"].as_str().unwrap_or("mcp"),
                    item["tool"].as_str().unwrap_or("tool")
                ),
                input: item["arguments"].clone(),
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
            Some("command_execution") => out.push(EventKind::ToolResult {
                id: str_field(&item["id"]),
                output: truncate(item["aggregated_output"].as_str().unwrap_or_default()),
                is_error: item["exit_code"].as_i64().is_some_and(|c| c != 0)
                    || item["status"] == "failed",
            }),
            Some("mcp_tool_call") => {
                let failed = item["status"] == "failed" || !item["error"].is_null();
                let payload = if failed { &item["error"] } else { &item["result"] };
                out.push(EventKind::ToolResult {
                    id: str_field(&item["id"]),
                    output: truncate(&content_to_string(payload)),
                    is_error: failed,
                });
            }
            Some("file_change") => out.push(EventKind::ToolCall {
                id: None,
                name: "file_change".into(),
                input: item["changes"].clone(),
            }),
            Some("web_search") => out.push(EventKind::ToolCall {
                id: None,
                name: "web_search".into(),
                input: json!({ "query": item["query"] }),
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
        }),
        Some("turn.failed") => out.push(EventKind::Result {
            text: v["error"]["message"].as_str().map(String::from),
            is_error: true,
            cost_usd: None,
            duration_ms: None,
            tokens: None,
            model: None,
        }),
        Some("error") => out.push(EventKind::Error {
            message: v["message"].as_str().unwrap_or("erro").to_string(),
        }),
        _ => return None,
    }
    Some(out)
}

fn omp_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    let mut args: Vec<String> = ["--print", "--mode", "json", "--allow-home", "--no-title"]
        .map(String::from)
        .to_vec();
    if let Some(id) = &turn.resume {
        args.push(format!("--resume={id}"));
    }
    if let Some(model) = non_empty(&spec.model) {
        args.push(format!("--model={model}"));
    }
    if let Some(effort) = effort(spec) {
        args.push(format!("--thinking={effort}"));
    }
    if let Some(persona) = persona(spec) {
        args.push(format!("--append-system-prompt={persona}"));
    }
    if let Some(budget) = turn.budget_usd {
        args.push(format!("--max-cost={budget:.4}"));
    }
    let approval = match spec.autonomy {
        Autonomy::ReadOnly => {
            args.push("--no-extensions".into());
            args.push(if turn.orchestration.as_ref().is_some_and(|o| o.omp_extension.is_some()) {
                "--tools=read,grep,glob,av_tools,av_call"
            } else {
                "--tools=read,grep,glob"
            }.into());
            "always-ask"
        }
        Autonomy::Edit => "write",
        Autonomy::Full => "yolo",
    };
    args.push(format!("--approval-mode={approval}"));
    let mut env = Vec::new();
    if let Some(o) = &turn.orchestration
        && let Some(extension) = &o.omp_extension
    {
        args.push(format!("--extension={}", extension.display()));
        env.push((crate::orchestration::OMP_URL_ENV.to_owned(), o.url.clone()));
        if o.delegate {
            env.push((crate::orchestration::OMP_DELEGATE_ENV.to_owned(), "1".to_owned()));
        }
        env.extend(token_env(turn));
    }
    // O modo print também despacha slash commands locais; a mensagem é para o modelo.
    let prompt = turn.prompt_with_paths(false);
    let stdin = if prompt.trim_start().starts_with('/') {
        format!("Instrução:\n{prompt}")
    } else {
        prompt
    };
    Invocation { program, args, stdin, env }
}

/// `None` quando a linha não é de um tipo que o parser lê.
fn parse_omp(v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let mut out = Vec::new();
    match v["type"].as_str() {
        Some("session") => {
            if let Some(id) = str_field(&v["id"]) {
                out.push(EventKind::SessionStarted { session_id: id, model: None });
            }
        }
        // Pedaços da resposta do assistente enquanto ela é gerada.
        Some("message_update") => {
            let event = &v["assistantMessageEvent"];
            match event["type"].as_str() {
                Some("text_start") | Some("thinking_start") => state.partial = None,
                Some("text_delta") => out.extend(state.push_partial(false, event["delta"].as_str())),
                Some("thinking_delta") => out.extend(state.push_partial(true, event["delta"].as_str())),
                _ => {}
            }
        }
        // Fim de mensagem do usuário ou de ferramenta: só a do assistente traz texto e uso.
        Some("message_end") if v["message"]["role"] != "assistant" => {}
        Some("message_end") => {
            let message = &v["message"];
            if let Some(model) = message["model"].as_str().filter(|m| !m.trim().is_empty()) {
                state.omp_model = Some(model.to_owned());
            }
            if let Some(cost) = message["usage"]["cost"]["total"].as_f64() {
                *state.omp_cost.get_or_insert(0.0) += cost;
            }
            if let Some(turn) = omp_tokens(&message["usage"]) {
                let sum = state.omp_tokens.get_or_insert_with(Default::default);
                *sum = *sum + turn;
            }
            if let Some(parts) = message["content"].as_array() {
                let mut summary = String::new();
                for part in parts {
                    match part["type"].as_str() {
                        Some("text") => {
                            if let Some(text) = part["text"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                                if !summary.is_empty() {
                                    summary.push('\n');
                                }
                                summary.push_str(text);
                                out.push(EventKind::Message { text: text.to_owned() });
                            }
                        }
                        Some("thinking") => push_text(&mut out, part["thinking"].as_str(), true),
                        _ => {}
                    }
                }
                if !summary.is_empty() {
                    state.last_message = Some(summary);
                }
            }
        }
        Some("tool_execution_start") => {
            if let Some(name) = str_field(&v["toolName"]) {
                out.push(EventKind::ToolCall {
                    id: str_field(&v["toolCallId"]),
                    name,
                    input: v["args"].clone(),
                });
            }
        }
        Some("tool_execution_end") => out.push(EventKind::ToolResult {
            id: str_field(&v["toolCallId"]),
            output: truncate(&content_to_string(&v["result"])),
            is_error: v["isError"] == true,
        }),
        // Fim de um laço intermediário (o agent continua): o resultado vem no último.
        Some("agent_end") if v["isTerminal"] == false => {}
        Some("agent_end") => {
            let message = v["messages"].as_array().and_then(|messages| {
                messages.iter().rev().find(|message| message["role"] == "assistant")
            });
            let is_error = message.is_some_and(|m| {
                matches!(m["stopReason"].as_str(), Some("error" | "aborted"))
            });
            let error = message.filter(|_| is_error).and_then(|m| str_field(&m["errorMessage"]));
            out.push(EventKind::Result {
                text: error.or_else(|| state.last_message.take()),
                is_error,
                cost_usd: state.omp_cost.take(),
                duration_ms: None,
                tokens: state.omp_tokens.take(),
                model: state.omp_model.clone(),
            });
        }
        _ => return None,
    }
    Some(out)
}

// -------------------------------------------------------------------- helpers

fn str_field(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

/// Texto de sistema da tarefa: a função e, quando ela vem de um preset, as instruções dele.
fn persona(spec: &TaskSpec) -> Option<String> {
    let role = non_empty(&spec.role).map(|role| {
        format!(
            "Você foi delegado pelo orquestrador agent-vision para atuar com a função: {role}. \
             Concentre-se nessa função."
        )
    });
    let parts: Vec<&str> = role.as_deref().into_iter().chain(non_empty(&spec.instructions)).collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// `usage` do Claude Code: a entrada soma o que foi lido e gravado no cache.
fn claude_tokens(usage: &serde_json::Value) -> Option<crate::model::TokenUsage> {
    let input = usage["input_tokens"].as_u64()?;
    Some(crate::model::TokenUsage {
        input: input
            + usage["cache_creation_input_tokens"].as_u64().unwrap_or(0)
            + usage["cache_read_input_tokens"].as_u64().unwrap_or(0),
        output: usage["output_tokens"].as_u64().unwrap_or(0),
        cached: usage["cache_read_input_tokens"].as_u64().unwrap_or(0),
        cache_write: usage["cache_creation_input_tokens"].as_u64().unwrap_or(0),
    })
}

/// `rate_limit_info` do Claude: as janelas de `unifiedWindows` ou, sem elas, só a janela principal.
pub(crate) fn claude_limits(info: &Value) -> Vec<UsageLimit> {
    let limit = |window: &str, v: &Value| UsageLimit {
        window: limit_window(window),
        used_percent: v["utilization"].as_f64().map(|u| (u * 100.0).clamp(0.0, 100.0)),
        resets_at: v["resetsAt"].as_i64().and_then(|s| chrono::DateTime::from_timestamp(s, 0)),
        status: match v["status"].as_str() {
            Some("rejected") => LimitStatus::Rejected,
            Some(s) if s.contains("warning") => LimitStatus::Warning,
            _ => LimitStatus::Allowed,
        },
    };
    match info["unifiedWindows"].as_object() {
        Some(windows) if !windows.is_empty() => windows.iter().map(|(name, v)| limit(name, v)).collect(),
        _ => match info["rateLimitType"].as_str() {
            Some(name) => vec![limit(name, info)],
            None => Vec::new(),
        },
    }
}

/// Nome comum para as janelas que as CLIs chamam de jeitos diferentes.
pub(crate) fn limit_window(name: &str) -> String {
    match name {
        "five_hour" | "5h" => "five_hour".into(),
        "seven_day" | "weekly" => "weekly".into(),
        other => other.to_owned(),
    }
}

/// `usage` do `turn.completed` do Codex (`cached_input_tokens` já está dentro de `input_tokens`).
fn codex_tokens(usage: &serde_json::Value) -> Option<crate::model::TokenUsage> {
    Some(crate::model::TokenUsage {
        input: usage["input_tokens"].as_u64()?,
        output: usage["output_tokens"].as_u64().unwrap_or(0),
        cached: usage["cached_input_tokens"].as_u64().unwrap_or(0),
        cache_write: usage["cache_write_input_tokens"].as_u64().unwrap_or(0),
    })
}

/// `usage` de uma mensagem do Oh My Pi. Como no Claude, a entrada inclui a lida e a gravada no cache.
fn omp_tokens(usage: &serde_json::Value) -> Option<crate::model::TokenUsage> {
    let input = usage["input"].as_u64()?;
    Some(crate::model::TokenUsage {
        input: input + usage["cacheRead"].as_u64().unwrap_or(0) + usage["cacheWrite"].as_u64().unwrap_or(0),
        output: usage["output"].as_u64().unwrap_or(0),
        cached: usage["cacheRead"].as_u64().unwrap_or(0),
        cache_write: usage["cacheWrite"].as_u64().unwrap_or(0),
    })
}

/// O esforço vai para a config TOML do Codex (`-c`), então só passa se for uma palavra simples.
/// O `Manager` já recusa valores inválidos; aqui é a última barreira.
fn effort(spec: &TaskSpec) -> Option<&str> {
    non_empty(&spec.effort).filter(|e| crate::model::valid_effort(e))
}

fn non_empty(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn push_text(out: &mut Vec<EventKind>, text: Option<&str>, thinking: bool) {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return;
    };
    let text = text.to_string();
    out.push(if thinking {
        EventKind::Thinking { text }
    } else {
        EventKind::Message { text }
    });
}

/// Conteúdo de ferramenta pode vir como string, lista de blocos `{type:text}` ou JSON qualquer.
fn content_to_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|i| match i["text"].as_str() {
                Some(t) => t.to_string(),
                None => i.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(_) => match v["content"] {
            Value::Null => v.to_string(),
            ref inner => content_to_string(inner),
        },
        other => other.to_string(),
    }
}

pub(crate) fn truncate(s: &str) -> String {
    if s.chars().count() <= MAX_TOOL_OUTPUT {
        return s.to_string();
    }
    let cut: String = s.chars().take(MAX_TOOL_OUTPUT).collect();
    format!("{cut}\n… [saída truncada]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_recebe_o_mcp_da_tarefa_com_o_token_so_no_ambiente() {
        let o = Orchestration { url: "http://127.0.0.1:7317/mcp/abc".into(), omp_extension: Some("/x/ext.ts".into()),
            token: "segredo".into(), delegate: true };
        for agent in [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::Omp] {
            let (args, env) = interactive_tools(agent, &o);
            assert!(!args.is_empty(), "{agent:?}");
            assert!(args.iter().all(|a| !a.contains("segredo")), "token no argv de {agent:?}");
            assert!(env.contains(&(MCP_TOKEN_ENV.to_owned(), "segredo".to_owned())), "{agent:?}");
        }
        let (claude, _) = interactive_tools(AgentKind::ClaudeCode, &o);
        assert!(claude.iter().any(|a| a.contains("/mcp/abc")));
        assert!(!claude.iter().any(|a| a == "--strict-mcp-config" || a == "-p"), "o terminal mantém os MCP do usuário");
    }

    pub(super) fn spec(agent: AgentKind) -> TaskSpec {
        TaskSpec {
            agent,
            prompt: "--faça algo".into(),
            cwd: "/tmp".into(),
            role: Some("revisor".into()),
            model: None,
            effort: None,
            autonomy: Autonomy::Edit,
            isolated: false,
            source: None,
            related: Vec::new(),
            preset_id: None,
            instructions: None,
            delegates_to: None,
            max_cost_usd: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            review_of: None,
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            code_index: false,
            ai_memory: false,
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: None,
            skills: None,
            account: None,
        }
    }

    #[test]
    fn effort_vai_para_a_flag_de_cada_cli() {
        let turn = |s: &TaskSpec| Turn::first(s);
        let mut s = spec(AgentKind::ClaudeCode);
        s.effort = Some("high".into());
        let args = build_invocation(&s, "claude".into(), &turn(&s)).args;
        assert!(args.windows(2).any(|w| w == ["--effort", "high"]));

        s.agent = AgentKind::Codex;
        let args = build_invocation(&s, "codex".into(), &turn(&s)).args;
        assert!(args.windows(2).any(|w| w == ["-c", "model_reasoning_effort=\"high\""]));

        s.agent = AgentKind::Omp;
        let args = build_invocation(&s, "omp".into(), &turn(&s)).args;
        assert!(args.contains(&"--thinking=high".to_string()));
    }

    #[test]
    fn orquestracao_chega_a_cada_cli_do_jeito_dela() {
        let orchestration = Orchestration {
            url: "http://127.0.0.1:7317/mcp/abc".into(),
            omp_extension: Some("/tmp/av.ts".into()),
            token: "token-da-tarefa".into(),
            delegate: true,
        };
        let token_env = [(MCP_TOKEN_ENV.to_string(), "token-da-tarefa".to_string())];
        let no_token_in_argv = |args: &[String]| !args.iter().any(|a| a.contains("token-da-tarefa"));
        let turn = |s: &TaskSpec| Turn { orchestration: Some(orchestration.clone()), ..Turn::first(s) };

        let s = spec(AgentKind::ClaudeCode);
        let inv = build_invocation(&s, "claude".into(), &turn(&s));
        assert_eq!(inv.env, token_env);
        assert!(no_token_in_argv(&inv.args), "{:?}", inv.args);
        let args = inv.args;
        let config = &args[args.iter().position(|a| a == "--mcp-config").unwrap() + 1];
        let config: Value = serde_json::from_str(config).unwrap();
        assert_eq!(config["mcpServers"]["agent_vision"]["url"], orchestration.url);
        assert_eq!(config["mcpServers"]["agent_vision"]["headers"]["Authorization"], "Bearer ${AV_MCP_TOKEN}");
        assert!(args.windows(2).any(|w| w == ["--allowedTools", "mcp__agent_vision"]));

        // Só leitura com MCP (code-index): `plan` bloquearia o MCP; vai `dontAsk` só com leitura.
        let read_only = TaskSpec { autonomy: Autonomy::ReadOnly, ..spec(AgentKind::ClaudeCode) };
        let args = build_invocation(&read_only, "claude".into(), &turn(&read_only)).args;
        assert!(args.windows(2).any(|w| w == ["--permission-mode", "dontAsk"]), "{args:?}");
        assert!(args.windows(2).any(|w| w == ["--tools", "Read,Grep,Glob"]));
        assert!(args.windows(2).any(|w| w == ["--allowedTools", "mcp__agent_vision,Read,Grep,Glob"]));
        assert!(!args.contains(&"plan".to_string()));
        assert!(args.contains(&"--strict-mcp-config".to_string()));
        let without_mcp = build_invocation(&read_only, "claude".into(), &Turn::first(&read_only)).args;
        assert!(without_mcp.windows(2).any(|w| w == ["--permission-mode", "plan"]));

        let s = spec(AgentKind::Codex);
        let inv = build_invocation(&s, "codex".into(), &turn(&s));
        assert_eq!(inv.env, token_env);
        assert!(no_token_in_argv(&inv.args), "{:?}", inv.args);
        let args = inv.args;
        assert!(args.contains(&"mcp_servers.agent_vision.url=\"http://127.0.0.1:7317/mcp/abc\"".to_string()));
        assert!(args.contains(&"mcp_servers.agent_vision.bearer_token_env_var=\"AV_MCP_TOKEN\"".to_string()));
        assert_eq!(args.last().map(String::as_str), Some("-"));

        let s = spec(AgentKind::Omp);
        let inv = build_invocation(&s, "omp".into(), &turn(&s));
        assert!(inv.args.contains(&"--extension=/tmp/av.ts".to_string()));
        assert_eq!(
            inv.env,
            [
                ("AV_MCP_URL".to_string(), orchestration.url.clone()),
                ("AV_MCP_DELEGATE".to_string(), "1".to_string()),
                token_env[0].clone()
            ]
        );
        assert!(no_token_in_argv(&inv.args), "{:?}", inv.args);

        // Sem orquestração nada disso aparece.
        let inv = build_invocation(&s, "omp".into(), &Turn::first(&s));
        assert!(inv.env.is_empty() && !inv.args.iter().any(|a| a.contains("extension=")));
    }

    #[test]
    fn effort_invalido_e_ignorado() {
        let mut s = spec(AgentKind::Codex);
        s.effort = Some("high\"\nsandbox_mode=\"danger".into());
        let args = build_invocation(&s, "codex".into(), &Turn::first(&s)).args;
        assert!(!args.iter().any(|a| a.contains("reasoning")));
    }

    #[test]
    fn claude_invocation_uses_stdin_and_stream_json() {
        let s = spec(AgentKind::ClaudeCode);
        let inv = build_invocation(&s, "claude".into(), &Turn::first(&s));
        assert_eq!(inv.stdin, "--faça algo");
        assert!(inv.args.windows(2).any(|w| w == ["--output-format", "stream-json"]));
        assert!(inv.args.windows(2).any(|w| w == ["--permission-mode", "acceptEdits"]));
        assert!(inv.args.contains(&"--append-system-prompt".to_string()));
    }

    #[test]
    fn code_mode_do_claude_segue_a_sessao_e_mantem_o_so_leitura() {
        let s = spec(AgentKind::ClaudeCode);
        let settings = |turn: &Turn| build_invocation(&s, "claude".into(), turn).args.windows(2)
            .find(|w| w[0] == "--settings").map(|w| w[1].clone());
        let off = Turn::first(&s);
        assert_eq!(settings(&off).as_deref(), Some(r#"{"env":{"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"0"}}"#));
        let on = Turn { code_mode: true, resume: Some("s1".into()), ..Turn::first(&s) };
        assert_eq!(settings(&on).as_deref(), Some(r#"{"env":{"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"1"}}"#));

        let read_only = TaskSpec { autonomy: Autonomy::ReadOnly, ..s.clone() };
        let args = build_invocation(&read_only, "claude".into(), &on).args;
        assert!(args.windows(2).any(|w| w == ["--tools", "Read,Grep,Glob"]), "{args:?}");
        assert!(args.windows(2).any(|w| w == ["--permission-mode", "dontAsk"]));
    }

    #[test]
    fn codex_invocation_reads_prompt_from_stdin() {
        let s = spec(AgentKind::Codex);
        let inv = build_invocation(&s, "codex".into(), &Turn::first(&s));
        assert_eq!(inv.args.last().unwrap(), "-");
        assert!(inv.args.windows(2).any(|w| w == ["-s", "workspace-write"]));
        assert!(inv.stdin.contains("revisor") && inv.stdin.ends_with("--faça algo"));
    }

    #[test]
    fn resume_continues_the_session() {
        let turn = Turn {
            prompt: "e agora?".into(),
            resume: Some("sess-9".into()),
            orchestration: None,
            budget_usd: None,
            attachments: vec![],
            deliveries: Vec::new(),
            code_mode: false,
        };
        let claude = build_invocation(&spec(AgentKind::ClaudeCode), "claude".into(), &turn);
        assert!(claude.args.windows(2).any(|w| w == ["--resume", "sess-9"]));
        assert_eq!(claude.stdin, "e agora?");

        let codex = build_invocation(&spec(AgentKind::Codex), "codex".into(), &turn);
        assert_eq!(&codex.args[..2], ["exec", "resume"]);
        assert!(!codex.args.contains(&"-C".to_string()));
        assert!(codex.args.contains(&r#"sandbox_mode="workspace-write""#.to_string()));
        assert_eq!(&codex.args[codex.args.len() - 2..], ["sess-9", "-"]);
        // O papel só é anunciado no primeiro turno.
        assert_eq!(codex.stdin, "e agora?");

        let omp = build_invocation(&spec(AgentKind::Omp), "omp".into(), &turn);
        assert!(omp.args.iter().any(|arg| arg == "--resume=sess-9"));
        assert!(omp.args.iter().any(|arg| arg == "--approval-mode=write"));
        assert_eq!(omp.stdin, "e agora?");
    }

    #[test]
    fn omp_read_only_does_not_dispatch_slash_commands_or_enable_writes() {
        let mut s = spec(AgentKind::Omp);
        s.autonomy = Autonomy::ReadOnly;
        s.prompt = "/move /tmp\ncontinue".into();
        let inv = build_invocation(&s, "omp".into(), &Turn::first(&s));
        assert!(inv.args.iter().any(|arg| arg == "--approval-mode=always-ask"));
        assert!(inv.args.iter().any(|arg| arg == "--tools=read,grep,glob"));
        assert!(inv.args.iter().any(|arg| arg == "--no-extensions"));
        assert!(!inv.stdin.trim_start().starts_with('/'));
        assert!(inv.stdin.ends_with(&s.prompt));
    }

    #[test]
    fn omp_reports_tool_activity_and_cost_once_even_if_loop_pauses() {
        let mut state = ParseState::default();
        let lines = [
            r#"{"type":"session","id":"omp-1"}"#,
            r#"{"type":"message_end","message":{"role":"assistant","content":[{"type":"thinking","thinking":"Análise"},{"type":"toolCall","id":"call-1","name":"read","arguments":{"path":"README.md"}}],"usage":{"input":100,"output":20,"cacheRead":50,"cacheWrite":10,"totalTokens":180,"cost":{"total":0.125}}}}"#,
            r#"{"type":"tool_execution_start","toolCallId":"call-1","toolName":"read","args":{"path":"README.md"}}"#,
            r#"{"type":"tool_execution_end","toolCallId":"call-1","toolName":"read","result":{"content":[{"type":"text","text":"olá"}]},"isError":false}"#,
            r#"{"type":"agent_end","isTerminal":false,"messages":[]}"#,
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"Feito"}}"#,
            r#"{"type":"message_end","message":{"role":"assistant","model":"gpt-6.2-sol","content":[{"type":"text","text":"Feito"}],"usage":{"input":30,"output":5,"cacheRead":0,"cacheWrite":0,"totalTokens":35,"cost":{"total":0.25}}}}"#,
            r#"{"type":"agent_end","isTerminal":true,"messages":[{"role":"assistant","stopReason":"stop"}]}"#,
        ];
        let events: Vec<_> = lines.into_iter().flat_map(|line| parse_line(AgentKind::Omp, line, &mut state)).collect();
        assert_eq!(events, vec![
            EventKind::SessionStarted { session_id: "omp-1".into(), model: None },
            EventKind::Thinking { text: "Análise".into() },
            EventKind::ToolCall { id: Some("call-1".into()), name: "read".into(), input: json!({"path":"README.md"}) },
            EventKind::ToolResult { id: Some("call-1".into()), output: "olá".into(), is_error: false },
            EventKind::Partial { thinking: false, text: "Feito".into() },
            EventKind::Message { text: "Feito".into() },
            EventKind::Result { text: Some("Feito".into()), is_error: false, cost_usd: Some(0.375), duration_ms: None, tokens: Some(crate::model::TokenUsage { input: 190, output: 25, cached: 50, cache_write: 10 }), model: Some("gpt-6.2-sol".into()) },
        ]);
        let error = parse_line(
            AgentKind::Omp,
            r#"{"type":"agent_end","messages":[{"role":"assistant","stopReason":"error","errorMessage":"falha do provedor"}]}"#,
            &mut ParseState::default(),
        );
        assert!(matches!(&error[..], [EventKind::Result { is_error: true, text: Some(text), .. }] if text == "falha do provedor"));
    }

    #[test]
    fn parses_claude_stream() {
        let mut st = ParseState::default();
        let lines = [
            r#"{"type":"system","subtype":"init","session_id":"s1","model":"opus"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Olá"},{"type":"tool_use","id":"tu1","name":"Bash","input":{"command":"ls"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tu1","content":[{"type":"text","text":"a.txt"}],"is_error":false}]}}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Pronto","total_cost_usd":0.01,"duration_ms":1200}"#,
        ];
        let events: Vec<_> = lines
            .iter()
            .flat_map(|l| parse_line(AgentKind::ClaudeCode, l, &mut st))
            .collect();
        assert_eq!(
            events,
            vec![
                EventKind::SessionStarted { session_id: "s1".into(), model: Some("opus".into()) },
                EventKind::Message { text: "Olá".into() },
                EventKind::ToolCall {
                    id: Some("tu1".into()),
                    name: "Bash".into(),
                    input: json!({"command":"ls"})
                },
                EventKind::ToolResult {
                    id: Some("tu1".into()),
                    output: "a.txt".into(),
                    is_error: false
                },
                EventKind::Result {
                    text: Some("Pronto".into()),
                    is_error: false,
                    cost_usd: Some(0.01),
                    duration_ms: Some(1200),
                    tokens: None,
                    model: None
                },
            ]
        );
    }

    #[test]
    fn claude_informa_limites_do_plano() {
        let line = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1795584600,"rateLimitType":"five_hour","overageStatus":"rejected","overageDisabledReason":"org_level_disabled","isUsingOverage":false,"unifiedWindows":{"five_hour":{"utilization":0.01,"resetsAt":1795584600,"status":"allowed"},"seven_day":{"utilization":0.92,"resetsAt":1796112000,"status":"allowed_warning"}}},"uuid":"u","session_id":"s"}"#;
        let events = parse_line(AgentKind::ClaudeCode, line, &mut ParseState::default());
        let [EventKind::RateLimit { limits }] = &events[..] else { panic!("{events:?}") };
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0].window, "five_hour");
        assert_eq!(limits[0].used_percent, Some(1.0));
        assert_eq!(limits[0].resets_at.unwrap().timestamp(), 1795584600);
        assert_eq!(limits[1].window, "weekly");
        assert_eq!(limits[1].status, LimitStatus::Warning);

        // Versões sem `unifiedWindows`: só a janela que bloqueou.
        let line = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1795511400,"rateLimitType":"five_hour"}}"#;
        let events = parse_line(AgentKind::ClaudeCode, line, &mut ParseState::default());
        let [EventKind::RateLimit { limits }] = &events[..] else { panic!("{events:?}") };
        assert_eq!(limits[0].status, LimitStatus::Rejected);
        assert_eq!(limits[0].used_percent, None);
    }

    #[test]
    fn parses_codex_stream() {
        let mut st = ParseState::default();
        let lines = [
            r#"{"type":"thread.started","thread_id":"t1"}"#,
            r#"{"type":"item.started","item":{"id":"1","type":"command_execution","command":"ls","status":"in_progress"}}"#,
            r#"{"type":"item.completed","item":{"id":"1","type":"command_execution","command":"ls","aggregated_output":"a.txt\n","exit_code":0,"status":"completed"}}"#,
            r#"{"type":"item.completed","item":{"id":"2","type":"agent_message","text":"Feito"}}"#,
            r#"{"type":"turn.completed","usage":{"input_tokens":10}}"#,
            "texto solto",
        ];
        let events: Vec<_> = lines
            .iter()
            .flat_map(|l| parse_line(AgentKind::Codex, l, &mut st))
            .collect();
        assert_eq!(events.len(), 6);
        assert!(
            matches!(&events[1], EventKind::ToolCall { id: Some(i), name, .. } if name == "shell" && i == "1")
        );
        assert!(
            matches!(&events[2], EventKind::ToolResult { id: Some(i), is_error: false, .. } if i == "1")
        );
        assert!(
            matches!(&events[4], EventKind::Result { text: Some(t), is_error: false, .. } if t == "Feito")
        );
        assert!(matches!(&events[5], EventKind::Raw { .. }));
    }
}

#[cfg(test)]
mod token_tests {
    use super::*;
    use super::tests::spec;

    #[test]
    fn tokens_vem_do_usage_do_claude_e_do_codex() {
        let claude = serde_json::json!({"input_tokens": 10, "cache_read_input_tokens": 90, "cache_creation_input_tokens": 5, "output_tokens": 7});
        assert_eq!(claude_tokens(&claude), Some(crate::model::TokenUsage { input: 105, output: 7, cached: 90, cache_write: 5 }));
        assert_eq!(claude_tokens(&serde_json::Value::Null), None);
        let codex = serde_json::json!({"input_tokens": 200, "cached_input_tokens": 150, "output_tokens": 30});
        assert_eq!(codex_tokens(&codex), Some(crate::model::TokenUsage { input: 200, output: 30, cached: 150, cache_write: 0 }));
    }

    fn unknown_after(agent: AgentKind, lines: &[&str]) -> (u64, Vec<(String, u64)>) {
        let mut state = ParseState::default();
        for line in lines {
            parse_line(agent, line, &mut state);
        }
        let mut list: Vec<_> = state.tally.unknown.into_iter().collect();
        list.sort();
        (state.tally.lines, list)
    }

    #[test]
    fn stream_do_claude_conta_tipos_desconhecidos_e_ignora_o_ruido() {
        let (lines, unknown) = unknown_after(
            AgentKind::ClaudeCode,
            &[
                r#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-opus-5-5","tools":[]}"#,
                r#"{"type":"system","subtype":"hook_response","hook_name":"SessionStart:startup","exit_code":0,"session_id":"s1"}"#,
                r#"{"type":"system","subtype":"compact_boundary","session_id":"s1"}"#,
                r#"{"type":"stream_event","event":{"type":"content_block_delta"},"session_id":"s1"}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"oi"}]},"session_id":"s1"}"#,
                r#"{"type":"tool_progress","tool_use_id":"tu1","session_id":"s1"}"#,
                r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.1,"session_id":"s1"}"#,
                "texto solto",
            ],
        );
        assert_eq!(lines, 7);
        assert_eq!(unknown, [("tool_progress".to_owned(), 1)]);
    }

    #[test]
    fn stream_do_codex_nomeia_itens_desconhecidos_pelo_tipo_do_item() {
        let (lines, unknown) = unknown_after(
            AgentKind::Codex,
            &[
                r#"{"type":"thread.started","thread_id":"0199a213-81c0-7800-8aa1-bbab2a035a53"}"#,
                r#"{"type":"turn.started"}"#,
                r#"{"type":"item.started","item":{"id":"item_0","type":"agent_message","text":""}}"#,
                r#"{"type":"item.updated","item":{"id":"item_1","type":"todo_list","items":[{"text":"ler","completed":true}]}}"#,
                r#"{"type":"item.completed","item":{"id":"item_1","type":"todo_list","items":[]}}"#,
                r#"{"type":"item.completed","item":{"id":"item_2","type":"image_view","path":"a.png"}}"#,
                r#"{"type":"turn.completed","usage":{"input_tokens":24763,"cached_input_tokens":24448,"output_tokens":122}}"#,
                r#"{"type":"turn.rate_limits","primary":{"used_percent":12.0}}"#,
            ],
        );
        assert_eq!(lines, 8);
        assert_eq!(unknown, [("item.completed/image_view".to_owned(), 1), ("turn.rate_limits".to_owned(), 1)]);
    }

    #[test]
    fn stream_do_omp_trata_fim_de_mensagem_do_usuario_e_laco_intermediario_como_conhecidos() {
        let (lines, unknown) = unknown_after(
            AgentKind::Omp,
            &[
                r#"{"type":"session","version":3,"id":"omp-1","timestamp":"2026-11-24T10:00:00Z","cwd":"/tmp"}"#,
                r#"{"type":"agent_start"}"#,
                r#"{"type":"turn_start"}"#,
                r#"{"type":"message_start","message":{"role":"user","content":[]}}"#,
                r#"{"type":"message_end","message":{"role":"user","content":[]}}"#,
                r#"{"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_delta","delta":"Fe"}}"#,
                r#"{"type":"agent_end","isTerminal":false,"messages":[]}"#,
                r#"{"type":"queue_update","steering":[],"followUp":[]}"#,
            ],
        );
        assert_eq!(lines, 8);
        assert_eq!(unknown, [("queue_update".to_owned(), 1)]);
    }

    #[test]
    fn anexos_vao_para_cada_cli_do_jeito_dela() {
        let turn = Turn {
            prompt: "o que tem na tela?".into(),
            resume: Some("sess-9".into()),
            orchestration: None,
            budget_usd: None,
            attachments: vec![
                Attachment { name: "a.png".into(), path: "/dados/attachments/t/a.png".into(), mime: "image/png".into() },
                Attachment { name: "b.jpg".into(), path: "/dados/attachments/t/b.jpg".into(), mime: "image/jpeg".into() },
            ],
            deliveries: Vec::new(),
            code_mode: false,
        };
        // Claude Code: a pasta liberada uma vez só e os caminhos no fim do prompt.
        let claude = build_invocation(&spec(AgentKind::ClaudeCode), "claude".into(), &turn);
        assert_eq!(claude.args.iter().filter(|a| *a == "--add-dir").count(), 1);
        assert!(claude.args.windows(2).any(|w| w == ["--add-dir", "/dados/attachments/t"]));
        assert!(claude.stdin.starts_with("o que tem na tela?") && claude.stdin.contains("- /dados/attachments/t/b.jpg"));
        // Codex: `--image=` num argumento só, antes da sessão e do `-`.
        let codex = build_invocation(&spec(AgentKind::Codex), "codex".into(), &turn);
        assert!(codex.args.contains(&"--image=/dados/attachments/t/a.png,/dados/attachments/t/b.jpg".to_string()));
        assert_eq!(&codex.args[codex.args.len() - 2..], ["sess-9", "-"]);
        assert_eq!(codex.stdin, "o que tem na tela?");
        // Texto junto com imagem: no Codex o texto vai pelo caminho no prompt, a imagem por `--image`.
        let mut mixed = turn.clone();
        mixed.attachments.push(Attachment { name: "c.log".into(), path: "/dados/attachments/t/c.log".into(), mime: "text/plain; charset=utf-8".into() });
        let codex_mixed = build_invocation(&spec(AgentKind::Codex), "codex".into(), &mixed);
        assert!(!codex_mixed.args.iter().any(|a| a.contains("c.log")));
        assert!(codex_mixed.stdin.contains("- /dados/attachments/t/c.log") && !codex_mixed.stdin.contains("a.png"));
        // Oh My Pi: os caminhos no prompt, lidos pela ferramenta `read`.
        let omp = build_invocation(&spec(AgentKind::Omp), "omp".into(), &turn);
        assert!(omp.stdin.contains("- /dados/attachments/t/a.png"));
    }

    #[test]
    fn claude_pede_e_le_os_pedacos_da_resposta() {
        let inv = build_invocation(&spec(AgentKind::ClaudeCode), "claude".into(), &Turn::first(&spec(AgentKind::ClaudeCode)));
        assert!(inv.args.contains(&"--include-partial-messages".to_string()));
        let mut state = ParseState::default();
        let mut parse = |line: &str| parse_line(AgentKind::ClaudeCode, line, &mut state);
        parse(r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"parent_tool_use_id":null}"#);
        assert_eq!(
            parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Olá"}},"parent_tool_use_id":null}"#),
            [EventKind::Partial { thinking: false, text: "Olá".into() }]
        );
        // O texto sai acumulado: quem perdeu um pedaço não fica com a resposta furada.
        assert_eq!(
            parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":", mundo"}},"parent_tool_use_id":null}"#),
            [EventKind::Partial { thinking: false, text: "Olá, mundo".into() }]
        );
        // Bloco novo recomeça; pedaço de subagente e de argumento de ferramenta não entram.
        parse(r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"thinking"}},"parent_tool_use_id":null}"#);
        assert_eq!(
            parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"thinking_delta","thinking":"Hmm"}},"parent_tool_use_id":null}"#),
            [EventKind::Partial { thinking: true, text: "Hmm".into() }]
        );
        assert!(parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}},"parent_tool_use_id":"toolu_1"}"#).is_empty());
        assert!(parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":"{"}},"parent_tool_use_id":null}"#).is_empty());
        assert!(state.tally.unknown.is_empty());
    }

    #[test]
    fn omp_le_os_pedacos_da_resposta() {
        let mut state = ParseState::default();
        let mut parse = |line: &str| parse_line(AgentKind::Omp, line, &mut state);
        parse(r#"{"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_start"}}"#);
        parse(r#"{"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_delta","delta":"Fe"}}"#);
        assert_eq!(
            parse(r#"{"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_delta","delta":"ito"}}"#),
            [EventKind::Partial { thinking: false, text: "Feito".into() }]
        );
        assert!(state.tally.unknown.is_empty());
    }
}
