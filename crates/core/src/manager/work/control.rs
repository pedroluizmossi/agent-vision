//! Comandos exclusivos do usuário. A versão cobre o plano inteiro, inclusive filhos
//! editados em outra janela. Só a política e o histórico ficam aqui, nunca cópias das tarefas.
use super::{
    Manager, Result, Task, Uuid, WorkItem, conflict, db, descends, invalid, verification as v,
};
use crate::manager::MessageOptions;
use crate::model::MessageOrigin;
use crate::orchestration_profiles::{
    OrchestrationProfile, OrchestrationStage, PlanStageRun, PlanStageStatus, STAGE_ATTEMPTS, StageGate, StageState, builtin_profiles, next_stage,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn snapshot(c: &Connection, id: Uuid) -> Result<(String, Value, WorkItem, Vec<WorkItem>)> {
    let lead = super::coordinated(c, id)?
        .ok_or_else(|| conflict("coordenação substituída ou inexistente"))?;
    let policy = v::control(c, id)?;
    let all = db::list(c, lead.project_id)?;
    let items: Vec<_> = all
        .iter()
        .filter(|i| descends(&all, i.id, lead.id))
        .cloned()
        .collect();
    let mut hash = Sha256::new();
    hash.update(policy.to_string());
    for i in std::iter::once(&lead).chain(&items) {
        hash.update(i.id.as_bytes());
        hash.update(i.revision.to_le_bytes());
        if let Some(t) = i.execution_id {
            hash.update(t.as_bytes());
            // Execução apagada: entra só o id, e o painel do plano continua abrindo.
            if let Some(t) = v::find(c, t)? {
                hash.update(t.turns.to_le_bytes());
                hash.update(t.status.as_str());
            }
        }
    }
    let version = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((version, policy, lead, items))
}

// O painel precisa só do nome e da hora, nunca dos argumentos nem da saída.
fn activity(c: &Connection, id: Uuid) -> anyhow::Result<Value> {
    let mut stmt = c.prepare_cached(
        "SELECT json_extract(data,'$.type'), json_extract(data,'$.id'),
                json_extract(data,'$.name'), json_extract(data,'$.ts')
         FROM events WHERE task_id=?1 ORDER BY seq DESC LIMIT 64",
    )?;
    let mut rows = stmt.query([id.to_string()])?;
    let mut finished = std::collections::HashSet::new();
    let mut result = Value::Null;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        if kind == "status" {
            break;
        }
        let Some(key) = row.get::<_, Option<String>>(1)? else {
            continue;
        };
        if kind == "tool_result" {
            finished.insert(key);
        } else if kind == "tool_call" && !finished.contains(&key) {
            result = json!({"name":row.get::<_,String>(2)?, "at":row.get::<_,String>(3)?});
            break;
        }
    }
    Ok(result)
}

fn record(c: &Connection, id: Uuid, mut policy: Value, action: &str, value: &Value) -> Result<()> {
    policy["version"] = json!(policy["version"].as_u64().unwrap_or_default() + 1);
    c.execute(
        "INSERT OR REPLACE INTO plan_controls(lead,data) VALUES(?1,?2)",
        params![id.to_string(), policy.to_string()],
    )
    .map_err(anyhow::Error::from)?;
    v::log(c, id, json!({"action":action,"value":value}))?;
    Ok(())
}

/// Põe o perfil num plano que acabou de ser aprovado.
pub(super) fn set_profile(c: &Connection, id: Uuid, profile: &OrchestrationProfile) -> Result<()> {
    let mut policy = v::control(c, id)?;
    policy["profile"] = serde_json::to_value(profile).map_err(anyhow::Error::from)?;
    record(c, id, policy, "profile", &json!(profile.id))
}

/// O perfil gravado no plano, uma cópia: mudar ou apagar o cadastrado não muda quem já o usa.
fn profile_of(policy: &Value) -> Option<OrchestrationProfile> {
    serde_json::from_value(policy["profile"].clone()).ok()
}

/// Quantas subtarefas um plano roda ao mesmo tempo, e quanto ele repete e corrige sozinho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::manager) struct PlanLimits {
    pub max_active: usize,
    pub retries: u32,
    pub corrections: u32,
}

