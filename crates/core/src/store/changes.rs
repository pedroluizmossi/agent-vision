//! Feed `task_changes`: o que nasceu, mudou de estado ou foi apagado, com cursor e corte por idade e quantidade.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::model::TaskStatus;
use super::Store;

/// Quanto o feed `task_changes` guarda: linhas de até 7 dias...
pub const CHANGES_KEEP_DAYS: i64 = 7;
/// ...e no máximo esta quantidade (as mais novas).
pub const CHANGES_MAX_ROWS: u64 = 100_000;

/// Hora de uma linha do feed, num formato que ordena como texto (o corte por idade compara texto).
fn change_time(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
}

pub(super) fn record_change(
    conn: &Connection,
    task_id: Uuid,
    kind: crate::model::TaskChangeKind,
    from: Option<TaskStatus>,
    to: Option<TaskStatus>,
) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO task_changes (task_id, kind, from_status, to_status, at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            task_id.to_string(),
            kind.as_str(),
            from.map(TaskStatus::as_str),
            to.map(TaskStatus::as_str),
            change_time(Utc::now())
        ],
    )?;
    Ok(())
}

impl Store {
    /// Até `limit` mudanças do feed com `seq` maior que `after`, em ordem, e o menor `seq` que
    /// ainda existe (ou o próximo que será gravado, com o feed vazio). `after` abaixo disso menos 1
    /// quer dizer que linhas se perderam na retenção. O terceiro valor é o último `seq` já gravado
    /// (0 num banco sem nenhum), para reconhecer um cursor que não é deste banco.
    pub fn changes_after(&self, after: u64, limit: usize) -> anyhow::Result<(Vec<crate::model::TaskChange>, u64, u64)> {
        let conn = self.read();
        // Uma transação de leitura: as três consultas veem o mesmo retrato do banco.
        conn.execute_batch("BEGIN")?;
        let result = (|| -> anyhow::Result<_> {
            let last: u64 = conn
                .query_row("SELECT seq FROM sqlite_sequence WHERE name = 'task_changes'", [], |r| r.get::<_, i64>(0))
                .optional()?
                .unwrap_or(0) as u64;
            let oldest: u64 = conn
                .query_row("SELECT MIN(seq) FROM task_changes", [], |r| r.get::<_, Option<i64>>(0))?
                .map_or(last + 1, |s| s as u64);
            let mut stmt = conn.prepare(
                "SELECT seq, task_id, kind, from_status, to_status, at FROM task_changes
                 WHERE seq > ?1 ORDER BY seq LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![after as i64, limit as i64], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })?;
            let mut changes = Vec::new();
            for row in rows {
                let (seq, task_id, kind, from, to, at) = row?;
                changes.push(crate::model::TaskChange {
                    seq: seq as u64,
                    task_id: task_id.parse()?,
                    kind: kind.parse().map_err(anyhow::Error::msg)?,
                    from_status: from.and_then(|s| s.parse().ok()),
                    to_status: to.and_then(|s| s.parse().ok()),
                    at: DateTime::parse_from_rfc3339(&at)?.to_utc(),
                });
            }
            Ok((changes, oldest, last))
        })();
        conn.execute_batch("COMMIT")?;
        result
    }

    /// Retenção do feed: apaga as linhas gravadas antes de `before` e as que passam das `max_rows`
    /// mais novas. Devolve quantas apagou.
    pub fn trim_changes(&self, before: DateTime<Utc>, max_rows: u64) -> anyhow::Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let old = tx.execute("DELETE FROM task_changes WHERE at < ?1", [change_time(before)])?;
        let extra = tx.execute(
            "DELETE FROM task_changes WHERE seq <= (SELECT MAX(seq) FROM task_changes) - ?1",
            [max_rows as i64],
        )?;
        tx.commit()?;
        Ok(old + extra)
    }

    /// O último `seq` gravado no feed (0 num banco sem nenhum): onde começa quem só quer o que vier
    /// daqui em diante.
    pub fn last_change_seq(&self) -> anyhow::Result<u64> {
        Ok(self
            .read()
            .query_row("SELECT seq FROM sqlite_sequence WHERE name = 'task_changes'", [], |r| r.get::<_, i64>(0))
            .optional()?
            .unwrap_or(0) as u64)
    }
}
