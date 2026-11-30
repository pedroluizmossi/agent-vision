//! Extrator do Claude Code (`~/.claude/projects/<projeto>/<sessão>.jsonl` e
//! `<sessão>/subagents/agent-<agentId>.jsonl` + `.meta.json`). Formatos vistos no Claude Code 2.1.33x.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{clip, fnv, infer_pairs, push_capped, text, CommsEvent, CommsSource, StoredEvent};
use crate::model::AgentKind;

/// Estado do Claude entre trechos do mesmo arquivo.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// `SendMessage` chamados que ainda não tiveram resultado (o `msg_id` vem no resultado).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) sends: Vec<PendingSend>,
    /// Mensagens que entraram na fila (`queue-operation enqueue`), pelo hash do envelope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) queued: Vec<(u64, DateTime<Utc>)>,
    /// Teammates criados nesta sessão (agent teams): nome → id da sessão filha (`agentId`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) teammates: Vec<(String, String)>,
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

const TEAMMATE_START: &str = "<teammate-message";
const TEAMMATE_END: &str = "</teammate-message>";

/// Prefixo da chave do resumo que um teammate manda ao ficar ocioso; a resolução mostra só o último.
pub(super) const IDLE_KEY: &str = "idle:";

/// Mensagens de agent teams numa linha do usuário: `<teammate-message teammate_id="delta" …>texto
/// </teammate-message>`, no teammate e no líder (este com um aviso antes). Não têm id: ligam por nome,
/// texto e horário ([`infer`]). O aviso de ociosidade (`idle_notification`) não é mensagem, mas o
/// `result` dele é o resumo do que o teammate fez: vira relatório final (chave `idle:<agentId>`) quando
/// o teammate é conhecido (`teammates`).
fn teammate_messages(content: &Value, at: DateTime<Utc>, teammates: &[(String, String)], out: &mut Vec<CommsEvent>) {
    let texts: Vec<&str> = match content {
        Value::String(s) => vec![s.as_str()],
        Value::Array(parts) => parts.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).collect(),
        _ => Vec::new(),
    };
    for mut rest in texts {
        while let Some(start) = rest.find(TEAMMATE_START) {
            let tag = &rest[start..];
            let (Some(open_end), Some(close)) = (tag.find('>'), tag.find(TEAMMATE_END)) else { break };
            rest = &tag[close + TEAMMATE_END.len()..];
            if open_end > close {
                continue;
            }
            let from = attribute(&tag[..open_end], "teammate_id");
            let body = tag[open_end + 1..close].trim();
            if body.is_empty() {
                continue;
            }
            if body.starts_with('{') && body.contains("\"idle_notification\"") {
                let note: Value = serde_json::from_str(body).unwrap_or(Value::Null);
                let name = text(&note["from"]).or_else(|| from.clone());
                let child = name.as_ref().and_then(|n| teammates.iter().find(|(t, _)| t == n)).map(|(_, id)| id.clone());
                if let (Some(child), Some(result)) = (child, text(&note["result"])) {
                    out.push(CommsEvent::Received {
                        key: Some(format!("{IDLE_KEY}{child}")),
                        from: name,
                        from_session: Some(child),
                        handback: true,
                        body: Some(result),
                        delivered_at: at,
                        read_at: Some(at),
                        delivery: None,
                        encrypted: false,
                    });
                }
                continue;
            }
            out.push(CommsEvent::Received {
                key: None,
                from,
                from_session: None,
                handback: false,
                body: Some(clip(body)),
                delivered_at: at,
                read_at: Some(at),
                delivery: None,
                encrypted: false,
            });
        }
    }
}

/// Valor de `nome="…"` numa tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let start = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let end = tag[start..].find('"')? + start;
    Some(tag[start..end].to_owned()).filter(|v| !v.is_empty())
}

