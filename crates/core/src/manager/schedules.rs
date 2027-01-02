//! Agendamentos no `Manager` (tipos e cálculo em `crate::schedules`; quem acorda na hora é o `scheduler.rs` do
//! daemon). Regras deste arquivo:
//!
//! - **Agendamento é configuração** ([`Manager::save_schedule`]): nome de 1 a [`MAX_NAME`] caracteres, recorrência
//!   conferida (`Recurrence::normalized`; o `once` ligado precisa estar no futuro), pedido até [`MAX_PROMPT`] bytes
//!   (obrigatório na tarefa comum) e alvo que existe (o bot, ou o projeto e o preset). `next_run` é recalculado
//!   quando a recorrência muda, quando o agendamento é ligado ou quando não tinha; desligado fica sem `next_run`.
//! - **Uma coisa por agendamento de cada vez:** disparar, "Rodar agora", editar, apagar e a revisão da subida seguram
//!   `Inner.claims` pelo id do agendamento (antes do `client_ref` do envio, que vem depois na ordem das travas), e
//!   quem decide lê o agendamento com a trava na mão: `enabled` e a recorrência que valem são os de agora.
//! - **Disparar** ([`Manager::fire_schedule`], [`Manager::run_schedule_now`]) abre a execução e grava o resultado por
//!   `Store::update_schedule` (relê na mesma transação). `last_run`, `last_task` e `last_error` são sempre gravados; a
//!   próxima data e o `enabled`, calculados pela recorrência lida sob a trava, só se o agendamento não mudou desde a
//!   leitura (`updated_at`). O disparo marcado leva o `client_ref` `schedule:{id}:{hora marcada}`: cair entre abrir a
//!   tarefa e gravar não abre outra na volta.
//! - **Alvo `bot`** passa por `Manager::bot_run` (origem `schedule`; o bot pausado recusa); **alvo
//!   `task`** monta a tarefa pelo preset (ou pelos padrões do projeto), na pasta do projeto (as instruções dele
//!   entram pelo `prepare_spec`), e leva `meta` `schedule.id` e `schedule.name`.
//! - **Alvo `workflow`** roda como o usuário (`WorkflowOrigin::Schedule`), com as entradas guardadas, que são conferidas ao
//!   salvar. A execução fica em `last_workflow`, no lugar de `last_task`; a hora marcada também dá sempre na mesma execução.
//! - **`skip_if_running`:** com qualquer tarefa ou execução do agendamento ainda sem `is_settled`, o disparo marcado só avança a data e grava o
//!   aviso em `last_error` ([`SKIPPED`]). O "Rodar agora" é pedido do usuário e não pula.
//! - **Workflow que saiu da biblioteca:** a vez seguinte desliga o agendamento, com o motivo em `last_error`.
//! - **Alvo apagado** ([`Manager::drop_from_schedules`], chamado por quem apaga bot, projeto e preset): bot ou projeto
//!   apagado desliga na hora os agendamentos que apontam para ele, com [`TARGET_DELETED`] em `last_error`; preset
//!   apagado vira "sem preset" (padrões do projeto) e o agendamento segue ligado. Nunca apaga sozinho. Desligar e
//!   apagar sempre funcionam; ligar ou editar mantendo o alvo apagado é recusado com o motivo. Se o alvo sumir entre
//!   uma coisa e outra, o disparo também desliga (o preset que sumiu, o disparo ignora). Outro erro (bot pausado, por
//!   exemplo) só fica em `last_error`. O `once` se desliga depois de rodar.
//! - **Atrasado** (mais que [`STARTUP_GRACE`] depois da hora marcada: o daemon estava desligado ou o computador
//!   suspenso): com `catch_up`, roda uma vez; sem ele, não roda, só ganha a próxima data (o `once` se desliga) e grava
//!   [`MISSED`]. A regra é uma só ([`is_late`]), no disparo e na subida ([`Manager::resume_schedules`]).
//! - A hora é a do computador (`chrono::Local`).

use std::collections::BTreeMap;

use chrono::{DateTime, Local, Utc};
use uuid::Uuid;

