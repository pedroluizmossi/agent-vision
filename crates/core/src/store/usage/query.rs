//! Consultas e exclusão do histórico. O filtro é compartilhado entre as leituras e o CSV.

use super::origin::OPENED;
use super::*;
use crate::store::UNSETTLED;

const MONEY: &str = "json_type(o.data,'$.money.spent_reported_usd') <> 'null'
    OR json_type(o.data,'$.money.spent_estimated_usd') <> 'null' OR json_type(o.data,'$.money.legacy_spent_usd') <> 'null'
    OR json_type(o.data,'$.money.api_equivalent_usd') <> 'null'";
const SPENT: &str = "CASE WHEN json_type(o.data,'$.money.spent_reported_usd') <> 'null'
    OR json_type(o.data,'$.money.spent_estimated_usd') <> 'null' OR json_type(o.data,'$.money.legacy_spent_usd') <> 'null'
    THEN coalesce(json_extract(o.data,'$.money.spent_reported_usd'),0) + coalesce(json_extract(o.data,'$.money.spent_estimated_usd'),0)
         + coalesce(json_extract(o.data,'$.money.legacy_spent_usd'),0) END";
/// Duração medida; sem ela, as sessões raiz usam o intervalo observado no balde horário (como antes
/// do histórico), e as subsessões ficam de fora para não somar tempo paralelo.
const DURATION: &str = "coalesce(json_extract(o.data,'$.active_seconds'), CASE WHEN o.source = 'sessions' AND o.session_parent IS NULL
    THEN max(0, (julianday(json_extract(o.data,'$.last_at')) - julianday(json_extract(o.data,'$.first_at'))) * 86400) END)";
const TOKENS: &str ="coalesce(json_extract(o.data,'$.tokens.input'),0) + coalesce(json_extract(o.data,'$.tokens.output'),0)";
pub(super) const FILTER: &str = "(:source = 'all' OR o.source = :source) AND (:from IS NULL OR o.at >= :from)
    AND (:to IS NULL OR o.at < :to) AND (:project IS NULL OR o.project = :project)
    AND (:agent IS NULL OR o.agent = :agent) AND (:model IS NULL OR o.model = :model)
    AND (:preset IS NULL OR o.preset = :preset)
    AND (:result IS NULL OR (o.source = 'tasks' AND EXISTS (SELECT 1 FROM usage_attempts r WHERE r.task_id = o.subject AND r.result = :result)))
    AND (:origins IS NULL OR ifnull(json_extract(o.data,'$.origin'),'unknown') IN (SELECT value FROM json_each(:origins)))";
/// A condição de origem de [`FILTER`], sozinha.
const OF_ORIGIN: &str = "(:origins IS NULL OR ifnull(json_extract(o.data,'$.origin'),'unknown') IN (SELECT value FROM json_each(:origins)))";
const ATTEMPT_FILTER: &str = ":source <> 'sessions' AND (:project IS NULL OR a.project = :project)
    AND (:agent IS NULL OR a.agent = :agent) AND (:preset IS NULL OR a.preset = :preset)
    AND (:result IS NULL OR a.result = :result) AND (:model IS NULL OR EXISTS (
        SELECT 1 FROM usage_observations b WHERE b.source = 'tasks' AND b.subject = a.task_id AND b.model = :model))
    AND (:origins IS NULL OR EXISTS (SELECT 1 FROM usage_observations b WHERE b.source = 'tasks' AND b.subject = a.task_id
            AND ifnull(json_extract(b.data,'$.origin'),'unknown') IN (SELECT value FROM json_each(:origins)))
        OR (SELECT ifnull(json_extract(t.data,'$.origin'),'unknown') FROM tasks t WHERE t.id = a.task_id) IN (SELECT value FROM json_each(:origins)))";

/// Uma página das observações, das mais novas; a mesma na consulta e no CSV.
fn observations_page(rows: &str) -> String {
    format!(
        "SELECT json_set(o.data,'$.result',(SELECT result FROM usage_attempts WHERE o.source = 'tasks' AND task_id = o.subject))
         FROM {rows} o WHERE {FILTER}
         ORDER BY o.at DESC, o.source, o.agent, o.subject, o.unit, o.part LIMIT :take OFFSET :skip"
    )
}

