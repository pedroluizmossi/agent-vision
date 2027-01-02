//! Persistência das execuções de workflow (`crate::workflows::run`): o JSON inteiro em `data` (ADR 0002), com
//! colunas só para o que a listagem filtra e ordena (projeto, estado, início).
//!
//! - `workflow_runs`: uma linha por execução. [`Store::update_workflow_run`] relê e grava na mesma transação, então
//!   o avanço da execução e o cancelamento não apagam o que o outro gravou entre a leitura e a gravação. A mesma transação avisa
//!   quem espera o fim dela (`super::watches::run_saved`).
//! - `workflow_step_runs`: uma linha por (execução, passo). Gravar o mesmo passo de novo substitui a linha: a
//!   retomada depois de uma queda do daemon nunca duplica o passo. O índice `workflow_step_runs_open` cobre só os passos
//!   em aberto, que [`Store::workflow_step_using`] lê antes de uma worktree ser mesclada, descartada ou apagada.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::Store;
use crate::workflows::run::{WorkflowProgress, WorkflowRun, WorkflowRunStatus, WorkflowStepRun, WorkflowStepStatus, WorkflowStepUsage};

/// A listagem padrão (e a maior) de execuções.
pub const MAX_WORKFLOW_RUNS: usize = 500;

/// A condição do estado é a mesma do índice `workflow_step_runs_open`: escrita de outro jeito, ele não vale.
const STEP_USING: &str = "SELECT json_extract(r.data, '$.workflow'), s.step
    FROM workflow_step_runs s JOIN workflow_runs r ON r.id = s.run
    WHERE json_extract(s.data, '$.status') IN ('pending', 'running')
      AND EXISTS (SELECT 1 FROM json_each(s.data, '$.worktrees') WHERE value = ?1)
      AND (r.status IN ('running', 'waiting_human')
           OR EXISTS (SELECT 1 FROM tasks t WHERE t.id = json_extract(s.data, '$.task') AND t.status IN ('queued', 'running')))
    LIMIT 1";

/// As tarefas dos passos da execução e o que elas delegaram, cada uma com o passo de onde veio. As de um passo entram pelo índice
/// `tasks_workflow_run`; as outras, pelo `tasks_parent`. O `CROSS JOIN` fixa a ordem e o `+` tira a afinidade do id: sem os dois, a
/// tabela inteira seria lida.
const USAGE: &str = "WITH RECURSIVE mine(id, step, data) AS (
        SELECT id, json_extract(data, '$.meta.\"workflow-run.step\"'), data FROM tasks
         WHERE json_extract(data, '$.meta.\"workflow-run.id\"') = ?1
        UNION ALL
        SELECT t.id, mine.step, t.data FROM mine CROSS JOIN tasks t ON json_extract(t.data, '$.parent_id') = +mine.id
         WHERE json_extract(t.data, '$.meta.\"workflow-run.id\"') IS NULL
    )
    SELECT step, SUM(json_extract(data, '$.cost_usd')), MAX(ifnull(json_extract(data, '$.cost_estimated'), 0)),
           SUM(json_extract(data, '$.api_equivalent_usd')), TOTAL(json_extract(data, '$.tokens.input')),
           TOTAL(json_extract(data, '$.tokens.output')), TOTAL(json_extract(data, '$.tokens.cached')),
           TOTAL(json_extract(data, '$.tokens.cache_write'))
      FROM mine WHERE step IS NOT NULL GROUP BY step ORDER BY step";

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS workflow_runs (
             id         TEXT PRIMARY KEY,
             project    TEXT NOT NULL,
             status     TEXT NOT NULL,
             started_at TEXT NOT NULL,
             data       TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS workflow_runs_project ON workflow_runs(project, started_at);
         CREATE INDEX IF NOT EXISTS workflow_runs_status ON workflow_runs(status);
         CREATE TABLE IF NOT EXISTS workflow_step_runs (
             run  TEXT NOT NULL,
             step TEXT NOT NULL,
             data TEXT NOT NULL,
             PRIMARY KEY (run, step)
         );
         CREATE INDEX IF NOT EXISTS workflow_step_runs_open ON workflow_step_runs(run)
             WHERE json_extract(data, '$.status') IN ('pending', 'running');",
    )?;
    Ok(())
}

