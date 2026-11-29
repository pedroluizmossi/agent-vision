//! O estado do trabalho não é derivado do resultado da CLI. Uma execução responsável pode
//! declarar prontidão, mas só o fechamento do turno aplica a política do item.

use chrono::Utc;
use rusqlite::{Connection, Transaction};
use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::{Task, TaskStatus};
use crate::store::{off_runtime, work as db};
use crate::work::{WorkAction, WorkChild, WorkFields, WorkItem, WorkKind, WorkStatus};

const MAX_WORK_DESCENDANTS: usize = 100;

fn invalid(message: &str) -> ManagerError { ManagerError::Invalid(message.into()) }
fn conflict(message: &str) -> ManagerError { ManagerError::Conflict(message.into()) }
fn get(conn: &Connection, project: Uuid, id: Uuid) -> Result<WorkItem> {
    db::get(conn, id)?.filter(|item| item.project_id == project).ok_or(ManagerError::NotFound(id))
}

fn validate(items: &[WorkItem], item: &WorkItem) -> Result<()> {
    let find = |id| items.iter().find(|i| i.id == id);
    if item.fields.title.trim().is_empty() || item.fields.title.len() > 512 || item.fields.description.len() > 32_768 {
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

fn new_item(project: Uuid, kind: WorkKind, fields: WorkFields) -> WorkItem {
    WorkItem { id: Uuid::new_v4(), project_id: project, kind, fields,
        status: WorkStatus::Open, execution_id: None, note: None, evidence: vec![], accepted_at: None, revision: 1 }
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
    if item.kind != WorkKind::Task || matches!(item.status, WorkStatus::Accepted | WorkStatus::InReview) {
        return Err(conflict("este item não pode receber uma execução agora"));
    }
    if let Some(previous) = item.execution_id {
        if retry_of.is_some_and(|id| id != previous) {
            return Err(conflict("outra tentativa é responsável por este item"));
        }
        let active: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE id=?1 AND status IN ('queued','running'))",
            [previous.to_string()], |row| row.get(0)).map_err(anyhow::Error::from)?;
        if active { return Err(conflict("o item já tem uma execução ativa")); }
    }
    Ok(item)
}

fn accept(conn: &Connection, item: &mut WorkItem) -> anyhow::Result<()> {
    item.status = WorkStatus::Accepted;
    item.accepted_at = Some(Utc::now());
    item.revision += 1;
    db::record_acceptance(conn, item)
}

impl Manager {
    fn check_work_project(&self, project: Uuid) -> Result<()> {
        if !self.projects()?.into_iter().any(|p| p.id == project) { return Err(ManagerError::ProjectNotFound(project)); }
        Ok(())
    }

    pub fn work_items(&self, project: Uuid) -> Result<Vec<WorkItem>> {
        self.check_work_project(project)?;
        Ok(self.inner.store.read_work(|conn| db::list(conn, project))?)
    }

    pub fn work_item(&self, project: Uuid, id: Uuid) -> Result<WorkItem> {
        self.check_work_project(project)?;
        self.inner.store.read_work(|conn| db::get(conn, id))?
            .filter(|item| item.project_id == project).ok_or(ManagerError::NotFound(id))
    }

    pub fn create_work_item(&self, project: Uuid, kind: WorkKind, fields: WorkFields) -> Result<WorkItem> {
        self.create_work_item_with_children(project, kind, fields, Vec::new())
    }

    pub fn create_work_item_with_children(&self, project: Uuid, kind: WorkKind, fields: WorkFields, children: Vec<WorkChild>) -> Result<WorkItem> {
        self.check_work_project(project)?;
        self.inner.store.write_work(|tx| {
            let item = new_item(project, kind, fields);
            save_tree(tx, &item, children)?;
            Ok(item)
        })
    }

    pub fn update_work_item(&self, project: Uuid, id: Uuid, fields: WorkFields) -> Result<WorkItem> {
        self.update_work_item_with_children(project, id, fields, Vec::new())
    }