/// Uma página das tentativas, das mais novas; a mesma na consulta e no CSV.
fn attempts_page() -> String {
    format!(
        "SELECT a.data FROM usage_attempts a WHERE {ATTEMPT_FILTER}
         AND (:from IS NULL OR a.at >= :from) AND (:to IS NULL OR a.at < :to)
         ORDER BY a.at DESC, a.task_id LIMIT :take OFFSET :skip"
    )
}

pub(super) struct HistorySql<'a> {
    source: &'static str,
    from: Option<i64>,
    to: Option<i64>,
    project: Option<String>,
    agent: Option<&'static str>,
    model: Option<&'a str>,
    preset: Option<String>,
    result: Option<&'static str>,
    origins: Option<String>,
}

impl<'a> HistorySql<'a> {
    pub(super) fn new(filter: &'a HistoryFilter) -> Self {
        Self { source: filter.source.as_str(), from: timestamp(filter.from), to: timestamp(filter.to),
            project: filter.project.map(|id| id.to_string()), agent: filter.agent.map(AgentKind::as_str), model: filter.model.as_deref(),
            preset: filter.preset.map(|id| id.to_string()), result: filter.result.map(|r| super::usage_result(r).as_str()),
            origins: filter.origin.names() }
    }

    /// De onde ler as observações: por origem, a linha que junta mais de uma é aberta.
    fn rows(&self) -> &'static str {
        if self.origins.is_some() { OPENED } else { "usage_observations" }
    }

    pub(super) fn params(&self) -> [(&str, &dyn rusqlite::ToSql); 9] {
        [(":source", &self.source), (":from", &self.from), (":to", &self.to), (":project", &self.project),
            (":agent", &self.agent), (":model", &self.model), (":preset", &self.preset), (":result", &self.result), (":origins", &self.origins)]
    }
}

fn page<T: serde::de::DeserializeOwned>(
    conn: &Connection, query: &str, sql: &HistorySql<'_>, limit: usize, offset: usize,
) -> anyhow::Result<(Vec<T>, bool)> {
    let mut stmt = conn.prepare(query)?;
    let mut query_params = sql.params().to_vec();
    let take = (limit + 1) as i64;
    let skip = i64::try_from(offset).unwrap_or(i64::MAX);
    query_params.extend([(":take", &take as &dyn rusqlite::ToSql), (":skip", &skip as &dyn rusqlite::ToSql)]);
    let mut rows = stmt.query(query_params.as_slice())?;
    let mut values = Vec::new();
    let mut more = false;
    while let Some(row) = rows.next()? {
        if values.len() == limit { more = true; break; }
        values.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
    }
    Ok((values, more))
}

fn history_coverage(conn: &Connection, filter: &HistoryFilter, sql: &HistorySql<'_>) -> anyhow::Result<Vec<UsageCoverage>> {
    let mut coverage = Vec::new();
    let mut stmt = conn.prepare(&format!(
        "SELECT count(*), count(*) FILTER (WHERE NOT ({MONEY})),
                coalesce(sum({TOKENS}) FILTER (WHERE NOT ({MONEY})),0),
                count(*) FILTER (WHERE o.at IS NULL),
                count(*) FILTER (WHERE json_extract(o.data,'$.partial')),
                min(o.at), max(o.at)
         FROM {} o WHERE {FILTER} AND o.source = :kind", sql.rows()
    ))?;
    for (kind, source) in [(HistorySource::Tasks, UsageSource::Task), (HistorySource::Sessions, UsageSource::Session)] {
        if filter.source != HistorySource::All && filter.source != kind { continue }
        let mut args = sql.params().to_vec();
        let key = kind.as_str();
        args.push((":kind", &key));
        let mut value = stmt.query_row(args.as_slice(), |r| Ok(UsageCoverage {
            source, measured: nonnegative(r, 0)?, unpriced: nonnegative(r, 1)?, unpriced_tokens: nonnegative(r, 2)?,
            undated: nonnegative(r, 3)?, partial: nonnegative(r, 4)?,
            first_observed_at: datetime(r.get(5)?), last_observed_at: datetime(r.get(6)?),
        }))?;
        if kind == HistorySource::Sessions && filter.model.is_none() && filter.preset.is_none() && filter.result.is_none() && sql.origins.is_none() {
            value.partial += conn.query_row(
                "SELECT count(*) FROM usage_overlap WHERE (?1 IS NULL OR at >= ?1) AND (?2 IS NULL OR at < ?2)
                 AND (?3 IS NULL OR project = ?3) AND (?4 IS NULL OR agent = ?4)",
                params![sql.from, sql.to, sql.project, sql.agent], |r| nonnegative(r, 0),
            )?;
        }
        coverage.push(value);
    }
    Ok(coverage)
}

