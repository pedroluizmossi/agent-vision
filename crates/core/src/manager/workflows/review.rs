//! A revisão dentro do passo (`review:`): quem fez termina, outro agent confere na mesma pasta, e os problemas voltam a quem
//! fez, na mesma conversa, até a ficha aprovar.
//!
//! - **O passo só acaba com a revisão resolvida.** Até lá a linha segue `running`, com [`StepReview`] dizendo a fase, e a
//!   saída de quem fez já fica guardada nela. Num laço, isso vale para cada item.
//! - **Quem revisa é uma tarefa à parte**, com a marca [`META_REVIEW`], que dá a ela a `finish_review`. É a mesma do começo ao
//!   fim: depois de uma correção, ela recebe uma mensagem e confere de novo.
//! - **O trabalho não se perde por causa da revisão.** Ela falhar, acabar sem dizer nada ou gastar as correções é resolvido
//!   pelo `on_reject`: por padrão, a pessoa decide com os problemas à vista. O revisor que falha é aberto de novo uma vez.
//! - **A pergunta à pessoa** fica na linha do passo (ou do item), como a de um `confirm`, e tem as mesmas respostas. Refazer
//!   manda o comentário a quem fez e recomeça a conta das correções.
//! - O que os agents dizem um do outro vai como dado.

use super::*;
use crate::review_form::{self, ReviewForm};
use crate::workflows::{AgentStep, AskReason, ReviewPhase, ReviewReject, ReviewSpec, Step, WorkflowCause};

/// Chave de `meta` da tarefa que revisa um passo: o id da tarefa revisada.
pub(in crate::manager) const META_REVIEW: &str = "workflow-run.review";

/// O que decide o destino de um trabalho já feito.
enum Verdict {
    Approved,
    /// Problemas que ainda dá para mandar consertar.
    Fix(ReviewForm),
    /// Ninguém conserta sozinho: vale o `on_reject`.
    Stuck(AskReason),
}

fn succeeded(row: &WorkflowStepRun) -> Outcome {
    Outcome::Succeeded { text: row.output.clone().unwrap_or_default(), json: row.output_json.clone(), outputs: row.outputs.clone() }
}

impl Manager {
    /// Quem fez terminou bem: guarda a resposta e chama a revisão. Com a trava da execução na mão.
    pub(super) fn review_work_locked(&self, active: &Active, run: Uuid, step: &Step, mut row: WorkflowStepRun, worker: &Task, done: Outcome) -> Result<Vec<Uuid>> {
        if let Outcome::Succeeded { text, json, outputs } = done {
            row.set_output(&text, json);
            row.outputs = outputs;
        }
        row.error = None;
        // A pessoa mexeu na conversa com a pergunta aberta: ela continua decidindo, com a resposta de agora.
        if row.ask.is_some() {
            self.save_step(&row)?;
            return Ok(Vec::new());
        }
        let Some(spec) = step.agent().and_then(|a| a.review.as_ref()) else { return self.record_locked(active, run, row.clone(), succeeded(&row)) };
        if !spec.has_agent() {
            return self.ask_person_locked(active, run, step, row, AskReason::Ready);
        }
        let mut review = row.review.take().unwrap_or_default();
        review.phase = ReviewPhase::Reviewing;
        row.review = Some(review.clone());
        self.review_starts(&mut row);
        self.save_step(&row)?;
        if let Some(reviewer) = review.task {
            let message = format!(
                "O trabalho que você revisou foi corrigido. Confira de novo o que você apontou e o que mudou, nesta mesma pasta, sem editar \
                 nada. A resposta de quem corrigiu:\n{}{}\n\n{}",
                data_block(row.output.as_deref().unwrap_or_default()),
                asked_note(&review.asked),
                review_form::how_to_finish()
            );
            match self.send_message(reviewer, message) {
                // Ocupado: o fim do turno que está aberto é lido do mesmo jeito.
                Ok(_) | Err(ManagerError::Busy(_)) => return Ok(Vec::new()),
                Err(e) => tracing::info!(run = %run, step = %row.step, "a conversa da revisão não continua ({e}); abre outra"),
            }
        }
        self.open_reviewer_locked(active, run, step, spec, row, worker)
    }

