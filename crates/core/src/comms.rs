//! Rastreio de comunicação entre agents: quem criou quem (subagentes, subtarefas) e quem falou com
//! quem (mensagens entre sessões), com o estado de cada mensagem (enviada, entregue, lida).
//!
//! Duas etapas, separadas de propósito:
//! 1. **Extração** ([`claude_line`], [`claude_sidecar`]): o indexador de sessões
//!    ([`crate::session_stats`]) lê cada arquivo aos poucos e grava em `comms_events` só o que viu
//!    da sua ponta (um envio, um recebimento, um subagente criado, um "sou filho de").
//! 2. **Resolução** ([`view`], [`tree`]): na consulta, liga as duas pontas pela chave nativa
//!    (`msg_id` e `toolUseId` do Claude), que ficam em arquivos diferentes lidos em momentos
//!    diferentes. As consultas são por chave indexada, então nunca percorrem a base inteira.
//!
//! As tarefas do av não passam pela extração: `parent_id`/`root_id` já estão na tabela `tasks`, e a
//! resolução junta as duas origens no mesmo modelo.
//!
//! **Somente leitura** nas pastas das CLIs, como o resto do indexador.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::model::{AgentKind, Task};

/// Maior texto guardado de uma mensagem ou de um pedido a um subagente.
const MAX_BODY: usize = 4000;
/// Quantos envios sem resposta e chegadas na fila o estado guarda entre trechos.
const MAX_PENDING: usize = 64;
/// Limite de nós da árvore ([`tree`]); uma árvore maior vem cortada.
pub const MAX_TREE_NODES: usize = 500;

/// Uma sessão de agent ou uma tarefa do av.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeRef {
    Session { agent: AgentKind, id: String },
    Task { id: Uuid },
}

/// O que se sabe do conteúdo de uma mensagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentState {
    Text,
    /// A CLI gravou o texto cifrado (Codex, do pai para o filho): não dá para ler localmente.
    Encrypted,
    Missing,
}

/// Como a ligação entre as pontas foi feita.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Pela chave nativa (`msg_id`, `toolUseId`) ou pelo banco do av.
    Exact,
    /// Por texto e horário parecidos.
    Inferred,
    /// Só uma ponta foi vista.
    Unresolved,
}

/// Tipo da ligação pai → filho.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// Subagente criado pela própria CLI (ferramenta `Agent` do Claude Code).
    Subagent,
    /// Subtarefa delegada pelo av (`delegate`).
    Delegate,
}

/// O que um extrator viu numa linha. Só da ponta do arquivo que está sendo lido; quem liga as
/// pontas é a resolução.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CommsEvent {
    /// No pai: criou um subagente. `key` é o id da chamada de ferramenta.
    Spawned {
        key: String,
        #[serde(default)]
        agent_type: Option<String>,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        prompt: Option<String>,
        at: DateTime<Utc>,
    },
    /// No filho: foi criado pela chamada `key` da sessão `parent`.
    ChildOf {
        key: String,
        parent: String,
        #[serde(default)]
        agent_type: Option<String>,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        at: Option<DateTime<Utc>>,
    },
    /// No remetente: mandou uma mensagem. `key` é o id da mensagem (`msg_id`) quando a CLI confirma
    /// o envio; sem ele (`failed`), a mensagem não saiu.
    Sent {
        #[serde(default)]
        key: Option<String>,
        to: String,
        #[serde(default)]
        body: Option<String>,
        #[serde(default)]
        failed: bool,
        at: DateTime<Utc>,
    },
    /// No destinatário: a mensagem chegou. `read_at` quando a mesma linha já mostra que o modelo leu;
    /// `delivery` liga com o [`CommsEvent::Read`] que vem depois.
    Received {
        /// `msg_id` de uma mensagem entre sessões; num relatório final de subagente (`handback`), o
        /// id da chamada que o criou.
        #[serde(default)]
        key: Option<String>,
        #[serde(default)]
        from: Option<String>,
        /// Sessão do remetente, quando a linha diz (relatório final: o `agentId` do subagente).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_session: Option<String>,
        /// Relatório final de um subagente para quem o criou.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        handback: bool,
        #[serde(default)]
        body: Option<String>,
        delivered_at: DateTime<Utc>,
        #[serde(default)]
        read_at: Option<DateTime<Utc>>,
        #[serde(default)]
        delivery: Option<String>,
    },
    /// No destinatário: a mensagem da entrega `delivery` saiu da fila para o modelo.
    Read { delivery: String, at: DateTime<Utc> },
}

impl CommsEvent {
    /// Nome gravado na coluna `kind` de `comms_events`.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Spawned { .. } => "spawned",
            Self::ChildOf { .. } => "child_of",
            Self::Sent { .. } => "sent",
            Self::Received { .. } => "received",
            Self::Read { .. } => "read",
        }
    }

    /// Chave usada para ligar as pontas (coluna `key`, indexada e única por sessão e tipo).
    pub fn key(&self) -> Option<&str> {
        match self {
            Self::Spawned { key, .. } | Self::ChildOf { key, .. } => Some(key),
            Self::Sent { key, .. } | Self::Received { key, .. } => key.as_deref(),
            Self::Read { delivery, .. } => Some(delivery),
        }
    }

    /// Chave secundária (coluna `aux`): a entrega de um recebimento.
    pub fn aux(&self) -> Option<&str> {
        match self {
            Self::Received { delivery, .. } => delivery.as_deref(),
            _ => None,
        }
    }

    pub fn at(&self) -> Option<DateTime<Utc>> {
        match self {
            Self::Spawned { at, .. } | Self::Sent { at, .. } | Self::Read { at, .. } => Some(*at),
            Self::ChildOf { at, .. } => *at,
            Self::Received { delivered_at, .. } => Some(*delivered_at),
        }
    }
}

/// Um [`CommsEvent`] gravado, com a sessão de onde veio.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredEvent {
    pub agent: AgentKind,
    pub session: String,
    pub seq: i64,
    pub event: CommsEvent,
}

