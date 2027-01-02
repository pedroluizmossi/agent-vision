//! Tarefas em outra máquina (ADR 0126): o contrato entre o daemon central, a máquina e o app. **Só tipos**, sem rede nem banco.
//!
//! - **A máquina é a dona.** Ela guarda o original, decide o que cada projeto libera ([`ProjectGrant`]) e confere isso em todo pedido.
//! - **O central guarda a intenção antes de enviar** e uma cópia do que recebeu ([`RemoteTask`]), com um id próprio. Esse id é o `client_ref`
//!   do envio: repetir o pedido nunca cria outra tarefa.
//! - **Os avisos da máquina ([`LinkPush`]) são só dicas.** O dado sai sempre de `tasks.sync` e `task.events`, com cursor: um aviso perdido
//!   atrasa, mas não esconde nada.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::{AgentKind, Autonomy, Task, TaskEvent, TaskPartial};

/// Os métodos da ligação. O que não está aqui responde `unknown_method`.
pub mod method {
    /// `{}` → [`super::Catalog`].
    pub const CATALOG: &str = "catalog";
    /// [`super::CreateParams`] → [`super::TaskReply`].
    pub const CREATE: &str = "task.create";
    /// [`super::SyncParams`] → [`super::SyncReply`].
    pub const SYNC: &str = "tasks.sync";
    /// [`super::EventsParams`] → [`super::EventsReply`].
    pub const EVENTS: &str = "task.events";
    /// [`super::ActParams`] → [`super::TaskReply`].
    pub const ACT: &str = "task.act";
    /// [`super::TaskParams`] → [`super::RemoteReview`].
    pub const REVIEW: &str = "task.review";
    /// [`super::CodeHaveParams`] → [`super::CodeHave`].
    pub const CODE_HAVE: &str = "code.have";
    /// [`super::CodePutParams`] → [`super::CodePut`].
    pub const CODE_PUT: &str = "code.put";
    /// [`super::CodePackParams`] → [`super::CodePack`].
    pub const CODE_PACK: &str = "code.pack";
    /// [`super::CodeGetParams`] → [`super::CodeChunk`].
    pub const CODE_GET: &str = "code.get";
}

/// O `code` de um erro da máquina.
pub mod code {
    /// O projeto não está liberado, ou a ação não está entre as liberadas dele.
    pub const DENIED: &str = "denied";
    /// A mesma referência com outro corpo.
    pub const CONFLICT: &str = "conflict";
    /// A tarefa existiu e foi apagada: o pedido não a recria.
    pub const GONE: &str = "gone";
    /// A tarefa não existe, ou não foi este central que a pediu.
    pub const NOT_FOUND: &str = "not_found";
    /// O pedido não serve (conta, modelo ou preset que a máquina não tem, estado da tarefa).
    pub const INVALID: &str = "invalid";
    pub const BUSY: &str = "busy";
    /// Publicar tiraria do pull request commits que não saíram da máquina: só com `rebuild`, e a mensagem diz quais.
    pub const PUBLISH_WARN: &str = "publish_warn";
    pub const INTERNAL: &str = "internal";
    pub const UNKNOWN_METHOD: &str = "unknown_method";
}

/// Teto de um pedido ou de uma mensagem, medido no JSON (uma aspa ou uma quebra de linha conta em dobro). Uma mensagem da ligação leva 1 MiB,
/// e a tarefa volta nela com o pedido e com a resposta.
pub const MAX_TEXT: usize = 384 * 1024;

/// O texto cabe na ligação ([`MAX_TEXT`]). O central confere antes de gravar o pedido, e a máquina, ao recebê-lo.
pub fn text_fits(text: &str) -> bool {
    text.len() <= MAX_TEXT && serde_json::to_string(text).is_ok_and(|json| json.len() <= MAX_TEXT)
}

/// Uma ação sobre a tarefa que o projeto precisa liberar. Criar, ler, cancelar e apagar vêm com a liberação do projeto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum RemotePermission {
    /// Mandar mensagem e responder perguntas.
    Talk,
    /// Ver o diff.
    Review,
    /// Mesclar e descartar a worktree.
    Worktree,
    /// Publicar o pull request, com o login do provedor que está na máquina.
    Publish,
    /// Trocar commits do projeto com o central, para os passos de um workflow (ADR 0128). Só entram objetos e uma referência própria: nenhuma
    /// branch muda.
    Code,
}

