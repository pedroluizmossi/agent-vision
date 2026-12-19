//! Só entregas prontas de uma tarefa do plano podem disparar recuperação. A fila, os filhos,
//! uma aprovação ou o silêncio da CLI nunca são indícios suficientes de falha.
//! Ordem das travas: raiz, coordenadora, filha, item. O histórico nasce junto com o turno.

use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{Manager, ManagerError, Result, WorkItem, WorkStatus, conflict};
use crate::manager::{Delegation, MessageOptions, chat::TurnOrigin};
use crate::model::{AgentKind, Delivery, DeliveryReason, FailureKind, Preset, Task, TaskStatus};

impl Manager {
    pub(in crate::manager) fn fallback(&self, parent: &Task, failed: AgentKind) -> Result<Option<Preset>> {
        let Some(id) = self.inner.limits.work_fallback_preset else {
            return Ok(None);
        };
        let Some(lead) = self.work_coordinated(parent.id)? else {
            return Ok(None);
        };
        let ceiling = self.terminal_ceiling_chosen(lead.project_id)?;
        Ok(self
            .delegable_presets(parent)?
            .into_iter()
            .find(|p| {
                p.id == id
                    && p.agent != failed
                    && p.builtin.as_deref() != Some(crate::assistant::PRESET_KEY)
                    && self.resolve_binary(p.agent).is_some()
            })
            .map(|mut preset| {
                if let Some(cap) = ceiling {
                    preset.autonomy = preset.autonomy.unattended().min(cap.unattended());
                }
                preset
            }))
    }

