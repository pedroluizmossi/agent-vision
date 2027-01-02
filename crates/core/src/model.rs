//! Tipos do domínio. Aqui ficam o agent, a autonomia e a tarefa; o resto está dividido por assunto em
//! `model/` e sai reexportado, então quem usa importa tudo de `crate::model`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

mod agents;
mod catalog;
mod deliveries;
mod events;
mod mcp;
pub(crate) mod message;
mod meta;
mod query;
mod triage;
mod usage;
mod watches;
mod worktree;

pub use agents::*;
pub use catalog::*;
pub use deliveries::*;
pub use events::*;
pub use mcp::*;
pub use message::*;
pub use meta::*;
pub use query::*;
pub use triage::*;
pub use usage::*;
pub use watches::*;
pub use worktree::*;

/// CLI de agent que o orquestrador sabe dirigir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    ClaudeCode,
    Codex,
    Omp,
    /// Google Antigravity (CLI `agy`).
    Agy,
}

impl AgentKind {
    pub const ALL: [AgentKind; 4] = [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::Omp, AgentKind::Agy];

    pub fn as_str(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude_code",
            AgentKind::Codex => "codex",
            AgentKind::Omp => "omp",
            AgentKind::Agy => "agy",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::Codex => "Codex",
            AgentKind::Omp => "Oh My Pi",
            AgentKind::Agy => "Antigravity",
        }
    }

    pub fn binary(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude",
            AgentKind::Codex => "codex",
            AgentKind::Omp => "omp",
            AgentKind::Agy => "agy",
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
            "agy" | "antigravity" => Ok(AgentKind::Agy),
            other => Err(format!("agent desconhecido: {other} (use claude, codex, omp ou agy)")),
        }
    }
}

/// Quanto o agent pode agir sozinho (ADR 0050). Cada adapter traduz para as flags da sua CLI. A ordem das variantes
/// é a do poder: uma subtarefa nunca passa da autonomia de quem a delegou.
///
/// `edit` e `ask` existiram até a ADR 0050 e seguem aceitos na leitura como `full`: há presets e tarefas gravados com
/// eles, e um preset que não abre impede o daemon de subir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum Autonomy {
    /// Só lê e planeja; não altera arquivos nem roda comandos.
    ReadOnly,
    /// Edita, roda comandos e usa a rede, sem sandbox nem aprovações.
    #[default]
    #[serde(alias = "edit", alias = "ask")]
    Full,
}

impl Autonomy {
    pub fn as_str(self) -> &'static str {
        match self {
            Autonomy::ReadOnly => "read_only",
            Autonomy::Full => "full",
        }
    }
}

impl std::str::FromStr for Autonomy {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().replace('-', "_").as_str() {
            "read_only" | "readonly" | "ro" => Ok(Autonomy::ReadOnly),
            "full" | "edit" | "ask" => Ok(Autonomy::Full),
            other => Err(format!("autonomia desconhecida: {other} (use read-only ou full)")),
        }
    }
}

