//! Persistência dos agendamentos (`crate::schedules`): o JSON inteiro em `data` (ADR 0002), um por linha, na ordem
//! em que nasceram. Quem só lê usa `read()`; [`Store::update_schedule`] relê e grava na mesma transação, então o
//! disparo e a edição do usuário não apagam o que o outro gravou entre a leitura e a gravação.

use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::Store;
use crate::schedules::Schedule;

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS schedules (id TEXT PRIMARY KEY, data TEXT NOT NULL);")?;
    Ok(())
}

fn one(conn: &Connection, id: Uuid) -> anyhow::Result<Option<Schedule>> {
    let data = conn
        .query_row("SELECT data FROM schedules WHERE id = ?1", [id.to_string()], |r| r.get::<_, String>(0))
        .optional()?;
    Ok(data.map(|data| serde_json::from_str(&data)).transpose()?)
}

fn write(conn: &Connection, schedule: &Schedule) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO schedules(id, data) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET data = excluded.data",
        params![schedule.id.to_string(), serde_json::to_string(schedule)?],
    )?;
    Ok(())
}

impl Store {
    /// Todos os agendamentos, na ordem em que nasceram.
    pub(crate) fn schedules(&self) -> anyhow::Result<Vec<Schedule>> {
        let conn = self.read();
        let mut stmt = conn.prepare("SELECT data FROM schedules ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
    }

    pub(crate) fn schedule(&self, id: Uuid) -> anyhow::Result<Option<Schedule>> {
        one(&self.read(), id)
    }

    /// Grava um agendamento novo.
    pub(crate) fn insert_schedule(&self, schedule: &Schedule) -> anyhow::Result<()> {
        write(&self.conn(), schedule)
    }

    /// Relê o agendamento, aplica `f` e grava, numa transação. `None`: não existe (nada é gravado).
    pub(crate) fn update_schedule<T>(&self, id: Uuid, f: impl FnOnce(&mut Schedule) -> T) -> anyhow::Result<Option<(Schedule, T)>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let Some(mut schedule) = one(&tx, id)? else {
            return Ok(None);
        };
        let value = f(&mut schedule);
        schedule.id = id;
        schedule.updated_at = chrono::Utc::now();
        write(&tx, &schedule)?;
        tx.commit()?;
        Ok(Some((schedule, value)))
    }

    /// Apaga o agendamento; devolve se existia. As tarefas que ele abriu ficam.
    pub(crate) fn delete_schedule(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM schedules WHERE id = ?1", [id.to_string()])? > 0)
    }
}
