//! O estado do trabalho não é derivado do resultado da CLI. Uma execução responsável pode
//! declarar prontidão, mas só o fechamento do turno aplica a política do item.
//!
//! Feature e épico podem receber uma execução coordenadora (ADR 0018): ela não implementa, delega
//! as tarefas descendentes com `delegate` + `work_item`, e cada subtarefa vira a execução
//! responsável pela sua tarefa. O pai acompanha os filhos: começa quando um filho começa, vai para
//! revisão quando todos são aceitos (o aceite do conjunto continua explícito) e volta a andar quando
//! um filho é reaberto.
//!
//! A coordenadora nasce ligada ao item ([`Manager::bind_work_execution`]) ou, na orquestração direta (ADR 0076), é uma conversa
//! que já existia e passa a responder por ele quando o plano dela é aprovado ([`Manager::approve_plan_for`]).

mod coordination;
mod proposal;
mod supervision;
mod verification;
pub(super) use verification::ReviewSeen;
mod control;
pub(crate) mod outcomes;

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use rusqlite::{Connection, Transaction};
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::{Task, TaskStatus};
use crate::store::{UNSETTLED, off_runtime, work as db};
use crate::work::{ExternalWork, PromptLang, WorkAcceptor, WorkAction, WorkBlock, WorkChild, WorkFields, WorkItem, WorkKind, WorkStatus};

const MAX_WORK_DESCENDANTS: usize = 100;
/// A pergunta vira a nota do item, cortada para caber nos 4096 bytes de uma nota.
const WORK_NOTE_CHARS: usize = 1_000;
/// Tetos em bytes, também do que vem da fonte ao trazer um item ([`Manager::import_work_item`]).
const MAX_TITLE: usize = 512;
const MAX_DESCRIPTION: usize = 32_768;
const MAX_IMPORT_KINDS: usize = 50;
const MAX_DIAGNOSIS: usize = 8192;
const MAX_IMPORT_KIND_CHARS: usize = 128;

fn invalid(message: &str) -> ManagerError { ManagerError::Invalid(message.into()) }
fn conflict(message: &str) -> ManagerError { ManagerError::Conflict(message.into()) }
fn get(conn: &Connection, project: Uuid, id: Uuid) -> Result<WorkItem> {
    db::get(conn, id)?.filter(|item| item.project_id == project).ok_or(ManagerError::NotFound(id))
}

fn validate(items: &[WorkItem], item: &WorkItem) -> Result<()> {
    let find = |id| items.iter().find(|i| i.id == id);
    if item.fields.title.trim().is_empty() || item.fields.title.len() > MAX_TITLE || item.fields.description.len() > MAX_DESCRIPTION {
        return Err(invalid("título ou descrição inválidos"));
    }
    if item.fields.criteria.len() > 20 || item.fields.criteria.iter().any(|c| c.trim().is_empty() || c.len() > 2048) {
        return Err(invalid("critérios inválidos (até 20 critérios de 2048 bytes)"));
    }
    if let Some(id) = item.fields.parent_id {
        let want = match item.kind {
            WorkKind::Epic => return Err(invalid("épico não aceita pai")),
            WorkKind::Feature => WorkKind::Epic,
            WorkKind::Task => WorkKind::Feature,
        };
        if !find(id).is_some_and(|p| p.kind == want) {
            return Err(invalid("pai incompatível ou fora do projeto"));
        }
    }
    if item.fields.dependencies.len() > 100 {
        return Err(invalid("no máximo 100 dependências"));
    }
    if item.fields.diagnose_first && item.kind != WorkKind::Task {
        return Err(invalid("diagnóstico antes do conserto só vale em tarefa"));
    }
    let mut seen = std::collections::HashSet::new();
    let mut pending = item.fields.dependencies.clone();
    while let Some(id) = pending.pop() {
        if id == item.id { return Err(invalid("dependência cíclica")); }
        if seen.insert(id) {
            let next = find(id).ok_or_else(|| invalid("dependência fora do projeto"))?;
            if item.kind != WorkKind::Task || next.kind != WorkKind::Task {
                return Err(invalid("dependências valem entre tarefas"));
            }
            pending.extend(&next.fields.dependencies);
        }
    }
    Ok(())
}

/// Corta em `max` bytes, sem partir um caractere, e marca o corte com reticências.
fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.len() <= max { return text.to_owned(); }
    format!("{}…", text[..text.floor_char_boundary(max - '…'.len_utf8())].trim_end())
}

/// O item pede o diagnóstico e a execução ainda não o registrou.
fn diagnosis_pending(item: &WorkItem) -> bool {
    item.kind == WorkKind::Task && item.fields.diagnose_first && item.diagnosis.is_none()
}

/// A pasta da execução mudou desde o começo do turno de diagnóstico. Só compara a mesma pasta: a worktree
/// pode ter nascido depois do retrato, e aí não há o que afirmar.
fn diagnosis_touched(conn: &Connection, task: &Task) -> anyhow::Result<bool> {
    let Some((base, data)) = verification::proof(conn, task.id, "diagnosis_base")? else { return Ok(false) };
    Ok(data["dir"] == task.run_dir() && verification::place(task).is_ok_and(|now| now != base))
}

fn refuse_linked(conn: &Connection, project: Uuid, id: Uuid, link: &ExternalWork) -> Result<()> {
    match db::linked_elsewhere(conn, project, id, link)? {
        Some(other) => Err(ManagerError::Conflict(format!("este item da fonte já está vinculado a \"{}\"", other.fields.title))),
        None => Ok(()),
    }
}

/// O tipo da fonte é um defeito (`Bug` e os nomes parecidos).
fn is_defect(kind: &str) -> bool {
    matches!(kind.trim().to_lowercase().as_str(), "bug" | "defect" | "defeito")
}

fn new_item(project: Uuid, kind: WorkKind, fields: WorkFields) -> WorkItem {
    WorkItem { id: Uuid::new_v4(), project_id: project, kind, fields,
        status: WorkStatus::Open, execution_id: None, note: None, diagnosis: None, diagnosis_held: false, evidence: vec![], accepted_at: None, accepted_by: None, revision: 1,
        check: None, blocked: None, integrated: false }
}

/// O item planejado e o vínculo de um item da fonte, ainda não gravados.
fn imported(project: Uuid, kind: WorkKind, parent: Option<Uuid>, remote: &crate::integrations::WorkItem,
    remote_state: Option<String>) -> (WorkItem, ExternalWork) {
    let item = new_item(project, kind, WorkFields {
        title: clip(&remote.title, MAX_TITLE),
        description: clip(remote.body.as_deref().unwrap_or_default(), MAX_DESCRIPTION),
        parent_id: parent,
        // Defeito trazido como tarefa pede o diagnóstico primeiro; o usuário desmarca no editor.
        diagnose_first: kind == WorkKind::Task && remote.kind.as_deref().is_some_and(is_defect),
        ..WorkFields::default()
    });
    let link = ExternalWork {
        provider: remote.provider.clone(), item: remote.id.clone(), url: remote.url.clone(),
        remote_state, synced_at: None, error: None, local_status: item.status,
    };
    (item, link)
}

fn save_tree(tx: &Transaction<'_>, root: &WorkItem, children: Vec<WorkChild>) -> Result<()> {
    validate(&db::list(tx, root.project_id)?, root)?;
    db::save(tx, root)?;
    let mut remaining = MAX_WORK_DESCENDANTS;
    append_children(tx, root, children, &mut remaining)
}

fn append_children(tx: &Transaction<'_>, parent: &WorkItem, children: Vec<WorkChild>, remaining: &mut usize) -> Result<()> {
    for WorkChild { kind, title, description, criteria, children } in children {
        if *remaining == 0 {
            return Err(invalid("no máximo 100 descendentes por operação"));
        }
        *remaining -= 1;
        let item = new_item(parent.project_id, kind, WorkFields {
            title, description, criteria, parent_id: Some(parent.id), ..WorkFields::default()
        });
        validate(std::slice::from_ref(parent), &item)?;
        db::save(tx, &item)?;
        append_children(tx, &item, children, remaining)?;
    }
    Ok(())
}

fn ready(conn: &Connection, item: &WorkItem) -> anyhow::Result<bool> {
    for id in &item.fields.dependencies {
        if !db::get(conn, *id)?.is_some_and(|dep| dep.status == WorkStatus::Accepted) { return Ok(false); }
    }
    Ok(true)
}

fn bindable(conn: &Connection, project: Uuid, id: Uuid, revision: i64, retry_of: Option<Uuid>) -> Result<WorkItem> {
    let item = get(conn, project, id)?;
    if item.revision != revision {
        return Err(conflict("o item mudou enquanto a execução era preparada"));
    }
    if matches!(item.status, WorkStatus::Accepted | WorkStatus::InReview) {
        return Err(conflict("este item não pode receber uma execução agora"));
    }
    if item.kind != WorkKind::Task && !has_pending_task(&db::list(conn, project)?, &item) {
        return Err(conflict("a feature ou o épico não tem tarefa pendente"));
    }
    if let Some(previous) = item.execution_id {
        if retry_of.is_some_and(|id| id != previous) {
            return Err(conflict("outra tentativa é responsável por este item"));
        }
        if active(conn, previous)? { return Err(conflict("o item já tem uma execução ativa")); }
    }
    Ok(item)
}

/// As tarefas abaixo do item, na ordem do backlog.
fn tasks_below<'a>(items: &'a [WorkItem], item: &WorkItem) -> Vec<&'a WorkItem> {
    items.iter().filter(|i| i.kind == WorkKind::Task && descends(items, i.id, item.id)).collect()
}

fn has_pending_task(items: &[WorkItem], item: &WorkItem) -> bool {
    tasks_below(items, item).iter().any(|task| task.status != WorkStatus::Accepted)
}

/// Os itens de um projeto, lidos uma vez, para o bloqueio de cada um.
struct Plan<'a> {
    by_id: HashMap<Uuid, &'a WorkItem>,
    /// Quem tem tarefa sem aceite abaixo.
    pending: HashSet<Uuid>,
}

impl<'a> Plan<'a> {
    fn new(items: &'a [WorkItem]) -> Self {
        let by_id: HashMap<Uuid, &WorkItem> = items.iter().map(|i| (i.id, i)).collect();
        let mut pending = HashSet::new();
        for task in items.iter().filter(|i| i.kind == WorkKind::Task && i.status != WorkStatus::Accepted) {
            let mut above = task.fields.parent_id;
            // Quem já entrou levou os de cima dele junto.
            while let Some(id) = above.filter(|id| pending.insert(*id)) {
                above = by_id.get(&id).and_then(|i| i.fields.parent_id);
            }
        }
        Self { by_id, pending }
    }

