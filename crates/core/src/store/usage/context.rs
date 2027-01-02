//! O contexto por turno ([`crate::turn_context`]) no histórico de uso: uma linha por tarefa e turno em `usage_context`, sem
//! chave estrangeira. Segue a tarefa como o resto do histórico: sobrevive a ela, e **Limpar histórico de uso** a apaga.

use rusqlite::named_params;

use super::query::{FILTER, HistorySql};
use super::*;
use crate::model::TaskEvent;
use crate::turn_context::{ContextGroup, ContextHistory, ContextParts, ContextTask, ContextTurn, LOGGED, TurnContext, reconstruct};

/// O log de antes desta tabela já foi lido ([`Store::backfill_turn_context`]).
const DONE: &str = "usage_context_v1";

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    Ok(conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS usage_context (
             task TEXT NOT NULL, turn INTEGER NOT NULL, at INTEGER NOT NULL, project TEXT, agent TEXT NOT NULL,
             model TEXT, preset TEXT, seq INTEGER NOT NULL, data TEXT NOT NULL, parts TEXT,
             PRIMARY KEY (task, turn)
         );
         CREATE INDEX IF NOT EXISTS usage_context_at ON usage_context(at);
         CREATE INDEX IF NOT EXISTS usage_context_project_at ON usage_context(project, at);",
    )?)
}

/// A composição fica fora daqui, na coluna `parts`: ela chega depois, e a lista de tarefas não a lê.
fn write(conn: &Connection, row: TurnContext, seq: u64, replace: bool) -> anyhow::Result<usize> {
    let verb = if replace { "REPLACE" } else { "IGNORE" };
    Ok(conn.prepare_cached(&format!(
        "INSERT OR {verb} INTO usage_context (task, turn, at, project, agent, model, preset, seq, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
    ))?.execute(params![row.task_id.to_string(), row.turn, row.at.timestamp_micros(), row.project.id.map(|id| id.to_string()), row.agent.as_str(),
        row.model, row.preset_id.map(|id| id.to_string()), i64::try_from(seq)?, serde_json::to_string(&row)?])?)
}

/// A conversa voltou ou foi compactada entre os dois eventos.
fn rewrote(conn: &Connection, task: Uuid, from: i64, to: i64) -> anyhow::Result<bool> {
    Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM events WHERE task_id = ?1 AND seq > ?2 AND seq <= ?3
         AND json_extract(data,'$.type') IN ('rewound','compacted'))", params![task.to_string(), from, to], |r| r.get(0))?)
}

fn stored(conn: &Connection, task: Uuid, turn: u32) -> anyhow::Result<Option<(TurnContext, i64)>> {
    let row = conn.query_row("SELECT data, seq FROM usage_context WHERE task = ?1 AND turn = ?2", params![task.to_string(), turn],
        |r| Ok((r.get::<_, String>(0)?, r.get(1)?))).optional()?;
    row.map(|(data, seq)| Ok((serde_json::from_str(&data)?, seq))).transpose()
}

/// A composição de um turno só.
fn groups(conn: &Connection, task: Uuid, turn: u32) -> anyhow::Result<Option<Vec<ContextGroup>>> {
    let parts = conn.query_row("SELECT parts FROM usage_context WHERE task = ?1 AND turn = ?2", params![task.to_string(), turn], |r| r.get::<_, Option<String>>(0))
        .optional()?.flatten();
    Ok(parts.map(|parts| serde_json::from_str(&parts)).transpose()?)
}

fn events(conn: &Connection, task: Uuid) -> anyhow::Result<Vec<TaskEvent>> {
    let kinds = LOGGED.map(|kind| format!("'{kind}'")).join(",");
    let mut stmt = conn.prepare_cached(&format!("SELECT data FROM events WHERE task_id = ?1 AND json_extract(data,'$.type') IN ({kinds}) ORDER BY seq"))?;
    let rows = stmt.query_map([task.to_string()], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.iter().filter_map(|data| serde_json::from_str(data).ok()).collect())
}

