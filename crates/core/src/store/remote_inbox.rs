//! O que esta máquina guarda do central dela (ADR 0126): o que cada projeto libera, as tarefas que ele pediu e as ações que já fez nelas.
//!
//! - **A referência nasce com a tarefa.** A linha de `remote_inbox` entra na transação que grava a tarefa ([`Store::start_turn`]): não há
//!   tarefa sem referência nem referência sem tarefa. Apagada a tarefa, a linha fica como lápide, com as referências das ações dela: o pedido
//!   repetido não a recria, e a mesma referência com outro corpo ou noutra tarefa continua sendo conflito.
//! - **O dono é [`Central::owner`]**, o id do central e o certificado dele, e não só o id que ele informa.
//! - **`rev` é a ordem das mudanças.** Cada gravação da tarefa (`upsert_task`) e cada evento da conversa passam a linha para o fim da fila, na
//!   mesma transação. É o cursor de `tasks.sync`: nada do que se vê na tarefa muda sem ele andar, também com a ligação caída.
//! - **A liberação vale na transação do turno** ([`denied`]): nenhum turno de uma tarefa do central começa depois de ela sair, e nenhum com uma
//!   mensagem dele começa sem a permissão de conversar.
//! - **Uma ação que abre ou enfileira uma mensagem é gravada junto com a mensagem** ([`record_action`]). As outras se marcam antes
//!   ([`Store::begin_inbox_action`]) e depois ([`Store::finish_inbox_action`]).

use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::{Store, json_row};
use crate::machines::Central;
use crate::model::{Autonomy, Task, TaskEvent, TaskStatus};
use crate::remote::{ProjectGrant, RemotePermission};

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS machine_grants (
             project_id TEXT PRIMARY KEY,
             central    TEXT NOT NULL,
             data       TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS remote_inbox (
             central    TEXT NOT NULL,
             client_ref TEXT NOT NULL,
             hash       TEXT NOT NULL,
             task_id    TEXT NOT NULL UNIQUE,
             project_id TEXT NOT NULL,
             rev        INTEGER NOT NULL,
             deleted    INTEGER NOT NULL DEFAULT 0,
             PRIMARY KEY (central, client_ref)
         );
         CREATE UNIQUE INDEX IF NOT EXISTS remote_inbox_rev ON remote_inbox(rev);
         CREATE TABLE IF NOT EXISTS remote_inbox_actions (
             central   TEXT NOT NULL,
             action_id TEXT NOT NULL,
             task_id   TEXT NOT NULL,
             hash      TEXT NOT NULL,
             turn      INTEGER NOT NULL,
             done      INTEGER NOT NULL,
             PRIMARY KEY (central, action_id)
         );
         CREATE INDEX IF NOT EXISTS remote_inbox_actions_task ON remote_inbox_actions(task_id);",
    )?;
    Ok(())
}

/// O pedido de um central que uma tarefa nova atende.
#[derive(Debug, Clone, PartialEq)]
pub struct InboxRequest {
    pub(crate) central: Uuid,
    pub(crate) client_ref: Uuid,
    /// Resumo do corpo do pedido.
    pub(crate) hash: String,
    pub(crate) project: Uuid,
    pub(crate) title: Option<String>,
}

/// A ação de um central que uma mensagem cumpre.
#[derive(Debug, Clone, PartialEq)]
pub struct InboxAction {
    pub(crate) central: Uuid,
    pub(crate) id: Uuid,
    pub(crate) task: Uuid,
    pub(crate) hash: String,
}

/// O turno foi recusado porque o projeto não está mais liberado para o central que pediu a tarefa.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub(crate) struct TurnDenied(pub String);

/// Como termina toda recusa de [`denied`].
const SHARES: &str = "(veja `av machine shares`)";

/// O último turno de `task` nem abriu a CLI, porque a liberação saiu antes: não é uma falha do trabalho.
pub(crate) fn refused_turn(task: &Task) -> bool {
    // A mensagem recusada voltou para a fila: sem nenhuma do central nela, o texto é do próprio trabalho.
    task.status == TaskStatus::Failed && task.queue.iter().any(|q| q.remote) && task.summary.as_deref().is_some_and(|summary| summary.ends_with(SHARES))
}

/// Uma linha de `remote_inbox`.
#[derive(Debug, Clone)]
pub(crate) struct InboxRow {
    pub rev: u64,
    pub client_ref: Uuid,
    pub hash: String,
    pub task_id: Uuid,
    pub project: Uuid,
    pub deleted: bool,
}