/// O que a listagem de execuções filtra. Sem nada, as mais recentes de todos os projetos.
#[derive(Debug, Clone, Default)]
pub struct WorkflowRunFilter {
    pub project: Option<Uuid>,
    pub status: Option<WorkflowRunStatus>,
    /// Só as que ainda não acabaram (rodando ou esperando a pessoa).
    pub open: bool,
    /// Só as pedidas por este agendamento ou bot (`WorkflowRun::origin_id`).
    pub origin: Option<Uuid>,
    /// Quantas, das mais recentes; até [`MAX_WORKFLOW_RUNS`].
    pub limit: Option<usize>,
}

pub(super) fn one(conn: &Connection, id: Uuid) -> anyhow::Result<Option<WorkflowRun>> {
    let data = conn
        .query_row("SELECT data FROM workflow_runs WHERE id = ?1", [id.to_string()], |r| r.get::<_, String>(0))
        .optional()?;
    Ok(data.map(|data| serde_json::from_str(&data)).transpose()?)
}

fn write(conn: &Connection, run: &WorkflowRun) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO workflow_runs(id, project, status, started_at, data) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET project = excluded.project, status = excluded.status,
             started_at = excluded.started_at, data = excluded.data",
        params![
            run.id.to_string(),
            run.project.to_string(),
            run.status.as_str(),
            run.started_at.to_rfc3339(),
            serde_json::to_string(run)?
        ],
    )?;
    super::watches::run_saved(conn, run)
}