/// Liga, por nome, texto e horário, as mensagens sem chave entre a sessão `me` e a família dela (o pai
/// e os outros filhos dele): do pai para um subagente (`to` é o `agentId`; o filho recebe de
/// `coordinator`) e entre teammates (`to` e `teammate_id` são nomes; `team-lead` é o pai). Os nomes vêm do
/// `agentType` do `.meta.json` de cada filho. Devolve (envios desta sessão → recebimento, recebimentos
/// desta sessão → envio), pelo `seq` do evento desta sessão. Envios em `answered` já ligaram pela chave.
#[allow(clippy::type_complexity)]
pub(super) fn infer(
    source: &impl CommsSource,
    agent: AgentKind,
    me: &str,
    own: &[StoredEvent],
    answered: &HashSet<String>,
) -> anyhow::Result<(HashMap<i64, StoredEvent>, HashMap<i64, StoredEvent>)> {
    let mut out = HashMap::new();
    let mut inn = HashMap::new();
    let pending_sends: Vec<&StoredEvent> = own
        .iter()
        .filter(|e| matches!(&e.event, CommsEvent::Sent { failed: false, key, .. } if key.as_ref().is_none_or(|k| !answered.contains(k))))
        .collect();
    let receives: Vec<&StoredEvent> =
        own.iter().filter(|e| matches!(&e.event, CommsEvent::Received { key: None, handback: false, from: Some(_), .. })).collect();
    if pending_sends.is_empty() && receives.is_empty() {
        return Ok((out, inn));
    }

    let child_of = |events: &[StoredEvent]| {
        events.iter().filter(|e| !super::stale_child_of(events, e)).find_map(|e| match &e.event {
            CommsEvent::ChildOf { parent, agent_type, .. } => Some((parent.clone(), agent_type.clone())),
            _ => None,
        })
    };
    let (parent, my_name) = child_of(own).map_or((None, None), |(p, n)| (Some(p), n));
    let root = parent.clone().unwrap_or_else(|| me.to_owned());
    // Membros da família com o nome; os eventos de cada um ficam guardados para a ligação.
    let mut events: HashMap<String, Vec<StoredEvent>> = HashMap::new();
    let mut members: Vec<(String, Option<String>)> = Vec::new();
    if root != me {
        members.push((root.clone(), None));
    }
    for child in source.child_sessions(agent, &root)?.into_iter().chain(source.child_sessions(agent, me)?) {
        if child == me || members.iter().any(|(id, _)| *id == child) {
            continue;
        }
        let theirs = source.session_events(agent, &child)?;
        let name = child_of(&theirs).and_then(|(_, n)| n);
        events.insert(child.clone(), theirs);
        members.push((child, name));
    }
    let lookup = |name: &str| -> Option<String> {
        if matches!(name, "team-lead" | "coordinator") {
            return (root != me).then(|| root.clone());
        }
        members.iter().find(|(id, n)| id == name || n.as_deref() == Some(name)).map(|(id, _)| id.clone())
    };
    // Como os outros chamam esta sessão: como destino (`to`) e como remetente (`from`).
    let i_am_root = root == me;
    let as_target = |to: &str| to == me || my_name.as_deref() == Some(to) || (i_am_root && to == "team-lead");
    let as_sender = |from: &str| my_name.as_deref() == Some(from) || (i_am_root && matches!(from, "team-lead" | "coordinator"));
    let load = |id: &str| -> anyhow::Result<Vec<StoredEvent>> {
        Ok(match events.get(id) {
            Some(e) => e.clone(),
            None => source.session_events(agent, id)?,
        })
    };

    let mut by_target: HashMap<String, Vec<&StoredEvent>> = HashMap::new();
    for e in pending_sends {
        if let CommsEvent::Sent { to, .. } = &e.event
            && let Some(target) = lookup(to)
        {
            by_target.entry(target).or_default().push(e);
        }
    }
    for (target, sends) in by_target {
        let theirs = load(&target)?;
        let got: Vec<&StoredEvent> = theirs
            .iter()
            .filter(|e| matches!(&e.event, CommsEvent::Received { key: None, from: Some(f), .. } if as_sender(f)))
            .collect();
        for (i, j) in infer_pairs(&sends, &got) {
            out.insert(sends[i].seq, got[j].clone());
        }
    }
    let mut by_sender: HashMap<String, Vec<&StoredEvent>> = HashMap::new();
    for e in receives {
        if let CommsEvent::Received { from: Some(from), .. } = &e.event
            && let Some(sender) = lookup(from)
        {
            by_sender.entry(sender).or_default().push(e);
        }
    }
    for (sender, got) in by_sender {
        let theirs = load(&sender)?;
        let sends: Vec<&StoredEvent> =
            theirs.iter().filter(|e| matches!(&e.event, CommsEvent::Sent { to, failed: false, .. } if as_target(to))).collect();
        for (i, j) in infer_pairs(&sends, &got) {
            inn.insert(got[j].seq, sends[i].clone());
        }
    }
    Ok((out, inn))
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

/// A entrega de subtarefas do av, num prompt do usuário da sessão: num subagente, ou vindo de outro agent
/// (`origin`), o mesmo começo é texto de quem mandou.
pub(super) fn delivery(row: &Value) -> Option<&str> {
    let origin = &row["origin"]["kind"];
    if row["type"] != "user" || row["isSidechain"] == true || row["isMeta"] == true || !(origin.is_null() || origin == "human") {
        return None;
    }
    super::prompt_text(&row["message"]["content"], "text").filter(|text| text.starts_with(super::DELIVERY_PREFIX))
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
                        // Teammate (agent teams): sem `subagent_type`, com o `name` no time.
                        agent_type: text(&input["subagent_type"]).or_else(|| text(&input["name"])),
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
            } else if let Some(prompt) = delivery(row) {
                out.push(super::notice(prompt, at));
            } else if origin["kind"] != "coordinator" {
                teammate_messages(&message["content"], at, &state.teammates, out);
            }
            // O `Agent` devolve o id da sessão filha (`agentId`); o teammate não cita a chamada no `.meta.json`.
            let result = &row["toolUseResult"];
            if let (Some(child), Some(name), Some("teammate_spawned")) = (text(&result["agentId"]), text(&result["name"]), result["status"].as_str()) {
                state.teammates.retain(|(n, _)| *n != name);
                push_capped(&mut state.teammates, (name, child));
            }
            if let (Some(child), Some("teammate_spawned" | "async_launched" | "completed")) = (text(&result["agentId"]), result["status"].as_str()) {
                for part in message["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "tool_result") {
                    if let Some(tool) = text(&part["tool_use_id"]) {
                        out.push(CommsEvent::Bound { key: tool, child: child.clone(), at });
                    }
                }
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
