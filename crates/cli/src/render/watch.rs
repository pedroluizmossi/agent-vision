//! `av watch`: o quadro das tarefas e a linha de status sem terminal.

use std::collections::HashSet;

use av_core::Task;
use chrono::{DateTime, Local, Utc};
use owo_colors::OwoColorize;
use uuid::Uuid;

use super::{cost_text, elapsed_at, one_line, pad, paint, short, status_paint, status_text};

/// Tarefas que o `av watch` mostra: as ativas, ou as `limit` mais recentes com `all`.
pub fn watch_select<'a>(tasks: impl IntoIterator<Item = &'a Task>, all: bool, limit: usize) -> Vec<&'a Task> {
    let mut list: Vec<&Task> = tasks.into_iter().filter(|t| all || !t.status.is_settled()).collect();
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
    list.truncate(limit);
    list
}

/// Põe cada subtarefa logo abaixo de quem a delegou, com a profundidade na árvore. Quem não tem o
/// pai na lista vira raiz.
fn family_order<'a>(tasks: &[&'a Task]) -> Vec<(&'a Task, usize)> {
    fn visit<'a>(out: &mut Vec<(&'a Task, usize)>, tasks: &[&'a Task], task: &'a Task, depth: usize) {
        out.push((task, depth));
        for child in tasks.iter().filter(|t| t.parent_id == Some(task.id)) {
            visit(out, tasks, child, depth + 1);
        }
    }
    let ids: HashSet<Uuid> = tasks.iter().map(|t| t.id).collect();
    let mut out = Vec::with_capacity(tasks.len());
    for root in tasks.iter().filter(|t| t.parent_id.is_none_or(|p| !ids.contains(&p))) {
        visit(&mut out, tasks, root, 0);
    }
    out
}

const WATCH_ACTIVITY: usize = 40;
const WATCH_PROMPT: usize = 60;

/// Um quadro do `av watch`: cabeçalho com totais e uma linha por tarefa, subtarefas com `↳`. `active`: todas as que não
/// acabaram, também as que o limite deixou fora de `tasks`.
pub fn watch_frame(
    tasks: &[&Task],
    active: &[&Task],
    activity: &std::collections::HashMap<Uuid, String>,
    all: bool,
    now: DateTime<Utc>,
    color: bool,
) -> String {
    let cost = if all { tasks } else { active }.iter().filter_map(|t| t.cost_usd).fold(0.0, |a, b| a + b);
    let clock = now.with_timezone(&Local).format("%H:%M:%S");
    let head = if all {
        let running = tasks.iter().filter(|t| !t.status.is_settled()).count();
        format!("{} tarefa(s), {running} ativa(s)", tasks.len())
    } else if active.len() > tasks.len() {
        format!("{} tarefa(s) ativa(s), mostrando {}", active.len(), tasks.len())
    } else {
        format!("{} tarefa(s) ativa(s)", active.len())
    };
    let mut out = paint(color, &format!("av watch · {head} · US$ {cost:.4} · {clock} · Ctrl+C sai"), |s| {
        s.dimmed().to_string()
    });
    out.push_str("\n\n");
    if tasks.is_empty() {
        let empty = if all { "nenhuma tarefa" } else { "nenhuma tarefa ativa (use -a para ver as recentes)" };
        out.push_str(&paint(color, empty, |s| s.dimmed().to_string()));
        out.push('\n');
        return out;
    }
    let header = format!(
        "{:<8}  {:<21}  {:<11}  {:>7}  {:>10}  {:<WATCH_ACTIVITY$}  PROMPT",
        "ID", "STATUS", "AGENT", "TEMPO", "CUSTO", "ATIVIDADE"
    );
    out.push_str(&paint(color, &header, |s| s.bold().to_string()));
    out.push('\n');
    for (t, depth) in family_order(tasks) {
        let status = format!("{:<21}", status_text(t.status));
        let status = if color { status_paint(t.status, &status) } else { status };
        let doing = activity.get(&t.id).map(|a| one_line(a, WATCH_ACTIVITY)).unwrap_or_default();
        let doing = pad(&doing, WATCH_ACTIVITY);
        let doing = if doing.starts_with('→') { paint(color, &doing, |s| s.cyan().to_string()) } else { doing };
        let prompt = match depth {
            0 => one_line(&t.spec.shown_prompt(), WATCH_PROMPT),
            d => format!("{}↳ {}", "  ".repeat(d - 1), one_line(&t.spec.shown_prompt(), WATCH_PROMPT.saturating_sub(2 * d))),
        };
        out.push_str(&format!(
            "{:<8}  {status}  {:<11}  {:>7}  {:>10}  {doing}  {prompt}\n",
            short(t.id),
            t.spec.agent.label(),
            elapsed_at(t, now),
            cost_text(t.cost_usd),
        ));
    }
    out
}

/// O quadro do `av watch` sem conexão. Sai sem as tarefas: as da última leitura pareceriam ainda rodando.
pub fn watch_offline(addr: &str) -> String {
    format!("av watch · sem conexão com o daemon em {addr} · tentando de novo · Ctrl+C sai\n")
}

/// Prepara um quadro para redesenhar a tela no lugar: volta o cursor ao início, apaga o resto de
/// cada linha e o que sobrar embaixo (sem limpar a tela inteira, que pisca). Cada linha vai à posição dela, sem `\n`: num
/// terminal mais baixo que o quadro, a quebra rolaria o cabeçalho para fora.
pub fn screen(frame: &str) -> String {
    let mut out = String::from("\x1b[H");
    for (i, line) in frame.lines().enumerate() {
        if i > 0 {
            out.push_str(&format!("\x1b[{};1H", i + 1));
        }
        out.push_str(line);
        out.push_str("\x1b[K");
    }
    out.push_str("\x1b[J");
    out
}

/// Uma linha por mudança de status, para quando a saída não é um terminal (logs, `tee`).
pub fn watch_status_line(t: &Task, now: DateTime<Utc>) -> String {
    format!(
        "{} {} {:<21} {:<11} {:>7} {:>10} {}{}",
        now.with_timezone(&Local).format("%H:%M:%S"),
        short(t.id),
        status_text(t.status),
        t.spec.agent.label(),
        elapsed_at(t, now),
        cost_text(t.cost_usd),
        if t.parent_id.is_some() { "↳ " } else { "" },
        one_line(&t.spec.shown_prompt(), 80),
    )
}
