//! Metadados locais do Claude Desktop. Só complementam uma sessão já autorizada pelo histórico,
//! com o mesmo id e diretório. Nunca fornecem caminhos para abrir, estado de execução ou credenciais.

use super::{Agent, Session};
use crate::nofollow::{Dir, Kind};
use crate::paths;
use crate::session_stats::ActiveSession;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use uuid::Uuid;

const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 8192;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ClaudeDesktop {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub archived: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    record_kind: String,
    cli_session_id: Uuid,
    cwd: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    title: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    #[serde(default)]
    is_archived: bool,
}

struct Entry {
    modified: SystemTime,
    len: u64,
    identity: Identity,
    record: Record,
}

#[derive(Default)]
pub(super) struct Cache {
    files: HashMap<PathBuf, Entry>,
    by_id: HashMap<Uuid, Vec<PathBuf>>,
}

fn clean(value: Option<String>, limit: usize) -> Option<String> {
    let value = value?;
    let text = value.trim();
    (!text.is_empty()).then(|| {
        text.chars()
            .filter(|c| !c.is_control())
            .take(limit)
            .collect()
    })
}

impl Cache {
    fn refresh(&mut self, root: &Path, projects: &[String]) {
        self.by_id.clear();
        let mut old = std::mem::take(&mut self.files);
        let Ok(dir) = Dir::open(root) else { return };
        let mut pending = vec![(dir, PathBuf::new(), 0)];
        let mut left = MAX_ENTRIES;
        let mut budget = 64 * 1024 * 1024;
        while let Some((dir, parent, depth)) = pending.pop() {
            let Ok(entries) = dir.entries() else { continue };
            for (name, kind) in entries.take(left).flatten() {
                left -= 1;
                let Some(text) = name.to_str() else { continue };
                if depth < 2 {
                    if kind == Kind::Dir
                        && Uuid::parse_str(text).is_ok()
                        && let Ok(child) = dir.open_dir(&name)
                    {
                        pending.push((child, parent.join(&name), depth + 1));
                    }
                    continue;
                }
                if kind != Kind::File || !text.starts_with("local_") || !text.ends_with(".json") {
                    continue;
                }
                let Ok(Some(file)) = dir.open_regular(&name) else {
                    continue;
                };
                let Ok(meta) = file.metadata() else { continue };
                let Ok(modified) = meta.modified() else {
                    continue;
                };
                let len = meta.len();
                if len > MAX_BYTES {
                    continue;
                }
                let key = parent.join(&name);
                if let Some(entry) = old.remove(&key)
                    && (entry.modified, entry.len) == (modified, len)
                    && super::inside_projects(&entry.identity.cwd, projects)
                {
                    self.files.insert(key, entry);
                    continue;
                }
                if len > budget {
                    continue;
                }
                budget -= len;
                let mut bytes = Vec::new();
                if file.take(MAX_BYTES + 1).read_to_end(&mut bytes).is_err()
                    || bytes.len() as u64 != len
                {
                    continue;
                }
                let Ok(identity) = serde_json::from_slice::<Identity>(&bytes) else {
                    continue;
                };
                if identity.record_kind != "ccd"
                    || !paths::is_absolute(&identity.cwd)
                    || !super::inside_projects(&identity.cwd, projects)
                {
                    continue;
                }
                let Ok(mut record) = serde_json::from_slice::<Record>(&bytes) else {
                    continue;
                };
                record.title = clean(record.title, 256);
                record.model = clean(record.model, 128);
                record.effort = clean(record.effort, 32);
                self.files.insert(
                    key,
                    Entry {
                        modified,
                        len,
                        identity,
                        record,
                    },
                );
            }
        }
        for (path, entry) in &self.files {
            self.by_id
                .entry(entry.identity.cli_session_id)
                .or_default()
                .push(path.clone());
        }
    }

    fn apply(
        &self,
        id: &str,
        cwd: Option<&str>,
        title: &mut Option<String>,
    ) -> Option<ClaudeDesktop> {
        let id = Uuid::parse_str(id).ok()?;
        let cwd = cwd?;
        let record = &self
            .by_id
            .get(&id)?
            .iter()
            .filter_map(|path| self.files.get(path))
            .filter(|item| paths::same(&item.identity.cwd, cwd))
            .max_by_key(|item| item.modified)?
            .record;
        if record.title.is_some() {
            title.clone_from(&record.title);
        }
        Some(ClaudeDesktop {
            model: record.model.clone(),
            effort: record.effort.clone(),
            archived: record.is_archived,
        })
    }
}

impl super::SessionReader {
    fn with_desktop(&self, projects: &[String], apply: impl FnOnce(&Cache)) {
        if projects.is_empty() {
            return;
        }
        let Some(root) = &self.desktop_dir else {
            return;
        };
        let mut cache = self.desktop.lock().unwrap_or_else(|e| e.into_inner());
        cache.refresh(root, projects);
        apply(&cache);
    }

