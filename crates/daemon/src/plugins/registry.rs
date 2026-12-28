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
//! - **Origem:** a aprovação guarda o resumo do conteúdo da pasta ([`super::digest`], sem `data/`), e a lista
//!   mostra o atual. Mudança ou ausência do resumo bloqueia plugins privilegiados até nova aprovação.
//!
//! Nada aqui executa o plugin: quem abre o processo é o hospedeiro (`host.rs`), que pergunta ao registro
//! o que está ligado e aprovado ([`Registry::approved`]) e preenche o estado de execução da lista.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use av_core::{Autonomy, Manager, ManagerError};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::embedded::{self, Embedded};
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
    /// Consentimento separado, nunca inferido de uma aprovação antiga ou feita no Linux.
    #[serde(default)]
    windows_trusted: bool,
    #[serde(default)]
    generation: uuid::Uuid,
    #[serde(default)]
    extensions: super::extensions::Extensions,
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
    /// Resumo do conteúdo da pasta na aprovação (`sha256:...`). Só registro: aprovações antigas não têm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

/// As contribuições do manifesto que entram na aprovação, em ordem fixa.
fn contributions(m: &Manifest) -> Vec<String> {
    let c = &m.contributes;
    let old = [("events", c.events), ("tools", c.tools), ("work_items", c.work_items.is_some())];
    let old = old.into_iter().filter(|(_, on)| *on).map(|(name, _)| name.to_owned());
    // Um provedor novo ou com mais capacidades recebe mais do que o aprovado: código de pull requests, por exemplo.
    let provided = m.provides.iter().filter(|_| c.work_items.is_none()).flat_map(|p| &p.capabilities);
    let provided = provided.filter_map(|c| Some(format!("provides:{}", serde_json::to_value(c).ok()?.as_str()?)));
    old.chain(provided).collect()
}