fn parent_of(c: &Connection, id: Uuid) -> anyhow::Result<Option<Uuid>> {
    let parent: Option<String> =
        c.query_row("SELECT json_extract(data,'$.parent_id') FROM tasks WHERE id=?1", [id.to_string()], |r| r.get(0)).optional()?.flatten();
    Ok(parent.map(|s| s.parse()).transpose()?)
}

/// A política do plano mais perto da tarefa `id`, dela para cima na árvore, que serve para `wanted`.
fn nearest_policy(c: &Connection, id: Uuid, mut parent: Option<Uuid>, wanted: impl Fn(&Value) -> bool) -> anyhow::Result<Option<Value>> {
    let mut id = Some(id);
    let mut seen = std::collections::HashSet::new();
    while let Some(key) = id {
        if !seen.insert(key) {
            anyhow::bail!("ciclo na árvore de tarefas")
        }
        if c.query_row("SELECT EXISTS(SELECT 1 FROM plan_controls WHERE lead=?1)", [key.to_string()], |r| r.get::<_, bool>(0))? {
            let policy = v::control(c, key)?;
            if wanted(&policy) {
                return Ok(Some(policy));
            }
        }
        id = parent;
        parent = match id {
            Some(p) => parent_of(c, p)?,
            None => None,
        };
    }
    Ok(None)
}

fn all_accepted(items: &[WorkItem]) -> bool {
    !items.is_empty() && items.iter().all(|i| i.status == super::WorkStatus::Accepted)
}

fn set_stage(policy: &mut Value, stage: &str, run: Value) {
    if !policy["finish_runs"].is_object() {
        policy["finish_runs"] = json!({});
    }
    policy["finish_runs"][stage] = run;
}

/// Caracteres da pergunta que o estado do plano leva; o texto inteiro está na conversa da tarefa.
const QUESTION_CHARS: usize = 600;

fn question_excerpt(summary: &str) -> String {
    let text = summary.trim();
    let cut: String = text.chars().take(QUESTION_CHARS).collect();
    if cut.len() < text.len() { format!("{cut}…") } else { cut }
}

