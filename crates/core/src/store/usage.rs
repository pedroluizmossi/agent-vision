//! Histórico de uso (decisão 0015). Nenhuma linha tem chave estrangeira para o estado operacional.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::cost::{UsageInput, usage_cost};
use crate::model::{AgentKind, MessageOrigin, ModelPrice, OriginFilter, Task, TaskStatus, TokenUsage, UsageRow, UsageSource};

use super::{Store, agent_of, has_column, has_setting, utc};

mod context;
mod csv;
mod cumulative;
mod origin;
mod query;

#[cfg(test)]
#[path = "usage/tests.rs"]
mod historico_uso;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageAttribution {
    pub work_item_id: Option<Uuid>,
    pub feature_id: Option<Uuid>,
    pub epic_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistorySource {
    Tasks,
    Sessions,
    #[default]
    All,
}

impl HistorySource {
    fn as_str(self) -> &'static str {
        match self { Self::Tasks => "tasks", Self::Sessions => "sessions", Self::All => "all" }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct HistoryFilter {
    #[serde(default)]
    pub source: HistorySource,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub project: Option<Uuid>,
    pub agent: Option<AgentKind>,
    pub model: Option<String>,
    pub preset: Option<Uuid>,
    pub sep: Option<char>,
    pub result: Option<TaskStatus>,
    pub tz_offset: Option<i32>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    /// Traz os ids contados em cada linha do uso agregado ([`crate::model::UsageSubjects`]).
    #[serde(default)]
    pub subjects: bool,
    /// Só o uso do que estas origens pediram.
    #[serde(default)]
    pub origin: OriginFilter,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UsagePurge {
    pub source: HistorySource,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub project: Option<Uuid>,
    #[serde(default)]
    pub include_undated: bool,
    pub confirm: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsagePurged {
    pub observations: usize,
    pub attempts: usize,
}

/// Resultado de [`Store::recalculate_usage`]: observações reclassificadas como assinatura ou que
/// receberam preço a partir do catálogo/benchmarks atuais.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageRecalculated {
    pub updated: usize,
    pub reclassified: usize,
    pub repriced: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageProject {
    pub id: Option<Uuid>,
    pub label: Option<String>,
    pub path: Option<String>,
    pub reconstructed: bool,
}

/// Valor informado e destino na regra de custo são distintos: o valor informado por OMP não é gasto.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageMoney {
    pub reported_usd: Option<f64>,
    pub spent_reported_usd: Option<f64>,
    pub spent_estimated_usd: Option<f64>,
    pub legacy_spent_usd: Option<f64>,
    pub api_equivalent_usd: Option<f64>,
    pub rate: Option<ModelPrice>,
    pub subscription: Option<bool>,
}

impl UsageMoney {
    pub(crate) fn observed(input: UsageInput<'_>) -> Self {
        let cost = usage_cost(&input);
        Self {
            reported_usd: input.reported_usd,
            spent_reported_usd: cost.spent.filter(|_| !cost.estimated),
            spent_estimated_usd: cost.spent.filter(|_| cost.estimated),
            api_equivalent_usd: cost.api_equivalent,
            rate: input.price.filter(|_| input.reported_usd.is_none()),
            subscription: (!crate::adapters::of(input.agent).always_list_price()).then_some(input.subscription),
            ..Default::default()
        }
    }


    fn add(&mut self, other: &Self) {
        fn add(a: &mut Option<f64>, b: Option<f64>) {
            if let Some(b) = b { *a = Some(a.unwrap_or_default() + b); }
        }
        add(&mut self.reported_usd, other.reported_usd);
        add(&mut self.spent_reported_usd, other.spent_reported_usd);
        add(&mut self.spent_estimated_usd, other.spent_estimated_usd);
        add(&mut self.legacy_spent_usd, other.legacy_spent_usd);
        add(&mut self.api_equivalent_usd, other.api_equivalent_usd);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageObservation {
    pub source: UsageSource,
    pub task_id: Option<Uuid>,
    pub turn: Option<u32>,
    pub retry_of: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub root_id: Option<Uuid>,
    pub session_id: Option<String>,
    pub session_parent: Option<String>,
    pub session_root: Option<String>,
    pub project: UsageProject,
    pub attribution: UsageAttribution,
    pub preset_id: Option<Uuid>,
    pub result: Option<TaskStatus>,
    pub preset_label: Option<String>,
    pub agent: AgentKind,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub plan: Option<String>,
    pub at: Option<DateTime<Utc>>,
    pub first_at: Option<DateTime<Utc>>,
    pub last_at: Option<DateTime<Utc>>,
    pub active_seconds: Option<f64>,
    pub tokens: Option<TokenUsage>,
    pub money: UsageMoney,
    pub legacy: bool,
    pub partial: bool,
    /// Quem pediu o que gastou isto. Ausente: não se sabe, ou foi mais de um (`origins`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin: Option<MessageOrigin>,
    /// A divisão da hora de uma sessão entre quem pediu, quando foi mais de um. Soma o mesmo que a linha.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<OriginShare>>")]
    pub origins: Vec<OriginShare>,
}

/// A parte de uma observação que um pedido de `origin` gastou.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct OriginShare {
    /// Nulo: não se sabe.
    pub origin: Option<MessageOrigin>,
    pub tokens: Option<TokenUsage>,
    pub money: UsageMoney,
    pub first_at: Option<DateTime<Utc>>,
    pub last_at: Option<DateTime<Utc>>,
}

impl UsageObservation {
    fn empty(source: UsageSource, agent: AgentKind, project: UsageProject) -> Self {
        Self { source, agent, project, task_id: None, turn: None, retry_of: None, parent_id: None, root_id: None,
            session_id: None, session_parent: None, session_root: None, attribution: UsageAttribution::default(), result: None,
            preset_id: None, preset_label: None, provider: None, model: None, plan: None, at: None, first_at: None,
            last_at: None, active_seconds: None, tokens: None, money: UsageMoney::default(), legacy: false, partial: false,
            origin: None, origins: Vec::new() }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TurnUsage {
    pub at: DateTime<Utc>,
    pub first_at: Option<DateTime<Utc>>,
    pub last_at: DateTime<Utc>,
    pub active_seconds: Option<f64>,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub plan: Option<String>,
    pub tokens: Option<TokenUsage>,
    pub money: UsageMoney,
    pub attribution: UsageAttribution,
    pub partial: bool,
    pub origin: Option<MessageOrigin>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageAttempt {
    pub task_id: Uuid,
    pub retry_of: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub logical_id: Uuid,
    pub project: UsageProject,
    pub agent: AgentKind,
    pub preset_id: Option<Uuid>,
    pub preset_label: Option<String>,
    pub result: TaskStatus,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub partial: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageHistory {
    pub observations: Vec<UsageObservation>,
    pub attempts: Vec<UsageAttempt>,
    pub coverage: Vec<UsageCoverage>,
    pub deliveries: UsageDeliveries,
    /// Gasto atribuído a cada épico, feature e tarefa planejada no filtro, do maior para o menor.
    pub work: Vec<UsageWorkSpend>,
    /// O uso do filtro por quem pediu, do maior gasto para o menor.
    pub by_origin: Vec<UsageOriginSpend>,
    pub more_observations: bool,
    pub more_attempts: bool,
}

/// Soma das observações atribuídas a um item planejado. Uma observação conta para a tarefa, para a
/// feature e para o épico dela; os níveis não se somam entre si.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageWorkSpend {
    pub kind: crate::work::WorkKind,
    pub id: Uuid,
    pub spent_usd: Option<f64>,
    pub api_equivalent_usd: Option<f64>,
    pub observations: u64,
    pub unpriced_observations: u64,
}

/// O uso dos pedidos de uma origem. Tokens e dinheiro somam o total do filtro; uma observação com pedidos de mais de uma conta em cada.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageOriginSpend {
    /// Nulo: não se sabe.
    pub origin: Option<MessageOrigin>,
    pub spent_usd: Option<f64>,
    pub api_equivalent_usd: Option<f64>,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub observations: u64,
    pub unpriced_observations: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageCoverage {
    pub source: UsageSource,
    pub measured: u64,
    pub unpriced: u64,
    pub unpriced_tokens: u64,
    pub undated: u64,
    pub partial: u64,
    /// A ausência de observações não prova inatividade.
    pub first_observed_at: Option<DateTime<Utc>>,
    pub last_observed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageDeliveries {
    /// Êxito da cadeia de execução; não equivale a aceite de item de trabalho.
    pub completed_executions: u64,
    pub spent_usd: Option<f64>,
    pub api_equivalent_usd: Option<f64>,
    pub unpriced_observations: u64,
    pub attempts_without_usage: u64,
    pub failed_spent_usd: Option<f64>,
    pub cancelled_spent_usd: Option<f64>,
    pub retry_spent_usd: Option<f64>,
    pub accepted_work_items: u64,
    pub accepted_spent_usd: Option<f64>,
    pub accepted_api_equivalent_usd: Option<f64>,
    pub accepted_unpriced_observations: u64,
    pub accepted_without_usage: u64,
}

fn timestamp(at: Option<DateTime<Utc>>) -> Option<i64> { at.map(|at| at.timestamp_micros()) }
fn datetime(at: Option<i64>) -> Option<DateTime<Utc>> { DateTime::from_timestamp_micros(at?) }
fn hour(at: DateTime<Utc>) -> DateTime<Utc> {
    DateTime::from_timestamp(at.timestamp().div_euclid(3600) * 3600, 0).unwrap_or(at)
}

/// Um novo aceite substitui a data do anterior: o custo da entrega vai até o último aceite.
pub(crate) fn record_usage_acceptance(conn: &Connection, item: Uuid, project: Uuid, at: DateTime<Utc>) -> anyhow::Result<()> {
    if !purged_by(conn, HistorySource::Tasks, Some(project), Some(at), None)? {
        conn.execute("INSERT INTO usage_accepted (item, project, at) VALUES (?1, ?2, ?3)
             ON CONFLICT(item) DO UPDATE SET project = excluded.project, at = excluded.at",
            params![item.to_string(), project.to_string(), at.timestamp_micros()])?;
    }
    Ok(())
}

/// Item reaberto deixa de contar como entrega aceita até um novo aceite.
pub(crate) fn clear_usage_acceptance(conn: &Connection, item: Uuid) -> anyhow::Result<()> {
    conn.execute("DELETE FROM usage_accepted WHERE item = ?1", [item.to_string()])?;
    Ok(())
}

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS usage_observations (
             source TEXT NOT NULL, subject TEXT NOT NULL, unit INTEGER NOT NULL, part TEXT NOT NULL,
             at INTEGER, project TEXT, agent TEXT NOT NULL, model TEXT, preset TEXT, logical_id TEXT,
             session_parent TEXT, session_root TEXT, data TEXT NOT NULL,
             PRIMARY KEY (source, agent, subject, unit, part)
         );
         CREATE INDEX IF NOT EXISTS usage_at ON usage_observations(source, at);
         CREATE INDEX IF NOT EXISTS usage_project_at ON usage_observations(project, at);
         CREATE INDEX IF NOT EXISTS usage_logical ON usage_observations(logical_id);
         CREATE INDEX IF NOT EXISTS usage_session_root ON usage_observations(agent, session_root) WHERE source = 'sessions';
         CREATE INDEX IF NOT EXISTS usage_session_parent ON usage_observations(agent, session_parent) WHERE source = 'sessions';
         CREATE TABLE IF NOT EXISTS usage_attempts (
             task_id TEXT PRIMARY KEY, logical_id TEXT NOT NULL, project TEXT, agent TEXT NOT NULL,
             preset TEXT, result TEXT NOT NULL, at INTEGER, data TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS usage_attempt_at ON usage_attempts(at);
         CREATE INDEX IF NOT EXISTS usage_attempt_logical ON usage_attempts(logical_id);
         CREATE TABLE IF NOT EXISTS usage_legacy_turns (task_id TEXT PRIMARY KEY, turn INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS usage_session_cursors (
             agent TEXT NOT NULL, id TEXT NOT NULL, offset INTEGER NOT NULL, fingerprint TEXT,
             last_at INTEGER, project TEXT NOT NULL, PRIMARY KEY (agent, id)
         );
         CREATE TABLE IF NOT EXISTS usage_claimed_hours (
             agent TEXT NOT NULL, id TEXT NOT NULL, since INTEGER NOT NULL, until INTEGER NOT NULL,
             PRIMARY KEY (agent, id, since)
         );
         CREATE TABLE IF NOT EXISTS usage_purges (
             source TEXT NOT NULL, project TEXT, from_at INTEGER NOT NULL, to_at INTEGER NOT NULL,
             cut INTEGER NOT NULL, undated INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS usage_purged_parts (
             task_id TEXT NOT NULL, unit INTEGER NOT NULL, part TEXT NOT NULL, PRIMARY KEY (task_id, unit, part)
         );
         CREATE TABLE IF NOT EXISTS usage_accepted (
             item TEXT PRIMARY KEY, project TEXT NOT NULL, at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS usage_accepted_at ON usage_accepted(at);
         CREATE INDEX IF NOT EXISTS usage_work_item ON usage_observations(json_extract(data,'$.attribution.work_item_id')) WHERE source = 'tasks';
         CREATE TABLE IF NOT EXISTS usage_overlap (
             agent TEXT NOT NULL, id TEXT NOT NULL, at INTEGER NOT NULL, project TEXT,
             PRIMARY KEY (agent, id, at)
         );"
    )?;
    context::init(conn)?;
    if !has_column(conn, "usage_session_cursors", "floor")? {
        conn.execute("ALTER TABLE usage_session_cursors ADD COLUMN floor INTEGER", [])?;
    }
    if has_setting(conn, "usage_history_v1")? {
        date_legacy_tasks(conn)?;
        return cumulative::repair(conn);
    }
    // A cópia e a marca são atômicas; depois dela, qualquer migração pode descartar o índice.
    let tx = conn.unchecked_transaction()?;
    migrate_tasks(&tx)?;
    migrate_sessions(&tx)?;
    tx.execute("INSERT INTO settings (key, data) VALUES ('usage_history_v1', 'true')", [])?;
    tx.execute("INSERT OR IGNORE INTO settings (key, data) VALUES ('usage_history_legacy_at', 'true')", [])?;
    tx.commit()?;
    cumulative::repair(conn)
}

fn project_at(conn: &Connection, cwd: Option<&str>, reconstructed: bool) -> anyhow::Result<UsageProject> {
    let mut project = UsageProject { reconstructed, ..Default::default() };
    let Some(cwd) = cwd else { return Ok(project) };
    let mut stmt = conn.prepare_cached("SELECT id, path, json_extract(data, '$.name') FROM projects ORDER BY length(path) DESC")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let path: String = row.get(1)?;
        if Path::new(cwd).starts_with(&path) {
            project.id = Some(Uuid::parse_str(&row.get::<_, String>(0)?)?);
            project.path = Some(path);
            project.label = row.get(2)?;
            break;
        }
    }
    Ok(project)
}

fn attempt(conn: &Connection, task: &Task) -> anyhow::Result<Option<UsageAttempt>> {
    let data: Option<String> = conn.query_row("SELECT data FROM usage_attempts WHERE task_id = ?1", [task.id.to_string()], |r| r.get(0)).optional()?;
    Ok(data.map(|data| serde_json::from_str::<UsageAttempt>(&data)).transpose()?)
}

fn usage_result(status: TaskStatus) -> TaskStatus {
    if status.succeeded() { TaskStatus::Completed } else { status }
}

fn attempt_context(conn: &Connection, task: &Task, reconstructed: bool) -> anyhow::Result<UsageAttempt> {
    if let Some(a) = attempt(conn, task)? { return Ok(a) }
    let previous = task.root_id.or(task.retry_of);
    let logical = if let Some(id) = previous {
        conn.query_row("SELECT logical_id FROM usage_attempts WHERE task_id = ?1", [id.to_string()], |r| r.get::<_, String>(0))
            .optional()?.and_then(|value| value.parse().ok()).unwrap_or(id)
    } else { task.id };
    Ok(UsageAttempt {
        task_id: task.id, retry_of: task.retry_of, parent_id: task.parent_id, logical_id: logical,
        project: project_at(conn, Some(task.origin()), reconstructed)?, agent: task.spec.agent,
        preset_id: task.spec.preset_id, preset_label: task.spec.preset_id.and(task.spec.role.clone()),
        result: usage_result(task.status), started_at: task.started_at, finished_at: task.finished_at, partial: task.interrupted,
    })
}

fn purged_by(conn: &Connection, source: HistorySource, project: Option<Uuid>, at: Option<DateTime<Utc>>, observed_at: Option<DateTime<Utc>>) -> anyhow::Result<bool> {
    let at = timestamp(at);
    let observed_at = timestamp(observed_at.or_else(|| datetime(at)));
    Ok(conn.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM usage_purges WHERE (source = ?1 OR source = 'all')
          AND (project IS NULL OR project = ?2) AND ((?3 IS NULL AND undated = 1)
            OR (?3 >= from_at AND ?3 < to_at AND ?4 <= cut)))",
    )?.query_row(
        params![source.as_str(), project.map(|id| id.to_string()), at, observed_at], |r| r.get(0),
    )?)
}

pub(super) fn record_attempt(conn: &Connection, task: &Task, reconstructed: bool) -> anyhow::Result<UsageAttempt> {
    let mut a = attempt_context(conn, task, reconstructed)?;
    // O histórico guarda como a execução terminou: mesclar ou descartar depois não é outro resultado.
    a.result = usage_result(task.status);
    a.started_at = task.started_at;
    a.finished_at = task.finished_at;
    a.partial = task.interrupted;
    if !purged_by(conn, HistorySource::Tasks, a.project.id, a.finished_at.or(a.started_at), None)? {
        conn.execute(
            "INSERT INTO usage_attempts (task_id, logical_id, project, agent, preset, result, at, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(task_id) DO UPDATE SET result = excluded.result, at = excluded.at, data = excluded.data",
            params![a.task_id.to_string(), a.logical_id.to_string(), a.project.id.map(|id| id.to_string()), a.agent.as_str(),
                a.preset_id.map(|id| id.to_string()), a.result.as_str(), timestamp(a.finished_at.or(a.started_at)), serde_json::to_string(&a)?],
        )?;
    }
    Ok(a)
}

pub(super) fn claim_session(conn: &Connection, task: &Task, new_session: bool) -> anyhow::Result<()> {
    let Some(id) = task.session_id.as_deref() else { return Ok(()) };
    let end = task.finished_at.or(task.started_at).unwrap_or(task.created_at);
    let until = hour(if task.status == TaskStatus::Running && task.finished_at.is_none() { Utc::now() } else { end }).timestamp_micros();
    // Sessão retomada pode conter uso independente antes ou depois da execução. Só os baldes
    // intersectados são ambíguos; dão precedência ao runner sem atribuir o restante à tarefa.
    // Tarefa que nunca começou (cancelada na fila) não consumiu nada da sessão que retomaria.
    let since = if new_session { i64::MIN } else if let Some(at) = task.started_at { hour(at).timestamp_micros().min(until) }
        else { return Ok(()) };
    let agent = task.spec.agent.as_str();
    conn.execute("INSERT INTO usage_claimed_hours VALUES (?1, ?2, ?3, ?4)
        ON CONFLICT(agent,id,since) DO UPDATE SET until = max(until, excluded.until)", params![agent, id, since, until])?;
    // Uma busca por índice em cada coluna. Com `OR`, o SQLite percorre o intervalo de `at`, que numa sessão nova é o histórico inteiro.
    let of = |column: &str| format!("SELECT rowid FROM usage_observations WHERE source = 'sessions' AND agent = ?1 AND {column} = ?2");
    let predicate = format!("at BETWEEN ?3 AND ?4 AND rowid IN ({} UNION ALL {} UNION ALL {})", of("subject"), of("session_parent"), of("session_root"));
    conn.execute(&format!("INSERT OR IGNORE INTO usage_overlap SELECT agent, subject, at, project FROM usage_observations WHERE {predicate}"), params![agent, id, since, until])?;
    conn.execute(&format!("DELETE FROM usage_observations WHERE {predicate}"), params![agent, id, since, until])?;
    Ok(())
}

fn write_observation(conn: &Connection, subject: &str, unit: i64, part: &str, logical: Option<Uuid>, value: &UsageObservation, accumulate: bool) -> anyhow::Result<()> {
    let source = if value.source == UsageSource::Task { "tasks" } else { "sessions" };
    let agent = value.agent.as_str();
    let mut sum;
    let value = if accumulate {
        let old: Option<String> = conn.query_row(
            "SELECT data FROM usage_observations WHERE source = ?1 AND agent = ?2 AND subject = ?3 AND unit = ?4 AND part = ?5",
            params![source, agent, subject, unit, part], |r| r.get(0),
        ).optional()?;
        if let Some(old) = old {
            sum = serde_json::from_str::<UsageObservation>(&old)?;
            sum.share_with(value);
            if let Some(tokens) = value.tokens { sum.tokens = Some(sum.tokens.unwrap_or_default() + tokens); }
            sum.money.add(&value.money);
            sum.first_at = origin::earliest(sum.first_at, value.first_at);
            sum.last_at = sum.last_at.max(value.last_at);
            sum.partial |= value.partial;
            &sum
        } else { value }
    } else { value };
    conn.execute(
        "INSERT INTO usage_observations (source, subject, unit, part, at, project, agent, model, preset, logical_id, session_parent, session_root, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(source, agent, subject, unit, part) DO UPDATE SET
             model = excluded.model,
             data = CASE WHEN excluded.source = 'tasks' THEN
                 json_set(excluded.data, '$.at', json_extract(data,'$.at'), '$.project', json_extract(data,'$.project'),
                     '$.attribution', json_extract(data,'$.attribution'))
                 ELSE excluded.data END
         WHERE excluded.source <> 'tasks' OR NOT json_extract(excluded.data,'$.partial') OR json_extract(data,'$.partial')",
        params![source, subject, unit, part, timestamp(value.at), value.project.id.map(|id| id.to_string()), agent,
            value.model, value.preset_id.map(|id| id.to_string()), logical.map(|id| id.to_string()),
            value.session_parent, value.session_root, serde_json::to_string(value)?],
    )?;
    Ok(())
}

fn task_observation(task: &Task, a: &UsageAttempt) -> UsageObservation {
    let mut row = UsageObservation::empty(UsageSource::Task, task.spec.agent, a.project.clone());
    row.task_id = Some(task.id);
    row.retry_of = task.retry_of;
    row.parent_id = task.parent_id;
    row.root_id = task.root_id;
    row.session_id.clone_from(&task.session_id);
    row.preset_id = a.preset_id;
    row.preset_label.clone_from(&a.preset_label);
    row
}

pub(super) fn record_turn(conn: &Connection, task: &Task, first_part: usize, usage: &[TurnUsage]) -> anyhow::Result<()> {
    let a = record_attempt(conn, task, false)?;
    let id = task.id.to_string();
    let legacy: Option<u32> = conn.query_row("SELECT turn FROM usage_legacy_turns WHERE task_id = ?1", [&id], |r| r.get(0)).optional()?;
    if legacy.is_some_and(|covered| task.turns <= covered) { return Ok(()) }
    for (part, u) in usage.iter().enumerate() {
        let part = (first_part + part).to_string();
        if conn.query_row("SELECT EXISTS (SELECT 1 FROM usage_purged_parts WHERE task_id = ?1 AND unit = ?2 AND part = ?3)",
            params![id, task.turns, part], |r| r.get::<_, bool>(0))? { continue }
        if purged_by(conn, HistorySource::Tasks, a.project.id, Some(u.at), None)? { continue }
        let mut row = task_observation(task, &a);
        row.turn = Some(task.turns);
        row.at = Some(u.at);
        row.first_at = u.first_at;
        row.last_at = Some(u.last_at);
        row.active_seconds = u.active_seconds;
        row.model.clone_from(&u.model);
        row.provider.clone_from(&u.provider);
        row.plan.clone_from(&u.plan);
        row.tokens = u.tokens;
        row.money = u.money.clone();
        row.attribution = u.attribution;
        row.partial = u.partial;
        row.origin = u.origin;
        write_observation(conn, &id, task.turns.into(), &part, Some(a.logical_id), &row, false)?;
    }
    Ok(())
}

pub(super) fn task_saved(conn: &Connection, task: &Task) -> anyhow::Result<()> {
    record_attempt(conn, task, false)?;
    claim_session(conn, task, false)
}

/// O total legado fica no período original da tarefa: o fim, ou o início quando ela não terminou.
/// A duração é o tempo de parede que a tela de uso mostrava antes do histórico.
fn legacy_period(row: &mut UsageObservation) {
    row.at = row.last_at.or(row.first_at);
    if row.active_seconds.is_none() && let (Some(first), Some(last)) = (row.first_at, row.last_at) {
        row.active_seconds = Some(((last - first).num_milliseconds().max(0) as f64) / 1000.0);
    }
}

/// Bancos migrados antes de [`legacy_period`] guardaram o total legado sem data, fora da série.
fn date_legacy_tasks(conn: &Connection) -> anyhow::Result<()> {
    if has_setting(conn, "usage_history_legacy_at")? {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    let rows = {
        let mut stmt = tx.prepare("SELECT agent, subject, data FROM usage_observations WHERE source = 'tasks' AND part = 'legacy' AND at IS NULL")?;
        stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (agent, subject, data) in rows {
        let mut row: UsageObservation = serde_json::from_str(&data)?;
        legacy_period(&mut row);
        if row.at.is_none() || purged_by(&tx, HistorySource::Tasks, row.project.id, row.at, None)? { continue }
        tx.execute("UPDATE usage_observations SET at = ?1, data = ?2
             WHERE source = 'tasks' AND agent = ?3 AND subject = ?4 AND unit = 0 AND part = 'legacy'",
            params![timestamp(row.at), serde_json::to_string(&row)?, agent, subject])?;
    }
    tx.execute("INSERT INTO settings (key, data) VALUES ('usage_history_legacy_at', 'true')", [])?;
    tx.commit()?;
    Ok(())
}

fn migrate_tasks(conn: &Connection) -> anyhow::Result<()> {
    // Registros mais antigos primeiro: os identificadores das cadeias independem da retenção futura.
    let mut stmt = conn.prepare("SELECT data FROM tasks ORDER BY created_at, id")?;
    let mut rows = stmt.query([])?;
    while let Some(data) = rows.next()? {
        let task: Task = serde_json::from_str(&data.get::<_, String>(0)?)?;
        let a = record_attempt(conn, &task, true)?;
        claim_session(conn, &task, false)?;
        if task.tokens.is_none() && task.cost_usd.is_none() && task.api_equivalent_usd.is_none() { continue }
        let id = task.id.to_string();
        let mut row = task_observation(&task, &a);
        row.legacy = true;
        row.partial = true;
        row.first_at = task.started_at;
        row.last_at = task.finished_at;
        legacy_period(&mut row);
        row.tokens = task.tokens;
        row.money = UsageMoney {
            spent_reported_usd: task.cost_usd.filter(|_| !task.cost_estimated),
            legacy_spent_usd: task.cost_usd.filter(|_| task.cost_estimated),
            api_equivalent_usd: task.api_equivalent_usd,
            ..Default::default()
        };
        write_observation(conn, &id, 0, "legacy", Some(a.logical_id), &row, false)?;
        conn.execute("INSERT INTO usage_legacy_turns VALUES (?1, ?2)", params![id, task.turns])?;
    }
    Ok(())
}

pub(crate) struct SessionPricing {
    pub custom: HashMap<String, ModelPrice>,
    pub catalog: Vec<crate::model::ModelInfo>,
    pub benchmarks: crate::benchmarks::BenchmarkIndex,
    pub claude_subscription: bool,
    pub agy_subscription: bool,
}

impl SessionPricing {
    /// A assinatura do Claude Code e do Antigravity vem dos limites gravados, como no `Manager` ao
    /// subir: a migração roda antes dele e não pode classificar o uso de quem assina como gasto.
    pub(crate) fn from_store(conn: &Connection) -> anyhow::Result<Self> {
        let setting = |key: &str| conn.query_row("SELECT data FROM settings WHERE key = ?1", [key], |r| r.get::<_, String>(0)).optional();
        let custom = setting("model_prices")?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        let benchmarks = setting(crate::benchmarks::CACHE_KEY)?
            .and_then(|v| serde_json::from_str::<crate::benchmarks::BenchmarkCache>(&v).ok())
            .map(|cache| crate::benchmarks::BenchmarkIndex::new(cache.models))
            .unwrap_or_default();
        let limits: Vec<crate::model::AgentLimits> = setting("usage_limits")?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        let claude_subscription = limits.iter().any(|l| l.agent == AgentKind::ClaudeCode);
        let agy_subscription = limits.iter().any(|l| l.agent == AgentKind::Agy);
        Ok(Self { custom, catalog: Vec::new(), benchmarks, claude_subscription, agy_subscription })
    }

    fn price(&self, agent: AgentKind, model: &str) -> Option<ModelPrice> {
        if model.is_empty() { return None }
        // A tabela embutida vale antes dos benchmarks: ela traz o preço da escrita em cache, que
        // o serviço quase nunca informa.
        let benchmark_price = || self.benchmarks.find(model, None).and_then(|b| b.price);
        self.custom.get(model).copied().or_else(|| match agent {
            AgentKind::ClaudeCode => crate::catalog::claude_price_in(&self.catalog, model)
                .or_else(|| crate::catalog::builtin_anthropic_price(model))
                .or_else(benchmark_price),
            AgentKind::Codex => crate::catalog::codex_price_in(&self.catalog, model)
                .or_else(|| crate::catalog::builtin_openai_price(model))
                .or_else(benchmark_price),
            AgentKind::Agy => crate::catalog::agy_price_in(&self.catalog, model).or_else(benchmark_price),
            // O Oh My Pi grava o custo; não precisa de preço.
            AgentKind::Omp => None,
        })
    }

    fn money(&self, agent: AgentKind, model: &str, tokens: Option<TokenUsage>, reported_usd: Option<f64>, plan: Option<&str>) -> UsageMoney {
        let price = if reported_usd.is_none() && tokens.is_some() { self.price(agent, model) } else { None };
        UsageMoney::observed(UsageInput { agent, model, tokens: &tokens.unwrap_or_default(), reported_usd,
            subscription: plan.is_some()
                || (agent == AgentKind::ClaudeCode && self.claude_subscription)
                || (agent == AgentKind::Agy && self.agy_subscription),
            price })
    }
}

fn claimed(conn: &Connection, agent: AgentKind, id: &str, parent: Option<&str>, root: Option<&str>, at: DateTime<Utc>) -> anyhow::Result<bool> {
    Ok(conn.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM usage_claimed_hours WHERE agent = ?1 AND id IN (?2, ?3, ?4) AND ?5 BETWEEN since AND until)",
    )?.query_row(
        params![agent.as_str(), id, parent, root, at.timestamp_micros()], |r| r.get(0),
    )?)
}

fn overlap(conn: &Connection, agent: AgentKind, id: &str, at: DateTime<Utc>, project: Option<Uuid>) -> anyhow::Result<()> {
    conn.execute("INSERT OR IGNORE INTO usage_overlap VALUES (?1, ?2, ?3, ?4)", params![agent.as_str(), id, at.timestamp_micros(), project.map(|id| id.to_string())])?;
    Ok(())
}

#[derive(Debug)]
pub(crate) struct SessionCursor {
    pub offset: u64,
    pub fingerprint: Option<String>,
    pub last_at: Option<DateTime<Utc>>,
    /// Depois de um log truncado ou reescrito, só entra uso posterior a este horário.
    pub floor: Option<DateTime<Utc>>,
    pub project: UsageProject,
}

fn session_cursor(conn: &Connection, agent: AgentKind, id: &str) -> anyhow::Result<Option<SessionCursor>> {
    let row = conn.query_row("SELECT offset, fingerprint, last_at, project, floor FROM usage_session_cursors WHERE agent = ?1 AND id = ?2",
        params![agent.as_str(), id], |r| Ok((nonnegative(r, 0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?, r.get(4)?))).optional()?;
    row.map(|(offset, fingerprint, last_at, project, floor)| Ok(SessionCursor { offset, fingerprint, last_at: datetime(last_at),
        floor: datetime(floor), project: serde_json::from_str(&project)? })).transpose()
}

fn save_cursor(conn: &Connection, agent: AgentKind, id: &str, cursor: &SessionCursor) -> anyhow::Result<()> {
    conn.execute("INSERT INTO usage_session_cursors (agent, id, offset, fingerprint, last_at, project) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(agent,id) DO UPDATE SET offset = excluded.offset, fingerprint = excluded.fingerprint, last_at = excluded.last_at",
        params![agent.as_str(), id, i64::try_from(cursor.offset)?, cursor.fingerprint, timestamp(cursor.last_at), serde_json::to_string(&cursor.project)?])?;
    Ok(())
}

fn migrate_sessions(conn: &Connection) -> anyhow::Result<()> {
    let pricing = SessionPricing::from_store(conn)?;
    let parent = if has_column(conn, "session_files", "parent")? { "f.parent" } else { "NULL" };
    let root = if has_column(conn, "session_files", "root")? { "f.root" } else { "NULL" };
    let mut stmt = conn.prepare(&format!(
        "SELECT f.agent, f.id, f.cwd, f.offset, {parent}, {root}, json_extract(f.state,'$.plan'),
                u.hour, u.model, u.input, u.output, u.cached, u.cache_write, u.cost, u.has_cost, u.first_at, u.last_at
         FROM session_files f LEFT JOIN session_usage u ON u.agent = f.agent AND u.id = f.id
         WHERE f.skipped = 0 ORDER BY f.agent, f.id, u.hour"
    ))?;
    let mut rows = stmt.query([])?;
    let mut current: Option<(AgentKind, String, SessionCursor)> = None;
    while let Some(r) = rows.next()? {
        let Some(agent) = agent_of(&r.get::<_, String>(0)?) else { continue };
        let id: String = r.get(1)?;
        if current.as_ref().is_none_or(|(a, uid, _)| *a != agent || *uid != id) {
            if let Some((a, uid, cursor)) = current.take() { save_cursor(conn, a, &uid, &cursor)?; }
            let cwd: Option<String> = r.get(2)?;
            current = Some((agent, id.clone(), SessionCursor { offset: nonnegative(r, 3)?, fingerprint: None, last_at: None, floor: None,
                project: project_at(conn, cwd.as_deref(), true)? }));
        }
        let Some(hour_text) = r.get::<_, Option<String>>(7)? else { continue };
        let at = DateTime::parse_from_rfc3339(&format!("{hour_text}:00:00Z"))?.with_timezone(&Utc);
        let cursor = &mut current.as_mut().expect("sessão corrente").2;
        let mut row = UsageObservation::empty(UsageSource::Session, agent, cursor.project.clone());
        row.session_id = Some(id.clone());
        row.session_parent = r.get(4)?;
        row.session_root = r.get(5)?;
        row.plan = r.get(6)?;
        row.at = Some(at);
        row.first_at = utc(r.get(15)?);
        row.last_at = utc(r.get(16)?);
        cursor.last_at = cursor.last_at.max(row.last_at.or(Some(at + Duration::hours(1) - Duration::microseconds(1))));
        row.legacy = true;
        row.partial = true;
        if claimed(conn, agent, &id, row.session_parent.as_deref(), row.session_root.as_deref(), at)? {
            overlap(conn, agent, &id, at, row.project.id)?;
            continue;
        }
        row.tokens = Some(TokenUsage { input: nonnegative(r, 9)?, output: nonnegative(r, 10)?, cached: nonnegative(r, 11)?, cache_write: nonnegative(r, 12)? });
        let reported = r.get::<_, bool>(14)?.then(|| r.get::<_, f64>(13)).transpose()?;
        // Balde legado pode misturar partes com e sem relato; mantém o que foi registrado e marca a incerteza.
        let model: String = r.get(8)?;
        row.money = pricing.money(agent, &model, row.tokens, reported, row.plan.as_deref());
        row.model = Some(model).filter(|m| !m.is_empty());
        let part = serde_json::to_string(&("legacy", &row.model))?;
        write_observation(conn, &id, at.timestamp_micros(), &part, None, &row, false)?;
    }
    if let Some((agent, id, cursor)) = current { save_cursor(conn, agent, &id, &cursor)?; }
    Ok(())
}

pub(crate) struct SessionUpdate<'a> {
    pub expected_offset: u64,
    pub fingerprint: String,
    pub after_legacy: Option<DateTime<Utc>>,
    /// Não é possível verificar o período legado, então não adivinhar quais linhas eram novas.
    pub reject_legacy: bool,
    pub chunk_at: u64,
    pub samples: &'a [crate::session_stats::UsageSample],
}

impl Store {
    pub(crate) fn history_session_cursor(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<SessionCursor>> {
        session_cursor(&self.read(), agent, id)
    }

    pub(crate) fn history_session_pricing(&self) -> anyhow::Result<SessionPricing> {
        SessionPricing::from_store(&self.read())
    }

    /// Recalcula o histórico durável (`usage_observations`) de trás para frente numa transação:
    /// 1. Preenche preços ausentes usando a tarifa atual (`model_prices`, Oh My Pi, tabelas embutidas e
    ///    benchmarks).
    /// 2. Reclassifica como `api_equivalent_usd` observações gravadas como gasto antes de o plano
    ///    por assinatura estar conhecido (por exemplo, sessões antigas do Claude Code).
    /// 3. Dá modelo ao turno gravado sem ele, quando todos os outros turnos da mesma tarefa usaram um só.
    pub(crate) fn recalculate_usage(&self, pricing: &SessionPricing) -> anyhow::Result<UsageRecalculated> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let rows: Vec<(String, String, String, i64, String, String)> = {
            let mut stmt = tx.prepare("SELECT source, agent, subject, unit, part, data FROM usage_observations")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut report = UsageRecalculated::default();
        let only_model: HashMap<String, String> = tx.prepare(
            "SELECT subject, min(model) FROM usage_observations WHERE source = 'tasks' AND model <> ''
             GROUP BY subject HAVING count(DISTINCT model) = 1")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut update = tx.prepare(
            "UPDATE usage_observations SET data = ?1, model = ?7 WHERE source = ?2 AND agent = ?3 AND subject = ?4 AND unit = ?5 AND part = ?6",
        )?;
        for (source, agent, subject, unit, part, data) in rows {
            let Ok(mut row) = serde_json::from_str::<UsageObservation>(&data) else { continue };
            let is_sub = row.plan.is_some()
                || (row.agent == AgentKind::ClaudeCode && pricing.claude_subscription)
                || (row.agent == AgentKind::Agy && pricing.agy_subscription)
                || row.agent == AgentKind::Omp
                || row.money.subscription == Some(true);
            let has_spent = row.money.spent_reported_usd.is_some()
                || row.money.spent_estimated_usd.is_some()
                || row.money.legacy_spent_usd.is_some();
            let has_any_money = row.money.reported_usd.is_some()
                || has_spent
                || row.money.api_equivalent_usd.is_some();
            let mut changed = false;

            // Antes do preço, que depende do modelo.
            if source == "tasks" && row.model.as_deref().is_none_or(|m| m.trim().is_empty())
                && let Some(model) = only_model.get(&subject)
            {
                row.model = Some(model.clone());
                changed = true;
            }

            if !has_any_money
                && row.money.rate.is_none()
                && let Some(tokens) = row.tokens
                && let Some(model) = row.model.as_deref().filter(|m| !m.trim().is_empty())
                && let Some(price) = pricing.price(row.agent, model)
            {
                let priced = |tokens: &TokenUsage| UsageMoney::observed(UsageInput {
                    agent: row.agent,
                    model,
                    tokens,
                    reported_usd: None,
                    subscription: is_sub,
                    price: Some(price),
                });
                row.money = priced(&tokens);
                for share in &mut row.origins { share.money = priced(&share.tokens.unwrap_or_default()); }
                report.repriced += 1;
                changed = true;
            } else if is_sub && has_spent {
                for money in std::iter::once(&mut row.money).chain(row.origins.iter_mut().map(|share| &mut share.money)) {
                    let spent = money.spent_reported_usd.unwrap_or(0.0)
                        + money.spent_estimated_usd.unwrap_or(0.0)
                        + money.legacy_spent_usd.unwrap_or(0.0);
                    money.api_equivalent_usd = Some(money.api_equivalent_usd.unwrap_or(0.0) + spent);
                    money.spent_reported_usd = None;
                    money.spent_estimated_usd = None;
                    money.legacy_spent_usd = None;
                    if row.agent != AgentKind::Omp {
                        money.subscription = Some(true);
                    }
                }
                report.reclassified += 1;
                changed = true;
            }

            if changed {
                update.execute(params![serde_json::to_string(&row)?, source, agent, subject, unit, part, row.model])?;
                report.updated += 1;
            }
        }
        drop(update);
        tx.commit()?;
        Ok(report)
    }

    /// Log truncado ou reescrito: o trecho já gravado fica, e a leitura recomeça do início do
    /// arquivo aceitando só o uso posterior ao último horário conhecido (sem ele, o de agora).
    /// O piso fica no cursor: restaurar o log depois não soma de novo o que já estava gravado.
    pub(crate) fn rebase_history_session_cursor(&self, agent: AgentKind, id: &str) -> anyhow::Result<()> {
        self.conn().execute("UPDATE usage_session_cursors SET offset = 0, fingerprint = NULL,
             floor = max(coalesce(floor, 0), coalesce(last_at, ?3)) WHERE agent = ?1 AND id = ?2",
            params![agent.as_str(), id, Utc::now().timestamp_micros()])?;
        Ok(())
    }
}

pub(super) fn record_session_chunk(
    conn: &Connection, agent: AgentKind, id: &str, cwd: Option<&str>, file: &super::SessionFile,
    pricing: &SessionPricing, update: SessionUpdate<'_>,
) -> anyhow::Result<()> {
    let mut cursor = match session_cursor(conn, agent, id)? {
        Some(cursor) => cursor,
        None => SessionCursor { offset: 0, fingerprint: None, last_at: None, floor: None, project: project_at(conn, cwd, false)? },
    };
    if cursor.offset != update.expected_offset || file.offset < cursor.offset { return Ok(()) }
    let mut parts = HashMap::<(i64, String), UsageObservation>::new();
    for sample in update.samples {
        if update.chunk_at + sample.end <= cursor.offset
            || update.reject_legacy || update.after_legacy.is_some_and(|old| sample.at <= old)
            || cursor.floor.is_some_and(|floor| sample.at <= floor)
        { continue }
        let at = hour(sample.at);
        cursor.last_at = cursor.last_at.max(Some(sample.at));
        if purged_by(conn, HistorySource::Sessions, cursor.project.id, Some(at), Some(sample.at))? { continue }
        if claimed(conn, agent, id, file.parent.as_deref(), file.root.as_deref(), at)? {
            overlap(conn, agent, id, at, cursor.project.id)?;
            continue;
        }
        let model = sample.model.as_deref().unwrap_or_default();
        let money = pricing.money(agent, model, sample.tokens, sample.reported_usd, sample.plan.as_deref());
        let part = serde_json::to_string(&(&sample.model, &sample.provider, &sample.plan, money.rate,
            money.subscription, sample.reported_usd.is_some()))?;
        let new = |tokens, money, first_at, last_at| {
            let mut row = UsageObservation::empty(UsageSource::Session, agent, cursor.project.clone());
            row.session_id = Some(id.to_owned());
            row.session_parent.clone_from(&file.parent);
            row.session_root.clone_from(&file.root);
            row.at = Some(at);
            row.model.clone_from(&sample.model);
            row.provider.clone_from(&sample.provider);
            row.plan.clone_from(&sample.plan);
            (row.tokens, row.money, row.first_at, row.last_at) = (tokens, money, first_at, last_at);
            row.origin = sample.origin;
            row
        };
        let one = new(sample.tokens, money, Some(sample.at), Some(sample.at));
        match parts.entry((at.timestamp_micros(), part)) {
            Entry::Vacant(place) => { place.insert(UsageObservation { partial: sample.tokens.is_none(), ..one }); }
            Entry::Occupied(mut place) => {
                let row = place.get_mut();
                row.share_with(&one);
                if let Some(tokens) = one.tokens { row.tokens = Some(row.tokens.unwrap_or_default() + tokens); }
                row.money.add(&one.money);
                (row.first_at, row.last_at) = (origin::earliest(row.first_at, one.first_at), row.last_at.max(one.last_at));
                row.partial |= sample.tokens.is_none();
            }
        }
    }
    for ((at, part), row) in parts {
        write_observation(conn, id, at, &part, None, &row, true)?;
    }
    cursor.offset = file.offset;
    cursor.fingerprint = Some(update.fingerprint);
    save_cursor(conn, agent, id, &cursor)?;
    Ok(())
}

pub(super) fn refresh_session_relation(conn: &Connection, agent: AgentKind, id: &str, file: &super::SessionFile) -> anyhow::Result<()> {
    if file.parent.is_none() { return Ok(()) }
    let agent = agent.as_str();
    let scope = "source = 'sessions' AND agent = ?1 AND subject = ?2";
    let claim = "EXISTS (SELECT 1 FROM usage_claimed_hours c WHERE c.agent = ?1 AND c.id IN (?2, ?3, ?4)
                        AND usage_observations.at BETWEEN c.since AND c.until)";
    conn.execute(&format!("INSERT OR IGNORE INTO usage_overlap SELECT agent, subject, at, project FROM usage_observations WHERE {scope} AND {claim}"),
        params![agent, id, file.parent, file.root])?;
    conn.execute(&format!("DELETE FROM usage_observations WHERE {scope} AND {claim}"), params![agent, id, file.parent, file.root])?;
    conn.execute(&format!("UPDATE usage_observations SET session_parent = coalesce(?3,session_parent),
          session_root = coalesce(?4,session_root), data = json_set(data,'$.session_parent',coalesce(?3,session_parent),
          '$.session_root',coalesce(?4,session_root)) WHERE {scope} AND (session_parent IS NOT ?3 OR session_root IS NOT ?4)"),
        params![agent, id, file.parent, file.root])?;
    Ok(())
}

fn nonnegative(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<u64> {
    let n = row.get::<_, i64>(index)?;
    u64::try_from(n).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(index, n))
}
