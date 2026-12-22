//! Google Antigravity (CLI `agy`, conferido com a 1.5.30).
//!
//! - **Prompt pelo stdin**, uma mensagem `{"event":"user","message":{"content":...}}` com `--input-format
//!   stream-json` (o `-p` exige o prompt no argv). A CLI não aceita imagem no stdin (`only "text"`): os anexos vão
//!   pelo caminho no fim do prompt, e o `read_file` dela lê imagens.
//! - **Sem texto de sistema**: a função e as instruções abrem o primeiro prompt, como no Codex.
//! - **MCP por execução** só pela pasta extra (`--add-dir`) com `.agents/mcp_config.json`, que o `Manager` grava
//!   uma vez ([`Orchestration::agy_dir`]): o `--settings` recusa `mcpServers`, e os cabeçalhos do arquivo não
//!   expandem variáveis. O servidor é a ponte stdio `av mcp task`, que herda do `agy` o endereço
//!   (`AV_MCP_URL`) e o token (`AV_MCP_TOKEN`): o token nunca vai em arquivo nem no argv.
//! - **Autonomia pelas regras do `--settings`** (`permissions.allow`/`deny`): o `--mode plan` não bloqueia escrita
//!   no modo sem terminal, então o só leitura nega `write_file(*)` e `command(*)`. As ferramentas MCP são
//!   negadas sem regra, e as do agent-vision vão sempre liberadas (`mcp(agent_vision/*)`).
//! - O `usage` do `result` é o **acumulado da conversa** (`Result.cumulative`); o de cada `step_update` é do passo.
//!
//! PENDENTE (Antigravity): o login de assinatura não informa o nome do plano no stream nem no
//! `agy usage --json` (mas ter limites registrados já marca o custo como equivalente em API), e nada
//! foi conferido no Windows.

use super::*;
use crate::model::{Autonomy, Cumulative, LimitStatus, PlanItem, PlanStatus, StopReason};

pub(super) struct Agy;

impl Adapter for Agy {
    fn missing_session(&self, line: &str, id: &str) -> bool {
        line == format!(r#"error: conversation "{id}" not found"#)
    }

    fn invocation(&self, spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
        agy_invocation(spec, program, turn)
    }

    fn parse(&self, v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
        parse_agy(v, state)
    }

    fn ignored(&self) -> &'static [&'static str] {
        AGY_IGNORED
    }

    /// O tipo da linha vem em `event`; no `step_update`, o tipo do passo decide o que a linha é.
    fn stream_name(&self, v: &Value) -> String {
        let kind = crate::formats::type_name(&v["event"]);
        if v["event"] == "step_update" {
            format!("{kind}/{}", crate::formats::type_name(&v["step_update"]["step_type"]))
        } else {
            kind
        }
    }

    /// Falhas da CLI chegam como `AGY_ERROR: {json}` no stderr (além do `status: ERROR` no `result`).
    fn parse_stderr(&self, line: String) -> EventKind {
        match line.trim_start().strip_prefix(ERROR_PREFIX) {
            Some(rest) => EventKind::Error { message: stderr_error(rest.trim()) },
            None => EventKind::Stderr { line },
        }
    }

    /// No terminal, a mesma pasta com o `mcp_config.json` e a regra que libera as ferramentas do agent-vision; o
    /// resto das permissões fica com quem digita.
    fn interactive_tools(&self, o: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
        let Some((mut args, env)) = mcp_args(o) else { return Default::default() };
        args.extend(["--settings".into(), settings(Vec::new(), Vec::new(), true)]);
        (args, env)
    }

    /// Modelo e tokens da conversa, do transcript que a CLI grava (o stream não diz o modelo).
    fn after_turn(&self, probe: &SessionProbe) -> Option<TurnExtras> {
        let home = crate::sessions::agy_home()?;
        let (model, tokens) = crate::sessions::agy_turn(&home, &probe.session)?;
        Some(TurnExtras { model, session_tokens: tokens, ..Default::default() })
    }

