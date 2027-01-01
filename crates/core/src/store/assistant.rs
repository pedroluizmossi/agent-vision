//! As mudanças que o assistente pediu (ADR 0039): o registro de cada uma, por conversa.
//!
//! - **Uma linha por pedido de mudança**, do que esperou o clique ao que executou direto no nível total. É o que
//!   o app mostra na conversa e o que o teto por hora conta.
//! - **O estado só sai de `pending` uma vez** ([`Store::close_assistant_action`]): duas respostas ao mesmo pedido
//!   (dois cliques, o clique e o prazo) não executam duas vezes.
//! - A conversa apagada leva o registro dela.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, Row, params};
use uuid::Uuid;

use super::{Store, has_column, utc};
use crate::assistant::{ActionState, AssistantAction, DecidedBy};

const COLUMNS: &str = "id, task_id, tool, summary, arguments, state, reason, result, decided_by, created_at, decided_at, guarded, expires_at";

fn action(r: &Row<'_>) -> rusqlite::Result<AssistantAction> {
    let uuid = |i: usize| r.get::<_, String>(i).map(|s| s.parse().unwrap_or_default());
    Ok(AssistantAction {
        id: uuid(0)?,
        task_id: uuid(1)?,
        tool: r.get(2)?,
        summary: r.get(3)?,
        arguments: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
        state: ActionState::parse(&r.get::<_, String>(5)?),
        reason: r.get(6)?,
        result: r.get(7)?,
        decided_by: r.get::<_, Option<String>>(8)?.as_deref().and_then(DecidedBy::parse),
        created_at: utc(Some(r.get(9)?)).unwrap_or_default(),
        decided_at: utc(r.get(10)?),
        guarded: r.get(11)?,
        expires_at: utc(r.get(12)?),
    })
}

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS assistant_actions (
             id         TEXT PRIMARY KEY,
             task_id    TEXT NOT NULL,
             tool       TEXT NOT NULL,
             summary    TEXT NOT NULL,
             arguments  TEXT NOT NULL,
             state      TEXT NOT NULL,
             reason     TEXT,
             result     TEXT,
             decided_by TEXT,
             created_at TEXT NOT NULL,
             decided_at TEXT,
             guarded    INTEGER NOT NULL DEFAULT 0,
             expires_at TEXT
         );
         CREATE INDEX IF NOT EXISTS assistant_actions_task ON assistant_actions(task_id, created_at);",
    )?;
    // O banco de antes dos pedidos de bot (ADR 0109).
    if !has_column(conn, "assistant_actions", "expires_at")? {
        conn.execute("ALTER TABLE assistant_actions ADD COLUMN expires_at TEXT", [])?;
    }
    conn.execute("CREATE INDEX IF NOT EXISTS assistant_actions_pending ON assistant_actions(created_at) WHERE state = 'pending'", [])?;
    Ok(())
}

/// A conversa apagada leva o registro dela.
pub(super) fn task_deleted(conn: &Connection, id: Uuid) -> anyhow::Result<()> {
    conn.execute("DELETE FROM assistant_actions WHERE task_id = ?1", [id.to_string()])?;
    Ok(())
}

