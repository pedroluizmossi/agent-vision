//! Extrator do Oh My Pi (`~/.omp/agent/sessions/<projeto>/<ts>_<id>.jsonl`). Formatos vistos no
//! Oh My Pi 18.18 e 19.1.
//!
//! As sessões filhas ficam numa pasta com o nome do arquivo do pai sem `.jsonl`:
//! `<pasta-do-pai>/<nome>.jsonl` (com um `<nome>.md` ao lado), e os netos em `<nome>/<nome>.<filho>.jsonl`.
//! O nome é o id que o pai usa: `tasks[].name` da ferramenta `task` (com o prefixo do pai quando
//! ele também é filho) ou `name` do `vibe_spawn`. A ligação com o pai é pelo caminho, então é exata:
//! a chave dos dois lados é `<id do pai>/<nome>` (workers do `vibe_spawn` levam o prefixo
//! [`WORKER`] no "criei", para a resolução saber o tipo da ligação).
//!
//! Mensagens, todas sem id que ligue as pontas (a resolução liga por texto e horário):
//! - `vibe_send {session, message}` no pai; no worker, chega como mensagem comum do usuário;
//! - `write` com `path: "agent://<nome>"` (IRC entre a sessão principal, `Main`, e os subagentes do
//!   `task`, ou entre irmãos); chega como `custom_message` `irc:incoming` ou, do pai para o filho,
//!   como mensagem do usuário com `<irc from="parent" agent="…">` (e `parentIrc` nas versões novas);
//! - o relatório final de um subagente do `task` chega ao pai num `custom_message` `async-result`.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    clip, content_state, handback_message, infer_pairs, push_capped, session, status, text, CommsEvent, CommsSource, CommsView,
    Confidence, LinkKind, NodeRef, StoredEvent,
};
use crate::model::AgentKind;
use crate::sessions::IndexableSession;

const AGENT: AgentKind = AgentKind::Omp;
/// Prefixo da chave do "criei" de um worker (`vibe_spawn`).
const WORKER: &str = "worker:";
/// Nome que o Oh My Pi dá à sessão principal nas mensagens entre agents.
const MAIN: &str = "Main";
/// Profundidade máxima de sessões filhas lidas (filhos, netos…).
const MAX_DEPTH: usize = 4;

/// Estado do Oh My Pi entre trechos do mesmo arquivo.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// Id desta sessão (cabeçalho), que entra na chave dos filhos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<String>,
    /// Sessão filha: o cabeçalho aponta o arquivo do pai (`parentSession` termina em `.jsonl`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    child: bool,
    /// Já passou a primeira mensagem do usuário (num filho, é o pedido de quem o criou).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    prompted: bool,
    /// Chamadas de ferramenta que ainda não tiveram resultado.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    calls: Vec<PendingCall>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PendingCall {
    id: String,
    call: Call,
    at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
enum Call {
    Task { tasks: Vec<TaskItem> },
    Spawn { name: Option<String>, cli: Option<String>, prompt: Option<String> },
    Send { to: String, body: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct TaskItem {
    name: Option<String>,
    agent: Option<String>,
    task: Option<String>,
}

/// Texto de um `content` (string ou partes `text`).
fn content_text(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => {
            let texts: Vec<&str> = parts.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).collect();
            (!texts.is_empty()).then(|| texts.join("\n"))
        }
        _ => None,
    }
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let start = tag.find(&key)? + key.len();
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end]).filter(|v| !v.is_empty()).map(str::to_owned)
}

/// Mensagem `<irc from="…" agent="…">texto</irc>`: o nome de quem mandou e o texto.
fn irc(content: &str) -> Option<(Option<String>, Option<String>)> {
    let start = content.find("<irc from=")?;
    let (tag, body) = content[start..].split_once('>')?;
    let body = body.rsplit_once("</irc>").map_or(body, |(b, _)| b).trim();
    let from = attr(tag, "agent").or_else(|| attr(tag, "from"));
    Some((from, Some(body).filter(|b| !b.is_empty()).map(clip)))
}

/// O texto do relatório de `id` num `async-result`: o `<output>` de um `<task-result>` (subagente do
/// `task`) ou a `<response …>` de um `<vibe-turn>` (turno de um worker).
fn task_output(content: &str, id: &str) -> Option<String> {
    let (start, open, close) = match content.find(&format!("<task-result id=\"{id}\"")) {
        Some(start) => (start, "<output", "</output>"),
        None => (content.find(&format!("<vibe-turn session=\"{id}\""))?, "<response", "</response>"),
    };
    let body = content[start..].split_once(open)?.1.split_once('>')?.1;
    let end = body.find(close).unwrap_or(body.len());
    Some(body[..end].trim()).filter(|b| !b.is_empty()).map(clip)
}

fn received(from: Option<String>, body: Option<String>, at: DateTime<Utc>) -> CommsEvent {
    CommsEvent::Received {
        key: None,
        from,
        from_session: None,
        handback: false,
        body,
        delivered_at: at,
        // Entra no contexto do modelo na mesma linha.
        read_at: Some(at),
        delivery: None,
        encrypted: false,
    }
}

/// No cabeçalho da sessão, se ela é filha: aponta o arquivo do pai.
pub(super) fn child_header(row: &Value) -> Option<bool> {
    (row["type"] == "session").then(|| row["parentSession"].as_str().is_some_and(|p| p.ends_with(".jsonl")))
}

/// O prompt da mensagem, se é uma entrega de subtarefas do av. Num filho (`child`) quem escreve é quem o criou:
/// o começo da entrega não muda o remetente.
pub(super) fn delivery(message: &Value, child: bool) -> Option<String> {
    if child || message["role"] != "user" || message["parentIrc"].is_object() {
        return None;
    }
    content_text(&message["content"]).filter(|text| text.starts_with(super::DELIVERY_PREFIX))
}