    fn login_status_args(&self) -> Option<&'static [&'static str]> {
        Some(&["login", "--status"])
    }

    /// `agy login --status` sai com 0 e `Signed in as <conta> (Google OAuth).` com login, e com 1 sem. Só o tipo
    /// entre parênteses é lido; a conta fica de fora.
    fn parse_login_status(&self, success: bool, output: &str) -> Option<(LoginState, Option<LoginMethod>)> {
        if !success {
            return Some((LoginState::LoggedOut, None));
        }
        let line = output.lines().map(str::trim).find(|l| l.starts_with("Signed in"))?;
        let kind = line.rsplit_once('(').map(|(_, rest)| rest.trim_end_matches(['.', ')']).to_ascii_lowercase()).unwrap_or_default();
        let method = if kind.contains("oauth") || kind.contains("google") {
            LoginMethod::Subscription
        } else if kind.contains("api key") || kind.contains("api_key") {
            LoginMethod::ApiKey
        } else {
            LoginMethod::Other
        };
        Some((LoginState::LoggedIn, Some(method)))
    }

    fn usage_limits_args(&self) -> Option<&'static [&'static str]> {
        Some(&["usage", "--json"])
    }

    fn parse_usage_limits(&self, success: bool, output: &str) -> Option<(Vec<UsageLimit>, Option<String>)> {
        if !success {
            return None;
        }
        let v = parse_json_payload(output)?;
        if v["status"].as_str().is_some_and(|s| s != "SUCCESS") {
            return None;
        }
        let groups = v["command"]["data"]["groups"].as_array()?;
        let multi_group = groups.len() > 1;
        let mut limits = Vec::new();
        for group in groups {
            let group_name = group["name"].as_str().map(str::trim).unwrap_or_default();
            let mut buckets: Vec<&Value> = group["buckets"].as_array().into_iter().flatten().collect();
            // Mantém a mesma ordem das outras CLIs: 5 horas antes de semanal.
            buckets.sort_by_key(|b| match b["window"].as_str() {
                Some("5h" | "five_hour") => 0u8,
                Some("weekly") => 1,
                _ => 2,
            });
            for bucket in buckets {
                let Some(remaining) = bucket["remaining_fraction"].as_f64() else { continue };
                let used_percent = ((1.0 - remaining) * 100.0).clamp(0.0, 100.0);
                let resets_at = bucket["reset_time"]
                    .as_str()
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .map(|t| t.with_timezone(&chrono::Utc));
                let base_window = match bucket["window"].as_str() {
                    Some("5h" | "five_hour") => "five_hour",
                    Some("weekly") => "weekly",
                    Some(other) if !other.is_empty() => other,
                    _ => bucket["id"].as_str().filter(|s| !s.is_empty()).unwrap_or("limit"),
                };
                let window = if multi_group && !group_name.is_empty() {
                    format!("{group_name} · {base_window}")
                } else {
                    base_window.to_owned()
                };
                limits.push(UsageLimit {
                    window,
                    used_percent: Some(used_percent),
                    resets_at,
                    status: if used_percent >= 100.0 { LimitStatus::Rejected } else { LimitStatus::Allowed },
                });
            }
        }
        (!limits.is_empty()).then_some((limits, None))
    }
}

/// Extrai o JSON da saída de um comando do `agy`, tolerando linhas de log antes ou depois.
fn parse_json_payload(output: &str) -> Option<Value> {
    let trimmed = output.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Some(v);
    }
    output.lines().rev().find_map(|line| {
        let line = line.trim();
        line.starts_with('{').then(|| serde_json::from_str::<Value>(line).ok()).flatten()
    })
}

const ERROR_PREFIX: &str = "AGY_ERROR:";

/// A mensagem de um `AGY_ERROR`: o `message` do JSON (direto ou em `error`), ou o texto inteiro.
fn stderr_error(rest: &str) -> String {
    let v: Value = serde_json::from_str(rest).unwrap_or(Value::Null);
    [&v["message"], &v["error"]["message"], &v["error"]]
        .into_iter()
        .find_map(|m| m.as_str().filter(|m| !m.trim().is_empty()))
        .map_or_else(|| rest.to_owned(), str::to_owned)
}

/// Tipos da saída `stream-json` do Antigravity que não viram evento (`event` ou `step_update/<step_type>`).
const AGY_IGNORED: &[&str] = &[
    // O eco do prompt e o aviso que a CLI põe no começo do turno: nada que o usuário não tenha mandado.
    "step_update/user_input",
    "step_update/system_message",
];

/// O esforço que o `--effort` aceita; fora dele, a CLI recusaria a invocação.
const EFFORTS: &[&str] = &["none", "low", "medium", "high", "xhigh", "max"];

