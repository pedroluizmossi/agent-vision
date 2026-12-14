//! Persistência em SQLite. Tarefas e eventos são guardados como JSON, com
//! colunas extras só para o que precisa de índice/ordenação.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Utc};
use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params, params_from_iter};
use uuid::Uuid;

use crate::connections::{Connection as McpConnection, ToolCallRecord, ConnectionToolUsage};
use crate::estimate::EstimateSample;
use crate::model::{AgentKind, HourActivity, LabelCount, Preset, Project, Task, TaskCounts, TaskEvent, TaskStatus, UsageRow, SearchHit, SearchResult, ServiceConfig, TaskTemplate, ToolUsage};

pub(crate) mod assistant;
pub(crate) mod deliveries;
pub(crate) mod docbot;
pub(crate) mod notes;
pub(crate) mod schedules;
mod usage;
mod workspaces;
pub(crate) mod work;

pub use usage::{HistoryFilter, HistorySource, UsageAttribution, UsageHistory, UsageProject, UsagePurge, UsagePurged, UsageRecalculated};
pub(crate) use usage::{SessionPricing, SessionUpdate, TurnUsage, UsageMoney};
pub(crate) use usage::{clear_usage_acceptance, record_usage_acceptance};

/// Os estados em que o trabalho não acabou (o contrário de [`TaskStatus::is_settled`]), para um `IN` no SQL.
pub(crate) const UNSETTLED: &str = "('queued', 'running', 'waiting', 'blocked')";
/// Os estados de quem terminou bem ([`TaskStatus::succeeded`]), para um `IN` no SQL.
const SUCCEEDED: &str = "('review', 'completed')";

/// [`crate::TaskFilter`] com os projetos já traduzidos em caminhos.
#[derive(Debug, Clone, Default)]
pub struct StoreFilter {
    /// Só tarefas com `cwd` nesta pasta ou abaixo dela.
    pub within: Option<String>,
    pub members: Option<Vec<(String, Vec<String>)>>,
    /// Sem as tarefas destas pastas (projetos aninhados, ou todos para "fora de projetos").
    pub exclude: Vec<String>,
    pub agent: Option<AgentKind>,
    pub status: Option<TaskStatus>,
    pub text: Option<String>,
    pub since: Option<DateTime<Utc>>,
    /// Só tarefas com esta etiqueta (já normalizada).
    pub label: Option<String>,
    /// `Some(false)`: sem os chats do painel; `Some(true)`: só eles.
    pub chat: Option<bool>,
    /// Só os chats desta origem (sem a marca, `panel`).
    pub chat_kind: Option<crate::model::ChatKind>,
    /// `Some(true)`: só as tarefas sem pai; `Some(false)`: só as subtarefas.
    pub roots: Option<bool>,
    /// Só as tarefas cujo trabalho não acabou ([`UNSETTLED`]).
    pub active: bool,
    /// Só as tarefas que saíram destes itens.
    pub source: Option<StoreSource>,
    /// Só tarefas com todos estes pares em `meta`. As chaves já passaram por
    /// [`crate::model::validate_meta_key`]: entram no caminho JSON, e o valor vai como parâmetro.
    pub meta: Vec<(String, String)>,
    /// Só a tarefa enviada com este `client_ref` (a mesma expressão do índice `tasks_client_ref`).
    pub client_ref: Option<String>,
}

/// [`crate::model::SourceFilter`] com o lugar já traduzido em começos de endereço.
#[derive(Debug, Clone, Default)]
pub struct StoreSource {
    /// Provedor (`github`, `azure_devops`...).
    pub provider: String,
    pub ids: Vec<String>,
    /// Começos de endereço aceitos, em minúsculas; vazio aceita qualquer um.
    pub homes: Vec<String>,
    pub related: bool,
}

/// O intervalo de texto dos caminhos dentro de `root` (sem separador no fim, menos a raiz `C:\` do Windows):
/// do começo `root/` (`root\` no Windows) até o caractere seguinte ao separador, exclusivo.
fn separator_range(root: &str) -> (String, String) {
    let sep = crate::paths::SEPARATOR;
    let start = if root.ends_with(sep) { root.to_owned() } else { format!("{root}{sep}") };
    let mut end = start.clone();
    end.pop();
    end.push(char::from(sep as u8 + 1));
    (start, end)
}

impl StoreFilter {
    /// Acrescenta as condições como `AND ...`. `columns` inclui `status`.
    fn push_where(&self, sql: &mut String, args: &mut Vec<Value>, columns: bool) {
        // `cwd` igual à pasta ou dentro dela, sem LIKE (caminhos podem ter `%` e `_`). O intervalo
        // [`pasta/`, `pasta0`) é tudo que começa com `pasta/` ('0' vem logo depois de '/'; no Windows,
        // [`pasta\`, `pasta]`)), e deixa o SQLite usar o índice `tasks_cwd_origin`. É texto exato: no Windows
        // vale porque o daemon grava o `cwd` e a pasta do projeto pelo mesmo caminho canônico.
        let mut path_clause = |sql: &mut String, path: &str| {
            let path = crate::paths::trim_end(path);
            if path.is_empty() {
                sql.push('1');
                return;
            }
            sql.push_str(
                "(COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd')) = ? OR (COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd')) >= ? AND COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd')) < ?))",
            );
            let (start, end) = separator_range(path);
            args.push(path.to_owned().into());
            args.push(start.into());
            args.push(end.into());
        };
        if let Some(members) = &self.members {
            sql.push_str(" AND (");
            if members.is_empty() {
                sql.push('0');
            }
            for (index, (path, nested)) in members.iter().enumerate() {
                if index > 0 {
                    sql.push_str(" OR ");
                }
                sql.push('(');
                path_clause(sql, path);
                for child in nested {
                    sql.push_str(" AND NOT ");
                    path_clause(sql, child);
                }
                sql.push(')');
            }
            sql.push(')');
        }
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
        if let Some(label) = &self.label {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM json_each(ifnull(json_extract(data, '$.labels'), '[]')) WHERE value = ?)",
            );
            args.push(label.clone().into());
        }
        if let Some(chat) = self.chat {
            sql.push_str(" AND ifnull(json_extract(data, '$.chat'), 0) = ?");
            args.push(i64::from(chat).into());
        }
        if let Some(kind) = self.chat_kind {
            sql.push_str(" AND ifnull(json_extract(data, '$.chat_kind'), 'panel') = ?");
            args.push(kind.as_str().to_owned().into());
        }
        // A mesma expressão do índice `tasks_parent`.
        match self.roots {
            Some(true) => sql.push_str(" AND json_extract(data, '$.parent_id') IS NULL"),
            Some(false) => sql.push_str(" AND json_extract(data, '$.parent_id') IS NOT NULL"),
            None => {}
        }
        // A mesma expressão do índice `tasks_source`.
        if let Some(StoreSource { provider, ids, homes, related }) = &self.source {
            let marks = vec!["?"; ids.len()].join(", ");
            let mut item = |id: &str, kind: &str, url: &str| {
                args.extend(ids.iter().map(|id| Value::from(id.clone())));
                args.push(provider.clone().into());
                let home = homes.iter().map(|home| {
                    args.push(home.clone().into());
                    args.push(home.clone().into());
                    format!("substr(lower({url}), 1, length(?)) = ?")
                });
                let home: Vec<String> = home.collect();
                let home = if home.is_empty() { String::new() } else { format!(" AND ({})", home.join(" OR ")) };
                format!("({id} IN ({marks}) AND {kind} = ?{home})")
            };
            let source = item(
                "json_extract(data, '$.source.id')",
                "json_extract(data, '$.source.provider')",
                "json_extract(data, '$.source.url')",
            );
            if *related {
                let cited = item(
                    "json_extract(r.value, '$.id')", "json_extract(r.value, '$.provider')", "json_extract(r.value, '$.url')",
                );
                // A contagem é a expressão do índice `tasks_related`: só as tarefas com referências são abertas.
                sql.push_str(&format!(
                    " AND ({source} OR (json_array_length(data, '$.related') > 0 \
                     AND EXISTS (SELECT 1 FROM json_each(data, '$.related') r WHERE {cited})))"
                ));
            } else {
                sql.push_str(&format!(" AND {source}"));
            }
        }
        for (key, value) in &self.meta {
            // A chave entra no caminho JSON: só passa a que segue a regra (`[a-z0-9._-]`, sem aspas);
            // o valor vai como parâmetro.
            if crate::model::validate_meta_key(key).is_err() {
                sql.push_str(" AND 0");
                continue;
            }
            sql.push_str(&format!(" AND json_extract(data, '$.meta.\"{key}\"') = ?"));
            args.push(value.clone().into());
        }
        if let Some(client_ref) = &self.client_ref {
            sql.push_str(" AND json_extract(data, '$.client_ref') = ?");
            args.push(client_ref.clone().into());
        }
        if let Some(since) = self.since {
            sql.push_str(&format!(
                " AND (status IN {UNSETTLED} OR status = 'review'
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
        if self.active {
            sql.push_str(&format!(" AND status IN {UNSETTLED}"));
        }
    }
}

/// Texto pesquisável de cada linha de `events` (só o que uma pessoa leria: mensagens, resultado,
/// erros e ferramentas). `NULL` deixa o evento fora do índice.
const EVENT_TEXT: &str = "CASE json_extract(NEW.data, '$.type')
    WHEN 'user_message' THEN json_extract(NEW.data, '$.text')
    WHEN 'message' THEN json_extract(NEW.data, '$.text')
    WHEN 'result' THEN json_extract(NEW.data, '$.text')
    WHEN 'error' THEN json_extract(NEW.data, '$.message')
    WHEN 'tool_call' THEN json_extract(NEW.data, '$.name') || ' ' || substr(json_extract(NEW.data, '$.input'), 1, 2000)
    END";

const TASK_TEXT: &str = "json_extract(NEW.data, '$.prompt') || ' ' || ifnull(json_extract(NEW.data, '$.role'), '')
    || ' ' || ifnull(json_extract(NEW.data, '$.summary'), '')";

/// Índice FTS5 de tarefas (seq 0: prompt, função e resultado) e eventos, mantido por triggers.
/// Num banco antigo, a tabela nasce e é preenchida com o que já existe.
fn init_search(conn: &Connection) -> anyhow::Result<()> {
    let exists = has_table(conn, "search")?;
    // O gatilho antigo varria o FTS a cada evento novo. Substitua uma vez,
    // na mesma transação que instala a conferência pela chave de events.
    let tx = conn.unchecked_transaction()?;
    let migrated: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'trigger' AND name = 'search_event_replace')",
        [], |row| row.get(0),
    )?;
    if !migrated {
        tx.execute_batch("DROP TRIGGER IF EXISTS search_event_insert")?;
    }
    tx.execute_batch(&format!(
        "CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(
             task_id UNINDEXED, seq UNINDEXED, kind UNINDEXED, text,
             tokenize = 'unicode61 remove_diacritics 2'
         );
         CREATE TRIGGER IF NOT EXISTS search_task_insert AFTER INSERT ON tasks BEGIN
             INSERT INTO search (task_id, seq, kind, text) VALUES (NEW.id, 0, 'task', {TASK_TEXT});
         END;
         CREATE TRIGGER IF NOT EXISTS search_task_update AFTER UPDATE OF data ON tasks BEGIN
             DELETE FROM search WHERE task_id = OLD.id AND seq = 0;
             INSERT INTO search (task_id, seq, kind, text) VALUES (NEW.id, 0, 'task', {TASK_TEXT});
         END;
         CREATE TRIGGER IF NOT EXISTS search_task_delete AFTER DELETE ON tasks BEGIN
             DELETE FROM search WHERE task_id = OLD.id;
         END;
         CREATE TRIGGER IF NOT EXISTS search_event_replace BEFORE INSERT ON events
         WHEN EXISTS (SELECT 1 FROM events WHERE task_id = NEW.task_id AND seq = NEW.seq) BEGIN
             DELETE FROM search WHERE task_id = NEW.task_id AND seq = NEW.seq;
         END;
         CREATE TRIGGER IF NOT EXISTS search_event_insert AFTER INSERT ON events
         WHEN ({EVENT_TEXT}) IS NOT NULL BEGIN
             INSERT INTO search (task_id, seq, kind, text)
             VALUES (NEW.task_id, NEW.seq, json_extract(NEW.data, '$.type'), {EVENT_TEXT});
         END;"
    ))?;
    if !exists {
        let old = |sql: &str| sql.replace("NEW.", "");
        tx.execute_batch(&format!(
            "INSERT INTO search (task_id, seq, kind, text) SELECT id, 0, 'task', {} FROM tasks;
             INSERT INTO search (task_id, seq, kind, text)
             SELECT task_id, seq, json_extract(data, '$.type'), {} FROM events WHERE ({}) IS NOT NULL;",
            old(TASK_TEXT),
            old(EVENT_TEXT),
            old(EVENT_TEXT),
        ))?;
    }
    tx.commit()?;
    Ok(())
}

/// Transforma o que a pessoa digitou numa consulta FTS5 segura: cada palavra vira um prefixo
/// entre aspas, todas obrigatórias. `None` se não sobrar palavra.
pub fn fts_query(text: &str) -> Option<String> {
    let terms: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .take(12)
        .map(|w| format!("\"{w}\"*"))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// Entradas do diário que contam como gasto (tela de Uso e tetos diários): todas menos os trechos, cujo
/// custo já está no resumo que os junta.
const JOURNAL_SPEND: &str = "level != 'chunk'";

/// Diário (decisão 0014): falas, trechos, resumos e panoramas, com o texto no índice `journal_search`.
fn init_journal(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS journal (
             id         TEXT PRIMARY KEY,
             level      TEXT NOT NULL,
             target     TEXT NOT NULL,
             project    TEXT,
             created_at TEXT NOT NULL,
             data       TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS journal_target ON journal(target, level, created_at);
         CREATE INDEX IF NOT EXISTS journal_project ON journal(project, level, created_at);
         CREATE INDEX IF NOT EXISTS journal_level ON journal(level, created_at);
         CREATE VIRTUAL TABLE IF NOT EXISTS journal_search USING fts5(
             id UNINDEXED, text,
             tokenize = 'unicode61 remove_diacritics 2'
         );
         CREATE TRIGGER IF NOT EXISTS journal_search_insert AFTER INSERT ON journal BEGIN
             INSERT INTO journal_search (id, text) VALUES (NEW.id, json_extract(NEW.data, '$.text'));
         END;
         CREATE TRIGGER IF NOT EXISTS journal_search_delete AFTER DELETE ON journal BEGIN
             DELETE FROM journal_search WHERE id = OLD.id;
         END;",
    )?;
    Ok(())
}

/// Marcadores do trecho encontrado em [`SearchHit::snippet`]: o app destaca o que fica entre eles.
pub const MARK_START: char = '\u{2}';
pub const MARK_END: char = '\u{3}';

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

/// Campos da tarefa que só o usuário muda ([`Store::update_task`]); quem grava o andamento
/// ([`Store::save_task_state`]) mantém os que estão no banco.
#[derive(Default, serde::Deserialize)]
struct UserFields {
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    chat: bool,
    #[serde(default)]
    meta: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    queue: Vec<crate::model::QueuedMessage>,
    #[serde(default)]
    source: Option<crate::model::WorkItemRef>,
    #[serde(default)]
    related: Vec<crate::model::WorkItemRef>,
    #[serde(default)]
    commented_at: Option<DateTime<Utc>>,
    #[serde(default)]
    closed_at: Option<DateTime<Utc>>,
    /// O estado gravado: não é do usuário, só diz se a tarefa voltou a trabalhar.
    #[serde(default)]
    status: Option<TaskStatus>,
}

/// Quanto o feed `task_changes` guarda: linhas de até 7 dias...
pub const CHANGES_KEEP_DAYS: i64 = 7;
/// ...e no máximo esta quantidade (as mais novas).
pub const CHANGES_MAX_ROWS: u64 = 100_000;

/// Hora de uma linha do feed, num formato que ordena como texto (o corte por idade compara texto).
fn change_time(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
}

fn record_change(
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

/// Bancos de antes do estado `review`: a concluída com a worktree aberta passa para ele, na coluna e no
/// JSON. Não passa por [`upsert_task`] porque nada aconteceu com a tarefa: o feed não ganha linha.
fn migrate_review(conn: &Connection) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE tasks SET status = 'review', data = json_set(data, '$.status', 'review')
         WHERE status = 'completed' AND json_extract(data, '$.worktree.state') = 'active'",
        [],
    )?;
    Ok(())
}

fn insert_event(conn: &Connection, event: &TaskEvent) -> anyhow::Result<()> {
    conn.prepare_cached("INSERT OR REPLACE INTO events (task_id, seq, data) VALUES (?1, ?2, ?3)")?
        .execute(params![event.task_id.to_string(), event.seq as i64, serde_json::to_string(event)?])?;
    Ok(())
}

/// Põe em `task` o que está gravado dos campos do usuário.
fn keep_user_fields(conn: &Connection, task: &mut Task) -> anyhow::Result<()> {
    let stored: Option<String> = conn
        .query_row("SELECT data FROM tasks WHERE id = ?1", [task.id.to_string()], |r| r.get(0))
        .optional()?;
    if let Some(user) = stored.and_then(|data| serde_json::from_str::<UserFields>(&data).ok()) {
        task.pinned = user.pinned;
        task.notes = user.notes;
        task.labels = user.labels;
        task.spec.chat = user.chat;
        task.meta = user.meta;
        task.title = user.title;
        task.queue = user.queue;
        task.spec.source = user.source;
        task.spec.related = user.related;
        task.commented_at = user.commented_at;
        let before = user.status.unwrap_or(task.status);
        task.closed_at = user.closed_at.filter(|_| Task::keeps_closed(before, task.status));
    }
    Ok(())
}