    fn open_reviewer_locked(&self, active: &Active, run_id: Uuid, step: &Step, spec: &ReviewSpec, mut row: WorkflowStepRun, worker: &Task) -> Result<Vec<Uuid>> {
        let here = row.remote.is_some().then(|| self.seen_from_here(active, &row, worker));
        let worker = here.as_ref().unwrap_or(worker);
        let opened = (|| -> std::result::Result<Task, String> {
            let run = self.workflow_run(run_id).map_err(|e| e.to_string())?.run;
            let ctx = self.item_context(active, &run, step, &row.step)?;
            let level = match &spec.level {
                Some(level) => {
                    let template = workflows::Template::parse(level).map_err(|e| e.message)?;
                    Some(template.render_raw(&ctx).map_err(|e| e.to_string())?.parse::<ModelLevel>()?)
                }
                None => None,
            };
            let extra = match &spec.prompt {
                Some(prompt) => format!("\n\n{}", workflows::interpolate(prompt, &ctx).map_err(|e| format!("o pedido da revisão não pôde ser montado: {e}"))?),
                None => String::new(),
            };
            let isolated = row.worktrees.last().copied();
            let look = match isolated {
                Some(_) => "Para ver o que mudou, use a ferramenta `changes` do agent-vision: parte pode já estar em commits.",
                None => "Veja o que mudou na própria pasta (`git diff`, se ela for um repositório).",
            };
            let prompt = format!(
                "Revise o trabalho que outro agent acabou de fazer nesta pasta. Confira se ele faz o que foi pedido, rode os testes e os \
                 comandos que ajudarem, e não edite arquivos. Não faça perguntas: o que só a pessoa pode decidir entra como \
                 problema na ficha. {look}{extra}\n\nO pedido que ele recebeu:\n{}\n\nA resposta dele:\n{}{}\n\n{}",
                data_block(&worker.spec.prompt),
                data_block(row.output.as_deref().unwrap_or_default()),
                asked_note(row.review.as_ref().map_or(&[], |review| &review.asked)),
                review_form::how_to_finish()
            );
            let prompt = match isolated {
                Some(_) => format!("{prompt}{}", folders::path_note(&active.project.path, &worker.spec.prompt)),
                None => prompt,
            };
            // Quem revisa vai até onde quem fez podia ir: rodar os testes pede o mesmo teto.
            let agent = AgentStep {
                level: spec.level.clone(),
                agent: spec.agent,
                preset: spec.preset.clone(),
                model: spec.model.clone(),
                effort: spec.effort.clone(),
                permission: step.permission().unwrap_or_default(),
                timeout_secs: spec.timeout_secs,
                ..AgentStep::default()
            };
            let mut task = self.step_spec(active, step, &agent, level, prompt).map_err(|e| e.to_string())?;
            task.cwd = worker.run_dir().to_owned();
            let mut meta = BTreeMap::from([
                (META_RUN.to_owned(), run_id.to_string()),
                (META_STEP.to_owned(), row.step.clone()),
                (META_NAME.to_owned(), run.label().to_owned()),
                (META_REVIEW.to_owned(), worker.id.to_string()),
            ]);
            if let Some(owner) = isolated {
                meta.insert(META_WORKTREE.to_owned(), owner.to_string());
            }
            let review = row.review.clone().unwrap_or_default();
            // Cada conversa de revisão deste passo tem o próprio `client_ref`: repetir o envio devolve a mesma.
            let client_ref = format!("{}:v{}{}", row_client_ref(run_id, &row), review.rounds, if review.reopened { "b" } else { "" });
            let attachments = step.agent().map(|agent| self.step_attachments(&run, agent)).unwrap_or_default();
            let options = SubmitOptions { client_ref: Some(client_ref), meta, attachments, ..SubmitOptions::default() };
            let (task, created) = self.submit_with(task, options).map_err(|e| e.to_string())?;
            if created {
                let name = row.label.as_deref().or(step.name.as_deref()).unwrap_or(&step.id);
                let title: String = format!("{}: revisão de {name}", run.label()).chars().take(super::super::MAX_TITLE_CHARS).collect();
                if let Err(e) = self.rename_task(task.id, Some(title)) {
                    tracing::warn!(task = %task.id, "não deu para dar nome à tarefa da revisão: {e}");
                }
            }
            Ok(task)
        })();
        match opened {
            Ok(task) => {
                row.review.get_or_insert_default().task = Some(task.id);
                self.save_step(&row)?;
                // O `client_ref` já tinha tarefa, que pode ter assentado sem gancho (uma queda no meio).
                if task.status.is_settled() { self.review_settled_locked(active, run_id, row, &task) } else { Ok(Vec::new()) }
            }
            Err(e) => self.resolve_review_locked(active, run_id, step, row, Verdict::Stuck(AskReason::NotOpened { detail: e })),
        }
    }