fn history_deliveries(conn: &Connection, sql: &HistorySql<'_>) -> anyhow::Result<UsageDeliveries> {
    let rows = sql.rows();
    let mut deliveries = conn.query_row(&format!(
        "WITH completed AS (
             SELECT a.logical_id, min(a.at) AS completed_at FROM usage_attempts a
             WHERE {ATTEMPT_FILTER} AND a.result = 'completed' AND json_extract(a.data,'$.parent_id') IS NULL
             GROUP BY a.logical_id
         ), chosen AS (
             SELECT * FROM completed WHERE (:from IS NULL OR completed_at >= :from) AND (:to IS NULL OR completed_at < :to)
         )
         SELECT (SELECT count(*) FROM chosen), sum({SPENT}), sum(json_extract(o.data,'$.money.api_equivalent_usd')),
                count(*) FILTER (WHERE NOT ({MONEY})),
                (SELECT count(*) FROM usage_attempts a WHERE {ATTEMPT_FILTER}
                  AND (:from IS NULL OR a.at >= :from) AND (:to IS NULL OR a.at < :to)
                  AND a.result NOT IN {UNSETTLED} AND NOT EXISTS (
                      SELECT 1 FROM usage_observations b WHERE b.source = 'tasks' AND b.subject = a.task_id))
         FROM chosen c JOIN {rows} o ON o.logical_id = c.logical_id AND (o.at IS NULL OR o.at <= c.completed_at)
         WHERE (:model IS NULL OR o.model = :model) AND {OF_ORIGIN}"
    ), sql.params().as_slice(), |r| Ok(UsageDeliveries { completed_executions: nonnegative(r, 0)?, spent_usd: r.get(1)?,
        api_equivalent_usd: r.get(2)?, unpriced_observations: nonnegative(r, 3)?, attempts_without_usage: nonnegative(r, 4)?, ..Default::default() }))?;
    (deliveries.failed_spent_usd, deliveries.cancelled_spent_usd, deliveries.retry_spent_usd) = conn.query_row(&format!(
        "SELECT sum({SPENT}) FILTER (WHERE a.result = 'failed'), sum({SPENT}) FILTER (WHERE a.result = 'cancelled'),
                sum({SPENT}) FILTER (WHERE json_extract(o.data,'$.retry_of') IS NOT NULL)
         FROM {rows} o LEFT JOIN usage_attempts a ON a.task_id = o.subject
         WHERE {FILTER} AND o.source = 'tasks'"
    ), sql.params().as_slice(), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    (deliveries.accepted_work_items, deliveries.accepted_spent_usd, deliveries.accepted_api_equivalent_usd,
        deliveries.accepted_unpriced_observations, deliveries.accepted_without_usage) = conn.query_row(&format!(
        "WITH accepted AS (
             SELECT * FROM usage_accepted d WHERE :source <> 'sessions' AND (:from IS NULL OR d.at >= :from)
             AND (:to IS NULL OR d.at < :to) AND (:project IS NULL OR d.project = :project)
         ), matched AS (
             SELECT d.item, o.data FROM accepted d JOIN {rows} o
             ON o.source = 'tasks' AND json_extract(o.data,'$.attribution.work_item_id') = d.item AND o.at <= d.at
             WHERE (:agent IS NULL OR o.agent = :agent) AND (:model IS NULL OR o.model = :model)
               AND (:preset IS NULL OR o.preset = :preset)
               AND (:result IS NULL OR EXISTS (SELECT 1 FROM usage_attempts r WHERE r.task_id = o.subject AND r.result = :result))
               AND {OF_ORIGIN}
         )
         SELECT CASE WHEN :agent IS NULL AND :model IS NULL AND :preset IS NULL AND :result IS NULL AND :origins IS NULL
                     THEN (SELECT count(*) FROM accepted) ELSE count(DISTINCT o.item) END,
                sum({SPENT}), sum(json_extract(o.data,'$.money.api_equivalent_usd')), count(*) FILTER (WHERE NOT ({MONEY})),
                CASE WHEN :agent IS NULL AND :model IS NULL AND :preset IS NULL AND :result IS NULL AND :origins IS NULL
                     THEN (SELECT count(*) FROM accepted) - count(DISTINCT o.item) ELSE 0 END
         FROM matched o"
    ), sql.params().as_slice(), |r| Ok((nonnegative(r, 0)?, r.get(1)?, r.get(2)?, nonnegative(r, 3)?, nonnegative(r, 4)?)))?;
    Ok(deliveries)
}