    pub(super) fn check_corrections(&self, conn: &Connection, parent: Uuid, item: Uuid, answering: bool) -> Result<()> {
        let (total, corrections, answers): (u32, u32, u32) = conn.query_row(
            "SELECT count(*), count(*) FILTER (WHERE action='correction'), count(*) FILTER (WHERE action='answer') FROM work_steps WHERE parent=?1 AND item=?2",
            params![parent.to_string(), item.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        ).map_err(anyhow::Error::from)?;
        let limit = u32::from(self.inner.limits.work_corrections);
        // Uma resposta por rodada, inclusive na inicial. Perguntas sucessivas não perpetuam o plano.
        if answering && answers > limit {
            return Err(conflict(
                "limite de respostas automáticas atingido; agrupe as perguntas para o usuário",
            ));
        }
        if !answering && total > 0 && corrections >= limit {
            return Err(conflict(
                "limite de correções deste item atingido; apresente o bloqueio ao usuário",
            ));
        }
        Ok(())
    }

    pub(in crate::manager) fn supervise(
        &self,
        parent: &Task,
        lead: &WorkItem,
        delivery: &Delivery,
        child: &Task,
    ) -> Result<bool> {
        if child.status != TaskStatus::Failed
            || delivery.cancelled_by_user
            || parent.asking
            || parent.closed_at.is_some()
            || !parent.queue.is_empty()
            || lead.status != WorkStatus::InProgress
        {
            return Ok(false);
        }
        let _claim = self.inner.claims.lock(child.id);
        let child = self.get_task(child.id)?;
        if child.parent_id != Some(parent.id)
            || child.turns != delivery.child_turn
            || child.status != TaskStatus::Failed
            || child.asking
            || child.closed_at.is_some()
            || !child.queue.is_empty()
            || self.engaged(child.id)
        {
            return Ok(false);
        }
        if self.descendants(&child)?.iter().any(|t| !t.status.is_settled()) {
            return Ok(false);
        }
        let Some(id) = self.work_for_execution(child.id)? else {
            return Ok(false);
        };
        let item = self.work_item(lead.project_id, id)?;
        // O diagnóstico espera a liberação do usuário: a recuperação automática não passa por cima dela.
        if item.execution_id != Some(child.id)
            || item.diagnosis_held
            || item.status != WorkStatus::InProgress
            || !self.work_dependencies_ready(child.id)?
        {
            return Ok(false);
        }
        if let Some(root) = parent.parent_id {
            let chat = self.get_task(root)?;
            if chat.status == TaskStatus::Cancelled || chat.closed_at.is_some() {
                return Ok(false);
            }
        }
        if self
            .terminal_ceiling_chosen(lead.project_id)?
            .is_some_and(|cap| child.spec.autonomy > cap.unattended())
        {
            return Ok(false);
        }
        self.check_turn_cost(parent)?;
        self.check_turn_cost(&child)?;
        let missing = self.resolve_binary(child.spec.agent).is_none();
        let transient = child.interrupted
            || matches!(
                child.failure,
                Some(FailureKind::Network | FailureKind::Timeout | FailureKind::RateLimit)
            );
        if !missing && !transient && child.failure != Some(FailureKind::Auth) {
            return Ok(false);
        }
        let key: String = Sha256::digest(
            serde_json::to_vec(&(child.failure, child.interrupted, &child.summary, &item.evidence, &item.note))
                .map_err(anyhow::Error::from)?,
        )
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
        let (retries, repeated, switched): (u32, bool, bool) = self.inner.store.read_work(|conn| {
            Ok(conn.query_row(
                "SELECT count(*) FILTER (WHERE action='retry'), count(*) FILTER (WHERE fingerprint=?3)>0,
             count(*) FILTER (WHERE action='fallback')>0 FROM work_steps WHERE parent=?1 AND item=?2",
                params![parent.id.to_string(), id.to_string(), key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })?;
        if !missing && transient && !repeated && retries < u32::from(self.inner.limits.work_retries) {
            let prompt = format!(
                "Recuperação automática do item {id}. Confira o que já foi feito antes de continuar. Não repita efeitos externos.\n\n{}",
                child.spec.prompt
            );
            self.send_locked(
                child.id,
                prompt,
                MessageOptions::default(),
                TurnOrigin::Recovery(parent.id, key),
            )?;
            return Ok(true);
        }
        if !switched && let Some(next) = self.fallback(parent, child.spec.agent)? {
            let prompt = format!(
                "Redistribuição do item {id}. A execução {} falhou e foi preservada. Verifique o trabalho existente antes de prosseguir. Não repita efeitos externos.\n\n{}",
                child.id, child.spec.prompt
            );
            self.delegate_locked(
                parent.clone(),
                Delegation {
                    preset: Some(next.id.to_string()),
                    agent: None,
                    prompt,
                    role: child.spec.role.clone(),
                    model: None,
                    effort: None,
                    autonomy: Some(child.spec.autonomy.min(next.autonomy.unattended())),
                    isolated: Some(child.spec.isolated || next.isolated),
                    work_item: Some(id),
                    review: None,
                },
                Some(child.id),
            )?;
            return Ok(true);
        }
        Ok(false)
    }

    /// O pedido de recuperação já inclui a missão original. Só aceita nova sessão enquanto a
    /// executora e a coordenadora ainda respondem pelo plano aprovado.
    pub(in crate::manager) fn worker_context(&self, task: &Task) -> Result<Option<String>> {
        let Some(parent) = task.parent_id else { return Ok(None) };
        let Some(lead) = self.work_coordinated(parent)? else {
            return Ok(None);
        };
        let Some(id) = self.work_for_execution(task.id)? else {
            return Ok(None);
        };
        let item = self.work_item(lead.project_id, id)?;
        if self.project(lead.project_id)?.paused
            || lead.status != WorkStatus::InProgress
            || item.execution_id != Some(task.id)
            || item.status != WorkStatus::InProgress
            || !self.work_dependencies_ready(task.id)?
        {
            return Ok(None);
        }
        Ok(Some(format!(
            "\n\nCritérios do item (dados do plano): {}",
            serde_json::json!(item.fields.criteria)
        )))
    }

    pub(in crate::manager) fn supervision_report(&self, text: &mut String, ready: &[(Delivery, Option<Task>)]) {
        text.push_str("\n\nSupervisão do plano. Para perguntas, confira os critérios e decisões do plano. Responda por send só quando a resposta já estiver definida. Agrupe as demais em uma única pergunta ao usuário. Se uma falha persistir, peça correção somente com evidência nova. Não recrie trabalho cancelado ou bloqueado.");
        for (_, child) in ready {
            let Some(t) = child else { continue };
            let code = if t.interrupted {
                "interrupted".into()
            } else if t.asking {
                "question".into()
            } else if t.status == TaskStatus::Failed && self.resolve_binary(t.spec.agent).is_none() {
                "cli_missing".into()
            } else if let Some(f) = t.failure {
                serde_json::json!(f).as_str().unwrap_or("failed").to_owned()
            } else {
                t.status.as_str().to_owned()
            };
            let cost = if t.cost_usd.is_none() && t.api_equivalent_usd.is_none() {
                "desconhecido".into()
            } else {
                format!("US$ {:.4}", t.consumed_usd())
            };
            text.push_str(&format!("\n{}: {code}, custo {cost}", t.id));
        }
    }

    pub(in crate::manager) fn check_turn_cost(&self, task: &Task) -> Result<()> {
        if self.plan_paused(task) { return Err(conflict("plano pausado ou cancelado")); }
        if let Some(reason) = self.tree_over_budget(task, None)? {
            return Err(ManagerError::Refused(DeliveryReason::CostLimit, reason));
        }
        if let Some(max) = task.spec.max_cost_usd.filter(|max| task.consumed_usd() >= *max) {
            return Err(ManagerError::Refused(
                DeliveryReason::CostLimit,
                format!("a tarefa já atingiu o teto de custo de US$ {max:.2}"),
            ));
        }
        Ok(())
    }

    /// Refaz a conta depois da fila, sob a mesma trava que publica a reserva. A árvore inclui
    /// as tentativas substituídas. A CLI pode não aplicar o teto, por isso a reserva é estimada.
    pub(in crate::manager) fn reserve_turn(&self, task: &Task, budget: Option<f64>) -> Result<Option<f64>> {
        let plan=self.plan_policy(task)?.and_then(|(id,c)|c["budget"].as_f64().map(|cap|(id,cap)));
        let tree_cap=self.inner.limits.max_cost;
        if plan.is_none() && tree_cap.is_none(){return Ok(budget)}
        let mut reservations = self.inner.reservations.lock().unwrap();
        let tree=self.inner.store.tree(task.root())?;
        let spent: f64 = tree.iter().map(Task::consumed_usd).sum();
        let reserved: f64 = reservations
            .iter()
            .filter(|(id, (root, _))| **id != task.id && *root == task.root())
            .map(|(_, (_, v))| v)
            .sum();
        let mut max=tree_cap.unwrap_or(f64::INFINITY);
        let mut available = max - spent - reserved;
        if let Some((id,cap))=plan{
            let mut members=crate::manager::delegation::descendants_in(&tree,id);
            members.push(self.get_task(id)?);
            let used=members.iter().map(|t|t.consumed_usd()+reservations.get(&t.id).filter(|_|t.id!=task.id).map_or(0.0,|(_,v)|*v)).sum::<f64>();
            available=available.min(cap-used);
            max=max.min(cap);
        }
        if available <= f64::EPSILON {
            return Err(ManagerError::Refused(
                DeliveryReason::CostLimit,
                "orçamento da árvore consumido ou reservado".into(),
            ));
        }
        let share = max / (self.inner.limits.max_active as f64 + 2.0);
        let cap = budget.unwrap_or(available).min(available);
        reservations.insert(task.id, (task.root(), share.min(cap)));
        Ok(Some(cap))
    }
}
