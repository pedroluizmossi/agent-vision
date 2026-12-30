//! Permissões adicionais concedidas pelo usuário, fora do manifesto não confiável.
//! Só o token mestre altera esta política. Uma nova aprovação a descarta.
use super::PluginError;
use av_core::connections::{CredentialSource, validate_credential_source};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Extensions {
    pub limits: super::limits::Limits,
    pub cron: Option<String>,
    pub tools_without_preset: bool,
    pub interval_secs: Option<u64>,
    pub hooks: Vec<Hook>,
    pub actions: Vec<Action>,
    pub projects: BTreeMap<String, ProjectPolicy>,
    pub only_listed_projects: bool,
    pub live_events: bool,
    pub credentials: BTreeMap<String, CredentialSource>,
    /// Domínios do `http/request`, cada um com a credencial que o daemon põe no pedido e o plugin não vê.
    pub http: Vec<super::http::Grant>,
}

pub(super) fn validate_actions(actions: &[Action]) -> Result<(), PluginError> {
    let mut ids = std::collections::HashSet::new();
    if actions.len() > 24
        || actions.iter().any(|a| {
            ((a.sidebar || a.window || a.navigation) && a.location != Location::Screen)
                || (a.badge && !matches!(a.location, Location::Screen | Location::Chat))
                || (a.icon.is_some() && matches!(a.location, Location::Palette | Location::Task | Location::Project | Location::File | Location::Session))
                || !valid_id(&a.id)
                || !ids.insert(&a.id)
                || a.label.trim().is_empty()
                || a.label.len() > 100
                || a.label.chars().any(char::is_control)
        })
    {
        return Err(PluginError::Invalid("ação inválida ou repetida".into()));
    }
    Ok(())
}
#[tokio::test]
async fn cofre_plugin_exige_resolvedor_autorizado() {
    let mut policy = Extensions::default();
    policy.credentials.insert("api".into(), CredentialSource::Vault { name: "jira".into() });
    policy.validate().unwrap();
    assert!(policy.resolve(None).await.is_err());
    let vault = std::sync::Arc::new(crate::vault::Vault::system(std::path::Path::new("")));
    vault.set("jira", "teste").unwrap();
    assert_eq!(policy.resolve(Some(&vault)).await.unwrap()["api"], "teste");
}

impl Extensions {
    pub fn validate(&mut self) -> Result<(), PluginError> {
        if self
            .projects
            .values()
            .any(|p| p.read_files.len() > 64 || p.read_files.iter().any(|f| !file_allowed(f)))
        {
            return Err(PluginError::Invalid("lista de arquivos inválida".into()));
        }
        if self
            .interval_secs
            .is_some_and(|n| !(60..=604800).contains(&n))
        {
            return Err(PluginError::Invalid(
                "intervalo entre 60 e 604800 segundos".into(),
            ));
        }
        if let Some(expr) = &self.cron
            && (self.interval_secs.is_some() || super::host::delivery::cron(expr).is_none())
        {
            return Err(PluginError::Invalid(
                "use intervalo ou cron UTC de cinco campos com próxima ocorrência".into(),
            ));
        }
        super::http::validate(&mut self.http).map_err(PluginError::Invalid)?;
        self.limits.validate()?;
        validate_actions(&self.actions)?;
        if self.restricted() && (!self.credentials.is_empty() || self.http.iter().any(|g| g.auth.is_some())) {
            return Err(PluginError::Invalid(
                "use credenciais no projeto, não globais".into(),
            ));
        }
        if self.projects.values().any(|p| !p.credentials.is_empty())
            && (!self.only_listed_projects
                || self.projects.len() != 1
                || !self.projects.values().all(|p| p.enabled))
        {
            return Err(PluginError::Invalid(
                "credenciais de projeto exigem um único projeto habilitado e lista fechada".into(),
            ));
        }
        for p in self.projects.values_mut() {
            Self::validate_credentials(&mut p.credentials)?;
        }
        Self::validate_credentials(&mut self.credentials)
    }

    fn validate_credentials(
        credentials: &mut BTreeMap<String, CredentialSource>,
    ) -> Result<(), PluginError> {
        if credentials.len() > 8 {
            return Err(PluginError::Invalid("máximo de oito credenciais".into()));
        }
        for (name, src) in credentials {
            if name.is_empty()
                || name.len() > 64
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            {
                return Err(PluginError::Invalid("nome de credencial inválido".into()));
            }
            *src = validate_credential_source(src).map_err(PluginError::Invalid)?;
        }
        Ok(())
    }

