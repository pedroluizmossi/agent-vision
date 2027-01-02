//! De quem foi o pedido que gastou (ADR 0130).
//!
//! - **A linha não se divide.** A hora de uma sessão com pedidos de mais de um guarda as partes em `origins`, e os totais, a contagem e a
//!   duração continuam sendo os da linha. O filtro por origem soma nela só as partes pedidas ([`NARROWED`]), e só a quebra
//!   por quem pediu a abre ([`OPENED`]).
//! - **O uso de uma tarefa é de quem abriu o turno**, mesmo que outra mensagem entre no meio. O turno que leva entregas, avisos de espera ou a
//!   correção de um painel, e o que a CLI abriu sozinha, são do sistema. Num terminal, vale a última mensagem antes do uso.
//! - **O passado é refeito uma vez** ([`Store::backfill_usage_origin`]), com o daemon atendendo: o das tarefas, pelo log; o das sessões, pelo
//!   arquivo, conferido pela digital do trecho já contado. Nada aqui muda tokens nem dinheiro, e o que não fecha com a linha fica sem origem.

use super::*;
use crate::model::{EventKind, TaskEvent};
use crate::session_stats::{UsageSample, read_counted};

const DONE: &str = "usage_origin_v1";

/// A linha `$data` tem uso de uma das `:origins` pedidas, nela inteira ou numa das partes.
macro_rules! of_origins {
    ($data:literal) => {
        concat!("(:origins IS NULL OR CASE WHEN ifnull(json_array_length(", $data, ",'$.origins'),0) = 0
            THEN ifnull(json_extract(", $data, ",'$.origin'),'unknown') IN (SELECT value FROM json_each(:origins))
            ELSE EXISTS (SELECT 1 FROM json_each(", $data, ",'$.origins') p
                WHERE ifnull(json_extract(p.value,'$.origin'),'unknown') IN (SELECT value FROM json_each(:origins))) END)")
    };
}
pub(super) use of_origins;

/// As observações só com o uso das `:origins` pedidas, no lugar de `usage_observations`. Continua uma linha por observação, com a soma das partes
/// pedidas: a contagem e a página são as mesmas de sem filtro.
pub(super) const NARROWED: &str = concat!(
    "(SELECT u.source, u.subject, u.unit, u.part, u.at, u.project, u.agent, u.model, u.preset, u.logical_id, u.session_parent, u.session_root,
        CASE WHEN ifnull(json_array_length(u.data,'$.origins'),0) = 0 THEN u.data ELSE (
            SELECT json_set(u.data,
                '$.origin', CASE WHEN count(*) = 1 THEN max(json_extract(s.value,'$.origin')) END,
                '$.origins', CASE WHEN count(*) = 1 THEN json('[]') ELSE json_group_array(json(s.value)) END,
                '$.tokens', CASE WHEN count(json_extract(s.value,'$.tokens.input')) > 0 THEN json_object(
                    'input', sum(json_extract(s.value,'$.tokens.input')), 'output', sum(json_extract(s.value,'$.tokens.output')),
                    'cached', coalesce(sum(json_extract(s.value,'$.tokens.cached')),0), 'cache_write', coalesce(sum(json_extract(s.value,'$.tokens.cache_write')),0)) END,
                '$.money.reported_usd', sum(json_extract(s.value,'$.money.reported_usd')),
                '$.money.spent_reported_usd', sum(json_extract(s.value,'$.money.spent_reported_usd')),
                '$.money.spent_estimated_usd', sum(json_extract(s.value,'$.money.spent_estimated_usd')),
                '$.money.legacy_spent_usd', sum(json_extract(s.value,'$.money.legacy_spent_usd')),
                '$.money.api_equivalent_usd', sum(json_extract(s.value,'$.money.api_equivalent_usd')),
                '$.first_at', min(json_extract(s.value,'$.first_at')), '$.last_at', max(json_extract(s.value,'$.last_at')))
            FROM json_each(u.data,'$.origins') s
            WHERE ifnull(json_extract(s.value,'$.origin'),'unknown') IN (SELECT value FROM json_each(:origins))) END AS data
    FROM usage_observations u WHERE ", of_origins!("u.data"), ")");