/// Lê uma linha do Oh My Pi e acrescenta em `out` o que ela diz sobre comunicação.
pub fn line(row: &Value, at: Option<DateTime<Utc>>, state: &mut State, out: &mut Vec<CommsEvent>) {
    match row["type"].as_str() {
        Some("session") => {
            if let Some(id) = text(&row["id"]) {
                state.session = Some(id);
            }
            state.child = child_header(row).unwrap_or_default();
        }
        Some("message") => {
            let Some(at) = at else { return };
            message(&row["message"], at, state, out);
        }
        Some("custom_message") => {
            let Some(at) = at else { return };
            let details = &row["details"];
            match row["customType"].as_str() {
                Some("irc:incoming") => out.push(received(text(&details["from"]), text(&details["message"]), at)),
                Some("async-result") => {
                    let (Some(me), content) = (&state.session, row["content"].as_str().unwrap_or_default()) else { return };
                    for job in details["jobs"].as_array().into_iter().flatten().filter(|j| j["type"] == "task") {
                        let Some(child) = text(&job["agentId"]).or_else(|| text(&job["jobId"])) else { continue };
                        out.push(CommsEvent::Received {
                            key: Some(format!("{me}/{child}")),
                            body: task_output(content, &child),
                            from: Some(child),
                            from_session: None,
                            handback: true,
                            delivered_at: at,
                            read_at: Some(at),
                            delivery: None,
                            encrypted: false,
                        });
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

fn message(message: &Value, at: DateTime<Utc>, state: &mut State, out: &mut Vec<CommsEvent>) {
    match message["role"].as_str() {
        Some("assistant") => {
            for part in message["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "toolCall") {
                let (Some(id), args) = (part["id"].as_str(), &part["arguments"]) else { continue };
                let call = match part["name"].as_str() {
                    Some("task") => Call::Task {
                        tasks: args["tasks"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|t| TaskItem { name: text(&t["name"]), agent: text(&t["agent"]), task: text(&t["task"]) })
                            .collect(),
                    },
                    Some("vibe_spawn") => Call::Spawn { name: text(&args["name"]), cli: text(&args["cli"]), prompt: text(&args["prompt"]) },
                    Some("vibe_send") => {
                        let Some(to) = text(&args["session"]) else { continue };
                        Call::Send { to, body: text(&args["message"]) }
                    }
                    Some("write") => {
                        let Some(to) = args["path"].as_str().and_then(|p| p.strip_prefix("agent://")).and_then(|t| text(&t.into())) else { continue };
                        Call::Send { to, body: text(&args["content"]) }
                    }
                    _ => continue,
                };
                push_capped(&mut state.calls, PendingCall { id: id.to_owned(), call, at });
            }
        }
        Some("toolResult") => {
            let Some(id) = message["toolCallId"].as_str() else { return };
            let Some(pos) = state.calls.iter().position(|c| c.id == id) else { return };
            let PendingCall { call, at, .. } = state.calls.remove(pos);
            let failed = message["isError"] == true;
            let details = &message["details"];
            match call {
                Call::Send { to, body } => out.push(CommsEvent::Sent { key: None, to, body, failed, encrypted: false, at }),
                _ if failed => {}
                Call::Task { tasks } => {
                    let Some(me) = &state.session else { return };
                    let started = details["progress"].as_array().into_iter().chain(details["results"].as_array()).flatten();
                    let mut seen = HashSet::new();
                    for job in started {
                        let Some(child) = text(&job["id"]) else { continue };
                        if !seen.insert(child.clone()) {
                            continue;
                        }
                        let item = job["index"].as_u64().and_then(|i| tasks.get(i as usize));
                        out.push(CommsEvent::Spawned {
                            key: format!("{me}/{child}"),
                            agent_type: text(&job["agent"]).or_else(|| item.and_then(|t| t.agent.clone())),
                            label: item.and_then(|t| t.name.clone()).or_else(|| Some(child.clone())),
                            prompt: item.and_then(|t| t.task.clone()),
                            encrypted: false,
                            at,
                        });
                    }
                }
                Call::Spawn { name, cli, prompt } => {
                    let Some(me) = &state.session else { return };
                    let Some(child) = text(&details["spawned"]["id"]).or(name) else { return };
                    out.push(CommsEvent::Spawned {
                        key: format!("{WORKER}{me}/{child}"),
                        agent_type: cli,
                        label: Some(child),
                        prompt,
                        encrypted: false,
                        at,
                    });
                }
            }
        }
        Some("user") => {
            let first = !std::mem::replace(&mut state.prompted, true);
            if let Some(irc) = message["parentIrc"].as_object() {
                out.push(received(irc.get("from").and_then(text), irc.get("body").and_then(text), at));
                return;
            }
            if let Some(prompt) = delivery(message, state.child) {
                out.push(super::notice(&prompt, at));
                return;
            }
            let Some(content) = content_text(&message["content"]) else { return };
            if let Some((from, body)) = irc(&content) {
                out.push(received(from, body, at));
            } else if state.child && !first {
                // Num filho, o que chega depois do pedido vem de quem o criou (`vibe_send`), sem nome.
                out.push(received(None, text(&content.into()), at));
            }
        }
        _ => {}
    }
}

/// Cabeçalho de uma sessão: id, pasta e horário.
struct Header {
    id: String,
    cwd: Option<String>,
    at: Option<DateTime<Utc>>,
}

fn header(path: &Path) -> Option<Header> {
    let file = std::fs::File::open(path).ok()?;
    BufReader::new(file).lines().take(8).map_while(Result::ok).find_map(|line| {
        let row: Value = serde_json::from_str(&line).ok()?;
        (row["type"] == "session").then_some(())?;
        Some(Header {
            id: text(&row["id"])?,
            cwd: text(&row["cwd"]),
            at: row["timestamp"].as_str().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&Utc)),
        })
    })
}

fn stem(path: &Path) -> Option<String> {
    path.file_stem()?.to_str().map(str::to_owned)
}

/// Arquivos ao lado do transcript de uma sessão filha: o "sou filho de", pelo caminho.
pub fn sidecar(transcript: &Path, parent: &str) -> Vec<CommsEvent> {
    let Some(name) = stem(transcript) else { return Vec::new() };
    vec![CommsEvent::ChildOf {
        key: format!("{parent}/{name}"),
        parent: parent.to_owned(),
        agent_type: None,
        label: Some(name),
        at: header(transcript).and_then(|h| h.at),
    }]
}

/// Sessões filhas que o indexador deve ler junto da sessão `parent` (arquivo `transcript`), com
/// `IndexableSession::parent` preenchido, e os filhos delas. Só leitura nas pastas da CLI.
pub fn children(transcript: &Path, parent: &str, cwd: Option<&str>) -> Vec<IndexableSession> {
    let mut out = Vec::new();
    descend(transcript, parent, cwd, 1, &mut out);
    out
}

fn descend(transcript: &Path, parent: &str, cwd: Option<&str>, depth: usize, out: &mut Vec<IndexableSession>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(transcript.with_extension("")) else { return };
    // Só os `.jsonl` da pasta: `changes.jsonl` é o log de mudanças; `local/` e `blobs/` são pastas.
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "jsonl") && p.file_stem().is_some_and(|s| s != "changes"))
        .collect();
    files.sort();
    for path in files {
        // Sem o cabeçalho `{"type":"session","id"}`, não é uma sessão do Oh My Pi.
        let (Some(head), Some(name)) = (header(&path), stem(&path)) else { continue };
        let child_cwd = head.cwd.or_else(|| cwd.map(str::to_owned));
        out.push(IndexableSession {
            agent: AGENT,
            id: head.id.clone(),
            path: path.clone(),
            cwd: child_cwd.clone(),
            title: Some(name),
            parent: Some(parent.to_owned()),
        });
        descend(&path, &head.id, child_cwd.as_deref(), depth + 1, out);
    }
}

// --- Resolução ---------------------------------------------------------------------------------

/// A árvore de sessões vista pelos eventos gravados, com cache das leituras.
struct Tree<'a, S> {
    source: &'a S,
    events: HashMap<String, Rc<[StoredEvent]>>,
    children: HashMap<String, Option<String>>,
}

impl<S: CommsSource> Tree<'_, S> {
    fn events(&mut self, id: &str) -> anyhow::Result<Rc<[StoredEvent]>> {
        if let Some(events) = self.events.get(id) {
            return Ok(events.clone());
        }
        let events: Rc<[StoredEvent]> = self.source.session_events(AGENT, id)?.into();
        self.events.insert(id.to_owned(), events.clone());
        Ok(events)
    }

    /// Pai e nome de uma sessão filha.
    fn parent(&mut self, id: &str) -> anyhow::Result<Option<(String, String)>> {
        Ok(self.events(id)?.iter().find_map(|e| match &e.event {
            CommsEvent::ChildOf { key, parent, .. } => Some((parent.clone(), key.strip_prefix(&format!("{parent}/"))?.to_owned())),
            _ => None,
        }))
    }

    fn root(&mut self, id: &str) -> anyhow::Result<String> {
        let mut current = id.to_owned();
        for _ in 0..=MAX_DEPTH {
            match self.parent(&current)? {
                Some((parent, _)) => current = parent,
                None => break,
            }
        }
        Ok(current)
    }

    /// Filho `name` da sessão `parent`, pelo "sou filho de" gravado.
    fn child(&mut self, parent: &str, name: &str) -> anyhow::Result<Option<String>> {
        let key = format!("{parent}/{name}");
        if let Some(found) = self.children.get(&key) {
            return Ok(found.clone());
        }
        let found = self
            .source
            .events_by_key(AGENT, "child_of", std::slice::from_ref(&key))?
            .into_iter()
            .find(|e| matches!(&e.event, CommsEvent::ChildOf { parent: p, .. } if p == parent))
            .map(|e| e.session);
        self.children.insert(key, found.clone());
        Ok(found)
    }

    /// Sessão que `name` indica, vista de `from`: sem nome, o pai; um filho de `from`; `Main`, a
    /// raiz; senão desce da raiz pelo nome com pontos (`Frontend.Review` é filho de `Frontend`).
    fn find(&mut self, from: &str, name: Option<&str>) -> anyhow::Result<Option<String>> {
        let Some(name) = name else { return Ok(self.parent(from)?.map(|(p, _)| p)) };
        if let Some(child) = self.child(from, name)? {
            return Ok(Some(child));
        }
        let mut current = self.root(from)?;
        if name == MAIN {
            return Ok(Some(current));
        }
        let mut prefix = String::new();
        for part in name.split('.') {
            if !prefix.is_empty() {
                prefix.push('.');
            }
            prefix.push_str(part);
            match self.child(&current, &prefix)? {
                Some(child) => current = child,
                None => return Ok(None),
            }
        }
        Ok(Some(current))
    }

    /// Envios de `a` para `b` ligados aos recebimentos em `b` vindos de `a`, por texto e horário.
    /// Os dois lados chamam com as mesmas listas, então chegam aos mesmos pares.
    fn pairs(&mut self, a: &str, b: &str) -> anyhow::Result<Vec<(StoredEvent, StoredEvent)>> {
        let (from_a, from_b) = (self.events(a)?, self.events(b)?);
        let mut sends = Vec::new();
        for e in from_a.iter() {
            if let CommsEvent::Sent { key: None, to, .. } = &e.event
                && self.find(a, Some(to))?.as_deref() == Some(b)
            {
                sends.push(e);
            }
        }
        let mut receives = Vec::new();
        for e in from_b.iter() {
            if let CommsEvent::Received { key: None, handback: false, from, .. } = &e.event
                && self.find(b, from.as_deref())?.as_deref() == Some(a)
            {
                receives.push(e);
            }
        }
        Ok(infer_pairs(&sends, &receives).into_iter().map(|(i, j)| (sends[i].clone(), receives[j].clone())).collect())
    }
}