fn history_work(conn: &Connection, sql: &HistorySql<'_>) -> anyhow::Result<Vec<UsageWorkSpend>> {
    use crate::work::WorkKind;
    let rows = sql.rows();
    let levels = [("task", "work_item_id"), ("feature", "feature_id"), ("epic", "epic_id")]
        .map(|(kind, field)| format!("SELECT '{kind}' AS kind, json_extract(o.data,'$.attribution.{field}') AS item, o.data AS data
            FROM {rows} o WHERE {FILTER} AND o.source = 'tasks'"))
        .join(" UNION ALL ");
    let mut stmt = conn.prepare(&format!(
        "SELECT o.kind, o.item, sum({SPENT}), sum(json_extract(o.data,'$.money.api_equivalent_usd')), count(*),
                count(*) FILTER (WHERE NOT ({MONEY}))
         FROM ({levels}) o WHERE o.item IS NOT NULL GROUP BY o.kind, o.item
         ORDER BY sum({SPENT}) DESC NULLS LAST, count(*) DESC"
    ))?;
    let rows = stmt.query_map(sql.params().as_slice(), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?, nonnegative(r, 4)?, nonnegative(r, 5)?))
    })?;
    let mut work = Vec::new();
    for row in rows {
        let (kind, id, spent_usd, api_equivalent_usd, observations, unpriced_observations) = row?;
        let kind = match kind.as_str() { "epic" => WorkKind::Epic, "feature" => WorkKind::Feature, _ => WorkKind::Task };
        let Ok(id) = Uuid::parse_str(&id) else { continue };
        work.push(UsageWorkSpend { kind, id, spent_usd, api_equivalent_usd, observations, unpriced_observations });
    }
    Ok(work)
}