/// O único lugar que grava uma tarefa. Sempre dentro de uma transação de quem chama: lê o estado
/// anterior e, se a tarefa nasceu ou mudou de estado, grava a linha do feed `task_changes` junto,
/// então o feed nunca perde nem inventa uma mudança.
///
/// Não há linha própria para o fim de um turno: continuar uma tarefa parada sempre a leva por
/// `queued`/`running` (`send_message` → `start`), e a volta a um estado final já aparece como
/// mudança de estado. O cliente que precisar do número do turno lê `turns` na tarefa.
fn upsert_task(conn: &Connection, task: &Task) -> anyhow::Result<()> {
    use crate::model::TaskChangeKind;
    let previous: Option<String> = conn
        .query_row("SELECT status FROM tasks WHERE id = ?1", [task.id.to_string()], |r| r.get(0))
        .optional()?;
    conn.execute(
        "INSERT INTO tasks (id, status, created_at, data) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET status = excluded.status, data = excluded.data",
        params![
            task.id.to_string(),
            task.status.as_str(),
            task.created_at.to_rfc3339(),
            serde_json::to_string(task)?
        ],
    )?;
    match previous {
        None => record_change(conn, task.id, TaskChangeKind::Created, None, Some(task.status))?,
        Some(before) if before != task.status.as_str() => {
            record_change(conn, task.id, TaskChangeKind::Status, before.parse().ok(), Some(task.status))?
        }
        Some(_) => {}
    }
    deliveries::task_saved(conn, task)?;
    usage::task_saved(conn, task)?;
    Ok(())
}

/// Token com escopo da API, para um sistema externo (tabela `api_tokens`). O banco guarda só o hash
/// do valor, que aparece uma vez, na criação; quem calcula o hash e sabe o que cada escopo alcança é o
/// daemon.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ApiToken {
    pub id: Uuid,
    pub name: String,
    pub scopes: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

const API_TOKEN_COLUMNS: &str = "id, name, scopes, created_at, last_used_at";

fn api_token_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<anyhow::Result<ApiToken>> {
    let (id, name, scopes, created_at, last_used_at): (String, String, String, String, Option<String>) =
        (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
    Ok((|| {
        Ok(ApiToken {
            id: id.parse()?,
            name,
            scopes: serde_json::from_str(&scopes)?,
            created_at: DateTime::parse_from_rfc3339(&created_at)?.to_utc(),
            last_used_at: last_used_at.map(|t| DateTime::parse_from_rfc3339(&t).map(|t| t.to_utc())).transpose()?,
        })
    })())
}

/// Arquivos `<banco>.lock` (dispositivo, inode) travados por este processo. Só o Unix registra: no
/// Windows a trava é do handle e já recusa a segunda abertura do próprio processo.
static HELD_LOCKS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());

/// Trava exclusiva de [`lock_db`]; sai quando o valor some.
struct DbLock {
    file: Option<std::fs::File>,
    key: (u64, u64),
}

impl Drop for DbLock {
    fn drop(&mut self) {
        // Fecha e tira do registro sob o mesmo mutex: ninguém do processo abre o arquivo no meio.
        let mut held = HELD_LOCKS.lock().unwrap_or_else(|p| p.into_inner());
        drop(self.file.take());
        held.retain(|k| *k != self.key);
    }
}

/// Trava exclusiva ao lado do banco. Dois daemons no mesmo banco se atrapalham: o segundo marcaria
/// como interrompidas as tarefas que o primeiro está rodando.
///
/// É uma trava POSIX (`fcntl` com `F_SETLK`), não `flock`. A `flock` pertence à descrição do arquivo,
/// que um filho criado naquele instante (do `fork` ao `exec`) também segura: fechar o arquivo não a
/// soltava enquanto o daemon criava processos, e a próxima abertura podia falhar. A POSIX é do processo: o filho não a herda e fechar o arquivo a solta na hora. Ela
/// não conflita dentro do mesmo processo, e fechar qualquer descritor do arquivo a solta; por isso o
/// registro [`HELD_LOCKS`] recusa a segunda abertura do processo antes de abrir o arquivo.
#[cfg(unix)]
fn lock_db(path: &Path) -> anyhow::Result<DbLock> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;

    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    let busy = || anyhow::anyhow!("o banco {} já está em uso por outro daemon do agent-vision", path.display());
    let mut held = HELD_LOCKS.lock().unwrap_or_else(|p| p.into_inner());
    if let Ok(meta) = std::fs::metadata(&name)
        && held.contains(&(meta.dev(), meta.ino()))
    {
        return Err(busy());
    }
    let file = std::fs::File::options().create(true).truncate(false).write(true).open(&name)?;
    let meta = file.metadata()?;
    let key = (meta.dev(), meta.ino());
    if held.contains(&key) {
        // Outro processo pôs o arquivo travado daqui no lugar entre as duas consultas: fechar este
        // descritor soltaria a trava de quem a tem, então ele fica aberto.
        std::mem::forget(file);
        return Err(busy());
    }
    // SAFETY: `flock` é uma struct C simples; zerada, com o tipo e a origem preenchidos, pede o
    // arquivo inteiro (`l_start` e `l_len` zero).
    let mut request: libc::flock = unsafe { std::mem::zeroed() };
    request.l_type = libc::F_WRLCK as _;
    request.l_whence = libc::SEEK_SET as _;
    // SAFETY: descritor aberto por `file` e ponteiro para uma struct válida durante a chamada.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &request) } == -1 {
        let err = std::io::Error::last_os_error();
        // A trava de outro processo: `EAGAIN` no Linux, `EACCES` em outros Unix.
        return match err.raw_os_error() {
            Some(libc::EAGAIN | libc::EACCES) => Err(busy()),
            _ => Err(err.into()),
        };
    }
    held.push(key);
    Ok(DbLock { file: Some(file), key })
}

/// No Windows a trava é `LockFileEx` (`File::try_lock`), que pertence ao handle: outro handle, do
/// mesmo processo ou de outro, é recusado, e o handle não passa aos filhos (o Rust abre sem herança).
/// Fechar o arquivo solta a trava; nada vai para [`HELD_LOCKS`].
#[cfg(windows)]
fn lock_db(path: &Path) -> anyhow::Result<DbLock> {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    let file = std::fs::File::options().create(true).truncate(false).write(true).open(&name)?;
    match file.try_lock() {
        Ok(()) => Ok(DbLock { file: Some(file), key: (0, 0) }),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err(anyhow::anyhow!("o banco {} já está em uso por outro daemon do agent-vision", path.display()))
        }
        Err(std::fs::TryLockError::Error(err)) => Err(err.into()),
    }
}

impl Store {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Antes de abrir o banco: nada é lido nem migrado se outro processo já o usa.
        let lock = lock_db(path)?;
        let mut store = Self::init(Connection::open(path)?)?;
        store._lock = Some(lock);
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
             CREATE INDEX IF NOT EXISTS tasks_recent ON tasks(
                 status, coalesce(json_extract(data, '$.finished_at'), created_at) DESC, id DESC
             ) WHERE status = 'completed' AND ifnull(json_extract(data, '$.chat'), 0) = 0
                 AND ifnull(json_extract(data, '$.asking'), 0) = 0;
             CREATE INDEX IF NOT EXISTS tasks_cwd_origin ON tasks(COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd')));
             CREATE INDEX IF NOT EXISTS tasks_parent ON tasks(json_extract(data, '$.parent_id'));
             CREATE INDEX IF NOT EXISTS tasks_source ON tasks(json_extract(data, '$.source.id'));
             CREATE INDEX IF NOT EXISTS tasks_related ON tasks(json_array_length(data, '$.related'));
             -- Envio idempotente: um `client_ref` só aparece numa tarefa, também sob concorrência.
             CREATE UNIQUE INDEX IF NOT EXISTS tasks_client_ref ON tasks(json_extract(data, '$.client_ref'))
                 WHERE json_extract(data, '$.client_ref') IS NOT NULL;
             CREATE INDEX IF NOT EXISTS tasks_terminal ON tasks(json_extract(data, '$.terminal.project'))
                 WHERE json_extract(data, '$.terminal.project') IS NOT NULL;
             -- As execuções dos bots (`meta` `bot.id`), das mais novas às mais antigas: a mesma expressão do filtro
             -- por `meta` e de `bot_overview`.
             CREATE INDEX IF NOT EXISTS tasks_bot ON tasks(json_extract(data, '$.meta.\"bot.id\"'), created_at)
                 WHERE json_extract(data, '$.meta.\"bot.id\"') IS NOT NULL;
             -- Feed durável de mudanças das tarefas, gravado por `upsert_task`/`delete_task`.
             CREATE TABLE IF NOT EXISTS task_changes (
                 seq         INTEGER PRIMARY KEY AUTOINCREMENT,
                 task_id     TEXT NOT NULL,
                 kind        TEXT NOT NULL,
                 from_status TEXT,
                 to_status   TEXT,
                 at          TEXT NOT NULL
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
             CREATE TABLE IF NOT EXISTS templates (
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
                 ok      INTEGER NOT NULL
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
        deliveries::init(&conn)?;
        notes::init(&conn)?;
        assistant::init(&conn)?;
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
        init_journal(&conn)?;
        work::init(&conn)?;
        docbot::init(&conn)?;
        schedules::init(&conn)?;
        migrate_review(&conn)?;
        workspaces::init(&conn)?;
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

    /// Só para os testes: muda a data de um arquivo de sessão no índice.
    #[cfg(test)]
    pub(crate) fn set_session_mtime(&self, id: &str, mtime: i64) {
        self.conn().execute("UPDATE session_files SET mtime = ?2 WHERE id = ?1", params![id, mtime]).unwrap();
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

    /// Grava a tarefa como veio, por cima do que houver. Só para tarefa nova ou sem ninguém mais
    /// mexendo nela (subida do daemon, testes); com a tarefa viva, use [`Store::save_task_state`].
    pub fn save_task(&self, task: &Task) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        upsert_task(&tx, task)?;
        tx.commit()?;
        Ok(())
    }

    /// Grava o andamento da tarefa (o que o daemon sabe: estado, custo, sessão, worktree) e mantém
    /// o que é do usuário (`pinned`, `notes`, `labels`, `meta` e a marca `chat`) como está no banco,
    /// devolvendo esses campos em `task`. Ler e gravar acontecem na mesma transação, então uma
    /// anotação feita enquanto a tarefa roda nunca se perde.
    pub fn save_task_state(&self, task: &mut Task) -> anyhow::Result<()> {
        self.save_task_with_turn(task, 0, &[])
    }

    /// Grava a conta do turno com o andamento correspondente, ou não grava nenhum dos dois.
    /// A posição identifica as parcelas mesmo quando já foram gravadas como parciais.
    pub(crate) fn save_task_with_turn(&self, task: &mut Task, first_part: usize, usage: &[TurnUsage]) -> anyhow::Result<()> {
        self.save_task_usage_state(task, first_part, usage, false)
    }

    pub(crate) fn save_new_task_session(&self, task: &mut Task) -> anyhow::Result<()> {
        self.save_task_usage_state(task, 0, &[], true)
    }

    fn save_task_usage_state(&self, task: &mut Task, first_part: usize, usage: &[TurnUsage], new_session: bool) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        keep_user_fields(&tx, task)?;
        upsert_task(&tx, task)?;
        if new_session {
            usage::claim_session(&tx, task, true)?;
        }
        if !usage.is_empty() {
            usage::record_turn(&tx, task, first_part, usage)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Lê a tarefa, aplica `change` e grava, tudo na mesma transação: o resto da tarefa (estado,
    /// custo...) é sempre o que está no banco, nunca uma cópia lida antes. `change` devolve `false`
    /// para não gravar. `None` se a tarefa não existe; o `bool` diz se gravou.
    pub fn update_task(&self, id: Uuid, change: impl FnOnce(&mut Task) -> bool) -> anyhow::Result<Option<(Task, bool)>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let stored: Option<String> = tx
            .query_row("SELECT data FROM tasks WHERE id = ?1", [id.to_string()], |r| r.get(0))
            .optional()?;
        let Some(data) = stored else { return Ok(None) };
        let mut task: Task = serde_json::from_str(&data)?;
        let changed = change(&mut task);
        if changed {
            upsert_task(&tx, &task)?;
            tx.commit()?;
        }
        Ok(Some((task, changed)))
    }

    pub fn get_task(&self, id: Uuid) -> anyhow::Result<Option<Task>> {
        json_row(&self.read(), "SELECT data FROM tasks WHERE id = ?1", [id.to_string()])
    }

    /// Conta os IDs que começam pelo prefixo, com a mesma visibilidade da lista padrão.
    pub(crate) fn task_prefix_matches(&self, prefix: &str) -> anyhow::Result<(Option<Uuid>, i64)> {
        let prefix = prefix.to_ascii_lowercase();
        if !prefix.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return Ok((None, 0));
        }
        // Os IDs canônicos só contêm caracteres ASCII abaixo de DEL. O intervalo usa o índice do ID.
        let mut sql = String::from("SELECT MIN(id), COUNT(*) FROM tasks WHERE id >= ? AND id < ?");
        let mut args: Vec<Value> = vec![prefix.clone().into(), format!("{prefix}\x7f").into()];
        StoreFilter { chat: Some(false), ..Default::default() }.push_where(&mut sql, &mut args, true);
        let (id, count): (Option<String>, i64) = self.read().query_row(&sql, params_from_iter(args), |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        Ok((id.map(|id| id.parse()).transpose()?, count))
    }

    /// As execuções dos bots para a lista: as `recent` mais novas de cada bot (`meta` `bot.id`), das mais novas às mais
    /// antigas, numa consulta só, e quantas de cada um não assentaram, em outra. A expressão é a do índice `tasks_bot`.
    pub fn bot_overview(
        &self,
        recent: usize,
    ) -> anyhow::Result<std::collections::HashMap<Uuid, (u32, Vec<Task>)>> {
        const BOT: &str = "json_extract(data, '$.meta.\"bot.id\"')";
        let conn = self.read();
        let mut out: std::collections::HashMap<Uuid, (u32, Vec<Task>)> = std::collections::HashMap::new();
        let sql = format!(
            "SELECT bot, data FROM (
                 SELECT {BOT} AS bot, data,
                        ROW_NUMBER() OVER (PARTITION BY {BOT} ORDER BY created_at DESC, id DESC) AS n
                 FROM tasks WHERE {BOT} IS NOT NULL
             ) WHERE n <= ?1 ORDER BY bot, n"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([recent as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (bot, data) = row?;
            // `meta` de fora com um id que não é de bot fica de fora.
            let Ok(bot) = bot.parse::<Uuid>() else { continue };
            out.entry(bot).or_default().1.push(serde_json::from_str(&data)?);
        }
        let sql = format!("SELECT {BOT}, COUNT(*) FROM tasks WHERE {BOT} IS NOT NULL AND status IN {UNSETTLED} GROUP BY 1");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (bot, count) = row?;
            let Ok(bot) = bot.parse::<Uuid>() else { continue };
            out.entry(bot).or_default().0 = u32::try_from(count).unwrap_or(u32::MAX);
        }
        Ok(out)
    }

    /// As tarefas criadas a partir de `since`, menos os chats do painel.
    pub fn tasks_created_since(&self, since: DateTime<Utc>) -> anyhow::Result<Vec<Task>> {
        let mut sql = String::from("SELECT data FROM tasks WHERE created_at >= ?");
        let mut args: Vec<Value> = vec![since.to_rfc3339().into()];
        StoreFilter { chat: Some(false), ..Default::default() }.push_where(&mut sql, &mut args, true);
        json_rows(&self.read(), &sql, params_from_iter(args))
    }

    /// Recorte do Início independente do cursor do histórico. Uma única leitura para
    /// que uma tarefa que acabou não suma entre a consulta de ativas e a de recentes.
    pub fn dashboard_tasks(&self) -> anyhow::Result<Vec<crate::TaskSummary>> {
        let sql = Self::dashboard_sql();
        let mut rows: Vec<crate::TaskSummary> = json_rows(&self.read(), &sql, [])?;
        for row in &mut rows {
            row.meta.retain(|key, _| key == "bot.id");
            if !row.asking && row.status != TaskStatus::Failed {
                row.summary = None;
            }
        }
        Ok(rows)
    }

    fn dashboard_sql() -> String {
        format!(
            "WITH recentes AS (
                SELECT id FROM tasks WHERE status = 'completed'
                  AND ifnull(json_extract(data, '$.chat'), 0) = 0
                  AND ifnull(json_extract(data, '$.asking'), 0) = 0
                ORDER BY coalesce(json_extract(data, '$.finished_at'), created_at) DESC, id DESC LIMIT 5
             ), pendentes AS (
                SELECT id FROM tasks WHERE status IN {UNSETTLED} OR status = 'review'
                UNION ALL SELECT id FROM tasks WHERE json_extract(data, '$.asking') = 1
                UNION ALL SELECT id FROM tasks WHERE status = 'failed'
                  AND id NOT IN (SELECT json_extract(data, '$.retry_of') FROM tasks
                      WHERE json_extract(data, '$.retry_of') IS NOT NULL AND ifnull(json_extract(data, '$.chat'), 0) = 0)
             )
             SELECT data FROM tasks WHERE id IN (SELECT id FROM pendentes UNION ALL SELECT id FROM recentes)
               AND ifnull(json_extract(data, '$.chat'), 0) = 0
             ORDER BY created_at DESC, id DESC"
        )
    }

    /// Mais recentes primeiro. Com `before`, só as criadas antes dessa tarefa.
    pub fn list_tasks(
        &self,
        limit: usize,
        before: Option<&Task>,
        filter: &StoreFilter,
    ) -> anyhow::Result<Vec<Task>> {
        let conn = self.read();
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
        json_rows(&conn, &sql, params_from_iter(args))
    }

    /// Contagem por status do que o filtro deixa passar; o `status` do filtro é ignorado.
    /// Chamadas de ferramenta por agent nas tarefas criadas a partir de `since`, das mais usadas.
    pub fn tool_usage(&self, since: DateTime<Utc>, limit: usize) -> anyhow::Result<Vec<ToolUsage>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT json_extract(t.data, '$.agent'), json_extract(e.data, '$.name'), COUNT(*), COUNT(DISTINCT e.task_id)
             FROM events e JOIN tasks t ON t.id = e.task_id
             WHERE json_extract(e.data, '$.type') = 'tool_call' AND t.created_at >= ?1
             GROUP BY 1, 2
             ORDER BY 3 DESC, 2
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![since.to_rfc3339(), limit as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (agent, tool, calls, tasks) = row?;
            let (Some(agent), Some(tool)) = (agent_of(&agent), tool) else {
                continue;
            };
            out.push(ToolUsage { agent, tool, calls: calls as u64, tasks: tasks as u64 });
        }
        Ok(out)
    }

