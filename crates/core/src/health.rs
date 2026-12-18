//! Saúde de um projeto (`GET /api/projects/{id}/health`): o período pedido e o anterior, de mesmo tamanho.
//!
//! Puro: o `Manager` busca as linhas do uso e as tarefas do período inteiro. Tarefas e custo vêm do uso
//! durável (que sobrevive a apagar a tarefa); sucesso, duração e falhas, das tarefas gravadas.

use std::collections::{BTreeMap, HashMap};

use chrono::{Days, NaiveDate, TimeDelta};
use serde::{Deserialize, Serialize};

use crate::model::{AgentKind, Task, TaskStatus, UsageRow};

const RECENT_FAILURES: usize = 5;

/// O custo que conta: só o gasto ou o gasto mais o equivalente em API (o padrão).
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum HealthCost { #[default] Equivalent, Spent }

impl HealthCost {
    fn of(self, spent: f64, api: f64) -> f64 {
        match self { Self::Equivalent => spent + api, Self::Spent => spent }
    }
}

/// Números de um período. `null` quando não há base para calcular (sem tarefas terminadas, por exemplo).
#[derive(Clone, Debug, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct HealthNumbers {
    pub tasks: u64,
    /// Concluídas ÷ terminadas (0 a 1).
    pub success: Option<f64>,
    pub cost: f64,
    /// Custo das concluídas ÷ quantidade de concluídas.
    pub avg_cost: Option<f64>,
    /// Duração mediana, em segundos, das tarefas terminadas.
    pub median_duration: Option<f64>,
}

#[derive(Clone, Debug, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct HealthGroup {
    pub agent: AgentKind,
    pub model: Option<String>,
    pub tasks: u64,
    pub success: Option<f64>,
    pub cost: f64,
    pub median_duration: Option<f64>,
}

#[derive(Clone, Debug, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct HealthDay {
    /// Dia no fuso pedido, `AAAA-MM-DD`.
    pub day: String,
    pub cost: f64,
}

#[derive(Clone, Debug, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProjectHealth {
    pub current: HealthNumbers,
    pub previous: HealthNumbers,
    pub groups: Vec<HealthGroup>,
    /// Custo por dia do período atual, do mais antigo para hoje.
    pub days: Vec<HealthDay>,
    /// As falhas mais recentes do período atual, da mais nova para a mais antiga.
    pub failures: Vec<Task>,
    /// O desfecho das entregas de tarefas planejadas no período atual, por CLI e modelo.
    pub deliveries: Vec<DeliveryGroup>,
}

/// O que aconteceu com as entregas de uma CLI e modelo, depois de a execução terminar. É registro, não
/// recomendação: com poucas entregas, a diferença entre dois grupos não quer dizer nada.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct DeliveryGroup {
    pub agent: AgentKind,
    pub model: Option<String>,
    /// Tarefas planejadas que tiveram a primeira entrega declarada no período.
    pub delivered: u64,
    pub accepted: u64,
    /// Aceitas com uma execução só e sem nenhuma devolução antes.
    pub first_try: u64,
    /// Devoluções: pedido de ajuste, devolução da coordenadora ou reabertura.
    pub returned: u64,
    /// Execuções em que a suíte do projeto rodou, e em quantas passou na primeira rodada.
    pub checks: u64,
    pub checks_first: u64,
    /// Revisões que deram veredito sobre a entrega, e quantas aprovaram sem ressalvas.
    pub reviews: u64,
    pub reviews_approved: u64,
    /// O consumo das entregas aceitas, somando as tentativas descartadas de cada item. `null` sem custo medido.
    pub accepted_cost: Option<f64>,
}

#[derive(Default)]
struct Totals {
    tasks: u64,
    cost: f64,
    completed: u64,
    terminal: u64,
    completed_cost: f64,
    durations: Vec<f64>,
}

impl Totals {
    fn add_row(&mut self, row: &UsageRow, mode: HealthCost) {
        self.tasks += row.tasks;
        self.cost += mode.of(row.cost_usd, row.api_equivalent_usd);
    }

    fn add_task(&mut self, task: &Task, mode: HealthCost) {
        if !task.status.is_settled() { return; }
        self.terminal += 1;
        if task.status.succeeded() {
            self.completed += 1;
            self.completed_cost += mode.of(task.cost_usd.unwrap_or(0.0), task.api_equivalent_usd.unwrap_or(0.0));
        }
        if let (Some(start), Some(end)) = (task.started_at, task.finished_at) {
            self.durations.push(((end - start).num_milliseconds() as f64 / 1000.0).max(0.0));
        }
    }

    fn success(&self) -> Option<f64> {
        (self.terminal > 0).then(|| self.completed as f64 / self.terminal as f64)
    }

    fn numbers(self) -> HealthNumbers {
        HealthNumbers {
            tasks: self.tasks,
            success: self.success(),
            cost: self.cost,
            avg_cost: (self.completed > 0).then(|| self.completed_cost / self.completed as f64),
            median_duration: median(self.durations),
        }
    }
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    match values.len() {
        0 => None,
        n if n % 2 == 1 => Some(values[mid]),
        _ => Some((values[mid - 1] + values[mid]) / 2.0),
    }
}

