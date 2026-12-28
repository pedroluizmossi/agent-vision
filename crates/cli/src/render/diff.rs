//! Diff da worktree: `av diff` e `av diff --stat`.

use av_core::{FileChange, FileDiff, TaskReview};
use owo_colors::OwoColorize;

use super::{paint, push_line};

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

fn omitted_note(out: &mut String, r: &TaskReview, color: bool) {
    if r.omitted > 0 {
        let note = format!("… {} arquivos ficaram de fora do diff", r.omitted);
        push_line(out, paint(color, &note, |s| s.yellow().to_string()));
    }
}

pub(super) const NO_CHANGES: &str = "nenhuma mudança na worktree\n";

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
        // Dentro de um trecho (`@@`), `--- x` é a linha `-- x` removida, não cabeçalho de arquivo.
        let mut in_hunk = false;
        for line in f.patch.lines() {
            if line.starts_with("diff --git") {
                in_hunk = false;
            } else if line.starts_with("@@") {
                in_hunk = true;
            }
            let painted = if line.starts_with("diff --git") {
                paint(color, line, |s| s.bold().yellow().to_string())
            } else if !in_hunk && HEADERS.iter().any(|p| line.starts_with(p)) {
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
