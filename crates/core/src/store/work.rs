//! Persistência do planejamento e da atribuição de execuções, separada da fila.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use uuid::Uuid;

use super::{Store, UsageAttribution, upsert_task};
use crate::{ManagerError, Task};
use crate::work::{ExternalWork, WorkExecution, WorkItem, WorkKind, WorkLink};

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS work_items (
            id TEXT PRIMARY KEY, project_id TEXT NOT NULL, data TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS work_items_project ON work_items(project_id);
         CREATE TABLE IF NOT EXISTS work_executions (
            execution_id TEXT PRIMARY KEY, item_id TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS work_declarations (
            execution_id TEXT PRIMARY KEY, turn INTEGER NOT NULL, revision INTEGER NOT NULL,
            evidence TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS work_acceptances (
            item_id TEXT NOT NULL, revision INTEGER NOT NULL, at TEXT NOT NULL, evidence TEXT NOT NULL,
            PRIMARY KEY (item_id, revision)
         );
         CREATE TABLE IF NOT EXISTS work_sync_policies (
            project_id TEXT PRIMARY KEY, data TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS work_external (
            item_id TEXT PRIMARY KEY, data TEXT NOT NULL
         );",
    )?;
    Ok(())
}

pub(crate) fn list(conn: &Connection, project: Uuid) -> anyhow::Result<Vec<WorkItem>> {
    let mut stmt = conn.prepare("SELECT data FROM work_items WHERE project_id = ?1 ORDER BY rowid")?;
    stmt.query_map([project.to_string()], |r| r.get::<_, String>(0))?
        .map(|row| Ok(serde_json::from_str(&row?)?))
        .collect()
}

/// Os vínculos externos dos itens conhecidos. Um vínculo ilegível não derruba o panorama.
pub(crate) fn links(conn: &Connection, known: &[WorkItem]) -> anyhow::Result<Vec<WorkLink>> {
    let known: std::collections::HashSet<Uuid> = known.iter().map(|i| i.id).collect();
    let mut stmt = conn.prepare("SELECT item_id, data FROM work_external ORDER BY rowid")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    Ok(rows
        .filter_map(|row| {
            let (id, data) = row.ok()?;
            let item_id = Uuid::parse_str(&id).ok().filter(|id| known.contains(id))?;
            let link: ExternalWork = serde_json::from_str(&data).ok()?;
            Some(WorkLink { item_id, provider: link.provider, item: link.item, url: link.url })
        })
        .collect())
}

pub(crate) fn external(conn: &Connection, id: Uuid) -> anyhow::Result<Option<ExternalWork>> {
    let data = conn.query_row("SELECT data FROM work_external WHERE item_id = ?1", [id.to_string()], |r| r.get::<_, String>(0)).optional()?;
    Ok(data.map(|data| serde_json::from_str(&data)).transpose()?)
}

pub(crate) fn save_external(conn: &Connection, id: Uuid, link: &ExternalWork) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO work_external VALUES (?1,?2) ON CONFLICT(item_id) DO UPDATE SET data = excluded.data",
        params![id.to_string(), serde_json::to_string(link)?],
    )?;
    Ok(())
}