    fn ready(&self, item: &WorkItem) -> bool {
        item.fields.dependencies.iter().all(|id| self.by_id.get(id).is_some_and(|dep| dep.status == WorkStatus::Accepted))
    }
}

/// Por que o item não aceita execução agora. O envio confere em [`bindable`], com uma diferença: lá a
/// dependência pendente não recusa, porque o `Runner` espera por ela antes de começar.
fn block(conn: &Connection, plan: &Plan, item: &WorkItem) -> anyhow::Result<Option<WorkBlock>> {
    Ok(match item.status {
        WorkStatus::Accepted => Some(WorkBlock::Accepted),
        WorkStatus::InReview if verification::pending_merge(conn, item)? => Some(WorkBlock::PendingMerge),
        WorkStatus::InReview => Some(WorkBlock::InReview),
        _ if item.execution_id.map(|e| active(conn, e)).transpose()?.unwrap_or(false) => Some(WorkBlock::Active),
        _ if !plan.ready(item) => Some(WorkBlock::Dependencies),
        _ if item.kind != WorkKind::Task && !plan.pending.contains(&item.id) => Some(WorkBlock::NoPendingTasks),
        _ => None,
    })
}

/// Preenche `blocked` nos itens de um projeto.
fn fill_blocks(conn: &Connection, items: &mut [WorkItem]) -> anyhow::Result<()> {
    let plan = Plan::new(items);
    let blocks = items.iter().map(|item| block(conn, &plan, item)).collect::<anyhow::Result<Vec<_>>>()?;
    for (item, blocked) in items.iter_mut().zip(blocks) {
        item.blocked = blocked;
        item.check = verification::last_check(conn, item)?;
        item.integrated = verification::integrated(conn, item)?;
    }
    Ok(())
}

/// O item como a API o devolve, com o bloqueio calculado.
fn shown(conn: &Connection, mut item: WorkItem) -> anyhow::Result<WorkItem> {
    item.blocked = block(conn, &Plan::new(&db::list(conn, item.project_id)?), &item)?;
    item.check = verification::last_check(conn, &item)?;
    item.integrated = verification::integrated(conn, &item)?;
    Ok(item)
}

fn coordinated(conn: &Connection, execution: Uuid) -> anyhow::Result<Option<WorkItem>> {
    let Some(id) = db::execution_item_id(conn, execution)? else { return Ok(None) };
    Ok(db::get(conn, id)?.filter(|item| item.kind != WorkKind::Task && item.execution_id == Some(execution)))
}

fn active(conn: &Connection, execution: Uuid) -> anyhow::Result<bool> {
    Ok(conn.query_row(&format!("SELECT EXISTS(SELECT 1 FROM tasks WHERE id=?1 AND status IN {UNSETTLED})"),
        [execution.to_string()], |row| row.get(0))?)
}

/// Vigia as tarefas de `lead` que ainda não podem começar: quando liberarem, a coordenadora é retomada.
fn watch_blocked(conn: &Connection, lead: &WorkItem, execution: Uuid) -> anyhow::Result<()> {
    for target in tasks_below(&db::list(conn, lead.project_id)?, lead) {
        if target.status == WorkStatus::Open && target.execution_id.is_none() && !ready(conn, target)? {
            db::watch(conn, lead, target, execution)?;
        }
    }
    Ok(())
}

/// `id` fica abaixo de `ancestor` na hierarquia.
fn descends(items: &[WorkItem], id: Uuid, ancestor: Uuid) -> bool {
    let mut current = items.iter().find(|i| i.id == id).and_then(|i| i.fields.parent_id);
    for _ in 0..items.len() {
        match current {
            Some(parent) if parent == ancestor => return true,
            Some(parent) => current = items.iter().find(|i| i.id == parent).and_then(|i| i.fields.parent_id),
            None => return false,
        }
    }
    false
}

fn ancestors(conn: &Connection, item: &WorkItem) -> anyhow::Result<Vec<WorkItem>> {
    let mut out = Vec::new();
    let mut next = item.fields.parent_id;
    // Épico → feature → tarefa: no máximo dois níveis acima.
    while let Some(id) = next.filter(|_| out.len() < 2) {
        let Some(parent) = db::get(conn, id)? else { break };
        next = parent.fields.parent_id;
        out.push(parent);
    }
    Ok(out)
}

/// Um filho começou: o pai aberto passa a andar.
fn start_ancestors(conn: &Connection, item: &WorkItem) -> anyhow::Result<()> {
    for mut parent in ancestors(conn, item)? {
        if parent.status == WorkStatus::Open {
            parent.status = WorkStatus::InProgress;
            parent.revision += 1;
            db::save(conn, &parent)?;
        }
    }
    Ok(())
}

/// Um filho deixou de estar aceito: o pai aceito ou em revisão volta a andar.
fn reopen_ancestors(conn: &Connection, item: &WorkItem) -> anyhow::Result<()> {
    for mut parent in ancestors(conn, item)? {
        match parent.status {
            WorkStatus::Accepted => db::clear_acceptance(conn, &parent)?,
            WorkStatus::InReview => {}
            _ => continue,
        }
        parent.status = WorkStatus::InProgress;
        parent.accepted_at = None;
        parent.accepted_by = None;
        parent.evidence.clear();
        parent.revision += 1;
        db::save(conn, &parent)?;
    }
    Ok(())
}

fn accept(conn: &Connection, item: &mut WorkItem, by: WorkAcceptor) -> Result<()> {
    if verification::pending_merge(conn, item)? {
        return Err(conflict("aguarde a revisão e a integração na worktree da coordenação antes de aceitar"));
    }
    item.status = WorkStatus::Accepted;
    item.accepted_at = Some(Utc::now());
    item.accepted_by = Some(by);
    item.revision += 1;
    db::record_acceptance(conn, item)?;
    outcomes::record_item(conn, item, outcomes::Event::Accepted);
    Ok(settle_parent(conn, item)?)
}

/// O aceite foi do usuário, e só ele o desfaz. O item aceito antes de existir `accepted_by` não diz quem
/// foi: vale o que o item exigia.
fn accepted_by_user(item: &WorkItem, execution: &Task) -> bool {
    match item.accepted_by {
        Some(by) => by == WorkAcceptor::User,
        None => item.fields.review_required || item.fields.integration_required || execution.spec.review_with.is_some(),
    }
}

/// Todos os filhos aceitos põem o pai em revisão, a não ser que uma execução coordenadora ainda
/// rode nele: ela fecha o pai no fim do turno ([`Manager::finish_work`]).
fn settle_parent(conn: &Connection, item: &WorkItem) -> anyhow::Result<()> {
    let Some(mut parent) = item.fields.parent_id.map(|id| db::get(conn, id)).transpose()?.flatten() else { return Ok(()) };
    if !matches!(parent.status, WorkStatus::Open | WorkStatus::InProgress)
        || parent.execution_id.map(|e| active(conn, e)).transpose()?.unwrap_or(false)
        || !children_accepted(conn, &parent, Some(item))?
    {
        return Ok(());
    }
    if verification::required(conn, &parent)? { return Ok(()); }
    parent.status = WorkStatus::InReview;
    parent.revision += 1;
    db::save(conn, &parent)
}

/// Todos os filhos de `item` estão aceitos; `changed` é um filho ainda não gravado com o estado novo.
fn children_accepted(conn: &Connection, item: &WorkItem, changed: Option<&WorkItem>) -> anyhow::Result<bool> {
    let children: Vec<_> = db::list(conn, item.project_id)?.into_iter().filter(|c| c.fields.parent_id == Some(item.id)).collect();
    let status = |c: &WorkItem| changed.filter(|n| n.id == c.id).map_or(c.status, |n| n.status);
    Ok(!children.is_empty() && children.iter().all(|c| status(c) == WorkStatus::Accepted))
}

/// Tira o aceite do item e o deixa em `status`. Reaberto é outro problema: o diagnóstico anterior não vale para ele.
fn reopen(conn: &Connection, item: &mut WorkItem, status: WorkStatus) -> Result<()> {
    item.status = status;
    item.accepted_at = None;
    item.accepted_by = None;
    item.diagnosis = None;
    item.diagnosis_held = false;
    item.revision += 1;
    outcomes::record_item(conn, item, outcomes::Event::Reopened);
    db::clear_acceptance(conn, item)?;
    reopen_ancestors(conn, item)?;
    Ok(())
}

/// Quem coordena o plano e precisa saber do aceite ou da reabertura de `item`, já gravado: as coordenadoras que o aceite
/// liberou e, na reabertura, as de cima dele (a que parou perguntando é avisada).
fn leads_to_resume(conn: &Connection, item: &WorkItem, action: WorkAction) -> Result<(Vec<Uuid>, Vec<Uuid>)> {
    let mut released = coordination::update_targets(conn, item, action)?;
    let above = || -> Result<Vec<Uuid>> { Ok(ancestors(conn, item)?.iter().filter_map(|a| a.execution_id).collect()) };
    let mut reopened = Vec::new();
    match action {
        WorkAction::Accept => {
            for id in above()? {
                if !released.contains(&id) { released.push(id); }
            }
        }
        WorkAction::Reopen => reopened = above()?,
        WorkAction::RequestChanges => {}
    }
    Ok((released, reopened))
}

impl Manager {
    fn check_work_project(&self, project: Uuid) -> Result<()> {
        self.project(project).map(drop)
    }

    pub fn work_items(&self, project: Uuid) -> Result<Vec<WorkItem>> {
        self.check_work_project(project)?;
        Ok(self.inner.store.read_work(|conn| {
            let mut items = db::list(conn, project)?;
            fill_blocks(conn, &mut items)?;
            Ok(items)
        })?)
    }

    /// O planejamento de todos os projetos cadastrados, com o vínculo de cada execução ao item dela.
    pub fn work_overview(&self) -> Result<crate::work::WorkOverview> {
        let projects: Vec<Uuid> = self.projects()?.into_iter().map(|p| p.id).collect();
        let (items, executions, links) = self.inner.store.read_work(|conn| {
            let (mut items, executions) = db::overview(conn, &projects)?;
            // Cada projeto é um trecho seguido da lista.
            for chunk in items.chunk_by_mut(|a, b| a.project_id == b.project_id) { fill_blocks(conn, chunk)?; }
            let links = db::links(conn, &items)?;
            Ok((items, executions, links))
        })?;
        Ok(crate::work::WorkOverview { items, executions, links })
    }