/// Uma linha com o que `tasks.sync` conta dela.
#[derive(Debug)]
pub(crate) struct InboxEntry {
    pub row: InboxRow,
    pub shared: bool,
    pub task: Option<Task>,
    pub last_seq: u64,
}

/// Uma ação já começada ou já feita.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ActionRow {
    pub hash: String,
    /// O turno da tarefa quando ela começou.
    pub turn: u32,
    pub done: bool,
}

const COLUMNS: &str = "i.rev, i.client_ref, i.hash, i.task_id, i.project_id, i.deleted";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<InboxRow> {
    let uuid = |i: usize| r.get::<_, String>(i).map(|s| s.parse().unwrap_or_default());
    Ok(InboxRow { rev: r.get::<_, i64>(0)? as u64, client_ref: uuid(1)?, hash: r.get(2)?, task_id: uuid(3)?, project: uuid(4)?, deleted: r.get(5)? })
}

/// A tarefa mudou. Sem efeito na que nenhum central pediu.
pub(super) fn touch(conn: &Connection, task: Uuid) -> anyhow::Result<()> {
    conn.prepare_cached("UPDATE remote_inbox SET rev = (SELECT MAX(rev) + 1 FROM remote_inbox) WHERE task_id = ?1")?.execute([task.to_string()])?;
    Ok(())
}

pub(super) fn task_deleted(conn: &Connection, task: Uuid) -> anyhow::Result<()> {
    conn.execute("UPDATE remote_inbox SET deleted = 1 WHERE task_id = ?1", [task.to_string()])?;
    touch(conn, task)
}

/// Grava a referência de uma tarefa que nasce agora. A mesma referência outra vez é erro, e a tarefa não nasce.
pub(super) fn insert(conn: &Connection, request: &InboxRequest, task: Uuid) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO remote_inbox (central, client_ref, hash, task_id, project_id, rev)
         VALUES (?1, ?2, ?3, ?4, ?5, (SELECT IFNULL(MAX(rev), 0) + 1 FROM remote_inbox))",
        params![request.central.to_string(), request.client_ref.to_string(), request.hash, task.to_string(), request.project.to_string()],
    )?;
    Ok(())
}

/// A ação está feita. Chamado na transação do efeito dela.
pub(super) fn record_action(conn: &Connection, action: &InboxAction, turn: u32) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO remote_inbox_actions (central, action_id, task_id, hash, turn, done) VALUES (?1, ?2, ?3, ?4, ?5, 1)",
        params![action.central.to_string(), action.id.to_string(), action.task.to_string(), action.hash, turn],
    )?;
    Ok(())
}

fn grant(conn: &Connection, central: Uuid, project: Uuid) -> anyhow::Result<Option<ProjectGrant>> {
    json_row(conn, "SELECT data FROM machine_grants WHERE project_id = ?1 AND central = ?2", [project.to_string(), central.to_string()])
}

