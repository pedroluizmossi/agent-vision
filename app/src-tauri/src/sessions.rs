use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tauri::Manager;

#[derive(Clone, Copy, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Agent {
    ClaudeCode,
    Codex,
}

#[derive(Serialize)]
struct Session {
    id: String,
    agent: Agent,
    title: Option<String>,
    cwd: Option<String>,
    updated_at_ms: u64,
    archived: bool,
}

#[derive(Default, Serialize)]
pub(crate) struct SessionList {
    sessions: Vec<Session>,
    unreadable: usize,
}

#[derive(Default)]
struct Labels {
    title: Option<String>,
    cwd: Option<String>,
}

fn records(path: &Path) -> io::Result<impl Iterator<Item = Value>> {
    Ok(BufReader::new(File::open(path)?)
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str(&line).ok()))
}

fn read_index(path: &Path, agent: Agent, unreadable: &mut usize) -> HashMap<String, Labels> {
    let rows = match records(path) {
        Ok(rows) => rows,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                *unreadable += 1;
            }
            return HashMap::new();
        }
    };
    let mut index = HashMap::<String, Labels>::new();
    for row in rows {
        let (id, title) = match agent {
            Agent::ClaudeCode => ("sessionId", "display"),
            Agent::Codex => ("id", "thread_name"),
        };
        let Some(id) = row[id].as_str() else { continue };
        let entry = index.entry(id.to_owned()).or_default();
        let title = row[title].as_str().and_then(preview);
        match agent {
            Agent::ClaudeCode => {
                entry.title = entry.title.take().or(title);
                entry.cwd = entry.cwd.take().or_else(|| row["project"].as_str().map(str::to_owned));
            }
            Agent::Codex => entry.title = title.or(entry.title.take()),
        }
    }
    index
}

fn preview(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.starts_with('<') {
        return None;
    }
    let mut chars = text.chars();
    let mut result: String = chars.by_ref().take(160).collect();
    if chars.next().is_some() {
        result.push('…');
    }
    Some(result)
}

fn directories(path: &Path, unreadable: &mut usize) -> Vec<(PathBuf, fs::FileType)> {
    let mut paths = Vec::new();
    match fs::read_dir(path) {
        Ok(entries) => {
            for entry in entries {
                match entry.and_then(|entry| Ok((entry.path(), entry.file_type()?))) {
                    Ok(entry) => paths.push(entry),
                    Err(_) => *unreadable += 1,
                }
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => *unreadable += 1,
    }
    paths
}

fn session_files(root: &Path, agent: Agent, unreadable: &mut usize) -> Vec<PathBuf> {
    let mut pending = vec![(root.to_owned(), 0)];
    let mut files = Vec::new();
    while let Some((path, depth)) = pending.pop() {
        for (path, file_type) in directories(&path, unreadable) {
            if file_type.is_dir() && (agent == Agent::Codex || depth == 0) {
                pending.push((path, depth + 1));
            } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
                files.push(path);
            }
        }
    }
    files
}

fn read_session(
    path: &Path,
    agent: Agent,
    archived: bool,
    index: &HashMap<String, Labels>,
) -> io::Result<Option<Session>> {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return Ok(None);
    };
    let id = match agent {
        Agent::ClaudeCode => stem,
        Agent::Codex => match stem
            .strip_prefix("rollout-")
            .and_then(|name| name.get("YYYY-MM-DDTHH-MM-SS-".len()..))
        {
            Some(id) if !id.is_empty() => id,
            _ => return Ok(None),
        },
    };
    let updated_at_ms = path
        .metadata()?
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let mut session = Session {
        id: id.to_owned(),
        agent,
        title: None,
        cwd: None,
        updated_at_ms,
        archived,
    };
    if agent == Agent::ClaudeCode && let Some(labels) = index.get(id) {
        session.title.clone_from(&labels.title);
        session.cwd.clone_from(&labels.cwd);
    }
    for row in records(path)?.take(64) {
        match agent {
            Agent::ClaudeCode => {
                if row["sessionId"].as_str() != Some(id) || row["isSidechain"].as_bool() == Some(true) {
                    continue;
                }
                if session.cwd.is_none() {
                    session.cwd = row["cwd"].as_str().map(str::to_owned);
                }
                if session.title.is_none() && row["type"] == "user" && row["isMeta"] != true {
                    let content = &row["message"]["content"];
                    session.title = content.as_str().and_then(preview).or_else(|| {
                        content.as_array()?.iter()
                            .filter(|part| part["type"] == "text")
                            .find_map(|part| part["text"].as_str().and_then(preview))
                    });
                }
            }
            Agent::Codex => {
                let payload = &row["payload"];
                if row["type"] == "session_meta" {
                    if let Some(id) = payload["id"].as_str().or_else(|| payload["session_id"].as_str()) {
                        session.id = id.to_owned();
                    }
                    session.cwd = payload["cwd"].as_str().map(str::to_owned);
                    session.title = index.get(&session.id).and_then(|labels| labels.title.clone());
                } else if session.title.is_none() && row["type"] == "event_msg" && payload["type"] == "user_message" {
                    session.title = payload["message"].as_str().and_then(preview);
                }
            }
        }
        if session.cwd.is_some() && session.title.is_some() {
            break;
        }
    }
    if session.title.is_none() {
        session.title = index.get(&session.id).and_then(|labels| labels.title.clone());
    }
    Ok(Some(session))
}