    /// O contexto do passo e, num item do laço, com o item dele.
    fn item_context(&self, active: &Active, run: &WorkflowRun, step: &Step, key: &str) -> std::result::Result<Context, String> {
        let rows = self.rows(run.id).map_err(|e| e.to_string())?;
        let mut ctx = self.context(active, run, &rows);
        if let (Some(k), Some(each)) = (split_key(key).1, &step.for_each) {
            let value = loop_items(each, &ctx)?.get(k).cloned().ok_or("a lista do laço mudou no meio")?;
            ctx.item = Some((k, value));
        }
        Ok(ctx)
    }

    /// Um turno de quem revisa acabou.
    pub(super) fn review_settled_locked(&self, active: &Active, run: Uuid, mut row: WorkflowStepRun, reviewer: &Task) -> Result<Vec<Uuid>> {
        let Some(mut review) = row.review.clone().filter(|r| r.phase == ReviewPhase::Reviewing && r.task == Some(reviewer.id)) else {
            return Ok(Vec::new());
        };
        let (approved, form) = self.review_verdict(reviewer)?;
        // Quem reprova e ainda pergunta já disse o que falta: a execução não para na conversa dele.
        let asks = reviewer.asking && reviewer.status.succeeded() && approved.is_none();
        // Enquanto a pessoa responde, ela também pode mexer na pasta.
        self.review_ends(&mut row, !asks);
        if asks {
            row.question = Some(reviewer.id);
            self.hold_deadline(run, &row)?;
            return Ok(Vec::new());
        }
        self.question_answered(active, run)?;
        let (id, _) = split_key(&row.step);
        let Some(step) = active.workflow.step(id) else { return Ok(Vec::new()) };
        if reviewer.status == TaskStatus::Failed && !review.reopened {
            review.reopened = true;
            review.task = None;
            row.review = Some(review);
            self.save_step(&row)?;
            let worker = self.worker_of(active, &row);
            if let (Some(worker), Some(spec)) = (worker, step.agent().and_then(|a| a.review.as_ref())) {
                return self.open_reviewer_locked(active, run, step, spec, row, &worker);
            }
            return self.resolve_review_locked(active, run, step, row, Verdict::Stuck(AskReason::NotFinished));
        }
        // Sem ficha, os problemas estão só no texto dela.
        let in_text = || {
            let text = reviewer.summary.as_deref().unwrap_or_default().trim().trim_end_matches(review_form::CHANGES);
            let problem = cut_chars(text.trim(), 4000).0;
            let finding = review_form::ReviewFinding { severity: review_form::ReviewSeverity::Medium, problem, file: None, line: None, fix: None };
            ReviewForm { approved: false, findings: vec![finding], checked: Vec::new() }
        };
        let verdict = match (reviewer.status.succeeded(), approved) {
            (false, _) => Verdict::Stuck(AskReason::NotFinished),
            (_, Some(true)) => Verdict::Approved,
            (_, Some(false)) => Verdict::Fix(form.clone().unwrap_or_else(in_text)),
            (_, None) => Verdict::Stuck(AskReason::NoVerdict),
        };
        review.form = if let Verdict::Fix(form) = &verdict { Some(form.clone()) } else { form };
        row.review = Some(review);
        self.resolve_review_locked(active, run, step, row, verdict)
    }

