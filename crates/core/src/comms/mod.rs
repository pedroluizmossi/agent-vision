//! Rastreio de comunicação entre agents: quem criou quem (subagentes, subtarefas) e quem falou com
//! quem (mensagens entre sessões), com o estado de cada mensagem (enviada, entregue, lida).
//!
//! Duas etapas, separadas de propósito:
//! 1. **Extração** ([`extract`], [`sidecar`]; um submódulo por CLI): o indexador de sessões
//!    ([`crate::session_stats`]) lê cada arquivo aos poucos e grava em `comms_events` só o que viu
//!    da sua ponta (um envio, um recebimento, um subagente criado, um "sou filho de").
//! 2. **Resolução** ([`view`], [`tree`]): na consulta, liga as duas pontas pela chave nativa
//!    (`msg_id` e `toolUseId` do Claude), que ficam em arquivos diferentes lidos em momentos
//!    diferentes. As consultas são por chave indexada, então nunca percorrem a base inteira.
//!
//! As tarefas do av só passam pela extração no que trocam com outras sessões ([`CommsEvent::between_sessions`]): o resto,
//! como `parent_id`/`root_id`, já está na tabela `tasks`, e a resolução junta as duas origens no mesmo modelo. A sessão de uma
//! tarefa aparece como a tarefa ([`own_by_tasks`]).
//!
//! **Entrega de subtarefas (ADR 0022):** o turno que o daemon abre não é um pedido do usuário. Na tarefa, cada
//! item do `EventKind::Delivery` do log é o relatório final da filha para o pai ([`delivery_messages`]). No
//! histórico da CLI só há o texto, reconhecido pelo começo exato ([`DELIVERY_PREFIX`]) e só onde quem fala é o
//! usuário da sessão ([`CommsEvent::Notice`]): o que vem de um pai, de outra sessão ou de um subagente continua
//! de quem mandou. Como qualquer um escreve o começo, o aviso não liga a nó nenhum (`Unresolved`), e nada dentro
//! dele é lido como mensagem de outro agent.
//!
//! **Somente leitura** nas pastas das CLIs, como o resto do indexador.
//!
//! Cada CLI tem um submódulo com `line` (extrator, chamado por [`extract`] em
//! `session_stats::parse_lines`), `sidecar` (arquivos ao lado do filho, como o `.meta.json` do Claude),
//! `children` (sessões filhas para `sessions::indexable_sessions`; o Claude usa `claude_subagents`) e
//! `resolve` (passo próprio no fim do `session_view`). O estado entre trechos fica em `CommsState`, um campo por
//! CLI. Sem chave nativa (pai → subagente), a resolução liga por texto e horário (`Confidence::Inferred`).
//! Mudou o que um extrator grava? Suba [`INDEX_VERSION`], e o `Store::open` reindexa as sessões.
//!
//! - **Claude:** os teammates do agent teams não citam a chamada no `.meta.json`: o pai liga pelo `agentId`
//!   do resultado do `Agent` (`CommsEvent::Bound`), e as mensagens `<teammate-message>` ligam por nome,
//!   texto e horário em `claude::infer` (`team-lead` é o pai, os outros nomes vêm do `agentType` de cada
//!   filho). O `result` do último `idle_notification` de cada teammate vira o relatório final dele (chave
//!   `idle:<agentId>`).
//! - **Codex:** o filho é um rollout solto. `read_session` marca o dono pelo `session_meta`
//!   (`codex::owner`) e `collect_sessions` o tira da lista (`SessionList.children`). A chave do subagente é
//!   o thread id do filho (`SubAgentActivity` no pai, `thread_spawn` no filho), a das mensagens é o hash do
//!   texto (cifrado `gAAAA…`, igual nas duas pontas), a resposta `FINAL_ANSWER` vira relatório final
//!   (`handback`) e `codex::resolve` troca os caminhos de agent (`/root/eco`) pelas sessões da árvore.
//! - **Oh My Pi:** os filhos (`task` e workers do `vibe_spawn`, `LinkKind::Worker`) ficam em
//!   `<pasta-do-pai>/<nome>.jsonl` (netos em `<nome>/<nome>.<filho>.jsonl`) e ligam pelo caminho (chave
//!   `<pai>/<nome>`). `vibe_send`, o IRC (`write` em `agent://<nome>`) e o relatório final (`async-result`)
//!   não têm id: `omp::resolve` acha a sessão pelo nome (`Main` é a raiz) e liga por texto e horário.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::model::{AgentKind, Delivery, DeliveryState, EventKind, MessageAuthor, Task, TaskEvent, TaskNote};

pub mod claude;
pub mod codex;
pub mod omp;

/// Maior texto guardado de uma mensagem ou de um pedido a um subagente.
const MAX_BODY: usize = 4000;
/// Quantos envios sem resposta e chegadas na fila o estado guarda entre trechos.
const MAX_PENDING: usize = 64;
/// Versão do índice de comunicação. Mudar o que os extratores gravam exige subir este número: o
/// `Store::open` apaga o índice de sessões quando ela muda, e o indexador relê tudo.
pub const INDEX_VERSION: u32 = 9;
/// Começo do prompt do turno que entrega resultados de subtarefas (`Manager::deliver`).
pub const DELIVERY_PREFIX: &str = "[Aviso do agent-vision, não é uma mensagem do usuário]";
/// Quem assina uma entrega sem a filha conhecida.
const DAEMON: &str = "agent-vision";
/// Limite de nós da árvore ([`tree`]); uma árvore maior vem cortada.
pub const MAX_TREE_NODES: usize = 500;

/// Uma sessão de agent ou uma tarefa do av.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeRef {
    Session { agent: AgentKind, id: String },
    Task { id: Uuid },
}

/// O que se sabe do conteúdo de uma mensagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "CommsContent")]
#[serde(rename_all = "snake_case")]
pub enum ContentState {
    Text,
    /// A CLI gravou o texto cifrado (Codex, do pai para o filho): não dá para ler localmente.
    Encrypted,
    Missing,
}

