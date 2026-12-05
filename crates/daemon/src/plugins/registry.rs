//! Registro dos plugins: varre a pasta, lê os manifestos e guarda o que o usuário decidiu.
//!
//! - **Pasta:** `AV_PLUGINS_DIR` ou `<pasta do banco>/plugins`. Cada subpasta é um plugin, com o
//!   `plugin.toml` dentro e o `id` igual ao nome da pasta. Links simbólicos e pastas ocultas são
//!   ignorados na varredura (nada de seguir link para fora).
//! - **Estado** em `settings`, chave `plugin:<id>`: `{enabled, approved, approved_at, config}`. O
//!   estado que a tela vê sai da comparação com o manifesto atual:
//!   `invalid` (manifesto com erro) → `disabled` (padrão) → `enabled`, e `needs_approval` quando está
//!   ligado mas `command`, `network`, `scopes` ou `max_autonomy` mudaram desde a aprovação.
//! - **Ligar** exige o pedido trazer de volta as permissões que o usuário viu; se não baterem com o
//!   manifesto atual (ele mudou entre a tela e o clique), é conflito. Ligar cria `<plugin>/data` (0700),
//!   a única pasta gravável do plugin; o registro nunca a apaga.
//! - **Configuração** do plugin: conferida contra o esquema dele (`manifest::SettingsSchema`).
//!
//! Nada aqui executa o plugin: quem abre o processo é o hospedeiro (`host.rs`), que pergunta ao registro
//! o que está ligado e aprovado ([`Registry::approved`]) e preenche o estado de execução da lista.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use av_core::{Autonomy, Manager, ManagerError};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::manifest::{self, Manifest, SettingsSchema, clip};

/// Quantas subpastas a varredura olha, no máximo.
const MAX_PLUGINS: usize = 256;

/// Pasta dos plugins: `AV_PLUGINS_DIR` ou `plugins` ao lado do banco. `None` sem nenhum dos dois
/// (banco em memória nos testes): o registro fica vazio.
pub fn default_dir(db_path: &Path) -> Option<PathBuf> {
    dir_for(std::env::var_os("AV_PLUGINS_DIR"), db_path)
}

fn dir_for(env: Option<std::ffi::OsString>, db_path: &Path) -> Option<PathBuf> {
    if let Some(dir) = env.filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    db_path
        .parent()
        .filter(|_| !db_path.as_os_str().is_empty())
        .map(|p| p.join("plugins"))
}

fn setting_key(id: &str) -> String {
    format!("plugin:{id}")
}

// ------------------------------------------------------------------ tipos

/// O que fica em `settings` (`plugin:<id>`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    approved: Option<Approval>,
    #[serde(default)]
    approved_at: Option<DateTime<Utc>>,
    #[serde(default)]
    config: Map<String, Value>,
}

/// O que o usuário aprovou ao ligar. `version` é só registro: mudar a versão sem mudar o resto não
/// pede aprovação de novo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub network: bool,
    pub scopes: Vec<String>,
    #[serde(default)]
    pub max_autonomy: Option<Autonomy>,
    pub command: Vec<String>,
    pub version: String,
    /// O que o plugin oferecia quando foi aprovado (`events`, `tools`, `work_items`). Passar a oferecer
    /// ferramentas aos agents ou itens à tela muda o alcance dele, então também pede nova aprovação.
    #[serde(default)]
    pub contributes: Vec<String>,
}

/// As contribuições do manifesto que entram na aprovação, em ordem fixa.
fn contributions(m: &Manifest) -> Vec<String> {
    let c = &m.contributes;
    [("events", c.events), ("tools", c.tools), ("work_items", c.work_items.is_some())]
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(name, _)| name.to_owned())
        .collect()
}

