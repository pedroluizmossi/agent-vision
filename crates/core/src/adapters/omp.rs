//! Oh My Pi.

use super::*;
use crate::model::{Autonomy, CompactTrigger, PlanItem, PlanStatus, StopReason, ToolPatch};

pub(super) struct Omp;

impl Adapter for Omp {
    fn missing_session(&self, line: &str, id: &str) -> bool {
        line == format!(r#"Error: Session "{id}" not found."#)
    }

    /// A extensão só conhece as de orquestração; o resto o modelo lê com `av_tools`.
    fn loads_tool(&self, source: &str, _always_load: bool) -> bool {
        source == "orchestration"
    }

    fn invocation(&self, spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
        omp_invocation(spec, program, turn)
    }

    fn plan_tool(&self, _turn: &Turn) -> Option<&'static str> {
        Some("a ferramenta todo")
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
    // Começo da compactação (o fim vira evento) e fim das tentativas (`auto_retry_start` vira evento).
    "auto_compaction_start",
    "auto_retry_end",
    // Avisos do `--mode rpc`: a fila dela, o custo do conselheiro e o lembrete do plano.
    "queue_update",
    "advisor_cost_changed",
    "todo_reminder",
];


fn omp_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    omp_invocation_for(spec, program, turn, false)
}

/// Sessão viva do Oh My Pi: `--mode rpc` sem `--print`, com o stdin aberto recebendo comandos NDJSON (`prompt`,
/// `abort`).
pub(crate) fn live_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    omp_invocation_for(spec, program, turn, true)
}

fn omp_invocation_for(spec: &TaskSpec, program: PathBuf, turn: &Turn, live: bool) -> Invocation {
    let mut args: Vec<String> = if live {
        ["--mode", "rpc", "--allow-home", "--no-title"].map(String::from).to_vec()
    } else {
        ["--print", "--mode", "json", "--allow-home", "--no-title"].map(String::from).to_vec()
    };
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
    args.extend(spec.shared_dirs.iter().map(|dir| format!("--add-dir={dir}")));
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
        Autonomy::Full => "yolo",
    };
    args.push(format!("--approval-mode={approval}"));
    let (extension, mut env) = turn.orchestration.as_ref().map(mcp_args).unwrap_or_default();
    if spec.autonomy == Autonomy::ReadOnly && !extension.is_empty() {
        env.push((crate::orchestration::OMP_READ_ONLY_ENV.to_owned(), "1".to_owned()));
    }
    args.extend(extension);
    let stdin = if live { String::new() } else { format_prompt(turn) };
    Invocation { program, args, stdin, env }
}

/// Uma pergunta só, num processo à parte sobre a cópia `session`: só leitura, sem extensões e gravando em `dir`.
pub(crate) fn side_invocation(spec: &TaskSpec, program: PathBuf, question: &str, dir: &Path, session: &Path) -> Invocation {
    let turn = Turn { prompt: ops::side_prompt(question), ..Turn::first(spec) };
    let mut inv = omp_invocation(spec, program, &turn);
    inv.args.push(format!("--session-dir={}", dir.display()));
    inv.args.push(format!("--resume={}", session.display()));
    inv
}

/// O que vai na frente de uma mensagem que começa com `/`: o modo print/rpc também despacha slash commands locais, e ela é
/// para o modelo. Quem procura a mensagem na conversa da CLI o desconta (`ops::locate`).
pub(crate) const NOT_COMMAND: &str = "Instrução:\n";

fn format_prompt(turn: &Turn) -> String {
    let prompt = turn.prompt_with_paths(false);
    if prompt.trim_start().starts_with('/') {
        format!("{NOT_COMMAND}{prompt}")
    } else {
        prompt
    }
}

/// Os comandos embutidos que vão ao menu. Os outros mudam a sessão por trás do daemon (`/move`, `/model`), publicam
/// (`/share`) ou só servem à TUI.
const BUILTINS: &[&str] = &["compact", "context", "usage"];

/// Marca o id do `/compact`: a CLI responde que não chamou o agent antes de compactar, e o turno acaba com a compactação.
const COMPACT_PREFIX: &str = "compact-";

/// O pedido da lista de comandos.
pub(crate) fn live_commands_line(id: &str) -> String {
    serde_json::json!({ "id": id, "type": "get_available_commands" }).to_string()
}