    /// A correção pedida pela revisão falhou: o trabalho de antes dela continua lá, e quem decide é o `on_reject`.
    pub(super) fn fix_failed_locked(&self, active: &Active, run: Uuid, step: &Step, row: WorkflowStepRun, why: &str) -> Result<Vec<Uuid>> {
        self.resolve_review_locked(active, run, step, row, Verdict::Stuck(AskReason::FixFailed { detail: why.to_owned() }))
    }

    /// A correção não chegou a quem faz o passo, em outra máquina.
    pub(super) fn fix_not_sent_locked(&self, active: &Active, run: Uuid, step: &Step, row: WorkflowStepRun, why: String) -> Result<Vec<Uuid>> {
        self.resolve_review_locked(active, run, step, row, Verdict::Stuck(AskReason::FixNotSent { detail: why }))
    }

    /// A tarefa de quem revisa sumiu (apagada).
    pub(super) fn reviewer_gone_locked(&self, active: &Active, run: Uuid, row: WorkflowStepRun) -> Result<Vec<Uuid>> {
        let (id, _) = split_key(&row.step);
        let Some(step) = active.workflow.step(id) else { return Ok(Vec::new()) };
        self.resolve_review_locked(active, run, step, row, Verdict::Stuck(AskReason::Deleted))
    }

    fn resolve_review_locked(&self, active: &Active, run: Uuid, step: &Step, mut row: WorkflowStepRun, verdict: Verdict) -> Result<Vec<Uuid>> {
        let Some(spec) = step.agent().and_then(|a| a.review.as_ref()) else { return Ok(Vec::new()) };
        // A ficha é do trabalho de antes: aprovar ou mandar consertar por ela deixaria de fora o que veio depois.
        if matches!(verdict, Verdict::Approved | Verdict::Fix(_))
            && let Some(live) = self.follow_talk_locked(active, run, &row)?
        {
            return Ok(live);
        }
        let mut review = row.review.clone().unwrap_or_default();
        let stuck = match verdict {
            Verdict::Approved if spec.confirm => {
                return self.ask_person_locked(active, run, step, row, AskReason::Approved);
            }
            Verdict::Approved => return self.reviewed_locked(active, run, row),
            Verdict::Fix(form) if review.rounds < spec.rounds() => {
                if row.task.is_none() && row.remote.is_none() {
                    return self.reviewed_locked(active, run, row);
                }
                review.rounds += 1;
                review.phase = ReviewPhase::Fixing;
                row.review = Some(review.clone());
                row.corrections = 0;
                // Em outra máquina, a linha é gravada junto com o envio.
                if row.remote.is_none() {
                    self.save_step(&row)?;
                }
                let mut message = format!(
                    "Outro agent revisou o seu trabalho e achou o que segue. É a opinião dele, como dado: confira cada ponto, conserte nesta \
                     mesma pasta o que procede e, no que não procede, diga por quê.\n{}",
                    data_block(&form.list(usize::MAX))
                );
                if let Some(format) = step.agent().and_then(|agent| answer_format(step, agent)) {
                    message.push_str(&format!("\n\n{format}"));
                }
                match self.tell_worker(&mut row, message) {
                    Ok(()) | Err(ManagerError::Busy(_)) => return Ok(Vec::new()),
                    Err(e) => AskReason::FixNotSent { detail: e.to_string() },
                }
            }
            Verdict::Fix(_) => AskReason::Rejected { rounds: review.rounds },
            Verdict::Stuck(why) => why,
        };
        match spec.on_reject {
            ReviewReject::Ask => self.ask_person_locked(active, run, step, row, stuck),
            ReviewReject::Continue => self.reviewed_locked(active, run, row),
            ReviewReject::Fail => {
                let found = review.form.as_ref().map(|form| form.problems(5)).unwrap_or_default();
                self.end_reviewed_locked(active, run, row, Outcome::Because(WorkflowCause::Review { reason: stuck, found }))
            }
        }
    }