/// Outro item de um projeto cadastrado já vinculado ao mesmo externo. O endereço identifica o externo em
/// qualquer projeto; sem endereço (fonte de plugin sem página), valem provedor e id no mesmo projeto.
pub(crate) fn linked_elsewhere(conn: &Connection, project: Uuid, id: Uuid, link: &ExternalWork) -> anyhow::Result<Option<WorkItem>> {
    let mut stmt = conn.prepare(
        "SELECT w.data, e.data FROM work_external e JOIN work_items w ON w.id = e.item_id
         JOIN projects p ON p.id = w.project_id WHERE e.item_id <> ?1 ORDER BY e.rowid")?;
    let rows = stmt.query_map([id.to_string()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (item, data) = row?;
        // Um vínculo ilegível não impede os outros.
        let (Ok(item), Ok(other)) = (serde_json::from_str::<WorkItem>(&item), serde_json::from_str::<ExternalWork>(&data)) else { continue };
        let same = if link.url.is_empty() {
            item.project_id == project && other.provider == link.provider && other.item == link.item
        } else {
            other.url == link.url
        };
        if same { return Ok(Some(item)); }
    }
    Ok(None)
}

/// Itens dos projetos pedidos e as execuções atribuídas a eles, na ordem de criação.
pub(crate) fn overview(conn: &Connection, projects: &[Uuid]) -> anyhow::Result<(Vec<WorkItem>, Vec<WorkExecution>)> {
    let mut items = Vec::new();
    for project in projects { items.extend(list(conn, *project)?); }
    let known: std::collections::HashSet<Uuid> = items.iter().map(|i| i.id).collect();
    let mut stmt = conn.prepare("SELECT execution_id, item_id FROM work_executions ORDER BY rowid")?;
    let executions = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .filter_map(|row| {
            let (execution, item) = row.ok()?;
            let execution = Uuid::parse_str(&execution).ok()?;
            let item = Uuid::parse_str(&item).ok().filter(|id| known.contains(id))?;
            Some(WorkExecution { execution_id: execution, item_id: item })
        })
        .collect();
    Ok((items, executions))
}

pub(crate) fn get(conn: &Connection, id: Uuid) -> anyhow::Result<Option<WorkItem>> {
    let data = conn.query_row("SELECT data FROM work_items WHERE id = ?1", [id.to_string()], |r| r.get::<_, String>(0)).optional()?;
    Ok(data.map(|data| serde_json::from_str(&data)).transpose()?)
}

pub(crate) fn save(conn: &Connection, item: &WorkItem) -> anyhow::Result<()> {
    let stored = WorkItem { blocked: None, ..item.clone() };
    conn.execute(
        "INSERT INTO work_items(id,project_id,data) VALUES (?1,?2,?3)
         ON CONFLICT(id) DO UPDATE SET data = excluded.data",
        params![item.id.to_string(), item.project_id.to_string(), serde_json::to_string(&stored)?],
    )?;
    Ok(())
}

pub(crate) fn record_acceptance(conn: &Connection, item: &WorkItem) -> anyhow::Result<()> {
    if let Some(at) = item.accepted_at {
        conn.execute("INSERT INTO work_acceptances VALUES (?1,?2,?3,?4)",
            params![item.id.to_string(), item.revision, at.to_rfc3339(), serde_json::to_string(&item.evidence)?])?;
        if item.kind == crate::work::WorkKind::Task {
            super::record_usage_acceptance(conn, item.id, item.project_id, at)?;
        }
    }
    Ok(())
}

/// Reabrir tira o item das entregas aceitas do histórico de uso; o registro do aceite fica.
pub(crate) fn clear_acceptance(conn: &Connection, item: &WorkItem) -> anyhow::Result<()> {
    super::clear_usage_acceptance(conn, item.id)
}

pub(crate) fn execution_item_id(conn: &Connection, id: Uuid) -> anyhow::Result<Option<Uuid>> {
    let id = conn.query_row("SELECT item_id FROM work_executions WHERE execution_id = ?1", [id.to_string()], |r| r.get::<_, String>(0)).optional()?;
    Ok(id.map(|id| Uuid::parse_str(&id)).transpose()?)
}

pub(crate) fn bind(conn: &Transaction<'_>, item: &WorkItem, task: &Task) -> anyhow::Result<()> {
    upsert_task(conn, task)?;
    conn.execute("INSERT INTO work_executions VALUES (?1,?2)", params![task.id.to_string(), item.id.to_string()])?;
    save(conn, item)
}

/// Liga ao item uma execução que já existe, sem tocar na tarefa.
pub(crate) fn adopt(conn: &Transaction<'_>, item: &WorkItem, execution: Uuid) -> anyhow::Result<()> {
    conn.execute("INSERT INTO work_executions VALUES (?1,?2)", params![execution.to_string(), item.id.to_string()])?;
    Ok(())
}

pub(crate) fn declare(conn: &Connection, item: &WorkItem, task: &Task, evidence: &[String]) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO work_declarations VALUES (?1,?2,?3,?4)
         ON CONFLICT(execution_id) DO UPDATE SET turn=excluded.turn, revision=excluded.revision, evidence=excluded.evidence",
        params![task.id.to_string(), task.turns, item.revision, serde_json::to_string(evidence)?],
    )?;
    Ok(())
}

/// A nota da própria execução muda a revisão do item, mas não invalida a entrega que ela já
/// declarou; `None` (a execução passou a esperar) descarta a declaração.
pub(crate) fn carry_declaration(conn: &Connection, task: &Task, from: i64, to: Option<i64>) -> anyhow::Result<()> {
    match to {
        Some(to) => conn.execute("UPDATE work_declarations SET revision = ?3 WHERE execution_id = ?1 AND revision = ?2",
            params![task.id.to_string(), from, to])?,
        None => conn.execute("DELETE FROM work_declarations WHERE execution_id = ?1", [task.id.to_string()])?,
    };
    Ok(())
}

pub(crate) fn take_declaration(conn: &Connection, task: &Task, revision: i64) -> anyhow::Result<Option<Vec<String>>> {
    let value = conn.query_row(
        "DELETE FROM work_declarations WHERE execution_id = ?1 RETURNING turn, revision, evidence",
        [task.id.to_string()],
        |r| Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)),
    ).optional()?;
    match value {
        Some((turn, rev, evidence)) if turn == task.turns && rev == revision => Ok(Some(serde_json::from_str(&evidence)?)),
        _ => Ok(None),
    }
}

impl Store {
    pub(crate) fn read_work<T>(&self, f: impl FnOnce(&Connection) -> anyhow::Result<T>) -> anyhow::Result<T> {
        f(&self.read())
    }

    pub(crate) fn write_work<T>(&self, f: impl FnOnce(&Transaction<'_>) -> Result<T, ManagerError>) -> Result<T, ManagerError> {
        let mut conn = self.conn();
        let tx = conn.transaction().map_err(anyhow::Error::from)?;
        let value = f(&tx)?;
        tx.commit().map_err(anyhow::Error::from)?;
        Ok(value)
    }

    pub(crate) fn work_attribution(&self, execution_id: Uuid, root_id: Option<Uuid>) -> anyhow::Result<UsageAttribution> {
        self.read_work(|conn| {
            let mut id = execution_item_id(conn, execution_id)?;
            if id.is_none() && let Some(root) = root_id {
                id = execution_item_id(conn, root)?;
            }
            let Some(item) = id.map(|id| get(conn, id)).transpose()?.flatten() else {
                return Ok(UsageAttribution::default());
            };
            // A execução coordenadora responde pela própria feature ou pelo épico.
            let parent = item.fields.parent_id;
            Ok(match item.kind {
                WorkKind::Epic => UsageAttribution { work_item_id: Some(item.id), feature_id: None, epic_id: Some(item.id) },
                WorkKind::Feature => UsageAttribution { work_item_id: Some(item.id), feature_id: Some(item.id), epic_id: parent },
                WorkKind::Task => {
                    let feature = parent.map(|id| get(conn, id)).transpose()?.flatten();
                    UsageAttribution {
                        work_item_id: Some(item.id),
                        feature_id: feature.as_ref().map(|f| f.id),
                        epic_id: feature.and_then(|f| f.fields.parent_id),
                    }
                }
            })
        })
    }
}
