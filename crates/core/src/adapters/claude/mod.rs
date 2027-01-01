//! Claude Code: a invocação por turno, o parser do `stream-json` e, em [`session`], o protocolo da sessão viva
//! (ADR 0028), que usa o mesmo parser.

pub mod session;

use super::*;
use crate::model::{Autonomy, CompactTrigger, LimitStatus, ModelTurn, StopReason, Cumulative, ToolPatch};

pub(super) struct ClaudeCode;

impl Adapter for ClaudeCode {
    fn missing_session(&self, line: &str, id: &str) -> bool {
        line == format!("No conversation found with session ID: {id}")
    }

    /// O resto fica atrás do `ToolSearch`.
    fn loads_tool(&self, _source: &str, always_load: bool) -> bool {
        always_load
    }

    fn invocation(&self, spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
        claude_invocation(spec, program, turn)
    }

    fn plan_tool(&self, turn: &Turn) -> Option<&'static str> {
        super::claude_plan_tools().then_some(match turn.orchestration {
            Some(_) => "a ferramenta update_plan do agent-vision",
            None => "TaskCreate e TaskUpdate (se não estiverem carregadas, busque-as com ToolSearch)",
        })
    }

    /// A do agent-vision cria a lista numa chamada só e fica sempre carregada; a da CLI pede uma chamada por passo.
    fn uses_av_plan(&self) -> bool {
        super::claude_plan_tools()
    }

    fn parse(&self, v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
        parse_claude(v, state)
    }

    fn ignored(&self) -> &'static [&'static str] {
        CLAUDE_IGNORED
    }

    fn interactive_tools(&self, o: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
        mcp_args(o, format!("mcp__{MCP_SERVER}"))
    }

    fn stream_name(&self, v: &Value) -> String {
        let kind = crate::formats::type_name(&v["type"]);
        if v["type"] == "system" { format!("{kind}/{}", crate::formats::type_name(&v["subtype"])) } else { kind }
    }

    /// A pasta padrão vai sem a variável, senão a CLI perde o `~/.claude.json` (servidores MCP do usuário).
    fn account_env(&self, home: &Path) -> Vec<(&'static str, Option<PathBuf>)> {
        vec![("CLAUDE_CONFIG_DIR", crate::sessions::claude_config_env(home).map(Into::into))]
    }

    fn login_args(&self) -> &'static [&'static str] {
        &["auth", "login"]
    }

    fn login_status_args(&self) -> Option<&'static [&'static str]> {
        Some(&["auth", "status", "--json"])
    }

    /// `{"loggedIn": bool, "authMethod": "claude.ai" | "api_key" | "none" | ...}`; o resto (e-mail,
    /// organização, plano) não é lido. Sem login a CLI sai com 1 e o mesmo JSON.
    fn parse_login_status(&self, _success: bool, output: &str) -> Option<(LoginState, Option<LoginMethod>)> {
        let start = output.find('{')?;
        let v: Value = serde_json::Deserializer::from_str(&output[start..]).into_iter().next()?.ok()?;
        if !v["loggedIn"].as_bool()? {
            return Some((LoginState::LoggedOut, None));
        }
        let method = match v["authMethod"].as_str() {
            Some("claude.ai") => LoginMethod::Subscription,
            Some("api_key") => LoginMethod::ApiKey,
            _ => LoginMethod::Other,
        };
        Some((LoginState::LoggedIn, Some(method)))
    }
}

/// Tipos da saída `stream-json` do Claude Code que não viram evento.
const CLAUDE_IGNORED: &[&str] = &[
    // Mensagens de sistema além do `init` (hooks, status, compactação, nova tentativa da API):
    // informativas, sem resultado nem uso.
    "system/*",
    // Sinal de vida do `-p` enquanto espera comandos em segundo plano (2.1.333): sem conteúdo.
    "keep_alive",
    // Sinal de vida de uma ferramenta demorada (2.1.357): o nome e o tempo decorrido.
    "tool_progress",
    // Protocolo da sessão viva (ADR 0028): não é log da conversa, quem lê é `session::frame`.
    "command_lifecycle",
    "control_request",
    "control_response",
    "control_cancel_request",
];


/// O prazo do cache de prompt da CLI (`5m` ou `1h`; sem a variável, o padrão dela: 1 h na assinatura, 5 min com
/// chave de API). Conferido no binário do 2.1.334, que dá à variável precedência sobre a configuração.
pub const CACHE_TTL_ENV: &str = "CLAUDE_CODE_PROMPT_CACHE_TTL";

