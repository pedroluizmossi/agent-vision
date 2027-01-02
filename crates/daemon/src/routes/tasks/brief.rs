//! `GET /api/tasks/{id}/brief`: a tarefa em poucas linhas, para quem avisa alguém dela (o plugin de webhook, um bot de chat).
//! Só texto: o painel que o agent montou na resposta vira texto simples, e o nome do agent vem pronto. `waits` é o que ela ainda espera do
//! usuário (`av_core::manager::waits`), sem o comando nem os argumentos.

use av_core::{Manager, ManagerError, Task};
use axum::extract::{Path, State};
use axum::response::Response;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::AppState;
use crate::routes::{blocking, respond};

/// Caracteres do título, quando ele sai do pedido.
const TITLE_CHARS: usize = 80;

pub(super) async fn get(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| brief(m, &m.get_task(id)?)).await)
}

fn brief(manager: &Manager, task: &Task) -> Result<Value, ManagerError> {
    let cwd = task.spec.cwd.as_str();
    let role = task.spec.role.clone().filter(|r| !r.is_empty());
    let title = role.unwrap_or_else(|| task.spec.shown_prompt().lines().next().unwrap_or("").chars().take(TITLE_CHARS).collect());
    // Todos os que contêm a pasta, e não só o mais próximo: um filtro pelo projeto de fora vale para o que está dentro dele.
    let projects: Vec<Uuid> = manager.projects()?.into_iter().filter(|p| av_core::paths::is_within(cwd, &p.path)).map(|p| p.id).collect();
    Ok(json!({
        "id": task.id,
        "agent": task.spec.agent,
        "agent_label": task.spec.agent.label(),
        "title": title,
        "role": task.spec.role,
        "prompt": task.spec.shown_prompt(),
        "cwd": cwd,
        "projects": projects,
        "labels": task.labels,
        "parent_id": task.parent_id,
        "status": task.status,
        "failure": task.failure,
        "cost_usd": task.cost_usd,
        "summary": task.summary.as_deref().map(av_core::panels::to_text),
        "branch": task.worktree.as_ref().map(|w| w.branch.clone()),
        "waits": manager.user_waits(task)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_resumo_traz_o_texto_do_painel_e_todos_os_projetos_da_pasta() {
        let dir = tempfile::tempdir().unwrap();
        let root = av_core::paths::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(root.join("api")).unwrap();
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), Default::default()).unwrap();
        let add = |path: std::path::PathBuf| manager.add_project(path.to_str().unwrap(), None).unwrap();
        let (outer, inner) = (add(root.clone()), add(root.join("api")));
        let task: Task = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "corrigir o login\nmais", "cwd": inner.path, "status": "failed",
            "created_at": "2026-11-24T00:00:00Z", "started_at": null, "finished_at": null, "exit_code": null, "session_id": null,
            "cost_usd": 0.5, "summary": "feito", "retry_of": null, "failure": "rate_limit",
        })).unwrap();
        let found = brief(&manager, &task).unwrap();
        assert_eq!((&found["title"], &found["agent_label"], &found["failure"]), (&json!("corrigir o login"), &json!("Codex"), &json!("rate_limit")));
        let mut projects = [outer.id, inner.id].map(|id| json!(id));
        let mut listed = found["projects"].as_array().unwrap().clone();
        projects.sort_by_key(Value::to_string);
        listed.sort_by_key(Value::to_string);
        assert_eq!(listed, projects);
    }
}
