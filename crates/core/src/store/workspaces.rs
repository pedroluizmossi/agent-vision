//! Vínculos muitos-para-muitos. O cadastro do projeto não regrava os vínculos.
use super::{Connection, Store, has_setting, json_rows, upsert_task};
use crate::{Task, Workspace};
use rusqlite::{OptionalExtension, params};
use std::path::Path;
use uuid::Uuid;

pub(super) fn init(c: &Connection) -> anyhow::Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS workspaces(id TEXT PRIMARY KEY, name TEXT UNIQUE NOT NULL, data TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS workspace_projects(workspace_id TEXT NOT NULL, project_id TEXT NOT NULL, inherited INTEGER NOT NULL,
        PRIMARY KEY(workspace_id, project_id));
    CREATE INDEX IF NOT EXISTS workspace_members ON workspace_projects(project_id);
    CREATE UNIQUE INDEX IF NOT EXISTS workspace_source ON workspace_projects(project_id) WHERE inherited=1;
    CREATE INDEX IF NOT EXISTS tasks_worktree_root ON tasks(json_extract(data,'$.worktree.path')) WHERE json_extract(data,'$.worktree.path') IS NOT NULL;")?;
    if !has_setting(c, "task_origins_v2")? {
        let tx = c.unchecked_transaction()?;
        // Versões antigas guardavam AV_WORKTREES como recebido. Normalize as árvores
        // ativas que ainda existem sem depender da configuração atual do daemon.
        let active: Vec<Task> = json_rows(
            &tx,
            "SELECT data FROM tasks WHERE json_extract(data,'$.worktree.state')='active'",
            [],
        )?;
        for mut task in active {
            let Some(wt) = task.worktree.as_mut() else {
                continue;
            };
            let previous = Path::new(&wt.path);
            // Só a pasta de configuração pode ter sido um alias. Não adote um
            // destino colocado no lugar da própria worktree.
            if !std::fs::symlink_metadata(previous)
                .is_ok_and(|meta| meta.is_dir() && !meta.is_symlink())
            {
                continue;
            }
            let Ok(root) = crate::paths::canonicalize(previous) else {
                continue;
            };
            if root == previous {
                continue;
            }
            let Ok(suffix) = Path::new(&wt.dir).strip_prefix(previous) else {
                continue;
            };
            wt.dir = if suffix.as_os_str().is_empty() {
                root.clone()
            } else {
                root.join(suffix)
            }
            .display()
            .to_string();
            wt.path = root.display().to_string();
            upsert_task(&tx, &task)?;
        }
        let mut paths = tx.prepare("SELECT json_extract(data,'$.worktree.path') FROM tasks WHERE json_extract(data,'$.worktree.path') IS NOT NULL")?;
        let roots = paths
            .query_map([], |r| r.get::<_, String>(0).map(std::path::PathBuf::from))?
            .collect::<rusqlite::Result<std::collections::HashSet<_>>>()?;
        drop(paths);
        if !roots.is_empty() {
            let mut stmt=tx.prepare("SELECT id,json_extract(data,'$.cwd') FROM tasks WHERE json_extract(data,'$.origin_dir') IS NULL")?;
            let mut candidates = Vec::new();
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let cwd: String = row.get(1)?;
                if Path::new(&cwd).ancestors().any(|dir| roots.contains(dir)) {
                    candidates.push((row.get::<_, String>(0)?, cwd));
                }
            }
            drop(rows);
            drop(stmt);
            for (id, cwd) in candidates {
                if let Some(path) = origin(&tx, &cwd)? {
                    let data: String =
                        tx.query_row("SELECT data FROM tasks WHERE id=?", [id], |r| r.get(0))?;
                    let mut task: Task = serde_json::from_str(&data)?;
                    task.origin_dir = Some(path);
                    upsert_task(&tx, &task)?;
                }
            }
        }
        tx.execute(
            "INSERT INTO settings(key,data) VALUES('task_origins_v2','true')",
            [],
        )?;
        tx.commit()?;
    }
    Ok(())
}

fn origin(c: &Connection, cwd: &str) -> anyhow::Result<Option<String>> {
    let mut path = Path::new(cwd).to_owned();
    let mut visited = std::collections::HashSet::new();
    let mut q=c.prepare_cached("SELECT json_extract(data,'$.worktree.repo') FROM tasks WHERE json_extract(data,'$.worktree.path')=? LIMIT 2")?;
    for _ in 0..16 {
        let mut next = None;
        for root in path.ancestors() {
            let mut rows = q.query([root.to_string_lossy().as_ref()])?;
            if let Some(row) = rows.next()? {
                let repo: String = row.get(0)?;
                if rows.next()?.is_some() || !visited.insert(root.to_owned()) {
                    return Ok(None);
                }
                let suffix = path.strip_prefix(root)?;
                let mut mapped = std::path::PathBuf::from(repo);
                if !suffix.as_os_str().is_empty() {
                    mapped.push(suffix);
                }
                next = Some(mapped);
                break;
            }
        }
        match next {
            Some(p) => path = p,
            None => return Ok((path != Path::new(cwd)).then(|| path.display().to_string())),
        }
    }
    Ok(None)
}

