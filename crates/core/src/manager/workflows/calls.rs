//! Os passos `http` e `command` no motor (WF-9; a montagem e a leitura ficam em `crate::workflows::call`).
//!
//! - **Quem executa é o daemon**, pela mesma porta do passo `tool` ([`super::WorkflowSteps`], posta na subida por
//!   `Manager::set_workflow_steps`); sem ela, o passo falha com o motivo. O passo não abre tarefa: fica `running` sem
//!   tarefa enquanto o daemon roda a chamada, e o fim volta por `Manager::workflow_step_finished`, que pega a trava
//!   da execução, confere a linha e chega aqui ([`Manager::call_finished_locked`]). A chamada ocupa vaga do
//!   `max_parallel` como uma tarefa.
//! - **O fim de uma chamada só vale para a linha que a abriu** (mesma rodada, ainda `running`): o que chega depois de
//!   um Refazer, de um cancelamento ou do fim da execução é descartado. O fim da execução avisa o daemon
//!   (`WorkflowSteps::cancel`), que interrompe a chamada.
//! - **Queda do daemon no meio:** a chamada que só lê (`effects` sem escrita e, no `http`, método GET, HEAD ou
//!   OPTIONS) roda de novo; a que pode ter escrito falha, para não repetir um efeito.
//! - O `command` roda na worktree do passo citado em `worktree:` ou na que chega a ele, como um passo de agent
//!   (`folders.rs`); sem nenhuma, na pasta do projeto. Nada daqui loga o pedido ou a resposta: só o passo e o fim.

use std::collections::HashMap;
use std::path::PathBuf;

use uuid::Uuid;

use super::folders::Folder;
use super::{Active, ExternalRequest, ExternalResult, ExternalStep, Outcome, Ready};
use crate::manager::{Manager, Result};
use crate::workflows::call;
use crate::workflows::{self, Context, HttpMethod, StepKind, WorkflowRun, WorkflowStepRun, WorkflowStepStatus};

impl Manager {
    /// Abre a chamada de um passo `http` ou `command` pronto (veja o `//!`).
    pub(super) fn start_call_locked(
        &self,
        active: &Active,
        run: &WorkflowRun,
        step: &workflows::Step,
        mut row: WorkflowStepRun,
        ctx: &Context,
        rows: &HashMap<String, WorkflowStepRun>,
    ) -> Result<Ready> {
        let fail = |mgr: &Manager, row: WorkflowStepRun, why: String| mgr.done(active, run.id, row, Outcome::Failed(why));
        let mut wt_owner = None;
        let request = match &step.kind {
            StepKind::Http(http) => match call::http_call(http, ctx) {
                Ok(request) => ExternalRequest::Http(request),
                Err(e) => return fail(self, row, e),
            },
            StepKind::Command(command) => {
                let i = active.workflow.step_index(&step.id).expect("o passo é do workflow");
                let (cwd, owner) = match self.command_folder(active, rows, i, command.worktree.as_deref()) {
                    Ok((cwd, owner)) => (PathBuf::from(cwd), owner),
                    Err(e) => return fail(self, row, e),
                };
                wt_owner = owner;
                match call::command_call(command, ctx, cwd) {
                    Ok(request) => ExternalRequest::Command(request),
                    Err(e) => return fail(self, row, e),
                }
            }
            _ => return fail(self, row, "o passo não é `http` nem `command`".into()),
        };
        let Some(port) = self.workflow_steps() else {
            return fail(self, row, "este daemon não executa passos `http` e `command`".into());
        };
        if let Some(owner) = wt_owner {
            let folder = Folder::Open { owner, dir: String::new(), carry: Vec::new() };
            if !self.hold_folder(active, &mut row, &folder, false)? {
                return Ok(Ready::Busy);
            }
            row.worktrees = vec![owner];
        }
        row.status = WorkflowStepStatus::Running;
        self.save_step(&row)?;
        // A porta não bloqueia nem chama o `Manager` de volta na mesma pilha (a trava da execução está na mão).
        port.start(self, ExternalStep { run: run.id, step: step.id.clone(), round: row.round, request });
        tracing::info!(run = %run.id, step = %step.id, "chamada do passo começou");
        Ok(Ready::Done(Vec::new()))
    }

    /// O fim de uma chamada, com a trava da execução e a linha já conferida (`external_finished_locked`): grava e
    /// avança.
    pub(super) fn call_finished_locked(
        &self,
        active: &Active,
        run: Uuid,
        step: &workflows::Step,
        row: WorkflowStepRun,
        result: ExternalResult,
    ) -> Result<Vec<Uuid>> {
        tracing::info!(run = %run, step = %step.id, ok = !matches!(result, ExternalResult::Failed(_)), "chamada do passo terminou");
        let done = match (&step.kind, result) {
            (_, ExternalResult::Failed(error)) => Err(error),
            (StepKind::Http(http), ExternalResult::Http(reply)) => call::http_outcome(http, &step.outputs, reply),
            (StepKind::Command(_), ExternalResult::Command(reply)) => call::command_outcome(&step.outputs, reply),
            _ => Err("o daemon devolveu a resposta de outro tipo de passo".into()),
        };
        let outcome = match done {
            Ok(done) => Outcome::Succeeded { text: done.text, json: None, outputs: Some(serde_json::Value::Object(done.outputs)) },
            Err(error) => Outcome::Failed(error),
        };
        let live = self.record_locked(active, run, row, outcome)?;
        if !live.is_empty() || self.workflow_run(run)?.run.status.is_finished() {
            return Ok(live);
        }
        self.advance_locked(active, run)
    }

    /// Na subida: a chamada que o daemon interrompeu roda de novo se só lê; a que pode ter escrito falha.
    pub(super) fn call_interrupted_locked(&self, active: &Active, run: Uuid, mut row: WorkflowStepRun) -> Result<Vec<Uuid>> {
        let Some(step) = active.workflow.step(&row.step) else { return Ok(Vec::new()) };
        if repeatable(step) {
            tracing::info!(run = %run, step = %row.step, "chamada interrompida pelo reinício roda de novo");
            row.status = WorkflowStepStatus::Pending;
            row.started_at = None;
            self.save_step(&row)?;
            return Ok(Vec::new());
        }
        let why = "o daemon reiniciou durante a chamada; ela pode ter tido efeito, então não roda de novo".to_owned();
        self.record_locked(active, run, row, Outcome::Failed(why))
    }
}

/// Se a chamada pode rodar de novo sem repetir um efeito.
fn repeatable(step: &workflows::Step) -> bool {
    if step.effects().is_none_or(|e| e.writes()) {
        return false;
    }
    match &step.kind {
        StepKind::Http(h) => matches!(h.method, HttpMethod::Get | HttpMethod::Head | HttpMethod::Options),
        StepKind::Command(_) => true,
        _ => false,
    }
}