impl Manager {
    pub fn plan_state(&self, id: Uuid) -> Result<Value> {
        let task = self.get_task(id)?;
        let mut tasks = self.descendants(&task)?;
        tasks.reverse();
        tasks.insert(0, task);
        let spent: f64 = tasks.iter().map(Task::consumed_usd).sum();
        let unknown = tasks
            .iter()
            .any(|t| t.cost_usd.is_none() && t.api_equivalent_usd.is_none());
        let mut rows: Vec<_> = tasks
            .iter()
            .map(|t| {
                json!({"id":t.id,"parent":t.parent_id,"agent":t.spec.agent,
            "role":t.spec.role,"status":t.status,"turns":t.turns,"waiting":t.waiting,"review":t.spec.review_of,
            "cost":(t.cost_usd.is_some()||t.api_equivalent_usd.is_some()).then(||t.consumed_usd()),"previous":t.retry_of,
            "asking":t.asking || t.waiting == Some(crate::model::WaitReason::Permission),
            // O começo da pergunta com que o turno acabou, para a tela não mandar "responder" sem dizer o quê.
            "question":t.asked().map(question_excerpt),"worktree":t.worktree.as_ref().map(|w|w.state),
            "branch":t.worktree.as_ref().map(|w|&w.branch),"commit":t.worktree.as_ref().and_then(|w|w.commit.as_ref())})
            })
            .collect();
        self.inner.store.read_work(|c| {
            Ok((|| -> Result<Value> {
                let (version, policy, lead, mut items) = snapshot(c, id)?;
                for (row, t) in rows.iter_mut().zip(&tasks) {
                    if t.status == crate::TaskStatus::Running {
                        row["tool"] = activity(c, t.id)?;
                    }
                }
                let mut stages = serde_json::Map::new();
                let mut reviews = serde_json::Map::new();
                for item in &mut items {
                    let review = match item.execution_id {
                        Some(child) => v::proof(c, child, "review")?.filter(|(_, report)|
                            tasks.iter().any(|t| t.id == child && report["target_turn"] == t.turns)),
                        None => None,
                    };
                    // A ficha continua no painel depois de integrada a entrega.
                    if let Some((_, report)) = &review
                        && let Some(t) = tasks.iter().find(|t| report["reviewer"] == json!(t.id) && t.status.is_settled())
                        && let Some(form) = v::form(c, t)?
                    {
                        reviews.insert(item.id.to_string(), json!({ "reviewer": t.id, "form": form }));
                    }
                    if item.status == super::WorkStatus::InReview && v::pending_merge(c,item)? {
                        item.blocked = Some(crate::work::WorkBlock::PendingMerge);
                        if item.execution_id.is_some() {
                            let stage = match review {
                                Some((_, report)) => {
                                    let reviewer = tasks.iter().find(|t| report["reviewer"] == json!(t.id));
                                    match reviewer {
                                        Some(t) if !t.status.is_settled() => "reviewing",
                                        Some(t) if v::approved(c, t, &report)? => "integrating",
                                        _ => "changes",
                                    }
                                }
                                None if item.fields.review_required => "delivered",
                                None => "integrating",
                            };
                            stages.insert(item.id.to_string(), json!(stage));
                        }
                    }
                }
                let mut stmt = c
                    .prepare("SELECT data FROM plan_history WHERE lead=?1 ORDER BY seq DESC LIMIT 50")
                    .map_err(anyhow::Error::from)?;
                let history = stmt
                    .query_map([id.to_string()], |r| r.get::<_, String>(0))
                    .map_err(anyhow::Error::from)?
                    .map(|r| Ok(serde_json::from_str::<Value>(&r?)?))
                    .collect::<anyhow::Result<Vec<_>>>()?;
                // A entrega fixa o instante da decisão, inclusive após trocar de execução.
                let mut steps = c.prepare(
                    "SELECT d.created_at, s.action, s.item, s.child
                     FROM work_steps s JOIN task_deliveries d
                     ON d.parent=s.parent AND d.child=s.child AND d.child_turn=s.turn
                     WHERE s.parent=?1 ORDER BY d.created_at DESC, s.rowid DESC LIMIT 50"
                ).map_err(anyhow::Error::from)?;
                let steps = steps.query_map([id.to_string()], |r| Ok(json!({
                    "at":r.get::<_,String>(0)?, "action":r.get::<_,String>(1)?,
                    "item":r.get::<_,String>(2)?, "agent":r.get::<_,String>(3)?
                }))).map_err(anyhow::Error::from)?.collect::<rusqlite::Result<Vec<_>>>().map_err(anyhow::Error::from)?;
                let required = v::required(c, &lead)?;
                let verifying = self.inner.verifying.held().contains(&id);
                let proof = v::proof(c, id, "integration")?.filter(|_| !verifying).map(|(_, r)| r);
                let merged = lead.status == super::WorkStatus::Accepted
                    && tasks[0]
                        .worktree
                        .as_ref()
                        .is_some_and(|w| w.state == crate::model::WorktreeState::Merged);
                let verified = proof.as_ref().is_some_and(|p| p["ok"] == true) && (merged || v::valid(c, &lead).is_ok());
                let mut decisions = Vec::new();
                let next = if policy["cancelled"] == true || tasks[0].status == crate::TaskStatus::Cancelled {
                    "cancelled"
                } else if policy["paused"] == true {
                    "paused"
                } else if lead.status == super::WorkStatus::Accepted {
                    "done"
                } else {
                    if tasks.iter().any(|t| t.asking || t.waiting == Some(crate::model::WaitReason::Permission))
                        || items.iter().any(|i| i.status == super::WorkStatus::InReview
                            && i.blocked != Some(crate::work::WorkBlock::PendingMerge)) {
                        decisions.push("decision");
                    }
                    if required && tasks[0].worktree.is_none() {
                        decisions.push("isolation");
                    }
                    if lead.status == super::WorkStatus::InReview && (!required || verified) {
                        decisions.push("accept");
                    }
                    if required && !verified && proof.is_some() && !verifying { decisions.push("repair"); }
                    if matches!(tasks[0].status, crate::TaskStatus::Blocked | crate::TaskStatus::Failed) {
                        decisions.push("blocked");
                    }
                    let progress = if verifying { "verifying" }
                        else if required && !verified && items.iter().all(|i| i.status == super::WorkStatus::Accepted) { "verify" }
                        else { "work" };
                    decisions.first().copied().unwrap_or(progress)
                };
                // O que o registro de desfechos guarda sobre as tarefas do plano, para a linha do tempo. A
                // execução que assume o item já aparece em `steps`.
                let outcomes: Vec<Value> = super::outcomes::rows(c, lead.project_id)?.into_iter()
                    .filter(|r| r.event != super::outcomes::Event::Attempt && items.iter().any(|i| i.id == r.item))
                    .map(|r| json!({"at": r.at, "item": r.item, "event": r.event.as_str(), "agent": r.agent, "execution": r.execution}))
                    .collect();
                let profile = profile_of(&policy).unwrap_or_else(|| {
                    builtin_profiles().into_iter().find(|p| p.id == "standard").expect("perfil padrão embutido")
                });
                let all_tasks_done = all_accepted(&items);
                let finish_runs: Vec<PlanStageRun> =
                    profile.on_finish.iter().map(|stage| self.stage_run(&policy, stage, all_tasks_done).0).collect();
                Ok(
                    json!({"version":version,"policy":policy,"lead":lead,"items":items,"tasks":rows,"spent":spent,"outcomes":outcomes,
                "unknown":unknown,"required":required,"verified":verified,"proof":proof,"history":history,"steps":steps,"next":next,"stages":stages,"reviews":reviews,"decisions":decisions,"verifying":verifying,"profile":profile,"finish_runs":finish_runs}),
                )
            })())
        })?
    }

