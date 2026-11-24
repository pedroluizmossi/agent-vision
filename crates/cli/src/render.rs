//! Formatação para terminal.

use std::collections::HashSet;

use av_core::{AgentInfo, EventKind, FileChange, FileDiff, Task, TaskEvent, TaskReview, TaskStatus};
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

fn status_text(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Queued => "na fila",
        TaskStatus::Running => "rodando",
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
        TaskStatus::Completed => text.green().to_string(),
        TaskStatus::Failed => text.red().to_string(),
        TaskStatus::Cancelled => text.yellow().to_string(),
    }
}

fn status_label(s: TaskStatus) -> String {
    status_paint(s, status_text(s))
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
        let status = status_paint(t.status, &format!("{:<10}", status_text(t.status)));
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

/// Aplica `f` só quando há cor (saída num terminal); redirecionada, a saída fica em texto puro.
fn paint(color: bool, text: &str, f: impl Fn(&str) -> String) -> String {
    if color { f(text) } else { text.to_string() }
}

fn cost_text(cost: Option<f64>) -> String {
    cost.map(|c| format!("US$ {c:.4}")).unwrap_or_else(|| "-".into())
}

/// Árvore de delegação indentada: status, agent, custo e prompt de cada tarefa, mais o custo
/// total. `focus` é a tarefa pedida pelo usuário, marcada com `◀`.
pub fn tree_text(tasks: &[Task], focus: Uuid, color: bool) -> String {
    let ids: HashSet<Uuid> = tasks.iter().map(|t| t.id).collect();
    let mut out = String::new();
    // Raízes: sem pai, ou com um pai que não veio na resposta.
    for root in tasks.iter().filter(|t| t.parent_id.is_none_or(|p| !ids.contains(&p))) {
        tree_node(&mut out, tasks, root, "", None, focus, color);
    }
    // `fold` a partir de 0.0: o `sum()` de f64 vazio dá -0.0, que sairia "US$ -0.0000".
    let total = tasks.iter().filter_map(|t| t.cost_usd).fold(0.0, |a, b| a + b);
    let summary = format!(
        "{} {}, custo total: US$ {total:.4}",
        tasks.len(),
        if tasks.len() == 1 { "tarefa" } else { "tarefas" }
    );
    out.push_str(&paint(color, &summary, |s| s.bold().to_string()));
    out.push('\n');
    out
}

/// `last`: `None` na raiz; senão, se a tarefa é a última filha do pai.
fn tree_node(out: &mut String, tasks: &[Task], task: &Task, prefix: &str, last: Option<bool>, focus: Uuid, color: bool) {
    let (connector, child_prefix) = match last {
        None => ("", prefix.to_string()),
        Some(true) => ("└─ ", format!("{prefix}   ")),
        Some(false) => ("├─ ", format!("{prefix}│  ")),
    };
    let id = short(task.id);
    let id = if task.id == focus {
        format!(
            "{} {}",
            paint(color, &id, |s| s.bold().to_string()),
            paint(color, "◀", |s| s.cyan().to_string())
        )
    } else {
        id
    };
    let status = format!("{:<10}", status_text(task.status));
    let status = if color { status_paint(task.status, &status) } else { status };
    let role = task
        .spec
        .role
        .as_deref()
        .map(|r| format!(" ({})", one_line(r, 20)))
        .unwrap_or_default();
    let cost = paint(color, &cost_text(task.cost_usd), |s| s.dimmed().to_string());
    out.push_str(&format!(
        "{prefix}{connector}{id}  {status}  {}{role}  {cost}  {}\n",
        task.spec.agent.label(),
        one_line(&task.spec.prompt, 60)
    ));
    let children: Vec<&Task> = tasks.iter().filter(|t| t.parent_id == Some(task.id)).collect();
    let n = children.len();
    for (i, child) in children.into_iter().enumerate() {
        tree_node(out, tasks, child, &child_prefix, Some(i + 1 == n), focus, color);
    }
}

fn change_text(change: FileChange) -> &'static str {
    match change {
        FileChange::Added => "novo",
        FileChange::Modified => "modificado",
        FileChange::Deleted => "apagado",
        FileChange::Renamed => "renomeado",
    }
}