fn message_id(session: &str, seq: i64) -> String {
    format!("{}:{session}:{seq}", AGENT.as_str())
}

/// Resolução própria do Oh My Pi, depois da comum: workers, nomes das sessões, mensagens por texto
/// e horário e relatórios finais.
pub fn resolve(source: &impl CommsSource, id: &str, own: &[StoredEvent], view: &mut CommsView) -> anyhow::Result<()> {
    let mut tree = Tree { source, events: HashMap::new(), children: HashMap::new() };
    tree.events.insert(id.to_owned(), own.into());
    links(&mut tree, id, own, view)?;
    messages(&mut tree, id, own, view)?;
    handbacks(&mut tree, id, own, view)
}

/// Pai e filhos: os workers do `vibe_spawn` (o "criei" tem o prefixo [`WORKER`]) e o nome dos
/// filhos achados só pelo caminho.
fn links<S: CommsSource>(tree: &mut Tree<S>, id: &str, own: &[StoredEvent], view: &mut CommsView) -> anyhow::Result<()> {
    // Os pais saem dos "sou filho de" na mesma ordem.
    let child_ofs = own.iter().filter_map(|e| match &e.event {
        CommsEvent::ChildOf { key, parent, .. } => Some((key, parent)),
        _ => None,
    });
    for ((key, parent), link) in child_ofs.zip(view.parents.iter_mut()) {
        let spawns = tree.source.events_by_key(AGENT, "spawned", &[format!("{WORKER}{key}")])?;
        let Some(CommsEvent::Spawned { agent_type, prompt, at, encrypted, .. }) =
            spawns.iter().find(|s| s.session == *parent).map(|s| &s.event)
        else {
            continue;
        };
        link.kind = LinkKind::Worker;
        link.agent_type = agent_type.clone();
        link.prompt_state = content_state(prompt, *encrypted);
        link.prompt = prompt.clone();
        link.created_at = Some(*at);
    }

    // Os filhos começam pelos "criei", na ordem, sem repetir a chave.
    let mut keys = HashSet::new();
    let spawns: Vec<&CommsEvent> =
        own.iter().map(|e| &e.event).filter(|e| matches!(e, CommsEvent::Spawned { key, .. } if keys.insert(key.clone()))).collect();
    let mut found = Vec::new();
    for (event, index) in spawns.iter().zip(0..view.children.len()) {
        let CommsEvent::Spawned { key, at, .. } = event else { continue };
        let Some(name) = key.strip_prefix(WORKER).and_then(|k| k.strip_prefix(&format!("{id}/"))) else { continue };
        let link = &mut view.children[index];
        if link.created_at != Some(*at) {
            continue;
        }
        link.kind = LinkKind::Worker;
        if let Some(child) = tree.child(id, name)? {
            link.child = Some(session(AGENT, &child));
            link.confidence = Confidence::Exact;
            found.push(child);
        }
    }
    // O worker achado pelo "criei" não repete como filho achado só pelo caminho.
    let spawned = spawns.len().min(view.children.len());
    let mut index = 0;
    view.children.retain(|link| {
        index += 1;
        index <= spawned || !matches!(&link.child, Some(NodeRef::Session { id, .. }) if found.contains(id))
    });
    for link in &mut view.children {
        if let (None, Some(NodeRef::Session { id: child, .. })) = (&link.label, &link.child) {
            link.label = tree.parent(child)?.map(|(_, name)| name);
        }
    }
    Ok(())
}