/// Os comandos que o daemon oferece. Os de código (`custom` e `extension`) ficam de fora: eles podem abrir um diálogo que
/// ninguém responde, e o turno não acabaria (conferido com o `/review` do 19.8.14).
fn slash_commands(list: &Value) -> Option<Vec<live::SlashCommand>> {
    let offered = |c: &&Value| match c["source"].as_str() {
        Some("builtin") => c["name"].as_str().is_some_and(|n| BUILTINS.contains(&n)),
        Some("skill" | "file" | "mcp_prompt") => true,
        _ => false,
    };
    Some(list.as_array()?.iter().filter(offered).filter_map(|c| {
        let command = live::SlashCommand::named(str_field(&c["name"])?).described(&c["description"]);
        Some(live::SlashCommand { skill: c["source"] == "skill", ..command })
    }).collect())
}

/// Comando `prompt` no stdin do `--mode rpc` do Oh My Pi (uma linha NDJSON, sem `\n`). Só um comando da lista vai com a barra na
/// frente; em só leitura, nem os de arquivo e de MCP.
pub(crate) fn live_turn_message(spec: &TaskSpec, turn: &Turn, id: &str, commands: &[live::SlashCommand]) -> String {
    let command = live::command_of(commands, &turn.prompt).map(|(c, _)| c.name.as_str());
    let command = command.filter(|c| spec.autonomy == Autonomy::Full || BUILTINS.contains(c) || c.starts_with("skill:"));
    let (id, message) = match command {
        Some("compact") => (format!("{COMPACT_PREFIX}{id}"), turn.prompt.trim_start().to_owned()),
        Some(_) => (id.to_owned(), turn.prompt_with_paths(false).trim_start().to_owned()),
        None => (id.to_owned(), format_prompt(turn)),
    };
    serde_json::json!({ "id": id, "type": "prompt", "message": message }).to_string()
}

/// O fim de um turno que não chamou o modelo: o que o comando escreveu é a resposta.
fn local_end(text: Option<String>, stop: Option<StopReason>, state: &mut ParseState) -> Vec<EventKind> {
    state.ended = true;
    let mut events: Vec<EventKind> = text.iter().map(|text| EventKind::Message { text: text.clone() }).collect();
    events.push(EventKind::Result {
        text,
        is_error: stop.is_some(),
        cost_usd: None,
        duration_ms: None,
        tokens: None,
        model: state.model.clone(),
        stop,
        by_model: Vec::new(),
        cumulative: Default::default(),
    });
    events
}

/// Comando `steer`: a mensagem entra no turno em andamento, e a ferramenta que roda passa para o segundo plano. Sem turno,
/// a CLI abre um para ela (conferido com o 19.8.6). A confirmação de leitura não leva o id.
pub(crate) fn live_steer(turn: &Turn, uuid: &str) -> String {
    serde_json::json!({ "id": live::steer_id(uuid), "type": "steer", "message": format_prompt(turn) }).to_string()
}

/// Comando `get_state` no stdin do `--mode rpc` do Oh My Pi (traz `sessionId` e `model`).
pub(crate) fn live_get_state(id: &str) -> String {
    serde_json::json!({ "id": id, "type": "get_state" }).to_string()
}

/// Comando `abort` no stdin do `--mode rpc` do Oh My Pi.
pub(crate) fn live_abort(id: &str) -> String {
    serde_json::json!({ "id": id, "type": "abort" }).to_string()
}

/// O processo vivo serve para o próximo turno se a invocação não mudou (ignorando `--resume=...`, que o processo
/// já tem em memória depois do primeiro turno).
pub(crate) fn live_reconcile(current: &Invocation, next: &Invocation) -> claude::session::Reconcile {
    live::reconcile_effort(AgentKind::Omp, current, next, |args| {
        args.iter().filter(|a| !a.starts_with("--resume=")).map(|a| a.to_string()).collect()
    })
}

/// Comando `set_thinking_level`: vale da próxima chamada ao modelo em diante, também no meio de um turno.
pub(crate) fn live_set_effort(id: &str, effort: &str) -> String {
    serde_json::json!({ "id": id, "type": "set_thinking_level", "level": effort }).to_string()
}

