//! Esperas por tarefas de fora (ADR 0079): a tabela `task_watches` e as transições dela.
//!
//! - **O alvo muda a linha dentro do `upsert_task`** ([`task_saved`]), como nas entregas: nada do que ele faz se perde,
//!   nem com o daemon caindo logo depois.
//! - **O alvo que volta a trabalhar antes de o aviso sair** devolve a espera para `waiting`: o que a conversa lê é
//!   verdade na hora em que ela lê. O prazo vencido não volta.
//! - **Nada daqui entra no estado da conversa** (`Task.status`): o alvo não é trabalho dela.
//! - **O alvo pode ser a execução de um serviço** (`service = 1`, ADR 0082): o estado dela é só do daemon, que avisa a queda
//!   por [`Store::service_ended`]. A queda é um fato: subir o serviço de novo não devolve a espera.
//! - **O alvo pode ser um pull request** (`pull` com o endereço dele): quem consulta o provedor é o `Manager`, que conta o fim
//!   dos checks por [`Store::pull_ended`]. Também é um fato: um commit novo depois do aviso pede outra espera.
//! - **O alvo pode ser uma execução de workflow** (`workflow = 1`): a linha muda na transação que grava a execução ([`run_saved`]).
//!   Acabada, ela não volta a rodar: retomar é outra execução.
//! - `woken` numera as mensagens de aviso desde a última do usuário ([`Store::watch_chain`]): as que levaram a mesma têm o mesmo
//!   número. O turno não serve para contar, porque na pausa de um comando em segundo plano vários entram no mesmo.

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, Row, params};
use uuid::Uuid;

use super::{Store, has_column, json_row, json_rows, utc};
use crate::model::{Task, Watch, WatchOutcome, WatchState};
use crate::workflows::WorkflowRun;

/// As que ainda vão avisar.
const OPEN: &str = "('waiting', 'ready', 'sending', 'held')";

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS task_watches (
             id         TEXT PRIMARY KEY,
             waiter     TEXT NOT NULL,
             target     TEXT NOT NULL,
             title      TEXT NOT NULL,
             state      TEXT NOT NULL,
             outcome    TEXT,
             deadline   TEXT NOT NULL,
             reason     TEXT,
             sent_turn  INTEGER,
             woken      INTEGER NOT NULL DEFAULT 0,
             service    INTEGER NOT NULL DEFAULT 0,
             pull       TEXT,
             workflow   INTEGER NOT NULL DEFAULT 0,
             created_at TEXT NOT NULL,
             updated_at TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS task_watches_waiter ON task_watches(waiter);
         CREATE INDEX IF NOT EXISTS task_watches_target ON task_watches(target);
         CREATE INDEX IF NOT EXISTS task_watches_state ON task_watches(state, deadline);",
    )?;
    // Até a ADR 0082 só se esperava por tarefas.
    for (column, kind) in [("service", "INTEGER NOT NULL DEFAULT 0"), ("pull", "TEXT"), ("workflow", "INTEGER NOT NULL DEFAULT 0")] {
        if !has_column(conn, "task_watches", column)? {
            conn.execute(&format!("ALTER TABLE task_watches ADD COLUMN {column} {kind}"), [])?;
        }
    }
    Ok(())
}

/// Num formato que ordena como texto: o prazo é comparado assim.
fn text(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Micros, true)
}

fn now() -> String {
    text(Utc::now())
}

const COLUMNS: &str = "id, waiter, target, title, state, outcome, deadline, reason, created_at, updated_at, service, pull, workflow";