/// `rows` e `tasks` já são só do projeto; o que cai fora dos dois períodos é ignorado. `tz` em minutos.
pub fn summarize(rows: &[UsageRow], tasks: Vec<Task>, days: u32, today: NaiveDate, tz: i32, mode: HealthCost) -> ProjectHealth {
    let size = u64::from(days.max(1));
    let first = today - Days::new(size - 1);
    let before = first - Days::new(size);
    let (mut current, mut previous) = (Totals::default(), Totals::default());
    let mut groups: HashMap<(AgentKind, Option<String>), Totals> = HashMap::new();
    let mut costs: BTreeMap<NaiveDate, f64> = first.iter_days().take(size as usize).map(|day| (day, 0.0)).collect();
    for row in rows {
        let Ok(day) = row.day.parse::<NaiveDate>() else { continue };
        if let Some(cost) = costs.get_mut(&day) {
            *cost += mode.of(row.cost_usd, row.api_equivalent_usd);
            current.add_row(row, mode);
            if let Some(agent) = row.agent {
                groups.entry((agent, row.model.clone())).or_default().add_row(row, mode);
            }
        } else if (before..first).contains(&day) {
            previous.add_row(row, mode);
        }
    }
    let mut failures = Vec::new();
    for task in tasks {
        let day = (task.created_at + TimeDelta::minutes(tz.into())).date_naive();
        if (first..=today).contains(&day) {
            current.add_task(&task, mode);
            // O modelo que rodou, como nas linhas de uso: o pedido pode ser vazio (padrão da CLI) ou um apelido.
            let model = task.model_used.clone().or_else(|| task.spec.model.clone()).filter(|m| !m.is_empty());
            groups.entry((task.spec.agent, model)).or_default().add_task(&task, mode);
            if task.status == TaskStatus::Failed { failures.push(task); }
        } else if (before..first).contains(&day) {
            previous.add_task(&task, mode);
        }
    }
    failures.sort_by_key(|task| std::cmp::Reverse(task.finished_at.unwrap_or(task.created_at)));
    failures.truncate(RECENT_FAILURES);
    let mut groups: Vec<_> = groups.into_iter().map(|((agent, model), t)| HealthGroup {
        agent, model,
        // Tarefas que o uso ainda não contou entram pelo menos uma vez.
        tasks: t.tasks.max(t.terminal),
        success: t.success(),
        cost: t.cost,
        median_duration: median(t.durations),
    }).collect();
    groups.sort_by(|a, b| a.agent.as_str().cmp(b.agent.as_str()).then_with(|| a.model.cmp(&b.model)));
    ProjectHealth {
        current: current.numbers(),
        previous: previous.numbers(),
        groups,
        days: costs.into_iter().map(|(day, cost)| HealthDay { day: day.to_string(), cost }).collect(),
        failures,
        // Quem preenche é o `Manager`, com o registro de desfechos do projeto.
        deliveries: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(day: &str, cost: f64) -> UsageRow {
        serde_json::from_value(json!({ "day": day, "agent": "claude_code", "model": "opus", "cwd": "/p", "tasks": 1,
            "failed": 0, "cost_usd": cost, "duration_s": 60.0, "api_equivalent_usd": 10.0 })).unwrap()
    }

    fn task(created: &str, status: &str, seconds: Option<i64>) -> Task {
        let at: chrono::DateTime<chrono::Utc> = created.parse().unwrap();
        serde_json::from_value(json!({ "id": uuid::Uuid::new_v4(), "agent": "claude_code", "prompt": "p", "cwd": "/p",
            "model": "opus", "autonomy": "edit", "status": status, "created_at": at, "started_at": seconds.map(|_| at),
            "finished_at": seconds.map(|s| at + TimeDelta::seconds(s)), "cost_usd": 2.0 })).unwrap()
    }

    fn today() -> NaiveDate { "2026-11-24".parse().unwrap() }

    #[test]
    fn separa_os_periodos_e_conta_so_o_que_terminou() {
        let rows = [row("2026-11-24", 2.0), row("2026-11-18", 1.0), row("2026-11-17", 4.0), row("2026-11-11", 8.0), row("2026-11-10", 100.0)];
        let tasks = vec![
            task("2026-11-24T12:00:00Z", "completed", Some(60)),
            task("2026-11-23T12:00:00Z", "completed", Some(120)),
            task("2026-11-22T12:00:00Z", "failed", Some(30)),
            task("2026-11-22T12:00:00Z", "cancelled", None),
            task("2026-11-21T12:00:00Z", "running", None),
            task("2026-11-15T12:00:00Z", "failed", Some(20)),
        ];
        let health = summarize(&rows, tasks, 7, today(), 0, HealthCost::Spent);
        assert_eq!(health.current, HealthNumbers { tasks: 2, success: Some(0.5), cost: 3.0, avg_cost: Some(2.0), median_duration: Some(60.0) });
        assert_eq!(health.previous, HealthNumbers { tasks: 2, success: Some(0.0), cost: 12.0, avg_cost: None, median_duration: Some(20.0) });
        assert_eq!((health.days.len(), health.days[0].cost, health.days[6].cost), (7, 1.0, 2.0));
        assert_eq!((health.groups.len(), health.groups[0].tasks, health.failures.len()), (1, 4, 1));
        assert_eq!(summarize(&rows, vec![], 7, today(), 0, HealthCost::Equivalent).current.cost, 23.0);
    }

    #[test]
    fn dia_segue_o_fuso_e_falhas_vem_da_mais_nova() {
        // 01h UTC do dia 25 ainda é dia 24 em UTC-3; 01h UTC do dia 24 é dia 23.
        let tasks = vec![task("2026-11-24T01:00:00Z", "failed", Some(1)), task("2026-11-25T01:00:00Z", "failed", Some(1))];
        let health = summarize(&[], tasks, 1, today(), -180, HealthCost::Spent);
        assert_eq!(health.failures.len(), 1);
        let many = (18..25).map(|d| task(&format!("2026-11-{d}T12:00:00Z"), "failed", Some(1))).collect();
        let health = summarize(&[], many, 7, today(), 0, HealthCost::Spent);
        assert_eq!((health.failures.len(), health.failures[0].created_at.date_naive()), (5, today()));
    }
}
