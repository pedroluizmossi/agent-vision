//! O `av doctor`: o que não está bem e o que resolve. As regras são de `av_core::problems`; aqui só se mostra.

use av_core::problems::{ProblemKind, ProblemReport, RemedyAction, Severity};
use owo_colors::OwoColorize;

use super::short;

pub fn doctor(report: &ProblemReport) {
    outln!("{}", problems_text(report).trim_end());
}

/// Uma linha por problema e, embaixo, cada conserto. O reenvio sai como o comando `av` pronto.
pub fn problems_text(report: &ProblemReport) -> String {
    if report.problems.is_empty() {
        return "tudo certo".into();
    }
    let mut out = String::new();
    for problem in &report.problems {
        let mark = match problem.severity {
            Severity::Error => "erro  ".red().to_string(),
            Severity::Warning => "aviso ".yellow().to_string(),
        };
        out.push_str(&format!("{mark} {}\n", problem.text));
        for remedy in &problem.remedies {
            let fix = match (&problem.kind, remedy.action) {
                (ProblemKind::TaskFailed { task, .. }, RemedyAction::Retry) => format!("av retry {}", short(*task)),
                _ => remedy.text(),
            };
            out.push_str(&format!("       {} {fix}\n", "→".dimmed()));
        }
    }
    out
}
