//! Tarefas: `av run`, `av ps`, detalhe, árvore, merge, descarte, limpeza e busca.

use std::collections::HashSet;

use av_core::Task;
use owo_colors::OwoColorize;
use uuid::Uuid;

use super::{autonomy_text, cost_text, elapsed, local, one_line, pad, paint, short, status_label, status_paint, status_text, strip};
#[cfg(doc)]
use super::open_permissions;

pub fn created(t: &Task) {
    outln!(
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

pub fn task_table(tasks: &[Task], all: bool) {
    if tasks.is_empty() {
        outln!(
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
    outln!(
        "{}",
        format!(
            "{:<8}  {:<11}  {:<14}  {:<21}  {:>7}  {}",
            "ID", "AGENT", "FUNÇÃO", "STATUS", "TEMPO", "PROMPT"
        )
        .bold()
    );
    for t in tasks {
        // Pad antes de colorir para manter o alinhamento.
        let status = status_paint(t.status, &format!("{:<21}", status_text(t.status)));
        outln!(
            "{:<8}  {:<11}  {}  {}  {:>7}  {}",
            short(t.id),
            t.spec.agent.label(),
            pad(&one_line(t.spec.role.as_deref().unwrap_or("-"), 14), 14),
            status,
            elapsed(t),
            ps_prompt(t, 60)
        );
    }
}

/// Aviso de que o `av ps` encheu o limite: pode haver mais tarefas. O daemon devolve até 1000.
pub fn list_cut(shown: usize, limit: usize) -> Option<String> {
    const MAX: usize = 1000;
    match shown {
        0 => None,
        n if n >= MAX => Some(format!("mostrando as {n} mais recentes, o máximo; filtre para ver outras")),
        n if n >= limit => Some(format!("mostrando as {n} mais recentes; use -n para ver mais")),
        _ => None,
    }
}

/// Coluna PROMPT do `av ps`: 📌 nas fixadas, `↳` nas subtarefas e as etiquetas no fim
/// (`#bug`), com o prompt cortado para caber em `width` caracteres além das marcas.
pub fn ps_prompt(t: &Task, width: usize) -> String {
    let mut prefix = String::new();
    if t.pinned {
        prefix.push_str("📌 ");
    }
    // Subtarefa delegada por outro agent.
    if t.parent_id.is_some() {
        prefix.push_str("↳ ");
    }
    // Causa provável da falha, curta, para bater o olho na lista.
    if let Some(kind) = t.failure.filter(|_| t.status == av_core::TaskStatus::Failed) {
        let cause = match kind {
            av_core::FailureKind::RateLimit => "limite",
            av_core::FailureKind::Auth => "login",
            av_core::FailureKind::Network => "rede",
            av_core::FailureKind::Context => "contexto",
            av_core::FailureKind::Timeout => "tempo",
        };
        prefix.push_str(&format!("[{cause}] "));
    }
    let labels: String = t.labels.iter().map(|l| format!(" #{l}")).collect();
    let room = width.saturating_sub(prefix.chars().count() + labels.chars().count()).max(12);
    format!("{prefix}{}{labels}", one_line(&t.spec.shown_prompt(), room))
}

/// O que a tarefa espera antes de começar (`--after`, `--at`), ou `None` se começa já.
pub fn waiting(t: &Task) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(after) = t.spec.after {
        parts.push(format!("começa quando {} terminar bem", short(after)));
    }
    if let Some(at) = t.spec.start_at {
        let daily = if t.spec.repeat_daily { ", e repete todo dia" } else { "" };
        parts.push(format!("agendada para {}{daily}", local(at)));
    }
    (!parts.is_empty()).then(|| format!("  {}", parts.join("; ")))
}

/// Depois de `av run --also`: o link do app que compara todas lado a lado (até quatro).
pub fn compare_hint(tasks: &[Task]) -> String {
    if tasks.len() < 2 {
        return String::new();
    }
    let ids: Vec<String> = tasks.iter().take(4).map(|t| t.id.to_string()).collect();
    format!("compare no app: #/compare?ids={}\n", ids.join(","))
}

/// Etiquetas de uma tarefa numa linha (`av label <id>` sem argumentos).
pub fn labels_text(t: &Task) -> String {
    if t.labels.is_empty() {
        format!("{} sem etiquetas", short(t.id))
    } else {
        format!("{} {}", short(t.id), t.labels.iter().map(|l| format!("#{l}")).collect::<Vec<_>>().join(" "))
    }
}

/// Texto padrão de `av comment`: o mesmo que o app sugere (resultado, branch e custo).
pub fn default_comment(t: &Task) -> String {
    let mut lines = vec![
        format!(
            "Resultado da tarefa do {} ({}) delegada pelo agent-vision:",
            t.spec.agent.label(),
            status_text(t.status)
        ),
        String::new(),
        t.summary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("(o agent não deixou mensagem final)")
            .to_string(),
    ];
    let extra: Vec<String> = [
        t.worktree.as_ref().map(|w| format!("Branch: {}", w.branch)),
        t.cost_usd.map(|c| format!("Custo: US$ {c:.2}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !extra.is_empty() {
        lines.push(String::new());
        lines.push(extra.join(" · "));
    }
    lines.join("\n")
}

/// O que uma tarefa parada antes de abrir a CLI, ou rodando sem a CLI trabalhar, espera.
pub fn waiting_text(w: av_core::WaitReason) -> &'static str {
    match w {
        av_core::WaitReason::Schedule => "o horário agendado",
        av_core::WaitReason::Dependency => "a tarefa anterior terminar bem",
        av_core::WaitReason::Slot => "uma vaga no projeto",
        av_core::WaitReason::Paused => "o projeto sair da pausa",
        av_core::WaitReason::Subtask => "uma vaga na fila de subtarefas",
        av_core::WaitReason::Background => "os comandos em segundo plano",
        av_core::WaitReason::Permission => "você aprovar ou negar uma ferramenta (responda no app)",
    }
}

/// Quando começa uma tarefa que ainda não rodou: o horário agendado e a que vem antes dela.
pub fn start_rows(t: &Task) -> Vec<(&'static str, String)> {
    if t.started_at.is_some() || t.status.is_settled() {
        return Vec::new();
    }
    let daily = if t.spec.repeat_daily { ", e repete todo dia" } else { "" };
    let at = t.spec.start_at.map(|at| ("agendada", format!("{}{daily}", local(at))));
    let after = t.spec.after.map(|after| ("depois de", short(after)));
    at.into_iter().chain(after).collect()
}

/// O detalhe de `av show`. `asks`: os pedidos de permissão abertos ([`open_permissions`]).
pub fn task_detail(t: &Task, model_name: Option<&str>, asks: &[String]) {
    // 13: cabe `delegada por:`, o rótulo mais longo; com menos, a linha dele sai torta.
    let row = |k: &str, v: String| outln!("{:<13} {v}", format!("{k}:").dimmed());
    row("id", t.id.to_string());
    row("agent", t.spec.agent.label().to_string());
    row("função", t.spec.role.clone().unwrap_or("-".into()));
    row("status", status_label(t.status));
    if let Some(w) = t.waiting {
        row("esperando", waiting_text(w).to_owned());
    }
    for (k, v) in start_rows(t) {
        row(k, v);
    }
    for ask in asks {
        row("pede", ask.yellow().to_string());
    }
    row("diretório", t.spec.cwd.clone());
    if let Some(w) = &t.worktree {
        let state = match w.state {
            av_core::WorktreeState::Active => "ativa",
            av_core::WorktreeState::Merged => "mesclada",
            av_core::WorktreeState::Discarded => "descartada",
        };
        let pending = if w.cleanup_pending { ", falta remover a pasta" } else { "" };
        row("worktree", format!("{} ({state}{pending}) em {}", w.branch, w.path));
    }
    row("autonomia", autonomy_text(t.spec.autonomy).to_owned());
    if let Some(m) = &t.spec.model {
        row("modelo", match model_name {
            Some(name) if name != m => format!("{name} ({m})"),
            _ => m.clone(),
        });
    }
    if let Some(e) = t.effort_used.as_ref().or(t.spec.effort.as_ref()) {
        row("esforço", if t.spec.effort.is_some() { e.clone() } else { format!("{e} (padrão da CLI)") });
    }
    row("criada", local(t.created_at));
    row("duração", elapsed(t));
    if let Some(s) = &t.session_id {
        row("sessão", s.clone());
    }
    if let Some(c) = t.cost_usd {
        let note = if t.cost_estimated { " (estimado pelos tokens)" } else { "" };
        row("custo", format!("US$ {c:.4}{note}"));
    }
    if let Some(c) = t.api_equivalent_usd {
        row("pela API", format!("~US$ {c:.4} (plano por assinatura, não é gasto)"));
    }
    if let Some(tokens) = t.tokens {
        row("tokens", format!("{} de entrada · {} de saída", tokens.input, tokens.output));
    }
    if let Some(secs) = t.spec.timeout_secs {
        row("tempo máx.", format!("{secs} s por turno"));
    }
    if let Some(code) = t.exit_code {
        row("exit code", code.to_string());
    }
    if let Some(hint) = t.failure.map(av_core::problems::failure_text) {
        row("causa", hint.to_owned());
    }
    if let Some(r) = t.retry_of {
        row("reenvio de", short(r));
    }
    if let Some(p) = t.parent_id {
        row("delegada por", short(p));
    }
    outln!("\n{}\n{}", "prompt:".dimmed(), strip(&t.spec.shown_prompt()));
    for line in av_core::model::attached(&t.spec.parts) {
        outln!("{}", strip(&format!("- {line}")).dimmed());
    }
    if let Some(s) = &t.summary {
        outln!("\n{}\n{}", "resultado:".dimmed(), strip(&av_core::panels::to_text(s)));
    }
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
    let status = format!("{:<21}", status_text(task.status));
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
        one_line(&task.spec.shown_prompt(), 60)
    ));
    let children: Vec<&Task> = tasks.iter().filter(|t| t.parent_id == Some(task.id)).collect();
    let n = children.len();
    for (i, child) in children.into_iter().enumerate() {
        tree_node(out, tasks, child, &child_prefix, Some(i + 1 == n), focus, color);
    }
}

/// Resultado de `av merge`.
pub fn merged(t: &Task) -> String {
    let wt = t.worktree.as_ref();
    let commit = wt
        .and_then(|w| w.commit.as_deref())
        .map(|c| &c[..c.len().min(8)])
        .unwrap_or("?");
    let branch = wt.map_or("-", |w| w.branch.as_str());
    let cleanup = if wt.is_some_and(|w| w.cleanup_pending) {
        format!("a remoção da worktree e da branch {branch} ficou pendente, e o daemon tenta de novo")
    } else {
        format!("worktree e branch {branch} removidas")
    };
    format!("{} trabalho de {} mesclado no projeto (commit {commit}); {cleanup}", "✔".green(), short(t.id).bold())
}

/// Resultado de `av discard`.
pub fn discarded(t: &Task) -> String {
    let wt = t.worktree.as_ref();
    let branch = wt.map_or("-", |w| w.branch.as_str());
    let cleanup = if wt.is_some_and(|w| w.cleanup_pending) {
        format!("a remoção da pasta e da branch {branch} ficou pendente, e o daemon tenta de novo")
    } else {
        format!("branch {branch} apagada")
    };
    format!("{} worktree de {} descartada; {cleanup}", "✔".yellow(), short(t.id).bold())
}

/// Resumo de `av prune`.
pub fn prune_text(report: &av_core::PruneReport, days: u32) -> String {
    let verb = if report.dry_run { "seriam apagadas" } else { "apagadas" };
    let mut out = format!(
        "{} tarefa(s) com mais de {days} dia(s) {verb}, mais {} subtarefa(s)",
        report.tasks, report.subtasks
    );
    if report.skipped > 0 {
        out.push_str(&format!("; {} pulada(s) porque não deu para apagar agora", report.skipped));
    }
    out
}

/// Onde a busca achou o termo (`SearchHit::kind`).
fn hit_text(kind: &str) -> &str {
    match kind {
        "task" => "tarefa",
        "user_message" => "você",
        "message" => "mensagem",
        "result" => "resultado",
        "error" => "erro",
        "tool_call" => "ferramenta",
        other => other,
    }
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
        let prompt: String = strip(task.spec.shown_prompt().lines().next().unwrap_or("")).chars().take(70).collect();
        let _ = writeln!(out, "{}  {:<21}  {:<11}  {prompt}", short(task.id), status_text(task.status), task.spec.agent.label());
        for hit in &result.hits {
            // As marcas do achado são controles, que o `strip` tira junto com o que veio da CLI: trocadas antes por
            // caracteres de uso privado e pintadas depois.
            let marked = hit.snippet.replace(av_core::store::MARK_START, "\u{e000}").replace(av_core::store::MARK_END, "\u{e001}");
            let snippet = strip(&marked).replace('\n', " ").replace('\u{e000}', on).replace('\u{e001}', off);
            let from = hit.author.as_deref().map(strip);
            let _ = writeln!(out, "    {:<11} {snippet}", from.as_deref().unwrap_or_else(|| hit_text(&hit.kind)));
        }
    }
    out
}

/// As perguntas abertas de uma tarefa (`av answer`), com as opções pela letra.
pub fn questions(open: &[&av_core::questions::AgentQuestion]) {
    outln!("{}", questions_text(open).trim_end());
}

pub fn questions_text(open: &[&av_core::questions::AgentQuestion]) -> String {
    if open.is_empty() {
        return "nenhuma pergunta aberta".into();
    }
    let mut out = String::new();
    for question in open {
        out.push_str(&format!("{} {}\n", format!("#{}", question.number).yellow().bold(), strip(&question.text)));
        if let Some(context) = &question.context {
            out.push_str(&format!("   {}\n", strip(context).dimmed()));
        }
        for (letter, option) in ('A'..).zip(&question.options) {
            let recommended = if question.recommended.as_deref() == Some(letter.encode_utf8(&mut [0; 4])) { " (recomendada)" } else { "" };
            out.push_str(&format!("   {letter}) {}{recommended}\n", strip(option)));
        }
    }
    out
}
