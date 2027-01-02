//! O contexto da conversa por turno: quanto havia no início, o pico, quanto sobrou no fim e o que o ocupava.
//!
//! - **Não é o uso.** Os tokens de `usage_observations` somam todas as chamadas do turno; aqui cada medida é o tamanho da
//!   conversa numa chamada.
//! - **O que a CLI não informou fica nulo**, nunca zero nem palpite. Um evento que só traz a janela não é uma medida.
//! - **Composição só com nomes e números**, nunca conteúdo. Espaço livre, reserva para compactar e o que a CLI só carrega
//!   sob demanda não ocupam o contexto e ficam fora dos grupos. Os grupos são a estimativa da CLI: a soma deles não
//!   precisa dar o fim do turno.
//! - **Crescimento é o fim do turno menos o fim do turno anterior**, e a regra mora só em [`ContextTurn::after`]. Sem um
//!   anterior comparável (compactação, outra sessão, turno sem medida no meio), sai o motivo da quebra, e não uma queda que
//!   pareceria economia.
//!
//! Quem acumula as medidas é o `Runner`, pelo [`Meter`]; quem grava, lê e refaz o passado é `store/usage/context.rs`.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::{AgentKind, EventKind, MessageOrigin, Task, TaskEvent, TaskStatus};
use crate::store::UsageProject;

/// O que um grupo da composição é, com o mesmo nome em todas as CLIs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum ContextPart {
    SystemPrompt,
    Tools,
    Mcp,
    Skills,
    /// Regras, instruções do projeto e memória.
    Memory,
    Subagents,
    Plugins,
    /// A conversa: mensagens, raciocínio, chamadas de ferramenta e as saídas delas.
    Messages,
    Other,
}

impl ContextPart {
    /// Pelo identificador que a CLI dá ao grupo, em qualquer grafia. `mcp` vem antes de `tools`, e as chamadas e as saídas
    /// de ferramenta são conversa.
    pub(crate) fn of(id: &str) -> Self {
        let id = id.to_lowercase().replace(['-', ' ', '/'], "_");
        let has = |words: &[&str]| words.iter().any(|w| id.contains(w));
        if has(&["mcp"]) {
            Self::Mcp
        } else if has(&["message", "thinking", "tool_call", "tool_output", "tool_result"]) {
            Self::Messages
        } else if has(&["skill"]) {
            Self::Skills
        } else if has(&["memory", "rule", "instruction"]) {
            Self::Memory
        } else if has(&["agent"]) {
            Self::Subagents
        } else if has(&["plugin"]) {
            Self::Plugins
        } else if has(&["tool"]) {
            Self::Tools
        } else if has(&["system_prompt"]) {
            Self::SystemPrompt
        } else {
            Self::Other
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SystemPrompt => "system_prompt",
            Self::Tools => "tools",
            Self::Mcp => "mcp",
            Self::Skills => "skills",
            Self::Memory => "memory",
            Self::Subagents => "subagents",
            Self::Plugins => "plugins",
            Self::Messages => "messages",
            Self::Other => "other",
        }
    }
}

/// Uma parte de um grupo, como uma ferramenta ou uma skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContextItem {
    pub name: String,
    #[ts(type = "number")]
    pub tokens: u64,
}

/// Um grupo do que ocupa o contexto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContextGroup {
    pub kind: ContextPart,
    /// O nome que a CLI dá.
    pub name: String,
    #[ts(type = "number")]
    pub tokens: u64,
    /// Os maiores itens, quando a CLI os separa.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<ContextItem>>")]
    pub items: Vec<ContextItem>,
}

/// Maior lista de itens de um grupo e maior nome, em caracteres.
const MAX_ITEMS: usize = 40;
const MAX_NAME: usize = 160;

impl ContextGroup {
    pub(crate) fn new(id: &str, name: &str, tokens: u64, items: impl IntoIterator<Item = (String, u64)>) -> Self {
        let clip = |name: &str| name.chars().take(MAX_NAME).collect::<String>();
        let mut items: Vec<ContextItem> = items.into_iter().filter(|(_, tokens)| *tokens > 0).map(|(name, tokens)| ContextItem { name: clip(&name), tokens }).collect();
        items.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));
        items.truncate(MAX_ITEMS);
        Self { kind: ContextPart::of(id), name: clip(name), tokens, items }
    }
}

