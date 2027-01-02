//! Tarefas: gravação (sempre por [`upsert_task`]), leitura, listas e contagens.

use chrono::{DateTime, Utc};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use uuid::Uuid;

use crate::model::{LabelCount, Task, TaskCounts, TaskStatus};
use super::changes::{self, record_change};
use super::{Store, StoreFilter, TurnUsage, UNSETTLED, assistant, deliveries, json_row, json_rows, notes, usage, watches};

/// Campos da tarefa que só o usuário muda ([`Store::update_task`]); quem grava o andamento
/// ([`Store::save_task_state`]) mantém os que estão no banco.
#[derive(Default, serde::Deserialize)]
struct UserFields {
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    chat: bool,
    #[serde(default)]
    meta: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    queue: Vec<crate::model::QueuedMessage>,
    /// Do agent, e não do usuário, mas gravadas por fora do turno como a fila.
    #[serde(default)]
    questions: Vec<crate::questions::AgentQuestion>,
    #[serde(default)]
    suggestions: Vec<crate::suggestions::TaskSuggestion>,
    #[serde(default)]
    wrap_up: Option<crate::suggestions::WrapUp>,
    #[serde(default)]
    panel_answers: Vec<crate::panels::PanelAnswer>,
    /// Do daemon e do usuário, por fora do turno.
    #[serde(default)]
    links: Vec<crate::conversation_links::ConversationLink>,
    #[serde(default)]
    source: Option<crate::model::WorkItemRef>,
    #[serde(default)]
    related: Vec<crate::model::WorkItemRef>,
    #[serde(default)]
    commented_at: Option<DateTime<Utc>>,
    #[serde(default)]
    dismissed_plan: Option<String>,
    /// Não é escrita pelo usuário, mas também só muda fora da cópia de quem roda a tarefa.
    #[serde(default)]
    asked_by_user: bool,
    /// Marcada e desmarcada por fora do turno enquanto só o segundo plano roda.
    #[serde(default)]
    limit_resume: Option<crate::model::LimitResume>,
    #[serde(default)]
    closed_at: Option<DateTime<Utc>>,
    /// O estado gravado: não é do usuário, só diz se a tarefa voltou a trabalhar.
    #[serde(default)]
    status: Option<TaskStatus>,
}

/// Bancos de antes do estado `review`: a concluída com a worktree aberta passa para ele, na coluna e no
/// JSON, menos a que não tem o que revisar (`TaskWorktree::unchanged`). Não passa por [`upsert_task`] porque nada aconteceu com a tarefa: o feed não ganha linha.
pub(super) fn migrate_review(conn: &Connection) -> anyhow::Result<()> {
    conn.execute(
        "UPDATE tasks SET status = 'review', data = json_set(data, '$.status', 'review')
         WHERE status = 'completed' AND json_extract(data, '$.worktree.state') = 'active'
             AND json_extract(data, '$.worktree.unchanged') IS NULL",
        [],
    )?;
    Ok(())
}

/// Põe em `task` o que está gravado dos campos do usuário.
pub(super) fn keep_user_fields(conn: &Connection, task: &mut Task) -> anyhow::Result<()> {
    let stored: Option<String> = conn
        .query_row("SELECT data FROM tasks WHERE id = ?1", [task.id.to_string()], |r| r.get(0))
        .optional()?;
    if let Some(user) = stored.and_then(|data| serde_json::from_str::<UserFields>(&data).ok()) {
        task.pinned = user.pinned;
        task.notes = user.notes;
        task.labels = user.labels;
        task.spec.chat = user.chat;
        task.meta = user.meta;
        task.title = user.title;
        task.queue = user.queue;
        task.questions = user.questions;
        task.suggestions = user.suggestions;
        task.wrap_up = user.wrap_up;
        task.panel_answers = user.panel_answers;
        task.links = user.links;
        task.spec.source = user.source;
        task.spec.related = user.related;
        task.commented_at = user.commented_at;
        task.dismissed_plan = user.dismissed_plan;
        task.asked_by_user = user.asked_by_user;
        let before = user.status.unwrap_or(task.status);
        // Com a resposta já falha e só o segundo plano de pé, a volta é marcada e desmarcada por fora.
        if before == TaskStatus::Running && task.status == TaskStatus::Running && task.waiting == Some(crate::model::WaitReason::Background) {
            task.limit_resume = user.limit_resume;
        }
        task.closed_at = user.closed_at.filter(|_| Task::keeps_closed(before, task.status));
    }
    Ok(())
}