use super::workflows::{Opened, WorkflowOrigin, WorkflowRequest};
use super::{Manager, ManagerError, Result, SubmitOptions};
use crate::bots::{BotRunInput, RunSource};
use crate::model::{MessageOrigin, Task, TaskFilter, TaskSpec};
use crate::store::WorkflowRunFilter;
use crate::schedules::{self, MAX_NAME, MAX_PROMPT, Recurrence, Schedule, ScheduleInput, ScheduleTarget};

/// O aviso do disparo pulado porque a tarefa anterior ainda não terminou.
pub const SKIPPED: &str = "pulado: a anterior ainda roda";
/// O aviso do agendamento desligado porque o bot ou o projeto do alvo foi apagado.
pub const TARGET_DELETED: &str = "o alvo foi apagado: escolha outro bot ou projeto para religar";
/// O aviso da vez perdida: passou da hora com o daemon desligado ou o computador suspenso, sem `catch_up`.
pub const MISSED: &str = "perdido: a hora passou com o daemon desligado ou o computador suspenso";
/// Atraso que ainda conta como "na hora" (o daemon reiniciou ou o relógio acordou um pouco depois da hora marcada).
pub const STARTUP_GRACE: chrono::Duration = chrono::Duration::minutes(2);
/// Execuções de um agendamento numa consulta.
const MAX_RUNS: usize = 200;

fn invalid(message: impl Into<String>) -> ManagerError {
    ManagerError::Invalid(message.into())
}

/// O erro diz que o alvo do agendamento (o bot, ou o projeto da tarefa) não existe mais: ele se desliga. Outro
/// projeto que falte (o de reserva de um bot, por um vínculo antigo) não é o alvo e não desliga o agendamento.
fn target_gone(target: &ScheduleTarget, error: &ManagerError) -> bool {
    match (target, error) {
        (ScheduleTarget::Bot { bot_id, .. }, ManagerError::BotNotFound(id)) => id == bot_id,
        (ScheduleTarget::Task { project_id, .. } | ScheduleTarget::Workflow { project_id, .. }, ManagerError::ProjectNotFound(id)) => {
            id == project_id
        }
        (ScheduleTarget::Workflow { .. }, ManagerError::WorkflowNotFound(_)) => true,
        _ => false,
    }
}

/// Passou da hora marcada `due` mais que a folga e o agendamento não recupera: a vez é perdida.
fn is_late(schedule: &Schedule, due: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    !schedule.catch_up && due + STARTUP_GRACE < now
}

/// Ligado e próxima data depois de usar (ou perder) a vez marcada em `due`: o `once` se desliga.
fn after_due(recurrence: &Recurrence, due: DateTime<Utc>, now: DateTime<Utc>) -> (bool, Option<DateTime<Utc>>) {
    match recurrence {
        Recurrence::Once { .. } => (false, None),
        recurrence => (true, schedules::following(recurrence, Some(due), now, &Local)),
    }
}

/// `last_run`, `last_task` ou `last_workflow` e `last_error` de uma execução aberta (ou recusada).
fn record_result(schedule: &mut Schedule, at: DateTime<Utc>, result: &Result<Opened>) {
    schedule.last_run = Some(at);
    match result {
        Ok(opened) => {
            schedule.last_task = opened.task().map(|task| task.id);
            schedule.last_workflow = opened.workflow().map(|run| run.id);
            schedule.last_error = None;
        }
        Err(e) => schedule.last_error = Some(e.to_string()),
    }
}

/// O que foi apagado, para [`Manager::drop_from_schedules`].
#[derive(Debug, Clone, Copy)]
pub(super) enum DeletedTarget {
    Bot(Uuid),
    Project(Uuid),
    Preset(Uuid),
}