fn file_name(f: &FileDiff) -> String {
    match &f.old_path {
        Some(old) => format!("{old} → {}", f.path),
        None => f.path.clone(),
    }
}

/// Linha final com o total de arquivos e linhas e a branch que recebe o merge.
fn review_summary(r: &TaskReview, color: bool) -> String {
    let files = r.files.len() + r.omitted;
    let target = match &r.target_branch {
        Some(b) => format!("merge vai para {b}"),
        None => "projeto com HEAD destacado".into(),
    };
    format!(
        "{files} {}, {} {} ({target})\n",
        if files == 1 { "arquivo alterado" } else { "arquivos alterados" },
        paint(color, &format!("+{}", r.additions), |s| s.green().to_string()),
        paint(color, &format!("-{}", r.deletions), |s| s.red().to_string()),
    )
}

fn push_line(out: &mut String, line: String) {
    out.push_str(&line);
    out.push('\n');
}

fn omitted_note(out: &mut String, r: &TaskReview, color: bool) {
    if r.omitted > 0 {
        let note = format!("… {} arquivos ficaram de fora do diff", r.omitted);
        push_line(out, paint(color, &note, |s| s.yellow().to_string()));
    }
}

const NO_CHANGES: &str = "nenhuma mudança na worktree\n";

/// Diff unificado da tarefa: cabeçalhos de arquivo em destaque, `+` verde, `-` vermelho.
pub fn diff_text(r: &TaskReview, color: bool) -> String {
    if r.files.is_empty() && r.omitted == 0 {
        return NO_CHANGES.into();
    }
    const HEADERS: [&str; 9] = [
        "index ", "--- ", "+++ ", "new file", "deleted file", "similarity", "rename ", "old mode", "new mode",
    ];
    let mut out = String::new();
    for f in &r.files {
        if f.binary || f.patch.is_empty() {
            let kind = if f.binary { "binário" } else { "sem conteúdo" };
            let note = format!("{} ({}, {kind})", file_name(f), change_text(f.change));
            push_line(&mut out, paint(color, &note, |s| s.bold().yellow().to_string()));
            continue;
        }
        for line in f.patch.lines() {
            let painted = if line.starts_with("diff --git") {
                paint(color, line, |s| s.bold().yellow().to_string())
            } else if HEADERS.iter().any(|p| line.starts_with(p)) {
                paint(color, line, |s| s.bold().to_string())
            } else if line.starts_with("@@") {
                paint(color, line, |s| s.cyan().to_string())
            } else if line.starts_with('+') {
                paint(color, line, |s| s.green().to_string())
            } else if line.starts_with('-') {
                paint(color, line, |s| s.red().to_string())
            } else {
                line.to_string()
            };
            push_line(&mut out, painted);
        }
        if f.truncated {
            push_line(&mut out, paint(color, "… patch cortado (grande demais)", |s| s.yellow().to_string()));
        }
    }
    omitted_note(&mut out, r, color);
    out.push_str(&review_summary(r, color));
    out
}