/// A invocação com o prazo do cache escolhido para a conta da tarefa (ADR 0028), no modo por turno e na sessão viva.
/// Vai no ambiente da invocação, que a [`session::reconcile`] compara: trocar o prazo reabre o processo vivo.
pub fn with_cache_ttl(mut inv: Invocation, ttl: Option<crate::model::CacheTtl>) -> Invocation {
    if let Some(ttl) = ttl {
        inv.env.push((CACHE_TTL_ENV.to_owned(), ttl.as_str().to_owned()));
    }
    inv
}

/// Quanto o Claude Code espera o segundo plano depois que a entrada acaba, como no modo por turno. Sem a variável são
/// 10 min, e ele encerra o comando ou o workflow no meio.
pub const BG_WAIT_CEILING_ENV: &str = "CLAUDE_CODE_PRINT_BG_WAIT_CEILING_MS";

/// A invocação com o teto de espera do daemon ([`crate::manager::Limits`], `AV_LIVE_BACKGROUND_SECS`). Quem já definiu a
/// variável no ambiente do daemon fica com o próprio valor.
pub fn with_background_ceiling(mut inv: Invocation) -> Invocation {
    if std::env::var_os(BG_WAIT_CEILING_ENV).is_none() {
        let ms = crate::manager::Limits::from_env().live_background_secs.saturating_mul(1000);
        inv.env.push((BG_WAIT_CEILING_ENV.to_owned(), ms.to_string()));
    }
    inv
}

fn claude_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    invocation_for(spec, program, turn, false)
}

/// A invocação por turno ou, com `live`, a da sessão viva ([`session::invocation`]): os mesmos argumentos, mais
/// a entrada em `stream-json` e o eco das mensagens, sem prompt no stdin.
fn invocation_for(spec: &TaskSpec, program: PathBuf, turn: &Turn, live: bool) -> Invocation {
    // `--include-partial-messages`: os pedaços da resposta enquanto ela é gerada (`stream_event`),
    // que o app mostra ao vivo; a resposta completa continua vindo em `assistant`.
    let mut args: Vec<String> = ["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages"]
        .map(String::from)
        .to_vec();
    if live {
        args.extend(["--input-format", "stream-json", "--replay-user-messages"].map(String::from));
    }
    if let Some(session) = &turn.resume {
        args.extend(["--resume".into(), session.clone()]);
        if turn.fork {
            args.push(FORK_FLAG.into());
        }
    }
    // Fixo nos dois sentidos: quem decide é o turno, e um `settings.json` com o modo ligado não o liga aqui.
    let settings = if live { session::settings(turn.code_mode) } else { code_mode_settings(turn.code_mode) };
    args.extend(["--settings".into(), settings]);
    for dir in turn.attachment_dirs() {
        args.extend(["--add-dir".into(), dir]);
    }
    args.extend(super::shared_dir_args(spec));
    // Só lê e recebe o MCP do daemon (as ferramentas de plugins): o modo `plan` bloqueia as ferramentas MCP, então
    // vai `dontAsk` (nega o que não foi liberado) com só as ferramentas de leitura.
    let read_only_mcp = spec.autonomy == Autonomy::ReadOnly && turn.orchestration.is_some();
    match spec.autonomy {
        Autonomy::ReadOnly if read_only_mcp => {
            args.extend(["--permission-mode", "dontAsk", "--tools", READ_TOOLS].map(String::from));
        }
        // No Code Mode, o script alcança as ferramentas por dentro: `--tools` tira as de escrita e o shell
        // (conferido com a CLI real), sem depender do que o modo `plan` barra ali.
        Autonomy::ReadOnly if turn.code_mode => {
            args.extend(["--permission-mode", "dontAsk", "--tools", READ_TOOLS].map(String::from));
            args.extend(["--allowedTools", READ_TOOLS, "--strict-mcp-config"].map(String::from));
        }
        Autonomy::ReadOnly => args.extend(["--permission-mode".into(), "plan".into()]),
        Autonomy::Full => args.push("--dangerously-skip-permissions".into()),
    }
    // Perguntas (ADR 0030): na sessão viva de uma tarefa com alguém para responder, o `AskUserQuestion` só existe
    // com os pedidos indo ao host; o `Actor` deixa a pergunta aberta e nega o resto, como a CLI faria.
    // O `dontAsk` (só leitura com MCP ou Code Mode) não pergunta nada.
    if live && answerable(spec, turn) && !args.iter().any(|a| a == "dontAsk") {
        args.extend([session::PROMPT_TOOL_FLAG, "stdio"].map(String::from));
    }
    if let Some(model) = non_empty(&spec.model) {
        args.extend(["--model".into(), model.to_string()]);
    }
    if let Some(effort) = effort(spec) {
        args.extend(["--effort".into(), effort.to_string()]);
    }
    if let Some(persona) = persona(spec, turn) {
        args.extend(["--append-system-prompt".into(), persona]);
    }
    let mut env = Vec::new();
    if let Some(o) = &turn.orchestration {
        let allowed = if read_only_mcp { format!("mcp__{MCP_SERVER},{READ_TOOLS}") } else { format!("mcp__{MCP_SERVER}") };
        let (mcp, token) = mcp_args(o, allowed);
        args.extend(mcp);
        env = token;
        // Um `code-index` nas configurações do usuário teria as mesmas ferramentas com outro prefixo;
        // o agent escolheria esse, negado aqui. Só o servidor do daemon fica visível.
        if read_only_mcp {
            args.push("--strict-mcp-config".into());
        }
    }
    // Um `"0"` herdado do ambiente do daemon vetaria o `--settings`.
    if turn.code_mode {
        env.push((CODE_MODE_ENV.to_owned(), "1".to_owned()));
    }
    if live {
        env.push((session::STATE_EVENTS_ENV.to_owned(), "1".to_owned()));
        env.push((session::CHECKPOINT_ENV.to_owned(), "1".to_owned()));
    }
    // Com a `update_plan` do agent-vision, as da CLI só competiriam com ela.
    let av_plan = super::agent_plan() && spec.autonomy == Autonomy::Full && turn.orchestration.is_some();
    if super::claude_plan_tools() {
        if av_plan {
            args.extend(["--disallowedTools".into(), OWN_PLAN_TOOLS.into()]);
        } else {
            env.push((PLAN_TOOLS_ENV.to_owned(), "1".to_owned()));
        }
    }
    Invocation {
        program,
        args,
        // Na sessão viva o prompt vai como mensagem (`session::turn_message`), com o stdin aberto.
        stdin: if live { String::new() } else { turn.prompt_with_paths(false) },
        env,
    }
}

