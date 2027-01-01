//! Filtros, contagens, busca e o feed de mudanças das tarefas.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{AgentKind, Task, TaskStatus};
#[cfg(doc)]
use super::{TaskSpec, normalize_label};

/// O que mudou numa linha do feed durável ([`TaskChange`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TaskChangeKind {
    /// A tarefa nasceu (`to_status` é o estado inicial).
    Created,
    /// Mudou de estado (`from_status` → `to_status`).
    Status,
    /// Foi apagada (`from_status` é o último estado).
    Deleted,
}

impl TaskChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskChangeKind::Created => "created",
            TaskChangeKind::Status => "status",
            TaskChangeKind::Deleted => "deleted",
        }
    }
}

impl std::str::FromStr for TaskChangeKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "created" => TaskChangeKind::Created,
            "status" => TaskChangeKind::Status,
            "deleted" => TaskChangeKind::Deleted,
            other => return Err(format!("tipo de mudança desconhecido: {other}")),
        })
    }
}

/// Uma linha do feed durável de mudanças das tarefas (tabela `task_changes`), gravada na mesma
/// transação que a tarefa. `seq` cresce sempre, na ordem em que as gravações aconteceram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskChange {
    pub seq: u64,
    pub task_id: Uuid,
    pub kind: TaskChangeKind,
    pub from_status: Option<TaskStatus>,
    pub to_status: Option<TaskStatus>,
    pub at: DateTime<Utc>,
}

/// Uma página do feed ([`crate::Manager::changes`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskChanges {
    pub changes: Vec<TaskChange>,
    /// Cursor para o próximo pedido (`after`): o `seq` da última mudança devolvida, ou o mesmo
    /// cursor se não veio nada.
    pub next: u64,
    /// O cursor pedido ficou para trás da retenção (ou não é deste banco): mudanças se perderam, e o
    /// cliente precisa reler as listas antes de seguir pelo feed a partir de `next`.
    pub reset: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskCounts {
    pub queued: u64,
    pub running: u64,
    pub waiting: u64,
    pub blocked: u64,
    pub review: u64,
    pub completed: u64,
    pub failed: u64,
    pub cancelled: u64,
}

/// Resultado da limpeza de tarefas antigas (`POST /api/tasks/prune`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PruneReport {
    /// Tarefas do usuário apagadas (ou que seriam, num ensaio).
    pub tasks: usize,
    /// Subtarefas que foram junto.
    pub subtasks: usize,
    /// Pularam porque não deu para apagar agora: subtarefa ou revisor rodando, worktree que não saiu.
    pub skipped: usize,
    pub dry_run: bool,
    /// Quanto o arquivo do banco encolheu, em bytes.
    #[serde(default)]
    #[ts(type = "number")]
    pub freed_bytes: u64,
}

/// Uma tarefa encontrada pela busca (`GET /api/search`), com os trechos que casaram.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SearchResult {
    pub task: Task,
    pub hits: Vec<SearchHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SearchHit {
    /// 0 quando o texto é da própria tarefa (prompt, função ou resultado); senão, o evento.
    pub seq: u64,
    /// `task` ou o tipo do evento (`message`, `tool_call`...).
    pub kind: String,
    /// Trecho com o que casou entre `\u{2}` e `\u{3}`.
    pub snippet: String,
    /// Numa mensagem do assistente ou de um bot, o nome de quem a escreveu (ADR 0114).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub author: Option<String>,
}

/// De onde veio um chat ([`TaskSpec::chat`]). As conversas do usuário (o painel, a lateral, a tela de chat e as
/// sessões continuadas como chat) são `Panel`; as do bot de ajuda e do assistente do planejamento ficam nas telas
/// delas. A subtarefa de um chat herda a marca e a origem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ChatKind {
    #[default]
    Panel,
    Help,
    Planning,
}

impl ChatKind {
    pub fn is_panel(&self) -> bool {
        *self == ChatKind::Panel
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            ChatKind::Panel => "panel",
            ChatKind::Help => "help",
            ChatKind::Planning => "planning",
        }
    }
}

impl std::str::FromStr for ChatKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "panel" => Ok(ChatKind::Panel),
            "help" => Ok(ChatKind::Help),
            "planning" => Ok(ChatKind::Planning),
            other => Err(format!("origem de chat desconhecida: {other}")),
        }
    }
}

/// De quais projetos listar tarefas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectScope {
    Workspace(Uuid),
    Unassigned,
    /// Tarefas cujo `cwd` está no projeto, sem as de projetos cadastrados dentro dele.
    Project(Uuid),
    /// Tarefas fora de todos os projetos cadastrados.
    Outside,
}

/// Recorte da lista de tarefas. Campos vazios não filtram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TaskFilter {
    pub project: Option<ProjectScope>,
    pub agent: Option<AgentKind>,
    pub status: Option<TaskStatus>,
    /// Trecho do prompt ou da função, sem diferenciar maiúsculas.
    pub text: Option<String>,
    /// Esconde as tarefas que terminaram antes disso. As que não assentaram e as em revisão
    /// aparecem sempre.
    pub since: Option<DateTime<Utc>>,
    /// Só tarefas com esta etiqueta (normalizada como em [`normalize_label`]).
    pub label: Option<String>,
    /// `Some(false)`: sem os chats do painel; `Some(true)`: só eles.
    pub chat: Option<bool>,
    /// Só os chats desta origem (com `chat: Some(true)`).
    pub chat_kind: Option<ChatKind>,
    /// `Some(true)`: só as tarefas principais (sem pai); `Some(false)`: só as subtarefas.
    pub roots: Option<bool>,
    /// Só as tarefas cujo trabalho não acabou (o contrário de [`TaskStatus::is_settled`]).
    pub active: bool,
    /// Só as tarefas que saíram destes itens (issues ou work items).
    pub source: Option<SourceFilter>,
}

/// Itens de origem de um provedor (`TaskFilter.source`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFilter {
    pub provider: crate::integrations::ProviderId,
    pub ids: Vec<String>,
    /// Só os itens que moram no mesmo lugar que este endereço ([`crate::integrations::item_home`]): em outro
    /// repositório, o mesmo número é outro item.
    pub home: Option<String>,
    /// Também as tarefas que só citam o item como referência (`related`).
    pub related: bool,
}

/// Uma etiqueta em uso e quantas tarefas a têm (`GET /api/labels`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct LabelCount {
    pub label: String,
    pub count: u64,
}