impl Store {
    /// O que espera o clique entra também no feed, na conversa que o mostra: o pedido de quem foi chamado por `@assistente` é de quem o chamou.
    pub(crate) fn add_assistant_action(&self, action: &AssistantAction) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            &format!("INSERT INTO assistant_actions ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"),
            params![
                action.id.to_string(),
                action.task_id.to_string(),
                action.tool,
                action.summary,
                serde_json::to_string(&action.arguments)?,
                action.state.as_str(),
                action.reason,
                action.result,
                action.decided_by.map(DecidedBy::as_str),
                action.created_at.to_rfc3339(),
                action.decided_at.map(|at| at.to_rfc3339()),
                action.guarded,
                action.expires_at.map(|at| at.to_rfc3339()),
            ],
        )?;
        if action.state == ActionState::Pending {
            let caller: Option<String> = tx
                .query_row(
                    "SELECT json_extract(data, '$.parent_id') FROM tasks WHERE id = ?1 AND json_extract(data, '$.meta.\"assistant.role\"') = ?2",
                    [action.task_id.to_string().as_str(), crate::assistant::ROLE_SCOPED],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let shown = caller.and_then(|id| id.parse().ok()).unwrap_or(action.task_id);
            super::changes::record_wait(&tx, shown, crate::model::TaskWaitKind::Approval, action.id.to_string())?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn assistant_action(&self, id: Uuid) -> anyhow::Result<Option<AssistantAction>> {
        Ok(self
            .read()
            .query_row(&format!("SELECT {COLUMNS} FROM assistant_actions WHERE id = ?1"), [id.to_string()], action)
            .optional()?)
    }

    /// As mudanças da conversa, da mais antiga para a mais nova.
    pub(crate) fn assistant_actions(&self, task: Uuid) -> anyhow::Result<Vec<AssistantAction>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM assistant_actions WHERE task_id = ?1 ORDER BY created_at, id"))?;
        let rows = stmt.query_map([task.to_string()], action)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Os pedidos de qualquer conversa que ainda esperam o usuário, do mais antigo para o mais novo. Os que passaram do prazo vêm junto:
    /// quem os vence é a leitura da conversa.
    pub(crate) fn pending_assistant_actions(&self) -> anyhow::Result<Vec<AssistantAction>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM assistant_actions WHERE state = 'pending' ORDER BY created_at, id"))?;
        let rows = stmt.query_map([], action)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Fecha um pedido que esperava o usuário. `false`: ele já não estava pendente, e nada mudou.
    pub(crate) fn close_assistant_action(
        &self,
        id: Uuid,
        state: ActionState,
        by: DecidedBy,
        result: Option<&str>,
        at: DateTime<Utc>,
    ) -> anyhow::Result<bool> {
        let changed = self.conn().execute(
            "UPDATE assistant_actions SET state = ?2, decided_by = ?3, result = ?4, decided_at = ?5 WHERE id = ?1 AND state = 'pending'",
            params![id.to_string(), state.as_str(), by.as_str(), result, at.to_rfc3339()],
        )?;
        Ok(changed == 1)
    }

    /// Troca os argumentos de um pedido que ainda espera o usuário. `false`: ele já não estava pendente.
    pub(crate) fn edit_assistant_action(&self, id: Uuid, summary: &str, arguments: &serde_json::Value) -> anyhow::Result<bool> {
        let changed = self.conn().execute(
            "UPDATE assistant_actions SET summary = ?2, arguments = ?3 WHERE id = ?1 AND state = 'pending'",
            params![id.to_string(), summary, arguments.to_string()],
        )?;
        Ok(changed == 1)
    }

    /// O resultado de um pedido aprovado, depois de executar. Só mexe no que já saiu de `pending`.
    pub(crate) fn finish_assistant_action(&self, id: Uuid, state: ActionState, result: &str) -> anyhow::Result<()> {
        self.conn().execute(
            "UPDATE assistant_actions SET state = ?2, result = ?3 WHERE id = ?1 AND state <> 'pending'",
            params![id.to_string(), state.as_str(), result],
        )?;
        Ok(())
    }

    /// Mudanças que a conversa executou sem o clique desde `since`: o que o teto por hora conta.
    pub(crate) fn assistant_unattended_since(&self, task: Uuid, since: DateTime<Utc>) -> anyhow::Result<u32> {
        Ok(self.read().query_row(
            "SELECT COUNT(*) FROM assistant_actions WHERE task_id = ?1 AND decided_by = 'level' AND created_at >= ?2",
            params![task.to_string(), since.to_rfc3339()],
            |r| r.get(0),
        )?)
    }
}
