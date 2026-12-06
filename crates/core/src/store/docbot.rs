//! Persistência do bot de documentação: bots, pedidos, análises, lacunas e histórico (regras em
//! `crate::docbot`). Cada registro é o JSON inteiro em `data` (ADR 0002), com colunas só para o que precisa de
//! índice ou unicidade:
//!
//! - `bot_requests` é único por `(bot_id, home, number)`: o mesmo PR nunca vira dois pedidos do mesmo bot.
//! - `bot_analyses.client_ref` (`"{pedido}@{head_sha}#{geração}"`) é único: a mesma análise não nasce duas vezes.
//! - `bot_gaps.state` acompanha o `state` do JSON a cada gravação, para listar as pendências sem ler tudo.
//! - `bot_events` só recebe acréscimos.
//!
//! Pedidos e lacunas têm `version` (concorrência otimista): a gravação confere a versão lida e grava a
//! seguinte, dentro da transação; diferente é `ManagerError::Conflict`. Quem só lê usa `read()`.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use uuid::Uuid;

use super::Store;
use crate::ManagerError;
use crate::docbot::{Analysis, AnalysisStatus, Bot, BotEvent, BotEventKind, DocRequest, Gap, GapState};

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bots (
            id TEXT PRIMARY KEY, data TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS bot_requests (
            id TEXT PRIMARY KEY, bot_id TEXT NOT NULL, home TEXT NOT NULL, number INTEGER NOT NULL,
            data TEXT NOT NULL, UNIQUE(bot_id, home, number)
         );
         CREATE TABLE IF NOT EXISTS bot_analyses (
            id TEXT PRIMARY KEY, request_id TEXT NOT NULL, client_ref TEXT NOT NULL UNIQUE, data TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS bot_analyses_request ON bot_analyses(request_id);
         CREATE TABLE IF NOT EXISTS bot_gaps (
            id TEXT PRIMARY KEY, request_id TEXT NOT NULL, bot_id TEXT NOT NULL, target_project TEXT NOT NULL,
            path TEXT NOT NULL, state TEXT NOT NULL, data TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS bot_gaps_request ON bot_gaps(request_id);
         CREATE INDEX IF NOT EXISTS bot_gaps_bot_state ON bot_gaps(bot_id, state);
         CREATE INDEX IF NOT EXISTS bot_gaps_target ON bot_gaps(target_project, path);
         CREATE TABLE IF NOT EXISTS bot_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT, bot_id TEXT NOT NULL, request_id TEXT, gap_id TEXT,
            data TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS bot_events_bot ON bot_events(bot_id, request_id);",
    )?;
    Ok(())
}

/// O texto de um enum serializado em `snake_case` (o mesmo que vai no JSON).
fn tag<T: serde::Serialize>(value: T) -> anyhow::Result<String> {
    match serde_json::to_value(value)? {
        serde_json::Value::String(text) => Ok(text),
        other => anyhow::bail!("valor sem texto: {other}"),
    }
}

fn rows<T: serde::de::DeserializeOwned>(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> anyhow::Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    stmt.query_map(args, |r| r.get::<_, String>(0))?
        .map(|row| Ok(serde_json::from_str(&row?)?))
        .collect()
}

fn one<T: serde::de::DeserializeOwned>(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> anyhow::Result<Option<T>> {
    let data = conn.query_row(sql, args, |r| r.get::<_, String>(0)).optional()?;
    Ok(data.map(|data| serde_json::from_str(&data)).transpose()?)
}

// --- bots ---

pub(crate) fn bots(conn: &Connection) -> anyhow::Result<Vec<Bot>> {
    rows(conn, "SELECT data FROM bots ORDER BY rowid", [])
}

pub(crate) fn bot(conn: &Connection, id: Uuid) -> anyhow::Result<Option<Bot>> {
    one(conn, "SELECT data FROM bots WHERE id = ?1", [id.to_string()])
}

pub(crate) fn save_bot(conn: &Connection, bot: &Bot) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO bots(id, data) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET data = excluded.data",
        params![bot.id.to_string(), serde_json::to_string(bot)?],
    )?;
    Ok(())
}