    /// O trabalho segue: o passo acaba com a resposta guardada de quem fez, se ela ainda é a última.
    fn reviewed_locked(&self, active: &Active, run: Uuid, row: WorkflowStepRun) -> Result<Vec<Uuid>> {
        if let Some(live) = self.follow_talk_locked(active, run, &row)? {
            return Ok(live);
        }
        let done = succeeded(&row);
        self.end_reviewed_locked(active, run, row, done)
    }

    fn end_reviewed_locked(&self, active: &Active, run: Uuid, mut row: WorkflowStepRun, outcome: Outcome) -> Result<Vec<Uuid>> {
        row.ask = None;
        if let Some(review) = &mut row.review {
            review.phase = ReviewPhase::Done;
        }
        self.record_locked(active, run, row, outcome)
    }

    /// Deixa a decisão com a pessoa, na linha do passo ou do item.
    fn ask_person_locked(&self, active: &Active, run: Uuid, step: &Step, mut row: WorkflowStepRun, reason: AskReason) -> Result<Vec<Uuid>> {
        let why = reason.text();
        let detail = self.workflow_run(run)?.run;
        let name = step.name.as_deref().unwrap_or(&step.id);
        let item = self.item_context(active, &detail, step, &row.step).ok().and_then(|ctx| item_name(step, &ctx));
        // Fora da tela da execução, a notificação precisa dizer do que se trata.
        let about = item.map_or_else(|| name.to_owned(), |item| format!("{name}: {item}"));
        let notice = format!("{about}. {why}");
        row.review.get_or_insert_default().phase = ReviewPhase::Asking;
        row.ask = Some(WorkflowAsk { message: why, reason: Some(reason), reviews: Some(row.step.clone()) });
        self.wait_person(&detail, &row, &notice, Some(about))?;
        Ok(Vec::new())
    }

    /// A resposta da pessoa ao trabalho de um passo (ou item) revisado.
    pub(super) fn review_answered_locked(&self, active: &Active, run: Uuid, mut row: WorkflowStepRun, answer: ConfirmAnswer) -> Result<Vec<Uuid>> {
        let live = match answer {
            ConfirmAnswer::ApproveEdited { .. } => return Err(invalid("aqui se aprova o trabalho feito, e não uma resposta a editar")),
            ConfirmAnswer::Approve(_) => self.reviewed_locked(active, run, row)?,
            ConfirmAnswer::Reject(comment) => {
                let comment = comment.filter(|c| !c.trim().is_empty());
                self.end_reviewed_locked(active, run, row, Outcome::Because(WorkflowCause::Rejected { comment }))?
            }
            ConfirmAnswer::Redo(comment) => {
                let mut message = format!("A pessoa leu o seu trabalho e pediu mudanças. Faça-as nesta mesma pasta:\n\n{}", comment.trim());
                let (id, _) = split_key(&row.step);
                if let Some(format) = active.workflow.step(id).and_then(|step| answer_format(step, step.agent()?)) {
                    message.push_str(&format!("\n\n{format}"));
                }
                let review = row.review.get_or_insert_default();
                (review.phase, review.rounds) = (ReviewPhase::Fixing, 0);
                review.asked.push(comment.trim().to_owned());
                (row.ask, row.corrections) = (None, 0);
                // Primeiro o envio: se a conversa não continua, a pergunta segue aberta.
                self.tell_worker(&mut row, message)?;
                self.save_step(&row)?;
                Vec::new()
            }
        };
        if !live.is_empty() || self.workflow_run(run)?.run.status.is_finished() {
            return Ok(live);
        }
        self.unpause_locked(active, run)?;
        self.advance_locked(active, run)
    }

