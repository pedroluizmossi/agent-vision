//! Notas de subtarefas para quem as delegou (`notify_parent`): avisos curtos que não esperam resposta.
//!
//! - **Não mexem no estado de ninguém.** Diferente das entregas (ADR 0022), uma nota não abre turno nem conta no
//!   estado do pai: vai junto na próxima vez que ele lê (`wait` ou um turno de entrega) e fica lida.
//! - **Limitadas na gravação** ([`Store::add_note`]): poucas sem ler por subtarefa e a urgente espaçada, para o
//!   aviso não virar conversa nem acordar o pai a toda hora.
//! - **No turno de entrega, lidas só quando a CLI confirma**, como as entregas: até lá ficam `sending` e não
//!   saem de novo; turno que falhou ou daemon que caiu devolve a nota para a fila.

use chrono::{Duration, Utc};
use rusqlite::{Connection, Row, params};
use uuid::Uuid;

use super::{Store, utc};
use crate::model::TaskNote;

/// Notas sem ler de uma subtarefa para o pai; passou disso, a próxima é recusada.
pub(crate) const MAX_UNREAD: u32 = 5;
/// Intervalo mínimo entre duas notas urgentes da mesma subtarefa.
pub(crate) const URGENT_EVERY: Duration = Duration::minutes(5);

const COLUMNS: &str = "id, parent, child, text, urgent, created_at, read_at";

fn note(r: &Row<'_>) -> rusqlite::Result<TaskNote> {
    let uuid = |i: usize| r.get::<_, String>(i).map(|s| s.parse().unwrap_or_default());
    Ok(TaskNote {
        id: uuid(0)?,
        parent: uuid(1)?,
        child: uuid(2)?,
        text: r.get(3)?,
        urgent: r.get(4)?,
        created_at: utc(Some(r.get(5)?)).unwrap_or_default(),
        read_at: utc(r.get(6)?),
    })
}

/// Por que uma nota foi recusada.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NoteRefused {
    TooMany,
    UrgentTooSoon,
}

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS task_notes (
             id         TEXT PRIMARY KEY,
             parent     TEXT NOT NULL,
             child      TEXT NOT NULL,
             text       TEXT NOT NULL,
             urgent     INTEGER NOT NULL,
             created_at TEXT NOT NULL,
             read_at    TEXT,
             sending    INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS task_notes_parent ON task_notes(parent, read_at);
         CREATE INDEX IF NOT EXISTS task_notes_child ON task_notes(child);",
    )?;
    // Os primeiros builds criaram a tabela sem `sending`.
    let has_sending: bool = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('task_notes') WHERE name = 'sending'", [], |r| r.get(0))?;
    if !has_sending {
        conn.execute("ALTER TABLE task_notes ADD COLUMN sending INTEGER NOT NULL DEFAULT 0", [])?;
    }
    Ok(())
}

/// O turno de entrega que abre agora leva estas notas.
pub(super) fn mark_sending(conn: &Connection, ids: &[Uuid]) -> anyhow::Result<()> {
    for id in ids {
        conn.execute("UPDATE task_notes SET sending = 1 WHERE id = ?1 AND read_at IS NULL", [id.to_string()])?;
    }
    Ok(())
}

/// A CLI de `parent` abriu o turno de entrega: as notas que ele levava foram lidas.
pub(super) fn confirm_sent(conn: &Connection, parent: Uuid) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE task_notes SET read_at = ?2, sending = 0 WHERE parent = ?1 AND sending = 1",
        params![parent.to_string(), Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

/// O turno não confirmou (de `parent`, ou de todos com `None`): as notas voltam para a fila.
pub(super) fn unsend(conn: &Connection, parent: Option<Uuid>) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE task_notes SET sending = 0 WHERE sending = 1 AND (?1 IS NULL OR parent = ?1)",
        [parent.map(|p| p.to_string())],
    )?;
    Ok(())
}

/// A tarefa apagada leva as notas que mandou e as que recebeu.
pub(super) fn task_deleted(conn: &Connection, id: Uuid) -> anyhow::Result<()> {
    conn.execute("DELETE FROM task_notes WHERE parent = ?1 OR child = ?1", [id.to_string()])?;
    Ok(())
}

