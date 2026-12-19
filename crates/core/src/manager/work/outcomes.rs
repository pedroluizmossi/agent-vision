//! O desfecho das entregas, por execução: o registro que diz se uma tarefa planejada foi aceita de primeira
//! ou voltou, e com qual CLI e modelo. O "sucesso" da saúde do projeto é só "a CLI terminou bem"; aqui fica
//! o que aconteceu com a entrega depois.
//!
//! - **Só registra, não decide.** Nada lê esta tabela para escolher agent, preset ou modelo: ela alimenta a
//!   saúde do projeto ([`crate::health::DeliveryGroup`]), com o tamanho da amostra à vista.
//! - Cada linha copia a CLI e o modelo da execução na hora: apagar a tarefa não apaga o histórico.
//! - Só tarefas planejadas contam; feature e épico não entregam código por si.
//! - Uma falha ao registrar nunca derruba a transição do item: quem chama ignora o erro.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Utc};
use rusqlite::{Connection, params};
use uuid::Uuid;

use super::{WorkItem, WorkKind, db};
use crate::health::DeliveryGroup;
use crate::model::AgentKind;

/// O que aconteceu com o item. `Attempt` é uma execução nova assumindo o item.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Event { Attempt, Delivered, Accepted, Changes, Reopened, CheckPassed, CheckFailed, ReviewApproved, ReviewChanges }

impl Event {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Attempt => "attempt", Self::Delivered => "delivered", Self::Accepted => "accepted",
            Self::Changes => "changes", Self::Reopened => "reopened",
            Self::CheckPassed => "check_passed", Self::CheckFailed => "check_failed",
            Self::ReviewApproved => "review_approved", Self::ReviewChanges => "review_changes",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [Self::Attempt, Self::Delivered, Self::Accepted, Self::Changes, Self::Reopened, Self::CheckPassed, Self::CheckFailed,
            Self::ReviewApproved, Self::ReviewChanges]
            .into_iter().find(|event| event.as_str() == text)
    }
}

/// Uma linha do registro, na ordem em que aconteceu.
pub(crate) struct Row {
    pub item: Uuid,
    pub execution: Option<Uuid>,
    pub event: Event,
    pub at: DateTime<Utc>,
    pub agent: Option<AgentKind>,
    pub model: Option<String>,
    /// No aceite: o que todas as execuções do item consumiram até ali, em dólares.
    pub cost: Option<f64>,
}

/// Registra o evento do item, com a CLI e o modelo da execução responsável agora.
pub(super) fn record_item(conn: &Connection, item: &WorkItem, event: Event) {
    if item.kind != WorkKind::Task { return; }
    let task = item.execution_id.and_then(|id| super::verification::task(conn, id).ok());
    let agent = task.as_ref().map(|t| t.spec.agent.as_str().to_owned());
    let model = task.as_ref().and_then(|t| t.model_used.clone().or_else(|| t.spec.model.clone()));
    // O aceite leva o custo de todas as tentativas do item, não só da que foi aceita.
    let cost = (event == Event::Accepted).then(|| spent(conn, item)).flatten();
    let saved = conn.execute(
        "INSERT INTO work_outcomes(project_id,item_id,execution_id,event,at,agent,model,cost) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![item.project_id.to_string(), item.id.to_string(), item.execution_id.map(|id| id.to_string()),
            event.as_str(), Utc::now().to_rfc3339(), agent, model, cost],
    );
    if let Err(e) = saved { tracing::warn!(item = %item.id, "o desfecho da entrega não foi registrado: {e}"); }
}

/// O consumo (gasto mais equivalente em API) das execuções que já responderam pelo item. `None` sem nenhuma.
fn spent(conn: &Connection, item: &WorkItem) -> Option<f64> {
    let mut stmt = conn.prepare("SELECT execution_id FROM work_executions WHERE item_id=?1").ok()?;
    let ids: Vec<String> = stmt.query_map([item.id.to_string()], |r| r.get(0)).ok()?.flatten().collect();
    let costs: Vec<f64> = ids.iter().filter_map(|id| id.parse().ok())
        .filter_map(|id| super::verification::task(conn, id).ok()).map(|t| t.consumed_usd()).collect();
    (!costs.is_empty()).then(|| costs.iter().sum())
}

/// O mesmo, a partir da execução responsável. Sem item, nada a registrar.
pub(super) fn record(conn: &Connection, execution: Uuid, event: Event) -> anyhow::Result<()> {
    if let Some(item) = db::execution_item_id(conn, execution)?.map(|id| db::get(conn, id)).transpose()?.flatten()
        && item.execution_id == Some(execution)
    {
        record_item(conn, &item, event);
    }
    Ok(())
}

/// O registro inteiro do projeto, do mais antigo para o mais novo.
pub(crate) fn rows(conn: &Connection, project: Uuid) -> anyhow::Result<Vec<Row>> {
    let mut stmt = conn.prepare(
        "SELECT item_id,execution_id,event,at,agent,model,cost FROM work_outcomes WHERE project_id=?1 ORDER BY seq")?;
    let rows = stmt.query_map([project.to_string()], |r| Ok((
        r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?,
        r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, Option<f64>>(6)?,
    )))?;
    let mut out = Vec::new();
    for row in rows {
        let (item, execution, event, at, agent, model, cost) = row?;
        let (Ok(item), Some(event), Ok(at)) = (item.parse(), Event::parse(&event), DateTime::parse_from_rfc3339(&at)) else { continue };
        out.push(Row {
            item, event, at: at.with_timezone(&Utc), model, cost,
            execution: execution.and_then(|id| id.parse().ok()),
            agent: agent.and_then(|name| serde_json::from_value(serde_json::Value::String(name)).ok()),
        });
    }
    Ok(out)
}

