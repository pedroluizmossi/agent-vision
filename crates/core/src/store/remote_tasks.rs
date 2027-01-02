//! As tarefas que este central pediu a outras máquinas (ADR 0126): a fila de envio e a cópia do que elas contaram. **Fora de `tasks` de
//! propósito**: filas, limites, custos e worktrees daqui não as enxergam.
//!
//! # Regras
//!
//! - **Gravar antes de enviar.** [`Store::remote_outgoing`] marca `sent` na mesma transação em que escolhe o pedido: um pedido `waiting` nunca
//!   saiu, e cancelá-lo disputa a mesma linha com o envio.
//! - **Tudo o que vem de uma máquina passa por [`fence`]**: a máquina ainda está neste central, com a mesma entrada (o convite que ela usou) e a
//!   mesma geração. Removida, nem a resposta que já estava a caminho entra.
//! - **Sem resposta, repete-se só para a mesma entrada e a mesma geração** ([`Store::remote_link_up`]). Fora disso o pedido vira `unsure`, e a
//!   ação, uma recusa que o usuário decide.
//! - **Cópia e cursor na mesma transação**, e só sobre o cursor que foi pedido: uma resposta atrasada não volta o estado.
//! - **Entre duas respostas vale a de `rev` maior** ([`newer`]): a de uma ação pode chegar depois da sincronização que já contou o fim. A conta é
//!   da geração, e recomeça com ela.
//! - **Só entra a tarefa que este central pediu**, achada pelo `client_ref`, que é o id daqui. Aparecer ali prova que o pedido chegou, também o que
//!   consta como recusado: a resposta da criação se perdeu, e a repetição encontrou o projeto fechado. Só o encerrado pelo usuário fica de fora.
//! - **Retida (`withheld`), a cópia não muda**, nem a hora da última confirmação, até `tasks.sync` mostrar a tarefa de novo.
//! - **Só `task: null` apaga.** A linha que o daemon não entendeu entra em `withheld` ou `kept`, e a cópia dela fica.
//! - Uma fotografia nova (`reset`) numera as linhas que traz (`epoch`); no fim sai o que ela não trouxe, menos o que foi aceito depois do pedido
//!   dela (`accept_no`) e o que é de outra entrada ou geração, que fica só para ler.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use sha2::Digest;
use uuid::Uuid;

use super::machines::stamp;
use super::{Store, UNSETTLED, json_row, json_rows, utc};
use crate::machines::Machine;
use crate::model::{Task, TaskEvent};
use crate::remote::{Catalog, MachineCatalog, PendingAction, RemoteAction, RemoteDelivery, RemoteSpec, RemoteTask};
use crate::workflows::run::WorkflowStepRun;

/// De que ligação veio uma resposta. A entrada muda a cada convite usado, e a geração, quando o banco da máquina volta de um backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteSource {
    pub machine: Uuid,
    pub entry: Uuid,
    pub generation: Uuid,
}

/// Por que um pedido do usuário sobre uma tarefa de outra máquina não vale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RemoteRefusal {
    #[error("nenhuma tarefa de outra máquina com este id")]
    NotFound,
    #[error("nenhuma máquina com este id")]
    MachineNotFound,
    #[error("este id já foi usado com outro pedido")]
    Conflict,
    #[error("a máquina foi removida deste central, ou não reconhece mais esta tarefa: só dá para ler a cópia")]
    Detached,
    #[error("a máquina ainda não aceitou esta tarefa")]
    NotAccepted,
    #[error("esta tarefa não está à espera de uma decisão")]
    NotUnsure,
    #[error("a ação já saiu para a máquina")]
    AlreadySent,
    #[error("nenhuma ação pendente com este id")]
    ActionNotFound,
}

impl RemoteRefusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "remote_task_not_found",
            Self::MachineNotFound => "machine_not_found",
            Self::Conflict => "conflict",
            Self::Detached => "detached",
            Self::NotAccepted => "not_accepted",
            Self::NotUnsure => "not_unsure",
            Self::AlreadySent => "already_sent",
            Self::ActionNotFound => "action_not_found",
        }
    }
}

/// O resultado de um pedido do usuário: o erro de fora é do banco.
type Asked<T> = anyhow::Result<Result<T, RemoteRefusal>>;

/// O próximo pedido a sair, já marcado como enviado.
#[derive(Debug, Clone, PartialEq)]
pub enum RemoteOutgoing {
    Create { id: Uuid, spec: Box<RemoteSpec> },
    /// `task_id` é o id na máquina.
    Act { id: Uuid, task_id: Uuid, action_id: Uuid, action: RemoteAction },
}

impl RemoteOutgoing {
    /// A tarefa, com o id daqui.
    pub fn id(&self) -> Uuid {
        match self {
            Self::Create { id, .. } | Self::Act { id, .. } => *id,
        }
    }
}

/// O que uma ação pedida pelo usuário virou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteActed {
    /// Nada a enviar: já estava feita, ou se resolveu aqui.
    Done,
    /// Gravada na fila.
    Queued,
    /// Não espera: quem chama pergunta à máquina agora.
    Direct { source: RemoteSource, task_id: Uuid },
    /// A cópia saiu, e a máquina não tem o que apagar.
    Deleted,
}

/// A resposta da máquina a uma ação da fila.
#[derive(Debug, Clone)]
pub enum RemoteOutcome {
    Done { task_id: Uuid, task: Option<Box<Task>>, rev: Option<u64> },
    /// A tarefa não existe mais lá.
    Gone(String),
    Refused(String),
}

/// Uma tarefa de `tasks.sync`, com o `Task.id` já trocado pelo daqui.
#[derive(Debug, Clone)]
pub struct RemoteSynced {
    pub task_id: Uuid,
    pub client_ref: Uuid,
    /// `None`: apagada na máquina.
    pub task: Option<Box<Task>>,
    pub last_seq: u64,
    /// [`crate::remote::SyncedTask::rev`].
    pub rev: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct RemotePage {
    /// O cursor que foi pedido.
    pub asked: RemoteCursor,
    pub tasks: Vec<RemoteSynced>,
    /// Existem na máquina, mas o projeto não está liberado agora: a cópia fica como está, também numa fotografia nova, e diz isso
    /// ([`RemoteTask::withheld`]).
    pub withheld: Vec<Uuid>,
    /// As das linhas que não deu para entender, pelo id da máquina, pelo daqui ou pelos dois: a cópia também fica.
    pub kept: Vec<Uuid>,
    pub cursor: String,
    pub more: bool,
    pub reset: bool,
}

/// De onde a próxima `tasks.sync` continua.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteCursor {
    pub cursor: Option<String>,
    /// Quantas tarefas a máquina tinha aceitado quando o pedido saiu.
    accepts: i64,
}

/// O que mudou, com os ids daqui, para avisar quem acompanha.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteChanges {
    pub updated: Vec<Uuid>,
    pub deleted: Vec<Uuid>,
}

impl RemoteChanges {
    pub(crate) fn all(&self) -> Vec<Uuid> {
        self.updated.iter().chain(&self.deleted).copied().collect()
    }
}

/// Uma conversa com o que copiar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteLag {
    pub id: Uuid,
    pub task_id: Uuid,
    pub last_seq: u64,
}