    pub(super) fn label_sessions(&self, sessions: &mut [Session], projects: &[String]) {
        if !sessions.iter().any(|s| s.agent == Agent::ClaudeCode) {
            return;
        }
        self.with_desktop(projects, |cache| {
            for s in sessions.iter_mut().filter(|s| s.agent == Agent::ClaudeCode) {
                s.desktop = cache.apply(&s.id, s.cwd.as_deref(), &mut s.title);
                s.archived |= s.desktop.as_ref().is_some_and(|d| d.archived);
            }
        });
    }

    /// Dados da tela de uma sessão já conferida no índice do daemon.
    pub fn desktop_for_indexed(
        &self,
        id: &str,
        session: &mut crate::store::IndexedSession,
        projects: &[String],
    ) -> Option<ClaudeDesktop> {
        let mut desktop = None;
        self.with_desktop(projects, |cache| {
            desktop = cache.apply(id, session.cwd.as_deref(), &mut session.title);
        });
        desktop
    }

    /// Mantém o horário e a fase dos eventos. O modelo informado pela CLI tem precedência.
    pub fn label_active(&self, sessions: &mut [ActiveSession], projects: &[String]) {
        if !sessions.iter().any(|s| s.agent == Agent::ClaudeCode) {
            return;
        }
        self.with_desktop(projects, |cache| {
            for s in sessions.iter_mut().filter(|s| s.agent == Agent::ClaudeCode) {
                s.desktop = cache.apply(&s.id, s.cwd.as_deref(), &mut s.title);
                if s.model.is_none()
                    && let Some(desktop) = &s.desktop
                {
                    s.model.clone_from(&desktop.model);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::{Homes, SessionReader};
    use serde_json::json;
    use std::fs;

    #[test]
    fn desktop_completa_lista_busca_e_mural_sem_duplicar_nem_alterar_o_historico() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let cwd = root.join("app").display().to_string();
        let id = Uuid::new_v4();
        let claude = root.join("cli");
        let history = claude.join("projects").join(
            cwd.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>(),
        );
        fs::create_dir_all(&history).unwrap();
        let transcript = history.join(format!("{id}.jsonl"));
        let line = json!({"sessionId":id,"cwd":cwd,"type":"user","message":{"role":"user","content":"pedido original"}}).to_string();
        fs::write(&transcript, &line).unwrap();
        let mut reader = SessionReader::new(Some(Homes {
            claude: vec![claude],
            codex: root.join("codex"),
            omp: root.join("omp"),
            agy: root.join("agy"),
        }));
        let desktop = root.join("desktop");
        let account = desktop
            .join(Uuid::new_v4().to_string())
            .join(Uuid::new_v4().to_string());
        reader.desktop_dir = Some(desktop);
        fs::create_dir_all(&account).unwrap();
        let path = account.join("local_teste.json");
        let mut metadata = json!({"recordKind":"ccd","cliSessionId":id,"cwd":cwd,"title":"Correção do índice",
            "model":"opus","effort":"medium","isArchived":true,"promptAppendSnapshot":"privado"});
        fs::write(&path, metadata.to_string()).unwrap();
        let projects = vec![cwd.clone()];
        let list = reader.list(projects.clone());
        assert_eq!(list.sessions.len(), 1);
        assert_eq!(list.sessions[0].title.as_deref(), Some("Correção do índice"));
        assert!(list.sessions[0].archived);
        assert!(!serde_json::to_string(&list).unwrap().contains("privado"));
        assert_eq!(reader.search(projects.clone(), "correcao", 5).len(), 1);
        let mut active: Vec<ActiveSession> =
            serde_json::from_value(json!([{"agent":"claude_code","id":id,"cwd":cwd,
            "last_event_at":"2026-12-12T12:00:00Z","phase":"waiting"}]))
            .unwrap();
        reader.label_active(&mut active, &projects);
        assert_eq!(active[0].model.as_deref(), Some("opus"));
        assert_eq!(
            active[0].desktop.as_ref().unwrap().effort.as_deref(),
            Some("medium")
        );
        assert_eq!(active[0].title.as_deref(), Some("Correção do índice"));
        metadata["title"] = json!("Novo título");
        fs::write(&path, metadata.to_string()).unwrap();
        assert_eq!(
            reader.list(projects.clone()).sessions[0].title.as_deref(),
            Some("Novo título")
        );
        metadata["cwd"] = json!(root.join("outro"));
        fs::write(&path, metadata.to_string()).unwrap();
        assert!(
            reader.list(vec![root.display().to_string()]).sessions[0]
                .desktop
                .is_none()
        );
        fs::write(&path, "{").unwrap();
        assert_eq!(
            reader.list(projects).sessions[0].title.as_deref(),
            Some("pedido original")
        );
        assert_eq!(fs::read_to_string(transcript).unwrap(), line);
    }
}
