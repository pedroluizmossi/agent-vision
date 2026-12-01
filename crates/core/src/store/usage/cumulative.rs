//! Recalcula, uma vez por banco, o uso gravado quando o acumulado da sessão contava como uso do turno: o
//! custo do Claude Code e os tokens do Codex.
//!
//! - **Só muda o que os eventos provam** ([`deltas`]): uma sessão só, sem trecho no terminal e
//!   uma observação por resultado ou, no total herdado da migração, um valor igual à soma deles. No Claude, a diferença ainda precisa explicar os
//!   tokens melhor do que o valor gravado. O resto fica como está e o gasto passa a aparecer como aproximado.
//! - Tudo numa transação, com a tarefa e os eventos de antes em `usage_before_cumulative`.

use super::*;
use crate::model::{EventKind, SessionMeter, TaskEvent};

const DONE: &str = "usage_cumulative_v1";

/// O custo dos tokens pelo preço do modelo, com a escrita em cache de 5 minutos e de 1 hora (o dobro da entrada).
fn expected(price: &ModelPrice, tokens: &TokenUsage) -> (f64, f64) {
    let hour = ModelPrice { cache_write: Some(price.input * 2.0), ..*price };
    let (a, b) = (price.cost(tokens), hour.cost(tokens));
    (a.min(b), a.max(b))
}

fn distance((low, high): (f64, f64), value: f64) -> f64 {
    if value < low { low - value } else { (value - high).max(0.0) }
}

struct Reading {
    event: usize,
    cost: Option<f64>,
    tokens: Option<TokenUsage>,
}

/// Os resultados da tarefa, se ela for de uma sessão só e nunca tiver passado pelo terminal.
fn readings(events: &[TaskEvent]) -> Option<Vec<Reading>> {
    let mut session: Option<&str> = None;
    let mut out = Vec::new();
    for (event, e) in events.iter().enumerate() {
        match &e.kind {
            EventKind::Terminal { .. } => return None,
            EventKind::SessionStarted { session_id, .. } if session.is_some_and(|s| s != session_id) => return None,
            EventKind::SessionStarted { session_id, .. } => session = Some(session_id),
            EventKind::Result { cost_usd, tokens, .. } if cost_usd.is_some() || tokens.is_some() =>
                out.push(Reading { event, cost: *cost_usd, tokens: *tokens }),
            _ => {}
        }
    }
    (out.len() > 1).then_some(out)
}

/// O valor de cada turno, se a sequência for mesmo acumulada.
fn deltas(agent: AgentKind, list: &[Reading], models: &[Option<String>], pricing: &SessionPricing) -> Option<Vec<(Option<f64>, Option<TokenUsage>)>> {
    let mut out = vec![(list[0].cost, list[0].tokens)];
    for (i, pair) in list.windows(2).enumerate() {
        out.push(match agent {
            AgentKind::ClaudeCode => {
                let (before, total) = (pair[0].cost?, pair[1].cost?);
                let delta = total - before;
                let range = expected(&pricing.price(agent, models[i + 1].as_deref()?)?, &pair[1].tokens?);
                if delta < 0.0 || distance(range, delta) >= distance(range, total) { return None }
                (Some(delta), pair[1].tokens)
            }
            AgentKind::Codex => (None, Some(pair[1].tokens?.checked_sub(pair[0].tokens?)?)),
            AgentKind::Omp => return None,
        });
    }
    Some(out)
}

/// Troca a medida da observação e devolve quanto o gasto e o equivalente em API mudaram.
fn correct(row: &mut UsageObservation, cost: Option<f64>, tokens: Option<TokenUsage>) -> (f64, f64) {
    let value = match row.agent {
        AgentKind::ClaudeCode => cost,
        _ => row.money.rate.zip(tokens).map(|(rate, tokens)| rate.cost(&tokens)),
    };
    row.tokens = tokens;
    let Some(value) = value else { return (0.0, 0.0) };
    let swap = |slot: &mut Option<f64>| slot.as_mut().map_or(0.0, |v| { let diff = value - *v; *v = value; diff });
    swap(&mut row.money.reported_usd);
    let spent = swap(&mut row.money.spent_reported_usd) + swap(&mut row.money.spent_estimated_usd);
    (spent, swap(&mut row.money.api_equivalent_usd))
}

fn minus(sum: TokenUsage, before: TokenUsage, after: TokenUsage) -> TokenUsage {
    (sum + after).checked_sub(before).unwrap_or(sum)
}

