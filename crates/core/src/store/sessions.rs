//! Índice das sessões locais das CLIs e os eventos de comunicação entre elas.

use chrono::{DateTime, Utc};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};

use crate::model::AgentKind;
use super::{SessionPricing, SessionUpdate, Store, agent_of, usage, utc};

/// A sessão, a tarefa dona dela e quando a tarefa nasceu. Uma linha por ancestral, e não um `OR` na junção: sem uma igualdade
/// simples, o SQLite compara cada sessão filha com cada tarefa.
pub(super) const SESSION_OWNERS: &str = "WITH owned(session, task, created_at) AS (
        SELECT json_extract(data, '$.session_id'), id, created_at FROM tasks
        WHERE json_extract(data, '$.session_id') IS NOT NULL
    )
    SELECT session, task, created_at FROM owned
    UNION ALL
    SELECT f.id, o.task, o.created_at FROM (
        SELECT id, parent AS owner FROM session_files WHERE parent IS NOT NULL
        UNION SELECT id, root FROM session_files WHERE parent IS NOT NULL AND root IS NOT NULL
    ) f JOIN owned o ON o.session = f.owner
    ORDER BY 3";

impl Store {
    /// Só para os testes: muda a data de um arquivo de sessão no índice.
    #[cfg(test)]
    pub(crate) fn set_session_mtime(&self, id: &str, mtime: i64) {
        self.conn().execute("UPDATE session_files SET mtime = ?2 WHERE id = ?1", params![id, mtime]).unwrap();
    }

    /// O título de uma sessão cujo arquivo não mudou: a leitura dele pode ter mudado de versão.
    pub(crate) fn keep_session_title(&self, agent: AgentKind, id: &str, title: Option<&str>) -> anyhow::Result<()> {
        let args = params![agent.as_str(), id, title];
        let changed = "agent = ?1 AND id = ?2 AND title IS NOT ?3";
        if self.read().prepare_cached(&format!("SELECT EXISTS (SELECT 1 FROM session_files WHERE {changed})"))?.query_row(args, |r| r.get(0))? {
            self.conn().execute(&format!("UPDATE session_files SET title = ?3 WHERE {changed}"), args)?;
        }
        Ok(())
    }

