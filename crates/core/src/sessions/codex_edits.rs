//! Contagens das edições que o Codex registra no histórico, mas omite do stream JSON.
//! A associação exige os mesmos caminhos, tipos de alteração e um horário próximo. Só os
//! números entram na resposta da API. O conteúdo dos diffs fica no histórico da CLI.

use chrono::{DateTime, TimeDelta, Utc};
use serde_json::{Value, json};

use super::{Homes, head_cwd, inside_projects, read_tail, session_file};
use crate::model::{AgentKind, EventKind, TaskEvent};

const MAX_ROLLOUT_BYTES: u64 = 16 * 1024 * 1024;
const MATCH_WINDOW: TimeDelta = TimeDelta::seconds(1);

fn file_change(event: &mut TaskEvent) -> Option<&mut Vec<Value>> {
    match &mut event.kind {
        EventKind::ToolCall {
            name,
            input: Value::Array(files),
            ..
        } if name == "file_change" => Some(files),
        _ => None,
    }
}

pub(crate) fn has_codex_edits(events: &[TaskEvent]) -> bool {
    events.iter().any(
        |event| matches!(&event.kind, EventKind::ToolCall { name, .. } if name == "file_change"),
    )
}

pub(crate) fn annotate_codex_edits(
    homes: &Homes,
    session: &str,
    projects: &[String],
    events: &mut [TaskEvent],
) {
    let Some(path) = session_file(homes, AgentKind::Codex, session, None) else {
        return;
    };
    if !head_cwd(&path, AgentKind::Codex).is_some_and(|cwd| inside_projects(&cwd, projects)) {
        return;
    }
    if let Ok(tail) = read_tail(&path, MAX_ROLLOUT_BYTES) {
        annotate(&tail, events);
    }
}

fn annotate(rollout: &[u8], events: &mut [TaskEvent]) {
    let mut patches = rollout
        .split(|byte| *byte == b'\n')
        .filter_map(patch_event)
        .collect::<Vec<_>>();
    patches.sort_by_key(|(at, _)| *at);
    for event in events {
        let ts = event.ts;
        let Some(files) = file_change(event) else {
            continue;
        };
        let begin = patches.partition_point(|(at, _)| *at < ts - MATCH_WINDOW);
        let mut matches = patches[begin..]
            .iter_mut()
            .take_while(|(at, _)| *at <= ts + MATCH_WINDOW)
            .filter_map(|(_, changes)| {
                let patch = changes.as_ref()?.as_object()?;
                (files.len() == patch.len()
                    && files.iter().all(|file| {
                        file["path"]
                            .as_str()
                            .and_then(|path| patch.get(path))
                            .is_some_and(|entry| entry["type"] == file["kind"])
                    }))
                .then_some(changes)
            });
        let Some(changes) = matches.next() else {
            continue;
        };
        if matches.next().is_some() {
            continue;
        }
        let Some(Value::Object(changes)) = changes.take() else {
            continue;
        };
        for file in files {
            let Some(change) = file["path"].as_str().and_then(|path| changes.get(path)) else {
                continue;
            };
            if let Some((added, removed)) = line_counts(change) {
                file["added"] = json!(added);
                file["removed"] = json!(removed);
            }
        }
    }
}

fn patch_event(line: &[u8]) -> Option<(DateTime<Utc>, Option<Value>)> {
    if !line
        .windows(b"\"FileChange\"".len())
        .any(|part| part == b"\"FileChange\"")
    {
        return None;
    }
    let mut row: Value = serde_json::from_slice(line).ok()?;
    let at = row["timestamp"].as_str()?.parse().ok()?;
    if row["type"] != "event_msg" {
        return None;
    }
    let payload = row.get_mut("payload")?;
    if payload["type"] != "item_completed" {
        return None;
    }
    let item = payload.get_mut("item")?;
    (item["type"] == "FileChange" && item["status"] == "completed" && item["changes"].is_object())
        .then(|| (at, Some(item["changes"].take())))
}

fn line_counts(change: &Value) -> Option<(usize, usize)> {
    match change["type"].as_str()? {
        "add" => Some((change["content"].as_str()?.lines().count(), 0)),
        "delete" => Some((0, change["content"].as_str()?.lines().count())),
        "update" => {
            let diff = change["unified_diff"].as_str()?;
            let mut lines = diff.lines().skip_while(|line| !line.starts_with("@@"));
            lines.next()?;
            Some(lines.fold((0, 0), |(added, removed), line| {
                (
                    added + usize::from(line.starts_with('+')),
                    removed + usize::from(line.starts_with('-')),
                )
            }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recupera_as_linhas_do_diff_da_mesma_edicao_sem_copiar_conteudo() {
        let ts = "2026-12-06T03:00:00.100Z".parse().unwrap();
        let mut events = [
            TaskEvent {
                task_id: uuid::Uuid::nil(),
                seq: 1,
                ts,
                kind: EventKind::ToolCall {
                    id: None,
                    name: "file_change".into(),
                    parent: None,
                    input: json!([{ "path": "/p/a", "kind": "update" }, { "path": "/p/b", "kind": "add" }]),
                    script: None,
                    full_content: None,
                },
            },
            TaskEvent {
                task_id: uuid::Uuid::nil(),
                seq: 2,
                ts: ts + TimeDelta::seconds(8),
                kind: EventKind::ToolCall {
                    id: None,
                    name: "file_change".into(),
                    parent: None,
                    input: json!([{ "path": "/p/a", "kind": "update" }]),
                    script: None,
                    full_content: None,
                },
            },
        ];
        let rollout = br#"{"timestamp":"2026-12-06T03:00:00.098Z","type":"event_msg","payload":{"type":"item_completed","item":{"type":"FileChange","status":"completed","changes":{"/p/a":{"type":"update","unified_diff":"@@ -1 +1,2 @@\n-a\n+b\n+c\n"},"/p/b":{"type":"add","content":"um\ndois\n"}}}}}
{"timestamp":"2026-12-06T03:00:08.098Z","type":"event_msg","payload":{"type":"item_completed","item":{"type":"FileChange","status":"failed","changes":{"/p/a":{"type":"update","unified_diff":"@@ -1 +1 @@\n-b\n+d\n"}}}}}"#;
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("codex");
        let day = home.join("sessions/2026/12/06");
        std::fs::create_dir_all(&day).unwrap();
        let cwd = temp.path().join("project").to_string_lossy().into_owned();
        let header = json!({ "type": "session_meta", "payload": { "cwd": cwd } });
        let mut history = format!("{header}\n").into_bytes();
        history.extend_from_slice(rollout);
        std::fs::write(day.join("rollout-2026-12-06-session.jsonl"), history).unwrap();
        let homes = Homes {
            claude: vec![],
            codex: home,
            omp: temp.path().join("omp"), agy: temp.path().join("agy"),
        };
        annotate_codex_edits(&homes, "session", &[], &mut events);
        assert!(file_change(&mut events[0]).unwrap()[0]["added"].is_null());
        annotate_codex_edits(&homes, "session", &[cwd], &mut events);
        assert_eq!(
            file_change(&mut events[0]).unwrap().as_slice(),
            [
                json!({ "path": "/p/a", "kind": "update", "added": 2, "removed": 1 }),
                json!({ "path": "/p/b", "kind": "add", "added": 2, "removed": 0 }),
            ]
        );
        assert_eq!(
            file_change(&mut events[1]).unwrap().as_slice(),
            [json!({ "path": "/p/a", "kind": "update" }),]
        );
    }
}