/// Uma compactação no turno, com o que a CLI disse dela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContextCompaction {
    #[ts(type = "number | null")]
    pub before: Option<u64>,
    #[ts(type = "number | null")]
    pub after: Option<u64>,
}

/// O contexto de um turno de uma tarefa. Campo nulo: a CLI não informou.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TurnContext {
    pub task_id: Uuid,
    pub turn: u32,
    pub session_id: Option<String>,
    pub project: UsageProject,
    pub agent: AgentKind,
    pub model: Option<String>,
    pub preset_id: Option<Uuid>,
    /// O fim do turno.
    pub at: DateTime<Utc>,
    /// A primeira medida do turno; se ele começou por uma compactação, o que havia antes dela.
    #[ts(type = "number | null")]
    pub start: Option<u64>,
    /// O maior valor do turno, contando o de antes de cada compactação.
    #[ts(type = "number | null")]
    pub peak: Option<u64>,
    /// A última medida. Nulo também depois de uma compactação que a CLI não mediu.
    #[ts(type = "number | null")]
    pub end: Option<u64>,
    #[ts(type = "number | null")]
    pub window: Option<u64>,
    /// Até onde a conversa cresce antes de a CLI compactar.
    #[ts(type = "number | null")]
    pub limit: Option<u64>,
    /// Quantas vezes a CLI mediu o contexto: em geral, uma por chamada ao modelo.
    pub measures: Option<u32>,
    pub compactions: Vec<ContextCompaction>,
    /// Entre o turno anterior e o fim deste a conversa foi refeita: voltou a uma mensagem ou foi compactada.
    pub rewritten: bool,
    /// Refeito a partir do log: `start` e `measures` se perderam, e `peak` é só um mínimo.
    pub reconstructed: bool,
    /// O que ocupava o contexto no fim do turno. Nulo: a CLI não informou, ou esta leitura não traz a composição.
    pub groups: Option<Vec<ContextGroup>>,
}

impl TurnContext {
    /// Junta a este turno o que veio antes na mesma linha: o início é o mais antigo; o fim, o mais novo.
    pub(crate) fn follow(&mut self, old: Self) {
        // Da sessão anterior nada se compara com a de agora, e uma linha refeita do log sabe menos que esta.
        if old.reconstructed || old.session_id != self.session_id {
            return;
        }
        self.start = old.start.or(self.start);
        self.peak = self.peak.max(old.peak);
        self.measures = match (old.measures, self.measures) {
            (Some(a), Some(b)) => Some(a + b),
            (a, b) => a.or(b),
        };
        self.compactions.splice(0..0, old.compactions);
        self.rewritten |= old.rewritten;
    }
}

/// Por que não há com o que comparar o turno.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum ContextBreak {
    /// É o primeiro turno da tarefa.
    First,
    /// Falta a medida do turno anterior ou a deste.
    Gap,
    /// A conversa passou para outra sessão da CLI.
    Session,
    /// A CLI compactou a conversa neste turno.
    Compacted,
    /// A conversa foi refeita entre os dois turnos: voltou a uma mensagem ou foi compactada.
    Rewritten,
}

impl ContextBreak {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Gap => "gap",
            Self::Session => "session",
            Self::Compacted => "compacted",
            Self::Rewritten => "rewritten",
        }
    }
}

/// Um turno com o quanto o contexto cresceu desde o anterior, ou por que isso não se compara.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContextTurn {
    #[serde(flatten)]
    #[ts(flatten)]
    pub context: TurnContext,
    #[ts(type = "number | null")]
    pub growth: Option<i64>,
    pub break_reason: Option<ContextBreak>,
    /// Quem pediu o turno, pelo uso dele. Ausente: não se sabe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin: Option<MessageOrigin>,
}

impl ContextTurn {
    /// A regra do crescimento. `previous` é a linha anterior da mesma tarefa, se houver.
    pub(crate) fn after(previous: Option<&TurnContext>, context: TurnContext) -> Self {
        let compared = match previous {
            None if context.turn <= 1 => Err(ContextBreak::First),
            Some(p) if p.turn + 1 == context.turn => match (&p.session_id, &context.session_id) {
                (Some(a), Some(b)) if a != b => Err(ContextBreak::Session),
                _ if !context.compactions.is_empty() => Err(ContextBreak::Compacted),
                _ if context.rewritten => Err(ContextBreak::Rewritten),
                (Some(_), Some(_)) => p.end.zip(context.end).map(|(from, to)| to as i64 - from as i64).ok_or(ContextBreak::Gap),
                _ => Err(ContextBreak::Gap),
            },
            _ => Err(ContextBreak::Gap),
        };
        Self { context, growth: compared.ok(), break_reason: compared.err(), origin: None }
    }
}

