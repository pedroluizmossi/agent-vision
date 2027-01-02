//! O lado da máquina (ADR 0126): o que ela libera e como atende o que o central dela pede. Sem rede: quem recebe o pedido é o daemon
//! (`machines/serve.rs`), e as tabelas são de `store/remote_inbox.rs`.
//!
//! # Regras
//!
//! - **Tudo se confere em cada pedido** ([`Manager::inbox_admit`]): a tarefa foi pedida por este central, o projeto segue liberado e a ação
//!   está entre as liberadas dele. Tirar a liberação corta a leitura e as ações na hora.
//! - **O turno em andamento termina; nenhum novo começa.** A conferência está na transação que abre o turno (`Store::start_turn`), então vale
//!   para a mensagem da fila, a entrega de uma subtarefa, a retomada depois de um reinício e o que o usuário da máquina escrever ali. Quem
//!   esperava vaga é conferido de novo ao sair da espera, e o turno que a CLI abre sozinha fecha o processo dela. Vale para a tarefa pedida e
//!   para as que ela delegou. Um reenvio ou um ramo feito na máquina é uma tarefa local, sem esse limite.
//! - **A mensagem do central que a falta da liberação segurou sai quando ela volta** ([`Manager::set_machine_grant`]), na ordem: fica na fila, ou
//!   volta para ela se o turno que ia abrir foi recusado. Uma nova não passa na frente ([`Manager::send_in_order`]).
//! - **Repetir não faz de novo.** A criação é gravada com a tarefa, e a mensagem (ou a resposta a uma pergunta), com a própria mensagem: uma
//!   queda deixa as duas ou nenhuma. As outras ações têm um efeito que não cabe no banco (a CLI, o git, o provedor), então se marcam antes e
//!   depois. A que ficou no meio roda de novo, e cada uma reconhece o que já aconteceu: o pedido de permissão que não está mais aberto, a
//!   worktree já encerrada, o pull request que já existe, e o turno cancelado, que não é mais o atual.
//! - **Uma ação em andamento é uma só.** A repetição que chega enquanto ela roda espera e recebe o mesmo resultado, e ela vai até o fim mesmo
//!   se a ligação cair.
//! - **Uma recusa não fica gravada**: a mesma referência pode tentar de novo depois de o motivo sair.
//! - **A mesma referência com outro corpo, ou noutra tarefa, é conflito antes de qualquer outra resposta**, também depois de a tarefa sair.
//! - **O que não se desfaz é conferido de novo na hora** ([`Manager::inbox_allowed`]): publicar, mesclar, descartar e apagar perguntam pela
//!   permissão logo antes do efeito, e não só ao chegar o pedido. Apagar uma worktree aberta é descartá-la, e pede a mesma permissão.
//! - **O estado da tarefa só sai com o projeto liberado na hora da resposta** ([`Manager::inbox_reply`]). O que já foi feito fica registrado
//!   como feito: a resposta é `denied`, diz isso, e a mesma referência devolve o resultado se o projeto for liberado de novo.
//! - **A mensagem de um erro não leva caminho da máquina**, e uma falha interna só diz que houve uma.
//! - **O que sai cabe na ligação**: texto grande é cortado, e nada some sem aviso.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::Digest;
use tokio::sync::watch;
use uuid::Uuid;

use super::questions::answer_opening;
use super::tasks::client_ref_key;
use super::{Manager, ManagerError, MessageOptions, PermissionAnswer, Result, SubmitOptions, blocking_op};
use crate::adapters::Turn;
use crate::git;
use crate::machines::Central;
use crate::model::{Autonomy, BusMessage, EventKind, ModelInfo, QueuedAnswer, QueuedMessage, Task, TaskEvent, TaskSpec, WorktreeState};
use crate::questions::{QuestionAnswer, QuestionState};
use crate::remote::{
    ActParams, Catalog, CatalogAccount, CatalogAgent, CatalogModel, CatalogPreset, CreateParams, EventsParams, EventsReply, MAX_TEXT, ProjectGrant,
    RemoteAction, RemotePermission, RemoteReview, RemoteSpec, SharedProject, SyncParams, SyncReply, SyncedTask, TaskReply, code, text_fits,
};
use crate::run_choice::RunRequest;
use crate::store::remote_inbox::{InboxAction, InboxRequest, InboxRow, TurnDenied};
use crate::task_pull::PullText;

/// Teto do que uma resposta leva: folga para o resto da mensagem da ligação, de 1 MiB.
const PAGE: usize = 700 * 1024;
/// Quanto o catálogo e a criação esperam uma CLI dizer os modelos dela. O central espera 10 s pela resposta inteira.
const MODELS_WAIT: Duration = Duration::from_secs(5);
/// Quanto apagar espera o fim de um turno que já foi cancelado.
const ENDING_WAIT: Duration = Duration::from_secs(5);
/// O texto cortado não fica menor que isto: id, data e nome de estado continuam inteiros.
const MIN_CUT: usize = 256;
const CUT: &str = "… [cortado: o texto inteiro está na máquina]";

/// Por que a máquina não atendeu, com um `code` de [`crate::remote::code`].
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{message}")]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
}

pub(super) type Answer<T> = std::result::Result<T, Refusal>;

/// As ações em andamento, por central e referência: o resumo do corpo e o resultado, quando sair.
pub(super) type Running = Mutex<HashMap<(Uuid, Uuid), (String, watch::Receiver<Option<Answer<()>>>)>>;

pub(super) fn refuse(code: &'static str, message: impl Into<String>) -> Refusal {
    Refusal { code, message: message.into() }
}

pub(super) fn invalid(message: impl Into<String>) -> Refusal {
    refuse(code::INVALID, message)
}