    pub(crate) async fn resolve(&self, vault: Option<&std::sync::Arc<crate::vault::Vault>>) -> Result<BTreeMap<String, String>, String> {
        let mut resolver = crate::credentials::Credentials::new(std::time::Duration::ZERO);
        if let Some(vault) = vault { resolver = resolver.with_vault(vault.clone()); }
        let mut values = BTreeMap::new();
        let credentials = self
            .projects
            .values()
            .next()
            .map(|p| &p.credentials)
            .unwrap_or(&self.credentials);
        for (name, src) in credentials {
            let value = resolver
                .get(src)
                .await
                .map_err(|_| format!("credencial {name} indisponível"))?;
            if value.len() > 8192 || value.contains(['\n', '\r']) {
                return Err(format!("formato inválido na credencial {name}"));
            }
            values.insert(name.clone(), value);
        }
        Ok(values)
    }
}

#[test]
fn recusa_comando_vazio() {
    let mut policy = Extensions::default();
    policy
        .credentials
        .insert("api".into(), CredentialSource::Command { command: vec![] });
    assert!(policy.validate().is_err());
}

/// Reduz eventos antes de sair do daemon. Nunca encaminha prompt, resultado ou argumentos.
pub fn event(message: av_core::BusMessage, scopes: &[String]) -> Option<serde_json::Value> {
    use av_core::{BusMessage as B, EventKind as E};
    use serde_json::json;
    let has = |scope: &str| scopes.iter().any(|s| s == scope);
    Some(match message {
        B::TaskEvent(e) if has("tasks:read") => {
            let data = match e.kind {
                E::Result {
                    cost_usd,
                    is_error,
                    duration_ms,
                    ..
                } => {
                    json!({"kind":"turn_result","cost_usd":cost_usd,"is_error":is_error,"duration_ms":duration_ms})
                }
                E::PermissionRequest { .. } => json!({"kind":"permission_request"}),
                E::PermissionDecision { .. } => json!({"kind":"permission_decision"}),
                _ => return None,
            };
            json!({"task_id":e.task_id,"seq":e.seq,"event":data})
        }
        B::WorkWatchChanged { changes } if has("work_items:read") && !changes.is_empty() => {
            json!({"event":{"kind":"work_items_changed","count":changes.len()}})
        }
        B::WorkflowRunChanged { run, notice: Some(notice) } if has("workflows:read") => {
            json!({"event":{"kind":"workflow_run","run":run,"workflow":notice.workflow,"status":notice.status}})
        }
        B::ServicesChanged => json!({"event":{"kind":"services_changed"}}),
        _ => return None,
    })
}

#[test]
fn ignora_mensagens_internas() {
    assert!(event(av_core::BusMessage::PluginsChanged, &[]).is_none());
}

