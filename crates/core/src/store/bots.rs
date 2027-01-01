//! Os bots guardam IDs dos vínculos e o estado dos gatilhos fica em tabelas próprias.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use uuid::Uuid;

use super::{Store, has_column};
use crate::ManagerError;
use crate::bots::{Bot, BotEvent, BotEventKind, BotLink, RunSource, TriggerEvent};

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
            head_sha TEXT NOT NULL, state TEXT NOT NULL, at TEXT NOT NULL, failed INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(bot_id, trigger_id, home, number)
         );
         CREATE TABLE IF NOT EXISTS bot_item_seen (
            bot_id TEXT NOT NULL, trigger_id TEXT NOT NULL, board TEXT NOT NULL, item TEXT NOT NULL, at TEXT NOT NULL,
            PRIMARY KEY(bot_id, trigger_id, board, item)
         );
         CREATE TABLE IF NOT EXISTS bot_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT, bot_id TEXT NOT NULL,
            data TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS bot_events_bot ON bot_events(bot_id);",
    )?;
    // Até a ADR 0107 nenhum gatilho olhava o CI.
    if !has_column(conn, "bot_seen", "failed")? {
        conn.execute("ALTER TABLE bot_seen ADD COLUMN failed INTEGER NOT NULL DEFAULT 0", [])?;
    }
    migrate_links(conn)
}

/// Os bots gravados antes dos vínculos próprios levavam os vínculos no JSON (`links`): eles passam para a tabela
/// `links`, com o mesmo id, e para `link_ids`. Idempotente: o bot migrado não tem mais `links` no JSON.
fn migrate_links(conn: &Connection) -> anyhow::Result<()> {
    let stored: Vec<Bot> = rows(conn, &format!("{} WHERE json_array_length(bots.data, '$.links') > 0", *BOT_SELECT), [])?;
    for mut bot in stored {
        for link in std::mem::take(&mut bot.links) {
            conn.execute(
                "INSERT INTO links(id, data) VALUES (?1, ?2) ON CONFLICT(id) DO NOTHING",
                params![link.id.to_string(), serde_json::to_string(&link)?],
            )?;
            if !bot.link_ids.contains(&link.id) {
                bot.link_ids.push(link.id);
            }
        }
        tracing::info!(bot = %bot.id, "bot migrado para os vínculos próprios");
        save_bot(conn, &bot)?;
    }
    Ok(())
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

/// Só gatilhos com uma ação e um evento que esta versão conhece entram: os outros ficam no banco e não disparam. Sem isto, voltar de uma
/// versão mais nova com um evento dela impediria de ler todos os bots.
static BOT_SELECT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let events: Vec<String> = TriggerEvent::ALL.iter().map(|event| format!("'{}'", RunSource::from(*event).as_str())).collect();
    format!(
        "SELECT json_set(data, '$.triggers', json((
            SELECT json_group_array(json(value)) FROM json_each(bots.data, '$.triggers')
            WHERE json_extract(value, '$.action') IN ('run', 'workflow') AND json_extract(value, '$.event') IN ({})
        ))) FROM bots",
        events.join(", ")
    )
});

/// Os bots, com os vínculos resolvidos.
pub(crate) fn bots(conn: &Connection) -> anyhow::Result<Vec<Bot>> {
    let mut bots: Vec<Bot> = rows(conn, &format!("{} ORDER BY rowid", *BOT_SELECT), [])?;
    for bot in &mut bots {
        resolve_links(conn, bot)?;
    }
    Ok(bots)
}

pub(crate) fn bot(conn: &Connection, id: Uuid) -> anyhow::Result<Option<Bot>> {
    let Some(mut bot) = one::<Bot>(conn, &format!("{} WHERE id = ?1", *BOT_SELECT), [id.to_string()])? else { return Ok(None) };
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
    /// `crate::bots::events::SeenState`, ou `primed` na marca da primeira volta.
    pub state: String,
    pub at: chrono::DateTime<chrono::Utc>,
    /// Falhas seguidas do CI, nos gatilhos dele.
    pub failed: u32,
}

