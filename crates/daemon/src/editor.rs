//! Abre a pasta de uma tarefa (a worktree, se houver) ou de um projeto no editor do usuário
//! (`AV_EDITOR`, padrão `code`). Só aceita pastas que o daemon conhece, nunca um caminho livre.

use std::path::PathBuf;
use std::process::Stdio;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::routes::{error, manager_error};

pub const DEFAULT_EDITOR: &str = "code";

/// `AV_EDITOR` dividido em programa e argumentos (ex.: `zed`, `code -n`, `idea`).
pub fn editor_command(value: Option<String>) -> Vec<String> {
    let parts: Vec<String> = value
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if parts.is_empty() { vec![DEFAULT_EDITOR.to_owned()] } else { parts }
}

fn open(command: &[String], dir: PathBuf) -> Response {
    if !dir.is_dir() {
        return error(StatusCode::NOT_FOUND, &format!("a pasta não existe mais: {}", dir.display()));
    }
    let Some(program) = which::which(&command[0]).ok() else {
        return error(
            StatusCode::BAD_REQUEST,
            &format!("o editor `{}` não está no PATH do daemon (defina AV_EDITOR)", command[0]),
        );
    };
    let child = tokio::process::Command::new(program)
        .args(&command[1..])
        .arg(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match child {
        Ok(mut child) => {
            // O editor costuma devolver logo; espera em segundo plano para não deixar zumbi.
            tokio::spawn(async move {
                let _ = child.wait().await;
            });
            Json(json!({ "opened": dir.display().to_string() })).into_response()
        }
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &format!("não deu para abrir o editor: {e}")),
    }
}

pub(crate) async fn open_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.get_task(id) {
        Ok(task) => {
            let dir = match &task.worktree {
                Some(wt) if wt.state == av_core::WorktreeState::Active => PathBuf::from(&wt.path),
                _ => PathBuf::from(&task.spec.cwd),
            };
            open(&s.system.editor, dir)
        }
        Err(e) => manager_error(e),
    }
}

pub(crate) async fn open_project(State(s): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match s.manager.projects() {
        Ok(projects) => match projects.into_iter().find(|p| p.id == id) {
            Some(project) => open(&s.system.editor, PathBuf::from(project.path)),
            None => error(StatusCode::NOT_FOUND, &format!("projeto não encontrado: {id}")),
        },
        Err(e) => manager_error(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_padrao_e_com_argumentos() {
        assert_eq!(editor_command(None), vec!["code"]);
        assert_eq!(editor_command(Some("  ".into())), vec!["code"]);
        assert_eq!(editor_command(Some("code -n".into())), vec!["code", "-n"]);
    }
}
