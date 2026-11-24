use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// CLI de agent que o orquestrador sabe dirigir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    ClaudeCode,
    Codex,
    Omp,
}

impl AgentKind {
    pub const ALL: [AgentKind; 3] = [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::Omp];

    pub fn as_str(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude_code",
            AgentKind::Codex => "codex",
            AgentKind::Omp => "omp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::Codex => "Codex",
            AgentKind::Omp => "Oh My Pi",
        }
    }

    pub fn binary(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude",
            AgentKind::Codex => "codex",
            AgentKind::Omp => "omp",
        }
    }
}

impl std::str::FromStr for AgentKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "claude_code" | "claude-code" | "claude" => Ok(AgentKind::ClaudeCode),
            "codex" => Ok(AgentKind::Codex),
            "omp" | "oh-my-pi" => Ok(AgentKind::Omp),
            other => Err(format!("agent desconhecido: {other} (use claude, codex ou omp)")),
        }
    }
}

/// Quanto o agent pode agir sozinho. Cada adapter traduz para as flags da sua CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Autonomy {
    /// Só lê e planeja; não altera arquivos.
    ReadOnly,
    /// Pode editar arquivos dentro do diretório de trabalho.
    #[default]
    Edit,
    /// Sem sandbox nem aprovações. Use com cuidado.
    Full,
}

impl std::str::FromStr for Autonomy {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().replace('-', "_").as_str() {
            "read_only" | "readonly" | "ro" => Ok(Autonomy::ReadOnly),
            "edit" => Ok(Autonomy::Edit),
            "full" => Ok(Autonomy::Full),
            other => Err(format!("autonomia desconhecida: {other} (use read-only, edit ou full)")),
        }
    }
}

/// O que foi delegado: qual agent, com qual papel, fazendo o quê, onde.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskSpec {
    pub agent: AgentKind,
    pub prompt: String,
    pub cwd: String,
    /// Função atribuída ao agent (ex.: "revisor", "implementador").
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub autonomy: Autonomy,
    /// Roda numa worktree e branch próprias do repositório, em vez da pasta do projeto.
    #[serde(default)]
    pub isolated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeState {
    /// A pasta e a branch existem; dá para revisar, mesclar ou descartar.
    Active,
    Merged,
    Discarded,
}

/// Cópia de trabalho isolada de uma tarefa (`git worktree` numa branch `av/…`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskWorktree {
    /// Raiz do repositório de origem.
    pub repo: String,
    /// Nome da worktree no repositório de origem.
    pub name: String,
    /// Raiz da worktree.
    pub path: String,
    /// Pasta dentro da worktree equivalente ao `cwd` da tarefa; é onde o agent roda.
    pub dir: String,
    pub branch: String,
    /// Commit de onde a branch partiu.
    pub base: String,
    /// Commit com o trabalho da tarefa, gravado ao mesclar.
    #[serde(default)]
    pub commit: Option<String>,
    pub state: WorktreeState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl TaskStatus {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            TaskStatus::Completed | TaskStatus::Failed | TaskStatus::Cancelled
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Queued => "queued",
            TaskStatus::Running => "running",
            TaskStatus::Completed => "completed",
            TaskStatus::Failed => "failed",
            TaskStatus::Cancelled => "cancelled",
        }
    }
}

impl std::str::FromStr for TaskStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "queued" => TaskStatus::Queued,
            "running" => TaskStatus::Running,
            "completed" => TaskStatus::Completed,
            "failed" => TaskStatus::Failed,
            "cancelled" => TaskStatus::Cancelled,
            other => return Err(format!("status desconhecido: {other}")),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: Uuid,
    #[serde(flatten)]
    pub spec: TaskSpec,
    pub status: TaskStatus,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub exit_code: Option<i32>,
    /// Id de sessão/thread reportado pela CLI (permite retomar depois).
    pub session_id: Option<String>,
    pub cost_usd: Option<f64>,
    /// Última mensagem final do agent ou motivo da falha.
    pub summary: Option<String>,
    /// Tarefa de origem quando esta é um reenvio.
    pub retry_of: Option<Uuid>,
    /// Quantas instruções a tarefa já recebeu (a inicial conta como 1).
    #[serde(default = "one")]
    pub turns: u32,
    #[serde(default)]
    pub worktree: Option<TaskWorktree>,
}

impl Task {
    /// Onde o agent roda: a worktree da tarefa, se houver, ou a pasta do projeto.
    pub fn run_dir(&self) -> &str {
        self.worktree.as_ref().map_or(&self.spec.cwd, |w| &w.dir)
    }
}

fn one() -> u32 {
    1
}

/// Evento normalizado, independente da CLI que o produziu.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    Status {
        status: TaskStatus,
    },
    /// Instrução enviada ao agent: a inicial ou uma continuação da conversa.
    UserMessage {
        text: String,
    },
    SessionStarted {
        session_id: String,
        #[serde(default)]
        model: Option<String>,
    },
    Message {
        text: String,
    },
    Thinking {
        text: String,
    },
    ToolCall {
        /// Liga a chamada ao seu resultado. `None` quando a CLI não fornece
        /// ou quando a ação já chega concluída (ex.: `file_change` do Codex).
        #[serde(default)]
        id: Option<String>,
        name: String,
        input: serde_json::Value,
    },
    ToolResult {
        #[serde(default)]
        id: Option<String>,
        output: String,
        is_error: bool,
    },
    Result {
        text: Option<String>,
        is_error: bool,
        cost_usd: Option<f64>,
        duration_ms: Option<u64>,
    },
    Stderr {
        line: String,
    },
    /// Linha que o adapter não soube interpretar; preservada para debug.
    Raw {
        line: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskEvent {
    pub task_id: Uuid,
    pub seq: u64,
    pub ts: DateTime<Utc>,
    #[serde(flatten)]
    pub kind: EventKind,
}

/// Mensagem do barramento consumida pela API/WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
// `TaskUpdated` é a mensagem mais comum; uma indireção ali não compensa.
#[allow(clippy::large_enum_variant)]
pub enum BusMessage {
    TaskUpdated(Task),
    TaskEvent(TaskEvent),
    TaskDeleted(Uuid),
    ProjectsChanged,
}

/// Diretório que o usuário cadastrou. Só as sessões locais dentro de projetos são lidas.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub id: Uuid,
    pub name: String,
    /// Caminho absoluto e canônico.
    pub path: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TaskCounts {
    pub queued: u64,
    pub running: u64,
    pub completed: u64,
    pub failed: u64,
    pub cancelled: u64,
}

/// Um modelo que a CLI aceita. `id` é o que vai para `--model`; o resto é só para exibir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    /// Nome amigável da CLI (`Opus 5.5`, `GPT-6.2-Sol`); cai no `id` se ela não informar.
    pub name: String,
    pub description: Option<String>,
    /// Provedor, quando a CLI atende vários (Oh My Pi).
    pub provider: Option<String>,
    /// Modelo usado quando nenhum é escolhido.
    pub default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentInfo {
    pub kind: AgentKind,
    pub label: String,
    pub binary: String,
    /// Caminho resolvido no PATH, se encontrado.
    pub path: Option<String>,
    pub available: bool,
}