/// As observações com uma linha por origem, para a quebra por quem pediu.
pub(super) const OPENED: &str = "(SELECT u.source, u.subject, u.unit, u.part, u.at, u.project, u.agent, u.model, u.preset, u.logical_id, u.session_parent, u.session_root,
        CASE WHEN s.value IS NULL THEN u.data ELSE json_set(json_remove(u.data,'$.origins'), '$.origin', json_extract(s.value,'$.origin'),
            '$.tokens', json_extract(s.value,'$.tokens'), '$.money', json_extract(s.value,'$.money'),
            '$.first_at', json_extract(s.value,'$.first_at'), '$.last_at', json_extract(s.value,'$.last_at')) END AS data
    FROM usage_observations u LEFT JOIN json_each(u.data,'$.origins') s)";

impl UsageObservation {
    /// As partes da linha: a que ela guarda ou, com uma origem só, ela inteira.
    fn shares(&self) -> Vec<OriginShare> {
        if !self.origins.is_empty() {
            return self.origins.clone();
        }
        vec![OriginShare { origin: self.origin, tokens: self.tokens, money: self.money.clone(), first_at: self.first_at, last_at: self.last_at }]
    }

    /// Junta as partes de `other` às desta linha. Chame antes de somar os totais: uma linha sem partes é a própria parte.
    pub(super) fn share_with(&mut self, other: &Self) {
        let mut shares = self.shares();
        for share in other.shares() {
            match shares.iter_mut().find(|s| s.origin == share.origin) {
                Some(same) => {
                    if let Some(tokens) = share.tokens { same.tokens = Some(same.tokens.unwrap_or_default() + tokens); }
                    same.money.add(&share.money);
                    (same.first_at, same.last_at) = (earliest(same.first_at, share.first_at), same.last_at.max(share.last_at));
                }
                None => shares.push(share),
            }
        }
        self.set_shares(shares);
    }

    fn set_shares(&mut self, mut shares: Vec<OriginShare>) {
        if shares.len() == 1 {
            self.origin = shares.pop().and_then(|share| share.origin);
            self.origins = Vec::new();
        } else {
            self.origin = None;
            self.origins = shares;
        }
    }
}

pub(super) fn earliest(a: Option<DateTime<Utc>>, b: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
    match (a, b) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) }
}

/// O dinheiro já gravado na linha, dividido na proporção de `weights`. A última parte fica com o resto: a soma é a da linha.
fn split_money(total: &UsageMoney, weights: &[f64]) -> Vec<UsageMoney> {
    let whole: f64 = weights.iter().sum();
    let mut left = total.clone();
    weights.iter().enumerate().map(|(i, weight)| {
        if i + 1 == weights.len() { return left.clone() }
        let share = if whole > 0.0 { weight / whole } else { 1.0 / weights.len() as f64 };
        let take = |total: Option<f64>, left: &mut Option<f64>| {
            let part = total.map(|total| total * share);
            *left = left.zip(part).map(|(left, part)| left - part);
            part
        };
        UsageMoney {
            reported_usd: take(total.reported_usd, &mut left.reported_usd),
            spent_reported_usd: take(total.spent_reported_usd, &mut left.spent_reported_usd),
            spent_estimated_usd: take(total.spent_estimated_usd, &mut left.spent_estimated_usd),
            legacy_spent_usd: take(total.legacy_spent_usd, &mut left.legacy_spent_usd),
            api_equivalent_usd: take(total.api_equivalent_usd, &mut left.api_equivalent_usd),
            rate: total.rate, subscription: total.subscription,
        }
    }).collect()
}

