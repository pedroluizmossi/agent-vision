//! Eventos do log da tarefa e a atividade em uma linha.

use av_core::{EventKind, TaskEvent};
use chrono::Local;
use owo_colors::OwoColorize;

use super::{one_line, short, status_label, strip};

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

/// A decisão de um pedido de permissão, numa linha.
pub(super) fn permission_decision(allow: bool, by: av_core::PermissionBy, message: Option<&str>, answers: &std::collections::BTreeMap<String, String>) -> String {
    // A resposta a uma pergunta do agent (ADR 0030): o que o usuário escolheu.
    if allow && !answers.is_empty() {
        let list: Vec<String> = answers.iter().map(|(q, a)| format!("{} → {}", one_line(q, 80), one_line(a, 80))).collect();
        return format!("respondido por você: {}", list.join("; "));
    }
    let text = match (allow, by) {
        (true, _) => "permitido por você".to_owned(),
        (false, av_core::PermissionBy::User) => "negado por você".to_owned(),
        (false, av_core::PermissionBy::Timeout) => "negado: sem resposta no prazo".to_owned(),
        (false, av_core::PermissionBy::Cancelled) => "pedido retirado pela CLI".to_owned(),
        (false, av_core::PermissionBy::Shutdown) => "pedido perdido: o processo fechou".to_owned(),
    };
    let why = message.filter(|_| by == av_core::PermissionBy::User).map(|m| format!(" ({})", one_line(m, 120))).unwrap_or_default();
    format!("permissão: {text}{why}")
}

/// As perguntas de um `AskUserQuestion`, numa linha.
fn questions_summary(input: &serde_json::Value) -> String {
    let list: Vec<&str> = input["questions"].as_array().into_iter().flatten().filter_map(|q| q["question"].as_str()).collect();
    one_line(&list.join(" · "), 160)
}

/// Os pedidos de permissão ainda sem decisão no log (`av show` de uma tarefa esperando você), na ordem: a
/// ferramenta e o que ela vai fazer.
pub fn open_permissions(events: &[TaskEvent]) -> Vec<String> {
    let mut open: Vec<(&str, String)> = Vec::new();
    for e in events {
        match &e.kind {
            EventKind::PermissionRequest { request_id, tool, input, .. } => open.push((request_id, tool_summary(tool, input))),
            EventKind::PermissionDecision { request_id, .. } => open.retain(|(id, _)| id != request_id),
            _ => {}
        }
    }
    open.into_iter().map(|(_, text)| text).collect()
}

pub(super) fn delivery_line(i: &av_core::model::DeliveryItem) -> String {
    let status = i.status.map_or_else(|| "apagada".dimmed().to_string(), status_label);
    let summary = i.summary.as_deref().map(|s| format!(" {}", one_line(s, 160))).unwrap_or_default();
    format!("{} {} {status}{summary}", "entrega:".magenta().bold(), short(i.child))
}

fn cancelled_by_label(by: av_core::CancelledBy) -> &'static str {
    match by {
        av_core::CancelledBy::User => "por você",
        av_core::CancelledBy::Parent => "por quem delegou",
        av_core::CancelledBy::Terminal => "pelo agent do terminal",
        av_core::CancelledBy::Workflow => "pelo workflow",
        av_core::CancelledBy::Assistant => "pelo assistente",
    }
}

fn setting_change(c: &av_core::SettingChange) -> String {
    let name = match c.setting {
        av_core::TurnSetting::Model => "modelo",
        av_core::TurnSetting::Effort => "esforço",
        av_core::TurnSetting::Autonomy => "autonomia",
    };
    let value = |v: &Option<String>| v.clone().unwrap_or_else(|| "padrão".into());
    format!("{name}: {} → {}", value(&c.from), value(&c.to))
}

/// A sessão que a CLI abriu. Outra máquina não manda o id; sem ele nem o modelo, não há o que dizer.
pub(super) fn session_line(id: &str, model: Option<&str>) -> Option<String> {
    let id = Some(id).filter(|id| !id.is_empty()).map(|id| format!(" {id}"));
    let model = model.filter(|model| !model.is_empty()).map(|model| format!(" ({model})"));
    (id.is_some() || model.is_some()).then(|| format!("sessão{}{}", id.unwrap_or_default(), model.unwrap_or_default()))
}

