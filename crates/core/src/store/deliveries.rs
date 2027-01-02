//! Entregas de subtarefas (ADR 0022): a tabela `task_deliveries` e as transições dela.
//!
//! - **Nunca há filha sem entrega:** a linha nasce na transação que grava o turno invocado ([`Store::start_turn`]).
//! - **Assentar e reabrir a filha** muda a linha dentro do `upsert_task` ([`task_saved`]), o único lugar que
//!   grava uma tarefa.
//! - **O motivo tem código** (`reason_code`), e `reason` é só o texto: nenhuma regra compara o texto.
//! - **O estado do pai** sai das entregas abertas dele ([`turn_state`]). Quem fecha ou retém uma entrega segura
//!   `Inner.claims` do pai, então o estado calculado e o gravado não se separam.

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, params};
use uuid::Uuid;

use super::{Store, UNSETTLED, has_column, keep_user_fields, upsert_task, utc};
use crate::model::{CancelledBy, Delivery, DeliveryReason, DeliveryState, EventKind, Task, TaskEvent, TaskStatus};

/// Abertas com a CLI do pai fechada. `sending` só existe com um turno aberto.
const WAITING: &str = "('pending', 'ready', 'held')";
/// Todas as abertas.
const OPEN: &str = "('pending', 'ready', 'sending', 'held')";

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "DROP TABLE IF EXISTS task_notices;
         CREATE TABLE IF NOT EXISTS task_deliveries (
             id         TEXT PRIMARY KEY,
             parent     TEXT NOT NULL,
             child      TEXT NOT NULL,
             child_turn INTEGER NOT NULL,
             state      TEXT NOT NULL,
             reason     TEXT,
             sent_turn  INTEGER,
             created_at TEXT NOT NULL,
             updated_at TEXT NOT NULL,
             cancelled_by_user INTEGER NOT NULL DEFAULT 0,
             reason_code TEXT,
             UNIQUE (parent, child, child_turn)
         );
         CREATE INDEX IF NOT EXISTS task_deliveries_child ON task_deliveries(child);
         CREATE INDEX IF NOT EXISTS task_deliveries_state ON task_deliveries(state);
         -- O fim (turno) de cada tarefa que `wait`, `result` ou uma entrega já mostrou a quem a delegou.
         CREATE TABLE IF NOT EXISTS task_reads (
             reader TEXT NOT NULL,
             child  TEXT NOT NULL,
             turn   INTEGER NOT NULL,
             PRIMARY KEY (reader, child)
         );
         CREATE INDEX IF NOT EXISTS task_reads_child ON task_reads(child);",
    )?;
    // Bancos dos primeiros builds com a tabela.
    for (name, kind) in [("cancelled_by_user", "INTEGER NOT NULL DEFAULT 0"), ("reason_code", "TEXT")] {
        if !has_column(conn, "task_deliveries", name)? {
            conn.execute_batch(&format!("ALTER TABLE task_deliveries ADD COLUMN {name} {kind};"))?;
        }
    }
    conn.execute_batch(FILL_CODES)?;
    Ok(())
}

/// Linhas gravadas antes de `reason_code`: o código sai do texto que aquela versão gravava. É o único lugar que
/// olha o texto, e os textos daqui não mudam mais.
const FILL_CODES: &str = "UPDATE task_deliveries SET reason_code = CASE
        WHEN reason = 'quem delegou terminou com falha; o próximo turno dele que acabar bem entrega' THEN 'parent_failed'
        WHEN reason = 'quem delegou foi cancelado' THEN 'parent_cancelled'
        WHEN reason = 'a tarefa não registrou sessão; não há como continuar' THEN 'no_session'
        WHEN reason = 'a worktree desta tarefa já foi encerrada; reenvie como uma tarefa nova' THEN 'worktree_closed'
        WHEN reason LIKE '`%` não foi encontrado no PATH do daemon (%' THEN 'cli_missing'
        WHEN reason = 'apagada' THEN 'child_deleted'
        WHEN reason = 'substituída por uma instrução nova' THEN 'superseded'
        WHEN reason = 'parada junto com as outras' THEN 'stopped_together'
        WHEN reason = 'cancelada por quem a delegou' THEN 'cancelled_by_parent'
        ELSE 'other' END
    WHERE reason IS NOT NULL AND reason_code IS NULL;";