/// Com `--resume`, continua numa cópia da sessão, com outro id.
pub(super) const FORK_FLAG: &str = "--fork-session";

/// Liga o `TaskCreate` e o `TaskUpdate` do Claude Code, que a CLI só oferece por padrão a modelos antigos.
pub const PLAN_TOOLS_ENV: &str = "CLAUDE_CODE_ENABLE_TODO_TOOLS";

/// As ferramentas de plano da CLI, negadas junto da `update_plan`: os modelos antigos (Haiku 4.5, Sonnet 4.5) as recebem
/// mesmo com [`PLAN_TOOLS_ENV`] em `0` (conferido com a 2.1.358).
const OWN_PLAN_TOOLS: &str = "TaskCreate,TaskUpdate,TaskList,TaskGet,TodoWrite";

/// Alguém pode responder às perguntas do agent: tarefa do usuário, sem pai, que não é revisão nem agendada ou
/// repetida.
pub(super) fn answerable(spec: &TaskSpec, turn: &Turn) -> bool {
    !turn.subtask && spec.review_of.is_none() && spec.start_at.is_none() && !spec.repeat_daily
}

/// Prazo de uma chamada de ferramenta do MCP da tarefa, igual ao do Codex (`tool_timeout_sec=600`).
const TOOL_TIMEOUT_MS: u64 = 600_000;

/// O servidor MCP da tarefa no Claude Code, com as ferramentas `allowed` já liberadas (sem terminal ninguém
/// aprova a chamada). A CLI expande `${VAR}` nos cabeçalhos do `--mcp-config` (conferido com a CLI real): o
/// argv leva só o nome da variável, e o token vai no ambiente do processo.
///
/// `timeout` (ms): sem ele, o Claude Code corta a chamada em ~60 s ("The operation timed out"), e o `wait`
/// segura a chamada por até 300 s. Ele vale também sobre o corte por silêncio de 300 s (conferido com a CLI
/// real, 2.1.334). É o par do `tool_timeout_sec` do Codex.
fn mcp_args(o: &Orchestration, allowed: String) -> (Vec<String>, Vec<(String, String)>) {
    let config = json!({ "mcpServers": { MCP_SERVER: {
        "type": "http",
        "url": o.url,
        "headers": { "Authorization": format!("Bearer ${{{MCP_TOKEN_ENV}}}") },
        "timeout": TOOL_TIMEOUT_MS,
    } } });
    (vec!["--mcp-config".into(), config.to_string(), "--allowedTools".into(), allowed], vec![token_env(o)])
}