/// Um nível de esforço é uma palavra curta (`low`, `xhigh`); qualquer outra coisa é recusada.
pub fn valid_effort(effort: &str) -> bool {
    !effort.is_empty()
        && effort.len() <= 32
        && effort.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// O que foi delegado: qual agent, com qual papel, fazendo o quê, onde.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskSpec {
    pub agent: AgentKind,
    /// Só o que quem pediu escreveu. O pedido inteiro é [`TaskSpec::full_prompt`].
    pub prompt: String,
    /// O que foi junto do pedido.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<MessagePart>>")]
    pub parts: Vec<MessagePart>,
    pub cwd: String,
    /// Função atribuída ao agent (ex.: "revisor", "implementador").
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    /// Esforço de raciocínio (`low`, `high`...). No envio, como em `model`: ausente, o daemon escolhe
    /// ([`crate::run_choice`]); texto vazio é o padrão da CLI. Gravado, `None` é o padrão da CLI.
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub autonomy: Autonomy,
    /// Roda numa worktree e branch próprias do repositório, em vez da pasta do projeto.
    #[serde(default)]
    pub isolated: bool,
    /// A branch de onde a worktree parte e para onde o trabalho volta (local, ou remota como `origin/x`). Ausente: o commit
    /// atual da pasta. Só vale com `isolated`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub base_branch: Option<String>,
    /// Issue ou work item de onde a tarefa saiu.
    #[serde(default)]
    pub source: Option<WorkItemRef>,
    /// Outros itens de referência (até [`MAX_RELATED`]). Só `source` recebe o comentário e conta nas listas por
    /// item; subtarefas e revisão não herdam estes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<WorkItemRef>>")]
    pub related: Vec<WorkItemRef>,
    /// Preset de onde a tarefa saiu. No envio, o daemon copia dele `role` (o nome),
    /// `instructions` e `delegates_to`: a tarefa não muda se o preset for editado.
    #[serde(default)]
    pub preset_id: Option<Uuid>,
    /// Instruções de sistema do preset.
    #[serde(default)]
    pub instructions: Option<String>,
    /// Presets para os quais a tarefa pode delegar. `None`: livre (qualquer agent ou preset);
    /// lista vazia: não delega.
    #[serde(default)]
    pub delegates_to: Option<Vec<Uuid>>,
    /// Só começa quando esta outra tarefa terminar com sucesso; se ela falhar ou for cancelada,
    /// esta é cancelada sem rodar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Uuid>,
    /// Agendada: espera na fila até este horário.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at: Option<DateTime<Utc>>,
    /// Com `start_at`: ao começar, já agenda a próxima para o mesmo horário do dia seguinte.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat_daily: bool,
    /// Quantas vezes ainda reenviar sozinha se falhar (até 3); cada reenvio leva um a menos.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub auto_retry: u8,
    /// Preset que revisa o diff da worktree quando a tarefa conclui (vira uma subtarefa na mesma worktree).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_with: Option<Uuid>,
    /// Revisa a worktree desta tarefa: roda na pasta dela e recebe a ferramenta `changes`,
    /// que devolve o diff. Só vale para a própria tarefa mãe ou uma irmã (`Manager::submit_inner_with`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_of: Option<Uuid>,
    /// Critérios de aceite: vão para as instruções do agent e para a revisão automática.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub criteria: Vec<String>,
    /// Tempo máximo de cada turno, em segundos: passado, a CLI é encerrada e a tarefa falha.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u32>,
    /// Conversa solta: fica fora das listas e das contagens, a menos que o filtro
    /// peça (`TaskFilter.chat`). [`crate::Manager::promote_chat`] a transforma em tarefa comum.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chat: bool,
    /// De onde veio o chat (só vale com `chat`): as listas de conversas do usuário mostram só as do painel.
    #[serde(default, skip_serializing_if = "ChatKind::is_panel")]
    pub chat_kind: ChatKind,
    /// Servidores MCP HTTP cujas ferramentas o daemon repassa à tarefa (`<nome>__<ferramenta>`).
    /// Vem do preset ([`Preset::mcp_servers`]); sem preset, a lista não pode levar `token_env`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<McpServerRef>,
    /// Plugins (ids) cujas ferramentas o daemon repassa à tarefa (`<plugin>__<ferramenta>`). Vem só do
    /// preset ([`Preset::plugin_tools`]): sem preset, a lista precisa vir vazia.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_tools: Vec<String>,
    /// Conexões (servidores MCP do usuário) cujas ferramentas o daemon repassa à tarefa, pelo nome
    /// ([`crate::connections`]). No envio, `None` vira a lista resolvida das camadas (toda tarefa, projeto,
    /// preset); uma lista vinda no envio vale como está (o Delegar liga e desliga). A definição de cada
    /// conexão vem do registro na hora da chamada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connections: Option<Vec<String>>,
    /// Skills da biblioteca do daemon entregues à tarefa ([`crate::skills`]); mesma regra de `connections`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<String>>,
    /// Conta do Claude Code que roda a tarefa: o nome da pasta de configuração (`claude-work` para
    /// `~/.claude-work`, ver [`crate::sessions::claude_account`]). Sem ela no envio, o daemon escolhe
    /// ([`crate::run_choice`]) e grava o nome; só tarefa antiga fica sem, e roda na conta principal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// De onde saíram o modelo, o esforço e a conta. Só o daemon grava; o que vier no envio é ignorado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub chosen_by: Option<crate::run_choice::ChosenBy>,
    // Pastas adicionais do espaço, sempre recalculadas pelo daemon no envio.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<String>>")]
    pub shared_dirs: Vec<String>,
    /// O agent aprende a montar painéis na resposta (ADR 0066). Decidido pelo daemon no envio, pela opção das configurações:
    /// mudá-la não mexe nas tarefas que já existem.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub panels: bool,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// Quantos itens de referência uma tarefa guarda.
pub const MAX_RELATED: usize = 10;

/// Os itens de referência sem repetição e sem o de origem, até [`MAX_RELATED`].
pub fn normalize_related(source: Option<&WorkItemRef>, items: Vec<WorkItemRef>) -> Result<Vec<WorkItemRef>, String> {
    let mut out: Vec<WorkItemRef> = Vec::new();
    for item in items {
        if !source.into_iter().chain(&out).any(|other| other.same_item(&item)) {
            out.push(item);
        }
    }
    if out.len() > MAX_RELATED {
        return Err(format!("uma tarefa guarda até {MAX_RELATED} itens de referência"));
    }
    Ok(out)
}

impl WorkItemRef {
    pub fn same_item(&self, other: &WorkItemRef) -> bool {
        self.provider == other.provider && self.id == other.id
    }
}

/// Referência a um item de trabalho externo: uma issue ou um work item de qualquer provedor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemRef {
    pub provider: crate::integrations::ProviderId,
    pub id: String,
    pub title: String,
    pub url: String,
}