pub(super) fn unlink_project(c: &Connection, id: Uuid) -> anyhow::Result<()> {
    c.execute(
        "UPDATE workspaces SET data=json_set(data,'$.revision',json_extract(data,'$.revision')+1)
        WHERE id IN (SELECT workspace_id FROM workspace_projects WHERE project_id=?1)",
        [id.to_string()],
    )?;
    c.execute(
        "DELETE FROM workspace_projects WHERE project_id=?",
        [id.to_string()],
    )?;
    Ok(())
}

impl Store {
    pub(crate) fn task_origin(&self, cwd: &str) -> anyhow::Result<Option<String>> {
        origin(&self.read(), cwd)
    }

    /// Não carregue instruções e ferramentas ao montar filtros ou conferir uma referência.
    pub(crate) fn workspace_members(
        &self,
        id: Option<Uuid>,
    ) -> anyhow::Result<std::collections::HashSet<Uuid>> {
        let c = self.read();
        let mut q = c.prepare_cached(
            "SELECT project_id FROM workspace_projects WHERE workspace_id=?1
             UNION ALL SELECT DISTINCT project_id FROM workspace_projects WHERE ?1 IS NULL",
        )?;
        let mut ids = std::collections::HashSet::new();
        let mut rows = q.query([id.map(|id| id.to_string())])?;
        while let Some(row) = rows.next()? {
            ids.insert(Uuid::parse_str(&row.get::<_, String>(0)?)?);
        }
        Ok(ids)
    }

