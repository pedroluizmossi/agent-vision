//! `av bot` e `av schedule`.

use av_core::Task;
use chrono::{DateTime, Local, Utc};
use owo_colors::OwoColorize;

use super::{cost_text, one_line, paint, relative, short, status_text, table};

/// `av bot ls`: nome, estado, execuções rodando, a última execução e o próximo agendamento.
pub fn bots_text(bots: &[av_core::bots::BotSummary], now: DateTime<Utc>, color: bool) -> String {
    if bots.is_empty() {
        let empty = "nenhum bot (crie um pelo app, em Bots)";
        return format!("{}\n", paint(color, empty, |s| s.dimmed().to_string()));
    }
    let when = |at: Option<DateTime<Utc>>| at.map_or_else(|| "-".to_owned(), |at| relative(at, now));
    let rows: Vec<Vec<String>> = bots
        .iter()
        .map(|s| {
            vec![
                s.bot.name.clone(),
                if s.bot.paused { "pausado" } else { "ativo" }.to_owned(),
                s.running.to_string(),
                when(s.last_run),
                when(s.next_schedule),
                short(s.bot.id),
            ]
        })
        .collect();
    table(
        &[
            ("NOME", false),
            ("ESTADO", false),
            ("RODANDO", true),
            ("ÚLTIMA", false),
            ("PRÓXIMA AGENDA", false),
            ("ID", false),
        ],
        &rows,
        color,
    )
}

/// De onde veio a execução de um bot (`meta` `bot.source`).
fn bot_source_text(task: &Task) -> String {
    match task.meta.get("bot.source").map(String::as_str) {
        Some("manual") => "pedido".into(),
        Some("schedule") => "agenda".into(),
        Some("pull_opened") => "PR aberto".into(),
        Some("pull_updated") => "commit no PR".into(),
        Some("pull_merged") => "PR mesclado".into(),
        Some("task_failed") => "tarefa que falhou".into(),
        Some("work_item_added") => "item novo".into(),
        Some("plugin_event") => "evento de plugin".into(),
        Some(other) => other.into(),
        None => "-".into(),
    }
}

/// O título da tarefa, ou o começo do pedido.
fn task_title(task: &Task, max: usize) -> String {
    one_line(task.title.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or(&task.spec.prompt), max)
}

/// `av bot runs`: as execuções do bot, com estado, origem, quando, custo e título.
pub fn bot_runs_text(tasks: &[Task], now: DateTime<Utc>, color: bool) -> String {
    if tasks.is_empty() {
        let empty = "o bot ainda não rodou (peça com `av bot run`)";
        return format!("{}\n", paint(color, empty, |s| s.dimmed().to_string()));
    }
    let rows: Vec<Vec<String>> = tasks
        .iter()
        .map(|t| {
            vec![
                short(t.id),
                status_text(t.status).to_owned(),
                bot_source_text(t),
                relative(t.created_at, now),
                cost_text(t.cost_usd),
                task_title(t, 70),
            ]
        })
        .collect();
    table(
        &[("ID", false), ("STATUS", false), ("ORIGEM", false), ("QUANDO", false), ("CUSTO", true), ("TÍTULO", false)],
        &rows,
        color,
    )
}

/// A linha de uma execução que acabou de abrir (`av bot run`, `av schedule run`).
pub fn run_opened(task: &Task, color: bool) -> String {
    let id = short(task.id);
    format!(
        "{} {}  {}  ({})",
        paint(color, "●", |s| s.blue().to_string()),
        paint(color, &id, |s| s.bold().to_string()),
        task_title(task, 80),
        status_text(task.status)
    )
}

/// A execução de workflow, em uma linha: `● 1a2b3c4d  Revisar módulo  (rodando)`.
pub fn workflow_opened(run: &av_core::workflows::WorkflowRun, color: bool) -> String {
    use av_core::workflows::WorkflowRunStatus;
    let status = match run.status {
        WorkflowRunStatus::Running => "rodando",
        WorkflowRunStatus::WaitingHuman => "espera você no app",
        WorkflowRunStatus::Succeeded => "terminou",
        WorkflowRunStatus::Failed => "falhou",
        WorkflowRunStatus::Cancelled => "cancelada",
    };
    let why = run.error.as_deref().map(|e| format!(": {e}")).unwrap_or_default();
    format!(
        "{} {}  workflow {}  ({status}{why})",
        paint(color, "●", |s| s.blue().to_string()),
        paint(color, &short(run.id), |s| s.bold().to_string()),
        run.label()
    )
}