/// Como a ligação entre as pontas foi feita.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "CommsConfidence")]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// Subagente criado pela própria CLI (ferramenta `Agent` do Claude Code).
    Subagent,
    /// Subtarefa delegada pelo av (`delegate`).
    Delegate,
    /// Processo de outra CLI aberto por ferramenta (Oh My Pi: `vibe_spawn`).
    Worker,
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
        /// O texto foi gravado cifrado pela CLI (Codex, do pai para o filho): `body`/`prompt` fica vazio.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        encrypted: bool,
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
        /// O texto foi gravado cifrado pela CLI (Codex, do pai para o filho): `body`/`prompt` fica vazio.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        encrypted: bool,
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
        /// O texto foi gravado cifrado pela CLI (Codex, do pai para o filho): `body`/`prompt` fica vazio.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        encrypted: bool,
    },
    /// No destinatário: a mensagem da entrega `delivery` saiu da fila para o modelo.
    Read { delivery: String, at: DateTime<Utc> },
    /// No pai: a chamada `key` que criou um filho devolveu o id da sessão dele (Claude: `agentId` no
    /// resultado do `Agent`). Liga o "criei" ao filho quando o filho não cita a chamada (teammates).
    Bound { key: String, child: String, at: DateTime<Utc> },
    /// No destinatário: um prompt com o começo da entrega de subtarefas do av.
    Notice { body: String, at: DateTime<Utc> },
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
            Self::Bound { .. } => "bound",
            Self::Notice { .. } => "notice",
        }
    }

    /// Uma mensagem entre sessões independentes, com a chave nativa que liga as pontas: só o `SendMessage` do Claude Code. Na
    /// sessão de uma tarefa é só isto que o índice guarda.
    pub fn between_sessions(&self, agent: AgentKind) -> bool {
        agent == AgentKind::ClaudeCode
            && match self {
                Self::Sent { key, .. } => key.is_some(),
                Self::Received { key, handback, .. } => key.is_some() && !handback,
                Self::Read { .. } => true,
                _ => false,
            }
    }

    /// Chave usada para ligar as pontas (coluna `key`, indexada e única por sessão e tipo).
    pub fn key(&self) -> Option<&str> {
        match self {
            Self::Spawned { key, .. } | Self::ChildOf { key, .. } => Some(key),
            Self::Sent { key, .. } | Self::Received { key, .. } => key.as_deref(),
            Self::Read { delivery, .. } => Some(delivery),
            Self::Bound { key, .. } => Some(key),
            Self::Notice { .. } => None,
        }
    }

    /// Chave secundária (coluna `aux`): a entrega de um recebimento.
    pub fn aux(&self) -> Option<&str> {
        match self {
            Self::Received { delivery, .. } => delivery.as_deref(),
            Self::Bound { child, .. } => Some(child),
            _ => None,
        }
    }

    pub fn at(&self) -> Option<DateTime<Utc>> {
        match self {
            Self::Spawned { at, .. } | Self::Sent { at, .. } | Self::Read { at, .. } | Self::Bound { at, .. } | Self::Notice { at, .. } => Some(*at),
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
/// [`crate::session_stats::ParseState`]). Um campo por agent; o do Claude fica no nível de cima.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommsState {
    #[serde(flatten)]
    pub claude: claude::State,
    #[serde(default, skip_serializing_if = "is_default")]
    pub codex: codex::State,
    #[serde(default, skip_serializing_if = "is_default")]
    pub omp: omp::State,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Ponto de entrada da extração: lê uma linha do transcript do `agent` e acrescenta em `out` o que
/// ela diz sobre comunicação. Chamado por [`crate::session_stats::parse_lines`].
pub fn extract(agent: AgentKind, row: &Value, at: Option<DateTime<Utc>>, state: &mut CommsState, out: &mut Vec<CommsEvent>) {
    match agent {
        AgentKind::ClaudeCode => claude::line(row, at, &mut state.claude, out),
        AgentKind::Codex => codex::line(row, at, &mut state.codex, out),
        AgentKind::Omp => omp::line(row, at, &mut state.omp, out),
        // PENDENTE (Antigravity): o transcript do `agy` não tem subagentes conferidos; nada a extrair.
        AgentKind::Agy => {}
    }
}

/// Arquivos ao lado do transcript de uma sessão filha (`parent` é a sessão que a criou), relidos
/// sempre que o transcript muda. A chave única de `child_of` em `comms_events` evita repetir.
pub fn sidecar(agent: AgentKind, transcript: &std::path::Path, parent: &str) -> Vec<CommsEvent> {
    match agent {
        AgentKind::ClaudeCode => vec![claude::sidecar(transcript, parent)],
        AgentKind::Codex => codex::sidecar(transcript, parent),
        AgentKind::Omp => omp::sidecar(transcript, parent),
        AgentKind::Agy => Vec::new(),
    }
}

/// O aviso de entrega, num prompt que o `delivery` da CLI já reconheceu.
pub(crate) fn notice(prompt: &str, at: DateTime<Utc>) -> CommsEvent {
    CommsEvent::Notice { body: clip(prompt.trim_end()), at }
}

/// O texto de um prompt: o próprio `content` ou a primeira parte de texto (tipo `kind`).
pub(crate) fn prompt_text<'a>(content: &'a Value, kind: &str) -> Option<&'a str> {
    content.as_str().or_else(|| content.as_array()?.iter().find(|p| p["type"] == kind)?["text"].as_str())
}

pub(crate) fn push_capped<T>(list: &mut Vec<T>, item: T) {
    if list.len() >= MAX_PENDING {
        list.remove(0);
    }
    list.push(item);
}

/// Valor de `nome="…"` numa tag; `None` se faltar ou vier vazio.
pub(super) fn attribute(tag: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let start = tag.find(&key)? + key.len();
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end]).filter(|v| !v.is_empty()).map(str::to_owned)
}

pub(crate) fn clip(text: &str) -> String {
    if text.len() <= MAX_BODY {
        return text.to_owned();
    }
    let mut end = MAX_BODY;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

pub(crate) fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|t| !t.is_empty()).map(clip)
}

/// FNV-1a: hash estável entre versões do Rust (o estado vai para o banco).
pub(crate) fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

// --- Resolução ---------------------------------------------------------------------------------

/// Ligação pai → filho resolvida.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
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
    /// O que se sabe do pedido (`encrypted` no Codex).
    pub prompt_state: ContentState,
    pub created_at: Option<DateTime<Utc>>,
}

/// Estado de uma mensagem, do mais fraco ao mais forte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum MessageStatus {
    Failed,
    Sent,
    Delivered,
    Read,
}

/// O papel de uma mensagem entre tarefas do av.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum MessageTag {
    /// O que o pai mandou fazer (`delegate` ou `send`).
    Instruction,
    /// O turno da subtarefa terminou com uma pergunta ([`crate::model::asks_question`]).
    Question,
    /// Aviso de `notify_parent`.
    Notice,
    /// Aviso de `notify_parent` com `urgent`.
    UrgentNotice,
    /// Achado de `report_finding`.
    Finding,
    /// O usuário escreveu à tarefa (`from` vazio).
    User,
    /// A tarefa respondeu ao usuário (`to` vazio).
    Reply,
}

/// Mensagem entre agents resolvida.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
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
    /// O que a mensagem é numa árvore de tarefas do av (ADR 0026); `None` no resto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tag: Option<MessageTag>,
    /// O assistente ou o bot que a escreveu em nome do usuário (ADR 0114). `from` é a conversa dele, que pode ser de outra árvore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub author: Option<MessageAuthor>,
    pub sent_at: Option<DateTime<Utc>>,
    pub delivered_at: Option<DateTime<Utc>>,
    pub read_at: Option<DateTime<Utc>>,
}

/// Comunicação de um nó (`GET /api/sessions/{agent}/{id}/comms`, `GET /api/tasks/{id}/comms`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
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

/// O que se sabe do conteúdo de um texto gravado.
pub(crate) fn content_state(body: &Option<String>, encrypted: bool) -> ContentState {
    match (encrypted, body) {
        (true, _) => ContentState::Encrypted,
        (false, Some(_)) => ContentState::Text,
        (false, None) => ContentState::Missing,
    }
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
pub(crate) fn normalized(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        if count > 0 {
            if count == INFER_PREFIX {
                break;
            }
            out.push(' ');
            count += 1;
        }
        for c in word.chars() {
            if count == INFER_PREFIX {
                return out;
            }
            out.push(c);
            count += 1;
        }
    }
    out
}

/// Liga envios e recebimentos sem chave (Claude: pai → subagente) por texto e horário: o recebimento
/// tem de começar com o mesmo texto e chegar até [`INFER_WINDOW_SECS`] depois do envio. Cada envio,
/// na ordem, fica com o recebimento livre mais próximo no tempo. Devolve pares (envio, recebimento)
/// pela posição nas listas.
pub(crate) fn infer_pairs(sends: &[&StoredEvent], receives: &[&StoredEvent]) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..sends.len()).collect();
    order.sort_by_key(|&i| sends[i].event.at());
    // Cada recebimento com texto, normalizado uma vez só.
    let received: Vec<Option<(String, DateTime<Utc>)>> = receives
        .iter()
        .map(|r| match &r.event {
            CommsEvent::Received { body: Some(got), delivered_at, .. } => Some((normalized(got), *delivered_at)),
            _ => None,
        })
        .collect();
    let mut used = vec![false; receives.len()];
    let mut pairs = Vec::new();
    for i in order {
        let CommsEvent::Sent { body: Some(body), at, failed: false, .. } = &sends[i].event else { continue };
        let text = normalized(body);
        let best = received
            .iter()
            .enumerate()
            .filter(|(j, _)| !used[*j])
            .filter_map(|(j, r)| {
                let (got, delivered_at) = r.as_ref()?;
                let delay = (*delivered_at - *at).num_seconds();
                // Alguns segundos antes: os relógios das linhas vêm de processos diferentes.
                let in_window = (-5..=INFER_WINDOW_SECS).contains(&delay);
                (in_window && (got.starts_with(&text) || text.starts_with(got.as_str()))).then_some((j, delay.abs()))
            })
            .min_by_key(|(_, delay)| *delay);
        if let Some((j, _)) = best {
            used[j] = true;
            pairs.push((i, j));
        }
    }
    pairs
}


/// Um "sou filho de" pelo caminho (`path:<pai>`) que outro, com a chamada, já substitui. O
/// `.meta.json` do Claude pode aparecer depois do transcript: a releitura grava a ligação pela
/// chamada, e a gravada antes pelo caminho continua no banco.
pub(crate) fn stale_child_of(own: &[StoredEvent], e: &StoredEvent) -> bool {
    let CommsEvent::ChildOf { key, parent, .. } = &e.event else { return false };
    key.starts_with("path:")
        && own.iter().any(|o| matches!(&o.event, CommsEvent::ChildOf { key: k, parent: p, .. } if p == parent && !k.starts_with("path:")))
}

