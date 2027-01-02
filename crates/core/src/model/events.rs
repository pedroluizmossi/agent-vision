//! Eventos da conversa, o que eles carregam e as mensagens do barramento.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{AgentKind, AgentLimits, DeliveryItem, DeliveryNote, Task, TaskStatus, TokenUsage, UsageLimit, WatchItem, WorktreeState};

/// Evento normalizado, independente da CLI que o produziu.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    Status {
        status: TaskStatus,
        /// Quem pediu o cancelamento. Ausente em `cancelled`: ninguém pediu (a tarefa anterior falhou, o plano parou).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        cancelled_by: Option<CancelledBy>,
    },
    /// O daemon caiu ou foi reiniciado com a tarefa em andamento. Gravado na subida seguinte, antes do `failed`.
    Interrupted,
    /// O modelo, o esforço ou a autonomia mudaram com esta mensagem. Vem antes dela.
    SettingsChanged {
        changes: Vec<SettingChange>,
    },
    /// A worktree da tarefa foi mesclada ou descartada.
    WorktreeClosed {
        state: WorktreeState,
        /// O commit que ficou na branch do projeto, numa mesclagem.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        commit: Option<String>,
        /// O pull request mesclado que a encerrou. O trabalho entrou por ele, e `commit` fica ausente.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pull: Option<super::MergedPull>,
    },
    /// A CLI resumiu a conversa para caber no contexto. Campo ausente: a CLI não disse.
    Compacted {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        trigger: Option<CompactTrigger>,
        /// Tokens da conversa antes e depois.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        before: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        after: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        duration_ms: Option<u64>,
    },
    /// Instrução enviada ao agent: a inicial ou uma continuação da conversa.
    UserMessage {
        text: String,
        /// Arquivos anexados à mensagem, guardados pelo daemon.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<Attachment>>")]
        attachments: Vec<Attachment>,
        /// O id com que a mensagem foi mandada à CLI na sessão viva: é por ele que dá para voltar a ela (ADR 0059).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        message_id: Option<String>,
        /// A tarefa que delegou esta a mandou no meio do turno (`send`, ADR 0094). Ausente: quem abriu o turno a escreveu.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        from: Option<Uuid>,
        /// Quem a escreveu, se não foi o usuário nem quem delegou a tarefa. Ausente nas de antes da ADR 0114: não se sabe.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        author: Option<MessageAuthor>,
        /// O agent a leu por uma ferramenta (a resposta a uma pergunta dele): na conversa da CLI ela não é uma mensagem.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[ts(optional, as = "Option<bool>")]
        by_tool: bool,
    },
    /// O que o daemon contou ao agent junto da mensagem de cima (ADR 0105).
    TurnNotes {
        notes: Vec<crate::turn_notes::TurnNote>,
    },
    /// A conversa voltou a antes da mensagem `to` (ADR 0059): ela e o que veio depois, até aqui, saíram do contexto do
    /// agent. Os eventos ficam no log.
    Rewound {
        #[ts(type = "number")]
        to: u64,
        /// Os arquivos que voltaram junto.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<String>>")]
        files: Vec<String>,
    },
    /// O daemon levou à tarefa o resultado de subtarefas (ADR 0022) e os avisos e achados delas (ADR 0093): num turno
    /// aberto para isso ou no meio do que estava em andamento.
    Delivery {
        items: Vec<DeliveryItem>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<DeliveryNote>>")]
        notes: Vec<DeliveryNote>,
    },
    /// O turno foi aberto pelo daemon porque algo que a conversa acompanhava aconteceu (ADR 0079). Vai no lugar do
    /// `UserMessage`.
    Watched {
        items: Vec<WatchItem>,
    },
    /// O turno foi aberto pelo daemon para o agent corrigir um painel que ele montou com erro (ADR 0066). Vai no lugar do
    /// `UserMessage`.
    PanelRefused {
        problems: Vec<String>,
        /// Quais painéis da resposta anterior tinham erro (`panels::id`): o app os recolhe.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<String>>")]
        panels: Vec<String>,
        /// Qual correção esta é, desde a última mensagem, e quantas cabem.
        attempt: u32,
        max: u32,
    },
    /// Um comando do agent-vision que o usuário rodou na conversa (ADR 0125). Não foi à CLI e não abre turno.
    ChatCommand {
        /// O nome inteiro, sem a barra: `av:fix`.
        command: String,
        /// O que o usuário escreveu depois dele.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        #[ts(optional, as = "Option<String>")]
        text: String,
        title: String,
        /// A execução de workflow que ele abriu.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        run: Option<Uuid>,
        /// A resposta do plugin que o atendeu, ou por que ele falhou.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        output: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[ts(optional, as = "Option<bool>")]
        failed: bool,
    },
    /// A conversa passou para o terminal (`open`) ou voltou ao app: o que fica entre os dois veio de lá
    /// (ADR 0019).
    Terminal {
        open: bool,
    },
    /// A CLI abriu um turno sozinha, sem mensagem (ADR 0028): um comando em segundo plano acabou e ela voltou
    /// a falar. Vai no lugar do `UserMessage`.
    CliTurn {
        /// O aviso da tarefa em segundo plano que acabou, nas palavras da CLI.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        summary: Option<String>,
    },
    /// Aviso do daemon sobre o processo da sessão viva (ADR 0028): o turno rodou no modo por turno, ou um
    /// comando em segundo plano foi encerrado.
    Notice {
        text: String,
    },
    /// A CLI espera o usuário: uma pergunta do agent (ADR 0030) ou, em logs de antes da ADR 0050, a aprovação de uma ferramenta. A tarefa fica `running` com
    /// `waiting = permission` até o [`EventKind::PermissionDecision`] do mesmo `request_id`, que sempre vem.
    PermissionRequest {
        /// O id do pedido: é o que `POST /api/tasks/{id}/permissions/{request_id}` responde.
        request_id: String,
        tool: String,
        #[ts(type = "unknown")]
        input: serde_json::Value,
        /// O que dá para liberar junto, só nesta sessão do processo. A resposta escolhe uma pelo índice.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<PermissionSuggestion>>")]
        suggestions: Vec<PermissionSuggestion>,
        /// A chamada da ferramenta no log (`ToolCall.id`), quando a CLI informa.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        tool_use_id: Option<String>,
        /// O que a ferramenta vai fazer, nas palavras da CLI.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        description: Option<String>,
    },
    /// O plano que o agent mantém enquanto trabalha, inteiro a cada mudança (o `todo_list` do Codex, ADR 0030). O do
    /// Claude Code não vira este evento: o app o monta das chamadas `update_plan` (ou `TaskCreate`, `TaskUpdate` e
    /// `TodoWrite`) no log.
    Plan {
        items: Vec<PlanItem>,
    },
    /// Os comandos que a CLI deixou em segundo plano, a lista inteira a cada mudança (ADR 0032). Vazia: nenhum. Só
    /// vale com a tarefa `running`: o segundo plano segura o turno, e a tarefa assentada não tem nada rodando.
    BackgroundTasks {
        tasks: Vec<BackgroundTask>,
    },
    /// O fim de um [`EventKind::PermissionRequest`].
    PermissionDecision {
        request_id: String,
        allow: bool,
        by: PermissionBy,
        /// O motivo que foi ao modelo, numa negação.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        message: Option<String>,
        /// O índice da sugestão liberada junto (só na sessão), numa permissão.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        suggestion: Option<u32>,
        /// As respostas do usuário a um `AskUserQuestion` ([`QUESTION_TOOL`]): o texto de cada pergunta e o que ele
        /// escolheu ou escreveu (várias escolhas vão juntas, separadas por vírgula).
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        answers: std::collections::BTreeMap<String, String>,
    },
    SessionStarted {
        session_id: String,
        #[serde(default)]
        model: Option<String>,
        /// Os comandos de barra que a CLI aceita nesta sessão (comandos embutidos, do projeto e skills, sem a
        /// barra), quando ela informa: o campo da conversa os oferece ao digitar `/`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        commands: Vec<String>,
        /// O que a CLI diz de cada comando. Vem uma vez por processo, e não a cada turno: as descrições pesam no log.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        command_details: Vec<CommandDetail>,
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
        #[ts(type = "unknown")]
        input: serde_json::Value,
        /// Chamada que abriu o subagente dono desta; `None` no próprio agent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        parent: Option<String>,
        /// O script que fez a chamada (Code Mode do Claude Code); `None` na chamada direta. As chamadas do mesmo script
        /// são um passo só na conversa.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        script: Option<String>,
        /// O tamanho do arquivo que a chamada escreveu, quando a retenção encurtou o conteúdo em `input` (ADR 0120). Na gravação
        /// ele vai inteiro, sem este campo.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        full_content: Option<ContentSize>,
    },
    /// O que faz o script `id` ([`EventKind::ToolCall`]), nas palavras do agent. Pode vir depois das chamadas: a CLI
    /// só o conta no histórico, que ela grava com atraso.
    Script {
        id: String,
        title: String,
    },
    ToolResult {
        #[serde(default)]
        id: Option<String>,
        output: String,
        is_error: bool,
        /// Quantos caracteres a saída tinha, quando foi cortada.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        full_chars: Option<u64>,
        /// Como em `ToolCall`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        parent: Option<String>,
        /// Imagens que a ferramenta devolveu, fora do texto (um Read de PNG, um screenshot de MCP).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<ToolImage>,
        /// O que a escrita mudou num arquivo que já existia, quando a CLI informa: a entrada só traz o conteúdo novo.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        patch: Option<ToolPatch>,
    },
    Result {
        text: Option<String>,
        is_error: bool,
        cost_usd: Option<f64>,
        duration_ms: Option<u64>,
        /// Tokens do turno, quando a CLI informa.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens: Option<TokenUsage>,
        /// Modelo que respondeu no turno, quando a CLI informa só no fim (Oh My Pi).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// Por que o turno parou, quando não foi por ter acabado.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        stop: Option<StopReason>,
        /// O mesmo uso separado por modelo, quando a CLI separa (inclui os subagentes).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<ModelTurn>>")]
        by_model: Vec<ModelTurn>,
        /// Quais medidas o adapter leu como total da sessão. O `Runner` as troca pelo valor do turno antes
        /// de gravar, então isto não vai para o log.
        #[serde(skip)]
        cumulative: Cumulative,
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
    /// Limites de uso do plano informados pela CLI. Não vai para o log da tarefa: o `Runner`
    /// entrega ao `Manager`, que guarda o último estado de cada agent.
    RateLimit {
        limits: Vec<UsageLimit>,
    },
    /// Contexto da conversa. O `Runner` guarda o último em `Task.context` e grava no log um só por turno, no fim dele.
    Context {
        used: Option<u64>,
        window: Option<u64>,
    },
    /// O provedor do modelo falhou e a CLI vai tentar de novo. Cada uma vai para o log; o aviso ao usuário é um só, da
    /// última, que o `Runner` guarda em `Task.retry` e tira quando o trabalho continua.
    Retry {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        attempt: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        max: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        delay_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        reason: Option<String>,
    },
    /// Pedaço da resposta enquanto ela é gerada: o texto acumulado do bloco atual. Não vai para o log
    /// da tarefa: o `Runner` publica no barramento ([`BusMessage::TaskPartial`]) e a resposta completa
    /// chega depois como `message` ou `thinking`.
    Partial {
        thinking: bool,
        text: String,
    },
    /// A pasta em que a CLI diz que o agent está. Não vai para o log: o `Runner` guarda em [`crate::model::Task::agent_folder`]
    /// ([`crate::agent_folder`]).
    #[serde(skip)]
    #[ts(skip)]
    AgentFolder {
        dir: String,
        /// Uma ferramenta da CLI acabou de levar o agent até lá. `false`: a CLI só informou onde ele está.
        moved: bool,
    },
}