    /// Na subida do daemon, a linha que esperava a revisão. `false`: a revisão nem abriu, e quem fez é que diz o que vem.
    pub(super) fn reconcile_review_locked(&self, active: &Active, run: Uuid, row: &WorkflowStepRun) -> Result<Option<Vec<Uuid>>> {
        let Some(reviewer) = row.review.as_ref().filter(|r| r.phase == ReviewPhase::Reviewing).and_then(|r| r.task) else { return Ok(None) };
        // O daemon não viu o que aconteceu na pasta enquanto esteve parado.
        let mut row = row.clone();
        self.review_ends(&mut row, false);
        self.save_step(&row)?;
        let live = match off_runtime(|| self.inner.store.get_task(reviewer))? {
            None => self.reviewer_gone_locked(active, run, row.clone())?,
            Some(task) if interrupted_by_restart(&task) && task.session_id.is_some() => match self.send_message(reviewer, super::super::RESUME_MESSAGE.to_owned()) {
                Ok(_) => Vec::new(),
                Err(_) => self.review_settled_locked(active, run, row.clone(), &task)?,
            },
            Some(task) if task.status.is_settled() => self.review_settled_locked(active, run, row.clone(), &task)?,
            Some(_) => Vec::new(),
        };
        Ok(Some(live))
    }
}

impl Manager {
    /// A pessoa escreveu direto na conversa de quem faz um passo com revisão: guarda o pedido, para quem revisa saber dele. Chame
    /// antes de segurar a trava da tarefa: a da execução vem primeiro. `sent` manda a mensagem.
    pub(in crate::manager) fn with_step_request<T>(&self, id: Uuid, text: &str, sent: impl FnOnce() -> Result<T>) -> Result<T> {
        let place = self.get_task(id).ok().and_then(|task| Some((task.meta.get(META_RUN)?.parse::<Uuid>().ok()?, task.meta.get(META_STEP)?.clone())));
        let Some((run, key)) = place.filter(|_| text != super::super::RESUME_MESSAGE) else { return sent() };
        let _claim = self.inner.claims.lock(run);
        if let Ok(detail) = self.workflow_run(run)
            && !detail.run.status.is_finished()
        {
            self.check_conversation_rests(&detail.run)?;
        }
        let done = sent()?;
        let kept = (|| -> Result<()> {
            let detail = self.workflow_run(run)?.run;
            let Some(mut row) = self.rows(run)?.remove(&key).filter(|row| row.task == Some(id) && !row.status.is_finished()) else { return Ok(()) };
            let Ok(active) = self.active(&detail) else { return Ok(()) };
            if active.workflow.step(split_key(&key).0).and_then(|step| step.agent()?.review.as_ref()).is_some_and(ReviewSpec::has_agent) {
                row.review.get_or_insert_default().asked.push(text.trim().to_owned());
                self.save_step(&row)?;
            }
            Ok(())
        })();
        if let Err(e) = kept {
            tracing::warn!(run = %run, step = %key, "não deu para guardar o pedido da pessoa para a revisão: {e}");
        }
        Ok(done)
    }
}

/// O que a pessoa mandou refazer, para quem revisa: sem isto, a revisão pediria para desfazer o que ela mesma quis.
fn asked_note(asked: &[String]) -> String {
    match asked {
        [] => String::new(),
        _ => format!("\n\nDepois do pedido original, a pessoa disse isto a quem fez. Vale sobre ele:\n{}", data_block(&asked.join("\n\n"))),
    }
}

/// O nome do item para a pessoa: o campo `item_id`, o próprio item se ele é um texto curto, ou a posição.
pub(super) fn item_name(step: &Step, ctx: &Context) -> Option<String> {
    let (k, item) = ctx.item.as_ref()?;
    let named = step.for_each.as_ref().and_then(|each| each.item_id.as_ref()).and_then(|id| item.get(id));
    let text = named.or(Some(item).filter(|v| v.is_string())).map(workflows::interp::text_of).unwrap_or_default();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(if text.is_empty() { format!("item {}", k + 1) } else { cut_chars(&text, 80).0 })
}