fn history_origins(conn: &Connection, sql: &HistorySql<'_>) -> anyhow::Result<Vec<UsageOriginSpend>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT json_extract(o.data,'$.origin') AS origin, sum({SPENT}) AS spent, sum(json_extract(o.data,'$.money.api_equivalent_usd')) AS equivalent,
                coalesce(sum(json_extract(o.data,'$.tokens.input')),0), coalesce(sum(json_extract(o.data,'$.tokens.output')),0), count(*),
                count(*) FILTER (WHERE NOT ({MONEY}))
         FROM {OPENED} o WHERE {FILTER} GROUP BY origin ORDER BY spent DESC NULLS LAST, equivalent DESC NULLS LAST, count(*) DESC"
    ))?;
    let rows = stmt.query_map(sql.params().as_slice(), |r| Ok(UsageOriginSpend {
        origin: r.get::<_, Option<String>>(0)?.and_then(|name| serde_json::from_value(name.into()).ok()), spent_usd: r.get(1)?, api_equivalent_usd: r.get(2)?,
        tokens_in: nonnegative(r, 3)?, tokens_out: nonnegative(r, 4)?, observations: nonnegative(r, 5)?, unpriced_observations: nonnegative(r, 6)?,
    }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

impl Store {
    /// Consulta paginada de observações e tentativas; cobertura e análises consideram todo o filtro.
    pub fn usage_history(&self, filter: &HistoryFilter) -> anyhow::Result<UsageHistory> {
        let conn = self.read();
        let tx = conn.unchecked_transaction()?;
        let sql = HistorySql::new(filter);
        let limit = filter.limit.unwrap_or(200).clamp(1, 1000);
        let offset = filter.offset.unwrap_or_default();
        let (observations, more_observations) = page(&tx, &observations_page(sql.rows()), &sql, limit, offset)?;
        let (attempts, more_attempts) = page(&tx, &attempts_page(), &sql, limit, offset)?;
        let coverage = history_coverage(&tx, filter, &sql)?;
        let deliveries = history_deliveries(&tx, &sql)?;
        let work = history_work(&tx, &sql)?;
        let by_origin = history_origins(&tx, &sql)?;
        Ok(UsageHistory { observations, attempts, coverage, deliveries, work, by_origin, more_observations, more_attempts })
    }

    /// Agregação compartilhada pela API e CLI de uso. Valores ausentes são discriminados na consulta detalhada.
    /// Tentativas sem uso medido (falhas na partida, por exemplo) entram só nas contagens, no dia delas, com o modelo da tarefa.
    pub fn durable_usage(&self, filter: &HistoryFilter) -> anyhow::Result<Vec<UsageRow>> {
        let conn = self.read();
        let sql = HistorySql::new(filter);
        let timezone = format!("{:+} minutes", filter.tz_offset.unwrap_or_default().clamp(-840, 840));
        let mut args = sql.params().to_vec();
        args.push((":tz", &timezone));
        args.push((":subjects", &filter.subjects));
        let from = sql.rows();
        let mut stmt = conn.prepare(&format!(
            "SELECT date(o.at / 1000000.0,'unixepoch',:tz) AS day, o.source, o.agent, o.model,
                    coalesce(json_extract(o.data,'$.project.path'),'') AS cwd,
                    count(DISTINCT coalesce(o.session_root,o.session_parent,o.subject)),
                    count(DISTINCT CASE WHEN a.result = 'failed' THEN o.subject END),
                    count(DISTINCT CASE WHEN a.result = 'cancelled' THEN o.subject END),
                    total({SPENT}), total({DURATION}),
                    coalesce(sum(json_extract(o.data,'$.tokens.input')),0), coalesce(sum(json_extract(o.data,'$.tokens.output')),0),
                    total(json_extract(o.data,'$.money.api_equivalent_usd')), total(json_extract(o.data,'$.money.spent_estimated_usd')),
                    coalesce(sum({TOKENS}) FILTER (WHERE NOT ({MONEY})),0), json_extract(o.data,'$.provider') AS provider
                    , json_extract(o.data,'$.project') AS project_snapshot,
                    CASE WHEN :subjects THEN json_object('counted', json_group_array(DISTINCT coalesce(o.session_root,o.session_parent,o.subject)),
                        'failed', json_group_array(DISTINCT o.subject) FILTER (WHERE a.result = 'failed'),
                        'cancelled', json_group_array(DISTINCT o.subject) FILTER (WHERE a.result = 'cancelled')) END
             FROM {from} o LEFT JOIN usage_attempts a ON o.source = 'tasks' AND a.task_id = o.subject
             WHERE {FILTER} AND o.at IS NOT NULL
             GROUP BY day, o.source, o.agent, o.model, project_snapshot, cwd, provider
             UNION ALL
             SELECT date(a.at / 1000000.0,'unixepoch',:tz) AS day, 'tasks', a.agent,
                    coalesce(nullif(json_extract(t.data,'$.model_used'),''), nullif(json_extract(t.data,'$.model'),'')) AS attempt_model,
                    coalesce(json_extract(a.data,'$.project.path'),'') AS cwd,
                    count(*), count(*) FILTER (WHERE a.result = 'failed'), count(*) FILTER (WHERE a.result = 'cancelled'), 0.0, 0.0, 0, 0, 0.0, 0.0, 0, NULL,
                    json_extract(a.data,'$.project') AS project_snapshot,
                    CASE WHEN :subjects THEN json_object('counted', json_group_array(a.task_id),
                        'failed', json_group_array(a.task_id) FILTER (WHERE a.result = 'failed'),
                        'cancelled', json_group_array(a.task_id) FILTER (WHERE a.result = 'cancelled')) END
             FROM usage_attempts a LEFT JOIN tasks t ON t.id = a.task_id
             WHERE {ATTEMPT_FILTER} AND a.at IS NOT NULL AND (:from IS NULL OR a.at >= :from) AND (:to IS NULL OR a.at < :to)
               AND NOT EXISTS (SELECT 1 FROM usage_observations b WHERE b.source = 'tasks' AND b.subject = a.task_id)
             GROUP BY day, a.agent, attempt_model, project_snapshot, cwd
             ORDER BY day"
        ))?;
        let rows = stmt.query_map(args.as_slice(), |r| Ok(UsageRow {
            day: r.get(0)?, source: if r.get::<_, String>(1)? == "tasks" { UsageSource::Task } else { UsageSource::Session },
            agent: agent_of(&r.get::<_, String>(2)?), model: r.get(3)?, cwd: r.get(4)?, tasks: nonnegative(r, 5)?, failed: nonnegative(r, 6)?,
            cancelled: nonnegative(r, 7)?, cost_usd: r.get(8)?, duration_s: r.get(9)?, tokens_in: nonnegative(r, 10)?, tokens_out: nonnegative(r, 11)?,
            api_equivalent_usd: r.get(12)?, estimated_usd: r.get(13)?, unpriced_tokens: nonnegative(r, 14)?, provider: r.get(15)?,
            project: r.get::<_, Option<String>>(16)?.map(|raw| serde_json::from_str(&raw)
                .map_err(|err| rusqlite::Error::FromSqlConversionFailure(16, rusqlite::types::Type::Text, Box::new(err)))).transpose()?,
            subjects: r.get::<_, Option<String>>(17)?.and_then(|raw| serde_json::from_str(&raw).ok()),
        }))?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn purge_usage(&self, purge: &UsagePurge) -> anyhow::Result<UsagePurged> {
        anyhow::ensure!(purge.confirm && purge.from < purge.to, "confirme o escopo e informe um período válido");
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let filter = params![purge.source.as_str(), purge.project.map(|id| id.to_string()), purge.from.timestamp_micros(),
            purge.to.timestamp_micros(), Utc::now().timestamp_micros(), purge.include_undated];
        tx.execute("INSERT INTO usage_purges (source,project,from_at,to_at,cut,undated) VALUES (?1,?2,?3,?4,?5,?6)", filter)?;
        let scope = "(?2 IS NULL OR project = ?2) AND ((at >= ?3 AND at < ?4) OR (at IS NULL AND ?6))";
        tx.execute(&format!("INSERT OR IGNORE INTO usage_purged_parts
            SELECT subject, unit, part FROM usage_observations WHERE source = 'tasks' AND (?1 = 'tasks' OR ?1 = 'all') AND {scope} AND ?5 IS NOT NULL"), filter)?;
        let observations = tx.execute(&format!(
            "DELETE FROM usage_observations WHERE (source = ?1 OR ?1 = 'all') AND {scope} AND ?5 IS NOT NULL"
        ), filter)?;
        let attempts = tx.execute(&format!(
            "DELETE FROM usage_attempts WHERE (?1 = 'tasks' OR ?1 = 'all') AND {scope} AND ?5 IS NOT NULL"
        ), filter)?;
        tx.execute(&format!("DELETE FROM usage_accepted WHERE (?1 = 'tasks' OR ?1 = 'all') AND {scope} AND ?5 IS NOT NULL"), filter)?;
        super::context::purge(&tx, scope, filter)?;
        tx.execute(&format!("DELETE FROM usage_overlap WHERE (?1 = 'sessions' OR ?1 = 'all') AND {scope} AND ?5 IS NOT NULL"), filter)?;
        tx.commit()?;
        Ok(UsagePurged { observations, attempts })
    }
}

impl Store {
    /// O CSV usa os mesmos predicados e a mesma ordem, sem materializar o histórico inteiro duas vezes.
    pub fn usage_export(&self, filter: &HistoryFilter, sep: char) -> anyhow::Result<String> {
        let conn = self.read();
        let tx = conn.unchecked_transaction()?;
        let sql = HistorySql::new(filter);
        let limit = filter.limit.map_or(-1, |n| n.clamp(1, 1000) as i64);
        let offset = i64::try_from(filter.offset.unwrap_or_default()).unwrap_or(i64::MAX);
        let mut args = sql.params().to_vec();
        args.extend([(":take", &limit as &dyn rusqlite::ToSql), (":skip", &offset as &dyn rusqlite::ToSql)]);
        let mut csv = super::csv::Csv::new(filter.tz_offset.unwrap_or_default(), sep);
        {
            let mut stmt = tx.prepare(&observations_page(sql.rows()))?;
            let mut rows = stmt.query(args.as_slice())?;
            while let Some(row) = rows.next()? {
                csv.observation(&serde_json::from_str(&row.get::<_, String>(0)?)?);
            }
        }
        {
            let mut stmt = tx.prepare(&attempts_page())?;
            let mut rows = stmt.query(args.as_slice())?;
            while let Some(row) = rows.next()? {
                csv.attempt(&serde_json::from_str(&row.get::<_, String>(0)?)?);
            }
        }
        for turn in super::context::export(&tx, &sql, filter.limit.map(|n| n.clamp(1, 1000)), filter.offset.unwrap_or_default())? {
            csv.context(&turn);
        }
        Ok(csv.out)
    }
}

pub(crate) struct SessionTotals {
    pub agent: AgentKind,
    pub id: String,
    pub model: Option<String>,
    pub tokens: TokenUsage,
    pub spent: Option<f64>,
    pub estimated: bool,
    pub equivalent: Option<f64>,
    pub plan: Option<String>,
    pub first_at: Option<DateTime<Utc>>,
    pub last_at: Option<DateTime<Utc>>,
}

impl Store {
    pub(crate) fn durable_session_totals(&self, only: Option<(AgentKind, &str)>) -> anyhow::Result<Vec<SessionTotals>> {
        let conn = self.read();
        let (tree, owner, scope) = if only.is_some() {
            ("WITH RECURSIVE tree(id) AS (
                  SELECT ?2 UNION SELECT s.subject FROM tree CROSS JOIN usage_observations s ON s.session_parent = tree.id
                  WHERE s.source = 'sessions' AND s.agent = ?1
              )", "?2", "AND o.agent = ?1 AND (o.subject IN (SELECT id FROM tree) OR o.session_root = ?2)")
        } else {
            ("", "coalesce(o.session_root,o.session_parent,o.subject)", "")
        };
        let mut stmt = conn.prepare(&format!(
            "{tree} SELECT o.agent, {owner}, o.model,
             coalesce(sum(json_extract(o.data,'$.tokens.input')),0), coalesce(sum(json_extract(o.data,'$.tokens.output')),0),
             coalesce(sum(json_extract(o.data,'$.tokens.cached')),0), coalesce(sum(json_extract(o.data,'$.tokens.cache_write')),0),
             sum({SPENT}), max(json_type(o.data,'$.money.spent_estimated_usd') <> 'null'), sum(json_extract(o.data,'$.money.api_equivalent_usd')),
             max(json_extract(o.data,'$.plan')), min(json_extract(o.data,'$.first_at')), max(json_extract(o.data,'$.last_at'))
             FROM usage_observations o WHERE o.source = 'sessions' {scope}
             GROUP BY o.agent, {owner}, o.model"
        ))?;
        let mut rows = match only { Some((agent, id)) => stmt.query(params![agent.as_str(), id])?, None => stmt.query([])? };
        let mut results = Vec::new();
        while let Some(row) = rows.next()? {
            if let Some(agent) = agent_of(&row.get::<_, String>(0)?) {
                results.push(SessionTotals {
                    agent, id: row.get(1)?, model: row.get(2)?,
                    tokens: TokenUsage { input: nonnegative(row, 3)?, output: nonnegative(row, 4)?,
                        cached: nonnegative(row, 5)?, cache_write: nonnegative(row, 6)? },
                    spent: row.get(7)?, estimated: row.get(8)?, equivalent: row.get(9)?, plan: row.get(10)?,
                    first_at: utc(row.get(11)?), last_at: utc(row.get(12)?),
                });
            }
        }
        Ok(results)
    }
}