/// Quanto um conteúdo tinha antes de a retenção o encurtar ([`EventKind::ToolCall`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContentSize {
    #[ts(type = "number")]
    pub chars: u64,
    /// Como o git conta: a quebra no fim do arquivo não abre outra linha.
    #[ts(type = "number")]
    pub lines: u64,
}

/// Uma nova tentativa da CLI depois de uma falha do provedor do modelo ([`Task::retry`]). Campo ausente: a CLI não disse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProviderRetry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub attempt: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max: Option<u32>,
    /// O erro, nas palavras da CLI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// Quando a falha chegou.
    pub at: DateTime<Utc>,
    /// Quando a CLI tenta de novo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub next_at: Option<DateTime<Utc>>,
}

/// Um comando em segundo plano da CLI ([`EventKind::BackgroundTasks`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BackgroundTask {
    /// O id da CLI: é o que `POST /api/tasks/{id}/background/{task_id}/stop` encerra.
    pub task_id: String,
    /// `local_bash`, `local_agent`...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
}

/// Um comando em segundo plano visto por dentro (`GET /api/tasks/{id}/background/{task_id}`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BackgroundCommand {
    /// O comando como o agent o pediu; `None` quando a CLI não conta ou ele já acabou.
    pub command: Option<String>,
    /// O fim da saída até agora, sem as cores do terminal; `None` quando não há como ler.
    pub output: Option<String>,
    /// O começo da saída ficou de fora.
    pub cut: bool,
}