    /// O texto escrito e a origem de cada mensagem de uma tarefa, na ordem.
    pub(crate) fn asked_in(&self, task: &str) -> anyhow::Result<Vec<(String, Option<crate::model::MessageOrigin>)>> {
        let conn = self.read();
        let mut stmt = conn.prepare("SELECT json_extract(data,'$.text'), json_extract(data,'$.origin') FROM events WHERE task_id = ?1 AND json_extract(data,'$.type') = 'user_message' ORDER BY seq")?;
        let rows = stmt.query_map([task], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?;
        rows.map(|row| { let (text, origin) = row?; Ok((text, origin.and_then(|name| serde_json::from_value(name.into()).ok()))) }).collect()
    }

    pub fn session_file(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<SessionFile>> {
        let conn = self.read();
        let row = conn
            .query_row(
                "SELECT path, size, mtime, offset, state, skipped, parent, root FROM session_files WHERE agent = ?1 AND id = ?2",
                params![agent.as_str(), id],
                |r| {
                    Ok((
                        (r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?),
                        (r.get::<_, String>(4)?, r.get::<_, bool>(5)?, r.get::<_, Option<String>>(6)?, r.get::<_, Option<String>>(7)?),
                    ))
                },
            )
            .optional()?;
        Ok(row.map(|((path, size, mtime, offset), (state, skipped, parent, root))| SessionFile {
            path,
            size: size as u64,
            mtime,
            offset: offset as u64,
            state: serde_json::from_str(&state).unwrap_or_default(),
            skipped,
            parent,
            root,
        }))
    }

    /// Grava o trecho lido de uma sessão numa transação: soma os baldes, acrescenta os eventos de
    /// comunicação e avança a posição. Com `reset`, apaga o que havia da sessão antes (arquivo novo,
    /// trocado ou que encolheu).
    #[allow(clippy::too_many_arguments)]
    pub fn save_session_chunk(
        &self,
        agent: AgentKind,
        id: &str,
        cwd: Option<&str>,
        title: Option<&str>,
        file: &SessionFile,
        reset: bool,
        buckets: &std::collections::HashMap<(String, String), crate::session_stats::UsageBucket>,
        comms: &[crate::comms::CommsEvent],
    ) -> anyhow::Result<()> {
        self.save_indexed_session_chunk(agent, id, cwd, title, file, reset, buckets, comms, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn save_indexed_session_chunk(
        &self,
        agent: AgentKind,
        id: &str,
        cwd: Option<&str>,
        title: Option<&str>,
        file: &SessionFile,
        reset: bool,
        buckets: &std::collections::HashMap<(String, String), crate::session_stats::UsageBucket>,
        comms: &[crate::comms::CommsEvent],
        history: Option<(&SessionPricing, SessionUpdate<'_>)>,
    ) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        if let Some((pricing, update)) = history {
            usage::record_session_chunk(&tx, agent, id, cwd, file, pricing, update)?;
        }
        usage::refresh_session_relation(&tx, agent, id, file)?;
        if reset {
            forget_session(&tx, agent, id)?;
        }
        // Da sessão de uma tarefa fica só o que ela trocou com outras sessões: o resto o log da tarefa já conta.
        let between: Vec<_> = comms.iter().filter(|e| !file.skipped || (file.parent.is_none() && e.between_sessions(agent))).collect();
        if !between.is_empty() {
            let next: i64 = tx.query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM comms_events WHERE agent = ?1 AND session = ?2",
                params![agent.as_str(), id],
                |r| r.get(0),
            )?;
            // O "sou filho de" vem do `.meta.json`, relido a cada mudança do transcript: uma vez só.
            let mut insert = tx.prepare_cached(
                "INSERT OR IGNORE INTO comms_events (agent, session, seq, kind, key, aux, at, data)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for (i, event) in between.into_iter().enumerate() {
                insert.execute(params![
                    agent.as_str(),
                    id,
                    next + i as i64,
                    event.kind(),
                    event.key(),
                    event.aux(),
                    event.at().map(|t| t.to_rfc3339()),
                    serde_json::to_string(event)?,
                ])?;
            }
        }
        if !file.skipped {
            let mut upsert = tx.prepare_cached(
                "INSERT INTO session_usage (agent, id, hour, model, input, output, cached, cache_write, cost, has_cost,
                                            messages, tool_calls, tool_errors, first_at, last_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 ON CONFLICT(agent, id, hour, model) DO UPDATE SET
                     input = input + excluded.input, output = output + excluded.output,
                     cached = cached + excluded.cached, cache_write = cache_write + excluded.cache_write,
                     cost = cost + excluded.cost, has_cost = has_cost OR excluded.has_cost,
                     messages = messages + excluded.messages, tool_calls = tool_calls + excluded.tool_calls,
                     tool_errors = tool_errors + excluded.tool_errors,
                     first_at = MIN(COALESCE(first_at, excluded.first_at), COALESCE(excluded.first_at, first_at)),
                     last_at = MAX(COALESCE(last_at, excluded.last_at), COALESCE(excluded.last_at, last_at))",
            )?;
            for ((hour, model), b) in buckets {
                upsert.execute(params![
                    agent.as_str(),
                    id,
                    hour,
                    model,
                    b.tokens.input as i64,
                    b.tokens.output as i64,
                    b.tokens.cached as i64,
                    b.tokens.cache_write as i64,
                    b.cost,
                    b.has_cost,
                    b.messages as i64,
                    b.tool_calls as i64,
                    b.tool_errors as i64,
                    b.first_at.map(|t| t.to_rfc3339()),
                    b.last_at.map(|t| t.to_rfc3339()),
                ])?;
            }
            let mut tools = tx.prepare_cached(
                "INSERT INTO session_tools (agent, id, hour, tool, calls) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(agent, id, hour, tool) DO UPDATE SET calls = calls + excluded.calls",
            )?;
            for ((hour, _), b) in buckets {
                for (tool, calls) in &b.tools {
                    tools.execute(params![agent.as_str(), id, hour, tool, *calls as i64])?;
                }
            }
        }
        tx.execute(
            "INSERT INTO session_files (agent, id, path, cwd, title, size, mtime, offset, state, skipped, parent, root)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(agent, id) DO UPDATE SET path = excluded.path, cwd = excluded.cwd, title = excluded.title,
                 size = excluded.size, mtime = excluded.mtime, offset = excluded.offset, state = excluded.state,
                 skipped = excluded.skipped, parent = excluded.parent, root = excluded.root",
            params![
                agent.as_str(),
                id,
                file.path,
                cwd,
                title,
                file.size as i64,
                file.mtime,
                file.offset as i64,
                serde_json::to_string(&file.state)?,
                file.skipped,
                file.parent,
                file.root,
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Ids de sessão das CLIs que pertencem a tarefas do av.
    /// Apaga do índice as sessões do Claude Code que não estão em nenhuma das `homes` (conta que
    /// saiu das Configurações): uso, ferramentas e comunicação delas deixam de contar.
    pub fn forget_claude_sessions_outside(&self, homes: &[std::path::PathBuf]) -> anyhow::Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let stale: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id, path FROM session_files WHERE agent = 'claude_code'")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.filter_map(|r| r.ok())
                .filter(|(_, path)| !homes.iter().any(|h| std::path::Path::new(path).starts_with(h)))
                .map(|(id, _)| id)
                .collect()
        };
        for id in &stale {
            forget_session(&tx, AgentKind::ClaudeCode, id)?;
            tx.execute("DELETE FROM session_files WHERE agent = 'claude_code' AND id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(stale.len())
    }

    pub fn task_session_ids(&self) -> anyhow::Result<std::collections::HashSet<String>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT DISTINCT json_extract(data, '$.session_id') FROM tasks WHERE json_extract(data, '$.session_id') IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Tarefa do av dona de cada sessão das CLIs: a própria sessão da tarefa (`Task.session_id`) e as
    /// descendentes dela no índice (pelo `parent` ou pela `root`). Se mais de uma tarefa usou a mesma
    /// sessão (continuações), fica a mais recente.
    pub fn session_task_ids(&self) -> anyhow::Result<std::collections::HashMap<String, String>> {
        let conn = self.read();
        let mut stmt = conn.prepare(SESSION_OWNERS)?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        // Em ordem de criação: a tarefa mais recente sobrescreve as anteriores.
        let mut owners = std::collections::HashMap::new();
        for row in rows {
            let (session, task) = row?;
            owners.insert(session, task);
        }
        Ok(owners)
    }

    /// Uso de cada sessão por modelo; `only` restringe a uma sessão. Na lista, o uso das filhas (e
    /// netas) soma na raiz; uma sessão filha pedida sozinha traz o próprio uso e o de todas as
    /// descendentes dela.
    pub fn session_stat_rows(&self, only: Option<(AgentKind, &str)>) -> anyhow::Result<Vec<SessionStatRow>> {
        let conn = self.read();
        // `?2` é o id pedido: a sessão e as descendentes (descendo pelo `parent`, que vale também quando
        // `?2` é uma filha) somam nele.
        let (tree, owner) = if only.is_some() {
            (
                "WITH RECURSIVE tree(id) AS (
                     SELECT ?2
                     UNION
                     SELECT c.id FROM session_files c JOIN tree ON c.agent = ?1 AND c.parent = tree.id
                 ) ",
                "?2",
            )
        } else {
            ("", "COALESCE(f.root, f.parent, u.id)")
        };
        let mut sql = format!(
            "{tree}SELECT u.agent, {owner}, u.model, SUM(u.input), SUM(u.output), SUM(u.cached), SUM(u.cache_write),
                    TOTAL(u.cost), MAX(u.has_cost), json_extract(f.state, '$.plan'),
                    SUM(u.messages), SUM(u.tool_calls), SUM(u.tool_errors), MIN(u.first_at), MAX(u.last_at)
             FROM session_usage u JOIN session_files f ON f.agent = u.agent AND f.id = u.id
             WHERE f.skipped = 0",
        );
        let mut args: Vec<Value> = Vec::new();
        if let Some((agent, id)) = only {
            sql.push_str(" AND u.agent = ?1 AND u.id IN (SELECT id FROM tree)");
            args.push(agent.as_str().to_owned().into());
            args.push(id.to_owned().into());
        }
        // O uso dos subagentes soma na sessão que os criou.
        sql.push_str(&format!(" GROUP BY u.agent, {owner}, u.model"));
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                [r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, i64>(5)?, r.get::<_, i64>(6)?],
                r.get::<_, f64>(7)?,
                r.get::<_, bool>(8)?,
                r.get::<_, Option<String>>(9)?,
                [r.get::<_, i64>(10)?, r.get::<_, i64>(11)?, r.get::<_, i64>(12)?],
                r.get::<_, Option<String>>(13)?,
                r.get::<_, Option<String>>(14)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (agent, id, model, [input, output, cached, cache_write], cost, has_cost, plan, [messages, calls, errors], first, last) = row?;
            let Some(agent) = agent_of(&agent) else { continue };
            out.push(SessionStatRow {
                agent,
                id,
                model,
                tokens: crate::model::TokenUsage { input: input as u64, output: output as u64, cached: cached as u64, cache_write: cache_write as u64 },
                cost,
                has_cost,
                plan,
                messages: messages as u64,
                tool_calls: calls as u64,
                tool_errors: errors as u64,
                first_at: utc(first),
                last_at: utc(last),
            });
        }
        Ok(out)
    }

    /// Sessões "quentes" do laço curto do indexador: as já indexadas (fora as de tarefas) com o arquivo
    /// mexido a partir de `since_mtime` e as filhas delas, com o tamanho e o horário gravados.
    pub fn hot_session_files(&self, since_mtime: i64) -> anyhow::Result<Vec<HotSessionFile>> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "WITH RECURSIVE hot(agent, id) AS (
                 SELECT agent, id FROM session_files WHERE mtime >= ?1
                 UNION
                 SELECT c.agent, c.id FROM session_files c JOIN hot ON c.agent = hot.agent AND c.parent = hot.id
             )
             SELECT f.agent, f.id, f.path, f.cwd, f.title, f.size, f.mtime, f.parent, f.root
             FROM hot JOIN session_files f ON f.agent = hot.agent AND f.id = hot.id
             WHERE f.skipped = 0 OR (f.agent = 'claude_code' AND f.parent IS NULL)",
        )?;
        let rows = stmt.query_map([since_mtime], |r| {
            Ok((
                (r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?),
                (r.get::<_, Option<String>>(4)?, r.get::<_, i64>(5)?, r.get::<_, i64>(6)?),
                (r.get::<_, Option<String>>(7)?, r.get::<_, Option<String>>(8)?),
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let ((agent, id, path, cwd), (title, size, mtime), (parent, root)) = row?;
            let Some(agent) = agent_of(&agent) else { continue };
            out.push(HotSessionFile { agent, id, path: path.into(), cwd, title, size: size as u64, mtime, parent, root });
        }
        Ok(out)
    }

    /// Sessões principais mexidas desde `since_mtime` (ou com uma filha mexida desde então), da mais
    /// recente para a mais antiga, cada uma com as filhas da mesma janela
    /// ([`crate::session_stats::ActiveSession::children`]). `last_event_at` é o mais recente entre a
    /// sessão e as filhas.
    pub fn recent_session_files(&self, since_mtime: i64) -> anyhow::Result<Vec<crate::session_stats::ActiveSession>> {
        use crate::session_stats::{ACTIVE_CHILDREN, ActiveChild, ActiveSession};
        const MODEL: &str = "(SELECT model FROM session_usage u
                      WHERE u.agent = f.agent AND u.id = f.id AND u.model <> '' AND u.model NOT LIKE '<%'
                      ORDER BY u.last_at DESC, u.hour DESC LIMIT 1)";
        const FIRST: &str = "(SELECT MIN(u.first_at) FROM session_usage u WHERE u.agent = f.agent AND u.id = f.id)";
        type Row = ((String, String, Option<String>, Option<String>), (i64, String, Option<String>, Option<String>), Option<String>);
        fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
            Ok(((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?), (r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?), r.get(8)?))
        }
        let conn = self.read();

        // As filhas da janela, agrupadas pela sessão principal (a raiz, ou a mãe quando é filha direta).
        let mut children: std::collections::HashMap<(String, String), Vec<ActiveChild>> = Default::default();
        let mut stmt = conn.prepare(&format!(
            "SELECT f.agent, f.id, f.cwd, f.title, f.mtime, f.path, {MODEL}, {FIRST}, COALESCE(f.root, f.parent)
             FROM session_files f
             WHERE f.skipped = 0 AND f.parent IS NOT NULL AND f.mtime >= ?1 ORDER BY f.mtime DESC"
        ))?;
        for found in stmt.query_map([since_mtime], row)? {
            let ((agent, id, cwd, title), (mtime, path, model, first), top) = found?;
            let (Some(top), Some(at)) = (top, DateTime::from_timestamp(mtime, 0)) else { continue };
            let list = children.entry((agent, top)).or_default();
            if list.len() < ACTIVE_CHILDREN {
                list.push(ActiveChild { id, title, last_event_at: at, model, started_at: utc(first), recent: Vec::new(), path: Some(path), cwd });
            }
        }

        let mut stmt = conn.prepare(&format!(
            "SELECT f.agent, f.id, f.cwd, f.title, f.mtime, f.path, {MODEL}, {FIRST}, NULL
             FROM session_files f
             WHERE f.skipped = 0 AND f.parent IS NULL
               AND (f.mtime >= ?1 OR (f.agent, f.id) IN (
                     SELECT c.agent, COALESCE(c.root, c.parent) FROM session_files c
                     WHERE c.skipped = 0 AND c.parent IS NOT NULL AND c.mtime >= ?1))"
        ))?;
        let mut out = Vec::new();
        for found in stmt.query_map([since_mtime], row)? {
            let ((agent_name, id, cwd, title), (mtime, path, model, first), _) = found?;
            let (Some(agent), Some(at)) = (agent_of(&agent_name), DateTime::from_timestamp(mtime, 0)) else { continue };
            let children = children.remove(&(agent_name, id.clone())).unwrap_or_default();
            let last_event_at = children.iter().map(|c| c.last_event_at).fold(at, DateTime::max);
            out.push(ActiveSession {
                desktop: None,
                agent,
                id,
                cwd,
                title,
                last_event_at,
                phase: None,
                background_subagents: None,
                model,
                started_at: utc(first),
                recent: Vec::new(),
                task_id: None,
                children,
                path: Some(path),
            });
        }
        out.sort_by_key(|s| std::cmp::Reverse(s.last_event_at));
        Ok(out)
    }

    /// Sessão indexada: arquivo, pasta, título, horário do arquivo (segundos) e pai. Serve para abrir as
    /// sessões filhas, que a lista de sessões não mostra.
    pub fn indexed_session(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<IndexedSession>> {
        let conn = self.read();
        Ok(conn
            .query_row(
                "SELECT path, cwd, title, mtime, parent FROM session_files WHERE agent = ?1 AND id = ?2",
                params![agent.as_str(), id],
                |r| Ok(IndexedSession { path: r.get(0)?, cwd: r.get(1)?, title: r.get(2)?, mtime: r.get(3)?, parent: r.get(4)? }),
            )
            .optional()?)
    }

    /// Última resposta do modelo na própria sessão. Vem do horário das linhas, e não do arquivo: o Claude Code
    /// grava no arquivo da mãe registros de controle (`data-flow-records`) a cada resposta de um subagent.
    pub fn session_answered_at(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<DateTime<Utc>>> {
        let sql = "SELECT MAX(last_at) FROM session_usage WHERE agent = ?1 AND id = ?2";
        Ok(utc(self.read().query_row(sql, params![agent.as_str(), id], |r| r.get(0))?))
    }

    /// Última gravação no arquivo de uma filha da sessão, de qualquer nível.
    pub fn session_children_written_at(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<DateTime<Utc>>> {
        let sql = "SELECT MAX(mtime) FROM session_files
                   WHERE agent = ?1 AND skipped = 0 AND parent IS NOT NULL AND COALESCE(root, parent) = ?2";
        let at: Option<i64> = self.read().query_row(sql, params![agent.as_str(), id], |r| r.get(0))?;
        Ok(at.and_then(|at| DateTime::from_timestamp(at, 0)))
    }

    /// Título e pasta de uma sessão indexada (para rotular os nós da árvore de comunicação).
    pub fn session_label(&self, agent: AgentKind, id: &str) -> anyhow::Result<Option<(Option<String>, Option<String>)>> {
        let conn = self.read();
        Ok(conn
            .query_row(
                "SELECT title, cwd FROM session_files WHERE agent = ?1 AND id = ?2",
                params![agent.as_str(), id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// Sessões com mensagens enviadas ou recebidas a partir de `since`, da mais recente à mais velha.
    pub fn comms_sessions_since(&self, since: DateTime<Utc>, limit: usize) -> anyhow::Result<Vec<(AgentKind, String)>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT agent, session FROM comms_events
             WHERE kind IN ('sent', 'received') AND at >= ?1
             GROUP BY agent, session ORDER BY MAX(at) DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![since.to_rfc3339(), limit as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (agent, session) = row?;
            if let Some(agent) = agent_of(&agent) {
                out.push((agent, session));
            }
        }
        Ok(out)
    }
}

/// Sessão no índice ([`Store::indexed_session`]).
#[derive(Debug, Clone, PartialEq)]
pub struct IndexedSession {
    pub path: String,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub mtime: i64,
    pub parent: Option<String>,
}

/// Arquivo de sessão já visto pelo indexador.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionFile {
    pub path: String,
    pub size: u64,
    pub mtime: i64,
    pub offset: u64,
    pub state: crate::session_stats::ParseState,
    /// Sessão de uma tarefa do av: já conta como tarefa.
    pub skipped: bool,
    /// Sessão filha (subagente): o id da sessão que a criou.
    pub parent: Option<String>,
    /// Sessão filha: o ancestral mais alto (a sessão da lista), onde o uso dela soma. `None` na raiz.
    pub root: Option<String>,
}

/// Sessão já indexada que o laço curto do indexador vigia ([`Store::hot_session_files`]).
#[derive(Debug, Clone, PartialEq)]
pub struct HotSessionFile {
    pub agent: AgentKind,
    pub id: String,
    pub path: std::path::PathBuf,
    pub cwd: Option<String>,
    pub title: Option<String>,
    /// Tamanho e horário do arquivo na última leitura.
    pub size: u64,
    pub mtime: i64,
    pub parent: Option<String>,
    pub root: Option<String>,
}

/// Uso de uma sessão num modelo (ainda sem preço).
#[derive(Debug, Clone, PartialEq)]
pub struct SessionStatRow {
    pub agent: AgentKind,
    pub id: String,
    pub model: String,
    pub tokens: crate::model::TokenUsage,
    pub cost: f64,
    pub has_cost: bool,
    pub plan: Option<String>,
    pub messages: u64,
    pub tool_calls: u64,
    pub tool_errors: u64,
    pub first_at: Option<DateTime<Utc>>,
    pub last_at: Option<DateTime<Utc>>,
}

/// Apaga o uso, as ferramentas e a comunicação indexados de uma sessão (a linha de `session_files` fica).
fn forget_session(conn: &Connection, agent: AgentKind, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM session_usage WHERE agent = ?1 AND id = ?2", params![agent.as_str(), id])?;
    conn.execute("DELETE FROM session_tools WHERE agent = ?1 AND id = ?2", params![agent.as_str(), id])?;
    conn.execute("DELETE FROM comms_events WHERE agent = ?1 AND session = ?2", params![agent.as_str(), id])?;
    Ok(())
}

/// Leitura dos eventos de comunicação para a resolução ([`crate::comms`]).
impl crate::comms::CommsSource for Store {
    fn session_events(&self, agent: AgentKind, session: &str) -> anyhow::Result<Vec<crate::comms::StoredEvent>> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "SELECT session, seq, data FROM comms_events WHERE agent = ?1 AND session = ?2 ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![agent.as_str(), session], comms_row)?;
        stored_events(agent, rows)
    }

    fn events_by_key(&self, agent: AgentKind, kind: &str, keys: &[String]) -> anyhow::Result<Vec<crate::comms::StoredEvent>> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "SELECT session, seq, data FROM comms_events
             WHERE agent = ?1 AND kind = ?2 AND key IN (SELECT value FROM json_each(?3))
             ORDER BY at, session, seq",
        )?;
        let rows = stmt.query_map(params![agent.as_str(), kind, serde_json::to_string(keys)?], comms_row)?;
        stored_events(agent, rows)
    }

    fn child_sessions(&self, agent: AgentKind, parent: &str) -> anyhow::Result<Vec<String>> {
        let conn = self.read();
        let mut stmt = conn.prepare_cached(
            "SELECT id FROM session_files WHERE agent = ?1 AND parent = ?2 AND skipped = 0 ORDER BY mtime",
        )?;
        let rows = stmt.query_map(params![agent.as_str(), parent], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

fn comms_row(r: &rusqlite::Row) -> rusqlite::Result<(String, i64, String)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
}

/// Eventos gravados; os que esta versão não entende (gravados por uma mais nova) ficam de fora.
fn stored_events(
    agent: AgentKind,
    rows: impl Iterator<Item = rusqlite::Result<(String, i64, String)>>,
) -> anyhow::Result<Vec<crate::comms::StoredEvent>> {
    let mut out = Vec::new();
    for row in rows {
        let (session, seq, data) = row?;
        if let Ok(event) = serde_json::from_str(&data) {
            out.push(crate::comms::StoredEvent { agent, session, seq, event });
        }
    }
    Ok(out)
}
