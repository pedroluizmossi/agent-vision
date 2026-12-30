//! O rascunho do plano (do Assistente ou da orquestração direta) só ganha IDs locais no daemon. A prévia não grava itens.
//! Na aprovação, a transação confere de novo as referências e grava toda a árvore.
//! Antes dela o usuário pode editar um item por vez ([`Manager::edit_plan`]) e aceitar os que estão bons, e o
//! assistente revisa os demais a pedido dele ([`Manager::revise_plan`]): o que não foi citado não é tocado, e o
//! item aceito só o usuário muda.

use std::collections::{HashMap, HashSet};

use crate::assistant::PlanEdit;
use crate::orchestration_profiles::OrchestrationProfile;

use super::{Manager, Result, Uuid, WorkFields, WorkItem, WorkKind, WorkStatus, MAX_WORK_DESCENDANTS, conflict, db, invalid, new_item, validate};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    kind: WorkKind,
    title: String,
    #[serde(default)]
    description: String,
    criteria: Vec<String>,
    #[serde(default)]
    dependencies: Vec<String>,
    #[serde(default)]
    children: Vec<Draft>,
    #[serde(default)]
    review_required: bool,
    #[serde(default)]
    integration_required: bool,
}

/// O que o assistente muda numa proposta (`plan_revise`).
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    #[serde(default)]
    update: Vec<Change>,
    #[serde(default)]
    remove: Vec<String>,
    #[serde(default)]
    add: Vec<Addition>,
}

/// Só os campos presentes mudam.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    item: String,
    title: Option<String>,
    description: Option<String>,
    criteria: Option<Vec<String>>,
    dependencies: Option<Vec<String>>,
    review_required: Option<bool>,
    integration_required: Option<bool>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Addition {
    parent: Option<String>,
    item: Draft,
}

/// O id de um item pelo título (sem diferenciar maiúsculas e espaços) ou pelo próprio id.
fn named(plan: &[WorkItem], wanted: &str) -> Option<Uuid> {
    plan.iter().find(|i| key(&i.fields.title) == key(wanted)).map(|i| i.id).or_else(|| wanted.trim().parse().ok())
}

fn distinct_titles(plan: &[WorkItem]) -> Result<()> {
    let mut names = HashSet::new();
    if plan.iter().all(|item| names.insert(key(&item.fields.title))) { return Ok(()); }
    Err(invalid("use títulos distintos no plano"))
}