fn watch(r: &Row<'_>) -> rusqlite::Result<Watch> {
    let uuid = |i: usize| r.get::<_, String>(i).map(|s| s.parse().unwrap_or_default());
    let date = |i: usize| r.get::<_, String>(i).map(|s| utc(Some(s)).unwrap_or_default());
    Ok(Watch {
        id: uuid(0)?,
        waiter: uuid(1)?,
        target: uuid(2)?,
        title: r.get(3)?,
        state: serde_json::from_value(r.get::<_, String>(4)?.into()).unwrap_or(WatchState::Cancelled),
        outcome: r.get::<_, Option<String>>(5)?.and_then(|o| serde_json::from_value(o.into()).ok()),
        deadline: date(6)?,
        reason: r.get(7)?,
        created_at: date(8)?,
        updated_at: date(9)?,
        service: r.get(10)?,
        pull: r.get(11)?,
        workflow: r.get(12)?,
    })
}

/// O alvo foi gravado: o que esperava por ele acompanha o estado novo.
pub(super) fn task_saved(conn: &Connection, task: &Task) -> anyhow::Result<()> {
    let id = task.id.to_string();
    match WatchOutcome::of(task) {
        Some(outcome) => conn
            .prepare_cached(
                "UPDATE task_watches SET state = CASE state WHEN 'held' THEN 'held' ELSE 'ready' END, outcome = ?2, updated_at = ?3
                 WHERE target = ?1 AND state IN ('waiting', 'ready', 'held') AND outcome IS NOT ?2 AND outcome IS NOT 'expired'",
            )?
            .execute(params![id, outcome.as_str(), now()])?,
        None => conn
            .prepare_cached(
                "UPDATE task_watches SET state = CASE state WHEN 'held' THEN 'held' ELSE 'waiting' END, outcome = NULL, updated_at = ?2
                 WHERE target = ?1 AND state IN ('ready', 'held') AND outcome IS NOT NULL AND outcome <> 'expired'",
            )?
            .execute(params![id, now()])?,
    };
    Ok(())
}

/// A execução foi gravada: a que acabou avisa quem esperava por ela.
pub(super) fn run_saved(conn: &Connection, run: &WorkflowRun) -> anyhow::Result<()> {
    let Some(outcome) = WatchOutcome::of_run(run.status) else { return Ok(()) };
    conn.prepare_cached("UPDATE task_watches SET state = 'ready', outcome = ?2, updated_at = ?3 WHERE target = ?1 AND workflow AND state = 'waiting'")?
        .execute(params![run.id.to_string(), outcome.as_str(), now()])?;
    Ok(())
}

/// Quem esperava some com as esperas; o alvo apagado encerra as que esperavam por ele.
pub(super) fn task_deleted(conn: &Connection, id: Uuid) -> anyhow::Result<()> {
    let id = id.to_string();
    conn.execute("DELETE FROM task_watches WHERE waiter = ?1", [&id])?;
    conn.execute(
        "UPDATE task_watches SET state = CASE state WHEN 'held' THEN 'held' ELSE 'ready' END, outcome = 'deleted', updated_at = ?2
         WHERE target = ?1 AND state IN ('waiting', 'ready', 'held')",
        params![id, now()],
    )?;
    Ok(())
}

/// O turno que abre agora leva estes avisos. Uma mensagem do usuário (`by_user`) recomeça a conta dos turnos seguidos.
pub(super) fn turn_started(conn: &Connection, waiter: &Task, ids: &[Uuid], by_user: bool) -> anyhow::Result<()> {
    if by_user {
        restart_chain(conn, waiter.id)?;
    }
    sending(conn, waiter.id, waiter.turns, ids)
}

fn restart_chain(conn: &Connection, waiter: Uuid) -> anyhow::Result<()> {
    conn.execute("UPDATE task_watches SET woken = 0 WHERE waiter = ?1 AND woken", [waiter.to_string()])?;
    Ok(())
}

/// Uma mensagem leva os avisos `ids` a `waiter`, no turno `turn`.
fn sending(conn: &Connection, waiter: Uuid, turn: u32, ids: &[Uuid]) -> anyhow::Result<()> {
    let woken: u32 =
        conn.query_row("SELECT IFNULL(MAX(woken), 0) + 1 FROM task_watches WHERE waiter = ?1", [waiter.to_string()], |r| r.get(0))?;
    for id in ids {
        conn.execute(
            "UPDATE task_watches SET state = 'sending', sent_turn = ?2, woken = ?3, updated_at = ?4 WHERE id = ?1",
            params![id.to_string(), turn, woken, now()],
        )?;
    }
    Ok(())
}