/// O `--settings` da invocação: as regras de permissão, com as ferramentas do agent-vision liberadas quando a
/// tarefa tem o MCP (sem regra, a CLI nega as ferramentas MCP no modo sem terminal).
fn settings(mut allow: Vec<String>, deny: Vec<String>, mcp: bool) -> String {
    if mcp {
        allow.insert(0, format!("mcp({MCP_SERVER}/*)"));
    }
    let mut permissions = serde_json::Map::new();
    if !allow.is_empty() {
        permissions.insert("allow".into(), json!(allow));
    }
    if !deny.is_empty() {
        permissions.insert("deny".into(), json!(deny));
    }
    json!({ "permissions": permissions }).to_string()
}

fn agy_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    // `--disable-slash-commands`: um prompt que começa com `/` é para o modelo, não um comando da CLI.
    let mut args: Vec<String> = ["--output-format", "stream-json", "--input-format", "stream-json", "--disable-slash-commands"]
        .map(String::from)
        .to_vec();
    if let Some(id) = &turn.resume {
        args.extend(["--conversation".into(), id.clone()]);
    }
    if let Some(model) = non_empty(&spec.model) {
        args.extend(["--model".into(), model.to_owned()]);
    }
    if let Some(effort) = effort(spec).filter(|e| EFFORTS.contains(e)) {
        args.extend(["--effort".into(), effort.to_owned()]);
    }
    // A pasta dos anexos entra no workspace, senão a CLI não lê o arquivo.
    for dir in turn.attachment_dirs() {
        args.extend(["--add-dir".into(), dir]);
    }
    args.extend(super::shared_dir_args(spec));
    let (mcp, env) = turn.orchestration.as_ref().and_then(mcp_args).unwrap_or_default();
    let has_mcp = !mcp.is_empty();
    args.extend(mcp);
    match spec.autonomy {
        // O `--mode plan` não bloqueia escrita sem terminal (conferido na 1.5.30): o só leitura vai por `deny`,
        // que volta ao agent como erro da ferramenta sem encerrar o turno.
        Autonomy::ReadOnly => {
            args.extend(["--settings".into(), settings(Vec::new(), vec!["write_file(*)".into(), "command(*)".into()], has_mcp)]);
        }
        Autonomy::Full => {
            args.push("--dangerously-skip-permissions".into());
            if has_mcp {
                args.extend(["--settings".into(), settings(Vec::new(), Vec::new(), true)]);
            }
        }
    }
    let stdin = format!("{}\n", live_turn_message(spec, turn));
    Invocation { program, args, stdin, env }
}

/// Sessão viva do Antigravity: mesma invocação do modo por turno, com o stdin aberto (a CLI lê uma mensagem
/// NDJSON por linha e executa um turno para cada).
pub(crate) fn live_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    let mut inv = agy_invocation(spec, program, turn);
    inv.stdin.clear();
    inv
}

/// A mensagem de um turno no stdin da sessão viva do Antigravity (uma linha NDJSON, sem `\n`).
pub(crate) fn live_turn_message(spec: &TaskSpec, turn: &Turn) -> String {
    let prompt = turn.prompt_with_paths(false);
    let prompt = match (persona(spec, turn), &turn.resume) {
        (Some(persona), None) => format!("{persona}\n\n{prompt}"),
        _ => prompt,
    };
    json!({ "event": "user", "message": { "content": prompt } }).to_string()
}

/// O processo vivo serve para o próximo turno se a invocação não mudou (ignorando `--conversation`, que o processo
/// já tem em memória depois do primeiro turno).
pub(crate) fn live_reconcile(current: &Invocation, next: &Invocation) -> claude::session::Reconcile {
    if strip_flag(&current.args, "--conversation") == strip_flag(&next.args, "--conversation")
        && current.env == next.env
        && current.program == next.program
    {
        claude::session::Reconcile::Keep(Vec::new())
    } else {
        claude::session::Reconcile::Reopen
    }
}

fn strip_flag<'a>(args: &'a [String], flag: &str) -> Vec<&'a str> {
    let mut out = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            i += 2;
        } else {
            out.push(args[i].as_str());
            i += 1;
        }
    }
    out
}

/// Uma linha do stdout da sessão viva do Antigravity: reutiliza o parser normal e fecha o turno no `Result`.
pub(crate) fn read_live_line(text: &str, state: &mut ParseState) -> claude::session::Line {
    let events = parse_line(AgentKind::Agy, text, state);
    let ended = events.iter().any(|e| matches!(e, EventKind::Result { .. }));
    claude::session::Line {
        events,
        frame: ended.then(|| claude::session::Frame::TurnEnded(claude::session::TurnEnd::default())),
    }
}