/// O que precisa sobreviver entre um trecho e o próximo do mesmo arquivo (vai dentro do
/// [`crate::session_stats::ParseState`]).
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommsState {
    /// Claude: `SendMessage` chamados que ainda não tiveram resultado (o `msg_id` vem no resultado).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sends: Vec<PendingSend>,
    /// Claude: mensagens que entraram na fila (`queue-operation enqueue`), pelo hash do envelope.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    queued: Vec<(u64, DateTime<Utc>)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PendingSend {
    tool: String,
    to: String,
    body: Option<String>,
    at: DateTime<Utc>,
}

fn push_capped<T>(list: &mut Vec<T>, item: T) {
    if list.len() >= MAX_PENDING {
        list.remove(0);
    }
    list.push(item);
}

fn clip(text: &str) -> String {
    if text.len() <= MAX_BODY {
        return text.to_owned();
    }
    let mut end = MAX_BODY;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|t| !t.is_empty()).map(clip)
}

/// FNV-1a: hash estável entre versões do Rust (o estado vai para o banco).
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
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
fn queued_at(state: &mut CommsState, text: Option<&str>) -> Option<DateTime<Utc>> {
    let hash = fnv(envelope(text?)?);
    let pos = state.queued.iter().position(|(h, _)| *h == hash)?;
    Some(state.queued.remove(pos).1)
}

/// O resultado de um `SendMessage`: o `toolUseResult` da linha ou o JSON do texto.
fn claude_send_result(row: &Value, part: &Value) -> Value {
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
fn claude_peer(origin: &Value, delivered_at: DateTime<Utc>, read_at: Option<DateTime<Utc>>, delivery: Option<String>) -> CommsEvent {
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
    }
}

/// Lê uma linha do Claude Code e acrescenta em `out` o que ela diz sobre comunicação.
pub fn claude_line(row: &Value, at: Option<DateTime<Utc>>, state: &mut CommsState, out: &mut Vec<CommsEvent>) {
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
                });
            }
            if origin["kind"] == "peer" {
                let delivered = queued_at(state, message["content"].as_str()).unwrap_or(at);
                // Chegou como prompt de um turno novo: o modelo lê nesta mesma linha.
                out.push(claude_peer(origin, delivered, Some(at), None));
            }
            for part in message["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "tool_result") {
                let Some(tool) = part["tool_use_id"].as_str() else { continue };
                let Some(pos) = state.sends.iter().position(|s| s.tool == tool) else { continue };
                let send = state.sends.remove(pos);
                let result = claude_send_result(row, part);
                let key = result["msg_id"].as_str().map(str::to_owned);
                // Para um subagente não há `msg_id`: o resultado só confirma (`success`, `resumedAgentId`).
                let failed = part["is_error"] == true || (key.is_none() && result["success"] != true);
                out.push(CommsEvent::Sent { key, to: send.to, body: send.body, failed, at: send.at });
            }
        }
        Some("attachment") => {
            let attachment = &row["attachment"];
            let origin = &attachment["origin"];
            if attachment["type"] == "queued_command" && origin["kind"] == "peer" {
                let delivered = queued_at(state, attachment["prompt"].as_str()).unwrap_or(at);
                out.push(claude_peer(origin, delivered, None, text(&attachment["delivery_id"])));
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
pub fn claude_sidecar(transcript: &std::path::Path, parent: &str) -> CommsEvent {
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

// --- Resolução ---------------------------------------------------------------------------------

/// Ligação pai → filho resolvida.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentLink {
    pub parent: NodeRef,
    /// `None` quando o filho ainda não foi visto (o arquivo dele não foi indexado).
    pub child: Option<NodeRef>,
    pub kind: LinkKind,
    pub confidence: Confidence,
    /// Descrição curta (Claude: `description`; av: título da tarefa).
    pub label: Option<String>,
    /// Tipo do subagente (Claude: `subagent_type`) ou agent da subtarefa.
    pub agent_type: Option<String>,
    pub prompt: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
}

/// Estado de uma mensagem, do mais fraco ao mais forte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageStatus {
    Failed,
    Sent,
    Delivered,
    Read,
}

/// Mensagem entre agents resolvida.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentMessage {
    /// Chave nativa ou `<agent>:<sessão>:<seq>` quando só uma ponta tem a mensagem sem chave.
    pub id: String,
    pub from: Option<NodeRef>,
    pub from_name: Option<String>,
    pub to: Option<NodeRef>,
    pub to_name: Option<String>,
    pub body: Option<String>,
    pub content: ContentState,
    pub status: MessageStatus,
    pub confidence: Confidence,
    /// Relatório final de um subagente para quem o criou (Claude Code, subagente assíncrono).
    pub handback: bool,
    pub sent_at: Option<DateTime<Utc>>,
    pub delivered_at: Option<DateTime<Utc>>,
    pub read_at: Option<DateTime<Utc>>,
}

/// Comunicação de um nó (`GET /api/sessions/{agent}/{id}/comms`, `GET /api/tasks/{id}/comms`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommsView {
    pub node: NodeRef,
    pub parents: Vec<AgentLink>,
    pub children: Vec<AgentLink>,
    /// Enviadas e recebidas, por horário.
    pub messages: Vec<AgentMessage>,
}

/// O que a resolução precisa ler do banco. Separado do [`crate::Store`] para testar a regra sem SQL.
pub trait CommsSource {
    /// Eventos gravados de uma sessão.
    fn session_events(&self, agent: AgentKind, session: &str) -> anyhow::Result<Vec<StoredEvent>>;
    /// Eventos de um tipo com uma das chaves, de qualquer sessão do agent.
    fn events_by_key(&self, agent: AgentKind, kind: &str, keys: &[String]) -> anyhow::Result<Vec<StoredEvent>>;
    /// Sessões filhas de `parent` gravadas no índice (pelo caminho).
    fn child_sessions(&self, agent: AgentKind, parent: &str) -> anyhow::Result<Vec<String>>;
}

fn session(agent: AgentKind, id: &str) -> NodeRef {
    NodeRef::Session { agent, id: id.to_owned() }
}

