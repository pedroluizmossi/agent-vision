//! Persistência em SQLite. Tarefas e eventos são guardados como JSON, com
//! colunas extras só para o que precisa de índice/ordenação.

use std::path::Path;
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use uuid::Uuid;

use crate::model::{AgentKind, Preset, Project, Task, TaskCounts, TaskEvent, TaskStatus};

/// Concluída com a worktree ainda aberta: aguarda revisão e merge.
const IN_REVIEW: &str = "(status = 'completed' AND json_extract(data, '$.worktree.state') IS 'active')";

/// [`crate::TaskFilter`] com os projetos já traduzidos em caminhos.
#[derive(Debug, Clone, Default)]
pub struct StoreFilter {
    /// Só tarefas com `cwd` nesta pasta ou abaixo dela.
    pub within: Option<String>,
    /// Sem as tarefas destas pastas (projetos aninhados, ou todos para "fora de projetos").
    pub exclude: Vec<String>,
    pub agent: Option<AgentKind>,
    pub status: Option<TaskStatus>,
    pub review: Option<bool>,
    pub text: Option<String>,
    pub since: Option<DateTime<Utc>>,
}

impl StoreFilter {
    /// Acrescenta as condições como `AND ...`. `columns` inclui `status` e `review`.
    fn push_where(&self, sql: &mut String, args: &mut Vec<Value>, columns: bool) {
        // `cwd` igual à pasta ou dentro dela, sem LIKE (caminhos podem ter `%` e `_`).
        let mut path_clause = |sql: &mut String, path: &str| {
            let path = path.trim_end_matches('/');
            if path.is_empty() {
                sql.push('1');
                return;
            }
            sql.push_str(
                "(json_extract(data, '$.cwd') = ? OR substr(json_extract(data, '$.cwd'), 1, ?) = ?)",
            );
            let prefix = format!("{path}/");
            args.push(path.to_owned().into());
            args.push((prefix.chars().count() as i64).into());
            args.push(prefix.into());
        };
        if let Some(path) = &self.within {
            sql.push_str(" AND ");
            path_clause(sql, path);
        }
        for path in &self.exclude {
            sql.push_str(" AND NOT ");
            path_clause(sql, path);
        }
        if let Some(agent) = self.agent {
            sql.push_str(" AND json_extract(data, '$.agent') = ?");
            args.push(agent.as_str().to_owned().into());
        }
        if let Some(text) = self.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            sql.push_str(
                " AND instr(lower(json_extract(data, '$.prompt') || ' ' || ifnull(json_extract(data, '$.role'), '')), lower(?)) > 0",
            );
            args.push(text.to_owned().into());
        }
        if let Some(since) = self.since {
            sql.push_str(&format!(
                " AND (status IN ('queued', 'running') OR {IN_REVIEW}
                       OR julianday(json_extract(data, '$.finished_at')) >= julianday(?))"
            ));
            args.push(since.to_rfc3339().into());
        }
        if !columns {
            return;
        }
        if let Some(status) = self.status {
            sql.push_str(" AND status = ?");
            args.push(status.as_str().to_owned().into());
        }
        match self.review {
            Some(true) => sql.push_str(&format!(" AND {IN_REVIEW}")),
            Some(false) => sql.push_str(&format!(" AND NOT {IN_REVIEW}")),
            None => {}
        }
    }
}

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
             CREATE INDEX IF NOT EXISTS tasks_root ON tasks(json_extract(data, '$.root_id'));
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
             );
             CREATE TABLE IF NOT EXISTS presets (
                 id   TEXT PRIMARY KEY,
                 name TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 data TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS settings (
                 key  TEXT PRIMARY KEY,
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
    pub fn list_tasks(
        &self,
        limit: usize,
        before: Option<&Task>,
        filter: &StoreFilter,
    ) -> anyhow::Result<Vec<Task>> {
        let conn = self.conn();
        let (created, id) = match before {
            Some(t) => (t.created_at.to_rfc3339(), t.id.to_string()),
            // Maior que qualquer data RFC 3339.
            None => ("~".to_owned(), String::new()),
        };
        let mut sql = String::from("SELECT data FROM tasks WHERE (created_at, id) < (?, ?)");
        let mut args: Vec<Value> = vec![created.into(), id.into()];
        filter.push_where(&mut sql, &mut args, true);
        sql.push_str(" ORDER BY created_at DESC, id DESC LIMIT ?");
        args.push((limit as i64).into());
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    /// Contagem por status do que o filtro deixa passar; `status` e `review` do filtro são ignorados.
    pub fn task_counts(&self, filter: &StoreFilter) -> anyhow::Result<TaskCounts> {
        let conn = self.conn();
        let mut sql = format!("SELECT status, COUNT(*), TOTAL({IN_REVIEW}) FROM tasks WHERE 1");
        let mut args = Vec::new();
        filter.push_where(&mut sql, &mut args, false);
        sql.push_str(" GROUP BY status");
        let mut stmt = conn.prepare(&sql)?;
        let mut counts = TaskCounts::default();
        let rows = stmt.query_map(params_from_iter(args), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, f64>(2)?))
        })?;
        for row in rows {
            let (status, n, review) = row?;
            let n = n as u64;
            match status.parse::<TaskStatus>() {
                Ok(TaskStatus::Queued) => counts.queued = n,
                Ok(TaskStatus::Running) => counts.running = n,
                Ok(TaskStatus::Completed) => {
                    counts.completed = n;
                    counts.review = review as u64;
                }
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

    /// Configuração guardada em JSON sob `key`; `None` se nunca foi salva.
    pub fn setting(&self, key: &str) -> anyhow::Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT data FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, data: &str) -> anyhow::Result<()> {
        self.conn().execute(
            "INSERT INTO settings (key, data) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET data = excluded.data",
            params![key, data],
        )?;
        Ok(())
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

    pub fn list_presets(&self) -> anyhow::Result<Vec<Preset>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT data FROM presets ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    /// Grava o preset. Retorna `false` se outro preset já usa o nome.
    pub fn save_preset(&self, preset: &Preset) -> anyhow::Result<bool> {
        let saved = self.conn().execute(
            "INSERT INTO presets (id, name, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, data = excluded.data",
            params![preset.id.to_string(), preset.name, serde_json::to_string(preset)?],
        );
        match saved {
            Ok(_) => Ok(true),
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => {
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn delete_preset(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM presets WHERE id = ?1", [id.to_string()])? > 0)
    }

    /// Marca feita uma única vez por banco; `true` só na primeira chamada com a chave.
    pub fn mark_once(&self, key: &str) -> anyhow::Result<bool> {
        let inserted = self.conn().execute(
            "INSERT INTO settings (key, data) VALUES (?1, 'true') ON CONFLICT(key) DO NOTHING",
            [key],
        )?;
        Ok(inserted > 0)
    }

    /// A raiz e todas as tarefas delegadas a partir dela, das mais antigas para as mais novas.
    pub fn tree(&self, root: Uuid) -> anyhow::Result<Vec<Task>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT data FROM tasks WHERE id = ?1 OR json_extract(data, '$.root_id') = ?1
             ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([root.to_string()], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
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

    /// Os últimos `n` eventos, em ordem.
    pub fn tail_events(&self, task_id: Uuid, n: usize) -> anyhow::Result<Vec<TaskEvent>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT data FROM (SELECT seq, data FROM events WHERE task_id = ?1 ORDER BY seq DESC LIMIT ?2)
             ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![task_id.to_string(), n as i64], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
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
