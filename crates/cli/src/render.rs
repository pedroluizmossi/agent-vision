//! Formatação para terminal.

use av_core::{AgentInfo, EventKind, Task, TaskEvent, TaskStatus};
use chrono::{DateTime, Local, Utc};
use owo_colors::OwoColorize;
use uuid::Uuid;

pub fn short(id: Uuid) -> String {
    id.to_string()[..8].to_string()
}

pub fn agent(a: &AgentInfo) {
    let mark = if a.available {
        "✔".green().to_string()
    } else {
        "✘".red().to_string()
    };
    let path = a.path.as_deref().unwrap_or("não encontrado no PATH");
    println!(
        "{mark} {:<12} {:<8} {}",
        a.kind.as_str(),
        a.binary,
        path.dimmed()
    );
}

pub fn created(t: &Task) {
    println!(
        "{} {} delegada a {}{}",
        "●".blue(),
        short(t.id).bold(),
        t.spec.agent.label(),
        t.spec
            .role
            .as_deref()
            .map(|r| format!(" como {r}"))
            .unwrap_or_default()
    );
}

fn status_label(s: TaskStatus) -> String {
    match s {
        TaskStatus::Queued => "na fila".dimmed().to_string(),
        TaskStatus::Running => "rodando".blue().to_string(),
        TaskStatus::Completed => "concluída".green().to_string(),
        TaskStatus::Failed => "falhou".red().to_string(),
        TaskStatus::Cancelled => "cancelada".yellow().to_string(),
    }
}

fn elapsed(t: &Task) -> String {
    let Some(start) = t.started_at else {
        return "-".into();
    };
    let end = t.finished_at.unwrap_or_else(Utc::now);
    let secs = (end - start).num_seconds().max(0);
    match secs {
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
        format!("{}…", flat.chars().take(max - 1).collect::<String>())
    }
}

pub fn task_table(tasks: &[Task], all: bool) {
    if tasks.is_empty() {
        println!(
            "{}",
            if all {
                "nenhuma tarefa"
            } else {
                "nenhuma tarefa ativa (use -a para ver todas)"
            }
            .dimmed()
        );
        return;
    }
    println!(
        "{}",
        format!(
            "{:<8}  {:<11}  {:<14}  {:<10}  {:>7}  {}",
            "ID", "AGENT", "FUNÇÃO", "STATUS", "TEMPO", "PROMPT"
        )
        .bold()
    );
    for t in tasks {
        // Pad antes de colorir para manter o alinhamento.
        let status = format!("{:<10}", strip(&status_label(t.status)));
        let status = match t.status {
            TaskStatus::Running => status.blue().to_string(),
            TaskStatus::Completed => status.green().to_string(),
            TaskStatus::Failed => status.red().to_string(),
            TaskStatus::Cancelled => status.yellow().to_string(),
            TaskStatus::Queued => status.dimmed().to_string(),
        };
        println!(
            "{:<8}  {:<11}  {:<14}  {}  {:>7}  {}",
            short(t.id),
            t.spec.agent.label(),
            one_line(t.spec.role.as_deref().unwrap_or("-"), 14),
            status,
            elapsed(t),
            // Subtarefa delegada por outro agent.
            if t.parent_id.is_some() {
                format!("↳ {}", one_line(&t.spec.prompt, 58))
            } else {
                one_line(&t.spec.prompt, 60)
            }
        );
    }
}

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

pub fn model(m: &av_core::ModelInfo) {
    let default = if m.default { " (padrão)".green().to_string() } else { String::new() };
    let provider = m.provider.as_deref().map(|p| format!(" [{p}]")).unwrap_or_default();
    println!("{:<36} {}{default}{}", m.id, m.name.bold(), provider.dimmed());
    if let Some(d) = &m.description {
        println!("{:<36} {}", "", d.dimmed());
    }
    if !m.efforts.is_empty() {
        let efforts = m
            .efforts
            .iter()
            .map(|e| if m.default_effort.as_ref() == Some(e) { format!("{e}*") } else { e.clone() })
            .collect::<Vec<_>>()
            .join(", ");
        println!("{:<36} {}", "", format!("esforço: {efforts}").dimmed());
    }
}

/// `model_name`: nome amigável do modelo, se o catálogo já for conhecido.
pub fn preset(p: &av_core::Preset) {
    let autonomy = match p.autonomy {
        av_core::Autonomy::ReadOnly => "read-only",
        av_core::Autonomy::Edit => "edit",
        av_core::Autonomy::Full => "full",
    };
    let mut config = vec![p.agent.label().to_string(), autonomy.to_string()];
    config.extend(p.model.clone());
    config.extend(p.effort.clone());
    if p.isolated {
        config.push("worktree".into());
    }
    println!("{}  {}", p.name.bold(), config.join(" · ").dimmed());
    if !p.description.is_empty() {
        println!("  {}", p.description);
    }
}

