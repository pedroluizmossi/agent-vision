//! Persistência dos agendamentos (`crate::schedules`): o JSON inteiro em `data` (ADR 0002), um por linha, na ordem
//! em que nasceram. Quem só lê usa `read()`; [`Store::update_schedule`] relê e grava na mesma transação, então o
//! disparo e a edição do usuário não apagam o que o outro gravou entre a leitura e a gravação.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::Store;
use crate::model::TaskStatus;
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
    // Os estados vêm da tarefa ou da execução na leitura: gravados, ficariam velhos.
    let stored = Schedule { last_status: None, last_workflow_status: None, ..schedule.clone() };
    conn.execute(
        "INSERT INTO schedules(id, data) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET data = excluded.data",
        params![schedule.id.to_string(), serde_json::to_string(&stored)?],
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

    /// O estado de cada tarefa que existe entre `ids`, numa consulta só (a coluna `status` de `tasks`).
    pub(crate) fn task_statuses(&self, ids: &[Uuid]) -> anyhow::Result<HashMap<Uuid, TaskStatus>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self.read();
        let marks = vec!["?"; ids.len()].join(",");
        let mut stmt = conn.prepare(&format!("SELECT id, status FROM tasks WHERE id IN ({marks})"))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter().map(Uuid::to_string)), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let (id, status) = row?;
            out.insert(id.parse()?, serde_json::from_value(serde_json::Value::String(status))?);
        }
        Ok(out)
    }

    /// Apaga o agendamento; devolve se existia. As tarefas que ele abriu ficam.
    pub(crate) fn delete_schedule(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM schedules WHERE id = ?1", [id.to_string()])? > 0)
    }
}