/// Quem pediu o uso de cada turno de uma tarefa, na ordem dos turnos: a hora e a origem de cada pedido dele. Vazio se a contagem do log não
/// bate com a da tarefa, como em [`crate::turn_context::reconstruct`].
fn asked_by_turn(task: &Task, events: &[TaskEvent]) -> Vec<Vec<(DateTime<Utc>, Option<MessageOrigin>)>> {
    let mut turns: Vec<Vec<_>> = Vec::new();
    let mut opener = None;
    let mut terminal = false;
    for event in events {
        match &event.kind {
            EventKind::UserMessage { origin, .. } if terminal => turns.last_mut().expect("o terminal abriu um turno").push((event.ts, *origin)),
            EventKind::UserMessage { origin, .. } => opener = Some(*origin),
            EventKind::Delivery { .. } | EventKind::Watched { .. } | EventKind::PanelRefused { .. } => opener = Some(Some(MessageOrigin::System)),
            EventKind::Terminal { open } => {
                terminal = *open;
                // Antes da primeira mensagem vista, quem está no terminal é o usuário.
                if *open { turns.push(vec![(event.ts, Some(MessageOrigin::User))]); }
            }
            EventKind::Status { status: TaskStatus::Running, .. } => turns.push(vec![(event.ts, opener.take().unwrap_or(Some(MessageOrigin::System)))]),
            // A mensagem que entrou no meio do turno não abre o seguinte.
            EventKind::Status { status, .. } if status.is_idle() => (opener, terminal) = (None, false),
            _ => {}
        }
    }
    let waiting = task.status == TaskStatus::Queued && turns.len() + 1 == task.turns as usize;
    if turns.len() == task.turns as usize || waiting { turns } else { Vec::new() }
}

fn at(asked: &[(DateTime<Utc>, Option<MessageOrigin>)], row: &UsageObservation) -> Option<MessageOrigin> {
    let used = row.at;
    asked.iter().rev().find(|(ts, _)| used.is_some_and(|used| *ts <= used)).or(asked.first()).and_then(|(_, origin)| *origin)
}

type Row = (i64, String, UsageObservation);

fn rows(conn: &Connection, source: &str, agent: &str, subject: &str) -> anyhow::Result<Vec<Row>> {
    let mut stmt = conn.prepare_cached("SELECT unit, part, data FROM usage_observations WHERE source = ?1 AND agent = ?2 AND subject = ?3")?;
    let rows = stmt.query_map([source, agent, subject], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().filter_map(|(unit, part, data)| Some((unit, part, serde_json::from_str(&data).ok()?))).collect())
}

/// Grava só a origem: o resto da linha fica como está no banco.
fn write_origin(conn: &Connection, source: &str, agent: &str, subject: &str, (unit, part, row): &Row) -> anyhow::Result<usize> {
    let (field, value) = match row.origin {
        Some(origin) => (Some("$.origin"), serde_json::to_string(&origin)?),
        None if row.origins.is_empty() => (None, String::new()),
        None => (Some("$.origins"), serde_json::to_string(&row.origins)?),
    };
    Ok(conn.prepare_cached(
        "UPDATE usage_observations SET data = CASE WHEN ?6 IS NULL THEN json_remove(data,'$.origin','$.origins')
             ELSE json_set(json_remove(data,'$.origin','$.origins'), ?6, json(?7)) END
         WHERE source = ?1 AND agent = ?2 AND subject = ?3 AND unit = ?4 AND part = ?5",
    )?.execute(params![source, agent, subject, unit, part, field, value])?)
}