    pub fn update_work_item_with_children(&self, project: Uuid, id: Uuid, fields: WorkFields, children: Vec<WorkChild>) -> Result<WorkItem> {
        self.check_work_project(project)?;
        self.inner.store.write_work(|tx| {
            let mut item = get(tx, project, id)?;
            if item.status == WorkStatus::Accepted { return Err(conflict("reabra o item antes de editar")); }
            item.fields = fields;
            item.revision += 1;
            if item.status == WorkStatus::InReview {
                item.status = WorkStatus::InProgress;
                item.evidence.clear();
            }
            save_tree(tx, &item, children)?;
            Ok(item)
        })
    }

    pub fn transition_work_item(&self, project: Uuid, id: Uuid, action: WorkAction, integrated: bool) -> Result<WorkItem> {
        self.check_work_project(project)?;
        self.inner.store.write_work(|conn| {
            let mut item = get(conn, project, id)?;
            match action {
                WorkAction::Accept if item.status == WorkStatus::Accepted => return Ok(item),
                WorkAction::Accept => {
                    if item.fields.integration_required && !integrated { return Err(conflict("confirme a integração da entrega")); }
                    if item.kind == WorkKind::Task && item.execution_id.is_some() && item.status != WorkStatus::InReview {
                        return Err(conflict("a execução ainda não declarou a entrega pronta"));
                    }
                    if !ready(conn, &item)? || db::list(conn, project)?.iter().any(|child| child.fields.parent_id == Some(id) && child.status != WorkStatus::Accepted) {
                        return Err(conflict("há dependências ou itens filhos sem aceite"));
                    }
                    accept(conn, &mut item)?;
                }
                WorkAction::Reopen if item.status == WorkStatus::Accepted => {
                    item.status = WorkStatus::Open;
                    item.accepted_at = None;
                    item.revision += 1;
                    db::clear_acceptance(conn, &item)?;
                }
                WorkAction::RequestChanges if item.status == WorkStatus::InReview => {
                    item.status = WorkStatus::InProgress;
                    item.revision += 1;
                }
                _ => return Err(conflict("transição inválida para o estado do item")),
            }
            db::save(conn, &item)?;
            Ok(item)
        })
    }

    pub(super) fn work_for_execution(&self, id: Uuid) -> Result<Option<Uuid>> {
        Ok(self.inner.store.read_work(|conn| db::execution_item_id(conn, id))?)
    }

    /// Confere, antes de criar worktree ou mover anexos, se o item aceitaria a execução agora.
    /// O vínculo confere de novo, dentro da transação.
    pub(super) fn check_work_execution(&self, project: Uuid, id: Uuid, revision: i64, retry_of: Option<Uuid>) -> Result<()> {
        self.inner.store.read_work(|conn| Ok(bindable(conn, project, id, revision, retry_of)))?.map(drop)
    }

    pub(super) fn bind_work_execution(&self, project: Uuid, id: Uuid, revision: i64, task: &Task) -> Result<()> {
        let _claim = self.inner.claims.lock(id);
        self.inner.store.write_work(|conn| {
            let mut item = bindable(conn, project, id, revision, task.retry_of)?;
            item.execution_id = Some(task.id);
            item.status = WorkStatus::InProgress;
            item.note = None;
            item.evidence.clear();
            item.revision += 1;
            db::bind(conn, &item, task)?;
            Ok(())
        })
    }

