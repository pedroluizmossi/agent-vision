//! Extrator do Claude Code (`~/.claude/projects/<projeto>/<sessão>.jsonl` e
//! `<sessão>/subagents/agent-<agentId>.jsonl` + `.meta.json`). Formatos vistos no Claude Code 2.1.33x.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{clip, fnv, push_capped, text, CommsEvent};

/// Estado do Claude entre trechos do mesmo arquivo.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// `SendMessage` chamados que ainda não tiveram resultado (o `msg_id` vem no resultado).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) sends: Vec<PendingSend>,
    /// Mensagens que entraram na fila (`queue-operation enqueue`), pelo hash do envelope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) queued: Vec<(u64, DateTime<Utc>)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct PendingSend {
    tool: String,
    to: String,
    body: Option<String>,
    at: DateTime<Utc>,
}

const ENVELOPE_START: &str = "<cross-session-message";
const ENVELOPE_END: &str = "</cross-session-message>";

/// O envelope `<cross-session-message …>…</cross-session-message>` de um texto, que é igual na fila
/// e na linha que entrega a mensagem (esta às vezes traz um aviso antes).
fn envelope(text: &str) -> Option<&str> {
    let start = text.find(ENVELOPE_START)?;
    let end = text.rfind(ENVELOPE_END)? + ENVELOPE_END.len();
    (end > start).then(|| &text[start..end])
}

/// Quando uma mensagem entrou na fila, pelo envelope; tira da lista o que achou.
fn queued_at(state: &mut State, text: Option<&str>) -> Option<DateTime<Utc>> {
    let hash = fnv(envelope(text?)?);
    let pos = state.queued.iter().position(|(h, _)| *h == hash)?;
    Some(state.queued.remove(pos).1)
}

/// O resultado de um `SendMessage`: o `toolUseResult` da linha ou o JSON do texto.
fn send_result(row: &Value, part: &Value) -> Value {
    if row["toolUseResult"].is_object() {
        return row["toolUseResult"].clone();
    }
    let texts: Vec<&str> = match &part["content"] {
        Value::String(s) => vec![s.as_str()],
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect(),
        _ => Vec::new(),
    };
    texts.into_iter().find_map(|t| serde_json::from_str::<Value>(t).ok().filter(Value::is_object)).unwrap_or(Value::Null)
}

/// Cabeçalho que o Claude Code põe antes de uma mensagem do pai para um subagente.
const COORDINATOR_HEADER: &str = "The coordinator sent a message";

/// Mensagem de outra sessão (`origin.kind == "peer"`): entre sessões, com `msg_id`, ou o relatório
/// final de um subagente assíncrono (`handback`), que vem do filho (`senderTaskId`). O relatório usa
/// o id do filho como chave, para a sessão dele achar o que entregou.
fn peer(origin: &Value, delivered_at: DateTime<Utc>, read_at: Option<DateTime<Utc>>, delivery: Option<String>) -> CommsEvent {
    let handback = origin["handback"] == true;
    let sender = text(&origin["senderTaskId"]).or_else(|| text(&origin["from"]));
    CommsEvent::Received {
        key: if handback { sender.clone() } else { text(&origin["msg_id"]) },
        from: text(&origin["name"]),
        from_session: if handback { sender } else { None },
        handback,
        body: if handback { text(&origin["handbackReportText"]) } else { None }.or_else(|| text(&origin["body"])),
        delivered_at,
        read_at,
        delivery,
        encrypted: false,
    }
}