/// Resumo por arquivo, como o `git diff --stat`.
pub fn diff_stat(r: &TaskReview, color: bool) -> String {
    if r.files.is_empty() && r.omitted == 0 {
        return NO_CHANGES.into();
    }
    const BAR: usize = 40;
    let width = r.files.iter().map(|f| file_name(f).chars().count()).max().unwrap_or(0);
    let biggest = r.files.iter().map(|f| f.additions + f.deletions).max().unwrap_or(0);
    let mut out = String::new();
    for f in &r.files {
        let mark = match f.change {
            FileChange::Added => "A",
            FileChange::Modified => "M",
            FileChange::Deleted => "D",
            FileChange::Renamed => "R",
        };
        let name = file_name(f);
        let pad = " ".repeat(width - name.chars().count());
        let detail = if f.binary {
            "binário".to_string()
        } else {
            let total = f.additions + f.deletions;
            // Escala a barra só quando algum arquivo passa da largura.
            let (plus, minus) = if biggest > BAR {
                let plus = (f.additions * BAR).div_ceil(biggest);
                (plus, (total * BAR).div_ceil(biggest).saturating_sub(plus))
            } else {
                (f.additions, f.deletions)
            };
            format!(
                "{total:>5} {}{}",
                paint(color, &"+".repeat(plus), |s| s.green().to_string()),
                paint(color, &"-".repeat(minus), |s| s.red().to_string()),
            )
        };
        push_line(&mut out, format!("{mark} {name}{pad} | {detail}"));
    }
    omitted_note(&mut out, r, color);
    out.push_str(&review_summary(r, color));
    out
}

/// Resultado de `av merge`.
pub fn merged(t: &Task) -> String {
    let wt = t.worktree.as_ref();
    let commit = wt
        .and_then(|w| w.commit.as_deref())
        .map(|c| &c[..c.len().min(8)])
        .unwrap_or("?");
    format!(
        "{} trabalho de {} mesclado no projeto (commit {commit}); worktree e branch {} removidas",
        "✔".green(),
        short(t.id).bold(),
        wt.map_or("-", |w| w.branch.as_str()),
    )
}

