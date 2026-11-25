//! Extrator do Codex (`~/.codex/sessions/AAAA/MM/DD/rollout-*.jsonl`). Formatos vistos no Codex de
//! 24/11/2026 (ferramentas `collaboration`).
//!
//! - **Subagente:** o pai chama `spawn_agent` (`{task_name, message}`) e registra
//!   `item_completed` `SubAgentActivity` (`started`, `interacted`, `completed`) com o
//!   `agent_thread_id` e o `agent_path` do filho. O filho é um rollout próprio, com
//!   `session_meta.source.subagent.thread_spawn` (`parent_thread_id`, `agent_path`). A chave que liga
//!   as pontas é o thread id do filho.
//! - **Mensagens:** o pai manda com `send_message` (`{target, message}`); quem recebe grava um
//!   `response_item` `agent_message` (`author`, `recipient`, cabeçalho `Message Type`/`Payload`).
//!   O texto do pai para o filho vem cifrado (`gAAAA…`), igual nas duas pontas: a chave da mensagem é
//!   o hash dele (ou do texto, quando legível). A resposta final do filho (`FINAL_ANSWER`) chega no
//!   pai como relatório final (`handback`), com o thread id do filho como chave.
//! - **Endereços:** `author`, `recipient` e `target` são caminhos de agent (`/root`, `/root/eco`);
//!   [`resolve`] troca pelos threads da mesma árvore.
//!
//! `wait_agent` e `list_agents` não são mensagens e ficam de fora.

use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{clip, fnv, push_capped, session, text, CommsEvent, CommsSource, CommsView, ContentState, NodeRef, StoredEvent};
use crate::model::AgentKind;

/// Caminho do agent raiz, quando a sessão não diz o próprio.
const ROOT_PATH: &str = "/root";
/// Começo de um texto cifrado pelo Codex (token Fernet).
const ENCRYPTED_PREFIX: &str = "gAAAA";

/// Estado entre trechos do mesmo arquivo (vai serializado no `ParseState`).
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// Caminho do agent desta sessão (`/root/eco`), do `session_meta`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    me: Option<String>,
    /// `spawn_agent` e `send_message` que ainda não tiveram o `SubAgentActivity` nem o resultado.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    calls: Vec<PendingCall>,
    /// Agents vistos nesta sessão: (caminho, thread id).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    agents: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Tool {
    Spawn,
    Send,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PendingCall {
    call: String,
    tool: Tool,
    /// `task_name` do `spawn_agent` ou `target` do `send_message`, como o modelo escreveu.
    target: Option<String>,
    message: Option<Body>,
    agent_type: Option<String>,
    at: DateTime<Utc>,
}

/// Texto de uma mensagem: a chave que liga as pontas e o conteúdo, quando legível.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Body {
    key: String,
    text: Option<String>,
    encrypted: bool,
}

impl Body {
    fn new(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }
        let encrypted = raw.starts_with(ENCRYPTED_PREFIX) && !raw.contains(char::is_whitespace);
        Some(Self { key: message_key(raw), text: (!encrypted).then(|| clip(raw)), encrypted })
    }
}

/// Chave de uma mensagem: o hash do texto (cifrado ou não), igual em quem manda e em quem recebe.
fn message_key(raw: &str) -> String {
    format!("codex:{:016x}", fnv(raw))
}

/// Sessão a que um subagente pertence, pelo `session_meta.payload` dele: a raiz da conversa
/// (`session_id`), ou o pai direto (`parent_thread_id`). `None` numa sessão comum. O uso do filho
/// soma nela, e ela fica fora da lista de sessões (ver [`crate::sessions::indexable_sessions`]).
pub fn owner(meta: &Value) -> Option<String> {
    let spawn = &meta["source"]["subagent"]["thread_spawn"];
    let parent = text(&spawn["parent_thread_id"])?;
    let id = meta["id"].as_str();
    Some(text(&meta["session_id"]).filter(|root| Some(root.as_str()) != id).unwrap_or(parent))
}