/// Estado do trabalho da tarefa, e não só da CLI dela: o turno pode ter acabado e o trabalho não.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    Running,
    /// O turno acabou bem e há entregas de subtarefas em aberto.
    Waiting,
    /// Há entrega de subtarefa retida.
    Blocked,
    /// Terminou bem e a worktree própria continua aberta, à espera de mesclar ou descartar.
    Review,
    /// Terminou bem e sem nada para revisar.
    Completed,
    Failed,
    Cancelled,
}

impl TaskStatus {
    /// A CLI está fechada: dá para mandar mensagem ou abrir o terminal da tarefa.
    pub fn is_idle(self) -> bool {
        !matches!(self, TaskStatus::Queued | TaskStatus::Running)
    }

    /// O trabalho acabou, bem ou mal.
    pub fn is_settled(self) -> bool {
        self.succeeded() || matches!(self, TaskStatus::Failed | TaskStatus::Cancelled)
    }

    /// O trabalho acabou bem, com ou sem worktree para revisar.
    pub fn succeeded(self) -> bool {
        matches!(self, TaskStatus::Review | TaskStatus::Completed)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Queued => "queued",
            TaskStatus::Running => "running",
            TaskStatus::Waiting => "waiting",
            TaskStatus::Blocked => "blocked",
            TaskStatus::Review => "review",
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
            "waiting" => TaskStatus::Waiting,
            "blocked" => TaskStatus::Blocked,
            "review" => TaskStatus::Review,
            "completed" => TaskStatus::Completed,
            "failed" => TaskStatus::Failed,
            "cancelled" => TaskStatus::Cancelled,
            other => return Err(format!("status desconhecido: {other}")),
        })
    }
}