impl Store {
    /// Grava a nota de `child` para `parent`, ou diz por que não.
    pub(crate) fn add_note(&self, parent: Uuid, child: Uuid, text: &str, urgent: bool) -> anyhow::Result<Result<Uuid, NoteRefused>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let (parent_s, child_s) = (parent.to_string(), child.to_string());
        let unread: u32 = tx.query_row(
            "SELECT COUNT(*) FROM task_notes WHERE parent = ?1 AND child = ?2 AND read_at IS NULL",
            [&parent_s, &child_s],
            |r| r.get(0),
        )?;
        if unread >= MAX_UNREAD {
            return Ok(Err(NoteRefused::TooMany));
        }
        let now = Utc::now();
        if urgent {
            let last: Option<String> = tx.query_row(
                "SELECT MAX(created_at) FROM task_notes WHERE child = ?1 AND urgent = 1",
                [&child_s],
                |r| r.get(0),
            )?;
            if utc(last).is_some_and(|at| now - at < URGENT_EVERY) {
                return Ok(Err(NoteRefused::UrgentTooSoon));
            }
        }
        let id = Uuid::new_v4();
        tx.execute(
            "INSERT INTO task_notes (id, parent, child, text, urgent, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id.to_string(), parent_s, child_s, text, urgent, now.to_rfc3339()],
        )?;
        tx.commit()?;
        Ok(Ok(id))
    }

    /// As notas sem ler para `parent`, da mais antiga à mais nova, menos as que um turno de entrega já leva.
    pub(crate) fn unread_notes(&self, parent: Uuid) -> anyhow::Result<Vec<TaskNote>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM task_notes WHERE parent = ?1 AND read_at IS NULL AND NOT sending ORDER BY created_at, rowid"
        ))?;
        Ok(stmt.query_map([parent.to_string()], note)?.collect::<rusqlite::Result<_>>()?)
    }

    /// As notas que a tarefa recebeu ou mandou, da mais antiga à mais nova.
    pub(crate) fn task_notes(&self, task: Uuid) -> anyhow::Result<Vec<TaskNote>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM task_notes WHERE parent = ?1 OR child = ?1 ORDER BY created_at, rowid"
        ))?;
        Ok(stmt.query_map([task.to_string()], note)?.collect::<rusqlite::Result<_>>()?)
    }

    /// `parent` tem nota urgente sem ler.
    pub(crate) fn has_urgent_note(&self, parent: Uuid) -> anyhow::Result<bool> {
        let found: u32 = self.read().query_row(
            "SELECT COUNT(*) FROM task_notes WHERE parent = ?1 AND urgent = 1 AND read_at IS NULL AND NOT sending",
            [parent.to_string()],
            |r| r.get(0),
        )?;
        Ok(found > 0)
    }

    /// Estas notas foram mostradas a quem as recebeu.
    pub(crate) fn mark_notes_read(&self, ids: &[Uuid]) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let now = Utc::now().to_rfc3339();
        for id in ids {
            tx.execute("UPDATE task_notes SET read_at = ?2 WHERE id = ?1 AND read_at IS NULL", params![id.to_string(), now])?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notas_limitadas_lidas_uma_vez_e_apagadas_com_a_tarefa() {
        let store = Store::in_memory().unwrap();
        let (parent, child) = (Uuid::new_v4(), Uuid::new_v4());
        let first = store.add_note(parent, child, "mudei a API", true).unwrap().unwrap();
        assert_eq!(store.add_note(parent, child, "outra", true).unwrap(), Err(NoteRefused::UrgentTooSoon));
        for i in 1..MAX_UNREAD {
            store.add_note(parent, child, &format!("nota {i}"), false).unwrap().unwrap();
        }
        assert_eq!(store.add_note(parent, child, "demais", false).unwrap(), Err(NoteRefused::TooMany));
        assert!(store.has_urgent_note(parent).unwrap());

        let notes = store.unread_notes(parent).unwrap();
        assert_eq!(notes.len() as u32, MAX_UNREAD);
        assert_eq!((notes[0].id, notes[0].text.as_str(), notes[0].urgent), (first, "mudei a API", true));
        store.mark_notes_read(&notes.iter().map(|n| n.id).collect::<Vec<_>>()).unwrap();
        assert!(store.unread_notes(parent).unwrap().is_empty());
        // Lidas continuam na lista das duas tarefas, com a hora da leitura.
        let all = store.task_notes(child).unwrap();
        assert_eq!(all.len() as u32, MAX_UNREAD);
        assert!(all.iter().all(|n| n.read_at.is_some() && n.parent == parent));
        assert_eq!(store.task_notes(parent).unwrap().len() as u32, MAX_UNREAD);
        assert!(!store.has_urgent_note(parent).unwrap());
        // Lidas, abrem espaço para outras.
        store.add_note(parent, child, "de novo", false).unwrap().unwrap();

        // No turno de entrega: fora da fila até a CLI confirmar; sem confirmar, voltam.
        let waiting: Vec<Uuid> = store.unread_notes(parent).unwrap().iter().map(|n| n.id).collect();
        mark_sending(&store.conn(), &waiting).unwrap();
        assert!(store.unread_notes(parent).unwrap().is_empty());
        unsend(&store.conn(), Some(parent)).unwrap();
        assert_eq!(store.unread_notes(parent).unwrap().len(), 1);
        mark_sending(&store.conn(), &waiting).unwrap();
        confirm_sent(&store.conn(), parent).unwrap();
        unsend(&store.conn(), None).unwrap();
        assert!(store.unread_notes(parent).unwrap().is_empty(), "confirmadas ficam lidas");

        let conn = store.conn();
        task_deleted(&conn, child).unwrap();
        drop(conn);
        assert!(store.unread_notes(parent).unwrap().is_empty());
    }
}