/// Caminho absoluto de um agent: `target` pode vir relativo (`eco`), como o modelo escreve.
fn absolute(state: &State, target: &str) -> String {
    if target.starts_with('/') {
        return target.to_owned();
    }
    let suffix = format!("/{target}");
    if let Some((path, _)) = state.agents.iter().rev().find(|(path, _)| path.ends_with(&suffix)) {
        return path.clone();
    }
    format!("{}/{target}", state.me.as_deref().unwrap_or(ROOT_PATH))
}

fn remember(state: &mut State, path: &str, thread: &str) {
    state.agents.retain(|(p, t)| p != path && t != thread);
    push_capped(&mut state.agents, (path.to_owned(), thread.to_owned()));
}

fn take_call(state: &mut State, call: &str) -> Option<PendingCall> {
    let pos = state.calls.iter().position(|c| c.call == call)?;
    Some(state.calls.remove(pos))
}

/// Emite o que um `spawn_agent` criou: o subagente e o pedido (`NEW_TASK`), que o filho recebe.
fn spawned(call: PendingCall, key: String, path: String, failed: bool, out: &mut Vec<CommsEvent>) {
    let body = call.message;
    out.push(CommsEvent::Spawned {
        key,
        agent_type: call.agent_type,
        label: Some(path.clone()),
        prompt: body.as_ref().and_then(|b| b.text.clone()),
        encrypted: body.as_ref().is_some_and(|b| b.encrypted),
        at: call.at,
    });
    if let Some(body) = body {
        out.push(CommsEvent::Sent { key: Some(body.key), to: path, body: body.text, failed, encrypted: body.encrypted, at: call.at });
    }
}

fn sent(call: PendingCall, path: String, failed: bool, out: &mut Vec<CommsEvent>) {
    let Some(body) = call.message else { return };
    out.push(CommsEvent::Sent { key: Some(body.key), to: path, body: body.text, failed, encrypted: body.encrypted, at: call.at });
}

/// Resultado de ferramenta com erro: um JSON com `error`.
fn failed_output(output: &Value) -> bool {
    let parsed = output.as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()).unwrap_or(Value::Null);
    !parsed["error"].is_null() || !output["error"].is_null()
}