/// A CLI de `waiter` abriu o turno: os avisos que ele levava chegaram.
pub(super) fn confirm_sent(conn: &Connection, waiter: Uuid) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE task_watches SET state = 'delivered', updated_at = ?2 WHERE waiter = ?1 AND state = 'sending'",
        params![waiter.to_string(), now()],
    )?;
    Ok(())
}

/// O turno não confirmou (de `waiter`, ou de todos com `None`): os avisos voltam para a fila.
pub(super) fn unsend(conn: &Connection, waiter: Option<Uuid>) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE task_watches SET state = 'ready', updated_at = ?2 WHERE state = 'sending' AND (?1 IS NULL OR waiter = ?1)",
        params![waiter.map(|w| w.to_string()), now()],
    )?;
    Ok(())
}

/// A conversa voltou a funcionar: tenta de novo o que não deu para levar.
pub(super) fn release(conn: &Connection, waiter: Uuid) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE task_watches SET state = CASE WHEN outcome IS NULL THEN 'waiting' ELSE 'ready' END, reason = NULL, updated_at = ?2
         WHERE waiter = ?1 AND state = 'held'",
        params![waiter.to_string(), now()],
    )?;
    Ok(())
}

pub(super) fn cancel_all(conn: &Connection, waiter: Uuid) -> anyhow::Result<bool> {
    Ok(conn.execute(
        &format!("UPDATE task_watches SET state = 'cancelled', updated_at = ?2 WHERE waiter = ?1 AND state IN {OPEN}"),
        params![waiter.to_string(), now()],
    )? > 0)
}

/// O que [`Store::add_watch`] fez.
#[derive(Debug)]
pub(crate) enum Added {
    Watching(Watch),
    /// O alvo já parou: nada foi gravado. Sem tarefa, é uma execução de workflow.
    Already(Option<Box<Task>>, WatchOutcome),
    TooMany,
    /// O alvo já espera quem pede.
    Mutual,
    Gone,
}

fn by_prefix<T: serde::de::DeserializeOwned>(conn: &Connection, table: &str, prefix: &str) -> anyhow::Result<Vec<T>> {
    let prefix = prefix.to_ascii_lowercase();
    if prefix.is_empty() || !prefix.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Ok(Vec::new());
    }
    json_rows(conn, &format!("SELECT data FROM {table} WHERE id >= ?1 AND id < ?1 || char(127)"), [prefix])
}

/// O que é o alvo de uma espera nova.
#[derive(Clone, Copy)]
enum Kind<'a> {
    Task,
    Service,
    Workflow,
    Pull(&'a str),
}

/// A espera de `w` por `t`: a que já existe só ganha o prazo novo. `None`: já há `max` abertas.
fn open(tx: &Connection, w: &str, t: &str, title: &str, deadline: DateTime<Utc>, max: u32, kind: Kind<'_>) -> anyhow::Result<Option<Watch>> {
    let same: Option<String> = tx
        .query_row("SELECT id FROM task_watches WHERE waiter = ?1 AND target = ?2 AND state = 'waiting'", [w, t], |r| r.get(0))
        .optional()?;
    let id = match same {
        Some(id) => {
            tx.execute("UPDATE task_watches SET deadline = ?2, updated_at = ?3 WHERE id = ?1", params![id, text(deadline), now()])?;
            id
        }
        None => {
            let count: u32 =
                tx.query_row(&format!("SELECT COUNT(*) FROM task_watches WHERE waiter = ?1 AND state IN {OPEN}"), [w], |r| r.get(0))?;
            if count >= max {
                return Ok(None);
            }
            let id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO task_watches (id, waiter, target, title, state, deadline, created_at, updated_at, service, pull, workflow)
                 VALUES (?1, ?2, ?3, ?4, 'waiting', ?5, ?6, ?6, ?7, ?8, ?9)",
                params![
                    id, w, t, title, text(deadline), now(), matches!(kind, Kind::Service),
                    if let Kind::Pull(url) = kind { Some(url) } else { None }, matches!(kind, Kind::Workflow)
                ],
            )?;
            id
        }
    };
    Ok(Some(tx.query_row(&format!("SELECT {COLUMNS} FROM task_watches WHERE id = ?1"), [&id], watch)?))
}