/// Corpo de `POST /api/plugins/{id}/enable`: as permissões que a tela mostrou.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnableRequest {
    pub network: bool,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub max_autonomy: Option<Autonomy>,
    pub command: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginStatus {
    /// Manifesto com erro (a mensagem vem em `error`).
    Invalid,
    /// Padrão de um plugin novo, ou desligado pelo usuário.
    Disabled,
    /// Estava ligado, mas o manifesto mudou o que pede: precisa de nova aprovação.
    NeedsApproval,
    Enabled,
}

/// Estado de execução, que o hospedeiro (`host.rs`) mantém. Um plugin que nunca subiu (desligado, ou sob
/// demanda e ainda não chamado) fica `not_started`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runtime {
    NotStarted,
    /// Abrindo o processo ou esperando a resposta do `initialize` (ou esperando para reiniciar).
    Starting,
    Running,
    /// Não pode rodar aqui (sem sandbox, interpretador fora do sandbox...): nada foi executado.
    Blocked(String),
    /// Falhou ao iniciar ou caiu vezes demais; fica assim até o usuário desligar e ligar.
    Crashed(String),
    /// Parou: ocioso (sob demanda), ou caiu e espera a próxima chamada.
    Stopped,
}

/// O nome do estado, como vai na API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeState {
    NotStarted,
    Starting,
    Running,
    Blocked,
    Crashed,
    Stopped,
}

impl Runtime {
    pub fn state(&self) -> RuntimeState {
        match self {
            Runtime::NotStarted => RuntimeState::NotStarted,
            Runtime::Starting => RuntimeState::Starting,
            Runtime::Running => RuntimeState::Running,
            Runtime::Blocked(_) => RuntimeState::Blocked,
            Runtime::Crashed(_) => RuntimeState::Crashed,
            Runtime::Stopped => RuntimeState::Stopped,
        }
    }

    /// O motivo, em `blocked` e `crashed`.
    pub fn reason(&self) -> Option<&str> {
        match self {
            Runtime::Blocked(reason) | Runtime::Crashed(reason) => Some(reason),
            _ => None,
        }
    }
}

/// Um plugin na lista de `GET /api/plugins`.
#[derive(Debug, Clone, Serialize)]
pub struct PluginInfo {
    /// O nome da pasta (cortado, se o plugin for inválido).
    pub id: String,
    pub status: PluginStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Pasta do plugin.
    pub dir: String,
    /// Manifesto validado (sem ele, o plugin é `invalid`). `permissions` é o que ele pede.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifest: Option<Manifest>,
    /// Tem esquema de configurações.
    pub has_settings: bool,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved: Option<Approval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<DateTime<Utc>>,
    /// Em `needs_approval`: o que mudou desde a aprovação (`command`, `network`, `scopes`, `max_autonomy`).
    pub changes: Vec<&'static str>,
    /// Estado de execução (preenchido pelo hospedeiro; ver [`PluginInfo::set_runtime`]).
    pub runtime: RuntimeState,
    /// Motivo, quando `runtime` é `blocked` ou `crashed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_reason: Option<String>,
}

impl PluginInfo {
    pub fn set_runtime(&mut self, runtime: &Runtime) {
        self.runtime = runtime.state();
        self.runtime_reason = runtime.reason().map(str::to_owned);
    }
}

/// `GET`/`PUT /api/plugins/{id}/config`.
#[derive(Debug, Clone, Serialize)]
pub struct PluginConfig {
    pub schema: Option<SettingsSchema>,
    pub values: Map<String, Value>,
}

/// Uma linha do log de um plugin (`GET /api/plugins/{id}/logs`; ver `logs.rs`).
#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    pub at: DateTime<Utc>,
    /// `stderr` (saída de erro do processo), `plugin` (método `log` do protocolo) ou `host` (avisos do
    /// próprio hospedeiro: subiu, caiu, linha inválida...).
    pub stream: String,
    /// Nível do método `log` (`debug`, `info`, `warn`, `error`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    pub line: String,
}

