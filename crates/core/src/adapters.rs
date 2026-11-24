//! Tradução entre o modelo do orquestrador e cada CLI de agent:
//! como montar a invocação e como normalizar a saída JSONL em [`EventKind`].

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::model::{AgentKind, Autonomy, EventKind, TaskSpec};

/// Limite de caracteres guardado por saída de ferramenta, para não inflar o banco.
const MAX_TOOL_OUTPUT: usize = 4_000;

/// Processo a ser executado. O prompt vai por stdin para não depender de
/// escaping de argumentos (e para prompts que começam com `-`).
#[derive(Debug, Clone)]
pub struct Invocation {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub stdin: String,
}

/// Um turno da conversa: a instrução e, a partir do segundo, a sessão a retomar.
#[derive(Debug, Clone)]
pub struct Turn {
    pub prompt: String,
    pub resume: Option<String>,
}

impl Turn {
    pub fn first(spec: &TaskSpec) -> Self {
        Self {
            prompt: spec.prompt.clone(),
            resume: None,
        }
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
}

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
    match agent {
        AgentKind::ClaudeCode => parse_claude(&value),
        AgentKind::Codex => parse_codex(&value, state),
        AgentKind::Omp => parse_omp(&value, state),
    }
}

// ---------------------------------------------------------------- Claude Code

fn claude_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    let mut args: Vec<String> = ["-p", "--output-format", "stream-json", "--verbose"]
        .map(String::from)
        .to_vec();
    if let Some(session) = &turn.resume {
        args.extend(["--resume".into(), session.clone()]);
    }
    match spec.autonomy {
        Autonomy::ReadOnly => args.extend(["--permission-mode".into(), "plan".into()]),
        Autonomy::Edit => args.extend(["--permission-mode".into(), "acceptEdits".into()]),
        Autonomy::Full => args.push("--dangerously-skip-permissions".into()),
    }
    if let Some(model) = non_empty(&spec.model) {
        args.extend(["--model".into(), model.to_string()]);
    }
    if let Some(role) = non_empty(&spec.role) {
        args.extend(["--append-system-prompt".into(), role_instruction(role)]);
    }
    Invocation {
        program,
        args,
        stdin: turn.prompt.clone(),
    }
}

fn parse_claude(v: &Value) -> Vec<EventKind> {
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
        }),
        // stream_event, rate_limit_event, outros subtipos de system: ruído para o painel.
        _ => {}
    }
    out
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
    if let Some(session) = &turn.resume {
        args.push(session.clone());
    }
    // "-" = ler instruções do stdin.
    args.push("-".into());

    let stdin = match (non_empty(&spec.role), &turn.resume) {
        (Some(role), None) => format!("{}\n\n{}", role_instruction(role), turn.prompt),
        _ => turn.prompt.clone(),
    };
    Invocation {
        program,
        args,
        stdin,
    }
}

fn parse_codex(v: &Value, state: &mut ParseState) -> Vec<EventKind> {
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
            _ => {}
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
            _ => {}
        },
        Some("turn.completed") => out.push(EventKind::Result {
            text: state.last_message.clone(),
            is_error: false,
            cost_usd: None,
            duration_ms: None,
        }),
        Some("turn.failed") => out.push(EventKind::Result {
            text: v["error"]["message"].as_str().map(String::from),
            is_error: true,
            cost_usd: None,
            duration_ms: None,
        }),
        Some("error") => out.push(EventKind::Error {
            message: v["message"].as_str().unwrap_or("erro").to_string(),
        }),
        _ => {}
    }
    out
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
    if let Some(role) = non_empty(&spec.role) {
        args.push(format!("--append-system-prompt={}", role_instruction(role)));
    }
    let approval = match spec.autonomy {
        Autonomy::ReadOnly => {
            args.extend(["--no-extensions".into(), "--tools=read,grep,glob".into()]);
            "always-ask"
        }
        Autonomy::Edit => "write",
        Autonomy::Full => "yolo",
    };
    args.push(format!("--approval-mode={approval}"));
    // O modo print também despacha slash commands locais; a mensagem é para o modelo.
    let stdin = if turn.prompt.trim_start().starts_with('/') {
        format!("Instrução:\n{}", turn.prompt)
    } else {
        turn.prompt.clone()
    };
    Invocation { program, args, stdin }
}

fn parse_omp(v: &Value, state: &mut ParseState) -> Vec<EventKind> {
    let mut out = Vec::new();
    match v["type"].as_str() {
        Some("session") => {
            if let Some(id) = str_field(&v["id"]) {
                out.push(EventKind::SessionStarted { session_id: id, model: None });
            }
        }
        Some("message_end") if v["message"]["role"] == "assistant" => {
            let message = &v["message"];
            if let Some(cost) = message["usage"]["cost"]["total"].as_f64() {
                *state.omp_cost.get_or_insert(0.0) += cost;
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
        Some("agent_end") if v["isTerminal"] != false => {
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
            });
        }
        _ => {}
    }
    out
}

// -------------------------------------------------------------------- helpers

fn str_field(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

fn role_instruction(role: &str) -> String {
    format!(
        "Você foi delegado pelo orquestrador agent-vision para atuar com a função: {role}. \
         Concentre-se nessa função."
    )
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

fn truncate(s: &str) -> String {
    if s.chars().count() <= MAX_TOOL_OUTPUT {
        return s.to_string();
    }
    let cut: String = s.chars().take(MAX_TOOL_OUTPUT).collect();
    format!("{cut}\n… [saída truncada]")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(agent: AgentKind) -> TaskSpec {
        TaskSpec {
            agent,
            prompt: "--faça algo".into(),
            cwd: "/tmp".into(),
            role: Some("revisor".into()),
            model: None,
            autonomy: Autonomy::Edit,
            isolated: false,
        }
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
            r#"{"type":"message_end","message":{"role":"assistant","content":[{"type":"thinking","thinking":"Análise"},{"type":"toolCall","id":"call-1","name":"read","arguments":{"path":"README.md"}}],"usage":{"cost":{"total":0.125}}}}"#,
            r#"{"type":"tool_execution_start","toolCallId":"call-1","toolName":"read","args":{"path":"README.md"}}"#,
            r#"{"type":"tool_execution_end","toolCallId":"call-1","toolName":"read","result":{"content":[{"type":"text","text":"olá"}]},"isError":false}"#,
            r#"{"type":"agent_end","isTerminal":false,"messages":[]}"#,
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"Feito"}}"#,
            r#"{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"Feito"}],"usage":{"cost":{"total":0.25}}}}"#,
            r#"{"type":"agent_end","isTerminal":true,"messages":[{"role":"assistant","stopReason":"stop"}]}"#,
        ];
        let events: Vec<_> = lines.into_iter().flat_map(|line| parse_line(AgentKind::Omp, line, &mut state)).collect();
        assert_eq!(events, vec![
            EventKind::SessionStarted { session_id: "omp-1".into(), model: None },
            EventKind::Thinking { text: "Análise".into() },
            EventKind::ToolCall { id: Some("call-1".into()), name: "read".into(), input: json!({"path":"README.md"}) },
            EventKind::ToolResult { id: Some("call-1".into()), output: "olá".into(), is_error: false },
            EventKind::Message { text: "Feito".into() },
            EventKind::Result { text: Some("Feito".into()), is_error: false, cost_usd: Some(0.375), duration_ms: None },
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
                    duration_ms: Some(1200)
                },
            ]
        );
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