/// Projeção de leitura do Início. Desserializada diretamente do JSON de uma tarefa,
/// sem carregar instruções, anexos, fila de mensagens ou histórico de consumo.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskSummary {
    pub id: Uuid,
    pub status: TaskStatus,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub session_id: Option<String>,
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cost_estimated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_equivalent_usd: Option<f64>,
    pub summary: Option<String>,
    pub retry_of: Option<Uuid>,
    #[serde(default)]
    pub worktree: Option<TaskWorktree>,
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureKind>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asking: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<WaitReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub retry: Option<ProviderRetry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::questions::AgentQuestion>>")]
    pub questions: Vec<crate::questions::AgentQuestion>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub meta: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    pub agent: AgentKind,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<MessagePart>>")]
    pub parts: Vec<MessagePart>,
    pub cwd: String,
    /// Conversa do Chat: o app abre a tela dela em `/chat`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chat: bool,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub source: Option<WorkItemRef>,
    #[serde(default)]
    pub preset_id: Option<Uuid>,
    /// Conta do Claude Code em que rodou: se faltou login, é nela que o usuário entra.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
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
    /// `cost_usd` (ou parte dele) foi calculado pelos tokens, porque a CLI não informa custo.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cost_estimated: bool,
    /// Quanto os turnos feitos num plano por assinatura custariam pela API. Não entra em `cost_usd`,
    /// mas entra no consumo total (ver [`Task::consumed_usd`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_equivalent_usd: Option<f64>,
    /// Modelo que a CLI informou ter usado no último turno (pode diferir de `spec.model`, que fica
    /// vazio quando vale o padrão da CLI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_used: Option<String>,
    /// Esforço com que o último turno rodou, lido do histórico que a CLI grava (pode diferir de `spec.effort`, que fica vazio
    /// quando vale o padrão da CLI). Ausente: a CLI não o gravou, ou a escolha mudou e o turno ainda não respondeu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort_used: Option<String>,
    /// Última mensagem final do agent ou motivo da falha.
    pub summary: Option<String>,
    /// Tarefa de origem quando esta é um reenvio.
    pub retry_of: Option<Uuid>,
    /// Quantas instruções a tarefa já recebeu (a inicial conta como 1).
    #[serde(default = "one")]
    pub turns: u32,
    #[serde(default)]
    pub worktree: Option<TaskWorktree>,
    /// O pull request aberto com o trabalho da worktree (ADR 0038). Gravado pela publicação, com o resto do
    /// andamento.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pull: Option<TaskPull>,
    /// Tarefa que delegou esta pelas ferramentas de orquestração. `None` nas do usuário.
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    /// Tarefa do usuário no topo da árvore. `None` quando esta é a própria raiz.
    #[serde(default)]
    pub root_id: Option<Uuid>,
    /// Tokens somados dos turnos, quando a CLI informa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<TokenUsage>,
    /// Tokens e custo informado pela CLI por modelo, somados dos turnos. Guardam o que entrou no
    /// cálculo de `cost_usd`/`api_equivalent_usd` (ver [`crate::cost`]). Vazio nas tarefas antigas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usage_by_model: Vec<ModelUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub context: Option<ContextUse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub meter: Option<SessionMeter>,
    /// Parou no limite do plano e continua sozinha quando ele renovar (ADR 0106).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limit_resume: Option<LimitResume>,
    /// Onde o agent está, se a CLI o levou para outra worktree no meio da conversa. Só para mostrar: a tarefa continua rodando em
    /// [`Task::run_dir`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub agent_folder: Option<crate::agent_folder::AgentFolder>,
    /// O que os avisos ao agent comparam e já disseram (ADR 0105).
    #[serde(default, skip_serializing_if = "is_default")]
    #[ts(optional, as = "Option<crate::turn_notes::TurnMarks>")]
    pub marks: crate::turn_notes::TurnMarks,
    /// O provedor do modelo falhou e a CLI está tentando de novo. Some quando o trabalho continua ou o turno acaba.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub retry: Option<ProviderRetry>,
    /// Interrompida porque o daemon parou com ela rodando; dá para continuar a sessão.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub interrupted: bool,
    /// Causa provável da falha, lida nas mensagens de erro da CLI (para sugerir o que fazer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureKind>,
    /// O turno terminou bem com uma pergunta ([`asks_question`]), que é o `summary`, ou com alguma de `questions` aberta: o
    /// trabalho não acabou. O texto sai de [`Task::asked`].
    /// Gravada no fim do turno que rodou a CLI e limpa no começo do próximo (ADR 0026).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asking: bool,
    /// Por que uma tarefa na fila ainda não começou. Some quando ela começa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<WaitReason>,
    /// Fixada pelo usuário: aparece primeiro na lateral.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Anotações do usuário sobre a tarefa (decisões, o que falta). Não vão para o agent.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Etiquetas livres do usuário ("bug", "sprint-12"), já normalizadas por [`normalize_labels`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// Metadados de quem automatiza (cliente da API, plugin), com namespace na chave
    /// (`workflow.step`); limites em [`validate_meta`]. Campo do usuário: o andamento não o apaga, o
    /// reenvio copia e as subtarefas não herdam.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub meta: std::collections::BTreeMap<String, String>,
    /// Referência do cliente no envio ([`valid_client_ref`]): enviar de novo com a mesma devolve esta
    /// tarefa em vez de criar outra. Única entre as tarefas; reenvio, repetição, revisão e subtarefas
    /// não copiam.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ref: Option<String>,
    /// Nome dado pelo usuário (no lugar da primeira linha do pedido). Campo do usuário.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Mensagens do usuário esperando o turno atual acabar; saem uma por turno, na ordem. Campo do
    /// usuário: só [`crate::Store::update_task`] grava.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<QueuedMessage>>")]
    pub queue: Vec<QueuedMessage>,
    /// As perguntas que o agent deixou para o usuário (`question_create`), da mais antiga para a mais nova. Gravadas só por
    /// [`crate::Store::update_task`], como a fila.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::questions::AgentQuestion>>")]
    pub questions: Vec<crate::questions::AgentQuestion>,
    /// As tarefas que o agent sugeriu ao usuário (`suggest_task`). Gravadas só por [`crate::Store::update_task`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::suggestions::TaskSuggestion>>")]
    pub suggestions: Vec<crate::suggestions::TaskSuggestion>,
    /// O fecho do último trabalho (`wrap_up`). Gravado só por [`crate::Store::update_task`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub wrap_up: Option<crate::suggestions::WrapUp>,
    /// Os painéis que o usuário já respondeu, para o app os mostrar travados. Gravados só por [`crate::Store::update_task`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::panels::PanelAnswer>>")]
    pub panel_answers: Vec<crate::panels::PanelAnswer>,
    /// Os pull requests e as issues ligados à conversa (ADR 0069), inclusive os que o usuário tirou. Gravados só por
    /// [`crate::Store::update_task`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::conversation_links::ConversationLink>>")]
    pub links: Vec<crate::conversation_links::ConversationLink>,
    /// Quando o usuário deu o assunto por encerrado; com o turno ainda aberto, o pedido de concluir no fim.
    /// Não muda `status` (ADR 0021). Campo do usuário: um turno novo, ou um fim que não seja `completed`,
    /// o limpa ([`Task::keeps_closed`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub closed_at: Option<DateTime<Utc>>,
    /// Quando o usuário comentou no item de origem por aqui; trocar a origem limpa. Campo do usuário.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub commented_at: Option<DateTime<Utc>>,
    /// O plano do agent que o usuário dispensou na conversa, pelo id que o app dá a ele (ADR 0030): um plano novo tem
    /// outro. Campo do usuário.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub dismissed_plan: Option<String>,
    /// O usuário pediu o que o agent está respondendo, pelo app, pela `av` ou pelo terminal (ADR 0082). `false` no que um
    /// agendamento, um bot, um plugin, um token de API ou o próprio daemon abriu. Gravada no começo do turno e, no meio dele,
    /// só por [`crate::Store::update_task`]: a cópia de quem roda a tarefa não a muda.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub asked_by_user: bool,
    /// Quem pediu a tarefa. Gravada no envio, nunca aceita de um cliente. Ausente: não se sabe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin: Option<MessageOrigin>,
    /// O id do plugin que a pediu, com `origin` `plugin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin_plugin: Option<String>,
    /// Origem quando o diretório de execução pertence a outra worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin_dir: Option<String>,
    /// Sessão do terminal que delegou a tarefa (ADR 0020). Só o daemon grava; o reenvio não copia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub terminal: Option<TerminalOrigin>,
}