    pub fn work_item(&self, project: Uuid, id: Uuid) -> Result<WorkItem> {
        self.check_work_project(project)?;
        self.inner.store.read_work(|conn| {
            db::get(conn, id)?.filter(|item| item.project_id == project).map(|item| shown(conn, item)).transpose()
        })?.ok_or(ManagerError::NotFound(id))
    }

    /// Inclui os descendentes, que podem mudar sem incrementar a revisão do pai.
    pub(super) fn plan_revisions(&self, project: Uuid, id: Uuid) -> Result<Vec<(Uuid, i64)>> {
        let items = self.inner.store.read_work(|conn| db::list(conn, project))?;
        Ok(items.iter().filter(|i| i.id == id || descends(&items, i.id, id)).map(|i| (i.id, i.revision)).collect())
    }

    /// O prompt com que o item é executado ([`crate::work::execution_prompt`]).
    pub fn work_prompt(&self, project: Uuid, id: Uuid, lang: PromptLang) -> Result<String> {
        let item = self.work_item(project, id)?;
        let items = self.inner.store.read_work(|conn| db::list(conn, project))?;
        Ok(crate::work::execution_prompt(&item, &tasks_below(&items, &item), &items, lang))
    }

    pub fn create_work_item(&self, project: Uuid, kind: WorkKind, fields: WorkFields) -> Result<WorkItem> {
        self.create_work_item_with_children(project, kind, fields, Vec::new())
    }

    pub fn create_work_item_with_children(&self, project: Uuid, kind: WorkKind, fields: WorkFields, children: Vec<WorkChild>) -> Result<WorkItem> {
        self.check_work_project(project)?;
        let item = self.inner.store.write_work(|tx| {
            let item = new_item(project, kind, fields);
            save_tree(tx, &item, children)?;
            // Filho novo num pai aceito: o conjunto deixou de estar entregue.
            reopen_ancestors(tx, &item)?;
            Ok(shown(tx, item)?)
        })?;
        Ok(item)
    }

    /// Traz um item da fonte para o plano: o item nasce já vinculado, na mesma transação. Nada é escrito
    /// na fonte, e critérios não são inventados: o corpo inteiro vira a descrição.
    pub fn import_work_item(&self, project: Uuid, kind: WorkKind, parent: Option<Uuid>, remote: &crate::integrations::WorkItem, remote_state: Option<String>) -> Result<WorkItem> {
        self.check_work_project(project)?;
        let (item, link) = imported(project, kind, parent, remote, remote_state);
        let item = self.inner.store.write_work(|tx| {
            refuse_linked(tx, project, item.id, &link)?;
            save_tree(tx, &item, Vec::new())?;
            reopen_ancestors(tx, &item)?;
            db::save_external(tx, item.id, &link)?;
            Ok(shown(tx, item)?)
        })?;
        Ok(item)
    }

    /// Traz um item da fonte já com a execução que saiu dele antes de ele estar no plano. O item nasce **em revisão**:
    /// quem aceita é o usuário, porque a execução não viu critérios nem declarou a entrega. Só uma tarefa principal que
    /// acabou bem, deste item, neste projeto e que não responde por outro item.
    pub fn import_work_item_with_execution(&self, project: Uuid, parent: Option<Uuid>, remote: &crate::integrations::WorkItem,
        remote_state: Option<String>, execution: Uuid) -> Result<WorkItem> {
        let _claim = self.inner.claims.lock(execution);
        let task = self.get_task(execution)?;
        let refuse = |why: &str| Err(conflict(why));
        if task.parent_id.is_some() || task.spec.chat || crate::direct::is_direct(&task) { return refuse("só uma tarefa principal pode responder pelo item"); }
        if !task.status.succeeded() { return refuse("a execução não terminou bem"); }
        if !task.spec.source.as_ref().is_some_and(|source| crate::integrations::same_remote(source, remote)) {
            return refuse("a execução não saiu deste item");
        }
        if self.project_for(&task.spec.cwd)?.map(|p| p.id) != Some(project) { return refuse("a execução é de outro projeto"); }
        self.check_work_project(project)?;
        let (mut item, mut link) = imported(project, WorkKind::Task, parent, remote, remote_state);
        item.execution_id = Some(execution);
        item.status = WorkStatus::InReview;
        // O conserto já foi feito: não há o que diagnosticar antes.
        item.fields.diagnose_first = false;
        link.local_status = item.status;
        self.inner.store.write_work(|tx| {
            refuse_linked(tx, project, item.id, &link)?;
            if db::execution_item_id(tx, execution)?.is_some() { return refuse("a execução já responde por outro item"); }
            save_tree(tx, &item, Vec::new())?;
            db::adopt(tx, &item, execution)?;
            reopen_ancestors(tx, &item)?;
            start_ancestors(tx, &item)?;
            db::save_external(tx, item.id, &link)?;
            Ok(shown(tx, item)?)
        })
    }

    pub fn update_work_item(&self, project: Uuid, id: Uuid, fields: WorkFields) -> Result<WorkItem> {
        self.update_work_item_with_children(project, id, fields, Vec::new())
    }

    pub fn update_work_item_with_children(&self, project: Uuid, id: Uuid, fields: WorkFields, children: Vec<WorkChild>) -> Result<WorkItem> {
        self.check_work_project(project)?;
        let item = self.inner.store.write_work(|tx| {
            let mut item = get(tx, project, id)?;
            if item.status == WorkStatus::Accepted { return Err(conflict("reabra o item antes de editar")); }
            db::stop_coordination(tx, id)?;
            item.fields = fields;
            item.revision += 1;
            if item.status == WorkStatus::InReview {
                item.status = WorkStatus::InProgress;
                item.evidence.clear();
            }
            save_tree(tx, &item, children)?;
            reopen_ancestors(tx, &item)?;
            Ok(shown(tx, item)?)
        })?;
        Ok(item)
    }

    pub fn transition_work_item(&self, project: Uuid, id: Uuid, action: WorkAction, integrated: bool) -> Result<WorkItem> {
        self.check_work_project(project)?;
        let (changed, leads, reopened) = self.inner.store.write_work(|conn| {
            let mut item = get(conn, project, id)?;
            match action {
                WorkAction::Accept if item.status == WorkStatus::Accepted => return Ok((shown(conn, item)?, Vec::new(), Vec::new())),
                WorkAction::Accept => {
                    if item.fields.integration_required && !integrated && !verification::integrated(conn, &item)? { return Err(conflict("confirme a integração da entrega")); }
                    if item.kind == WorkKind::Task && item.execution_id.is_some() && item.status != WorkStatus::InReview {
                        return Err(conflict("a execução ainda não declarou a entrega pronta"));
                    }
                    if item.execution_id.map(|e| active(conn, e)).transpose()?.unwrap_or(false) {
                        return Err(conflict("o item tem execução ativa"));
                    }
                    if !ready(conn, &item)? || db::list(conn, project)?.iter().any(|child| child.fields.parent_id == Some(id) && child.status != WorkStatus::Accepted) {
                        return Err(conflict("há dependências ou itens filhos sem aceite"));
                    }
                    if verification::required(conn, &item)? {
                        if item.status != WorkStatus::InReview { return Err(conflict("falta verificar a integração do plano")); }
                        verification::valid(conn, &item)?;
                    }
                    accept(conn, &mut item, WorkAcceptor::User)?;
                }
                WorkAction::Reopen if item.status == WorkStatus::Accepted => {
                    reopen(conn, &mut item, WorkStatus::Open)?;
                }
                WorkAction::RequestChanges if item.status == WorkStatus::InReview => {
                    item.status = WorkStatus::InProgress;
                    item.revision += 1;
                    outcomes::record_item(conn, &item, outcomes::Event::Changes);
                }
                _ => return Err(conflict("transição inválida para o estado do item")),
            }
            db::save(conn, &item)?;
            let (released, reopened) = leads_to_resume(conn, &item, action)?;
            Ok((shown(conn, item)?, released, reopened))
        })?;
        self.resume_leads(leads, reopened, &changed);
        Ok(changed)
    }

    /// Avisa as coordenadoras de [`leads_to_resume`], já fora da transação.
    fn resume_leads(&self, released: Vec<Uuid>, reopened: Vec<Uuid>, item: &WorkItem) {
        for lead in released { self.resume_lead(lead); }
        for lead in reopened { self.resume_lead_reopened(lead, item); }
    }

    pub(super) fn work_for_execution(&self, id: Uuid) -> Result<Option<Uuid>> {
        Ok(self.inner.store.read_work(|conn| db::execution_item_id(conn, id))?)
    }

    /// Confere, antes de criar worktree ou mover anexos, se o item aceitaria a execução agora.
    /// O vínculo confere de novo, dentro da transação.
    pub(super) fn check_work_execution(&self, project: Uuid, id: Uuid, revision: i64, retry_of: Option<Uuid>) -> Result<()> {
        self.inner.store.read_work(|conn| Ok(bindable(conn, project, id, revision, retry_of)))?.map(drop)
    }

    pub(super) fn bind_work_execution(&self, project: Uuid, id: Uuid, revision: i64, task: &Task, start: &crate::store::deliveries::TurnStart) -> Result<()> {
        let assistant = task.parent_id.filter(|p| task.meta.get(crate::assistant::META_FROM) == Some(&p.to_string()))
            .map(|id| self.get_task(id)).transpose()?.is_some_and(|p| crate::assistant::is_conversation(&p));
        let may_coordinate = (task.parent_id.is_none() || assistant) && self.may_delegate(task);
        let _claim = self.inner.claims.lock(id);
        self.inner.store.write_work(|conn| {
            let mut item = bindable(conn, project, id, revision, task.retry_of)?;
            if assistant {
                if item.kind == WorkKind::Task || !may_coordinate {
                    return Err(invalid("a delegação do assistente exige uma coordenadora de feature ou épico"));
                }
            } else if let Some(parent) = task.parent_id {
                // Subtarefa ligada a um item: só a coordenadora de um ancestral delega, e só o que já pode começar.
                let lead = coordinated(conn, parent)?.ok_or_else(|| conflict("só a execução que coordena a feature delega os itens dela"))?;
                if lead.project_id != project || item.kind != WorkKind::Task || !descends(&db::list(conn, project)?, item.id, lead.id) {
                    return Err(invalid("o item não é uma tarefa da feature ou do épico que você coordena"));
                }
                if task.retry_of.is_none() {
                    self.check_corrections(conn, parent, id, false)?;
                }
                if !ready(conn, &item)? {
                    return Err(conflict("a tarefa depende de itens ainda sem aceite"));
                }
            }
            item.execution_id = Some(task.id);
            item.status = WorkStatus::InProgress;
            item.note = None;
            item.evidence.clear();
            item.revision += 1;
            db::bind(conn, &item, task)?;
            outcomes::record_item(conn, &item, outcomes::Event::Attempt);
            crate::Store::record_invocation(conn, task, start, false)?;
            if item.kind != WorkKind::Task && may_coordinate {
                watch_blocked(conn, &item, task.id)?;
            }
            start_ancestors(conn, &item)?;
            Ok(())
        })
    }