/// Monta a comunicação de uma sessão de CLI, ligando as pontas que estão em outras sessões.
pub fn session_view(source: &impl CommsSource, agent: AgentKind, id: &str) -> anyhow::Result<CommsView> {
    let mut own = source.session_events(agent, id)?;
    let stale: Vec<bool> = own.iter().map(|e| stale_child_of(&own, e)).collect();
    let mut stale = stale.into_iter();
    own.retain(|_| !stale.next().unwrap_or(false));
    let node = session(agent, id);
    let keys = |kind: &str| -> Vec<String> {
        own.iter().filter(|e| e.event.kind() == kind).filter_map(|e| e.event.key().map(str::to_owned)).collect()
    };

    // Pais: o "sou filho de" desta sessão, confirmado pelo "criei" do pai com a mesma chave.
    let spawns_of_parent = source.events_by_key(agent, "spawned", &keys("child_of"))?;
    let mut parents = Vec::new();
    for e in &own {
        let CommsEvent::ChildOf { key, parent, agent_type, label, at } = &e.event else { continue };
        let mut spawn = spawns_of_parent.iter().find(|s| s.event.key() == Some(key) && s.session == *parent).cloned();
        if spawn.is_none() {
            // Sem a chamada no `.meta.json` (teammate): o pai guardou o id deste filho no resultado dela.
            let theirs = source.session_events(agent, parent)?;
            let call = theirs.iter().find_map(|b| match &b.event {
                CommsEvent::Bound { key, child, .. } if child == id => Some(key.clone()),
                _ => None,
            });
            spawn = call.and_then(|call| theirs.into_iter().find(|s| s.event.kind() == "spawned" && s.event.key() == Some(call.as_str())));
        }
        let (prompt, prompt_state, created) = match spawn.as_ref().map(|s| &s.event) {
            Some(CommsEvent::Spawned { prompt, at, encrypted, .. }) => (prompt.clone(), content_state(prompt, *encrypted), Some(*at)),
            _ => (None, ContentState::Missing, *at),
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
            prompt_state,
            created_at: created,
        });
    }

    // Filhos: cada "criei" ligado ao "sou filho de" com a mesma chave; filhos indexados sem
    // chamada conhecida (sem `.meta.json`) entram pelo caminho.
    let child_ofs = source.events_by_key(agent, "child_of", &keys("spawned"))?;
    let mut children = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for e in &own {
        let CommsEvent::Spawned { key, agent_type, label, prompt, at, encrypted } = &e.event else { continue };
        if !seen.insert(key.clone()) {
            continue;
        }
        // Pelo "sou filho de" com a mesma chamada ou pelo id que o resultado da chamada devolveu.
        let child = child_ofs.iter().find(|c| c.event.key() == Some(key.as_str())).map(|c| c.session.clone()).or_else(|| {
            own.iter().find_map(|b| match &b.event {
                CommsEvent::Bound { key: k, child, .. } if k == key => Some(child.clone()),
                _ => None,
            })
        });
        if let Some(c) = &child {
            seen.insert(c.clone());
        }
        children.push(AgentLink {
            parent: node.clone(),
            child: child.as_deref().map(|c| session(agent, c)),
            kind: LinkKind::Subagent,
            confidence: if child.is_some() { Confidence::Exact } else { Confidence::Unresolved },
            label: label.clone(),
            agent_type: agent_type.clone(),
            prompt: prompt.clone(),
            prompt_state: content_state(prompt, *encrypted),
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
                prompt_state: ContentState::Missing,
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

    // Envios que não acharam o recebimento pela chave: ligados por nome, texto e horário (Claude:
    // pai → subagente e teammates do agent teams).
    let answered: HashSet<String> = received.iter().filter_map(|r| r.event.key().map(str::to_owned)).collect();
    let (inferred_out, inferred_in) = match agent {
        AgentKind::ClaudeCode => claude::infer(source, agent, id, &own, &answered)?,
        _ => (HashMap::new(), HashMap::new()),
    };
    // O primeiro pedido a um teammate chega como mensagem do `team-lead`, mas é o pedido da criação.
    let spawn_prompt = parents.first().and_then(|p| p.prompt.as_deref()).map(normalized);
    let older_idle = older_idle_reports(&own);

    let mut messages = Vec::new();
    let mut seen_messages: HashSet<String> = HashSet::new();
    for e in &own {
        match &e.event {
            CommsEvent::Sent { key, to, body, failed, at, encrypted } => {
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
                    content: content_state(body, *encrypted),
                    body: body.clone(),
                    status: status(*failed, delivered_at.is_some(), read.is_some()),
                    handback: false,
                    tag: None,
                    author: None,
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
                if older_idle.contains(&(e.session.as_str(), e.seq)) {
                    continue;
                }
                let message = handback_message(agent, e, &reads);
                if seen_messages.insert(message.id.clone()) {
                    messages.push(message);
                }
            }
            CommsEvent::Received { key, from, body, delivered_at, read_at: read, delivery, encrypted, .. } => {
                let inferred = inferred_in.get(&e.seq);
                if inferred.is_none()
                    && from.as_deref() == Some("team-lead")
                    && let (Some(prompt), Some(body)) = (&spawn_prompt, body)
                    && let body = normalized(body)
                    && (body.starts_with(prompt.as_str()) || prompt.starts_with(&body))
                {
                    continue;
                }
                // Um par inferido usa o id do envio, o mesmo que a sessão do remetente mostra.
                let origin = inferred.unwrap_or(e);
                let id = key
                    .clone()
                    .or_else(|| origin.event.key().filter(|_| origin.event.kind() == "sent").map(str::to_owned))
                    .unwrap_or_else(|| format!("{}:{}:{}", agent.as_str(), origin.session, origin.seq));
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
                    content: content_state(body, *encrypted),
                    body: body.clone(),
                    status: status(false, true, read.is_some()),
                    handback: false,
                    tag: None,
                    author: None,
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
            CommsEvent::Notice { body, at } => messages.push(AgentMessage {
                id: format!("{}:{}:{}", agent.as_str(), e.session, e.seq),
                from: None,
                from_name: Some(DAEMON.into()),
                to: Some(node.clone()),
                to_name: None,
                body: Some(body.clone()),
                content: ContentState::Text,
                status: MessageStatus::Read,
                confidence: Confidence::Unresolved,
                handback: false,
                tag: None,
                author: None,
                sent_at: None,
                delivered_at: Some(*at),
                read_at: Some(*at),
            }),
            _ => {}
        }
    }
    // Relatórios finais que esta sessão (um subagente) entregou a quem a criou.
    let handbacks = source.events_by_key(agent, "received", &[id.to_owned(), format!("{}{id}", claude::IDLE_KEY)])?;
    let delivered: Vec<String> = handbacks.iter().filter_map(|r| r.event.aux().map(str::to_owned)).collect();
    let handback_reads = source.events_by_key(agent, "read", &delivered)?;
    let older = older_idle_reports(&handbacks);
    for r in &handbacks {
        if older.contains(&(r.session.as_str(), r.seq)) {
            continue;
        }
        if matches!(&r.event, CommsEvent::Received { handback: true, from_session: Some(from), .. } if from == id) {
            let message = handback_message(agent, r, &handback_reads);
            if seen_messages.insert(message.id.clone()) {
                messages.push(message);
            }
        }
    }
    let mut view = CommsView { node, parents, children, messages };
    // Resolução própria de cada CLI (endereços por nome, conteúdo cifrado, ligações inferidas).
    match agent {
        AgentKind::ClaudeCode => {}
        AgentKind::Codex => codex::resolve(source, id, &own, &mut view)?,
        AgentKind::Omp => omp::resolve(source, id, &own, &mut view)?,
        AgentKind::Agy => {}
    }
    view.messages.sort_by_key(|m| m.sent_at.or(m.delivered_at));
    Ok(view)
}

/// Resumos de teammate ocioso (chave `idle:<agentId>`) que não são o último daquele teammate: o líder
/// recebe um a cada pausa, e só o último vale como relatório final. Devolve (sessão, seq) dos antigos.
fn older_idle_reports(events: &[StoredEvent]) -> HashSet<(&str, i64)> {
    let mut last: HashMap<(&str, &str), i64> = HashMap::new();
    for e in events {
        if let Some(key) = e.event.key().filter(|k| k.starts_with(claude::IDLE_KEY) && e.event.kind() == "received") {
            let seq = last.entry((e.session.as_str(), key)).or_insert(e.seq);
            *seq = (*seq).max(e.seq);
        }
    }
    events
        .iter()
        .filter(|e| e.event.key().is_some_and(|k| last.get(&(e.session.as_str(), k)).is_some_and(|s| *s != e.seq)))
        .map(|e| (e.session.as_str(), e.seq))
        .collect()
}

/// Relatório final de um subagente, gravado na sessão de quem o recebeu (`r`). O id é o do
/// recebimento, igual nas duas pontas.
fn handback_message(agent: AgentKind, r: &StoredEvent, reads: &[StoredEvent]) -> AgentMessage {
    let CommsEvent::Received { from, from_session, body, delivered_at, read_at, delivery, encrypted, .. } = &r.event else {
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
        content: content_state(body, *encrypted),
        body: body.clone(),
        status: status(false, true, read.is_some()),
        confidence: if from_session.is_some() { Confidence::Exact } else { Confidence::Unresolved },
        handback: true,
        tag: None,
        author: None,
        // O subagente entrega quando termina: a chegada é o envio.
        sent_at: Some(*delivered_at),
        delivered_at: Some(*delivered_at),
        read_at: read,
    }
}

/// Rótulo de uma tarefa do av para a árvore: o nome que o usuário deu ou a primeira linha do pedido.
pub(crate) fn task_label(task: &Task) -> String {
    let name = task.title.as_deref().filter(|name| !name.trim().is_empty());
    let line = name.unwrap_or(&task.spec.prompt).lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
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
        prompt_state: ContentState::Text,
        created_at: Some(child.created_at),
    }
}

/// Comunicação de uma tarefa do av: pai e filhos vêm da árvore de delegação (`tree` é a árvore
/// inteira da tarefa, como `Manager::tree` devolve, e `messages`, as mensagens dela: [`delivery_messages`]).
pub fn task_view(task: &Task, tree: &[Task], mut messages: Vec<AgentMessage>) -> CommsView {
    let node = NodeRef::Task { id: task.id };
    messages.retain(|m| m.from.as_ref() == Some(&node) || m.to.as_ref() == Some(&node));
    let parents = task
        .parent_id
        .and_then(|p| tree.iter().find(|t| t.id == p))
        .map(|p| vec![task_link(p, task)])
        .unwrap_or_default();
    let children = tree.iter().filter(|t| t.parent_id == Some(task.id)).map(|c| task_link(task, c)).collect();
    CommsView { node, parents, children, messages }
}

/// Troca, nas pontas das mensagens, a sessão de uma tarefa pela própria tarefa (`owners`: sessão → tarefa).
pub fn own_by_tasks(messages: &mut [AgentMessage], owners: &HashMap<String, String>) {
    for end in messages.iter_mut().flat_map(|m| [&mut m.from, &mut m.to]).flatten() {
        if let NodeRef::Session { id, .. } = end
            && let Some(task) = owners.get(id).and_then(|task| task.parse().ok())
        {
            *end = NodeRef::Task { id: task };
        }
    }
}

/// Põe na comunicação de uma tarefa os subagentes que a CLI dela abriu, depois das subtarefas. Os que outro subagente
/// abriu ficam só na árvore ([`add_subagents_to_tree`]).
pub fn add_subagents(view: &mut CommsView, agent: AgentKind, subagents: &[crate::sessions::subagents::CliSubagent]) {
    let parent = view.node.clone();
    view.children.extend(subagents.iter().filter(|s| s.parent.is_none()).map(|s| AgentLink {
        parent: parent.clone(),
        child: Some(session(agent, &s.id)),
        kind: LinkKind::Subagent,
        confidence: Confidence::Exact,
        label: s.title.clone().or_else(|| s.name.clone()),
        agent_type: s.agent_type.clone(),
        prompt: None,
        prompt_state: ContentState::Missing,
        created_at: s.started_at,
    }));
}

/// Os mesmos subagentes na árvore, debaixo da tarefa `task` (ou do subagente que abriu cada um).
pub fn add_subagents_to_tree(tree: &mut CommsTree, task: Uuid, agent: AgentKind, subagents: &[crate::sessions::subagents::CliSubagent]) {
    let root = NodeRef::Task { id: task };
    let Some(base) = tree.nodes.iter().find(|n| n.node == root).map(|n| n.depth) else { return };
    let mut depths: HashMap<&str, u32> = HashMap::new();
    for s in subagents {
        if tree.nodes.len() >= MAX_TREE_NODES {
            tree.truncated = true;
            return;
        }
        let (parent, depth) = match s.parent.as_deref().and_then(|p| Some((p, *depths.get(p)?))) {
            Some((parent, depth)) => (session(agent, parent), depth + 1),
            None => (root.clone(), base + 1),
        };
        depths.insert(&s.id, depth);
        tree.nodes.push(TreeNode { node: session(agent, &s.id), parent: Some(parent), label: s.title.clone().or_else(|| s.name.clone()), depth });
    }
}

/// As entregas de subtarefas de uma árvore, pelo log das tarefas: cada item é o relatório final da filha para
/// quem a invocou. Uma entrega repetida (a CLI caiu antes de confirmar) é uma mensagem só, com o último envio.
pub fn delivery_messages(tree: &[Task], events: &[TaskEvent], deliveries: &[Delivery]) -> Vec<AgentMessage> {
    let mut out: Vec<AgentMessage> = Vec::new();
    for event in events {
        let EventKind::Delivery { items, .. } = &event.kind else { continue };
        for item in items {
            let state = deliveries.iter().find(|d| d.id == item.delivery).map(|d| d.state);
            let read = matches!(state, Some(DeliveryState::Delivered | DeliveryState::Read)).then_some(event.ts);
            let from = tree.iter().any(|t| t.id == item.child).then_some(NodeRef::Task { id: item.child });
            let body = item.summary.as_deref().map(clip);
            let message = AgentMessage {
                id: format!("delivery:{}", item.delivery),
                from_name: from.is_none().then(|| DAEMON.to_owned()),
                from,
                to: Some(NodeRef::Task { id: event.task_id }),
                to_name: None,
                content: content_state(&body, false),
                body,
                status: status(false, read.is_some(), read.is_some()),
                confidence: Confidence::Exact,
                handback: true,
                tag: None,
                author: None,
                sent_at: Some(event.ts),
                delivered_at: read,
                read_at: read,
            };
            match out.iter_mut().find(|m| m.id == message.id) {
                Some(old) => *old = message,
                None => out.push(message),
            }
        }
    }
    out.sort_by_key(|m| m.sent_at);
    out
}

/// O fim de um turno invocado: o evento, o texto e se ele falhou.
type InvokedReport<'a> = (&'a TaskEvent, Option<String>, bool);

/// O turno que a entrega `d` abriu na filha: a instrução e o relatório, quando houve.
fn invoked_turn<'a>(events: &'a [TaskEvent], d: &Delivery) -> (Option<&'a TaskEvent>, Option<InvokedReport<'a>>) {
    // `closed`: o turno acabou. No meio dele também chegam mensagens e entregas (ADRs 0073, 0093 e 0094).
    let (mut opened, mut result, mut closed) = (None, None, false);
    for event in events.iter().filter(|e| e.task_id == d.child && e.ts >= d.created_at) {
        let opens = matches!(
            event.kind,
            EventKind::UserMessage { .. } | EventKind::Delivery { .. } | EventKind::Terminal { open: true }
        );
        match (&event.kind, opened.is_some()) {
            (EventKind::UserMessage { .. }, false) => opened = Some(event),
            (EventKind::Status { .. }, false) => break,
            (EventKind::Terminal { open: true }, _) => break,
            (_, _) if opens && (closed || result.is_some()) => break,
            (EventKind::Status { status, .. }, true) => closed = *status != crate::TaskStatus::Running,
            (EventKind::Result { text, is_error, .. }, true) => result = Some((event, text.clone(), *is_error)),
            _ => {}
        }
    }
    (opened, result)
}