pub fn task_detail(t: &Task, model_name: Option<&str>) {
    let row = |k: &str, v: String| println!("{:<11} {v}", format!("{k}:").dimmed());
    row("id", t.id.to_string());
    row("agent", t.spec.agent.label().to_string());
    row("função", t.spec.role.clone().unwrap_or("-".into()));
    row("status", status_label(t.status));
    row("diretório", t.spec.cwd.clone());
    if let Some(w) = &t.worktree {
        let state = match w.state {
            av_core::WorktreeState::Active => "ativa",
            av_core::WorktreeState::Merged => "mesclada",
            av_core::WorktreeState::Discarded => "descartada",
        };
        row("worktree", format!("{} ({state}) em {}", w.branch, w.path));
    }
    row("autonomia", format!("{:?}", t.spec.autonomy).to_lowercase());
    if let Some(m) = &t.spec.model {
        row("modelo", match model_name {
            Some(name) if name != m => format!("{name} ({m})"),
            _ => m.clone(),
        });
    }
    if let Some(e) = &t.spec.effort {
        row("esforço", e.clone());
    }
    row("criada", local(t.created_at));
    row("duração", elapsed(t));
    if let Some(s) = &t.session_id {
        row("sessão", s.clone());
    }
    if let Some(c) = t.cost_usd {
        row("custo", format!("US$ {c:.4}"));
    }
    if let Some(code) = t.exit_code {
        row("exit code", code.to_string());
    }
    if let Some(r) = t.retry_of {
        row("reenvio de", short(r));
    }
    if let Some(p) = t.parent_id {
        row("delegada por", short(p));
    }
    println!("\n{}\n{}", "prompt:".dimmed(), t.spec.prompt);
    if let Some(s) = &t.summary {
        println!("\n{}\n{}", "resultado:".dimmed(), s);
    }
}

fn tool_summary(name: &str, input: &serde_json::Value) -> String {
    let pick = ["command", "file_path", "path", "pattern", "url", "query", "description"]
        .iter()
        .find_map(|k| input[k].as_str());
    match pick {
        Some(v) => format!("{name} {}", one_line(v, 100)),
        None if input.is_null() => name.to_string(),
        None => format!("{name} {}", one_line(&input.to_string(), 100)),
    }
}

pub fn event(ev: &TaskEvent) {
    let time = ev.ts.with_timezone(&Local).format("%H:%M:%S").to_string();
    let time = time.dimmed();
    match &ev.kind {
        EventKind::Status { status } => println!("{time} {} {}", "●".bold(), status_label(*status)),
        EventKind::SessionStarted { session_id, model } => println!(
            "{time} {}",
            format!(
                "sessão {session_id}{}",
                model.as_deref().map(|m| format!(" ({m})")).unwrap_or_default()
            )
            .dimmed()
        ),
        EventKind::Message { text } => println!("{time} {text}"),
        EventKind::UserMessage { text } => {
            println!("{time} {} {}", "você:".magenta().bold(), one_line(text, 200))
        }
        EventKind::Thinking { text } => {
            println!("{time} {}", format!("pensando: {}", one_line(text, 160)).dimmed().italic())
        }
        EventKind::ToolCall { name, input, .. } => {
            println!("{time} {} {}", "→".cyan(), tool_summary(name, input).cyan())
        }
        EventKind::ToolResult {
            output, is_error, ..
        } => {
            let lines: Vec<&str> = output.lines().take(4).collect();
            let more = output.lines().count().saturating_sub(4);
            for l in &lines {
                let l = one_line(l, 140);
                if *is_error {
                    println!("{time}   {}", l.red());
                } else {
                    println!("{time}   {}", l.dimmed());
                }
            }
            if more > 0 {
                println!("{time}   {}", format!("… +{more} linhas").dimmed());
            }
        }
        EventKind::Result {
            text,
            is_error,
            cost_usd,
            ..
        } => {
            let head = if *is_error {
                "✘ resultado".red().bold().to_string()
            } else {
                "✔ resultado".green().bold().to_string()
            };
            let cost = cost_usd
                .map(|c| format!(" (US$ {c:.4})"))
                .unwrap_or_default();
            println!("{time} {head}{}", cost.dimmed());
            if let Some(t) = text {
                println!("{t}");
            }
        }
        EventKind::Stderr { line } => println!("{time} {}", line.yellow()),
        EventKind::Raw { line } => println!("{time} {}", line.dimmed()),
        EventKind::Error { message } => println!("{time} {}", message.red()),
    }
}