/// As perguntas abertas que a tarefa gravada ainda não tem.
fn new_questions(conn: &Connection, task: &Task) -> anyhow::Result<Vec<u32>> {
    let mut open: Vec<u32> = task.questions.iter().filter(|q| q.is_open()).map(|q| q.number).collect();
    if open.is_empty() {
        return Ok(open);
    }
    // O número só cresce, e a mais nova fica no fim da lista.
    let last: Option<u32> = conn
        .query_row("SELECT json_extract(data, '$.questions[#-1].number') FROM tasks WHERE id = ?1", [task.id.to_string()], |r| r.get(0))
        .optional()?
        .flatten();
    open.retain(|number| last.is_none_or(|last| *number > last));
    Ok(open)
}

/// O único lugar que grava uma tarefa. Sempre dentro de uma transação de quem chama: lê o estado
/// anterior e, se a tarefa nasceu ou mudou de estado, grava a linha do feed `task_changes` junto,
/// então o feed nunca perde nem inventa uma mudança.
///
/// Não há linha própria para o fim de um turno: continuar uma tarefa parada sempre a leva por
/// `queued`/`running` (`send_message` → `start`), e a volta a um estado final já aparece como
/// mudança de estado. O cliente que precisar do número do turno lê `turns` na tarefa.
pub(super) fn upsert_task(conn: &Connection, task: &Task) -> anyhow::Result<()> {
    use crate::model::TaskChangeKind;
    let previous: Option<String> = conn
        .query_row("SELECT status FROM tasks WHERE id = ?1", [task.id.to_string()], |r| r.get(0))
        .optional()?;
    let asked = new_questions(conn, task)?;
    conn.execute(
        "INSERT INTO tasks (id, status, created_at, data) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET status = excluded.status, data = excluded.data",
        params![
            task.id.to_string(),
            task.status.as_str(),
            task.created_at.to_rfc3339(),
            serde_json::to_string(task)?
        ],
    )?;
    match previous {
        None => record_change(conn, task.id, TaskChangeKind::Created, None, Some(task.status))?,
        Some(before) if before != task.status.as_str() => {
            record_change(conn, task.id, TaskChangeKind::Status, before.parse().ok(), Some(task.status))?
        }
        Some(_) => {}
    }
    for number in asked {
        changes::record_wait(conn, task.id, crate::model::TaskWaitKind::Question, number.to_string())?;
    }
    deliveries::task_saved(conn, task)?;
    watches::task_saved(conn, task)?;
    usage::task_saved(conn, task)?;
    super::remote_inbox::touch(conn, task.id)
}

