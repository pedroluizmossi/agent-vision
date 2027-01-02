//! `av workflow`.

use av_core::Project;
use av_core::workflows::{StepRemotePhase, WorkflowRun, WorkflowRunStatus, WorkflowStepRun, WorkflowStepStatus};
use chrono::{DateTime, Utc};
use owo_colors::OwoColorize;
use serde::Deserialize;

use super::{one_line, paint, relative, short, strip, table};

/// O que a lista usa de `GET /api/workflows`.
#[derive(Debug, Deserialize)]
pub struct LibraryWorkflow {
    pub name: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    pub inputs: Vec<LibraryInput>,
    pub errors: Vec<LibraryError>,
}

#[derive(Debug, Deserialize)]
pub struct LibraryInput {
    pub id: String,
    pub required: bool,
}

#[derive(Debug, Deserialize)]
pub struct LibraryError {
    pub message: String,
}

/// O que `av workflow show` usa de `GET /api/workflow-runs/{id}`.
#[derive(Debug, Deserialize)]
pub struct RunDetail {
    pub run: WorkflowRun,
    pub steps: Vec<WorkflowStepRun>,
}

pub fn workflows_text(library: &[LibraryWorkflow], color: bool) -> String {
    if library.is_empty() {
        return format!("{}\n", paint(color, "nenhum workflow (crie um pelo app, em Workflows)", |s| s.dimmed().to_string()));
    }
    let rows: Vec<Vec<String>> = library
        .iter()
        .map(|w| {
            let inputs: Vec<String> = w.inputs.iter().map(|i| format!("{}{}", i.id, if i.required { "*" } else { "" })).collect();
            let about = match w.errors.first() {
                Some(error) => format!("com erro: {}", error.message),
                None => w.title.clone().or_else(|| w.description.clone()).unwrap_or_default(),
            };
            vec![w.name.clone(), if inputs.is_empty() { "-".into() } else { inputs.join(", ") }, one_line(&about, 80)]
        })
        .collect();
    table(&[("NOME", false), ("ENTRADAS", false), ("O QUE FAZ", false)], &rows, color)
}

fn status(status: WorkflowRunStatus) -> &'static str {
    match status {
        WorkflowRunStatus::Running => "rodando",
        WorkflowRunStatus::WaitingHuman => "espera você",
        WorkflowRunStatus::Succeeded => "terminou",
        WorkflowRunStatus::Failed => "falhou",
        WorkflowRunStatus::Cancelled => "cancelada",
    }
}

pub fn workflow_runs_text(runs: &[WorkflowRun], projects: &[Project], now: DateTime<Utc>, color: bool) -> String {
    if runs.is_empty() {
        return format!("{}\n", paint(color, "nenhuma execução (rode uma com `av workflow run <nome>`)", |s| s.dimmed().to_string()));
    }
    let rows: Vec<Vec<String>> = runs
        .iter()
        .map(|run| {
            let project = projects.iter().find(|p| p.id == run.project).map_or("-", |p| p.name.as_str());
            vec![short(run.id), status(run.status).into(), relative(run.started_at, now), project.into(), one_line(run.label(), 60)]
        })
        .collect();
    table(&[("ID", false), ("STATUS", false), ("COMEÇOU", false), ("PROJETO", false), ("WORKFLOW", false)], &rows, color)
}

fn step_mark(status: WorkflowStepStatus) -> &'static str {
    match status {
        WorkflowStepStatus::Pending => "·",
        WorkflowStepStatus::Running => "●",
        WorkflowStepStatus::Succeeded => "✓",
        WorkflowStepStatus::Failed => "✗",
        WorkflowStepStatus::Skipped => "-",
        WorkflowStepStatus::Cancelled => "■",
    }
}

/// Em que pé está um passo em outra máquina.
fn phase(phase: StepRemotePhase) -> &'static str {
    match phase {
        StepRemotePhase::Sending => "enviando o código",
        StepRemotePhase::Running => "rodando",
        StepRemotePhase::Receiving => "trazendo o trabalho",
        StepRemotePhase::Done => "pronto lá",
    }
}

/// A execução com um passo por linha: a máquina, se é outra, a saída no começo, o erro inteiro e o que ele ou a pessoa espera.
pub fn workflow_run_text(detail: &RunDetail, color: bool) -> String {
    let mut out = format!("{}\n", super::workflow_opened(&detail.run, color));
    for step in &detail.steps {
        let said = match (&step.error, &step.ask) {
            (Some(error), _) => strip(error),
            (None, Some(ask)) => format!("espera você no app: {}", one_line(&ask.message, 200)),
            (None, None) if let Some(why) = step.waits_for() => format!("à espera: {}", strip(why)),
            (None, None) => step.output.as_deref().map(|output| one_line(output, 100)).unwrap_or_default(),
        };
        let place = step.remote.as_ref().map(|remote| {
            let phase = if step.status.is_finished() { String::new() } else { format!(": {}", phase(remote.phase)) };
            format!(" (em {}{phase})", one_line(&remote.machine_name, 40))
        });
        let name = one_line(step.label.as_deref().unwrap_or(&step.step), 60);
        let line = format!("  {} {name}{}  {said}", step_mark(step.status), place.unwrap_or_default());
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use av_core::workflows::StepRemote;

    #[test]
    fn a_execucao_diz_a_maquina_a_fase_e_o_que_cada_passo_espera() {
        let run = WorkflowRun::new("partes", "", uuid::Uuid::nil(), Default::default());
        let step = |id: &str, status, phase, waiting: Option<&str>| {
            let remote = StepRemote { machine_name: "servidor".into(), phase, waiting: waiting.map(Into::into), ..StepRemote::default() };
            WorkflowStepRun { status, remote: Some(remote), ..WorkflowStepRun::pending(run.id, id) }
        };
        let done = WorkflowStepRun { output: Some("fiz".into()), ..step("contrato", WorkflowStepStatus::Succeeded, StepRemotePhase::Done, Some("velho")) };
        let held = WorkflowStepRun { waiting: Some("o passo `api` está usando a mesma worktree".into()), ..WorkflowStepRun::pending(run.id, "ler") };
        let steps = vec![
            done,
            step("api", WorkflowStepStatus::Running, StepRemotePhase::Sending, Some("a ligação caiu")),
            step("tela", WorkflowStepStatus::Running, StepRemotePhase::Running, None),
            held,
        ];
        let text = workflow_run_text(&RunDetail { run, steps }, false);
        let lines: Vec<&str> = text.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                "  ✓ contrato (em servidor)  fiz",
                "  ● api (em servidor: enviando o código)  à espera: a ligação caiu",
                "  ● tela (em servidor: rodando)",
                "  · ler  à espera: o passo `api` está usando a mesma worktree",
            ]
        );
    }
}