/// Lê uma linha do transcript e acrescenta em `out` o que ela diz sobre comunicação.
pub fn line(row: &Value, at: Option<DateTime<Utc>>, state: &mut State, out: &mut Vec<CommsEvent>) {
    let payload = &row["payload"];
    match (row["type"].as_str(), payload["type"].as_str()) {
        (Some("session_meta"), _) => {
            let spawn = &payload["source"]["subagent"]["thread_spawn"];
            state.me = text(&payload["agent_path"]).or_else(|| text(&spawn["agent_path"]));
            if let (Some(id), Some(parent)) = (text(&payload["id"]), text(&spawn["parent_thread_id"])) {
                out.push(CommsEvent::ChildOf {
                    key: id,
                    parent,
                    agent_type: text(&spawn["agent_role"]).or_else(|| text(&payload["agent_role"])),
                    label: state.me.clone(),
                    at: at.or_else(|| payload["timestamp"].as_str().and_then(|t| t.parse().ok())),
                });
            }
        }
        (Some("response_item"), Some("function_call")) => {
            let Some(at) = at else { return };
            if !matches!(payload["namespace"].as_str(), None | Some("collaboration")) {
                return;
            }
            let tool = match payload["name"].as_str() {
                Some("spawn_agent") => Tool::Spawn,
                Some("send_message") => Tool::Send,
                _ => return,
            };
            let Some(call) = text(&payload["call_id"]) else { return };
            let args = payload["arguments"].as_str().and_then(|a| serde_json::from_str::<Value>(a).ok()).unwrap_or(Value::Null);
            let target = match tool {
                Tool::Spawn => text(&args["task_name"]),
                Tool::Send => text(&args["target"]),
            };
            let agent_type = text(&args["agent_type"]).or_else(|| text(&args["agent_role"]));
            let message = args["message"].as_str().and_then(Body::new);
            push_capped(&mut state.calls, PendingCall { call, tool, target, message, agent_type, at });
        }
        (Some("event_msg"), Some("item_completed")) => {
            let item = &payload["item"];
            if item["type"] != "SubAgentActivity" {
                return;
            }
            let (Some(path), Some(thread)) = (text(&item["agent_path"]), text(&item["agent_thread_id"])) else { return };
            remember(state, &path, &thread);
            let Some(call) = item["id"].as_str().and_then(|c| take_call(state, c)) else { return };
            match call.tool {
                Tool::Spawn => spawned(call, thread, path, false, out),
                Tool::Send => sent(call, path, false, out),
            }
        }
        (Some("response_item"), Some("function_call_output")) => {
            let Some(call) = payload["call_id"].as_str().and_then(|c| take_call(state, c)) else { return };
            let output = &payload["output"];
            let result = output.as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()).unwrap_or(Value::Null);
            let failed = failed_output(output);
            match call.tool {
                Tool::Spawn => {
                    let path = text(&result["task_name"]).map(|p| absolute(state, &p));
                    let thread = path.as_ref().and_then(|p| state.agents.iter().find(|(a, _)| a == p).map(|(_, t)| t.clone()));
                    match (path, thread) {
                        (Some(path), Some(thread)) => spawned(call, thread, path, false, out),
                        // Criou, mas o `SubAgentActivity` com o thread ainda não veio: espera por ele.
                        (Some(path), None) if !failed => push_capped(&mut state.calls, PendingCall { target: Some(path), ..call }),
                        (path, _) => {
                            let path = path.or_else(|| call.target.as_deref().map(|t| absolute(state, t))).unwrap_or_default();
                            let key = format!("call:{}", call.call);
                            spawned(call, key, path, true, out);
                        }
                    }
                }
                Tool::Send => {
                    let path = call.target.as_deref().map(|t| absolute(state, t)).unwrap_or_default();
                    sent(call, path, failed, out);
                }
            }
        }
        (Some("response_item"), Some("agent_message")) => {
            let Some(at) = at else { return };
            let author = text(&payload["author"]);
            if author.is_some() && author == state.me {
                return;
            }
            received(payload, author, at, state, out);
        }
        _ => {}
    }
}

