//! Eventos das tarefas: gravação e as leituras do log.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, params};
use uuid::Uuid;

use crate::model::TaskEvent;
use super::{Store, json_row, json_rows, utc};

pub(super) fn insert_event(conn: &Connection, event: &TaskEvent) -> anyhow::Result<()> {
    conn.prepare_cached("INSERT OR REPLACE INTO events (task_id, seq, data) VALUES (?1, ?2, ?3)")?
        .execute(params![event.task_id.to_string(), event.seq as i64, serde_json::to_string(event)?])?;
    Ok(())
}

/// Só as mensagens com autor (ADR 0114), que são poucas: achar as de uma conversa em outras tarefas não lê o log delas.
/// A condição não interpreta o JSON, para o índice nascer rápido num log grande; a consulta precisa repeti-la igual.
pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS events_author ON events(json_extract(data, '$.author.task')) WHERE instr(data, '\"author\":{') > 0;",
    )?;
    Ok(())
}

impl Store {
    pub fn append_event(&self, event: &TaskEvent) -> anyhow::Result<()> {
        self.append_events(std::slice::from_ref(event))
    }

    /// Grava vários eventos numa transação só (um único fsync do WAL).
    pub fn append_events(&self, events: &[TaskEvent]) -> anyhow::Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for event in events {
            insert_event(&tx, event)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn last_seq(&self, task_id: Uuid) -> anyhow::Result<u64> {
        let seq: Option<i64> = self.read().query_row(
            "SELECT MAX(seq) FROM events WHERE task_id = ?1",
            [task_id.to_string()],
            |r| r.get(0),
        )?;
        Ok(seq.unwrap_or(0) as u64)
    }

    /// Os últimos `n` eventos, em ordem.
    pub fn tail_events(&self, task_id: Uuid, n: usize) -> anyhow::Result<Vec<TaskEvent>> {
        json_rows(
            &self.read(),
            "SELECT data FROM (SELECT seq, data FROM events WHERE task_id = ?1 ORDER BY seq DESC LIMIT ?2)
             ORDER BY seq",
            params![task_id.to_string(), n as i64],
        )
    }

    /// O evento que abriu o último turno e as mensagens do agent desde ele, em ordem.
    pub(crate) fn turn_messages(&self, task_id: Uuid) -> anyhow::Result<Vec<TaskEvent>> {
        json_rows(
            &self.read(),
            "SELECT data FROM events WHERE task_id = ?1
             AND seq >= IFNULL((SELECT MAX(seq) FROM events WHERE task_id = ?1
                 AND json_extract(data, '$.type') IN ('user_message', 'delivery', 'watched', 'panel_refused', 'cli_turn', 'terminal')), 0)
             AND json_extract(data, '$.type') IN ('user_message', 'delivery', 'watched', 'panel_refused', 'cli_turn', 'terminal', 'message')
             ORDER BY seq",
            [task_id.to_string()],
        )
    }

    /// O evento `seq` da tarefa.
    pub(crate) fn event_at(&self, task_id: Uuid, seq: u64) -> anyhow::Result<Option<TaskEvent>> {
        json_row(&self.read(), "SELECT data FROM events WHERE task_id = ?1 AND seq = ?2", params![task_id.to_string(), seq as i64])
    }

    /// Filtra antes do limite para que ferramentas longas não escondam as mensagens da conversa.
    pub(crate) fn tail_messages(&self, task_id: Uuid, n: usize) -> anyhow::Result<Vec<TaskEvent>> {
        json_rows(
            &self.read(),
            "SELECT data FROM (SELECT seq, data FROM events WHERE task_id = ?1
             AND json_extract(data, '$.type') IN ('user_message', 'message') ORDER BY seq DESC LIMIT ?2)
             ORDER BY seq",
            params![task_id.to_string(), n as i64],
        )
    }

    /// Eventos com `seq > after`, em ordem.
    pub fn events(&self, task_id: Uuid, after: Option<u64>) -> anyhow::Result<Vec<TaskEvent>> {
        let after = after.map(|a| a as i64).unwrap_or(-1);
        json_rows(
            &self.read(),
            "SELECT data FROM events WHERE task_id = ?1 AND seq > ?2 ORDER BY seq",
            params![task_id.to_string(), after],
        )
    }