/// O que a máquina liberou de um projeto para o central dela. Só quem está na máquina muda isto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProjectGrant {
    pub project_id: Uuid,
    pub permissions: Vec<RemotePermission>,
    /// Aceita tarefas em `full`, que rodam com o acesso da conta do daemon. Sem isto, só `read_only`.
    #[serde(default)]
    pub full: bool,
}

/// Um projeto liberado, como o central o vê no catálogo. O caminho não vai aqui, e nenhum pedido o leva; o central só o recebe nas tarefas
/// que pediu (a pasta do projeto e a da worktree), e para encurtar os caminhos da conversa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SharedProject {
    pub id: Uuid,
    pub name: String,
    /// Tem repositório git: aceita worktree e `base_sha`.
    pub git: bool,
    pub permissions: Vec<RemotePermission>,
    pub full: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CatalogModel {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub efforts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CatalogAccount {
    /// O que vai em [`RemoteSpec::account`].
    pub id: String,
    pub label: String,
}

/// Uma CLI instalada na máquina.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CatalogAgent {
    pub kind: AgentKind,
    pub label: String,
    pub models: Vec<CatalogModel>,
    /// Vazia na CLI que não tem conta.
    pub accounts: Vec<CatalogAccount>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CatalogPreset {
    pub id: Uuid,
    pub name: String,
    pub agent: AgentKind,
}

/// O que dá para pedir à máquina agora.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Catalog {
    pub projects: Vec<SharedProject>,
    pub agents: Vec<CatalogAgent>,
    pub presets: Vec<CatalogPreset>,
}

/// `GET /api/machines/{id}/catalog`: o catálogo e de quando ele é. Com a máquina fora do ar, vem o último recebido.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct MachineCatalog {
    pub machine_id: Uuid,
    pub catalog: Catalog,
    pub fetched_at: DateTime<Utc>,
    pub online: bool,
}

/// O pedido, como o usuário o fez. `None` em agent, conta, modelo e esforço: valem os padrões **da máquina** (ADR 0065).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RemoteSpec {
    pub project_id: Uuid,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub agent: Option<AgentKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub preset_id: Option<Uuid>,
    /// Sem padrão de propósito: quem pede diz.
    pub autonomy: Autonomy,
    /// Roda numa worktree própria. Só em projeto com git.
    #[serde(default)]
    pub isolated: bool,
    /// O commit de partida da worktree, com o SHA inteiro. Sem ele, o HEAD da máquina.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub base_sha: Option<String>,
}

/// Em que pé está a entrega do pedido à máquina. O andamento da tarefa em si é o [`Task::status`] da cópia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum RemoteDelivery {
    /// Gravado aqui, à espera da máquina. Nunca saiu.
    Waiting,
    /// Saiu, e a resposta ainda não veio. Será repetido com a mesma referência.
    Sent,
    Accepted,
    /// A máquina recusou, com o motivo em `error`.
    Rejected,
    /// Saiu e ficou sem resposta, e a máquina já não é a mesma (removida, ou o banco dela voltou de um backup). Só o usuário decide.
    Unsure,
    /// Cancelado antes de sair.
    Cancelled,
}

/// O que se pede a uma tarefa que já existe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RemoteAction {
    /// Entra na fila da tarefa se o turno estiver em andamento.
    Message { text: String },
    /// Responde a uma pergunta do agent ([`crate::questions`]).
    Answer {
        number: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        option: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        text: Option<String>,
    },
    /// Responde a um pedido que a CLI deixou aberto no meio do turno: o mesmo corpo de `POST /api/tasks/{id}/permissions/{request_id}`.
    Permission {
        request_id: String,
        #[ts(type = "Record<string, unknown>")]
        body: serde_json::Value,
    },
    /// Cancelar o que já acabou não é erro.
    Cancel,
    Merge,
    Discard,
    Publish {
        #[serde(default)]
        rebuild: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        body: Option<String>,
    },
    /// Apaga a tarefa na máquina.
    Delete,
}

impl RemoteAction {
    /// A permissão que a ação pede, se não vem com a liberação do projeto.
    pub fn needs(&self) -> Option<RemotePermission> {
        match self {
            Self::Message { .. } | Self::Answer { .. } | Self::Permission { .. } => Some(RemotePermission::Talk),
            Self::Merge | Self::Discard => Some(RemotePermission::Worktree),
            Self::Publish { .. } => Some(RemotePermission::Publish),
            Self::Cancel | Self::Delete => None,
        }
    }

