//! Persistência em SQLite. Tarefas e eventos são guardados como JSON, com
//! colunas extras só para o que precisa de índice/ordenação.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::model::AgentKind;
#[cfg(doc)]
use crate::model::TaskStatus;

pub(crate) mod assistant;
mod backup;
pub(crate) mod bots;
mod catalog;
mod changes;
pub(crate) mod deliveries;
pub(crate) mod events;
mod filter;
mod history;
mod lock;
mod machines;
pub(crate) mod notes;
pub(crate) mod plugin_usage;
mod processes;
pub(crate) mod remote_inbox;
mod remote_tasks;
mod reports;
pub(crate) mod schedules;
mod search;
mod sessions;
mod tasks;
mod usage;
mod vault;
pub(crate) mod watches;
pub(crate) mod work;
mod workflows;
mod workspaces;

pub use backup::copying;
pub use backup::enabled as db_backup_enabled;
pub use catalog::ApiToken;
pub use changes::{CHANGES_KEEP_DAYS, CHANGES_MAX_ROWS};
pub use filter::{StoreFilter, StoreSource};
pub use machines::MAX_MACHINES;
pub use remote_tasks::{RemoteActed, RemoteChanges, RemoteCursor, RemoteLag, RemoteOutcome, RemoteOutgoing, RemotePage, RemoteRefusal, RemoteSource, RemoteSynced};
pub use search::{MARK_END, MARK_START, fts_query};
pub(crate) use search::{Quoted, phrases};
pub use sessions::{HotSessionFile, IndexedSession, SessionFile, SessionStatRow};
pub use usage::{HistoryFilter, HistorySource, UsageAttribution, UsageHistory, UsageProject, UsagePurge, UsagePurged, UsageRecalculated};
pub use vault::{MAX_VAULT_EVENTS, VaultAction, VaultEvent, VaultName};
pub use workflows::{MAX_WORKFLOW_RUNS, WorkflowRunFilter};
pub(crate) use events::SubagentTrace;
pub(crate) use usage::{SessionPricing, SessionUpdate, TurnUsage, UsageMoney};
pub(crate) use usage::{clear_usage_acceptance, record_usage_acceptance};
use events::insert_event;
use lock::{DbLock, lock_db};
use search::init_search;
use tasks::{keep_user_fields, migrate_review, upsert_task};

/// Os estados em que o trabalho não acabou (o contrário de [`TaskStatus::is_settled`]), para um `IN` no SQL.
pub(crate) const UNSETTLED: &str = "('queued', 'running', 'waiting', 'blocked')";
/// Os estados de quem terminou bem ([`TaskStatus::succeeded`]), para um `IN` no SQL.
const SUCCEEDED: &str = "('review', 'completed')";

/// Conexões só de leitura abertas ao lado da de escrita.
const READERS: usize = 4;
/// Quanto uma conexão espera um lock do SQLite antes de desistir com `SQLITE_BUSY`.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Store {
    /// A única conexão que grava.
    conn: Mutex<Connection>,
    /// Com WAL, leituras rodam em paralelo com a gravação; sem elas, uma busca ou um relatório
    /// longo segura a gravação dos eventos. Vazio no banco em memória, que não é compartilhado.
    readers: Vec<Mutex<Connection>>,
    next_reader: AtomicUsize,
    /// Trava do arquivo `<banco>.lock`, solta quando o `Store` some: um processo por banco.
    _lock: Option<DbLock>,
}

/// Roda `f` sem segurar uma thread do runtime assíncrono: no runtime de várias threads, a thread
/// entrega as outras tasks antes de bloquear (`block_in_place`). Fora de um runtime, ou no de uma
/// thread só (testes), roda direto.
pub(crate) fn off_runtime<T>(f: impl FnOnce() -> T) -> T {
    use tokio::runtime::{Handle, RuntimeFlavor};
    match Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == RuntimeFlavor::MultiThread => tokio::task::block_in_place(f),
        _ => f(),
    }
}