pub fn event(ev: &TaskEvent) {
    let time = ev.ts.with_timezone(&Local).format("%H:%M:%S").to_string();
    let time = time.dimmed();
    match &ev.kind {
        EventKind::Status { status, cancelled_by } => {
            let by = cancelled_by.map(|by| format!(" ({})", cancelled_by_label(by))).unwrap_or_default();
            outln!("{time} {} {}{}", "●".bold(), status_label(*status), by.dimmed());
        }
        EventKind::Interrupted => outln!("{time} {}", "── o daemon parou no meio do turno ──".yellow()),
        EventKind::SettingsChanged { changes } => {
            let list: Vec<String> = changes.iter().map(setting_change).collect();
            outln!("{time} {}", format!("── {} ──", list.join("; ")).dimmed());
        }
        EventKind::WorktreeClosed { pull: Some(pull), .. } => {
            outln!("{time} {}", format!("── worktree encerrada porque o PR #{} foi mesclado ──", pull.number).dimmed());
        }
        EventKind::WorktreeClosed { state, commit, .. } => {
            let what = if *state == av_core::WorktreeState::Merged { "mesclada" } else { "descartada" };
            let commit = commit.as_deref().map(|c| format!(" ({})", c.get(..8).unwrap_or(c))).unwrap_or_default();
            outln!("{time} {}", format!("── worktree {what}{commit} ──").dimmed());
        }
        EventKind::Compacted { before, after, .. } => {
            let sizes = match (before, after) {
                (Some(before), Some(after)) => format!(": {before} → {after} tokens"),
                (Some(before), None) => format!(": eram {before} tokens"),
                _ => String::new(),
            };
            outln!("{time} {}", format!("── contexto compactado{sizes} ──").dimmed());
        }
        EventKind::Retry { attempt, max, reason, .. } => {
            let count = match (attempt, max) {
                (Some(n), Some(max)) => format!(" {n}/{max}"),
                (Some(n), None) => format!(" {n}"),
                _ => String::new(),
            };
            let why = reason.as_deref().map(|r| format!(": {}", one_line(r, 160))).unwrap_or_default();
            outln!("{time} {}", format!("nova tentativa{count}{why}").yellow());
        }
        EventKind::SessionStarted { session_id, model, .. } => {
            if let Some(line) = session_line(session_id, model.as_deref()) {
                outln!("{time} {}", line.dimmed());
            }
        }
        EventKind::Message { text } => outln!("{time} {}", strip(&av_core::panels::to_text(text))),
        EventKind::Delivery { items, notes } => {
            for i in items {
                outln!("{time} {}", delivery_line(i));
            }
            for n in notes {
                let kind = if n.severity.is_some() { "achado:" } else { "aviso:" };
                outln!("{time} {} {} {}", kind.magenta().bold(), short(n.child), one_line(&n.text, 200));
            }
        }
        EventKind::Watched { items } => {
            for i in items {
                let what = format!("aviso: {} ({}) {}", one_line(&i.title, 80), &i.target.simple().to_string()[..8], i.text());
                outln!("{time} {}", what.yellow());
            }
        }
        EventKind::PanelRefused { problems, attempt, max, .. } => {
            outln!("{time} {}", format!("o painel tinha erro; correção pedida ao agent ({attempt} de {max}): {}", one_line(&problems.join(" · "), 200)).yellow());
        }
        EventKind::ChatCommand { command, text, run, output, .. } => {
            let what = match (run, output) {
                (Some(run), _) => format!("execução {}", &run.simple().to_string()[..8]),
                (None, output) => one_line(output.as_deref().unwrap_or_default(), 200),
            };
            outln!("{time} {} {}", format!("/{} {}", strip(command), one_line(text, 120)).magenta(), what.dimmed());
        }
        EventKind::TurnNotes { notes } => {
            for note in notes {
                outln!("{time} {}", format!("aviso ao agent: {}", one_line(&note.text(), 200)).dimmed());
            }
        }
        EventKind::UserMessage { text, attachments, author, .. } => {
            let own = av_core::command_results::own_text(text);
            let own = if own.is_empty() && !text.is_empty() { "(só o resultado de comandos executados)" } else { own };
            let who = author.as_ref().map_or_else(|| "você:".to_owned(), |author| format!("{}:", strip(&author.label())));
            outln!("{time} {} {}", who.magenta().bold(), one_line(own, 200));
            for a in attachments {
                outln!("{time} {}", format!("anexo: {}", strip(&a.path)).dimmed());
            }
        }
        EventKind::Thinking { text } => {
            outln!("{time} {}", format!("pensando: {}", one_line(text, 160)).dimmed().italic())
        }
        EventKind::Script { title, .. } => outln!("{time} {}", format!("script: {}", one_line(title, 160)).dimmed()),
        EventKind::ToolCall { name, input, .. } => {
            outln!("{time} {} {}", "→".cyan(), tool_summary(name, input).cyan())
        }
        EventKind::ToolResult {
            output, is_error, images, ..
        } => {
            if !images.is_empty() {
                let label = if images.len() == 1 { "1 imagem".to_owned() } else { format!("{} imagens", images.len()) };
                outln!("{time}   {}", format!("[{label}]").dimmed());
            }
            let lines: Vec<&str> = output.lines().take(4).collect();
            let more = output.lines().count().saturating_sub(4);
            for l in &lines {
                let l = one_line(l, 140);
                if *is_error {
                    outln!("{time}   {}", l.red());
                } else {
                    outln!("{time}   {}", l.dimmed());
                }
            }
            if more > 0 {
                outln!("{time}   {}", format!("… +{more} linhas").dimmed());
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
            outln!("{time} {head}{}", cost.dimmed());
            if let Some(t) = text {
                outln!("{}", strip(&av_core::panels::to_text(t)));
            }
        }
        EventKind::Terminal { open } => {
            outln!("{time} {}", if *open { "── continuado no terminal ──" } else { "── de volta à conversa ──" }.dimmed());
        }
        EventKind::Rewound { files, .. } => {
            let files = if files.is_empty() { String::new() } else { format!(", com {} arquivo(s)", files.len()) };
            outln!("{time} {}", format!("── a conversa voltou a uma mensagem anterior{files} ──").dimmed());
        }
        EventKind::CliTurn { summary } => {
            let why = summary.as_deref().map(|s| format!(": {}", one_line(s, 160))).unwrap_or_default();
            outln!("{time} {}", format!("── a CLI voltou sozinha{why} ──").dimmed());
        }
        EventKind::Notice { text } => outln!("{time} {}", format!("aviso: {}", strip(text)).yellow()),
        EventKind::PermissionRequest { tool, input, .. } if tool == av_core::QUESTION_TOOL => {
            outln!("{time} {} {} {}", "? pergunta:".yellow().bold(), questions_summary(input), "(responda no app)".dimmed());
        }
        EventKind::PermissionRequest { tool, input, .. } => {
            outln!("{time} {} {} {}", "? pede permissão:".yellow().bold(), tool_summary(tool, input), "(responda no app)".dimmed());
        }
        EventKind::PermissionDecision { allow, by, message, answers, .. } => outln!("{time} {}", permission_decision(*allow, *by, message.as_deref(), answers)),
        EventKind::Plan { items } => {
            let done = items.iter().filter(|i| i.status == av_core::PlanStatus::Completed).count();
            let now = items.iter().find(|i| i.status == av_core::PlanStatus::InProgress).map(|i| format!(": {}", one_line(&i.text, 100))).unwrap_or_default();
            outln!("{time} {}", format!("plano {done}/{}{now}", items.len()).dimmed());
        }
        EventKind::BackgroundTasks { tasks } if tasks.is_empty() => outln!("{time} {}", "nada em segundo plano".dimmed()),
        EventKind::BackgroundTasks { tasks } => {
            let list: Vec<String> =
                tasks.iter().map(|t| one_line(t.description.as_deref().unwrap_or(&t.task_id), 80)).collect();
            outln!("{time} {}", format!("em segundo plano: {}", list.join("; ")).dimmed());
        }
        EventKind::Stderr { line } => outln!("{time} {}", strip(line).yellow()),
        EventKind::Raw { line } => outln!("{time} {}", strip(line).dimmed()),
        EventKind::Error { message } => outln!("{time} {}", strip(message).red()),
        // O contexto do turno é dado para consulta; o resto não vai para o log (o `Runner` entrega ao `Manager`).
        EventKind::RateLimit { .. } | EventKind::Context { .. } | EventKind::Partial { .. } | EventKind::AgentFolder { .. } => {}
    }
}

/// O que um evento diz sobre o que o agent está fazendo agora (ferramenta ou mensagem).
pub fn activity(kind: &EventKind) -> Option<String> {
    match kind {
        EventKind::ToolCall { name, input, .. } => Some(format!("→ {}", tool_summary(name, input))),
        EventKind::Message { text } if !text.trim().is_empty() => Some(one_line(text, 200)),
        EventKind::Thinking { .. } => Some("pensando…".into()),
        EventKind::Error { message } => Some(format!("erro: {}", one_line(message, 200))),
        // Esperando você: o `av watch` mostra o que a CLI pede até a decisão.
        EventKind::PermissionRequest { tool, input, .. } if tool == av_core::QUESTION_TOOL => Some(format!("? pergunta: {}", questions_summary(input))),
        EventKind::PermissionRequest { tool, input, .. } => Some(format!("? pede permissão: {}", tool_summary(tool, input))),
        EventKind::PermissionDecision { allow, by, message, answers, .. } => Some(permission_decision(*allow, *by, message.as_deref(), answers)),
        _ => None,
    }
}
