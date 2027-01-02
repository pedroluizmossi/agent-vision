//! CSV da página filtrada de histórico, com números ausentes distintos de zero. Coluna nova entra no fim, e assunto novo é
//! outro `kind`: quem lê as de antes pelo nome ou pela posição não muda.

use super::*;
use crate::turn_context::ContextTurn;

const HEADER: [&str; 55] = [
    "kind", "source", "at_utc", "day", "project_id", "project_label", "agent", "provider", "model", "plan", "task_id", "turn", "retry_of",
    "parent_id", "root_id", "session_id", "session_parent", "session_root", "preset_id", "preset_label", "result", "work_item_id", "feature_id",
    "epic_id", "first_at", "last_at", "active_seconds", "tokens_in", "tokens_out", "cache_read", "cache_write", "reported_usd",
    "spent_reported_usd", "spent_estimated_usd", "legacy_spent_usd", "api_equivalent_usd", "rate_input", "rate_output", "rate_cache_read",
    "rate_cache_write", "legacy", "partial",
    "context_start", "context_peak", "context_end", "context_growth", "context_break", "context_window", "context_limit", "context_measures",
    "context_compactions", "context_compacted_from", "context_reconstructed", "context_groups",
    "origin",
];

fn value<T: std::fmt::Display>(value: Option<T>) -> String { value.map(|v| v.to_string()).unwrap_or_default() }
fn at(value: Option<DateTime<Utc>>) -> String { value.map(|v| v.to_rfc3339()).unwrap_or_default() }
/// Rótulos, IDs vindos da CLI e nomes de modelos.
fn label(value: Option<&str>) -> String { crate::export::csv_text(value.unwrap_or_default()) }

/// As colunas do fim que não valem para a linha saem vazias.
fn row(out: &mut String, fields: &[&str], sep: char) {
    let blank = std::iter::repeat_n("", HEADER.len() - fields.len());
    for (i, field) in fields.iter().copied().chain(blank).enumerate() {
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
        row(&mut out, &HEADER, sep);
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
            // Com pedidos de mais de um na mesma hora, todos, separados por espaço: a linha é uma só.
            let origins: Vec<&str> = match &o.origins[..] {
                [] => o.origin.map(MessageOrigin::as_str).into_iter().collect(),
                shares => shares.iter().map(|share| share.origin.map_or("unknown", MessageOrigin::as_str)).collect(),
            };
            let blank = [""; HEADER.len() - 43];
            let origins = origins.join(" ");
            let fields = [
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
            ];
            row(&mut self.out, &[&fields[..], &blank, &[&origins]].concat(), sep);
        }
    pub fn attempt(&mut self, a: &UsageAttempt) {
            let sep = self.sep;
            let day = |at: Option<DateTime<Utc>>| value(at.map(|at| at.with_timezone(&self.tz).date_naive()));
            let date = a.finished_at.or(a.started_at);
            row(&mut self.out, &[
                "attempt", "task", &at(date), &day(date), &value(a.project.id), &label(a.project.label.as_deref()), a.agent.as_str(), "", "", "",
                &a.task_id.to_string(), "", &value(a.retry_of), &value(a.parent_id), &a.logical_id.to_string(), "", "", "", &value(a.preset_id),
                &label(a.preset_label.as_deref()), a.result.as_str(), "", "", "", &at(a.started_at), &at(a.finished_at), "", "", "", "", "",
                "", "", "", "", "", "", "", "", "", "", if a.partial { "true" } else { "false" },
            ], sep);
        }

    /// Um turno com o contexto dele. Os grupos da composição saem num objeto JSON, somados por tipo.
    pub fn context(&mut self, turn: &ContextTurn) {
        let c = &turn.context;
        let day = value(Some(c.at.with_timezone(&self.tz).date_naive()));
        let mut groups = std::collections::BTreeMap::<&str, u64>::new();
        for group in c.groups.iter().flatten() {
            *groups.entry(group.kind.as_str()).or_default() += group.tokens;
        }
        let groups = if c.groups.is_some() { serde_json::json!(groups).to_string() } else { String::new() };
        let mut fields = vec![String::new(); HEADER.len()];
        let mut set = |name: &str, text: String| {
            let at = HEADER.iter().position(|h| *h == name).expect("coluna do cabeçalho");
            fields[at] = text;
        };
        set("kind", "context".into());
        set("source", "task".into());
        set("at_utc", at(Some(c.at)));
        set("day", day);
        set("project_id", value(c.project.id));
        set("project_label", label(c.project.label.as_deref()));
        set("agent", c.agent.as_str().into());
        set("model", label(c.model.as_deref()));
        set("task_id", c.task_id.to_string());
        set("turn", c.turn.to_string());
        set("session_id", label(c.session_id.as_deref()));
        set("preset_id", value(c.preset_id));
        set("context_start", value(c.start));
        set("context_peak", value(c.peak));
        set("context_end", value(c.end));
        set("context_growth", value(turn.growth));
        set("context_break", turn.break_reason.map(|b| b.as_str()).unwrap_or_default().into());
        set("context_window", value(c.window));
        set("context_limit", value(c.limit));
        set("context_measures", value(c.measures));
        set("context_compactions", c.compactions.len().to_string());
        set("context_compacted_from", value(c.compactions.iter().filter_map(|c| c.before).max()));
        set("context_reconstructed", c.reconstructed.to_string());
        set("context_groups", groups);
        set("origin", turn.origin.map(MessageOrigin::as_str).unwrap_or_default().into());
        let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
        row(&mut self.out, &fields, self.sep);
    }
}