/// Corpo de `POST /api/plugins/{id}/enable`: as permissões que a tela mostrou.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnableRequest {
    #[serde(default)]
    pub windows_trusted: bool,
    #[serde(default)]
    pub digest: Option<String>,
    pub network: bool,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub max_autonomy: Option<Autonomy>,
    pub command: Vec<String>,
    /// Os ids das ações de interface do manifesto (`contributes.actions`) que já ficam liberadas ao ligar.
    /// Exige o resumo apresentado ao usuário. O resto das extensões começa vazio.
    #[serde(default)]
    pub actions: Vec<String>,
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<super::extensions::Action>,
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
    /// Já vem com o app: não tem pasta, aprovação nem remoção.
    pub embedded: bool,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved: Option<Approval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<DateTime<Utc>>,
    /// Em `needs_approval`: o que mudou desde a aprovação (`command`, `network`, `scopes`, `max_autonomy`).
    pub changes: Vec<&'static str>,
    /// Resumo do conteúdo atual da pasta (`sha256:...`, sem `data/`); `None` se não deu para ler.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// A aprovação tem um resumo e o conteúdo atual é outro (o manifesto pode ser o mesmo).
    pub content_changed: bool,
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
    pub windows_trusted: bool,
    pub generation: uuid::Uuid,
    pub extensions: super::extensions::Extensions,
    pub manifest: Manifest,
    /// Pasta do plugin (só leitura para ele).
    pub dir: PathBuf,
    /// `<dir>/data`, a única pasta gravável dele.
    pub data_dir: PathBuf,
    /// Configuração efetiva (com os padrões do esquema).
    pub config: Map<String, Value>,
    /// Resumo do conteúdo da pasta agora (o hospedeiro reinicia quando ele muda).
    pub digest: Option<String>,
    /// Um plugin que já vem com o app, no lugar de um processo.
    pub embedded: bool,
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
    /// Já existe um plugin com esse id na pasta (409).
    #[error("o plugin {0} já está instalado")]
    AlreadyInstalled(String),
    /// O pedido não vale para um plugin que já vem com o app (400).
    #[error("o plugin {0} já vem com o app: só dá para ligar, desligar e configurar")]
    Embedded(String),
    /// O pedido só vale para um plugin ligado e aprovado (409).
    #[error("o plugin {0} não está ligado (ou precisa de nova aprovação)")]
    NotEnabled(String),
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
            PluginError::NotEnabled(_) => "plugin_not_enabled",
            PluginError::AlreadyInstalled(_) => "plugin_already_installed",
            PluginError::Embedded(_) => "plugin_embedded",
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

    /// Instalação oficial é sempre nova e desligada, mesmo se sobrou aprovação
    /// no banco depois de uma remoção manual. A troca de pasta só ocorre após validar.
    pub fn install_official(&self, manager: &Manager, id: &str) -> Result<PluginInfo, PluginError> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let dir = self.dir().ok_or_else(|| PluginError::Io("pasta de plugins indisponível".into()))?;
        let staging = super::catalog::stage(dir, id)?;
        self.finish_official(manager, id, &staging)
    }

    fn finish_official(&self, manager: &Manager, id: &str, staging: &super::dev::Staging) -> Result<PluginInfo, PluginError> {
        let source = staging.root.join(id);
        let target = self.dir().ok_or_else(|| PluginError::Io("pasta de plugins indisponível".into()))?.join(id);
        // Já instalado antes do manifesto: a resposta não depende de o programa do plugin existir nesta máquina.
        if std::fs::symlink_metadata(&target).is_ok() {
            let old = digest_of(&target).is_some_and(|d| super::catalog::was_official(id, &d));
            return if old { self.update_official(manager, id, &source, &target) } else { Err(PluginError::AlreadyInstalled(clip(id, 64))) };
        }
        if self.manifest(&source)?.id != id {
            return Err(PluginError::Invalid("id inválido".into()));
        }
        let stored = Stored { config: load_stored(manager, id)?.config, ..Default::default() };
        // Grava o estado só depois de a pasta estar no lugar: se a troca falhar, a aprovação antiga fica.
        std::fs::rename(source, &target).map_err(|e| PluginError::Io(e.to_string()))?;
        manager.save_setting(&setting_key(id), &stored)?;
        Ok(self.info(id.to_owned(), &target, &stored))
    }

    /// Troca o pacote instalado pelo que o app traz, com a `data/`, a configuração e as permissões adicionais. A aprovação
    /// passa ao conteúdo novo só se o manifesto pede o mesmo: o pacote é do próprio app, e o que mudou é o código dele.
    /// Quem chama já conferiu que a pasta é um pacote oficial de antes: a que o usuário fez ou mexeu nunca é trocada.
    fn update_official(&self, manager: &Manager, id: &str, source: &Path, target: &Path) -> Result<PluginInfo, PluginError> {
        let io = |e: std::io::Error| PluginError::Io(e.to_string());
        let mut stored = load_stored(manager, id)?;
        let manifest = self.manifest(source)?;
        // Quem estava valendo: sem aprovação, ou com a pasta mexida à mão, o usuário aprova de novo.
        let approved = self.approved_one(manager, id, target)?.is_some();
        let same = stored.approved.as_ref().is_some_and(|a| changes(a, &manifest).is_empty());
        let old = target.with_file_name(format!(".av-old-{}", uuid::Uuid::new_v4().simple()));
        std::fs::rename(target, &old).map_err(io)?;
        if let Err(e) = std::fs::rename(source, target) {
            std::fs::rename(&old, target).map_err(io)?;
            return Err(io(e));
        }
        let data = old.join("data");
        if data.is_dir()
            && let Err(e) = std::fs::rename(&data, target.join("data"))
        {
            // Sem o estado do plugin, a troca não vale: volta tudo (no Windows, um arquivo aberto impede a mudança).
            std::fs::rename(target, source).and_then(|()| std::fs::rename(&old, target)).map_err(io)?;
            return Err(io(e));
        }
        // Só arquivos do pacote antigo: o estado do plugin já está no lugar novo.
        let _ = std::fs::remove_dir_all(&old);
        if approved && same {
            stored.approved = Some(Approval { digest: digest_of(target), ..approval_of(&manifest) });
        }
        stored.generation = uuid::Uuid::new_v4();
        manager.save_setting(&setting_key(id), &stored)?;
        Ok(self.info(id.to_owned(), target, &stored))
    }

    /// Atualiza, na subida do daemon, os pacotes oficiais que estavam como uma versão anterior do app os instalou. O que o
    /// usuário mexeu fica como está, sem trocar nada.
    pub fn update_unchanged_official(&self, manager: &Manager) {
        self.update_official_where(manager, super::catalog::was_official);
    }

    /// Tira da pasta os pacotes que viraram oficiais compilados, se ainda estão como o app os instalou. O que o usuário mexeu, ou
    /// guardou em `data/`, fica: aparece na lista como inválido, com o motivo.
    pub fn remove_retired(&self) {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let Some(dir) = self.dir() else { return };
        for id in embedded::all().iter().map(|e| e.manifest.id.as_str()).filter(|id| super::catalog::retired(id)) {
            let folder = dir.join(id);
            let is_folder = std::fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir());
            let has_data = std::fs::read_dir(folder.join("data")).is_ok_and(|mut entries| entries.next().is_some());
            if !is_folder || has_data || !digest_of(&folder).is_some_and(|d| super::catalog::was_official(id, &d)) {
                continue;
            }
            match std::fs::remove_dir_all(&folder) {
                Ok(()) => tracing::info!(plugin = id, "o pacote antigo saiu da pasta: o plugin agora vem com o app"),
                Err(e) => tracing::warn!(plugin = id, "não deu para tirar o pacote antigo da pasta: {e}"),
            }
        }
    }

    fn update_official_where(&self, manager: &Manager, was_official: impl Fn(&str, &str) -> bool) {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let Some(dir) = self.dir() else { return };
        for id in super::catalog::ids() {
            let target = dir.join(id);
            if !target.is_dir() || !digest_of(&target).is_some_and(|d| was_official(id, &d)) {
                continue;
            }
            let updated = super::catalog::stage(dir, id).and_then(|staging| self.update_official(manager, id, &staging.root.join(id), &target));
            match updated {
                Ok(_) => tracing::info!(plugin = id, "pacote oficial atualizado para o desta versão do app"),
                Err(e) => tracing::warn!(plugin = id, "não deu para atualizar o pacote oficial: {e}"),
            }
        }
    }

    /// Todos os plugins, em ordem de `id`: os que já vêm com o app e os da pasta. Pasta ausente: lista vazia.
    pub fn list(&self, manager: &Manager) -> Result<Vec<PluginInfo>, PluginError> {
        let mut out = Vec::new();
        for e in embedded::all() {
            out.push(embedded_info(e, &embedded_stored(manager, e)?));
        }
        for folder in self.folders()? {
            let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
            let stored = if manifest::valid_id(&name) { load_stored(manager, &name)? } else { Stored::default() };
            out.push(self.info(clip(&name, 64), &folder, &stored));
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    /// Um plugin da pasta, como na lista.
    pub fn get(&self, manager: &Manager, id: &str) -> Result<PluginInfo, PluginError> {
        if let Some(e) = embedded::get(id) {
            return Ok(embedded_info(e, &embedded_stored(manager, e)?));
        }
        let folder = self.folder(id)?;
        Ok(self.info(id.to_owned(), &folder, &load_stored(manager, id)?))
    }

    pub fn extensions(&self, manager: &Manager, id: &str, update: Option<super::extensions::Extensions>) -> Result<super::extensions::Extensions, PluginError> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let built_in = embedded::get(id).is_some();
        let plugin = self.approved_plugin(manager, id)?.ok_or_else(|| PluginError::NotEnabled(clip(id, 64)))?;
        let Some(mut policy) = update else { return Ok(plugin.extensions) };
        policy.validate()?;
        if built_in && policy != embedded_policy(policy.clone()) {
            return Err(PluginError::Embedded(id.to_owned()));
        }
        if !built_in && policy != Default::default() && plugin.digest.is_none() {
            return Err(PluginError::Invalid("não foi possível conferir a origem".into()));
        }
        for (key, project) in &mut policy.projects {
            let uuid = uuid::Uuid::parse_str(key).map_err(|_| PluginError::Invalid("projeto inválido".into()))?;
            manager.project(uuid)?;
            if uuid.to_string() != *key { return Err(PluginError::Invalid("use UUID canônico".into())); }
            if !project.config.is_empty() {
                let schema = plugin.manifest.settings_schema.as_ref().ok_or_else(|| PluginError::Invalid("plugin sem esquema".into()))?;
                project.config = schema.check_values(&project.config).map_err(PluginError::Invalid)?;
            }
        }
        let mut stored = match embedded::get(id) {
            Some(e) => embedded_stored(manager, e)?,
            None => load_stored(manager, id)?,
        };
        if !built_in && policy != Default::default() && stored.approved.as_ref().and_then(|a| a.digest.as_ref()) != plugin.digest.as_ref() {
            return Err(PluginError::ApprovalMismatch);
        }
        if policy.tools_without_preset && !plugin.manifest.contributes.tools {
            return Err(PluginError::Invalid("plugin sem ferramentas".into()));
        }
        if policy.tools_without_preset && !stored.extensions.tools_without_preset
            && self.approved(manager)?.iter().filter(|p| p.extensions.tools_without_preset).count() >= av_core::model::MAX_PLUGIN_TOOLS {
            return Err(PluginError::Invalid(format!("até {} plugins para tarefas sem preset", av_core::model::MAX_PLUGIN_TOOLS)));
        }
        if stored.extensions != policy { stored.generation = uuid::Uuid::new_v4(); }
        stored.extensions = policy.clone();
        manager.save_setting(&setting_key(id), &stored)?;
        Ok(policy)
    }

    /// Liga o plugin com as permissões que o usuário aprovou; elas precisam ser as do manifesto atual.
    pub fn enable(&self, manager: &Manager, id: &str, request: EnableRequest) -> Result<PluginInfo, PluginError> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = embedded::get(id) {
            return switch_embedded(manager, e, true);
        }
        let folder = self.folder(id)?;
        let manifest = self.manifest(&folder)?;
        let seen = super::Permissions {
            network: request.network,
            scopes: request.scopes,
            max_autonomy: request.max_autonomy,
        }
        .normalized();
        let digest = digest_of(&folder);
        if request.windows_trusted && (!cfg!(windows) || request.digest.is_none() || digest != request.digest) {
            return Err(PluginError::ApprovalMismatch);
        }
        if seen != manifest.permissions || request.command != manifest.command || (request.digest.is_some() && request.digest != digest) {
            return Err(PluginError::ApprovalMismatch);
        }
        if digest.is_none() && (manifest.permissions.network || !manifest.permissions.scopes.is_empty()) {
            // Sem o resumo, um plugin com permissões sensíveis ficaria sempre pedindo aprovação.
            return Err(PluginError::Io("não foi possível calcular o resumo da pasta do plugin (veja o log do daemon)".into()));
        }
        // Só ações que o manifesto declara: um id que não está nele quer dizer que o manifesto mudou no meio.
        let mut actions = Vec::new();
        for wanted in &request.actions {
            let action = manifest.contributes.actions.iter().find(|a| &a.id == wanted).ok_or(PluginError::ApprovalMismatch)?;
            if !actions.contains(action) {
                actions.push(action.clone());
            }
        }
        if !actions.is_empty() && request.digest.is_none() {
            return Err(PluginError::Invalid("informe o resumo da pasta exibido na aprovação para liberar ações".into()));
        }
        ensure_data_dir(&folder)?;
        let mut stored = load_stored(manager, id)?;
        stored.extensions = super::extensions::Extensions { actions, ..Default::default() };
        stored.generation = uuid::Uuid::new_v4();
        stored.enabled = true;
        stored.windows_trusted = request.windows_trusted;
        stored.approved = Some(Approval { digest, ..approval_of(&manifest) });
        stored.approved_at = Some(Utc::now());
        manager.save_setting(&setting_key(id), &stored)?;
        Ok(self.info(id.to_owned(), &folder, &stored))
    }

    /// Desliga. A aprovação antiga fica registrada, mas ligar de novo pede as permissões outra vez.
    pub fn disable(&self, manager: &Manager, id: &str) -> Result<PluginInfo, PluginError> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = embedded::get(id) {
            return switch_embedded(manager, e, false);
        }
        let folder = self.folder(id)?;
        let mut stored = load_stored(manager, id)?;
        stored.extensions = Default::default();
        stored.generation = uuid::Uuid::new_v4();
        stored.enabled = false;
        manager.save_setting(&setting_key(id), &stored)?;
        Ok(self.info(id.to_owned(), &folder, &stored))
    }

    pub fn config(&self, manager: &Manager, id: &str) -> Result<PluginConfig, PluginError> {
        let (manifest, stored) = self.with_stored(manager, id)?;
        let values = manifest
            .settings_schema
            .as_ref()
            .map(|schema| schema.effective(&stored.config))
            .unwrap_or_default();
        Ok(PluginConfig { schema: manifest.settings_schema, values })
    }

    pub fn set_config(&self, manager: &Manager, id: &str, values: Map<String, Value>) -> Result<PluginConfig, PluginError> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let (manifest, mut stored) = self.with_stored(manager, id)?;
        let Some(schema) = manifest.settings_schema else {
            if values.is_empty() {
                return Ok(PluginConfig { schema: None, values });
            }
            return Err(PluginError::Invalid("este plugin não tem configurações".into()));
        };
        schema.validate_values(&values).map_err(PluginError::Invalid)?;
        stored.config = schema.to_store(&values).map_err(PluginError::Invalid)?;
        manager.save_setting(&setting_key(id), &stored)?;
        let values = schema.effective(&stored.config);
        Ok(PluginConfig { schema: Some(schema), values })
    }

    fn with_stored(&self, manager: &Manager, id: &str) -> Result<(Manifest, Stored), PluginError> {
        if let Some(e) = embedded::get(id) {
            return Ok((e.manifest.clone(), embedded_stored(manager, e)?));
        }
        Ok((self.manifest(&self.folder(id)?)?, load_stored(manager, id)?))
    }

    /// Erro `NotFound` se o plugin não existe.
    pub fn exists(&self, id: &str) -> Result<(), PluginError> {
        if embedded::get(id).is_some() {
            return Ok(());
        }
        self.folder(id).map(|_| ())
    }

    /// Os plugins que o hospedeiro pode subir: ligados, com manifesto válido e a aprovação batendo.
    pub fn approved(&self, manager: &Manager) -> Result<Vec<ApprovedPlugin>, PluginError> {
        let mut out = approved_embedded(manager)?;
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

    /// Os provedores de fora que o usuário já aprovou, com o mesmo manifesto, e que agora não estão valendo.
    pub fn disabled_providers(&self, manager: &Manager, approved: &[ApprovedPlugin]) -> Result<Vec<Manifest>, PluginError> {
        let mut out = Vec::new();
        for folder in self.folders()? {
            let Some(id) = folder.file_name().and_then(|n| n.to_str()).filter(|n| manifest::valid_id(n)) else { continue };
            if approved.iter().any(|p| p.manifest.id == id) {
                continue;
            }
            let Some(old) = load_stored(manager, id)?.approved else { continue };
            if let Ok(manifest) = self.manifest(&folder)
                && manifest.provides.is_some()
                && changes(&old, &manifest).is_empty()
            {
                out.push(manifest);
            }
        }
        Ok(out)
    }

    /// "Este plugin está ligado e aprovado?" Devolve o que o hospedeiro precisa para subi-lo.
    pub fn approved_plugin(&self, manager: &Manager, id: &str) -> Result<Option<ApprovedPlugin>, PluginError> {
        if embedded::get(id).is_some() {
            return Ok(approved_embedded(manager)?.into_iter().find(|p| p.manifest.id == id));
        }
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
        let digest = digest_of(folder);
        if requires_approval(&stored, digest.as_ref()) { return Ok(None); }
        Ok(Some(ApprovedPlugin { windows_trusted: stored.windows_trusted, generation: stored.generation, extensions: stored.extensions, dir: folder.to_owned(), data_dir: folder.join("data"), manifest, config, digest, embedded: false }))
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
        // O resumo vale também para manifesto inválido: senão todo plugin inválido já aprovado
        // apareceria como "conteúdo mudou".
        let digest = digest_of(folder);
        let approved_digest = stored.approved.as_ref().and_then(|a| a.digest.as_ref());
        let content_changed = approved_digest.is_some_and(|a| digest.as_ref() != Some(a));
        let (status, changes) = if status == PluginStatus::Enabled && requires_approval(stored, digest.as_ref()) {
            (PluginStatus::NeedsApproval, vec!["digest"])
        } else { (status, changes) };
        PluginInfo {
            embedded: false,
            actions: if status == PluginStatus::Enabled { stored.extensions.actions.clone() } else { Vec::new() },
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
            digest,
            content_changed,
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

/// O estado de um plugin que já vem com o app. Ligado enquanto o usuário não desligar.
fn embedded_stored(manager: &Manager, e: &Embedded) -> Result<Stored, PluginError> {
    // Com uma aprovação, é o estado de um plugin de fora que usava este id antes de ele ser reservado.
    let stored = manager.load_setting::<Option<Stored>>(&setting_key(&e.manifest.id))?.filter(|s| s.approved.is_none());
    Ok(stored.unwrap_or_else(|| Stored { enabled: true, ..Default::default() }))
}

/// O que o usuário escolhe num oficial: em que projetos ele vale, com que configuração em cada um, e se as tarefas sem preset o
/// recebem. O resto das permissões adicionais existe para abrir o sandbox, que ele não tem.
fn embedded_policy(policy: super::extensions::Extensions) -> super::extensions::Extensions {
    let projects = policy.projects.into_iter().map(|(id, p)| (id, super::extensions::ProjectPolicy { read_files: Vec::new(), credentials: Default::default(), ..p }));
    super::extensions::Extensions {
        projects: projects.collect(),
        only_listed_projects: policy.only_listed_projects,
        tools_without_preset: policy.tools_without_preset,
        ..Default::default()
    }
}

fn embedded_info(e: &Embedded, stored: &Stored) -> PluginInfo {
    PluginInfo {
        actions: Vec::new(),
        id: e.manifest.id.clone(),
        status: if stored.enabled { PluginStatus::Enabled } else { PluginStatus::Disabled },
        error: None,
        dir: String::new(),
        manifest: Some(e.manifest.clone()),
        has_settings: e.manifest.settings_schema.is_some(),
        embedded: true,
        enabled: stored.enabled,
        approved: None,
        approved_at: None,
        changes: Vec::new(),
        digest: None,
        content_changed: false,
        runtime: RuntimeState::NotStarted,
        runtime_reason: None,
    }
}

fn switch_embedded(manager: &Manager, e: &Embedded, enabled: bool) -> Result<PluginInfo, PluginError> {
    let mut stored = embedded_stored(manager, e)?;
    stored.enabled = enabled;
    stored.generation = uuid::Uuid::new_v4();
    manager.save_setting(&setting_key(&e.manifest.id), &stored)?;
    Ok(embedded_info(e, &stored))
}

fn approved_embedded(manager: &Manager) -> Result<Vec<ApprovedPlugin>, PluginError> {
    let mut out = Vec::new();
    for e in embedded::all() {
        let stored = embedded_stored(manager, e)?;
        if stored.enabled {
            out.push(ApprovedPlugin {
                windows_trusted: false,
                generation: stored.generation,
                extensions: embedded_policy(stored.extensions),
                config: e.manifest.settings_schema.as_ref().map(|schema| schema.effective(&stored.config)).unwrap_or_default(),
                manifest: e.manifest.clone(),
                dir: PathBuf::new(),
                data_dir: PathBuf::new(),
                digest: None,
                embedded: true,
            });
        }
    }
    Ok(out)
}

/// Passa a configuração antiga do GitHub e do Azure DevOps (`integrations`) para os plugins deles, uma vez. A antiga
/// fica no banco: uma versão anterior do app ainda a lê.
pub fn migrate_integrations(manager: &Manager, enterprise_hosts: &[String]) -> Result<(), PluginError> {
    let old = manager.load_setting::<Option<Value>>("integrations")?;
    for e in embedded::all().iter().filter(|e| matches!(e.manifest.id.as_str(), "github" | "azure-devops")) {
        let key = setting_key(&e.manifest.id);
        if manager.load_setting::<Option<Stored>>(&key)?.is_some_and(|s| s.approved.is_none()) {
            continue;
        }
        let mut config = Map::new();
        let part = old.as_ref().map(|o| &o[if e.manifest.id == "github" { "github" } else { "azure_devops" }]).and_then(Value::as_object);
        for (name, value) in part.into_iter().flatten() {
            // "Desligado" ali só escondia a lista de itens; os pull requests e o CI continuavam.
            // "Todos os tipos" era o padrão, gravado mesmo por quem não escolheu. Sem o link do board, `auto` dá o mesmo.
            if name == "backlog" && value == "all" {
                continue;
            }
            config.insert(if name == "enabled" { "work_items".into() } else { name.clone() }, value.clone());
        }
        if e.manifest.id == "github" && !enterprise_hosts.is_empty() {
            config.insert("hosts".into(), enterprise_hosts.join(", ").into());
        }
        let Some(schema) = e.manifest.settings_schema.as_ref().filter(|_| !config.is_empty()) else { continue };
        // Só o que o esquema conhece e aceita: um valor estranho não impede o resto.
        config.retain(|name, value| schema.validate_values(&Map::from_iter([(name.clone(), value.clone())])).is_ok());
        let stored = Stored { enabled: true, config: schema.to_store(&config).map_err(PluginError::Invalid)?, ..Default::default() };
        manager.save_setting(&key, &stored)?;
    }
    Ok(())
}

/// O ai-memory e o Code Index eram pacotes que o app instalava na pasta (ADR 0074). Uma vez: o que o usuário escolheu neles (ligado,
/// configuração e projetos) passa para o oficial de mesmo id. O endereço do índice, que era do daemon (`code_index`), também.
pub fn migrate_retired(manager: &Manager) -> Result<(), PluginError> {
    let index = manager.load_setting::<Option<Value>>("code_index")?.unwrap_or_default();
    for e in embedded::all().iter().filter(|e| super::catalog::retired(&e.manifest.id)) {
        let id = e.manifest.id.as_str();
        let old = manager.load_setting::<Option<Stored>>(&setting_key(id))?;
        let url = Some(&index["url"]).filter(|url| id == "code-index" && url.as_str().is_some_and(|url| !url.is_empty()));
        let off = id == "code-index" && index["enabled"] == false;
        let mut stored = match old {
            // Já é o estado do oficial.
            Some(stored) if stored.approved.is_none() && (stored.enabled || stored.generation != uuid::Uuid::nil()) => continue,
            Some(stored) => stored,
            None if url.is_none() && !off => continue,
            None => Stored { enabled: true, ..Default::default() },
        };
        if let Some(url) = url {
            stored.config.entry("url").or_insert_with(|| url.clone());
        }
        if let Some(schema) = &e.manifest.settings_schema {
            stored.config.retain(|name, value| schema.check_values(&Map::from_iter([(name.clone(), value.clone())])).is_ok());
            stored.config = schema.to_store(&stored.config).map_err(PluginError::Invalid)?;
        }
        let stored = Stored {
            enabled: stored.enabled && !off,
            generation: uuid::Uuid::new_v4(),
            config: stored.config,
            extensions: embedded_policy(stored.extensions),
            ..Default::default()
        };
        manager.save_setting(&setting_key(id), &stored)?;
    }
    Ok(())
}

fn approval_of(m: &Manifest) -> Approval {
    Approval {
        network: m.permissions.network,
        scopes: m.permissions.scopes.clone(),
        max_autonomy: m.permissions.max_autonomy,
        command: m.command.clone(),
        version: m.version.clone(),
        contributes: contributions(m),
        digest: None,
    }
}

/// O resumo do conteúdo da pasta, ou `None` (com o motivo no log do daemon) se não deu para ler.
fn digest_of(folder: &Path) -> Option<String> {
    super::digest::content_digest(folder)
        .map_err(|e| tracing::warn!("plugins: sem o resumo de {}: {e}", folder.display()))
        .ok()
}

/// Uma troca de código não herda as permissões sensíveis.
fn requires_approval(stored: &Stored, digest: Option<&String>) -> bool {
    let Some(approved) = &stored.approved else { return true };
    let privileged = stored.windows_trusted || approved.network || !approved.scopes.is_empty() || stored.extensions != Default::default();
    privileged && (digest.is_none() || approved.digest.as_ref() != digest)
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
max_autonomy = "full"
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

    /// Só os da pasta: os que já vêm com o app estão sempre na lista.
    fn folder(list: Vec<PluginInfo>) -> Vec<PluginInfo> {
        list.into_iter().filter(|p| !p.embedded).collect()
    }

    fn outside(list: Vec<ApprovedPlugin>) -> Vec<ApprovedPlugin> {
        list.into_iter().filter(|p| !p.embedded).collect()
    }

    fn manager() -> Manager {
        Manager::new(av_core::Store::in_memory().unwrap()).unwrap()
    }

    #[test]
    fn oficial_instala_desligado_e_nao_substitui_existente() {
        let tmp = tempfile::tempdir().unwrap();
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let manager = manager();
        let old = escrever(tmp.path(), "teste", MANIFESTO);
        let approval = pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Full));
        registry.enable(&manager, "teste", approval.clone()).unwrap();
        std::fs::remove_dir_all(old).unwrap();
        let stage = super::super::dev::Staging::new(tmp.path(), "teste").unwrap();
        escrever(&stage.root, "teste", MANIFESTO);
        let info = registry.finish_official(&manager, "teste", &stage).unwrap();
        assert_eq!(info.status, PluginStatus::Disabled);
        assert!(info.approved.is_none());
        registry.enable(&manager, "teste", approval).unwrap();
        escrever(&stage.root, "teste", MANIFESTO);
        assert!(registry.finish_official(&manager, "teste", &stage).is_err());
        assert_eq!(registry.get(&manager, "teste").unwrap().status, PluginStatus::Enabled);
    }

    fn pedido(scopes: &[&str], autonomy: Option<Autonomy>) -> EnableRequest {
        EnableRequest {
            windows_trusted: false,
            digest: None,
            network: false,
            scopes: scopes.iter().map(|s| s.to_string()).collect(),
            max_autonomy: autonomy,
            command: vec!["bin/plugin".into()],
            actions: Vec::new(),
        }
    }

    #[cfg(windows)]
    #[test]
    fn confianca_windows_exige_resumo_e_expira_quando_o_codigo_muda() {
        let tmp = tempfile::tempdir().unwrap();
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let manager = manager();
        let manifest = MANIFESTO.replace("scopes = [\"tasks:read\", \"tasks:write\"]", "scopes = []")
            .replace("max_autonomy = \"full\"", "");
        let dir = escrever(tmp.path(), "teste", &manifest);
        let mut req = pedido(&[], None);
        registry.enable(&manager, "teste", req.clone()).unwrap();
        assert!(!registry.approved_plugin(&manager, "teste").unwrap().unwrap().windows_trusted);
        req.windows_trusted = true;
        assert!(registry.enable(&manager, "teste", req.clone()).is_err());
        req.digest = digest_of(&dir);
        registry.enable(&manager, "teste", req.clone()).unwrap();
        assert!(registry.approved_plugin(&manager, "teste").unwrap().unwrap().windows_trusted);
        std::fs::write(dir.join("bin/plugin"), "novo código").unwrap();
        assert!(registry.approved_plugin(&manager, "teste").unwrap().is_none());
        assert!(registry.enable(&manager, "teste", req).is_err());
    }

    #[test]
    fn ligar_libera_so_as_acoes_pedidas_do_manifesto() {
        let tmp = tempfile::tempdir().unwrap();
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let manager = manager();
        let com_acoes = MANIFESTO.replace(
            "events = true",
            "events = true\nactions = [{id=\"painel\",label=\"Painel\",location=\"screen\",sidebar=true},{id=\"rapido\",label=\"Rápido\",location=\"palette\"}]",
        );
        let com_acoes = com_acoes
            .replace("scopes = [\"tasks:read\", \"tasks:write\"]", "scopes = []")
            .replace("max_autonomy = \"full\"", "");
        let dir = escrever(tmp.path(), "teste", &com_acoes);
        let base = pedido(&[], None);
        // Sem pedir, nada liberado (como antes).
        registry.enable(&manager, "teste", base.clone()).unwrap();
        assert!(registry.extensions(&manager, "teste", None).unwrap().actions.is_empty());
        let mut approval = EnableRequest { actions: vec!["painel".into(), "painel".into()], ..base };
        // Sem o resumo exibido ao usuário, a concessão falha mesmo com a pasta legível.
        let err = registry.enable(&manager, "teste", approval.clone()).unwrap_err();
        assert!(matches!(err, PluginError::Invalid(_)));
        assert!(registry.extensions(&manager, "teste", None).unwrap().actions.is_empty());

        // Só a pedida, com os campos do manifesto, e o resto das extensões vazio.
        approval.digest = registry.get(&manager, "teste").unwrap().digest;
        registry.enable(&manager, "teste", approval.clone()).unwrap();
        let policy = registry.extensions(&manager, "teste", None).unwrap();
        assert_eq!(policy.actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["painel"]);
        assert!(policy.actions[0].sidebar);
        assert_eq!(policy, super::super::extensions::Extensions { actions: policy.actions.clone(), ..Default::default() });
        // Uma ação fora do manifesto: o manifesto mudou no meio, nada muda.
        let unknown = EnableRequest { actions: vec!["outra".into()], ..approval.clone() };
        assert!(matches!(registry.enable(&manager, "teste", unknown), Err(PluginError::ApprovalMismatch)));
        assert_eq!(registry.extensions(&manager, "teste", None).unwrap(), policy);

        // O mesmo id com outro rótulo exige um novo resumo e revoga as ações até nova aprovação.
        let changed = com_acoes.replace("Painel", "Tarefas").replace("ID", "teste");
        std::fs::write(dir.join(manifest::MANIFEST_FILE), changed).unwrap();
        assert!(matches!(registry.enable(&manager, "teste", approval), Err(PluginError::ApprovalMismatch)));
        let info = registry.get(&manager, "teste").unwrap();
        assert_eq!(info.status, PluginStatus::NeedsApproval);
        assert!(info.actions.is_empty());
        assert!(registry.approved_plugin(&manager, "teste").unwrap().is_none());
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
        assert!(folder(Registry::new(Some(tmp.path().join("nao-existe"))).list(&m).unwrap()).is_empty());
        assert!(folder(Registry::new(Some(tmp.path().to_owned())).list(&m).unwrap()).is_empty());
        assert!(folder(Registry::new(None).list(&m).unwrap()).is_empty());
    }

    #[test]
    fn invalido_aparece_ao_lado_do_valido() {
        let tmp = tempfile::tempdir().unwrap();
        escrever(tmp.path(), "bom", MANIFESTO);
        escrever(tmp.path(), "ruim", &MANIFESTO.replace("api = 1", "api = 9"));
        std::fs::create_dir(tmp.path().join(".oculta")).unwrap();
        std::fs::write(tmp.path().join("arquivo-solto"), "").unwrap();
        let list = folder(Registry::new(Some(tmp.path().to_owned())).list(&manager()).unwrap());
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
        assert!(folder(registry.list(&manager()).unwrap()).is_empty());
        assert!(matches!(registry.get(&manager(), "fora"), Err(PluginError::NotFound(_))));
    }

    #[test]
    fn ciclo_desligado_ligado_manifesto_alterado_pede_aprovacao() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = escrever(tmp.path(), "fluxo", MANIFESTO);
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let m = manager();
        assert_eq!(registry.get(&m, "fluxo").unwrap().status, PluginStatus::Disabled);
        assert!(outside(registry.approved(&m).unwrap()).is_empty());

        // Ordem dos escopos não importa.
        let ligado = registry.enable(&m, "fluxo", pedido(&["tasks:write", "tasks:read"], Some(Autonomy::Full))).unwrap();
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
        let aprovados = outside(registry.approved(&m).unwrap());
        assert_eq!(aprovados.len(), 1);
        assert_eq!(aprovados[0].data_dir, data);
        assert_eq!(aprovados[0].config.get("limit"), Some(&json!(3)));

        // A versão também está no conteúdo aprovado.
        let manifesto = MANIFESTO.replace("0.1.0", "0.2.0");
        std::fs::write(dir.join("plugin.toml"), manifesto.replace("ID", "fluxo")).unwrap();
        assert_eq!(registry.get(&m, "fluxo").unwrap().status, PluginStatus::NeedsApproval);

        // Passou a oferecer ferramentas aos agents: o alcance mudou, pede aprovação de novo.
        let com_ferramentas = manifesto.replace("events = true", "events = true\ntools = true");
        std::fs::write(dir.join("plugin.toml"), com_ferramentas.replace("ID", "fluxo")).unwrap();
        let mudou = registry.get(&m, "fluxo").unwrap();
        assert_eq!(mudou.status, PluginStatus::NeedsApproval);
        assert_eq!(mudou.changes, vec!["contributes"]);
        assert!(outside(registry.approved(&m).unwrap()).is_empty());
        std::fs::write(dir.join("plugin.toml"), manifesto.replace("ID", "fluxo")).unwrap();
        assert_eq!(registry.get(&m, "fluxo").unwrap().status, PluginStatus::NeedsApproval);

        // Pediu rede: volta para aprovação, e o hospedeiro não o vê mais.
        let manifesto = manifesto.replace("network = false", "network = true");
        std::fs::write(dir.join("plugin.toml"), manifesto.replace("ID", "fluxo")).unwrap();
        let info = registry.get(&m, "fluxo").unwrap();
        assert_eq!(info.status, PluginStatus::NeedsApproval);
        assert_eq!(info.changes, ["network"]);
        assert!(outside(registry.approved(&m).unwrap()).is_empty());
        assert!(registry.approved_plugin(&m, "fluxo").unwrap().is_none());

        // Aprovar de novo com o que a tela mostra agora.
        let mut novo = pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Full));
        novo.network = true;
        assert_eq!(registry.enable(&m, "fluxo", novo).unwrap().status, PluginStatus::Enabled);

        // O conteúdo mudou com escopos aprovados. O registro bloqueia até nova aprovação.
        let aprovado = registry.get(&m, "fluxo").unwrap();
        assert!(aprovado.approved.as_ref().unwrap().digest.is_some());
        assert_eq!(aprovado.digest, aprovado.approved.as_ref().unwrap().digest);
        assert!(!aprovado.content_changed);
        std::fs::write(dir.join("bin/plugin"), "#!/bin/sh\necho novo\n").unwrap();
        let mudou = registry.get(&m, "fluxo").unwrap();
        assert_eq!(mudou.status, PluginStatus::NeedsApproval);
        assert!(mudou.content_changed && mudou.digest != aprovado.digest);
        assert!(outside(registry.approved(&m).unwrap()).is_empty());
        // A `data` não conta.
        std::fs::write(dir.join("data/estado"), "x").unwrap();
        assert_eq!(registry.get(&m, "fluxo").unwrap().digest, mudou.digest);

        // Desligar mantém a pasta data.
        assert_eq!(registry.disable(&m, "fluxo").unwrap().status, PluginStatus::Disabled);
        assert!(data.is_dir());
        assert!(outside(registry.approved(&m).unwrap()).is_empty());
    }

    #[test]
    fn mudar_escopo_comando_ou_autonomia_pede_aprovacao() {
        let tmp = tempfile::tempdir().unwrap();
        let leitor = MANIFESTO.replace("max_autonomy = \"full\"", "max_autonomy = \"read_only\"");
        let dir = escrever(tmp.path(), "fluxo", &leitor);
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let m = manager();
        registry.enable(&m, "fluxo", pedido(&["tasks:read", "tasks:write"], Some(Autonomy::ReadOnly))).unwrap();
        let alterado = MANIFESTO
            .replace("\"tasks:read\", ", "\"tasks:read\", \"tasks:delete\", ")
            .replace("[\"bin/plugin\"]", "[\"bin/plugin\", \"--x\"]");
        std::fs::write(dir.join("plugin.toml"), alterado.replace("ID", "fluxo")).unwrap();
        let info = registry.get(&m, "fluxo").unwrap();
        assert_eq!(info.status, PluginStatus::NeedsApproval);
        assert_eq!(info.changes, ["command", "scopes", "max_autonomy"]);
    }

    #[test]
    fn aprovacao_antiga_sem_resumo_continua_lendo() {
        let tmp = tempfile::tempdir().unwrap();
        escrever(tmp.path(), "fluxo", MANIFESTO);
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let m = manager();
        // Como uma aprovação gravada antes do campo `digest`.
        let antiga = json!({
            "enabled": true,
            "approved": { "network": false, "scopes": ["tasks:read", "tasks:write"], "max_autonomy": "edit",
                          "command": ["bin/plugin"], "version": "0.1.0", "contributes": ["events"] },
            "approved_at": "2026-11-28T10:00:00Z",
            "config": {}
        });
        m.save_setting("plugin:fluxo", &antiga).unwrap();
        let info = registry.get(&m, "fluxo").unwrap();
        assert_eq!(info.status, PluginStatus::NeedsApproval);
        assert!(info.approved.as_ref().unwrap().digest.is_none() && info.digest.is_some());
        assert!(!info.content_changed, "sem resumo aprovado, não há com o que comparar");
        assert!(outside(registry.approved(&m).unwrap()).is_empty());
    }

    #[test]
    fn ligar_com_permissoes_diferentes_e_conflito() {
        let tmp = tempfile::tempdir().unwrap();
        escrever(tmp.path(), "fluxo", MANIFESTO);
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let m = manager();
        for errado in [
            pedido(&["tasks:read"], Some(Autonomy::Full)),
            pedido(&["tasks:read", "tasks:write"], Some(Autonomy::ReadOnly)),
            EnableRequest { network: true, ..pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Full)) },
            EnableRequest { command: vec!["outro".into()], ..pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Full)) },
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
        let ok = pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Full));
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

    #[test]
    fn os_que_ja_vem_com_o_app_ligam_sozinhos_e_so_mudam_de_estado_e_configuracao() {
        let tmp = tempfile::tempdir().unwrap();
        // Uma pasta com o id de um deles não o substitui.
        escrever(tmp.path(), "github", MANIFESTO);
        let (registry, m) = (Registry::new(Some(tmp.path().to_owned())), manager());
        let ids = |m: &Manager| registry.approved(m).unwrap().into_iter().map(|p| (p.manifest.id, p.embedded)).collect::<Vec<_>>();
        let all = ["ai-memory", "azure-devops", "code-index", "github"].map(|id| (id.to_owned(), true));
        assert_eq!(ids(&m), all);
        assert!(registry.list(&m).unwrap().iter().any(|p| p.id == "github" && p.status == PluginStatus::Invalid), "a pasta aparece com o motivo");
        registry.set_config(&m, "github", Map::from_iter([("hosts".into(), "git.empresa.com".into())])).unwrap();
        assert_eq!(registry.disable(&m, "github").unwrap().status, PluginStatus::Disabled);
        assert_eq!(ids(&m), all[..3]);
        assert_eq!(registry.config(&m, "github").unwrap().values["hosts"], "git.empresa.com", "a configuração fica");
        registry.enable(&m, "github", pedido(&[], None)).unwrap();
        assert_eq!(ids(&m).len(), 4);
    }

    #[test]
    fn num_oficial_o_usuario_escolhe_os_projetos_e_mais_nada_do_sandbox() {
        use super::super::extensions::{Extensions, ProjectPolicy};
        let tmp = tempfile::tempdir().unwrap();
        let (registry, m) = (Registry::new(None), manager());
        let project = m.add_project(tmp.path().to_str().unwrap(), None).unwrap().id.to_string();
        let config = Map::from_iter([("project".to_owned(), Value::from("escrito"))]);
        let policy = Extensions {
            only_listed_projects: true,
            projects: [(project.clone(), ProjectPolicy { enabled: true, config, read_files: Vec::new(), credentials: Default::default() })].into(),
            ..Default::default()
        };
        assert_eq!(registry.extensions(&m, "ai-memory", Some(policy.clone())).unwrap(), policy);
        let approved = registry.approved(&m).unwrap();
        let snapshot = crate::plugins::providers::snapshot(&approved, &[], |_| true);
        assert_eq!(snapshot.config_in("ai-memory", Some(&project))["project"], "escrito");
        assert!(!snapshot.config_in("ai-memory", None).contains_key("project"), "o projeto do servidor não vale para todos");
        assert!(!registry.config(&m, "ai-memory").unwrap().values.contains_key("project"));
        let sandbox = Extensions { interval_secs: Some(90), ..Default::default() };
        assert!(matches!(registry.extensions(&m, "ai-memory", Some(sandbox)), Err(PluginError::Embedded(_))));
    }

    #[test]
    fn publicar_sem_o_clique_vem_ligado_e_a_configuracao_do_plugin_desliga() {
        let tmp = tempfile::tempdir().unwrap();
        let (registry, m) = (Registry::new(Some(tmp.path().to_owned())), manager());
        let auto = |m: &Manager| {
            let list = crate::plugins::providers::snapshot(&registry.approved(m).unwrap(), &[], |_| true).list;
            list.iter().map(|p| (p.plugin.clone(), p.auto_pulls)).collect::<std::collections::BTreeMap<_, _>>()
        };
        assert!(auto(&m)["github"] && auto(&m)["azure-devops"]);
        registry.set_config(&m, "github", Map::from_iter([("auto_pulls".into(), false.into())])).unwrap();
        assert!(!auto(&m)["github"] && auto(&m)["azure-devops"], "cada plugin tem a sua");
    }

    #[test]
    fn a_configuracao_antiga_das_integracoes_passa_uma_vez_para_os_plugins() {
        let m = manager();
        let old = serde_json::json!({
            "github": { "enabled": true, "assigned_to_me": true },
            "azure_devops": { "enabled": false, "organization": "https://dev.azure.com/org", "project": "P", "team": "T", "backlog": "features", "assigned_to_me": false, "current_sprint": true }
        });
        m.save_setting("integrations", &old).unwrap();
        migrate_integrations(&m, &["git.empresa.com".into()]).unwrap();
        let registry = Registry::new(None);
        let values = |id: &str| registry.config(&m, id).unwrap().values;
        assert_eq!((&values("github")["assigned_to_me"], &values("github")["hosts"], &values("github")["work_items"]), (&true.into(), &"git.empresa.com".into(), &true.into()));
        let azure = values("azure-devops");
        assert_eq!((&azure["work_items"], &azure["team"], &azure["backlog"], &azure["current_sprint"]), (&false.into(), &"T".into(), &"features".into(), &true.into()));
        assert_eq!(registry.approved(&m).unwrap().len(), 4, "desligado ali só escondia os itens: o plugin segue ligado");
        // O que o usuário mudar depois não é desfeito na próxima subida.
        registry.set_config(&m, "github", Map::new()).unwrap();
        migrate_integrations(&m, &["git.empresa.com".into()]).unwrap();
        assert_eq!(values("github")["hosts"], "");
        // Sem nada salvo, nada é gravado, e os padrões valem.
        let fresh = manager();
        migrate_integrations(&fresh, &[]).unwrap();
        assert!(fresh.load_setting::<Option<Value>>("plugin:github").unwrap().is_none());
    }

    #[test]
    fn pacote_oficial_de_antes_acompanha_o_app_e_o_do_usuario_fica() {
        let tmp = tempfile::tempdir().unwrap();
        let (registry, m) = (Registry::new(Some(tmp.path().to_owned())), manager());
        // O pacote de uma versão anterior: o de hoje, com outro conteúdo num arquivo.
        let staging = super::super::catalog::stage(tmp.path(), "todo").unwrap();
        let dir = tmp.path().join("todo");
        std::fs::rename(staging.root.join("todo"), &dir).unwrap();
        std::fs::write(dir.join("README.md"), "versão antiga").unwrap();
        std::fs::create_dir(dir.join("data")).unwrap();
        std::fs::write(dir.join("data/estado"), "fica").unwrap();
        let old = digest_of(&dir).unwrap();
        let Ok(manifest) = registry.manifest(&dir) else { return }; // Sem o Node na máquina, o manifesto não resolve.
        let stored = Stored { enabled: true, approved: Some(Approval { digest: Some(old.clone()), ..approval_of(&manifest) }), ..Default::default() };
        m.save_setting(&setting_key("todo"), &stored).unwrap();
        // Conteúdo que nenhuma versão distribuiu é do usuário: não é trocado, nem na subida nem ao instalar.
        registry.update_unchanged_official(&m);
        assert_eq!(digest_of(&dir).unwrap(), old);
        assert!(matches!(registry.install_official(&m, "todo"), Err(PluginError::AlreadyInstalled(_))));

        registry.update_official_where(&m, |_, digest| digest == old);
        assert_eq!(digest_of(&dir), super::super::catalog::digest("todo"));
        assert_eq!(std::fs::read_to_string(dir.join("data/estado")).unwrap(), "fica");
        assert_eq!(registry.get(&m, "todo").unwrap().status, PluginStatus::Enabled, "o mesmo pedido continua aprovado");
        assert!(std::fs::read_dir(tmp.path()).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".av-old")));
    }

    #[test]
    fn o_pacote_que_virou_oficial_sai_da_pasta_e_deixa_o_que_o_usuario_escolheu() {
        let tmp = tempfile::tempdir().unwrap();
        let (registry, m) = (Registry::new(Some(tmp.path().to_owned())), manager());
        // Uma pasta que o app não instalou fica.
        let mine = escrever(tmp.path(), "ai-memory", MANIFESTO);
        registry.remove_retired();
        assert!(mine.exists());

        let project = m.add_project(tmp.path().to_str().unwrap(), None).unwrap().id.to_string();
        m.save_setting("plugin:ai-memory", &serde_json::json!({
            "enabled": true, "approved": { "network": false, "scopes": [], "command": ["x"], "version": "1.0.0" },
            "config": { "transport": "cli", "project": "global", "sumiu": 1 },
            "extensions": { "tools_without_preset": true, "interval_secs": 90, "projects": { (project.as_str()): { "enabled": true, "config": { "project": "app" } } } },
        })).unwrap();
        m.save_setting("code_index", &serde_json::json!({ "enabled": false, "url": "https://indice" })).unwrap();
        migrate_retired(&m).unwrap();
        let approved = registry.approved(&m).unwrap();
        let memory = approved.iter().find(|p| p.manifest.id == "ai-memory").expect("continua ligado");
        assert_eq!(Value::Object(memory.config.clone()), json!({ "transport": "cli" }));
        assert!(memory.extensions.tools_without_preset && memory.extensions.interval_secs.is_none());
        assert_eq!(memory.extensions.projects[&project].config["project"], "app");
        assert!(approved.iter().all(|p| p.manifest.id != "code-index"), "estava desligado");
        assert_eq!(registry.config(&m, "code-index").unwrap().values["url"], "https://indice");

        // Uma vez só: ligar de novo vale na próxima subida.
        registry.enable(&m, "code-index", pedido(&[], None)).unwrap();
        migrate_retired(&m).unwrap();
        assert!(registry.approved(&m).unwrap().iter().any(|p| p.manifest.id == "code-index"));
        // Sem nada salvo, nada é gravado.
        let fresh = manager();
        migrate_retired(&fresh).unwrap();
        assert!(fresh.load_setting::<Option<Value>>("plugin:ai-memory").unwrap().is_none());
    }
}
