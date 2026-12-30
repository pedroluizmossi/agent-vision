//! Notas de subtarefas para quem as delegou: avisos (`notify_parent`) e achados (`report_finding`, com gravidade), curtos
//! e sem esperar resposta.
//!
//! - **Não mexem no estado de ninguém.** Diferente das entregas (ADR 0022), uma nota não conta no estado do pai: vai no
//!   meio do turno dele, no `wait` ou num turno de entrega, e fica lida.
//! - **Só o achado grave abre turno** num pai parado ([`Store::wakes_parent`], ADR 0093), até o limite por subtarefa
//!   (`woke` guarda o turno que ele abriu) e enquanto o pai ainda espera o resultado dela.
//! - **Limitadas na gravação** ([`Store::add_note`]): poucas sem ler por subtarefa e a urgente espaçada, para o
//!   aviso não virar conversa nem acordar o pai a toda hora.
//! - **No turno de entrega, lidas só quando a CLI confirma**, como as entregas: até lá ficam `sending` e não
//!   saem de novo; turno que falhou ou daemon que caiu devolve a nota para a fila.

use chrono::{Duration, Utc};
use rusqlite::{Connection, Row, params};
use uuid::Uuid;

use super::{Store, utc};
use crate::model::TaskNote;
use crate::review_form::ReviewSeverity;

/// Notas sem ler de uma subtarefa para o pai; passou disso, a próxima é recusada.
pub(crate) const MAX_UNREAD: u32 = 5;
/// Intervalo mínimo entre duas notas urgentes da mesma subtarefa.
pub(crate) const URGENT_EVERY: Duration = Duration::minutes(5);

/// Achados de uma subtarefa; o resto vai na resposta final.
pub(crate) const MAX_FINDINGS: u32 = 30;

const COLUMNS: &str = "id, parent, child, text, urgent, created_at, read_at, severity";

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
        severity: r.get::<_, Option<String>>(7)?.and_then(|s| serde_json::from_value(s.into()).ok()),
    })
}

/// Por que uma nota foi recusada.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NoteRefused {
    TooMany,
    UrgentTooSoon,
    TooManyFindings,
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
             sending    INTEGER NOT NULL DEFAULT 0,
             severity   TEXT,
             woke       INTEGER
         );
         CREATE INDEX IF NOT EXISTS task_notes_parent ON task_notes(parent, read_at);
         CREATE INDEX IF NOT EXISTS task_notes_child ON task_notes(child);",
    )?;
    // Bancos de antes de cada coluna.
    for (name, kind) in [("sending", "INTEGER NOT NULL DEFAULT 0"), ("severity", "TEXT"), ("woke", "INTEGER")] {
        if !super::has_column(conn, "task_notes", name)? {
            conn.execute_batch(&format!("ALTER TABLE task_notes ADD COLUMN {name} {kind};"))?;
        }
    }
    Ok(())
}

/// A mensagem que sai agora leva estas notas.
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
    /// Grava a nota de `child` para `parent`, ou diz por que não. Com `severity` é um achado: o grave não espera o
    /// intervalo da urgente, porque quem limita os turnos que ele abre é [`Store::wakes_parent`].
    pub(crate) fn add_note(&self, parent: Uuid, child: Uuid, text: &str, urgent: bool, severity: Option<ReviewSeverity>) -> anyhow::Result<Result<Uuid, NoteRefused>> {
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
        if severity.is_some() {
            let sent: u32 =
                tx.query_row("SELECT COUNT(*) FROM task_notes WHERE child = ?1 AND severity IS NOT NULL", [&child_s], |r| r.get(0))?;
            if sent >= MAX_FINDINGS {
                return Ok(Err(NoteRefused::TooManyFindings));
            }
        } else if urgent {
            let last: Option<String> = tx.query_row(
                "SELECT MAX(created_at) FROM task_notes WHERE child = ?1 AND urgent = 1 AND severity IS NULL",
                [&child_s],
                |r| r.get(0),
            )?;
            if utc(last).is_some_and(|at| now - at < URGENT_EVERY) {
                return Ok(Err(NoteRefused::UrgentTooSoon));
            }
        }
        let id = Uuid::new_v4();
        tx.execute(
            "INSERT INTO task_notes (id, parent, child, text, urgent, created_at, severity) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id.to_string(), parent_s, child_s, text, urgent, now.to_rfc3339(), severity.map(ReviewSeverity::as_str)],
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

    /// `parent`, parado, tem um achado grave sem ler de uma subtarefa cujo resultado ele ainda espera, e ela ainda não abriu
    /// `max` turnos nele.
    pub(crate) fn wakes_parent(&self, parent: Uuid, max: u32) -> anyhow::Result<bool> {
        Ok(self.read().query_row(
            "SELECT EXISTS(SELECT 1 FROM task_notes n
                 WHERE n.parent = ?1 AND n.severity = 'high' AND n.read_at IS NULL AND NOT n.sending
                   AND EXISTS (SELECT 1 FROM task_deliveries d WHERE d.parent = n.parent AND d.child = n.child AND d.state = 'pending')
                   AND (SELECT COUNT(DISTINCT w.woke) FROM task_notes w WHERE w.child = n.child) < ?2)",
            params![parent.to_string(), max],
            |r| r.get(0),
        )?)
    }

    /// O turno `turn` do pai abriu por causa dos achados graves entre estas notas.
    pub(crate) fn notes_woke(&self, ids: &[Uuid], turn: u32) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for id in ids {
            tx.execute("UPDATE task_notes SET woke = ?2 WHERE id = ?1 AND severity = 'high'", params![id.to_string(), turn])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// `parent` tem sem ler uma nota que faz o `wait` voltar: a urgente, e o achado que pede conserto.
    pub(crate) fn has_urgent_note(&self, parent: Uuid) -> anyhow::Result<bool> {
        let found: u32 = self.read().query_row(
            "SELECT COUNT(*) FROM task_notes WHERE parent = ?1 AND (urgent = 1 OR severity IN ('high', 'medium')) AND read_at IS NULL AND NOT sending",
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
        let first = store.add_note(parent, child, "mudei a API", true, None).unwrap().unwrap();
        assert_eq!(store.add_note(parent, child, "outra", true, None).unwrap(), Err(NoteRefused::UrgentTooSoon));
        for i in 1..MAX_UNREAD {
            store.add_note(parent, child, &format!("nota {i}"), false, None).unwrap().unwrap();
        }
        assert_eq!(store.add_note(parent, child, "demais", false, None).unwrap(), Err(NoteRefused::TooMany));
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
        store.add_note(parent, child, "de novo", false, None).unwrap().unwrap();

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