    pub fn plan_command(
        &self,
        id: Uuid,
        version: &str,
        action: &str,
        value: Value,
    ) -> Result<Value> {
        let claim = self.inner.claims.lock(id);
        let t = self.get_task(id)?;
        let mut launch_stage: Option<(OrchestrationStage, super::WorkItem, Vec<super::WorkItem>)> = None;
        let resolved_profile = if action == "profile" {
            let pid = value.as_str().ok_or_else(|| invalid("informe o id do perfil"))?;
            Some(
                self.orchestration_profile(pid)?
                    .ok_or_else(|| invalid(&format!("perfil `{pid}` não encontrado")))?,
            )
        } else {
            None
        };
        self.inner.store.write_work(|c| {
            let (current, mut policy, lead, items) = snapshot(c, id)?;
            if version != current
                || policy["cancelled"] == true
                || (lead.status == super::WorkStatus::Accepted && !matches!(action, "run_stage" | "skip_stage"))
            {
                return Err(conflict(
                    "o plano mudou ou encerrou. Confira o estado atual",
                ));
            }
            match action {
                "pause" | "resume" => policy["paused"] = json!(action == "pause"),
                "cancel" => {
                    policy["paused"] = json!(true);
                    policy["cancelled"] = json!(true);
                }
                "profile" => {
                    let profile = resolved_profile.as_ref().expect("perfil resolvido");
                    policy["profile"] = serde_json::to_value(profile).map_err(anyhow::Error::from)?;
                }
                "skip_stage" => {
                    let stage_id = value.as_str().ok_or_else(|| invalid("informe o id da etapa"))?;
                    set_stage(&mut policy, stage_id, json!({"status": "skipped"}));
                }
                "run_stage" => {
                    let stage_id = value.as_str().ok_or_else(|| invalid("informe o id da etapa"))?;
                    let profile = profile_of(&policy).ok_or_else(|| invalid("o plano não tem um perfil com etapas de fechamento"))?;
                    let stage = profile
                        .on_finish
                        .into_iter()
                        .find(|s| s.id == stage_id)
                        .ok_or_else(|| invalid(&format!("etapa `{stage_id}` não encontrada no perfil")))?;
                    launch_stage = Some((stage, lead, items));
                    return Ok(());
                }
                "check" => {
                    if !t.spec.isolated || value.as_str().and_then(v::suite).is_none() {
                        return Err(invalid("selecione uma suíte para o plano isolado"));
                    }
                    if self.inner.verifying.held().contains(&id) {
                        return Err(conflict("verificação em andamento"));
                    }
                    policy["check"] = value.clone();
                    c.execute(
                        "DELETE FROM plan_proofs WHERE execution=?1 AND kind='integration'",
                        [id.to_string()],
                    )
                    .map_err(anyhow::Error::from)?;
                }
                "redirect"
                    if policy["paused"] != true
                        && value
                            .as_str()
                            .is_some_and(|s| !s.trim().is_empty() && s.len() <= 4096) =>
                {
                    return Ok(());
                }
                _ => return Err(invalid("comando indisponível ou valor inválido")),
            }
            record(c, id, policy, action, &value)
        })?;
        if let Some((stage, lead, items)) = launch_stage {
            self.open_stage(&t, &stage, &lead, &items)?;
        }
        if action == "redirect" {
            // A mesma trava cobre a versão e a entrega. Só registre o que entrou na fila ou abriu turno.
            // O usuário o escreveu no painel do plano.
            let options = MessageOptions { origin: Some(MessageOrigin::User), ..Default::default() };
            self.queue_locked(id, value.as_str().unwrap_or_default().to_owned(), options)?;
            self.inner
                .store
                .write_work(|c| record(c, id, v::control(c, id)?, action, &value))?;
        }
        drop(claim);
        match action {
            "resume" => {
                self.resume_deliveries();
                self.deliver_queued(id);
            }
            "cancel" => match self.cancel(id) {
                Ok(()) | Err(super::ManagerError::NotRunning(_)) => {}
                Err(e) => return Err(e),
            },
            _ => {}
        }
        if action == "check" {
            self.resume_lead(id);
        }
        if action == "profile" {
            // O perfil novo pode deixar rodar mais ao mesmo tempo.
            self.inner.subtask_slots.limit_changed();
        }
        if matches!(action, "resume" | "profile" | "skip_stage") {
            self.advance_stages(id);
        }
        self.publish(crate::BusMessage::TaskUpdated(self.get_task(id)?));
        self.plan_state(id)
    }

