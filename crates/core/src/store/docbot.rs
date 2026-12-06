//! Persistência dos bots: bots, vínculos, pedidos, análises, lacunas, histórico e os PRs que os gatilhos já viram
//! (regras em `crate::docbot`). Cada registro é o JSON inteiro em `data` (ADR 0002), com colunas só para o que
//! precisa de índice ou unicidade:
//!
//! - `links` guarda os vínculos, reaproveitados por vários bots. O bot grava só `link_ids`; `links` é resolvido
//!   na leitura ([`bot`], [`bots`]) e nunca vai para o JSON do bot.
//! - **Migração na abertura** ([`init`]): bot gravado com `links` embutidos e sem `link_ids` tem cada vínculo
//!   inserido em `links` com o mesmo `id` (lacunas e pedidos que guardam o id continuam valendo); bot `docs` sem o
//!   campo `triggers` ganha `pull_opened` e `pull_updated` com `docs_review`, **desligados**.
//! - `bot_seen` é o que os gatilhos de PR já viram, por `(bot, gatilho, repositório, número)`: o head SHA e o
//!   estado. A linha de número 0 marca que o gatilho já fez a primeira volta naquele repositório.
//! - `bot_item_seen` é o que os gatilhos `work_item_added` já viram, por `(bot, gatilho, board, item)`. A linha de
//!   item vazio marca a primeira leitura do board, com a hora em `at`: só item criado depois dela (ou, sem data, nunca
//!   visto) dispara.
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
use crate::docbot::{
    Analysis, AnalysisStatus, Bot, BotEvent, BotEventKind, BotKind, BotLink, BotTrigger, DocRequest, Gap, GapState,
    TriggerAction, TriggerEvent,
};

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bots (
            id TEXT PRIMARY KEY, data TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS links (
            id TEXT PRIMARY KEY, data TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS bot_seen (
            bot_id TEXT NOT NULL, trigger_id TEXT NOT NULL, home TEXT NOT NULL, number INTEGER NOT NULL,
            head_sha TEXT NOT NULL, state TEXT NOT NULL, at TEXT NOT NULL,
            PRIMARY KEY(bot_id, trigger_id, home, number)
         );
         CREATE TABLE IF NOT EXISTS bot_item_seen (
            bot_id TEXT NOT NULL, trigger_id TEXT NOT NULL, board TEXT NOT NULL, item TEXT NOT NULL, at TEXT NOT NULL,
            PRIMARY KEY(bot_id, trigger_id, board, item)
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
    migrate_bots(conn)
}

/// Os bots gravados antes dos vínculos próprios e dos gatilhos (ver o `//!`). Idempotente: o bot migrado não tem
/// mais `links` no JSON e tem `triggers`.
fn migrate_bots(conn: &Connection) -> anyhow::Result<()> {
    let stored: Vec<(String, String)> = {
        let mut stmt = conn.prepare(
            "SELECT id, data FROM bots
             WHERE json_array_length(data, '$.links') > 0 OR json_type(data, '$.triggers') IS NULL",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
    };
    for (id, data) in stored {
        let raw: serde_json::Value = serde_json::from_str(&data)?;
        let mut bot: Bot = serde_json::from_value(raw.clone())?;
        if raw.get("triggers").is_none() && bot.kind == BotKind::Docs {
            bot.triggers = [TriggerEvent::PullOpened, TriggerEvent::PullUpdated]
                .into_iter()
                .map(|event| BotTrigger {
                    id: Uuid::new_v4(),
                    event,
                    enabled: false,
                    action: TriggerAction::DocsReview,
                    prompt: String::new(),
                })
                .collect();
        }
        for link in std::mem::take(&mut bot.links) {
            // O mesmo id: lacunas e pedidos guardam o id do vínculo.
            conn.execute(
                "INSERT INTO links(id, data) VALUES (?1, ?2) ON CONFLICT(id) DO NOTHING",
                params![link.id.to_string(), serde_json::to_string(&link)?],
            )?;
            if !bot.link_ids.contains(&link.id) {
                bot.link_ids.push(link.id);
            }
        }
        tracing::info!(bot = %id, "bot migrado para os vínculos próprios e os gatilhos");
        save_bot(conn, &bot)?;
    }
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

/// Os bots, com os vínculos resolvidos.
pub(crate) fn bots(conn: &Connection) -> anyhow::Result<Vec<Bot>> {
    let mut bots: Vec<Bot> = rows(conn, "SELECT data FROM bots ORDER BY rowid", [])?;
    for bot in &mut bots {
        resolve_links(conn, bot)?;
    }
    Ok(bots)
}

pub(crate) fn bot(conn: &Connection, id: Uuid) -> anyhow::Result<Option<Bot>> {
    let Some(mut bot) = one::<Bot>(conn, "SELECT data FROM bots WHERE id = ?1", [id.to_string()])? else { return Ok(None) };
    resolve_links(conn, &mut bot)?;
    Ok(Some(bot))
}

/// `links` a partir de `link_ids`, na ordem do bot. Um id que não está mais na tabela fica de fora.
fn resolve_links(conn: &Connection, bot: &mut Bot) -> anyhow::Result<()> {
    bot.links = Vec::with_capacity(bot.link_ids.len());
    for id in &bot.link_ids {
        if let Some(link) = link(conn, *id)? {
            bot.links.push(link);
        }
    }
    Ok(())
}

/// Grava o bot sem `links` (só os ids).
pub(crate) fn save_bot(conn: &Connection, bot: &Bot) -> anyhow::Result<()> {
    let stored = Bot { links: Vec::new(), ..bot.clone() };
    conn.execute(
        "INSERT INTO bots(id, data) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET data = excluded.data",
        params![bot.id.to_string(), serde_json::to_string(&stored)?],
    )?;
    Ok(())
}

// --- vínculos ---

pub(crate) fn links(conn: &Connection) -> anyhow::Result<Vec<BotLink>> {
    rows(conn, "SELECT data FROM links ORDER BY rowid", [])
}

pub(crate) fn link(conn: &Connection, id: Uuid) -> anyhow::Result<Option<BotLink>> {
    one(conn, "SELECT data FROM links WHERE id = ?1", [id.to_string()])
}

pub(crate) fn save_link(conn: &Connection, link: &BotLink) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO links(id, data) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET data = excluded.data",
        params![link.id.to_string(), serde_json::to_string(link)?],
    )?;
    Ok(())
}

/// Devolve se existia. Quem chama confere antes se algum bot usa o vínculo.
pub(crate) fn delete_link(conn: &Connection, id: Uuid) -> anyhow::Result<bool> {
    Ok(conn.execute("DELETE FROM links WHERE id = ?1", [id.to_string()])? > 0)
}

// --- o que os gatilhos já viram ---

/// Um PR lembrado por um gatilho (`bot_seen`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SeenRow {
    pub number: u32,
    pub head_sha: String,
    /// `open` ou `merged`.
    pub state: String,
}

/// As linhas de um gatilho num repositório; a de número 0 é a marca da primeira volta.
pub(crate) fn seen(conn: &Connection, bot: Uuid, trigger: Uuid, home: &str) -> anyhow::Result<Vec<SeenRow>> {
    let mut stmt =
        conn.prepare("SELECT number, head_sha, state FROM bot_seen WHERE bot_id = ?1 AND trigger_id = ?2 AND home = ?3")?;
    let rows = stmt.query_map(params![bot.to_string(), trigger.to_string(), home], |r| {
        Ok(SeenRow { number: r.get(0)?, head_sha: r.get(1)?, state: r.get(2)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn remember(conn: &Connection, bot: Uuid, trigger: Uuid, home: &str, row: &SeenRow) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO bot_seen(bot_id, trigger_id, home, number, head_sha, state, at) VALUES (?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(bot_id, trigger_id, home, number) DO UPDATE SET
            head_sha = excluded.head_sha, state = excluded.state, at = excluded.at",
        params![
            bot.to_string(),
            trigger.to_string(),
            home,
            row.number,
            row.head_sha,
            row.state,
            chrono::Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

/// Esquece o que os gatilhos do bot viram, menos os de `keep` (os ligados) e, com `homes`, só nesses repositórios:
/// ligar de novo, ou devolver o vínculo de um repositório, recomeça pela primeira volta.
pub(crate) fn forget_seen(conn: &Connection, bot: Uuid, keep: &[Uuid], homes: Option<&[String]>) -> anyhow::Result<()> {
    let mut sql = "DELETE FROM bot_seen WHERE bot_id = ?".to_owned();
    let mut args = vec![bot.to_string()];
    let mut keeps = Vec::new();
    if !keep.is_empty() {
        keeps.push(format!("trigger_id IN ({})", vec!["?"; keep.len()].join(",")));
        args.extend(keep.iter().map(Uuid::to_string));
    }
    if let Some(homes) = homes {
        if homes.is_empty() {
            keeps.clear();
            args.truncate(1);
        } else {
            keeps.push(format!("home IN ({})", vec!["?"; homes.len()].join(",")));
            args.extend(homes.iter().cloned());
        }
    }
    if !keep.is_empty() && !keeps.is_empty() {
        sql.push_str(&format!(" AND NOT ({})", keeps.join(" AND ")));
    }
    conn.execute(&sql, rusqlite::params_from_iter(args))?;
    Ok(())
}

/// O que um gatilho `work_item_added` viu num board: quando leu o board pela primeira vez (`None`: ainda não leu) e
/// os ids dos itens.
pub(crate) fn item_seen(
    conn: &Connection,
    bot: Uuid,
    trigger: Uuid,
    board: &str,
) -> anyhow::Result<(Option<chrono::DateTime<chrono::Utc>>, std::collections::HashSet<String>)> {
    let mut stmt = conn.prepare("SELECT item, at FROM bot_item_seen WHERE bot_id = ?1 AND trigger_id = ?2 AND board = ?3")?;
    let rows = stmt.query_map(params![bot.to_string(), trigger.to_string(), board], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut primed = None;
    let mut items = std::collections::HashSet::new();
    for row in rows {
        let (item, at) = row?;
        if item.is_empty() {
            primed = chrono::DateTime::parse_from_rfc3339(&at).ok().map(|at| at.with_timezone(&chrono::Utc));
        } else {
            items.insert(item);
        }
    }
    Ok((primed, items))
}

/// Lembra os itens vistos no board; com `primed`, marca também a primeira leitura (a hora em que o gatilho começou a
/// valer ali).
pub(crate) fn remember_items(
    conn: &Connection,
    bot: Uuid,
    trigger: Uuid,
    board: &str,
    items: &[&str],
    primed: Option<chrono::DateTime<chrono::Utc>>,
) -> anyhow::Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    let (bot, trigger) = (bot.to_string(), trigger.to_string());
    let mut stmt = conn.prepare(
        "INSERT INTO bot_item_seen(bot_id, trigger_id, board, item, at) VALUES (?1,?2,?3,?4,?5)
         ON CONFLICT(bot_id, trigger_id, board, item) DO NOTHING",
    )?;
    if let Some(at) = primed {
        stmt.execute(params![bot, trigger, board, "", at.to_rfc3339()])?;
    }
    for item in items.iter().filter(|i| !i.is_empty()) {
        stmt.execute(params![bot, trigger, board, item, now])?;
    }
    Ok(())
}

/// Esquece o que os gatilhos `work_item_added` do bot viram, menos os de `keep` (os ligados): ligar de novo recomeça
/// pela primeira leitura, que só registra.
pub(crate) fn forget_item_seen(conn: &Connection, bot: Uuid, keep: &[Uuid]) -> anyhow::Result<()> {
    let mut sql = "DELETE FROM bot_item_seen WHERE bot_id = ?".to_owned();
    let mut args = vec![bot.to_string()];
    if !keep.is_empty() {
        sql.push_str(&format!(" AND trigger_id NOT IN ({})", vec!["?"; keep.len()].join(",")));
        args.extend(keep.iter().map(Uuid::to_string));
    }
    conn.execute(&sql, rusqlite::params_from_iter(args))?;
    Ok(())
}

/// Apaga o bot e tudo o que é dele: pedidos, análises, lacunas, histórico e o que os gatilhos viram (os vínculos
/// ficam: são cadastro próprio). Devolve se existia.
pub(crate) fn delete_bot(tx: &Transaction<'_>, id: Uuid) -> anyhow::Result<bool> {
    let id = id.to_string();
    tx.execute(
        "DELETE FROM bot_analyses WHERE request_id IN (SELECT id FROM bot_requests WHERE bot_id = ?1)",
        [&id],
    )?;
    tx.execute("DELETE FROM bot_gaps WHERE bot_id = ?1", [&id])?;
    tx.execute("DELETE FROM bot_events WHERE bot_id = ?1", [&id])?;
    tx.execute("DELETE FROM bot_requests WHERE bot_id = ?1", [&id])?;
    tx.execute("DELETE FROM bot_seen WHERE bot_id = ?1", [&id])?;
    tx.execute("DELETE FROM bot_item_seen WHERE bot_id = ?1", [&id])?;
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