impl Store {
    /// Grava a espera de `waiter` por `target`. Lê o alvo na mesma transação: o fim dele ou já aparece aqui, ou
    /// encontra a linha. A conversa que já espera o alvo só ganha o prazo novo. `retrying`: o alvo falhou e vai ser reenviado.
    pub(crate) fn add_watch(&self, waiter: Uuid, target: Uuid, title: &str, deadline: DateTime<Utc>, max: u32, retrying: bool) -> anyhow::Result<Added> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let (w, t) = (waiter.to_string(), target.to_string());
        let Some(task) = json_row::<Task>(&tx, "SELECT data FROM tasks WHERE id = ?1", [&t])? else { return Ok(Added::Gone) };
        if let Some(outcome) = WatchOutcome::of(&task).filter(|_| !retrying) {
            return Ok(Added::Already(Some(Box::new(task)), outcome));
        }
        let mutual: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM task_watches WHERE waiter = ?1 AND target = ?2 AND state = 'waiting')",
            [&t, &w],
            |r| r.get(0),
        )?;
        if mutual {
            return Ok(Added::Mutual);
        }
        let Some(saved) = open(&tx, &w, &t, title, deadline, max, Kind::Task)? else { return Ok(Added::TooMany) };
        tx.commit()?;
        Ok(Added::Watching(saved))
    }

    /// Grava a espera de `waiter` pelo fim da execução `run` de um workflow. Lê a execução na mesma transação, como em
    /// [`Store::add_watch`].
    pub(crate) fn add_workflow_watch(&self, waiter: Uuid, run: Uuid, title: &str, deadline: DateTime<Utc>, max: u32) -> anyhow::Result<Added> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let Some(found) = super::workflows::one(&tx, run)? else { return Ok(Added::Gone) };
        if let Some(outcome) = WatchOutcome::of_run(found.status) {
            return Ok(Added::Already(None, outcome));
        }
        let Some(saved) = open(&tx, &waiter.to_string(), &run.to_string(), title, deadline, max, Kind::Workflow)? else { return Ok(Added::TooMany) };
        tx.commit()?;
        Ok(Added::Watching(saved))
    }

    /// Grava a espera de `waiter` pela queda da execução `run` de um serviço. `None`: já há `max` esperas abertas.
    pub(crate) fn add_service_watch(&self, waiter: Uuid, run: Uuid, title: &str, deadline: DateTime<Utc>, max: u32) -> anyhow::Result<Option<Watch>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let saved = open(&tx, &waiter.to_string(), &run.to_string(), title, deadline, max, Kind::Service)?;
        tx.commit()?;
        Ok(saved)
    }

    /// A execução `run` acabou assim: as esperas por ela ficam prontas. `detail` vai no aviso.
    pub(crate) fn service_ended(&self, run: Uuid, outcome: WatchOutcome, detail: Option<&str>) -> anyhow::Result<()> {
        self.conn().execute(
            "UPDATE task_watches SET state = 'ready', outcome = ?2, reason = ?3, updated_at = ?4
             WHERE target = ?1 AND service AND state = 'waiting'",
            params![run.to_string(), outcome.as_str(), detail, now()],
        )?;
        Ok(())
    }

    /// Grava a espera de `waiter` pelos checks do pull request em `url`. `None`: já há `max` esperas abertas.
    pub(crate) fn add_pull_watch(&self, waiter: Uuid, target: Uuid, url: &str, title: &str, deadline: DateTime<Utc>, max: u32) -> anyhow::Result<Option<Watch>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let saved = open(&tx, &waiter.to_string(), &target.to_string(), title, deadline, max, Kind::Pull(url))?;
        tx.commit()?;
        Ok(saved)
    }

    /// Os pull requests que alguém ainda espera, com a hora em que a espera mais nova por ele começou.
    pub(crate) fn waited_pulls(&self) -> anyhow::Result<Vec<(String, DateTime<Utc>)>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT pull, MAX(created_at) FROM task_watches WHERE state = 'waiting' AND pull IS NOT NULL GROUP BY pull ORDER BY MIN(created_at)",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, utc(Some(r.get(1)?)).unwrap_or_default())))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Os checks do pull request em `url` chegaram a um fim: as esperas por ele ficam prontas. `detail` vai no aviso.
    pub(crate) fn pull_ended(&self, url: &str, outcome: WatchOutcome, detail: &str) -> anyhow::Result<()> {
        self.conn().execute(
            "UPDATE task_watches SET state = 'ready', outcome = ?2, reason = ?3, updated_at = ?4 WHERE pull = ?1 AND state = 'waiting'",
            params![url, outcome.as_str(), detail, now()],
        )?;
        Ok(())
    }

    /// As esperas abertas de `waiter`, da mais antiga à mais nova.
    pub(crate) fn open_watches(&self, waiter: Uuid) -> anyhow::Result<Vec<Watch>> {
        let conn = self.read();
        let mut stmt =
            conn.prepare(&format!("SELECT {COLUMNS} FROM task_watches WHERE waiter = ?1 AND state IN {OPEN} ORDER BY created_at, rowid"))?;
        Ok(stmt.query_map([waiter.to_string()], watch)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Passa as esperas de `from` para `to` (pode ser a mesma), que valem pelo estado de agora dela. O prazo vencido não muda.
    pub(crate) fn retarget_watches(&self, from: Uuid, to: Uuid) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let Some(task) = json_row::<Task>(&tx, "SELECT data FROM tasks WHERE id = ?1", [to.to_string()])? else { return Ok(()) };
        tx.execute(
            "UPDATE task_watches SET target = ?2, state = CASE state WHEN 'held' THEN 'held' ELSE 'waiting' END, outcome = NULL, updated_at = ?3
             WHERE target = ?1 AND state IN ('waiting', 'ready', 'held') AND outcome IS NOT 'expired'",
            params![from.to_string(), to.to_string(), now()],
        )?;
        task_saved(&tx, &task)?;
        tx.commit()?;
        Ok(())
    }

    /// Os avisos prontos para `waiter`, com o alvo (`None`: apagado).
    pub(crate) fn ready_watches(&self, waiter: Uuid, limit: usize) -> anyhow::Result<Vec<(Watch, Option<Task>)>> {
        let ready: Vec<Watch> = self.open_watches(waiter)?.into_iter().filter(|w| w.state == WatchState::Ready).take(limit).collect();
        ready.into_iter().map(|w| Ok((self.get_task(w.target)?, w))).map(|r| r.map(|(task, w)| (w, task))).collect()
    }

    /// Fecha as esperas vencidas e diz de quem eram.
    pub(crate) fn expire_watches(&self, at: DateTime<Utc>) -> anyhow::Result<Vec<Uuid>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "UPDATE task_watches SET state = 'ready', outcome = 'expired', updated_at = ?1
             WHERE state = 'waiting' AND deadline <= ?1 RETURNING waiter",
        )?;
        let rows = stmt.query_map([text(at)], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(r?.parse()?)).collect()
    }

    /// As conversas com espera aberta (`ready`: só as que têm aviso pronto; `target`: só as que esperam por ele).
    pub(crate) fn watch_waiters(&self, ready: bool, target: Option<Uuid>) -> anyhow::Result<Vec<Uuid>> {
        let states = if ready { "('ready')" } else { OPEN };
        let conn = self.read();
        let mut stmt = conn.prepare(&format!(
            "SELECT DISTINCT waiter FROM task_watches WHERE state IN {states} AND (?1 IS NULL OR target = ?1)"
        ))?;
        let rows = stmt.query_map([target.map(|t| t.to_string())], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(r?.parse()?)).collect()
    }

    /// Os avisos `ids` entram no turno `turn` de `waiter`, já aberto. `false`: algum deixou de estar pronto, e nenhum foi marcado.
    pub(crate) fn enter_watches(&self, waiter: Uuid, turn: u32, ids: &[Uuid]) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for id in ids {
            let ready: bool =
                tx.query_row("SELECT EXISTS(SELECT 1 FROM task_watches WHERE id = ?1 AND state = 'ready')", [id.to_string()], |r| r.get(0))?;
            if !ready {
                return Ok(false);
            }
        }
        sending(&tx, waiter, turn, ids)?;
        tx.commit()?;
        Ok(true)
    }

    /// A mensagem com os avisos não foi escrita: eles voltam a ficar prontos.
    pub(crate) fn unsend_watches(&self, waiter: Uuid) -> anyhow::Result<()> {
        unsend(&self.conn(), Some(waiter))
    }

    /// O usuário falou no meio do turno de `waiter`: a conta dos avisos seguidos recomeça, como num turno que ele abre.
    pub(crate) fn restart_watch_chain(&self, waiter: Uuid) -> anyhow::Result<()> {
        restart_chain(&self.conn(), waiter)
    }

    /// Quantos avisos seguidos `waiter` recebeu, sem mensagem do usuário no meio. Os que foram juntos contam como um. O turno
    /// também entra na conta pelas linhas de antes de `woken` ser um número.
    pub(crate) fn watch_chain(&self, waiter: Uuid) -> anyhow::Result<u32> {
        Ok(self.read().query_row(
            "SELECT COUNT(*) FROM (SELECT DISTINCT sent_turn, woken FROM task_watches WHERE waiter = ?1 AND woken)",
            [waiter.to_string()],
            |r| r.get(0),
        )?)
    }

    /// Não deu para abrir o turno: retém o que estava pronto, com o motivo.
    pub(crate) fn hold_watches(&self, waiter: Uuid, reason: &str) -> anyhow::Result<()> {
        self.conn().execute(
            "UPDATE task_watches SET state = 'held', reason = ?2, updated_at = ?3 WHERE waiter = ?1 AND state = 'ready'",
            params![waiter.to_string(), reason, now()],
        )?;
        Ok(())
    }

    /// Retira uma espera de `waiter`, ou todas. `false`: não havia nenhuma aberta.
    pub(crate) fn cancel_watches(&self, waiter: Uuid, id: Option<Uuid>) -> anyhow::Result<bool> {
        let conn = self.conn();
        let Some(id) = id else { return cancel_all(&conn, waiter) };
        // A que já está num turno aberto não tem volta.
        Ok(conn.execute(
            "UPDATE task_watches SET state = 'cancelled', updated_at = ?3
             WHERE waiter = ?1 AND id = ?2 AND state IN ('waiting', 'ready', 'held')",
            params![waiter.to_string(), id.to_string(), now()],
        )? > 0)
    }

    /// As tarefas e os chats cujo id começa por `prefix`.
    pub(crate) fn tasks_by_prefix(&self, prefix: &str) -> anyhow::Result<Vec<Task>> {
        by_prefix(&self.read(), "tasks", prefix)
    }

    /// As execuções de workflow cujo id começa por `prefix`.
    pub(crate) fn workflow_runs_by_prefix(&self, prefix: &str) -> anyhow::Result<Vec<WorkflowRun>> {
        by_prefix(&self.read(), "workflow_runs", prefix)
    }
}