/// Uma tarefa na lista das que mais crescem, só com os turnos do filtro.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContextTask {
    pub task_id: Uuid,
    /// O título, ou o começo do pedido. Nulo: a tarefa foi apagada.
    pub title: Option<String>,
    pub project: UsageProject,
    pub agent: AgentKind,
    /// O modelo, a janela e o limite do último turno.
    pub model: Option<String>,
    #[ts(type = "number | null")]
    pub window: Option<u64>,
    #[ts(type = "number | null")]
    pub limit: Option<u64>,
    pub turns: u32,
    /// A soma do crescimento dos turnos que se comparam com o anterior. Nulo: nenhum se compara.
    #[ts(type = "number | null")]
    pub growth: Option<i64>,
    /// O turno que mais cresceu.
    #[ts(type = "number | null")]
    pub largest_growth: Option<i64>,
    #[ts(type = "number | null")]
    pub peak: Option<u64>,
    #[ts(type = "number | null")]
    pub end: Option<u64>,
    pub compactions: u32,
    /// Algum turno foi refeito a partir do log.
    pub reconstructed: bool,
    pub last_at: DateTime<Utc>,
}

/// De quais turnos a leitura de uma tarefa traz a composição, que é o grosso da resposta.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextParts {
    #[default]
    All,
    /// Só do último turno devolvido.
    Last,
}

/// Resposta de `GET /api/stats/context`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContextHistory {
    /// Da que mais cresceu para a que menos cresceu.
    pub tasks: Vec<ContextTask>,
    /// Há mais tarefas do que as devolvidas.
    pub more_tasks: bool,
    /// Os turnos em ordem, com a composição. Só quando o pedido é de uma tarefa.
    pub turns: Vec<ContextTurn>,
}

impl ContextTask {
    /// O resumo dos turnos de uma tarefa, em ordem. `None` sem nenhum.
    pub(crate) fn of(turns: &[ContextTurn]) -> Option<Self> {
        let last = &turns.last()?.context;
        let all = || turns.iter().map(|t| &t.context);
        Some(Self {
            task_id: last.task_id,
            title: None,
            project: last.project.clone(),
            agent: last.agent,
            model: last.model.clone(),
            window: last.window,
            limit: last.limit,
            turns: turns.len() as u32,
            growth: turns.iter().filter_map(|t| t.growth).reduce(|a, b| a + b),
            largest_growth: turns.iter().filter_map(|t| t.growth).max(),
            peak: all().filter_map(|t| t.peak).max(),
            end: last.end,
            compactions: all().map(|t| t.compactions.len() as u32).sum(),
            reconstructed: all().any(|t| t.reconstructed),
            last_at: last.at,
        })
    }
}

/// As medidas de um turno, na ordem em que a CLI as informa.
#[derive(Debug, Default)]
pub(crate) struct Meter {
    session: Option<String>,
    start: Option<u64>,
    peak: Option<u64>,
    end: Option<u64>,
    measures: u32,
    compactions: Vec<ContextCompaction>,
    /// O tamanho com que a última compactação terminou: a CLI o repete como medida, sem ter chamado o modelo.
    compacted_to: Option<u64>,
}

impl Meter {
    /// A sessão em que a CLI está. Outra no meio do turno recomeça a conta: as medidas da antiga não valem para ela.
    pub fn session(&mut self, id: &str) {
        if self.session.as_deref().is_some_and(|old| old != id) {
            *self = Self::default();
        }
        self.session = Some(id.to_owned());
    }

    pub fn measured(&mut self, used: u64) {
        self.start.get_or_insert(used);
        self.peak = self.peak.max(Some(used));
        self.end = Some(used);
        if self.compacted_to.take() != Some(used) {
            self.measures += 1;
        }
    }

    pub fn compacted(&mut self, before: Option<u64>, after: Option<u64>) {
        self.start = self.start.or(before);
        self.peak = self.peak.max(before).max(after);
        self.end = after;
        self.compacted_to = after;
        self.compactions.push(ContextCompaction { before, after });
    }