    /// `send` de quem delegou. Se `child` responde por uma tarefa de uma feature que `caller` coordena,
    /// a tarefa é devolvida antes: em revisão volta a andar; aceita sozinha ([`WorkAcceptor::Auto`]) é
    /// reaberta; aceita pelo usuário é recusada. A conversa continua na mesma sessão ou, com
    /// a worktree já mesclada, numa nova tentativa do mesmo item, a partir do código atual.
    pub fn send_to_child(&self, caller: Uuid, child: &Task, message: String) -> Result<Task> {
        // No meio do turno dela, sem devolver o item: ele ainda está andando.
        if self.engaged(child.id) {
            return self.send_running(caller, child.id, message);
        }
        let item = self.work_for_execution(child.id)?;
        let (Some(item), Some(_)) = (item, self.work_coordinated(caller)?) else {
            return self.send_invoked(caller, child.id, message);
        };
        let root = self.get_task(caller)?.root();
        let _root = (root != caller).then(|| self.inner.claims.lock(root));
        let claim = self.claim_invoker(caller)?;
        let _child_claim = self.inner.claims.lock(child.id);
        let child = self.get_task(child.id)?;
        if child.parent_id != Some(caller) || !child.status.is_settled() || self.engaged(child.id) {
            return Err(ManagerError::Busy(child.id));
        }
        self.check_plan_running(&child)?;
        if !child.queue.is_empty() || child.closed_at.is_some() {
            return Err(conflict("a tarefa foi fechada ou tem mensagens pendentes"));
        }
        let reason: String = message.chars().take(1_000).collect();
        let note = format!("Devolvido pela coordenadora: {reason}");
        {
            let _claim = self.inner.claims.lock(item);
            self.inner.store.write_work(|conn| {
                let Some(mut work) = db::get(conn, item)? else { return Err(ManagerError::NotFound(item)) };
                if work.diagnosis_held {
                    return Err(conflict("o diagnóstico deste item espera a liberação do usuário; relate isso e encerre o turno"));
                }
                self.check_corrections(conn, caller, item, child.asking)?;
                if work.execution_id != Some(child.id) {
                    return Err(conflict("outra execução já responde por este item"));
                }
                if matches!(work.status, WorkStatus::InReview | WorkStatus::Accepted)
                    && ancestors(conn, &work)?.iter().any(|a| a.status == WorkStatus::Accepted) {
                    return Err(conflict("o usuário aceitou a feature ou o épico; peça a ele para reabrir antes de devolver"));
                }
                match work.status {
                    WorkStatus::InReview => {}
                    WorkStatus::Accepted if accepted_by_user(&work, &child) => {
                        return Err(conflict("o usuário aceitou este item; peça a ele para reabrir antes de devolver"));
                    }
                    WorkStatus::Accepted => db::clear_acceptance(conn, &work)?,
                    _ => return Ok(()),
                }
                work.status = WorkStatus::InProgress;
                work.accepted_at = None;
                work.accepted_by = None;
                work.evidence.clear();
                work.note = Some(note.clone());
                work.revision += 1;
                outcomes::record_item(conn, &work, outcomes::Event::Changes);
                db::save(conn, &work)?;
                reopen_ancestors(conn, &work)?;
                Ok(())
            })?;
        }
        let merged = child.worktree.as_ref().is_some_and(|w| w.state != crate::model::WorktreeState::Active);
        if !merged {
            return self.send_locked(child.id, message, super::MessageOptions::default(), super::chat::TurnOrigin::Invoked(caller));
        }
        // A worktree foi mesclada e removida: uma nova tentativa do mesmo item, que já parte do código mesclado.
        let summary: String = child.summary.as_deref().unwrap_or_default().chars().take(2_000).collect();
        let prompt = format!(
            "{}\n\n---\nAjuste pedido por quem coordena. A tentativa anterior ({}) já foi mesclada: o código dela está \
             na pasta. Faça só o ajuste abaixo e declare de novo a entrega com finish_work_item.\n\n{message}\n\n\
             Resumo da tentativa anterior:\n{summary}",
            child.spec.full_prompt(), &child.id.simple().to_string()[..8],
        );
        self.check_tree_tasks(self.tree(caller)?.iter().filter(|t| t.parent_id.is_some()), "na árvore")?;
        let again = self.retry_inner(child.id, false, std::collections::BTreeMap::new(), Some(prompt), true, false)?;
        drop(claim);
        // O vínculo da nova tentativa limpa a nota: o motivo da devolução volta para ela.
        self.inner.store.write_work(|conn| {
            if let Some(mut work) = db::get(conn, item)?.filter(|w| w.execution_id == Some(again.id) && w.note.is_none()) {
                work.note = Some(note);
                db::save(conn, &work)?;
            }
            Ok(())
        })?;
        Ok(again)
    }

    /// O item que a execução `task` coordena: uma feature ou um épico pelo qual ela responde.
    pub fn work_coordinated(&self, task: Uuid) -> Result<Option<WorkItem>> {
        Ok(self.inner.store.read_work(|conn| coordinated(conn, task))?)
    }

    pub(super) fn ensure_work_resumable(&self, execution: Uuid) -> Result<()> {
        let item = self.inner.store.read_work(|conn| Ok(db::execution_item_id(conn, execution)?.map(|id| db::get(conn, id)).transpose()?.flatten()))?;
        let Some(item) = item else { return Ok(()) };
        if item.execution_id != Some(execution) {
            return Err(conflict("outra execução responde por este item agora; continue por ela"));
        }
        match item.status {
            WorkStatus::InReview => Err(conflict("o item está em revisão; peça ajustes antes de mandar a mensagem")),
            WorkStatus::Accepted => Err(conflict("o item já foi aceito; reabra antes de mandar a mensagem")),
            _ => Ok(()),
        }
    }

    pub(super) fn work_dependencies_ready(&self, execution: Uuid) -> Result<bool> {
        Ok(self.inner.store.read_work(|conn| {
            let Some(item) = db::execution_item_id(conn, execution)?.map(|id| db::get(conn, id)).transpose()?.flatten() else { return Ok(true); };
            ready(conn, &item)
        })?)
    }