/// Resultado de `av discard`.
pub fn discarded(t: &Task) -> String {
    format!(
        "{} worktree de {} descartada; branch {} apagada",
        "✔".yellow(),
        short(t.id).bold(),
        t.worktree.as_ref().map_or("-", |w| w.branch.as_str()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use av_core::{TaskSpec, TaskWorktree, WorktreeState};

    fn task(n: u128, parent: Option<u128>, status: TaskStatus, cost: Option<f64>, prompt: &str) -> Task {
        let spec: TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": "claude_code",
            "prompt": prompt,
            "cwd": "/tmp",
        }))
        .unwrap();
        Task {
            id: Uuid::from_u128(n),
            spec,
            status,
            created_at: Utc::now(),
            started_at: None,
            finished_at: None,
            exit_code: None,
            session_id: None,
            cost_usd: cost,
            summary: None,
            retry_of: None,
            turns: 1,
            worktree: None,
            parent_id: parent.map(Uuid::from_u128),
            root_id: parent.map(|_| Uuid::from_u128(1)),
        }
    }

    fn file(path: &str, change: FileChange, add: usize, del: usize, patch: &str) -> FileDiff {
        FileDiff {
            path: path.into(),
            old_path: None,
            change,
            additions: add,
            deletions: del,
            binary: false,
            truncated: false,
            patch: patch.into(),
        }
    }

    fn review(files: Vec<FileDiff>) -> TaskReview {
        TaskReview {
            additions: files.iter().map(|f| f.additions).sum(),
            deletions: files.iter().map(|f| f.deletions).sum(),
            files,
            omitted: 0,
            target_branch: Some("main".into()),
        }
    }

    const PATCH: &str = "diff --git a/a.rs b/a.rs\nindex 1..2 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n contexto\n-velho\n+novo\n";

    #[test]
    fn arvore_indenta_subtarefas_e_soma_o_custo() {
        let tasks = vec![
            task(1, None, TaskStatus::Completed, Some(0.5), "tarefa raiz"),
            task(2, Some(1), TaskStatus::Failed, Some(0.25), "primeira filha"),
            task(3, Some(2), TaskStatus::Running, None, "neta"),
            task(4, Some(1), TaskStatus::Queued, Some(0.25), "segunda filha"),
        ];
        let text = tree_text(&tasks, Uuid::from_u128(3), false);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{text}");
        assert!(lines[0].starts_with("00000000  concluída") && lines[0].contains("US$ 0.5000"), "{}", lines[0]);
        assert!(lines[0].contains("Claude") && lines[0].ends_with("tarefa raiz"));
        assert!(lines[1].starts_with("├─ 00000000  falhou"), "{}", lines[1]);
        assert!(lines[2].starts_with("│  └─ 00000000 ◀  rodando"), "{}", lines[2]);
        assert!(lines[2].ends_with("  -  neta"), "{}", lines[2]);
        assert!(lines[3].starts_with("└─ 00000000  na fila"), "{}", lines[3]);
        assert_eq!(lines[4], "4 tarefas, custo total: US$ 1.0000");
        assert!(!text.contains('\x1b'));
    }

    #[test]
    fn arvore_trata_pai_ausente_como_raiz_e_colore_no_terminal() {
        let tasks = vec![task(5, Some(9), TaskStatus::Completed, None, "órfã")];
        let text = tree_text(&tasks, Uuid::from_u128(1), true);
        assert!(text.contains('\x1b'));
        let plain = strip(&text);
        assert!(plain.starts_with("00000000  concluída"), "{plain}");
        assert!(plain.ends_with("1 tarefa, custo total: US$ 0.0000\n"), "{plain}");
    }

    #[test]
    fn diff_colore_linhas_e_mostra_resumo() {
        let r = review(vec![file("a.rs", FileChange::Modified, 1, 1, PATCH)]);
        let plain = diff_text(&r, false);
        assert!(plain.starts_with(PATCH), "{plain}");
        assert!(plain.ends_with("1 arquivo alterado, +1 -1 (merge vai para main)\n"), "{plain}");

        let colored = diff_text(&r, true);
        assert_eq!(strip(&colored), plain);
        assert!(colored.contains(&"+novo".green().to_string()));
        assert!(colored.contains(&"-velho".red().to_string()));
        assert!(colored.contains(&"@@ -1,2 +1,2 @@".cyan().to_string()));
        assert!(colored.contains(&"diff --git a/a.rs b/a.rs".bold().yellow().to_string()));
        // `---`/`+++` são cabeçalho, não linha removida/adicionada.
        assert!(colored.contains(&"--- a/a.rs".bold().to_string()));
        assert!(colored.contains(&"+++ b/a.rs".bold().to_string()));
    }

    #[test]
    fn diff_avisa_binario_cortado_omitido_e_vazio() {
        let mut bin = file("img.png", FileChange::Added, 0, 0, "");
        bin.binary = true;
        let mut big = file("b.rs", FileChange::Modified, 1, 0, "@@ -0,0 +1 @@\n+x\n");
        big.truncated = true;
        let mut r = review(vec![bin, big]);
        r.omitted = 3;
        r.target_branch = None;
        let text = diff_text(&r, false);
        assert!(text.contains("img.png (novo, binário)"), "{text}");
        assert!(text.contains("… patch cortado (grande demais)"));
        assert!(text.contains("… 3 arquivos ficaram de fora do diff"));
        assert!(text.ends_with("5 arquivos alterados, +1 -0 (projeto com HEAD destacado)\n"), "{text}");

        assert_eq!(diff_text(&review(vec![]), false), NO_CHANGES);
        assert_eq!(diff_stat(&review(vec![]), true), NO_CHANGES);
    }

    #[test]
    fn stat_alinha_arquivos_e_escala_a_barra() {
        let mut renamed = file("novo.rs", FileChange::Renamed, 0, 0, "");
        renamed.old_path = Some("velho.rs".into());
        let r = review(vec![
            file("src/longo/arquivo.rs", FileChange::Modified, 3, 2, PATCH),
            file("x", FileChange::Added, 80, 0, ""),
            renamed,
        ]);
        let text = diff_stat(&r, false);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "M src/longo/arquivo.rs |     5 ++-");
        assert_eq!(lines[1], format!("A x{} |    80 {}", " ".repeat(19), "+".repeat(40)));
        assert_eq!(lines[2], "R velho.rs → novo.rs   |     0 ");
        assert_eq!(lines[3], "3 arquivos alterados, +83 -2 (merge vai para main)");
        assert_eq!(strip(&diff_stat(&r, true)), text);
    }

    #[test]
    fn merge_e_descarte_mostram_commit_e_branch() {
        let mut t = task(7, None, TaskStatus::Completed, None, "p");
        t.worktree = Some(TaskWorktree {
            repo: "/r".into(),
            name: "av-7".into(),
            path: "/w".into(),
            dir: "/w".into(),
            branch: "av/00000000".into(),
            base: "abc".into(),
            commit: Some("0123456789abcdef".into()),
            state: WorktreeState::Merged,
        });
        let m = strip(&merged(&t));
        assert!(m.contains("(commit 01234567)") && m.contains("branch av/00000000 removidas"), "{m}");
        let d = strip(&discarded(&t));
        assert!(d.contains("descartada; branch av/00000000 apagada"), "{d}");
    }
}