#[test]
fn avisa_do_workflow_so_quem_le_e_sem_a_pergunta() {
    use av_core::workflows::{WorkflowNotice, WorkflowRunStatus};
    let run = uuid::Uuid::new_v4();
    // O motivo e o item também ficam de fora: é o conteúdo do trabalho.
    let (about, ask) = (Some("Parte: API".into()), Some(av_core::workflows::AskReason::Approved));
    let notice = WorkflowNotice { workflow: "revisar".into(), status: WorkflowRunStatus::WaitingHuman, detail: "Pode?".into(), about, ask, cause: None };
    let changed = |notice| av_core::BusMessage::WorkflowRunChanged { run, notice };
    let reads = ["workflows:read".to_owned()];
    let sent = event(changed(Some(notice.clone())), &reads).unwrap();
    let expected = serde_json::json!({"kind":"workflow_run","run":run,"workflow":"revisar","status":"waiting_human"});
    assert_eq!(sent["event"], expected);
    assert!(event(changed(Some(notice)), &["tasks:read".to_owned()]).is_none());
    assert!(event(changed(None), &reads).is_none(), "cada passo gravado não é notícia");
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectPolicy {
    #[serde(default)]
    pub read_files: Vec<String>,
    #[serde(default)]
    pub credentials: BTreeMap<String, CredentialSource>,
    pub enabled: bool,
    #[serde(default)]
    pub config: serde_json::Map<String, serde_json::Value>,
}
impl Extensions {
    pub fn project(&self, id: Option<&str>) -> Result<Option<&ProjectPolicy>, String> {
        match id.and_then(|id| self.projects.get(id)) {
            Some(p) if p.enabled => Ok(Some(p)),
            None if !self.only_listed_projects => Ok(None),
            _ => Err("plugin desligado neste projeto".into()),
        }
    }
}
#[test]
fn lista_fechada_recusa_tarefa_sem_projeto() {
    let p = Extensions {
        only_listed_projects: true,
        ..Default::default()
    };
    assert!(p.project(None).is_err());
    assert!(Extensions::default().project(None).is_ok());
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub id: String,
    pub label: String,
    pub location: Location,
    /// Era um link acima dos projetos. O app não o mostra mais: aceito para os plugins que já o pedem.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sidebar: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub window: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub badge: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub navigation: bool,
    /// No app desktop, a tela é o navegador da própria janela, no lugar do que o plugin desenha. Só de um plugin que vem com o app.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub native_browser: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<ScreenIcon>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenIcon {
    ListChecks,
    Notebook,
    Calendar,
    Timer,
    Puzzle,
    Globe,
    PencilRuler,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Location {
    Palette,
    Task,
    Screen,
    Dashboard,
    Chat,
    Message,
    Project,
    File,
    Session,
}
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

pub fn panel(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    let text = |v: &serde_json::Value, n| {
        v.as_str()
            .unwrap_or_default()
            .chars()
            .take(n)
            .collect::<String>()
    };
    let mut rows = BTreeMap::new();
    if let Some(fields) = value["fields"].as_object() {
        for (key, v) in fields.iter().take(32) {
            if key.len() <= 100 && !key.chars().any(char::is_control) && v.is_string() {
                rows.insert(key, text(v, 512));
            }
        }
    }
    let mut panel = json!({"text":text(&value["text"],8000),"fields":rows});
    if let Some(blocks) = super::panels::blocks(&value["blocks"]) {
        panel["blocks"] = blocks;
    }
    if let Some(badge) = value["badge"].as_u64().filter(|n| *n <= 999999) {
        panel["badge"] = json!(badge);
    }
    panel
}

#[test]
fn painel_descarta_codigo_e_campos_desconhecidos() {
    use serde_json::json;
    assert_eq!(
        panel(&json!({"html":"<script>","fields":{"a":1,"b":"ok"}})),
        json!({"text":"","fields":{"b":"ok"}})
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hook {
    BeforeSubmit,
    BeforeMerge,
}

pub fn file_allowed(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|s| !s.is_empty() && !s.starts_with('.'))
}

pub fn read_file(root: &std::path::Path, path: &str) -> Option<String> {
    use std::io::Read;
    if !file_allowed(path) {
        return None;
    }
    let mut dir = av_core::nofollow::Dir::open(root).ok()?;
    let mut parts = path.split('/');
    let file = parts.next_back()?;
    for part in parts {
        dir = dir.open_dir(part.as_ref()).ok()?;
    }
    let file = dir.open_regular(file.as_ref()).ok()??;
    let mut buf = String::new();
    file.take(65537).read_to_string(&mut buf).ok()?;
    (buf.len() <= 65536 && !buf.contains('\0')).then_some(buf)
}

#[test]
fn leitura_recusa_escape_ocultos_e_arquivos_grandes() {
    for path in [
        "../x",
        "/etc/passwd",
        "a//x",
        ".git/config",
        "src/.env",
        "a\\b",
    ] {
        assert!(!file_allowed(path));
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a");
    std::fs::write(&file, "ok").unwrap();
    assert_eq!(read_file(dir.path(), "a").as_deref(), Some("ok"));
    std::fs::write(&file, vec![1; 65537]).unwrap();
    assert!(read_file(dir.path(), "a").is_none());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(file, dir.path().join("b")).unwrap();
        assert!(read_file(dir.path(), "b").is_none());
    }
}

#[test]
fn credencial_exige_um_unico_projeto_sem_acesso_global() {
    let mut policy: Extensions = serde_json::from_value(serde_json::json!({
        "only_listed_projects": true,
        "projects": {"a": {"enabled": true,"credentials":{"demo":{"from":"env","var":"DEMO"}}}}
    }))
    .unwrap();
    assert!(policy.validate().is_ok());
    policy.only_listed_projects = false;
    assert!(policy.validate().is_err());
    policy.only_listed_projects = true;
    policy
        .projects
        .insert("b".into(), policy.projects["a"].clone());
    assert!(policy.validate().is_err());
    policy.projects.remove("b");
    policy.credentials = std::mem::take(&mut policy.projects.get_mut("a").unwrap().credentials);
    assert!(policy.validate().is_err());
}