    /// O estado de uma etapa final, pela tarefa que ela abriu, e o que a ordem delas precisa saber.
    fn stage_run(&self, policy: &Value, stage: &OrchestrationStage, all_tasks_done: bool) -> (PlanStageRun, StageState) {
        let saved = &policy["finish_runs"][&stage.id];
        let task_id = saved["task_id"].as_str().and_then(|s| Uuid::parse_str(s).ok());
        let mut status = match saved["status"].as_str() {
            Some("skipped") => PlanStageStatus::Skipped,
            Some("failed") => PlanStageStatus::Failed,
            Some("done") => PlanStageStatus::Done,
            Some("running") => PlanStageStatus::Running,
            _ if all_tasks_done && stage.gate == StageGate::Ask => PlanStageStatus::WaitingApproval,
            _ => PlanStageStatus::Pending,
        };
        let mut error = saved["error"].as_str().map(str::to_owned);
        let mut cancelled = false;
        let task = task_id.map(|id| self.get_task(id).ok());
        if let Some(None) = task {
            // Apagada: não dá para saber como acabou, e abrir outra poderia repetir o que ela fez.
            (status, cancelled) = (PlanStageStatus::Failed, true);
            error = Some("a tarefa desta etapa foi apagada".into());
        } else if let Some(Some(task)) = task {
            cancelled = task.status == crate::TaskStatus::Cancelled;
            status = if cancelled || task.status == crate::TaskStatus::Failed {
                error = error.or_else(|| task.summary.clone());
                PlanStageStatus::Failed
            } else if task.status.succeeded() && !task.asking {
                PlanStageStatus::Done
            } else {
                // Quem terminou perguntando ainda espera a resposta.
                PlanStageStatus::Running
            };
        }
        let attempts = saved["attempts"].as_u64().unwrap_or(u64::from(task_id.is_some()));
        (PlanStageRun { stage_id: stage.id.clone(), label: stage.label.clone(), status, task_id, error }, StageState { status, attempts, cancelled })
    }

