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
        // Os arquivos do projeto permitido valem com qualquer método: quem decide ler ou mudar é o escopo aprovado.
        if let Some((key, "files" | "file-index" | "file-status" | "entries" | "entries/trash" | "search" | "replace")) =
            params["path"].as_str().and_then(|p| p.strip_prefix("/api/projects/")).and_then(|s| s.split_once('/'))
        {
            return key.parse::<Uuid>().is_ok_and(|id| id.to_string() == key && self.project(Some(key)).is_ok());
        }
        // Os serviços, também: ver e operar são escopos à parte, e o que não é do plugin a rota recusa.
        if let Some(rest) = params["path"].as_str().and_then(|p| p.strip_prefix("/api/services/")) {
            let id = rest.split('/').next().unwrap_or_default();
            let project = id.parse::<Uuid>().ok().and_then(|id| manager.service(id).ok()).map(|service| service.project_id.to_string());
            return project.is_some_and(|project| self.project(Some(&project)).is_ok());
        }
        if let Some((task, rest)) = params["path"].as_str().and_then(|p| p.strip_prefix("/api/tasks/")).and_then(|s| s.split_once('/'))
            && (rest == "services" || rest.starts_with("services/"))
        {
            return task.parse().is_ok_and(|id| self.permits_task(manager, id));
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
            let commit = resource.strip_prefix("commits/").is_some_and(|id| !id.contains('/'));
            let pull = resource.strip_prefix("pulls/").is_some_and(|number| !number.contains('/'));
            if !commit && !pull && !matches!(resource, "health" | "git" | "commits" | "history" | "services" | "pulls") {
                return false;
            }
            return key
                .parse::<Uuid>()
                .is_ok_and(|id| id.to_string() == key && self.project(Some(key)).is_ok());
        }
        path.strip_prefix("/api/tasks/")
            .and_then(|key| ["/brief", "/patch", "/review", "/pull"].iter().find_map(|end| key.strip_suffix(end)).unwrap_or(key).parse().ok())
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
    for (method, resource) in [("GET", "files"), ("GET", "file-status"), ("POST", "entries"), ("PUT", "entries"), ("POST", "entries/trash"), ("POST", "search"), ("POST", "replace")] {
        assert!(policy.permits_bridge(&m, &json!({"method":method,"path":format!("/api/projects/{key}/{resource}")})), "{resource}");
        let other = format!("/api/projects/{}/{resource}", Uuid::new_v4());
        assert!(!policy.permits_bridge(&m, &json!({"method":method,"path":other})), "{resource}");
    }
    for resource in ["history", "commits/0123456789abcdef0123456789abcdef01234567"] {
        assert!(policy.permits_bridge(&m, &json!({"method":"GET","path":format!("/api/projects/{key}/{resource}")})), "{resource}");
        assert!(!policy.permits_bridge(&m, &json!({"method":"GET","path":format!("/api/projects/{}/{resource}", Uuid::new_v4())})), "{resource}");
    }
    assert!(!policy.permits_bridge(&m, &json!({"method":"GET","path":format!("/api/projects/{key}/file")})));
    assert!(
        policy
            .filter_event(&m, BusMessage::ServicesChanged)
            .is_none()
    );
}

#[tokio::test]
async fn ponte_restrita_le_a_tarefa_e_o_resumo_dela_so_no_projeto_permitido() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let cli = av_fake_cli::sh(&dir.path().join("claude"), "exit 0");
    let m = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, cli)].into()).unwrap();
    let start_at = chrono::Utc::now() + chrono::Duration::days(1);
    let mut ids = Vec::new();
    for name in ["dentro", "fora"] {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        let project = m.add_project(path.to_str().unwrap(), None).unwrap();
        let spec = serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": project.path, "start_at": start_at })).unwrap();
        ids.push((project.id, m.submit(spec).unwrap().id));
    }
    let policy: Extensions = serde_json::from_value(json!({ "only_listed_projects": true, "projects": { (ids[0].0.to_string()): { "enabled": true } } })).unwrap();
    let allowed = |task: Uuid, rest: &str| policy.permits_bridge(&m, &json!({ "method": "GET", "path": format!("/api/tasks/{task}{rest}") }));
    assert!(allowed(ids[0].1, "") && allowed(ids[0].1, "/brief") && !allowed(ids[0].1, "/events"));
    assert!(!allowed(ids[1].1, "") && !allowed(ids[1].1, "/brief"));
    for rest in ["/patch", "/review", "/pull", "/services"] {
        assert!(allowed(ids[0].1, rest) && !allowed(ids[1].1, rest), "{rest}");
    }
    // Um serviço se acha pelo projeto dele, também para operar.
    let input = |name: &str| serde_json::from_value(json!({ "name": name, "command": "true" })).unwrap();
    let [inside, outside] = [0, 1].map(|i| m.create_service(ids[i].0, input("api")).unwrap().id);
    let service = |id: Uuid, rest: &str| policy.permits_bridge(&m, &json!({ "method": "POST", "path": format!("/api/services/{id}{rest}") }));
    assert!(service(inside, "/start") && !service(outside, "/start") && !service(Uuid::new_v4(), ""));
    let started = |task: Uuid| policy.permits_bridge(&m, &json!({ "method": "POST", "path": format!("/api/tasks/{task}/services/{inside}/start") }));
    assert!(started(ids[0].1) && !started(ids[1].1));
    let project = |i: usize, rest: &str| policy.permits_bridge(&m, &json!({ "method": "GET", "path": format!("/api/projects/{}/{rest}", ids[i].0) }));
    for rest in ["services", "pulls", "pulls/7"] {
        assert!(project(0, rest) && !project(1, rest), "{rest}");
    }
    assert!(!project(0, "pulls/7/x"));
}