/// A volta marcada de uma conversa que parou no limite do plano.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct LimitResume {
    pub at: DateTime<Utc>,
    /// Qual volta seguida esta é, sem uma mensagem do usuário no meio, e quantas cabem.
    pub attempt: u32,
    pub max: u32,
    /// O usuário a pediu nesta conversa: vale mesmo com a opção geral desligada.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub asked: bool,
}

/// A sessão do terminal de onde uma tarefa saiu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TerminalOrigin {
    pub session: String,
    /// O nome que a CLI deu de si (`kiro-cli`, `gemini-cli`...): só informação, não identidade.
    pub client: String,
    pub project: Uuid,
}

/// O agent encerrou o turno com uma pergunta: a resposta começa por "Pergunta:" (ou "Question:"), mesmo em
/// negrito ou como título, ou traz uma linha dessas seguida das opções `A)` e `B)` (o modelo às vezes conta antes o que
/// já fez). É a convenção que o prompt de sistema ensina (`adapters::SUBTASK_GUIDE` e `adapters::USER_GUIDE`), e o app a
/// repete em `lib/asked-question.ts`.
pub fn asks_question(text: &str) -> bool {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    if lines.next().is_some_and(asks_line) {
        return true;
    }
    let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    lines.iter().enumerate().any(|(at, line)| {
        // A pergunta pode ocupar mais de uma linha antes das opções.
        asks_line(line) && lines[at + 1..].iter().take(4).zip(lines[at + 1..].iter().skip(1)).any(|(a, b)| is_option(a, 'A') && is_option(b, 'B'))
    })
}