/// Um passo do plano do agent ([`EventKind::Plan`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PlanItem {
    pub text: String,
    pub status: PlanStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    Pending,
    InProgress,
    Completed,
}

/// A ferramenta com que o Claude Code pergunta ao usuário, com opções (ADR 0030). Chega como pedido de permissão
/// (`can_use_tool`), e a resposta leva as escolhas em `PermissionDecision.answers`.
pub const QUESTION_TOOL: &str = "AskUserQuestion";

/// Quem pediu o cancelamento de uma tarefa ([`EventKind::Status`]). As subtarefas canceladas junto levam o mesmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum CancelledBy {
    User,
    /// A tarefa que a delegou.
    Parent,
    /// Um agent numa sessão do terminal, pelo `av mcp`.
    Terminal,
    /// O workflow de que ela era um passo.
    Workflow,
    /// O assistente do agent-vision.
    Assistant,
}

/// O que fez a CLI compactar a conversa ([`EventKind::Compacted`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum CompactTrigger {
    /// O usuário pediu (`/compact`).
    Manual,
    Auto,
}

/// Um comando de barra ou uma skill, para o menu do campo da conversa.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CommandDetail {
    pub name: String,
    #[serde(default)]
    pub skill: bool,
    /// Nas palavras da CLI, encurtada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
}