/// O que o começo de um turno grava junto com a tarefa.
#[derive(Debug, Default)]
pub(crate) struct TurnStart {
    /// A tarefa que invocou este turno por `delegate` ou `send`: recebe o resultado.
    pub invoked_by: Option<Uuid>,
    pub recovery: Option<String>,
    pub fallback: bool,
    /// Entregas que o turno leva à tarefa.
    pub deliveries: Vec<Uuid>,
    /// Espera vaga na fila de subtarefas. Os turnos de entrega e os do usuário não esperam.
    pub gated: bool,
    /// Avisos e achados das subtarefas que o turno leva.
    pub notes: Vec<Uuid>,
    /// Esperas (ADR 0079) cujo aviso o turno leva.
    pub watches: Vec<Uuid>,
    /// Uma mensagem do usuário abriu o turno.
    pub by_user: bool,
    /// E quem a escreveu foi o usuário, não um plugin nem um token de API ([`Task::asked_by_user`]).
    pub asked_by_user: bool,
    /// Dependências liberadas que esta coordenadora vai tratar.
    pub targets: Vec<Uuid>,
    /// O aviso do que o `.worktreeinclude` levou para a worktree, criada antes do turno.
    pub included: Option<String>,
    /// O pedido de um central que a tarefa nova atende (ADR 0126).
    pub request: Option<super::remote_inbox::InboxRequest>,
    /// A ação de um central que este turno cumpre.
    pub action: Option<super::remote_inbox::InboxAction>,
    /// A mensagem que abre o turno veio do central: só com a permissão de conversar ([`crate::model::QueuedMessage::remote`]).
    pub remote: bool,
    /// A pergunta que a mensagem responde, fechada junto.
    pub closes: Option<crate::questions::Closing>,
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn delivery(row: &Row<'_>) -> rusqlite::Result<Delivery> {
    let uuid = |i: usize| row.get::<_, String>(i).map(|s| s.parse().unwrap_or_default());
    let state: String = row.get(4)?;
    Ok(Delivery {
        id: uuid(0)?,
        parent: uuid(1)?,
        child: uuid(2)?,
        child_turn: row.get(3)?,
        state: serde_json::from_value(state.into()).unwrap_or(DeliveryState::Dropped),
        reason: row.get(5)?,
        sent_turn: row.get(6)?,
        created_at: utc(row.get(7)?).unwrap_or_default(),
        updated_at: utc(row.get(8)?).unwrap_or_default(),
        cancelled_by_user: row.get(9)?,
        // Código de uma versão mais nova: o texto continua lá.
        reason_code: row
            .get::<_, Option<String>>(10)?
            .map(|code| serde_json::from_value(code.into()).unwrap_or(DeliveryReason::Other)),
    })
}

const COLUMNS: &str = "d.id, d.parent, d.child, d.child_turn, d.state, d.reason, d.sent_turn, d.created_at, d.updated_at, d.cancelled_by_user, d.reason_code";

/// A filha assentou: o que esperava por ela fica pronto. Voltou a trabalhar (mensagem do usuário) antes de
/// sair: a mesma entrega espera de novo.
pub(super) fn task_saved(conn: &Connection, task: &Task) -> anyhow::Result<()> {
    let (from, to) = if task.status.is_settled() { ("pending", "ready") } else { ("ready", "pending") };
    conn.prepare_cached("UPDATE task_deliveries SET state = ?1, updated_at = ?2 WHERE child = ?3 AND state = ?4")?
        .execute(params![to, now(), task.id.to_string(), from])?;
    Ok(())
}

pub(super) fn task_deleted(conn: &Connection, id: Uuid) -> anyhow::Result<()> {
    super::work::stop_coordination(conn, id)?;
    let id = id.to_string();
    conn.execute("DELETE FROM work_steps WHERE parent = ?1", [&id])?;
    conn.execute("DELETE FROM task_deliveries WHERE parent = ?1", [&id])?;
    conn.execute(
        "UPDATE task_deliveries SET state = CASE state WHEN 'held' THEN 'held' ELSE 'ready' END,
             reason = CASE state WHEN 'held' THEN reason ELSE 'apagada' END,
             reason_code = CASE state WHEN 'held' THEN reason_code ELSE ?3 END, updated_at = ?2
         WHERE child = ?1 AND state IN ('pending', 'ready', 'held')",
        params![id, now(), DeliveryReason::ChildDeleted.as_str()],
    )?;
    conn.execute("DELETE FROM task_reads WHERE child = ?1 OR reader = ?1", [&id])?;
    Ok(())
}

/// O estado da tarefa com a CLI fechada, vindo de um turno que acabou em `status`.
fn turn_state(conn: &Connection, task: &Task, status: TaskStatus) -> anyhow::Result<TaskStatus> {
    if matches!(status, TaskStatus::Failed | TaskStatus::Cancelled) {
        return Ok(status);
    }
    let (open, held): (bool, bool) = conn.query_row(
        &format!(
            "SELECT COUNT(*) > 0, TOTAL(state = 'held' AND reason_code IS NOT ?2) > 0
             FROM task_deliveries WHERE parent = ?1 AND state IN {WAITING}"
        ),
        params![task.id.to_string(), DeliveryReason::ParentFailed.as_str()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(match (held, open) {
        (true, _) => TaskStatus::Blocked,
        (_, true) => TaskStatus::Waiting,
        _ => task.settled_as(TaskStatus::Completed),
    })
}

impl Store {
    /// Grava o começo de um turno e, na mesma transação, as entregas que ele cria ou leva.
    pub(crate) fn start_turn(&self, task: &mut Task, start: &TurnStart) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        if let Some(request) = &start.request {
            super::remote_inbox::insert(&tx, request, task.id)?;
        }
        if let Some(reason) = super::remote_inbox::denied(&tx, task, start.remote)? {
            return Err(super::remote_inbox::TurnDenied(reason).into());
        }
        if let Some(action) = &start.action {
            super::remote_inbox::record_action(&tx, action, task.turns)?;
        }
        keep_user_fields(&tx, task)?;
        if let Some(closing) = &start.closes {
            closing.apply(&mut task.questions, None);
        }
        super::work::claim_targets(&tx, task, &start.targets)?;
        // A pergunta era do turno anterior; este pode ser a resposta.
        let answering = task.asking;
        task.asking = false;
        task.asked_by_user = start.asked_by_user;
        // O turno pode mudar o que há na worktree: a próxima conferência diz de novo.
        if let Some(wt) = &mut task.worktree {
            wt.delivery = None;
            wt.unchanged = false;
        }
        upsert_task(&tx, task)?;
        // Um turno novo: o cancelamento do anterior não é o fim deste.
        tx.execute(
            &format!("UPDATE task_deliveries SET cancelled_by_user = 0 WHERE child = ?1 AND cancelled_by_user AND state IN {WAITING}"),
            [task.id.to_string()],
        )?;
        Self::record_invocation(&tx, task, start, answering)?;
        for id in &start.deliveries {
            tx.execute(
                "UPDATE task_deliveries SET state = 'sending', sent_turn = ?2, updated_at = ?3 WHERE id = ?1",
                params![id.to_string(), task.turns, now()],
            )?;
        }
        super::notes::mark_sending(&tx, &start.notes)?;
        super::watches::turn_started(&tx, task, &start.watches, start.by_user)?;
        if !start.deliveries.is_empty() || !start.notes.is_empty() {
            // O turno de entrega é o mesmo ciclo de trabalho: a declaração do anterior continua valendo.
            tx.execute(
                "UPDATE work_declarations SET turn = ?2 WHERE execution_id = ?1 AND turn = ?2 - 1",
                params![task.id.to_string(), task.turns],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Na primeira invocação de um item, a atribuição e a entrega nascem juntas, mesmo se o
    /// daemon cair antes do Runner. Nas demais, a transação é a de start_turn.
    pub(crate) fn record_invocation(tx: &Connection, task: &Task, start: &TurnStart, answering: bool) -> anyhow::Result<()> {
        if let Some(parent) = start.invoked_by {
            if let Some(item) = super::work::execution_item_id(tx, task.id)? {
                let action = if start.fallback { "fallback" }
                    else if start.recovery.is_some() { "retry" }
                    else if answering { "answer" }
                    else if tx.query_row("SELECT EXISTS(SELECT 1 FROM work_steps WHERE parent=?1 AND item=?2)",
                        params![parent.to_string(), item.to_string()], |r| r.get::<_, bool>(0))? { "correction" }
                    else { "initial" };
                tx.execute("INSERT INTO work_steps(parent,item,child,turn,action,fingerprint) VALUES (?1,?2,?3,?4,?5,?6)",
                    params![parent.to_string(), item.to_string(), task.id.to_string(), task.turns, action, start.recovery])?;
            }
            // Outra instrução de quem já esperava: quem responde agora é o turno novo.
            tx.execute(
                &format!(
                    "UPDATE task_deliveries SET state = 'dropped', reason = 'substituída por uma instrução nova',
                         reason_code = ?4, updated_at = ?3
                     WHERE parent = ?1 AND child IN (?2, ?5) AND state IN {WAITING}"
                ),
                params![parent.to_string(), task.id.to_string(), now(), DeliveryReason::Superseded.as_str(), task.retry_of.map(|id| id.to_string())],
            )?;
            tx.execute(
                "INSERT INTO task_deliveries (id, parent, child, child_turn, state, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'pending', ?5, ?5)",
                params![Uuid::new_v4().to_string(), parent.to_string(), task.id.to_string(), task.turns, now()],
            )?;
        }
        Ok(())
    }

    /// A mensagem que entra no turno `turn` de `parent`, já aberto, leva estas entregas e notas (ADR 0093). Como no turno de
    /// entrega, ficam `sending` até a CLI confirmar, e o fim do turno sem isso as devolve ([`Store::close_turn`]).
    pub(crate) fn enter_turn(&self, parent: Uuid, turn: u32, deliveries: &[Uuid], notes: &[Uuid]) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for id in deliveries {
            tx.execute(
                "UPDATE task_deliveries SET state = 'sending', sent_turn = ?3, updated_at = ?4 WHERE id = ?1 AND parent = ?2 AND state = 'ready'",
                params![id.to_string(), parent.to_string(), turn, now()],
            )?;
        }
        super::notes::mark_sending(&tx, notes)?;
        tx.commit()?;
        Ok(())
    }

    /// `parent` mandou uma instrução a `child`, no meio do turno `turn`: o resultado dele é dela, também se foi o usuário quem
    /// o abriu. Sem efeito se ela já o espera.
    pub(crate) fn expect_result(&self, parent: Uuid, child: Uuid, turn: u32) -> anyhow::Result<()> {
        self.conn().execute(
            &format!(
                "INSERT INTO task_deliveries (id, parent, child, child_turn, state, created_at, updated_at)
                 SELECT ?1, ?2, ?3, ?4, 'pending', ?5, ?5
                 WHERE NOT EXISTS (SELECT 1 FROM task_deliveries WHERE parent = ?2 AND child = ?3 AND (child_turn = ?4 OR state IN {WAITING}))"
            ),
            params![Uuid::new_v4().to_string(), parent.to_string(), child.to_string(), turn, now()],
        )?;
        Ok(())
    }

    /// O estado que [`Store::close_turn`] vai gravar. Com `claims` da tarefa seguro, os dois não divergem.
    pub(crate) fn turn_state(&self, task: &Task, status: TaskStatus) -> anyhow::Result<TaskStatus> {
        turn_state(&self.read(), task, status)
    }

    /// Fecha um turno: acerta as entregas que ele levou, calcula o estado e grava, tudo numa transação. Com
    /// `seq`, o evento de estado entra junto, com quem cancelou (`by`).
    pub(crate) fn close_turn(&self, task: &mut Task, status: TaskStatus, seq: Option<u64>, by: Option<CancelledBy>) -> anyhow::Result<Option<TaskEvent>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let id = task.id.to_string();
        tx.execute(
            "DELETE FROM work_resumptions WHERE execution_id=?1 AND (sent_turn IS NOT NULL OR ?2)",
            params![id, status == TaskStatus::Cancelled],
        )?;
        match status {
            // A CLI não chegou a confirmar: volta para a fila, e o pai que falhou a retém.
            TaskStatus::Failed => {
                super::notes::unsend(&tx, Some(task.id))?;
                super::watches::unsend(&tx, Some(task.id))?;
                tx.execute(
                    "UPDATE task_deliveries SET state = 'ready', updated_at = ?2 WHERE parent = ?1 AND state = 'sending'",
                    params![id, now()],
                )?
            }
            TaskStatus::Cancelled => {
                super::notes::unsend(&tx, Some(task.id))?;
                super::watches::cancel_all(&tx, task.id)?;
                drop_open(&tx, task.id)?
            }
            _ => {
                // Saiu bem sem escrever nada: confirmou, ou o mesmo turno se repetiria sem fim.
                confirm(&tx, task.id)?;
                super::watches::release(&tx, task.id)?;
                release(&tx, task.id, true)?
            }
        };
        keep_user_fields(&tx, task)?;
        let before = task.status;
        task.status = turn_state(&tx, task, status)?;
        task.closed_at = task.closed_at.filter(|_| crate::model::Task::keeps_closed(before, task.status));
        let cancelled_by = by.filter(|_| task.status == TaskStatus::Cancelled);
        let event = seq.map(|seq| TaskEvent { task_id: task.id, seq, ts: Utc::now(), kind: EventKind::Status { status: task.status, cancelled_by } });
        if let Some(event) = &event {
            super::insert_event(&tx, event)?;
        }
        upsert_task(&tx, task)?;
        tx.commit()?;
        Ok(event)
    }

    /// Todas as entregas para `parent`, da mais antiga à mais nova.
    pub fn deliveries(&self, parent: Uuid) -> anyhow::Result<Vec<Delivery>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM task_deliveries d WHERE d.parent = ?1 ORDER BY d.created_at, d.rowid"
        ))?;
        Ok(stmt.query_map([parent.to_string()], delivery)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Os eventos de entrega do log e as linhas das entregas de uma árvore.
    pub(crate) fn delivery_log(&self, tree: &[Task]) -> anyhow::Result<(Vec<TaskEvent>, Vec<Delivery>)> {
        let conn = self.read();
        let ids = serde_json::to_string(&tree.iter().map(|t| t.id).collect::<Vec<_>>())?;
        let parents = "SELECT value FROM json_each(?1)";
        let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM task_deliveries d WHERE d.parent IN ({parents})"))?;
        let deliveries = stmt.query_map([&ids], delivery)?.collect::<rusqlite::Result<Vec<_>>>()?;
        // O `LIKE` só evita ler o log inteiro: quem decide é o tipo do evento.
        let mut stmt = conn.prepare(&format!(
            "SELECT e.data FROM events e
             WHERE e.task_id IN (SELECT DISTINCT d.parent FROM task_deliveries d WHERE d.parent IN ({parents}))
               AND e.data LIKE '%\"type\":\"delivery\"%' ORDER BY e.task_id, e.seq"
        ))?;
        let rows = stmt.query_map([&ids], |r| r.get::<_, String>(0))?;
        let mut events: Vec<TaskEvent> = rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect::<anyhow::Result<_>>()?;
        events.retain(|e| matches!(e.kind, EventKind::Delivery { .. }));
        Ok((events, deliveries))
    }

    /// O que [`crate::comms::invocation_messages`] lê de uma árvore: os eventos que abrem e fecham turno das
    /// tarefas (os da raiz também, para [`crate::comms::user_messages`]) e os avisos entre elas.
    pub(crate) fn invocation_log(&self, tree: &[Task]) -> anyhow::Result<(Vec<TaskEvent>, Vec<crate::model::TaskNote>)> {
        let ids = serde_json::to_string(&tree.iter().map(|t| t.id).collect::<Vec<_>>())?;
        let events = {
            let conn = self.read();
            // O `LIKE` só evita ler o log inteiro: quem decide é o tipo do evento.
            let mut stmt = conn.prepare(
                "SELECT e.data FROM events e
                 WHERE e.task_id IN (SELECT value FROM json_each(?1))
                   AND (e.data LIKE '%\"type\":\"user_message\"%' OR e.data LIKE '%\"type\":\"delivery\"%'
                        OR e.data LIKE '%\"type\":\"result\"%' OR e.data LIKE '%\"type\":\"status\"%'
                        OR e.data LIKE '%\"type\":\"terminal\"%')
                 ORDER BY e.task_id, e.seq",
            )?;
            let rows = stmt.query_map([&ids], |r| r.get::<_, String>(0))?;
            let mut events: Vec<TaskEvent> = rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect::<anyhow::Result<_>>()?;
            events.retain(|e| {
                matches!(
                    e.kind,
                    EventKind::UserMessage { .. }
                        | EventKind::Delivery { .. }
                        | EventKind::Result { .. }
                        | EventKind::Status { .. }
                        | EventKind::Terminal { .. }
                )
            });
            events
        };
        Ok((events, self.notes_received(&ids)?))
    }

    /// O que o assistente e os bots da árvore escreveram a tarefas de outras: o log só o guarda no destino.
    pub(crate) fn authored_elsewhere(&self, tree: &[Task]) -> anyhow::Result<Vec<TaskEvent>> {
        let ids = serde_json::to_string(&tree.iter().map(|t| t.id).collect::<Vec<_>>())?;
        // Sai do índice `events_author`.
        let mut events: Vec<TaskEvent> = super::json_rows(
            &self.read(),
            "SELECT e.data FROM events e
             WHERE instr(data, '\"author\":{') > 0 AND json_extract(data, '$.author.task') IN (SELECT value FROM json_each(?1))
               AND e.task_id NOT IN (SELECT value FROM json_each(?1))
             ORDER BY e.task_id, e.seq",
            [&ids],
        )?;
        events.retain(|e| matches!(&e.kind, EventKind::UserMessage { author: Some(_), .. }));
        Ok(events)
    }

    /// As prontas para `parent`, com a filha (`None`: apagada).
    pub(crate) fn ready_deliveries(&self, parent: Uuid, limit: usize) -> anyhow::Result<Vec<(Delivery, Option<Task>)>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS}, t.data FROM task_deliveries d LEFT JOIN tasks t ON t.id = d.child
             WHERE d.parent = ?1 AND d.state = 'ready' ORDER BY d.updated_at, d.rowid LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![parent.to_string(), limit as i64], |r| Ok((delivery(r)?, r.get::<_, Option<String>>(11)?)))?;
        rows.map(|row| {
            let (delivery, data) = row?;
            Ok((delivery, data.map(|d| serde_json::from_str(&d)).transpose()?))
        })
        .collect()
    }

    /// A CLI abriu: o que este turno leva está entregue, e o fim dessas filhas, visto.
    pub(crate) fn confirm_deliveries(&self, parent: Uuid) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        confirm(&tx, parent)?;
        tx.commit()?;
        Ok(())
    }

    /// Não deu para abrir o turno: retém tudo o que estava pronto.
    pub(crate) fn hold_ready(&self, parent: Uuid, code: DeliveryReason, reason: &str) -> anyhow::Result<()> {
        self.conn().execute(
            "UPDATE task_deliveries SET state = 'held', reason = ?2, reason_code = ?4, updated_at = ?3 WHERE parent = ?1 AND state = 'ready'",
            params![parent.to_string(), reason, now(), code.as_str()],
        )?;
        Ok(())
    }

    /// Solta o que estava retido.
    pub(crate) fn release_held(&self, parent: Uuid) -> anyhow::Result<()> {
        release(&self.conn(), parent, false)?;
        Ok(())
    }

    /// O pai foi cancelado: nada do que esperava é entregue.
    pub(crate) fn drop_deliveries(&self, parent: Uuid) -> anyhow::Result<()> {
        drop_open(&self.conn(), parent)?;
        Ok(())
    }

    /// O usuário cancelou `child`: quem a invocou precisa saber que foi ele.
    pub(crate) fn mark_cancelled_by_user(&self, child: Uuid) -> anyhow::Result<()> {
        self.conn().execute(
            &format!("UPDATE task_deliveries SET cancelled_by_user = 1, updated_at = ?2 WHERE child = ?1 AND state IN {WAITING}"),
            params![child.to_string(), now()],
        )?;
        Ok(())
    }

    /// Pararam `child` junto de tudo, e `parent` já tinha assentado: ela não o acorda, nem no próximo turno dele.
    /// Sem efeito se ela já assentou: o resultado existe.
    pub(crate) fn drop_stopped_child(&self, parent: Uuid, child: Uuid) -> anyhow::Result<()> {
        self.conn().execute(
            &format!(
                "UPDATE task_deliveries SET state = 'dropped', reason = 'parada junto com as outras', reason_code = ?4, updated_at = ?3
                 WHERE parent = ?1 AND child = ?2 AND state IN {WAITING}
                   AND EXISTS (SELECT 1 FROM tasks t WHERE t.id = ?2 AND t.status IN {UNSETTLED})"
            ),
            params![parent.to_string(), child.to_string(), now(), DeliveryReason::StoppedTogether.as_str()],
        )?;
        Ok(())
    }

    /// Quem delegou cancelou a própria filha: não precisa ser avisado disso.
    pub(crate) fn drop_child_delivery(&self, parent: Uuid, child: Uuid) -> anyhow::Result<()> {
        self.conn().execute(
            &format!(
                "UPDATE task_deliveries SET state = 'dropped', reason = 'cancelada por quem a delegou', reason_code = ?4, updated_at = ?3
                 WHERE parent = ?1 AND child = ?2 AND state IN {WAITING}"
            ),
            params![parent.to_string(), child.to_string(), now(), DeliveryReason::CancelledByParent.as_str()],
        )?;
        Ok(())
    }

    /// Das tarefas assentadas, as que `reader` ainda não viu neste turno delas.
    pub(crate) fn unread(&self, reader: &str, tasks: &[Task]) -> anyhow::Result<Vec<Task>> {
        let conn = self.read();
        let mut stmt = conn.prepare("SELECT turn FROM task_reads WHERE reader = ?1 AND child = ?2")?;
        let mut out = Vec::new();
        for task in tasks.iter().filter(|t| t.status.is_settled()) {
            let seen: Option<u32> = stmt.query_row([reader, &task.id.to_string()], |r| r.get(0)).optional()?;
            if seen.is_none_or(|turn| turn < task.turns) {
                out.push(task.clone());
            }
        }
        Ok(out)
    }

    /// `reader` viu o fim destas tarefas. Com `parent`, as entregas delas para ele ficam lidas.
    pub(crate) fn mark_read(&self, reader: &str, parent: Option<Uuid>, tasks: &[Task]) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for task in tasks.iter().filter(|t| t.status.is_settled()) {
            tx.execute(
                "INSERT INTO task_reads (reader, child, turn) VALUES (?1, ?2, ?3)
                 ON CONFLICT(reader, child) DO UPDATE SET turn = max(turn, excluded.turn)",
                params![reader, task.id.to_string(), task.turns],
            )?;
            if let Some(parent) = parent {
                // Se a filha voltou a trabalhar depois da leitura, a entrega está `pending` e fica como está.
                tx.execute(
                    &format!(
                        "UPDATE task_deliveries SET state = 'read', reason = NULL, reason_code = NULL, updated_at = ?3
                         WHERE parent = ?1 AND child = ?2 AND state IN ('ready', 'held')
                           AND EXISTS (SELECT 1 FROM tasks t WHERE t.id = ?2 AND t.status NOT IN {UNSETTLED})"
                    ),
                    params![parent.to_string(), task.id.to_string(), now()],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Nada confirmou estas antes de o daemon parar: voltam para a fila.
    pub(crate) fn reset_sending(&self) -> anyhow::Result<()> {
        let conn = self.conn();
        conn.execute("UPDATE task_deliveries SET state = 'ready', updated_at = ?1 WHERE state = 'sending'", [now()])?;
        super::watches::unsend(&conn, None)?;
        super::notes::unsend(&conn, None)
    }

    /// Quem pode ter algo a receber, ou espera por entregas que já fecharam.
    pub(crate) fn delivery_parents(&self) -> anyhow::Result<Vec<Uuid>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT parent FROM task_deliveries WHERE state = 'ready'
             UNION SELECT id FROM tasks WHERE status IN ('waiting', 'blocked')",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(r?.parse()?)).collect()
    }
}

/// O pai foi cancelado: descarta tudo o que estava aberto.
fn drop_open(conn: &Connection, parent: Uuid) -> anyhow::Result<usize> {
    Ok(conn.execute(
        &format!("UPDATE task_deliveries SET state = 'dropped', reason = 'quem delegou foi cancelado', reason_code = ?2, updated_at = ?3
             WHERE parent = ?1 AND state IN {OPEN}"),
        params![parent.to_string(), DeliveryReason::ParentCancelled.as_str(), now()],
    )?)
}

/// Solta as retidas; com `failed_only`, só as que esperavam o pai se recuperar de uma falha.
fn release(conn: &Connection, parent: Uuid, failed_only: bool) -> anyhow::Result<usize> {
    Ok(conn.execute(
        &format!(
            "UPDATE task_deliveries SET updated_at = ?2,
                 state = CASE WHEN EXISTS (SELECT 1 FROM tasks t WHERE t.id = child AND t.status IN {UNSETTLED}) THEN 'pending' ELSE 'ready' END,
                 reason = CASE WHEN EXISTS (SELECT 1 FROM tasks t WHERE t.id = child) THEN NULL ELSE 'apagada' END,
                 reason_code = CASE WHEN EXISTS (SELECT 1 FROM tasks t WHERE t.id = child) THEN NULL ELSE ?4 END
             WHERE parent = ?1 AND state = 'held' AND (?3 IS NULL OR reason_code = ?3)"
        ),
        params![
            parent.to_string(),
            now(),
            failed_only.then_some(DeliveryReason::ParentFailed.as_str()),
            DeliveryReason::ChildDeleted.as_str()
        ],
    )?)
}

fn confirm(conn: &Connection, parent: Uuid) -> anyhow::Result<()> {
    super::notes::confirm_sent(conn, parent)?;
    super::watches::confirm_sent(conn, parent)?;
    conn.execute(
        &format!(
            "INSERT INTO task_reads (reader, child, turn)
             SELECT d.parent, d.child, json_extract(t.data, '$.turns') FROM task_deliveries d JOIN tasks t ON t.id = d.child
             WHERE d.parent = ?1 AND d.state = 'sending' AND t.status NOT IN {UNSETTLED}
             ON CONFLICT(reader, child) DO UPDATE SET turn = max(turn, excluded.turn)"
        ),
        [parent.to_string()],
    )?;
    conn.execute(
        "UPDATE task_deliveries SET state = 'delivered', reason = NULL, reason_code = NULL, updated_at = ?2 WHERE parent = ?1 AND state = 'sending'",
        params![parent.to_string(), now()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabela_dos_primeiros_builds_ganha_a_coluna_que_faltava() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("av.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            "CREATE TABLE task_deliveries (id TEXT PRIMARY KEY, parent TEXT NOT NULL, child TEXT NOT NULL,
                 child_turn INTEGER NOT NULL, state TEXT NOT NULL, reason TEXT, sent_turn INTEGER,
                 created_at TEXT NOT NULL, updated_at TEXT NOT NULL, UNIQUE (parent, child, child_turn));
             INSERT INTO task_deliveries VALUES ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000002',
                 '00000000-0000-0000-0000-000000000003', 1, 'held', 'x', NULL, '2026-11-24T10:00:00Z', '2026-11-24T10:00:00Z');",
        )
        .unwrap();
        drop(old);
        for _ in 0..2 {
            let list = Store::open(&path).unwrap().deliveries(Uuid::from_u128(2)).unwrap();
            assert_eq!((list.len(), list[0].state, list[0].cancelled_by_user), (1, DeliveryState::Held, false));
            assert_eq!(list[0].reason_code, Some(DeliveryReason::Other));
        }
    }

    #[test]
    fn motivos_antigos_em_texto_ganham_o_codigo_na_abertura() {
        use DeliveryReason::*;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("av.db");
        let parent = Uuid::from_u128(2);
        let cases = [
            ("quem delegou terminou com falha; o próximo turno dele que acabar bem entrega", Some(ParentFailed)),
            ("quem delegou foi cancelado", Some(ParentCancelled)),
            ("a tarefa não registrou sessão; não há como continuar", Some(NoSession)),
            ("a worktree desta tarefa já foi encerrada; reenvie como uma tarefa nova", Some(WorktreeClosed)),
            ("`codex` não foi encontrado no PATH do daemon (ou defina AV_CODEX_BIN)", Some(CliMissing)),
            ("apagada", Some(ChildDeleted)),
            ("substituída por uma instrução nova", Some(Superseded)),
            ("parada junto com as outras", Some(StoppedTogether)),
            ("cancelada por quem a delegou", Some(CancelledByParent)),
            ("a execução não pode retomar este item", Some(Other)),
            ("", None),
        ];
        Store::open(&path).unwrap();
        let old = Connection::open(&path).unwrap();
        old.execute_batch("ALTER TABLE task_deliveries DROP COLUMN reason_code").unwrap();
        for (i, (reason, _)) in cases.iter().enumerate() {
            old.execute(
                "INSERT INTO task_deliveries (id, parent, child, child_turn, state, reason, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'held', NULLIF(?5, ''), '2026-11-24T10:00:00Z', '2026-11-24T10:00:00Z')",
                params![Uuid::new_v4().to_string(), parent.to_string(), Uuid::from_u128(3).to_string(), i as i64, reason],
            )
            .unwrap();
        }
        drop(old);
        for _ in 0..2 {
            let store = Store::open(&path).unwrap();
            let codes: Vec<_> = store.deliveries(parent).unwrap().iter().map(|d| d.reason_code).collect();
            assert_eq!(codes, cases.map(|(_, code)| code));
        }
        // Código que esta versão não conhece: a linha continua legível, e o já gravado não é refeito.
        let db = Connection::open(&path).unwrap();
        db.execute_batch("UPDATE task_deliveries SET reason_code = 'futuro' WHERE child_turn = 0").unwrap();
        drop(db);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.deliveries(parent).unwrap()[0].reason_code, Some(Other));
    }

    #[test]
    fn codigo_na_coluna_e_o_mesmo_do_json() {
        use DeliveryReason::*;
        for code in [
            ParentFailed, ParentCancelled, NoSession, WorktreeClosed, CliMissing, ChildDeleted, Superseded,
            StoppedTogether, CancelledByParent, Other,
        ] {
            assert_eq!(serde_json::to_value(code).unwrap(), code.as_str());
        }
    }

    #[test]
    fn so_o_codigo_decide_o_estado_do_pai_e_o_que_volta_sozinho() {
        let store = Store::in_memory().unwrap();
        let mut parent: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/tmp", "status": "waiting",
            "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
        }))
        .unwrap();
        store.save_task(&parent).unwrap();
        let mut child = Task { id: Uuid::new_v4(), parent_id: Some(parent.id), status: TaskStatus::Running, ..parent.clone() };
        store.start_turn(&mut child, &TurnStart { invoked_by: Some(parent.id), ..Default::default() }).unwrap();
        child.status = TaskStatus::Completed;
        store.save_task_state(&mut child).unwrap();
        // O texto de um com o código do outro.
        let text = "quem delegou terminou com falha; o próximo turno dele que acabar bem entrega";
        store.hold_ready(parent.id, DeliveryReason::NoSession, text).unwrap();
        assert_eq!(store.turn_state(&parent, TaskStatus::Completed).unwrap(), TaskStatus::Blocked);
        store.close_turn(&mut parent, TaskStatus::Completed, None, None).unwrap();
        assert_eq!(store.deliveries(parent.id).unwrap()[0].state, DeliveryState::Held);
        store.release_held(parent.id).unwrap();
        store.hold_ready(parent.id, DeliveryReason::ParentFailed, "um texto qualquer").unwrap();
        assert_eq!(store.turn_state(&parent, TaskStatus::Completed).unwrap(), TaskStatus::Waiting);
        store.close_turn(&mut parent, TaskStatus::Completed, None, None).unwrap();
        let row = &store.deliveries(parent.id).unwrap()[0];
        assert_eq!((row.state, &row.reason, row.reason_code), (DeliveryState::Ready, &None, None));
    }

    #[test]
    fn instrucao_nova_e_filha_apagada_gravam_o_codigo() {
        let store = Store::in_memory().unwrap();
        let mut child: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/tmp", "status": "running", "turns": 1,
            "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
        }))
        .unwrap();
        let parent = Uuid::new_v4();
        let start = TurnStart { invoked_by: Some(parent), ..Default::default() };
        store.start_turn(&mut child, &start).unwrap();
        child.turns = 2;
        store.start_turn(&mut child, &start).unwrap();
        task_deleted(&store.conn(), child.id).unwrap();
        let codes: Vec<_> = store.deliveries(parent).unwrap().iter().map(|d| (d.state, d.reason_code)).collect();
        assert_eq!(
            codes,
            [(DeliveryState::Dropped, Some(DeliveryReason::Superseded)), (DeliveryState::Ready, Some(DeliveryReason::ChildDeleted))]
        );
    }

    #[test]
    fn banco_com_os_avisos_antigos_abre_e_os_perde() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("av.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            "CREATE TABLE task_notices (child TEXT PRIMARY KEY, parent TEXT NOT NULL);
             CREATE INDEX task_notices_parent ON task_notices(parent);
             INSERT INTO task_notices VALUES ('a', 'b');",
        )
        .unwrap();
        drop(old);
        for _ in 0..2 {
            let store = Store::open(&path).unwrap();
            let left: i64 = store
                .read()
                .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'task_notices%'", [], |r| r.get(0))
                .unwrap();
            assert_eq!(left, 0);
            assert!(store.deliveries(Uuid::nil()).unwrap().is_empty());
        }
    }
}