/// O texto da pergunta com que `text` termina o turno, sem o "Pergunta:" nem as opções. `None` se ele não pergunta.
pub(crate) fn asked_text(text: &str) -> Option<String> {
    let at = asked_at(text)?;
    let lines: Vec<&str> = text.lines().collect();
    let asked: Vec<&str> = lines[at..].iter().enumerate().take_while(|(i, line)| *i == 0 || !(line.trim().is_empty() || is_option(line, 'A'))).map(|(_, line)| *line).collect();
    asked.join(" ").split_once(':').map(|(_, rest)| rest.trim_start_matches([' ', '*', '_']).to_owned())
}

/// A linha de `text` em que começa a pergunta que termina o turno. `None` se ele não pergunta.
pub(crate) fn asked_at(text: &str) -> Option<usize> {
    if !asks_question(text) {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    let heads = lines.iter().enumerate().filter(|(_, line)| asks_line(line)).map(|(at, _)| at);
    let first = lines.iter().position(|line| !line.trim().is_empty())?;
    // Como em `asks_question`: a resposta que já começa perguntando, ou a linha seguida das opções.
    heads.clone().find(|at| *at == first).or_else(|| heads.clone().find(|at| asks_question(&lines[*at..].join("\n")) && lines[*at + 1..].iter().any(|l| is_option(l, 'A'))))
}

fn asks_line(line: &str) -> bool {
    let start = line.trim_start().trim_start_matches(['#', '>', '*', '_', ' ']);
    let head: String = start.chars().take(9).collect::<String>().to_lowercase();
    head.starts_with("pergunta:") || head.starts_with("question:")
}

/// `A) texto`, também como item de lista ou em negrito.
fn is_option(line: &str, letter: char) -> bool {
    let start = line.trim_start_matches([' ', '\t', '-', '*', '•', '_']);
    start.strip_prefix(letter).is_some_and(|rest| rest.starts_with([')', '.', ':']))
}

impl Task {
    /// A tarefa trabalha, ou o último turno acabou desde `since`.
    pub(crate) fn active_since(&self, since: DateTime<Utc>) -> bool {
        !self.status.is_idle() || self.finished_at.unwrap_or(self.created_at) >= since
    }

    /// Com o turno acabado em `text`, ainda há o que o usuário responder: uma pergunta aberta, ou a do fim do turno. A do fim que só
    /// repete uma ignorada desde que o turno começou não conta.
    pub(crate) fn still_asks(&self, text: Option<&str>) -> bool {
        let ignored = |text: &str| self.questions.iter().any(|q| q.ignored_at.is_some_and(|at| self.started_at.is_none_or(|start| at >= start)) && q.repeated_by(text));
        self.questions.iter().any(|q| q.is_open()) || text.is_some_and(|text| asks_question(text) && !ignored(text))
    }

    /// O que o agent espera saber do usuário, com o turno acabado: a pergunta aberta mais antiga ou o fim que é a pergunta.
    pub fn asked(&self) -> Option<&str> {
        let summary = self.summary.as_deref().filter(|s| asks_question(s));
        self.asking.then(|| summary.or_else(|| self.questions.iter().find(|q| q.is_open()).map(|q| q.text.as_str()))).flatten()
    }

    pub fn origin(&self) -> &str {
        self.origin_dir.as_deref().unwrap_or(&self.spec.cwd)
    }

    /// Se `closed_at` continua valendo quando o estado vai de `before` a `after`: voltar a trabalhar reabre,
    /// e o pedido feito durante o trabalho só vale se ele acabar em `completed`.
    pub fn keeps_closed(before: TaskStatus, after: TaskStatus) -> bool {
        if before.is_settled() {
            after.is_settled()
        } else {
            !after.is_settled() || after == TaskStatus::Completed
        }
    }

    /// Onde o agent roda: a worktree da tarefa, se houver, ou a pasta do projeto.
    pub fn run_dir(&self) -> &str {
        self.worktree.as_ref().map_or(&self.spec.cwd, |w| &w.dir)
    }

    /// Consumo da tarefa, somando gasto e equivalente em API dos turnos por assinatura.
    pub fn consumed_usd(&self) -> f64 {
        self.cost_usd.unwrap_or(0.0) + self.api_equivalent_usd.unwrap_or(0.0)
    }

    /// Guarda na worktree o commit atual do pull request, publicado ou vinculado. Também o de um PR aberto antes de
    /// `TaskWorktree.published` existir.
    pub(crate) fn note_pull(&mut self) {
        if let (Some(pull), Some(wt)) = (&self.pull, &mut self.worktree)
            && !wt.published.contains(&pull.commit)
        {
            wt.published.push(pull.commit.clone());
        }
    }

    /// A worktree da própria tarefa ainda está aberta (a de quem só revisa é de outra tarefa).
    pub fn has_open_worktree(&self) -> bool {
        self.worktree.as_ref().is_some_and(|w| w.state == WorktreeState::Active)
    }

    /// O estado que a tarefa grava ao terminar em `status`: quem terminou bem fica em revisão enquanto
    /// a worktree própria estiver aberta e conclui quando ela é mesclada ou descartada, ou quando se sabe que não há o que
    /// revisar nela ([`TaskWorktree::unchanged`]).
    pub fn settled_as(&self, status: TaskStatus) -> TaskStatus {
        match status {
            s if !s.succeeded() => s,
            _ if self.worktree.as_ref().is_some_and(|w| w.state == WorktreeState::Active && !w.unchanged) => TaskStatus::Review,
            _ => TaskStatus::Completed,
        }
    }

    /// Está na fila sem nunca ter aberto a CLI e, por ser agendada, subtarefa ou de um terminal, volta a esperar
    /// depois de um reinício. Quem já recebeu outra mensagem não (uma cancelada na fila que o usuário retomou): o que
    /// voltaria é o pedido original.
    pub(crate) fn waits_again(&self) -> bool {
        self.status == TaskStatus::Queued
            && self.started_at.is_none()
            && self.turns == 1
            && (self.spec.start_at.is_some() || self.parent_id.is_some() || self.terminal.is_some())
    }

    /// Raiz da árvore de delegação a que a tarefa pertence.
    pub fn root(&self) -> Uuid {
        self.root_id.unwrap_or(self.id)
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

fn one() -> u32 {
    1
}

/// Última atividade de uma tarefa com a CLI aberta (`GET /api/tasks/activity`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskActivity {
    pub id: Uuid,
    pub last_event_at: DateTime<Utc>,
}

/// Prévia de um envio (`POST /api/tasks/preview`): o que o agent recebe, sem criar a tarefa.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskPreview {
    /// Instruções de sistema finais: preset, critérios de aceite e instruções do projeto.
    pub instructions: Option<String>,
    pub role: Option<String>,
    pub cwd: String,
    pub program: String,
    pub args: Vec<String>,
    /// O que vai pela entrada padrão (o prompt, em algumas CLIs).
    pub stdin: String,
    /// Etiquetas que as regras automáticas vão pôr na tarefa.
    #[serde(default)]
    pub labels: Vec<String>,
}

/// Motivo da espera de uma tarefa na fila.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WaitReason {
    /// Agendada: espera `spec.start_at`.
    Schedule,
    /// Espera `spec.after` terminar.
    Dependency,
    /// Espera uma vaga no projeto (`AV_MAX_RUNNING`).
    Slot,
    /// O projeto está pausado.
    Paused,
    /// Subtarefa esperando vaga na árvore, ou tarefa de terminal no projeto (`AV_MAX_SUBTASKS`).
    Subtask,
    /// Rodando: o agent está livre e só espera o que deixou rodando. Ou o turno da CLI acabou com um comando em segundo
    /// plano vivo, e o trabalho só assenta quando ele acabar (ADR 0028), ou o turno segue aberto e o agent não faz mais
    /// nada até o comando acabar (Oh My Pi, scripts do Claude Code).
    Background,
    /// Rodando: a CLI espera a resposta do usuário a uma pergunta (ADR 0030). O tempo máximo do
    /// turno (`timeout_secs`) não corre enquanto isso.
    Permission,
}

#[cfg(test)]
mod tests;