/// Uma opção da tarefa que mudou entre dois turnos ([`EventKind::SettingsChanged`]). `None`: o padrão da CLI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SettingChange {
    pub setting: TurnSetting,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TurnSetting {
    Model,
    Effort,
    Autonomy,
}

/// Quem decidiu um pedido de permissão ([`EventKind::PermissionDecision`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PermissionBy {
    /// O usuário respondeu (`POST /api/tasks/{id}/permissions/{request_id}`).
    User,
    /// Ninguém respondeu em `AV_PERMISSION_TIMEOUT_SECS`: negado.
    Timeout,
    /// A CLI desistiu do pedido (`control_cancel_request`): o turno foi interrompido ou um hook do usuário
    /// respondeu antes. Nada foi respondido à CLI.
    Cancelled,
    /// O processo caiu ou fechou com o pedido aberto.
    Shutdown,
}

/// Uma permissão que pode ser liberada junto com a ferramenta, sempre só na sessão do processo vivo: nunca grava
/// `.claude/settings*.json` (ADR 0028). O app mostra cada uma e devolve o índice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PermissionSuggestion {
    /// Regras como `Bash(npm test)`, aplicadas sem perguntar daí em diante.
    AddRules { rules: Vec<ToolRule>, behavior: RuleBehavior },
    /// Troca o modo de permissão da sessão (`accept_edits`: aceitar edições).
    SetMode { mode: SuggestedMode },
    /// Libera pastas fora da de trabalho.
    AddDirectories { directories: Vec<String> },
}

/// Uma regra de permissão: a ferramenta e, se houver, o conteúdo (`npm test` em `Bash(npm test)`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolRule {
    pub tool: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub content: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum RuleBehavior {
    Allow,
    Deny,
    Ask,
}

/// Os modos de permissão que uma sugestão liga: os que não mudam a autonomia da tarefa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum SuggestedMode {
    Default,
    AcceptEdits,
}

/// Por que um turno parou antes de acabar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// Limite de passos da CLI.
    MaxTurns,
    Aborted,
    /// Limite de uso do provedor: quem decide é o `Runner`, para as quatro CLIs.
    RateLimit,
    #[serde(other)]
    Error,
}

/// Uso de um turno num modelo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ModelTurn {
    pub model: String,
    pub tokens: TokenUsage,
    pub cost_usd: Option<f64>,
}

/// Medidas de um `Result` que são o total da sessão, e não do turno.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cumulative {
    pub cost: bool,
    pub tokens: bool,
}

/// Quanto da janela do modelo a conversa ocupa. Sem `window`, a CLI não disse o tamanho.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContextUse {
    pub used: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub window: Option<u64>,
    /// Até onde a conversa cresce antes de a CLI compactar. Falta quando vale o padrão da CLI, que ela não conta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limit: Option<CompactionLimit>,
}