/// O alvo na forma guardada: pedido sem espaços nas pontas, até [`MAX_PROMPT`] bytes e não vazio na tarefa comum.
fn normalized_target(target: ScheduleTarget) -> Result<ScheduleTarget> {
    let prompt = target.prompt().trim().to_owned();
    if prompt.len() > MAX_PROMPT {
        return Err(invalid(format!("o pedido do agendamento passa de {MAX_PROMPT} bytes")));
    }
    match target {
        ScheduleTarget::Bot { bot_id, .. } => Ok(ScheduleTarget::Bot { bot_id, prompt }),
        ScheduleTarget::Task { project_id, preset_id, .. } => {
            if prompt.is_empty() {
                return Err(invalid("o pedido da tarefa agendada não pode ser vazio"));
            }
            Ok(ScheduleTarget::Task { project_id, preset_id, prompt })
        }
        ScheduleTarget::Workflow { project_id, workflow, inputs } => {
            if inputs.values().map(String::len).sum::<usize>() > MAX_PROMPT {
                return Err(invalid(format!("as entradas do agendamento passam de {MAX_PROMPT} bytes")));
            }
            Ok(ScheduleTarget::Workflow { project_id, workflow: workflow.trim().to_owned(), inputs })
        }
    }
}

/// O `client_ref` do disparo marcado: o mesmo agendamento na mesma hora acha a mesma tarefa.
fn fire_ref(schedule: Uuid, due: DateTime<Utc>) -> String {
    format!("schedule:{}:{}", schedule.simple(), due.timestamp())
}

impl Manager {
    /// Todos os agendamentos, na ordem em que nasceram.
    pub fn schedules(&self) -> Result<Vec<Schedule>> {
        self.with_last_status(self.inner.store.schedules()?)
    }

    pub fn schedule(&self, id: Uuid) -> Result<Schedule> {
        let schedule = self.inner.store.schedule(id)?.ok_or(ManagerError::ScheduleNotFound(id))?;
        Ok(self.with_last_status(vec![schedule])?.remove(0))
    }

    /// Preenche `last_status` com o estado de `last_task` agora, numa consulta só para a lista inteira.
    fn with_last_status(&self, mut schedules: Vec<Schedule>) -> Result<Vec<Schedule>> {
        let ids: Vec<Uuid> = schedules.iter().filter_map(|s| s.last_task).collect();
        let statuses = self.inner.store.task_statuses(&ids)?;
        for schedule in &mut schedules {
            schedule.last_status = schedule.last_task.and_then(|id| statuses.get(&id).copied());
            schedule.last_workflow_status = match schedule.last_workflow {
                Some(id) => self.inner.store.workflow_run(id)?.map(|run| run.status),
                None => None,
            };
        }
        Ok(schedules)
    }

    /// O que o usuário mandou, conferido e na forma guardada, com `enabled` decidido. `existing`: o que ele muda.
    pub(super) fn checked_schedule(&self, input: ScheduleInput, existing: Option<&Schedule>, now: DateTime<Utc>) -> Result<ScheduleInput> {
        let name = input.name.trim().to_owned();
        let chars = name.chars().count();
        if chars == 0 || chars > MAX_NAME || name.chars().any(char::is_control) {
            return Err(invalid(format!("o nome do agendamento precisa ter de 1 a {MAX_NAME} caracteres")));
        }
        let recurrence = input.recurrence.normalized().map_err(ManagerError::Invalid)?;
        let target = normalized_target(input.target)?;
        let enabled = input.enabled.or(existing.map(|s| s.enabled)).unwrap_or(true);
        // Desligado não precisa de alvo que exista: dá para desligar o agendamento cujo bot ou projeto foi apagado.
        if enabled {
            self.check_schedule_target(&target, existing.map(|s| &s.target))?;
        }
        if enabled
            && let Recurrence::Once { at } = &recurrence
            && *at <= now
            && existing.is_none_or(|s| s.recurrence != recurrence || !s.enabled)
        {
            return Err(invalid("a data do agendamento já passou"));
        }
        Ok(ScheduleInput { name, enabled: Some(enabled), recurrence, target, ..input })
    }

    /// Cria (`id` vazio) ou altera um agendamento.
    pub fn save_schedule(&self, id: Option<Uuid>, input: ScheduleInput) -> Result<Schedule> {
        self.save_schedule_over(id, input, None)
    }