impl From<ManagerError> for Refusal {
    fn from(e: ManagerError) -> Self {
        let code = match &e {
            ManagerError::NotFound(_) => code::NOT_FOUND,
            ManagerError::Busy(_) => code::BUSY,
            ManagerError::PublishWarn(_) => code::PUBLISH_WARN,
            ManagerError::Internal(error) => {
                tracing::warn!("máquinas: um pedido do central falhou: {error:#}");
                return refuse(code::INTERNAL, "a máquina não conseguiu atender o pedido; o motivo está no log dela");
            }
            _ => code::INVALID,
        };
        refuse(code, e.to_string())
    }
}

/// O erro de abrir um turno, com a recusa da liberação separada das falhas.
pub(super) fn start_error(e: anyhow::Error) -> ManagerError {
    match e.downcast::<TurnDenied>() {
        Ok(denied) => denied_error(denied.0),
        Err(e) => ManagerError::Internal(e),
    }
}

pub(super) fn denied_error(reason: String) -> ManagerError {
    ManagerError::Refused(crate::model::DeliveryReason::Other, reason)
}

/// A conferência feita logo antes de um efeito que não se desfaz.
pub(super) type Allowed = Arc<dyn Fn() -> Result<()> + Send + Sync>;

/// Quem pede é o usuário desta máquina.
pub(super) fn always() -> Allowed {
    Arc::new(|| Ok(()))
}

/// A recusa que uma conferência no meio da ação deu, para ela sair como `denied`, e não como um erro da ação.
type Stopped = Arc<Mutex<Option<Refusal>>>;

const KNOWN_DENIED: &str = "a máquina já tinha aceitado este pedido, e a tarefa existe nela, mas o projeto não está mais liberado; libere-o nela \
    com `av machine share` para voltar a acompanhá-la";
const OPEN_WORKTREE: &str = "a tarefa, ou uma subtarefa dela, tem uma worktree aberta, e a máquina não libera descartá-la neste projeto; mude isso \
    nela com `av machine share` e `--allow worktree`, ou apague a tarefa por lá";
const DONE_DENIED: &str = "a ação foi feita na máquina, mas o projeto deixou de ser liberado, e o estado da tarefa não sai dela; libere-o nela \
    com `av machine share` para voltar a acompanhá-la";

/// Uma liberação com o nome do projeto, como a máquina a mostra.
#[derive(Debug, Clone, Serialize)]
pub struct NamedGrant {
    #[serde(flatten)]
    pub grant: ProjectGrant,
    pub name: String,
}

/// SHA-256 do corpo. Os campos saem na ordem do tipo, e os ausentes não entram: o mesmo pedido dá sempre o mesmo resumo.
fn digest(body: &impl Serialize) -> Answer<String> {
    let json = serde_json::to_vec(body).map_err(|e| ManagerError::Internal(e.into()))?;
    Ok(sha2::Sha256::digest(json).iter().map(|b| format!("{b:02x}")).collect())
}

fn size(value: &impl Serialize) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |json| json.len())
}

/// Corta todo texto de `value` que passe de `max` bytes.
fn clip(value: &mut Value, max: usize) {
    match value {
        Value::String(text) if text.len() > max => {
            let mut end = max;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
            text.push_str(CUT);
        }
        Value::Array(items) => items.iter_mut().for_each(|item| clip(item, max)),
        Value::Object(fields) => fields.values_mut().for_each(|item| clip(item, max)),
        _ => {}
    }
}

/// `value` com os textos cortados até o JSON caber em `budget`. `None`: não é o tamanho dos textos que o faz grande.
fn fit<T: Serialize + DeserializeOwned>(value: T, budget: usize) -> Option<T> {
    if size(&value) <= budget {
        return Some(value);
    }
    let mut json = serde_json::to_value(&value).ok()?;
    let mut max = budget / 2;
    while max >= MIN_CUT {
        clip(&mut json, max);
        if size(&json) <= budget {
            return serde_json::from_value(json).ok();
        }
        max /= 2;
    }
    None
}

/// A tarefa como ela sai da máquina: sem o que é só dela (ADR 0126, item 9) e sem a contabilidade do daemon.
fn outgoing(mut task: Task) -> Task {
    task.session_id = None;
    task.meta.clear();
    task.client_ref = None;
    task.origin_dir = None;
    task.terminal = None;
    task.notes.clear();
    task.meter = None;
    task.marks = Default::default();
    let spec = &mut task.spec;
    spec.instructions = None;
    spec.shared_dirs.clear();
    spec.source = None;
    spec.related.clear();
    // Endereços e nomes de variáveis de quem montou o preset.
    spec.mcp_servers.clear();
    if let Some(task) = fit(task.clone(), PAGE) {
        return task;
    }
    // Só listas enormes chegam aqui: fica o estado, o pedido e a resposta.
    task.queue.clear();
    task.questions.clear();
    task.suggestions.clear();
    task.wrap_up = None;
    task.panel_answers.clear();
    task.links.clear();
    task.labels.clear();
    task.spec.criteria.clear();
    fit(task.clone(), PAGE).unwrap_or(task)
}

/// O evento como ele sai: inteiro, com os textos cortados se não couber, e nunca omitido. O id de sessão da CLI não vai.
fn outgoing_event(mut event: TaskEvent) -> TaskEvent {
    if let EventKind::SessionStarted { session_id, .. } = &mut event.kind {
        session_id.clear();
    }
    let (task_id, seq, ts) = (event.task_id, event.seq, event.ts);
    fit(event, PAGE).unwrap_or_else(|| TaskEvent {
        task_id,
        seq,
        ts,
        kind: EventKind::Notice { text: "Este trecho da conversa é grande demais para a ligação. Ele está inteiro na máquina.".into() },
    })
}