/// Resumo de `av prune`.
pub fn prune_text(report: &av_core::PruneReport, days: u32) -> String {
    let verb = if report.dry_run { "seriam apagadas" } else { "apagadas" };
    let mut out = format!(
        "{} tarefa(s) com mais de {days} dia(s) {verb}, mais {} subtarefa(s)",
        report.tasks, report.subtasks
    );
    if report.skipped > 0 {
        out.push_str(&format!("; {} pulada(s) por ter subtarefa rodando", report.skipped));
    }
    out
}

/// Resultado de `av search`: uma linha por tarefa e os trechos encontrados, com o termo destacado.
pub fn search_text(results: &[av_core::SearchResult], color: bool) -> String {
    use std::fmt::Write;
    if results.is_empty() {
        return "nada encontrado\n".into();
    }
    let (on, off) = if color { ("\x1b[1;33m", "\x1b[0m") } else { ("", "") };
    let mut out = String::new();
    for result in results {
        let task = &result.task;
        let prompt: String = task.spec.prompt.lines().next().unwrap_or("").chars().take(70).collect();
        let _ = writeln!(out, "{}  {:<10} {:<11} {prompt}", short(task.id), task.status.as_str(), task.spec.agent.as_str());
        for hit in &result.hits {
            let snippet = hit
                .snippet
                .replace('\n', " ")
                .replace(av_core::store::MARK_START, on)
                .replace(av_core::store::MARK_END, off);
            let _ = writeln!(out, "    {:<11} {snippet}", hit.kind);
        }
    }
    out
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn busca_mostra_tarefa_e_trechos_destacados() {
        let task: av_core::Task = serde_json::from_value(serde_json::json!({
            "id": "abcdef12-0000-0000-0000-000000000000", "agent": "codex", "prompt": "corrigir login\nmais",
            "cwd": "/p", "status": "completed", "created_at": "2026-11-24T00:00:00Z", "started_at": null,
            "finished_at": null, "exit_code": null, "session_id": null, "cost_usd": null, "summary": null,
            "retry_of": null
        }))
        .unwrap();
        let results = vec![av_core::SearchResult {
            task,
            hits: vec![av_core::SearchHit { seq: 1, kind: "message".into(), snippet: "o \u{2}login\u{3} quebrou".into() }],
        }];
        let text = search_text(&results, false);
        assert!(text.starts_with("abcdef12  completed  codex       corrigir login\n"));
        assert!(text.contains("message     o login quebrou"));
        assert!(search_text(&results, true).contains("\x1b[1;33mlogin\x1b[0m"));
        assert_eq!(search_text(&[], false), "nada encontrado\n");
    }

    #[test]
    fn limpeza_diz_o_que_foi_ou_seria_apagado() {
        let report = av_core::PruneReport { tasks: 3, subtasks: 2, skipped: 1, dry_run: true };
        assert_eq!(
            prune_text(&report, 30),
            "3 tarefa(s) com mais de 30 dia(s) seriam apagadas, mais 2 subtarefa(s); 1 pulada(s) por ter subtarefa rodando"
        );
    }
}