    pub(crate) fn share_workspace(&self, a: Uuid, b: Uuid) -> anyhow::Result<bool> {
        Ok(self.read().query_row(
            "SELECT EXISTS(SELECT 1 FROM workspace_projects a JOIN workspace_projects b USING(workspace_id)
             WHERE a.project_id=? AND b.project_id=?)",
            params![a.to_string(), b.to_string()], |r| r.get(0),
        )?)
    }

    /// Na fila só interessam as políticas dos espaços vinculados ao projeto.
    pub(crate) fn workspace_policies(&self, id: Uuid) -> anyhow::Result<Vec<(Workspace, bool)>> {
        let c = self.read();
        let mut q = c.prepare_cached(
            "SELECT w.data, p.inherited FROM workspace_projects p JOIN workspaces w ON w.id=p.workspace_id
             WHERE p.project_id=?"
        )?;
        let mut rows = q.query([id.to_string()])?;
        let mut policies = Vec::new();
        while let Some(row) = rows.next()? {
            policies.push((
                serde_json::from_str(&row.get::<_, String>(0)?)?,
                row.get(1)?,
            ));
        }
        Ok(policies)
    }

    /// Resolve os vínculos em uma leitura, sem carregar o catálogo inteiro a cada tarefa.
    pub(crate) fn shared_project_paths(&self, project: Uuid) -> anyhow::Result<Vec<String>> {
        let c = self.read();
        let mut q = c.prepare_cached(
            "SELECT DISTINCT p.path FROM workspace_projects src
             JOIN workspaces w ON w.id=src.workspace_id
             JOIN workspace_projects dst ON dst.workspace_id=w.id
             JOIN projects p ON p.id=dst.project_id
             WHERE src.project_id=?1 AND dst.project_id<>?1 AND json_extract(w.data,'$.shared_folders')=1
             ORDER BY p.path"
        )?;
        Ok(q.query_map([project.to_string()], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn workspaces(&self) -> anyhow::Result<Vec<Workspace>> {
        json_rows(&self.read(),"SELECT json_set(w.data,
        '$.projects',json((SELECT json_group_array(project_id) FROM workspace_projects WHERE workspace_id=w.id)),
        '$.primary_for',json((SELECT json_group_array(project_id) FROM workspace_projects WHERE workspace_id=w.id AND inherited=1)))
        FROM workspaces w ORDER BY w.name",[])
    }

    pub(crate) fn save_workspace(&self, w: &Workspace, create: bool) -> anyhow::Result<bool> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let id = w.id.to_string();
        let mut data = w.clone();
        data.projects.clear();
        data.primary_for.clear();
        let Some(revision) = data.revision.checked_add(1) else {
            return Ok(false);
        };
        data.revision = revision;
        let name = w.name.to_lowercase();
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM workspaces WHERE name=? AND id<>?)",
            params![name, id],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(false);
        }
        if create {
            tx.execute(
                "INSERT INTO workspaces VALUES(?,?,?)",
                params![id, name, serde_json::to_string(&data)?],
            )?;
        } else if tx.execute(
            "UPDATE workspaces SET name=?,data=? WHERE id=? AND json_extract(data,'$.revision')=?",
            params![name, serde_json::to_string(&data)?, id, w.revision],
        )? == 0
        {
            return Ok(false);
        }
        let members = serde_json::to_string(&w.projects)?;
        tx.execute("DELETE FROM workspace_projects WHERE workspace_id=? AND project_id NOT IN (SELECT value FROM json_each(?))",params![id,members])?;
        for project in &w.projects {
            let pid = project.to_string();
            let inserted=tx.execute("INSERT OR IGNORE INTO workspace_projects SELECT ?1,id,
             NOT EXISTS(SELECT 1 FROM workspace_projects WHERE project_id=?2) FROM projects WHERE id=?2",params![id,pid])?;
            if inserted == 0
                && !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?)",
                    [pid],
                    |r| r.get::<_, bool>(0),
                )?
            {
                return Ok(false);
            }
        }
        tx.commit()?;
        Ok(true)
    }

    pub(crate) fn workspace_source(
        &self,
        project: Uuid,
        source: Option<Uuid>,
    ) -> anyhow::Result<bool> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let p = project.to_string();
        let s = source.map(|x| x.to_string());
        if s.is_some()
            && tx
                .query_row(
                    "SELECT 1 FROM workspace_projects WHERE workspace_id=? AND project_id=?",
                    params![s, p],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
                .is_none()
        {
            return Ok(false);
        }
        tx.execute(
            "UPDATE workspace_projects SET inherited=0 WHERE project_id=?",
            [&p],
        )?;
        tx.execute(
            "UPDATE workspace_projects SET inherited=1 WHERE workspace_id=? AND project_id=?",
            params![s, p],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub(crate) fn delete_workspace(&self, id: Uuid) -> anyhow::Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        tx.execute(
            "DELETE FROM workspace_projects WHERE workspace_id=?",
            [id.to_string()],
        )?;
        tx.execute("DELETE FROM workspaces WHERE id=?", [id.to_string()])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TaskWorktree, WorktreeState};

    #[cfg(unix)]
    #[test]
    fn workspace_normaliza_raiz_ativa_antiga_com_link() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        let alias = tmp.path().join("alias");
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(real.join("av-teste/api")).unwrap();
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        let db = tmp.path().join("link.db");
        let task: Task = serde_json::from_value(serde_json::json!({
            "id":Uuid::new_v4(), "cwd":repo, "prompt":"teste", "agent":"codex",
            "status":"completed", "created_at":chrono::Utc::now(),
            "worktree":{"path":alias.join("av-teste"), "dir":alias.join("av-teste/api"),
                "repo":repo, "name":"av-teste", "branch":"av/teste", "base":"abc", "state":"active"}
        }))
        .unwrap();
        let store = Store::open(&db).unwrap();
        store.save_task(&task).unwrap();
        store
            .conn()
            .execute("DELETE FROM settings WHERE key='task_origins_v2'", [])
            .unwrap();
        drop(store);
        let store = Store::open(&db).unwrap();
        let cwd = crate::paths::canonicalize(real.join("av-teste/api")).unwrap();
        assert_eq!(
            store.task_origin(cwd.to_str().unwrap()).unwrap(),
            Some(repo.join("api").display().to_string())
        );
    }

    #[test]
    fn workspace_recupera_subpasta_de_worktree_apagada() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.db");
        let root = tmp.path().join("loja");
        let work = tmp.path().join("av-aaaaaaaa");
        let make = |cwd: &Path| {
            serde_json::from_value::<Task>(serde_json::json!({
                "id":Uuid::new_v4(),"created_at":chrono::Utc::now(),"cwd":cwd,"status":"completed",
                "agent":"claude_code","prompt":"teste"
            }))
            .unwrap()
        };
        let mut owner = make(&root);
        owner.worktree = Some(TaskWorktree {
            target: None,
            path: work.display().to_string(),
            repo: root.display().to_string(),
            dir: work.join("api").display().to_string(),
            name: "av-aaaaaaaa".into(),
            branch: "av/teste".into(),
            base: "abc".into(),
            start: None,
            start_unknown: false,
            trail: Vec::new(),
            published: Vec::new(),
            commit: None,
            merged_at: None,
            turn_base_tree: None,
            state: WorktreeState::Discarded,
            cleanup_pending: false,
            delivery: None,
            unchanged: false,
        });
        let second = tmp.path().join("av-bbbbbbbb");
        let mut parent = make(&work);
        let mut nested = owner.worktree.clone().unwrap();
        nested.path = second.display().to_string();
        nested.repo = work.display().to_string();
        nested.dir = nested.path.clone();
        parent.worktree = Some(nested);
        let child = make(&second.join("api"));
        {
            let store = Store::open(&path).unwrap();
            store.save_task(&owner).unwrap();
            store.save_task(&parent).unwrap();
            store.save_task(&child).unwrap();
            store
                .conn()
                .execute("DELETE FROM settings WHERE key='task_origins_v2'", [])
                .unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(
            store.get_task(parent.id).unwrap().unwrap().origin(),
            root.to_string_lossy()
        );
        drop(store);
        let store = Store::open(&path).unwrap();
        let expected = root.join("api").display().to_string();
        assert_eq!(
            store.get_task(child.id).unwrap().unwrap().origin(),
            expected
        );
    }
}