    /// Houve medida ou compactação: o turno tem uma linha.
    pub fn seen(&self) -> bool {
        self.measures > 0 || !self.compactions.is_empty()
    }

    /// A linha do turno, ainda sem o que só o banco sabe (projeto e `rewritten`).
    pub fn take(&mut self, task: &Task, window: Option<u64>, limit: Option<u64>) -> Option<TurnContext> {
        if !self.seen() {
            return None;
        }
        let meter = std::mem::take(self);
        Some(TurnContext {
            session_id: meter.session.or_else(|| task.session_id.clone()),
            model: task.model_used.clone().or_else(|| task.spec.model.clone()).filter(|m| !m.trim().is_empty()),
            start: meter.start,
            peak: meter.peak,
            end: meter.end,
            window,
            limit,
            measures: Some(meter.measures),
            compactions: meter.compactions,
            ..blank(task, task.turns, Utc::now())
        })
    }
}

fn blank(task: &Task, turn: u32, at: DateTime<Utc>) -> TurnContext {
    TurnContext {
        task_id: task.id, turn, session_id: None, project: UsageProject::default(), agent: task.spec.agent, model: None, preset_id: task.spec.preset_id,
        at, start: None, peak: None, end: None, window: None, limit: None, measures: None, compactions: Vec::new(), rewritten: false, reconstructed: false,
        groups: None,
    }
}

/// Os tipos de evento que [`reconstruct`] lê.
pub(crate) const LOGGED: [&str; 6] = ["status", "terminal", "session_started", "context", "compacted", "rewound"];

/// Refaz as linhas dos turnos antigos pelo log, cada uma com o `seq` do fim do turno. `models`: o modelo de cada turno, se o
/// histórico de uso o tem.
///
/// O log não traz o número do turno. Ele sai da contagem dos começos, e só vale se ela bate com `Task.turns`: uma tarefa com
/// um turno cancelado na fila ou aberto duas vezes fica de fora, em vez de ganhar linhas no turno errado.
pub(crate) fn reconstruct(task: &Task, events: &[TaskEvent], models: &HashMap<u32, String>) -> Vec<(TurnContext, u64)> {
    let starts = |e: &TaskEvent| matches!(e.kind, EventKind::Status { status: TaskStatus::Running, .. } | EventKind::Terminal { open: true });
    let count = events.iter().filter(|e| starts(e)).count() as u32;
    // O turno que espera na fila já conta em `turns` e ainda não começou.
    if count != task.turns && !(task.status == TaskStatus::Queued && count + 1 == task.turns) {
        return Vec::new();
    }
    let (mut turn, mut open, mut rewritten) = (0, false, false);
    let mut session: Option<String> = None;
    let mut used: Option<(u64, Option<u64>)> = None;
    let mut compactions = Vec::new();
    let mut rows = Vec::new();
    for e in events {
        match &e.kind {
            _ if starts(e) => {
                turn += 1;
                open = true;
                used = None;
                compactions.clear();
            }
            EventKind::SessionStarted { session_id, .. } => session = Some(session_id.clone()),
            EventKind::Rewound { .. } => rewritten = true,
            EventKind::Compacted { before, after, .. } => {
                rewritten = true;
                if open {
                    compactions.push(ContextCompaction { before: *before, after: *after });
                }
            }
            EventKind::Context { used: Some(n), window } if open => used = Some((*n, *window)),
            EventKind::Status { status, .. } if open && status.is_idle() => {
                open = false;
                if used.is_none() && compactions.is_empty() {
                    continue;
                }
                let before = compactions.iter().filter_map(|c| c.before.max(c.after)).max();
                // O valor do log pode ser de antes de uma compactação que a CLI não mediu.
                let end = match compactions.last() {
                    Some(c) if c.after.is_none() => None,
                    last => used.map(|(n, _)| n).or(last.and_then(|c| c.after)),
                };
                rows.push((
                    TurnContext {
                        session_id: session.clone(),
                        model: models.get(&turn).cloned(),
                        peak: used.map(|(n, _)| n).max(before),
                        end,
                        window: used.and_then(|(_, window)| window),
                        compactions: std::mem::take(&mut compactions),
                        rewritten: std::mem::take(&mut rewritten),
                        reconstructed: true,
                        ..blank(task, turn, e.ts)
                    },
                    e.seq,
                ));
                used = None;
            }
            _ => {}
        }
    }
    rows
}

#[cfg(test)]
#[path = "turn_context/tests.rs"]
mod tests;