/// Uma mensagem que chegou a esta sessão (`agent_message`).
fn received(payload: &Value, author: Option<String>, at: DateTime<Utc>, state: &State, out: &mut Vec<CommsEvent>) {
    let parts = payload["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    let header: String = parts.iter().filter_map(|p| p["text"].as_str()).collect();
    let cipher = parts.iter().find(|p| p["type"] == "encrypted_content").and_then(|p| p["encrypted_content"].as_str());
    let field = |name: &str| header.lines().find_map(|l| l.strip_prefix(name)).map(str::trim);
    let kind = field("Message Type:");
    // O texto vem depois de `Payload:`; sem o cabeçalho, é o texto inteiro.
    let payload_text = header.split_once("Payload:").map_or(header.as_str(), |(_, rest)| rest).trim();
    let body = match cipher {
        Some(cipher) => Body::new(cipher),
        None => Body::new(payload_text),
    };
    let Some(body) = body else { return };
    let from = author.or_else(|| field("Sender:").map(str::to_owned));
    if kind == Some("FINAL_ANSWER") {
        // Resposta final do subagente para quem o criou.
        let sender = from.as_deref().and_then(|f| state.agents.iter().find(|(p, _)| p == f)).map(|(_, t)| t.clone());
        out.push(CommsEvent::Received {
            key: sender.clone(),
            from,
            from_session: sender,
            handback: true,
            body: body.text,
            delivered_at: at,
            read_at: Some(at),
            delivery: None,
            encrypted: body.encrypted,
        });
        return;
    }
    // Entra no histórico do modelo na mesma linha: chegou e foi lida.
    out.push(CommsEvent::Received {
        key: Some(body.key),
        from,
        from_session: None,
        handback: false,
        body: body.text,
        delivered_at: at,
        read_at: Some(at),
        delivery: None,
        encrypted: body.encrypted,
    });
}

/// Arquivos ao lado do transcript de uma sessão filha. O Codex não tem: o filho diz quem o criou
/// no próprio `session_meta`, lido por [`line`].
pub fn sidecar(_transcript: &Path, _parent: &str) -> Vec<CommsEvent> {
    Vec::new()
}

/// Caminho de agent desta sessão (`/root/eco`), pelo "sou filho de"; a raiz é [`ROOT_PATH`].
fn own_path(own: &[StoredEvent]) -> String {
    own.iter()
        .find_map(|e| match &e.event {
            CommsEvent::ChildOf { label: Some(path), .. } => Some(path.clone()),
            _ => None,
        })
        .unwrap_or_else(|| ROOT_PATH.to_owned())
}

/// Resolução própria do Codex, depois da comum: troca os caminhos de agent (`/root/eco`) pelas
/// sessões da mesma árvore e tira os filhos que o índice achou só pela raiz (um neto aparece no
/// índice com a raiz como pai, porque o uso soma nela).
pub fn resolve(source: &impl CommsSource, id: &str, own: &[StoredEvent], view: &mut CommsView) -> anyhow::Result<()> {
    let agent = AgentKind::Codex;
    let mut children = Vec::with_capacity(view.children.len());
    for link in std::mem::take(&mut view.children) {
        let from_index = link.label.is_none() && link.created_at.is_none() && link.prompt_state == ContentState::Missing;
        if let (true, Some(NodeRef::Session { id: child, .. })) = (from_index, &link.child) {
            let theirs = source.session_events(agent, child)?;
            let other_parent = theirs.iter().any(|e| matches!(&e.event, CommsEvent::ChildOf { parent, .. } if parent != id));
            if other_parent {
                continue;
            }
        }
        children.push(link);
    }
    view.children = children;

    let me = own_path(own);
    let mut addresses: Vec<(String, NodeRef)> = vec![(me.clone(), view.node.clone())];
    for link in &view.children {
        if let (Some(path), Some(child)) = (&link.label, &link.child) {
            addresses.push((path.clone(), child.clone()));
        }
    }
    let parent = view.parents.first().map(|p| p.parent.clone());
    if let (Some((parent_path, _)), Some(parent)) = (me.rsplit_once('/').filter(|(p, _)| !p.is_empty()), &parent) {
        addresses.push((parent_path.to_owned(), parent.clone()));
    }
    // Irmãos (outros filhos do mesmo pai): lidos do pai só se alguma mensagem precisar.
    let unknown = |name: &Option<String>, node: &Option<NodeRef>, addresses: &[(String, NodeRef)]| {
        node.is_none() && name.as_ref().is_some_and(|n| !addresses.iter().any(|(p, _)| p == n))
    };
    if let Some(NodeRef::Session { id: parent_id, .. }) = &parent
        && view.messages.iter().any(|m| unknown(&m.to_name, &m.to, &addresses) || unknown(&m.from_name, &m.from, &addresses))
    {
        for e in source.session_events(agent, parent_id)? {
            if let CommsEvent::Spawned { key, label: Some(path), .. } = &e.event
                && !key.starts_with("call:")
            {
                addresses.push((path.clone(), session(agent, key)));
            }
        }
    }
    let lookup = |name: &Option<String>| name.as_ref().and_then(|n| addresses.iter().find(|(p, _)| p == n)).map(|(_, node)| node.clone());
    for m in &mut view.messages {
        if m.to.is_none() {
            m.to = lookup(&m.to_name);
        }
        if m.from.is_none() {
            m.from = lookup(&m.from_name);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comms::{session_view, Confidence, MessageStatus};

    // Rollouts reais do Codex (24/11/2026), reduzidos aos campos que o av lê; textos cifrados trocados.
    const PARENT: &str = include_str!("fixtures/codex-pai.jsonl");
    const CHILD: &str = include_str!("fixtures/codex-filho.jsonl");
    const PARENT_ID: &str = "01a21076-9ab5-7db0-8aff-5dcd19ff0160";
    const CHILD_ID: &str = "01a21076-ab68-7670-8fa2-870c40786df5";

    fn extract(text: &str, state: &mut State) -> Vec<CommsEvent> {
        let mut out = Vec::new();
        for l in text.lines() {
            let row: Value = serde_json::from_str(l).unwrap();
            let at = row["timestamp"].as_str().and_then(|t| t.parse().ok());
            line(&row, at, state, &mut out);
        }
        out
    }

    fn node(id: &str) -> Option<NodeRef> {
        Some(NodeRef::Session { agent: AgentKind::Codex, id: id.into() })
    }

    #[test]
    fn codex_pai_cria_o_subagente_e_recebe_a_resposta_final() {
        let mut state = State::default();
        let out = extract(PARENT, &mut state);
        let [spawn, new_task, answer, follow_up] = &out[..] else { panic!("{out:#?}") };
        assert!(matches!(spawn, CommsEvent::Spawned { key, label: Some(l), prompt: None, encrypted: true, .. } if key == CHILD_ID && l == "/root/eco"));
        assert!(matches!(new_task, CommsEvent::Sent { key: Some(_), to, body: None, encrypted: true, failed: false, .. } if to == "/root/eco"));
        assert!(matches!(answer, CommsEvent::Received { key: Some(k), from_session: Some(s), handback: true, body: Some(b), encrypted: false, .. }
            if k == CHILD_ID && s == CHILD_ID && b == "PRONTO-1"));
        // `send_message` com `target` relativo: o caminho vem do `SubAgentActivity interacted`.
        assert!(matches!(follow_up, CommsEvent::Sent { to, encrypted: true, .. } if to == "/root/eco"));
        assert!(state.calls.is_empty());
    }

    #[test]
    fn codex_filho_diz_quem_o_criou_e_recebe_o_pedido_cifrado() {
        let out = extract(CHILD, &mut State::default());
        let [child_of, got] = &out[..] else { panic!("{out:#?}") };
        assert!(matches!(child_of, CommsEvent::ChildOf { key, parent, label: Some(l), .. } if key == CHILD_ID && parent == PARENT_ID && l == "/root/eco"));
        assert!(matches!(got, CommsEvent::Received { key: Some(_), from: Some(f), body: None, encrypted: true, handback: false, .. } if f == "/root"));
        // O pedido cifrado tem a mesma chave nas duas pontas.
        let parent = extract(PARENT, &mut State::default());
        assert_eq!(parent[1].key(), got.key());
    }

    #[test]
    fn codex_spawn_com_resultado_antes_do_thread_espera_o_subagent_activity() {
        let lines = [
            r#"{"timestamp":"2026-11-25T02:09:02.293Z","type":"response_item","payload":{"type":"function_call","name":"spawn_agent","namespace":"collaboration","arguments":"{\"task_name\":\"eco\",\"message\":\"Diga oi.\"}","call_id":"c1"}}"#,
            r#"{"timestamp":"2026-11-25T02:09:02.300Z","type":"response_item","payload":{"type":"function_call_output","call_id":"c1","output":"{\"task_name\":\"/root/eco\"}"}}"#,
        ];
        let mut state = State::default();
        assert!(extract(&lines.join("\n"), &mut state).is_empty());
        // O estado vai para o banco entre um trecho e o outro.
        let mut state: State = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        let started = r#"{"timestamp":"2026-11-25T02:09:02.400Z","type":"event_msg","payload":{"type":"item_completed","item":{"type":"SubAgentActivity","id":"c1","kind":"started","agent_thread_id":"t-eco","agent_path":"/root/eco"}}}"#;
        let out = extract(started, &mut state);
        assert!(matches!(&out[0], CommsEvent::Spawned { key, prompt: Some(p), encrypted: false, .. } if key == "t-eco" && p == "Diga oi."));
    }

    #[test]
    fn codex_ignora_ferramentas_que_nao_sao_mensagens() {
        let lines = [
            r#"{"timestamp":"2026-11-25T02:09:03Z","type":"response_item","payload":{"type":"function_call","name":"wait_agent","namespace":"collaboration","arguments":"{\"timeout_ms\":30000}","call_id":"w"}}"#,
            r#"{"timestamp":"2026-11-25T02:09:03Z","type":"response_item","payload":{"type":"function_call","name":"send_message_to_user_async","arguments":"{\"message\":\"oi\"}","call_id":"u"}}"#,
            r#"{"timestamp":"2026-11-25T02:09:03Z","type":"response_item","payload":{"type":"function_call","name":"send_message","namespace":"mcp__outro","arguments":"{\"target\":\"x\",\"message\":\"oi\"}","call_id":"m"}}"#,
            r#"{"timestamp":"2026-11-25T02:09:04Z","type":"response_item","payload":{"type":"function_call_output","call_id":"w","output":"{}"}}"#,
        ];
        let mut state = State::default();
        assert!(extract(&lines.join("\n"), &mut state).is_empty());
        assert!(state.calls.is_empty());
    }

    #[test]
    fn subagente_do_codex_pertence_a_raiz() {
        let meta = |rest: &str| serde_json::from_str::<Value>(&format!(r#"{{"id":"neto",{rest}}}"#)).unwrap();
        let spawn = r#""source":{"subagent":{"thread_spawn":{"parent_thread_id":"filho","depth":2}}}"#;
        assert_eq!(owner(&meta(&format!(r#""session_id":"raiz",{spawn}"#))).as_deref(), Some("raiz"));
        assert_eq!(owner(&meta(spawn)).as_deref(), Some("filho"));
        assert_eq!(owner(&meta(r#""session_id":"neto","source":"exec""#)), None);
    }

    /// Pasta `~/.codex` falsa com os dois rollouts no projeto `/av-comms/codex`.
    fn codex_home() -> (std::path::PathBuf, crate::sessions::Homes) {
        let root = std::env::temp_dir().join(format!("av-comms-codex-{}", uuid::Uuid::new_v4()));
        let day = root.join("codex/sessions/2026/11/24");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(day.join(format!("rollout-2026-11-24T23-08-58-{PARENT_ID}.jsonl")), PARENT).unwrap();
        std::fs::write(day.join(format!("rollout-2026-11-24T23-09-02-{CHILD_ID}.jsonl")), CHILD).unwrap();
        let homes = crate::sessions::Homes { claude: root.join("claude"), codex: root.join("codex"), omp: root.join("omp") };
        (root, homes)
    }

    #[test]
    fn scan_do_codex_liga_pai_e_filho_e_soma_o_uso_no_pai() {
        let (root, homes) = codex_home();
        let projects = vec!["/av-comms/codex".to_owned()];
        // A lista de sessões não mostra o subagente; o indexador lê os dois.
        let list = serde_json::to_value(crate::sessions::SessionReader::new(Some(homes.clone())).list(projects.clone())).unwrap();
        let ids: Vec<&str> = list["sessions"].as_array().unwrap().iter().filter_map(|s| s["id"].as_str()).collect();
        assert_eq!(ids, [PARENT_ID]);
        let store = crate::Store::in_memory().unwrap();
        let (report, _, _) = crate::session_stats::scan(&store, &homes, projects, &Default::default()).unwrap();
        assert_eq!(report.files, 2);
        assert_eq!(store.session_file(AgentKind::Codex, CHILD_ID).unwrap().unwrap().parent.as_deref(), Some(PARENT_ID));

        let pai = session_view(&store, AgentKind::Codex, PARENT_ID).unwrap();
        let [child] = &pai.children[..] else { panic!("{:?}", pai.children) };
        assert_eq!((child.child.clone(), child.confidence, child.label.as_deref()), (node(CHILD_ID), Confidence::Exact, Some("/root/eco")));
        assert_eq!(child.prompt_state, ContentState::Encrypted);
        let [new_task, answer, follow_up] = &pai.messages[..] else { panic!("{:#?}", pai.messages) };
        assert_eq!((new_task.to.clone(), new_task.content, new_task.status, new_task.confidence), (node(CHILD_ID), ContentState::Encrypted, MessageStatus::Read, Confidence::Exact));
        assert!(answer.handback);
        assert_eq!((answer.from.clone(), answer.body.as_deref(), answer.content), (node(CHILD_ID), Some("PRONTO-1"), ContentState::Text));
        // O segundo `send_message` nunca chegou: fica só enviado, mas já sabe para quem.
        assert_eq!((follow_up.status, follow_up.delivered_at, follow_up.to.clone()), (MessageStatus::Sent, None, node(CHILD_ID)));

        let filho = session_view(&store, AgentKind::Codex, CHILD_ID).unwrap();
        assert_eq!((filho.parents[0].parent.clone(), filho.parents[0].prompt_state), (node(PARENT_ID).unwrap(), ContentState::Encrypted));
        let [got, final_answer] = &filho.messages[..] else { panic!("{:#?}", filho.messages) };
        assert_eq!((got.id.as_str(), got.from.clone(), got.confidence), (new_task.id.as_str(), node(PARENT_ID), Confidence::Exact));
        assert_eq!(final_answer, answer);

        // O uso do filho soma no pai, sem contar como outra sessão.
        let stats = store.session_stat_rows(Some((AgentKind::Codex, PARENT_ID))).unwrap();
        assert_eq!(stats.iter().map(|r| r.tokens.input).sum::<u64>(), 3000);
        let usage = store.session_usage("2026-11-24T00:00:00Z".parse().unwrap(), 0).unwrap();
        assert_eq!(usage.iter().map(|r| r.sessions).sum::<u64>(), 1, "{usage:?}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn neto_listado_pela_raiz_fica_so_com_o_pai_direto() {
        use crate::comms::{AgentLink, LinkKind};
        // O índice dá a raiz como pai do neto (o uso soma nela); o "sou filho de" dele aponta o filho.
        struct Db(Vec<StoredEvent>);
        impl CommsSource for Db {
            fn session_events(&self, _: AgentKind, s: &str) -> anyhow::Result<Vec<StoredEvent>> {
                Ok(self.0.iter().filter(|e| e.session == s).cloned().collect())
            }
            fn events_by_key(&self, _: AgentKind, _: &str, _: &[String]) -> anyhow::Result<Vec<StoredEvent>> {
                Ok(Vec::new())
            }
            fn child_sessions(&self, _: AgentKind, _: &str) -> anyhow::Result<Vec<String>> {
                Ok(Vec::new())
            }
        }
        let child_of = CommsEvent::ChildOf { key: "neto".into(), parent: "filho".into(), agent_type: None, label: Some("/root/a/b".into()), at: None };
        let db = Db(vec![StoredEvent { agent: AgentKind::Codex, session: "neto".into(), seq: 1, event: child_of }]);
        let from_index = AgentLink {
            parent: node("raiz").unwrap(),
            child: node("neto"),
            kind: LinkKind::Subagent,
            confidence: Confidence::Exact,
            label: None,
            agent_type: None,
            prompt: None,
            prompt_state: ContentState::Missing,
            created_at: None,
        };
        let mut view = CommsView { node: node("raiz").unwrap(), parents: Vec::new(), children: vec![from_index], messages: Vec::new() };
        resolve(&db, "raiz", &[], &mut view).unwrap();
        assert!(view.children.is_empty());
    }
}