impl Store {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Self::open_as(path, env!("CARGO_PKG_VERSION"), backup::enabled())
    }

    /// [`Store::open`] com a versão do agent-vision e a cópia de segurança escolhidas por quem chama (testes).
    fn open_as(path: &Path, version: &str, copy: bool) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Antes de abrir o banco: nada é lido nem migrado se outro processo já o usa.
        let lock = lock_db(path)?;
        let conn = Connection::open(path)?;
        if copy {
            backup::before_migrations(&conn, path, version)?;
        }
        let mut store = Self::init(conn)?;
        store._lock = Some(lock);
        backup::opened(&store.conn(), path, version)?;
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_URI;
        for _ in 0..READERS {
            let reader = Connection::open_with_flags(path, flags)?;
            reader.busy_timeout(BUSY_TIMEOUT)?;
            store.readers.push(Mutex::new(reader));
        }
        Ok(store)
    }

    pub fn in_memory() -> anyhow::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> anyhow::Result<Self> {
        conn.busy_timeout(BUSY_TIMEOUT)?;
        conn.execute_batch(
            // Só vale num banco ainda vazio; os que já existem trocam no primeiro `compact`.
            "PRAGMA auto_vacuum = INCREMENTAL;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             -- Só a conexão de escrita. Evita reler as páginas do FTS a cada
             -- inserção em lote. O cache cresce sob demanda, em KiB.
             PRAGMA cache_size = -16384;
             CREATE TABLE IF NOT EXISTS tasks (
                 id         TEXT PRIMARY KEY,
                 status     TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 data       TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS tasks_created ON tasks(created_at);
             CREATE INDEX IF NOT EXISTS tasks_root ON tasks(json_extract(data, '$.root_id'));
             CREATE INDEX IF NOT EXISTS tasks_status ON tasks(status);
             CREATE INDEX IF NOT EXISTS tasks_status_created ON tasks(
                 status, created_at DESC, id DESC, ifnull(json_extract(data, '$.chat'), 0)
             );
             CREATE INDEX IF NOT EXISTS tasks_retry ON tasks(json_extract(data, '$.retry_of'))
                 WHERE json_extract(data, '$.retry_of') IS NOT NULL;
             CREATE INDEX IF NOT EXISTS tasks_asking ON tasks(id) WHERE json_extract(data, '$.asking') = 1;
             DROP INDEX IF EXISTS tasks_recent;
             CREATE INDEX IF NOT EXISTS tasks_recent_all ON tasks(
                 status, coalesce(json_extract(data, '$.finished_at'), created_at) DESC, id DESC
             ) WHERE status = 'completed' AND ifnull(json_extract(data, '$.asking'), 0) = 0;
             CREATE INDEX IF NOT EXISTS tasks_cwd_origin ON tasks(COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd')));
             CREATE INDEX IF NOT EXISTS tasks_parent ON tasks(json_extract(data, '$.parent_id'));
             CREATE INDEX IF NOT EXISTS tasks_source ON tasks(json_extract(data, '$.source.id'));
             DROP INDEX IF EXISTS tasks_github_links;
             UPDATE tasks
                SET data = json_set(json_remove(data, '$.github_links'), '$.links', json_extract(data, '$.github_links'))
              WHERE json_extract(data, '$.github_links') IS NOT NULL
                AND json_extract(data, '$.links') IS NULL;
             CREATE INDEX IF NOT EXISTS tasks_links ON tasks(created_at)
                 WHERE json_extract(data, '$.links') IS NOT NULL;
             CREATE INDEX IF NOT EXISTS tasks_related ON tasks(json_array_length(data, '$.related'));
             CREATE INDEX IF NOT EXISTS tasks_open_worktree ON tasks(created_at) WHERE json_extract(data, '$.worktree.state') = 'active';
             CREATE INDEX IF NOT EXISTS tasks_worktree_cleanup ON tasks(created_at) WHERE json_extract(data, '$.worktree.cleanup_pending') = 1;
             CREATE INDEX IF NOT EXISTS tasks_merge_commit ON tasks(json_extract(data, '$.worktree.commit'));
             -- Envio idempotente: um `client_ref` só aparece numa tarefa, também sob concorrência.
             CREATE UNIQUE INDEX IF NOT EXISTS tasks_client_ref ON tasks(json_extract(data, '$.client_ref'))
                 WHERE json_extract(data, '$.client_ref') IS NOT NULL;
             CREATE INDEX IF NOT EXISTS tasks_terminal ON tasks(json_extract(data, '$.terminal.project'))
                 WHERE json_extract(data, '$.terminal.project') IS NOT NULL;
             -- As execuções dos bots (`meta` `bot.id`), das mais novas às mais antigas: a mesma expressão do filtro
             -- por `meta` e de `bot_overview`.
             CREATE INDEX IF NOT EXISTS tasks_bot ON tasks(json_extract(data, '$.meta.\"bot.id\"'), created_at)
                 WHERE json_extract(data, '$.meta.\"bot.id\"') IS NOT NULL;
             -- As tarefas dos passos de uma execução de workflow (`Store::workflow_usage`).
             CREATE INDEX IF NOT EXISTS tasks_workflow_run ON tasks(json_extract(data, '$.meta.\"workflow-run.id\"'))
                 WHERE json_extract(data, '$.meta.\"workflow-run.id\"') IS NOT NULL;
             -- Feed durável de mudanças das tarefas, gravado por `upsert_task`/`delete_task`.
             CREATE TABLE IF NOT EXISTS task_changes (
                 seq         INTEGER PRIMARY KEY AUTOINCREMENT,
                 task_id     TEXT NOT NULL,
                 kind        TEXT NOT NULL,
                 from_status TEXT,
                 to_status   TEXT,
                 at          TEXT NOT NULL,
                 wait        TEXT
             );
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
             CREATE TABLE IF NOT EXISTS services (
                 id         TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL,
                 name       TEXT NOT NULL COLLATE NOCASE,
                 data       TEXT NOT NULL,
                 UNIQUE (project_id, name)
             );
             CREATE TABLE IF NOT EXISTS settings (
                 key  TEXT PRIMARY KEY,
                 data TEXT NOT NULL
             );
             -- Conexões (servidores MCP do usuário, decisão 0013): a credencial é só uma referência.
             CREATE TABLE IF NOT EXISTS connections (
                 name TEXT PRIMARY KEY,
                 data TEXT NOT NULL
             );
             -- Uma linha por chamada de ferramenta de fora (conexões, skills, plugins...), com retenção.
             CREATE TABLE IF NOT EXISTS tool_calls (
                 id      INTEGER PRIMARY KEY,
                 at      TEXT NOT NULL,
                 origin  TEXT NOT NULL,
                 task_id TEXT,
                 source  TEXT NOT NULL,
                 tool    TEXT NOT NULL,
                 ms      INTEGER NOT NULL,
                 ok      INTEGER NOT NULL,
                 outcome    TEXT NOT NULL DEFAULT '',
                 bytes      INTEGER,
                 cut        INTEGER NOT NULL DEFAULT 0,
                 catalog_ms INTEGER NOT NULL DEFAULT 0
             );
             CREATE INDEX IF NOT EXISTS tool_calls_at ON tool_calls(at);
             -- Tokens com escopo da API (sistemas externos): só o hash, nunca o valor.
             CREATE TABLE IF NOT EXISTS api_tokens (
                 id           TEXT PRIMARY KEY,
                 name         TEXT NOT NULL,
                 hash         TEXT NOT NULL UNIQUE,
                 scopes       TEXT NOT NULL,
                 created_at   TEXT NOT NULL,
                 last_used_at TEXT
             );
             CREATE TABLE IF NOT EXISTS session_files (
                 agent   TEXT NOT NULL,
                 id      TEXT NOT NULL,
                 path    TEXT NOT NULL,
                 cwd     TEXT,
                 title   TEXT,
                 size    INTEGER NOT NULL,
                 mtime   INTEGER NOT NULL,
                 offset  INTEGER NOT NULL,
                 state   TEXT NOT NULL,
                 skipped INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (agent, id)
             );
             CREATE INDEX IF NOT EXISTS session_files_mtime ON session_files(mtime);
             CREATE TABLE IF NOT EXISTS session_usage (
                 agent       TEXT NOT NULL,
                 id          TEXT NOT NULL,
                 hour        TEXT NOT NULL,
                 model       TEXT NOT NULL,
                 input       INTEGER NOT NULL,
                 output      INTEGER NOT NULL,
                 cached      INTEGER NOT NULL,
                 cache_write INTEGER NOT NULL,
                 cost        REAL NOT NULL,
                 has_cost    INTEGER NOT NULL,
                 messages    INTEGER NOT NULL,
                 tool_calls  INTEGER NOT NULL,
                 tool_errors INTEGER NOT NULL,
                 first_at    TEXT,
                 last_at     TEXT,
                 PRIMARY KEY (agent, id, hour, model)
             );
             CREATE INDEX IF NOT EXISTS session_usage_hour ON session_usage(hour);",
        )?;
        // O banco de antes das esperas no feed.
        if !has_column(&conn, "task_changes", "wait")? {
            conn.execute("ALTER TABLE task_changes ADD COLUMN wait TEXT", [])?;
        }
        deliveries::init(&conn)?;
        notes::init(&conn)?;
        watches::init(&conn)?;
        assistant::init(&conn)?;
        remote_inbox::init(&conn)?;
        usage::init(&conn)?;
        // Ferramentas por nome nas sessões. Num banco que já tinha o índice sem elas, apaga o índice
        // para o indexador reler as sessões (só leitura nas pastas das CLIs; nada se perde).
        let had_tools = has_table(&conn, "session_tools")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS session_tools (
                 agent TEXT NOT NULL,
                 id    TEXT NOT NULL,
                 hour  TEXT NOT NULL,
                 tool  TEXT NOT NULL,
                 calls INTEGER NOT NULL,
                 PRIMARY KEY (agent, id, hour, tool)
             );
             CREATE INDEX IF NOT EXISTS session_tools_hour ON session_tools(hour);",
        )?;
        if !had_tools {
            conn.execute_batch("DELETE FROM session_usage; DELETE FROM session_files;")?;
        }
        // Comunicação entre agents (`comms.rs`) e o pai das sessões filhas (subagentes). Num banco
        // de antes, apaga o índice para o indexador reler as sessões e achar o que já tinham.
        let had_comms = has_table(&conn, "comms_events")?;
        if !has_column(&conn, "session_files", "parent")? {
            conn.execute_batch("ALTER TABLE session_files ADD COLUMN parent TEXT;")?;
        }
        // A raiz das sessões filhas (netos do Oh My Pi: o pai é o filho). Num banco de antes, preenche
        // subindo pelo `parent`, sem reindexar; o `UNION` para em ciclos.
        if !has_column(&conn, "session_files", "root")? {
            conn.execute_batch(
                "ALTER TABLE session_files ADD COLUMN root TEXT;
                 WITH RECURSIVE up(agent, id, anc) AS (
                     SELECT agent, id, parent FROM session_files WHERE parent IS NOT NULL
                     UNION
                     SELECT up.agent, up.id, f.parent FROM up
                     JOIN session_files f ON f.agent = up.agent AND f.id = up.anc
                     WHERE f.parent IS NOT NULL
                 )
                 UPDATE session_files SET root = top.anc
                 FROM (SELECT agent, id, anc FROM up WHERE NOT EXISTS (
                     SELECT 1 FROM session_files f WHERE f.agent = up.agent AND f.id = up.anc AND f.parent IS NOT NULL
                 )) AS top
                 WHERE session_files.agent = top.agent AND session_files.id = top.id;",
            )?;
        }
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS session_files_parent ON session_files(agent, parent) WHERE parent IS NOT NULL;
             CREATE TABLE IF NOT EXISTS comms_events (
                 agent   TEXT NOT NULL,
                 session TEXT NOT NULL,
                 seq     INTEGER NOT NULL,
                 kind    TEXT NOT NULL,
                 key     TEXT,
                 aux     TEXT,
                 at      TEXT,
                 data    TEXT NOT NULL,
                 PRIMARY KEY (agent, session, seq)
             );
             -- `comms_events_once` (bancos dos primeiros builds) valia para todo tipo e descartava eventos
             -- com a mesma chave, como os resumos `idle:<id>` de um teammate; só o `child_of` é único.
             DROP INDEX IF EXISTS comms_events_once;
             CREATE UNIQUE INDEX IF NOT EXISTS comms_events_child_of ON comms_events(agent, session, key) WHERE kind = 'child_of';
             CREATE INDEX IF NOT EXISTS comms_events_key ON comms_events(agent, kind, key);
             CREATE INDEX IF NOT EXISTS comms_events_at ON comms_events(kind, at);",
        )?;
        // Os extratores mudaram (`comms::INDEX_VERSION`): relê as sessões para gravar o que faltava.
        let version: Option<u32> = conn
            .query_row("SELECT data FROM settings WHERE key = 'comms_index_version'", [], |r| r.get::<_, String>(0))
            .optional()?
            .and_then(|v| v.parse().ok());
        if !had_comms || version != Some(crate::comms::INDEX_VERSION) {
            conn.execute_batch(
                "DELETE FROM session_usage; DELETE FROM session_tools; DELETE FROM comms_events; DELETE FROM session_files;",
            )?;
            conn.execute(
                "INSERT INTO settings (key, data) VALUES ('comms_index_version', ?1)
                 ON CONFLICT(key) DO UPDATE SET data = excluded.data",
                [crate::comms::INDEX_VERSION.to_string()],
            )?;
        }
        init_search(&conn)?;
        work::init(&conn)?;
        bots::init(&conn)?;
        schedules::init(&conn)?;
        workflows::init(&conn)?;
        plugin_usage::init(&conn)?;
        processes::init(&conn)?;
        // Bancos de antes da ADR 0080. Com padrão, a versão anterior ainda grava na tabela.
        for (name, kind) in [("outcome", "TEXT NOT NULL DEFAULT ''"), ("bytes", "INTEGER"), ("cut", "INTEGER NOT NULL DEFAULT 0"), ("catalog_ms", "INTEGER NOT NULL DEFAULT 0")] {
            if !has_column(&conn, "tool_calls", name)? {
                conn.execute_batch(&format!("ALTER TABLE tool_calls ADD COLUMN {name} {kind};"))?;
            }
        }
        migrate_review(&conn)?;
        vault::init(&conn)?;
        machines::init(&conn)?;
        remote_tasks::init(&conn)?;
        workspaces::init(&conn)?;
        events::init(&conn)?;
        history::init(&conn)?;
        // Atualiza as estatísticas que o planejador usa para escolher os índices.
        conn.execute_batch("PRAGMA optimize = 0x10002;")?;
        Ok(Self {
            conn: Mutex::new(conn),
            readers: Vec::new(),
            next_reader: AtomicUsize::new(0),
            _lock: None,
        })
    }

    /// A conexão que grava. Se outra gravação a estiver usando, espera fora do runtime assíncrono
    /// ([`off_runtime`]): a fila de escrita não pode parar o WebSocket nem as outras tarefas.
    fn conn(&self) -> MutexGuard<'_, Connection> {
        match self.conn.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                off_runtime(|| self.conn.lock().unwrap_or_else(|p| p.into_inner()))
            }
        }
    }

    /// Uma conexão de leitura livre (ou a próxima da fila, se todas estiverem ocupadas).
    fn read(&self) -> MutexGuard<'_, Connection> {
        if self.readers.is_empty() {
            return self.conn();
        }
        let start = self.next_reader.fetch_add(1, Ordering::Relaxed);
        let n = self.readers.len();
        for i in 0..n {
            match self.readers[(start + i) % n].try_lock() {
                Ok(guard) => return guard,
                Err(std::sync::TryLockError::Poisoned(p)) => return p.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => {}
            }
        }
        off_runtime(|| self.readers[start % n].lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Configuração guardada em JSON sob `key`; `None` se nunca foi salva.
    pub fn setting(&self, key: &str) -> anyhow::Result<Option<String>> {
        Ok(self
            .read()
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

    /// Marca feita uma única vez por banco; `true` só na primeira chamada com a chave.
    pub fn mark_once(&self, key: &str) -> anyhow::Result<bool> {
        let inserted = self.conn().execute(
            "INSERT INTO settings (key, data) VALUES (?1, 'true') ON CONFLICT(key) DO NOTHING",
            [key],
        )?;
        Ok(inserted > 0)
    }

    /// Tamanho do arquivo do banco (páginas × tamanho), sem o WAL.
    /// Devolve ao sistema o espaço das linhas apagadas (o SQLite, sozinho, só reaproveita as páginas
    /// e o arquivo nunca encolhe). Retorna quantos bytes o banco perdeu.
    ///
    /// Com `auto_vacuum = INCREMENTAL` solta as páginas livres aos poucos, e quem espera para gravar entra no meio. Um banco criado antes
    /// dessa opção é reescrito uma vez (`VACUUM`) para passar a tê-la: demora e segura a gravação
    /// enquanto roda, por isso só é chamado depois de uma limpeza que apagou tarefas.
    pub fn compact(&self) -> anyhow::Result<u64> {
        /// Páginas soltas de cada vez.
        const SLICE: i64 = 1_000;
        let mut conn = self.conn();
        let size = |conn: &Connection| -> anyhow::Result<u64> {
            let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
            let page: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
            Ok((pages * page) as u64)
        };
        // Os PRAGMAs daqui devolvem linhas; é preciso ler todas para eles terminarem.
        let drain = |conn: &Connection, sql: &str| -> anyhow::Result<()> {
            let mut stmt = conn.prepare(sql)?;
            let mut rows = stmt.query([])?;
            while rows.next()?.is_some() {}
            Ok(())
        };
        let before = size(&conn)?;
        let incremental: i64 = conn.query_row("PRAGMA auto_vacuum", [], |r| r.get(0))?;
        if incremental == 2 {
            let free = |conn: &Connection| conn.query_row("PRAGMA freelist_count", [], |r| r.get::<_, i64>(0));
            let mut left = free(&conn)?;
            while left > 0 {
                drain(&conn, &format!("PRAGMA incremental_vacuum({SLICE})"))?;
                // Sem a pausa, esta thread pegaria a conexão de novo antes de quem já a esperava.
                drop(conn);
                std::thread::sleep(Duration::from_millis(1));
                conn = self.conn();
                // O que sobrou, e não mais que isso: o que outra gravação soltar agora fica para a próxima vez.
                left = free(&conn)?.min(left - SLICE);
            }
        } else {
            conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;")?;
        }
        // O que foi solto só sai do disco quando o WAL é aplicado e truncado.
        drain(&conn, "PRAGMA wal_checkpoint(TRUNCATE)")?;
        Ok(before.saturating_sub(size(&conn)?))
    }

    pub fn size_bytes(&self) -> anyhow::Result<u64> {
        let conn = self.read();
        let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let size: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        Ok((pages * size) as u64)
    }
}

/// O agent pelo nome serializado exato (o mesmo critério do serde, sem os apelidos do `FromStr`).
/// Desconhecido (banco de uma versão mais nova) fica `None`.
fn agent_of(text: &str) -> Option<AgentKind> {
    AgentKind::ALL.into_iter().find(|agent| agent.as_str() == text)
}

/// Cada linha da consulta, com a primeira coluna (o JSON da tabela) lida pelo serde.
fn json_rows<T: serde::de::DeserializeOwned>(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> anyhow::Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params, |r| r.get::<_, String>(0))?;
    rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
}

/// A primeira coluna (o JSON da tabela) da linha da consulta, se houver.
fn json_row<T: serde::de::DeserializeOwned>(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> anyhow::Result<Option<T>> {
    let data: Option<String> = conn.query_row(sql, params, |r| r.get(0)).optional()?;
    Ok(data.map(|d| serde_json::from_str(&d)).transpose()?)
}

/// A tabela existe no banco.
fn has_table(conn: &Connection, table: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)", [table], |r| r.get(0))
}

/// A tabela tem a coluna.
fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)", [table, column], |r| r.get(0))
}

/// A chave existe em `settings` (marcas de migração feita).
fn has_setting(conn: &Connection, key: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM settings WHERE key = ?1)", [key], |r| r.get(0))
}

fn utc(text: Option<String>) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(&text?).ok().map(|t| t.with_timezone(&Utc))
}

#[cfg(test)]
mod tests;
