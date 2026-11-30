//! Entregas de subtarefas (ADR 0022): a tabela `task_deliveries` e as transições dela.
//!
//! - **Nunca há filha sem entrega:** a linha nasce na transação que grava o turno invocado ([`Store::start_turn`]).
//! - **Assentar e reabrir a filha** muda a linha dentro do `upsert_task` ([`task_saved`]), o único lugar que
//!   grava uma tarefa.
//! - **O estado do pai** sai das entregas abertas dele ([`turn_state`]). Quem fecha ou retém uma entrega segura
//!   `Inner.claims` do pai, então o estado calculado e o gravado não se separam.

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, params};
use uuid::Uuid;

use super::{Store, UNSETTLED, keep_user_fields, upsert_task, utc};
use crate::model::{Delivery, DeliveryState, EventKind, Task, TaskEvent, TaskStatus};

/// Motivo de reter por o pai ter falhado. Só esta volta sozinha, no fim do próximo turno bom dele.
pub(crate) const PARENT_FAILED: &str = "quem delegou terminou com falha; o próximo turno dele que acabar bem entrega";
/// Abertas com a CLI do pai fechada. `sending` só existe com um turno aberto.
const WAITING: &str = "('pending', 'ready', 'held')";
/// Todas as abertas.
const OPEN: &str = "('pending', 'ready', 'sending', 'held')";

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "DROP TABLE IF EXISTS task_notices;
         CREATE TABLE IF NOT EXISTS task_deliveries (
             id         TEXT PRIMARY KEY,
             parent     TEXT NOT NULL,
             child      TEXT NOT NULL,
             child_turn INTEGER NOT NULL,
             state      TEXT NOT NULL,
             reason     TEXT,
             sent_turn  INTEGER,
             created_at TEXT NOT NULL,
             updated_at TEXT NOT NULL,
             cancelled_by_user INTEGER NOT NULL DEFAULT 0,
             UNIQUE (parent, child, child_turn)
         );
         CREATE INDEX IF NOT EXISTS task_deliveries_child ON task_deliveries(child);
         CREATE INDEX IF NOT EXISTS task_deliveries_state ON task_deliveries(state);
         -- O fim (turno) de cada tarefa que `wait`, `result` ou uma entrega já mostrou a quem a delegou.
         CREATE TABLE IF NOT EXISTS task_reads (
             reader TEXT NOT NULL,
             child  TEXT NOT NULL,
             turn   INTEGER NOT NULL,
             PRIMARY KEY (reader, child)
         );
         CREATE INDEX IF NOT EXISTS task_reads_child ON task_reads(child);",
    )?;
    // Bancos dos primeiros builds com a tabela.
    let has: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('task_deliveries') WHERE name = 'cancelled_by_user'",
        [],
        |r| r.get(0),
    )?;
    if !has {
        conn.execute_batch("ALTER TABLE task_deliveries ADD COLUMN cancelled_by_user INTEGER NOT NULL DEFAULT 0;")?;
    }
    Ok(())
}