/// Variáveis de ambiente a mais para a CLI.
type Env = Vec<(String, String)>;

/// A pasta com o `mcp_config.json` do agent-vision e, no ambiente, o endereço da tarefa e o token, que a ponte
/// `av mcp task` herda. Sem a pasta (o daemon não achou o `av`), nada.
fn mcp_args(o: &Orchestration) -> Option<(Vec<String>, Env)> {
    let dir = o.agy_dir.as_ref()?;
    let env = vec![(crate::orchestration::OMP_URL_ENV.to_owned(), o.url.clone()), token_env(o)];
    Some((vec!["--add-dir".into(), dir.display().to_string()], env))
}

/// O `.agents/mcp_config.json` da pasta [`Orchestration::agy_dir`]: o servidor stdio `av mcp task`, sem endereço
/// nem token (os dois vêm do ambiente). `timeoutSeconds` é o par do `tool_timeout_sec` do Codex: o `wait` segura a
/// chamada por minutos.
pub(crate) fn mcp_config(av: &Path) -> Value {
    json!({ "mcpServers": { MCP_SERVER: {
        "command": av.display().to_string(),
        "args": ["mcp", "task"],
        "timeoutSeconds": 600,
    } } })
}

/// `usage` do Antigravity. A entrada não inclui a lida do cache (`cache_read_tokens` vem à parte, e o
/// `total_tokens` é entrada mais saída), e o raciocínio (`thinking_tokens`) já está na saída.
pub(crate) fn agy_tokens(usage: &Value) -> Option<TokenUsage> {
    let input = usage["input_tokens"].as_u64()?;
    let cached = usage["cache_read_tokens"].as_u64().unwrap_or(0);
    Some(TokenUsage { input: input + cached, output: usage["output_tokens"].as_u64().unwrap_or(0), cached, cache_write: 0 })
}

/// O plano que o agent mantém pelo `update_steps`, inteiro a cada chamada.
fn plan(steps: &Value) -> EventKind {
    let items = steps.as_array().into_iter().flatten().filter_map(|step| {
        let text = step["title"].as_str().map(str::trim).filter(|t| !t.is_empty())?.to_owned();
        let status = match step["status"].as_str() {
            Some("done" | "completed") => PlanStatus::Completed,
            Some("in_progress") => PlanStatus::InProgress,
            _ => PlanStatus::Pending,
        };
        Some(PlanItem { text, status })
    });
    EventKind::Plan { items: items.collect() }
}

/// A chamada de uma ferramenta: a do MCP (`call_mcp_tool`) vira `<servidor>.<ferramenta>`, como no Codex.
fn tool_call(info: &Value, name: &str, id: Option<String>) -> EventKind {
    let params = &info["parameters"];
    if name == "call_mcp_tool"
        && let (Some(server), Some(tool)) = (params["ServerName"].as_str(), params["ToolName"].as_str())
    {
        return EventKind::ToolCall { id, name: format!("{server}.{tool}"), input: params["Arguments"].clone(), parent: None };
    }
    EventKind::ToolCall { id, name: name.to_owned(), input: params.clone(), parent: None }
}

/// A imagem que o `read_file` leu. O stream não traz os bytes (conferido só com texto, que volta como um resumo; numa
/// imagem a saída vem vazia): vai o caminho dos parâmetros, para o `Manager` ler o arquivo se ele estiver numa pasta
/// da tarefa.
fn image_read(name: &str, params: &Value) -> Option<crate::model::ToolImage> {
    if !matches!(name, "read_file" | "view_file") {
        return None;
    }
    let path = params["Path"].as_str().or_else(|| params["AbsolutePath"].as_str())?;
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "svg").then(|| crate::model::ToolImage {
        name: String::new(),
        mime: String::new(),
        data: None,
        source_path: Some(path.to_owned()),
    })
}

/// As ações que a CLI negou sem regra (`denied_actions` do `result`), como texto.
fn denied_actions(result: &Value) -> Vec<String> {
    result["denied_actions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| match (a["action"].as_str(), a["display_name"].as_str()) {
            (Some(action), Some(name)) => format!("{action} ({name})"),
            (Some(action), None) => action.to_owned(),
            _ => a.to_string(),
        })
        .collect()
}