/// O script de uma chamada feita em Code Mode. A CLI não manda o script no stream, mas a chamada de dentro dele tem um
/// id próprio e leva o id da resposta que o escreveu. O título só está no histórico, e quem o procura é o `Runner`.
fn script_of(call: &Value, message: &Value) -> Option<String> {
    call["id"].as_str().filter(|id| id.starts_with("toolu_cc_"))?;
    str_field(&message["id"])
}

/// Para onde um `EnterWorktree` ou um `ExitWorktree` levou o agent. Na saída a worktree também vem, e quem vale é a pasta de
/// volta. `None` na chamada recusada, que traz só um texto (conferido com a 2.1.358).
fn moved_to(result: &Value) -> Option<String> {
    ["restoredCwd", "originalCwd", "worktreePath"].into_iter().find_map(|field| str_field(&result[field]))
}

/// O diff de um `Write` sobre um arquivo que já existia (`type: update`). O `Edit` já traz o antes e o depois na entrada.
pub(crate) fn write_patch(result: &Value) -> Option<ToolPatch> {
    if result["type"] != "update" {
        return None;
    }
    let lines: Vec<&str> = result["structuredPatch"].as_array()?.iter()
        .flat_map(|hunk| hunk["lines"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        // "\\ No newline at end of file"
        .filter(|line| !line.starts_with('\\'))
        .collect();
    let count = |sign| u32::try_from(lines.iter().filter(|line| line.starts_with(sign)).count()).unwrap_or(u32::MAX);
    Some(ToolPatch { added: count('+'), removed: count('-'), diff: truncate(&lines.join("\n")).0 })
}

/// `None` quando a linha não é de um tipo que o parser lê.
fn parse_claude(v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let mut out = Vec::new();
    // Chamada do `Agent`/`Task` que abriu o subagente dono da linha; `None` no próprio agent.
    let parent = str_field(&v["parent_tool_use_id"]);
    match v["type"].as_str() {
        Some("system") if v["subtype"] == "compact_boundary" => {
            let meta = &v["compact_metadata"];
            let after = meta["post_tokens"].as_u64();
            let trigger = match meta["trigger"].as_str() {
                Some("manual") => Some(CompactTrigger::Manual),
                Some("auto") => Some(CompactTrigger::Auto),
                _ => None,
            };
            out.push(EventKind::Compacted { trigger, before: meta["pre_tokens"].as_u64(), after, duration_ms: meta["duration_ms"].as_u64() });
            out.push(EventKind::Context { used: after, window: None });
        }
        // O provedor falhou e a CLI vai tentar de novo.
        Some("system") if v["subtype"] == "api_retry" => {
            let status = v["error_status"].as_u64();
            let reason = match (v["error"].as_str().filter(|e| !e.is_empty()), status) {
                (Some(error), Some(status)) => Some(format!("{error} ({status})")),
                (error, status) => error.map(str::to_owned).or_else(|| status.map(|s| s.to_string())),
            };
            let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
            out.push(EventKind::Retry { attempt: number(&v["attempt"]), max: number(&v["max_retries"]), delay_ms: v["retry_delay_ms"].as_u64(), reason });
        }
        Some("system") if v["subtype"] == "init" => {
            if let Some(id) = v["session_id"].as_str() {
                out.push(EventKind::SessionStarted {
                    session_id: id.to_string(),
                    model: v["model"].as_str().map(String::from),
                    // `terminal_slash_commands` só valem na TUI; os com `__` são internos da CLI.
                    commands: v["slash_commands"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|c| !c.is_empty() && !c.starts_with("__"))
                        .take(MAX_COMMANDS)
                        .map(String::from)
                        .collect(),
                    command_details: Vec::new(),
                });
            }
            // Cada turno diz onde a sessão está, também depois de retomada: ela volta para a worktree em que parou.
            if let Some(dir) = str_field(&v["cwd"]) {
                out.push(EventKind::AgentFolder { dir, moved: false });
            }
        }
        Some("assistant") => {
            if parent.is_none() && let Some(model) = str_field(&v["message"]["model"]).filter(|m| !m.starts_with('<')) {
                state.model = Some(model);
            }
            for block in v["message"]["content"].as_array().into_iter().flatten() {
                match block["type"].as_str() {
                    // A fala do subagente chega ao pai como resultado da chamada que o abriu.
                    Some("text") | Some("thinking") if parent.is_some() => {}
                    Some("text") => push_text(&mut out, block["text"].as_str(), false),
                    Some("thinking") => push_text(&mut out, block["thinking"].as_str(), !is_speech(v, block)),
                    Some("tool_use") => {
                        // A de um subagente não move a conversa.
                        if parent.is_none() && matches!(block["name"].as_str(), Some("EnterWorktree" | "ExitWorktree")) {
                            state.moves.extend(str_field(&block["id"]));
                        }
                        out.push(EventKind::ToolCall {
                            id: str_field(&block["id"]),
                            name: block["name"].as_str().unwrap_or("tool").to_string(),
                            input: block["input"].clone(),
                            parent: parent.clone(),
                            script: script_of(block, &v["message"]),
                            full_content: None,
                        });
                    }
                    _ => {}
                }
            }
        }
        Some("user") => {
            for block in v["message"]["content"].as_array().into_iter().flatten() {
                if block["type"] == "tool_result" {
                    let mut result = tool_result_of(str_field(&block["tool_use_id"]), &block["content"],
                        block["is_error"].as_bool().unwrap_or(false), parent.clone());
                    if let EventKind::ToolResult { patch, .. } = &mut result {
                        *patch = write_patch(&v["tool_use_result"]);
                    }
                    out.push(result);
                    if block["tool_use_id"].as_str().is_some_and(|id| state.moves.remove(id)) {
                        out.extend(moved_to(&v["tool_use_result"]).map(|dir| EventKind::AgentFolder { dir, moved: true }));
                    }
                }
            }
        }
        Some("result") => {
            let by_model = turn_usage(v);
            let tokens = by_model.iter().map(|m| m.tokens).reduce(|a, b| a + b);
            let model = state.model.clone();
            if let Some(window) = model.as_deref().and_then(|m| context_window(v, m)) {
                out.push(EventKind::Context { used: None, window: Some(window) });
            }
            // Interrompido (`interrupt`, SIGINT): `terminal_reason` diz `aborted_streaming` ou `aborted_tools`
            // (2.1.334), com `subtype` `error_during_execution`.
            let aborted = session::TerminalReason::of(v).is_some_and(|r| r.is_aborted());
            // Um turno que parou por teto ou erro vem sem `result`: o motivo está em `errors`. No interrompido,
            // `errors` só traz um diagnóstico interno da CLI.
            let errors: Vec<&str> = v["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let text = v["result"].as_str().map(String::from)
                .or_else(|| (!aborted && !errors.is_empty()).then(|| errors.join("\n")));
            let subtype = v["subtype"].as_str().unwrap_or("success");
            let is_error = v["is_error"].as_bool().unwrap_or(false) || subtype != "success";
            out.push(EventKind::Result {
                text,
                is_error,
                duration_ms: v["duration_ms"].as_u64(),
                stop: match subtype {
                    "error_max_turns" => Some(StopReason::MaxTurns),
                    _ if aborted => Some(StopReason::Aborted),
                    _ => is_error.then_some(StopReason::Error),
                },
                // Sem o uso só deste turno, vale `total_cost_usd`, que acumula na sessão; `usage` é do turno.
                cumulative: Cumulative { cost: by_model.is_empty(), tokens: false },
                cost_usd: if by_model.is_empty() { v["total_cost_usd"].as_f64() } else { by_model.iter().filter_map(|m| m.cost_usd).reduce(|a, b| a + b) },
                tokens: tokens.or_else(|| claude_tokens(&v["usage"])),
                by_model,
                model,
            });
        }
        Some("rate_limit_event") => {
            let limits = claude_limits(&v["rate_limit_info"]);
            if !limits.is_empty() {
                out.push(EventKind::RateLimit { limits });
            }
        }
        // Pedaços da resposta (`--include-partial-messages`). Os de subagentes (`parent_tool_use_id`)
        // ficam de fora: a conversa mostra só a resposta da própria tarefa.
        Some("stream_event") => {
            if parent.is_none() {
                let event = &v["event"];
                match event["type"].as_str() {
                    // O uso da chamada que acabou de fechar é o contexto da conversa agora. A chamada feita de dentro
                    // de um script (Code Mode) também fecha uma resposta, que não passou pelo modelo e vem com o uso
                    // zerado (2.1.358): uma resposta do modelo sempre tem entrada.
                    Some("message_delta") => {
                        if let Some(t) = claude_tokens(&event["usage"]).filter(|t| t.input > 0) {
                            out.push(EventKind::Context { used: Some(t.input + t.output), window: None });
                        }
                    }
                    Some("content_block_start") | Some("message_start") => state.partial = None,
                    Some("content_block_delta") => {
                        let delta = &event["delta"];
                        match delta["type"].as_str() {
                            Some("text_delta") => out.extend(state.push_partial(false, delta["text"].as_str())),
                            Some("thinking_delta") => out.extend(state.push_partial(!shows_updates(v), delta["thinking"].as_str())),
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


/// O `thinking` com texto desta linha é o agent falando com o usuário no meio do turno, e não o raciocínio, que nesse modo vem
/// vazio (conferido com a 2.1.358). É o modo da CLI sem o pedido do resumo ([`super::claude_thinking_summary`]). `thinking_display` no stream e `thinkingDisplay` no arquivo da sessão.
pub(crate) fn shows_updates(line: &Value) -> bool {
    line["thinking_display"] == "updates" || line["thinkingDisplay"] == "updates"
}

/// Este bloco `thinking` de `line` é uma fala ao usuário: pelo modo da linha ([`shows_updates`]) ou, com o resumo do
/// raciocínio pedido, pela assinatura, a única coisa que separa os dois ali.
pub(crate) fn is_speech(line: &Value, block: &Value) -> bool {
    shows_updates(line) || block["signature"].as_str().is_some_and(signed_as_narration)
}

/// O começo da assinatura diz o tipo do bloco: `narration` na fala, `thinking` no raciocínio (conferido com a 2.1.358). O
/// formato não é documentado: o que não se reconhece continua sendo raciocínio.
fn signed_as_narration(signature: &str) -> bool {
    use base64::Engine;
    // O tipo é um campo protobuf: a marca, o tamanho e o nome.
    const KIND: &[u8] = b"\x42\x09narration";
    let head = signature.len().min(64) / 4 * 4;
    signature.get(..head)
        .and_then(|head| base64::engine::general_purpose::STANDARD.decode(head).ok())
        .is_some_and(|bytes| bytes.windows(KIND.len()).any(|w| w == KIND))
}

/// `usage` do Claude Code: a entrada soma o que foi lido e gravado no cache.
pub(super) fn claude_tokens(usage: &serde_json::Value) -> Option<TokenUsage> {
    let input = usage["input_tokens"].as_u64()?;
    Some(TokenUsage {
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


/// O uso só deste turno, por modelo e com o dos subagentes (`model_usage_since_last_result`).
fn turn_usage(v: &Value) -> Vec<ModelTurn> {
    v["model_usage_since_last_result"].as_object().into_iter().flatten().map(|(model, u)| {
        let n = |key: &str| u[key].as_u64().unwrap_or(0);
        let (cached, cache_write) = (n("cacheReadInputTokens"), n("cacheCreationInputTokens"));
        ModelTurn {
            model: model.clone(),
            tokens: TokenUsage { input: n("inputTokens") + cached + cache_write, output: n("outputTokens"), cached, cache_write },
            cost_usd: u["costUSD"].as_f64(),
        }
    }).collect()
}

/// A janela de `model`. O uso pode vir com o sufixo da janela longa (`claude-opus-4-6[1m]`), que a resposta não leva.
fn context_window(v: &Value, model: &str) -> Option<u64> {
    let base = |name: &str| name.split('[').next().unwrap_or(name).to_owned();
    let usage = ["modelUsage", "model_usage_since_last_result"].map(|key| &v[key]);
    usage.iter().find_map(|u| u[model]["contextWindow"].as_u64()).or_else(|| {
        let mut all = usage.iter().filter_map(|u| u.as_object()).flatten();
        all.find_map(|(name, u)| u["contextWindow"].as_u64().filter(|_| base(name) == base(model)))
    })
}