fn status(failed: bool, delivered: bool, read: bool) -> MessageStatus {
    match (failed, delivered, read) {
        (_, _, true) => MessageStatus::Read,
        (_, true, _) => MessageStatus::Delivered,
        (true, _, _) => MessageStatus::Failed,
        _ => MessageStatus::Sent,
    }
}

/// Quanto depois do envio um recebimento sem chave ainda pode ser dele.
const INFER_WINDOW_SECS: i64 = 10 * 60;
/// Quantos caracteres do começo do texto precisam bater num recebimento sem chave.
const INFER_PREFIX: usize = 200;

/// Texto sem diferença de espaços, cortado no começo, para comparar envio e recebimento.
fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(INFER_PREFIX).collect()
}

/// Liga envios e recebimentos sem chave (Claude: pai → subagente) por texto e horário: o recebimento
/// tem de começar com o mesmo texto e chegar até [`INFER_WINDOW_SECS`] depois do envio. Cada envio,
/// na ordem, fica com o recebimento livre mais próximo no tempo. Devolve pares (envio, recebimento)
/// pela posição nas listas.
fn infer_pairs(sends: &[&StoredEvent], receives: &[&StoredEvent]) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..sends.len()).collect();
    order.sort_by_key(|&i| sends[i].event.at());
    let mut used = vec![false; receives.len()];
    let mut pairs = Vec::new();
    for i in order {
        let CommsEvent::Sent { body: Some(body), at, failed: false, .. } = &sends[i].event else { continue };
        let text = normalized(body);
        let best = receives
            .iter()
            .enumerate()
            .filter(|(j, _)| !used[*j])
            .filter_map(|(j, r)| {
                let CommsEvent::Received { body: Some(got), delivered_at, .. } = &r.event else { return None };
                let delay = (*delivered_at - *at).num_seconds();
                let got = normalized(got);
                let same = got.starts_with(&text) || text.starts_with(&got);
                // Alguns segundos antes: os relógios das linhas vêm de processos diferentes.
                (same && (-5..=INFER_WINDOW_SECS).contains(&delay)).then_some((j, delay.abs()))
            })
            .min_by_key(|(_, delay)| *delay);
        if let Some((j, _)) = best {
            used[j] = true;
            pairs.push((i, j));
        }
    }
    pairs
}

fn without_key(e: &&StoredEvent) -> bool {
    e.event.key().is_none()
}