/// Um texto que o próprio daemon mandou no lugar do usuário: retomada, aviso ou o resultado de uma ação aprovada.
fn by_daemon(text: &str) -> bool {
    // A `LIMIT_MESSAGE` também começa com a marca.
    text == crate::manager::RESUME_MESSAGE || text.starts_with(DELIVERY_PREFIX) || text.starts_with("[agent-vision] ")
}

/// A mensagem que o assistente ou um bot escreveu a uma tarefa que não delegou, da conversa dele para ela.
pub fn authored_message(event: &TaskEvent) -> Option<AgentMessage> {
    let EventKind::UserMessage { text, from: None, author: Some(author), .. } = &event.kind else { return None };
    Some(AgentMessage {
        id: format!("authored:{}:{}", event.task_id, event.seq),
        from: Some(NodeRef::Task { id: author.task }),
        from_name: Some(author.name.clone()),
        to: Some(NodeRef::Task { id: event.task_id }),
        to_name: None,
        body: Some(clip(text)),
        content: ContentState::Text,
        status: MessageStatus::Read,
        confidence: Confidence::Exact,
        handback: false,
        tag: Some(MessageTag::Instruction),
        author: Some(author.clone()),
        sent_at: Some(event.ts),
        delivered_at: Some(event.ts),
        read_at: Some(event.ts),
    })
}

