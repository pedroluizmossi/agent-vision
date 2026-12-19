//! Oh My Pi.

use super::*;
use crate::model::{Autonomy, StopReason};

pub(super) struct Omp;

impl Adapter for Omp {
    fn missing_session(&self, line: &str, id: &str) -> bool {
        line == format!(r#"Error: Session "{id}" not found."#)
    }

    fn invocation(&self, spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
        omp_invocation(spec, program, turn)
    }

    fn parse(&self, v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
        parse_omp(v, state)
    }

    fn ignored(&self) -> &'static [&'static str] {
        OMP_IGNORED
    }

    fn interactive_tools(&self, o: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
        mcp_args(o)
    }

    fn always_list_price(&self) -> bool {
        true
    }
}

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
    if let Some(persona) = persona(spec, turn) {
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
        // `ask` é só do Claude Code e é recusado no envio (ADR 0028); se chegar, não passa de `edit`.
        Autonomy::Edit | Autonomy::Ask => "write",
        Autonomy::Full => "yolo",
    };
    args.push(format!("--approval-mode={approval}"));
    let (extension, env) = turn.orchestration.as_ref().map(mcp_args).unwrap_or_default();
    args.extend(extension);
    // O modo print também despacha slash commands locais; a mensagem é para o modelo.
    let prompt = turn.prompt_with_paths(false);
    let stdin = if prompt.trim_start().starts_with('/') {
        format!("Instrução:\n{prompt}")
    } else {
        prompt
    };
    Invocation { program, args, stdin, env }
}

/// As ferramentas da tarefa no Oh My Pi, que não aceita MCP por execução: a extensão, com o endereço e o token
/// no ambiente. Sem a extensão, nada.
fn mcp_args(o: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
    let Some(extension) = &o.omp_extension else { return Default::default() };
    let mut env = vec![(crate::orchestration::OMP_URL_ENV.to_owned(), o.url.clone())];
    if o.delegate {
        env.push((crate::orchestration::OMP_DELEGATE_ENV.to_owned(), "1".to_owned()));
    }
    env.push(token_env(o));
    (vec![format!("--extension={}", extension.display())], env)
}

/// `None` quando a linha não é de um tipo que o parser lê.
fn parse_omp(v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>> {
    let mut out = Vec::new();
    match v["type"].as_str() {
        Some("session") => {
            if let Some(id) = str_field(&v["id"]) {
                out.push(EventKind::SessionStarted { session_id: id, model: None, commands: Vec::new() });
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
                state.model = Some(model.to_owned());
            }
            if let Some(cost) = message["usage"]["cost"]["total"].as_f64() {
                *state.cost.get_or_insert(0.0) += cost;
            }
            if let Some(used) = message["usage"]["totalTokens"].as_u64() {
                out.push(EventKind::Context { used: Some(used), window: None });
            }
            if let Some(turn) = omp_tokens(&message["usage"]) {
                let sum = state.tokens.get_or_insert_with(Default::default);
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
                    parent: None,
                });
            }
        }
        Some("tool_execution_end") => out.push(tool_result_of(str_field(&v["toolCallId"]), &v["result"], v["isError"] == true, None)),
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
                cost_usd: state.cost.take(),
                duration_ms: None,
                tokens: state.tokens.take(),
                model: state.model.clone(),
                stop: message.and_then(|m| match m["stopReason"].as_str() {
                    Some("aborted") => Some(StopReason::Aborted),
                    Some("error") => Some(StopReason::Error),
                    _ => None,
                }),
                by_model: Vec::new(),
                cumulative: Default::default(),
            });
        }
        _ => return None,
    }
    Some(out)
}


/// `usage` de uma mensagem do Oh My Pi. Como no Claude, a entrada inclui a lida e a gravada no cache.
fn omp_tokens(usage: &serde_json::Value) -> Option<TokenUsage> {
    let input = usage["input"].as_u64()?;
    Some(TokenUsage {
        input: input + usage["cacheRead"].as_u64().unwrap_or(0) + usage["cacheWrite"].as_u64().unwrap_or(0),
        output: usage["output"].as_u64().unwrap_or(0),
        cached: usage["cacheRead"].as_u64().unwrap_or(0),
        cache_write: usage["cacheWrite"].as_u64().unwrap_or(0),
    })
}