    pub fn work_tools_scope(&self, task: &Task) -> Result<Option<(Uuid, bool)>> {
        let associated = self.inner.store.read_work(|conn| {
            let direct = db::execution_item_id(conn, task.id)?;
            let root = match (direct, task.root_id) {
                (None, Some(root)) => db::execution_item_id(conn, root)?,
                _ => None,
            };
            Ok(direct.or(root).map(|id| db::get(conn, id)).transpose()?.flatten())
        })?;
        if let Some(item) = associated {
            self.check_work_project(item.project_id)?;
            let assigned = item.execution_id == Some(task.id)
                && !matches!(item.status, WorkStatus::Accepted | WorkStatus::InReview);
            return Ok(Some((item.project_id, assigned)));
        }
        // Sem item associado, só a consulta ao backlog; projeto sem itens não liga o MCP do daemon
        // (no Claude Code só leitura, isso trocaria o modo `plan` e esconderia os servidores do usuário).
        let Some(project) = self.project_for(&task.spec.cwd)? else { return Ok(None) };
        let planned = self.inner.store.read_work(|conn| Ok(conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM work_items WHERE project_id = ?1)", [project.id.to_string()], |r| r.get::<_, bool>(0))?))?;
        Ok(planned.then_some((project.id, false)))
    }

    pub fn report_work(&self, execution: Uuid, token: &str, note: Option<(String, bool)>, evidence: Option<Vec<String>>) -> Result<WorkItem> {
        if !self.task_token_matches(execution, token) { return Err(conflict("turno não está mais ativo")); }
        let task = self.get_task(execution)?;
        let Some((project, true)) = self.work_tools_scope(&task)? else { return Err(conflict("execução não é responsável pelo item")); };
        let id = self.work_for_execution(execution)?.ok_or(ManagerError::NotFound(execution))?;
        let check = verification::project_check(&self.project(project)?);
        self.inner.store.write_work(|conn| {
            let mut item = get(conn, project, id)?;
            if task.status != TaskStatus::Running || !self.task_token_matches(execution, token) || item.execution_id != Some(execution)
                || matches!(item.status, WorkStatus::InReview | WorkStatus::Accepted) {
                return Err(conflict("execução não é responsável por um turno ativo do item"));
            }
            if let Some((note, waiting)) = note {
                if note.trim().is_empty() || note.len() > 4096 { return Err(invalid("informe uma nota de até 4096 bytes")); }
                item.note = Some(note);
                item.status = if waiting { WorkStatus::Waiting } else { WorkStatus::InProgress };
                let previous = item.revision;
                item.revision += 1;
                db::save(conn, &item)?;
                db::carry_declaration(conn, &task, previous, (!waiting).then_some(item.revision))?;
            }
            if let Some(evidence) = evidence {
                if diagnosis_pending(&item) {
                    return Err(conflict("o item pede o diagnóstico antes do conserto: registre com diagnose_work_item e encerre o turno"));
                }
                if item.diagnosis_held {
                    return Err(conflict("o diagnóstico espera a liberação do usuário: encerre o turno sem declarar a entrega"));
                }
                if evidence.is_empty() || evidence.len() < item.fields.criteria.len() || evidence.len() > 20
                    || evidence.iter().any(|e| e.trim().is_empty() || e.len() > 4096) {
                    return Err(invalid("informe evidência não vazia para cada critério (até 20)"));
                }
                verification::declare(conn, &item, &task)?;
                verification::checked(conn, &item, &task, check.as_ref())?;
                db::declare(conn, &item, &task, &evidence)?;
            }
            Ok(item)
        })
    }

    /// Uma revisão terminou: o veredito (da ficha ou da última linha, `verification::verdict`) entra no registro de
    /// desfechos da entrega revisada. Na revisão automática, filha da própria tarefa, ele também vira aviso na
    /// conversa dela. Nada é reenviado ao agent: quem decide o que fazer com os achados é o usuário (ou a
    /// coordenadora, no plano).
    pub(super) fn record_review(&self, review: &Task) {
        let Some(target) = review.spec.review_of else { return };
        if !review.status.succeeded() || review.asking { return; }
        let automatic = review.parent_id == Some(target);
        let verdict = self.inner.store.read_work(|conn| verification::verdict(conn, review)).unwrap_or_else(|e| {
            tracing::warn!(task = %review.id, "o veredito da revisão não foi lido: {e}");
            None
        });
        let event = match verdict {
            Some(true) => Some(outcomes::Event::ReviewApproved),
            Some(false) => Some(outcomes::Event::ReviewChanges),
            // No plano só a aprovação explícita vale (ADR 0043): o resto são achados.
            _ if !automatic => Some(outcomes::Event::ReviewChanges),
            _ => None,
        };
        if let Some(event) = event
            && let Err(e) = self.inner.store.write_work(|conn| Ok(outcomes::record(conn, target, event)?))
        {
            tracing::warn!(task = %target, "o veredito da revisão não foi registrado: {e}");
        }
        if automatic {
            let found = self.review_form(review).map(|form| form.problems(verification::MAX_LISTED)).unwrap_or_default();
            let text = match event {
                Some(outcomes::Event::ReviewApproved) if found.is_empty() => "A revisão automática aprovou a entrega sem ressalvas.".into(),
                Some(outcomes::Event::ReviewApproved) => format!("A revisão automática aprovou a entrega e deixou sugestões:{found}"),
                Some(_) if found.is_empty() => "A revisão automática pediu mudanças. Leia os achados na subtarefa de revisão e decida se devolve à tarefa.".into(),
                Some(_) => format!("A revisão automática pediu mudanças. Decida se devolve à tarefa:{found}"),
                None => "A revisão automática terminou sem veredito. Leia a subtarefa de revisão.".into(),
            };
            let _ = self.notice_idle(target, text);
        }
    }

    /// O item da execução ainda espera o diagnóstico ([`WorkFields::diagnose_first`]). Diz ao MCP se oferece
    /// `diagnose_work_item` e a orientação de não mexer no código neste turno.
    pub fn work_diagnosis_pending(&self, execution: Uuid) -> Result<bool> {
        Ok(self.inner.store.read_work(|conn| {
            let Some(id) = db::execution_item_id(conn, execution)? else { return Ok(false) };
            Ok(db::get(conn, id)?.is_some_and(|item| item.execution_id == Some(execution) && diagnosis_pending(&item)))
        })?)
    }

    /// Registra o diagnóstico do item e o deixa à espera do usuário, que libera o conserto respondendo à
    /// execução. Vale uma vez por item: depois de registrado, a execução segue pelas ferramentas de sempre.
    pub fn report_diagnosis(&self, execution: Uuid, token: &str, diagnosis: String) -> Result<WorkItem> {
        if !self.task_token_matches(execution, token) { return Err(conflict("turno não está mais ativo")); }
        let task = self.get_task(execution)?;
        let Some((project, true)) = self.work_tools_scope(&task)? else { return Err(conflict("execução não é responsável pelo item")); };
        let id = self.work_for_execution(execution)?.ok_or(ManagerError::NotFound(execution))?;
        let diagnosis = diagnosis.trim().to_owned();
        if diagnosis.is_empty() || diagnosis.len() > MAX_DIAGNOSIS {
            return Err(invalid("informe um diagnóstico de até 8192 bytes"));
        }
        self.inner.store.write_work(|conn| {
            let mut item = get(conn, project, id)?;
            if task.status != TaskStatus::Running || !self.task_token_matches(execution, token) || item.execution_id != Some(execution)
                || matches!(item.status, WorkStatus::InReview | WorkStatus::Accepted) {
                return Err(conflict("execução não é responsável por um turno ativo do item"));
            }
            if !diagnosis_pending(&item) { return Err(conflict("o item não espera diagnóstico")); }
            // Diagnóstico vem antes de qualquer mudança: a pasta tem de estar como no começo do turno.
            if diagnosis_touched(conn, &task)? {
                return Err(conflict("há arquivos alterados desde o começo do turno: desfaça as mudanças e registre o diagnóstico de novo"));
            }
            item.diagnosis = Some(diagnosis);
            item.diagnosis_held = true;
            item.note = None;
            item.status = WorkStatus::Waiting;
            let previous = item.revision;
            item.revision += 1;
            db::save(conn, &item)?;
            db::carry_declaration(conn, &task, previous, None)?;
            Ok(item)
        })
    }

    /// Sem aceite humano obrigatório, a integração conclui a entrega. O merge é a própria integração que
    /// `integration_required` pede: só `review_required` (ou a revisão automática) deixa o item para o usuário.
    pub(super) fn accept_merged(&self, task: &Task) -> Result<()> {
        if task.spec.review_with.is_some() { return Ok(()); }
        let Some(parent) = task.parent_id else { return Ok(()) };
        let changed = self.inner.store.write_work(|conn| {
            let Some(id) = db::execution_item_id(conn, task.id)? else { return Ok(false) };
            let Some(mut item) = db::get(conn, id)? else { return Ok(false) };
            if item.kind != WorkKind::Task || item.execution_id != Some(task.id)
                || item.status != WorkStatus::InReview || item.fields.review_required
                || !ready(conn, &item)? || !verification::declared(conn, parent, task.id, &item)? {
                return Ok(false);
            }
            accept(conn, &mut item, WorkAcceptor::Auto)?;
            db::save(conn, &item)?;
            coordination::update_targets(conn, &item, WorkAction::Accept)?;
            Ok(true)
        })?;
        if changed {
            self.resume_lead(parent);
            self.resume_released(task);
        }
        Ok(())
    }

    /// O aceite automático do item de `task` também libera quem esperava por ele em outro plano. A coordenadora da própria
    /// tarefa fica de fora: ela já recebe a entrega. Sem trava na mão.
    pub(super) fn resume_released(&self, task: &Task) {
        let leads = self.inner.store.read_work(|conn| {
            let Some(item) = db::execution_item_id(conn, task.id)?.map(|id| db::get(conn, id)).transpose()?.flatten() else { return Ok(Vec::new()) };
            if item.status != WorkStatus::Accepted || item.execution_id != Some(task.id) { return Ok(Vec::new()); }
            let mut leads: Vec<Uuid> = Vec::new();
            for target in db::list(conn, item.project_id)?.iter().filter(|t| t.fields.dependencies.contains(&item.id)) {
                leads.extend(db::released_lead(conn, target.id)?);
            }
            leads.extend(ancestors(conn, &item)?.iter().filter_map(|a| a.execution_id));
            leads.sort();
            leads.dedup();
            Ok(leads)
        });
        match leads {
            Ok(leads) => leads.into_iter().filter(|lead| Some(*lead) != task.parent_id).for_each(|lead| self.resume_lead(lead)),
            Err(e) => tracing::warn!(task = %task.id, "não deu para ver quem esperava pelo item aceito: {e}"),
        }
    }

    /// O turno da execução responsável começou: o item que esperava resposta, ou que foi reaberto, volta a andar.
    /// `by_user`: o turno responde ao usuário. Só ele libera o conserto depois do diagnóstico
    /// ([`WorkItem::diagnosis_held`]); o turno que a CLI abre sozinha, a recuperação e as entregas deixam o item
    /// esperando.
    pub(super) fn begin_work(&self, execution: Uuid, by_user: bool) -> Result<()> {
        off_runtime(|| self.inner.store.write_work(|conn| {
            let Some(mut item) = db::execution_item_id(conn, execution)?.map(|id| db::get(conn, id)).transpose()?.flatten()
                .filter(|item| item.execution_id == Some(execution)) else { return Ok(()) };
            if item.diagnosis_held && !by_user { return Ok(()); }
            // Turno de diagnóstico: guarda como a pasta estava, para o registro recusar se algo mudar.
            if diagnosis_pending(&item)
                && let Ok(task) = verification::task(conn, execution)
                && let Ok(base) = verification::place(&task)
            {
                verification::save(conn, execution, "diagnosis_base", &base, serde_json::json!({"dir": task.run_dir()}))?;
            }
            let released = std::mem::take(&mut item.diagnosis_held);
            if matches!(item.status, WorkStatus::Waiting | WorkStatus::Open) {
                item.status = WorkStatus::InProgress;
                item.note = None;
                db::save(conn, &item)?;
                start_ancestors(conn, &item)?;
            } else if released {
                db::save(conn, &item)?;
            }
            Ok(())
        }))
    }

    /// A pergunta que segurava o item da execução foi fechada sem resposta: ele volta a andar sem um turno novo. O diagnóstico
    /// à espera da liberação continua esperando.
    pub(super) fn release_work(&self, execution: Uuid) -> Result<()> {
        off_runtime(|| self.inner.store.write_work(|conn| {
            let Some(mut item) = db::execution_item_id(conn, execution)?.map(|id| db::get(conn, id)).transpose()?.flatten()
                .filter(|item| item.execution_id == Some(execution) && item.status == WorkStatus::Waiting && !item.diagnosis_held)
                else { return Ok(()) };
            item.status = WorkStatus::InProgress;
            item.note = None;
            db::save(conn, &item)?;
            start_ancestors(conn, &item)?;
            Ok(())
        }))
    }

    pub(super) fn finish_work(&self, task: &Task, status: TaskStatus) -> Result<bool> {
        off_runtime(|| self.inner.store.write_work(|conn| {
            let Some(id) = db::execution_item_id(conn, task.id)? else { return Ok(true); };
            let Some(mut item) = db::get(conn, id)? else { return Ok(false); };
            // Com entregas em aberto o trabalho não acabou: a declaração espera a tarefa assentar.
            if !status.is_settled() { return Ok(false); }
            // O diagnóstico foi registrado e a execução mexeu nos arquivos antes da liberação: o usuário
            // precisa saber antes de responder.
            if item.diagnosis_held && item.execution_id == Some(task.id) && item.note.is_none() && diagnosis_touched(conn, task)? {
                item.note = Some("A execução alterou arquivos depois de registrar o diagnóstico, antes da sua liberação. Confira o diff antes de responder.".into());
                db::save(conn, &item)?;
            }
            // Terminou perguntando: o item espera a resposta, como num `update_work_item` com `waiting`, e a
            // declaração fica para o turno que responder.
            if let Some(question) = task.asked()
                && item.execution_id == Some(task.id)
                && matches!(item.status, WorkStatus::Open | WorkStatus::InProgress | WorkStatus::Waiting)
            {
                let note: String = question.chars().take(WORK_NOTE_CHARS).collect();
                let previous = item.revision;
                item.note = Some(note);
                item.status = WorkStatus::Waiting;
                item.revision += 1;
                db::save(conn, &item)?;
                db::carry_declaration(conn, task, previous, None)?;
                return Ok(false);
            }
            let evidence = db::take_declaration(conn, task, item.revision)?;
            if item.execution_id != Some(task.id) || !status.succeeded() { return Ok(false); }
            if item.kind != WorkKind::Task {
                // A coordenadora não precisa declarar: o conjunto vai para revisão quando todas as
                // tarefas foram aceitas; com alguma pendente (à espera de revisão, por exemplo), segue andando.
                if !matches!(item.status, WorkStatus::Open | WorkStatus::InProgress | WorkStatus::Waiting) || !children_accepted(conn, &item, None)? {
                    return Ok(false);
                }
                if verification::required(conn, &item)? {
                    let reason = verification::valid(conn,&item).err().map(|e|e.to_string()).or_else(||
                        evidence.is_none().then(|| "declare as evidências do conjunto com finish_work_item".to_owned()));
                    if let Some(reason) = reason {
                        item.note = Some(reason);
                        item.status = WorkStatus::Waiting;
                        item.revision += 1;
                        db::save(conn,&item)?;
                        return Ok(false);
                    }
                }
                item.evidence = evidence.unwrap_or_default();
                item.note = None;
                item.status = WorkStatus::InReview;
                item.revision += 1;
                db::save(conn, &item)?;
                return Ok(true);
            }
            let Some(evidence) = evidence else { return Ok(false); };
            if !verification::current_delivery(conn, task, &item).unwrap_or(false) {
                item.note = Some("A entrega mudou depois da declaração. Confira o código e declare as evidências de novo.".into());
                item.status = WorkStatus::Waiting;
                item.revision += 1;
                db::save(conn, &item)?;
                return Ok(false);
            }
            if !verification::current_check(conn, task).unwrap_or(false) {
                item.note = Some("O código mudou depois que a suíte do projeto passou. Declare a entrega de novo para ela rodar outra vez.".into());
                item.status = WorkStatus::Waiting;
                item.revision += 1;
                db::save(conn, &item)?;
                return Ok(false);
            }
            if !ready(conn, &item)? { return Ok(false); }
            outcomes::record_item(conn, &item, outcomes::Event::Delivered);
            item.evidence = evidence;
            item.note = None;
            if item.fields.review_required || item.fields.integration_required || task.spec.review_with.is_some()
                || verification::pending_merge(conn, &item)? {
                item.status = WorkStatus::InReview;
            } else {
                accept(conn, &mut item, WorkAcceptor::Auto)?;
            }
            db::save(conn, &item)?;
            // Quem é liberado é avisado depois, sem trava (`resume_released`).
            if item.status == WorkStatus::Accepted { coordination::update_targets(conn, &item, WorkAction::Accept)?; }
            Ok(true)
        }))
    }
}

impl Manager {
    pub fn work_policies(&self, project: Uuid) -> Result<Vec<crate::work::SyncPolicy>> {
        use rusqlite::OptionalExtension;
        self.check_work_project(project)?;
        Ok(self.inner.store.read_work(|conn| {
            let data = conn.query_row("SELECT data FROM work_sync_policies WHERE project_id=?1",
                [project.to_string()], |r| r.get::<_, String>(0)).optional()?;
            Ok(data.map(|s| serde_json::from_str(&s)).transpose()?.unwrap_or_default())
        })?)
    }