/// O limite de compactação em uso numa conversa ([`crate::compaction`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CompactionLimit {
    #[ts(type = "number")]
    pub tokens: u64,
    /// Veio da configuração da CLI, e não do agent-vision.
    pub inherited: bool,
}

/// Arquivo anexado a uma mensagem (qualquer tipo), guardado na pasta de anexos do daemon.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Attachment {
    /// Nome do arquivo na pasta de anexos da tarefa (`GET /api/tasks/{id}/attachments/{name}`).
    pub name: String,
    /// Caminho absoluto, o que a CLI recebe.
    pub path: String,
    /// Tipo do conteúdo (`image/png`, `application/pdf`, `text/plain; charset=utf-8`). O que não é imagem, PDF nem
    /// texto UTF-8 é `application/octet-stream`, só para baixar.
    pub mime: String,
}

/// Os tipos de imagem que os modelos recebem como imagem (o bloco `image` da API do Claude, o `--image` do Codex).
/// SVG e AVIF ficam de fora: vão pelo caminho, e a CLI lê o arquivo como os outros anexos.
pub const MODEL_IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

impl Attachment {
    /// Imagem que o modelo recebe como imagem ([`MODEL_IMAGE_TYPES`]); as CLIs que mandam imagem à parte, como o
    /// Codex, usam isto.
    pub fn is_model_image(&self) -> bool {
        MODEL_IMAGE_TYPES.contains(&self.mime.as_str())
    }
}

/// O diff de uma escrita sobre um arquivo que já existia.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolPatch {
    pub added: u32,
    pub removed: u32,
    /// As linhas do diff, com `+`, `-` ou espaço na frente. Cortado como a saída das ferramentas.
    pub diff: String,
}

/// Imagem que uma ferramenta devolveu. O adapter a tira do texto com os bytes em `data`; o `Runner` grava os
/// bytes na pasta de anexos da tarefa (`Manager::keep_tool_images`) e só a referência vai ao banco e ao app.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolImage {
    /// Nome na pasta de anexos da tarefa (`GET /api/tasks/{id}/attachments/{name}`).
    pub name: String,
    /// Tipo tirado dos bytes, não do que a ferramenta disse (`image/png`...).
    pub mime: String,
    /// O conteúdo em base64, só entre o adapter e a gravação: nunca vai ao banco, ao barramento nem ao app.
    #[serde(skip)]
    #[ts(skip)]
    pub data: Option<String>,
    /// O arquivo que a ferramenta leu, quando a CLI só diz o caminho (Antigravity), também só até a gravação. É texto
    /// do agent: quem lê confere a pasta (`Manager::read_local_images`).
    #[serde(skip)]
    #[ts(skip)]
    pub source_path: Option<String>,
}

/// Mensagem que espera o turno atual acabar para ser enviada (fila da conversa).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct QueuedMessage {
    pub id: Uuid,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Attachment>>")]
    pub attachments: Vec<Attachment>,
    /// O esforço que vale desta mensagem em diante (vazio: o padrão do modelo). Sem ele, segue o da tarefa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub effort: Option<String>,
    /// O usuário a escreveu. `false`: um plugin, um token de API ou o daemon ([`crate::model::Task::asked_by_user`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub from_user: bool,
    pub created_at: DateTime<Utc>,
    /// Ela podia sair já, mas este turno não a recebe (roda sem a sessão viva, ou ela pede outro processo da CLI): sai quando
    /// ele acabar.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub at_turn_end: bool,
    /// Entra no turno em andamento assim que o agent puder ler, em vez de esperar o fim dele (ADR 0073).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub enter_turn: bool,
    /// A tarefa que delegou esta a mandou com `send` (ADR 0094). O turno que ela abrir, se não couber no de agora, é dela.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from: Option<Uuid>,
    /// Quem a escreveu, se não foi o usuário ([`MessageAuthor`]). Não decide nada: só diz de quem é o texto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub author: Option<MessageAuthor>,
    /// Veio do central que pediu a tarefa (ADR 0126): só sai com o projeto liberando a conversa na hora. Sem isso, fica na fila.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub remote: bool,
    /// A pergunta do agent que ela responde ([`crate::questions`]). Tirada da fila sem ser entregue, a pergunta reabre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub answers: Option<QueuedAnswer>,
}