    /// Os textos das respostas do agent que citam um endereço `https`, sem ler o resto do log.
    pub(crate) fn replies_with_urls(&self, task_id: Uuid) -> anyhow::Result<Vec<String>> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "SELECT json_extract(data, '$.text') FROM events WHERE task_id = ?1 AND instr(data, 'https://') > 0
             AND json_extract(data, '$.type') IN ('message', 'result') AND json_extract(data, '$.text') IS NOT NULL ORDER BY seq",
        )?;
        let rows = stmt.query_map([task_id.to_string()], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Os eventos que podem ligar um pull request ou uma issue à conversa ([`crate::conversation_links::detect`]), sem ler os outros.
    pub(crate) fn events_with_links(&self, task_id: Uuid) -> anyhow::Result<Vec<TaskEvent>> {
        // O que procurar sai das regras dos provedores.
        let hints = serde_json::to_string(&crate::providers::rules::link_hints())?;
        json_rows(
            &self.read(),
            "SELECT data FROM events WHERE task_id = ?1
                 AND EXISTS (SELECT 1 FROM json_each(?2) hint WHERE instr(events.data, hint.value) > 0) ORDER BY seq",
            params![task_id.to_string(), hints],
        )
    }

    /// O que o log diz dos subagentes da CLI depois do evento `after`, na ordem ([`SubagentTrace`]). Só os campos usados.
    pub(crate) fn subagent_traces_after(&self, task_id: Uuid, after: u64) -> anyhow::Result<Vec<SubagentTrace>> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "SELECT json_extract(data, '$.type'), COALESCE(json_extract(data, '$.session_id'), json_extract(data, '$.id')),
                    json_extract(data, '$.input.conversationIds'), json_extract(data, '$.ts'), json_extract(data, '$.is_error'),
                    substr(json_extract(data, '$.output'), 1, 40)
             FROM events WHERE task_id = ?1 AND seq > ?2
               AND (json_extract(data, '$.type') IN ('session_started', 'tool_result')
                    OR (json_extract(data, '$.type') = 'tool_call' AND json_extract(data, '$.name') = 'invoke_subagent'))
             ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![task_id.to_string(), after as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?, r.get::<_, Option<bool>>(4)?, r.get::<_, Option<String>>(5)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (kind, id, opened, ts, is_error, output) = row?;
            let Some(id) = id else { continue };
            match (kind.as_str(), utc(ts)) {
                ("session_started", _) => out.push(SubagentTrace::Session(id)),
                ("tool_call", _) => {
                    let sessions = opened.and_then(|o| serde_json::from_str(&o).ok()).unwrap_or_default();
                    out.push(SubagentTrace::Opened { call: id, sessions });
                }
                // A resposta do Claude Code que só avisa o começo não encerra ninguém.
                (_, Some(at)) if !output.unwrap_or_default().trim_start().starts_with("Async agent launched") => {
                    out.push(SubagentTrace::Answered { call: id, at, failed: is_error == Some(true) });
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// O último evento da tarefa com esta tag `type` do [`crate::model::EventKind`] (`terminal`,
    /// `session_started`...), sem ler os outros.
    pub fn last_event_of_type(&self, task_id: Uuid, kind: &str) -> anyhow::Result<Option<TaskEvent>> {
        json_row(
            &self.read(),
            "SELECT data FROM events WHERE task_id = ?1 AND json_extract(data, '$.type') = ?2 ORDER BY seq DESC LIMIT 1",
            params![task_id.to_string(), kind],
        )
    }
}

/// Um evento do log que ajuda a acompanhar os subagentes da CLI ([`Store::subagent_traces_after`]).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SubagentTrace {
    /// A CLI abriu esta sessão.
    Session(String),
    /// A chamada abriu estas conversas (Antigravity).
    Opened { call: String, sessions: Vec<String> },
    /// A chamada teve resposta.
    Answered { call: String, at: DateTime<Utc>, failed: bool },
}