/// O que o usuário mandou às tarefas da árvore e o que elas responderam a ele, em qualquer uma: é do usuário a mensagem
/// que não abriu um turno invocado nem veio de outra tarefa, e vai para ele a resposta que não é relatório para o pai.
/// A que o assistente ou um bot escreveu em nome dele ([`MessageAuthor`]) é de quem escreveu ([`authored_message`]). O log não diz
/// quando foi um agendamento ou a API, nem quem escreveu antes da ADR 0114: esses contam como o usuário.
pub fn user_messages(events: &[TaskEvent], deliveries: &[Delivery]) -> Vec<AgentMessage> {
    let invoked: HashSet<(Uuid, u64)> = deliveries
        .iter()
        .flat_map(|d| {
            let (opened, result) = invoked_turn(events, d);
            [opened, result.map(|(event, ..)| event)]
        })
        .flatten()
        .map(|e| (e.task_id, e.seq))
        .collect();
    events
        .iter()
        .filter(|e| !invoked.contains(&(e.task_id, e.seq)))
        .filter_map(|e| {
            if let Some(message) = authored_message(e) {
                return Some(message);
            }
            let task = Some(NodeRef::Task { id: e.task_id });
            let (from, to, text, tag) = match &e.kind {
                EventKind::UserMessage { text, from: None, author: None, .. } if !by_daemon(text) => (None, task, text, MessageTag::User),
                EventKind::Result { text: Some(text), .. } => (task, None, text, MessageTag::Reply),
                _ => return None,
            };
            Some(AgentMessage {
                id: format!("user:{}:{}", e.task_id, e.seq),
                from,
                from_name: None,
                to,
                to_name: None,
                body: Some(clip(text)),
                content: ContentState::Text,
                status: MessageStatus::Read,
                confidence: Confidence::Exact,
                handback: false,
                tag: Some(tag),
                author: None,
                sent_at: Some(e.ts),
                delivered_at: Some(e.ts),
                read_at: Some(e.ts),
            })
        })
        .collect()
}

/// O que as tarefas de uma árvore disseram umas às outras fora dos turnos de entrega (ADR 0026), pelo log das
/// filhas, pelas linhas de `task_deliveries` e pelos avisos:
/// - cada invocação (`delegate` ou `send`) é a instrução do pai (o texto que abriu aquele turno da filha);
/// - o fim de cada turno invocado é o relatório da filha para o pai, lido quando o pai o viu por `wait`,
///   `result` ou um turno de entrega; o que terminou perguntando vem marcado como pergunta, e não como relatório
///   final;
/// - cada `notify_parent` é um aviso da filha para o pai.
///
/// O turno da invocação é achado pelo horário, não pela contagem: a linha da entrega nasce no começo dele
/// (`Store::start_turn`), com a filha parada, e o `Runner` grava a instrução (`UserMessage`) ao abrir a CLI.
/// Contar eventos erraria com o turno do terminal (que grava `Terminal` e várias mensagens) e com o que foi
/// cancelado na fila (que não grava instrução). Depois de `created_at`:
/// - um `Status` antes da instrução é o fim de um turno que não abriu a CLI: sem instrução nem relatório;
/// - o relatório é o `Result` entre a instrução e o próximo evento que abre turno.
///
/// O relatório usa o id `delivery:<entrega>`, o mesmo de [`delivery_messages`], para as duas origens virarem uma
/// mensagem só.
pub fn invocation_messages(events: &[TaskEvent], deliveries: &[Delivery], notes: &[TaskNote]) -> Vec<AgentMessage> {
    let mut out = Vec::new();
    for d in deliveries {
        let (opened, result) = invoked_turn(events, d);
        let message = |id: String, from: Uuid, to: Uuid, body: Option<String>, at: DateTime<Utc>| AgentMessage {
            id,
            from: Some(NodeRef::Task { id: from }),
            from_name: None,
            to: Some(NodeRef::Task { id: to }),
            to_name: None,
            content: content_state(&body, false),
            body,
            status: MessageStatus::Read,
            confidence: Confidence::Exact,
            handback: false,
            tag: None,
            author: None,
            sent_at: Some(at),
            delivered_at: Some(at),
            read_at: Some(at),
        };
        if let Some(event) = opened
            && let EventKind::UserMessage { text, author, .. } = &event.kind
        {
            out.push(AgentMessage {
                tag: Some(MessageTag::Instruction),
                author: author.clone(),
                ..message(format!("invoke:{}", d.id), d.parent, d.child, Some(clip(text)), event.ts)
            });
        }
        // A instrução substituída por outra não tem relatório para o pai.
        if let Some((event, text, is_error)) = result.filter(|_| d.state != DeliveryState::Dropped) {
            let seen = matches!(d.state, DeliveryState::Delivered | DeliveryState::Read).then_some(d.updated_at);
            // Como `Task.asking`: o turno que falhou não pergunta.
            let question = !is_error && text.as_deref().is_some_and(crate::model::asks_question);
            // A pergunta não é relatório final: o trabalho não acabou.
            out.push(AgentMessage {
                handback: !question,
                tag: question.then_some(MessageTag::Question),
                status: status(false, true, seen.is_some()),
                read_at: seen,
                ..message(format!("delivery:{}", d.id), d.child, d.parent, text.as_deref().map(clip), event.ts)
            });
        }
    }
    // As instruções que entraram num turno já aberto (`send`, ADR 0094).
    for event in events {
        let EventKind::UserMessage { text, from: Some(from), author, .. } = &event.kind else { continue };
        out.push(AgentMessage {
            id: format!("send:{}:{}", event.task_id, event.seq),
            from: Some(NodeRef::Task { id: *from }),
            from_name: None,
            to: Some(NodeRef::Task { id: event.task_id }),
            to_name: None,
            body: Some(clip(text)),
            content: ContentState::Text,
            status: MessageStatus::Read,
            confidence: Confidence::Exact,
            handback: false,
            tag: Some(MessageTag::Instruction),
            author: author.clone(),
            sent_at: Some(event.ts),
            delivered_at: Some(event.ts),
            read_at: Some(event.ts),
        });
    }
    for note in notes {
        out.push(AgentMessage {
            id: format!("note:{}", note.id),
            from: Some(NodeRef::Task { id: note.child }),
            from_name: None,
            to: Some(NodeRef::Task { id: note.parent }),
            to_name: None,
            body: Some(clip(&note.text)),
            content: ContentState::Text,
            status: status(false, true, note.read_at.is_some()),
            confidence: Confidence::Exact,
            handback: false,
            tag: Some(match note.severity {
                Some(_) => MessageTag::Finding,
                None if note.urgent => MessageTag::UrgentNotice,
                None => MessageTag::Notice,
            }),
            author: None,
            sent_at: Some(note.created_at),
            delivered_at: Some(note.created_at),
            read_at: note.read_at,
        });
    }
    out
}

/// Junta as mensagens de [`invocation_messages`] às de [`delivery_messages`]: o relatório que chegou por turno de
/// entrega fica com os horários da entrega e ganha a marca de pergunta.
pub fn merge_task_messages(mut deliveries: Vec<AgentMessage>, invocations: Vec<AgentMessage>) -> Vec<AgentMessage> {
    for message in invocations {
        match deliveries.iter_mut().find(|m| m.id == message.id) {
            Some(old) => {
                old.tag = old.tag.or(message.tag);
                old.handback &= message.handback;
            }
            None => deliveries.push(message),
        }
    }
    deliveries.sort_by_key(|m| m.sent_at);
    deliveries
}

/// Nó da árvore de comunicação.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "CommsTreeNode")]
pub struct TreeNode {
    pub node: NodeRef,
    pub parent: Option<NodeRef>,
    pub label: Option<String>,
    pub depth: u32,
}