fn key(title: &str) -> String {
    title.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn flatten(project: Uuid, draft: Draft, parent: Option<Uuid>, rows: &mut Vec<(WorkItem, Vec<String>)>) -> Result<()> {
    if rows.len() > MAX_WORK_DESCENDANTS { return Err(invalid("plano grande demais")); }
    if draft.criteria.is_empty() { return Err(invalid("cada item precisa de critérios de aceite")); }
    if draft.children.is_empty() != (draft.kind == WorkKind::Task) {
        return Err(invalid("épicos e features precisam de filhos e tarefas não admitem filhos"));
    }
    let item = new_item(project, draft.kind, WorkFields {
        title: draft.title.trim().into(), description: draft.description, criteria: draft.criteria,
        parent_id: parent, review_required: draft.review_required, integration_required: draft.integration_required,
        ..Default::default()
    });
    let id = item.id;
    rows.push((item, draft.dependencies));
    for child in draft.children { flatten(project, child, Some(id), rows)?; }
    Ok(())
}

fn check(existing: &[WorkItem], plan: &[WorkItem]) -> Result<()> {
    let root = plan.first().ok_or_else(|| invalid("plano vazio"))?;
    if root.kind == WorkKind::Task || root.fields.parent_id.is_some() {
        return Err(invalid("o plano começa com uma feature ou épico"));
    }
    if existing.iter().any(|i| i.kind == root.kind && key(&i.fields.title) == key(&root.fields.title)) {
        return Err(conflict("já existe um item com esse título no projeto. Confira o plano e use work_id para coordená-lo"));
    }
    let mut all = existing.to_vec();
    all.extend_from_slice(plan);
    for item in plan {
        if item.project_id != root.project_id || existing.iter().any(|i| i.id == item.id) {
            return Err(conflict("item repetido ou fora do projeto"));
        }
        validate(&all, item)?;
    }
    Ok(())
}

/// Confere o plano e as dependências de fora de novo e grava a árvore inteira.
fn save_plan(tx: &rusqlite::Transaction<'_>, project: Uuid, plan: &[WorkItem], refs: &[(Uuid, i64)]) -> Result<Uuid> {
    let existing = db::list(tx, project)?;
    check(&existing, plan)?;
    if plan[0].project_id != project || refs.iter().any(|(id, revision)| {
        !existing.iter().any(|item| item.id == *id && item.revision == *revision)
    }) {
        return Err(conflict("as dependências mudaram. Peça uma nova prévia"));
    }
    for item in plan { db::save(tx, item)?; }
    Ok(plan[0].id)
}

impl Manager {
    pub(in crate::manager) fn draft_plan(&self, project: Uuid, input: &str) -> Result<Vec<WorkItem>> {
        if input.len() > 128 * 1024 { return Err(invalid("rascunho acima de 128 KiB")); }
        let draft = serde_json::from_str(input).map_err(|e| invalid(&format!("rascunho inválido: {e}")))?;
        let mut rows = Vec::new();
        flatten(project, draft, None, &mut rows)?;
        let mut names = HashMap::new();
        for (item, _) in &rows {
            if names.insert(key(&item.fields.title), item.id).is_some() {
                return Err(invalid("use títulos distintos no plano"));
            }
        }
        let mut plan = Vec::new();
        for (mut item, deps) in rows {
            let mut seen = HashSet::new();
            for dep in deps {
                let id = names.get(&key(&dep)).copied().or_else(|| dep.parse().ok())
                    .ok_or_else(|| invalid("dependência desconhecida no plano"))?;
                if !seen.insert(id) { return Err(invalid("dependência repetida")); }
                item.fields.dependencies.push(id);
            }
            plan.push(item);
        }
        check(&self.work_items(project)?, &plan)?;
        Ok(plan)
    }

    /// Troca os campos de um item da proposta e confere o plano inteiro de novo. O tipo, o pai e os outros
    /// itens ficam como estão.
    pub(in crate::manager) fn edit_plan(&self, project: Uuid, plan: &mut [WorkItem], id: Uuid, edit: PlanEdit) -> Result<()> {
        let item = plan.iter_mut().find(|item| item.id == id).ok_or_else(|| invalid("item não encontrado na proposta"))?;
        if edit.criteria.is_empty() { return Err(invalid("cada item precisa de critérios de aceite")); }
        let mut seen = HashSet::new();
        if !edit.dependencies.iter().all(|dep| seen.insert(*dep)) { return Err(invalid("dependência repetida")); }
        item.fields = WorkFields {
            title: edit.title.trim().into(),
            description: edit.description,
            criteria: edit.criteria,
            dependencies: edit.dependencies,
            review_required: edit.review_required,
            integration_required: edit.integration_required,
            parent_id: item.fields.parent_id,
            diagnose_first: item.fields.diagnose_first,
        };
        distinct_titles(plan)?;
        check(&self.work_items(project)?, plan)
    }

    /// Aplica a revisão do assistente (o JSON de `plan_revise`) e devolve o plano novo, conferido inteiro. Mexer
    /// num item de `accepted`, ou tirar algo de que ele depende, é recusado.
    pub(in crate::manager) fn revise_plan(&self, project: Uuid, current: &[WorkItem], accepted: &HashSet<Uuid>, input: &str) -> Result<Vec<WorkItem>> {
        if input.len() > 128 * 1024 { return Err(invalid("revisão acima de 128 KiB")); }
        let revision: Revision = serde_json::from_str(input).map_err(|e| invalid(&format!("revisão inválida: {e}")))?;
        let find = |wanted: &str| named(current, wanted).filter(|id| current.iter().any(|i| i.id == *id))
            .ok_or_else(|| invalid(&format!("não há o item “{}” na proposta", super::clip(wanted, 200))));
        let title = |id: Uuid| current.iter().find(|i| i.id == id).map(|i| i.fields.title.as_str()).unwrap_or_default();
        let locked = |id: Uuid| if accepted.contains(&id) {
            Err(conflict(&format!("o usuário já aceitou “{}”: não mude esse item. Se for mesmo preciso, peça que ele desfaça o aceite", title(id))))
        } else { Ok(()) };

        // Tirar um item leva os filhos dele.
        let mut gone = HashSet::new();
        for wanted in &revision.remove {
            let id = find(wanted)?;
            if id == current[0].id { return Err(invalid("o objetivo do plano não sai: para outro objetivo, o usuário recusa a proposta")); }
            gone.insert(id);
        }
        while let Some(child) = current.iter().find(|i| !gone.contains(&i.id) && i.fields.parent_id.is_some_and(|p| gone.contains(&p))) {
            gone.insert(child.id);
        }
        for id in &gone { locked(*id)?; }
        let mut plan: Vec<WorkItem> = current.iter().filter(|i| !gone.contains(&i.id)).cloned().collect();

        // Os títulos mudam primeiro: as dependências valem pelos nomes novos, e também pelos de antes.
        let mut wanted_deps = Vec::new();
        let mut updated = HashSet::new();
        for change in revision.update {
            let id = find(&change.item)?;
            locked(id)?;
            if !updated.insert(id) { return Err(invalid("cite cada item uma vez em update")); }
            let item = plan.iter_mut().find(|i| i.id == id).ok_or_else(|| invalid("o mesmo item está em update e em remove"))?;
            if let Some(title) = change.title { item.fields.title = title.trim().into(); }
            if let Some(description) = change.description { item.fields.description = description; }
            if let Some(criteria) = change.criteria {
                if criteria.is_empty() { return Err(invalid("cada item precisa de critérios de aceite")); }
                item.fields.criteria = criteria;
            }
            if let Some(review) = change.review_required { item.fields.review_required = review; }
            if let Some(integration) = change.integration_required { item.fields.integration_required = integration; }
            if let Some(deps) = change.dependencies { wanted_deps.push((id, deps)); }
        }
        for Addition { parent, item } in revision.add {
            let parent = parent.as_deref().map(find).transpose()?.unwrap_or(current[0].id);
            let mut rows = Vec::new();
            flatten(project, item, Some(parent), &mut rows)?;
            for (item, deps) in rows {
                wanted_deps.push((item.id, deps));
                plan.push(item);
            }
        }
        if plan.len() > MAX_WORK_DESCENDANTS + 1 { return Err(invalid("plano grande demais")); }
        distinct_titles(&plan)?;
        for (id, deps) in wanted_deps {
            let mut found = Vec::new();
            for dep in deps {
                let dep = plan.iter().find(|i| key(&i.fields.title) == key(&dep)).map(|i| i.id).or_else(|| named(current, &dep))
                    .ok_or_else(|| invalid(&format!("dependência desconhecida no plano: “{}”", super::clip(&dep, 200))))?;
                if found.contains(&dep) { return Err(invalid("dependência repetida")); }
                found.push(dep);
            }
            if let Some(item) = plan.iter_mut().find(|i| i.id == id) { item.fields.dependencies = found; }
        }
        for item in &plan {
            if let Some(dep) = item.fields.dependencies.iter().find(|dep| gone.contains(dep)) {
                return Err(conflict(&format!("“{}” depende de “{}”, que sairia do plano", item.fields.title, title(*dep))));
            }
            if item.kind != WorkKind::Task && !plan.iter().any(|i| i.fields.parent_id == Some(item.id)) {
                return Err(invalid(&format!("“{}” ficaria sem nenhum item", item.fields.title)));
            }
        }
        check(&self.work_items(project)?, &plan)?;
        Ok(plan)
    }

    pub(in crate::manager) fn approve_plan(&self, project: Uuid, plan: &[WorkItem], refs: &[(Uuid, i64)]) -> Result<Uuid> {
        self.inner.store.write_work(|tx| save_plan(tx, project, plan, refs))
    }

    /// Grava o plano aprovado já com `execution`, uma conversa que existe, coordenando o objetivo (ADR 0076): numa
    /// transação só, para não sobrar um plano sem quem o conduza nem uma conversa liberada sem plano. Quem chama segura
    /// `claims` da conversa.
    pub(in crate::manager) fn approve_plan_for(&self, project: Uuid, plan: &[WorkItem], refs: &[(Uuid, i64)], execution: Uuid, profile: Option<&OrchestrationProfile>) -> Result<Uuid> {
        let goal = plan.first().ok_or_else(|| invalid("plano vazio"))?.id;
        let _claim = self.inner.claims.lock(goal);
        self.inner.store.write_work(|tx| {
            if db::execution_item_id(tx, execution)?.is_some() {
                return Err(conflict("esta conversa já coordena um plano"));
            }
            save_plan(tx, project, plan, refs)?;
            let mut lead = plan[0].clone();
            lead.execution_id = Some(execution);
            lead.status = WorkStatus::InProgress;
            lead.revision += 1;
            db::save(tx, &lead)?;
            db::adopt(tx, &lead, execution)?;
            super::watch_blocked(tx, &lead, execution)?;
            if let Some(profile) = profile {
                super::control::set_profile(tx, execution, profile)?;
            }
            Ok(goal)
        })
    }
}