/// Monta a comunicação de uma sessão de CLI, ligando as pontas que estão em outras sessões.
pub fn session_view(source: &impl CommsSource, agent: AgentKind, id: &str) -> anyhow::Result<CommsView> {
    let own = source.session_events(agent, id)?;
    let node = session(agent, id);
    let keys = |kind: &str| -> Vec<String> {
        own.iter().filter(|e| e.event.kind() == kind).filter_map(|e| e.event.key().map(str::to_owned)).collect()
    };

    // Pais: o "sou filho de" desta sessão, confirmado pelo "criei" do pai com a mesma chave.
    let spawns_of_parent = source.events_by_key(agent, "spawned", &keys("child_of"))?;
    let mut parents = Vec::new();
    for e in &own {
        let CommsEvent::ChildOf { key, parent, agent_type, label, at } = &e.event else { continue };
        let spawn = spawns_of_parent.iter().find(|s| s.event.key() == Some(key) && s.session == *parent);
        let (prompt, created) = match spawn.map(|s| &s.event) {
            Some(CommsEvent::Spawned { prompt, at, .. }) => (prompt.clone(), Some(*at)),
            _ => (None, *at),
        };
        parents.push(AgentLink {
            parent: session(agent, parent),
            child: Some(node.clone()),
            kind: LinkKind::Subagent,
            // O caminho do arquivo já liga com certeza; a chamada confirma e traz o pedido.
            confidence: Confidence::Exact,
            label: label.clone(),
            agent_type: agent_type.clone(),
            prompt,
            created_at: created,
        });
    }

    // Filhos: cada "criei" ligado ao "sou filho de" com a mesma chave; filhos indexados sem
    // chamada conhecida (sem `.meta.json`) entram pelo caminho.
    let child_ofs = source.events_by_key(agent, "child_of", &keys("spawned"))?;
    let mut children = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for e in &own {
        let CommsEvent::Spawned { key, agent_type, label, prompt, at } = &e.event else { continue };
        if !seen.insert(key.clone()) {
            continue;
        }
        let child = child_ofs.iter().find(|c| c.event.key() == Some(key.as_str()));
        if let Some(c) = child {
            seen.insert(c.session.clone());
        }
        children.push(AgentLink {
            parent: node.clone(),
            child: child.map(|c| session(agent, &c.session)),
            kind: LinkKind::Subagent,
            confidence: if child.is_some() { Confidence::Exact } else { Confidence::Unresolved },
            label: label.clone(),
            agent_type: agent_type.clone(),
            prompt: prompt.clone(),
            created_at: Some(*at),
        });
    }
    for child in source.child_sessions(agent, id)? {
        if seen.insert(child.clone()) {
            children.push(AgentLink {
                parent: node.clone(),
                child: Some(session(agent, &child)),
                kind: LinkKind::Subagent,
                confidence: Confidence::Exact,
                label: None,
                agent_type: None,
                prompt: None,
                created_at: None,
            });
        }
    }

    // Mensagens enviadas: ligadas ao recebimento com o mesmo `msg_id`.
    let received = source.events_by_key(agent, "received", &keys("sent"))?;
    let deliveries: Vec<String> = received.iter().filter_map(|r| r.event.aux().map(str::to_owned)).collect();
    let own_deliveries: Vec<String> = own.iter().filter_map(|e| e.event.aux().map(str::to_owned)).collect();
    let reads = source.events_by_key(agent, "read", &[deliveries, own_deliveries].concat())?;
    let read_at = |agent_session: &str, delivery: Option<&str>| -> Option<DateTime<Utc>> {
        let delivery = delivery?;
        reads.iter().filter(|r| r.session == agent_session && r.event.key() == Some(delivery)).filter_map(|r| r.event.at()).min()
    };
    let senders = source.events_by_key(agent, "sent", &keys("received"))?;

    // Sem chave: do pai para um subagente (`to` é o id do filho) e, no filho, do pai.
    let child_ids: HashSet<String> = children.iter().filter_map(|c| match &c.child {
        Some(NodeRef::Session { id, .. }) => Some(id.clone()),
        _ => None,
    }).collect();
    let mut inferred_out: HashMap<i64, StoredEvent> = HashMap::new();
    let targets: HashSet<&str> = own
        .iter()
        .filter_map(|e| match &e.event {
            CommsEvent::Sent { key: None, to, failed: false, .. } if child_ids.contains(to) => Some(to.as_str()),
            _ => None,
        })
        .collect();
    for target in targets {
        let sends: Vec<&StoredEvent> =
            own.iter().filter(without_key).filter(|e| matches!(&e.event, CommsEvent::Sent { to, .. } if to == target)).collect();
        let theirs = source.session_events(agent, target)?;
        let receives: Vec<&StoredEvent> = theirs.iter().filter(without_key).filter(|e| e.event.kind() == "received").collect();
        for (i, j) in infer_pairs(&sends, &receives) {
            inferred_out.insert(sends[i].seq, receives[j].clone());
        }
    }
    let mut inferred_in: HashMap<i64, StoredEvent> = HashMap::new();
    let receives: Vec<&StoredEvent> = own
        .iter()
        .filter(without_key)
        .filter(|e| matches!(&e.event, CommsEvent::Received { from: Some(f), .. } if f == "coordinator"))
        .collect();
    if let (false, Some(NodeRef::Session { id: parent, .. })) = (receives.is_empty(), parents.first().map(|p| &p.parent)) {
        let theirs = source.session_events(agent, parent)?;
        let sends: Vec<&StoredEvent> =
            theirs.iter().filter(without_key).filter(|e| matches!(&e.event, CommsEvent::Sent { to, .. } if to == id)).collect();
        for (i, j) in infer_pairs(&sends, &receives) {
            inferred_in.insert(receives[j].seq, sends[i].clone());
        }
    }

    let mut messages = Vec::new();
    let mut seen_messages: HashSet<String> = HashSet::new();
    for e in &own {
        match &e.event {
            CommsEvent::Sent { key, to, body, failed, at } => {
                let id = key.clone().unwrap_or_else(|| format!("{}:{}:{}", agent.as_str(), e.session, e.seq));
                if !seen_messages.insert(id.clone()) {
                    continue;
                }
                let inferred = inferred_out.get(&e.seq);
                let got = key.as_deref().and_then(|k| received.iter().find(|r| r.event.key() == Some(k))).or(inferred);
                let (delivered_at, mut read) = match got.map(|r| &r.event) {
                    Some(CommsEvent::Received { delivered_at, read_at, .. }) => (Some(*delivered_at), *read_at),
                    _ => (None, None),
                };
                if read.is_none()
                    && let Some(r) = got
                {
                    read = read_at(&r.session, r.event.aux());
                }
                messages.push(AgentMessage {
                    id,
                    from: Some(node.clone()),
                    from_name: None,
                    to: got.map(|r| session(agent, &r.session)),
                    to_name: Some(to.clone()),
                    content: if body.is_some() { ContentState::Text } else { ContentState::Missing },
                    body: body.clone(),
                    status: status(*failed, delivered_at.is_some(), read.is_some()),
                    handback: false,
                    confidence: match (got.is_some(), inferred.is_some()) {
                        (_, true) => Confidence::Inferred,
                        (true, false) => Confidence::Exact,
                        (false, false) => Confidence::Unresolved,
                    },
                    sent_at: Some(*at),
                    delivered_at,
                    read_at: read,
                });
            }
            CommsEvent::Received { handback: true, .. } => {
                let message = handback_message(agent, e, &reads);
                if seen_messages.insert(message.id.clone()) {
                    messages.push(message);
                }
            }
            CommsEvent::Received { key, from, body, delivered_at, read_at: read, delivery, .. } => {
                let inferred = inferred_in.get(&e.seq);
                // Um par inferido usa o id do envio, o mesmo que a sessão do remetente mostra.
                let origin = inferred.unwrap_or(e);
                let id = key.clone().unwrap_or_else(|| format!("{}:{}:{}", agent.as_str(), origin.session, origin.seq));
                if !seen_messages.insert(id.clone()) {
                    continue;
                }
                let sender = key.as_deref().and_then(|k| senders.iter().find(|s| s.event.key() == Some(k))).or(inferred);
                let sent_at = sender.and_then(|s| s.event.at());
                let read = read.or_else(|| read_at(&e.session, delivery.as_deref()));
                messages.push(AgentMessage {
                    id,
                    from: sender.map(|s| session(agent, &s.session)),
                    from_name: from.clone(),
                    to: Some(node.clone()),
                    to_name: None,
                    content: if body.is_some() { ContentState::Text } else { ContentState::Missing },
                    body: body.clone(),
                    status: status(false, true, read.is_some()),
                    handback: false,
                    confidence: match (sender.is_some(), inferred.is_some()) {
                        (_, true) => Confidence::Inferred,
                        (true, false) => Confidence::Exact,
                        (false, false) => Confidence::Unresolved,
                    },
                    sent_at,
                    delivered_at: Some(*delivered_at),
                    read_at: read,
                });
            }
            _ => {}
        }
    }
    // Relatórios finais que esta sessão (um subagente) entregou a quem a criou.
    let handbacks = source.events_by_key(agent, "received", &[id.to_owned()])?;
    let delivered: Vec<String> = handbacks.iter().filter_map(|r| r.event.aux().map(str::to_owned)).collect();
    let handback_reads = source.events_by_key(agent, "read", &delivered)?;
    for r in &handbacks {
        if matches!(&r.event, CommsEvent::Received { handback: true, from_session: Some(from), .. } if from == id) {
            let message = handback_message(agent, r, &handback_reads);
            if seen_messages.insert(message.id.clone()) {
                messages.push(message);
            }
        }
    }
    messages.sort_by_key(|m| m.sent_at.or(m.delivered_at));
    Ok(CommsView { node, parents, children, messages })
}

