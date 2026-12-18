//! O rascunho do Assistente só ganha IDs locais no daemon. A prévia não grava itens.
//! Na aprovação, a transação confere de novo as referências e grava toda a árvore.

use std::collections::{HashMap, HashSet};

use super::{Manager, Result, Uuid, WorkFields, WorkItem, WorkKind, MAX_WORK_DESCENDANTS, conflict, db, invalid, new_item, validate};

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

    pub(in crate::manager) fn approve_plan(&self, project: Uuid, plan: &[WorkItem], refs: &[(Uuid, i64)]) -> Result<Uuid> {
        self.inner.store.write_work(|tx| {
            let existing = db::list(tx, project)?;
            check(&existing, plan)?;
            if plan[0].project_id != project || refs.iter().any(|(id, revision)| {
                !existing.iter().any(|item| item.id == *id && item.revision == *revision)
            }) {
                return Err(conflict("as dependências mudaram. Peça uma nova prévia"));
            }
            for item in plan { db::save(tx, item)?; }
            Ok(plan[0].id)
        })
    }
}