/// Apaga o bot e tudo o que é dele: pedidos, análises, lacunas e histórico. Devolve se existia.
pub(crate) fn delete_bot(tx: &Transaction<'_>, id: Uuid) -> anyhow::Result<bool> {
    let id = id.to_string();
    tx.execute(
        "DELETE FROM bot_analyses WHERE request_id IN (SELECT id FROM bot_requests WHERE bot_id = ?1)",
        [&id],
    )?;
    tx.execute("DELETE FROM bot_gaps WHERE bot_id = ?1", [&id])?;
    tx.execute("DELETE FROM bot_events WHERE bot_id = ?1", [&id])?;
    tx.execute("DELETE FROM bot_requests WHERE bot_id = ?1", [&id])?;
    Ok(tx.execute("DELETE FROM bots WHERE id = ?1", [&id])? > 0)
}

// --- pedidos ---

pub(crate) fn request(conn: &Connection, id: Uuid) -> anyhow::Result<Option<DocRequest>> {
    one(conn, "SELECT data FROM bot_requests WHERE id = ?1", [id.to_string()])
}

pub(crate) fn request_by_pull(conn: &Connection, bot: Uuid, home: &str, number: u32) -> anyhow::Result<Option<DocRequest>> {
    one(
        conn,
        "SELECT data FROM bot_requests WHERE bot_id = ?1 AND home = ?2 AND number = ?3",
        params![bot.to_string(), home, number],
    )
}

/// Os pedidos do bot, os mais recentes primeiro.
pub(crate) fn requests(conn: &Connection, bot: Uuid) -> anyhow::Result<Vec<DocRequest>> {
    rows(conn, "SELECT data FROM bot_requests WHERE bot_id = ?1 ORDER BY rowid DESC", [bot.to_string()])
}

pub(crate) fn insert_request(conn: &Connection, request: &DocRequest) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO bot_requests(id, bot_id, home, number, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            request.id.to_string(),
            request.bot_id.to_string(),
            request.pull.home(),
            request.pull.number,
            serde_json::to_string(request)?
        ],
    )?;
    Ok(())
}

/// Grava o pedido se a versão no banco for a de `request`; devolve o gravado, com a versão seguinte.
pub(crate) fn save_request(conn: &Connection, request: &DocRequest) -> Result<DocRequest, ManagerError> {
    let stored = self::request(conn, request.id)?.ok_or(ManagerError::DocbotNotFound(request.id))?;
    if stored.version != request.version {
        return Err(ManagerError::Conflict("o pedido mudou enquanto era alterado; leia de novo".into()));
    }
    if stored.bot_id != request.bot_id || stored.pull != request.pull {
        return Err(ManagerError::Invalid("o bot e o PR de um pedido não mudam".into()));
    }
    let saved = DocRequest { version: request.version + 1, updated_at: chrono::Utc::now(), ..request.clone() };
    conn.execute(
        "UPDATE bot_requests SET data = ?2 WHERE id = ?1",
        params![saved.id.to_string(), serde_json::to_string(&saved).map_err(anyhow::Error::from)?],
    )
    .map_err(anyhow::Error::from)?;
    Ok(saved)
}

// --- análises ---

pub(crate) fn analysis(conn: &Connection, id: Uuid) -> anyhow::Result<Option<Analysis>> {
    one(conn, "SELECT data FROM bot_analyses WHERE id = ?1", [id.to_string()])
}

/// As análises do pedido, das mais novas para as mais antigas.
pub(crate) fn analyses(conn: &Connection, request: Uuid) -> anyhow::Result<Vec<Analysis>> {
    rows(conn, "SELECT data FROM bot_analyses WHERE request_id = ?1 ORDER BY rowid DESC", [request.to_string()])
}