/// Relatório final de um subagente, gravado na sessão de quem o recebeu (`r`). O id é o do
/// recebimento, igual nas duas pontas.
fn handback_message(agent: AgentKind, r: &StoredEvent, reads: &[StoredEvent]) -> AgentMessage {
    let CommsEvent::Received { from, from_session, body, delivered_at, read_at, delivery, .. } = &r.event else {
        unreachable!("handback_message só recebe recebimentos")
    };
    let read = read_at.or_else(|| {
        let delivery = delivery.as_deref()?;
        reads.iter().filter(|x| x.session == r.session && x.event.key() == Some(delivery)).filter_map(|x| x.event.at()).min()
    });
    AgentMessage {
        id: format!("{}:{}:{}", agent.as_str(), r.session, r.seq),
        from: from_session.as_deref().map(|s| session(agent, s)),
        from_name: from.clone(),
        to: Some(session(agent, &r.session)),
        to_name: None,
        content: if body.is_some() { ContentState::Text } else { ContentState::Missing },
        body: body.clone(),
        status: status(false, true, read.is_some()),
        confidence: if from_session.is_some() { Confidence::Exact } else { Confidence::Unresolved },
        handback: true,
        // O subagente entrega quando termina: a chegada é o envio.
        sent_at: Some(*delivered_at),
        delivered_at: Some(*delivered_at),
        read_at: read,
    }
}

/// Uma mensagem que saiu e não tem recebimento ([`crate::Store::comms_unanswered`]).
pub fn unanswered(e: &StoredEvent) -> Option<AgentMessage> {
    let CommsEvent::Sent { key, to, body, failed, at } = &e.event else { return None };
    Some(AgentMessage {
        id: key.clone().unwrap_or_else(|| format!("{}:{}:{}", e.agent.as_str(), e.session, e.seq)),
        from: Some(session(e.agent, &e.session)),
        from_name: None,
        to: None,
        to_name: Some(to.clone()),
        content: if body.is_some() { ContentState::Text } else { ContentState::Missing },
        body: body.clone(),
        status: status(*failed, false, false),
        confidence: Confidence::Unresolved,
        handback: false,
        sent_at: Some(*at),
        delivered_at: None,
        read_at: None,
    })
}

/// Rótulo de uma tarefa do av para a árvore: a primeira linha do pedido.
fn task_label(task: &Task) -> String {
    let line = task.spec.prompt.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
    let mut label: String = line.chars().take(120).collect();
    if line.chars().count() > 120 {
        label.push('…');
    }
    label
}

fn task_link(parent: &Task, child: &Task) -> AgentLink {
    AgentLink {
        parent: NodeRef::Task { id: parent.id },
        child: Some(NodeRef::Task { id: child.id }),
        kind: LinkKind::Delegate,
        confidence: Confidence::Exact,
        label: Some(task_label(child)),
        agent_type: Some(child.spec.agent.as_str().to_owned()),
        prompt: Some(clip(&child.spec.prompt)),
        created_at: Some(child.created_at),
    }
}

/// Comunicação de uma tarefa do av: pai e filhos vêm da árvore de delegação (`tree` é a árvore
/// inteira da tarefa, como `Manager::tree` devolve).
pub fn task_view(task: &Task, tree: &[Task]) -> CommsView {
    let parents = task
        .parent_id
        .and_then(|p| tree.iter().find(|t| t.id == p))
        .map(|p| vec![task_link(p, task)])
        .unwrap_or_default();
    let children = tree.iter().filter(|t| t.parent_id == Some(task.id)).map(|c| task_link(task, c)).collect();
    CommsView { node: NodeRef::Task { id: task.id }, parents, children, messages: Vec::new() }
}

/// Nó da árvore de comunicação.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeNode {
    pub node: NodeRef,
    pub parent: Option<NodeRef>,
    pub label: Option<String>,
    pub depth: u32,
}

/// Árvore inteira de um nó (`GET /api/comms/tree`): sobe até a raiz e desce por todos os filhos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommsTree {
    pub root: NodeRef,
    /// Em largura, a partir da raiz.
    pub nodes: Vec<TreeNode>,
    /// Mensagens entre nós da árvore.
    pub messages: Vec<AgentMessage>,
    /// A árvore passou de [`MAX_TREE_NODES`] e veio cortada.
    pub truncated: bool,
}

/// Árvore de uma sessão: sobe pelos pais e desce pelos filhos, com as mensagens trocadas dentro dela.
pub fn session_tree(source: &impl CommsSource, agent: AgentKind, id: &str) -> anyhow::Result<CommsTree> {
    let mut root = id.to_owned();
    let mut visited = HashSet::from([root.clone()]);
    loop {
        let view = session_view(source, agent, &root)?;
        let Some(NodeRef::Session { id: parent, .. }) = view.parents.first().map(|p| p.parent.clone()) else { break };
        if !visited.insert(parent.clone()) {
            break;
        }
        root = parent;
    }
    let mut nodes: Vec<TreeNode> = Vec::new();
    let mut messages: HashMap<String, AgentMessage> = HashMap::new();
    let mut queue = std::collections::VecDeque::from([(root.clone(), None::<NodeRef>, None::<String>, 0u32)]);
    let mut seen = HashSet::from([root.clone()]);
    let mut truncated = false;
    while let Some((current, parent, label, depth)) = queue.pop_front() {
        if nodes.len() >= MAX_TREE_NODES {
            truncated = true;
            break;
        }
        let view = session_view(source, agent, &current)?;
        for link in &view.children {
            if let Some(NodeRef::Session { id: child, .. }) = &link.child
                && seen.insert(child.clone())
            {
                queue.push_back((child.clone(), Some(view.node.clone()), link.label.clone(), depth + 1));
            }
        }
        for m in view.messages {
            messages.entry(m.id.clone()).or_insert(m);
        }
        nodes.push(TreeNode { node: view.node, parent, label, depth });
    }
    let mut messages: Vec<AgentMessage> = messages.into_values().collect();
    messages.sort_by_key(|m| m.sent_at.or(m.delivered_at));
    Ok(CommsTree { root: session(agent, &root), nodes, messages, truncated })
}