/// Por que um turno de `task` não pode começar agora. Vale para a tarefa que o central pediu e para tudo o que ela delegou. `None`: pode, ou
/// ninguém de fora a pediu. `message`: o turno leva uma mensagem do central, que precisa da permissão de conversar.
pub(super) fn denied(conn: &Connection, task: &Task, message: bool) -> anyhow::Result<Option<String>> {
    let origin = conn
        .prepare_cached("SELECT central, project_id FROM remote_inbox WHERE task_id = ?1")?
        .query_row([task.root().to_string()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .optional()?;
    let Some((central, project)) = origin else { return Ok(None) };
    Ok(match grant(conn, central.parse()?, project.parse()?)? {
        None => Some(format!("o projeto não está mais liberado para o central que pediu esta tarefa {SHARES}")),
        Some(grant) if task.spec.autonomy == Autonomy::Full && !grant.full => {
            Some(format!("este projeto não aceita mais tarefas do central em acesso total {SHARES}"))
        }
        Some(grant) if message && !grant.permissions.contains(&RemotePermission::Talk) => {
            Some(format!("o projeto não libera mais as mensagens do central {SHARES}"))
        }
        Some(_) => None,
    })
}

/// O que `tasks.sync` e as respostas contam de uma linha, com a tarefa, a liberação e o `rev` do mesmo instante. Lido por [`entry`].
fn entries(filter: &str) -> String {
    format!(
        "SELECT {COLUMNS}, g.project_id IS NOT NULL, t.data, (SELECT IFNULL(MAX(seq), 0) FROM events WHERE task_id = i.task_id)
         FROM remote_inbox i
         LEFT JOIN tasks t ON t.id = i.task_id
         LEFT JOIN machine_grants g ON g.project_id = i.project_id AND g.central = i.central
         WHERE i.central = ?1 AND {filter}"
    )
}

fn entry(r: &rusqlite::Row<'_>) -> anyhow::Result<InboxEntry> {
    let task = r.get::<_, Option<String>>(7)?.map(|data| serde_json::from_str(&data)).transpose()?;
    Ok(InboxEntry { row: row(r)?, shared: r.get(6)?, task, last_seq: r.get::<_, i64>(8)? as u64 })
}

/// Tira as liberações que não são de `keep` e avisa as tarefas delas, para o próximo `tasks.sync` as contar.
pub(super) fn drop_grants(conn: &Connection, keep: Option<Uuid>) -> anyhow::Result<()> {
    let keep = keep.map(|id| id.to_string());
    let projects: Vec<String> = conn
        .prepare("SELECT project_id FROM machine_grants WHERE central IS NOT ?1")?
        .query_map([&keep], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    conn.execute("DELETE FROM machine_grants WHERE central IS NOT ?1", [&keep])?;
    projects.iter().try_for_each(|project| touch_project(conn, project))
}

pub(super) fn project_deleted(conn: &Connection, project: Uuid) -> anyhow::Result<()> {
    let project = project.to_string();
    conn.execute("DELETE FROM machine_grants WHERE project_id = ?1", [&project])?;
    touch_project(conn, &project)
}

fn touch_project(conn: &Connection, project: &str) -> anyhow::Result<()> {
    let tasks: Vec<String> =
        conn.prepare("SELECT task_id FROM remote_inbox WHERE project_id = ?1 ORDER BY rev")?.query_map([project], |r| r.get(0))?.collect::<Result<_, _>>()?;
    // Uma a uma: duas linhas com o mesmo `rev` se perderiam entre duas páginas.
    tasks.iter().try_for_each(|task| touch(conn, task.parse()?))
}

impl Store {
    pub(crate) fn machine_grants(&self) -> anyhow::Result<Vec<ProjectGrant>> {
        super::json_rows(&self.read(), "SELECT data FROM machine_grants ORDER BY rowid", [])
    }

    pub(crate) fn machine_grant(&self, central: Uuid, project: Uuid) -> anyhow::Result<Option<ProjectGrant>> {
        grant(&self.read(), central, project)
    }

    /// Libera o projeto para o central de agora. `false`: esta máquina não está em nenhum.
    pub(crate) fn set_machine_grant(&self, grant: &ProjectGrant) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let central: Option<Central> = json_row(&tx, "SELECT data FROM settings WHERE key = ?1", [super::machines::CENTRAL])?;
        let Some(central) = central else { return Ok(false) };
        tx.execute(
            "INSERT INTO machine_grants (project_id, central, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(project_id) DO UPDATE SET central = excluded.central, data = excluded.data",
            params![grant.project_id.to_string(), central.owner().to_string(), serde_json::to_string(grant)?],
        )?;
        touch_project(&tx, &grant.project_id.to_string())?;
        tx.commit()?;
        Ok(true)
    }

    pub(crate) fn remove_machine_grant(&self, project: Uuid) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let removed = tx.execute("DELETE FROM machine_grants WHERE project_id = ?1", [project.to_string()])? > 0;
        touch_project(&tx, &project.to_string())?;
        tx.commit()?;
        Ok(removed)
    }

    /// [`denied`], fora da transação do turno.
    pub(crate) fn turn_denied(&self, task: &Task, message: bool) -> anyhow::Result<Option<String>> {
        denied(&self.read(), task, message)
    }

    /// As tarefas que o central de agora pediu em `project` e que têm mensagem dele na fila.
    pub(crate) fn inbox_queued(&self, project: Uuid) -> anyhow::Result<Vec<Uuid>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT i.task_id FROM remote_inbox i
             JOIN machine_grants g ON g.project_id = i.project_id AND g.central = i.central
             JOIN tasks t ON t.id = i.task_id
             WHERE i.project_id = ?1 AND EXISTS (SELECT 1 FROM json_each(t.data, '$.queue') WHERE json_extract(value, '$.remote'))
             ORDER BY i.rowid",
        )?;
        let ids = stmt.query_map([project.to_string()], |r| r.get::<_, String>(0))?;
        ids.map(|id| Ok(id?.parse()?)).collect()
    }

    pub(crate) fn inbox_by_ref(&self, central: Uuid, client_ref: Uuid) -> anyhow::Result<Option<InboxRow>> {
        let sql = format!("SELECT {COLUMNS} FROM remote_inbox i WHERE i.central = ?1 AND i.client_ref = ?2");
        Ok(self.read().query_row(&sql, [central.to_string(), client_ref.to_string()], row).optional()?)
    }

    /// A tarefa `task`, se foi `central` que a pediu.
    pub(crate) fn inbox_by_task(&self, central: Uuid, task: Uuid) -> anyhow::Result<Option<InboxRow>> {
        let sql = format!("SELECT {COLUMNS} FROM remote_inbox i WHERE i.task_id = ?1 AND i.central = ?2");
        Ok(self.read().query_row(&sql, [task.to_string(), central.to_string()], row).optional()?)
    }

    /// [`Store::inbox_by_task`], com a tarefa como está agora.
    pub(crate) fn inbox_entry(&self, central: Uuid, task: Uuid) -> anyhow::Result<Option<InboxEntry>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&entries("i.task_id = ?2"))?;
        let mut rows = stmt.query([central.to_string(), task.to_string()])?;
        rows.next()?.map(entry).transpose()
    }

    /// O maior `rev` já dado.
    pub(crate) fn inbox_rev(&self) -> anyhow::Result<u64> {
        Ok(self.read().query_row("SELECT IFNULL(MAX(rev), 0) FROM remote_inbox", [], |r| r.get::<_, i64>(0))? as u64)
    }

    /// As tarefas de `central` que mudaram depois de `after`, na ordem, cada uma como está agora. Uma consulta só: o `rev` e a tarefa são do
    /// mesmo instante. `keep` recebe cada uma e diz se ainda cabe outra.
    pub(crate) fn inbox_after(&self, central: Uuid, after: u64, mut keep: impl FnMut(InboxEntry) -> bool) -> anyhow::Result<()> {
        let conn = self.read();
        let mut stmt = conn.prepare(&entries("i.rev > ?2 ORDER BY i.rev"))?;
        let mut rows = stmt.query(params![central.to_string(), after as i64])?;
        while let Some(r) = rows.next()? {
            if !keep(entry(r)?) {
                break;
            }
        }
        Ok(())
    }

    /// Os eventos depois de `after`, em ordem, até somarem `budget` bytes. Vem sempre pelo menos um, se houver; o `bool` diz se há mais.
    pub(crate) fn events_within(&self, task: Uuid, after: u64, budget: usize) -> anyhow::Result<(Vec<TaskEvent>, bool)> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached("SELECT data FROM events WHERE task_id = ?1 AND seq > ?2 ORDER BY seq")?;
        let mut rows = stmt.query(params![task.to_string(), i64::try_from(after).unwrap_or(i64::MAX)])?;
        let (mut events, mut bytes) = (Vec::new(), 0);
        while let Some(r) = rows.next()? {
            let data: String = r.get(0)?;
            bytes += data.len() + 1;
            if !events.is_empty() && bytes > budget {
                return Ok((events, true));
            }
            events.push(serde_json::from_str(&data)?);
        }
        Ok((events, false))
    }

    pub(crate) fn inbox_action(&self, central: Uuid, id: Uuid) -> anyhow::Result<Option<ActionRow>> {
        Ok(self
            .read()
            .query_row(
                "SELECT hash, turn, done FROM remote_inbox_actions WHERE central = ?1 AND action_id = ?2",
                [central.to_string(), id.to_string()],
                |r| Ok(ActionRow { hash: r.get(0)?, turn: r.get(1)?, done: r.get(2)? }),
            )
            .optional()?)
    }

    /// Marca que a ação vai começar: se o daemon cair no meio, a repetição sabe disso.
    pub(crate) fn begin_inbox_action(&self, action: &InboxAction, turn: u32) -> anyhow::Result<()> {
        self.conn().execute(
            "INSERT OR IGNORE INTO remote_inbox_actions (central, action_id, task_id, hash, turn, done) VALUES (?1, ?2, ?3, ?4, ?5, 0)",
            params![action.central.to_string(), action.id.to_string(), action.task.to_string(), action.hash, turn],
        )?;
        Ok(())
    }

    /// `done`: a ação foi feita. Senão ela foi recusada, e a mesma referência pode tentar de novo.
    pub(crate) fn finish_inbox_action(&self, action: &InboxAction, done: bool) -> anyhow::Result<()> {
        let sql = if done {
            "UPDATE remote_inbox_actions SET done = 1 WHERE central = ?1 AND action_id = ?2"
        } else {
            "DELETE FROM remote_inbox_actions WHERE central = ?1 AND action_id = ?2 AND done = 0"
        };
        self.conn().execute(sql, [action.central.to_string(), action.id.to_string()])?;
        Ok(())
    }
}