/// A chave de idempotência de uma análise.
pub(crate) fn analysis_ref(analysis: &Analysis) -> String {
    format!("{}@{}#{}", analysis.request_id, analysis.head_sha, analysis.generation)
}

pub(crate) fn insert_analysis(conn: &Connection, analysis: &Analysis) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO bot_analyses(id, request_id, client_ref, data) VALUES (?1, ?2, ?3, ?4)",
        params![
            analysis.id.to_string(),
            analysis.request_id.to_string(),
            analysis_ref(analysis),
            serde_json::to_string(analysis)?
        ],
    )?;
    Ok(())
}

/// Grava uma análise que já existe; o pedido e a chave dela não mudam. Devolve se existia.
pub(crate) fn update_analysis(conn: &Connection, analysis: &Analysis) -> anyhow::Result<bool> {
    Ok(conn.execute(
        "UPDATE bot_analyses SET data = ?3 WHERE id = ?1 AND request_id = ?2",
        params![analysis.id.to_string(), analysis.request_id.to_string(), serde_json::to_string(analysis)?],
    )? > 0)
}

/// As análises que estavam rodando, de todos os bots.
pub(crate) fn running_analyses(conn: &Connection) -> anyhow::Result<Vec<Analysis>> {
    rows(
        conn,
        "SELECT data FROM bot_analyses WHERE json_extract(data, '$.status') = ?1 ORDER BY rowid",
        [tag(AnalysisStatus::Running)?],
    )
}

// --- lacunas ---

pub(crate) fn gap(conn: &Connection, id: Uuid) -> anyhow::Result<Option<Gap>> {
    one(conn, "SELECT data FROM bot_gaps WHERE id = ?1", [id.to_string()])
}

/// As lacunas do pedido, na ordem em que nasceram.
pub(crate) fn gaps(conn: &Connection, request: Uuid) -> anyhow::Result<Vec<Gap>> {
    rows(conn, "SELECT data FROM bot_gaps WHERE request_id = ?1 ORDER BY rowid", [request.to_string()])
}

/// Os estados que ainda pedem trabalho ([`GapState::is_pending`]), como texto para um `IN`.
fn pending_states() -> anyhow::Result<Vec<String>> {
    const ALL: [GapState; 10] = [
        GapState::Open,
        GapState::Preparing,
        GapState::Ready,
        GapState::Published,
        GapState::Done,
        GapState::Obsolete,
        GapState::Stale,
        GapState::Conflict,
        GapState::Orphaned,
        GapState::Ignored,
    ];
    ALL.into_iter().filter(|s| s.is_pending()).map(tag).collect()
}

/// As lacunas do bot, na ordem em que nasceram; `pending_only` deixa só as que ainda pedem trabalho.
pub(crate) fn bot_gaps(conn: &Connection, bot: Uuid, pending_only: bool) -> anyhow::Result<Vec<Gap>> {
    if !pending_only {
        return rows(conn, "SELECT data FROM bot_gaps WHERE bot_id = ?1 ORDER BY rowid", [bot.to_string()]);
    }
    let states = pending_states()?;
    let marks = vec!["?"; states.len()].join(",");
    let sql = format!("SELECT data FROM bot_gaps WHERE bot_id = ? AND state IN ({marks}) ORDER BY rowid");
    let args = std::iter::once(bot.to_string()).chain(states);
    rows(conn, &sql, rusqlite::params_from_iter(args))
}

/// Grava a lacuna (nova ou não) e devolve a gravada. A que existe precisa estar na versão de `gap`; a gravada
/// leva a versão seguinte. Pedido, bot e destino de uma lacuna não mudam.
pub(crate) fn save_gap(conn: &Connection, gap: &Gap) -> Result<Gap, ManagerError> {
    if let Some(stored) = self::gap(conn, gap.id)? {
        if stored.version != gap.version {
            return Err(ManagerError::Conflict("a lacuna mudou enquanto era alterada; leia de novo".into()));
        }
        if stored.request_id != gap.request_id || stored.bot_id != gap.bot_id || stored.target_project != gap.target_project {
            return Err(ManagerError::Invalid("o pedido, o bot e o destino de uma lacuna não mudam".into()));
        }
    }
    let saved = Gap { version: gap.version + 1, updated_at: chrono::Utc::now(), ..gap.clone() };
    write_gap(conn, &saved)?;
    Ok(saved)
}