/// As partes de cada linha de uma sessão, pelas medições do arquivo dela. Devolve só as linhas que mudaram.
fn session_rows(rows: Vec<Row>, samples: &[UsageSample], agent: AgentKind, pricing: &SessionPricing) -> Vec<Row> {
    let mut hours = HashMap::<(i64, Option<&str>), Vec<&UsageSample>>::new();
    for sample in samples {
        hours.entry((hour(sample.at).timestamp_micros(), sample.model.as_deref())).or_default().push(sample);
    }
    // Uma hora e um modelo podem ter mais de uma linha: por plano, provedor ou tarifa.
    let mut counted = HashMap::<(i64, Option<String>), (usize, TokenUsage)>::new();
    for (unit, _, row) in &rows {
        let entry = counted.entry((*unit, row.model.clone())).or_default();
        *entry = (entry.0 + 1, entry.1 + row.tokens.unwrap_or_default());
    }
    rows.into_iter().filter_map(|(unit, part, mut row)| {
        let samples = hours.get(&(unit, row.model.as_deref()))?;
        let mut shares: Vec<(OriginShare, f64)> = Vec::new();
        for sample in samples {
            let tokens = sample.tokens.unwrap_or_default();
            let money = pricing.money(agent, sample.model.as_deref().unwrap_or_default(), sample.tokens, sample.reported_usd, sample.plan.as_deref());
            let weight = money.reported_usd.or(money.api_equivalent_usd).or(money.spent_estimated_usd).or(money.spent_reported_usd);
            let at = match shares.iter().position(|(share, _)| share.origin == sample.origin) {
                Some(at) => at,
                None => { shares.push((OriginShare { origin: sample.origin, ..Default::default() }, 0.0)); shares.len() - 1 }
            };
            let (share, sum) = &mut shares[at];
            share.tokens = Some(share.tokens.unwrap_or_default() + tokens);
            (share.first_at, share.last_at) = (earliest(share.first_at, Some(sample.at)), share.last_at.max(Some(sample.at)));
            *sum += weight.unwrap_or((tokens.input + tokens.output) as f64);
        }
        let before = (row.origin, std::mem::take(&mut row.origins));
        if let [(only, _)] = &shares[..] {
            row.origin = only.origin;
        } else {
            // Com pedidos de mais de um, as partes só valem se somam exatamente o que a linha contou.
            let read = shares.iter().fold(TokenUsage::default(), |sum, (share, _)| sum + share.tokens.unwrap_or_default());
            row.origin = None;
            if counted.get(&(unit, row.model.clone())).is_some_and(|(rows, tokens)| *rows == 1 && *tokens == read) {
                let money = split_money(&row.money, &shares.iter().map(|(_, weight)| *weight).collect::<Vec<_>>());
                row.origins = shares.into_iter().zip(money).map(|((share, _), money)| OriginShare { money, ..share }).collect();
            }
        }
        ((row.origin, &row.origins) != (before.0, &before.1)).then_some((unit, part, row))
    }).collect()
}

impl Store {
    /// Dá origem ao uso de antes dela, uma vez por banco. Cada tarefa e cada sessão é lida fora da trava e gravada numa transação curta.
    /// Interrompido, recomeça na próxima subida: refazer dá no mesmo. Uma tarefa ou sessão com erro fica
    /// de fora, com aviso no log, sem prender as outras nem repetir tudo a cada subida. Devolve quantas linhas ganharam origem.
    pub(crate) fn backfill_usage_origin(&self) -> anyhow::Result<usize> {
        if has_setting(&self.read(), DONE)? { return Ok(0) }
        let written = self.backfill_task_origin()? + self.backfill_session_origin()?;
        self.conn().execute("INSERT OR IGNORE INTO settings (key, data) VALUES (?1, 'true')", [DONE])?;
        Ok(written)
    }