impl Store {
    /// Grava a tarefa como veio, por cima do que houver. Só para tarefa nova ou sem ninguém mais
    /// mexendo nela (subida do daemon, testes); com a tarefa viva, use [`Store::save_task_state`].
    pub fn save_task(&self, task: &Task) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        upsert_task(&tx, task)?;
        tx.commit()?;
        Ok(())
    }

    /// Grava o andamento da tarefa (o que o daemon sabe: estado, custo, sessão, worktree) e mantém
    /// o que é do usuário (`pinned`, `notes`, `labels`, `meta` e a marca `chat`) como está no banco,
    /// devolvendo esses campos em `task`. Ler e gravar acontecem na mesma transação, então uma
    /// anotação feita enquanto a tarefa roda nunca se perde.
    pub fn save_task_state(&self, task: &mut Task) -> anyhow::Result<()> {
        self.save_task_with_turn(task, 0, &[])
    }

    /// Grava a conta do turno com o andamento correspondente, ou não grava nenhum dos dois.
    /// A posição identifica as parcelas mesmo quando já foram gravadas como parciais.
    pub(crate) fn save_task_with_turn(&self, task: &mut Task, first_part: usize, usage: &[TurnUsage]) -> anyhow::Result<()> {
        self.save_task_usage_state(task, first_part, usage, false)
    }

    pub(crate) fn save_new_task_session(&self, task: &mut Task) -> anyhow::Result<()> {
        self.save_task_usage_state(task, 0, &[], true)
    }

    fn save_task_usage_state(&self, task: &mut Task, first_part: usize, usage: &[TurnUsage], new_session: bool) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        keep_user_fields(&tx, task)?;
        upsert_task(&tx, task)?;
        if new_session {
            usage::claim_session(&tx, task, true)?;
        }
        if !usage.is_empty() {
            usage::record_turn(&tx, task, first_part, usage)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Lê a tarefa, aplica `change` e grava, tudo na mesma transação: o resto da tarefa (estado,
    /// custo...) é sempre o que está no banco, nunca uma cópia lida antes. `change` devolve `false`
    /// para não gravar. `None` se a tarefa não existe; o `bool` diz se gravou.
    pub fn update_task(&self, id: Uuid, change: impl FnOnce(&mut Task) -> bool) -> anyhow::Result<Option<(Task, bool)>> {
        self.update_task_for(id, None, change)
    }

    /// [`Store::update_task`], com a ação de um central que a mudança cumpre, gravada junto.
    pub(crate) fn update_task_for(
        &self,
        id: Uuid,
        action: Option<&super::remote_inbox::InboxAction>,
        change: impl FnOnce(&mut Task) -> bool,
    ) -> anyhow::Result<Option<(Task, bool)>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let stored: Option<String> = tx
            .query_row("SELECT data FROM tasks WHERE id = ?1", [id.to_string()], |r| r.get(0))
            .optional()?;
        let Some(data) = stored else { return Ok(None) };
        let mut task: Task = serde_json::from_str(&data)?;
        let changed = change(&mut task);
        if changed {
            upsert_task(&tx, &task)?;
            if let Some(action) = action {
                super::remote_inbox::record_action(&tx, action, task.turns)?;
            }
            tx.commit()?;
        }
        Ok(Some((task, changed)))
    }

    pub fn get_task(&self, id: Uuid) -> anyhow::Result<Option<Task>> {
        json_row(&self.read(), "SELECT data FROM tasks WHERE id = ?1", [id.to_string()])
    }

    /// Conta os IDs que começam pelo prefixo, com a mesma visibilidade da lista padrão.
    pub(crate) fn task_prefix_matches(&self, prefix: &str) -> anyhow::Result<(Option<Uuid>, i64)> {
        let prefix = prefix.to_ascii_lowercase();
        if !prefix.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return Ok((None, 0));
        }
        // Os IDs canônicos só contêm caracteres ASCII abaixo de DEL. O intervalo usa o índice do ID.
        let mut sql = String::from("SELECT MIN(id), COUNT(*) FROM tasks WHERE id >= ? AND id < ?");
        let mut args: Vec<Value> = vec![prefix.clone().into(), format!("{prefix}\x7f").into()];
        StoreFilter { chat: Some(false), ..Default::default() }.push_where(&mut sql, &mut args, true);
        let (id, count): (Option<String>, i64) = self.read().query_row(&sql, params_from_iter(args), |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        Ok((id.map(|id| id.parse()).transpose()?, count))
    }

    /// As execuções dos bots para a lista: as `recent` mais novas de cada bot (`meta` `bot.id`), das mais novas às mais
    /// antigas, numa consulta só, e quantas de cada um não assentaram, em outra. A expressão é a do índice `tasks_bot`.
    pub fn bot_overview(
        &self,
        recent: usize,
    ) -> anyhow::Result<std::collections::HashMap<Uuid, (u32, Vec<Task>)>> {
        const BOT: &str = "json_extract(data, '$.meta.\"bot.id\"')";
        let conn = self.read();
        let mut out: std::collections::HashMap<Uuid, (u32, Vec<Task>)> = std::collections::HashMap::new();
        let sql = format!(
            "SELECT bot, data FROM (
                 SELECT {BOT} AS bot, data,
                        ROW_NUMBER() OVER (PARTITION BY {BOT} ORDER BY created_at DESC, id DESC) AS n
                 FROM tasks WHERE {BOT} IS NOT NULL
             ) WHERE n <= ?1 ORDER BY bot, n"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([recent as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (bot, data) = row?;
            // `meta` de fora com um id que não é de bot fica de fora.
            let Ok(bot) = bot.parse::<Uuid>() else { continue };
            out.entry(bot).or_default().1.push(serde_json::from_str(&data)?);
        }
        let sql = format!("SELECT {BOT}, COUNT(*) FROM tasks WHERE {BOT} IS NOT NULL AND status IN {UNSETTLED} GROUP BY 1");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (bot, count) = row?;
            let Ok(bot) = bot.parse::<Uuid>() else { continue };
            out.entry(bot).or_default().0 = u32::try_from(count).unwrap_or(u32::MAX);
        }
        Ok(out)
    }

    /// Recorte do Início independente do cursor do histórico, com os chats do usuário e o que eles delegam (o bot
    /// de ajuda e o assistente do planejamento ficam nas telas deles). Uma única leitura para
    /// que uma tarefa que acabou não suma entre a consulta de ativas e a de recentes.
    pub fn dashboard_tasks(&self) -> anyhow::Result<Vec<crate::TaskSummary>> {
        let sql = Self::dashboard_sql();
        let mut rows: Vec<crate::TaskSummary> = json_rows(&self.read(), &sql, [])?;
        for row in &mut rows {
            row.meta.retain(|key, _| key == "bot.id");
            if !row.asking && row.status != TaskStatus::Failed {
                row.summary = None;
            }
        }
        Ok(rows)
    }

    /// Há um reenvio desta tarefa.
    pub fn was_retried(&self, id: Uuid) -> anyhow::Result<bool> {
        let sql = "SELECT EXISTS(SELECT 1 FROM tasks WHERE json_extract(data, '$.retry_of') = ?1)";
        Ok(self.read().query_row(sql, [id.to_string()], |row| row.get(0))?)
    }

    pub(super) fn dashboard_sql() -> String {
        format!(
            "WITH recentes AS (
                SELECT id FROM tasks WHERE status = 'completed'
                  AND ifnull(json_extract(data, '$.asking'), 0) = 0
                  AND ifnull(json_extract(data, '$.chat_kind'), 'panel') = 'panel'
                ORDER BY coalesce(json_extract(data, '$.finished_at'), created_at) DESC, id DESC LIMIT 5
             ), pendentes AS (
                SELECT id FROM tasks WHERE status IN {UNSETTLED} OR status = 'review'
                UNION ALL SELECT id FROM tasks WHERE json_extract(data, '$.asking') = 1
                UNION ALL SELECT id FROM tasks WHERE status = 'failed'
                  AND id NOT IN (SELECT json_extract(data, '$.retry_of') FROM tasks
                      WHERE json_extract(data, '$.retry_of') IS NOT NULL)
             )
             SELECT data FROM tasks WHERE id IN (SELECT id FROM pendentes UNION ALL SELECT id FROM recentes)
               AND ifnull(json_extract(data, '$.chat_kind'), 'panel') = 'panel'
             ORDER BY created_at DESC, id DESC"
        )
    }

    /// Mais recentes primeiro. Com `before`, só as criadas antes dessa tarefa.
    pub fn list_tasks(
        &self,
        limit: usize,
        before: Option<&Task>,
        filter: &StoreFilter,
    ) -> anyhow::Result<Vec<Task>> {
        let conn = self.read();
        let (created, id) = match before {
            Some(t) => (t.created_at.to_rfc3339(), t.id.to_string()),
            // Maior que qualquer data RFC 3339.
            None => ("~".to_owned(), String::new()),
        };
        let mut sql = String::from("SELECT data FROM tasks WHERE (created_at, id) < (?, ?)");
        let mut args: Vec<Value> = vec![created.into(), id.into()];
        filter.push_where(&mut sql, &mut args, true);
        sql.push_str(" ORDER BY created_at DESC, id DESC LIMIT ?");
        args.push((limit as i64).into());
        json_rows(&conn, &sql, params_from_iter(args))
    }

    /// Tarefas cuja worktree foi mesclada com um destes commits.
    pub fn tasks_by_merge_commit(&self, commits: &[String]) -> anyhow::Result<Vec<Task>> {
        if commits.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; commits.len()].join(",");
        json_rows(
            &self.read(),
            &format!("SELECT data FROM tasks WHERE json_extract(data, '$.worktree.commit') IN ({marks})"),
            params_from_iter(commits.iter()),
        )
    }

    pub fn task_counts(&self, filter: &StoreFilter) -> anyhow::Result<TaskCounts> {
        let conn = self.read();
        let mut sql = String::from("SELECT status, COUNT(*) FROM tasks WHERE 1");
        let mut args = Vec::new();
        filter.push_where(&mut sql, &mut args, false);
        sql.push_str(" GROUP BY status");
        let mut stmt = conn.prepare(&sql)?;
        let mut counts = TaskCounts::default();
        let rows = stmt.query_map(params_from_iter(args), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (status, n) = row?;
            let n = n as u64;
            match status.parse::<TaskStatus>() {
                Ok(TaskStatus::Queued) => counts.queued = n,
                Ok(TaskStatus::Running) => counts.running = n,
                Ok(TaskStatus::Waiting) => counts.waiting = n,
                Ok(TaskStatus::Blocked) => counts.blocked = n,
                Ok(TaskStatus::Review) => counts.review = n,
                Ok(TaskStatus::Completed) => counts.completed = n,
                Ok(TaskStatus::Failed) => counts.failed = n,
                Ok(TaskStatus::Cancelled) => counts.cancelled = n,
                Err(_) => {}
            }
        }
        Ok(counts)
    }

    /// Etiquetas em uso e quantas tarefas têm cada uma, das mais usadas às menos usadas.
    pub fn labels(&self) -> anyhow::Result<Vec<LabelCount>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT l.value, COUNT(*) FROM tasks, json_each(ifnull(json_extract(tasks.data, '$.labels'), '[]')) AS l
             GROUP BY l.value ORDER BY COUNT(*) DESC, l.value",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(LabelCount { label: r.get(0)?, count: r.get::<_, i64>(1)? as u64 })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Tarefas do usuário (sem pai) encerradas antes de `before`. As que aguardam revisão só
    /// entram com `include_review`.
    pub fn prune_candidates(&self, before: DateTime<Utc>, include_review: bool) -> anyhow::Result<Vec<Task>> {
        let review = if include_review { ", 'review'" } else { "" };
        json_rows(
            &self.read(),
            &format!(
                "SELECT data FROM tasks
                 WHERE status IN ('completed', 'failed', 'cancelled'{review})
                   AND json_extract(data, '$.parent_id') IS NULL
                   AND julianday(ifnull(json_extract(data, '$.finished_at'), created_at)) < julianday(?1)
                 ORDER BY created_at"
            ),
            [before.to_rfc3339()],
        )
    }

    /// Apaga a tarefa e seus eventos. Retorna `false` se ela não existia.
    pub fn delete_task(&self, id: Uuid) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM events WHERE task_id = ?1", [id.to_string()])?;
        deliveries::task_deleted(&tx, id)?;
        notes::task_deleted(&tx, id)?;
        watches::task_deleted(&tx, id)?;
        assistant::task_deleted(&tx, id)?;
        super::history::task_deleted(&tx, id)?;
        super::remote_inbox::task_deleted(&tx, id)?;
        let previous: Option<String> = tx
            .query_row("DELETE FROM tasks WHERE id = ?1 RETURNING status", [id.to_string()], |r| r.get(0))
            .optional()?;
        if let Some(status) = &previous {
            record_change(&tx, id, crate::model::TaskChangeKind::Deleted, status.parse().ok(), None)?;
        }
        tx.commit()?;
        Ok(previous.is_some())
    }

    /// As tarefas delegadas pelos terminais do projeto, da mais antiga à mais nova.
    pub fn terminal_tasks(&self, project: &str) -> anyhow::Result<Vec<Task>> {
        // A mesma expressão do índice `tasks_terminal`.
        json_rows(&self.read(), "SELECT data FROM tasks WHERE json_extract(data, '$.terminal.project') = ?1 ORDER BY rowid", [project])
    }

    /// A tarefa enviada com este `client_ref`, se houver.
    pub fn task_by_client_ref(&self, client_ref: &str) -> anyhow::Result<Option<Task>> {
        // A mesma expressão do índice `tasks_client_ref`.
        json_row(&self.read(), "SELECT data FROM tasks WHERE json_extract(data, '$.client_ref') = ?1", [client_ref])
    }

    /// A raiz e todas as tarefas delegadas a partir dela, das mais antigas para as mais novas.
    pub fn tree(&self, root: Uuid) -> anyhow::Result<Vec<Task>> {
        json_rows(
            &self.read(),
            "SELECT data FROM tasks WHERE id = ?1 OR json_extract(data, '$.root_id') = ?1
             ORDER BY created_at, id",
            [root.to_string()],
        )
    }

    /// Se alguma revisão da tarefa (`TaskSpec::review_of`) ainda está na fila ou rodando, dentro da worktree dela.
    pub fn has_open_review_of(&self, target: Uuid) -> anyhow::Result<bool> {
        // O filtro pelo estado vem antes: poucas tarefas estão na fila ou rodando.
        Ok(self.read().query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks WHERE status IN ('queued', 'running')
                 AND json_extract(data, '$.review_of') = ?1)",
            [target.to_string()],
            |r| r.get::<_, bool>(0),
        )?)
    }

    pub fn tasks_with_status(&self, status: TaskStatus) -> anyhow::Result<Vec<Task>> {
        json_rows(&self.read(), "SELECT data FROM tasks WHERE status = ?1", [status.as_str()])
    }

    /// Os laudos pedidos ao Coveiro (`manager/triage.rs`), do mais antigo ao mais novo.
    pub(crate) fn triage_opinions(&self) -> anyhow::Result<Vec<Task>> {
        json_rows(&self.read(), "SELECT data FROM tasks WHERE json_extract(data, '$.meta.\"triage.of\"') IS NOT NULL ORDER BY created_at", [])
    }

    /// As conversas paradas no limite do plano com a volta marcada (ADR 0106).
    pub(crate) fn tasks_with_limit_resume(&self) -> anyhow::Result<Vec<Task>> {
        json_rows(&self.read(), "SELECT data FROM tasks WHERE status IN ('failed', 'running') AND json_extract(data, '$.limit_resume') IS NOT NULL", [])
    }

    /// Tarefas com a worktree encerrada cuja pasta ou branch ainda não saiu.
    pub fn tasks_with_pending_cleanup(&self) -> anyhow::Result<Vec<Task>> {
        json_rows(
            &self.read(),
            "SELECT data FROM tasks WHERE json_extract(data, '$.worktree.cleanup_pending') = 1 ORDER BY created_at",
            [],
        )
    }

    /// Tarefas cuja worktree ainda existe, das mais antigas às mais novas.
    pub fn tasks_with_open_worktree(&self) -> anyhow::Result<Vec<Task>> {
        json_rows(
            &self.read(),
            "SELECT data FROM tasks WHERE json_extract(data, '$.worktree.state') = 'active' ORDER BY created_at",
            [],
        )
    }

    /// As tarefas com vínculos e atividade desde `since`, das mais novas às mais antigas.
    pub(crate) fn tasks_with_links(&self, since: DateTime<Utc>) -> anyhow::Result<Vec<Task>> {
        let tasks: Vec<Task> = json_rows(
            &self.read(),
            "SELECT data FROM tasks WHERE json_extract(data, '$.links') IS NOT NULL ORDER BY created_at DESC",
            [],
        )?;
        Ok(tasks.into_iter().filter(|t| t.active_since(since)).collect())
    }

    /// As tarefas com atividade desde `since` cujo pull request foi mesclado antes de os checks terminarem.
    pub(crate) fn tasks_merged_with_running_checks(&self, since: DateTime<Utc>) -> anyhow::Result<Vec<Task>> {
        let tasks: Vec<Task> = json_rows(
            &self.read(),
            "SELECT data FROM tasks WHERE json_extract(data, '$.pull.state') = 'merged' AND json_extract(data, '$.pull.checks.pending') > 0
             ORDER BY created_at DESC",
            [],
        )?;
        Ok(tasks.into_iter().filter(|t| t.active_since(since)).collect())
    }
}