    /// Altera o agendamento só se ele ainda é o `seen`: aprovar um pedido do assistente não desfaz o que o usuário mudou depois dele.
    pub(super) fn save_seen_schedule(&self, id: Uuid, input: ScheduleInput, seen: &ScheduleInput) -> Result<Schedule> {
        self.save_schedule_over(Some(id), input, Some(seen))
    }

    fn save_schedule_over(&self, id: Option<Uuid>, input: ScheduleInput, seen: Option<&ScheduleInput>) -> Result<Schedule> {
        // Com a trava, ninguém dispara nem grava no meio: `existing` é o estado de agora.
        let _claim = id.map(|id| self.inner.claims.lock(id));
        let now = Utc::now();
        let existing = id.map(|id| self.schedule(id)).transpose()?;
        if let (Some(seen), Some(existing)) = (seen, &existing)
            && existing.input() != *seen
        {
            return Err(ManagerError::Conflict("o agendamento mudou desde o pedido: peça de novo".into()));
        }
        let ScheduleInput { name, enabled, recurrence, target, catch_up, skip_if_running } = self.checked_schedule(input, existing.as_ref(), now)?;
        let enabled = enabled.unwrap_or(true);
        let apply = |schedule: &mut Schedule| {
            let recalc = schedule.recurrence != recurrence || !schedule.enabled || schedule.next_run.is_none();
            schedule.name = name.clone();
            schedule.enabled = enabled;
            schedule.recurrence = recurrence.clone();
            if schedule.target != target {
                schedule.last_error = None;
            }
            schedule.target = target.clone();
            schedule.catch_up = catch_up.unwrap_or(schedule.catch_up);
            schedule.skip_if_running = skip_if_running.unwrap_or(schedule.skip_if_running);
            if !enabled {
                schedule.next_run = None;
            } else if recalc {
                schedule.next_run = schedules::next_after(&schedule.recurrence, now, &Local);
            }
        };
        match id {
            Some(id) => {
                let (saved, ()) = self.inner.store.update_schedule(id, apply)?.ok_or(ManagerError::ScheduleNotFound(id))?;
                Ok(self.with_last_status(vec![saved])?.remove(0))
            }
            None => {
                let mut schedule = Schedule {
                    id: Uuid::new_v4(),
                    name: String::new(),
                    enabled: false,
                    recurrence: recurrence.clone(),
                    target: target.clone(),
                    catch_up: false,
                    skip_if_running: true,
                    next_run: None,
                    last_run: None,
                    last_task: None,
                    last_status: None,
                    last_workflow: None,
                    last_workflow_status: None,
                    last_error: None,
                    created_at: now,
                    updated_at: now,
                };
                apply(&mut schedule);
                self.inner.store.insert_schedule(&schedule)?;
                Ok(schedule)
            }
        }
    }

    pub fn delete_schedule(&self, id: Uuid) -> Result<()> {
        let _claim = self.inner.claims.lock(id);
        if !self.inner.store.delete_schedule(id)? {
            return Err(ManagerError::ScheduleNotFound(id));
        }
        Ok(())
    }

    /// As tarefas que o agendamento abriu (`meta` `schedule.id`), das mais recentes para as mais antigas.
    pub fn schedule_runs(&self, id: Uuid, limit: usize) -> Result<Vec<Task>> {
        self.schedule(id)?;
        let meta = [("schedule.id".to_owned(), id.to_string())];
        self.list_tasks_with_meta(limit.clamp(1, MAX_RUNS), None, &TaskFilter::default(), &meta, None)
    }

    /// Os agendamentos ligados com a hora marcada em `now` ou antes.
    pub fn due_schedules(&self, now: DateTime<Utc>) -> Result<Vec<Schedule>> {
        let mut due: Vec<Schedule> = self
            .schedules()?
            .into_iter()
            .filter(|s| s.enabled && s.next_run.is_some_and(|at| at <= now))
            .collect();
        due.sort_by_key(|s| s.next_run);
        Ok(due)
    }