    /// Pode esperar a máquina voltar. As outras dependem do que o usuário está vendo agora, e falham com ela fora do ar.
    pub fn waits(&self) -> bool {
        matches!(self, Self::Message { .. } | Self::Answer { .. } | Self::Cancel | Self::Delete)
    }
}

/// Uma ação gravada aqui que a máquina ainda não confirmou.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PendingAction {
    /// A referência da ação: repetir com o mesmo id não a faz duas vezes.
    pub id: Uuid,
    pub action: RemoteAction,
    pub created_at: DateTime<Utc>,
    /// A máquina recusou. Fica até o usuário dispensar ou tentar de novo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

/// O passo de uma execução de workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RemoteWorkflow {
    pub run: Uuid,
    /// O passo ou o item do laço (`passo[i]`).
    pub step: String,
}

/// Uma tarefa de outra máquina, como este central a conhece (`GET /api/remote-tasks`).
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RemoteTask {
    /// O passo de workflow daqui que a pediu (ADR 0128). Vazio: foi o usuário. A máquina não sabe disso.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub workflow: Option<RemoteWorkflow>,
    /// O id daqui. Os eventos servidos por este daemon já vêm com ele em `task_id`.
    pub id: Uuid,
    pub machine_id: Uuid,
    /// Os nomes de quando se soube por último: continuam depois de a máquina ser removida.
    pub machine_name: String,
    pub project_name: String,
    pub spec: RemoteSpec,
    pub delivery: RemoteDelivery,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    /// A cópia da tarefa, com `id` igual ao daqui. `None` até a máquina aceitar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub task: Option<Task>,
    /// O que o projeto libera, pelo último catálogo.
    pub permissions: Vec<RemotePermission>,
    pub pending: Vec<PendingAction>,
    /// Até onde a conversa foi copiada.
    pub last_seq: u64,
    /// O começo da conversa saiu daqui pelo limite de espaço.
    #[serde(default)]
    pub trimmed: bool,
    pub created_at: DateTime<Utc>,
    /// Quando a máquina confirmou por último o que está aqui.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub confirmed_at: Option<DateTime<Utc>>,
    /// A ligação com a máquina está de pé. Fora dela, o estado da cópia é o último conhecido, e não o atual.
    pub online: bool,
    /// A máquina não mostra mais esta tarefa, porque o projeto dela deixou de ser liberado: o que está aqui é de `confirmed_at`.
    #[serde(default)]
    pub withheld: bool,
    /// A máquina foi removida deste central: só dá para ler.
    #[serde(default)]
    pub detached: bool,
}