/// Um plugin ligado e com a aprovação batendo com o manifesto atual: o que o hospedeiro pode subir.
#[derive(Debug, Clone)]
pub struct ApprovedPlugin {
    pub manifest: Manifest,
    /// Pasta do plugin (só leitura para ele).
    pub dir: PathBuf,
    /// `<dir>/data`, a única pasta gravável dele.
    pub data_dir: PathBuf,
    /// Configuração efetiva (com os padrões do esquema).
    pub config: Map<String, Value>,
}

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("plugin não encontrado: {0}")]
    NotFound(String),
    /// Pedido inválido (400).
    #[error("{0}")]
    Invalid(String),
    /// O manifesto atual tem erro (409).
    #[error("manifesto inválido: {0}")]
    ManifestInvalid(String),
    /// As permissões aprovadas não batem com o manifesto atual (409).
    #[error("as permissões aprovadas não batem com as do manifesto atual")]
    ApprovalMismatch,
    #[error("{0}")]
    Io(String),
    #[error(transparent)]
    Manager(#[from] ManagerError),
}

impl PluginError {
    pub fn code(&self) -> &'static str {
        match self {
            PluginError::NotFound(_) => "plugin_not_found",
            PluginError::Invalid(_) => "invalid",
            PluginError::ManifestInvalid(_) => "plugin_invalid",
            PluginError::ApprovalMismatch => "approval_mismatch",
            PluginError::Io(_) => "internal",
            PluginError::Manager(e) => e.code(),
        }
    }
}

// ------------------------------------------------------------------ registro

pub struct Registry {
    dir: Option<PathBuf>,
    is_known_scope: fn(&str) -> bool,
    /// Serializa ler-mudar-gravar do estado (ligar, desligar, configurar).
    write: Mutex<()>,
}