    /// Dispara o agendamento se ele ainda estiver ligado e vencido em `now`: abre a execução (ou pula, com
    /// `skip_if_running` ou atrasado sem `catch_up`) e grava o resultado e a próxima data. Erro do alvo fica em
    /// `last_error` e não volta como erro; `None` quando nada foi aberto.
    pub fn fire_schedule(&self, id: Uuid, now: DateTime<Utc>) -> Result<Option<Opened>> {
        let _claim = self.inner.claims.lock(id);
        let schedule = self.schedule(id)?;
        let Some(due) = schedule.next_run.filter(|at| schedule.enabled && *at <= now) else {
            return Ok(None);
        };
        let next = after_due(&schedule.recurrence, due, now);
        if is_late(&schedule, due, now) {
            self.record_fire(&schedule, next, |s| s.last_error = Some(MISSED.into()))?;
            return Ok(None);
        }
        if schedule.skip_if_running && self.schedule_still_running(&schedule)? {
            self.record_fire(&schedule, next, |s| s.last_error = Some(SKIPPED.into()))?;
            return Ok(None);
        }
        let result = self.launch_schedule(&schedule, Some(fire_ref(id, due)));
        let next = match &result {
            Err(e) if target_gone(&schedule.target, e) => (false, None),
            _ => next,
        };
        self.record_fire(&schedule, next, |s| record_result(s, now, &result))?;
        if let Err(e) = &result {
            tracing::warn!(schedule = %id, "o agendamento não abriu a execução: {e}");
        }
        Ok(result.ok())
    }

    /// "Rodar agora": abre a execução já, ligado ou não, sem mexer na próxima data. O erro do alvo volta (e fica em
    /// `last_error`).
    pub fn run_schedule_now(&self, id: Uuid) -> Result<Opened> {
        let _claim = self.inner.claims.lock(id);
        let schedule = self.schedule(id)?;
        let result = self.launch_schedule(&schedule, None);
        let next = match &result {
            Err(e) if target_gone(&schedule.target, e) => (false, None),
            _ => (schedule.enabled, schedule.next_run),
        };
        self.record_fire(&schedule, next, |s| record_result(s, Utc::now(), &result))?;
        result
    }

    /// Na subida do daemon: o que venceu com ele desligado segue a regra do atraso ([`is_late`]: com `catch_up` fica
    /// vencido para a primeira volta, sem ele perde a vez com [`MISSED`]); ligado sem próxima data ganha uma. Devolve
    /// quantos mudaram.
    pub fn resume_schedules(&self, now: DateTime<Utc>) -> Result<usize> {
        let mut changed = 0;
        for listed in self.schedules()? {
            if !listed.enabled {
                continue;
            }
            match listed.next_run {
                Some(due) if is_late(&listed, due, now) => {
                    // O disparo relê sob a trava e, atrasado sem `catch_up`, só perde a vez.
                    self.fire_schedule(listed.id, now)?;
                    changed += 1;
                }
                Some(_) => {}
                None => {
                    let _claim = self.inner.claims.lock(listed.id);
                    let Some(schedule) = self.inner.store.schedule(listed.id)? else { continue };
                    if schedule.enabled && schedule.next_run.is_none() {
                        let next = (true, schedules::next_after(&schedule.recurrence, now, &Local));
                        self.record_fire(&schedule, next, |_| {})?;
                        changed += 1;
                    }
                }
            }
        }
        Ok(changed)
    }

    /// Grava o resultado de um disparo lido como `read`: `last` sempre; `next` (ligado e próxima data) só se o
    /// agendamento não mudou desde a leitura. Quem chama segura a trava do agendamento.
    fn record_fire(
        &self,
        read: &Schedule,
        next: (bool, Option<DateTime<Utc>>),
        last: impl FnOnce(&mut Schedule),
    ) -> Result<()> {
        self.inner.store.update_schedule(read.id, |s| {
            if s.updated_at == read.updated_at {
                (s.enabled, s.next_run) = next;
            }
            last(s);
        })?;
        Ok(())
    }