    /// Abre a tarefa de uma etapa final e a grava no plano. Com `claims` da coordenadora na mão.
    fn open_stage(&self, lead_task: &Task, stage: &OrchestrationStage, lead: &WorkItem, items: &[WorkItem]) -> Result<()> {
        let items_summary = items
            .iter()
            .filter(|i| i.kind == super::WorkKind::Task)
            .map(|i| {
                let state = match i.status {
                    super::WorkStatus::Accepted => "aceita",
                    super::WorkStatus::InReview => "em revisão",
                    _ => "em aberto",
                };
                format!("- {} ({state})", i.fields.title)
            })
            .collect::<Vec<_>>()
            .join("\n");
        let evidence_summary = items
            .iter()
            .flat_map(|i| {
                i.fields.criteria.iter().enumerate().map(move |(idx, crit)| {
                    let ev = i.evidence.get(idx).map(String::as_str).unwrap_or("");
                    format!("- [{}] {}: {}", i.fields.title, crit, if ev.is_empty() { "pendente" } else { ev })
                })
            })
            .collect::<Vec<_>>()
            .join("\n");
        let task_id = self.launch_plan_stage(lead_task, lead.project_id, stage, &lead.fields.title, &items_summary, &evidence_summary)?;
        self.inner.store.write_work(|c| {
            let mut policy = v::control(c, lead_task.id)?;
            let attempts = policy["finish_runs"][&stage.id]["attempts"].as_u64().unwrap_or(0) + 1;
            set_stage(&mut policy, &stage.id, json!({"status": "running", "task_id": task_id, "attempts": attempts}));
            record(c, lead_task.id, policy, "run_stage", &json!(stage.id))
        })
    }

