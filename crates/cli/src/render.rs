//! Formatação para terminal. Aqui ficam as peças comuns; cada assunto tem o próprio arquivo em `render/`.

use av_core::{Task, TaskStatus};
use chrono::{DateTime, Local, Utc};
use owo_colors::OwoColorize;
use uuid::Uuid;

mod bots;
mod catalog;
mod diff;
mod events;
mod plugins;
mod tasks;
mod usage;
mod watch;

pub use bots::*;
pub use catalog::*;
pub use diff::*;
pub use events::*;
pub use plugins::*;
pub use tasks::*;
pub use usage::*;
pub use watch::*;

pub fn short(id: Uuid) -> String {
    id.to_string()[..8].to_string()
}

fn status_text(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Queued => "na fila",
        TaskStatus::Running => "rodando",
        TaskStatus::Waiting => "aguardando subtarefas",
        TaskStatus::Blocked => "entrega retida",
        TaskStatus::Review => "para revisar",
        TaskStatus::Completed => "concluída",
        TaskStatus::Failed => "falhou",
        TaskStatus::Cancelled => "cancelada",
    }
}

/// Pinta o texto (já com o espaçamento final) na cor do status.
fn status_paint(s: TaskStatus, text: &str) -> String {
    match s {
        TaskStatus::Queued => text.dimmed().to_string(),
        TaskStatus::Running => text.blue().to_string(),
        TaskStatus::Waiting => text.cyan().to_string(),
        TaskStatus::Blocked => text.yellow().to_string(),
        TaskStatus::Review => text.magenta().to_string(),
        TaskStatus::Completed => text.green().to_string(),
        TaskStatus::Failed => text.red().to_string(),
        TaskStatus::Cancelled => text.yellow().to_string(),
    }
}

fn status_label(s: TaskStatus) -> String {
    status_paint(s, status_text(s))
}

fn elapsed(t: &Task) -> String {
    elapsed_at(t, Utc::now())
}

/// Tempo de execução até `now` (ou até o fim, se a tarefa já terminou).
fn elapsed_at(t: &Task, now: DateTime<Utc>) -> String {
    let Some(start) = t.started_at else {
        return "-".into();
    };
    let end = t.finished_at.unwrap_or(now);
    duration_text((end - start).num_seconds())
}

/// `42s`, `3m07s`, `2h05m`.
fn duration_text(secs: i64) -> String {
    match secs.max(0) {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m{:02}s", s / 60, s % 60),
        s => format!("{}h{:02}m", s / 3600, (s % 3600) / 60),
    }
}

fn one_line(s: &str, max: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        // `max` chega a 0 nas linhas muito fundas do `av watch`: sem `saturating_sub`, panic.
        format!("{}…", flat.chars().take(max.saturating_sub(1)).collect::<String>())
    }
}

#[cfg(test)]
fn strip(s: &str) -> String {
    // Remove sequências ANSI simples (\x1b[...m).
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn local(ts: DateTime<Utc>) -> String {
    ts.with_timezone(&Local).format("%d/%m %H:%M:%S").to_string()
}

/// Aplica `f` só quando há cor (saída num terminal); redirecionada, a saída fica em texto puro.
fn paint(color: bool, text: &str, f: impl Fn(&str) -> String) -> String {
    if color { f(text) } else { text.to_string() }
}

fn cost_text(cost: Option<f64>) -> String {
    cost.map(|c| format!("US$ {c:.4}")).unwrap_or_else(|| "-".into())
}

fn push_line(out: &mut String, line: String) {
    out.push_str(&line);
    out.push('\n');
}

/// Aviso de daemon em outra versão que a da CLI, ou `None` se batem. `daemon` vazio: um daemon anterior
/// à 0.4.1, que ainda não mandava a versão em toda resposta.
pub fn version_warning(daemon: Option<&str>, cli: &str) -> Option<String> {
    let daemon = match daemon {
        Some(v) if v == cli => return None,
        Some(v) => format!("na versão {v}"),
        None => "numa versão anterior".to_string(),
    };
    Some(format!(
        "o daemon está {daemon} e a CLI na {cli}; rode `av daemon restart` (se o daemon for o do app, reabra o app)"
    ))
}

/// `av daemon status`: `health` é a resposta de `GET /api/health` (`None` se o daemon não respondeu).
/// Sem o token mestre ela só traz `ok` e `version`, e as linhas de detalhe somem.
pub fn daemon_status(addr: &str, health: Option<&serde_json::Value>, cli_version: &str) -> String {
    let Some(h) = health else {
        return format!("daemon parado em {addr}\n");
    };
    let version = h["version"].as_str();
    let mut out = format!("daemon no ar em {addr} · versão {}", version.unwrap_or("?"));
    if let Some(secs) = h["uptime_secs"].as_i64() {
        out.push_str(&format!(" · há {}", duration_text(secs)));
    }
    out.push('\n');
    if let Some(tasks) = h.get("tasks").filter(|t| t.is_object()) {
        let n = |key: &str| tasks[key].as_u64().unwrap_or(0);
        out.push_str(&format!("tarefas: {} rodando, {} na fila", n("running"), n("queued")));
        if let Some(t) = h["terminals"].as_u64() {
            out.push_str(&format!(" · terminais: {t}"));
        }
        if let Some(s) = h["services"].as_u64() {
            out.push_str(&format!(" · serviços: {s}"));
        }
        out.push('\n');
    }
    if let Some(warning) = version_warning(version, cli_version) {
        out.push_str(&format!("aviso: {warning}\n"));
    }
    out
}

/// Tabela alinhada por colunas; `true` no cabeçalho alinha a coluna à direita. Linhas sem
/// espaços no fim.
fn table(header: &[(&str, bool)], rows: &[Vec<String>], color: bool) -> String {
    let n = header.len();
    let widths: Vec<usize> = (0..n)
        .map(|i| rows.iter().map(|r| r[i].chars().count()).chain([header[i].0.chars().count()]).max().unwrap_or(0))
        .collect();
    let line = |cells: &[&str]| {
        let mut out = String::new();
        for (i, cell) in cells.iter().enumerate() {
            if i > 0 {
                out.push_str("  ");
            }
            let pad = " ".repeat(widths[i].saturating_sub(cell.chars().count()));
            match (header[i].1, i + 1 == n) {
                (true, _) => out.push_str(&format!("{pad}{cell}")),
                (false, true) => out.push_str(cell),
                (false, false) => out.push_str(&format!("{cell}{pad}")),
            }
        }
        out
    };
    let titles: Vec<&str> = header.iter().map(|(h, _)| *h).collect();
    let mut out = paint(color, line(&titles).trim_end(), |s| s.bold().to_string());
    out.push('\n');
    for row in rows {
        let cells: Vec<&str> = row.iter().map(String::as_str).collect();
        out.push_str(line(&cells).trim_end());
        out.push('\n');
    }
    out
}

/// A distância de `at` até `now`: `agora`, `há 5 min`, `em 2 h`, `há 3 d`.
pub fn relative(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let secs = (at - now).num_seconds();
    let amount = match secs.unsigned_abs() {
        n if n < 60 => return "agora".into(),
        n if n < 3600 => format!("{} min", n / 60),
        n if n < 86_400 => format!("{} h", n / 3600),
        n => format!("{} d", n / 86_400),
    };
    if secs > 0 { format!("em {amount}") } else { format!("há {amount}") }
}

#[cfg(test)]
mod tests;