    pub fn set_work_policies(&self, project: Uuid, policies: Vec<crate::work::SyncPolicy>) -> Result<Vec<crate::work::SyncPolicy>> {
        use crate::work::{SyncDirection, SyncMode};
        self.check_work_project(project)?;
        let mut providers = std::collections::HashSet::new();
        for policy in &policies {
            let mut remote = std::collections::HashSet::new();
            if !providers.insert(&policy.provider) { return Err(invalid("provedor repetido")); }
            if policy.mode == SyncMode::Automatic && policy.states.is_empty() {
                return Err(invalid("mapeie ao menos um estado para automatizar"));
            }
            if policy.import.len() > MAX_IMPORT_KINDS || policy.import.keys().any(|kind| {
                kind.trim().is_empty() || kind.chars().count() > MAX_IMPORT_KIND_CHARS || kind.chars().any(char::is_control)
            }) {
                return Err(invalid("tipos trazidos inválidos (até 50 tipos de 128 caracteres)"));
            }
            for state in policy.states.values() {
                if state.trim() != state || state.is_empty() || state.len() > 256 || state.chars().any(char::is_control) {
                    return Err(invalid("estado remoto inválido"));
                }
                if policy.direction != SyncDirection::Outbound && !remote.insert(state) {
                    return Err(invalid("um estado remoto deve mapear para um único estado local"));
                }
            }
        }
        self.inner.store.write_work(|conn| {
            let data = serde_json::to_string(&policies).map_err(anyhow::Error::from)?;
            conn.execute("INSERT INTO work_sync_policies VALUES (?1,?2) ON CONFLICT(project_id) DO UPDATE SET data=excluded.data",
                rusqlite::params![project.to_string(), data]).map_err(anyhow::Error::from)?;
            Ok(policies)
        })
    }

    pub fn work_external(&self, project: Uuid, id: Uuid) -> Result<Option<crate::work::ExternalWork>> {
        self.work_item(project, id)?;
        Ok(self.inner.store.read_work(|conn| db::external(conn, id))?)
    }

    /// Grava ou tira o vínculo do item. Apontar para um externo já vinculado a outro item é recusado; regravar
    /// o mesmo endereço (a sincronização) não confere de novo.
    pub fn set_work_external(&self, project: Uuid, id: Uuid, link: Option<crate::work::ExternalWork>) -> Result<Option<crate::work::ExternalWork>> {
        self.check_work_project(project)?;
        self.inner.store.write_work(|conn| {
            get(conn, project, id)?;
            let before = db::external(conn, id).ok().flatten();
            if let Some(link) = &link {
                if !before.as_ref().is_some_and(|c| c.provider == link.provider && c.item == link.item && c.url == link.url) {
                    refuse_linked(conn, project, id, link)?;
                }
                db::save_external(conn, id, link)?;
            } else {
                conn.execute("DELETE FROM work_external WHERE item_id=?1", [id.to_string()]).map_err(anyhow::Error::from)?;
            }
            Ok(link)
        })
    }

    pub fn automatic_work_links(&self) -> Result<Vec<(Uuid, Uuid)>> {
        Ok(self.inner.store.read_work(|conn| {
            let mut stmt = conn.prepare(
                "SELECT w.project_id, w.id FROM work_external e
                 JOIN work_items w ON w.id=e.item_id JOIN projects p ON p.id=w.project_id
                 JOIN work_sync_policies s ON s.project_id=w.project_id
                 JOIN json_each(s.data) j
                 WHERE json_extract(j.value,'$.provider')=json_extract(e.data,'$.provider')
                   AND json_extract(j.value,'$.mode')='automatic'",
            )?;
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .map(|r| { let (p, i) = r?; Ok((Uuid::parse_str(&p)?, Uuid::parse_str(&i)?)) }).collect()
        })?)
    }

    pub fn apply_remote_work_status(&self, project: Uuid, id: Uuid, revision: i64, status: WorkStatus) -> Result<WorkItem> {
        let (item, leads, reopened) = self.inner.store.write_work(|conn| {
            let mut item = get(conn, project, id)?;
            if item.revision != revision { return Err(conflict("o item mudou durante a sincronização")); }
            if item.status == status { return Ok((item, Vec::new(), Vec::new())); }
            if let Some(execution) = item.execution_id {
                let active: bool = conn.query_row(&format!("SELECT EXISTS(SELECT 1 FROM tasks WHERE id=?1 AND status IN {UNSETTLED})"),
                    [execution.to_string()], |r| r.get(0)).map_err(anyhow::Error::from)?;
                if active { return Err(conflict("o item tem execução ativa")); }
            }
            // O que vem de fora tem os mesmos efeitos do clique no app (`transition_work_item`).
            let action = if status == WorkStatus::Accepted {
                Some(WorkAction::Accept)
            } else {
                (item.status == WorkStatus::Accepted).then_some(WorkAction::Reopen)
            };
            if status == WorkStatus::Accepted {
                if verification::required(conn, &item)? || item.fields.integration_required || (item.fields.review_required && item.status != WorkStatus::InReview)
                    || (item.execution_id.is_some() && item.status != WorkStatus::InReview) || !ready(conn, &item)?
                    || db::list(conn, project)?.iter().any(|child| child.fields.parent_id == Some(id) && child.status != WorkStatus::Accepted) {
                    return Err(conflict("o aceite externo não satisfaz a política local"));
                }
                accept(conn, &mut item, WorkAcceptor::User)?;
            } else if item.status == WorkStatus::Accepted {
                reopen(conn, &mut item, status)?;
            } else {
                item.status = status;
                item.accepted_at = None;
                item.accepted_by = None;
                item.revision += 1;
                reopen_ancestors(conn, &item)?;
            }
            db::save(conn, &item)?;
            let (released, reopened) = match action {
                Some(action) => leads_to_resume(conn, &item, action)?,
                None => Default::default(),
            };
            Ok((item, released, reopened))
        })?;
        self.resume_leads(leads, reopened, &item);
        Ok(item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    /// Um item com a execução `task` rodando, e a pasta do projeto (que precisa viver enquanto o teste roda).
    fn running() -> (Manager, tempfile::TempDir, WorkItem, Task) {
        running_with(false)
    }

    fn running_with(diagnose_first: bool) -> (Manager, tempfile::TempDir, WorkItem, Task) {
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let project = mgr.add_project(dir.path().to_str().unwrap(), None).unwrap();
        let item = mgr.create_work_item(project.id, WorkKind::Task, WorkFields {
            title: "Entrega".into(), criteria: vec!["passou".into()], diagnose_first, ..Default::default()
        }).unwrap();
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": project.path, "status": "running",
            "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
        })).unwrap();
        mgr.inner.store.save_task(&task).unwrap();
        mgr.bind_work_execution(project.id, item.id, item.revision, &task, &Default::default()).unwrap();
        let item = mgr.work_item(project.id, item.id).unwrap();
        (mgr, dir, item, task)
    }

