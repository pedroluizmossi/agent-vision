//! CSV da página filtrada de histórico, com números ausentes distintos de zero.

use super::*;

const HEADER: [&str; 42] = [
    "kind", "source", "at_utc", "day", "project_id", "project_label", "agent", "provider", "model", "plan", "task_id", "turn", "retry_of",
    "parent_id", "root_id", "session_id", "session_parent", "session_root", "preset_id", "preset_label", "result", "work_item_id", "feature_id",
    "epic_id", "first_at", "last_at", "active_seconds", "tokens_in", "tokens_out", "cache_read", "cache_write", "reported_usd",
    "spent_reported_usd", "spent_estimated_usd", "legacy_spent_usd", "api_equivalent_usd", "rate_input", "rate_output", "rate_cache_read",
    "rate_cache_write", "legacy", "partial",
];

fn value<T: std::fmt::Display>(value: Option<T>) -> String { value.map(|v| v.to_string()).unwrap_or_default() }
fn at(value: Option<DateTime<Utc>>) -> String { value.map(|v| v.to_rfc3339()).unwrap_or_default() }
fn label(value: Option<&str>) -> String {
    let value = value.unwrap_or_default();
    // Planilhas não devem interpretar rótulos, IDs vindos da CLI ou nomes de modelos como fórmulas.
    if value.trim_start_matches(' ').starts_with(['=', '+', '-', '@', '\t', '\r', '\n']) { format!("'{value}") } else { value.to_owned() }
}

fn row(out: &mut String, fields: [&str; HEADER.len()], sep: char) {
    for (i, field) in fields.into_iter().enumerate() {
        if i > 0 { out.push(sep); }
        if field.contains([sep, '"', '\r', '\n']) {
            out.push('"');
            for c in field.chars() {
                if c == '"' { out.push('"'); }
                out.push(c);
            }
            out.push('"');
        } else {
            out.push_str(field);
        }
    }
    out.push_str("\r\n");
}

pub(super) struct Csv {
    pub out: String,
    sep: char,
    tz: chrono::FixedOffset,
}

impl Csv {
    pub fn new(tz_offset: i32, sep: char) -> Self {
        let mut out = String::new();
        row(&mut out, HEADER, sep);
        let tz = chrono::FixedOffset::east_opt(tz_offset.clamp(-840, 840) * 60).expect("fuso limitado");
        Self { out, sep, tz }
    }

    pub fn observation(&mut self, o: &UsageObservation) {
        let sep = self.sep;
        let day = |at: Option<DateTime<Utc>>| value(at.map(|at| at.with_timezone(&self.tz).date_naive()));
        let number = |value: Option<f64>| {
            let value = value.map(|v| v.to_string()).unwrap_or_default();
            if sep == ';' { value.replace('.', ",") } else { value }
        };
            let source = if o.source == UsageSource::Task { "task" } else { "session" };
            let rate = o.money.rate;
            row(&mut self.out, [
                "observation", source, &at(o.at), &day(o.at), &value(o.project.id), &label(o.project.label.as_deref()),
                o.agent.as_str(), &label(o.provider.as_deref()), &label(o.model.as_deref()), &label(o.plan.as_deref()),
                &value(o.task_id), &value(o.turn), &value(o.retry_of), &value(o.parent_id), &value(o.root_id), &label(o.session_id.as_deref()),
                &label(o.session_parent.as_deref()), &label(o.session_root.as_deref()), &value(o.preset_id), &label(o.preset_label.as_deref()),
                o.result.map(TaskStatus::as_str).unwrap_or_default(), &value(o.attribution.work_item_id), &value(o.attribution.feature_id),
                &value(o.attribution.epic_id), &at(o.first_at), &at(o.last_at), &number(o.active_seconds), &value(o.tokens.map(|t| t.input)),
                &value(o.tokens.map(|t| t.output)), &value(o.tokens.map(|t| t.cached)), &value(o.tokens.map(|t| t.cache_write)),
                &number(o.money.reported_usd), &number(o.money.spent_reported_usd), &number(o.money.spent_estimated_usd),
                &number(o.money.legacy_spent_usd), &number(o.money.api_equivalent_usd), &number(rate.map(|r| r.input)), &number(rate.map(|r| r.output)),
                &number(rate.and_then(|r| r.cached)), &number(rate.and_then(|r| r.cache_write)), if o.legacy { "true" } else { "false" },
                if o.partial { "true" } else { "false" },
            ], sep);
        }
    pub fn attempt(&mut self, a: &UsageAttempt) {
            let sep = self.sep;
            let day = |at: Option<DateTime<Utc>>| value(at.map(|at| at.with_timezone(&self.tz).date_naive()));
            let date = a.finished_at.or(a.started_at);
            row(&mut self.out, [
                "attempt", "task", &at(date), &day(date), &value(a.project.id), &label(a.project.label.as_deref()), a.agent.as_str(), "", "", "",
                &a.task_id.to_string(), "", &value(a.retry_of), &value(a.parent_id), &a.logical_id.to_string(), "", "", "", &value(a.preset_id),
                &label(a.preset_label.as_deref()), a.result.as_str(), "", "", "", &at(a.started_at), &at(a.finished_at), "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", if a.partial { "true" } else { "false" },
            ], sep);
        }
}
