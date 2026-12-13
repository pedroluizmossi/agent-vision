//! Acesso por projeto. O processo recebe uma única identidade. Operações sem
//! projeto comprovável ficam de fora quando a política restringe projetos.
use super::extensions::Extensions;
use av_core::{BusMessage, Manager};
use serde_json::Value;
use uuid::Uuid;

impl Extensions {
    pub fn restricted(&self) -> bool {
        self.only_listed_projects || !self.projects.is_empty()
    }

    pub fn permits_task(&self, manager: &Manager, id: Uuid) -> bool {
        if !self.restricted() {
            return true;
        }
        let Some(project) = task_project(manager, id) else {
            return false;
        };
        self.project(Some(&project)).is_ok()
    }

    pub fn permits_bridge(&self, manager: &Manager, params: &Value) -> bool {
        if !self.restricted() {
            return true;
        }
        // Como `bridge::parse_method`, sem diferenciar maiúsculas.
        if !params["method"].as_str().is_some_and(|m| m.eq_ignore_ascii_case("GET")) {
            return false;
        }
        let Some(path) = params["path"].as_str() else {
            return false;
        };
        if let Some((key, resource)) = path
            .strip_prefix("/api/projects/")
            .and_then(|s| s.split_once('/'))
        {
            if !matches!(resource, "health" | "git" | "commits") {
                return false;
            }
            return key
                .parse::<Uuid>()
                .is_ok_and(|id| id.to_string() == key && self.project(Some(key)).is_ok());
        }
        path.strip_prefix("/api/tasks/")
            .and_then(|key| key.parse().ok())
            .is_some_and(|id| self.permits_task(manager, id))
    }

    pub fn filter_event(&self, manager: &Manager, mut msg: BusMessage) -> Option<BusMessage> {
        if !self.restricted() {
            return Some(msg);
        }
        match &mut msg {
            BusMessage::TaskEvent(e) if self.permits_task(manager, e.task_id) => {}
            BusMessage::WorkWatchChanged { changes } => {
                changes.retain(|c| {
                    c.projects
                        .iter()
                        .any(|p| self.project(Some(&p.to_string())).is_ok())
                });
            }
            _ => return None,
        }
        Some(msg)
    }
}

fn task_project(manager: &Manager, id: Uuid) -> Option<String> {
    let task = manager.get_task(id).ok()?;
    Some(
        manager
            .project_for_dir(&task.spec.cwd)
            .ok()??
            .id
            .to_string(),
    )
}

#[test]
fn ponte_restrita_nao_lista_nem_grava_em_outros_projetos() {
    use serde_json::json;
    let m = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
    let key = Uuid::new_v4();
    let policy: Extensions = serde_json::from_value(
        json!({"only_listed_projects":true,"projects":{(key.to_string()):{"enabled":true}}}),
    )
    .unwrap();
    let path = format!("/api/projects/{key}/health");
    assert!(policy.permits_bridge(&m, &json!({"method":"GET","path":path})));
    for invalid in [
        "/api/tasks",
        "/api/projects",
        "/api/projects/00000000-0000-0000-0000-000000000000/health",
    ] {
        assert!(!policy.permits_bridge(&m, &json!({"method":"GET","path":invalid})));
    }
    assert!(!policy.permits_bridge(&m, &json!({"method":"POST","path":path})));
    assert!(
        policy
            .filter_event(&m, BusMessage::ServicesChanged)
            .is_none()
    );
}