impl Registry {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self::with_scopes(dir, super::is_known_scope)
    }

    pub fn with_scopes(dir: Option<PathBuf>, is_known_scope: fn(&str) -> bool) -> Self {
        Self { dir, is_known_scope, write: Mutex::new(()) }
    }

    /// Pasta dos plugins (pode não existir ainda).
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Todos os plugins da pasta, em ordem de `id`. Pasta ausente: lista vazia.
    pub fn list(&self, manager: &Manager) -> Result<Vec<PluginInfo>, PluginError> {
        let mut out = Vec::new();
        for folder in self.folders()? {
            let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
            let stored = if manifest::valid_id(&name) { load_stored(manager, &name)? } else { Stored::default() };
            out.push(self.info(clip(&name, 64), &folder, &stored));
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    #[cfg(test)]
    pub fn get(&self, manager: &Manager, id: &str) -> Result<PluginInfo, PluginError> {
        let folder = self.folder(id)?;
        Ok(self.info(id.to_owned(), &folder, &load_stored(manager, id)?))
    }

    /// Liga o plugin com as permissões que o usuário aprovou; elas precisam ser as do manifesto atual.
    pub fn enable(&self, manager: &Manager, id: &str, request: EnableRequest) -> Result<PluginInfo, PluginError> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let folder = self.folder(id)?;
        let manifest = self.manifest(&folder)?;
        let seen = super::Permissions {
            network: request.network,
            scopes: request.scopes,
            max_autonomy: request.max_autonomy,
        }
        .normalized();
        if seen != manifest.permissions || request.command != manifest.command {
            return Err(PluginError::ApprovalMismatch);
        }
        ensure_data_dir(&folder)?;
        let mut stored = load_stored(manager, id)?;
        stored.enabled = true;
        stored.approved = Some(approval_of(&manifest));
        stored.approved_at = Some(Utc::now());
        manager.save_setting(&setting_key(id), &stored)?;
        Ok(self.info(id.to_owned(), &folder, &stored))
    }

    /// Desliga. A aprovação antiga fica registrada, mas ligar de novo pede as permissões outra vez.
    pub fn disable(&self, manager: &Manager, id: &str) -> Result<PluginInfo, PluginError> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let folder = self.folder(id)?;
        let mut stored = load_stored(manager, id)?;
        stored.enabled = false;
        manager.save_setting(&setting_key(id), &stored)?;
        Ok(self.info(id.to_owned(), &folder, &stored))
    }

    pub fn config(&self, manager: &Manager, id: &str) -> Result<PluginConfig, PluginError> {
        let folder = self.folder(id)?;
        let manifest = self.manifest(&folder)?;
        let stored = load_stored(manager, id)?;
        let values = manifest
            .settings_schema
            .as_ref()
            .map(|schema| schema.effective(&stored.config))
            .unwrap_or_default();
        Ok(PluginConfig { schema: manifest.settings_schema, values })
    }

    pub fn set_config(&self, manager: &Manager, id: &str, values: Map<String, Value>) -> Result<PluginConfig, PluginError> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let folder = self.folder(id)?;
        let manifest = self.manifest(&folder)?;
        let Some(schema) = manifest.settings_schema else {
            if values.is_empty() {
                return Ok(PluginConfig { schema: None, values });
            }
            return Err(PluginError::Invalid("este plugin não tem configurações".into()));
        };
        let values = schema.validate_values(&values).map_err(PluginError::Invalid)?;
        let mut stored = load_stored(manager, id)?;
        stored.config = values.clone();
        manager.save_setting(&setting_key(id), &stored)?;
        Ok(PluginConfig { schema: Some(schema), values })
    }

    /// Erro `NotFound` se o plugin não está na pasta.
    pub fn exists(&self, id: &str) -> Result<(), PluginError> {
        self.folder(id).map(|_| ())
    }

    /// Os plugins que o hospedeiro pode subir: ligados, com manifesto válido e a aprovação batendo.
    pub fn approved(&self, manager: &Manager) -> Result<Vec<ApprovedPlugin>, PluginError> {
        let mut out = Vec::new();
        for folder in self.folders()? {
            let Some(id) = folder.file_name().and_then(|n| n.to_str()).filter(|n| manifest::valid_id(n)) else {
                continue;
            };
            if let Some(plugin) = self.approved_one(manager, id, &folder)? {
                out.push(plugin);
            }
        }
        out.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        Ok(out)
    }

    /// "Este plugin está ligado e aprovado?" Devolve o que o hospedeiro precisa para subi-lo.
    pub fn approved_plugin(&self, manager: &Manager, id: &str) -> Result<Option<ApprovedPlugin>, PluginError> {
        let folder = self.folder(id)?;
        self.approved_one(manager, id, &folder)
    }

    fn approved_one(&self, manager: &Manager, id: &str, folder: &Path) -> Result<Option<ApprovedPlugin>, PluginError> {
        let stored = load_stored(manager, id)?;
        if !stored.enabled {
            return Ok(None);
        }
        let Ok(manifest) = manifest::load(folder, &self.is_known_scope) else { return Ok(None) };
        if !stored.approved.as_ref().is_some_and(|a| changes(a, &manifest).is_empty()) {
            return Ok(None);
        }
        let config = manifest
            .settings_schema
            .as_ref()
            .map(|schema| schema.effective(&stored.config))
            .unwrap_or_default();
        Ok(Some(ApprovedPlugin { dir: folder.to_owned(), data_dir: folder.join("data"), manifest, config }))
    }

    fn manifest(&self, folder: &Path) -> Result<Manifest, PluginError> {
        manifest::load(folder, &self.is_known_scope).map_err(PluginError::ManifestInvalid)
    }

    fn info(&self, id: String, folder: &Path, stored: &Stored) -> PluginInfo {
        let loaded = manifest::load(folder, &self.is_known_scope);
        let (status, changes) = match (&loaded, stored.enabled, &stored.approved) {
            (Err(_), _, _) => (PluginStatus::Invalid, Vec::new()),
            (Ok(_), false, _) => (PluginStatus::Disabled, Vec::new()),
            (Ok(m), true, Some(approved)) => {
                let changed = changes(approved, m);
                (if changed.is_empty() { PluginStatus::Enabled } else { PluginStatus::NeedsApproval }, changed)
            }
            (Ok(_), true, None) => (PluginStatus::NeedsApproval, Vec::new()),
        };
        let (manifest, error) = match loaded {
            Ok(m) => (Some(m), None),
            Err(e) => (None, Some(e)),
        };
        PluginInfo {
            id,
            status,
            error,
            dir: folder.display().to_string(),
            has_settings: manifest.as_ref().is_some_and(|m| m.settings_schema.is_some()),
            manifest,
            enabled: stored.enabled,
            approved: stored.approved.clone(),
            approved_at: stored.approved_at,
            changes,
            runtime: RuntimeState::NotStarted,
            runtime_reason: None,
        }
    }

    /// A pasta de um plugin pelo `id` (conferido antes de tocar no disco).
    fn folder(&self, id: &str) -> Result<PathBuf, PluginError> {
        let not_found = || PluginError::NotFound(clip(id, 64));
        if !manifest::valid_id(id) {
            return Err(not_found());
        }
        let folder = self.dir.as_ref().ok_or_else(not_found)?.join(id);
        match std::fs::symlink_metadata(&folder) {
            Ok(meta) if meta.is_dir() => Ok(folder),
            _ => Err(not_found()),
        }
    }

    /// Subpastas da pasta dos plugins: sem links simbólicos, sem pastas ocultas, até [`MAX_PLUGINS`].
    fn folders(&self) -> Result<Vec<PathBuf>, PluginError> {
        let Some(dir) = &self.dir else { return Ok(Vec::new()) };
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(PluginError::Io(format!("não deu para ler a pasta dos plugins: {e}"))),
        };
        let mut out: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|entry| {
                // `file_type` da entrada não segue link: um link para uma pasta não conta.
                entry.file_type().is_ok_and(|t| t.is_dir())
                    && entry.file_name().to_str().is_some_and(|n| !n.starts_with('.'))
            })
            .map(|entry| entry.path())
            .collect();
        out.sort();
        out.truncate(MAX_PLUGINS);
        Ok(out)
    }
}