/// Uma linha do stdout do `--mode rpc` do Oh My Pi: trata `ready`, `response` e `prompt_result`, e repassa os
/// eventos do turno ao mesmo parser do `--mode json`.
pub(crate) fn read_live_line(text: &str, state: &mut ParseState) -> claude::session::Line {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return claude::session::Line { events: vec![EventKind::Raw { line: text.to_owned() }], frame: None };
    };
    let frame = |frame| claude::session::Line { events: Vec::new(), frame: Some(frame) };
    match v["type"].as_str() {
        // A mensagem do meio do turno chegou ao modelo; e a CLI ficou sem nada a fazer.
        Some("message_start") if v["message"]["steering"] == true => frame(claude::session::Frame::SteerRead { uuid: None }),
        Some("session_settled") => frame(claude::session::Frame::Settled),
        Some("ready") => claude::session::Line {
            events: Vec::new(),
            frame: Some(claude::session::Frame::Response {
                request_id: "ready".into(),
                outcome: Ok(serde_json::Value::Null),
            }),
        },
        Some("available_commands_update") => {
            state.commands = slash_commands(&v["commands"]);
            claude::session::Line::default()
        }
        Some("thinking_level_changed" | "manual_compaction_start") => claude::session::Line::default(),
        Some("command_output") => {
            if !std::mem::take(&mut state.skip_output) {
                state.output.push_str(v["text"].as_str().unwrap_or_default());
            }
            claude::session::Line::default()
        }
        Some("manual_compaction_end") => {
            let aborted = v["aborted"] == true;
            state.skip_output = !aborted;
            let done = v["result"].is_object();
            let stop = if aborted { Some(StopReason::Aborted) } else { (!done && v["skipped"] != true).then_some(StopReason::Error) };
            let mut events = Vec::new();
            if done {
                events.push(EventKind::Compacted {
                    trigger: Some(CompactTrigger::Manual), before: v["result"]["tokensBefore"].as_u64(), after: None, duration_ms: None,
                });
            }
            events.extend(local_end(str_field(&v["errorMessage"]), stop, state));
            claude::session::Line { events, frame: Some(claude::session::Frame::TurnEnded(claude::session::TurnEnd::default())) }
        }
        Some("response") => {
            if v["command"] == "get_available_commands" && v["success"] == true {
                state.commands = slash_commands(&v["data"]["commands"]);
            }
            if v["command"].as_str() == Some("get_state") && v["success"] == true {
                let mut events = Vec::new();
                if let Some(id) = str_field(&v["data"]["sessionId"]) {
                    let model = str_field(&v["data"]["model"]["id"]);
                    if model.is_some() {
                        state.model = model.clone();
                    }
                    // Vai com o uso da próxima resposta: sozinho, o tamanho da janela não diz nada.
                    state.window = v["data"]["contextUsage"]["contextWindow"].as_u64().or_else(|| v["data"]["model"]["contextWindow"].as_u64());
                    events.push(EventKind::SessionStarted { session_id: id, model, commands: Vec::new(), command_details: Vec::new() });
                }
                return claude::session::Line { events, frame: None };
            }
            if let Some(uuid) = v["id"].as_str().and_then(live::steered) {
                return frame(claude::session::Frame::Steer { uuid, accepted: v["success"] == true });
            }
            if v["command"].as_str() == Some("prompt") {
                if v["success"] == false {
                    state.ended = true;
                    let message = str_field(&v["error"]).unwrap_or_else(|| "o Oh My Pi recusou o prompt".into());
                    return claude::session::Line {
                        events: vec![
                            EventKind::Error { message: message.clone() },
                            EventKind::Result {
                                text: Some(message),
                                is_error: true,
                                cost_usd: None,
                                duration_ms: None,
                                tokens: None,
                                model: state.model.clone(),
                                stop: Some(StopReason::Error),
                                by_model: Vec::new(),
                                cumulative: Default::default(),
                            },
                        ],
                        frame: Some(claude::session::Frame::TurnEnded(claude::session::TurnEnd::default())),
                    };
                }
                state.ended = false;
                let output = std::mem::take(&mut state.output);
                let compacting = v["id"].as_str().is_some_and(|id| id.starts_with(COMPACT_PREFIX));
                if v["data"]["agentInvoked"] == false && !compacting {
                    // As barras do `/context` são texto alinhado.
                    let text = Some(output.trim()).filter(|t| !t.is_empty());
                    let text = text.map(|t| if t.contains("```") { t.to_owned() } else { format!("```\n{t}\n```") });
                    return claude::session::Line {
                        events: local_end(text, None, state),
                        frame: Some(claude::session::Frame::TurnEnded(claude::session::TurnEnd::default())),
                    };
                }
                return claude::session::Line { events: Vec::new(), frame: None };
            }
            if let Some(request_id) = str_field(&v["id"]) {
                let outcome = if v["success"] == true {
                    Ok(v["data"].clone())
                } else {
                    Err(claude::session::ControlError {
                        message: str_field(&v["error"]).unwrap_or_else(|| "o Oh My Pi recusou o controle".into()),
                        code: None,
                    })
                };
                return frame(claude::session::Frame::Response { request_id, outcome });
            }
            claude::session::Line { events: Vec::new(), frame: None }
        }
        Some("prompt_result") => {
            // O `agent_end` costuma chegar antes do `prompt_result`; quando um turno é abortado antes de gerar
            // `agent_end`, o `prompt_result` fecha o turno aqui.
            let status = v["status"].as_str().unwrap_or("");
            if matches!(status, "aborted" | "error") && !std::mem::replace(&mut state.ended, true) {
                let stop = if status == "aborted" { Some(StopReason::Aborted) } else { Some(StopReason::Error) };
                let error = str_field(&v["error"]);
                // Sai em todo fim de turno, usada ou não: o estado segue para o próximo.
                let said = state.last_message.take();
                return claude::session::Line {
                    events: vec![EventKind::Result {
                        text: error.or(said),
                        is_error: true,
                        cost_usd: state.cost.take(),
                        duration_ms: None,
                        tokens: state.tokens.take(),
                        model: state.model.clone(),
                        stop,
                        by_model: Vec::new(),
                        cumulative: Default::default(),
                    }],
                    frame: Some(claude::session::Frame::TurnEnded(claude::session::TurnEnd::default())),
                };
            }
            claude::session::Line { events: Vec::new(), frame: None }
        }
        _ => {
            let mut events = parse_value(AgentKind::Omp, &v, state);
            // Só para o app: o turno desta CLI já fica aberto até o comando acabar, sem o quadro da lista.
            if state.running.omp_line(&v) {
                events.push(EventKind::BackgroundTasks { tasks: state.running.tasks() });
            }
            let ended = events.iter().any(|e| matches!(e, EventKind::Result { .. }));
            state.ended = ended || (state.ended && v["type"] != "agent_start");
            let frame = match v["type"].as_str() {
                _ if ended => Some(claude::session::Frame::TurnEnded(claude::session::TurnEnd::default())),
                Some("agent_start") => Some(claude::session::Frame::Resting(false)),
                // Só falta um comando em segundo plano: a CLI abre outro laço quando ele acabar, e aceita mensagem até lá.
                Some("agent_end") if v["awaitingAsyncWork"] == true => Some(claude::session::Frame::Resting(true)),
                _ => None,
            };
            claude::session::Line { events, frame }
        }
    }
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
                out.push(EventKind::SessionStarted { session_id: id, model: None, commands: Vec::new(), command_details: Vec::new() });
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
        // O resultado de um comando que tinha passado para o segundo plano.
        Some("message_end") if v["message"]["customType"] == "async-result" => {
            for job in v["message"]["details"]["jobs"].as_array().into_iter().flatten().filter_map(|j| j["jobId"].as_str()) {
                state.jobs.remove(job);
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
            // A resposta que falhou vem com o uso zerado: não diz nada do contexto.
            if let Some(used) = message["usage"]["totalTokens"].as_u64().filter(|used| *used > 0) {
                out.push(EventKind::Context { used: Some(used), window: state.window });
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
                    script: None,
                    full_content: None,
                });
            }
        }
        Some("tool_execution_end") => {
            let mut result = tool_result_of(str_field(&v["toolCallId"]), &v["result"], v["isError"] == true, None);
            if let EventKind::ToolResult { patch, is_error: false, .. } = &mut result && v["toolName"] == "edit" {
                *patch = edit_patch(&v["result"]["details"]);
            }
            out.push(result);
            let job = &v["result"]["details"]["async"];
            if job["state"] == "running" && let Some(id) = str_field(&job["jobId"]) {
                state.jobs.insert(id);
            }
            if v["toolName"] == "todo" && v["isError"] != true {
                out.extend(plan(&v["result"]["details"]["phases"]));
            }
        }
        // O provedor falhou e a CLI vai tentar de novo.
        Some("auto_retry_start") => {
            let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
            out.push(EventKind::Retry {
                attempt: number(&v["attempt"]),
                max: number(&v["maxAttempts"]),
                delay_ms: v["delayMs"].as_f64().map(|ms| ms.max(0.0) as u64),
                reason: str_field(&v["errorMessage"]).filter(|r| !r.trim().is_empty()),
            });
        }
        // Sem `result`, a compactação foi cancelada, pulada ou falhou: a conversa segue como estava.
        Some("auto_compaction_end") => {
            if v["result"].is_object() {
                out.push(EventKind::Compacted {
                    trigger: Some(CompactTrigger::Auto), before: v["result"]["tokensBefore"].as_u64(), after: None, duration_ms: None,
                });
            }
        }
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
            // Como no `prompt_result`: sai mesmo quando o texto é o do erro.
            let said = state.last_message.take();
            out.push(EventKind::Result {
                text: error.or(said),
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


/// O diff que o `edit` devolve em `details`: a entrada dele é um patch próprio, de onde o app não tira o que mudou. O de
/// vários arquivos vem somado, sem dizer de qual é cada linha: fica de fora.
pub(crate) fn edit_patch(details: &Value) -> Option<ToolPatch> {
    if details["path"].as_str().is_none() || details["perFileResults"].as_array().is_some_and(|files| files.len() > 1) {
        return None;
    }
    let lines: Vec<String> = details["diff"].as_str()?.lines().map(unnumbered).collect();
    let count = |sign| u32::try_from(lines.iter().filter(|line| line.starts_with(sign)).count()).unwrap_or(u32::MAX);
    Some(ToolPatch { added: count('+'), removed: count('-'), diff: truncate(&lines.join("\n")).0 })
}

/// `-12|texto` → `-texto`: cada linha do diff do Oh My Pi leva o número dela.
fn unnumbered(line: &str) -> String {
    let mut chars = line.chars();
    let Some(sign @ ('+' | '-' | ' ')) = chars.next() else { return line.to_owned() };
    match chars.as_str().split_once('|') {
        Some((number, text)) if number.trim().bytes().all(|b| b.is_ascii_digit()) => format!("{sign}{text}"),
        _ => line.to_owned(),
    }
}

/// O plano da ferramenta `todo`: o resultado traz a lista inteira, em fases. O item abandonado sai.
fn plan(phases: &Value) -> Option<EventKind> {
    let items = phases.as_array()?.iter().flat_map(|phase| phase["tasks"].as_array().into_iter().flatten()).filter_map(|task| {
        let text = task["content"].as_str().map(str::trim).filter(|t| !t.is_empty())?.to_owned();
        let status = match task["status"].as_str() {
            Some("completed") => PlanStatus::Completed,
            Some("in_progress") => PlanStatus::InProgress,
            Some("abandoned") => return None,
            _ => PlanStatus::Pending,
        };
        Some(PlanItem { text, status })
    });
    Some(EventKind::Plan { items: items.collect() })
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

#[cfg(test)]
mod live_protocol_tests {
    use super::*;
    use crate::adapters::claude::session::Frame;

    #[test]
    fn resposta_de_abort_emite_frame_response_e_prompt_recusado_nao_duplica_result() {
        let mut state = ParseState::default();
        let abort_ok = read_live_line(r#"{"id":"av-1","type":"response","command":"abort","success":true}"#, &mut state);
        assert!(matches!(abort_ok.frame, Some(Frame::Response { ref request_id, outcome: Ok(_) }) if request_id == "av-1"));

        let abort_err = read_live_line(r#"{"id":"av-2","type":"response","command":"abort","success":false,"error":"ocupado"}"#, &mut state);
        assert!(matches!(abort_err.frame, Some(Frame::Response { ref request_id, outcome: Err(ref e) }) if request_id == "av-2" && e.message == "ocupado"));

        // Prompt recusado já fecha o turno; um `prompt_result` de erro logo depois não pode emitir segundo `Result`.
        let rejected = read_live_line(r#"{"id":"p-1","type":"response","command":"prompt","success":false,"error":"falhou"}"#, &mut state);
        assert!(rejected.events.iter().any(|e| matches!(e, EventKind::Result { is_error: true, .. })));
        assert!(matches!(rejected.frame, Some(Frame::TurnEnded(_))));

        let followup = read_live_line(r#"{"type":"prompt_result","status":"error","error":"falhou"}"#, &mut state);
        assert!(followup.events.is_empty() && followup.frame.is_none());
    }
}