/// Árvore de uma tarefa do av, a partir da árvore de delegação inteira.
pub fn task_tree(tree: &[Task]) -> Option<CommsTree> {
    let root = tree.iter().find(|t| t.parent_id.is_none()).or(tree.first())?;
    let mut nodes = Vec::new();
    let mut queue = std::collections::VecDeque::from([(root, 0u32)]);
    let mut truncated = false;
    while let Some((task, depth)) = queue.pop_front() {
        if nodes.len() >= MAX_TREE_NODES {
            truncated = true;
            break;
        }
        nodes.push(TreeNode {
            node: NodeRef::Task { id: task.id },
            parent: task.parent_id.map(|id| NodeRef::Task { id }),
            label: Some(task_label(task)),
            depth,
        });
        queue.extend(tree.iter().filter(|t| t.parent_id == Some(task.id)).map(|c| (c, depth + 1)));
    }
    Some(CommsTree { root: NodeRef::Task { id: root.id }, nodes, messages: Vec::new(), truncated })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str], state: &mut CommsState) -> Vec<CommsEvent> {
        let mut out = Vec::new();
        for line in text {
            let row: Value = serde_json::from_str(line).unwrap();
            let at = row["timestamp"].as_str().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&Utc));
            claude_line(&row, at, state, &mut out);
        }
        out
    }

    fn ts(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&Utc)
    }

    // Linhas reais do Claude Code 2.1.331 (encurtadas; caminhos e textos trocados).
    const SEND_USE: &str = r#"{"type":"assistant","timestamp":"2026-11-25T01:47:57.414Z","message":{"id":"m1","content":[{"type":"tool_use","id":"toolu_01MN","name":"SendMessage","input":{"to":"agent-vision-8c","message":"Oi, pode me avisar quando terminar?"}}]}}"#;
    const SEND_RESULT: &str = r#"{"type":"user","timestamp":"2026-11-25T01:47:57.602Z","message":{"role":"user","content":[{"tool_use_id":"toolu_01MN","type":"tool_result","content":[{"type":"text","text":"{\"success\":true,\"message\":\"enviado\",\"msg_id\":\"c1886378-cdca-49c1-a1b6-3ab80d537eea\"}"}]}]},"toolUseResult":{"success":true,"msg_id":"c1886378-cdca-49c1-a1b6-3ab80d537eea"}}"#;
    const ENQUEUE: &str = r#"{"type":"queue-operation","operation":"enqueue","timestamp":"2026-11-25T01:47:57.574Z","sessionId":"63b5991b","content":"<cross-session-message from=\"uds:/run/user/1000/cc-socks/1.sock\" from-name=\"projetos-e7\" from-mode=\"prompting\">\nOi, pode me avisar quando terminar?\n</cross-session-message>"}"#;
    const ATTACHMENT: &str = r#"{"type":"attachment","timestamp":"2026-11-25T01:47:57.590Z","isSidechain":false,"attachment":{"type":"queued_command","prompt":"<cross-session-message from=\"uds:/run/user/1000/cc-socks/1.sock\" from-name=\"projetos-e7\" from-mode=\"prompting\">\nOi, pode me avisar quando terminar?\n</cross-session-message>","delivery_id":"9de7c9ba-2660-4dba-9792-ed3d19c08582","commandMode":"prompt","origin":{"kind":"peer","from":"uds:/run/user/1000/cc-socks/1.sock","msg_id":"c1886378-cdca-49c1-a1b6-3ab80d537eea","name":"projetos-e7","fromMode":"prompting","body":"Oi, pode me avisar quando terminar?"}}}"#;
    const REMOVE: &str = r#"{"type":"queue-operation","operation":"remove","timestamp":"2026-11-25T01:47:58.227Z","sessionId":"63b5991b","reason":"absorbed_mid_turn","deliveryId":"9de7c9ba-2660-4dba-9792-ed3d19c08582"}"#;
    const PEER_PROMPT: &str = r#"{"type":"user","timestamp":"2026-11-25T01:50:08.915Z","isMeta":true,"message":{"role":"user","content":"Another Claude session sent a message:\n<cross-session-message from=\"uds:/run/user/1000/cc-socks/2.sock\" from-name=\"agent-vision-8c\" from-mode=\"prompting\">\nTerminei.\n</cross-session-message>"},"origin":{"kind":"peer","msg_id":"255fa0ca-884b-4e32-a7f5-15bf88216c29","name":"agent-vision-8c","fromMode":"prompting","body":"Terminei.","verifiedLocal":true}}"#;
    const PEER_ENQUEUE: &str = r#"{"type":"queue-operation","operation":"enqueue","timestamp":"2026-11-25T01:50:08.900Z","content":"<cross-session-message from=\"uds:/run/user/1000/cc-socks/2.sock\" from-name=\"agent-vision-8c\" from-mode=\"prompting\">\nTerminei.\n</cross-session-message>"}"#;
    const SPAWN: &str = r#"{"type":"assistant","timestamp":"2026-11-24T02:40:51.900Z","message":{"id":"m2","content":[{"type":"tool_use","id":"toolu_01MddPUvCYiK4MdW61NaJQP8","name":"Agent","input":{"description":"Ler ui-sdk.dev","subagent_type":"web-fetch","prompt":"Leia https://ui-sdk.dev/ e resuma."}}]}}"#;

    #[test]
    fn claude_envio_sai_com_o_msg_id_do_resultado() {
        let mut state = CommsState::default();
        let out = lines(&[SEND_USE, SEND_RESULT], &mut state);
        assert_eq!(
            out,
            [CommsEvent::Sent {
                key: Some("c1886378-cdca-49c1-a1b6-3ab80d537eea".into()),
                to: "agent-vision-8c".into(),
                body: Some("Oi, pode me avisar quando terminar?".into()),
                failed: false,
                at: ts("2026-11-25T01:47:57.414Z"),
            }]
        );
        assert!(state.sends.is_empty());
    }

    #[test]
    fn claude_envio_espera_o_resultado_no_trecho_seguinte() {
        let mut state = CommsState::default();
        assert!(lines(&[SEND_USE], &mut state).is_empty());
        // O estado vai para o banco entre um trecho e o outro.
        let mut state: CommsState = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        let failed = r#"{"type":"user","timestamp":"2026-11-25T01:47:58Z","message":{"content":[{"tool_use_id":"toolu_01MN","type":"tool_result","is_error":true,"content":"sessão não encontrada"}]}}"#;
        let out = lines(&[failed], &mut state);
        assert!(matches!(&out[..], [CommsEvent::Sent { key: None, failed: true, .. }]));
    }

    #[test]
    fn claude_recebimento_no_meio_do_turno_usa_a_fila_e_a_retirada() {
        let mut state = CommsState::default();
        let out = lines(&[ENQUEUE, ATTACHMENT, REMOVE], &mut state);
        assert_eq!(
            out,
            [
                CommsEvent::Received {
                    key: Some("c1886378-cdca-49c1-a1b6-3ab80d537eea".into()),
                    from: Some("projetos-e7".into()),
                    from_session: None,
                    handback: false,
                    body: Some("Oi, pode me avisar quando terminar?".into()),
                    delivered_at: ts("2026-11-25T01:47:57.574Z"),
                    read_at: None,
                    delivery: Some("9de7c9ba-2660-4dba-9792-ed3d19c08582".into()),
                },
                CommsEvent::Read { delivery: "9de7c9ba-2660-4dba-9792-ed3d19c08582".into(), at: ts("2026-11-25T01:47:58.227Z") },
            ]
        );
        assert!(state.queued.is_empty());
    }

    #[test]
    fn claude_recebimento_como_prompt_ja_conta_como_lido() {
        let mut state = CommsState::default();
        let out = lines(&[PEER_ENQUEUE, PEER_PROMPT], &mut state);
        let [CommsEvent::Received { delivered_at, read_at, from, .. }] = &out[..] else { panic!("{out:?}") };
        assert_eq!(*delivered_at, ts("2026-11-25T01:50:08.900Z"));
        assert_eq!(*read_at, Some(ts("2026-11-25T01:50:08.915Z")));
        assert_eq!(from.as_deref(), Some("agent-vision-8c"));
    }

    #[test]
    fn claude_subagente_pelo_tool_use_e_pelo_meta() {
        let out = lines(&[SPAWN], &mut CommsState::default());
        assert!(matches!(&out[..], [CommsEvent::Spawned { key, agent_type: Some(t), label: Some(l), .. }]
            if key == "toolu_01MddPUvCYiK4MdW61NaJQP8" && t == "web-fetch" && l == "Ler ui-sdk.dev"));

        let dir = std::env::temp_dir().join(format!("av-comms-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let transcript = dir.join("agent-a47a8ff1acd9fc00d.jsonl");
        std::fs::write(
            dir.join("agent-a47a8ff1acd9fc00d.meta.json"),
            r#"{"agentType":"web-fetch","description":"Ler ui-sdk.dev","toolUseId":"toolu_01MddPUvCYiK4MdW61NaJQP8","spawnDepth":1,"finished":true}"#,
        )
        .unwrap();
        let CommsEvent::ChildOf { key, parent, .. } = claude_sidecar(&transcript, "b69f1b3e") else { panic!() };
        assert_eq!((key.as_str(), parent.as_str()), ("toolu_01MddPUvCYiK4MdW61NaJQP8", "b69f1b3e"));
        // Sem o .meta.json, liga só pelo caminho.
        let CommsEvent::ChildOf { key, .. } = claude_sidecar(&dir.join("agent-outro.jsonl"), "b69f1b3e") else { panic!() };
        assert_eq!(key, "path:b69f1b3e");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Banco falso: eventos por sessão e o pai de cada sessão filha.
    #[derive(Default)]
    struct Fake {
        events: Vec<StoredEvent>,
        parents: Vec<(String, String)>,
    }

    impl Fake {
        fn add(&mut self, session: &str, event: CommsEvent) {
            let seq = self.events.iter().filter(|e| e.session == session).count() as i64 + 1;
            self.events.push(StoredEvent { agent: AgentKind::ClaudeCode, session: session.into(), seq, event });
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

    fn sent(to: &str, body: &str, at: &str) -> CommsEvent {
        CommsEvent::Sent { key: None, to: to.into(), body: Some(body.into()), failed: false, at: ts(at) }
    }

    fn from_parent(body: &str, at: &str) -> CommsEvent {
        CommsEvent::Received {
            key: None,
            from: Some("coordinator".into()),
            from_session: None,
            handback: false,
            body: Some(body.into()),
            delivered_at: ts(at),
            read_at: Some(ts(at)),
            delivery: None,
        }
    }

    #[test]
    fn mensagem_para_subagente_liga_por_texto_e_horario() {
        let mut db = Fake::default();
        db.parents.push(("filho".into(), "pai".into()));
        db.add("filho", CommsEvent::ChildOf { key: "path:pai".into(), parent: "pai".into(), agent_type: None, label: None, at: None });
        // Dois envios com o mesmo texto: cada um fica com o recebimento mais próximo no tempo.
        db.add("pai", sent("filho", "Retome o lote 1.", "2026-11-23T20:00:00Z"));
        db.add("pai", sent("filho", "Retome o lote 1.", "2026-11-23T20:05:00Z"));
        db.add("pai", sent("filho", "Outro texto", "2026-11-23T20:06:00Z"));
        db.add("filho", from_parent("Retome o lote 1.", "2026-11-23T20:05:01Z"));
        db.add("filho", from_parent("Retome o lote 1.", "2026-11-23T20:00:01Z"));

        let pai = session_view(&db, AgentKind::ClaudeCode, "pai").unwrap();
        let got: Vec<_> = pai.messages.iter().map(|m| (m.confidence, m.delivered_at.map(|t| t.to_rfc3339()))).collect();
        assert_eq!(
            got,
            [
                (Confidence::Inferred, Some("2026-11-23T20:00:01+00:00".into())),
                (Confidence::Inferred, Some("2026-11-23T20:05:01+00:00".into())),
                (Confidence::Unresolved, None),
            ]
        );
        assert_eq!(pai.messages[0].to, Some(NodeRef::Session { agent: AgentKind::ClaudeCode, id: "filho".into() }));

        // Do lado do filho, a mesma mensagem com o mesmo id (a árvore junta as duas pontas).
        let filho = session_view(&db, AgentKind::ClaudeCode, "filho").unwrap();
        assert_eq!(filho.messages.len(), 2);
        let first = &filho.messages[0];
        assert_eq!((first.id.as_str(), first.confidence), ("claude_code:pai:1", Confidence::Inferred));
        assert_eq!(first.from, Some(NodeRef::Session { agent: AgentKind::ClaudeCode, id: "pai".into() }));
        assert_eq!(pai.messages[0].id, first.id);
    }

    #[test]
    fn recebimento_fora_da_janela_nao_liga() {
        let mut db = Fake::default();
        db.parents.push(("filho".into(), "pai".into()));
        db.add("pai", sent("filho", "Retome.", "2026-11-23T20:00:00Z"));
        db.add("filho", from_parent("Retome.", "2026-11-23T20:30:00Z"));
        let pai = session_view(&db, AgentKind::ClaudeCode, "pai").unwrap();
        assert_eq!((pai.messages[0].confidence, pai.messages[0].status), (Confidence::Unresolved, MessageStatus::Sent));
    }

    #[test]
    fn claude_mensagem_do_pai_para_o_subagente() {
        // Linhas reais (encurtadas) de um `SendMessage` com o `agentId` e da chegada no subagente.
        let mut state = CommsState::default();
        let out = lines(
            &[
                r#"{"type":"assistant","timestamp":"2026-11-23T20:01:53.607Z","message":{"content":[{"type":"tool_use","id":"toolu_016E","name":"SendMessage","input":{"to":"ac567771102a7a7e0","summary":"Retomar os lotes","message":"Retome a indexação a partir do lote 1."}}]}}"#,
                r#"{"type":"user","timestamp":"2026-11-23T20:01:53.700Z","message":{"content":[{"tool_use_id":"toolu_016E","type":"tool_result","content":[{"type":"text","text":"{\"success\":true,\"message\":\"Resuming agent ac56777\",\"resumedAgentId\":\"ac567771102a7a7e0\"}"}]}]},"toolUseResult":{"success":true,"resumedAgentId":"ac567771102a7a7e0"}}"#,
                r#"{"isSidechain":true,"agentId":"ac567771102a7a7e0","type":"user","isMeta":true,"timestamp":"2026-11-23T20:01:53.752Z","origin":{"kind":"coordinator"},"message":{"role":"user","content":"The coordinator sent a message while you were working:\nRetome a indexação a partir do lote 1."}}"#,
            ],
            &mut state,
        );
        assert!(matches!(&out[0], CommsEvent::Sent { key: None, failed: false, to, .. } if to == "ac567771102a7a7e0"));
        assert!(matches!(&out[1], CommsEvent::Received { key: None, body: Some(b), .. } if b == "Retome a indexação a partir do lote 1."));
    }

    #[test]
    fn relatorio_final_do_subagente_liga_pelo_agent_id() {
        // Linha real (encurtada) da entrega do relatório de um subagente assíncrono ao pai.
        let handback = r#"{"type":"attachment","timestamp":"2026-11-23T14:25:27.370Z","attachment":{"type":"queued_command","prompt":"…","delivery_id":"d-9","origin":{"kind":"peer","from":"ada9aee52bab026d0","senderTaskId":"ada9aee52bab026d0","name":"web-fetch","body":"[Subagent hand-back] The text below is the final report…","handback":true,"handbackReportText":"Relatório: conectores do CocoIndex","handbackToolUseId":"toolu_014X"}}}"#;
        let remove = r#"{"type":"queue-operation","operation":"remove","timestamp":"2026-11-23T14:25:28Z","deliveryId":"d-9"}"#;
        let mut db = Fake::default();
        db.parents.push(("ada9aee52bab026d0".into(), "pai".into()));
        for event in lines(&[handback, remove], &mut CommsState::default()) {
            db.add("pai", event);
        }
        db.add("ada9aee52bab026d0", CommsEvent::ChildOf { key: "toolu_0162".into(), parent: "pai".into(), agent_type: None, label: None, at: None });

        let pai = session_view(&db, AgentKind::ClaudeCode, "pai").unwrap();
        let [m] = &pai.messages[..] else { panic!("{:?}", pai.messages) };
        assert!(m.handback);
        assert_eq!(m.from, Some(NodeRef::Session { agent: AgentKind::ClaudeCode, id: "ada9aee52bab026d0".into() }));
        assert_eq!((m.status, m.confidence, m.body.as_deref()), (MessageStatus::Read, Confidence::Exact, Some("Relatório: conectores do CocoIndex")));

        // O subagente mostra o mesmo relatório como enviado por ele.
        let filho = session_view(&db, AgentKind::ClaudeCode, "ada9aee52bab026d0").unwrap();
        assert_eq!(filho.messages, pai.messages);
    }

    #[test]
    fn linhas_desconhecidas_nao_geram_nada() {
        let out = lines(
            &[
                r#"{"type":"assistant","timestamp":"2026-11-25T01:00:00Z","message":{"content":[{"type":"tool_use","id":"t","name":"Bash","input":{}}]}}"#,
                r#"{"type":"queue-operation","operation":"enqueue","timestamp":"2026-11-25T01:00:00Z","content":"texto digitado"}"#,
                r#"{"type":"futuro","timestamp":"2026-11-25T01:00:00Z"}"#,
                r#"{"type":"user","message":{"content":"sem horário"},"origin":{"kind":"peer"}}"#,
            ],
            &mut CommsState::default(),
        );
        assert!(out.is_empty());
    }
}