/// A liberação tem a permissão `needs`.
pub(super) fn permitted(grant: &ProjectGrant, needs: RemotePermission) -> Answer<()> {
    if grant.permissions.contains(&needs) {
        return Ok(());
    }
    let what = match needs {
        RemotePermission::Talk => "conversar com a tarefa",
        RemotePermission::Review => "ver o diff",
        RemotePermission::Worktree => "mesclar nem descartar",
        RemotePermission::Publish => "publicar o pull request",
        RemotePermission::Code => "trocar commits",
    };
    Err(refuse(code::DENIED, format!("a máquina não libera {what} neste projeto; mude isso nela com `av machine share`")))
}

/// Uma ação que pode rodar: a tarefa dela foi pedida por este central, e o projeto a libera.
pub(super) struct Admitted {
    pub(super) row: InboxRow,
    grant: ProjectGrant,
}

impl Manager {
    // ------------------------------------------------------------------ o que a máquina libera

    /// O central desta máquina e os projetos liberados para ele, por nome.
    pub fn machine_grants(&self) -> Result<(Option<Central>, Vec<NamedGrant>)> {
        let names: HashMap<Uuid, String> = self.projects()?.into_iter().map(|project| (project.id, project.name)).collect();
        let grants = self.inner.store.machine_grants()?.into_iter();
        let mut grants: Vec<NamedGrant> = grants.filter_map(|grant| Some(NamedGrant { name: names.get(&grant.project_id)?.clone(), grant })).collect();
        grants.sort_by_key(|grant| grant.name.to_lowercase());
        Ok((self.machine_central()?, grants))
    }

    /// Libera o projeto, no lugar do que estava liberado dele. `None`: esta máquina não está em nenhum central.
    pub fn set_machine_grant(&self, mut grant: ProjectGrant) -> Result<Option<ProjectGrant>> {
        self.project(grant.project_id)?;
        grant.permissions.sort_unstable();
        grant.permissions.dedup();
        if !self.inner.store.set_machine_grant(&grant)? {
            return Ok(None);
        }
        self.grants_changed();
        if grant.permissions.contains(&RemotePermission::Talk)
            && let Err(e) = self.resume_held(grant.project_id)
        {
            tracing::warn!(project = %grant.project_id, "máquinas: as mensagens retidas do central não voltaram a sair: {e}");
        }
        Ok(Some(grant))
    }

    /// As tarefas paradas com mensagens do central na fila voltam a andar. A que roda manda as dela no fim do turno.
    fn resume_held(&self, project: Uuid) -> Result<()> {
        for id in self.inner.store.inbox_queued(project)? {
            if self.get_task(id).is_ok_and(|task| task.status.is_idle()) {
                self.deliver_queued(id);
            }
        }
        Ok(())
    }

    /// A mensagem do central que ia abrir o turno volta para o começo da fila: a liberação saiu antes, e o agent não a leu. `false`: não deu para
    /// gravar.
    pub(super) fn requeue_refused(&self, id: Uuid, turn: &Turn) -> bool {
        let back = self.inner.store.update_task(id, |task| {
            let id = Uuid::new_v4();
            let answers = task.questions.iter_mut().filter(|q| q.state == QuestionState::Answered).find_map(|q| {
                let text = q.answer.clone()?;
                let said = turn.prompt.strip_prefix(&answer_opening(q.number, &q.text))?;
                // Só a resposta que fechou a pergunta: outra mensagem pode começar igual.
                if !said.starts_with(text.strip_suffix('…').unwrap_or(&text)) {
                    return None;
                }
                // Inteira na pergunta, ela sai da fila quando o agent a lê por lá.
                q.message = (said == text && turn.attachments.is_empty()).then_some(id);
                Some(QueuedAnswer { number: q.number, text })
            });
            let item = QueuedMessage {
                id, text: turn.prompt.clone(), attachments: turn.attachments.clone(), effort: None, from_user: true,
                created_at: chrono::Utc::now(), at_turn_end: false, enter_turn: false, from: None, author: turn.author.clone(), remote: true, answers,
            };
            task.queue.insert(0, item);
            true
        });
        match back {
            Ok(found) => found.is_some(),
            Err(e) => {
                tracing::warn!(task = %id, "máquinas: a mensagem do central não voltou para a fila: {e:#}");
                false
            }
        }
    }

    /// Tira a liberação. `false` se não havia.
    pub fn remove_machine_grant(&self, project: Uuid) -> Result<bool> {
        let removed = self.inner.store.remove_machine_grant(project)?;
        if removed {
            self.grants_changed();
        }
        Ok(removed)
    }

    pub(super) fn grants_changed(&self) {
        self.inner.grants_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.publish(BusMessage::MachinesChanged);
    }