    #[test]
    fn declaracao_espera_a_tarefa_assentar() {
        let (mgr, _dir, item, task) = running();
        let token = mgr.issue_task_token_for_tests(task.id);
        mgr.report_work(task.id, &token, None, Some(vec!["passou".into()])).unwrap();
        for status in [TaskStatus::Waiting, TaskStatus::Blocked] {
            assert!(!mgr.finish_work(&task, status).unwrap());
            assert_eq!(mgr.work_item(item.project_id, item.id).unwrap().status, WorkStatus::InProgress);
        }
        assert!(mgr.finish_work(&task, TaskStatus::Review).unwrap());
        let accepted = mgr.work_item(item.project_id, item.id).unwrap();
        assert_eq!((accepted.status, accepted.evidence), (WorkStatus::Accepted, vec!["passou".to_owned()]));
    }

    #[test]
    fn diagnostico_vem_antes_da_entrega_e_espera_a_liberacao() {
        let (mgr, _dir, item, task) = running_with(true);
        let token = mgr.issue_task_token_for_tests(task.id);
        let read = || mgr.work_item(item.project_id, item.id).unwrap();
        let finish = || mgr.report_work(task.id, &token, None, Some(vec!["passou".into()]));
        assert!(mgr.work_diagnosis_pending(task.id).unwrap());
        assert!(finish().unwrap_err().to_string().contains("diagnóstico"));
        assert!(mgr.report_diagnosis(task.id, &token, "  ".into()).is_err());
        assert!(mgr.report_diagnosis(task.id, &token, "x".repeat(MAX_DIAGNOSIS + 1)).is_err());

        mgr.report_diagnosis(task.id, &token, " Causa: índice fora da faixa em a.rs:10. ".into()).unwrap();
        let waiting = read();
        assert_eq!((waiting.status, waiting.diagnosis.as_deref()), (WorkStatus::Waiting, Some("Causa: índice fora da faixa em a.rs:10.")));
        assert!(waiting.diagnosis_held);
        assert!(!mgr.work_diagnosis_pending(task.id).unwrap());
        // No mesmo turno do diagnóstico não há entrega, e o fim do turno deixa o item esperando.
        assert!(finish().unwrap_err().to_string().contains("liberação"));
        assert!(mgr.report_diagnosis(task.id, &token, "outro".into()).is_err());
        assert!(!mgr.finish_work(&task, TaskStatus::Review).unwrap());
        assert_eq!(read().status, WorkStatus::Waiting);

        // Um turno que não responde ao usuário (a CLI sozinha, a recuperação) não libera o conserto.
        mgr.begin_work(task.id, false).unwrap();
        assert_eq!((read().status, read().diagnosis_held), (WorkStatus::Waiting, true));
        assert!(finish().unwrap_err().to_string().contains("liberação"));
        // A resposta do usuário abre outro turno: o item volta a andar e a entrega passa a valer.
        mgr.begin_work(task.id, true).unwrap();
        assert_eq!((read().status, read().diagnosis_held), (WorkStatus::InProgress, false));
        finish().unwrap();
        assert!(mgr.finish_work(&task, TaskStatus::Review).unwrap());
        let accepted = read();
        assert_eq!((accepted.status, accepted.diagnosis.is_some()), (WorkStatus::Accepted, true));
        // Reaberto, o diagnóstico anterior não vale mais.
        let reopened = mgr.transition_work_item(item.project_id, item.id, WorkAction::Reopen, false).unwrap();
        assert_eq!(reopened.diagnosis, None);
    }

    #[test]
    fn execucao_apagada_nao_quebra_a_lista_do_plano() {
        let (mgr, _dir, item, task) = running();
        let feature = mgr.create_work_item(item.project_id, WorkKind::Feature, WorkFields { title: "F".into(), ..Default::default() }).unwrap();
        mgr.inner.store.write_work(|conn| {
            let mut work = db::get(conn, item.id)?.unwrap();
            work.status = WorkStatus::InReview;
            db::save(conn, &work)?;
            let mut lead = db::get(conn, feature.id)?.unwrap();
            lead.execution_id = Some(Uuid::new_v4());
            db::save(conn, &lead)?;
            Ok(())
        }).unwrap();
        assert!(mgr.inner.store.delete_task(task.id).unwrap());
        let items = mgr.work_items(item.project_id).expect("a lista abre sem a execução");
        assert_eq!(items.iter().find(|i| i.id == item.id).unwrap().blocked, Some(WorkBlock::InReview));
        // A feature cuja coordenadora sumiu volta à política de antes: nada a verificar.
        assert!(!mgr.inner.store.read_work(|conn| verification::required(conn, &db::get(conn, feature.id)?.unwrap())).unwrap());
    }

    #[test]
    fn diagnostico_so_em_tarefa_e_defeito_trazido_ja_pede() {
        let (mgr, _dir, item, task) = running();
        let project = item.project_id;
        assert!(!mgr.work_diagnosis_pending(task.id).unwrap());
        let token = mgr.issue_task_token_for_tests(task.id);
        assert!(mgr.report_diagnosis(task.id, &token, "causa".into()).is_err());
        let feature = WorkFields { title: "F".into(), diagnose_first: true, ..Default::default() };
        assert!(mgr.create_work_item(project, WorkKind::Feature, feature).is_err());

        let bug = crate::integrations::WorkItem { kind: Some(" Bug".into()), ..remote(7) };
        assert!(mgr.import_work_item(project, WorkKind::Task, None, &bug, None).unwrap().fields.diagnose_first);
        let story = crate::integrations::WorkItem { kind: Some("User Story".into()), ..remote(8) };
        assert!(!mgr.import_work_item(project, WorkKind::Task, None, &story, None).unwrap().fields.diagnose_first);
        // Defeito trazido como feature não leva a marca: ela só vale em tarefa.
        let wide = crate::integrations::WorkItem { kind: Some("Bug".into()), ..remote(9) };
        assert!(!mgr.import_work_item(project, WorkKind::Feature, None, &wide, None).unwrap().fields.diagnose_first);
    }

    fn remote(number: u32) -> crate::integrations::WorkItem {
        serde_json::from_value(serde_json::json!({
            "provider": "github", "id": number.to_string(), "title": format!("Issue {number}"), "kind": null, "state": "open",
            "url": format!("https://github.com/o/r/issues/{number}"), "labels": [], "assignees": [], "updated_at": null,
            "body": "Corpo", "comments": [],
        })).unwrap()
    }

    #[test]
    fn trazer_cria_item_e_vinculo_juntos_e_recusa_externo_repetido() {
        let (mgr, _dir, item, _) = running();
        let project = item.project_id;
        let feature = mgr.create_work_item(project, WorkKind::Feature, WorkFields { title: "F".into(), ..Default::default() }).unwrap();
        let before = mgr.work_items(project).unwrap().len();
        // Pai do nível errado ou que não existe: nem item, nem vínculo.
        for parent in [item.id, Uuid::new_v4()] {
            let refused = mgr.import_work_item(project, WorkKind::Task, Some(parent), &remote(1), None);
            assert!(matches!(refused, Err(ManagerError::Invalid(_))));
        }
        assert_eq!(mgr.work_items(project).unwrap().len(), before);
        assert!(mgr.work_overview().unwrap().links.is_empty());

        let brought = mgr.import_work_item(project, WorkKind::Task, Some(feature.id), &remote(1), Some("open".into())).unwrap();
        assert_eq!((brought.fields.title.as_str(), brought.fields.description.as_str()), ("Issue 1", "Corpo"));
        assert!(brought.fields.criteria.is_empty() && brought.status == WorkStatus::Open && brought.execution_id.is_none());
        let link = mgr.work_external(project, brought.id).unwrap().unwrap();
        assert_eq!((link.item.as_str(), link.remote_state.as_deref(), link.local_status), ("1", Some("open"), WorkStatus::Open));
        let links = mgr.work_overview().unwrap().links;
        assert_eq!(links.iter().map(|l| (l.item_id, l.item.as_str(), l.url.as_str())).collect::<Vec<_>>(),
            [(brought.id, "1", "https://github.com/o/r/issues/1")]);

        // Repetido, no mesmo projeto ou em outro.
        let other_dir = tempfile::tempdir().unwrap();
        let other = mgr.add_project(other_dir.path().to_str().unwrap(), None).unwrap();
        for target in [project, other.id] {
            assert!(matches!(mgr.import_work_item(target, WorkKind::Task, None, &remote(1), None), Err(ManagerError::Conflict(_))));
        }
        assert!(mgr.work_items(other.id).unwrap().is_empty());
        // Vincular à mão segue a mesma regra; o próprio item pode regravar o vínculo.
        assert!(matches!(mgr.set_work_external(project, item.id, Some(link.clone())), Err(ManagerError::Conflict(_))));
        mgr.set_work_external(project, brought.id, Some(link.clone())).unwrap();
        // Desvinculado, o externo pode ser trazido de novo.
        mgr.set_work_external(project, brought.id, None).unwrap();
        mgr.import_work_item(other.id, WorkKind::Task, None, &remote(1), None).unwrap();
        // O vínculo de um projeto removido não prende o externo.
        mgr.remove_project(other.id).unwrap();
        assert!(mgr.work_overview().unwrap().links.is_empty());
        mgr.set_work_external(project, item.id, Some(link)).unwrap();
    }