/// O diff de uma tarefa da máquina.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RemoteReview {
    pub review: crate::git::TaskReview,
    /// Arquivos ou trechos ficaram de fora pelo tamanho.
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateParams {
    pub client_ref: Uuid,
    pub spec: RemoteSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskReply {
    /// O id da tarefa na máquina: depois de apagada, só ele volta.
    pub task_id: Uuid,
    pub task: Option<Task>,
    /// A revisão de `task` ([`SyncedTask::rev`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskParams {
    pub task_id: Uuid,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncParams {
    /// O `cursor` da última resposta gravada. `None`: a fotografia inteira.
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncReply {
    /// Só tarefas que este central pediu, cada uma como está agora.
    pub tasks: Vec<SyncedTask>,
    /// Opaco para o central.
    pub cursor: String,
    /// Há mais: peça de novo com o `cursor` novo.
    pub more: bool,
    /// O cursor pedido não vale mais, e esta é a primeira página da fotografia inteira. O que o central tem e ela não traz não existe mais.
    pub reset: bool,
    /// Tarefas que existem na máquina, mas cujo projeto não está liberado agora: nada delas sai, e a cópia do central continua valendo como
    /// está. Liberado de novo, elas voltam em `tasks`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub withheld: Vec<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncedTask {
    pub task_id: Uuid,
    pub client_ref: Uuid,
    /// `null`: apagada na máquina. O campo sempre vai: a ausência dele não quer dizer isso.
    pub task: Option<Task>,
    pub last_seq: u64,
    /// Cresce a cada mudança da tarefa, e diz qual de duas respostas é a mais nova. Só se compara dentro da mesma geração da máquina: um
    /// backup restaurado recomeça a conta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventsParams {
    pub task_id: Uuid,
    pub after: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventsReply {
    /// Em ordem, a partir de `after`. Um evento grande demais vem com o texto cortado, nunca some.
    pub events: Vec<TaskEvent>,
    pub more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActParams {
    pub task_id: Uuid,
    pub action_id: Uuid,
    pub action: RemoteAction,
}

/// Commits de um projeto que o central pergunta se a máquina tem, do mais novo para o mais velho.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeHaveParams {
    pub project_id: Uuid,
    /// SHAs inteiros, até [`MAX_HAVE`].
    pub commits: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeHave {
    /// Os de `commits` que existem lá, na mesma ordem. Vazio: os dois repositórios não têm nada em comum até ali.
    pub known: Vec<String>,
}

/// Commits num pedido de [`method::CODE_HAVE`] ou [`method::CODE_PACK`].
pub const MAX_HAVE: usize = 512;
/// Bytes de um pedaço do pacote, antes do base64.
pub const CODE_CHUNK: usize = 512 * 1024;
/// Bytes de cada pedaço que se manda: menos que o teto, para uma rede lenta não segurar o resto da ligação.
pub const CODE_SLICE: usize = 256 * 1024;
/// O maior pacote, em MB, sem `AV_REMOTE_CODE_MB`.
pub const DEFAULT_CODE_MB: u64 = 200;

/// Um pedaço do pacote que leva `tip` ao projeto. Repetir um pedaço não muda nada; o último confere e grava. Com `data` vazio e `offset` zero,
/// abre a transferência ou pergunta onde ela parou. Com `size` zero não há pacote: a máquina já tem `tip`, e o confirma.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodePutParams {
    pub project_id: Uuid,
    /// O mesmo em todos os pedaços do pacote.
    pub transfer: Uuid,
    /// O commit que o pacote entrega, com o SHA inteiro.
    pub tip: String,
    pub size: u64,
    pub sha256: String,
    pub offset: u64,
    /// Base64.
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodePut {
    /// Quantos bytes a máquina já tem. Diferente do fim do pedaço: continue daqui.
    pub received: u64,
    /// O pacote foi conferido, e `tip` existe no projeto.
    pub done: bool,
}

/// Pede o trabalho de uma tarefa parada. O que está solto na worktree vira um commit antes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodePackParams {
    pub task_id: Uuid,
    /// O que o central já tem.
    pub have: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodePack {
    pub transfer: Uuid,
    /// O último commit da tarefa.
    pub tip: String,
    /// Zero: o central já tem `tip`, e não há o que buscar.
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeGetParams {
    pub task_id: Uuid,
    pub transfer: Uuid,
    /// O fim do pacote (`size`) avisa que ele chegou inteiro: a resposta vem vazia, e a máquina o apaga.
    pub offset: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeChunk {
    /// Base64, até [`CODE_CHUNK`] bytes.
    pub data: String,
}

/// O que a máquina avisa sem ninguém pedir (`push` na ligação).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "push", content = "data", rename_all = "snake_case")]
pub enum LinkPush {
    /// Há algo novo em `tasks.sync`.
    Tasks,
    /// A conversa foi até `last_seq`.
    Events { task_id: Uuid, last_seq: u64 },
    /// A resposta em andamento. Não fica gravada.
    Partial(TaskPartial),
    /// Projetos, permissões, CLIs, contas ou presets mudaram.
    Catalog,
    #[serde(other)]
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn um_aviso_que_nao_se_conhece_nao_e_erro() {
        assert!(matches!(serde_json::from_str(r#"{"push":"novidade"}"#).unwrap(), LinkPush::Unknown));
        assert!(matches!(serde_json::from_str(r#"{"push":"tasks"}"#).unwrap(), LinkPush::Tasks));
    }

    #[test]
    fn cada_acao_pede_a_permissao_dela() {
        assert_eq!(RemoteAction::Cancel.needs(), None);
        assert_eq!(RemoteAction::Merge.needs(), Some(RemotePermission::Worktree));
        assert!(!RemoteAction::Merge.waits() && RemoteAction::Cancel.waits());
    }
}