    fn backfill_task_origin(&self) -> anyhow::Result<usize> {
        let ids: Vec<String> = {
            let conn = self.read();
            conn.prepare("SELECT DISTINCT subject FROM usage_observations WHERE source = 'tasks'")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        let mut written = 0;
        for id in ids {
            match self.backfill_one_task(&id) {
                Ok(rows) => written += rows,
                Err(e) => tracing::warn!("o uso da tarefa {id} ficou sem origem: {e:#}"),
            }
        }
        Ok(written)
    }

    fn backfill_one_task(&self, id: &str) -> anyhow::Result<usize> {
        let (agent, rows) = {
            let conn = self.read();
            let tx = conn.unchecked_transaction()?;
            let data: Option<String> = tx.query_row("SELECT data FROM tasks WHERE id = ?1", [id], |r| r.get(0)).optional()?;
            // A tarefa apagada não tem mais log.
            let Some(task) = data.and_then(|data| serde_json::from_str::<Task>(&data).ok()) else { return Ok(0) };
            let events: Vec<TaskEvent> = {
                let mut stmt = tx.prepare_cached("SELECT data FROM events WHERE task_id = ?1 AND json_extract(data,'$.type')
                    IN ('status','terminal','user_message','delivery','watched','panel_refused') ORDER BY seq")?;
                let rows = stmt.query_map([id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
                rows.iter().filter_map(|data| serde_json::from_str(data).ok()).collect()
            };
            let turns = asked_by_turn(&task, &events);
            let agent = task.spec.agent.as_str();
            let rows: Vec<Row> = rows(&tx, "tasks", agent, id)?.into_iter().filter(|(_, _, row)| row.origin.is_none()).filter_map(|(unit, part, mut row)| {
                row.origin = match row.turn {
                    Some(turn) => turns.get(turn.checked_sub(1)? as usize).and_then(|asked| at(asked, &row)),
                    // O total de antes do histórico soma vários turnos: só tem dono se todos têm o mesmo.
                    None => {
                        let covered = tx.query_row("SELECT turn FROM usage_legacy_turns WHERE task_id = ?1", [id], |r| r.get::<_, u32>(0)).optional().ok()?? as usize;
                        let mut all = turns.iter().take(covered).flatten().map(|(_, origin)| *origin);
                        let first = all.next()?;
                        if all.all(|origin| origin == first) { first } else { None }
                    }
                };
                row.origin.is_some().then_some((unit, part, row))
            }).collect();
            (agent, rows)
        };
        if rows.is_empty() { return Ok(0) }
        let mut written = 0;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for row in &rows { written += write_origin(&tx, "tasks", agent, id, row)?; }
        tx.commit()?;
        Ok(written)
    }

    fn backfill_session_origin(&self) -> anyhow::Result<usize> {
        let found: Vec<(String, String, String)> = {
            let conn = self.read();
            conn.prepare("SELECT agent, id, path FROM session_files WHERE skipped = 0")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?
        };
        let pricing = self.history_session_pricing()?;
        let mut written = 0;
        for (name, id, path) in found {
            let Some(agent) = agent_of(&name) else { continue };
            match self.backfill_one_session(agent, &id, Path::new(&path), &pricing) {
                Ok(rows) => written += rows,
                // A CLI apaga as sessões antigas: isso não é um erro.
                Err(e) if e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) => {}
                Err(e) => tracing::warn!("o uso da sessão {id} ({name}) ficou sem origem: {e:#}"),
            }
        }
        Ok(written)
    }

    fn backfill_one_session(&self, agent: AgentKind, id: &str, path: &Path, pricing: &SessionPricing) -> anyhow::Result<usize> {
        // O indexador pode ter contado mais enquanto o arquivo era lido: lê de novo. Depois disso, a sessão que não para fica sem origem.
        for _ in 0..3 {
            let Some(cursor) = self.history_session_cursor(agent, id)? else { break };
            if cursor.offset == 0 { break }
            let Some((samples, last)) = read_counted(path, agent, cursor.offset, cursor.fingerprint.as_deref())? else { break };
            let mut written = 0;
            let mut conn = self.conn();
            let tx = conn.transaction()?;
            if session_cursor(&tx, agent, id)?.is_none_or(|now| now.offset != cursor.offset) { continue }
            for row in session_rows(rows(&tx, "sessions", agent.as_str(), id)?, &samples, agent, pricing) {
                written += write_origin(&tx, "sessions", agent.as_str(), id, &row)?;
            }
            // O próximo trecho continua do último pedido deste.
            tx.execute("UPDATE session_files SET state = json_set(state,'$.origin',json_extract(?4,'$')) WHERE agent = ?1 AND id = ?2 AND offset = ?3",
                params![agent.as_str(), id, i64::try_from(cursor.offset)?, serde_json::to_string(&last)?])?;
            tx.commit()?;
            return Ok(written);
        }
        Ok(0)
    }
}

#[cfg(test)]
mod tests;