/// `None` quando a linha não é de um tipo que o parser lê.
fn parse_agy(v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let mut out = Vec::new();
    match v["event"].as_str() {
        Some("init") => {
            if let Some(id) = str_field(&v["conversation_id"]) {
                out.push(EventKind::SessionStarted { session_id: id, model: None, commands: Vec::new() });
            }
        }
        Some("step_update") => {
            let step = &v["step_update"];
            let index = step["step_index"].as_u64();
            // Passo novo: o texto parcial do anterior não continua neste.
            let new_step = state.step != index;
            if new_step {
                state.step = index;
                state.partial = None;
            }
            let done = step["state"] != "ACTIVE";
            match step["step_type"].as_str() {
                Some("user_input" | "system_message") => {}
                // A resposta chega em pedaços (`text_delta`) e fecha com `state: DONE`, que traz o uso do passo.
                Some("agent_response") => {
                    let partial = state.push_partial(false, step["text_delta"].as_str());
                    if !done {
                        out.extend(partial);
                    } else {
                        let text = state.partial.take().map(|(_, text)| text).unwrap_or_default();
                        if !text.trim().is_empty() {
                            state.last_message = Some(text.trim().to_owned());
                        }
                        push_text(&mut out, Some(&text), false);
                        if let Some(t) = agy_tokens(&step["usage"]) {
                            out.push(EventKind::Context { used: Some(t.input + t.output), window: None });
                        }
                    }
                }
                // Uma ferramenta: `ACTIVE` com os parâmetros, depois `DONE` com `output` ou `ERROR` com `error`. O
                // passo é o id que liga a chamada ao resultado.
                Some("tool") => {
                    let info = &step["tool_info"];
                    let name = step["tool_name"].as_str().or_else(|| info["name"].as_str()).unwrap_or("tool");
                    let id = index.map(|i| format!("step-{i}"));
                    if new_step {
                        out.push(tool_call(info, name, id.clone()));
                        if name == "update_steps" {
                            out.push(plan(&info["parameters"]["steps"]));
                        }
                    }
                    if done {
                        let failed = step["state"] == "ERROR" || !info["error"].is_null();
                        let payload = match info["error"]["message"].as_str() {
                            Some(message) if failed => Value::String(message.to_owned()),
                            _ if failed => info["error"].clone(),
                            _ => info["output"].clone(),
                        };
                        let mut result = tool_result_of(id, &payload, failed, None);
                        // A leitura de uma imagem só traz o caminho: quem grava o evento busca o arquivo.
                        if let EventKind::ToolResult { images, .. } = &mut result && images.is_empty() && !failed {
                            images.extend(image_read(name, &info["parameters"]));
                        }
                        out.push(result);
                    }
                }
                _ => return None,
            }
        }
        Some("result") => {
            let result = &v["result"];
            let status = result["status"].as_str().unwrap_or("SUCCESS");
            // Ação negada sem regra: a CLI encerra o turno ali, e o motivo vira um erro claro no log. O turno só conta
            // como falha pelo `status`: a negação é do agent, como no Claude Code e no Codex.
            let denied = denied_actions(result);
            if !denied.is_empty() {
                out.push(EventKind::Error {
                    message: format!("o Antigravity negou sem ninguém para aprovar: {}", denied.join(", ")),
                });
            }
            let is_error = status != "SUCCESS";
            let response = result["response"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
            let error = result["error"]["message"].as_str().or_else(|| result["error"].as_str()).map(str::to_owned);
            out.push(EventKind::Result {
                text: response.or_else(|| error.filter(|_| is_error)).or_else(|| state.last_message.take()),
                is_error,
                cost_usd: None,
                // O `duration_seconds` do Antigravity é o tempo de relógio desde o 1º turno da conversa (inclui o
                // tempo ocioso entre turnos), não a duração deste turno; o `Runner` mede o tempo real do turno.
                duration_ms: None,
                tokens: agy_tokens(&result["usage"]),
                model: None,
                stop: match status {
                    "SUCCESS" => None,
                    "CANCELLED" | "CANCELED" | "ABORTED" => Some(StopReason::Aborted),
                    _ => Some(StopReason::Error),
                },
                by_model: Vec::new(),
                // O `usage` do `result` é o total da conversa (`num_turns` conta os turnos dela).
                cumulative: Cumulative { cost: false, tokens: true },
            });
        }
        _ => return None,
    }
    Some(out)
}