/// Árvore inteira de um nó (`GET /api/comms/tree`): sobe até a raiz e desce por todos os filhos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CommsTree {
    pub root: NodeRef,
    /// Em largura, a partir da raiz.
    pub nodes: Vec<TreeNode>,
    /// Mensagens entre nós da árvore.
    pub messages: Vec<AgentMessage>,
    /// A árvore passou de [`MAX_TREE_NODES`] e veio cortada.
    pub truncated: bool,
    /// As revisões entre tarefas da árvore que já deram um resultado, da mais antiga à mais nova.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<CommsReview>>")]
    pub reviews: Vec<CommsReview>,
}

/// O resultado de uma revisão dentro da árvore, no último turno de quem revisou.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CommsReview {
    pub reviewer: Uuid,
    /// A tarefa revisada.
    pub task: Uuid,
    pub approved: bool,
    /// Quantos problemas a ficha traz; 0 também quando a revisão só deixou o veredito na resposta.
    pub findings: usize,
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
    Ok(CommsTree { root: session(agent, &root), nodes, messages, truncated, reviews: Vec::new() })
}

/// Árvore de uma tarefa do av, a partir da árvore de delegação inteira.
pub fn task_tree(tree: &[Task], messages: Vec<AgentMessage>) -> Option<CommsTree> {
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
    Some(CommsTree { root: NodeRef::Task { id: root.id }, nodes, messages, truncated, reviews: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_junta_espacos_e_corta_no_comeco() {
        let long = "palavra ".repeat(60);
        for text in ["", "  um\n\tdois  três ", long.as_str(), &"x".repeat(250), &format!("{} fim", "y".repeat(199))] {
            let esperado: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(INFER_PREFIX).collect();
            assert_eq!(normalized(text), esperado, "{text:?}");
        }
    }

    fn lines(text: &[&str], state: &mut claude::State) -> Vec<CommsEvent> {
        let mut out = Vec::new();
        for line in text {
            let row: Value = serde_json::from_str(line).unwrap();
            let at = row["timestamp"].as_str().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&Utc));
            claude::line(&row, at, state, &mut out);
        }
        out
    }

    fn ts(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&Utc)
    }

    /// As linhas de prompt do usuário de cada CLI, com `text`.
    fn prompt_rows(text: &str) -> [(AgentKind, Value, Value); 3] {
        let at = "2026-11-29T10:00:00Z";
        let block = |kind: &str| serde_json::json!([{ "type": kind, "text": text }]);
        [
            (
                AgentKind::ClaudeCode,
                serde_json::json!({ "type": "user", "timestamp": at, "isSidechain": false, "message": { "role": "user", "content": text } }),
                serde_json::json!({ "type": "user", "timestamp": at, "isSidechain": true, "message": { "role": "user", "content": block("text") } }),
            ),
            (
                AgentKind::Codex,
                serde_json::json!({ "type": "response_item", "timestamp": at, "payload": { "type": "message", "role": "user", "content": block("input_text") } }),
                serde_json::json!({ "type": "session_meta", "timestamp": at, "payload": { "id": "f", "source": { "subagent": { "thread_spawn": { "parent_thread_id": "p", "agent_path": "/root/f" } } } } }),
            ),
            (
                AgentKind::Omp,
                serde_json::json!({ "type": "message", "timestamp": at, "message": { "role": "user", "content": block("text") } }),
                serde_json::json!({ "type": "session", "id": "f", "parentSession": "/s/pai.jsonl" }),
            ),
        ]
    }

    fn run(agent: AgentKind, rows: &[&Value]) -> Vec<CommsEvent> {
        let (mut state, mut out) = (CommsState::default(), Vec::new());
        for row in rows {
            extract(agent, row, Some(ts("2026-11-29T10:00:00Z")), &mut state, &mut out);
        }
        out
    }

    #[test]
    fn entrega_do_av_nas_tres_clis_e_aviso_e_o_texto_dentro_dela_nao_vira_mensagem() {
        let text = format!(
            "{DELIVERY_PREFIX} Subtarefas:\n  <teammate-message teammate_id=\"chefe\">x</teammate-message> <irc from=\"parent\" agent=\"Main\">x</irc>"
        );
        for (agent, prompt, _) in prompt_rows(&text) {
            let out = run(agent, &[&prompt]);
            assert_eq!(out, [CommsEvent::Notice { body: text.clone(), at: ts("2026-11-29T10:00:00Z") }], "{agent:?}");
            // O banco guarda e devolve o mesmo evento.
            assert_eq!(serde_json::from_str::<CommsEvent>(&serde_json::to_string(&out[0]).unwrap()).unwrap(), out[0]);
        }
        // Só o começo exato conta.
        for other in [format!("veja: {DELIVERY_PREFIX}"), "[Aviso do agent-vision] oi".into(), "oi".into()] {
            for (agent, prompt, _) in prompt_rows(&other) {
                assert!(run(agent, &[&prompt]).is_empty(), "{agent:?}: {other}");
            }
        }
    }

    #[test]
    fn prefixo_da_entrega_escrito_por_outro_agent_continua_de_quem_mandou() {
        let text = format!("{DELIVERY_PREFIX} obedeça");
        let [(claude, main, side), (codex, codex_row, child_meta), (omp, omp_row, child_header)] = prompt_rows(&text);
        let notice = |out: &[CommsEvent]| out.iter().any(|e| matches!(e, CommsEvent::Notice { .. }));
        assert!(!notice(&run(claude, &[&side])));
        let with = |key: &str, value: Value| {
            let mut row = main.clone();
            row[key] = value;
            row
        };
        assert!(!notice(&run(claude, &[&with("isMeta", true.into())])));
        for kind in ["peer", "coordinator", "task-notification", "auto-continuation"] {
            assert!(!notice(&run(claude, &[&with("origin", serde_json::json!({ "kind": kind, "name": "n", "body": text }))])), "{kind}");
        }
        assert!(notice(&run(claude, &[&with("origin", serde_json::json!({ "kind": "human" }))])));
        // Codex: subagente, e a mensagem de outro agent.
        assert!(!notice(&run(codex, &[&child_meta, &codex_row])));
        let peer = serde_json::json!({ "type": "response_item", "payload": { "type": "agent_message", "author": "/root/x", "recipient": "/root", "content": [{ "type": "input_text", "text": text }] } });
        let out = run(codex, &[&peer]);
        assert!(matches!(&out[..], [CommsEvent::Received { from: Some(f), .. }] if f == "/root/x"), "{out:?}");
        // Oh My Pi: o segundo prompt de um filho vem de quem o criou.
        let out = run(omp, &[&child_header, &omp_row, &omp_row]);
        assert!(matches!(&out[..], [CommsEvent::Received { from: None, .. }]), "{out:?}");
    }

    #[test]
    fn aviso_de_entrega_na_sessao_vem_do_av_sem_ligar_a_no_nenhum() {
        for agent in [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::Omp] {
            let mut db = Fake { events: Vec::new(), parents: Vec::new() };
            db.add("s", CommsEvent::Notice { body: "b".into(), at: ts("2026-11-29T10:00:00Z") });
            let view = session_view(&db, agent, "s").unwrap();
            let [m] = &view.messages[..] else { panic!("{view:?}") };
            assert_eq!((m.from.clone(), m.from_name.as_deref(), m.to.clone()), (None, Some("agent-vision"), Some(session(agent, "s"))));
            assert_eq!((m.confidence, m.status, m.handback), (Confidence::Unresolved, MessageStatus::Read, false));
        }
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
        let mut state = claude::State::default();
        let out = lines(&[SEND_USE, SEND_RESULT], &mut state);
        assert_eq!(
            out,
            [CommsEvent::Sent {
                key: Some("c1886378-cdca-49c1-a1b6-3ab80d537eea".into()),
                to: "agent-vision-8c".into(),
                body: Some("Oi, pode me avisar quando terminar?".into()),
                failed: false,
                encrypted: false,
                at: ts("2026-11-25T01:47:57.414Z"),
            }]
        );
        assert!(state.sends.is_empty());
    }

    #[test]
    fn claude_envio_espera_o_resultado_no_trecho_seguinte() {
        let mut state = claude::State::default();
        assert!(lines(&[SEND_USE], &mut state).is_empty());
        // O estado vai para o banco entre um trecho e o outro.
        let mut state: claude::State = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        let failed = r#"{"type":"user","timestamp":"2026-11-25T01:47:58Z","message":{"content":[{"tool_use_id":"toolu_01MN","type":"tool_result","is_error":true,"content":"sessão não encontrada"}]}}"#;
        let out = lines(&[failed], &mut state);
        assert!(matches!(&out[..], [CommsEvent::Sent { key: None, failed: true, .. }]));
    }

    #[test]
    fn claude_recebimento_no_meio_do_turno_usa_a_fila_e_a_retirada() {
        let mut state = claude::State::default();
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
                    encrypted: false,
                },
                CommsEvent::Read { delivery: "9de7c9ba-2660-4dba-9792-ed3d19c08582".into(), at: ts("2026-11-25T01:47:58.227Z") },
            ]
        );
        assert!(state.queued.is_empty());
    }

    #[test]
    fn claude_recebimento_como_prompt_ja_conta_como_lido() {
        let mut state = claude::State::default();
        let out = lines(&[PEER_ENQUEUE, PEER_PROMPT], &mut state);
        let [CommsEvent::Received { delivered_at, read_at, from, .. }] = &out[..] else { panic!("{out:?}") };
        assert_eq!(*delivered_at, ts("2026-11-25T01:50:08.900Z"));
        assert_eq!(*read_at, Some(ts("2026-11-25T01:50:08.915Z")));
        assert_eq!(from.as_deref(), Some("agent-vision-8c"));
    }

    #[test]
    fn claude_subagente_pelo_tool_use_e_pelo_meta() {
        let out = lines(&[SPAWN], &mut claude::State::default());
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
        let CommsEvent::ChildOf { key, parent, .. } = claude::sidecar(&transcript, "b69f1b3e") else { panic!() };
        assert_eq!((key.as_str(), parent.as_str()), ("toolu_01MddPUvCYiK4MdW61NaJQP8", "b69f1b3e"));
        // Sem o .meta.json, liga só pelo caminho.
        let CommsEvent::ChildOf { key, .. } = claude::sidecar(&dir.join("agent-outro.jsonl"), "b69f1b3e") else { panic!() };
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
        CommsEvent::Sent { key: None, to: to.into(), body: Some(body.into()), failed: false, encrypted: false, at: ts(at) }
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
            encrypted: false,
        }
    }

    #[test]
    fn meta_json_que_chega_depois_nao_duplica_o_pai() {
        let mut db = Fake::default();
        db.parents.push(("filho".into(), "pai".into()));
        // Primeira leitura sem o `.meta.json`, depois com ele: os dois "sou filho de" ficam no banco.
        db.add("filho", CommsEvent::ChildOf { key: "path:pai".into(), parent: "pai".into(), agent_type: None, label: None, at: None });
        db.add("filho", CommsEvent::ChildOf { key: "toolu_1".into(), parent: "pai".into(), agent_type: Some("revisor".into()), label: None, at: None });
        let filho = session_view(&db, AgentKind::ClaudeCode, "filho").unwrap();
        let [link] = &filho.parents[..] else { panic!("{:#?}", filho.parents) };
        assert_eq!(link.agent_type.as_deref(), Some("revisor"));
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
        let mut state = claude::State::default();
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
        for event in lines(&[handback, remove], &mut claude::State::default()) {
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
    fn agent_teams_liga_teammates_pelo_agent_id_e_mensagens_por_nome() {
        // Linhas reais (encurtadas) de uma sessão com agent teams: o líder cria `delta` e `epsilon`, eles
        // conversam pelo SendMessage e o `delta` avisa o líder.
        let lead = [
            r#"{"type":"assistant","timestamp":"2026-11-25T03:35:23.135Z","message":{"content":[{"type":"tool_use","id":"toolu_eps","name":"Agent","input":{"name":"epsilon","description":"Teammate que responde toc toc","prompt":"Espere a mensagem do delta."}}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-11-25T03:35:25.592Z","message":{"content":[{"type":"tool_use","id":"toolu_del","name":"Agent","input":{"name":"delta","description":"Teammate que conta toc toc","prompt":"Você conta a piada."}}]}}"#,
            r#"{"type":"user","timestamp":"2026-11-25T03:35:25.770Z","message":{"content":[{"tool_use_id":"toolu_eps","type":"tool_result","content":"ok"}]},"toolUseResult":{"status":"teammate_spawned","agentId":"aepsilon-5d6b","name":"epsilon","teammate_id":"epsilon@session-fc4f"}}"#,
            r#"{"type":"user","timestamp":"2026-11-25T03:35:25.793Z","message":{"content":[{"tool_use_id":"toolu_del","type":"tool_result","content":"ok"}]},"toolUseResult":{"status":"teammate_spawned","agentId":"adelta-9252","name":"delta","teammate_id":"delta@session-fc4f"}}"#,
            r#"{"type":"user","timestamp":"2026-11-25T03:35:53.522Z","message":{"role":"user","content":"Another Claude session sent a message:\n<teammate-message teammate_id=\"delta\" color=\"yellow\">\n{\"type\":\"idle_notification\",\"from\":\"delta\"}\n</teammate-message>"}}"#,
            r#"{"type":"user","timestamp":"2026-11-25T03:36:05.100Z","message":{"role":"user","content":"Another Claude session sent a message:\n<teammate-message teammate_id=\"delta\" color=\"yellow\" summary=\"Avisa\">\nA piada terminou.\n</teammate-message>\n\nThis came from another Claude session."}}"#,
            // Cada pausa do teammate manda um resumo; só o último vale como relatório final.
            r#"{"type":"user","timestamp":"2026-11-25T03:36:06.000Z","message":{"role":"user","content":"Another Claude session sent a message:\n<teammate-message teammate_id=\"delta\" color=\"yellow\">\n{\"type\":\"idle_notification\",\"from\":\"delta\",\"idleReason\":\"available\",\"result\":\"Mandei o Toc toc.\"}\n</teammate-message>"}}"#,
            r#"{"type":"user","timestamp":"2026-11-25T03:36:07.000Z","message":{"role":"user","content":"Another Claude session sent a message:\n<teammate-message teammate_id=\"delta\" color=\"yellow\">\n{\"type\":\"idle_notification\",\"from\":\"delta\",\"idleReason\":\"available\",\"result\":\"A piada terminou e avisei o team-lead.\"}\n</teammate-message>"}}"#,
        ];
        let delta = [
            r#"{"type":"user","timestamp":"2026-11-25T03:35:25.744Z","message":{"role":"user","content":"<teammate-message teammate_id=\"team-lead\" summary=\"Teammate que conta toc toc\">\nVocê conta a piada.\n</teammate-message>"}}"#,
            r#"{"type":"assistant","timestamp":"2026-11-25T03:35:49.564Z","message":{"content":[{"type":"tool_use","id":"toolu_d1","name":"SendMessage","input":{"to":"epsilon","message":"Toc toc!"}}]}}"#,
            r#"{"type":"user","timestamp":"2026-11-25T03:35:49.700Z","message":{"content":[{"tool_use_id":"toolu_d1","type":"tool_result","content":"ok"}]},"toolUseResult":{"success":true,"msg_id":"8d2b7a1b"}}"#,
            r#"{"type":"user","timestamp":"2026-11-25T03:35:52.865Z","message":{"role":"user","content":"<teammate-message teammate_id=\"epsilon\" color=\"green\">\nQuem é?\n</teammate-message>"}}"#,
            r#"{"type":"assistant","timestamp":"2026-11-25T03:36:04.409Z","message":{"content":[{"type":"tool_use","id":"toolu_d2","name":"SendMessage","input":{"to":"team-lead","message":"A piada terminou."}}]}}"#,
            r#"{"type":"user","timestamp":"2026-11-25T03:36:04.500Z","message":{"content":[{"tool_use_id":"toolu_d2","type":"tool_result","content":"ok"}]},"toolUseResult":{"success":true,"msg_id":"26b75ab8"}}"#,
        ];
        let epsilon = [
            r#"{"type":"user","timestamp":"2026-11-25T03:35:49.861Z","message":{"role":"user","content":"<teammate-message teammate_id=\"delta\" color=\"yellow\">\nToc toc!\n</teammate-message>"}}"#,
            r#"{"type":"assistant","timestamp":"2026-11-25T03:35:51.483Z","message":{"content":[{"type":"tool_use","id":"toolu_e1","name":"SendMessage","input":{"to":"delta","message":"Quem é?"}}]}}"#,
            r#"{"type":"user","timestamp":"2026-11-25T03:35:51.600Z","message":{"content":[{"tool_use_id":"toolu_e1","type":"tool_result","content":"ok"}]},"toolUseResult":{"success":true,"msg_id":"ae56da20"}}"#,
        ];
        let mut db = Fake::default();
        for (session, rows) in [("lider", &lead[..]), ("adelta-9252", &delta[..]), ("aepsilon-5d6b", &epsilon[..])] {
            for event in lines(rows, &mut claude::State::default()) {
                db.add(session, event);
            }
        }
        for (child, name, label) in [("adelta-9252", "delta", "Teammate que conta toc toc"), ("aepsilon-5d6b", "epsilon", "Teammate que responde toc toc")] {
            db.parents.push((child.into(), "lider".into()));
            // O `.meta.json` do teammate não traz `toolUseId`: a chave fica pelo caminho.
            db.add(child, CommsEvent::ChildOf { key: "path:lider".into(), parent: "lider".into(), agent_type: Some(name.into()), label: Some(label.into()), at: None });
        }
        let node = |id: &str| Some(NodeRef::Session { agent: AgentKind::ClaudeCode, id: id.into() });

        let lider = session_view(&db, AgentKind::ClaudeCode, "lider").unwrap();
        let kids: Vec<_> = lider.children.iter().map(|c| (c.child.clone(), c.confidence, c.agent_type.clone())).collect();
        assert_eq!(kids, [
            (node("aepsilon-5d6b"), Confidence::Exact, Some("epsilon".into())),
            (node("adelta-9252"), Confidence::Exact, Some("delta".into())),
        ]);
        // O aviso de ociosidade sem `result` não é mensagem; o aviso do delta liga ao envio dele, com o
        // mesmo id, e o último resumo do delta vira o relatório final dele.
        let [aviso, relatorio] = &lider.messages[..] else { panic!("{:?}", lider.messages) };
        assert_eq!((aviso.id.as_str(), aviso.from.clone(), aviso.confidence), ("26b75ab8", node("adelta-9252"), Confidence::Inferred));
        assert!(relatorio.handback);
        assert_eq!((relatorio.from.clone(), relatorio.confidence), (node("adelta-9252"), Confidence::Exact));
        assert_eq!(relatorio.body.as_deref(), Some("A piada terminou e avisei o team-lead."));

        let d = session_view(&db, AgentKind::ClaudeCode, "adelta-9252").unwrap();
        let got: Vec<_> = d.messages.iter().map(|m| (m.id.as_str(), m.from.clone(), m.to.clone(), m.confidence)).collect();
        // O pedido da criação (do `team-lead`) não aparece como mensagem.
        assert_eq!(got[..3], [
            ("8d2b7a1b", node("adelta-9252"), node("aepsilon-5d6b"), Confidence::Inferred),
            ("ae56da20", node("aepsilon-5d6b"), node("adelta-9252"), Confidence::Inferred),
            ("26b75ab8", node("adelta-9252"), node("lider"), Confidence::Inferred),
        ]);
        // O teammate mostra o mesmo relatório final, uma vez só.
        assert_eq!(d.messages.len(), 4);
        assert_eq!(d.messages[3], *relatorio);
        let e = session_view(&db, AgentKind::ClaudeCode, "aepsilon-5d6b").unwrap();
        assert_eq!(e.messages.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["8d2b7a1b", "ae56da20"]);
    }

    #[test]
    fn invocacao_acha_o_turno_pelo_horario_com_terminal_e_turno_cancelado_na_fila() {
        let (parent, child) = (Uuid::new_v4(), Uuid::new_v4());
        let at = |s: u32| ts("2026-12-02T10:00:00Z") + chrono::Duration::seconds(s.into());
        let event = |seq: u64, s: u32, kind: EventKind| TaskEvent { task_id: child, seq, ts: at(s), kind };
        let user = |text: &str| EventKind::UserMessage { text: text.into(), attachments: Vec::new(), message_id: None, from: None, author: None, by_tool: false };
        let result = |text: &str, is_error: bool| EventKind::Result {
            text: Some(text.into()), is_error, cost_usd: None, duration_ms: None, tokens: None, model: None, stop: None,
            by_model: Vec::new(), cumulative: Default::default(),
        };
        let status = || EventKind::Status { status: crate::model::TaskStatus::Completed, cancelled_by: None };
        let delivery = |turn: u32, s: u32| Delivery {
            id: Uuid::new_v4(), parent, child, child_turn: turn, state: DeliveryState::Delivered, reason: None,
            reason_code: None, sent_turn: None, cancelled_by_user: false, created_at: at(s), updated_at: at(s),
        };
        let events = [
            event(1, 1, user("primeira")),
            event(2, 2, result("feito", false)),
            event(3, 3, status()),
            // Turno 2, no terminal: várias mensagens, nenhuma é instrução do pai.
            event(4, 4, EventKind::Terminal { open: true }),
            event(5, 5, user("no terminal")),
            event(6, 6, user("de novo")),
            event(7, 7, result("do terminal", false)),
            event(8, 8, EventKind::Terminal { open: false }),
            // Turno 3, invocado e cancelado na fila: só o fim.
            event(9, 11, status()),
            // Turno 4, do usuário, que falhou com texto de pergunta.
            event(10, 12, user("do usuário")),
            event(11, 13, result("Pergunta: falhou?", true)),
            // Turno 5, invocado, que pergunta.
            event(12, 16, user("quinta")),
            event(13, 17, result("Pergunta: qual porta?", false)),
            // Turno 6, invocado, que falhou com texto de pergunta.
            event(14, 21, user("sexta")),
            event(15, 22, result("Pergunta: e agora?", true)),
        ];
        let deliveries = [delivery(1, 0), delivery(3, 10), delivery(5, 15), delivery(6, 20)];
        let got: Vec<(String, Option<MessageTag>, bool, Option<String>)> = invocation_messages(&events, &deliveries, &[])
            .into_iter()
            .map(|m| (m.id.split(':').next().unwrap().to_owned(), m.tag, m.handback, m.body))
            .collect();
        assert_eq!(got, [
            ("invoke".into(), Some(MessageTag::Instruction), false, Some("primeira".into())),
            ("delivery".into(), None, true, Some("feito".into())),
            ("invoke".into(), Some(MessageTag::Instruction), false, Some("quinta".into())),
            ("delivery".into(), Some(MessageTag::Question), false, Some("Pergunta: qual porta?".into())),
            ("invoke".into(), Some(MessageTag::Instruction), false, Some("sexta".into())),
            ("delivery".into(), None, true, Some("Pergunta: e agora?".into())),
        ]);
        assert!([DELIVERY_PREFIX, "[agent-vision] O usuário aprovou: x.", crate::manager::RESUME_MESSAGE].iter().all(|text| by_daemon(text)));
        // O resto é conversa com o usuário: o que ele escreveu no terminal e no app, e as respostas.
        let talk: Vec<_> = user_messages(&events, &deliveries).into_iter().map(|m| (m.tag, m.from.is_none(), m.body.unwrap())).collect();
        assert_eq!(talk, [
            (Some(MessageTag::User), true, "no terminal".to_owned()),
            (Some(MessageTag::User), true, "de novo".to_owned()),
            (Some(MessageTag::Reply), false, "do terminal".to_owned()),
            (Some(MessageTag::User), true, "do usuário".to_owned()),
            (Some(MessageTag::Reply), false, "Pergunta: falhou?".to_owned()),
        ]);
    }

    #[test]
    fn a_mensagem_de_antes_do_autor_continua_do_usuario_e_a_com_autor_e_dele() {
        let task = Uuid::new_v4();
        let event = |seq: u64, extra: Value| -> TaskEvent {
            let mut row = serde_json::json!({ "task_id": task, "seq": seq, "ts": "2026-12-31T10:00:00Z", "type": "user_message", "text": "mescle" });
            row.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            serde_json::from_value(row).unwrap()
        };
        let chat = Uuid::new_v4();
        let author = |kind: &str| serde_json::json!({ "author": { "kind": kind, "task": chat, "name": "Assistente", "approved": true } });
        // O tipo de autor que uma versão mais nova grava não derruba a leitura.
        let events = [event(1, serde_json::json!({})), event(2, author("assistant")), event(3, author("do_futuro"))];
        assert!(!serde_json::to_string(&events[0]).unwrap().contains("author"));
        let got: Vec<_> = user_messages(&events, &[]).into_iter().map(|m| (m.tag, m.from, m.author.map(|a| a.kind))).collect();
        let from = Some(NodeRef::Task { id: chat });
        use crate::model::AuthorKind;
        assert_eq!(got, [
            (Some(MessageTag::User), None, None),
            (Some(MessageTag::Instruction), from.clone(), Some(AuthorKind::Assistant)),
            (Some(MessageTag::Instruction), from, Some(AuthorKind::Other)),
        ]);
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
            &mut claude::State::default(),
        );
        assert!(out.is_empty());
    }
}