/// O que o começo de um turno grava junto com a tarefa.
#[derive(Debug, Default)]
pub(crate) struct TurnStart {
    /// A tarefa que invocou este turno por `delegate` ou `send`: recebe o resultado.
    pub invoked_by: Option<Uuid>,
    /// Entregas que o turno leva à tarefa.
    pub deliveries: Vec<Uuid>,
    /// Espera vaga na fila de subtarefas. Os turnos de entrega e os do usuário não esperam.
    pub gated: bool,
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn delivery(row: &Row<'_>) -> rusqlite::Result<Delivery> {
    let uuid = |i: usize| row.get::<_, String>(i).map(|s| s.parse().unwrap_or_default());
    let state: String = row.get(4)?;
    Ok(Delivery {
        id: uuid(0)?,
        parent: uuid(1)?,
        child: uuid(2)?,
        child_turn: row.get(3)?,
        state: serde_json::from_value(state.into()).unwrap_or(DeliveryState::Dropped),
        reason: row.get(5)?,
        sent_turn: row.get(6)?,
        created_at: utc(row.get(7)?).unwrap_or_default(),
        updated_at: utc(row.get(8)?).unwrap_or_default(),
        cancelled_by_user: row.get(9)?,
    })
}

const COLUMNS: &str = "d.id, d.parent, d.child, d.child_turn, d.state, d.reason, d.sent_turn, d.created_at, d.updated_at, d.cancelled_by_user";

/// A filha assentou: o que esperava por ela fica pronto. Voltou a trabalhar (mensagem do usuário) antes de
/// sair: a mesma entrega espera de novo.
pub(super) fn task_saved(conn: &Connection, task: &Task) -> anyhow::Result<()> {
    let (from, to) = if task.status.is_settled() { ("pending", "ready") } else { ("ready", "pending") };
    conn.prepare_cached("UPDATE task_deliveries SET state = ?1, updated_at = ?2 WHERE child = ?3 AND state = ?4")?
        .execute(params![to, now(), task.id.to_string(), from])?;
    Ok(())
}

pub(super) fn task_deleted(conn: &Connection, id: Uuid) -> anyhow::Result<()> {
    let id = id.to_string();
    conn.execute("DELETE FROM task_deliveries WHERE parent = ?1", [&id])?;
    conn.execute(
        "UPDATE task_deliveries SET state = CASE state WHEN 'held' THEN 'held' ELSE 'ready' END,
             reason = CASE state WHEN 'held' THEN reason ELSE 'apagada' END, updated_at = ?2
         WHERE child = ?1 AND state IN ('pending', 'ready', 'held')",
        params![id, now()],
    )?;
    conn.execute("DELETE FROM task_reads WHERE child = ?1 OR reader = ?1", [&id])?;
    Ok(())
}

/// O estado da tarefa com a CLI fechada, vindo de um turno que acabou em `status`.
fn turn_state(conn: &Connection, task: &Task, status: TaskStatus) -> anyhow::Result<TaskStatus> {
    if matches!(status, TaskStatus::Failed | TaskStatus::Cancelled) {
        return Ok(status);
    }
    let (open, held): (bool, bool) = conn.query_row(
        &format!(
            "SELECT COUNT(*) > 0, TOTAL(state = 'held' AND reason IS NOT ?2) > 0
             FROM task_deliveries WHERE parent = ?1 AND state IN {WAITING}"
        ),
        params![task.id.to_string(), PARENT_FAILED],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(match (held, open) {
        (true, _) => TaskStatus::Blocked,
        (_, true) => TaskStatus::Waiting,
        _ => task.settled_as(TaskStatus::Completed),
    })
}

impl Store {
    /// Grava o começo de um turno e, na mesma transação, as entregas que ele cria ou leva.
    pub(crate) fn start_turn(&self, task: &mut Task, start: &TurnStart) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        keep_user_fields(&tx, task)?;
        upsert_task(&tx, task)?;
        // Um turno novo: o cancelamento do anterior não é o fim deste.
        tx.execute(
            &format!("UPDATE task_deliveries SET cancelled_by_user = 0 WHERE child = ?1 AND cancelled_by_user AND state IN {WAITING}"),
            [task.id.to_string()],
        )?;
        if let Some(parent) = start.invoked_by {
            // Outra instrução de quem já esperava: quem responde agora é o turno novo.
            tx.execute(
                &format!(
                    "UPDATE task_deliveries SET state = 'dropped', reason = 'substituída por uma instrução nova', updated_at = ?3
                     WHERE parent = ?1 AND child = ?2 AND state IN {WAITING}"
                ),
                params![parent.to_string(), task.id.to_string(), now()],
            )?;
            tx.execute(
                "INSERT INTO task_deliveries (id, parent, child, child_turn, state, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'pending', ?5, ?5)",
                params![Uuid::new_v4().to_string(), parent.to_string(), task.id.to_string(), task.turns, now()],
            )?;
        }
        for id in &start.deliveries {
            tx.execute(
                "UPDATE task_deliveries SET state = 'sending', sent_turn = ?2, updated_at = ?3 WHERE id = ?1",
                params![id.to_string(), task.turns, now()],
            )?;
        }
        if !start.deliveries.is_empty() {
            // O turno de entrega é o mesmo ciclo de trabalho: a declaração do anterior continua valendo.
            tx.execute(
                "UPDATE work_declarations SET turn = ?2 WHERE execution_id = ?1 AND turn = ?2 - 1",
                params![task.id.to_string(), task.turns],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// O estado que [`Store::close_turn`] vai gravar. Com `claims` da tarefa seguro, os dois não divergem.
    pub(crate) fn turn_state(&self, task: &Task, status: TaskStatus) -> anyhow::Result<TaskStatus> {
        turn_state(&self.read(), task, status)
    }

    /// Fecha um turno: acerta as entregas que ele levou, calcula o estado e grava, tudo numa transação. Com
    /// `seq`, o evento de estado entra junto.
    pub(crate) fn close_turn(&self, task: &mut Task, status: TaskStatus, seq: Option<u64>) -> anyhow::Result<Option<TaskEvent>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let id = task.id.to_string();
        match status {
            // A CLI não chegou a confirmar: volta para a fila, e o pai que falhou a retém.
            TaskStatus::Failed => tx.execute(
                "UPDATE task_deliveries SET state = 'ready', updated_at = ?2 WHERE parent = ?1 AND state = 'sending'",
                params![id, now()],
            )?,
            TaskStatus::Cancelled => drop_open(&tx, task.id, CANCELLED)?,
            _ => {
                // Saiu bem sem escrever nada: confirmou, ou o mesmo turno se repetiria sem fim.
                confirm(&tx, task.id)?;
                release(&tx, task.id, true)?
            }
        };
        keep_user_fields(&tx, task)?;
        task.status = turn_state(&tx, task, status)?;
        let event = seq.map(|seq| TaskEvent { task_id: task.id, seq, ts: Utc::now(), kind: EventKind::Status { status: task.status } });
        if let Some(event) = &event {
            super::insert_event(&tx, event)?;
        }
        upsert_task(&tx, task)?;
        tx.commit()?;
        Ok(event)
    }

    /// Todas as entregas para `parent`, da mais antiga à mais nova.
    pub fn deliveries(&self, parent: Uuid) -> anyhow::Result<Vec<Delivery>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM task_deliveries d WHERE d.parent = ?1 ORDER BY d.created_at, d.rowid"
        ))?;
        Ok(stmt.query_map([parent.to_string()], delivery)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Os eventos de entrega do log e as linhas das entregas de uma árvore.
    pub(crate) fn delivery_log(&self, tree: &[Task]) -> anyhow::Result<(Vec<TaskEvent>, Vec<Delivery>)> {
        let conn = self.read();
        let ids = serde_json::to_string(&tree.iter().map(|t| t.id).collect::<Vec<_>>())?;
        let parents = "SELECT value FROM json_each(?1)";
        let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM task_deliveries d WHERE d.parent IN ({parents})"))?;
        let deliveries = stmt.query_map([&ids], delivery)?.collect::<rusqlite::Result<Vec<_>>>()?;
        // O `LIKE` só evita ler o log inteiro: quem decide é o tipo do evento.
        let mut stmt = conn.prepare(&format!(
            "SELECT e.data FROM events e
             WHERE e.task_id IN (SELECT DISTINCT d.parent FROM task_deliveries d WHERE d.parent IN ({parents}))
               AND e.data LIKE '%\"type\":\"delivery\"%' ORDER BY e.task_id, e.seq"
        ))?;
        let rows = stmt.query_map([&ids], |r| r.get::<_, String>(0))?;
        let mut events: Vec<TaskEvent> = rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect::<anyhow::Result<_>>()?;
        events.retain(|e| matches!(e.kind, EventKind::Delivery { .. }));
        Ok((events, deliveries))
    }

    /// As prontas para `parent`, com a filha (`None`: apagada).
    pub(crate) fn ready_deliveries(&self, parent: Uuid, limit: usize) -> anyhow::Result<Vec<(Delivery, Option<Task>)>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS}, t.data FROM task_deliveries d LEFT JOIN tasks t ON t.id = d.child
             WHERE d.parent = ?1 AND d.state = 'ready' ORDER BY d.updated_at, d.rowid LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![parent.to_string(), limit as i64], |r| Ok((delivery(r)?, r.get::<_, Option<String>>(10)?)))?;
        rows.map(|row| {
            let (delivery, data) = row?;
            Ok((delivery, data.map(|d| serde_json::from_str(&d)).transpose()?))
        })
        .collect()
    }

    /// A CLI abriu: o que este turno leva está entregue, e o fim dessas filhas, visto.
    pub(crate) fn confirm_deliveries(&self, parent: Uuid) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        confirm(&tx, parent)?;
        tx.commit()?;
        Ok(())
    }

    /// Não deu para abrir o turno: retém tudo o que estava pronto.
    pub(crate) fn hold_ready(&self, parent: Uuid, reason: &str) -> anyhow::Result<()> {
        self.conn().execute(
            "UPDATE task_deliveries SET state = 'held', reason = ?2, updated_at = ?3 WHERE parent = ?1 AND state = 'ready'",
            params![parent.to_string(), reason, now()],
        )?;
        Ok(())
    }

    /// Solta o que estava retido.
    pub(crate) fn release_held(&self, parent: Uuid) -> anyhow::Result<()> {
        release(&self.conn(), parent, false)?;
        Ok(())
    }

    /// O pai foi cancelado: nada do que esperava é entregue.
    pub(crate) fn drop_deliveries(&self, parent: Uuid) -> anyhow::Result<()> {
        drop_open(&self.conn(), parent, CANCELLED)?;
        Ok(())
    }

    /// O usuário cancelou `child`: quem a invocou precisa saber que foi ele.
    pub(crate) fn mark_cancelled_by_user(&self, child: Uuid) -> anyhow::Result<()> {
        self.conn().execute(
            &format!("UPDATE task_deliveries SET cancelled_by_user = 1, updated_at = ?2 WHERE child = ?1 AND state IN {WAITING}"),
            params![child.to_string(), now()],
        )?;
        Ok(())
    }

    /// Pararam `child` junto de tudo, e `parent` já tinha assentado: ela não o acorda, nem no próximo turno dele.
    /// Sem efeito se ela já assentou: o resultado existe.
    pub(crate) fn drop_stopped_child(&self, parent: Uuid, child: Uuid) -> anyhow::Result<()> {
        self.conn().execute(
            &format!(
                "UPDATE task_deliveries SET state = 'dropped', reason = 'parada junto com as outras', updated_at = ?3
                 WHERE parent = ?1 AND child = ?2 AND state IN {WAITING}
                   AND EXISTS (SELECT 1 FROM tasks t WHERE t.id = ?2 AND t.status IN {UNSETTLED})"
            ),
            params![parent.to_string(), child.to_string(), now()],
        )?;
        Ok(())
    }

    /// Quem delegou cancelou a própria filha: não precisa ser avisado disso.
    pub(crate) fn drop_child_delivery(&self, parent: Uuid, child: Uuid) -> anyhow::Result<()> {
        self.conn().execute(
            &format!(
                "UPDATE task_deliveries SET state = 'dropped', reason = 'cancelada por quem a delegou', updated_at = ?3
                 WHERE parent = ?1 AND child = ?2 AND state IN {WAITING}"
            ),
            params![parent.to_string(), child.to_string(), now()],
        )?;
        Ok(())
    }

    /// Das tarefas assentadas, as que `reader` ainda não viu neste turno delas.
    pub(crate) fn unread(&self, reader: &str, tasks: &[Task]) -> anyhow::Result<Vec<Task>> {
        let conn = self.read();
        let mut stmt = conn.prepare("SELECT turn FROM task_reads WHERE reader = ?1 AND child = ?2")?;
        let mut out = Vec::new();
        for task in tasks.iter().filter(|t| t.status.is_settled()) {
            let seen: Option<u32> = stmt.query_row([reader, &task.id.to_string()], |r| r.get(0)).optional()?;
            if seen.is_none_or(|turn| turn < task.turns) {
                out.push(task.clone());
            }
        }
        Ok(out)
    }

    /// `reader` viu o fim destas tarefas. Com `parent`, as entregas delas para ele ficam lidas.
    pub(crate) fn mark_read(&self, reader: &str, parent: Option<Uuid>, tasks: &[Task]) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for task in tasks.iter().filter(|t| t.status.is_settled()) {
            tx.execute(
                "INSERT INTO task_reads (reader, child, turn) VALUES (?1, ?2, ?3)
                 ON CONFLICT(reader, child) DO UPDATE SET turn = max(turn, excluded.turn)",
                params![reader, task.id.to_string(), task.turns],
            )?;
            if let Some(parent) = parent {
                // Se a filha voltou a trabalhar depois da leitura, a entrega está `pending` e fica como está.
                tx.execute(
                    &format!(
                        "UPDATE task_deliveries SET state = 'read', reason = NULL, updated_at = ?3
                         WHERE parent = ?1 AND child = ?2 AND state IN ('ready', 'held')
                           AND EXISTS (SELECT 1 FROM tasks t WHERE t.id = ?2 AND t.status NOT IN {UNSETTLED})"
                    ),
                    params![parent.to_string(), task.id.to_string(), now()],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Nada confirmou estas antes de o daemon parar: voltam para a fila.
    pub(crate) fn reset_sending(&self) -> anyhow::Result<()> {
        self.conn().execute("UPDATE task_deliveries SET state = 'ready', updated_at = ?1 WHERE state = 'sending'", [now()])?;
        Ok(())
    }

    /// Quem pode ter algo a receber, ou espera por entregas que já fecharam.
    pub(crate) fn delivery_parents(&self) -> anyhow::Result<Vec<Uuid>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT parent FROM task_deliveries WHERE state = 'ready'
             UNION SELECT id FROM tasks WHERE status IN ('waiting', 'blocked')",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(r?.parse()?)).collect()
    }
}

const CANCELLED: &str = "quem delegou foi cancelado";

fn drop_open(conn: &Connection, parent: Uuid, reason: &str) -> anyhow::Result<usize> {
    Ok(conn.execute(
        &format!("UPDATE task_deliveries SET state = 'dropped', reason = ?2, updated_at = ?3 WHERE parent = ?1 AND state IN {OPEN}"),
        params![parent.to_string(), reason, now()],
    )?)
}

/// Solta as retidas; com `failed_only`, só as que esperavam o pai se recuperar de uma falha.
fn release(conn: &Connection, parent: Uuid, failed_only: bool) -> anyhow::Result<usize> {
    Ok(conn.execute(
        &format!(
            "UPDATE task_deliveries SET updated_at = ?2,
                 state = CASE WHEN EXISTS (SELECT 1 FROM tasks t WHERE t.id = child AND t.status IN {UNSETTLED}) THEN 'pending' ELSE 'ready' END,
                 reason = CASE WHEN EXISTS (SELECT 1 FROM tasks t WHERE t.id = child) THEN NULL ELSE 'apagada' END
             WHERE parent = ?1 AND state = 'held' AND (?3 IS NULL OR reason = ?3)"
        ),
        params![parent.to_string(), now(), failed_only.then_some(PARENT_FAILED)],
    )?)
}

fn confirm(conn: &Connection, parent: Uuid) -> anyhow::Result<()> {
    conn.execute(
        &format!(
            "INSERT INTO task_reads (reader, child, turn)
             SELECT d.parent, d.child, json_extract(t.data, '$.turns') FROM task_deliveries d JOIN tasks t ON t.id = d.child
             WHERE d.parent = ?1 AND d.state = 'sending' AND t.status NOT IN {UNSETTLED}
             ON CONFLICT(reader, child) DO UPDATE SET turn = max(turn, excluded.turn)"
        ),
        [parent.to_string()],
    )?;
    conn.execute(
        "UPDATE task_deliveries SET state = 'delivered', reason = NULL, updated_at = ?2 WHERE parent = ?1 AND state = 'sending'",
        params![parent.to_string(), now()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabela_dos_primeiros_builds_ganha_a_coluna_que_faltava() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("av.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            "CREATE TABLE task_deliveries (id TEXT PRIMARY KEY, parent TEXT NOT NULL, child TEXT NOT NULL,
                 child_turn INTEGER NOT NULL, state TEXT NOT NULL, reason TEXT, sent_turn INTEGER,
                 created_at TEXT NOT NULL, updated_at TEXT NOT NULL, UNIQUE (parent, child, child_turn));
             INSERT INTO task_deliveries VALUES ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000002',
                 '00000000-0000-0000-0000-000000000003', 1, 'held', 'x', NULL, '2026-11-24T10:00:00Z', '2026-11-24T10:00:00Z');",
        )
        .unwrap();
        drop(old);
        for _ in 0..2 {
            let list = Store::open(&path).unwrap().deliveries(Uuid::from_u128(2)).unwrap();
            assert_eq!((list.len(), list[0].state, list[0].cancelled_by_user), (1, DeliveryState::Held, false));
        }
    }

    #[test]
    fn banco_com_os_avisos_antigos_abre_e_os_perde() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("av.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            "CREATE TABLE task_notices (child TEXT PRIMARY KEY, parent TEXT NOT NULL);
             CREATE INDEX task_notices_parent ON task_notices(parent);
             INSERT INTO task_notices VALUES ('a', 'b');",
        )
        .unwrap();
        drop(old);
        for _ in 0..2 {
            let store = Store::open(&path).unwrap();
            let left: i64 = store
                .read()
                .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'task_notices%'", [], |r| r.get(0))
                .unwrap();
            assert_eq!(left, 0);
            assert!(store.deliveries(Uuid::nil()).unwrap().is_empty());
        }
    }
}
