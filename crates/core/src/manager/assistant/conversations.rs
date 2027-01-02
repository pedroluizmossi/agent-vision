//! Consulta unificada do assistente. O UUID identifica tarefas e chats. Sessões locais
//! têm chave composta e só são abertas depois de localizar a sessão no projeto permitido.

use super::*;
use crate::manager::projects::project_of;
use crate::sessions::{ConversationKind, Session, SessionReader};
use std::collections::HashSet;

fn limit(args: &Value, default: usize, max: usize) -> Result<usize> {
    match args.get("limit") {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .filter(|n| *n > 0)
            .map(|n| n.min(max as u64) as usize)
            .ok_or_else(|| invalid("limit deve ser um inteiro positivo")),
    }
}

fn session_row(session: &Session, project: &Project) -> Value {
    json!({
        "type": "session",
        "id": format!("session:{}:{}", session.agent().as_str(), session.id()),
        "agent": session.agent().label(),
        "title": session.title().map(|t| assistant::clip(t, 160)),
        "project": project.name,
        "cwd": session.cwd,
        "updated_at_ms": session.updated_at_ms,
        "archived": session.archived,
    })
}

// Não devolver argumentos e saídas gigantes das ferramentas ou históricos sem limite.
fn history(row: &mut Value, events: impl DoubleEndedIterator<Item = Value>, n: usize) {
    row["has_more"] = json!(false);
    let mut recent = Vec::new();
    let mut remaining = 24_000;
    for mut event in events.rev() {
        if recent.len() == n || remaining == 0 {
            crate::cuts::note();
            row["has_more"] = json!(true);
            break;
        }
        let raw = event.to_string();
        if raw.len() > 4_000 {
            crate::cuts::note();
            event = json!({"type": event["type"], "ts": event["ts"], "truncated": true,
                           "preview": assistant::clip(&raw, 1_000)});
        }
        let size = if raw.len() > 4_000 {
            event.to_string().len()
        } else {
            raw.len()
        };
        if size > remaining {
            crate::cuts::note();
            row["has_more"] = json!(true);
            break;
        }
        remaining -= size;
        recent.push(event);
    }
    recent.reverse();
    row["events"] = Value::Array(recent);
}

struct Access<'a> {
    projects: &'a [Project],
    scope: Option<Uuid>,
}

impl Access<'_> {
    // Escolher primeiro o projeto mais específico evita incluir um projeto aninhado no pai.
    fn project(&self, cwd: &str) -> Option<&Project> {
        project_of(self.projects, cwd).filter(|p| self.scope.is_none_or(|id| p.id == id))
    }

    fn roots(&self) -> Vec<String> {
        self.projects
            .iter()
            .filter(|p| self.scope.is_none_or(|id| p.id == id))
            .map(|p| p.path.clone())
            .collect()
    }
}

impl Manager {
    pub(super) fn read_conversations(
        &self,
        caller: &Task,
        projects: &[Project],
        tool: &str,
        args: &Value,
    ) -> Result<Value> {
        for key in ["type", "project", "agent", "search", "status", "mode"] {
            if args.get(key).is_some_and(|v| !v.is_string()) {
                return Err(invalid(format!("{key} deve ser texto")));
            }
        }
        let scope = match assistant::reach_of(caller) {
            Some(Reach::All) => None,
            Some(Reach::Project(id)) => Some(id),
            None => return Err(invalid("conversa sem acesso")),
        };
        let requested = text(args, "project")
            .map(|s| self.assistant_project(projects, s).map(|p| p.id))
            .transpose()?;
        if scope.zip(requested).is_some_and(|(a, b)| a != b) {
            return Err(invalid("projeto fora do alcance da conversa"));
        }
        let scope = scope.or(requested);
        let access = Access { projects, scope };
        if tool == "conversation" {
            self.conversation_detail(&access, args)
        } else if args["waiting"].as_bool() == Some(true) {
            self.waiting_for_user(caller.id, &access, args)
        } else {
            self.conversation_list(&access, args)
        }
    }

    fn conversation_detail(&self, access: &Access, args: &Value) -> Result<Value> {
        let id = required(args, "id")?;
        let mode = text(args, "mode").unwrap_or("summary");
        if !matches!(mode, "summary" | "messages" | "full") {
            return Err(invalid("mode deve ser summary, messages ou full"));
        }
        let n = limit(args, 50, 100)?;
        let missing = || invalid("conversa não encontrada neste projeto");
        if let Some(key) = id.strip_prefix("session:") {
            let (agent, sid) = key.split_once(':').ok_or_else(missing)?;
            let agent = agent.parse::<AgentKind>().map_err(invalid)?;
            let reader = SessionReader::shared(self.session_homes_handle());
            let roots = access.roots();
            let list = reader.list(roots.clone());
            let session = list
                .sessions()
                .iter()
                .find(|s| s.agent() == agent && s.id() == sid)
                .ok_or_else(missing)?;
            let project = session
                .cwd
                .as_deref()
                .and_then(|cwd| access.project(cwd))
                .ok_or_else(missing)?;
            let mut row = session_row(session, project);
            if mode != "summary" {
                let mut events = reader
                    .conversation(roots, agent, sid)
                    .map_err(|_| invalid("não foi possível ler a sessão"))?
                    .ok_or_else(missing)?;
                self.origins_of_task_session(sid, &mut events)?;
                history(
                    &mut row,
                    events
                        .iter()
                        .filter(|e| {
                            mode == "full"
                                || matches!(
                                    e.kind(),
                                    ConversationKind::UserMessage { .. }
                                        | ConversationKind::Message { .. }
                                )
                        })
                        .map(|e| json!(e)),
                    n,
                );
            }
            return Ok(row);
        }
        let task = self.assistant_task(id)?;
        // A tarefa na worktree de outra é do projeto de onde a worktree saiu (`Task::origin`).
        let project = access.project(task.origin());
        if access.scope.is_some() && project.is_none() {
            return Err(missing());
        }
        let mut row = task_detail(&task, project);
        if mode != "summary" {
            let events = if mode == "messages" {
                self.inner.store.tail_messages(task.id, n + 1)?
            } else {
                self.tail_events(task.id, n + 1)?
            };
            history(&mut row, events.iter().map(|e| json!(e)), n);
        }
        Ok(row)
    }