const REMOVED: &str = "a máquina foi removida deste central";
const LOST: &str = "o pedido saiu e ficou sem resposta, e a máquina já não é a mesma: ela pode ter criado a tarefa ou não";
const LOST_ACTION: &str = "a ação saiu e ficou sem resposta, e a máquina já não é a mesma: ela pode ter sido feita ou não";

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS remote_tasks (
             pos          INTEGER PRIMARY KEY AUTOINCREMENT,
             id           TEXT NOT NULL UNIQUE,
             machine_id   TEXT NOT NULL,
             entry        TEXT NOT NULL,
             generation   TEXT,
             machine_name TEXT NOT NULL,
             project_name TEXT NOT NULL,
             spec         TEXT NOT NULL,
             delivery     TEXT NOT NULL,
             error        TEXT,
             remote_id    TEXT,
             task         TEXT,
             rev          INTEGER,
             epoch        INTEGER NOT NULL DEFAULT 0,
             accept_no    INTEGER NOT NULL DEFAULT 0,
             last_seq     INTEGER NOT NULL DEFAULT 0,
             known_seq    INTEGER NOT NULL DEFAULT 0,
             quiet        INTEGER NOT NULL DEFAULT 0,
             bytes        INTEGER NOT NULL DEFAULT 0,
             trimmed      INTEGER NOT NULL DEFAULT 0,
             withheld     INTEGER NOT NULL DEFAULT 0,
             created_at   TEXT NOT NULL,
             confirmed_at TEXT
         );
         CREATE UNIQUE INDEX IF NOT EXISTS remote_tasks_remote ON remote_tasks(machine_id, remote_id) WHERE remote_id IS NOT NULL;
         CREATE INDEX IF NOT EXISTS remote_tasks_delivery ON remote_tasks(machine_id, delivery);
         CREATE TABLE IF NOT EXISTS remote_events (
             task_id TEXT NOT NULL,
             seq     INTEGER NOT NULL,
             data    TEXT NOT NULL,
             PRIMARY KEY (task_id, seq)
         );
         CREATE TABLE IF NOT EXISTS remote_actions (
             pos        INTEGER PRIMARY KEY AUTOINCREMENT,
             id         TEXT NOT NULL UNIQUE,
             task_id    TEXT NOT NULL,
             state      TEXT NOT NULL,
             entry      TEXT,
             generation TEXT,
             digest     TEXT NOT NULL,
             data       TEXT,
             error      TEXT,
             created_at TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS remote_actions_task ON remote_actions(task_id, pos);
         CREATE TABLE IF NOT EXISTS remote_sync (
             machine_id   TEXT PRIMARY KEY,
             entry        TEXT NOT NULL,
             generation   TEXT NOT NULL,
             cursor       TEXT,
             epoch        INTEGER NOT NULL DEFAULT 0,
             accepts      INTEGER NOT NULL DEFAULT 0,
             floor        INTEGER,
             confirmed_at TEXT
         );
         CREATE TABLE IF NOT EXISTS machine_catalogs (
             machine_id TEXT PRIMARY KEY,
             data       TEXT NOT NULL,
             fetched_at TEXT NOT NULL
         );",
    )?;
    Ok(())
}

fn delivery_str(delivery: RemoteDelivery) -> &'static str {
    match delivery {
        RemoteDelivery::Waiting => "waiting",
        RemoteDelivery::Sent => "sent",
        RemoteDelivery::Accepted => "accepted",
        RemoteDelivery::Rejected => "rejected",
        RemoteDelivery::Unsure => "unsure",
        RemoteDelivery::Cancelled => "cancelled",
    }
}

fn delivery_of(text: &str) -> RemoteDelivery {
    match text {
        "waiting" => RemoteDelivery::Waiting,
        "sent" => RemoteDelivery::Sent,
        "accepted" => RemoteDelivery::Accepted,
        "rejected" => RemoteDelivery::Rejected,
        "cancelled" => RemoteDelivery::Cancelled,
        _ => RemoteDelivery::Unsure,
    }
}

fn digest(data: &str) -> String {
    sha2::Sha256::digest(data.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn uuid(text: String) -> Uuid {
    text.parse().unwrap_or_default()
}

/// A linha, sem o que só a leitura junta (máquina, catálogo, ações).
struct Copy {
    id: Uuid,
    machine: Uuid,
    entry: Uuid,
    generation: Option<Uuid>,
    machine_name: String,
    project_name: String,
    spec: String,
    delivery: RemoteDelivery,
    error: Option<String>,
    remote_id: Option<Uuid>,
    task: Option<String>,
    rev: Option<i64>,
    withheld: bool,
    /// De que passo de workflow ela é, em JSON.
    workflow: Option<String>,
    last_seq: i64,
    trimmed: bool,
    created_at: String,
    confirmed_at: Option<String>,
}

const COLUMNS: &str = "id, machine_id, entry, generation, machine_name, project_name, spec, delivery, error, remote_id, task, last_seq, trimmed, created_at, confirmed_at, rev, withheld,
    (SELECT json_object('run', w.run, 'step', w.step) FROM workflow_remote_tasks w WHERE w.id = remote_tasks.id)";

impl Copy {
    fn read(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: uuid(r.get(0)?),
            machine: uuid(r.get(1)?),
            entry: uuid(r.get(2)?),
            generation: r.get::<_, Option<String>>(3)?.map(uuid),
            machine_name: r.get(4)?,
            project_name: r.get(5)?,
            spec: r.get(6)?,
            delivery: delivery_of(&r.get::<_, String>(7)?),
            error: r.get(8)?,
            remote_id: r.get::<_, Option<String>>(9)?.map(uuid),
            task: r.get(10)?,
            last_seq: r.get(11)?,
            trimmed: r.get(12)?,
            created_at: r.get(13)?,
            confirmed_at: r.get(14)?,
            rev: r.get(15)?,
            withheld: r.get(16)?,
            workflow: r.get(17)?,
        })
    }

    fn find(conn: &Connection, id: Uuid) -> anyhow::Result<Option<Self>> {
        Ok(conn.query_row(&format!("SELECT {COLUMNS} FROM remote_tasks WHERE id = ?1"), [id.to_string()], Self::read).optional()?)
    }

    /// A tarefa é desta entrada e desta geração da máquina.
    fn current(&self, machine: Option<&Machine>) -> bool {
        machine.is_some_and(|m| m.entry == self.entry && self.generation.is_none_or(|generation| generation == m.generation))
    }

    /// Só dá para ler. Um pedido que nunca saiu não depende de qual entrada é.
    fn detached(&self, machine: Option<&Machine>) -> bool {
        match self.delivery {
            RemoteDelivery::Accepted => !self.current(machine),
            _ => machine.is_none(),
        }
    }
}

fn machine_of(conn: &Connection, id: Uuid) -> anyhow::Result<Option<Machine>> {
    json_row(conn, "SELECT data FROM machines WHERE id = ?1", [id.to_string()])
}

/// A máquina ainda é a da ligação. Dentro da transação que grava, ou a remoção feita no meio escaparia.
fn fence(tx: &Transaction<'_>, source: RemoteSource) -> anyhow::Result<Option<Machine>> {
    Ok(machine_of(tx, source.machine)?.filter(|m| m.entry == source.entry && m.generation == source.generation))
}