/// Lê uma linha do Claude Code e acrescenta em `out` o que ela diz sobre comunicação.
pub fn line(row: &Value, at: Option<DateTime<Utc>>, state: &mut State, out: &mut Vec<CommsEvent>) {
    let Some(at) = at else { return };
    let message = &row["message"];
    match row["type"].as_str() {
        Some("assistant") => {
            for part in message["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "tool_use") {
                let (Some(id), input) = (part["id"].as_str(), &part["input"]) else { continue };
                match part["name"].as_str() {
                    // `Task` é o nome antigo da ferramenta de subagente.
                    Some("Agent" | "Task") => out.push(CommsEvent::Spawned {
                        key: id.to_owned(),
                        agent_type: text(&input["subagent_type"]),
                        label: text(&input["description"]),
                        prompt: text(&input["prompt"]),
                        encrypted: false,
                        at,
                    }),
                    Some("SendMessage") => {
                        let Some(to) = text(&input["to"]) else { continue };
                        let body = text(&input["message"]).or_else(|| text(&input["content"]));
                        push_capped(&mut state.sends, PendingSend { tool: id.to_owned(), to, body, at });
                    }
                    _ => {}
                }
            }
        }
        Some("user") => {
            let origin = &row["origin"];
            if origin["kind"] == "coordinator" {
                // Mensagem do pai para este subagente (`SendMessage` com o `agentId`): sem id, liga
                // por texto e horário na resolução.
                let content = message["content"].as_str().unwrap_or_default();
                let body = match content.split_once('\n') {
                    Some((head, rest)) if head.starts_with(COORDINATOR_HEADER) => rest,
                    _ => content,
                };
                out.push(CommsEvent::Received {
                    key: None,
                    from: Some("coordinator".into()),
                    from_session: None,
                    handback: false,
                    body: Some(body.trim()).filter(|b| !b.is_empty()).map(clip),
                    delivered_at: at,
                    read_at: Some(at),
                    delivery: None,
                    encrypted: false,
                });
            }
            if origin["kind"] == "peer" {
                let delivered = queued_at(state, message["content"].as_str()).unwrap_or(at);
                // Chegou como prompt de um turno novo: o modelo lê nesta mesma linha.
                out.push(peer(origin, delivered, Some(at), None));
            }
            for part in message["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "tool_result") {
                let Some(tool) = part["tool_use_id"].as_str() else { continue };
                let Some(pos) = state.sends.iter().position(|s| s.tool == tool) else { continue };
                let send = state.sends.remove(pos);
                let result = send_result(row, part);
                let key = result["msg_id"].as_str().map(str::to_owned);
                // Para um subagente não há `msg_id`: o resultado só confirma (`success`, `resumedAgentId`).
                let failed = part["is_error"] == true || (key.is_none() && result["success"] != true);
                out.push(CommsEvent::Sent { key, to: send.to, body: send.body, failed, encrypted: false, at: send.at });
            }
        }
        Some("attachment") => {
            let attachment = &row["attachment"];
            let origin = &attachment["origin"];
            if attachment["type"] == "queued_command" && origin["kind"] == "peer" {
                let delivered = queued_at(state, attachment["prompt"].as_str()).unwrap_or(at);
                out.push(peer(origin, delivered, None, text(&attachment["delivery_id"])));
            }
        }
        Some("queue-operation") => match row["operation"].as_str() {
            Some("enqueue") => {
                if let Some(env) = row["content"].as_str().and_then(envelope) {
                    push_capped(&mut state.queued, (fnv(env), at));
                }
            }
            Some("remove") => {
                if let Some(delivery) = text(&row["deliveryId"]) {
                    out.push(CommsEvent::Read { delivery, at });
                }
            }
            _ => {}
        },
        _ => {}
    }
}

/// Lê o `agent-<id>.meta.json` ao lado do transcript de um subagente do Claude Code e devolve o
/// "sou filho de" com a chamada que o criou (`toolUseId`). Sem o arquivo, a ligação fica só pelo
/// caminho (chave `path:<pai>`).
pub fn sidecar(transcript: &std::path::Path, parent: &str) -> CommsEvent {
    let meta: Value = std::fs::read_to_string(transcript.with_extension("meta.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    CommsEvent::ChildOf {
        key: meta["toolUseId"].as_str().map_or_else(|| format!("path:{parent}"), str::to_owned),
        parent: parent.to_owned(),
        agent_type: text(&meta["agentType"]),
        label: text(&meta["description"]),
        at: None,
    }
}
