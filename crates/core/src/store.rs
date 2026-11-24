//! Persistência em SQLite. Tarefas e eventos são guardados como JSON, com
//! colunas extras só para o que precisa de índice/ordenação.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::model::{Project, Task, TaskCounts, TaskEvent, TaskStatus};

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> anyhow::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> anyhow::Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS tasks (
                 id         TEXT PRIMARY KEY,
                 status     TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 data       TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS tasks_created ON tasks(created_at);
             CREATE TABLE IF NOT EXISTS events (
                 task_id TEXT NOT NULL,
                 seq     INTEGER NOT NULL,
                 data    TEXT NOT NULL,
                 PRIMARY KEY (task_id, seq)
             );
             CREATE TABLE IF NOT EXISTS projects (
                 id   TEXT PRIMARY KEY,
                 path TEXT NOT NULL UNIQUE,
                 data TEXT NOT NULL
             );",
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn save_task(&self, task: &Task) -> anyhow::Result<()> {
        self.conn().execute(
            "INSERT INTO tasks (id, status, created_at, data) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET status = excluded.status, data = excluded.data",
            params![
                task.id.to_string(),
                task.status.as_str(),
                task.created_at.to_rfc3339(),
                serde_json::to_string(task)?
            ],
        )?;
        Ok(())
    }

    pub fn get_task(&self, id: Uuid) -> anyhow::Result<Option<Task>> {
        let data: Option<String> = self
            .conn()
            .query_row(
                "SELECT data FROM tasks WHERE id = ?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(data.map(|d| serde_json::from_str(&d)).transpose()?)
    }

    /// Mais recentes primeiro. Com `before`, só as criadas antes dessa tarefa.
    pub fn list_tasks(&self, limit: usize, before: Option<&Task>) -> anyhow::Result<Vec<Task>> {
        let conn = self.conn();
        let (created, id) = match before {
            Some(t) => (t.created_at.to_rfc3339(), t.id.to_string()),
            // Maior que qualquer data RFC 3339.
            None => ("~".to_owned(), String::new()),
        };
        let mut stmt = conn.prepare(
            "SELECT data FROM tasks WHERE (created_at, id) < (?1, ?2)
             ORDER BY created_at DESC, id DESC LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![created, id, limit as i64], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    pub fn task_counts(&self) -> anyhow::Result<TaskCounts> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT status, COUNT(*) FROM tasks GROUP BY status")?;
        let mut counts = TaskCounts::default();
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (status, n) = row?;
            let n = n as u64;
            match status.parse::<TaskStatus>() {
                Ok(TaskStatus::Queued) => counts.queued = n,
                Ok(TaskStatus::Running) => counts.running = n,
                Ok(TaskStatus::Completed) => counts.completed = n,
                Ok(TaskStatus::Failed) => counts.failed = n,
                Ok(TaskStatus::Cancelled) => counts.cancelled = n,
                Err(_) => {}
            }
        }
        Ok(counts)
    }

    /// Apaga a tarefa e seus eventos. Retorna `false` se ela não existia.
    pub fn delete_task(&self, id: Uuid) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM events WHERE task_id = ?1", [id.to_string()])?;
        let removed = tx.execute("DELETE FROM tasks WHERE id = ?1", [id.to_string()])?;
        tx.commit()?;
        Ok(removed > 0)
    }

    /// Retorna `false` se já havia um projeto com o mesmo caminho.
    pub fn insert_project(&self, project: &Project) -> anyhow::Result<bool> {
        let inserted = self.conn().execute(
            "INSERT INTO projects (id, path, data) VALUES (?1, ?2, ?3) ON CONFLICT(path) DO NOTHING",
            params![project.id.to_string(), project.path, serde_json::to_string(project)?],
        )?;
        Ok(inserted > 0)
    }

    pub fn list_projects(&self) -> anyhow::Result<Vec<Project>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT data FROM projects ORDER BY path")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    pub fn delete_project(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM projects WHERE id = ?1", [id.to_string()])? > 0)
    }

    pub fn tasks_with_status(&self, status: TaskStatus) -> anyhow::Result<Vec<Task>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT data FROM tasks WHERE status = ?1")?;
        let rows = stmt.query_map([status.as_str()], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    pub fn append_event(&self, event: &TaskEvent) -> anyhow::Result<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO events (task_id, seq, data) VALUES (?1, ?2, ?3)",
            params![
                event.task_id.to_string(),
                event.seq as i64,
                serde_json::to_string(event)?
            ],
        )?;
        Ok(())
    }

    pub fn last_seq(&self, task_id: Uuid) -> anyhow::Result<u64> {
        let seq: Option<i64> = self.conn().query_row(
            "SELECT MAX(seq) FROM events WHERE task_id = ?1",
            [task_id.to_string()],
            |r| r.get(0),
        )?;
        Ok(seq.unwrap_or(0) as u64)
    }

    /// Eventos com `seq > after`, em ordem.
    pub fn events(&self, task_id: Uuid, after: Option<u64>) -> anyhow::Result<Vec<TaskEvent>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT data FROM events WHERE task_id = ?1 AND seq > ?2 ORDER BY seq",
        )?;
        let after = after.map(|a| a as i64).unwrap_or(-1);
        let rows = stmt.query_map(params![task_id.to_string(), after], |r| {
            r.get::<_, String>(0)
        })?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }
}