/// Mensagens sem chave (`vibe_send`, IRC): acha a outra sessão pelo nome e liga por texto e horário.
fn messages<S: CommsSource>(tree: &mut Tree<S>, id: &str, own: &[StoredEvent], view: &mut CommsView) -> anyhow::Result<()> {
    let mut peers: Vec<String> = Vec::new();
    let mut targets: HashMap<i64, String> = HashMap::new();
    for e in own {
        let peer = match &e.event {
            CommsEvent::Sent { key: None, to, .. } => tree.find(id, Some(to))?,
            CommsEvent::Received { key: None, handback: false, from, .. } => tree.find(id, from.as_deref())?,
            _ => None,
        };
        if let Some(peer) = peer.filter(|p| p != id) {
            targets.insert(e.seq, peer.clone());
            if !peers.contains(&peer) {
                peers.push(peer);
            }
        }
    }
    let mut sent: HashMap<i64, StoredEvent> = HashMap::new();
    let mut got: HashMap<i64, StoredEvent> = HashMap::new();
    for peer in &peers {
        for (send, receive) in tree.pairs(id, peer)? {
            sent.insert(send.seq, receive);
        }
        for (send, receive) in tree.pairs(peer, id)? {
            got.insert(receive.seq, send);
        }
    }

    let by_id: HashMap<String, &StoredEvent> = own.iter().map(|e| (message_id(id, e.seq), e)).collect();
    view.messages.retain_mut(|m| {
        let Some(e) = by_id.get(&m.id) else { return true };
        let peer = targets.get(&e.seq).map(|p| session(AGENT, p));
        match &e.event {
            CommsEvent::Sent { .. } => {
                m.to = peer;
                if let Some(r) = sent.get(&e.seq)
                    && let CommsEvent::Received { delivered_at, read_at, .. } = &r.event
                {
                    m.to = Some(session(AGENT, &r.session));
                    m.delivered_at = Some(*delivered_at);
                    m.read_at = *read_at;
                    m.status = status(false, true, read_at.is_some());
                    m.confidence = Confidence::Inferred;
                }
                true
            }
            CommsEvent::Received { handback: false, from, .. } => {
                if let Some(s) = got.get(&e.seq) {
                    // O mesmo id que a sessão de quem mandou mostra.
                    m.id = message_id(&s.session, s.seq);
                    m.from = Some(session(AGENT, &s.session));
                    m.sent_at = s.event.at();
                    m.confidence = Confidence::Inferred;
                    return true;
                }
                m.from = peer;
                // Sem nome e sem envio correspondente: aviso do próprio Oh My Pi, não mensagem.
                from.is_some()
            }
            _ => true,
        }
    });
    Ok(())
}