fn load_stored(manager: &Manager, id: &str) -> Result<Stored, PluginError> {
    Ok(manager.load_setting::<Option<Stored>>(&setting_key(id))?.unwrap_or_default())
}

fn approval_of(m: &Manifest) -> Approval {
    Approval {
        network: m.permissions.network,
        scopes: m.permissions.scopes.clone(),
        max_autonomy: m.permissions.max_autonomy,
        command: m.command.clone(),
        version: m.version.clone(),
        contributes: contributions(m),
    }
}

/// O que mudou no manifesto desde a aprovação, entre o que pede aprovação de novo.
fn changes(approved: &Approval, m: &Manifest) -> Vec<&'static str> {
    let mut scopes = approved.scopes.clone();
    scopes.sort();
    scopes.dedup();
    let mut out = Vec::new();
    if approved.command != m.command {
        out.push("command");
    }
    if approved.network != m.permissions.network {
        out.push("network");
    }
    if scopes != m.permissions.scopes {
        out.push("scopes");
    }
    if approved.max_autonomy != m.permissions.max_autonomy {
        out.push("max_autonomy");
    }
    if approved.contributes != contributions(m) {
        out.push("contributes");
    }
    out
}

/// Cria `<plugin>/data` com modo 0700 (ou acerta o modo, se já existe). Link ou arquivo ali é erro.
fn ensure_data_dir(folder: &Path) -> Result<PathBuf, PluginError> {
    let data = folder.join("data");
    match std::fs::symlink_metadata(&data) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            return Err(PluginError::ManifestInvalid("`data` na pasta do plugin precisa ser uma pasta (sem link simbólico)".into()));
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder
                .create(&data)
                .map_err(|e| PluginError::Io(format!("não deu para criar a pasta data: {e}")))?;
        }
        Err(e) => return Err(PluginError::Io(format!("não deu para ler a pasta data: {e}"))),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| PluginError::Io(format!("não deu para ajustar a pasta data: {e}")))?;
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MANIFESTO: &str = r#"
id = "ID"
name = "Plugin ID"
version = "0.1.0"
api = 1
command = ["bin/plugin"]