    pub(super) fn ensure_work_resumable(&self, execution: Uuid) -> Result<()> {
        let item = self.inner.store.read_work(|conn| Ok(db::execution_item_id(conn, execution)?.map(|id| db::get(conn, id)).transpose()?.flatten()))?;
        if item.is_some_and(|item| item.execution_id != Some(execution) || matches!(item.status, WorkStatus::InReview | WorkStatus::Accepted)) {
            return Err(conflict("a execução não pode retomar este item"));
        }
        Ok(())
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
                if evidence.is_empty() || evidence.len() < item.fields.criteria.len() || evidence.len() > 20
                    || evidence.iter().any(|e| e.trim().is_empty() || e.len() > 4096) {
                    return Err(invalid("informe evidência não vazia para cada critério (até 20)"));
                }
                db::declare(conn, &item, &task, &evidence)?;
            }
            Ok(item)
        })
    }

    pub(super) fn begin_work(&self, execution: Uuid) -> Result<()> {
        off_runtime(|| self.inner.store.write_work(|conn| {
            if let Some(id) = db::execution_item_id(conn, execution)?
                && let Some(mut item) = db::get(conn, id)?
                && item.execution_id == Some(execution) && item.status == WorkStatus::Waiting
            {
                item.status = WorkStatus::InProgress;
                item.note = None;
                db::save(conn, &item)?;
            }
            Ok(())
        }))
    }

    pub(super) fn finish_work(&self, task: &Task, status: TaskStatus) -> Result<bool> {
        off_runtime(|| self.inner.store.write_work(|conn| {
            let Some(id) = db::execution_item_id(conn, task.id)? else { return Ok(true); };
            let Some(mut item) = db::get(conn, id)? else { return Ok(false); };
            let evidence = db::take_declaration(conn, task, item.revision)?;
            if item.execution_id != Some(task.id) || status != TaskStatus::Completed { return Ok(false); }
            let Some(evidence) = evidence else { return Ok(false); };
            if !ready(conn, &item)? { return Ok(false); }
            item.evidence = evidence;
            item.note = None;
            if item.fields.review_required || item.fields.integration_required || task.spec.review_with.is_some() {
                item.status = WorkStatus::InReview;
            } else {
                accept(conn, &mut item)?;
            }
            db::save(conn, &item)?;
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
        use rusqlite::OptionalExtension;
        self.work_item(project, id)?;
        Ok(self.inner.store.read_work(|conn| {
            let data = conn.query_row("SELECT data FROM work_external WHERE item_id=?1", [id.to_string()],
                |r| r.get::<_, String>(0)).optional()?;
            Ok(data.map(|data| serde_json::from_str(&data)).transpose()?)
        })?)
    }

    pub fn set_work_external(&self, project: Uuid, id: Uuid, link: Option<crate::work::ExternalWork>) -> Result<Option<crate::work::ExternalWork>> {
        self.check_work_project(project)?;
        self.inner.store.write_work(|conn| {
            get(conn, project, id)?;
            if let Some(link) = &link {
                let data = serde_json::to_string(link).map_err(anyhow::Error::from)?;
                conn.execute("INSERT INTO work_external VALUES (?1,?2) ON CONFLICT(item_id) DO UPDATE SET data=excluded.data",
                    rusqlite::params![id.to_string(), data]).map_err(anyhow::Error::from)?;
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
        self.inner.store.write_work(|conn| {
            let mut item = get(conn, project, id)?;
            if item.revision != revision { return Err(conflict("o item mudou durante a sincronização")); }
            if item.status == status { return Ok(item); }
            if let Some(execution) = item.execution_id {
                let active: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE id=?1 AND status IN ('queued','running'))",
                    [execution.to_string()], |r| r.get(0)).map_err(anyhow::Error::from)?;
                if active { return Err(conflict("o item tem execução ativa")); }
            }
            if status == WorkStatus::Accepted {
                if item.fields.integration_required || (item.fields.review_required && item.status != WorkStatus::InReview)
                    || (item.execution_id.is_some() && item.status != WorkStatus::InReview) || !ready(conn, &item)?
                    || db::list(conn, project)?.iter().any(|child| child.fields.parent_id == Some(id) && child.status != WorkStatus::Accepted) {
                    return Err(conflict("o aceite externo não satisfaz a política local"));
                }
                accept(conn, &mut item)?;
            } else {
                if item.status == WorkStatus::Accepted { db::clear_acceptance(conn, &item)?; }
                item.status = status;
                item.accepted_at = None;
                item.revision += 1;
            }
            db::save(conn, &item)?;
            Ok(item)
        })
    }
}