    #[test]
    fn trazer_com_a_execucao_nasce_em_revisao_e_recusa_a_que_nao_serve() {
        let (mgr, _dir, item, task) = running();
        let project = item.project_id;
        let source = |number: u32| remote(number);
        let make = |number: u32, status: TaskStatus| {
            let mut t = task.clone();
            t.id = Uuid::new_v4();
            t.status = status;
            t.spec.source = Some(crate::model::WorkItemRef {
                provider: source(number).provider, id: number.to_string(), title: "x".into(), url: source(number).url,
            });
            mgr.inner.store.save_task(&t).unwrap();
            t
        };
        let adopt = |number: u32, id: Uuid| mgr.import_work_item_with_execution(project, None, &remote(number), Some("open".into()), id);
        let before = mgr.work_items(project).unwrap().len();
        let refused = |number, id| assert!(matches!(adopt(number, id), Err(ManagerError::Conflict(_))));
        for status in [TaskStatus::Queued, TaskStatus::Running, TaskStatus::Waiting, TaskStatus::Blocked, TaskStatus::Failed, TaskStatus::Cancelled] {
            refused(5, make(5, status).id);
        }
        // De outro item, com o mesmo número em outro repositório, subtarefa, chat ou sem origem.
        refused(5, make(6, TaskStatus::Completed).id);
        let mut elsewhere = make(5, TaskStatus::Completed);
        elsewhere.id = Uuid::new_v4();
        elsewhere.spec.source.as_mut().unwrap().url = "https://github.com/o/outro/issues/5".into();
        let mut child = make(5, TaskStatus::Completed);
        child.id = Uuid::new_v4();
        child.parent_id = Some(task.id);
        let mut chat = make(5, TaskStatus::Completed);
        chat.id = Uuid::new_v4();
        chat.spec.chat = true;
        let mut outside = make(5, TaskStatus::Completed);
        outside.id = Uuid::new_v4();
        outside.spec.cwd = "/".into();
        for bad in [&elsewhere, &child, &chat, &outside] {
            mgr.inner.store.save_task(bad).unwrap();
            refused(5, bad.id);
        }
        // A que já responde por um item.
        let mut taken = make(5, TaskStatus::Completed);
        taken.id = task.id;
        mgr.inner.store.save_task(&taken).unwrap();
        refused(5, task.id);
        assert!(matches!(adopt(5, Uuid::new_v4()), Err(ManagerError::NotFound(_))));
        assert_eq!(mgr.work_items(project).unwrap().len(), before, "nada gravado nas recusas");

        let done = make(5, TaskStatus::Completed);
        let brought = adopt(5, done.id).unwrap();
        assert_eq!((brought.status, brought.execution_id, brought.kind), (WorkStatus::InReview, Some(done.id), WorkKind::Task));
        assert!(brought.accepted_at.is_none() && brought.evidence.is_empty());
        assert_eq!(mgr.work_for_execution(done.id).unwrap(), Some(brought.id));
        assert_eq!(mgr.work_external(project, brought.id).unwrap().unwrap().local_status, WorkStatus::InReview);
        // A mesma execução e o mesmo externo não entram de novo.
        refused(5, done.id);
        // Daí em diante é um item comum: pedir ajustes devolve à execução, e aceitar o encerra.
        let back = mgr.transition_work_item(project, brought.id, WorkAction::RequestChanges, false).unwrap();
        assert_eq!(back.status, WorkStatus::InProgress);
        mgr.ensure_work_resumable(done.id).unwrap();

        let review = make(7, TaskStatus::Review);
        let second = adopt(7, review.id).unwrap();
        assert_eq!(mgr.transition_work_item(project, second.id, WorkAction::Accept, false).unwrap().status, WorkStatus::Accepted);
    }

    #[test]
    fn trazer_corta_o_que_passa_do_teto_e_sem_endereco_vale_o_id_no_projeto() {
        let (mgr, _dir, item, _) = running();
        let mut source = remote(2);
        source.title = "é".repeat(MAX_TITLE);
        source.body = Some("ã".repeat(MAX_DESCRIPTION));
        source.url = String::new();
        let brought = mgr.import_work_item(item.project_id, WorkKind::Epic, None, &source, None).unwrap();
        assert!(brought.fields.title.len() <= MAX_TITLE && brought.fields.title.ends_with('…'));
        assert!(brought.fields.description.len() <= MAX_DESCRIPTION && brought.fields.description.ends_with('…'));
        assert!(matches!(mgr.import_work_item(item.project_id, WorkKind::Epic, None, &source, None), Err(ManagerError::Conflict(_))));
        let mut another = source.clone();
        another.id = "3".into();
        mgr.import_work_item(item.project_id, WorkKind::Epic, None, &another, None).unwrap();
    }

    #[test]
    fn politica_confere_os_tipos_trazidos_e_le_a_gravada_sem_eles() {
        let (mgr, _dir, item, _) = running();
        let project = item.project_id;
        let old = r#"[{"provider":"github","mode":"manual","direction":"both","authority":"local","states":{"open":"open"}}]"#;
        mgr.inner.store.write_work(|conn| {
            conn.execute("INSERT INTO work_sync_policies VALUES (?1,?2)", rusqlite::params![project.to_string(), old])
                .map_err(anyhow::Error::from)?;
            Ok(())
        }).unwrap();
        let policies = mgr.work_policies(project).unwrap();
        assert!(policies[0].import.is_empty());
        let save = |keys: Vec<String>| {
            let mut policies = policies.clone();
            policies[0].import = keys.into_iter().map(|k| (k, WorkKind::Task)).collect();
            mgr.set_work_policies(project, policies)
        };
        for bad in [vec![" ".into()], vec!["a\nb".into()], vec!["x".repeat(129)], (0..51).map(|n| n.to_string()).collect()] {
            assert!(matches!(save(bad), Err(ManagerError::Invalid(_))));
        }
        save(vec!["User Story".into(), "é".repeat(128)]).unwrap();
        assert_eq!(mgr.work_policies(project).unwrap()[0].import.get("User Story"), Some(&WorkKind::Task));
    }

    #[test]
    fn reabrir_pela_fonte_externa_esquece_o_diagnostico() {
        let (mgr, _dir, item, _task) = running_with(true);
        mgr.inner.store.write_work(|conn| {
            let mut item = get(conn, item.project_id, item.id)?;
            item.status = WorkStatus::Accepted;
            item.diagnosis = Some("causa".into());
            item.diagnosis_held = true;
            Ok(db::save(conn, &item)?)
        }).unwrap();
        let task = item.execution_id.unwrap();
        let mut task = mgr.get_task(task).unwrap();
        task.status = TaskStatus::Completed;
        mgr.inner.store.save_task(&task).unwrap();
        let outcomes = |mgr: &Manager| mgr.inner.store.read_work(|conn| Ok(conn.query_row(
            "SELECT count(*) FROM work_outcomes WHERE item_id=?1 AND event='reopened'", [item.id.to_string()], |r| r.get::<_, i64>(0))?)).unwrap();
        assert_eq!(outcomes(&mgr), 0);
        let revision = mgr.work_item(item.project_id, item.id).unwrap().revision;
        let reopened = mgr.apply_remote_work_status(item.project_id, item.id, revision, WorkStatus::Open).unwrap();
        assert_eq!((reopened.status, reopened.diagnosis.as_deref(), reopened.diagnosis_held), (WorkStatus::Open, None, false));
        assert_eq!(outcomes(&mgr), 1);
    }

    #[test]
    fn execucao_que_nao_assentou_ocupa_o_item() {
        use TaskStatus::*;
        let (mgr, _dir, item, mut task) = running();
        for status in [Queued, Running, Waiting, Blocked, Review, Completed, Failed, Cancelled] {
            task.status = status;
            mgr.inner.store.save_task(&task).unwrap();
            let free = mgr.check_work_execution(item.project_id, item.id, item.revision, Some(task.id));
            assert_eq!(free.is_ok(), status.is_settled(), "{status:?}");
            // O mesmo estado de antes responde logo, então a sincronização pede outro.
            if !status.is_settled() {
                assert!(mgr.apply_remote_work_status(item.project_id, item.id, item.revision, WorkStatus::Open).is_err(), "{status:?}");
            }
        }
        assert!(mgr.apply_remote_work_status(item.project_id, item.id, item.revision, WorkStatus::Open).is_ok());
    }

    #[test]
    fn bloqueio_diz_o_motivo_e_feature_sem_tarefa_pendente_nao_recebe_execucao() {
        let (mgr, _dir, item, mut execution) = running();
        let project = item.project_id;
        let blocked = |id| mgr.work_item(project, id).unwrap().blocked;
        assert_eq!(blocked(item.id), Some(WorkBlock::Active));
        execution.status = TaskStatus::Failed;
        mgr.inner.store.save_task(&execution).unwrap();
        assert_eq!(blocked(item.id), None);

        let new = |kind, title: &str, parent_id, dependencies| mgr.create_work_item(project, kind,
            WorkFields { title: title.into(), parent_id, dependencies, ..Default::default() }).unwrap();
        let feature = new(WorkKind::Feature, "Feature", None, vec![]);
        assert_eq!(feature.blocked, Some(WorkBlock::NoPendingTasks));
        let check = || mgr.check_work_execution(project, feature.id, mgr.work_item(project, feature.id).unwrap().revision, None);
        assert!(matches!(check(), Err(ManagerError::Conflict(_))));
        let first = new(WorkKind::Task, "Primeira", Some(feature.id), vec![]);
        let second = new(WorkKind::Task, "Segunda", Some(feature.id), vec![first.id]);
        assert_eq!((first.blocked, second.blocked, blocked(feature.id)), (None, Some(WorkBlock::Dependencies), None));
        check().unwrap();
        // O panorama e a lista dizem o mesmo, e o bloqueio não é gravado.
        for items in [mgr.work_items(project).unwrap(), mgr.work_overview().unwrap().items] {
            assert_eq!(items.iter().find(|i| i.id == second.id).unwrap().blocked, Some(WorkBlock::Dependencies));
        }
        assert_eq!(mgr.inner.store.read_work(|conn| db::get(conn, second.id)).unwrap().unwrap().blocked, None);

        let prompt = mgr.work_prompt(project, feature.id, PromptLang::En).unwrap();
        assert_eq!(prompt, format!("Feature\n\nTasks:\n- [Open] Primeira ({})\n- [Open] Segunda ({}) · depends on: Primeira", first.id, second.id));
        assert!(mgr.work_prompt(project, feature.id, PromptLang::Pt).unwrap().contains("Segunda (") );

        for id in [first.id, second.id] {
            let done = mgr.transition_work_item(project, id, WorkAction::Accept, false).unwrap();
            assert_eq!(done.blocked, Some(WorkBlock::Accepted));
        }
        assert_eq!(blocked(feature.id), Some(WorkBlock::InReview));
        // Ajuste pedido sem tarefa nova: não há o que coordenar.
        mgr.transition_work_item(project, feature.id, WorkAction::RequestChanges, false).unwrap();
        assert_eq!(blocked(feature.id), Some(WorkBlock::NoPendingTasks));
        assert!(check().is_err());
    }
}