/// A recorrência em frase: `todo dia às 09:00`, `dias úteis às 09:00`, `a cada 30 min`...
pub fn recurrence_text(r: &av_core::schedules::Recurrence) -> String {
    use av_core::schedules::Recurrence;
    const DAYS: [&str; 7] = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];
    match r {
        Recurrence::Once { at } => format!("uma vez, {}", at.with_timezone(&Local).format("%d/%m/%Y %H:%M")),
        Recurrence::Interval { minutes } => match minutes {
            m if m % (24 * 60) == 0 => format!("a cada {} d", m / (24 * 60)),
            m if m % 60 == 0 => format!("a cada {} h", m / 60),
            m => format!("a cada {m} min"),
        },
        Recurrence::Daily { time, weekdays } => {
            let mut days = weekdays.clone();
            days.sort_unstable();
            days.dedup();
            let when = match days.as_slice() {
                [] | [1, 2, 3, 4, 5, 6, 7] => "todo dia".to_owned(),
                [1, 2, 3, 4, 5] => "dias úteis".to_owned(),
                [6, 7] => "fins de semana".to_owned(),
                list => list
                    .iter()
                    .filter_map(|d| DAYS.get(usize::from(*d).wrapping_sub(1)))
                    .copied()
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            format!("{when} às {time}")
        }
        Recurrence::Monthly { day, time } => format!("todo dia {day} às {time}"),
    }
}

/// `av schedule ls`: nome, estado, recorrência, a próxima, o alvo e a última; os erros da última vez vão embaixo.
pub fn schedules_text(
    schedules: &[av_core::schedules::Schedule],
    bots: &[av_core::bots::Bot],
    projects: &[av_core::Project],
    now: DateTime<Utc>,
    color: bool,
) -> String {
    use av_core::schedules::ScheduleTarget;
    if schedules.is_empty() {
        let empty = "nenhum agendamento (crie um pelo app, em Agendamentos)";
        return format!("{}\n", paint(color, empty, |s| s.dimmed().to_string()));
    }
    let when = |at: Option<DateTime<Utc>>| at.map_or_else(|| "-".to_owned(), |at| relative(at, now));
    let rows: Vec<Vec<String>> = schedules
        .iter()
        .map(|s| {
            let target = match &s.target {
                ScheduleTarget::Bot { bot_id, .. } => {
                    let name = bots.iter().find(|b| b.id == *bot_id).map_or("(apagado)", |b| b.name.as_str());
                    format!("bot {name}")
                }
                ScheduleTarget::Task { project_id, .. } => {
                    let name = projects.iter().find(|p| p.id == *project_id).map_or("(apagado)", |p| p.name.as_str());
                    format!("tarefa em {name}")
                }
                ScheduleTarget::Workflow { project_id, workflow, .. } => {
                    let name = projects.iter().find(|p| p.id == *project_id).map_or("(apagado)", |p| p.name.as_str());
                    format!("workflow {workflow} em {name}")
                }
            };
            let last = match (s.last_run, &s.last_error) {
                (Some(at), Some(_)) => format!("{} (!)", relative(at, now)),
                (at, _) => when(at),
            };
            vec![
                s.name.clone(),
                if s.enabled { "ligado" } else { "desligado" }.to_owned(),
                recurrence_text(&s.recurrence),
                when(s.next_run.filter(|_| s.enabled)),
                target,
                last,
                short(s.id),
            ]
        })
        .collect();
    let mut out = table(
        &[
            ("NOME", false),
            ("ESTADO", false),
            ("QUANDO", false),
            ("PRÓXIMA", false),
            ("ALVO", false),
            ("ÚLTIMA", false),
            ("ID", false),
        ],
        &rows,
        color,
    );
    for s in schedules {
        if let Some(error) = &s.last_error {
            let line = format!("(!) {}: {}", s.name, one_line(error, 200));
            out.push_str(&paint(color, &line, |s| s.yellow().to_string()));
            out.push('\n');
        }
    }
    out
}

/// Depois de `av schedule on|off`.
pub fn schedule_toggled(s: &av_core::schedules::Schedule, now: DateTime<Utc>) -> String {
    match (s.enabled, s.next_run) {
        (true, Some(next)) => format!("{} ligado; a próxima execução é {}", s.name, relative(next, now)),
        (true, None) => format!("{} ligado, sem próxima execução", s.name),
        (false, _) => format!("{} desligado", s.name),
    }
}