#[derive(Default)]
struct ItemState { attempts: u32, returned: bool, accepted: bool, delivered: bool }

/// Agrupa por CLI e modelo o que aconteceu em `[from, to)`. A história anterior do item conta para saber se
/// a entrega foi de primeira, mas só os eventos do período entram nos números. Puro.
pub(crate) fn summarize(rows: &[Row], from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<DeliveryGroup> {
    let mut groups: BTreeMap<(String, Option<String>), DeliveryGroup> = BTreeMap::new();
    let mut items: HashMap<Uuid, ItemState> = HashMap::new();
    let mut checked: HashSet<Uuid> = HashSet::new();
    for row in rows {
        let state = items.entry(row.item).or_default();
        let inside = row.at >= from && row.at < to;
        let mut count = |apply: &dyn Fn(&mut DeliveryGroup)| {
            let Some(agent) = row.agent.filter(|_| inside) else { return };
            let group = groups.entry((agent.as_str().to_owned(), row.model.clone())).or_insert_with(|| DeliveryGroup {
                agent, model: row.model.clone(), delivered: 0, accepted: 0, first_try: 0, returned: 0, checks: 0, checks_first: 0,
                reviews: 0, reviews_approved: 0, accepted_cost: None,
            });
            apply(group);
        };
        match row.event {
            Event::Attempt => state.attempts += 1,
            Event::Delivered => {
                if !state.delivered { count(&|g| g.delivered += 1); }
                state.delivered = true;
            }
            Event::Accepted => {
                // De primeira: uma execução só, nunca devolvida, e é o primeiro aceite do item.
                let first = !state.accepted && !state.returned && state.attempts <= 1;
                count(&|g| {
                    g.accepted += 1;
                    if first { g.first_try += 1; }
                    if let Some(cost) = row.cost { g.accepted_cost = Some(g.accepted_cost.unwrap_or(0.0) + cost); }
                });
                state.accepted = true;
            }
            Event::Changes | Event::Reopened => {
                count(&|g| g.returned += 1);
                state.returned = true;
            }
            Event::ReviewApproved | Event::ReviewChanges => {
                let approved = row.event == Event::ReviewApproved;
                count(&|g| { g.reviews += 1; if approved { g.reviews_approved += 1; } });
            }
            Event::CheckPassed | Event::CheckFailed => {
                // Só a primeira rodada da suíte em cada execução diz se o código saiu certo de primeira.
                if row.execution.is_some_and(|id| checked.insert(id)) {
                    let passed = row.event == Event::CheckPassed;
                    count(&|g| { g.checks += 1; if passed { g.checks_first += 1; } });
                }
            }
        }
    }
    let mut out: Vec<_> = groups.into_values().collect();
    out.sort_by(|a, b| b.delivered.cmp(&a.delivered).then(b.accepted.cmp(&a.accepted)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(item: u128, execution: u128, event: Event, hour: u32, agent: &str) -> Row {
        Row {
            item: Uuid::from_u128(item), execution: Some(Uuid::from_u128(execution)), event,
            at: format!("2026-12-10T{hour:02}:00:00Z").parse().unwrap(),
            agent: serde_json::from_value(serde_json::json!(agent)).ok(), model: Some("m".into()),
            cost: (event == Event::Accepted).then_some(1.5),
        }
    }

    #[test]
    fn de_primeira_exige_uma_execucao_e_nenhuma_devolucao() {
        use Event::*;
        let rows = [
            // Item 1: aceito de primeira, com a suíte passando na primeira rodada.
            row(1, 10, Attempt, 1, "codex"), row(1, 10, CheckPassed, 2, "codex"),
            row(1, 10, Delivered, 2, "codex"), row(1, 10, Accepted, 3, "codex"),
            // Item 2: devolvido uma vez e aceito depois; a suíte falhou antes de passar.
            row(2, 20, Attempt, 1, "codex"), row(2, 20, CheckFailed, 2, "codex"), row(2, 20, CheckPassed, 3, "codex"),
            row(2, 20, Delivered, 3, "codex"), row(2, 20, ReviewChanges, 4, "codex"), row(2, 20, Changes, 4, "codex"),
            row(2, 20, ReviewApproved, 5, "codex"),
            row(2, 20, Delivered, 5, "codex"), row(2, 20, Accepted, 6, "codex"),
            // Item 3: a primeira execução não entregou; outra CLI assumiu e foi aceita.
            row(3, 30, Attempt, 1, "codex"), row(3, 31, Attempt, 2, "claude_code"),
            row(3, 31, Delivered, 3, "claude_code"), row(3, 31, Accepted, 4, "claude_code"),
        ];
        let all = summarize(&rows, "2026-12-10T00:00:00Z".parse().unwrap(), "2026-12-11T00:00:00Z".parse().unwrap());
        let of = |agent: &str| all.iter().find(|g| g.agent.as_str() == agent).unwrap();
        let codex = of("codex");
        assert_eq!((codex.delivered, codex.accepted, codex.first_try, codex.returned), (2, 2, 1, 1));
        assert_eq!((codex.checks, codex.checks_first), (2, 1));
        assert_eq!((codex.reviews, codex.reviews_approved, codex.accepted_cost), (2, 1, Some(3.0)));
        let claude = of("claude_code");
        assert_eq!((claude.delivered, claude.accepted, claude.first_try), (1, 1, 0));

        // Fora do período nada entra, mas a história anterior ainda conta: o aceite das 6h não é de primeira.
        let late = summarize(&rows, "2026-12-10T06:00:00Z".parse().unwrap(), "2026-12-11T00:00:00Z".parse().unwrap());
        assert_eq!(late.len(), 1);
        assert_eq!((late[0].delivered, late[0].accepted, late[0].first_try, late[0].checks), (0, 1, 0, 0));
    }
}