impl Store {
    /// Grava uma execução (nova ou inteira de novo).
    pub fn save_workflow_run(&self, run: &WorkflowRun) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        write(&tx, run)?;
        tx.commit()?;
        Ok(())
    }
    pub fn workflow_run(&self, id: Uuid) -> anyhow::Result<Option<WorkflowRun>> {
        one(&self.read(), id)
    }

    /// Relê a execução, aplica `f` e grava, numa transação. `None`: não existe (nada é gravado).
    pub fn update_workflow_run<T>(
        &self,
        id: Uuid,
        f: impl FnOnce(&mut WorkflowRun) -> T,
    ) -> anyhow::Result<Option<(WorkflowRun, T)>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let Some(mut run) = one(&tx, id)? else {
            return Ok(None);
        };
        let value = f(&mut run);
        run.id = id;
        write(&tx, &run)?;
        tx.commit()?;
        Ok(Some((run, value)))
    }

    /// As execuções do filtro, das mais recentes para as mais antigas.
    pub fn workflow_runs(&self, filter: &WorkflowRunFilter) -> anyhow::Result<Vec<WorkflowRun>> {
        let limit = filter.limit.unwrap_or(MAX_WORKFLOW_RUNS).min(MAX_WORKFLOW_RUNS);
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT data FROM workflow_runs
             WHERE (?1 IS NULL OR project = ?1) AND (?2 IS NULL OR status = ?2)
               AND (NOT ?4 OR status IN ('running', 'waiting_human'))
               AND (?5 IS NULL OR json_extract(data, '$.origin_id') = ?5)
             ORDER BY started_at DESC, rowid DESC LIMIT ?3",
        )?;
        let project = filter.project.map(|p| p.to_string());
        let status = filter.status.map(WorkflowRunStatus::as_str);
        let rows = stmt.query_map(params![project, status, limit as i64, filter.open, filter.origin.map(|id| id.to_string())], |r| r.get::<_, String>(0))?;
        rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
    }

    /// As execuções abertas que a conversa pediu ou que trabalham na worktree dela.
    pub fn open_runs_of(&self, conversation: Uuid) -> anyhow::Result<Vec<WorkflowRun>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT data FROM workflow_runs WHERE status IN ('running', 'waiting_human')
               AND (json_extract(data, '$.origin_id') = ?1 OR json_extract(data, '$.base') = ?1)",
        )?;
        let rows = stmt.query_map([conversation.to_string()], |r| r.get::<_, String>(0))?;
        rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
    }

    /// Grava o passo; o mesmo (execução, passo) gravado de novo substitui a linha.
    pub fn save_workflow_step(&self, step: &WorkflowStepRun) -> anyhow::Result<()> {
        self.conn().execute(
            "INSERT INTO workflow_step_runs(run, step, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(run, step) DO UPDATE SET data = excluded.data",
            params![step.run.to_string(), step.step, serde_json::to_string(step)?],
        )?;
        Ok(())
    }

    /// O andamento dos passos de cada execução de `runs`, numa consulta só (a ordem é a da primeira gravação).
    pub fn workflow_progress(&self, runs: &[Uuid]) -> anyhow::Result<HashMap<Uuid, WorkflowProgress>> {
        let mut out: HashMap<Uuid, WorkflowProgress> = HashMap::new();
        if runs.is_empty() {
            return Ok(out);
        }
        let conn = self.read();
        let marks = vec!["?"; runs.len()].join(",");
        let mut stmt = conn.prepare(&format!(
            "SELECT run, step, json_extract(data, '$.status') FROM workflow_step_runs WHERE run IN ({marks}) ORDER BY rowid"
        ))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(runs.iter().map(Uuid::to_string)), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?))
        })?;
        for row in rows {
            let (run, step, status) = row?;
            let Some(status) = status.and_then(|s| serde_json::from_value::<WorkflowStepStatus>(serde_json::Value::String(s)).ok()) else {
                continue;
            };
            out.entry(run.parse()?).or_default().add(&step, status);
        }
        Ok(out)
    }

    /// O workflow e o passo que ainda usam a worktree da tarefa `owner`: de uma execução aberta, rodando ou marcado para
    /// abrir nela; ou de uma que acabou, com a tarefa do passo ainda parando.
    pub fn workflow_step_using(&self, owner: Uuid) -> anyhow::Result<Option<(String, String)>> {
        Ok(self.read().query_row(STEP_USING, [owner.to_string()], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }

    /// O que cada passo da execução gastou, só os que gastaram alguma coisa.
    pub fn workflow_usage(&self, run: Uuid) -> anyhow::Result<Vec<WorkflowStepUsage>> {
        let conn = self.read();
        let mut stmt = conn.prepare(USAGE)?;
        let count = |r: &rusqlite::Row, i: usize| r.get::<_, f64>(i).map(|n| n.max(0.0) as u64);
        let rows = stmt.query_map([run.to_string()], |r| {
            Ok(WorkflowStepUsage {
                step: r.get(0)?,
                cost_usd: r.get(1)?,
                cost_estimated: r.get(2)?,
                api_equivalent_usd: r.get(3)?,
                tokens: crate::model::TokenUsage { input: count(r, 4)?, output: count(r, 5)?, cached: count(r, 6)?, cache_write: count(r, 7)? },
            })
        })?;
        let spent = |u: &WorkflowStepUsage| u.cost_usd.is_some() || u.api_equivalent_usd.is_some() || u.tokens.input + u.tokens.output > 0;
        Ok(rows.collect::<Result<Vec<_>, _>>()?.into_iter().filter(spent).collect())
    }

    /// Os passos da execução, na ordem em que foram gravados pela primeira vez.
    pub fn workflow_steps(&self, run: Uuid) -> anyhow::Result<Vec<WorkflowStepRun>> {
        let conn = self.read();
        let mut stmt = conn.prepare("SELECT data FROM workflow_step_runs WHERE run = ?1 ORDER BY rowid")?;
        let rows = stmt.query_map([run.to_string()], |r| r.get::<_, String>(0))?;
        rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use chrono::{Duration, Utc};

    use super::*;
    use crate::workflows::run::WorkflowStepStatus;

    fn run(project: Uuid, minutes_ago: i64) -> WorkflowRun {
        let mut run = WorkflowRun::new("revisar", "version: 3\n", project, BTreeMap::from([("a".into(), "1".into())]));
        run.started_at = Utc::now() - Duration::minutes(minutes_ago);
        run
    }

    #[test]
    fn cria_le_e_atualiza_a_execucao() {
        let store = Store::in_memory().unwrap();
        let r = run(Uuid::new_v4(), 0);
        store.save_workflow_run(&r).unwrap();
        assert_eq!(store.workflow_run(r.id).unwrap().as_ref(), Some(&r));

        let (updated, ()) = store
            .update_workflow_run(r.id, |run| {
                run.status = WorkflowRunStatus::Failed;
                run.error = Some("o passo a falhou".into());
            })
            .unwrap()
            .unwrap();
        assert_eq!(store.workflow_run(r.id).unwrap(), Some(updated));
        assert!(store.update_workflow_run(Uuid::new_v4(), |_| ()).unwrap().is_none());
    }

    #[test]
    fn atualizar_o_passo_duas_vezes_nao_duplica() {
        let store = Store::in_memory().unwrap();
        let r = run(Uuid::new_v4(), 0);
        store.save_workflow_run(&r).unwrap();
        let mut a = WorkflowStepRun::pending(r.id, "a");
        let b = WorkflowStepRun::pending(r.id, "b");
        store.save_workflow_step(&a).unwrap();
        store.save_workflow_step(&b).unwrap();
        a.status = WorkflowStepStatus::Running;
        a.task = Some(Uuid::new_v4());
        store.save_workflow_step(&a).unwrap();
        a.status = WorkflowStepStatus::Succeeded;
        a.set_output("pronto", Some(serde_json::json!({"ok": true})));
        store.save_workflow_step(&a).unwrap();

        let steps = store.workflow_steps(r.id).unwrap();
        assert_eq!(steps, [a, b], "uma linha por passo, na ordem da primeira gravação");
        assert!(store.workflow_steps(Uuid::new_v4()).unwrap().is_empty());
    }

    #[test]
    fn o_gasto_soma_quem_fez_quem_revisou_e_o_que_eles_delegaram() {
        let store = Store::in_memory().unwrap();
        let r = run(Uuid::new_v4(), 0);
        let task = |step: Option<&str>, parent: Option<Uuid>, cost: Option<f64>, input: u64| {
            let meta = step.map(|step| serde_json::json!({ "workflow-run.id": r.id, "workflow-run.step": step })).unwrap_or(serde_json::json!({}));
            let task: crate::model::Task = serde_json::from_value(serde_json::json!({
                "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "p", "cwd": "/proj", "status": "completed", "created_at": Utc::now(),
                "started_at": null, "finished_at": null, "exit_code": 0, "session_id": null, "cost_usd": cost, "summary": null, "retry_of": null,
                "parent_id": parent, "meta": meta, "tokens": { "input": input, "output": 1 },
            }))
            .unwrap();
            store.save_task(&task).unwrap();
            task.id
        };
        let worker = task(Some("fazer[0]"), None, Some(0.5), 100);
        let child = task(None, Some(worker), Some(0.25), 10);
        task(None, Some(child), None, 5);
        task(Some("fazer[0]"), None, Some(1.0), 50);
        task(Some("dividir"), None, None, 7);
        task(None, None, Some(9.0), 900);
        let usage = store.workflow_usage(r.id).unwrap();
        let seen: Vec<_> = usage.iter().map(|u| (u.step.as_str(), u.cost_usd, u.tokens.input, u.tokens.output)).collect();
        assert_eq!(seen, [("dividir", None, 7, 1), ("fazer[0]", Some(1.75), 165, 4)]);
        assert!(store.workflow_usage(Uuid::new_v4()).unwrap().is_empty());
        let conn = store.conn();
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {USAGE}")).unwrap();
        let plan: Vec<String> = stmt.query_map([r.id.to_string()], |r| r.get(3)).unwrap().map(Result::unwrap).collect();
        assert!(plan.iter().any(|p| p.contains("tasks_workflow_run")) && plan.iter().any(|p| p.contains("tasks_parent")), "{plan:?}");
    }

    #[test]
    fn acha_o_passo_aberto_que_usa_a_worktree() {
        let store = Store::in_memory().unwrap();
        let owner = Uuid::new_v4();
        let mut r = run(Uuid::new_v4(), 0);
        store.save_workflow_run(&r).unwrap();
        let mut a = WorkflowStepRun { worktrees: vec![Uuid::new_v4(), owner], ..WorkflowStepRun::pending(r.id, "a") };
        store.save_workflow_step(&WorkflowStepRun::pending(r.id, "b")).unwrap();
        assert_eq!(store.workflow_step_using(owner).unwrap(), None);
        store.save_workflow_step(&a).unwrap();
        assert_eq!(store.workflow_step_using(owner).unwrap(), Some(("revisar".into(), "a".into())));
        assert_eq!(store.workflow_step_using(Uuid::new_v4()).unwrap(), None);
        // O passo acabou, ou a execução acabou sem a tarefa dele.
        a.status = WorkflowStepStatus::Succeeded;
        store.save_workflow_step(&a).unwrap();
        assert_eq!(store.workflow_step_using(owner).unwrap(), None);
        a.status = WorkflowStepStatus::Running;
        store.save_workflow_step(&a).unwrap();
        assert!(store.workflow_step_using(owner).unwrap().is_some());
        r.status = WorkflowRunStatus::Failed;
        store.save_workflow_run(&r).unwrap();
        assert_eq!(store.workflow_step_using(owner).unwrap(), None);

        // Lê só os passos em aberto, pelo índice.
        let conn = store.conn();
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {STEP_USING}")).unwrap();
        let plan: Vec<String> = stmt.query_map([owner.to_string()], |r| r.get(3)).unwrap().map(Result::unwrap).collect();
        assert!(plan.iter().any(|line| line.contains("workflow_step_runs_open")), "{plan:#?}");
    }

    #[test]
    fn lista_por_projeto_e_por_estado() {
        let store = Store::in_memory().unwrap();
        let (p1, p2) = (Uuid::new_v4(), Uuid::new_v4());
        let old = run(p1, 10);
        let mut new = run(p1, 1);
        new.status = WorkflowRunStatus::WaitingHuman;
        let other = run(p2, 5);
        for r in [&old, &new, &other] {
            store.save_workflow_run(r).unwrap();
        }
        let ids = |filter: WorkflowRunFilter| -> Vec<Uuid> {
            store.workflow_runs(&filter).unwrap().into_iter().map(|r| r.id).collect()
        };
        assert_eq!(ids(WorkflowRunFilter::default()), [new.id, other.id, old.id]);
        assert_eq!(ids(WorkflowRunFilter { project: Some(p1), ..Default::default() }), [new.id, old.id]);
        let waiting = WorkflowRunFilter { status: Some(WorkflowRunStatus::WaitingHuman), ..Default::default() };
        assert_eq!(ids(waiting), [new.id]);
        let running_p2 =
            WorkflowRunFilter { project: Some(p2), status: Some(WorkflowRunStatus::Running), limit: Some(1), ..Default::default() };
        assert_eq!(ids(running_p2), [other.id]);
        assert_eq!(ids(WorkflowRunFilter { limit: Some(1), ..Default::default() }), [new.id]);
        // `open`: só as que ainda rodam ou esperam a pessoa.
        let done = WorkflowRun { status: WorkflowRunStatus::Failed, ..run(p1, 0) };
        store.save_workflow_run(&done).unwrap();
        assert_eq!(ids(WorkflowRunFilter { project: Some(p1), ..Default::default() }), [done.id, new.id, old.id]);
        assert_eq!(ids(WorkflowRunFilter { project: Some(p1), open: true, ..Default::default() }), [new.id, old.id]);
    }

    #[test]
    fn conta_o_andamento() {
        let store = Store::in_memory().unwrap();
        let busy = run(Uuid::new_v4(), 1);
        let plain = run(busy.project, 2);
        store.save_workflow_run(&busy).unwrap();
        store.save_workflow_run(&plain).unwrap();

        let row = |step: &str, status: WorkflowStepStatus| WorkflowStepRun { status, ..WorkflowStepRun::pending(busy.id, step) };
        for r in [
            row("ler", WorkflowStepStatus::Succeeded),
            row("doc", WorkflowStepStatus::Running),
            row("doc[0]", WorkflowStepStatus::Succeeded),
            row("doc[1]", WorkflowStepStatus::Running),
            row("pulado", WorkflowStepStatus::Skipped),
            row("quebrou", WorkflowStepStatus::Failed),
            row("fim", WorkflowStepStatus::Pending),
        ] {
            store.save_workflow_step(&r).unwrap();
        }
        let progress = store.workflow_progress(&[busy.id, plain.id]).unwrap();
        let p = &progress[&busy.id];
        assert_eq!((p.total, p.done, p.failed), (5, 2, 1), "os itens do laço contam pelo passo");
        assert_eq!(p.running, ["doc"]);
        assert!(!progress.contains_key(&plain.id), "sem passos gravados, sem andamento");
    }

    #[test]
    fn banco_antigo_abre_e_ganha_as_tabelas() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE tasks (id TEXT PRIMARY KEY, status TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL);",
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        let r = run(Uuid::new_v4(), 0);
        store.save_workflow_run(&r).unwrap();
        assert_eq!(store.workflow_runs(&WorkflowRunFilter::default()).unwrap().len(), 1);
        // Abrir de novo (o `init` roda a cada abertura) mantém o que havia.
        let conn = std::mem::replace(&mut *store.conn(), Connection::open_in_memory().unwrap());
        let store = Store::init(conn).unwrap();
        assert_eq!(store.workflow_run(r.id).unwrap(), Some(r));
    }
}