fn collect_sessions(claude: &Path, codex: &Path) -> SessionList {
    let mut list = SessionList::default();
    let claude_index = read_index(&claude.join("history.jsonl"), Agent::ClaudeCode, &mut list.unreadable);
    let codex_index = read_index(&codex.join("session_index.jsonl"), Agent::Codex, &mut list.unreadable);
    let mut sessions = HashMap::<_, Session>::new();

    for (root, agent, archived, index) in [
        (claude.join("projects"), Agent::ClaudeCode, false, &claude_index),
        (codex.join("archived_sessions"), Agent::Codex, true, &codex_index),
        (codex.join("sessions"), Agent::Codex, false, &codex_index),
    ] {
        for path in session_files(&root, agent, &mut list.unreadable) {
            match read_session(&path, agent, archived, index) {
                Ok(Some(session)) => {
                    let key = (agent, session.id.clone());
                    let replace = sessions.get(&key).is_none_or(|previous| {
                        (previous.archived && !session.archived)
                            || (previous.archived == session.archived
                                && previous.updated_at_ms < session.updated_at_ms)
                    });
                    if replace {
                        sessions.insert(key, session);
                    }
                }
                Ok(None) => {}
                Err(_) => list.unreadable += 1,
            }
        }
    }
    list.sessions = sessions.into_values().collect();
    list.sessions.sort_unstable_by(|a, b| {
        b.updated_at_ms.cmp(&a.updated_at_ms).then_with(|| a.id.cmp(&b.id))
    });
    list
}

#[tauri::command]
pub(crate) async fn list_sessions(app: tauri::AppHandle) -> Result<SessionList, String> {
    let home = app.path().home_dir().map_err(|error| error.to_string())?;
    let claude = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| home.join(".claude"), PathBuf::from);
    let codex = std::env::var_os("CODEX_HOME")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| home.join(".codex"), PathBuf::from);
    tauri::async_runtime::spawn_blocking(move || collect_sessions(&claude, &codex))
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_sessions_without_counting_claude_subagent_logs_or_duplicate_codex_archives() {
        let root = std::env::temp_dir().join(format!("agent-vision-session-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let write = |name: &str, text: &str| {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write(
            "claude/projects/project/claude-id.jsonl",
            r#"incomplete row
{"type":"user","sessionId":"claude-id","cwd":"/projeto","message":{"content":[{"type":"text","text":"Prompt Claude"}]}}"#,
        );
        write("claude/projects/project/claude-id/subagents/agent-1.jsonl", "{}");
        write(
            "codex/session_index.jsonl",
            r#"{"id":"codex-id","thread_name":"Título Codex"}"#,
        );
        for folder in ["sessions/2026/11/24", "archived_sessions"] {
            write(
                &format!("codex/{folder}/rollout-2026-11-24T00-00-00-codex-id.jsonl"),
                r#"{"type":"session_meta","payload":{"id":"codex-id","cwd":"/projeto"}}"#,
            );
        }
        write(
            "codex/archived_sessions/rollout-2026-11-23T00-00-00-archived-id.jsonl",
            r#"{"type":"session_meta","payload":{"id":"archived-id","cwd":"/projeto"}}"#,
        );

        let output = collect_sessions(&root.join("claude"), &root.join("codex"));
        fs::remove_dir_all(root).unwrap();
        assert_eq!(output.unreadable, 0);
        assert_eq!(output.sessions.len(), 3);
        let find = |id| output.sessions.iter().find(|entry| entry.id == id).unwrap();
        assert_eq!(find("claude-id").title.as_deref(), Some("Prompt Claude"));
        assert_eq!(find("codex-id").title.as_deref(), Some("Título Codex"));
        assert_eq!(find("codex-id").cwd.as_deref(), Some("/projeto"));
        assert!(!find("codex-id").archived);
        assert!(find("archived-id").archived);
    }
}