fn write_gap(conn: &Connection, gap: &Gap) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO bot_gaps(id, request_id, bot_id, target_project, path, state, data) VALUES (?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(id) DO UPDATE SET path = excluded.path, state = excluded.state, data = excluded.data",
        params![
            gap.id.to_string(),
            gap.request_id.to_string(),
            gap.bot_id.to_string(),
            gap.target_project.to_string(),
            gap.path,
            tag(gap.state)?,
            serde_json::to_string(gap)?
        ],
    )?;
    Ok(())
}

// --- histórico ---

pub(crate) fn add_event(conn: &Connection, event: &BotEvent) -> anyhow::Result<u32> {
    conn.execute(
        "INSERT INTO bot_events(bot_id, request_id, gap_id, data) VALUES (?1, ?2, ?3, ?4)",
        params![
            event.bot_id.to_string(),
            event.request_id.map(|id| id.to_string()),
            event.gap_id.map(|id| id.to_string()),
            serde_json::to_string(event)?
        ],
    )?;
    Ok(u32::try_from(conn.last_insert_rowid()).unwrap_or(u32::MAX))
}

/// O histórico do bot (ou só de um pedido), dos mais recentes para os mais antigos.
pub(crate) fn events(conn: &Connection, bot: Uuid, request: Option<Uuid>, limit: usize) -> anyhow::Result<Vec<BotEvent>> {
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut stmt = conn.prepare(
        "SELECT id, data FROM bot_events WHERE bot_id = ?1 AND (?2 IS NULL OR request_id = ?2)
         ORDER BY id DESC LIMIT ?3",
    )?;
    let rows = stmt.query_map(params![bot.to_string(), request.map(|id| id.to_string()), limit], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    rows.map(|row| {
        let (id, data) = row?;
        let mut event: BotEvent = serde_json::from_str(&data)?;
        // O id é o da linha: o JSON é gravado antes de o banco escolher.
        event.id = u32::try_from(id).unwrap_or(u32::MAX);
        Ok(event)
    })
    .collect()
}

/// Quando o pedido teve o primeiro evento desse tipo (ex.: o merge visto), se teve.
pub(crate) fn first_event_at(conn: &Connection, request: Uuid, kind: BotEventKind) -> anyhow::Result<Option<chrono::DateTime<chrono::Utc>>> {
    let event: Option<BotEvent> = one(
        conn,
        "SELECT data FROM bot_events WHERE request_id = ?1 AND json_extract(data, '$.kind') = ?2 ORDER BY id LIMIT 1",
        params![request.to_string(), tag(kind)?],
    )?;
    Ok(event.map(|e| e.at))
}

/// Uma linha de histórico pronta para gravar (o id sai do banco).
pub(crate) fn event(bot: Uuid, request: Option<Uuid>, gap: Option<Uuid>, kind: BotEventKind, text: String) -> BotEvent {
    BotEvent { id: 0, bot_id: bot, request_id: request, gap_id: gap, at: chrono::Utc::now(), kind, text }
}

impl Store {
    pub(crate) fn read_docbot<T>(&self, f: impl FnOnce(&Connection) -> anyhow::Result<T>) -> anyhow::Result<T> {
        f(&self.read())
    }

    /// Uma transação na conexão que grava: o que confere e o que grava ficam juntos.
    pub(crate) fn write_docbot<T>(&self, f: impl FnOnce(&Transaction<'_>) -> Result<T, ManagerError>) -> Result<T, ManagerError> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(anyhow::Error::from)?;
        let value = f(&tx)?;
        tx.commit().map_err(anyhow::Error::from)?;
        Ok(value)
    }
}