/// As linhas de um gatilho num repositório; a de número 0 é a marca da primeira volta.
pub(crate) fn seen(conn: &Connection, bot: Uuid, trigger: Uuid, home: &str) -> anyhow::Result<Vec<SeenRow>> {
    let mut stmt =
        conn.prepare("SELECT number, head_sha, state, at, failed FROM bot_seen WHERE bot_id = ?1 AND trigger_id = ?2 AND home = ?3")?;
    let rows = stmt.query_map(params![bot.to_string(), trigger.to_string(), home], |r| {
        let at = r.get::<_, String>(3)?.parse().unwrap_or_else(|_| chrono::Utc::now());
        Ok(SeenRow { number: r.get(0)?, head_sha: r.get(1)?, state: r.get(2)?, at, failed: r.get(4)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn remember(conn: &Connection, bot: Uuid, trigger: Uuid, home: &str, row: &SeenRow) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO bot_seen(bot_id, trigger_id, home, number, head_sha, state, at, failed) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(bot_id, trigger_id, home, number) DO UPDATE SET
            head_sha = excluded.head_sha, state = excluded.state, at = excluded.at, failed = excluded.failed",
        params![
            bot.to_string(),
            trigger.to_string(),
            home,
            row.number,
            row.head_sha,
            row.state,
            row.at.to_rfc3339(),
            row.failed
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

/// Apaga o bot e tudo o que é dele: histórico e o que os gatilhos viram (os vínculos
/// ficam: são cadastro próprio). Devolve se existia.
pub(crate) fn delete_bot(tx: &Transaction<'_>, id: Uuid) -> anyhow::Result<bool> {
    let id = id.to_string();
    tx.execute("DELETE FROM bot_events WHERE bot_id = ?1", [&id])?;
    tx.execute("DELETE FROM bot_seen WHERE bot_id = ?1", [&id])?;
    tx.execute("DELETE FROM bot_item_seen WHERE bot_id = ?1", [&id])?;
    Ok(tx.execute("DELETE FROM bots WHERE id = ?1", [&id])? > 0)
}

pub(crate) fn add_event(conn: &Connection, event: &BotEvent) -> anyhow::Result<u32> {
    conn.execute(
        "INSERT INTO bot_events(bot_id, data) VALUES (?1, ?2)",
        params![
            event.bot_id.to_string(),
            serde_json::to_string(event)?
        ],
    )?;
    Ok(u32::try_from(conn.last_insert_rowid()).unwrap_or(u32::MAX))
}

/// O histórico do bot, dos mais recentes para os mais antigos.
pub(crate) fn events(conn: &Connection, bot: Uuid, limit: usize) -> anyhow::Result<Vec<BotEvent>> {
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut stmt = conn.prepare(
        "SELECT id, data FROM bot_events WHERE bot_id = ?1 AND json_extract(data, '$.kind') IN ('trigger_fired', 'trigger_failed')
         ORDER BY id DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![bot.to_string(), limit], |r| {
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

/// Uma linha de histórico pronta para gravar (o id sai do banco).
pub(crate) fn event(bot: Uuid, kind: BotEventKind, text: String) -> BotEvent {
    BotEvent { id: 0, bot_id: bot, at: chrono::Utc::now(), kind, text }
}

impl Store {
    pub(crate) fn read_bots<T>(&self, f: impl FnOnce(&Connection) -> anyhow::Result<T>) -> anyhow::Result<T> {
        f(&self.read())
    }

    /// Uma transação na conexão que grava: o que confere e o que grava ficam juntos.
    pub(crate) fn write_bots<T>(&self, f: impl FnOnce(&Transaction<'_>) -> Result<T, ManagerError>) -> Result<T, ManagerError> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(anyhow::Error::from)?;
        let value = f(&tx)?;
        tx.commit().map_err(anyhow::Error::from)?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acao_ou_evento_de_outra_versao_nunca_vira_execucao_nem_esconde_o_bot() {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        let id = Uuid::new_v4();
        let trigger = |event: &str, action: &str| serde_json::json!({
            "id": Uuid::new_v4(), "event": event, "enabled": true, "action": action
        });
        let run = trigger("checks_failed", "run");
        let data = serde_json::json!({
            "id": id, "name": "Revisor", "triggers": [trigger("pull_opened", "desconhecida"), trigger("lua_cheia", "run"), run],
            "created_at": chrono::Utc::now(), "updated_at": chrono::Utc::now()
        });
        conn.execute("INSERT INTO bots(id, data) VALUES (?1, ?2)", params![id.to_string(), data.to_string()]).unwrap();
        let saved = bot(&conn, id).unwrap().unwrap();
        assert_eq!(saved.triggers.len(), 1);
        assert_eq!(run["id"], saved.triggers[0].id.to_string());
        assert_eq!(bots(&conn).unwrap(), vec![saved]);
    }

    #[test]
    fn bot_antigo_com_vinculos_no_json_vai_para_a_tabela_de_vinculos() {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        let (id, link) = (Uuid::new_v4(), Uuid::new_v4());
        let data = serde_json::json!({
            "id": id, "name": "Docs", "kind": "docs",
            "links": [{"id": link, "from_project": Uuid::new_v4(), "to_project": Uuid::new_v4(), "role": "portal"}],
            "created_at": chrono::Utc::now(), "updated_at": chrono::Utc::now()
        });
        conn.execute("INSERT INTO bots(id, data) VALUES (?1, ?2)", params![id.to_string(), data.to_string()]).unwrap();
        // Na abertura seguinte do banco, e de novo sem repetir.
        init(&conn).unwrap();
        init(&conn).unwrap();
        let saved = bot(&conn, id).unwrap().unwrap();
        assert_eq!(saved.link_ids, vec![link]);
        assert_eq!((saved.links.len(), saved.links[0].role.as_str()), (1, "portal"));
        assert_eq!(links(&conn).unwrap().len(), 1);
    }
}