    /// Muda a cada mudança do que está liberado. Quem leu algo para o central compara o de antes de ler com o da hora de mandar: o que foi lido
    /// antes de uma liberação sair não sai depois dela.
    pub fn grants_epoch(&self) -> u64 {
        self.inner.grants_epoch.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Recusa o turno de uma tarefa do central cujo projeto não o libera mais. `message`: ele leva uma mensagem do central.
    pub(super) fn check_remote_turn(&self, task: &Task, message: bool) -> Result<()> {
        self.inner.store.turn_denied(task, message)?.map_or(Ok(()), |reason| Err(denied_error(reason)))
    }

    // ------------------------------------------------------------------------------- catálogo

    /// O que o central pode pedir agora.
    pub async fn inbox_catalog(&self, central: Uuid) -> Answer<Catalog> {
        let mgr = self.clone();
        let (projects, presets, agents) = blocking_op(move || {
            let mut projects = Vec::new();
            for project in mgr.projects()? {
                if let Some(grant) = mgr.inner.store.machine_grant(central, project.id)? {
                    let git = git::check_worktree(Path::new(&project.path)).is_ok();
                    projects.push(SharedProject { id: project.id, name: project.name, git, permissions: grant.permissions, full: grant.full });
                }
            }
            // Sem projeto liberado, o resto não serve para nada e não sai.
            if projects.is_empty() {
                return Ok((projects, Vec::new(), Vec::new()));
            }
            let presets = mgr.presets()?.into_iter().map(|p| CatalogPreset { id: p.id, name: p.name, agent: p.agent }).collect();
            Ok((projects, presets, mgr.agents()))
        })
        .await?;
        let asked: Vec<_> = agents
            .into_iter()
            .filter(|agent| agent.available)
            .map(|agent| {
                let mgr = self.clone();
                (agent.clone(), tokio::spawn(async move { mgr.inbox_models(agent.kind, None).await }))
            })
            .collect();
        let mut agents = Vec::new();
        for (agent, models) in asked {
            let models = models.await.unwrap_or_default().into_iter().filter(|m| !m.blocked);
            agents.push(CatalogAgent {
                kind: agent.kind,
                label: agent.label,
                models: models.map(|m| CatalogModel { id: m.id, label: m.name, efforts: m.efforts }).collect(),
                accounts: agent.accounts.into_iter().map(|a| CatalogAccount { label: a.label.unwrap_or_else(|| a.name.clone()), id: a.name }).collect(),
            });
        }
        Ok(Catalog { projects, agents, presets })
    }

    /// Os modelos da CLI, ou vazio se ela não os disse a tempo. A consulta segue até o fim, e o catálogo é anunciado de novo quando ela acaba.
    async fn inbox_models(&self, agent: crate::AgentKind, account: Option<String>) -> Vec<ModelInfo> {
        let (mgr, (tx, rx)) = (self.clone(), tokio::sync::oneshot::channel());
        tokio::spawn(async move {
            let found = mgr.models(agent, account.as_deref(), false).await.unwrap_or_default();
            if let Err(found) = tx.send(found)
                && !found.is_empty()
            {
                mgr.publish(BusMessage::MachinesChanged);
            }
        });
        tokio::time::timeout(MODELS_WAIT, rx).await.ok().and_then(|found| found.ok()).unwrap_or_default()
    }

    // -------------------------------------------------------------------------------- criação

    /// Cria a tarefa pedida, uma vez só por referência.
    pub async fn inbox_create(&self, central: Uuid, params: CreateParams) -> Answer<TaskReply> {
        let hash = digest(&params.spec)?;
        // Antes de tudo: a repetição não depende de a CLI ainda estar lá.
        let (mgr, again, id) = (self.clone(), params.clone(), hash.clone());
        if let Some(known) = detached(move || mgr.inbox_known(central, &again, &id)).await? {
            return Ok(known);
        }
        let mgr = self.clone();
        let (spec, title) = (params.spec.clone(), params.spec.title.clone());
        let mut spec = detached(move || mgr.inbox_spec(central, spec)).await?;
        self.inbox_check_choice(&mut spec).await?;
        let mgr = self.clone();
        detached(move || {
            let _claim = mgr.inner.claims.lock(client_ref_key(&format!("{central}:{}", params.client_ref)));
            if let Some(known) = mgr.inbox_known(central, &params, &hash)? {
                return Ok(known);
            }
            let title = title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
            let request = InboxRequest { central, client_ref: params.client_ref, hash: hash.clone(), project: params.spec.project_id, title };
            let options = SubmitOptions { from_user: true, request: Some(request), ..Default::default() };
            match mgr.submit_inner_with(spec, None, None, None, options) {
                Ok(task) => {
                    tracing::info!(task = %task.id, project = %params.spec.project_id, "máquinas: o central criou uma tarefa");
                    mgr.inbox_reply(central, task.id, KNOWN_DENIED)
                }
                // A chave única do banco parou a gravação: outra com a mesma referência já entrou, e vale a dela.
                Err(e) => match mgr.inbox_known(central, &params, &hash)? {
                    Some(known) => Ok(known),
                    None => Err(mgr.inbox_submit_error(e, central, params.spec.project_id)),
                },
            }
        })
        .await
    }

    /// A liberação que saiu no meio do envio é `denied`, e não um pedido que não serve.
    fn inbox_submit_error(&self, e: ManagerError, central: Uuid, project: Uuid) -> Refusal {
        match &e {
            ManagerError::Refused(crate::model::DeliveryReason::Other, _) if self.inbox_grant(central, project).is_err() => refuse(code::DENIED, e.to_string()),
            _ => e.into(),
        }
    }

    /// A resposta de uma referência que já chegou antes. `None`: é nova.
    fn inbox_known(&self, central: Uuid, params: &CreateParams, hash: &str) -> Answer<Option<TaskReply>> {
        let found = self.inner.store.inbox_by_ref(central, params.client_ref).map_err(ManagerError::from)?;
        let Some(row) = found else { return Ok(None) };
        if row.hash != hash {
            return Err(refuse(code::CONFLICT, "esta referência já foi usada com outro pedido"));
        }
        if row.deleted {
            return Err(refuse(code::GONE, "a tarefa deste pedido foi apagada na máquina"));
        }
        self.inbox_reply(central, row.task_id, KNOWN_DENIED).map(Some)
    }

    /// A tarefa como está agora, se o projeto segue liberado: os dois são lidos no mesmo instante. `denied`: o que dizer se ele não está.
    fn inbox_reply(&self, central: Uuid, task: Uuid, denied: &str) -> Answer<TaskReply> {
        let found = self.inner.store.inbox_entry(central, task).map_err(ManagerError::from)?;
        let entry = found.ok_or_else(|| refuse(code::NOT_FOUND, "a tarefa não existe na máquina"))?;
        if !entry.shared {
            return Err(refuse(code::DENIED, denied));
        }
        Ok(TaskReply { task_id: task, task: entry.task.map(outgoing), rev: Some(entry.row.rev) })
    }

    pub(super) fn inbox_grant(&self, central: Uuid, project: Uuid) -> Answer<ProjectGrant> {
        let grant = self.inner.store.machine_grant(central, project).map_err(ManagerError::from)?;
        grant.ok_or_else(|| refuse(code::DENIED, "a máquina não libera este projeto; libere-o nela com `av machine share`"))
    }

    /// O pedido conferido contra o que a máquina tem, sem os modelos.
    fn inbox_spec(&self, central: Uuid, asked: RemoteSpec) -> Answer<TaskSpec> {
        let grant = self.inbox_grant(central, asked.project_id)?;
        if asked.autonomy == Autonomy::Full && !grant.full {
            return Err(refuse(code::DENIED, "a máquina só libera este projeto em só leitura; para aceitar acesso total, rode nela `av machine share` com `--full`"));
        }
        if !text_fits(&asked.prompt) {
            return Err(invalid(format!("o pedido passa de {} KiB", MAX_TEXT / 1024)));
        }
        if asked.title.as_ref().is_some_and(|t| t.trim().chars().count() > super::MAX_TITLE_CHARS) {
            return Err(invalid(format!("o nome passa de {} caracteres", super::MAX_TITLE_CHARS)));
        }
        let project = self.project(asked.project_id).map_err(|_| refuse(code::DENIED, "o projeto não está mais cadastrado na máquina"))?;
        let dir = Path::new(&project.path);
        if !dir.is_dir() {
            return Err(invalid("a pasta do projeto não está disponível na máquina agora"));
        }
        if let Some(sha) = &asked.base_sha {
            if !asked.isolated {
                return Err(invalid("o commit de partida só vale com a tarefa numa worktree própria"));
            }
            if !git::is_full_sha(sha) {
                return Err(invalid("o commit de partida precisa do SHA inteiro"));
            }
        }
        if asked.isolated {
            git::check_worktree(dir).map_err(|_| invalid("o projeto não tem um repositório git com commits na máquina, e sem ele não há worktree"))?;
            git::check_worktree_from(dir, asked.base_sha.as_deref()).map_err(ManagerError::from)?;
        }
        if let Some(id) = asked.preset_id
            && !self.presets()?.iter().any(|p| p.id == id)
        {
            return Err(invalid("o preset não existe mais na máquina"));
        }
        let agent = match asked.agent {
            Some(agent) => agent,
            None => self.run_choice(Some(&project.path), asked.preset_id, RunRequest::default())?.agent,
        };
        if self.resolve_binary(agent).is_none() {
            return Err(invalid(format!("o {} não está instalado na máquina", agent.label())));
        }
        let spec = json!({
            "agent": agent, "prompt": asked.prompt, "cwd": project.path, "model": asked.model, "effort": asked.effort, "autonomy": asked.autonomy,
            "isolated": asked.isolated, "base_branch": asked.base_sha.map(|sha| sha.to_ascii_lowercase()), "preset_id": asked.preset_id,
            "account": asked.account.filter(|a| !a.trim().is_empty()),
        });
        let spec: TaskSpec = serde_json::from_value(spec).map_err(|e| ManagerError::Internal(e.into()))?;
        if spec.account.is_some() {
            if agent != crate::AgentKind::ClaudeCode {
                return Err(invalid(format!("o {} não tem contas na máquina", agent.label())));
            }
            self.check_account(spec.account.as_deref()).map_err(|_| invalid("a máquina não tem esta conta do Claude Code"))?;
        }
        Ok(spec)
    }

    /// O modelo e o esforço pedidos existem na CLI da máquina. Sem conseguir perguntar a ela, quem recusa é a própria CLI.
    async fn inbox_check_choice(&self, spec: &mut TaskSpec) -> Answer<()> {
        let asked = |text: &Option<String>| text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
        let (model, effort) = (asked(&spec.model), asked(&spec.effort));
        if effort.as_deref().is_some_and(|e| !crate::model::valid_effort(e)) {
            return Err(invalid("o esforço pedido não é válido"));
        }
        if model.is_none() && effort.is_none() {
            return Ok(());
        }
        let known = self.inbox_models(spec.agent, spec.account.clone()).await;
        if known.is_empty() {
            return Ok(());
        }
        let label = spec.agent.label();
        let choices: Vec<&ModelInfo> = known.iter().filter(|m| model.as_ref().is_none_or(|model| m.id == *model)).collect();
        if let Some(model) = &model {
            match choices.first() {
                None => return Err(invalid(format!("o {label} da máquina não tem o modelo {model}"))),
                Some(found) if found.blocked => return Err(invalid(format!("o modelo {model} está bloqueado na máquina"))),
                Some(_) => {}
            }
        }
        // Sem modelo no pedido, basta algum aceitar. Lista vazia: a CLI não diz quais aceita.
        if let Some(effort) = &effort
            && !choices.iter().any(|m| m.efforts.is_empty() || m.efforts.contains(effort))
        {
            return Err(invalid(format!("o {label} da máquina não tem o esforço {effort} para este modelo")));
        }
        Ok(())
    }

    // --------------------------------------------------------------------------------- leitura

    /// A tarefa `task` foi pedida por `central`, e o projeto dela está liberado, com a permissão `needs`.
    pub(super) fn inbox_admit(&self, central: Uuid, task: Uuid, needs: Option<RemotePermission>) -> Answer<Admitted> {
        let found = self.inner.store.inbox_by_task(central, task).map_err(ManagerError::from)?;
        let row = found.ok_or_else(|| refuse(code::NOT_FOUND, "a tarefa não existe na máquina"))?;
        let grant = self.inbox_grant(central, row.project)?;
        if let Some(needs) = needs {
            permitted(&grant, needs)?;
        }
        Ok(Admitted { row, grant })
    }

    fn inbox_cursor(&self) -> Result<String> {
        // A geração muda quando o banco volta de um backup, e com ela a contagem: um cursor de antes esconderia mudanças.
        let generation = self.inner.store.machine_identity()?.map(|record| record.generation()).unwrap_or_default();
        Ok(generation.simple().to_string())
    }

    /// O que mudou nas tarefas de `central` desde o cursor.
    pub fn inbox_sync(&self, central: Uuid, params: &SyncParams) -> Answer<SyncReply> {
        let epoch = self.inbox_cursor()?;
        let last = self.inner.store.inbox_rev().map_err(ManagerError::from)?;
        let asked = params.cursor.as_deref();
        let valid = asked.and_then(|cursor| cursor.split_once('.')).filter(|(of, _)| *of == epoch).and_then(|(_, rev)| rev.parse::<u64>().ok());
        let after = valid.filter(|rev| *rev <= last);
        let mut out = SyncReply { tasks: Vec::new(), cursor: String::new(), more: false, reset: asked.is_some() && after.is_none(), withheld: Vec::new() };
        let (mut rev, mut bytes) = (after.unwrap_or_default(), 0);
        let found = self.inner.store.inbox_after(central, rev, |entry| {
            let row = &entry.row;
            if !entry.shared {
                out.withheld.push(row.task_id);
                bytes += 40;
            } else {
                let task = entry.task.filter(|_| !row.deleted).map(outgoing);
                let item = SyncedTask { task_id: row.task_id, client_ref: row.client_ref, task, last_seq: entry.last_seq, rev: Some(row.rev) };
                let this = size(&item);
                if !out.tasks.is_empty() && bytes + this > PAGE {
                    out.more = true;
                    return false;
                }
                bytes += this;
                out.tasks.push(item);
            }
            rev = row.rev;
            out.more = bytes >= PAGE;
            !out.more
        });
        found.map_err(ManagerError::from)?;
        out.cursor = format!("{epoch}.{rev}");
        Ok(out)
    }

    /// Um trecho da conversa.
    pub fn inbox_events(&self, central: Uuid, params: &EventsParams) -> Answer<EventsReply> {
        let row = self.inbox_admit(central, params.task_id, None)?.row;
        if row.deleted {
            return Err(refuse(code::GONE, "a tarefa foi apagada na máquina"));
        }
        let (events, more) = self.inner.store.events_within(row.task_id, params.after, PAGE).map_err(ManagerError::from)?;
        Ok(EventsReply { events: events.into_iter().map(outgoing_event).collect(), more })
    }

    /// O diff da worktree, sem os trechos que não cabem.
    pub async fn inbox_review(&self, central: Uuid, task: Uuid) -> Answer<RemoteReview> {
        let mgr = self.clone();
        let admitted = detached(move || mgr.inbox_admit(central, task, Some(RemotePermission::Review))).await?;
        if admitted.row.deleted {
            return Err(refuse(code::GONE, "a tarefa foi apagada na máquina"));
        }
        let mut review = self.task_review(task).await?;
        let mut truncated = review.omitted > 0 || review.files.iter().any(|file| file.truncated);
        let mut room = PAGE.saturating_sub(64 * 1024);
        for file in &mut review.files {
            let this = size(&file.patch);
            if this > room {
                // Um patch pela metade parece inteiro: sai o arquivo, com as contagens, e sem ele.
                file.patch.clear();
                file.truncated = true;
                truncated = true;
            } else {
                room -= this;
            }
        }
        Ok(RemoteReview { review, truncated })
    }

    /// Das tarefas `tasks`, as que foram pedidas por `central` e têm o projeto liberado agora: só delas sai aviso.
    pub fn inbox_shared(&self, central: Uuid, tasks: impl IntoIterator<Item = Uuid>) -> Result<HashSet<Uuid>> {
        let mut shared = HashSet::new();
        for task in tasks {
            if let Some(row) = self.inner.store.inbox_by_task(central, task)?
                && !row.deleted
                && self.inner.store.machine_grant(central, row.project)?.is_some()
            {
                shared.insert(task);
            }
        }
        Ok(shared)
    }

    /// `task` foi pedida por `central`, com o projeto liberado ou não. Não muda enquanto a tarefa existe.
    pub fn inbox_owns(&self, central: Uuid, task: Uuid) -> Result<bool> {
        Ok(self.inner.store.inbox_by_task(central, task)?.is_some())
    }

    // ----------------------------------------------------------------------------------- ações

    /// Faz a ação, uma vez só por referência. Vai até o fim mesmo se quem pediu desistir.
    pub async fn inbox_act(&self, central: Uuid, params: ActParams) -> Answer<TaskReply> {
        let mgr = self.clone();
        tokio::spawn(async move { mgr.inbox_act_now(central, params).await }).await.map_err(|e| ManagerError::Internal(e.into()))?
    }

    async fn inbox_act_now(&self, central: Uuid, params: ActParams) -> Answer<TaskReply> {
        let ActParams { task_id, action_id, action } = params;
        let claim = InboxAction { central, id: action_id, task: task_id, hash: digest(&(task_id, &action))? };
        let (mgr, needs, deletes, asked) = (self.clone(), action.needs(), matches!(action, RemoteAction::Delete), claim.clone());
        let admitted = detached(move || {
            let known = mgr.inner.store.inbox_action(central, action_id).map_err(ManagerError::from)?;
            if known.is_some_and(|row| row.hash != asked.hash) {
                return Err(other_body());
            }
            mgr.inbox_admit(central, task_id, needs)
        })
        .await?;
        if admitted.row.deleted {
            return if deletes { Ok(TaskReply { task_id, task: None, rev: Some(admitted.row.rev) }) } else { Err(refuse(code::GONE, "a tarefa foi apagada na máquina")) };
        }
        self.inbox_once(claim, action, admitted.grant).await?;
        if deletes {
            // Nada da tarefa vai nesta resposta.
            return Ok(TaskReply { task_id, task: None, rev: None });
        }
        let mgr = self.clone();
        detached(move || mgr.inbox_reply(central, task_id, DONE_DENIED)).await
    }

    /// Roda a ação, ou espera a mesma que já roda, ou reconhece a que já foi feita.
    async fn inbox_once(&self, claim: InboxAction, action: RemoteAction, grant: ProjectGrant) -> Answer<()> {
        let key = (claim.central, claim.id);
        let entered = {
            let mut running = self.inner.inbox_running.lock().unwrap_or_else(|p| p.into_inner());
            match running.get(&key) {
                Some((hash, _)) if *hash != claim.hash => return Err(other_body()),
                Some((_, outcome)) => Err(outcome.clone()),
                None => {
                    let (tx, rx) = watch::channel(None);
                    running.insert(key, (claim.hash.clone(), rx));
                    Ok((tx, Entered { mgr: self.clone(), key }))
                }
            }
        };
        let (tx, _entered) = match entered {
            Ok(mine) => mine,
            Err(mut outcome) => {
                let done = outcome.wait_for(Option::is_some).await.ok().and_then(|outcome| outcome.clone());
                return done.unwrap_or_else(|| Err(refuse(code::INTERNAL, "a ação não chegou ao fim na máquina; tente de novo")));
            }
        };
        let (mgr, id) = (self.clone(), claim.clone());
        let before = detached(move || Ok(mgr.inner.store.inbox_action(id.central, id.id).map_err(ManagerError::from)?)).await?;
        let outcome = match before {
            Some(row) if row.hash != claim.hash => Err(other_body()),
            Some(row) if row.done => Ok(()),
            // Ficou no meio: uma queda entre o efeito e o registro.
            before => self.inbox_do(claim, action, &grant, before.map(|row| row.turn)).await,
        };
        let _ = tx.send(Some(outcome.clone()));
        outcome
    }

    /// `resumed`: o turno da tarefa quando a mesma ação começou antes de uma queda.
    async fn inbox_do(&self, claim: InboxAction, action: RemoteAction, grant: &ProjectGrant, resumed: Option<u32>) -> Answer<()> {
        debug_assert!(action.needs().is_none_or(|needs| grant.permissions.contains(&needs)));
        let (mgr, task) = (self.clone(), claim.task);
        // A mensagem grava a ação junto com ela.
        match action {
            RemoteAction::Message { text } => return detached(move || mgr.inbox_message(text, claim)).await,
            RemoteAction::Answer { number, option, text } => {
                let answer = QuestionAnswer { option, text };
                let options = MessageOptions { from_user: true, action: Some(claim), ..Default::default() };
                return detached(move || Ok(mgr.answer_question_with(task, number, &answer, options).map(drop)?)).await;
            }
            _ => {}
        }
        let begun = claim.clone();
        let (turn, worktree) = detached(move || {
            let now = mgr.get_task(task)?;
            mgr.inner.store.begin_inbox_action(&begun, now.turns).map_err(ManagerError::from)?;
            Ok((now.turns, now.worktree.map(|w| w.state)))
        })
        .await?;
        let (allowed, stopped) = self.inbox_allowed(claim.central, task, action.needs());
        let mgr = self.clone();
        let outcome = match action {
            RemoteAction::Permission { request_id, body } => match serde_json::from_value::<PermissionAnswer>(body) {
                Ok(answer) => self.answer_permission(task, &request_id, answer).await.map_err(Refusal::from),
                Err(e) => Err(invalid(format!("a resposta ao pedido não é válida: {e}"))),
            },
            // O turno que ela cancelava já acabou: cancelar agora pararia outro.
            RemoteAction::Cancel if resumed.is_some_and(|before| before != turn) => Ok(()),
            RemoteAction::Cancel => detached(move || mgr.inbox_cancel(task)).await,
            RemoteAction::Merge if resumed.is_some() && worktree == Some(WorktreeState::Merged) => Ok(()),
            RemoteAction::Merge => self.merge_worktree_if(task, allowed).await.map(drop).map_err(Refusal::from),
            // Descartar uma entrega sem mudanças de um plano a encerra como integrada.
            RemoteAction::Discard if resumed.is_some() && worktree.is_some_and(|state| state != WorktreeState::Active) => Ok(()),
            RemoteAction::Discard => self.discard_worktree_if(task, allowed).await.map(drop).map_err(Refusal::from),
            RemoteAction::Publish { rebuild, title, body } => {
                self.publish_task_if(task, rebuild, PullText { title, body }, &allowed).await.map(drop).map_err(Refusal::from)
            }
            RemoteAction::Delete => self.inbox_delete(claim.central, task).await,
            RemoteAction::Message { .. } | RemoteAction::Answer { .. } => unreachable!("gravadas acima"),
        };
        // O texto é o do erro: ele diz o que já tinha saído quando a permissão faltou.
        let refused = stopped.lock().unwrap_or_else(|p| p.into_inner()).take();
        let outcome = outcome.map_err(|e| Refusal { code: refused.map_or(e.code, |refusal| refusal.code), ..e });
        let (mgr, done) = (self.clone(), outcome.is_ok());
        let kept = detached(move || Ok(mgr.inner.store.finish_inbox_action(&claim, done).map_err(ManagerError::from)?)).await;
        if let Err(e) = kept {
            tracing::warn!(%task, "máquinas: a ação do central foi feita, mas o registro dela não foi fechado: {e}");
        }
        outcome
    }

    /// A conferência que uma ação já começada repete logo antes do efeito. A recusa dela fica em [`Stopped`].
    fn inbox_allowed(&self, central: Uuid, task: Uuid, needs: Option<RemotePermission>) -> (Allowed, Stopped) {
        let (mgr, stopped) = (self.clone(), Stopped::default());
        let refused = stopped.clone();
        let allowed = move || {
            mgr.inbox_admit(central, task, needs).map(drop).map_err(|refusal| {
                let error = denied_error(refusal.message.clone());
                *refused.lock().unwrap_or_else(|p| p.into_inner()) = Some(refusal);
                error
            })
        };
        (Arc::new(allowed), stopped)
    }

    /// Como o app manda a mensagem digitada: parada, abre um turno; rodando, espera a vez na fila.
    fn inbox_message(&self, text: String, claim: InboxAction) -> Answer<()> {
        if !text_fits(&text) {
            return Err(invalid(format!("a mensagem passa de {} KiB", MAX_TEXT / 1024)));
        }
        let id = claim.task;
        let options = MessageOptions { from_user: true, action: Some(claim), ..Default::default() };
        let _claim = self.inner.claims.lock(id);
        if self.get_task(id)?.status.is_idle() && !self.engaged(id) {
            self.send_in_order(id, text, options)?;
        } else {
            self.queue_locked(id, text, options)?;
        }
        Ok(())
    }

    /// Cancelar o que já acabou não é erro. A volta marcada para quando o plano renovar também cai.
    fn inbox_cancel(&self, id: Uuid) -> Answer<()> {
        if self.get_task(id)?.limit_resume.is_some() {
            self.cancel_limit_resume(id)?;
        }
        match self.cancel(id) {
            Ok(()) | Err(ManagerError::NotRunning(_)) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// Apaga a tarefa. A que acabou de ser cancelada ainda fecha a CLI: espera um pouco por ela. Com uma worktree aberta, dela ou de uma
    /// subtarefa, apagar é descartar o que só existe ali.
    async fn inbox_delete(&self, central: Uuid, id: Uuid) -> Answer<()> {
        let deadline = tokio::time::Instant::now() + ENDING_WAIT;
        loop {
            let mgr = self.clone();
            let (any, stopped) = self.inbox_allowed(central, id, None);
            let (worktree, kept) = self.inbox_allowed(central, id, Some(RemotePermission::Worktree));
            let deleted = blocking_op(move || mgr.delete_task_if(id, &|open| { any()?; if open { worktree() } else { Ok(()) } })).await;
            if let Some(refusal) = stopped.lock().unwrap_or_else(|p| p.into_inner()).take() {
                return Err(refusal);
            }
            if kept.lock().unwrap_or_else(|p| p.into_inner()).take().is_some() {
                return Err(refuse(code::DENIED, OPEN_WORKTREE));
            }
            match deleted {
                Ok(()) | Err(ManagerError::NotFound(_)) => return Ok(()),
                Err(ManagerError::Busy(busy)) => {
                    let ending = !self.inner.running.lock().unwrap().contains_key(&busy);
                    if !ending || tokio::time::Instant::now() >= deadline {
                        return Err(refuse(code::BUSY, "a tarefa ainda está rodando na máquina; cancele-a antes de apagar"));
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}

fn other_body() -> Refusal {
    refuse(code::CONFLICT, "esta referência já foi usada com outra ação")
}

/// A ação em andamento; sai da lista quando acaba, também num pânico.
struct Entered {
    mgr: Manager,
    key: (Uuid, Uuid),
}

impl Drop for Entered {
    fn drop(&mut self) {
        self.mgr.inner.inbox_running.lock().unwrap_or_else(|p| p.into_inner()).remove(&self.key);
    }
}

/// Banco e git fora do runtime. O que começou termina, mesmo se quem espera desistir.
async fn detached<T: Send + 'static>(f: impl FnOnce() -> Answer<T> + Send + 'static) -> Answer<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| ManagerError::Internal(e.into()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_grande_e_cortado_e_o_evento_nunca_some() {
        let event = |kind| TaskEvent { task_id: Uuid::nil(), seq: 7, ts: chrono::Utc::now(), kind };
        let small = event(EventKind::Message { text: "oi".into() });
        assert_eq!(outgoing_event(small.clone()).kind, small.kind);

        // Aspas e acentos: o JSON é maior que o texto, e o corte cai num caractere inteiro.
        let big = outgoing_event(event(EventKind::ToolResult {
            id: Some("a".into()), output: "\"ção".repeat(500_000), is_error: false, full_chars: None, parent: None, images: Vec::new(), patch: None,
        }));
        assert!(size(&big) <= PAGE, "{}", size(&big));
        let EventKind::ToolResult { output, id, .. } = &big.kind else { panic!("{:?}", big.seq) };
        assert!(output.ends_with(CUT) && output.len() > PAGE / 8 && id.as_deref() == Some("a"));

        let many: Vec<u32> = (0..400_000).collect();
        let odd = outgoing_event(event(EventKind::ToolCall { id: None, name: "x".into(), input: json!(many), parent: None, script: None, full_content: None }));
        assert_eq!(odd.seq, 7);
        assert!(matches!(odd.kind, EventKind::Notice { .. }) && size(&odd) < PAGE);

        let started = EventKind::SessionStarted { session_id: "s".into(), model: None, commands: Vec::new(), command_details: Vec::new() };
        assert!(!serde_json::to_string(&outgoing_event(event(started))).unwrap().contains("\"s\""));
    }

    #[test]
    fn o_resumo_nao_depende_do_que_ficou_de_fora() {
        let spec: RemoteSpec = serde_json::from_value(json!({ "project_id": Uuid::nil(), "prompt": "a", "autonomy": "read_only" })).unwrap();
        let same: RemoteSpec = serde_json::from_value(json!({ "autonomy": "read_only", "isolated": false, "title": null, "prompt": "a", "project_id": Uuid::nil(), "novo": 1 })).unwrap();
        assert_eq!(digest(&spec).unwrap(), digest(&same).unwrap());
        assert_ne!(digest(&spec).unwrap(), digest(&RemoteSpec { isolated: true, ..spec }).unwrap());
    }
}