/// O modelo de cada turno, quando o turno usou um só.
fn models(conn: &Connection, task: Uuid) -> anyhow::Result<HashMap<u32, String>> {
    let mut stmt = conn.prepare_cached("SELECT unit, min(model) FROM usage_observations WHERE source = 'tasks' AND subject = ?1 AND model <> ''
        GROUP BY unit HAVING count(DISTINCT model) = 1")?;
    Ok(stmt.query_map([task.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
}

/// As linhas do filtro, por tarefa e turno, cada uma comparada com a anterior da tarefa, mesmo que ela fique fora do filtro.
fn turns(conn: &Connection, filter: &HistorySql<'_>, task: Option<Uuid>, parts: bool) -> anyhow::Result<Vec<ContextTurn>> {
    let task = task.map(|id| id.to_string());
    let mut stmt = conn.prepare(&format!(
        "WITH o AS (SELECT 'tasks' AS source, c.task AS subject, c.turn, c.at, c.project, c.agent, c.model, c.preset, c.parts,
                        json_set(c.data,'$.origin',(SELECT json_extract(u.data,'$.origin') FROM usage_observations u
                            WHERE u.source = 'tasks' AND u.agent = c.agent AND u.subject = c.task AND u.unit = c.turn LIMIT 1)) AS data
                    FROM usage_context c WHERE :task IS NULL OR c.task = :task)
         SELECT o.data, ({FILTER}) AS hit, CASE WHEN :parts AND ({FILTER}) THEN o.parts END, json_extract(o.data,'$.origin')
         FROM o WHERE o.subject IN (SELECT o.subject FROM o WHERE {FILTER}) ORDER BY o.subject, o.turn"
    ))?;
    let mut args = filter.params().to_vec();
    args.extend_from_slice(named_params! { ":task": task, ":parts": parts });
    let mut rows = stmt.query(args.as_slice())?;
    let mut out = Vec::new();
    let mut previous: Option<TurnContext> = None;
    while let Some(row) = rows.next()? {
        let mut context: TurnContext = serde_json::from_str(&row.get::<_, String>(0)?)?;
        let before = previous.replace(context.clone()).filter(|p| p.task_id == context.task_id);
        if row.get::<_, Option<bool>>(1)? != Some(true) { continue }
        context.groups = row.get::<_, Option<String>>(2)?.map(|parts| serde_json::from_str(&parts)).transpose()?;
        let origin = row.get::<_, Option<String>>(3)?.and_then(|name| serde_json::from_value(name.into()).ok());
        out.push(ContextTurn { origin, ..ContextTurn::after(before.as_ref(), context) });
    }
    Ok(out)
}

/// Os turnos do CSV, dos mais novos, com a mesma página das outras linhas.
pub(super) fn export(conn: &Connection, filter: &HistorySql<'_>, limit: Option<usize>, offset: usize) -> anyhow::Result<Vec<ContextTurn>> {
    let mut rows = turns(conn, filter, None, true)?;
    rows.sort_by(|a, b| b.context.at.cmp(&a.context.at).then_with(|| (a.context.task_id, a.context.turn).cmp(&(b.context.task_id, b.context.turn))));
    Ok(rows.into_iter().skip(offset).take(limit.unwrap_or(usize::MAX)).collect())
}

/// Apaga as linhas de um pedido de limpeza, com o escopo e os parâmetros das outras tabelas.
pub(super) fn purge(conn: &Connection, scope: &str, filter: &[&dyn rusqlite::ToSql]) -> anyhow::Result<()> {
    conn.execute(&format!("DELETE FROM usage_context WHERE (?1 = 'tasks' OR ?1 = 'all') AND {scope} AND ?5 IS NOT NULL"), filter)?;
    Ok(())
}

impl Store {
    /// Grava o contexto do turno que acabou. `seq`: o último evento dele.
    pub(crate) fn save_turn_context(&self, task: &Task, mut row: TurnContext, seq: u64) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let a = attempt_context(&tx, task, false)?;
        if purged_by(&tx, HistorySource::Tasks, a.project.id, Some(row.at), None)? { return Ok(()) }
        row.project = a.project;
        row.preset_id = a.preset_id;
        if let Some((old, _)) = stored(&tx, row.task_id, row.turn)? { row.follow(old); }
        if row.turn > 1 && let Some((_, from)) = stored(&tx, row.task_id, row.turn - 1)? {
            row.rewritten |= rewrote(&tx, row.task_id, from, i64::try_from(seq)?)?;
        }
        write(&tx, row, seq, true)?;
        Ok(tx.commit()?)
    }

    /// Junta à linha do turno o que ocupava o contexto no fim dele. Sem efeito se ela foi limpa ou se outra resposta do mesmo
    /// turno já a trocou (o `seq` mudou).
    pub(crate) fn save_context_groups(&self, task: Uuid, turn: u32, seq: u64, groups: &[ContextGroup]) -> anyhow::Result<()> {
        self.conn().execute("UPDATE usage_context SET parts = ?4 WHERE task = ?1 AND turn = ?2 AND seq = ?3",
            params![task.to_string(), turn, i64::try_from(seq)?, serde_json::to_string(groups)?])?;
        Ok(())
    }

    /// Refaz pelo log as linhas de antes da tabela, uma vez por banco. Cada tarefa é lida numa conexão de leitura e gravada
    /// numa transação curta: o daemon atende enquanto isto roda. Não troca a linha que o `Runner` gravou nem traz de volta a
    /// que o usuário limpou. Interrompido, recomeça na próxima subida.
    pub(crate) fn backfill_turn_context(&self) -> anyhow::Result<usize> {
        if has_setting(&self.read(), DONE)? { return Ok(0) }
        let ids: Vec<String> = {
            let conn = self.read();
            conn.prepare("SELECT id FROM tasks ORDER BY created_at, id")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        let mut written = 0;
        for id in ids {
            let (task, rows) = {
                let conn = self.read();
                // A tarefa e os eventos do mesmo instante: um turno que começasse no meio mudaria a contagem.
                let tx = conn.unchecked_transaction()?;
                let data: Option<String> = tx.query_row("SELECT data FROM tasks WHERE id = ?1", [&id], |r| r.get(0)).optional()?;
                let Some(task) = data.and_then(|data| serde_json::from_str::<Task>(&data).ok()) else { continue };
                let events = events(&tx, task.id)?;
                let rows = reconstruct(&task, &events, &models(&tx, task.id)?);
                (task, rows)
            };
            if rows.is_empty() { continue }
            let mut conn = self.conn();
            let tx = conn.transaction()?;
            let a = attempt_context(&tx, &task, true)?;
            for (mut row, seq) in rows {
                if purged_by(&tx, HistorySource::Tasks, a.project.id, Some(row.at), None)? { continue }
                row.project = a.project.clone();
                row.preset_id = a.preset_id;
                let turn = row.turn;
                if write(&tx, row, seq, false)? == 0 { continue }
                written += 1;
                // O turno seguinte pode ter acabado antes, sem esta linha para se comparar.
                if let Some((mut next, to)) = stored(&tx, task.id, turn + 1)?
                    && !next.rewritten && rewrote(&tx, task.id, i64::try_from(seq)?, to)?
                {
                    next.rewritten = true;
                    tx.execute("UPDATE usage_context SET data = ?3 WHERE task = ?1 AND turn = ?2",
                        params![task.id.to_string(), turn + 1, serde_json::to_string(&next)?])?;
                }
            }
            tx.commit()?;
        }
        self.conn().execute("INSERT OR IGNORE INTO settings (key, data) VALUES (?1, 'true')", [DONE])?;
        Ok(written)
    }

    /// As tarefas que mais crescem no filtro, só nos projetos de `inside`, e, com `task`, os turnos dela, com a composição dos
    /// que `parts` pede.
    pub(crate) fn context_history(
        &self, filter: &HistoryFilter, task: Option<Uuid>, parts: ContextParts, inside: impl Fn(&UsageProject) -> bool,
    ) -> anyhow::Result<ContextHistory> {
        let conn = self.read();
        let mut turns = turns(&conn, &HistorySql::new(filter), task, task.is_some() && parts == ContextParts::All)?;
        turns.retain(|t| inside(&t.context.project));
        if task.is_some() && parts == ContextParts::Last && let Some(last) = turns.last_mut() {
            last.context.groups = groups(&conn, last.context.task_id, last.context.turn)?;
        }
        let mut tasks: Vec<ContextTask> = turns.chunk_by(|a, b| a.context.task_id == b.context.task_id).filter_map(ContextTask::of).collect();
        tasks.sort_by(|a, b| b.growth.cmp(&a.growth).then_with(|| b.peak.cmp(&a.peak)).then_with(|| a.task_id.cmp(&b.task_id)));
        let limit = filter.limit.unwrap_or(20).clamp(1, 200);
        let more_tasks = tasks.len() > limit;
        tasks.truncate(limit);
        for row in &mut tasks {
            let sql = format!(
                "SELECT coalesce(nullif(json_extract(data,'$.title'),''), nullif(substr(json_extract(data,'$.prompt'),1,120),''), substr({},1,120)) FROM tasks WHERE id = ?1",
                crate::store::search::CITED.replace("NEW.data", "data"),
            );
            row.title = conn.query_row(&sql, [row.task_id.to_string()], |r| r.get(0)).optional()?.flatten();
        }
        Ok(ContextHistory { tasks, more_tasks, turns: if task.is_some() { turns } else { Vec::new() } })
    }
}

#[cfg(test)]
mod tests;