[contributes]
events = true
settings = "settings.schema.json"

[permissions]
network = false
scopes = ["tasks:read", "tasks:write"]
max_autonomy = "edit"
"#;

    const ESQUEMA: &str = r#"{"fields": [
        {"key": "limit", "label": "Limite", "type": "number", "default": 3},
        {"key": "mode", "label": "Modo", "type": "select", "options": [{"value": "a", "label": "A"}, {"value": "b", "label": "B"}]}
    ]}"#;

    fn escrever(base: &Path, id: &str, manifesto: &str) -> PathBuf {
        let dir = base.join(id);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin/plugin"), "#!/bin/sh\n").unwrap();
        std::fs::write(dir.join("settings.schema.json"), ESQUEMA).unwrap();
        std::fs::write(dir.join(manifest::MANIFEST_FILE), manifesto.replace("ID", id)).unwrap();
        dir
    }

    fn manager() -> Manager {
        Manager::new(av_core::Store::in_memory().unwrap()).unwrap()
    }

    fn pedido(scopes: &[&str], autonomy: Option<Autonomy>) -> EnableRequest {
        EnableRequest {
            network: false,
            scopes: scopes.iter().map(|s| s.to_string()).collect(),
            max_autonomy: autonomy,
            command: vec!["bin/plugin".into()],
        }
    }

    #[test]
    fn pasta_vem_do_ambiente_ou_do_lado_do_banco() {
        let db = Path::new("/dados/agent-vision/agent-vision.db");
        assert_eq!(dir_for(None, db), Some(PathBuf::from("/dados/agent-vision/plugins")));
        assert_eq!(dir_for(Some("/outra".into()), db), Some(PathBuf::from("/outra")));
        assert_eq!(dir_for(Some("".into()), db), Some(PathBuf::from("/dados/agent-vision/plugins")));
        assert_eq!(dir_for(None, Path::new("")), None);
    }

    #[test]
    fn pasta_vazia_ou_ausente_da_lista_vazia() {
        let tmp = tempfile::tempdir().unwrap();
        let m = manager();
        assert!(Registry::new(Some(tmp.path().join("nao-existe"))).list(&m).unwrap().is_empty());
        assert!(Registry::new(Some(tmp.path().to_owned())).list(&m).unwrap().is_empty());
        assert!(Registry::new(None).list(&m).unwrap().is_empty());
    }

    #[test]
    fn invalido_aparece_ao_lado_do_valido() {
        let tmp = tempfile::tempdir().unwrap();
        escrever(tmp.path(), "bom", MANIFESTO);
        escrever(tmp.path(), "ruim", &MANIFESTO.replace("api = 1", "api = 9"));
        std::fs::create_dir(tmp.path().join(".oculta")).unwrap();
        std::fs::write(tmp.path().join("arquivo-solto"), "").unwrap();
        let list = Registry::new(Some(tmp.path().to_owned())).list(&manager()).unwrap();
        assert_eq!(list.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["bom", "ruim"]);
        assert_eq!(list[0].status, PluginStatus::Disabled);
        assert!(list[0].manifest.is_some() && list[0].has_settings);
        assert_eq!(list[1].status, PluginStatus::Invalid);
        assert!(list[1].error.as_deref().unwrap().contains("api"));
        assert_eq!(list[0].runtime, RuntimeState::NotStarted);
    }

    #[test]
    fn link_simbolico_na_pasta_dos_plugins_e_ignorado() {
        let tmp = tempfile::tempdir().unwrap();
        let fora = tempfile::tempdir().unwrap();
        escrever(fora.path(), "fora", MANIFESTO);
        let plugins = tmp.path().join("plugins");
        std::fs::create_dir(&plugins).unwrap();
        if !av_fake_cli::symlink(&fora.path().join("fora"), &plugins.join("fora")) {
            return;
        }
        let registry = Registry::new(Some(plugins));
        assert!(registry.list(&manager()).unwrap().is_empty());
        assert!(matches!(registry.get(&manager(), "fora"), Err(PluginError::NotFound(_))));
    }

    #[test]
    fn ciclo_desligado_ligado_manifesto_alterado_pede_aprovacao() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = escrever(tmp.path(), "fluxo", MANIFESTO);
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let m = manager();
        assert_eq!(registry.get(&m, "fluxo").unwrap().status, PluginStatus::Disabled);
        assert!(registry.approved(&m).unwrap().is_empty());

        // Ordem dos escopos não importa.
        let ligado = registry.enable(&m, "fluxo", pedido(&["tasks:write", "tasks:read"], Some(Autonomy::Edit))).unwrap();
        assert_eq!(ligado.status, PluginStatus::Enabled);
        assert!(ligado.approved_at.is_some());
        assert_eq!(ligado.approved.as_ref().unwrap().version, "0.1.0");
        let data = dir.join("data");
        assert!(data.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
        }
        let aprovados = registry.approved(&m).unwrap();
        assert_eq!(aprovados.len(), 1);
        assert_eq!(aprovados[0].data_dir, data);
        assert_eq!(aprovados[0].config.get("limit"), Some(&json!(3)));

        // Só a versão mudou: continua ligado.
        let manifesto = MANIFESTO.replace("0.1.0", "0.2.0");
        std::fs::write(dir.join("plugin.toml"), manifesto.replace("ID", "fluxo")).unwrap();
        assert_eq!(registry.get(&m, "fluxo").unwrap().status, PluginStatus::Enabled);

        // Passou a oferecer ferramentas aos agents: o alcance mudou, pede aprovação de novo.
        let com_ferramentas = manifesto.replace("events = true", "events = true\ntools = true");
        std::fs::write(dir.join("plugin.toml"), com_ferramentas.replace("ID", "fluxo")).unwrap();
        let mudou = registry.get(&m, "fluxo").unwrap();
        assert_eq!(mudou.status, PluginStatus::NeedsApproval);
        assert_eq!(mudou.changes, vec!["contributes"]);
        assert!(registry.approved(&m).unwrap().is_empty());
        std::fs::write(dir.join("plugin.toml"), manifesto.replace("ID", "fluxo")).unwrap();
        assert_eq!(registry.get(&m, "fluxo").unwrap().status, PluginStatus::Enabled);

        // Pediu rede: volta para aprovação, e o hospedeiro não o vê mais.
        let manifesto = manifesto.replace("network = false", "network = true");
        std::fs::write(dir.join("plugin.toml"), manifesto.replace("ID", "fluxo")).unwrap();
        let info = registry.get(&m, "fluxo").unwrap();
        assert_eq!(info.status, PluginStatus::NeedsApproval);
        assert_eq!(info.changes, ["network"]);
        assert!(registry.approved(&m).unwrap().is_empty());
        assert!(registry.approved_plugin(&m, "fluxo").unwrap().is_none());

        // Aprovar de novo com o que a tela mostra agora.
        let mut novo = pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Edit));
        novo.network = true;
        assert_eq!(registry.enable(&m, "fluxo", novo).unwrap().status, PluginStatus::Enabled);

        // Desligar mantém a pasta data.
        assert_eq!(registry.disable(&m, "fluxo").unwrap().status, PluginStatus::Disabled);
        assert!(data.is_dir());
        assert!(registry.approved(&m).unwrap().is_empty());
    }

    #[test]
    fn mudar_escopo_comando_ou_autonomia_pede_aprovacao() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = escrever(tmp.path(), "fluxo", MANIFESTO);
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let m = manager();
        registry.enable(&m, "fluxo", pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Edit))).unwrap();
        let alterado = MANIFESTO
            .replace("max_autonomy = \"edit\"", "max_autonomy = \"full\"")
            .replace("\"tasks:read\", ", "\"tasks:read\", \"tasks:delete\", ")
            .replace("[\"bin/plugin\"]", "[\"bin/plugin\", \"--x\"]");
        std::fs::write(dir.join("plugin.toml"), alterado.replace("ID", "fluxo")).unwrap();
        let info = registry.get(&m, "fluxo").unwrap();
        assert_eq!(info.status, PluginStatus::NeedsApproval);
        assert_eq!(info.changes, ["command", "scopes", "max_autonomy"]);
    }

    #[test]
    fn ligar_com_permissoes_diferentes_e_conflito() {
        let tmp = tempfile::tempdir().unwrap();
        escrever(tmp.path(), "fluxo", MANIFESTO);
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let m = manager();
        for errado in [
            pedido(&["tasks:read"], Some(Autonomy::Edit)),
            pedido(&["tasks:read", "tasks:write"], Some(Autonomy::ReadOnly)),
            EnableRequest { network: true, ..pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Edit)) },
            EnableRequest { command: vec!["outro".into()], ..pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Edit)) },
        ] {
            assert!(matches!(registry.enable(&m, "fluxo", errado), Err(PluginError::ApprovalMismatch)));
        }
        assert_eq!(registry.get(&m, "fluxo").unwrap().status, PluginStatus::Disabled);
        assert!(!tmp.path().join("fluxo/data").exists());
    }

    #[test]
    fn ligar_plugin_invalido_ou_inexistente_falha() {
        let tmp = tempfile::tempdir().unwrap();
        escrever(tmp.path(), "ruim", &MANIFESTO.replace("api = 1", "api = 9"));
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let m = manager();
        let ok = pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Edit));
        assert!(matches!(registry.enable(&m, "ruim", ok.clone()), Err(PluginError::ManifestInvalid(_))));
        assert!(matches!(registry.enable(&m, "nada", ok.clone()), Err(PluginError::NotFound(_))));
        assert!(matches!(registry.enable(&m, "..", ok), Err(PluginError::NotFound(_))));
    }

    #[test]
    fn configuracao_e_conferida_contra_o_esquema() {
        let tmp = tempfile::tempdir().unwrap();
        escrever(tmp.path(), "fluxo", MANIFESTO);
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let m = manager();
        let inicial = registry.config(&m, "fluxo").unwrap();
        assert_eq!(inicial.schema.as_ref().unwrap().fields.len(), 2);
        assert_eq!(Value::Object(inicial.values), json!({ "limit": 3 }));

        let obj = |v: Value| v.as_object().unwrap().clone();
        let salvo = registry.set_config(&m, "fluxo", obj(json!({ "limit": 7, "mode": "b" }))).unwrap();
        assert_eq!(Value::Object(salvo.values), json!({ "limit": 7, "mode": "b" }));
        assert_eq!(Value::Object(registry.config(&m, "fluxo").unwrap().values), json!({ "limit": 7, "mode": "b" }));

        assert!(matches!(registry.set_config(&m, "fluxo", obj(json!({ "mode": "z" }))), Err(PluginError::Invalid(_))));
        assert!(matches!(registry.set_config(&m, "fluxo", obj(json!({ "senha": "x" }))), Err(PluginError::Invalid(_))));
        // A configuração não liga nem desliga o plugin.
        assert_eq!(registry.get(&m, "fluxo").unwrap().status, PluginStatus::Disabled);
    }
}