    /// Chamadas de ferramenta por agent nas sessões locais com uso a partir de `since`; `tasks` conta sessões.
    pub fn session_tool_usage(&self, since: DateTime<Utc>, limit: usize) -> anyhow::Result<Vec<ToolUsage>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT t.agent, t.tool, SUM(t.calls), COUNT(DISTINCT COALESCE(f.root, f.parent, t.id))
             FROM session_tools t JOIN session_files f ON f.agent = t.agent AND f.id = t.id
             WHERE f.skipped = 0 AND t.hour >= ?1
             GROUP BY 1, 2
             ORDER BY 3 DESC, 2
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![since.format("%Y-%m-%dT%H").to_string(), limit as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (agent, tool, calls, sessions) = row?;
            let Some(agent) = agent_of(&agent) else { continue };
            out.push(ToolUsage { agent, tool, calls: calls as u64, tasks: sessions as u64 });
        }
        Ok(out)
    }

    /// Tarefas, falhas e custo por preset desde `since`.
    pub fn preset_usage(&self, since: DateTime<Utc>) -> anyhow::Result<Vec<crate::model::PresetUsage>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT json_extract(data, '$.preset_id'), COUNT(*), SUM(status = 'failed'), TOTAL(json_extract(data, '$.cost_usd')),
                    TOTAL(json_extract(data, '$.api_equivalent_usd'))
             FROM tasks
             WHERE json_extract(data, '$.preset_id') IS NOT NULL AND created_at >= ?1
             GROUP BY 1 ORDER BY 4 DESC",
        )?;
        let rows = stmt.query_map(params![since.to_rfc3339()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, f64>(3)?, r.get::<_, f64>(4)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, tasks, failed, cost, api) = row?;
            let Ok(preset_id) = Uuid::parse_str(&id) else { continue };
            out.push(crate::model::PresetUsage {
                preset_id,
                tasks: tasks as u64,
                failed: failed as u64,
                cost_usd: cost,
                api_equivalent_usd: api,
            });
        }
        Ok(out)
    }

    /// Tarefas cuja worktree foi mesclada com um destes commits.
    pub fn tasks_by_merge_commit(&self, commits: &[String]) -> anyhow::Result<Vec<Task>> {
        if commits.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; commits.len()].join(",");
        json_rows(
            &self.read(),
            &format!("SELECT data FROM tasks WHERE json_extract(data, '$.worktree.commit') IN ({marks})"),
            params_from_iter(commits.iter()),
        )
    }

    /// Consumo (gasto mais equivalente em API) das tarefas criadas a partir de `since`, para os tetos diários.
    /// Soma também o diário (resumos, panoramas e falas com custo).
    pub fn cost_since(&self, since: DateTime<Utc>) -> anyhow::Result<f64> {
        Ok(self.read().query_row(
            &format!(
                "SELECT (SELECT TOTAL(json_extract(data, '$.cost_usd')) + TOTAL(json_extract(data, '$.api_equivalent_usd'))
                         FROM tasks WHERE created_at >= ?1)
                      + (SELECT TOTAL(json_extract(data, '$.cost_usd')) FROM journal
                         WHERE {JOURNAL_SPEND} AND created_at >= ?1)"
            ),
            [since.to_rfc3339()],
            |r| r.get(0),
        )?)
    }

    /// Consumo das tarefas criadas a partir de `since` dentro da pasta `root` (ela ou subpastas), mais o
    /// do diário do projeto dessa pasta ou de projetos abaixo dela.
    pub fn cost_since_in(&self, since: DateTime<Utc>, root: &str) -> anyhow::Result<f64> {
        let root = crate::paths::trim_end(root);
        let (inside, _) = separator_range(root);
        Ok(self.read().query_row(
            &format!(
                "SELECT (SELECT TOTAL(json_extract(data, '$.cost_usd')) + TOTAL(json_extract(data, '$.api_equivalent_usd')) FROM tasks
                         WHERE created_at >= ?1
                           AND (COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd')) = ?2 OR substr(COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd')), 1, length(?3)) = ?3))
                      + (SELECT TOTAL(json_extract(data, '$.cost_usd')) FROM journal
                         WHERE {JOURNAL_SPEND} AND created_at >= ?1
                           AND (project = ?2 OR substr(project, 1, length(?3)) = ?3))"
            ),
            rusqlite::params![since.to_rfc3339(), root, inside],
            |r| r.get(0),
        )?)
    }

    /// Tarefas concluídas ou com falha que terminaram a partir de `since`, das mais recentes, para
    /// a estimativa de custo e duração. `filter` restringe pasta e agent (o resto é ignorado);
    /// `model` e `preset_id`, quando vierem, também precisam bater.
    pub fn estimate_samples(
        &self,
        since: DateTime<Utc>,
        filter: &StoreFilter,
        model: Option<&str>,
        preset_id: Option<Uuid>,
        limit: usize,
    ) -> anyhow::Result<Vec<EstimateSample>> {
        let conn = self.read();
        let mut sql = format!(
            "SELECT status IN {SUCCEEDED},
                    json_extract(data, '$.cost_usd'),
                    CASE WHEN json_extract(data, '$.cost_usd') IS NULL AND json_extract(data, '$.api_equivalent_usd') IS NULL THEN NULL
                         ELSE COALESCE(json_extract(data, '$.cost_usd'), 0) + COALESCE(json_extract(data, '$.api_equivalent_usd'), 0) END,
                    (julianday(json_extract(data, '$.finished_at')) - julianday(json_extract(data, '$.started_at'))) * 86400
             FROM tasks
             WHERE (status IN {SUCCEEDED} OR status = 'failed')
               AND julianday(json_extract(data, '$.finished_at')) >= julianday(?)",
        );
        let mut args: Vec<Value> = vec![since.to_rfc3339().into()];
        let scope = StoreFilter {
            within: filter.within.clone(),
            exclude: filter.exclude.clone(),
            agent: filter.agent,
            ..StoreFilter::default()
        };
        scope.push_where(&mut sql, &mut args, false);
        if let Some(model) = model {
            sql.push_str(" AND json_extract(data, '$.model') = ?");
            args.push(model.to_owned().into());
        }
        if let Some(preset) = preset_id {
            sql.push_str(" AND json_extract(data, '$.preset_id') = ?");
            args.push(preset.to_string().into());
        }
        sql.push_str(" ORDER BY julianday(json_extract(data, '$.finished_at')) DESC LIMIT ?");
        args.push((limit as i64).into());
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), |r| {
            Ok(EstimateSample {
                completed: r.get(0)?,
                cost_usd: r.get(1)?,
                consumed_usd: r.get(2)?,
                duration_s: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Uso do diário por dia (no fuso pedido), provedor, modelo e projeto, das entradas criadas a partir de
    /// `since`. Os trechos ficam de fora: o custo deles já está no resumo.
    pub fn journal_usage(&self, since: DateTime<Utc>, tz_offset_minutes: i32) -> anyhow::Result<Vec<UsageRow>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!(
            "SELECT date(created_at, ?1) AS day,
                    json_extract(data, '$.provider') AS provider,
                    json_extract(data, '$.model') AS model,
                    COALESCE(project, '') AS cwd,
                    COUNT(*),
                    TOTAL(json_extract(data, '$.cost_usd')),
                    TOTAL(json_extract(data, '$.tokens_in')),
                    TOTAL(json_extract(data, '$.tokens_out')),
                    TOTAL(CASE WHEN json_extract(data, '$.cost_estimated') THEN json_extract(data, '$.cost_usd') END),
                    TOTAL(CASE WHEN json_extract(data, '$.cost_usd') IS NULL
                               THEN COALESCE(json_extract(data, '$.tokens_in'), 0) + COALESCE(json_extract(data, '$.tokens_out'), 0) END)
             FROM journal
             WHERE {JOURNAL_SPEND} AND created_at >= ?2
             GROUP BY day, provider, model, cwd
             ORDER BY day, provider, model, cwd"
        ))?;
        let modifier = format!("{tz_offset_minutes:+} minutes");
        let rows = stmt.query_map(params![modifier, since.to_rfc3339()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, f64>(5)?,
                r.get::<_, f64>(6)?,
                r.get::<_, f64>(7)?,
                r.get::<_, f64>(8)?,
                r.get::<_, f64>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (day, provider, model, cwd, entries, cost_usd, tokens_in, tokens_out, estimated_usd, unpriced) = row?;
            // `cli:<agent>`: a linha é do agent daquela CLI.
            let agent = provider.as_deref().and_then(|p| p.strip_prefix("cli:")).and_then(agent_of);
            out.push(UsageRow {
                day,
                agent,
                model: model.filter(|m| !m.is_empty()),
                cwd,
                tasks: entries as u64,
                failed: 0,
                cancelled: 0,
                cost_usd,
                duration_s: 0.0,
                tokens_in: tokens_in as u64,
                tokens_out: tokens_out as u64,
                api_equivalent_usd: 0.0,
                estimated_usd,
                source: crate::model::UsageSource::Journal,
                unpriced_tokens: unpriced as u64,
                provider,
                project: None,
            });
        }
        Ok(out)
    }

    /// Tarefas criadas a partir de `since` por dia da semana e hora (no fuso pedido).
    pub fn task_hours(&self, since: DateTime<Utc>, tz_offset_minutes: i32) -> anyhow::Result<Vec<HourActivity>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT CAST(strftime('%w', created_at, ?1) AS INTEGER), CAST(strftime('%H', created_at, ?1) AS INTEGER), COUNT(*)
             FROM tasks WHERE created_at >= ?2
             GROUP BY 1, 2 ORDER BY 1, 2",
        )?;
        let modifier = format!("{tz_offset_minutes:+} minutes");
        let rows = stmt.query_map(params![modifier, since.to_rfc3339()], hour_activity)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Sessões locais com uso em cada dia da semana e hora (no fuso pedido) a partir de `since`.
    pub fn session_hours(&self, since: DateTime<Utc>, tz_offset_minutes: i32) -> anyhow::Result<Vec<HourActivity>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT CAST(strftime('%w', u.hour || ':00:00', ?1) AS INTEGER),
                    CAST(strftime('%H', u.hour || ':00:00', ?1) AS INTEGER),
                    COUNT(DISTINCT u.agent || ' ' || COALESCE(f.root, f.parent, u.id) || ' ' || u.hour)
             FROM session_usage u JOIN session_files f ON f.agent = u.agent AND f.id = u.id
             WHERE f.skipped = 0 AND u.hour >= ?2
             GROUP BY 1, 2 ORDER BY 1, 2",
        )?;
        let modifier = format!("{tz_offset_minutes:+} minutes");
        let rows = stmt.query_map(params![modifier, since.format("%Y-%m-%dT%H").to_string()], hour_activity)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// As tarefas criadas a partir de `since` que mais custaram (gasto ou equivalente em API).
    pub fn costliest_tasks(&self, since: DateTime<Utc>, limit: usize) -> anyhow::Result<Vec<Task>> {
        json_rows(
            &self.read(),
            "SELECT data FROM tasks
             WHERE created_at >= ?1
               AND COALESCE(json_extract(data, '$.cost_usd'), 0) + COALESCE(json_extract(data, '$.api_equivalent_usd'), 0) > 0
             ORDER BY COALESCE(json_extract(data, '$.cost_usd'), 0) + COALESCE(json_extract(data, '$.api_equivalent_usd'), 0) DESC
             LIMIT ?2",
            params![since.to_rfc3339(), limit as i64],
        )
    }

    pub fn task_counts(&self, filter: &StoreFilter) -> anyhow::Result<TaskCounts> {
        let conn = self.read();
        let mut sql = String::from("SELECT status, COUNT(*) FROM tasks WHERE 1");
        let mut args = Vec::new();
        filter.push_where(&mut sql, &mut args, false);
        sql.push_str(" GROUP BY status");
        let mut stmt = conn.prepare(&sql)?;
        let mut counts = TaskCounts::default();
        let rows = stmt.query_map(params_from_iter(args), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (status, n) = row?;
            let n = n as u64;
            match status.parse::<TaskStatus>() {
                Ok(TaskStatus::Queued) => counts.queued = n,
                Ok(TaskStatus::Running) => counts.running = n,
                Ok(TaskStatus::Waiting) => counts.waiting = n,
                Ok(TaskStatus::Blocked) => counts.blocked = n,
                Ok(TaskStatus::Review) => counts.review = n,
                Ok(TaskStatus::Completed) => counts.completed = n,
                Ok(TaskStatus::Failed) => counts.failed = n,
                Ok(TaskStatus::Cancelled) => counts.cancelled = n,
                Err(_) => {}
            }
        }
        Ok(counts)
    }

    /// Etiquetas em uso e quantas tarefas têm cada uma, das mais usadas às menos usadas.
    pub fn labels(&self) -> anyhow::Result<Vec<LabelCount>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT l.value, COUNT(*) FROM tasks, json_each(ifnull(json_extract(tasks.data, '$.labels'), '[]')) AS l
             GROUP BY l.value ORDER BY COUNT(*) DESC, l.value",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(LabelCount { label: r.get(0)?, count: r.get::<_, i64>(1)? as u64 })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Tarefas do usuário (sem pai) encerradas antes de `before`. As que aguardam revisão só
    /// entram com `include_review`.
    pub fn prune_candidates(&self, before: DateTime<Utc>, include_review: bool) -> anyhow::Result<Vec<Task>> {
        let review = if include_review { ", 'review'" } else { "" };
        json_rows(
            &self.read(),
            &format!(
                "SELECT data FROM tasks
                 WHERE status IN ('completed', 'failed', 'cancelled'{review})
                   AND json_extract(data, '$.parent_id') IS NULL
                   AND julianday(ifnull(json_extract(data, '$.finished_at'), created_at)) < julianday(?1)
                 ORDER BY created_at"
            ),
            [before.to_rfc3339()],
        )
    }

    /// Apaga a tarefa e seus eventos. Retorna `false` se ela não existia.
    pub fn delete_task(&self, id: Uuid) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM events WHERE task_id = ?1", [id.to_string()])?;
        deliveries::task_deleted(&tx, id)?;
        notes::task_deleted(&tx, id)?;
        assistant::task_deleted(&tx, id)?;
        let previous: Option<String> = tx
            .query_row("DELETE FROM tasks WHERE id = ?1 RETURNING status", [id.to_string()], |r| r.get(0))
            .optional()?;
        if let Some(status) = &previous {
            record_change(&tx, id, crate::model::TaskChangeKind::Deleted, status.parse().ok(), None)?;
        }
        tx.commit()?;
        Ok(previous.is_some())
    }

    /// As tarefas delegadas pelos terminais do projeto, da mais antiga à mais nova.
    pub fn terminal_tasks(&self, project: &str) -> anyhow::Result<Vec<Task>> {
        // A mesma expressão do índice `tasks_terminal`.
        json_rows(&self.read(), "SELECT data FROM tasks WHERE json_extract(data, '$.terminal.project') = ?1 ORDER BY rowid", [project])
    }

    /// A tarefa enviada com este `client_ref`, se houver.
    pub fn task_by_client_ref(&self, client_ref: &str) -> anyhow::Result<Option<Task>> {
        // A mesma expressão do índice `tasks_client_ref`.
        json_row(&self.read(), "SELECT data FROM tasks WHERE json_extract(data, '$.client_ref') = ?1", [client_ref])
    }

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

    /// Grava um token com escopo (só o `hash`). `false` se já há `max` tokens: a contagem e a
    /// inserção acontecem na mesma transação.
    pub fn insert_api_token(&self, token: &ApiToken, hash: &str, max: usize) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM api_tokens", [], |r| r.get(0))?;
        if count as usize >= max {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO api_tokens (id, name, hash, scopes, created_at, last_used_at) VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![
                token.id.to_string(),
                token.name,
                hash,
                serde_json::to_string(&token.scopes)?,
                token.created_at.to_rfc3339()
            ],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Os tokens com escopo, mais antigos primeiro (sem o hash).
    pub fn list_api_tokens(&self) -> anyhow::Result<Vec<ApiToken>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!("SELECT {API_TOKEN_COLUMNS} FROM api_tokens ORDER BY created_at, id"))?;
        let rows = stmt.query_map([], api_token_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row??);
        }
        Ok(out)
    }

    /// O token cujo hash é `hash`, se existir.
    pub fn api_token_by_hash(&self, hash: &str) -> anyhow::Result<Option<ApiToken>> {
        let conn = self.read();
        let row = conn
            .query_row(&format!("SELECT {API_TOKEN_COLUMNS} FROM api_tokens WHERE hash = ?1"), [hash], api_token_row)
            .optional()?;
        row.transpose()
    }

    /// Revoga (apaga) o token. `false` se ele não existia.
    pub fn delete_api_token(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM api_tokens WHERE id = ?1", [id.to_string()])? > 0)
    }

    /// Marca o último uso do token.
    pub fn touch_api_token(&self, id: Uuid, at: DateTime<Utc>) -> anyhow::Result<()> {
        self.conn()
            .execute("UPDATE api_tokens SET last_used_at = ?2 WHERE id = ?1", params![id.to_string(), at.to_rfc3339()])?;
        Ok(())
    }

    /// Retorna `false` se já havia um projeto com o mesmo caminho.
    pub fn insert_project(&self, project: &Project) -> anyhow::Result<bool> {
        let inserted = self.conn().execute(
            "INSERT INTO projects (id, path, data) VALUES (?1, ?2, ?3) ON CONFLICT(path) DO NOTHING",
            params![project.id.to_string(), project.path, serde_json::to_string(project)?],
        )?;
        Ok(inserted > 0)
    }

    pub fn update_project(&self, project: &Project) -> anyhow::Result<()> {
        self.conn().execute(
            "UPDATE projects SET data = ?2 WHERE id = ?1",
            params![project.id.to_string(), serde_json::to_string(project)?],
        )?;
        Ok(())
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

    pub fn list_connections(&self) -> anyhow::Result<Vec<McpConnection>> {
        let conn = self.read();
        let mut stmt = conn.prepare("SELECT data FROM connections ORDER BY name")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            match serde_json::from_str(&row?) {
                Ok(connection) => out.push(connection),
                Err(e) => tracing::warn!("conexão ilegível no banco ignorada: {e}"),
            }
        }
        Ok(out)
    }

    /// Grava a conexão; com `previous` diferente do nome novo, apaga a antiga na mesma transação.
    pub fn save_connection(&self, connection: &McpConnection, previous: Option<&str>) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        if let Some(previous) = previous.filter(|p| *p != connection.name) {
            tx.execute("DELETE FROM connections WHERE name = ?1", [previous])?;
        }
        tx.execute(
            "INSERT INTO connections (name, data) VALUES (?1, ?2) ON CONFLICT(name) DO UPDATE SET data = excluded.data",
            params![connection.name, serde_json::to_string(connection)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_connection(&self, name: &str) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM connections WHERE name = ?1", [name])? > 0)
    }

    // ---- Diário (decisão 0014) ----

    pub fn insert_journal(&self, entry: &crate::journal::JournalEntry) -> anyhow::Result<()> {
        self.conn().execute(
            "INSERT INTO journal (id, level, target, project, created_at, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                entry.id.to_string(),
                entry.level.as_str(),
                entry.target.key(),
                entry.project,
                entry.created_at.to_rfc3339(),
                serde_json::to_string(entry)?,
            ],
        )?;
        Ok(())
    }

    /// Entradas do diário, das mais novas para as mais antigas.
    pub fn journal(&self, filter: &crate::journal::JournalFilter) -> anyhow::Result<Vec<crate::journal::JournalEntry>> {
        let mut sql = String::from("SELECT j.data FROM journal j WHERE 1 = 1");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        let mut arg = |sql: &mut String, clause: &str, value: Box<dyn rusqlite::ToSql>| {
            args.push(value);
            sql.push_str(&clause.replace('?', &format!("?{}", args.len())));
        };
        if let Some(level) = filter.level {
            arg(&mut sql, " AND j.level = ?", Box::new(level.as_str()));
        }
        if let Some(target) = &filter.target {
            arg(&mut sql, " AND j.target = ?", Box::new(target.clone()));
        }
        if let Some(project) = &filter.project {
            arg(&mut sql, " AND j.project = ?", Box::new(project.clone()));
        }
        if let Some(since) = filter.since {
            arg(&mut sql, " AND j.created_at >= ?", Box::new(since.to_rfc3339()));
        }
        if let Some(until) = filter.until {
            arg(&mut sql, " AND j.created_at < ?", Box::new(until.to_rfc3339()));
        }
        if let Some(query) = filter.query.as_deref().and_then(fts_query) {
            arg(&mut sql, " AND j.id IN (SELECT id FROM journal_search WHERE journal_search MATCH ?)", Box::new(query));
        }
        let limit = filter.limit.clamp(1, 1000);
        sql.push_str(&format!(" ORDER BY j.created_at DESC, j.rowid DESC LIMIT {limit}"));
        let conn = self.read();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter().map(|a| a.as_ref())), |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            match serde_json::from_str(&row?) {
                Ok(entry) => out.push(entry),
                Err(e) => tracing::warn!("entrada do diário ilegível: {e}"),
            }
        }
        Ok(out)
    }

    pub fn journal_entry(&self, id: Uuid) -> anyhow::Result<Option<crate::journal::JournalEntry>> {
        json_row(&self.read(), "SELECT data FROM journal WHERE id = ?1", [id.to_string()])
    }

    pub fn delete_journal(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM journal WHERE id = ?1", [id.to_string()])? > 0)
    }

    /// Apaga as falas mais antigas que `before`. Resumos e panoramas ficam até o usuário apagar.
    pub fn prune_journal_speeches(&self, before: DateTime<Utc>) -> anyhow::Result<usize> {
        Ok(self.conn().execute(
            "DELETE FROM journal WHERE level = 'speech' AND created_at < ?1",
            [before.to_rfc3339()],
        )?)
    }

    /// A maior versão de um nível numa origem (0 se não há nenhuma).
    pub fn journal_version(&self, target: &str, level: crate::journal::JournalLevel) -> anyhow::Result<u32> {
        let version: Option<i64> = self.read().query_row(
            "SELECT MAX(json_extract(data, '$.version')) FROM journal WHERE target = ?1 AND level = ?2",
            params![target, level.as_str()],
            |r| r.get(0),
        )?;
        Ok(version.unwrap_or(0) as u32)
    }

    /// Guarda uma chamada de ferramenta e, de vez em quando, apaga as mais antigas que `keep_days`.
    pub fn record_tool_call(&self, call: &ToolCallRecord, keep_days: i64) -> anyhow::Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO tool_calls (at, origin, task_id, source, tool, ms, ok) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                Utc::now().to_rfc3339(),
                call.origin,
                call.task_id.map(|id| id.to_string()),
                call.source,
                call.tool,
                call.ms as i64,
                call.ok,
            ],
        )?;
        if conn.last_insert_rowid() % 500 == 0 {
            let before = (Utc::now() - chrono::Duration::days(keep_days)).to_rfc3339();
            conn.execute("DELETE FROM tool_calls WHERE at < ?1", [before])?;
        }
        Ok(())
    }

    /// Uso por fonte e ferramenta desde `since`, da mais chamada para a menos.
    pub fn connection_tool_usage(&self, since: DateTime<Utc>) -> anyhow::Result<Vec<ConnectionToolUsage>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT source, tool, COUNT(*), SUM(ok = 0), CAST(AVG(ms) AS INTEGER), MAX(at), SUM(origin = 'terminal')
             FROM tool_calls WHERE at >= ?1 GROUP BY source, tool ORDER BY COUNT(*) DESC, source, tool",
        )?;
        let rows = stmt.query_map([since.to_rfc3339()], |r| {
            Ok(ConnectionToolUsage {
                source: r.get(0)?,
                tool: r.get(1)?,
                calls: r.get::<_, i64>(2)? as u64,
                errors: r.get::<_, i64>(3)? as u64,
                avg_ms: r.get::<_, i64>(4)? as u64,
                last_at: r.get::<_, String>(5)?.parse().unwrap_or_else(|_| Utc::now()),
                terminal_calls: r.get::<_, i64>(6)? as u64,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn list_projects(&self) -> anyhow::Result<Vec<Project>> {
        json_rows(&self.read(), "SELECT data FROM projects ORDER BY path", [])
    }

    /// Apaga o projeto e os serviços dele. Retorna `false` se o projeto não existia.
    pub fn delete_project(&self, id: Uuid) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM services WHERE project_id = ?1", [id.to_string()])?;
        workspaces::unlink_project(&tx, id)?;
        let removed = tx.execute("DELETE FROM projects WHERE id = ?1", [id.to_string()])?;
        tx.commit()?;
        Ok(removed > 0)
    }

    /// Serviços de um projeto (ou de todos, com `None`), por nome.
    pub fn list_services(&self, project_id: Option<Uuid>) -> anyhow::Result<Vec<ServiceConfig>> {
        json_rows(
            &self.read(),
            "SELECT data FROM services WHERE ?1 IS NULL OR project_id = ?1 ORDER BY name COLLATE NOCASE",
            [project_id.map(|id| id.to_string())],
        )
    }

    pub fn get_service(&self, id: Uuid) -> anyhow::Result<Option<ServiceConfig>> {
        json_row(&self.read(), "SELECT data FROM services WHERE id = ?1", [id.to_string()])
    }

    /// Grava o serviço. Retorna `false` se outro serviço do projeto já usa o nome.
    pub fn save_service(&self, service: &ServiceConfig) -> anyhow::Result<bool> {
        inserted_unless_taken(self.conn().execute(
            "INSERT INTO services (id, project_id, name, data) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET project_id = excluded.project_id, name = excluded.name, data = excluded.data",
            params![
                service.id.to_string(),
                service.project_id.to_string(),
                service.input.name,
                serde_json::to_string(service)?
            ],
        ))
    }

    pub fn delete_service(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM services WHERE id = ?1", [id.to_string()])? > 0)
    }

    pub fn list_presets(&self) -> anyhow::Result<Vec<Preset>> {
        json_rows(&self.read(), "SELECT data FROM presets ORDER BY name COLLATE NOCASE", [])
    }

    /// Grava o preset. Retorna `false` se outro preset já usa o nome.
    pub fn save_preset(&self, preset: &Preset) -> anyhow::Result<bool> {
        inserted_unless_taken(self.conn().execute(
            "INSERT INTO presets (id, name, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, data = excluded.data",
            params![preset.id.to_string(), preset.name, serde_json::to_string(preset)?],
        ))
    }

    pub fn delete_preset(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM presets WHERE id = ?1", [id.to_string()])? > 0)
    }

    pub fn list_templates(&self) -> anyhow::Result<Vec<TaskTemplate>> {
        json_rows(&self.read(), "SELECT data FROM templates ORDER BY name COLLATE NOCASE", [])
    }

    /// Grava o modelo. Retorna `false` se outro modelo já usa o nome.
    pub fn save_template(&self, template: &TaskTemplate) -> anyhow::Result<bool> {
        inserted_unless_taken(self.conn().execute(
            "INSERT INTO templates (id, name, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, data = excluded.data",
            params![template.id.to_string(), template.input.name, serde_json::to_string(template)?],
        ))
    }

    pub fn delete_template(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM templates WHERE id = ?1", [id.to_string()])? > 0)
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
        json_rows(
            &self.read(),
            "SELECT data FROM tasks WHERE id = ?1 OR json_extract(data, '$.root_id') = ?1
             ORDER BY created_at, id",
            [root.to_string()],
        )
    }

    pub fn tasks_with_status(&self, status: TaskStatus) -> anyhow::Result<Vec<Task>> {
        json_rows(&self.read(), "SELECT data FROM tasks WHERE status = ?1", [status.as_str()])
    }

    /// Tarefas cuja worktree ainda existe, das mais antigas às mais novas.
    pub fn tasks_with_open_worktree(&self) -> anyhow::Result<Vec<Task>> {
        json_rows(
            &self.read(),
            "SELECT data FROM tasks WHERE json_extract(data, '$.worktree.state') = 'active' ORDER BY created_at",
            [],
        )
    }

    /// Busca de texto em tarefas e eventos. Devolve as tarefas na ordem de relevância, cada uma
    /// com até 3 trechos.
    pub fn search(&self, text: &str, limit: usize) -> anyhow::Result<Vec<SearchResult>> {
        self.search_in(text, limit, &StoreFilter::default())
    }

    pub(crate) fn search_in(&self, text: &str, limit: usize, scope: &StoreFilter) -> anyhow::Result<Vec<SearchResult>> {
        let Some(query) = fts_query(text) else {
            return Ok(Vec::new());
        };
        let conn = self.read();
        let mut sql = String::from(
            "SELECT s.task_id, s.seq, s.kind, snippet(search, 3, ?2, ?3, '…', 16), t.data
             FROM search s JOIN tasks t ON t.id = s.task_id WHERE search MATCH ?1",
        );
        let mut args = vec![Value::from(query), MARK_START.to_string().into(), MARK_END.to_string().into()];
        scope.push_where(&mut sql, &mut args, false);
        sql.push_str(" ORDER BY rank LIMIT 500");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(
            params_from_iter(args),
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )?;
        let mut out: Vec<SearchResult> = Vec::new();
        for row in rows {
            let (task_id, seq, kind, snippet, data) = row?;
            let hit = SearchHit { seq: seq as u64, kind, snippet };
            if let Some(result) = out.iter_mut().find(|r| r.task.id.to_string() == task_id) {
                if result.hits.len() < 3 {
                    result.hits.push(hit);
                }
                continue;
            }
            if out.len() >= limit {
                continue;
            }
            out.push(SearchResult { task: serde_json::from_str(&data)?, hits: vec![hit] });
        }
        Ok(out)
    }

    pub fn append_event(&self, event: &TaskEvent) -> anyhow::Result<()> {
        self.append_events(std::slice::from_ref(event))
    }

    /// Grava vários eventos numa transação só (um único fsync do WAL).
    pub fn append_events(&self, events: &[TaskEvent]) -> anyhow::Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for event in events {
            insert_event(&tx, event)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Tamanho do arquivo do banco (páginas × tamanho), sem o WAL.
    /// Devolve ao sistema o espaço das linhas apagadas (o SQLite, sozinho, só reaproveita as páginas
    /// e o arquivo nunca encolhe). Retorna quantos bytes o banco perdeu.
    ///
    /// Com `auto_vacuum = INCREMENTAL` solta as páginas livres, o que é rápido. Um banco criado antes
    /// dessa opção é reescrito uma vez (`VACUUM`) para passar a tê-la: demora e segura a gravação
    /// enquanto roda, por isso só é chamado depois de uma limpeza que apagou tarefas.
    pub fn compact(&self) -> anyhow::Result<u64> {
        let conn = self.conn();
        let size = |conn: &Connection| -> anyhow::Result<u64> {
            let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
            let page: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
            Ok((pages * page) as u64)
        };
        // Os PRAGMAs daqui devolvem linhas; é preciso ler todas para eles terminarem.
        let drain = |sql: &str| -> anyhow::Result<()> {
            let mut stmt = conn.prepare(sql)?;
            let mut rows = stmt.query([])?;
            while rows.next()?.is_some() {}
            Ok(())
        };
        let before = size(&conn)?;
        let incremental: i64 = conn.query_row("PRAGMA auto_vacuum", [], |r| r.get(0))?;
        if incremental == 2 {
            drain("PRAGMA incremental_vacuum")?;
        } else {
            conn.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;")?;
        }
        // O que foi solto só sai do disco quando o WAL é aplicado e truncado.
        drain("PRAGMA wal_checkpoint(TRUNCATE)")?;
        Ok(before.saturating_sub(size(&conn)?))
    }

    pub fn size_bytes(&self) -> anyhow::Result<u64> {
        let conn = self.read();
        let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let size: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        Ok((pages * size) as u64)
    }

    pub fn last_seq(&self, task_id: Uuid) -> anyhow::Result<u64> {
        let seq: Option<i64> = self.read().query_row(
            "SELECT MAX(seq) FROM events WHERE task_id = ?1",
            [task_id.to_string()],
            |r| r.get(0),
        )?;
        Ok(seq.unwrap_or(0) as u64)
    }

    /// Os últimos `n` eventos, em ordem.
    pub fn tail_events(&self, task_id: Uuid, n: usize) -> anyhow::Result<Vec<TaskEvent>> {
        json_rows(
            &self.read(),
            "SELECT data FROM (SELECT seq, data FROM events WHERE task_id = ?1 ORDER BY seq DESC LIMIT ?2)
             ORDER BY seq",
            params![task_id.to_string(), n as i64],
        )
    }

    /// Eventos com `seq > after`, em ordem.
    pub fn events(&self, task_id: Uuid, after: Option<u64>) -> anyhow::Result<Vec<TaskEvent>> {
        let after = after.map(|a| a as i64).unwrap_or(-1);
        json_rows(
            &self.read(),
            "SELECT data FROM events WHERE task_id = ?1 AND seq > ?2 ORDER BY seq",
            params![task_id.to_string(), after],
        )
    }

    /// O último evento da tarefa com esta tag `type` do [`crate::model::EventKind`] (`terminal`,
    /// `session_started`...), sem ler os outros.
    pub fn last_event_of_type(&self, task_id: Uuid, kind: &str) -> anyhow::Result<Option<TaskEvent>> {
        json_row(
            &self.read(),
            "SELECT data FROM events WHERE task_id = ?1 AND json_extract(data, '$.type') = ?2 ORDER BY seq DESC LIMIT 1",
            params![task_id.to_string(), kind],
        )
    }
}

/// Sessão no índice ([`Store::indexed_session`]).
#[derive(Debug, Clone, PartialEq)]
pub struct IndexedSession {
    pub path: String,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub mtime: i64,
    pub parent: Option<String>,
}

/// Arquivo de sessão já visto pelo indexador.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionFile {
    pub path: String,
    pub size: u64,
    pub mtime: i64,
    pub offset: u64,
    pub state: crate::session_stats::ParseState,
    /// Sessão de uma tarefa do av: já conta como tarefa.
    pub skipped: bool,
    /// Sessão filha (subagente): o id da sessão que a criou.
    pub parent: Option<String>,
    /// Sessão filha: o ancestral mais alto (a sessão da lista), onde o uso dela soma. `None` na raiz.
    pub root: Option<String>,
}

/// Sessão já indexada que o laço curto do indexador vigia ([`Store::hot_session_files`]).
#[derive(Debug, Clone, PartialEq)]
pub struct HotSessionFile {
    pub agent: AgentKind,
    pub id: String,
    pub path: std::path::PathBuf,
    pub cwd: Option<String>,
    pub title: Option<String>,
    /// Tamanho e horário do arquivo na última leitura.
    pub size: u64,
    pub mtime: i64,
    pub parent: Option<String>,
    pub root: Option<String>,
}

/// Uso de uma sessão num modelo (ainda sem preço).
#[derive(Debug, Clone, PartialEq)]
pub struct SessionStatRow {
    pub agent: AgentKind,
    pub id: String,
    pub model: String,
    pub tokens: crate::model::TokenUsage,
    pub cost: f64,
    pub has_cost: bool,
    pub plan: Option<String>,
    pub messages: u64,
    pub tool_calls: u64,
    pub tool_errors: u64,
    pub first_at: Option<DateTime<Utc>>,
    pub last_at: Option<DateTime<Utc>>,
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

/// `true` se gravou; `false` se uma restrição (nome repetido) recusou a linha.
fn inserted_unless_taken(result: rusqlite::Result<usize>) -> anyhow::Result<bool> {
    match result {
        Ok(_) => Ok(true),
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Apaga o uso, as ferramentas e a comunicação indexados de uma sessão (a linha de `session_files` fica).
fn forget_session(conn: &Connection, agent: AgentKind, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM session_usage WHERE agent = ?1 AND id = ?2", params![agent.as_str(), id])?;
    conn.execute("DELETE FROM session_tools WHERE agent = ?1 AND id = ?2", params![agent.as_str(), id])?;
    conn.execute("DELETE FROM comms_events WHERE agent = ?1 AND session = ?2", params![agent.as_str(), id])?;
    Ok(())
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

impl Store {
    pub fn session_file(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<SessionFile>> {
        let conn = self.read();
        let row = conn
            .query_row(
                "SELECT path, size, mtime, offset, state, skipped, parent, root FROM session_files WHERE agent = ?1 AND id = ?2",
                params![agent.as_str(), id],
                |r| {
                    Ok((
                        (r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?),
                        (r.get::<_, String>(4)?, r.get::<_, bool>(5)?, r.get::<_, Option<String>>(6)?, r.get::<_, Option<String>>(7)?),
                    ))
                },
            )
            .optional()?;
        Ok(row.map(|((path, size, mtime, offset), (state, skipped, parent, root))| SessionFile {
            path,
            size: size as u64,
            mtime,
            offset: offset as u64,
            state: serde_json::from_str(&state).unwrap_or_default(),
            skipped,
            parent,
            root,
        }))
    }

    /// Grava o trecho lido de uma sessão numa transação: soma os baldes, acrescenta os eventos de
    /// comunicação e avança a posição. Com `reset`, apaga o que havia da sessão antes (arquivo novo,
    /// trocado ou que encolheu).
    #[allow(clippy::too_many_arguments)]
    pub fn save_session_chunk(
        &self,
        agent: AgentKind,
        id: &str,
        cwd: Option<&str>,
        title: Option<&str>,
        file: &SessionFile,
        reset: bool,
        buckets: &std::collections::HashMap<(String, String), crate::session_stats::UsageBucket>,
        comms: &[crate::comms::CommsEvent],
    ) -> anyhow::Result<()> {
        self.save_indexed_session_chunk(agent, id, cwd, title, file, reset, buckets, comms, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn save_indexed_session_chunk(
        &self,
        agent: AgentKind,
        id: &str,
        cwd: Option<&str>,
        title: Option<&str>,
        file: &SessionFile,
        reset: bool,
        buckets: &std::collections::HashMap<(String, String), crate::session_stats::UsageBucket>,
        comms: &[crate::comms::CommsEvent],
        history: Option<(&SessionPricing, SessionUpdate<'_>)>,
    ) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        if let Some((pricing, update)) = history {
            usage::record_session_chunk(&tx, agent, id, cwd, file, pricing, update)?;
        }
        usage::refresh_session_relation(&tx, agent, id, file)?;
        if reset || file.skipped {
            forget_session(&tx, agent, id)?;
        }
        if !file.skipped && !comms.is_empty() {
            let next: i64 = tx.query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM comms_events WHERE agent = ?1 AND session = ?2",
                params![agent.as_str(), id],
                |r| r.get(0),
            )?;
            // O "sou filho de" vem do `.meta.json`, relido a cada mudança do transcript: uma vez só.
            let mut insert = tx.prepare_cached(
                "INSERT OR IGNORE INTO comms_events (agent, session, seq, kind, key, aux, at, data)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for (i, event) in comms.iter().enumerate() {
                insert.execute(params![
                    agent.as_str(),
                    id,
                    next + i as i64,
                    event.kind(),
                    event.key(),
                    event.aux(),
                    event.at().map(|t| t.to_rfc3339()),
                    serde_json::to_string(event)?,
                ])?;
            }
        }
        if !file.skipped {
            let mut upsert = tx.prepare_cached(
                "INSERT INTO session_usage (agent, id, hour, model, input, output, cached, cache_write, cost, has_cost,
                                            messages, tool_calls, tool_errors, first_at, last_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 ON CONFLICT(agent, id, hour, model) DO UPDATE SET
                     input = input + excluded.input, output = output + excluded.output,
                     cached = cached + excluded.cached, cache_write = cache_write + excluded.cache_write,
                     cost = cost + excluded.cost, has_cost = has_cost OR excluded.has_cost,
                     messages = messages + excluded.messages, tool_calls = tool_calls + excluded.tool_calls,
                     tool_errors = tool_errors + excluded.tool_errors,
                     first_at = MIN(COALESCE(first_at, excluded.first_at), COALESCE(excluded.first_at, first_at)),
                     last_at = MAX(COALESCE(last_at, excluded.last_at), COALESCE(excluded.last_at, last_at))",
            )?;
            for ((hour, model), b) in buckets {
                upsert.execute(params![
                    agent.as_str(),
                    id,
                    hour,
                    model,
                    b.tokens.input as i64,
                    b.tokens.output as i64,
                    b.tokens.cached as i64,
                    b.tokens.cache_write as i64,
                    b.cost,
                    b.has_cost,
                    b.messages as i64,
                    b.tool_calls as i64,
                    b.tool_errors as i64,
                    b.first_at.map(|t| t.to_rfc3339()),
                    b.last_at.map(|t| t.to_rfc3339()),
                ])?;
            }
            let mut tools = tx.prepare_cached(
                "INSERT INTO session_tools (agent, id, hour, tool, calls) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(agent, id, hour, tool) DO UPDATE SET calls = calls + excluded.calls",
            )?;
            for ((hour, _), b) in buckets {
                for (tool, calls) in &b.tools {
                    tools.execute(params![agent.as_str(), id, hour, tool, *calls as i64])?;
                }
            }
        }
        tx.execute(
            "INSERT INTO session_files (agent, id, path, cwd, title, size, mtime, offset, state, skipped, parent, root)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(agent, id) DO UPDATE SET path = excluded.path, cwd = excluded.cwd, title = excluded.title,
                 size = excluded.size, mtime = excluded.mtime, offset = excluded.offset, state = excluded.state,
                 skipped = excluded.skipped, parent = excluded.parent, root = excluded.root",
            params![
                agent.as_str(),
                id,
                file.path,
                cwd,
                title,
                file.size as i64,
                file.mtime,
                file.offset as i64,
                serde_json::to_string(&file.state)?,
                file.skipped,
                file.parent,
                file.root,
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Ids de sessão das CLIs que pertencem a tarefas do av.
    /// Apaga do índice as sessões do Claude Code que não estão em nenhuma das `homes` (conta que
    /// saiu das Configurações): uso, ferramentas e comunicação delas deixam de contar.
    pub fn forget_claude_sessions_outside(&self, homes: &[std::path::PathBuf]) -> anyhow::Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let stale: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id, path FROM session_files WHERE agent = 'claude_code'")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.filter_map(|r| r.ok())
                .filter(|(_, path)| !homes.iter().any(|h| std::path::Path::new(path).starts_with(h)))
                .map(|(id, _)| id)
                .collect()
        };
        for id in &stale {
            forget_session(&tx, AgentKind::ClaudeCode, id)?;
            tx.execute("DELETE FROM session_files WHERE agent = 'claude_code' AND id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(stale.len())
    }

    pub fn task_session_ids(&self) -> anyhow::Result<std::collections::HashSet<String>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT DISTINCT json_extract(data, '$.session_id') FROM tasks WHERE json_extract(data, '$.session_id') IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Tarefa do av dona de cada sessão das CLIs: a própria sessão da tarefa (`Task.session_id`) e as
    /// descendentes dela no índice (pelo `parent` ou pela `root`). Se mais de uma tarefa usou a mesma
    /// sessão (continuações), fica a mais recente.
    pub fn session_task_ids(&self) -> anyhow::Result<std::collections::HashMap<String, String>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "WITH owned(session, task, created_at) AS (
                 SELECT json_extract(data, '$.session_id'), id, created_at FROM tasks
                 WHERE json_extract(data, '$.session_id') IS NOT NULL
             )
             SELECT session, task, created_at FROM owned
             UNION ALL
             SELECT f.id, o.task, o.created_at FROM session_files f
             JOIN owned o ON o.session = f.parent OR o.session = f.root
             WHERE f.parent IS NOT NULL
             ORDER BY 3",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        // Em ordem de criação: a tarefa mais recente sobrescreve as anteriores.
        let mut owners = std::collections::HashMap::new();
        for row in rows {
            let (session, task) = row?;
            owners.insert(session, task);
        }
        Ok(owners)
    }

    /// Uso de cada sessão por modelo; `only` restringe a uma sessão. Na lista, o uso das filhas (e
    /// netas) soma na raiz; uma sessão filha pedida sozinha traz o próprio uso e o de todas as
    /// descendentes dela.
    pub fn session_stat_rows(&self, only: Option<(AgentKind, &str)>) -> anyhow::Result<Vec<SessionStatRow>> {
        let conn = self.read();
        // `?2` é o id pedido: a sessão e as descendentes (descendo pelo `parent`, que vale também quando
        // `?2` é uma filha) somam nele.
        let (tree, owner) = if only.is_some() {
            (
                "WITH RECURSIVE tree(id) AS (
                     SELECT ?2
                     UNION
                     SELECT c.id FROM session_files c JOIN tree ON c.agent = ?1 AND c.parent = tree.id
                 ) ",
                "?2",
            )
        } else {
            ("", "COALESCE(f.root, f.parent, u.id)")
        };
        let mut sql = format!(
            "{tree}SELECT u.agent, {owner}, u.model, SUM(u.input), SUM(u.output), SUM(u.cached), SUM(u.cache_write),
                    TOTAL(u.cost), MAX(u.has_cost), json_extract(f.state, '$.plan'),
                    SUM(u.messages), SUM(u.tool_calls), SUM(u.tool_errors), MIN(u.first_at), MAX(u.last_at)
             FROM session_usage u JOIN session_files f ON f.agent = u.agent AND f.id = u.id
             WHERE f.skipped = 0",
        );
        let mut args: Vec<Value> = Vec::new();
        if let Some((agent, id)) = only {
            sql.push_str(" AND u.agent = ?1 AND u.id IN (SELECT id FROM tree)");
            args.push(agent.as_str().to_owned().into());
            args.push(id.to_owned().into());
        }
        // O uso dos subagentes soma na sessão que os criou.
        sql.push_str(&format!(" GROUP BY u.agent, {owner}, u.model"));
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                [r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, i64>(5)?, r.get::<_, i64>(6)?],
                r.get::<_, f64>(7)?,
                r.get::<_, bool>(8)?,
                r.get::<_, Option<String>>(9)?,
                [r.get::<_, i64>(10)?, r.get::<_, i64>(11)?, r.get::<_, i64>(12)?],
                r.get::<_, Option<String>>(13)?,
                r.get::<_, Option<String>>(14)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (agent, id, model, [input, output, cached, cache_write], cost, has_cost, plan, [messages, calls, errors], first, last) = row?;
            let Some(agent) = agent_of(&agent) else { continue };
            out.push(SessionStatRow {
                agent,
                id,
                model,
                tokens: crate::model::TokenUsage { input: input as u64, output: output as u64, cached: cached as u64, cache_write: cache_write as u64 },
                cost,
                has_cost,
                plan,
                messages: messages as u64,
                tool_calls: calls as u64,
                tool_errors: errors as u64,
                first_at: utc(first),
                last_at: utc(last),
            });
        }
        Ok(out)
    }

    /// Sessões "quentes" do laço curto do indexador: as já indexadas (fora as de tarefas) com o arquivo
    /// mexido a partir de `since_mtime` e as filhas delas, com o tamanho e o horário gravados.
    pub fn hot_session_files(&self, since_mtime: i64) -> anyhow::Result<Vec<HotSessionFile>> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "WITH RECURSIVE hot(agent, id) AS (
                 SELECT agent, id FROM session_files WHERE mtime >= ?1
                 UNION
                 SELECT c.agent, c.id FROM session_files c JOIN hot ON c.agent = hot.agent AND c.parent = hot.id
             )
             SELECT f.agent, f.id, f.path, f.cwd, f.title, f.size, f.mtime, f.parent, f.root
             FROM hot JOIN session_files f ON f.agent = hot.agent AND f.id = hot.id
             WHERE f.skipped = 0",
        )?;
        let rows = stmt.query_map([since_mtime], |r| {
            Ok((
                (r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?),
                (r.get::<_, Option<String>>(4)?, r.get::<_, i64>(5)?, r.get::<_, i64>(6)?),
                (r.get::<_, Option<String>>(7)?, r.get::<_, Option<String>>(8)?),
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let ((agent, id, path, cwd), (title, size, mtime), (parent, root)) = row?;
            let Some(agent) = agent_of(&agent) else { continue };
            out.push(HotSessionFile { agent, id, path: path.into(), cwd, title, size: size as u64, mtime, parent, root });
        }
        Ok(out)
    }

    /// Sessões principais mexidas desde `since_mtime` (ou com uma filha mexida desde então), da mais
    /// recente para a mais antiga, cada uma com as filhas da mesma janela
    /// ([`crate::session_stats::ActiveSession::children`]). `last_event_at` é o mais recente entre a
    /// sessão e as filhas.
    pub fn recent_session_files(&self, since_mtime: i64) -> anyhow::Result<Vec<crate::session_stats::ActiveSession>> {
        use crate::session_stats::{ACTIVE_CHILDREN, ActiveChild, ActiveSession};
        const MODEL: &str = "(SELECT model FROM session_usage u
                      WHERE u.agent = f.agent AND u.id = f.id AND u.model <> '' AND u.model NOT LIKE '<%'
                      ORDER BY u.last_at DESC, u.hour DESC LIMIT 1)";
        const FIRST: &str = "(SELECT MIN(u.first_at) FROM session_usage u WHERE u.agent = f.agent AND u.id = f.id)";
        type Row = ((String, String, Option<String>, Option<String>), (i64, String, Option<String>, Option<String>), Option<String>);
        fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
            Ok(((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?), (r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?), r.get(8)?))
        }
        let conn = self.read();

        // As filhas da janela, agrupadas pela sessão principal (a raiz, ou a mãe quando é filha direta).
        let mut children: std::collections::HashMap<(String, String), Vec<ActiveChild>> = Default::default();
        let mut stmt = conn.prepare(&format!(
            "SELECT f.agent, f.id, f.cwd, f.title, f.mtime, f.path, {MODEL}, {FIRST}, COALESCE(f.root, f.parent)
             FROM session_files f
             WHERE f.skipped = 0 AND f.parent IS NOT NULL AND f.mtime >= ?1 ORDER BY f.mtime DESC"
        ))?;
        for found in stmt.query_map([since_mtime], row)? {
            let ((agent, id, cwd, title), (mtime, path, model, first), top) = found?;
            let (Some(top), Some(at)) = (top, DateTime::from_timestamp(mtime, 0)) else { continue };
            let list = children.entry((agent, top)).or_default();
            if list.len() < ACTIVE_CHILDREN {
                list.push(ActiveChild { id, title, last_event_at: at, model, started_at: utc(first), recent: Vec::new(), path: Some(path), cwd });
            }
        }

        let mut stmt = conn.prepare(&format!(
            "SELECT f.agent, f.id, f.cwd, f.title, f.mtime, f.path, {MODEL}, {FIRST}, NULL
             FROM session_files f
             WHERE f.skipped = 0 AND f.parent IS NULL
               AND (f.mtime >= ?1 OR (f.agent, f.id) IN (
                     SELECT c.agent, COALESCE(c.root, c.parent) FROM session_files c
                     WHERE c.skipped = 0 AND c.parent IS NOT NULL AND c.mtime >= ?1))"
        ))?;
        let mut out = Vec::new();
        for found in stmt.query_map([since_mtime], row)? {
            let ((agent_name, id, cwd, title), (mtime, path, model, first), _) = found?;
            let (Some(agent), Some(at)) = (agent_of(&agent_name), DateTime::from_timestamp(mtime, 0)) else { continue };
            let children = children.remove(&(agent_name, id.clone())).unwrap_or_default();
            let last_event_at = children.iter().map(|c| c.last_event_at).fold(at, DateTime::max);
            out.push(ActiveSession {
                desktop: None,
                agent,
                id,
                cwd,
                title,
                last_event_at,
                phase: None,
                background_subagents: None,
                model,
                started_at: utc(first),
                recent: Vec::new(),
                task_id: None,
                children,
                path: Some(path),
            });
        }
        out.sort_by_key(|s| std::cmp::Reverse(s.last_event_at));
        Ok(out)
    }
}

/// Leitura dos eventos de comunicação para a resolução ([`crate::comms`]).
impl crate::comms::CommsSource for Store {
    fn session_events(&self, agent: AgentKind, session: &str) -> anyhow::Result<Vec<crate::comms::StoredEvent>> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "SELECT session, seq, data FROM comms_events WHERE agent = ?1 AND session = ?2 ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![agent.as_str(), session], comms_row)?;
        stored_events(agent, rows)
    }

    fn events_by_key(&self, agent: AgentKind, kind: &str, keys: &[String]) -> anyhow::Result<Vec<crate::comms::StoredEvent>> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "SELECT session, seq, data FROM comms_events
             WHERE agent = ?1 AND kind = ?2 AND key IN (SELECT value FROM json_each(?3))
             ORDER BY at, session, seq",
        )?;
        let rows = stmt.query_map(params![agent.as_str(), kind, serde_json::to_string(keys)?], comms_row)?;
        stored_events(agent, rows)
    }

    fn child_sessions(&self, agent: AgentKind, parent: &str) -> anyhow::Result<Vec<String>> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "SELECT id FROM session_files WHERE agent = ?1 AND parent = ?2 AND skipped = 0 ORDER BY mtime",
        )?;
        let rows = stmt.query_map(params![agent.as_str(), parent], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

fn comms_row(r: &rusqlite::Row) -> rusqlite::Result<(String, i64, String)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
}

/// Eventos gravados; os que esta versão não entende (gravados por uma mais nova) ficam de fora.
fn stored_events(
    agent: AgentKind,
    rows: impl Iterator<Item = rusqlite::Result<(String, i64, String)>>,
) -> anyhow::Result<Vec<crate::comms::StoredEvent>> {
    let mut out = Vec::new();
    for row in rows {
        let (session, seq, data) = row?;
        if let Ok(event) = serde_json::from_str(&data) {
            out.push(crate::comms::StoredEvent { agent, session, seq, event });
        }
    }
    Ok(out)
}

impl Store {
    /// Sessão indexada: arquivo, pasta, título, horário do arquivo (segundos) e pai. Serve para abrir as
    /// sessões filhas, que a lista de sessões não mostra.
    pub fn indexed_session(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<IndexedSession>> {
        let conn = self.read();
        Ok(conn
            .query_row(
                "SELECT path, cwd, title, mtime, parent FROM session_files WHERE agent = ?1 AND id = ?2",
                params![agent.as_str(), id],
                |r| Ok(IndexedSession { path: r.get(0)?, cwd: r.get(1)?, title: r.get(2)?, mtime: r.get(3)?, parent: r.get(4)? }),
            )
            .optional()?)
    }

    /// Última resposta do modelo na própria sessão. Vem do horário das linhas, e não do arquivo: o Claude Code
    /// grava no arquivo da mãe registros de controle (`data-flow-records`) a cada resposta de um subagent.
    pub fn session_answered_at(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<DateTime<Utc>>> {
        let sql = "SELECT MAX(last_at) FROM session_usage WHERE agent = ?1 AND id = ?2";
        Ok(utc(self.read().query_row(sql, params![agent.as_str(), id], |r| r.get(0))?))
    }

    /// Última gravação no arquivo de uma filha da sessão, de qualquer nível.
    pub fn session_children_written_at(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<DateTime<Utc>>> {
        let sql = "SELECT MAX(mtime) FROM session_files
                   WHERE agent = ?1 AND skipped = 0 AND parent IS NOT NULL AND COALESCE(root, parent) = ?2";
        let at: Option<i64> = self.read().query_row(sql, params![agent.as_str(), id], |r| r.get(0))?;
        Ok(at.and_then(|at| DateTime::from_timestamp(at, 0)))
    }

    /// Título e pasta de uma sessão indexada (para rotular os nós da árvore de comunicação).
    pub fn session_label(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<(Option<String>, Option<String>)>> {
        let conn = self.read();
        Ok(conn
            .query_row(
                "SELECT title, cwd FROM session_files WHERE agent = ?1 AND id = ?2",
                params![agent.as_str(), id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// Sessões com mensagens enviadas ou recebidas a partir de `since`, da mais recente à mais velha.
    pub fn comms_sessions_since(&self, since: DateTime<Utc>, limit: usize) -> anyhow::Result<Vec<(AgentKind, String)>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT agent, session FROM comms_events
             WHERE kind IN ('sent', 'received') AND at >= ?1
             GROUP BY agent, session ORDER BY MAX(at) DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![since.to_rfc3339(), limit as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (agent, session) = row?;
            if let Some(agent) = agent_of(&agent) {
                out.push((agent, session));
            }
        }
        Ok(out)
    }
}

fn hour_activity(r: &rusqlite::Row) -> rusqlite::Result<HourActivity> {
    Ok(HourActivity { weekday: r.get::<_, i64>(0)? as u8, hour: r.get::<_, i64>(1)? as u8, count: r.get::<_, i64>(2)? as u64 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(created: &str, agent: &str, model: Option<&str>, status: &str, cost: f64) -> Task {
        let started: DateTime<Utc> = created.parse().unwrap();
        serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(),
            "agent": agent,
            "prompt": "p",
            "cwd": "/proj",
            "model": model,
            "status": status,
            "created_at": created,
            "started_at": created,
            "finished_at": (started + chrono::Duration::seconds(30)).to_rfc3339(),
            "exit_code": 0,
            "session_id": null,
            "cost_usd": cost,
            "summary": null,
            "retry_of": null,
        }))
        .unwrap()
    }

    #[test]
    fn inicio_envia_so_os_campos_da_listagem() {
        let store = Store::in_memory().unwrap();
        let mut t = task("2026-01-01T00:00:00Z", "codex", None, "completed", 0.);
        t.spec.instructions = Some("contexto".repeat(500));
        t.summary = Some("resultado".repeat(500));
        t.meta.insert("bot.id".into(), "bot".into());
        t.meta.insert("externo.id".into(), "outro".into());
        store.save_task(&t).unwrap();
        let row = serde_json::to_value(&store.dashboard_tasks().unwrap()[0]).unwrap();
        assert_eq!(row["id"], t.id.to_string());
        assert_eq!(row["meta"], serde_json::json!({"bot.id": "bot"}));
        assert!(row["summary"].is_null());
        assert!(row.get("instructions").is_none());
        assert!(row.to_string().len() < serde_json::to_string(&t).unwrap().len() / 2);
    }

    #[test]
    fn inicio_independe_da_pagina_e_considera_reenvios_antigos() {
        let store = Store::in_memory().unwrap();
        let antiga = |status| task("2026-01-01T00:00:00Z", "codex", None, status, 0.);
        let mut pergunta = antiga("completed");
        pergunta.asking = true;
        let falha = antiga("failed");
        let mut reenvio = antiga("completed");
        reenvio.retry_of = Some(falha.id);
        let mut chat = antiga("running");
        chat.spec.chat = true;
        let espera = antiga("running");
        let revisao = antiga("review");
        let pendente = antiga("failed");
        for t in [&pergunta, &falha, &reenvio, &chat, &espera, &revisao, &pendente] {
            store.save_task(t).unwrap();
        }
        for _ in 0..60 {
            store.save_task(&task("2026-02-01T00:00:00Z", "codex", None, "completed", 0.)).unwrap();
        }
        let ids: Vec<_> = store.dashboard_tasks().unwrap().into_iter().map(|t| t.id).collect();
        assert_eq!(ids.len(), 9);
        for t in [pergunta, espera, revisao, pendente] {
            assert!(ids.contains(&t.id));
        }
        for t in [chat, falha, reenvio] {
            assert!(!ids.contains(&t.id));
        }
    }

    #[test]
    fn gravar_o_andamento_mantem_o_que_o_usuario_marcou() {
        let store = Store::in_memory().unwrap();
        let mut running = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
        store.save_task(&running).unwrap();
        let link = crate::model::WorkItemRef {
            provider: "jira".parse().unwrap(), id: "PROJ-1".into(), title: "Login".into(), url: "https://jira.example/PROJ-1".into(),
        };
        // O usuário anota enquanto o `Runner` segura uma cópia antiga da tarefa.
        let (annotated, changed) = store
            .update_task(running.id, |t| {
                t.pinned = true;
                t.notes = "decidir o nome".into();
                t.labels = vec!["bug".into()];
                t.spec.chat = true;
                t.meta.insert("workflow.step".into(), "revisar".into());
                t.spec.source = Some(link.clone());
                t.closed_at = Some(Utc::now());
                t.spec.related = vec![link.clone()];
                t.commented_at = Some(Utc::now());
                true
            })
            .unwrap()
            .unwrap();
        assert!(changed && annotated.pinned);
        running.status = TaskStatus::Completed;
        running.cost_usd = Some(2.0);
        store.save_task_state(&mut running).unwrap();
        // A cópia de quem gravou volta com os campos do usuário, e o banco tem os dois lados.
        assert!(running.pinned && running.spec.chat);
        let stored = store.get_task(running.id).unwrap().unwrap();
        assert_eq!(stored.status, TaskStatus::Completed);
        assert_eq!(stored.cost_usd, Some(2.0));
        assert_eq!(stored.notes, "decidir o nome");
        assert_eq!(stored.labels, vec!["bug".to_owned()]);
        assert_eq!(stored.meta.get("workflow.step").map(String::as_str), Some("revisar"));
        assert_eq!(running.meta, stored.meta);
        assert_eq!(stored.spec.related, vec![link.clone()]);
        assert!(stored.commented_at.is_some());
        assert_eq!(stored.spec.source, Some(link));
        // Pedido durante o turno: vale porque ele acabou em `completed`.
        assert!(stored.closed_at.is_some() && running.closed_at == stored.closed_at);
        // Um turno novo reabre, e o fim dele não fecha de novo.
        running.status = TaskStatus::Queued;
        store.save_task_state(&mut running).unwrap();
        assert!(running.closed_at.is_none());
        running.status = TaskStatus::Completed;
        store.save_task_state(&mut running).unwrap();
        assert!(store.get_task(running.id).unwrap().unwrap().closed_at.is_none());
    }

    #[test]
    fn pedido_de_concluir_so_vale_se_o_turno_acabar_bem_e_sem_worktree() {
        use TaskStatus::*;
        for (before, after, keeps) in [
            (Running, Completed, true), (Running, Waiting, true), (Waiting, Queued, true), (Running, Failed, false),
            (Running, Cancelled, false), (Running, Review, false), (Review, Completed, true), (Failed, Failed, true),
            (Completed, Queued, false), (Cancelled, Running, false),
        ] {
            assert_eq!(Task::keeps_closed(before, after), keeps, "{before:?} -> {after:?}");
        }
        let store = Store::in_memory().unwrap();
        for (end, keeps) in [(Completed, true), (Failed, false), (Cancelled, false)] {
            let mut t = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
            store.save_task(&t).unwrap();
            store.update_task(t.id, |t| { t.closed_at = Some(Utc::now()); true }).unwrap();
            store.close_turn(&mut t, end, None).unwrap();
            assert_eq!(store.get_task(t.id).unwrap().unwrap().closed_at.is_some(), keeps, "{end:?}");
        }
    }

    #[test]
    fn anotar_nao_volta_o_estado_da_tarefa_para_tras() {
        let store = Store::in_memory().unwrap();
        let mut t = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
        store.save_task(&t).unwrap();
        // A tarefa termina depois de alguém ter lido a cópia "running"; a anotação parte do banco.
        t.status = TaskStatus::Completed;
        store.save_task_state(&mut t).unwrap();
        let (after, _) = store.update_task(t.id, |t| !std::mem::replace(&mut t.pinned, true)).unwrap().unwrap();
        assert_eq!(after.status, TaskStatus::Completed);
        assert_eq!(store.task_counts(&StoreFilter::default()).unwrap().running, 0);
        // `false` não grava; tarefa que não existe devolve `None`.
        let (same, changed) = store.update_task(t.id, |t| { t.notes = "x".into(); false }).unwrap().unwrap();
        assert!(!changed && same.notes == "x");
        assert_eq!(store.get_task(t.id).unwrap().unwrap().notes, "");
        assert!(store.update_task(Uuid::new_v4(), |_| true).unwrap().is_none());
    }

    #[test]
    fn compactar_devolve_o_espaco_das_tarefas_apagadas() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent-vision.db");
        // Um banco de antes do `auto_vacuum`: o primeiro `compact` o reescreve.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("PRAGMA auto_vacuum = NONE; CREATE TABLE antiga (x); DROP TABLE antiga;").unwrap();
        }
        let store = Store::open(&path).unwrap();
        let fill = || {
            let t = task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0);
            store.save_task(&t).unwrap();
            let events: Vec<TaskEvent> = (1..=400)
                .map(|seq| TaskEvent {
                    task_id: t.id,
                    seq,
                    ts: Utc::now(),
                    kind: crate::model::EventKind::Message { text: "texto ".repeat(200) },
                })
                .collect();
            store.append_events(&events).unwrap();
            t.id
        };
        for round in 0..2 {
            let id = fill();
            // O tamanho em páginas: até o checkpoint, o que foi gravado ainda está no WAL.
            let full = store.size_bytes().unwrap();
            store.delete_task(id).unwrap();
            let freed = store.compact().unwrap();
            let after = std::fs::metadata(&path).unwrap().len();
            assert_eq!(after, store.size_bytes().unwrap());
            assert!(freed > 0 && after < full / 2, "rodada {round}: {full} -> {after} ({freed} liberados)");
        }
        let mode: i64 = store.conn().query_row("PRAGMA auto_vacuum", [], |r| r.get(0)).unwrap();
        assert_eq!(mode, 2);
    }

    #[test]
    fn um_banco_so_abre_em_um_processo_por_vez() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent-vision.db");
        let first = Store::open(&path).unwrap();
        let t = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
        first.save_task(&t).unwrap();
        let err = Store::open(&path).err().expect("o segundo não pode abrir").to_string();
        assert!(err.contains("já está em uso"), "{err}");
        // Quem ficou de fora não mexeu em nada, e a trava sai junto com o primeiro.
        assert_eq!(first.get_task(t.id).unwrap().unwrap().status, TaskStatus::Running);
        drop(first);
        Store::open(&path).unwrap();
    }

    // Só no Unix: o filho do `fork` herda o descritor da trava POSIX (`fcntl`); no Windows a trava é outra (`lock_db`).
    #[cfg(unix)]
    #[test]
    fn trava_sai_com_o_store_mesmo_com_um_filho_criado_enquanto_ele_estava_aberto() {
        use std::io::Read;
        use std::os::fd::AsRawFd;
        use std::os::unix::process::CommandExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent-vision.db");
        let first = Store::open(&path).unwrap();
        // O `pre_exec` obriga o `fork`: o filho fica com cópias dos descritores do processo, o da
        // trava inclusive, até o `exec`. Ele avisa pelo cano que já existe e segura as cópias um tempo.
        let (mut forked, signal) = std::io::pipe().unwrap();
        let fd = signal.as_raw_fd();
        let mut cmd = std::process::Command::new("/bin/sh");
        cmd.args(["-c", "exit 0"]);
        // SAFETY: entre o `fork` e o `exec` o filho só chama `write` e `nanosleep`.
        unsafe {
            cmd.pre_exec(move || {
                libc::write(fd, b"x".as_ptr().cast(), 1);
                std::thread::sleep(Duration::from_millis(1500));
                Ok(())
            });
        }
        let child = std::thread::spawn(move || cmd.status().unwrap());
        forked.read_exact(&mut [0u8]).unwrap();
        drop(first);
        // Com o filho ainda antes do `exec`, o próximo já abre.
        Store::open(&path).expect("a trava saiu junto com o primeiro");
        assert!(child.join().unwrap().success());
        drop(signal);
    }

    #[test]
    fn sessao_da_tarefa_e_as_descendentes_dela_apontam_para_a_tarefa() {
        let store = Store::in_memory().unwrap();
        let with_session = |created: &str, session: &str| {
            let mut t = task(created, "omp", None, "completed", 0.0);
            t.session_id = Some(session.into());
            store.save_task(&t).unwrap();
            t.id.to_string()
        };
        let first = with_session("2026-11-24T10:00:00Z", "s-tarefa");
        // Uma continuação da mesma sessão: a mais recente fica com ela.
        let later = with_session("2026-11-24T11:00:00Z", "s-tarefa");
        let other = with_session("2026-11-24T09:00:00Z", "s-outra");
        let file = |parent: Option<&str>, root: Option<&str>| SessionFile {
            parent: parent.map(str::to_owned),
            root: root.map(str::to_owned),
            ..session_file()
        };
        let save = |id: &str, f: SessionFile| {
            store.save_session_chunk(AgentKind::Omp, id, None, None, &f, true, &Default::default(), &[]).unwrap();
        };
        save("s-tarefa", file(None, None));
        save("filho", file(Some("s-tarefa"), Some("s-tarefa")));
        save("neto", file(Some("filho"), Some("s-tarefa")));
        save("solta", file(None, None));
        save("filho-solto", file(Some("solta"), Some("solta")));

        let owners = store.session_task_ids().unwrap();
        assert_ne!(first, later);
        assert_eq!(owners.get("s-tarefa"), Some(&later));
        assert_eq!(owners.get("filho"), Some(&later));
        assert_eq!(owners.get("neto"), Some(&later));
        assert_eq!(owners.get("s-outra"), Some(&other));
        assert_eq!((owners.get("solta"), owners.get("filho-solto")), (None, None));
    }

    #[test]
    fn atividade_por_hora_usa_o_fuso_e_o_dia_da_semana() {
        let store = Store::in_memory().unwrap();
        // 2026-11-24 é terça; 02:30 UTC é segunda 23:30 em UTC-3.
        store.save_task(&task("2026-11-24T02:30:00Z", "codex", None, "completed", 0.0)).unwrap();
        store.save_task(&task("2026-11-24T02:50:00Z", "codex", None, "completed", 0.0)).unwrap();
        store.save_task(&task("2026-11-24T15:00:00Z", "codex", None, "completed", 0.0)).unwrap();
        let rows = store.task_hours("2026-11-20T00:00:00Z".parse().unwrap(), -180).unwrap();
        assert_eq!(rows, vec![
            HourActivity { weekday: 1, hour: 23, count: 2 },
            HourActivity { weekday: 2, hour: 12, count: 1 },
        ]);
    }

    #[test]
    fn tarefas_mais_caras_somam_o_equivalente_em_api() {
        let store = Store::in_memory().unwrap();
        store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "completed", 1.0)).unwrap();
        let mut plan = task("2026-11-24T11:00:00Z", "claude_code", None, "completed", 0.0);
        plan.api_equivalent_usd = Some(3.0);
        store.save_task(&plan).unwrap();
        store.save_task(&task("2026-11-24T12:00:00Z", "codex", None, "completed", 0.0)).unwrap();
        store.save_task(&task("2026-10-01T12:00:00Z", "codex", None, "completed", 9.0)).unwrap();
        let top = store.costliest_tasks("2026-11-20T00:00:00Z".parse().unwrap(), 5).unwrap();
        assert_eq!(top.iter().map(|t| t.id).collect::<Vec<_>>(), vec![plan.id, top[1].id]);
        assert_eq!(top.len(), 2);
        assert_eq!(top[1].cost_usd, Some(1.0));
    }

    fn event(task: &Task, seq: u64, kind: serde_json::Value) -> TaskEvent {
        let mut value = kind;
        value["task_id"] = serde_json::json!(task.id);
        value["seq"] = serde_json::json!(seq);
        value["ts"] = serde_json::json!("2026-11-24T00:00:00Z");
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn ultimo_evento_do_tipo_le_so_o_mais_recente() {
        let store = Store::in_memory().unwrap();
        let t = task("2026-11-24T10:00:00Z", "claude_code", None, "running", 0.0);
        store.save_task(&t).unwrap();
        assert!(store.last_event_of_type(t.id, "terminal").unwrap().is_none());
        store.append_event(&event(&t, 1, serde_json::json!({"type": "terminal", "open": true}))).unwrap();
        store.append_event(&event(&t, 2, serde_json::json!({"type": "terminal", "open": false}))).unwrap();
        store.append_event(&event(&t, 3, serde_json::json!({"type": "message", "text": "depois"}))).unwrap();
        let last = store.last_event_of_type(t.id, "terminal").unwrap().unwrap();
        assert_eq!((last.seq, last.kind), (2, crate::model::EventKind::Terminal { open: false }));
    }

    #[test]
    fn agent_do_banco_so_pelo_nome_serializado() {
        for agent in AgentKind::ALL {
            assert_eq!(agent_of(serde_json::to_value(agent).unwrap().as_str().unwrap()), Some(agent));
        }
        // Os apelidos do `FromStr` não valem no banco, como no serde.
        assert_eq!((agent_of("claude"), agent_of("Codex"), agent_of("gemini")), (None, None, None));
    }

    #[test]
    fn periodo_das_tarefas_usa_o_indice_de_criacao() {
        let store = Store::in_memory().unwrap();
        // O texto gravado e o parâmetro têm o mesmo formato, então a ordem do texto é a do tempo.
        let t = task("2026-11-24T10:00:00.5Z", "codex", None, "completed", 1.0);
        store.save_task(&t).unwrap();
        for (since, hits) in [("2026-11-24T10:00:00Z", 1), ("2026-11-24T10:00:00.5Z", 1), ("2026-11-24T10:00:00.501Z", 0)] {
            assert_eq!(store.costliest_tasks(since.parse().unwrap(), 5).unwrap().len(), hits, "{since}");
        }
        let plan: String = store
            .read()
            .query_row("EXPLAIN QUERY PLAN SELECT data FROM tasks WHERE created_at >= ?1", ["x"], |r| r.get(3))
            .unwrap();
        assert!(plan.contains("tasks_created"), "{plan}");
    }

    #[test]
    fn inicio_usa_indices_sem_varrer_o_historico() {
        let store = Store::in_memory().unwrap();
        let conn = store.read();
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {}", Store::dashboard_sql())).unwrap();
        let plan = stmt.query_map([], |row| row.get::<_, String>(3)).unwrap()
            .collect::<rusqlite::Result<Vec<_>>>().unwrap();
        for name in ["tasks_asking", "tasks_retry", "tasks_recent"] {
            assert!(plan.iter().any(|step| step.contains(name)), "{name}: {plan:?}");
        }
        assert!(!plan.iter().any(|step| step == "SCAN tasks"), "{plan:?}");
    }

    #[test]
    fn busca_atualiza_evento_substituido_ao_reabrir_banco_antigo() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("antigo.db");
        let t = task("2026-01-01T00:00:00Z", "codex", None, "running", 0.);
        let msg = |text| event(&t, 1, serde_json::json!({"type":"message", "text":text}));
        {
            let store = Store::open(&path).unwrap();
            store.save_task(&t).unwrap();
            store.append_event(&msg("antigo")).unwrap();
            store.conn().execute_batch(
                "DROP TRIGGER search_event_replace;
                 DROP TRIGGER search_event_insert;
                 CREATE TRIGGER search_event_insert AFTER INSERT ON events BEGIN
                    SELECT RAISE(ABORT, 'gatilho antigo');
                 END;"
            ).unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(store.search("antigo", 5).unwrap().len(), 1);
        store.append_event(&msg("novo")).unwrap();
        assert!(store.search("antigo", 5).unwrap().is_empty());
        assert_eq!(store.search("novo", 5).unwrap()[0].hits.len(), 1);
        drop(store);
        let store = Store::open(&path).unwrap();
        store.append_event(&event(&t, 1, serde_json::json!({"type":"status", "status":"running"}))).unwrap();
        assert!(store.search("novo", 5).unwrap().is_empty());
    }

    #[test]
    fn busca_acha_prompt_resultado_e_eventos_sem_acento() {
        let store = Store::in_memory().unwrap();
        let mut a = task("2026-11-24T10:00:00Z", "claude_code", None, "running", 0.0);
        a.spec.prompt = "Corrigir a autenticação do login".into();
        store.save_task(&a).unwrap();
        let b = task("2026-11-24T11:00:00Z", "codex", None, "completed", 0.0);
        store.save_task(&b).unwrap();
        store.append_event(&event(&b, 1, serde_json::json!({"type": "message", "text": "Rodei os testes de integração"}))).unwrap();
        store.append_event(&event(&b, 2, serde_json::json!({"type": "tool_call", "id": null, "name": "Bash", "input": {"command": "cargo test"}}))).unwrap();
        store.append_event(&event(&b, 3, serde_json::json!({"type": "status", "status": "completed"}))).unwrap();

        let found = store.search("autenticacao", 10).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].task.id, a.id);
        assert_eq!(found[0].hits[0].kind, "task");
        assert!(found[0].hits[0].snippet.contains("\u{2}autenticação\u{3}"));

        let found = store.search("integr", 10).unwrap();
        assert_eq!(found[0].task.id, b.id);
        assert_eq!(found[0].hits[0].seq, 1);
        assert_eq!(store.search("cargo", 10).unwrap()[0].hits[0].kind, "tool_call");
        assert!(store.search("completed", 10).unwrap().iter().all(|r| r.hits.iter().all(|h| h.kind != "status")));

        // O resultado entra quando a tarefa é atualizada, e sai quando ela é apagada.
        a.summary = Some("Trocado o hash para argon2".into());
        store.save_task(&a).unwrap();
        assert_eq!(store.search("argon2", 10).unwrap().len(), 1);
        assert_eq!(store.search("autenticação login", 10).unwrap().len(), 1);
        store.delete_task(a.id).unwrap();
        assert!(store.search("argon2", 10).unwrap().is_empty());
        assert!(store.search("  \"*  ", 10).unwrap().is_empty());
    }

    #[test]
    fn filtro_de_ativas_deixa_de_fora_quem_terminou_e_quem_espera_revisao() {
        let store = Store::in_memory().unwrap();
        let mut ids = Vec::new();
        for status in ["queued", "running", "waiting", "blocked", "review", "completed", "failed", "cancelled"] {
            let t = task("2026-11-24T10:00:00Z", "codex", None, status, 0.0);
            ids.push((t.id, t.status));
            store.save_task(&t).unwrap();
        }
        let filter = StoreFilter { active: true, ..Default::default() };
        let mut got: Vec<Uuid> = store.list_tasks(50, None, &filter).unwrap().iter().map(|t| t.id).collect();
        let mut want: Vec<Uuid> = ids.iter().filter(|(_, s)| !s.is_settled()).map(|(id, _)| *id).collect();
        got.sort();
        want.sort();
        assert_eq!((got.len(), got), (4, want));
    }

    #[test]
    fn listas_de_estado_do_sql_seguem_os_predicados() {
        use TaskStatus::*;
        for status in [Queued, Running, Waiting, Blocked, Review, Completed, Failed, Cancelled] {
            let quoted = format!("'{}'", status.as_str());
            assert_eq!(UNSETTLED.contains(&quoted), !status.is_settled(), "{status:?}");
            assert_eq!(SUCCEEDED.contains(&quoted), status.succeeded(), "{status:?}");
        }
    }

    #[test]
    fn concluidas_com_worktree_aberta_de_um_banco_antigo_passam_para_revisao() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("av.db");
        let old = |status: &str, worktree: Option<&str>| {
            let mut data = serde_json::to_value(task("2026-11-24T10:00:00Z", "codex", None, status, 0.1)).unwrap();
            if let Some(state) = worktree {
                data["worktree"] = serde_json::json!({
                    "repo": "/p", "name": "x", "path": "/w", "dir": "/w", "branch": "av/x", "base": "a", "state": state
                });
            }
            data
        };
        let rows = [
            (old("completed", Some("active")), "review"),
            (old("completed", Some("merged")), "completed"),
            (old("completed", None), "completed"),
            (old("failed", Some("active")), "failed"),
        ];
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);",
        )
        .unwrap();
        for (data, _) in &rows {
            conn.execute(
                "INSERT INTO tasks VALUES (?1, ?2, ?3, ?4)",
                params![data["id"].as_str(), data["status"].as_str(), data["created_at"].as_str(), data.to_string()],
            )
            .unwrap();
        }
        drop(conn);
        // Na segunda abertura nada muda.
        for _ in 0..2 {
            let store = Store::open(&path).unwrap();
            for (before, expected) in &rows {
                let (status, data): (String, String) = store
                    .read()
                    .query_row("SELECT status, data FROM tasks WHERE id = ?1", [before["id"].as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
                    .unwrap();
                assert_eq!(&status, expected);
                let mut want = before.clone();
                want["status"] = (*expected).into();
                assert_eq!(serde_json::from_str::<serde_json::Value>(&data).unwrap(), want, "só o estado muda");
            }
            assert_eq!(store.last_change_seq().unwrap(), 0, "a migração não é uma mudança da tarefa");
            assert_eq!(store.search("p", 10).unwrap().len(), rows.len());
        }
    }

    #[test]
    fn banco_antigo_ganha_o_indice_com_o_que_ja_existia() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);
             CREATE TABLE events (task_id TEXT NOT NULL, seq INTEGER NOT NULL, data TEXT NOT NULL, PRIMARY KEY (task_id, seq));",
        )
        .unwrap();
        let old = task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0);
        conn.execute(
            "INSERT INTO tasks VALUES (?1, 'completed', ?2, ?3)",
            params![old.id.to_string(), old.created_at.to_rfc3339(), serde_json::to_string(&old).unwrap()],
        )
        .unwrap();
        let ev = event(&old, 1, serde_json::json!({"type": "message", "text": "migração antiga"}));
        conn.execute(
            "INSERT INTO events VALUES (?1, 1, ?2)",
            params![old.id.to_string(), serde_json::to_string(&ev).unwrap()],
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        assert_eq!(store.search("migracao", 10).unwrap().len(), 1);
        // Abrir de novo não duplica.
        assert_eq!(store.search("migracao", 10).unwrap()[0].hits.len(), 1);
    }

    fn session_file() -> SessionFile {
        SessionFile { path: "/s.jsonl".into(), size: 10, mtime: 1, offset: 10, state: Default::default(), skipped: false, parent: None, root: None }
    }

    #[test]
    fn ferramentas_das_sessoes_somam_por_nome_e_contam_sessoes() {
        let store = Store::in_memory().unwrap();
        let bucket = |tools: &[(&str, u64)]| crate::session_stats::UsageBucket {
            tool_calls: tools.iter().map(|(_, n)| n).sum(),
            tools: tools.iter().map(|(t, n)| ((*t).to_owned(), *n)).collect(),
            ..Default::default()
        };
        let chunk = |hour: &str, tools: &[(&str, u64)]| {
            std::collections::HashMap::from([((hour.to_owned(), "opus".to_owned()), bucket(tools))])
        };
        let file = session_file();
        store.save_session_chunk(AgentKind::ClaudeCode, "a", None, None, &file, false, &chunk("2026-11-24T10", &[("Bash", 2), ("Read", 1)]), &[]).unwrap();
        // O trecho seguinte soma na mesma hora.
        store.save_session_chunk(AgentKind::ClaudeCode, "a", None, None, &file, false, &chunk("2026-11-24T10", &[("Bash", 1)]), &[]).unwrap();
        store.save_session_chunk(AgentKind::ClaudeCode, "b", None, None, &file, false, &chunk("2026-11-24T12", &[("Bash", 4)]), &[]).unwrap();
        // Antes do período: fica de fora.
        store.save_session_chunk(AgentKind::ClaudeCode, "c", None, None, &file, false, &chunk("2026-10-01T12", &[("Grep", 9)]), &[]).unwrap();
        let rows = store.session_tool_usage("2026-11-20T00:00:00Z".parse().unwrap(), 10).unwrap();
        assert_eq!(rows, vec![
            ToolUsage { agent: AgentKind::ClaudeCode, tool: "Bash".into(), calls: 7, tasks: 2 },
            ToolUsage { agent: AgentKind::ClaudeCode, tool: "Read".into(), calls: 1, tasks: 1 },
        ]);
        // Reler a sessão do zero apaga as ferramentas dela.
        store.save_session_chunk(AgentKind::ClaudeCode, "a", None, None, &file, true, &Default::default(), &[]).unwrap();
        let rows = store.session_tool_usage("2026-11-20T00:00:00Z".parse().unwrap(), 10).unwrap();
        assert_eq!(rows.iter().map(|r| (r.tool.as_str(), r.calls)).collect::<Vec<_>>(), vec![("Bash", 4)]);
    }

    #[test]
    fn indice_de_sessoes_sem_ferramentas_e_refeito() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE session_files (agent TEXT NOT NULL, id TEXT NOT NULL, path TEXT NOT NULL, cwd TEXT, title TEXT,
                 size INTEGER NOT NULL, mtime INTEGER NOT NULL, offset INTEGER NOT NULL, state TEXT NOT NULL,
                 skipped INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (agent, id));
             INSERT INTO session_files VALUES ('claude_code', 'a', '/s.jsonl', NULL, NULL, 10, 1, 10, '{}', 0);",
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        // Sem a posição gravada, o indexador lê a sessão de novo, agora com os nomes das ferramentas.
        assert!(store.session_file(AgentKind::ClaudeCode, "a").unwrap().is_none());
    }

    #[test]
    fn banco_dos_primeiros_builds_perde_o_indice_unico_que_descartava_eventos() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE comms_events (agent TEXT NOT NULL, session TEXT NOT NULL, seq INTEGER NOT NULL, kind TEXT NOT NULL,
                 key TEXT, aux TEXT, at TEXT, data TEXT NOT NULL, PRIMARY KEY (agent, session, seq));
             CREATE UNIQUE INDEX comms_events_once ON comms_events(agent, session, kind, key) WHERE key IS NOT NULL;",
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        // Dois resumos do mesmo teammate têm a mesma chave e precisam ficar os dois.
        let report = |body: &str| crate::comms::CommsEvent::Received {
            key: Some("idle:a1".into()),
            from: Some("delta".into()),
            from_session: Some("a1".into()),
            handback: true,
            body: Some(body.into()),
            delivered_at: "2026-11-25T03:35:53Z".parse().unwrap(),
            read_at: None,
            delivery: None,
            encrypted: false,
        };
        store
            .save_session_chunk(AgentKind::ClaudeCode, "lider", None, None, &session_file(), false, &Default::default(), &[report("primeiro"), report("último")])
            .unwrap();
        let events = crate::comms::CommsSource::session_events(&store, AgentKind::ClaudeCode, "lider").unwrap();
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn etiquetas_filtram_e_contam() {
        let store = Store::in_memory().unwrap();
        let mut a = task("2026-11-24T10:00:00Z", "claude_code", None, "completed", 0.0);
        a.labels = vec!["bug".into(), "sprint-12".into()];
        let mut b = task("2026-11-24T11:00:00Z", "codex", None, "running", 0.0);
        b.labels = vec!["bug".into()];
        let c = task("2026-11-24T12:00:00Z", "codex", None, "failed", 0.0);
        for t in [&a, &b, &c] {
            store.save_task(t).unwrap();
        }

        let filter = |label: &str| StoreFilter { label: Some(label.into()), ..StoreFilter::default() };
        let ids = |f: &StoreFilter| store.list_tasks(10, None, f).unwrap().into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&filter("bug")), vec![b.id, a.id]);
        assert_eq!(ids(&filter("sprint-12")), vec![a.id]);
        assert!(ids(&filter("outra")).is_empty());

        let counts = store.task_counts(&filter("bug")).unwrap();
        assert_eq!((counts.completed, counts.running, counts.failed), (1, 1, 0));

        let labels = store.labels().unwrap();
        assert_eq!(
            labels.iter().map(|l| (l.label.as_str(), l.count)).collect::<Vec<_>>(),
            vec![("bug", 2), ("sprint-12", 1)]
        );
    }

    #[test]
    fn filtra_pelos_itens_de_origem() {
        use crate::integrations::Provider;
        let store = Store::in_memory().unwrap();
        let from = |created: &str, provider: Provider, id: &str| {
            let mut t = task(created, "codex", None, "completed", 0.0);
            t.spec.source = Some(crate::model::WorkItemRef {
                provider: provider.id(),
                id: id.into(),
                title: "t".into(),
                url: format!("https://x/{id}"),
            });
            t
        };
        let a = from("2026-11-24T10:00:00Z", Provider::AzureDevops, "345");
        let b = from("2026-11-24T11:00:00Z", Provider::AzureDevops, "346");
        let c = from("2026-11-24T12:00:00Z", Provider::Github, "345");
        let d = task("2026-11-24T13:00:00Z", "codex", None, "running", 0.0);
        for t in [&a, &b, &c, &d] {
            store.save_task(t).unwrap();
        }
        let ids = |provider: &str, items: &[&str]| {
            let filter = StoreFilter {
                source: Some(StoreSource {
                    provider: provider.into(), ids: items.iter().map(|i| i.to_string()).collect(), ..Default::default()
                }),
                ..StoreFilter::default()
            };
            store.list_tasks(10, None, &filter).unwrap().into_iter().map(|t| t.id).collect::<Vec<_>>()
        };
        assert_eq!(ids("azure_devops", &["345", "346"]), vec![b.id, a.id]);
        assert_eq!(ids("github", &["345"]), vec![c.id]);
        assert!(ids("azure_devops", &["999"]).is_empty());
    }

    #[test]
    fn itens_de_origem_por_lugar_e_por_referencia() {
        use crate::integrations::{Provider, item_home};
        let store = Store::in_memory().unwrap();
        let link = |url: &str| crate::model::WorkItemRef {
            provider: Provider::Github.id(), id: "12".into(), title: "t".into(), url: url.into(),
        };
        let here = "https://github.com/Dono/app/issues/12";
        let elsewhere = "https://github.com/dono/app-2/issues/12";
        let mut tasks = Vec::new();
        for (n, (source, related)) in
            [(Some(here), None), (Some(elsewhere), None), (None, Some(here)), (None, Some(elsewhere)), (None, None)].into_iter().enumerate()
        {
            let mut t = task(&format!("2026-11-24T1{n}:00:00Z"), "codex", None, "completed", 0.0);
            t.spec.source = source.map(link);
            t.spec.related = related.map(link).into_iter().collect();
            store.save_task(&t).unwrap();
            tasks.push(t.id);
        }
        let found = |home: bool, related: bool| {
            let homes = if home { item_home(&Provider::Github.id(), "https://github.com/dono/app").unwrap() } else { Vec::new() };
            let source = StoreSource { provider: "github".into(), ids: vec!["12".into()], homes, related };
            let filter = StoreFilter { source: Some(source), ..StoreFilter::default() };
            let mut ids: Vec<_> = store.list_tasks(10, None, &filter).unwrap().into_iter().map(|t| t.id).collect();
            ids.reverse();
            ids
        };
        // `app` não pega `app-2`, e maiúsculas no endereço não contam.
        assert_eq!(found(true, false), [tasks[0]]);
        assert_eq!(found(true, true), [tasks[0], tasks[2]]);
        assert_eq!(found(false, false), [tasks[0], tasks[1]]);
        assert_eq!(found(false, true), [tasks[0], tasks[1], tasks[2], tasks[3]]);
    }

    #[test]
    fn ferramentas_mais_usadas_por_agent() {
        let store = Store::in_memory().unwrap();
        let a = task("2026-11-24T10:00:00Z", "claude_code", None, "completed", 0.0);
        let b = task("2026-11-24T11:00:00Z", "codex", None, "completed", 0.0);
        let old = task("2020-01-01T00:00:00Z", "codex", None, "completed", 0.0);
        for t in [&a, &b, &old] {
            store.save_task(t).unwrap();
        }
        let call = |t: &Task, seq, name: &str| event(t, seq, serde_json::json!({"type": "tool_call", "id": null, "name": name, "input": {}}));
        for (t, seq, name) in [(&a, 1, "Bash"), (&a, 2, "Bash"), (&a, 3, "Read"), (&b, 1, "shell"), (&old, 1, "shell")] {
            store.append_event(&call(t, seq, name)).unwrap();
        }
        let since: DateTime<Utc> = "2026-11-01T00:00:00Z".parse().unwrap();
        let tools = store.tool_usage(since, 10).unwrap();
        let pairs: Vec<_> = tools.iter().map(|t| (t.agent, t.tool.as_str(), t.calls, t.tasks)).collect();
        assert_eq!(pairs, vec![
            (AgentKind::ClaudeCode, "Bash", 2, 1),
            (AgentKind::ClaudeCode, "Read", 1, 1),
            (AgentKind::Codex, "shell", 1, 1),
        ]);
    }
    #[test]
    fn amostras_da_estimativa_filtram_modelo_preset_e_periodo() {
        let store = Store::in_memory().unwrap();
        let preset = Uuid::new_v4();
        let mut a = task("2026-11-24T10:00:00Z", "claude_code", Some("opus"), "completed", 0.5);
        a.spec.preset_id = Some(preset);
        let b = task("2026-11-24T11:00:00Z", "claude_code", Some("sonnet"), "failed", 0.1);
        let running = task("2026-11-24T12:00:00Z", "claude_code", Some("opus"), "running", 0.0);
        let cancelled = task("2026-11-24T12:00:00Z", "claude_code", Some("opus"), "cancelled", 0.0);
        let old = task("2020-01-01T00:00:00Z", "claude_code", Some("opus"), "completed", 9.0);
        let codex = task("2026-11-24T13:00:00Z", "codex", None, "completed", 0.2);
        for t in [&a, &b, &running, &cancelled, &old, &codex] {
            store.save_task(t).unwrap();
        }
        let since: DateTime<Utc> = "2026-11-01T00:00:00Z".parse().unwrap();
        let claude = StoreFilter { agent: Some(AgentKind::ClaudeCode), ..StoreFilter::default() };

        let all = store.estimate_samples(since, &claude, None, None, 10).unwrap();
        assert_eq!(all.len(), 2);
        // Mais recentes primeiro.
        assert!(!all[0].completed);
        assert_eq!(all[1].cost_usd, Some(0.5));
        assert_eq!(all[1].consumed_usd, Some(0.5));
        assert!((all[1].duration_s.unwrap() - 30.0).abs() < 0.01);

        assert_eq!(store.estimate_samples(since, &claude, Some("opus"), None, 10).unwrap().len(), 1);
        assert_eq!(store.estimate_samples(since, &StoreFilter::default(), None, Some(preset), 10).unwrap().len(), 1);
        assert_eq!(store.estimate_samples(since, &claude, None, None, 1).unwrap().len(), 1);
        let elsewhere = StoreFilter { within: Some("/outro".into()), ..claude.clone() };
        assert!(store.estimate_samples(since, &elsewhere, None, None, 10).unwrap().is_empty());
    }

    #[test]
    fn filtro_de_pasta_pega_a_pasta_e_as_de_dentro_e_usa_o_indice() {
        let store = Store::in_memory().unwrap();
        // O caminho como o daemon grava neste sistema (no Windows, `C:\proj\sub`).
        let p = |path: &str| if cfg!(windows) { format!("C:{}", path.replace('/', "\\")) } else { path.to_owned() };
        let ps = |paths: &[&str]| paths.iter().map(|path| p(path)).collect::<Vec<_>>();
        let mut ids = Vec::new();
        for (i, cwd) in ["/proj", "/proj/sub", "/proj-b", "/proj0", "/projeto", "/outra/proj", "/proj/50%_x"].into_iter().enumerate() {
            let mut t = task(&format!("2026-11-24T10:0{i}:00Z"), "codex", None, "completed", 0.0);
            t.spec.cwd = p(cwd);
            store.save_task(&t).unwrap();
            ids.push((cwd, t.id));
        }
        let within = |path: &str| {
            let filter = StoreFilter { within: Some(p(path)), ..StoreFilter::default() };
            let mut cwds: Vec<String> = store.list_tasks(50, None, &filter).unwrap().into_iter().map(|t| t.spec.cwd).collect();
            cwds.sort();
            cwds
        };
        assert_eq!(within("/proj"), ps(&["/proj", "/proj/50%_x", "/proj/sub"]));
        assert_eq!(within("/proj/"), ps(&["/proj", "/proj/50%_x", "/proj/sub"]));
        assert_eq!(within("/proj/50%_x"), ps(&["/proj/50%_x"]));
        let outside = StoreFilter { exclude: vec![p("/proj")], ..StoreFilter::default() };
        assert_eq!(store.task_counts(&outside).unwrap().completed, 4);

        let conn = store.read();
        for filter in [
            StoreFilter { within: Some(p("/proj")), ..Default::default() },
            StoreFilter { members: Some(vec![(p("/proj"), vec![]), (p("/proj-b"), vec![])]), ..Default::default() },
        ] {
            let mut sql = String::from("SELECT data FROM tasks WHERE 1");
            let mut args = Vec::new();
            filter.push_where(&mut sql, &mut args, true);
            let plan: Vec<String> = conn
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .unwrap()
                .query_map(params_from_iter(args), |r| r.get::<_, String>(3))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            assert!(plan.iter().any(|step| step.contains("tasks_cwd_origin")), "{plan:?}");
        }
    }

    #[test]
    fn banco_em_arquivo_le_pelas_conexoes_de_leitura_o_que_acabou_de_ser_gravado() {
        let dir = std::env::temp_dir().join(format!("av-store-{}", Uuid::new_v4()));
        let store = Store::open(&dir.join("av.db")).unwrap();
        assert_eq!(store.readers.len(), READERS);
        let t = task("2026-11-24T10:00:00Z", "codex", None, "running", 0.0);
        store.save_task(&t).unwrap();
        let events: Vec<TaskEvent> = (1..=5)
            .map(|seq| event(&t, seq, serde_json::json!({"type": "message", "text": format!("m{seq}")})))
            .collect();
        store.append_events(&events).unwrap();

        // Várias leituras seguidas passam por conexões diferentes e todas enxergam a gravação.
        for _ in 0..READERS * 2 {
            assert_eq!(store.get_task(t.id).unwrap().map(|x| x.id), Some(t.id));
            assert_eq!(store.last_seq(t.id).unwrap(), 5);
        }
        assert_eq!(store.events(t.id, Some(3)).unwrap().iter().map(|e| e.seq).collect::<Vec<_>>(), vec![4, 5]);
        assert_eq!(store.search("m4", 10).unwrap().len(), 1);
        assert!(store.size_bytes().unwrap() > 0);
        // Uma leitura em andamento não impede a gravação.
        let reading = store.read();
        store.save_task(&task("2026-11-24T11:00:00Z", "codex", None, "queued", 0.0)).unwrap();
        drop(reading);
        assert_eq!(store.task_counts(&StoreFilter::default()).unwrap().queued, 1);
        std::fs::remove_dir_all(dir).ok();
    }

    fn feed(store: &Store) -> Vec<crate::model::TaskChange> {
        store.changes_after(0, 1_000_000).unwrap().0
    }

    fn sem_buracos(changes: &[crate::model::TaskChange]) -> bool {
        changes.windows(2).all(|w| w[1].seq == w[0].seq + 1)
    }

    #[test]
    fn feed_grava_nascimento_mudanca_de_estado_e_exclusao_e_ignora_o_resto() {
        use crate::model::TaskChangeKind::*;
        let store = Store::in_memory().unwrap();
        let mut t = task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0);
        store.save_task(&t).unwrap();
        // Gravar de novo sem mudar o estado não gera linha.
        store.save_task_state(&mut t).unwrap();
        t.status = TaskStatus::Running;
        store.save_task_state(&mut t).unwrap();
        // Anotação (só `notes`) não muda o estado: nenhuma linha.
        store.update_task(t.id, |t| { t.notes = "x".into(); true }).unwrap();
        t.status = TaskStatus::Completed;
        store.save_task_state(&mut t).unwrap();
        assert!(store.delete_task(t.id).unwrap());
        assert!(!store.delete_task(t.id).unwrap());
        let changes = feed(&store);
        let seen: Vec<_> = changes.iter().map(|c| (c.kind, c.from_status, c.to_status)).collect();
        assert_eq!(
            seen,
            vec![
                (Created, None, Some(TaskStatus::Queued)),
                (Status, Some(TaskStatus::Queued), Some(TaskStatus::Running)),
                (Status, Some(TaskStatus::Running), Some(TaskStatus::Completed)),
                (Deleted, Some(TaskStatus::Completed), None),
            ]
        );
        assert!(changes.iter().all(|c| c.task_id == t.id));
        assert!(sem_buracos(&changes) && changes[0].seq == 1);
        // `after` pula o que o cliente já viu; o menor e o último `seq` acompanham.
        let (after, oldest, last) = store.changes_after(2, 10).unwrap();
        assert_eq!(after.iter().map(|c| c.seq).collect::<Vec<_>>(), vec![3, 4]);
        assert_eq!((oldest, last), (1, 4));
    }

    #[test]
    fn feed_nao_perde_linha_com_gravacoes_concorrentes() {
        let store = std::sync::Arc::new(Store::in_memory().unwrap());
        let threads: Vec<_> = (0..8)
            .map(|n| {
                let store = store.clone();
                std::thread::spawn(move || {
                    let mut t = task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0);
                    store.save_task(&t).unwrap();
                    for round in 0..10 {
                        t.status = if round % 2 == 0 { TaskStatus::Running } else { TaskStatus::Queued };
                        store.save_task_state(&mut t).unwrap();
                        // O usuário anota no meio (não muda o estado: sem linha).
                        store.update_task(t.id, |t| { t.notes = format!("{n}-{round}"); true }).unwrap();
                    }
                    t.id
                })
            })
            .collect();
        let ids: Vec<Uuid> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        let changes = feed(&store);
        // Por tarefa: o nascimento e as 10 mudanças de estado.
        assert_eq!(changes.len(), 8 * 11);
        assert!(sem_buracos(&changes));
        for id in ids {
            let mine: Vec<_> = changes.iter().filter(|c| c.task_id == id).collect();
            assert_eq!(mine.len(), 11);
            // Em ordem: cada mudança parte do estado em que a anterior deixou a tarefa.
            assert!(mine.windows(2).all(|w| w[1].from_status == w[0].to_status));
        }
    }

    #[test]
    fn feed_corta_por_idade_e_por_quantidade() {
        let store = Store::in_memory().unwrap();
        for _ in 0..10 {
            store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0)).unwrap();
        }
        // Por quantidade: ficam as 4 mais novas.
        assert_eq!(store.trim_changes(Utc::now() - chrono::Duration::days(7), 4).unwrap(), 6);
        assert_eq!(feed(&store).iter().map(|c| c.seq).collect::<Vec<_>>(), vec![7, 8, 9, 10]);
        let (_, oldest, last) = store.changes_after(0, 10).unwrap();
        assert_eq!((oldest, last), (7, 10));
        // Por idade: tudo foi gravado antes de agora + 1 min.
        assert_eq!(store.trim_changes(Utc::now() + chrono::Duration::minutes(1), 100).unwrap(), 4);
        let (rest, oldest, last) = store.changes_after(0, 10).unwrap();
        assert!(rest.is_empty());
        // Vazio, o `seq` continua de onde parou (AUTOINCREMENT): o próximo será o 11.
        assert_eq!((oldest, last), (11, 10));
        store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0)).unwrap();
        assert_eq!(feed(&store)[0].seq, 11);
    }

    #[test]
    fn client_ref_e_unico_no_banco() {
        let store = Store::in_memory().unwrap();
        let mut a = task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0);
        a.client_ref = Some("ci:1".into());
        store.save_task(&a).unwrap();
        let mut b = task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0);
        b.client_ref = Some("ci:1".into());
        assert!(store.save_task(&b).is_err());
        // A gravação recusada não deixa linha no feed nem tarefa.
        assert_eq!(feed(&store).len(), 1);
        assert!(store.get_task(b.id).unwrap().is_none());
        assert_eq!(store.task_by_client_ref("ci:1").unwrap().map(|t| t.id), Some(a.id));
        assert!(store.task_by_client_ref("ci:2").unwrap().is_none());
        // Sem `client_ref`, nada a conferir.
        store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0)).unwrap();
        store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "queued", 0.0)).unwrap();
    }

    #[test]
    fn banco_sem_o_feed_nem_o_indice_do_client_ref_continua_abrindo() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("av.db");
        let old = task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO tasks VALUES (?1, 'completed', ?2, ?3)",
                params![old.id.to_string(), old.created_at.to_rfc3339(), serde_json::to_string(&old).unwrap()],
            )
            .unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(store.get_task(old.id).unwrap().map(|t| t.id), Some(old.id));
        // O feed começa vazio (o que já existia não tem histórico) e passa a gravar.
        assert!(feed(&store).is_empty());
        store.update_task(old.id, |t| { t.status = TaskStatus::Failed; true }).unwrap();
        assert_eq!(feed(&store).len(), 1);
        let has_index: bool = store
            .read()
            .query_row("SELECT COUNT(*) > 0 FROM sqlite_master WHERE name = 'tasks_client_ref'", [], |r| r.get(0))
            .unwrap();
        assert!(has_index);
    }

    #[test]
    fn filtra_por_pares_de_meta() {
        let store = Store::in_memory().unwrap();
        let mut ids = Vec::new();
        for (step, run) in [("a", "1"), ("a", "2"), ("b", "1")] {
            let mut t = task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0);
            t.meta = [("workflow.step".to_owned(), step.to_owned()), ("ci.run".to_owned(), run.to_owned())].into();
            store.save_task(&t).unwrap();
            ids.push(t.id);
        }
        store.save_task(&task("2026-11-24T10:00:00Z", "codex", None, "completed", 0.0)).unwrap();
        let found = |pairs: &[(&str, &str)]| {
            let filter = StoreFilter {
                meta: pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
                ..StoreFilter::default()
            };
            let mut got: Vec<Uuid> = store.list_tasks(10, None, &filter).unwrap().into_iter().map(|t| t.id).collect();
            got.sort();
            got
        };
        let sorted = |mut v: Vec<Uuid>| { v.sort(); v };
        assert_eq!(found(&[("workflow.step", "a")]), sorted(vec![ids[0], ids[1]]));
        assert_eq!(found(&[("workflow.step", "a"), ("ci.run", "1")]), vec![ids[0]]);
        assert!(found(&[("workflow.step", "c")]).is_empty());
        // O valor vai como parâmetro: aspas e `%` não mudam a consulta.
        assert!(found(&[("workflow.step", "a' OR 1=1 --")]).is_empty());
        // Chave fora da regra não filtra por nada (o `Manager` já a recusa antes).
        assert!(found(&[("workflow.\"step", "a")]).is_empty());
    }
}