fn catalog_of(conn: &Connection, machine: Uuid) -> anyhow::Result<Option<(Catalog, DateTime<Utc>)>> {
    let row: Option<(String, String)> =
        conn.query_row("SELECT data, fetched_at FROM machine_catalogs WHERE machine_id = ?1", [machine.to_string()], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    row.map(|(data, at)| Ok((serde_json::from_str(&data)?, utc(Some(at)).unwrap_or_default()))).transpose()
}

fn sync_confirmed(conn: &Connection, machine: Uuid) -> anyhow::Result<Option<String>> {
    Ok(conn.query_row("SELECT confirmed_at FROM remote_sync WHERE machine_id = ?1", [machine.to_string()], |r| r.get(0)).optional()?.flatten())
}

/// O que as tarefas de uma máquina têm em comum na leitura.
struct Around {
    machine: Option<Machine>,
    catalog: Option<Catalog>,
    confirmed_at: Option<String>,
}

impl Around {
    fn read(conn: &Connection, machine: Uuid) -> anyhow::Result<Self> {
        Ok(Self { machine: machine_of(conn, machine)?, catalog: catalog_of(conn, machine)?.map(|(catalog, _)| catalog), confirmed_at: sync_confirmed(conn, machine)? })
    }

    /// `online` fica para o daemon, que é quem tem a ligação.
    fn view(&self, copy: Copy, pending: Vec<PendingAction>) -> anyhow::Result<RemoteTask> {
        let detached = copy.detached(self.machine.as_ref());
        let spec: RemoteSpec = serde_json::from_str(&copy.spec)?;
        let shared = self.catalog.iter().flat_map(|c| &c.projects).find(|p| p.id == spec.project_id);
        // A última sincronização inteira confirma também o que não mudou nela, menos o que a máquina deixou de mostrar.
        let confirmed = match copy.delivery {
            RemoteDelivery::Accepted if !detached && !copy.withheld => copy.confirmed_at.max(self.confirmed_at.clone()),
            _ => copy.confirmed_at,
        };
        Ok(RemoteTask {
            workflow: copy.workflow.map(|workflow| serde_json::from_str(&workflow)).transpose()?,
            id: copy.id,
            machine_id: copy.machine,
            machine_name: copy.machine_name,
            project_name: shared.map(|p| p.name.clone()).unwrap_or(copy.project_name),
            permissions: shared.filter(|_| !detached).map(|p| p.permissions.clone()).unwrap_or_default(),
            spec,
            delivery: copy.delivery,
            error: copy.error,
            task: copy.task.map(|task| serde_json::from_str(&task)).transpose()?,
            pending,
            last_seq: copy.last_seq as u64,
            trimmed: copy.trimmed,
            created_at: utc(Some(copy.created_at)).unwrap_or_default(),
            confirmed_at: utc(confirmed),
            online: false,
            withheld: copy.withheld,
            detached,
        })
    }
}

fn pending(conn: &Connection, task: Option<Uuid>) -> anyhow::Result<HashMap<Uuid, Vec<PendingAction>>> {
    let mut stmt = conn.prepare_cached(
        "SELECT task_id, id, data, created_at, error FROM remote_actions WHERE state <> 'done' AND (?1 IS NULL OR task_id = ?1) ORDER BY pos",
    )?;
    let rows = stmt.query_map([task.map(|id| id.to_string())], |r| {
        Ok((uuid(r.get(0)?), uuid(r.get(1)?), r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?, r.get(4)?))
    })?;
    let mut all: HashMap<Uuid, Vec<PendingAction>> = HashMap::new();
    for row in rows {
        let (task, id, data, at, error) = row?;
        let action = serde_json::from_str(data.as_deref().unwrap_or_default())?;
        all.entry(task).or_default().push(PendingAction { id, action, created_at: utc(Some(at)).unwrap_or_default(), error });
    }
    Ok(all)
}

fn delete_copy(tx: &Transaction<'_>, id: Uuid) -> anyhow::Result<()> {
    let id = id.to_string();
    tx.execute("DELETE FROM remote_events WHERE task_id = ?1", [&id])?;
    tx.execute("DELETE FROM remote_actions WHERE task_id = ?1", [&id])?;
    tx.execute("DELETE FROM remote_tasks WHERE id = ?1", [&id])?;
    Ok(())
}

fn ids(tx: &Transaction<'_>, sql: &str, params: impl rusqlite::Params) -> anyhow::Result<Vec<Uuid>> {
    let mut stmt = tx.prepare(sql)?;
    let rows = stmt.query_map(params, |r| r.get::<_, String>(0))?;
    rows.map(|r| Ok(uuid(r?))).collect()
}

/// A última confirmação passa da máquina para cada cópia, antes de a entrada ou a geração mudar.
fn freeze_confirmed(tx: &Transaction<'_>, machine: &str) -> anyhow::Result<()> {
    tx.execute(
        "UPDATE remote_tasks SET confirmed_at = s.confirmed_at FROM remote_sync s
          WHERE remote_tasks.machine_id = ?1 AND s.machine_id = ?1 AND remote_tasks.delivery = 'accepted' AND s.confirmed_at IS NOT NULL
            AND NOT remote_tasks.withheld
            AND remote_tasks.entry = s.entry AND remote_tasks.generation = s.generation
            AND (remote_tasks.confirmed_at IS NULL OR remote_tasks.confirmed_at < s.confirmed_at)",
        [machine],
    )?;
    Ok(())
}

/// A máquina sai do central: o que nunca saiu não sai mais, e o que saiu sem resposta fica para o usuário. Devolve o que mudou.
pub(super) fn detach(tx: &Transaction<'_>, machine: Uuid) -> anyhow::Result<Vec<Uuid>> {
    let machine = machine.to_string();
    freeze_confirmed(tx, &machine)?;
    let mut changed = ids(tx, "SELECT id FROM remote_tasks WHERE machine_id = ?1 AND delivery IN ('waiting', 'sent')", [&machine])?;
    changed.extend(ids(
        tx,
        "SELECT DISTINCT a.task_id FROM remote_actions a JOIN remote_tasks t ON t.id = a.task_id
          WHERE t.machine_id = ?1 AND t.delivery = 'accepted' AND a.state IN ('waiting', 'sent')",
        [&machine],
    )?);
    tx.execute(
        "UPDATE remote_actions SET state = 'failed', error = CASE state WHEN 'sent' THEN ?2 ELSE ?3 END
          WHERE state IN ('waiting', 'sent') AND task_id IN (SELECT id FROM remote_tasks WHERE machine_id = ?1)",
        [&machine, LOST_ACTION, REMOVED],
    )?;
    tx.execute("UPDATE remote_tasks SET delivery = 'cancelled', error = ?2 WHERE machine_id = ?1 AND delivery = 'waiting'", [&machine, REMOVED])?;
    tx.execute("UPDATE remote_tasks SET delivery = 'unsure', error = ?2 WHERE machine_id = ?1 AND delivery = 'sent'", [&machine, LOST])?;
    tx.execute("DELETE FROM remote_sync WHERE machine_id = ?1", [&machine])?;
    tx.execute("DELETE FROM machine_catalogs WHERE machine_id = ?1", [&machine])?;
    Ok(changed)
}

/// Grava a tarefa como aceita e devolve `false` se outro pedido já tem este id da máquina.
fn accept(tx: &Transaction<'_>, source: RemoteSource, id: Uuid, task_id: Uuid, now: &str) -> anyhow::Result<bool> {
    let taken: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM remote_tasks WHERE machine_id = ?1 AND remote_id = ?2 AND id <> ?3)",
        [source.machine.to_string(), task_id.to_string(), id.to_string()],
        |r| r.get(0),
    )?;
    if taken {
        return Ok(false);
    }
    let (epoch, accepts): (i64, i64) = tx.query_row(
        "UPDATE remote_sync SET accepts = accepts + 1 WHERE machine_id = ?1 RETURNING epoch, accepts",
        [source.machine.to_string()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    tx.execute(
        "UPDATE remote_tasks SET delivery = 'accepted', error = NULL, remote_id = ?2, entry = ?3, generation = ?4, epoch = ?5, accept_no = ?6,
                known_seq = max(known_seq, last_seq + 1), quiet = 0, confirmed_at = ?7 WHERE id = ?1",
        params![id.to_string(), task_id.to_string(), source.entry.to_string(), source.generation.to_string(), epoch, accepts, now],
    )?;
    Ok(true)
}

fn stored_rev(rev: Option<u64>) -> Option<i64> {
    rev.map(|rev| i64::try_from(rev).unwrap_or(i64::MAX))
}

/// O estado de revisão `rev` não é mais velho que o da cópia. Outra geração é outra conta.
fn newer(copy: &Copy, source: RemoteSource, rev: Option<u64>) -> bool {
    copy.generation != Some(source.generation) || copy.rev.is_none_or(|known| stored_rev(rev).is_some_and(|rev| rev >= known))
}

/// O estado que veio numa resposta, se a cópia não tem um mais novo. A que a máquina deixou de mostrar só volta a mudar quando a sincronização a
/// mostrar de novo ([`take`]): a resposta é de antes disso.
fn store_task(tx: &Transaction<'_>, source: RemoteSource, copy: &Copy, task: &Task, rev: Option<u64>, now: &str) -> anyhow::Result<()> {
    if !copy.withheld && newer(copy, source, rev) {
        tx.execute(
            "UPDATE remote_tasks SET task = ?2, rev = ?3, confirmed_at = ?4 WHERE id = ?1",
            params![copy.id.to_string(), serde_json::to_string(task)?, stored_rev(rev), now],
        )?;
    }
    Ok(())
}

fn set_delivery(tx: &Transaction<'_>, id: Uuid, delivery: RemoteDelivery, error: Option<&str>) -> anyhow::Result<()> {
    tx.execute("UPDATE remote_tasks SET delivery = ?2, error = ?3 WHERE id = ?1", params![id.to_string(), delivery_str(delivery), error])?;
    Ok(())
}

/// Um pedido novo. `false`: o id já existe.
fn insert(tx: &Transaction<'_>, id: Uuid, machine: &Machine, spec: &RemoteSpec, now: DateTime<Utc>) -> anyhow::Result<bool> {
    let project = catalog_of(tx, machine.id)?.and_then(|(catalog, _)| catalog.projects.into_iter().find(|p| p.id == spec.project_id)).map(|p| p.name);
    let inserted = tx.execute(
        "INSERT INTO remote_tasks (id, machine_id, entry, machine_name, project_name, spec, delivery, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'waiting', ?7)
         ON CONFLICT(id) DO NOTHING",
        params![
            id.to_string(),
            machine.id.to_string(),
            machine.entry.to_string(),
            machine.name,
            project.unwrap_or_default(),
            serde_json::to_string(spec)?,
            stamp(now)
        ],
    )?;
    Ok(inserted > 0)
}

/// Põe a ação no fim da fila da tarefa. Cancelar e apagar já na fila bastam uma vez.
fn enqueue(tx: &Transaction<'_>, id: Uuid, action_id: Uuid, action: &RemoteAction, now: DateTime<Utc>) -> anyhow::Result<()> {
    let data = serde_json::to_string(action)?;
    if matches!(action, RemoteAction::Cancel | RemoteAction::Delete) {
        let open: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM remote_actions WHERE task_id = ?1 AND digest = ?2 AND state IN ('waiting', 'sent'))",
            [&id.to_string(), &digest(&data)],
            |r| r.get(0),
        )?;
        if open {
            return Ok(());
        }
        // A tentativa nova toma o lugar da recusada.
        tx.execute("DELETE FROM remote_actions WHERE task_id = ?1 AND digest = ?2 AND state = 'failed'", [&id.to_string(), &digest(&data)])?;
    }
    tx.execute(
        "INSERT INTO remote_actions (id, task_id, state, digest, data, created_at) VALUES (?1, ?2, 'waiting', ?3, ?4, ?5)",
        params![action_id.to_string(), id.to_string(), digest(&data), data, stamp(now)],
    )?;
    Ok(())
}

