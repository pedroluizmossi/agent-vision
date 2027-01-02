//! Formatação para terminal. Aqui ficam as peças comuns; cada assunto tem o próprio arquivo em `render/`.

use av_core::{Task, TaskStatus};
use chrono::{DateTime, Local, Utc};
use owo_colors::OwoColorize;
use uuid::Uuid;

/// `println!` do que é para pessoas: sem terminal, ou com `NO_COLOR`, sai sem as cores ([`out`]).
macro_rules! outln {
    ($($arg:tt)*) => { $crate::render::out(&format!($($arg)*)) };
}

mod bots;
mod catalog;
mod diff;
mod events;
mod logs;
mod plugins;
mod problems;
mod tasks;
mod usage;
mod watch;
mod workflows;

pub use bots::*;
pub use catalog::*;
pub use diff::*;
pub use events::*;
pub use logs::*;
pub use plugins::*;
pub use problems::*;
pub use tasks::*;
pub use usage::*;
pub use watch::*;
pub use workflows::*;

pub fn short(id: Uuid) -> String {
    id.to_string()[..8].to_string()
}

pub fn status_text(s: TaskStatus) -> &'static str {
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

/// O texto numa linha, em até `max` colunas do terminal.
fn one_line(s: &str, max: usize) -> String {
    let flat = strip(s).split_whitespace().collect::<Vec<_>>().join(" ");
    if width(&flat) <= max {
        return flat;
    }
    // `max` chega a 0 nas linhas muito fundas do `av watch`: sem `saturating_sub`, panic.
    let room = max.saturating_sub(1);
    let mut used = 0;
    let cut: String = flat
        .chars()
        .take_while(|c| {
            used += char_width(*c);
            used <= room
        })
        .collect();
    format!("{cut}…")
}

/// Quantas colunas o caractere ocupa no terminal: 2 nos asiáticos e nos emojis, 0 nos que só modificam o anterior.
fn char_width(c: char) -> usize {
    match u32::from(c) {
        0x300..=0x36F | 0x200B..=0x200D | 0xFE00..=0xFE0F => 0,
        0x1100..=0x115F
        | 0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE | 0x2614..=0x2615 | 0x2648..=0x2653
        | 0x267F | 0x2693 | 0x26A1 | 0x26AA..=0x26AB | 0x26BD..=0x26BE | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA
        | 0x26F2..=0x26F3 | 0x26F5 | 0x26FA | 0x26FD | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E
        | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27B0 | 0x27BF | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55
        | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0xA4CF | 0xA960..=0xA97F | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F | 0x1F680..=0x1F6FF | 0x1F900..=0x1FAFF | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}

fn width(s: &str) -> usize {
    s.chars().map(char_width).sum()
}

/// O texto com espaços até `columns` colunas.
fn pad(s: &str, columns: usize) -> String {
    format!("{s}{}", " ".repeat(columns.saturating_sub(width(s))))
}

/// O texto sem as sequências de terminal (`ESC [ ...`, `ESC ] ...`) e sem os controles, menos a quebra de linha e o tab: a
/// saída de uma ferramenta não pode limpar a tela nem trocar o título de quem lê o log.
fn strip(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next_if(|c| matches!(c, ' '..='~')) {
                Some('[') => {
                    while chars.next_if(|c| matches!(c, ' '..='?')).is_some() {}
                    chars.next_if(|c| matches!(c, '@'..='~'));
                }
                // Título, link e parecidos: até o BEL ou o `ESC \`, sem passar da linha.
                Some(']' | 'P' | 'X' | '^' | '_') => {
                    while chars.next_if(|c| !matches!(c, '\x07' | '\x1b' | '\n')).is_some() {}
                    if chars.next_if_eq(&'\x1b').is_some() {
                        chars.next_if_eq(&'\\');
                    }
                }
                Some(' '..='/') => {
                    while chars.next_if(|c| matches!(c, ' '..='/')).is_some() {}
                    chars.next_if(|c| matches!(c, '0'..='~'));
                }
                _ => {}
            },
            '\n' | '\t' => out.push(c),
            // A barra de progresso volta ao começo da linha: as partes não podem grudar.
            '\r' => {
                if chars.peek().is_some_and(|next| *next != '\n') {
                    out.push(' ');
                }
            }
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Cores só num terminal, e nunca com `NO_COLOR` (<https://no-color.org>): `av diff > x.patch` sai em texto puro.
pub fn color() -> bool {
    std::io::IsTerminal::is_terminal(&std::io::stdout()) && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
}

/// Imprime um texto já pintado, sem as cores quando não há onde mostrá-las.
pub fn out(text: &str) {
    if color() {
        println!("{text}");
    } else {
        println!("{}", strip(text));
    }
}

fn local(ts: DateTime<Utc>) -> String {
    local_at(ts, Utc::now())
}

/// Data e hora locais, com o ano só quando não é o de `now`.
fn local_at(ts: DateTime<Utc>, now: DateTime<Utc>) -> String {
    use chrono::Datelike;
    let (ts, now) = (ts.with_timezone(&Local), now.with_timezone(&Local));
    let format = if ts.year() == now.year() { "%d/%m %H:%M:%S" } else { "%d/%m/%Y %H:%M:%S" };
    ts.format(format).to_string()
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
        "o daemon está {daemon} e a CLI na {cli}; rode `av daemon restart` (se ele roda dentro do app, reabra o app)"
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
        .map(|i| rows.iter().map(|r| width(&r[i])).chain([width(header[i].0)]).max().unwrap_or(0))
        .collect();
    let line = |cells: &[&str]| {
        let mut out = String::new();
        for (i, cell) in cells.iter().enumerate() {
            if i > 0 {
                out.push_str("  ");
            }
            let pad = " ".repeat(widths[i].saturating_sub(width(cell)));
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
