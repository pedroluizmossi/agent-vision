//! Somas e amostras para os relatórios: ferramentas, presets, atividade por hora, custo e estimativa.

use chrono::{DateTime, Utc};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter};
use uuid::Uuid;

use crate::estimate::EstimateSample;
use crate::model::{HourActivity, Task, ToolUsage};
use super::{SUCCEEDED, Store, StoreFilter, agent_of, json_rows};

/// A consulta de [`Store::tool_usage`]. As chamadas saem só do índice `events_tool_calls` (`store/events.rs`), e por isso são
/// separadas antes de agrupar: no `GROUP BY` direto, o SQLite leva a linha inteira do evento para a ordenação.
pub(super) const TOOL_USAGE: &str = "WITH calls AS MATERIALIZED (
         SELECT e.task_id AS task, json_extract(e.data, '$.name') AS tool
         FROM tasks t JOIN events e ON e.task_id = t.id
         WHERE t.created_at >= ?1 AND instr(e.data, '\"type\":\"tool_call\"') > 0 AND json_extract(e.data, '$.type') = 'tool_call'
     ), per_task AS (
         SELECT task, tool, COUNT(*) AS calls FROM calls GROUP BY task, tool
     )
     SELECT json_extract(t.data, '$.agent'), p.tool, SUM(p.calls), COUNT(*)
     FROM per_task p JOIN tasks t ON t.id = p.task
     GROUP BY 1, 2
     ORDER BY 3 DESC, 2
     LIMIT ?2";

impl Store {
    /// Chamadas de ferramenta por agent nas tarefas criadas a partir de `since`, das mais usadas.
    pub fn tool_usage(&self, since: DateTime<Utc>, limit: usize) -> anyhow::Result<Vec<ToolUsage>> {
        let conn = self.read();
        let mut stmt = conn.prepare(TOOL_USAGE)?;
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
}

fn hour_activity(r: &rusqlite::Row) -> rusqlite::Result<HourActivity> {
    Ok(HourActivity { weekday: r.get::<_, i64>(0)? as u8, hour: r.get::<_, i64>(1)? as u8, count: r.get::<_, i64>(2)? as u64 })
}