fn submit(tx: &Transaction<'_>, id: Uuid, machine: Uuid, spec: &RemoteSpec, now: DateTime<Utc>) -> Asked<bool> {
    if let Some(copy) = Copy::find(tx, id)? {
        let same = copy.machine == machine && serde_json::from_str::<RemoteSpec>(&copy.spec)? == *spec;
        return Ok(if same { Ok(false) } else { Err(RemoteRefusal::Conflict) });
    }
    let Some(machine) = machine_of(tx, machine)? else { return Ok(Err(RemoteRefusal::MachineNotFound)) };
    insert(tx, id, &machine, spec, now)?;
    Ok(Ok(true))
}

/// Uma ação do usuário, ou do motor de workflows, na fila da tarefa.
fn act(tx: &Transaction<'_>, id: Uuid, action_id: Uuid, action: &RemoteAction, now: DateTime<Utc>) -> Asked<RemoteActed> {
    let Some(copy) = Copy::find(tx, id)? else { return Ok(Err(RemoteRefusal::NotFound)) };
    let known: Option<(String, String, String)> = tx
        .query_row("SELECT task_id, digest, state FROM remote_actions WHERE id = ?1", [action_id.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let mut again = false;
    if let Some((task, before, state)) = known {
        if task != id.to_string() || before != digest(&serde_json::to_string(action)?) {
            return Ok(Err(RemoteRefusal::Conflict));
        }
        if state != "failed" {
            return Ok(Ok(RemoteActed::Done));
        }
        again = true;
    }
    let machine = machine_of(tx, copy.machine)?;
    let waits = action.waits();
    match copy.delivery {
        RemoteDelivery::Waiting if *action == RemoteAction::Cancel => {
            tx.execute("DELETE FROM remote_actions WHERE task_id = ?1", [id.to_string()])?;
            set_delivery(tx, id, RemoteDelivery::Cancelled, None)?;
            return Ok(Ok(RemoteActed::Done));
        }
        RemoteDelivery::Waiting | RemoteDelivery::Rejected | RemoteDelivery::Cancelled | RemoteDelivery::Unsure if *action == RemoteAction::Delete => {
            delete_copy(tx, id)?;
            return Ok(Ok(RemoteActed::Deleted));
        }
        RemoteDelivery::Cancelled if *action == RemoteAction::Cancel => return Ok(Ok(RemoteActed::Done)),
        RemoteDelivery::Waiting | RemoteDelivery::Sent if waits => {}
        RemoteDelivery::Accepted => {
            let (source, task_id) = match target(&copy, machine) {
                Ok(target) => target,
                Err(refusal) => return Ok(Err(refusal)),
            };
            if !waits {
                return Ok(Ok(RemoteActed::Direct { source, task_id }));
            }
        }
        _ => return Ok(Err(RemoteRefusal::NotAccepted)),
    }
    if again {
        tx.execute("DELETE FROM remote_actions WHERE id = ?1", [action_id.to_string()])?;
    }
    enqueue(tx, id, action_id, action, now)?;
    Ok(Ok(RemoteActed::Queued))
}

impl Store {
    fn remote_write<T>(&self, work: impl FnOnce(&Transaction<'_>) -> anyhow::Result<T>) -> anyhow::Result<T> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = work(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    // ------------------------------------------------------------------------- a leitura

    /// Das mais novas para as mais antigas.
    pub(crate) fn remote_tasks(&self) -> anyhow::Result<Vec<RemoteTask>> {
        let conn = self.read();
        let mut pending = pending(&conn, None)?;
        let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM remote_tasks ORDER BY pos DESC"))?;
        let copies = stmt.query_map([], Copy::read)?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut around: HashMap<Uuid, Around> = HashMap::new();
        copies
            .into_iter()
            .map(|copy| {
                let machine = copy.machine;
                if let std::collections::hash_map::Entry::Vacant(slot) = around.entry(machine) {
                    slot.insert(Around::read(&conn, machine)?);
                }
                let pending = pending.remove(&copy.id).unwrap_or_default();
                around[&machine].view(copy, pending)
            })
            .collect()
    }

    pub(crate) fn remote_task(&self, id: Uuid) -> anyhow::Result<Option<RemoteTask>> {
        let conn = self.read();
        let Some(copy) = Copy::find(&conn, id)? else { return Ok(None) };
        let pending = pending(&conn, Some(id))?.remove(&id).unwrap_or_default();
        Ok(Some(Around::read(&conn, copy.machine)?.view(copy, pending)?))
    }

    /// `None`: a tarefa não existe.
    pub(crate) fn remote_events(&self, id: Uuid, after: u64) -> anyhow::Result<Option<Vec<TaskEvent>>> {
        let conn = self.read();
        let known: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM remote_tasks WHERE id = ?1)", [id.to_string()], |r| r.get(0))?;
        if !known {
            return Ok(None);
        }
        let after = i64::try_from(after).unwrap_or(i64::MAX);
        Ok(Some(json_rows(&conn, "SELECT data FROM remote_events WHERE task_id = ?1 AND seq > ?2 ORDER BY seq", params![id.to_string(), after])?))
    }

    pub(crate) fn machine_catalog(&self, machine: Uuid) -> anyhow::Result<Option<MachineCatalog>> {
        Ok(catalog_of(&self.read(), machine)?.map(|(catalog, fetched_at)| MachineCatalog { machine_id: machine, catalog, fetched_at, online: false }))
    }

    // ------------------------------------------------------------- o que o usuário pede

    /// Grava o pedido. `false`: ele já existia, igual.
    pub(crate) fn remote_submit(&self, id: Uuid, machine: Uuid, spec: &RemoteSpec, now: DateTime<Utc>) -> Asked<bool> {
        self.remote_write(|tx| submit(tx, id, machine, spec, now))
    }

    pub(crate) fn remote_act(&self, id: Uuid, action_id: Uuid, action: &RemoteAction, now: DateTime<Utc>) -> Asked<RemoteActed> {
        self.remote_write(|tx| act(tx, id, action_id, action, now))
    }

    /// O código do passo chegou à máquina: o pedido entra na fila e a linha anda, na mesma transação. Uma queda no meio não deixa tarefa sem passo.
    pub(crate) fn submit_remote_step(&self, id: Uuid, spec: &RemoteSpec, row: &WorkflowStepRun, now: DateTime<Utc>) -> Asked<()> {
        self.remote_write(|tx| {
            let Some(remote) = &row.remote else { return Ok(Err(RemoteRefusal::NotFound)) };
            if let Err(refusal) = submit(tx, id, remote.machine, spec, now)? {
                return Ok(Err(refusal));
            }
            super::workflows::note_remote(tx, id, row, None)?;
            super::workflows::write_step(tx, row)?;
            Ok(Ok(()))
        })
    }

    /// Uma mensagem do motor à tarefa de um passo, com a linha que passa a esperar a resposta dela.
    pub(crate) fn remote_say(&self, id: Uuid, action_id: Uuid, text: &str, row: &WorkflowStepRun, now: DateTime<Utc>) -> Asked<()> {
        self.remote_write(|tx| {
            if let Err(refusal) = act(tx, id, action_id, &RemoteAction::Message { text: text.to_owned() }, now)? {
                return Ok(Err(refusal));
            }
            super::workflows::write_step(tx, row)?;
            Ok(Ok(()))
        })
    }

    /// A ação já foi feita pela máquina (`Some(true)`), ou ainda não. `None`: saiu da fila sem ser feita.
    pub(crate) fn remote_action_done(&self, action_id: Uuid) -> anyhow::Result<Option<bool>> {
        let state: Option<String> =
            self.read().query_row("SELECT state FROM remote_actions WHERE id = ?1", [action_id.to_string()], |r| r.get(0)).optional()?;
        Ok(state.map(|state| state == "done"))
    }

    /// De que ligação é a tarefa e o id dela na máquina, para uma consulta feita agora.
    pub(crate) fn remote_target(&self, id: Uuid) -> Asked<(RemoteSource, Uuid)> {
        let conn = self.read();
        let Some(copy) = Copy::find(&conn, id)? else { return Ok(Err(RemoteRefusal::NotFound)) };
        let machine = machine_of(&conn, copy.machine)?;
        Ok(target(&copy, machine))
    }

    /// Apagar: a máquina apaga primeiro, e a cópia sai com a confirmação dela. Sem nada lá, ou com `force`, sai só a cópia.
    pub(crate) fn remote_delete(&self, id: Uuid, force: bool, action_id: Uuid, now: DateTime<Utc>) -> Asked<RemoteActed> {
        self.remote_write(|tx| {
            let Some(copy) = Copy::find(tx, id)? else { return Ok(Err(RemoteRefusal::NotFound)) };
            let machine = machine_of(tx, copy.machine)?;
            let there = match copy.delivery {
                RemoteDelivery::Sent => machine.is_some(),
                RemoteDelivery::Accepted => copy.current(machine.as_ref()),
                _ => false,
            };
            if force || !there {
                delete_copy(tx, id)?;
                return Ok(Ok(RemoteActed::Deleted));
            }
            enqueue(tx, id, action_id, &RemoteAction::Delete, now)?;
            Ok(Ok(RemoteActed::Queued))
        })
    }

    /// Dispensa a ação recusada, ou retira a que ainda não saiu.
    pub(crate) fn remote_dismiss(&self, id: Uuid, action_id: Uuid) -> Asked<()> {
        self.remote_write(|tx| {
            if Copy::find(tx, id)?.is_none() {
                return Ok(Err(RemoteRefusal::NotFound));
            }
            let state: Option<String> = tx
                .query_row("SELECT state FROM remote_actions WHERE id = ?1 AND task_id = ?2", [action_id.to_string(), id.to_string()], |r| r.get(0))
                .optional()?;
            match state.as_deref() {
                Some("waiting" | "failed") => {
                    tx.execute("DELETE FROM remote_actions WHERE id = ?1", [action_id.to_string()])?;
                    Ok(Ok(()))
                }
                Some("sent") => Ok(Err(RemoteRefusal::AlreadySent)),
                _ => Ok(Err(RemoteRefusal::ActionNotFound)),
            }
        })
    }

    /// Decide um envio sem resposta. Com `resend`, devolve o id do envio novo. `step`: a linha do passo que passa a seguir o envio novo.
    pub(crate) fn remote_resolve(&self, id: Uuid, resend: Option<Uuid>, step: Option<&WorkflowStepRun>, now: DateTime<Utc>) -> Asked<Uuid> {
        self.remote_write(|tx| {
            let Some(copy) = Copy::find(tx, id)? else { return Ok(Err(RemoteRefusal::NotFound)) };
            if copy.delivery != RemoteDelivery::Unsure {
                return Ok(Err(RemoteRefusal::NotUnsure));
            }
            let Some(new) = resend else {
                set_delivery(tx, id, RemoteDelivery::Cancelled, Some("encerrada sem saber se a máquina chegou a criar a tarefa"))?;
                return Ok(Ok(id));
            };
            let Some(machine) = machine_of(tx, copy.machine)? else { return Ok(Err(RemoteRefusal::Detached)) };
            insert(tx, new, &machine, &serde_json::from_str(&copy.spec)?, now)?;
            set_delivery(tx, id, RemoteDelivery::Cancelled, Some("pedida de novo, num envio à parte"))?;
            if let Some(row) = step {
                super::workflows::note_remote(tx, new, row, None)?;
                super::workflows::write_step(tx, row)?;
            }
            Ok(Ok(new))
        })
    }

    // --------------------------------------------------------------- a ligação e a fila

    /// A máquina ligou. O que saiu sem resposta para outra entrada ou geração deixa de ser repetido, e o cursor de antes não vale.
    /// `None`: ela já não é esta.
    pub(crate) fn remote_link_up(&self, source: RemoteSource) -> anyhow::Result<Option<Vec<Uuid>>> {
        self.remote_write(|tx| {
            let Some(machine) = fence(tx, source)? else { return Ok(None) };
            let (id, entry, generation) = (source.machine.to_string(), source.entry.to_string(), source.generation.to_string());
            tx.execute("UPDATE remote_tasks SET machine_name = ?2 WHERE machine_id = ?1 AND machine_name <> ?2", [&id, &machine.name])?;
            let mut changed = ids(
                tx,
                "UPDATE remote_tasks SET delivery = 'unsure', error = ?4
                  WHERE machine_id = ?1 AND delivery = 'sent' AND (entry <> ?2 OR generation IS NOT ?3) RETURNING id",
                [&id, &entry, &generation, LOST],
            )?;
            changed.extend(ids(
                tx,
                "UPDATE remote_actions SET state = 'failed', error = ?4
                  WHERE state = 'sent' AND (entry IS NOT ?2 OR generation IS NOT ?3) AND task_id IN (SELECT id FROM remote_tasks WHERE machine_id = ?1)
                  RETURNING task_id",
                [&id, &entry, &generation, LOST_ACTION],
            )?);
            // O que nunca saiu segue para a entrada nova.
            tx.execute("UPDATE remote_tasks SET entry = ?2 WHERE machine_id = ?1 AND delivery = 'waiting'", [&id, &entry])?;
            let same: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM remote_sync WHERE machine_id = ?1 AND entry = ?2 AND generation = ?3)",
                [&id, &entry, &generation],
                |r| r.get(0),
            )?;
            if !same {
                freeze_confirmed(tx, &id)?;
                tx.execute(
                    "INSERT INTO remote_sync (machine_id, entry, generation) VALUES (?1, ?2, ?3)
                     ON CONFLICT(machine_id) DO UPDATE SET entry = excluded.entry, generation = excluded.generation, cursor = NULL, floor = NULL, confirmed_at = NULL",
                    [&id, &entry, &generation],
                )?;
            }
            Ok(Some(changed))
        })
    }

    /// O próximo pedido para a máquina, marcado como enviado **antes** de sair. Um por tarefa de cada vez, na ordem. `skip`: as tarefas que
    /// falharam há pouco.
    pub(crate) fn remote_outgoing(&self, source: RemoteSource, skip: &HashSet<Uuid>) -> anyhow::Result<Option<RemoteOutgoing>> {
        self.remote_write(|tx| {
            if fence(tx, source)?.is_none() {
                return Ok(None);
            }
            let (machine, entry, generation) = (source.machine.to_string(), source.entry.to_string(), source.generation.to_string());
            let creates = ids(
                tx,
                "SELECT id FROM remote_tasks WHERE machine_id = ?1 AND entry = ?2 AND (delivery = 'waiting' OR (delivery = 'sent' AND generation = ?3)) ORDER BY pos",
                [&machine, &entry, &generation],
            )?;
            if let Some(id) = creates.into_iter().find(|id| !skip.contains(id)) {
                let spec: String = tx.query_row(
                    "UPDATE remote_tasks SET delivery = 'sent', generation = ?2 WHERE id = ?1 RETURNING spec",
                    [&id.to_string(), &generation],
                    |r| r.get(0),
                )?;
                return Ok(Some(RemoteOutgoing::Create { id, spec: serde_json::from_str(&spec)? }));
            }
            let mut stmt = tx.prepare(
                "SELECT a.id, a.task_id, t.remote_id, a.data FROM remote_actions a JOIN remote_tasks t ON t.id = a.task_id
                  WHERE t.machine_id = ?1 AND t.entry = ?2 AND t.generation = ?3 AND t.delivery = 'accepted' AND a.state IN ('waiting', 'sent')
                    AND NOT EXISTS (SELECT 1 FROM remote_actions b WHERE b.task_id = a.task_id AND b.pos < a.pos AND b.state IN ('waiting', 'sent'))
                  ORDER BY a.pos",
            )?;
            let mut rows = stmt.query([&machine, &entry, &generation])?;
            while let Some(row) = rows.next()? {
                let id = uuid(row.get(1)?);
                if skip.contains(&id) {
                    continue;
                }
                let (action_id, data): (String, String) = (row.get(0)?, row.get(3)?);
                tx.execute("UPDATE remote_actions SET state = 'sent', entry = ?2, generation = ?3 WHERE id = ?1", [&action_id, &entry, &generation])?;
                return Ok(Some(RemoteOutgoing::Act { id, task_id: uuid(row.get(2)?), action_id: uuid(action_id), action: serde_json::from_str(&data)? }));
            }
            Ok(None)
        })
    }

    /// A máquina criou a tarefa (ou já a tinha criado). `false`: a resposta não é mais para gravar.
    pub(crate) fn remote_accepted(&self, source: RemoteSource, id: Uuid, task_id: Uuid, task: Option<(&Task, Option<u64>)>, now: DateTime<Utc>) -> anyhow::Result<bool> {
        self.remote_write(|tx| {
            if fence(tx, source)?.is_none() {
                return Ok(false);
            }
            // Só o que esperava resposta: a sincronização pode ter chegado antes, com um estado mais novo.
            let Some(copy) = Copy::find(tx, id)?.filter(|copy| copy.delivery == RemoteDelivery::Sent) else { return Ok(false) };
            let now = stamp(now);
            if !accept(tx, source, id, task_id, &now)? {
                set_delivery(tx, id, RemoteDelivery::Rejected, Some("a máquina respondeu com a tarefa de outro pedido"))?;
                return Ok(true);
            }
            if let Some((task, rev)) = task {
                store_task(tx, source, &copy, task, rev, &now)?;
            }
            Ok(true)
        })
    }

    /// A máquina recusou o pedido, com o motivo. As ações que o esperavam não têm mais a quem ir.
    pub(crate) fn remote_rejected(&self, source: RemoteSource, id: Uuid, why: &str) -> anyhow::Result<bool> {
        self.remote_write(|tx| {
            if fence(tx, source)?.is_none() || Copy::find(tx, id)?.is_none_or(|copy| copy.delivery != RemoteDelivery::Sent) {
                return Ok(false);
            }
            set_delivery(tx, id, RemoteDelivery::Rejected, Some(why))?;
            tx.execute(
                "UPDATE remote_actions SET state = 'failed', error = ?2 WHERE task_id = ?1 AND state IN ('waiting', 'sent')",
                [&id.to_string(), &format!("a tarefa não foi confirmada pela máquina: {why}")],
            )?;
            Ok(true)
        })
    }

    /// Anota por que o envio ainda não deu certo, sem mudar o estado. `false`: nada mudou.
    pub(crate) fn remote_delayed(&self, source: RemoteSource, id: Uuid, why: &str) -> anyhow::Result<bool> {
        self.remote_write(|tx| {
            Ok(fence(tx, source)?.is_some()
                && tx.execute("UPDATE remote_tasks SET error = ?2 WHERE id = ?1 AND delivery = 'sent' AND error IS NOT ?2", [&id.to_string(), why])? > 0)
        })
    }

    /// A resposta a uma ação da fila.
    pub(crate) fn remote_settled(&self, source: RemoteSource, action_id: Uuid, outcome: &RemoteOutcome, now: DateTime<Utc>) -> anyhow::Result<RemoteChanges> {
        self.remote_write(|tx| {
            let mut changes = RemoteChanges::default();
            if fence(tx, source)?.is_none() {
                return Ok(changes);
            }
            let row: Option<(String, String)> = tx
                .query_row("SELECT task_id, data FROM remote_actions WHERE id = ?1 AND state = 'sent'", [action_id.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            let Some((id, data)) = row else { return Ok(changes) };
            let id = uuid(id);
            let Some(copy) = Copy::find(tx, id)? else { return Ok(changes) };
            let action: RemoteAction = serde_json::from_str(&data)?;
            match outcome {
                RemoteOutcome::Done { .. } | RemoteOutcome::Gone(_) if action == RemoteAction::Delete => {
                    delete_copy(tx, id)?;
                    changes.deleted.push(id);
                    return Ok(changes);
                }
                RemoteOutcome::Done { task_id, task, rev } => {
                    // O conteúdo sai; o resumo fica, para o mesmo pedido repetido não ir de novo.
                    tx.execute("UPDATE remote_actions SET state = 'done', data = NULL, error = NULL WHERE id = ?1", [action_id.to_string()])?;
                    if let Some(task) = task.as_ref().filter(|_| copy.remote_id == Some(*task_id)) {
                        store_task(tx, source, &copy, task, *rev, &stamp(now))?;
                    }
                }
                RemoteOutcome::Gone(why) | RemoteOutcome::Refused(why) => {
                    tx.execute("UPDATE remote_actions SET state = 'failed', error = ?2 WHERE id = ?1", [&action_id.to_string(), why])?;
                }
            }
            changes.updated.push(id);
            Ok(changes)
        })
    }

    /// O estado que veio na resposta de uma ação direta.
    pub(crate) fn remote_store_task(&self, source: RemoteSource, id: Uuid, task_id: Uuid, task: &Task, rev: Option<u64>, now: DateTime<Utc>) -> anyhow::Result<bool> {
        self.remote_write(|tx| {
            if fence(tx, source)?.is_none() {
                return Ok(false);
            }
            let Some(copy) = Copy::find(tx, id)?.filter(|copy| copy.remote_id == Some(task_id)) else { return Ok(false) };
            store_task(tx, source, &copy, task, rev, &stamp(now))?;
            Ok(true)
        })
    }

    // --------------------------------------------------------------------------- a cópia

    /// `None`: a ligação não vale mais.
    pub(crate) fn remote_cursor(&self, source: RemoteSource) -> anyhow::Result<Option<RemoteCursor>> {
        let conn = self.read();
        Ok(conn
            .query_row(
                "SELECT cursor, accepts FROM remote_sync WHERE machine_id = ?1 AND entry = ?2 AND generation = ?3",
                [source.machine.to_string(), source.entry.to_string(), source.generation.to_string()],
                |r| Ok(RemoteCursor { cursor: r.get(0)?, accepts: r.get(1)? }),
            )
            .optional()?)
    }

    /// Grava uma página de `tasks.sync` e o cursor dela. `None`: a ligação não vale mais, ou outra resposta já andou o cursor.
    pub(crate) fn remote_synced(&self, source: RemoteSource, page: &RemotePage, now: DateTime<Utc>) -> anyhow::Result<Option<RemoteChanges>> {
        self.remote_write(|tx| {
            if fence(tx, source)?.is_none() {
                return Ok(None);
            }
            let machine = source.machine.to_string();
            let (cursor, mut epoch, mut floor): (Option<String>, i64, Option<i64>) =
                tx.query_row("SELECT cursor, epoch, floor FROM remote_sync WHERE machine_id = ?1", [&machine], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            if cursor != page.asked.cursor {
                return Ok(None);
            }
            if page.reset || cursor.is_none() {
                epoch += 1;
                floor = Some(page.asked.accepts);
                tx.execute("UPDATE remote_sync SET epoch = ?2 WHERE machine_id = ?1", params![machine, epoch])?;
            }
            let now = stamp(now);
            let mut changes = RemoteChanges::default();
            for synced in &page.tasks {
                self::take(tx, source, synced, epoch, &now, &mut changes)?;
            }
            for task_id in &page.withheld {
                tx.execute("UPDATE remote_tasks SET epoch = ?3 WHERE machine_id = ?1 AND remote_id = ?2", params![machine, task_id.to_string(), epoch])?;
                // A confirmação dela para aqui: a sincronização seguinte já não fala da tarefa.
                changes.updated.extend(ids(
                    tx,
                    "UPDATE remote_tasks SET withheld = 1, confirmed_at = nullif(max(ifnull(confirmed_at, ''), ifnull(
                            (SELECT s.confirmed_at FROM remote_sync s WHERE s.machine_id = ?1 AND s.entry = remote_tasks.entry AND s.generation = remote_tasks.generation), '')), '')
                      WHERE machine_id = ?1 AND remote_id = ?2 AND delivery = 'accepted' AND NOT withheld RETURNING id",
                    [&machine, &task_id.to_string()],
                )?);
            }
            for id in &page.kept {
                tx.execute("UPDATE remote_tasks SET epoch = ?3 WHERE machine_id = ?1 AND ?2 IN (id, remote_id)", params![machine, id.to_string(), epoch])?;
            }
            if let Some(accepts) = floor.filter(|_| !page.more) {
                let missing = ids(
                    tx,
                    "SELECT id FROM remote_tasks WHERE machine_id = ?1 AND entry = ?2 AND generation = ?3 AND delivery = 'accepted' AND epoch < ?4 AND accept_no <= ?5",
                    params![machine, source.entry.to_string(), source.generation.to_string(), epoch, accepts],
                )?;
                for id in missing {
                    delete_copy(tx, id)?;
                    changes.deleted.push(id);
                }
                // As de outra entrada ou geração que a máquina não reconheceu: a fila delas não anda mais.
                changes.updated.extend(ids(
                    tx,
                    "UPDATE remote_actions SET state = 'failed', error = 'a máquina não reconhece mais esta tarefa'
                      WHERE state IN ('waiting', 'sent') AND task_id IN (SELECT id FROM remote_tasks WHERE machine_id = ?1 AND delivery = 'accepted'
                            AND (entry <> ?2 OR generation <> ?3) AND epoch < ?4) RETURNING task_id",
                    params![machine, source.entry.to_string(), source.generation.to_string(), epoch],
                )?);
                floor = None;
            }
            tx.execute(
                "UPDATE remote_sync SET cursor = ?2, floor = ?3, confirmed_at = CASE WHEN ?4 THEN confirmed_at ELSE ?5 END WHERE machine_id = ?1",
                params![machine, page.cursor, floor, page.more, now],
            )?;
            Ok(Some(changes))
        })
    }

    /// As conversas com eventos a copiar. Com `poll`, também as que podem ter andado sem aviso.
    pub(crate) fn remote_lagging(&self, source: RemoteSource, poll: bool) -> anyhow::Result<Vec<RemoteLag>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT id, remote_id, last_seq FROM remote_tasks WHERE machine_id = ?1 AND entry = ?2 AND generation = ?3 AND delivery = 'accepted'
                AND (last_seq < known_seq OR (?4 AND quiet = 0)) ORDER BY pos DESC",
        )?;
        let rows = stmt.query_map(params![source.machine.to_string(), source.entry.to_string(), source.generation.to_string(), poll], lag)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A tarefa daqui que é a `task_id` da máquina.
    pub(crate) fn remote_by_task(&self, source: RemoteSource, task_id: Uuid) -> anyhow::Result<Option<RemoteLag>> {
        let conn = self.read();
        Ok(conn
            .query_row(
                "SELECT t.id, t.remote_id, t.last_seq FROM remote_tasks t JOIN machines m ON m.id = t.machine_id
                  WHERE t.machine_id = ?1 AND t.entry = ?2 AND t.generation = ?3 AND t.delivery = 'accepted' AND t.remote_id = ?4
                    AND json_extract(m.data, '$.entry') = ?2",
                [source.machine.to_string(), source.entry.to_string(), source.generation.to_string(), task_id.to_string()],
                lag,
            )
            .optional()?)
    }

    /// Grava uma página de eventos pedida a partir de `lag.last_seq` e devolve os que são novos, com o id daqui. `None`: a ligação não vale mais,
    /// a conversa já andou por outra resposta, ou a máquina deixou de mostrar a tarefa. Um pulo no `seq`
    /// não é falha: o número do lote que a máquina não conseguiu gravar não volta a ser usado, e o que falta numa página não existe lá.
    pub(crate) fn remote_append(&self, source: RemoteSource, lag: RemoteLag, mut events: Vec<TaskEvent>, more: bool, poll: bool) -> anyhow::Result<Option<Vec<TaskEvent>>> {
        self.remote_write(|tx| {
            let Some(copy) = Copy::find(tx, lag.id)? else { return Ok(None) };
            if fence(tx, source)?.is_none_or(|m| !copy.current(Some(&m))) || copy.remote_id != Some(lag.task_id) || copy.last_seq as u64 != lag.last_seq || copy.withheld {
                return Ok(None);
            }
            events.retain(|event| event.seq > lag.last_seq && event.seq <= i64::MAX as u64);
            events.sort_by_key(|event| event.seq);
            events.dedup_by_key(|event| event.seq);
            let (id, mut bytes) = (lag.id.to_string(), 0);
            let mut insert = tx.prepare_cached("INSERT INTO remote_events (task_id, seq, data) VALUES (?1, ?2, ?3)")?;
            for event in &mut events {
                event.task_id = lag.id;
                let data = serde_json::to_string(event)?;
                bytes += data.len() as i64;
                insert.execute(params![id, event.seq as i64, data])?;
            }
            let last = events.last().map_or(copy.last_seq, |event| event.seq as i64);
            // Parada, uma consulta sem novidade basta: a próxima só vem com um aviso ou com a tarefa mudando.
            tx.execute(
                &format!(
                    "UPDATE remote_tasks SET last_seq = ?2, bytes = bytes + ?3, known_seq = CASE WHEN ?4 THEN max(known_seq, ?2) ELSE ?2 END,
                            quiet = ?5 AND ifnull(json_extract(task, '$.status') NOT IN {UNSETTLED}, 0) WHERE id = ?1"
                ),
                params![id, last, bytes, more, poll && !more && events.is_empty()],
            )?;
            Ok(Some(events))
        })
    }

    /// Guarda o catálogo. `Some(true)`: mudou. `None`: a ligação não vale mais.
    pub(crate) fn set_machine_catalog(&self, source: RemoteSource, catalog: &Catalog, now: DateTime<Utc>) -> anyhow::Result<Option<bool>> {
        self.remote_write(|tx| {
            if fence(tx, source)?.is_none() {
                return Ok(None);
            }
            let changed = catalog_of(tx, source.machine)?.is_none_or(|(before, _)| before != *catalog);
            let machine = source.machine.to_string();
            tx.execute(
                "INSERT INTO machine_catalogs (machine_id, data, fetched_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(machine_id) DO UPDATE SET data = excluded.data, fetched_at = excluded.fetched_at",
                [&machine, &serde_json::to_string(catalog)?, &stamp(now)],
            )?;
            // O nome fica com a tarefa: o projeto pode deixar de ser liberado, e a máquina, sair.
            if changed {
                for project in &catalog.projects {
                    tx.execute(
                        "UPDATE remote_tasks SET project_name = ?3 WHERE machine_id = ?1 AND json_extract(spec, '$.project_id') = ?2 AND project_name <> ?3",
                        [&machine, &project.id.to_string(), &project.name],
                    )?;
                }
            }
            Ok(Some(changed))
        })
    }

    /// Corta as conversas mais antigas de tarefas acabadas até a cópia caber em `limit` bytes. O estado e a resposta final ficam.
    pub(crate) fn remote_trim(&self, limit: u64) -> anyhow::Result<Vec<Uuid>> {
        let total = |conn: &Connection| conn.query_row("SELECT ifnull(SUM(bytes), 0) FROM remote_tasks", [], |r| r.get::<_, i64>(0));
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        if total(&self.read())? <= limit {
            return Ok(Vec::new());
        }
        self.remote_write(|tx| {
            let mut total = total(tx)?;
            let mut cut = Vec::new();
            let oldest = ids(
                tx,
                &format!(
                    "SELECT id FROM remote_tasks WHERE bytes > 0 AND last_seq >= known_seq AND json_extract(task, '$.status') NOT IN {UNSETTLED}
                      ORDER BY coalesce(json_extract(task, '$.finished_at'), created_at), pos"
                ),
                [],
            )?;
            for id in oldest {
                if total <= limit {
                    break;
                }
                // A última mensagem e o que vem depois dela: o fim do turno pode não repetir o texto.
                let removed = tx.execute(
                    "DELETE FROM remote_events WHERE task_id = ?1 AND seq < ifnull(
                         (SELECT MAX(seq) FROM remote_events WHERE task_id = ?1 AND json_extract(data, '$.type') = 'message'),
                         ifnull((SELECT MAX(seq) FROM remote_events WHERE task_id = ?1 AND json_extract(data, '$.type') = 'result'), ?2))",
                    params![id.to_string(), i64::MAX],
                )?;
                if removed == 0 {
                    continue;
                }
                let (before, after): (i64, i64) = tx.query_row(
                    "SELECT bytes, (SELECT ifnull(SUM(length(CAST(data AS BLOB))), 0) FROM remote_events WHERE task_id = ?1) FROM remote_tasks WHERE id = ?1",
                    [id.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                tx.execute("UPDATE remote_tasks SET bytes = ?2, trimmed = 1 WHERE id = ?1", params![id.to_string(), after])?;
                total -= before - after;
                cut.push(id);
            }
            Ok(cut)
        })
    }
}

/// A quem perguntar agora sobre a tarefa, e o id dela lá.
fn target(copy: &Copy, machine: Option<Machine>) -> Result<(RemoteSource, Uuid), RemoteRefusal> {
    match (machine, copy.remote_id) {
        _ if copy.delivery != RemoteDelivery::Accepted => Err(RemoteRefusal::NotAccepted),
        (Some(m), Some(task_id)) if copy.current(Some(&m)) => Ok((RemoteSource { machine: m.id, entry: m.entry, generation: m.generation }, task_id)),
        _ => Err(RemoteRefusal::Detached),
    }
}

fn lag(r: &Row<'_>) -> rusqlite::Result<RemoteLag> {
    Ok(RemoteLag { id: uuid(r.get(0)?), task_id: uuid(r.get(1)?), last_seq: r.get::<_, i64>(2)? as u64 })
}

/// Uma tarefa da sincronização. A que este central não pediu, ou que não bate com o que ele sabe, é ignorada.
fn take(tx: &Transaction<'_>, source: RemoteSource, synced: &RemoteSynced, epoch: i64, now: &str, changes: &mut RemoteChanges) -> anyhow::Result<()> {
    let id = synced.client_ref;
    let Some(copy) = Copy::find(tx, id)?.filter(|copy| copy.machine == source.machine) else { return Ok(()) };
    if copy.remote_id.is_some_and(|known| known != synced.task_id) {
        return Ok(());
    }
    let accepted = copy.delivery == RemoteDelivery::Accepted;
    let Some(task) = &synced.task else {
        // A que ainda espera resposta ouve da própria máquina que a tarefa foi apagada.
        if accepted {
            delete_copy(tx, id)?;
            changes.deleted.push(id);
        }
        return Ok(());
    };
    match copy.delivery {
        RemoteDelivery::Accepted => {}
        // A prova de que o pedido chegou: a resposta se perdeu, ou este banco voltou de um backup.
        // A recusada também: ela foi aceita antes, e a repetição é que encontrou o projeto fechado.
        RemoteDelivery::Waiting | RemoteDelivery::Sent | RemoteDelivery::Unsure | RemoteDelivery::Rejected => {
            if !accept(tx, source, id, synced.task_id, now)? {
                return Ok(());
            }
        }
        // O usuário já encerrou o assunto.
        RemoteDelivery::Cancelled => return Ok(()),
    }
    let detached = copy.detached(machine_of(tx, source.machine)?.as_ref());
    if accepted && !newer(&copy, source, synced.rev) {
        // Pedida antes de uma resposta que já entrou: a tarefa existe, e a próxima página traz o estado dela.
        tx.execute("UPDATE remote_tasks SET entry = ?2, epoch = ?3, withheld = 0 WHERE id = ?1", params![id.to_string(), source.entry.to_string(), epoch])?;
        if detached || copy.withheld {
            changes.updated.push(id);
        }
        return Ok(());
    }
    let last_seq = i64::try_from(synced.last_seq).unwrap_or(i64::MAX);
    // O histórico de lá é outro (um backup restaurado): a conversa copiada é refeita.
    if accepted && (copy.generation != Some(source.generation) || last_seq < copy.last_seq) {
        tx.execute("DELETE FROM remote_events WHERE task_id = ?1", [id.to_string()])?;
        tx.execute("UPDATE remote_tasks SET last_seq = 0, bytes = 0, trimmed = 0 WHERE id = ?1", [id.to_string()])?;
    }
    let data = serde_json::to_string(task)?;
    let changed = !accepted || detached || copy.withheld || copy.task.as_ref() != Some(&data);
    tx.execute(
        "UPDATE remote_tasks SET entry = ?2, generation = ?3, epoch = ?4, known_seq = ?5, quiet = 0, task = ?6, confirmed_at = ?7, rev = ?8, withheld = 0 WHERE id = ?1",
        params![id.to_string(), source.entry.to_string(), source.generation.to_string(), epoch, last_seq, data, now, stored_rev(synced.rev)],
    )?;
    if changed {
        changes.updated.push(id);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
