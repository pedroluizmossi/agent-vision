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
use crate::routes::{ApiResult, error};

pub const DEFAULT_EDITOR: &str = "code";

/// `AV_EDITOR` dividido em programa e argumentos (ex.: `zed`, `code -n`, `idea`). Programa com espaço no caminho
/// (`C:\Program Files\...\code.cmd`): o valor inteiro, se for um arquivo, ou entre aspas (`"C:\...\code.cmd" -n`).
pub fn editor_command(value: Option<String>) -> Vec<String> {
    let value = value.unwrap_or_default();
    let value = value.trim();
    if value.contains(char::is_whitespace) && std::path::Path::new(value).is_file() {
        return vec![value.to_owned()];
    }
    let mut parts: Vec<String> = Vec::new();
    let mut rest = value;
    if let Some(quoted) = value.strip_prefix('"')
        && let Some((program, after)) = quoted.split_once('"')
    {
        parts.push(program.to_owned());
        rest = after;
    }
    parts.extend(rest.split_whitespace().map(str::to_owned));
    if parts.is_empty() || parts[0].is_empty() { vec![DEFAULT_EDITOR.to_owned()] } else { parts }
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
    let mut child = tokio::process::Command::new(&program);
    // No Windows o `code` é `code.cmd` (achado pelo `which`): o `cmd.exe` dele roda sem janela de console.
    av_core::process::no_window(&mut child);
    av_core::process::restore_env(&mut child);
    let child = child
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
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("não deu para abrir o editor: {}", av_core::process::spawn_error(&program, &e)),
        ),
    }
}

pub(crate) async fn open_task(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    let task = s.manager.get_task(id)?;
    let dir = match &task.worktree {
        Some(wt) if wt.state == av_core::WorktreeState::Active => PathBuf::from(&wt.path),
        _ => PathBuf::from(&task.spec.cwd),
    };
    Ok(open(&s.system.editor, dir))
}

pub(crate) async fn open_project(State(s): State<AppState>, Path(id): Path<Uuid>) -> ApiResult {
    Ok(open(&s.system.editor, PathBuf::from(s.manager.project(id)?.path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_padrao_e_com_argumentos() {
        assert_eq!(editor_command(None), vec!["code"]);
        assert_eq!(editor_command(Some("  ".into())), vec!["code"]);
        assert_eq!(editor_command(Some("code -n".into())), vec!["code", "-n"]);
        assert_eq!(editor_command(Some(r#""C:\Program Files\VS Code\code.cmd" -n"#.into())), vec![r"C:\Program Files\VS Code\code.cmd", "-n"]);
        let dir = tempfile::tempdir().unwrap();
        let spaced = dir.path().join("meu editor");
        std::fs::write(&spaced, "").unwrap();
        assert_eq!(editor_command(Some(spaced.display().to_string())), vec![spaced.display().to_string()]);
    }
}
