//! A retenção do detalhe das ferramentas (ADR 0120): encurta a saída e o arquivo escrito nos eventos das tarefas paradas.
//!
//! - Nada é apagado, e só estes dois textos mudam. O evento continua dizendo o tamanho original.
//! - Grava com `UPDATE`: os gatilhos da busca são de `INSERT`, e um `INSERT OR REPLACE` refaria o índice.
//! - Uma transação por tarefa, que confere de novo se ela continua parada. Os eventos são lidos e cortados antes, fora da
//!   conexão que grava.
//! - `history_shortened` guarda até que evento cada tarefa já passou, para a passada diária não reler o log inteiro.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use uuid::Uuid;

use super::Store;
use crate::adapters::{cut_written, truncate_at};

/// Quanto fica de cada saída e de cada arquivo escrito.
pub(crate) const KEEP_CHARS: usize = 2_000;

/// As tarefas paradas desde antes de `?1`, também as que aguardam revisão.
const IDLE: &str = "t.status IN ('review', 'completed', 'failed', 'cancelled')
    AND julianday(ifnull(json_extract(t.data, '$.finished_at'), t.created_at)) < julianday(?1)";

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS history_shortened (task_id TEXT PRIMARY KEY, seq INTEGER NOT NULL);")?;
    Ok(())
}

pub(super) fn task_deleted(conn: &Connection, id: Uuid) -> anyhow::Result<()> {
    conn.execute("DELETE FROM history_shortened WHERE task_id = ?1", [id.to_string()])?;
    Ok(())
}

/// O evento com a saída ou o arquivo encurtado. `None`: não há o que encurtar. Mexe no JSON, e não no tipo, para não perder um
/// campo que uma versão mais nova tenha gravado.
fn shorten(data: &str) -> Option<String> {
    let mut event: Value = serde_json::from_str(data).ok()?;
    match event["type"].as_str()? {
        "tool_result" => {
            let (output, total) = truncate_at(event["output"].as_str()?, KEEP_CHARS);
            let total = total?;
            // A que já foi cortada aqui passa do teto só pelo aviso do corte.
            if output == event["output"] {
                return None;
            }
            event["output"] = output.into();
            if event["full_chars"].is_null() {
                event["full_chars"] = total.into();
            }
        }
        "tool_call" => {
            let name = event["name"].as_str()?.to_owned();
            let full = cut_written(&name, &mut event["input"], KEEP_CHARS)?;
            if event["full_content"].is_null() {
                event["full_content"] = serde_json::to_value(full).ok()?;
            }
        }
        _ => return None,
    }
    Some(event.to_string())
}

impl Store {
    /// As tarefas paradas desde antes de `before` com eventos que a retenção ainda não viu.
    pub(crate) fn history_candidates(&self, before: DateTime<Utc>) -> anyhow::Result<Vec<Uuid>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!(
            "SELECT t.id FROM tasks t LEFT JOIN history_shortened h ON h.task_id = t.id
             WHERE {IDLE} AND (SELECT MAX(seq) FROM events WHERE task_id = t.id) > ifnull(h.seq, -1)
             ORDER BY t.created_at"
        ))?;
        let rows = stmt.query_map([before.to_rfc3339()], |r| r.get::<_, String>(0))?;
        rows.map(|id| Ok(Uuid::parse_str(&id?)?)).collect()
    }

    /// Encurta o detalhe da tarefa, se ela continua parada desde antes de `before`. Devolve quantos bytes os eventos
    /// perderam (ou perderiam, com `dry_run`).
    pub(crate) fn shorten_history(&self, id: Uuid, before: DateTime<Utc>, dry_run: bool) -> anyhow::Result<u64> {
        let task = id.to_string();
        let (last, changed, saved) = {
            let conn = self.read();
            let seen: Option<i64> = conn.query_row("SELECT seq FROM history_shortened WHERE task_id = ?1", [&task], |r| r.get(0)).optional()?;
            let last: Option<i64> = conn.query_row("SELECT MAX(seq) FROM events WHERE task_id = ?1", [&task], |r| r.get(0))?;
            let Some(last) = last else { return Ok(0) };
            // `octet_length` sai do cabeçalho da linha: o evento pequeno nem é lido.
            let mut stmt = conn.prepare_cached(
                "SELECT seq, data FROM events WHERE task_id = ?1 AND seq > ?2 AND seq <= ?3 AND octet_length(data) > ?4",
            )?;
            let mut rows = stmt.query(params![task, seen.unwrap_or(-1), last, KEEP_CHARS as i64])?;
            let (mut changed, mut saved) = (Vec::new(), 0);
            while let Some(row) = rows.next()? {
                let data = row.get_ref(1)?.as_str()?;
                if let Some(short) = shorten(data) {
                    saved += data.len().saturating_sub(short.len()) as u64;
                    if !dry_run {
                        changed.push((row.get::<_, i64>(0)?, short));
                    }
                }
            }
            (last, changed, saved)
        };
        if dry_run {
            return Ok(saved);
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        // Um turno pode ter começado desde a leitura.
        if !tx.query_row(&format!("SELECT EXISTS (SELECT 1 FROM tasks t WHERE {IDLE} AND t.id = ?2)"), params![before.to_rfc3339(), task], |r| r.get(0))? {
            return Ok(0);
        }
        {
            let mut update = tx.prepare_cached("UPDATE events SET data = ?3 WHERE task_id = ?1 AND seq = ?2")?;
            for (seq, data) in &changed {
                update.execute(params![task, seq, data])?;
            }
        }
        tx.execute(
            "INSERT INTO history_shortened (task_id, seq) VALUES (?1, ?2) ON CONFLICT(task_id) DO UPDATE SET seq = excluded.seq",
            params![task, last],
        )?;
        tx.commit()?;
        Ok(saved)
    }
}