    /// Uma tarefa assentou: a coordenadora pode ter fechado o plano, e a tarefa de uma etapa final, liberado a seguinte.
    pub(in crate::manager) fn stages_after(&self, task: Uuid) {
        let leads = self.inner.store.read_work(|c| {
            let mut stmt = c.prepare_cached(
                "SELECT lead FROM plan_controls WHERE json_extract(data,'$.profile') IS NOT NULL AND (lead=?1 OR instr(data,?1)>0)",
            )?;
            let leads = stmt.query_map([task.to_string()], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(leads)
        });
        match leads {
            Ok(leads) => leads.iter().filter_map(|id| id.parse().ok()).for_each(|id| self.advance_stages(id)),
            Err(e) => tracing::warn!(%task, "as etapas finais do plano não foram lidas: {e}"),
        }
    }

    /// Abre a próxima etapa final automática, se o plano está pronto: tudo aceito, a coordenação declarada e parada, sem
    /// pausa. Sem trava na mão.
    pub(in crate::manager) fn advance_stages(&self, id: Uuid) {
        if self.stopping() {
            return;
        }
        let opened = {
            let _claim = self.inner.claims.lock(id);
            self.try_advance_stages(id)
        };
        match opened {
            Ok(None) => {}
            Ok(Some((label, Ok(())))) => {
                let _ = self.notice_idle(id, format!("O plano ficou pronto e a etapa final “{label}” começou."));
            }
            Ok(Some((label, Err(e)))) => {
                let _ = self.notice_idle(id, format!("A etapa final “{label}” não abriu: {e}"));
            }
            Err(e) => tracing::warn!(lead = %id, "as etapas finais do plano não andaram: {e}"),
        }
    }

    /// A etapa que abriu (ou não abriu, com o motivo já gravado).
    fn try_advance_stages(&self, id: Uuid) -> Result<Option<(String, Result<()>)>> {
        let task = self.get_task(id)?;
        let state = self.inner.store.read_work(|c| match super::coordinated(c, id)? {
            Some(_) => Ok(Some(snapshot(c, id))),
            None => Ok(None),
        })?;
        let Some((_, policy, lead, items)) = state.transpose()? else { return Ok(None) };
        let Some(profile) = profile_of(&policy).filter(|p| !p.on_finish.is_empty()) else { return Ok(None) };
        let gone = task.worktree.as_ref().is_some_and(|w| w.state == crate::model::WorktreeState::Discarded);
        let ready = all_accepted(&items)
            && matches!(lead.status, super::WorkStatus::InReview | super::WorkStatus::Accepted)
            && task.status.succeeded()
            && !task.asking
            && !gone
            && policy["paused"] != true
            && policy["cancelled"] != true;
        if !ready {
            return Ok(None);
        }
        let Some(stage) = next_stage(&profile.on_finish, |stage| self.stage_run(&policy, stage, true).1) else { return Ok(None) };
        let opened = self.open_stage(&task, stage, &lead, &items);
        if let Err(e) = &opened {
            // Gravado como falha: a mesma recusa não se repete a cada turno, e o painel mostra o motivo.
            self.inner.store.write_work(|c| {
                let mut policy = v::control(c, id)?;
                set_stage(&mut policy, &stage.id, json!({"status": "failed", "error": e.to_string(), "attempts": STAGE_ATTEMPTS}));
                record(c, id, policy, "stage_failed", &json!(stage.id))
            })?;
        }
        self.publish(crate::BusMessage::TaskUpdated(task));
        Ok(Some((stage.label.clone(), opened)))
    }

    pub(in crate::manager) fn plan_paused(&self, t: &Task) -> bool {
        self.inner.store.read_work(|c| Ok(nearest_policy(c, t.id, t.parent_id, |_| true)?.is_some_and(|policy| policy["paused"] == true))).unwrap_or(true)
    }

    /// Os limites do plano a que a tarefa pertence: os do perfil gravado nele mais perto, senão os do daemon.
    pub(in crate::manager) fn plan_limits_of(&self, t: &Task) -> PlanLimits {
        self.inner.store.read_work(|c| self.plan_limits_in(c, t.id, t.parent_id)).unwrap_or_else(|e| {
            tracing::warn!(task = %t.id, "não deu para ler os limites do plano: {e:#}");
            self.plan_limits(None)
        })
    }

    /// As correções automáticas de quem coordena `lead`.
    pub(super) fn corrections_of(&self, c: &Connection, lead: Uuid) -> anyhow::Result<u32> {
        Ok(self.plan_limits_in(c, lead, parent_of(c, lead)?)?.corrections)
    }

    fn plan_limits_in(&self, c: &Connection, id: Uuid, parent: Option<Uuid>) -> anyhow::Result<PlanLimits> {
        let policy = nearest_policy(c, id, parent, |policy| !policy["profile"].is_null())?;
        Ok(self.plan_limits(policy.as_ref().and_then(profile_of).as_ref()))
    }

    /// Os limites de um plano com este perfil. Só o que a pessoa criou tem limites próprios: o embutido segue os do daemon, que
    /// ela pode ter mudado. `AV_MAX_SUBTASKS` protege a máquina: o perfil o baixa, nunca o passa.
    pub(in crate::manager) fn plan_limits(&self, profile: Option<&OrchestrationProfile>) -> PlanLimits {
        let limits = self.limits();
        match profile.filter(|p| !p.builtin) {
            Some(p) => PlanLimits {
                max_active: limits.max_active.min(usize::from(p.max_parallel.max(1))),
                retries: p.retries.into(),
                corrections: p.corrections.into(),
            },
            None => PlanLimits { max_active: limits.max_active, retries: limits.work_retries.into(), corrections: limits.work_corrections.into() },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atividade_respeita_resultados_fora_de_ordem_e_limite_do_turno() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE events(task_id TEXT,seq INTEGER PRIMARY KEY,data TEXT)").unwrap();
        let id = Uuid::new_v4();
        let push = |data: Value| {
            db.execute("INSERT INTO events(task_id,data) VALUES(?1,?2)", params![id.to_string(),data.to_string()]).unwrap();
        };
        push(json!({"type":"tool_call","id":"1","name":"Bash","ts":"agora","input":"privado"}));
        push(json!({"type":"tool_call","id":"2","name":"Read","ts":"depois"}));
        push(json!({"type":"tool_result","id":"2"}));
        assert_eq!(activity(&db,id).unwrap(),json!({"name":"Bash","at":"agora"}));
        push(json!({"type":"status"}));
        assert!(activity(&db,id).unwrap().is_null());
    }
}