pub(super) fn repair(conn: &Connection) -> anyhow::Result<()> {
    if conn.query_row("SELECT EXISTS (SELECT 1 FROM settings WHERE key = ?1)", [DONE], |r| r.get::<_, bool>(0))? {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS usage_before_cumulative (task_id TEXT NOT NULL, kind TEXT NOT NULL, data TEXT NOT NULL)")?;
    let pricing = SessionPricing::from_store(&tx)?;
    let tasks: Vec<String> = tx.prepare("SELECT data FROM tasks WHERE json_extract(data,'$.agent') IN ('claude_code','codex')")?
        .query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let (mut fixed, mut kept) = (0, 0);
    for data in tasks {
        // Uma tarefa ilegível não impede o banco de abrir.
        let Ok(mut task) = serde_json::from_str::<Task>(&data) else { continue };
        let id = task.id.to_string();
        // Sem dois resultados medidos não há o que somar em dobro.
        let many: bool = tx.query_row("SELECT count(*) > 1 FROM events WHERE task_id = ?1 AND json_extract(data,'$.type') = 'result'
            AND (json_extract(data,'$.cost_usd') IS NOT NULL OR json_extract(data,'$.tokens') IS NOT NULL)", [&id], |r| r.get(0))?;
        if !many { continue }
        if repair_task(&tx, &mut task, &data, &pricing)? { fixed += 1; continue }
        kept += 1;
        if task.cost_usd.is_some() && !task.cost_estimated {
            task.cost_estimated = true;
            super::super::upsert_task(&tx, &task)?;
        }
    }
    tx.execute("INSERT INTO settings (key, data) VALUES (?1, 'true')", [DONE])?;
    tx.commit()?;
    if fixed + kept > 0 {
        tracing::info!("uso acumulado corrigido em {fixed} tarefa(s); {kept} sem como provar");
    }
    Ok(())
}

fn repair_task(tx: &Connection, task: &mut Task, before: &str, pricing: &SessionPricing) -> anyhow::Result<bool> {
    let id = task.id.to_string();
    let Some(session) = task.session_id.clone() else { return Ok(false) };
    let rows: Vec<(i64, String)> = tx.prepare("SELECT seq, data FROM events WHERE task_id = ?1 ORDER BY seq")?
        .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut events = Vec::new();
    for (seq, data) in &rows {
        let Ok(kind) = serde_json::from_str::<EventKind>(data) else { return Ok(false) };
        events.push(TaskEvent { task_id: task.id, seq: *seq as u64, ts: task.created_at, kind });
    }
    let Some(list) = readings(&events) else { return Ok(false) };
    let stored: Vec<(i64, String, String)> = tx.prepare("SELECT unit, part, data FROM usage_observations
            WHERE source = 'tasks' AND subject = ?1 ORDER BY unit, CAST(part AS INTEGER)")?
        .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut observed = Vec::new();
    for (_, part, data) in &stored {
        let Ok(row) = serde_json::from_str::<UsageObservation>(data) else { return Ok(false) };
        if part == "legacy" && stored.len() > 1 { return Ok(false) }
        observed.push(row);
    }
    if let [(_, part, data)] = &stored[..] && part == "legacy" {
        return repair_legacy(tx, task, before, data, session, &list, &rows, pricing);
    }
    // Cada observação tem de ser a do resultado de mesma posição.
    if observed.len() != list.len() || observed.iter().zip(&list).any(|(row, r)| row.tokens != r.tokens) { return Ok(false) }
    let Some(values) = deltas(task.spec.agent, &list, &observed.iter().map(|o| o.model.clone()).collect::<Vec<_>>(), pricing) else { return Ok(false) };
    tx.execute("INSERT INTO usage_before_cumulative VALUES (?1, 'task', ?2)", params![id, before])?;
    for (i, (cost, tokens)) in values.iter().copied().enumerate().skip(1) {
        let (unit, part, data) = &stored[i];
        let row = &mut observed[i];
        let old = row.tokens.unwrap_or_default();
        let new = tokens.unwrap_or_default();
        let (spent, api) = correct(row, cost, tokens);
        tx.execute("INSERT INTO usage_before_cumulative VALUES (?1, 'observation', ?2)", params![id, data])?;
        tx.execute("UPDATE usage_observations SET data = ?1 WHERE source = 'tasks' AND agent = ?2 AND subject = ?3 AND unit = ?4 AND part = ?5",
            params![serde_json::to_string(&*row)?, task.spec.agent.as_str(), id, unit, part])?;
        task.cost_usd = task.cost_usd.map(|v| v + spent);
        task.api_equivalent_usd = task.api_equivalent_usd.map(|v| v + api);
        task.tokens = task.tokens.map(|sum| minus(sum, old, new));
        if let Some(usage) = task.usage_by_model.iter_mut().find(|u| Some(&u.model) == row.model.as_ref()) {
            usage.tokens = minus(usage.tokens, old, new);
            if let Some((reported, diff)) = usage.reported_usd.as_mut().zip(list[i].cost.zip(cost).map(|(total, delta)| delta - total)) {
                *reported += diff;
            }
        }
    }
    finish(tx, task, session, &list, &values, &rows)
}

/// Troca as medidas nos eventos, deixa a marca do acumulado e grava a tarefa.
fn finish(tx: &Connection, task: &mut Task, session: String, list: &[Reading], values: &[(Option<f64>, Option<TokenUsage>)], rows: &[(i64, String)]) -> anyhow::Result<bool> {
    let id = task.id.to_string();
    for (reading, (cost, tokens)) in list.iter().zip(values).skip(1) {
        // Só as duas medidas: o resto da linha (o horário, o texto) fica como foi gravado.
        let (seq, line) = &rows[reading.event];
        let mut event: serde_json::Value = serde_json::from_str(line)?;
        event["cost_usd"] = serde_json::to_value(cost)?;
        event["tokens"] = serde_json::to_value(tokens)?;
        tx.execute("INSERT INTO usage_before_cumulative VALUES (?1, 'event', ?2)", params![id, line])?;
        tx.execute("UPDATE events SET data = ?1 WHERE task_id = ?2 AND seq = ?3", params![event.to_string(), id, seq])?;
    }
    let last = list.last().expect("mais de um resultado");
    task.meter = Some(SessionMeter { session, cost_usd: last.cost, tokens: last.tokens.filter(|_| task.spec.agent == AgentKind::Codex) });
    super::super::upsert_task(tx, task)?;
    Ok(true)
}

/// O uso da tarefa num total só, da migração para o histórico durável. Só vale se esse total for a soma dos
/// acumulados: aí o que sobra é conhecido.
#[allow(clippy::too_many_arguments)]
fn repair_legacy(tx: &Connection, task: &mut Task, before: &str, data: &str, session: String, list: &[Reading], rows: &[(i64, String)],
    pricing: &SessionPricing) -> anyhow::Result<bool> {
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0);
    let sum_tokens = |list: &mut dyn Iterator<Item = Option<TokenUsage>>| list.flatten().fold(TokenUsage::default(), |a, b| a + b);
    let mut row: UsageObservation = serde_json::from_str(data)?;
    let models = vec![task.model_used.clone().or_else(|| task.spec.model.clone()); list.len()];
    let Some(values) = deltas(task.spec.agent, list, &models, pricing) else { return Ok(false) };
    let old_tokens = sum_tokens(&mut list.iter().map(|r| r.tokens));
    let new_tokens = sum_tokens(&mut values.iter().map(|v| v.1));
    if row.tokens != Some(old_tokens) || task.tokens != Some(old_tokens) { return Ok(false) }
    let (old, new) = if task.spec.agent == AgentKind::ClaudeCode {
        let sum = |costs: Vec<Option<f64>>| costs.into_iter().flatten().sum::<f64>();
        (sum(list.iter().map(|r| r.cost).collect()), sum(values.iter().map(|v| v.0).collect()))
    } else {
        let Some(price) = models[0].as_deref().and_then(|m| pricing.price(task.spec.agent, m)) else { return Ok(false) };
        (price.cost(&old_tokens), price.cost(&new_tokens))
    };
    // Um único destino (gasto ou equivalente em API), com o valor que os eventos explicam.
    let (mut spent, mut api) = (task.cost_usd, task.api_equivalent_usd);
    match (&mut spent, &mut api) {
        (Some(value), None) | (None, Some(value)) if close(*value, old) => *value = new,
        _ => return Ok(false),
    }
    let id = task.id.to_string();
    tx.execute("INSERT INTO usage_before_cumulative VALUES (?1, 'task', ?2), (?1, 'observation', ?3)", params![id, before, data])?;
    for slot in [&mut row.money.reported_usd, &mut row.money.spent_reported_usd, &mut row.money.spent_estimated_usd,
        &mut row.money.legacy_spent_usd, &mut row.money.api_equivalent_usd] {
        if slot.is_some_and(|value| close(value, old)) { *slot = Some(new); }
    }
    row.tokens = Some(new_tokens);
    tx.execute("UPDATE usage_observations SET data = ?1 WHERE source = 'tasks' AND agent = ?2 AND subject = ?3 AND part = 'legacy'",
        params![serde_json::to_string(&row)?, task.spec.agent.as_str(), id])?;
    (task.cost_usd, task.api_equivalent_usd, task.tokens) = (spent, api, Some(new_tokens));
    if let [usage] = &mut task.usage_by_model[..] {
        usage.tokens = new_tokens;
        if usage.reported_usd.is_some_and(|value| close(value, old)) { usage.reported_usd = Some(new); }
    }
    finish(tx, task, session, list, &values, rows)
}