    /// Alguma tarefa do agendamento ainda não terminou (apagada conta como terminada). Não basta olhar a última: a do
    /// "Rodar agora" pode acabar antes da marcada que já rodava.
    fn schedule_still_running(&self, schedule: &Schedule) -> Result<bool> {
        let open = WorkflowRunFilter { origin: Some(schedule.id), open: true, limit: Some(1), ..WorkflowRunFilter::default() };
        if schedule.last_workflow.is_some() && !self.inner.store.workflow_runs(&open)?.is_empty() {
            return Ok(true);
        }
        let meta = [("schedule.id".to_owned(), schedule.id.to_string())];
        let active = TaskFilter { active: true, ..TaskFilter::default() };
        Ok(!self.list_tasks_with_meta(1, None, &active, &meta, None)?.is_empty())
    }

    /// O alvo existe: o bot, ou o projeto e o preset. Mantido igual ao gravado (`stored`) e apagado, a recusa diz o
    /// que fazer; um alvo novo que não existe é o `404` de sempre.
    fn check_schedule_target(&self, target: &ScheduleTarget, stored: Option<&ScheduleTarget>) -> Result<()> {
        let kept = stored == Some(target);
        let gone = |what: &str, error: ManagerError| {
            if kept { invalid(format!("{what} deste agendamento foi apagado; escolha outro alvo ou desligue")) } else { error }
        };
        match target {
            ScheduleTarget::Bot { bot_id, .. } => match self.bot(*bot_id) {
                Err(ManagerError::BotNotFound(_)) => Err(gone("o bot", ManagerError::BotNotFound(*bot_id))),
                other => other.map(|_| ()),
            },
            ScheduleTarget::Task { project_id, preset_id, .. } => {
                if !self.projects()?.iter().any(|p| p.id == *project_id) {
                    return Err(gone("o projeto", ManagerError::ProjectNotFound(*project_id)));
                }
                if let Some(preset) = preset_id
                    && !self.presets()?.iter().any(|p| p.id == *preset)
                {
                    return Err(gone("o preset", ManagerError::PresetNotFound(*preset)));
                }
                Ok(())
            }
            ScheduleTarget::Workflow { project_id, workflow, inputs } => {
                if !self.projects()?.iter().any(|p| p.id == *project_id) {
                    return Err(gone("o projeto", ManagerError::ProjectNotFound(*project_id)));
                }
                match self.check_workflow_call(workflow, inputs) {
                    Err(e @ ManagerError::WorkflowNotFound(_)) => Err(gone("o workflow", e)),
                    other => other.map(|_| ()),
                }
            }
        }
    }

    /// Quem apaga um bot, projeto ou preset chama depois (sem trava na mão): bot ou projeto apagado desliga os
    /// agendamentos que apontam para ele, com [`TARGET_DELETED`]; preset apagado sai do alvo (fica "sem preset") e o
    /// agendamento segue como estava. Falha só vai para o log, como em `drop_from_bots`.
    pub(super) fn drop_from_schedules(&self, gone: DeletedTarget) {
        let hit = |target: &ScheduleTarget| match (gone, target) {
            (DeletedTarget::Bot(id), ScheduleTarget::Bot { bot_id, .. }) => *bot_id == id,
            (DeletedTarget::Project(id), ScheduleTarget::Task { project_id, .. } | ScheduleTarget::Workflow { project_id, .. }) => {
                *project_id == id
            }
            (DeletedTarget::Preset(id), ScheduleTarget::Task { preset_id, .. }) => *preset_id == Some(id),
            _ => false,
        };
        let schedules = match self.schedules() {
            Ok(schedules) => schedules,
            Err(e) => return tracing::warn!("não deu para ler os agendamentos depois de apagar {gone:?}: {e}"),
        };
        for schedule in schedules.into_iter().filter(|s| hit(&s.target)) {
            let _claim = self.inner.claims.lock(schedule.id);
            let updated = self.inner.store.update_schedule(schedule.id, |s| {
                if !hit(&s.target) {
                    return;
                }
                match (gone, &mut s.target) {
                    (DeletedTarget::Preset(_), ScheduleTarget::Task { preset_id, .. }) => *preset_id = None,
                    _ => {
                        s.enabled = false;
                        s.next_run = None;
                        s.last_error = Some(TARGET_DELETED.into());
                    }
                }
            });
            if let Err(e) = updated {
                tracing::warn!(schedule = %schedule.id, "não deu para tirar {gone:?} do agendamento: {e}");
            }
        }
    }