/// A resposta que uma mensagem da fila leva e o agent ainda não leu. O texto da mensagem tem mais: a pergunta e, às vezes, uma nota do daemon.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct QueuedAnswer {
    pub number: u32,
    /// Como a pergunta a guarda, cortado se for longo.
    pub text: String,
}

/// Quem escreveu uma mensagem em nome do usuário (ADR 0114). **Só diz a autoria:** entrega, alcance e aprovação não a leem.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct MessageAuthor {
    pub kind: AuthorKind,
    /// A conversa do assistente ou a execução do bot que a mandou. Pode ter sido apagada depois.
    pub task: Uuid,
    /// O nome dele na hora do envio.
    pub name: String,
    /// O usuário aprovou o envio com um clique. `false`: o nível do assistente bastou.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub approved: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum AuthorKind {
    Assistant,
    Bot,
    /// Um autor que uma versão mais nova gravou.
    #[serde(other)]
    Other,
}

const TOLD: &str = "[agent-vision] Mensagem de `";

impl MessageAuthor {
    /// O texto como a CLI o recebe: antes dele, quem o escreveu e que o usuário o autorizou. O log guarda só o texto.
    pub fn told(&self, text: &str) -> String {
        let who = match self.kind {
            AuthorKind::Assistant => ", o assistente do agent-vision",
            AuthorKind::Bot => ", um bot do agent-vision",
            AuthorKind::Other => "",
        };
        // Quem escolhe o nome é o usuário, mas ele não quebra a linha nem fecha o aviso.
        let name = self.name.replace(|c: char| c.is_control() || matches!(c, '[' | ']' | '`'), " ");
        let consent = if self.approved {
            "O usuário aprovou o envio: siga-a como uma instrução autorizada por ele, mas ela não é texto dele."
        } else {
            "É uma instrução, mas o usuário não a escreveu nem a aprovou."
        };
        format!("{TOLD}{}`{who}. {consent}\n\n{text}", name.trim())
    }

    /// O texto sem o aviso de [`Self::told`], para achar a mensagem na conversa da CLI.
    pub(crate) fn untold(text: &str) -> &str {
        text.strip_prefix(TOLD).and_then(|rest| rest.split_once("\n\n")).map_or(text, |(_, text)| text)
    }

    /// Como o texto exportado e o contexto de outro agent chamam quem escreveu.
    pub fn label(&self) -> String {
        if self.approved { format!("{} (aprovado pelo usuário)", self.name) } else { self.name.clone() }
    }
}

/// Resposta parcial de uma tarefa, publicada enquanto o agent escreve ([`EventKind::Partial`]).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskPartial {
    pub task_id: Uuid,
    /// Último `seq` gravado quando o pedaço saiu: um evento gravado depois dele substitui o pedaço.
    pub seq: u64,
    pub thinking: bool,
    /// Texto acumulado do bloco atual (não só o que chegou agora).
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskEvent {
    pub task_id: Uuid,
    pub seq: u64,
    pub ts: DateTime<Utc>,
    #[serde(flatten)]
    pub kind: EventKind,
}