/// Relatórios finais (`async-result`): no pai, liga ao filho pelo nome; no filho, mostra o que ele
/// entregou.
fn handbacks<S: CommsSource>(tree: &mut Tree<S>, id: &str, own: &[StoredEvent], view: &mut CommsView) -> anyhow::Result<()> {
    for e in own {
        let CommsEvent::Received { handback: true, key: Some(key), .. } = &e.event else { continue };
        let Some(name) = key.strip_prefix(&format!("{id}/")) else { continue };
        let Some(child) = tree.child(id, name)? else { continue };
        if let Some(m) = view.messages.iter_mut().find(|m| m.id == message_id(id, e.seq)) {
            m.from = Some(session(AGENT, &child));
            m.confidence = Confidence::Exact;
        }
    }
    let Some((parent, name)) = tree.parent(id)? else { return Ok(()) };
    for r in tree.source.events_by_key(AGENT, "received", &[format!("{parent}/{name}")])? {
        if r.session != parent || !matches!(r.event, CommsEvent::Received { handback: true, .. }) {
            continue;
        }
        let mut m = handback_message(AGENT, &r, &[]);
        m.from = Some(session(AGENT, id));
        m.confidence = Confidence::Exact;
        if !view.messages.iter().any(|x| x.id == m.id) {
            view.messages.push(m);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comms::{session_view, MessageStatus};

    fn lines(text: &[&str], state: &mut State) -> Vec<CommsEvent> {
        let mut out = Vec::new();
        for raw in text {
            let row: Value = serde_json::from_str(raw).unwrap();
            let at = row["timestamp"].as_str().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&Utc));
            line(&row, at, state, &mut out);
        }
        out
    }

    fn ts(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&Utc)
    }

    // Linhas reais do Oh My Pi 19.1 (encurtadas: só os campos lidos, textos trocados).
    const HEADER: &str = r#"{"type":"session","version":3,"id":"pai-1","timestamp":"2026-11-23T01:45:23.322Z","cwd":"/projeto"}"#;
    const TASK_CALL: &str = r#"{"type":"message","timestamp":"2026-11-23T01:53:01.000Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"toolu_task","name":"task","arguments":{"context":"Meta","tasks":[{"agent":"reviewer","name":"GraphF1","task":"Revise o grafo."},{"agent":"fable","name":"LlmQueue","task":"Fila F4."}]}}]}}"#;
    const TASK_RESULT: &str = r#"{"type":"message","timestamp":"2026-11-23T01:53:02.000Z","message":{"role":"toolResult","toolCallId":"toolu_task","toolName":"task","details":{"progress":[{"index":0,"id":"GraphF1","agent":"reviewer","status":"pending"},{"index":1,"id":"LlmQueue","agent":"fable","status":"pending"}],"async":{"state":"running"}},"isError":false}}"#;
    const SPAWN_CALL: &str = r#"{"type":"message","timestamp":"2026-11-23T03:00:49.000Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"toolu_spawn","name":"vibe_spawn","arguments":{"cli":"good","name":"tests-compilador","i":"Ligando testes","prompt":"Ligue os testes pelo compilador."}}]}}"#;
    const SPAWN_RESULT: &str = r#"{"type":"message","timestamp":"2026-11-23T03:00:49.303Z","message":{"role":"toolResult","toolCallId":"toolu_spawn","toolName":"vibe_spawn","content":[{"type":"text","text":"Spawned good session `tests-compilador`."}],"details":{"op":"spawn","spawned":{"id":"tests-compilador","cli":"good","jobId":"tests-compilador-t1"}},"isError":false}}"#;
    const SEND_CALL: &str = r#"{"type":"message","timestamp":"2026-11-23T03:24:50.000Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"toolu_send","name":"vibe_send","arguments":{"session":"tests-compilador","i":"Commit","message":"Faça o commit local."}}]}}"#;
    const SEND_RESULT: &str = r#"{"type":"message","timestamp":"2026-11-23T03:24:50.100Z","message":{"role":"toolResult","toolCallId":"toolu_send","toolName":"vibe_send","details":{"op":"send","send":{"id":"tests-compilador","mode":"turn"}},"isError":false}}"#;

    #[test]
    fn omp_task_e_vibe_spawn_viram_criei_com_a_chave_do_caminho() {
        let mut state = State::default();
        let out = lines(&[HEADER, TASK_CALL, SPAWN_CALL], &mut state);
        assert!(out.is_empty());
        // O estado vai para o banco entre um trecho e o outro.
        let mut state: State = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        let out = lines(&[TASK_RESULT, SPAWN_RESULT], &mut state);
        let got: Vec<_> = out
            .iter()
            .map(|e| match e {
                CommsEvent::Spawned { key, agent_type, label, prompt, .. } => {
                    (key.as_str(), agent_type.as_deref(), label.as_deref(), prompt.as_deref())
                }
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            got,
            [
                ("pai-1/GraphF1", Some("reviewer"), Some("GraphF1"), Some("Revise o grafo.")),
                ("pai-1/LlmQueue", Some("fable"), Some("LlmQueue"), Some("Fila F4.")),
                ("worker:pai-1/tests-compilador", Some("good"), Some("tests-compilador"), Some("Ligue os testes pelo compilador.")),
            ]
        );
        assert_eq!(out[2].at(), Some(ts("2026-11-23T03:00:49Z")));
        assert!(state.calls.is_empty());
    }

    #[test]
    fn omp_mensagens_de_vibe_send_irc_e_relatorio_final() {
        let mut state = State::default();
        let irc_out = r#"{"type":"message","timestamp":"2026-11-23T02:14:37.974Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"toolu_w","name":"write","arguments":{"path":"agent://SemanticPipeline","content":"Notas do integrador."}}]}}"#;
        let irc_result = r#"{"type":"message","timestamp":"2026-11-23T02:14:38Z","message":{"role":"toolResult","toolCallId":"toolu_w","toolName":"write","content":[{"type":"text","text":"Delivered to SemanticPipeline."}],"isError":false}}"#;
        let irc_in = r#"{"type":"custom_message","customType":"irc:incoming","content":"<irc>…","details":{"id":"15d8db5c16e84044","from":"SemanticPipeline","message":"Os comandos chamam o serviço."},"timestamp":"2026-11-23T02:24:31.323Z"}"#;
        let result = r#"{"type":"custom_message","customType":"async-result","content":"<system-notice>\nBackground job LlmQueue has completed.\n<task-result id=\"LlmQueue\" agent=\"fable\" status=\"completed\">\n\n<output>\nA fila F4 está pronta.\n</output>\n</task-result>","details":{"jobs":[{"jobId":"LlmQueue","type":"task","status":"completed","agentId":"LlmQueue"},{"jobId":"bg_1","type":"bash"}]},"timestamp":"2026-11-23T02:05:00Z"}"#;
        let turn = r#"{"type":"custom_message","customType":"async-result","content":"<system-notice>\n<vibe-turn session=\"tests-compilador\" cli=\"good\" turn=\"1\">\n<activity tool-calls=\"2\">\n- edit(a.py)\n</activity>\n<response truncated=\"true\" full-output=\"agent://tests-compilador\">\nTestes ligados.\n</response>\n</vibe-turn>\n</system-notice>","details":{"jobs":[{"jobId":"tests-compilador-t1","type":"task","status":"completed","agentId":"tests-compilador"}]},"timestamp":"2026-11-23T03:24:31.213Z"}"#;
        let out = lines(&[HEADER, SEND_CALL, SEND_RESULT, irc_out, irc_result, irc_in, result, turn], &mut state);
        assert!(matches!(&out[0], CommsEvent::Sent { key: None, to, body: Some(b), failed: false, .. } if to == "tests-compilador" && b == "Faça o commit local."));
        assert!(matches!(&out[1], CommsEvent::Sent { to, .. } if to == "SemanticPipeline"));
        assert!(matches!(&out[2], CommsEvent::Received { from: Some(f), body: Some(b), .. } if f == "SemanticPipeline" && b == "Os comandos chamam o serviço."));
        assert!(matches!(&out[3], CommsEvent::Received { handback: true, key: Some(k), body: Some(b), .. } if k == "pai-1/LlmQueue" && b == "A fila F4 está pronta."));
        assert!(matches!(&out[4], CommsEvent::Received { handback: true, key: Some(k), body: Some(b), .. } if k == "pai-1/tests-compilador" && b == "Testes ligados."));
        assert_eq!(out.len(), 5);
    }

    #[test]
    fn omp_filho_recebe_do_pai_sem_nome_e_pelo_irc() {
        let mut state = State::default();
        let out = lines(
            &[
                r#"{"type":"session","id":"filho-1","timestamp":"2026-11-23T03:00:49.311Z","cwd":"/projeto","parentSession":"/home/u/.omp/agent/sessions/-projeto/2026-11-23T01-45-23-322Z_pai-1.jsonl"}"#,
                r#"{"type":"message","timestamp":"2026-11-23T03:00:50.678Z","message":{"role":"user","content":[{"type":"text","text":"Ligue os testes pelo compilador."}]}}"#,
                r#"{"type":"message","timestamp":"2026-11-23T03:24:52.256Z","message":{"role":"user","content":[{"type":"text","text":"Faça o commit local."}]}}"#,
                r#"{"type":"message","timestamp":"2026-11-23T02:14:40.314Z","message":{"role":"user","content":"[Wait interrupted by message]\n<irc from=\"parent\" agent=\"Main\">\nNotas do integrador.\n</irc>"}}"#,
                r#"{"type":"message","timestamp":"2026-11-24T04:08:52.778Z","message":{"role":"user","content":"[Wait interrupted by message]\n<irc from=\"parent\" agent=\"Main\">\nOutra.\n</irc>","parentIrc":{"from":"Main","body":"Outra."},"steering":true}}"#,
            ],
            &mut state,
        );
        let got: Vec<_> = out
            .iter()
            .map(|e| match e {
                CommsEvent::Received { from, body, .. } => (from.as_deref(), body.as_deref()),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(got, [(None, Some("Faça o commit local.")), (Some("Main"), Some("Notas do integrador.")), (Some("Main"), Some("Outra."))]);

        // Na sessão principal, a mensagem do usuário não é de outro agent.
        let mut state = State::default();
        let out = lines(&[HEADER, r#"{"type":"message","timestamp":"2026-11-23T03:00:50Z","message":{"role":"user","content":"oi"}}"#, r#"{"type":"message","timestamp":"2026-11-23T03:01:50Z","message":{"role":"user","content":"de novo"}}"#], &mut state);
        assert!(out.is_empty());
    }

    #[test]
    fn omp_filhos_pela_pasta_do_pai_com_netos() {
        let root = std::env::temp_dir().join(format!("av-omp-{}", uuid::Uuid::new_v4()));
        let parent = root.join("2026-11-23T01-45-23-322Z_pai-1.jsonl");
        let dir = root.join("2026-11-23T01-45-23-322Z_pai-1");
        std::fs::create_dir_all(dir.join("Frontend")).unwrap();
        std::fs::create_dir_all(dir.join("local")).unwrap();
        std::fs::create_dir_all(dir.join("blobs")).unwrap();
        std::fs::write(&parent, format!("{HEADER}\n")).unwrap();
        let head = |id: &str| format!("{{\"type\":\"title\",\"title\":\"\"}}\n{{\"type\":\"session\",\"id\":\"{id}\",\"timestamp\":\"2026-11-23T01:53:02.078Z\",\"cwd\":\"/projeto\"}}\n");
        std::fs::write(dir.join("Frontend.jsonl"), head("f-1")).unwrap();
        std::fs::write(dir.join("Frontend.md"), "relatório").unwrap();
        std::fs::write(dir.join("Frontend/Frontend.Review.jsonl"), head("f-2")).unwrap();
        std::fs::write(dir.join("tests-compilador.jsonl"), head("w-1")).unwrap();
        std::fs::write(dir.join("changes.jsonl"), r#"{"type":"change"}"#).unwrap();
        std::fs::write(dir.join("local/x.jsonl"), head("nao")).unwrap();
        std::fs::write(dir.join("outro.jsonl"), r#"{"sessionId":"claude"}"#).unwrap();

        let found: Vec<_> = children(&parent, "pai-1", Some("/projeto"))
            .into_iter()
            .map(|s| (s.id, s.parent.unwrap(), s.title.unwrap()))
            .collect();
        assert_eq!(
            found,
            [
                ("f-1".into(), "pai-1".into(), "Frontend".into()),
                ("f-2".into(), "f-1".into(), "Frontend.Review".into()),
                ("w-1".into(), "pai-1".into(), "tests-compilador".into()),
            ]
        );
        let [CommsEvent::ChildOf { key, at, .. }] = &sidecar(&dir.join("Frontend/Frontend.Review.jsonl"), "f-1")[..] else { panic!() };
        assert_eq!((key.as_str(), *at), ("f-1/Frontend.Review", Some(ts("2026-11-23T01:53:02.078Z"))));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Banco falso, como o de `comms::tests`.
    #[derive(Default)]
    struct Fake {
        events: Vec<StoredEvent>,
        parents: Vec<(String, String)>,
    }

    impl Fake {
        fn add(&mut self, session: &str, event: CommsEvent) {
            let seq = self.events.iter().filter(|e| e.session == session).count() as i64 + 1;
            self.events.push(StoredEvent { agent: AGENT, session: session.into(), seq, event });
        }
    }

    impl CommsSource for Fake {
        fn session_events(&self, _: AgentKind, session: &str) -> anyhow::Result<Vec<StoredEvent>> {
            Ok(self.events.iter().filter(|e| e.session == session).cloned().collect())
        }
        fn events_by_key(&self, _: AgentKind, kind: &str, keys: &[String]) -> anyhow::Result<Vec<StoredEvent>> {
            Ok(self.events.iter().filter(|e| e.event.kind() == kind && e.event.key().is_some_and(|k| keys.iter().any(|x| x == k))).cloned().collect())
        }
        fn child_sessions(&self, _: AgentKind, parent: &str) -> anyhow::Result<Vec<String>> {
            Ok(self.parents.iter().filter(|(_, p)| p == parent).map(|(c, _)| c.clone()).collect())
        }
    }

    fn child_of(db: &mut Fake, child: &str, parent: &str, name: &str) {
        db.parents.push((child.into(), parent.into()));
        db.add(child, CommsEvent::ChildOf { key: format!("{parent}/{name}"), parent: parent.into(), agent_type: None, label: Some(name.into()), at: None });
    }

    fn sent(to: &str, body: &str, at: &str) -> CommsEvent {
        CommsEvent::Sent { key: None, to: to.into(), body: Some(body.into()), failed: false, encrypted: false, at: ts(at) }
    }

    fn node(id: &str) -> Option<NodeRef> {
        Some(session(AGENT, id))
    }

    #[test]
    fn omp_worker_pelo_caminho_e_vibe_send_inferido_pelo_mais_proximo() {
        let mut db = Fake::default();
        db.add(
            "pai",
            CommsEvent::Spawned {
                key: "worker:pai/tests".into(),
                agent_type: Some("good".into()),
                label: Some("tests".into()),
                prompt: Some("Ligue os testes.".into()),
                encrypted: false,
                at: ts("2026-11-23T03:00:49Z"),
            },
        );
        child_of(&mut db, "w1", "pai", "tests");
        // Dois envios com o mesmo texto: cada um fica com o recebimento mais próximo no tempo.
        db.add("pai", sent("tests", "Continue.", "2026-11-23T03:10:00Z"));
        db.add("pai", sent("tests", "Continue.", "2026-11-23T03:15:00Z"));
        db.add("pai", sent("tests", "Sem resposta.", "2026-11-23T03:16:00Z"));
        db.add("w1", received(None, Some("Continue.".into()), ts("2026-11-23T03:15:02Z")));
        db.add("w1", received(None, Some("Continue.".into()), ts("2026-11-23T03:10:01Z")));
        // Aviso do Oh My Pi no worker: sem envio, não vira mensagem.
        db.add("w1", received(None, Some("[budget notice] termine.".into()), ts("2026-11-23T03:20:00Z")));

        let pai = session_view(&db, AGENT, "pai").unwrap();
        let [link] = &pai.children[..] else { panic!("{:?}", pai.children) };
        assert_eq!((link.kind, link.confidence, link.child.clone()), (LinkKind::Worker, Confidence::Exact, node("w1")));
        assert_eq!(link.prompt.as_deref(), Some("Ligue os testes."));
        let got: Vec<_> = pai.messages.iter().map(|m| (m.confidence, m.to.clone(), m.delivered_at.map(|t| t.to_rfc3339()))).collect();
        assert_eq!(
            got,
            [
                (Confidence::Inferred, node("w1"), Some("2026-11-23T03:10:01+00:00".into())),
                (Confidence::Inferred, node("w1"), Some("2026-11-23T03:15:02+00:00".into())),
                (Confidence::Unresolved, node("w1"), None),
            ]
        );
        assert_eq!(pai.messages[0].status, MessageStatus::Read);

        let filho = session_view(&db, AGENT, "w1").unwrap();
        let [parent] = &filho.parents[..] else { panic!() };
        assert_eq!((parent.kind, parent.confidence, parent.prompt.as_deref()), (LinkKind::Worker, Confidence::Exact, Some("Ligue os testes.")));
        assert_eq!(filho.messages.len(), 2);
        // A mesma mensagem com o mesmo id dos dois lados.
        assert_eq!(filho.messages[0].id, pai.messages[0].id);
        assert_eq!((filho.messages[0].from.clone(), filho.messages[0].confidence), (node("pai"), Confidence::Inferred));
        assert_eq!(filho.messages[1].id, pai.messages[1].id);
    }

    #[test]
    fn omp_irc_entre_irmaos_e_relatorio_final() {
        let mut db = Fake::default();
        for name in ["GraphF1", "SemanticUi"] {
            db.add(
                "main",
                CommsEvent::Spawned { key: format!("main/{name}"), agent_type: Some("task".into()), label: Some(name.into()), prompt: None, encrypted: false, at: ts("2026-11-23T01:53:01Z") },
            );
        }
        child_of(&mut db, "g", "main", "GraphF1");
        child_of(&mut db, "u", "main", "SemanticUi");
        child_of(&mut db, "n", "g", "GraphF1.Neto");
        db.add("g", sent("SemanticUi", "Use o contrato novo.", "2026-11-23T01:55:03Z"));
        db.add("u", received(Some("GraphF1".into()), Some("Use o contrato novo.".into()), ts("2026-11-23T01:55:04Z")));
        db.add("main", sent("GraphF1.Neto", "Oi, neto.", "2026-11-23T01:56:00Z"));
        db.add("n", received(Some("Main".into()), Some("Oi, neto.".into()), ts("2026-11-23T01:56:01Z")));
        db.add(
            "main",
            CommsEvent::Received {
                key: Some("main/GraphF1".into()),
                from: Some("GraphF1".into()),
                from_session: None,
                handback: true,
                body: Some("Pronto.".into()),
                delivered_at: ts("2026-11-23T02:30:00Z"),
                read_at: Some(ts("2026-11-23T02:30:00Z")),
                delivery: None,
                encrypted: false,
            },
        );

        let g = session_view(&db, AGENT, "g").unwrap();
        let sent_to_u = g.messages.iter().find(|m| !m.handback).unwrap();
        assert_eq!((sent_to_u.to.clone(), sent_to_u.confidence), (node("u"), Confidence::Inferred));
        let handback = g.messages.iter().find(|m| m.handback).unwrap();
        assert_eq!((handback.from.clone(), handback.to.clone(), handback.confidence), (node("g"), node("main"), Confidence::Exact));

        let main = session_view(&db, AGENT, "main").unwrap();
        assert!(main.children.iter().all(|c| c.kind == LinkKind::Subagent && c.confidence == Confidence::Exact));
        let m = main.messages.iter().find(|m| m.handback).unwrap();
        assert_eq!((m.from.clone(), m.id.clone()), (node("g"), handback.id.clone()));
        let to_neto = main.messages.iter().find(|m| !m.handback).unwrap();
        assert_eq!((to_neto.to.clone(), to_neto.confidence), (node("n"), Confidence::Inferred));
        let n = session_view(&db, AGENT, "n").unwrap();
        assert_eq!((n.messages[0].from.clone(), n.messages[0].id.clone()), (node("main"), to_neto.id.clone()));
    }

    #[test]
    fn omp_scan_indexa_worker_pela_pasta_e_soma_o_uso_no_pai() {
        use crate::session_stats::scan;
        let root = std::env::temp_dir().join(format!("av-omp-scan-{}", uuid::Uuid::new_v4()));
        let dir = root.join("omp/sessions/-av-omp-proj");
        let parent = "2026-11-23T03-00-00-000Z_pai-1";
        std::fs::create_dir_all(dir.join(parent).join("blobs")).unwrap();
        let usage = r#""usage":{"input":10,"output":5,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.01}}"#;
        let pai = [
            r#"{"type":"session","id":"pai-1","timestamp":"2026-11-23T03:00:00Z","cwd":"/av-omp/proj"}"#.to_owned(),
            format!(r#"{{"type":"message","timestamp":"2026-11-23T03:00:49Z","message":{{"role":"assistant","model":"claude-opus-5-5","content":[{{"type":"toolCall","id":"toolu_spawn","name":"vibe_spawn","arguments":{{"cli":"good","name":"tests","prompt":"Ligue os testes."}}}}],{usage}}}}}"#),
            SPAWN_RESULT.replace("tests-compilador", "tests"),
            SEND_CALL.replace("tests-compilador", "tests"),
            SEND_RESULT.to_owned(),
        ];
        std::fs::write(dir.join(format!("{parent}.jsonl")), pai.join("\n") + "\n").unwrap();
        let filho = [
            format!(r#"{{"type":"session","id":"w-1","timestamp":"2026-11-23T03:00:49.311Z","cwd":"/av-omp/proj","parentSession":"/x/{parent}.jsonl"}}"#),
            r#"{"type":"message","timestamp":"2026-11-23T03:00:50Z","message":{"role":"user","content":[{"type":"text","text":"Ligue os testes."}]}}"#.to_owned(),
            r#"{"type":"message","timestamp":"2026-11-23T03:24:52Z","message":{"role":"user","content":[{"type":"text","text":"Faça o commit local."}]}}"#.to_owned(),
            format!(r#"{{"type":"message","timestamp":"2026-11-23T03:25:00Z","message":{{"role":"assistant","model":"claude-haiku-5-5","content":[],{usage}}}}}"#),
        ];
        std::fs::write(dir.join(parent).join("tests.jsonl"), filho.join("\n") + "\n").unwrap();
        std::fs::write(dir.join(parent).join("changes.jsonl"), "{\"type\":\"change\"}\n").unwrap();
        let homes = crate::sessions::Homes { claude: vec![root.join("claude")], codex: root.join("codex"), omp: root.join("omp") };
        let projects = vec!["/av-omp/proj".to_owned()];
        let store = crate::Store::in_memory().unwrap();
        let (report, _, _) = scan(&store, &homes, projects.clone(), &Default::default(), None).unwrap();
        assert_eq!(report.files, 2);

        let pai = session_view(&store, AGENT, "pai-1").unwrap();
        let [link] = &pai.children[..] else { panic!("{:?}", pai.children) };
        assert_eq!((link.kind, link.confidence, link.child.clone()), (LinkKind::Worker, Confidence::Exact, node("w-1")));
        let [m] = &pai.messages[..] else { panic!("{:?}", pai.messages) };
        assert_eq!((m.confidence, m.to.clone(), m.status), (Confidence::Inferred, node("w-1"), MessageStatus::Read));

        // O uso do worker soma no pai, e ele não aparece na lista de sessões.
        let rows = store.session_stat_rows(Some((AGENT, "pai-1"))).unwrap();
        assert!(rows.iter().any(|r| r.model == "claude-haiku-5-5"), "{rows:?}");
        assert!(store.recent_session_files(0).unwrap().iter().all(|s| s.id != "w-1"));
        // Só a sessão principal vem da lista de sessões (sem `parent`).
        let listed: Vec<_> = crate::sessions::indexable_sessions(&homes, projects.clone()).into_iter().map(|s| (s.id, s.parent)).collect();
        assert_eq!(listed, [("pai-1".into(), None), ("w-1".into(), Some("pai-1".into()))]);

        // O filho de uma sessão de tarefa do av fica de fora, como ela.
        let store = crate::Store::in_memory().unwrap();
        scan(&store, &homes, projects, &std::collections::HashSet::from(["pai-1".to_owned()]), None).unwrap();
        assert!(store.session_file(AGENT, "w-1").unwrap().unwrap().skipped);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn omp_scan_soma_o_uso_do_neto_na_raiz_e_no_filho() {
        use crate::session_stats::scan;
        let root = std::env::temp_dir().join(format!("av-omp-netos-{}", uuid::Uuid::new_v4()));
        let dir = root.join("omp/sessions/-av-omp-proj");
        let parent = "2026-11-23T03-00-00-000Z_pai-1";
        std::fs::create_dir_all(dir.join(parent).join("Frontend")).unwrap();
        // Cada sessão com um número de tokens de entrada diferente, para ver onde cada uma somou.
        let answer = |at: &str, model: &str, input: u32| {
            format!(r#"{{"type":"message","timestamp":"{at}","message":{{"role":"assistant","model":"{model}","content":[{{"type":"toolCall","id":"t-{input}","name":"read","arguments":{{}}}}],"usage":{{"input":{input},"output":1,"cacheRead":0,"cacheWrite":0,"cost":{{"total":0.01}}}}}}}}"#)
        };
        let session = |id: &str, at: &str| format!(r#"{{"type":"session","id":"{id}","timestamp":"{at}","cwd":"/av-omp/proj"}}"#);
        let write = |path: std::path::PathBuf, lines: [String; 2]| std::fs::write(path, lines.join("\n") + "\n").unwrap();
        write(dir.join(format!("{parent}.jsonl")), [session("pai-1", "2026-11-23T03:00:00Z"), answer("2026-11-23T03:00:10Z", "claude-opus-5-5", 10)]);
        write(dir.join(parent).join("Frontend.jsonl"), [session("f-1", "2026-11-23T03:01:00Z"), answer("2026-11-23T03:01:10Z", "claude-opus-5-5", 20)]);
        write(
            dir.join(parent).join("Frontend/Frontend.Review.jsonl"),
            [session("n-1", "2026-11-23T03:02:00Z"), answer("2026-11-23T03:02:10Z", "claude-haiku-5-5", 40)],
        );
        let homes = crate::sessions::Homes { claude: vec![root.join("claude")], codex: root.join("codex"), omp: root.join("omp") };
        let projects = vec!["/av-omp/proj".to_owned()];
        let input = |rows: &[crate::store::SessionStatRow]| rows.iter().map(|r| r.tokens.input).sum::<u64>();

        let store = crate::Store::in_memory().unwrap();
        let (report, _, _) = scan(&store, &homes, projects.clone(), &Default::default(), None).unwrap();
        assert_eq!(report.files, 3);
        let neto = store.session_file(AGENT, "n-1").unwrap().unwrap();
        assert_eq!((neto.parent.as_deref(), neto.root.as_deref()), (Some("f-1"), Some("pai-1")));
        assert_eq!(store.session_file(AGENT, "f-1").unwrap().unwrap().root.as_deref(), Some("pai-1"));
        assert_eq!(store.session_file(AGENT, "pai-1").unwrap().unwrap().root, None);

        // Na lista, o filho e o neto somam na raiz e não aparecem sozinhos.
        let rows = store.session_stat_rows(None).unwrap();
        assert!(rows.iter().all(|r| r.id == "pai-1"), "{rows:?}");
        assert_eq!(input(&rows), 70);
        // Aberta sozinha, cada sessão soma ela e todas as descendentes.
        assert_eq!(input(&store.session_stat_rows(Some((AGENT, "pai-1"))).unwrap()), 70);
        assert_eq!(input(&store.session_stat_rows(Some((AGENT, "f-1"))).unwrap()), 60);
        assert_eq!(input(&store.session_stat_rows(Some((AGENT, "n-1"))).unwrap()), 40);
        // Contagens da tela de Uso: uma sessão só.
        let usage = store.durable_usage(&crate::store::HistoryFilter { source: crate::store::HistorySource::Sessions, from: Some("2026-11-23T00:00:00Z".parse().unwrap()), ..Default::default() }).unwrap();
        assert!(usage.iter().all(|r| r.tasks == 1), "{usage:?}");
        let tools = store.session_tool_usage("2026-11-23T00:00:00Z".parse().unwrap(), 10).unwrap();
        assert_eq!((tools[0].calls, tools[0].tasks), (3, 1));
        // Pai e filho diretos, usados pela aba Comunicação, não mudam.
        assert_eq!(crate::comms::CommsSource::child_sessions(&store, AGENT, "pai-1").unwrap(), ["f-1"]);
        assert_eq!(crate::comms::CommsSource::child_sessions(&store, AGENT, "f-1").unwrap(), ["n-1"]);

        // Só a raiz mudou (arquivo igual): a passada regrava a linha sem reler, e o uso não dobra.
        let db = root.join("av.db");
        let store = crate::Store::open(&db).unwrap();
        scan(&store, &homes, projects.clone(), &Default::default(), None).unwrap();
        rusqlite::Connection::open(&db).unwrap().execute("UPDATE session_files SET root = NULL WHERE id = 'n-1'", []).unwrap();
        assert_eq!(input(&store.session_stat_rows(Some((AGENT, "f-1"))).unwrap()), 60);
        let (report, _, _) = scan(&store, &homes, projects.clone(), &Default::default(), None).unwrap();
        assert_eq!(report.updated, 1);
        assert_eq!(store.session_file(AGENT, "n-1").unwrap().unwrap().root.as_deref(), Some("pai-1"));
        assert_eq!(input(&store.session_stat_rows(None).unwrap()), 70);
        drop(store);

        // O neto de uma sessão de tarefa do av fica de fora, como ela.
        let store = crate::Store::in_memory().unwrap();
        scan(&store, &homes, projects, &HashSet::from(["pai-1".to_owned()]), None).unwrap();
        assert!(store.session_file(AGENT, "n-1").unwrap().unwrap().skipped);
        assert!(store.session_stat_rows(None).unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn banco_antigo_ganha_a_raiz_das_sessoes_sem_reindexar() {
        let dir = std::env::temp_dir().join(format!("av-omp-root-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("av.db");
        drop(crate::Store::open(&path).unwrap());
        // Como um banco de antes da coluna: só `parent`, com um ciclo para a subida não travar.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "ALTER TABLE session_files DROP COLUMN root;
             INSERT INTO session_files (agent, id, path, size, mtime, offset, state, parent) VALUES
                 ('omp', 'pai-1', '/p', 1, 1, 1, '{}', NULL),
                 ('omp', 'f-1', '/f', 1, 1, 1, '{}', 'pai-1'),
                 ('omp', 'n-1', '/n', 1, 1, 1, '{}', 'f-1'),
                 ('omp', 'orfao', '/o', 1, 1, 1, '{}', 'sumiu'),
                 ('omp', 'c-1', '/c1', 1, 1, 1, '{}', 'c-2'),
                 ('omp', 'c-2', '/c2', 1, 1, 1, '{}', 'c-1');",
        )
        .unwrap();
        drop(conn);
        let store = crate::Store::open(&path).unwrap();
        let root = |id: &str| store.session_file(AGENT, id).unwrap().unwrap().root;
        assert_eq!(root("pai-1"), None);
        assert_eq!(root("f-1").as_deref(), Some("pai-1"));
        assert_eq!(root("n-1").as_deref(), Some("pai-1"));
        assert_eq!(root("orfao").as_deref(), Some("sumiu"));
        assert_eq!((root("c-1"), root("c-2")), (None, None), "num ciclo, a lista cai no `parent`");
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