    /// Abre a execução do agendamento: a do bot, a tarefa comum ou o workflow.
    fn launch_schedule(&self, schedule: &Schedule, client_ref: Option<String>) -> Result<Opened> {
        if let ScheduleTarget::Workflow { project_id, workflow, inputs } = &schedule.target {
            let inputs = inputs.clone().into_iter().collect();
            let request = WorkflowRequest::new(*project_id, workflow, inputs, WorkflowOrigin::Schedule(schedule.id));
            return Ok(Opened::Workflow(Box::new(self.run_workflow(WorkflowRequest { client_ref, ..request })?)));
        }
        self.launch_schedule_task(schedule, client_ref).map(|task| Opened::Task(Box::new(task)))
    }

    fn launch_schedule_task(&self, schedule: &Schedule, client_ref: Option<String>) -> Result<Task> {
        match &schedule.target {
            ScheduleTarget::Workflow { .. } => unreachable!("o alvo `workflow` abre uma execução, e não uma tarefa"),
            ScheduleTarget::Bot { bot_id, prompt } => self.bot_run(
                *bot_id,
                BotRunInput {
                    prompt: prompt.clone(),
                    project_id: None,
                    source: RunSource::Schedule,
                    schedule_id: Some(schedule.id),
                    client_ref,
                    pull: None,
                    parent_id: None,
                    context: false,
                    continue_id: None,
                    ..BotRunInput::default()
                },
            ),
            ScheduleTarget::Task { project_id, preset_id, prompt } => {
                let project = self
                    .projects()?
                    .into_iter()
                    .find(|p| p.id == *project_id)
                    .ok_or(ManagerError::ProjectNotFound(*project_id))?;
                let presets = self.presets()?;
                let preset = match preset_id {
                    // O preset que sumiu vale como "sem preset" (o apagar já tira do alvo; isto cobre a corrida).
                    Some(id) => presets.iter().find(|p| p.id == *id),
                    // O preset padrão do projeto, se ainda existir.
                    None => project.defaults.preset_id.and_then(|id| presets.iter().find(|p| p.id == id)),
                };
                let defaults = &project.defaults;
                // O preset e o projeto pedem worktree "quando der": fora de um repositório com commits, roda na pasta.
                let wants_worktree = preset.map(|p| p.isolated).or(defaults.isolated).unwrap_or(false);
                let isolated = wants_worktree
                    && !matches!(crate::git::check_worktree(std::path::Path::new(&project.path)), Err(crate::git::GitError::Invalid(_)));
                let spec = TaskSpec {
                    base_branch: None,
                    shared_dirs: Vec::new(),
                    panels: false,
                    agent: self.pick_agent(preset, &project)?,
                    prompt: prompt.clone(),
                    cwd: project.path.clone(),
                    role: None,
                    model: None,
                    effort: None,
                    // Ninguém aprova nada numa execução agendada.
                    autonomy: preset.map(|p| p.autonomy).or(defaults.autonomy).unwrap_or_default(),
                    isolated,
                    source: None,
                    related: Vec::new(),
                    preset_id: preset.map(|p| p.id),
                    instructions: None,
                    delegates_to: None,
                    after: None,
                    start_at: None,
                    repeat_daily: false,
                    auto_retry: 0,
                    review_with: None,
                    review_of: None,
                    criteria: Vec::new(),
                    timeout_secs: None,
                    chat: false,
                    chat_kind: Default::default(),
                    mcp_servers: Vec::new(),
                    plugin_tools: Vec::new(),
                    connections: None,
                    skills: None,
                    account: None,
                    chosen_by: None,
                    parts: Vec::new(),
                };
                let meta = BTreeMap::from([
                    ("schedule.id".to_owned(), schedule.id.to_string()),
                    ("schedule.name".to_owned(), schedule.name.clone()),
                ]);
                let options = SubmitOptions { meta, client_ref, origin: Some(MessageOrigin::Automation), ..SubmitOptions::default() };
                self.submit_with(spec, options).map(|(task, _)| task)
            }
        }
    }
}