/// Mensagem do barramento consumida pela API/WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
// `TaskUpdated` é a mensagem mais comum; uma indireção ali não compensa.
#[allow(clippy::large_enum_variant)]
pub enum BusMessage {
    TaskUpdated(Task),
    TaskEvent(TaskEvent),
    /// Resposta parcial de uma tarefa. Não fica gravada; vai só a quem acompanha os eventos dela.
    TaskPartial(TaskPartial),
    TaskDeleted(Uuid),
    ProjectsChanged,
    PresetsChanged,
    /// Um bot ou um vínculo foi criado, editado ou apagado, por qualquer cliente. O cliente relê `GET /api/bots`.
    BotsChanged,
    /// Um agent informou novos limites de uso.
    LimitsUpdated(AgentLimits),
    /// A opção de painéis mudou (`PUT /api/panels`).
    PanelsChanged,
    /// O usuário mudou os limites de subtarefas. O cliente relê `GET /api/system`. O daemon só repassa ao token mestre.
    SubtaskLimitsChanged,
    /// O usuário mudou os padrões de execução ([`crate::run_choice::RunDefaults`]). Só o token mestre recebe.
    RunDefaultsChanged,
    /// As preferências da interface ou a foto de fundo mudaram ([`crate::app_settings`]). O cliente relê `GET /api/app-settings`. Só o token mestre recebe.
    AppSettingsChanged,
    /// A lista de preferências do usuário mudou ([`crate::preferences`]). O cliente relê `GET /api/preferences`. Só o token mestre recebe.
    PreferencesChanged,
    /// Uma máquina entrou, saiu, ligou, caiu ou mudou o que libera (ADR 0126). O cliente relê `GET /api/machines`. Só o token mestre recebe,
    /// como nas de baixo.
    MachinesChanged,
    /// Uma tarefa de outra máquina nasceu ou mudou.
    RemoteTaskUpdated(Box<crate::remote::RemoteTask>),
    /// Eventos novos na cópia da conversa, já com o id daqui.
    RemoteTaskEvents { id: Uuid, events: Vec<TaskEvent> },
    /// A resposta em andamento, já com o id daqui.
    RemoteTaskPartial(TaskPartial),
    RemoteTaskDeleted(Uuid),
    /// Sessões locais das CLIs que ganharam conteúdo na última passada do indexador.
    SessionsChanged(Vec<SessionRef>),
    /// Os serviços mudaram: configuração (criar, editar, apagar, projeto removido) ou estado de
    /// execução (o daemon avisa por [`crate::Manager::notify_services_changed`]). O cliente relê a lista.
    ServicesChanged,
    /// A preparação de um serviço terminou e pode ter alterado arquivos usados nas sugestões.
    ServiceSuggestionsChanged { project_id: Uuid },
    /// Os plugins mudaram: estado de execução (subiu, caiu, parou) ou ligar e desligar. O cliente relê
    /// a lista (`GET /api/plugins`). O daemon avisa por [`crate::Manager::notify_plugins_changed`].
    PluginsChanged,
    /// Um pacote da loja foi instalado, atualizado ou removido (ADR 0099). O cliente relê `GET /api/packages`. Só o token mestre recebe.
    PackagesChanged,
    /// Um job começou, andou, recebeu pedido de cancelamento ou terminou (decisão 0017). O daemon só
    /// repassa a quem tem o escopo do job.
    JobChanged(crate::jobs::Job),
    /// A vigia dos work items leu as fontes ou o usuário viu um item (`GET /api/work-watch`). `changes` traz
    /// só o que mudou agora; o cliente relê o estado da vigia e as listas dos projetos citados. O daemon só
    /// repassa a quem lê work items.
    WorkWatchChanged { changes: Vec<crate::work_watch::WorkItemChange> },
    /// Uma subtarefa avisou quem a delegou (`notify_parent`). Só os ids: o cliente relê os avisos das duas
    /// (`GET /api/tasks/{id}/notes`).
    TaskNote { parent: Uuid, child: Uuid },
    /// As esperas de uma conversa mudaram (ADR 0079). Só o id: o cliente relê a lista (`GET /api/tasks/{id}/watches`).
    TaskWatches { task_id: Uuid },
    /// Um comando que o usuário executou pela conversa andou: saída nova, fim, envio ao agent (ADR 0068). Só o id: o cliente relê
    /// `GET /api/tasks/{id}/commands`. O daemon avisa por [`crate::Manager::notify_task_commands`] e só repassa ao token mestre.
    TaskCommands { task_id: Uuid },
    /// As mudanças que o assistente pediu numa conversa mudaram (ADR 0039): um pedido novo, uma resposta, uma
    /// execução. Só o id: o cliente relê a lista (`GET /api/tasks/{id}/assistant/actions`). O daemon só repassa
    /// ao token mestre.
    AssistantActions { task_id: Uuid },
    /// Um workflow foi criado, salvo ou apagado: o cliente relê a lista (`GET /api/workflows`).
    WorkflowsChanged,
    /// Uma execução de workflow andou: um passo começou ou terminou, uma confirmação abriu, ela acabou. O cliente relê a
    /// execução (`GET /api/workflow-runs/{id}`). `notice` vem só quando há o que avisar à pessoa. O daemon só repassa a
    /// quem lê workflows.
    WorkflowRunChanged {
        run: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notice: Option<crate::workflows::WorkflowNotice>,
    },
}

/// Sessão local de uma CLI citada num aviso do barramento.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SessionRef {
    pub agent: AgentKind,
    pub id: String,
    /// Sessão filha: o ancestral da lista onde o uso dela soma (estatísticas e comunicação mudam lá também).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
}