    /// O que espera o usuário, do mesmo lugar que o Início lê: perguntas, permissões, falhas sem reenvio e trabalhos para revisar.
    fn waiting_for_user(&self, caller: Uuid, access: &Access, args: &Value) -> Result<Value> {
        let waits = |t: &crate::TaskSummary| {
            t.asking || t.waiting.is_some() || matches!(t.status, TaskStatus::Failed | TaskStatus::Review) || t.questions.iter().any(|q| q.is_open())
        };
        let n = limit(args, 20, MAX_TASKS)?;
        let inside = |cwd: &str| {
            let origin = self.origin_dir(cwd).ok().flatten();
            access.project(origin.as_deref().unwrap_or(cwd)).is_some()
        };
        let mut found = self.dashboard_tasks()?.into_iter().filter(|t| t.id != caller && waits(t)).filter(|t| access.scope.is_none() || inside(&t.cwd));
        let ids: Vec<Uuid> = found.by_ref().take(n).map(|t| t.id).collect();
        if found.next().is_some() {
            crate::cuts::note();
        }
        let mut rows = Vec::with_capacity(ids.len());
        for id in ids {
            let task = self.get_task(id)?;
            rows.push(task_row(&task, access.project(task.origin())));
        }
        Ok(rows.into())
    }

    fn conversation_list(&self, access: &Access, args: &Value) -> Result<Value> {
        let kind = text(args, "type").unwrap_or("all");
        let chat = match kind {
            "task" => Some(false),
            "chat" => Some(true),
            "all" | "session" => None,
            _ => return Err(invalid("type deve ser all, task, chat ou session")),
        };
        let n = limit(args, 20, MAX_TASKS)?;
        let agent = text(args, "agent")
            .map(str::parse::<AgentKind>)
            .transpose()
            .map_err(invalid)?;
        let status = text(args, "status")
            .map(str::parse::<TaskStatus>)
            .transpose()
            .map_err(invalid)?;
        let active = match args.get("active") {
            Some(v) => v
                .as_bool()
                .ok_or_else(|| invalid("active deve ser booleano"))?,
            None => false,
        };
        let search = text(args, "search");
        let mut rows = Vec::new();
        let mut listed = HashSet::new();
        if kind != "session" {
            let filter = TaskFilter {
                project: access.scope.map(ProjectScope::Project),
                agent,
                status,
                active,
                chat,
                ..Default::default()
            };
            let tasks = if let Some(q) = search {
                self.inner
                    .store
                    .search_in(q, n, &self.store_filter(&filter)?, &Default::default())?
                    .into_iter()
                    .map(|hit| hit.task)
                    .collect()
            } else {
                self.list_tasks(n, None, &filter)?
            };
            for task in tasks {
                let project = access.project(task.origin());
                if access.scope.is_none() || project.is_some() {
                    listed.insert(task.id.to_string());
                    rows.push((task.created_at.timestamp_millis(), task_row(&task, project)));
                }
            }
        }
        if matches!(kind, "session" | "all") && status.is_none() && !access.projects.is_empty() {
            let reader = SessionReader::shared(self.session_homes_handle());
            let roots = access.roots();
            let owners = if kind == "all" {
                self.session_task_ids()?
            } else {
                Default::default()
            };
            let live = if active {
                self.active_sessions(5)?
                    .into_iter()
                    .map(|s| (s.agent, s.id))
                    .collect::<HashSet<_>>()
            } else {
                HashSet::new()
            };
            // Se só o histórico da CLI casou com a busca, mantenha a sessão como resultado.
            let include = |s: &Session| {
                agent.is_none_or(|a| a == s.agent())
                    && !owners
                        .get(s.id())
                        .is_some_and(|owner| listed.contains(owner))
                    && (!active || live.contains(&(s.agent(), s.id().to_owned())))
                    && s.cwd
                        .as_deref()
                        .and_then(|cwd| access.project(cwd))
                        .is_some()
            };
            let sessions: Vec<_> = if let Some(q) = search {
                reader
                    .search_matching(roots, q, n, include)
                    .into_iter()
                    .map(|h| h.session)
                    .collect()
            } else {
                reader
                    .list(roots)
                    .sessions
                    .into_iter()
                    .filter(include)
                    .take(n)
                    .collect()
            };
            for s in sessions {
                if let Some(project) = s.cwd.as_deref().and_then(|cwd| access.project(cwd)) {
                    rows.push((s.updated_at_ms as i64, session_row(&s, project)));
                }
            }
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        Ok(Value::Array(
            rows.into_iter().take(n).map(|(_, row)| row).collect(),
        ))
    }
}
