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

use std::collections::BTreeMap;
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
    /// Os segredos do manifesto que já têm valor no chaveiro, e quando foram gravados. O valor nunca fica aqui.
    #[serde(default)]
    secrets: BTreeMap<String, DateTime<Utc>>,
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
    let old = [("events", c.events), ("waiting", c.waiting), ("tools", c.tools), ("work_items", c.work_items.is_some())];
    let old = old.into_iter().filter(|(_, on)| *on).map(|(name, _)| name.to_owned());
    // Um provedor novo ou com mais capacidades recebe mais do que o aprovado: código de pull requests, por exemplo.
    let provided = m.provides.iter().filter(|_| c.work_items.is_none()).flat_map(|p| &p.capabilities);
    let provided = provided.filter_map(|c| Some(format!("provides:{}", serde_json::to_value(c).ok()?.as_str()?)));
    // Um segredo ou um site novo também é mais do que o aprovado.
    let secrets = m.secrets.iter().map(|s| format!("secret:{}", s.name));
    let sites = m.http.iter().map(|s| format!("http:{}:{}", s.host, s.secret.as_deref().unwrap_or_default()));
    old.chain(provided).chain(secrets).chain(sites).collect()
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
    /// Libera as ferramentas do plugin (`contributes.tools`) para novas tarefas sem preset já ao ligar.
    #[serde(default)]
    pub tools_without_preset: bool,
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
    /// Os segredos de `manifest.secrets` que já têm valor.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub filled_secrets: Vec<String>,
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
    /// Os segredos do manifesto que já têm valor.
    pub filled_secrets: Vec<String>,
}

impl ApprovedPlugin {
    /// O que falta preencher para ele abrir, como a mensagem que o usuário lê.
    pub(crate) fn missing_secret(&self) -> Option<String> {
        let missing = self.manifest.secrets.iter().find(|s| s.required && !self.filled_secrets.contains(&s.name))?;
        Some(format!("falta preencher {} em Configurações → Plugins → {}", missing.label, self.manifest.name))
    }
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
    /// O pedido não vale para um plugin que já vem com o app (400).
    #[error("o plugin {0} já vem com o app: só dá para ligar, desligar e configurar")]
    Embedded(String),
    /// A loja só troca a pasta que ela mesma, ou o app, instalou (409).
    #[error("a pasta do plugin {0} não está como a loja a instalou, e por isso nada foi trocado")]
    NotFromStore(String),
    /// A loja retirou a versão instalada (409).
    #[error("a loja tirou este plugin do ar: {0}")]
    Revoked(String),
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
            PluginError::Embedded(_) => "plugin_embedded",
            PluginError::NotFromStore(_) => "plugin_not_from_store",
            PluginError::Revoked(_) => "plugin_revoked",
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

    /// Põe no lugar um pacote novo, desligado.
    fn place(&self, manager: &Manager, id: &str, source: &Path, target: &Path) -> Result<PluginInfo, PluginError> {
        let old = load_stored(manager, id)?;
        let stored = Stored { config: old.config, secrets: old.secrets, ..Default::default() };
        // Grava o estado só depois de a pasta estar no lugar: se a troca falhar, a aprovação antiga fica.
        std::fs::rename(source, target).map_err(|e| PluginError::Io(e.to_string()))?;
        manager.save_setting(&setting_key(id), &stored)?;
        Ok(self.info(id.to_owned(), target, &stored))
    }

    /// Instala ou atualiza um plugin da loja (ADR 0100). `files` já passou pela assinatura do catálogo; aqui confere que o manifesto é o
    /// que a tela mostrou. Um novo entra desligado. Um que já está só é trocado se a pasta está como a loja (`known`) ou o app a
    /// deixou, e a aprovação passa adiante pela regra de [`Self::replace`].
    pub(crate) fn install_from_store(
        &self,
        manager: &Manager,
        id: &str,
        version: &str,
        files: &std::collections::BTreeMap<String, Vec<u8>>,
        asks: &av_core::packages::plugin::PluginAsks,
        known: Option<&str>,
    ) -> Result<PluginInfo, PluginError> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        if embedded::get(id).is_some() {
            return Err(PluginError::Embedded(clip(id, 64)));
        }
        if !manifest::valid_id(id) {
            return Err(PluginError::Invalid(format!("id inválido: {}", clip(id, 64))));
        }
        let dir = self.dir().ok_or_else(|| PluginError::Io("pasta de plugins indisponível".into()))?;
        let staging = super::dev::Staging::new(dir, "av-store").map_err(PluginError::Io)?;
        let (source, target) = (staging.root.join(id), dir.join(id));
        for (path, bytes) in files {
            let file = source.join(path);
            std::fs::create_dir_all(file.parent().unwrap_or(&source)).and_then(|()| std::fs::write(&file, bytes)).map_err(|e| PluginError::Io(format!("{path}: {e}")))?;
        }
        let new = self.manifest(&source)?;
        let same = new.permissions.network == asks.network && new.permissions.scopes == asks.scopes && new.permissions.max_autonomy == asks.max_autonomy && new.command == asks.command;
        if !same || new.version != version {
            return Err(PluginError::Invalid("o plugin não é o que a loja mostrou: nada foi instalado".into()));
        }
        // O pacote não leva a permissão dos arquivos: só o programa do `command`, que a tela mostrou, vira executável.
        #[cfg(unix)]
        if source.canonicalize().is_ok_and(|root| new.program.starts_with(root)) {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&new.program, std::fs::Permissions::from_mode(0o755)).map_err(|e| PluginError::Io(e.to_string()))?;
        }
        if std::fs::symlink_metadata(&target).is_err() {
            return self.place(manager, id, &source, &target);
        }
        let current = digest_of(&target);
        // O mesmo conteúdo (instalado pelo app, ou de uma tentativa que parou antes do registro da loja): não há o que trocar.
        if current.is_some() && current == digest_of(&source) {
            return self.get(manager, id);
        }
        if !current.is_some_and(|digest| known == Some(digest.as_str()) || super::distributed::came_with_app(id, &digest)) {
            return Err(PluginError::NotFromStore(clip(id, 64)));
        }
        self.replace(manager, id, &source, &target)
    }

    /// Como está a pasta de um plugin que a loja oferece: a versão do manifesto e o resumo. `None` se ela não existe.
    pub(crate) fn on_disk(&self, id: &str) -> Option<(String, Option<String>)> {
        let folder = self.folder(id).ok()?;
        Some((manifest::version(&folder).unwrap_or_default(), digest_of(&folder)))
    }

    /// Desliga e apaga a pasta, com a `data/`. A configuração fica no banco, como no `av plugin rm`. Quem chama já parou o processo.
    pub(crate) fn remove(&self, manager: &Manager, id: &str) -> Result<(), PluginError> {
        self.disable(manager, id)?;
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let dir = self.dir().ok_or_else(|| PluginError::Io("pasta de plugins indisponível".into()))?;
        super::dev::remove_installed(dir, id).map(|_| ()).map_err(PluginError::Io)
    }

    /// Troca o plugin instalado pela versão que veio da loja, com a `data/`, a configuração e as permissões adicionais. A aprovação passa
    /// ao conteúdo novo só se o manifesto pede o mesmo: o pacote é do mesmo autor, e o que mudou é o código dele. Um plugin que roda sem
    /// sandbox (Windows) espera a pessoa confiar na versão nova.
    /// Quem chama já conferiu que a pasta está como a loja ou o app a deixou: a que o usuário fez ou mexeu nunca é trocada.
    fn replace(&self, manager: &Manager, id: &str, source: &Path, target: &Path) -> Result<PluginInfo, PluginError> {
        let io = |e: std::io::Error| PluginError::Io(e.to_string());
        let mut stored = load_stored(manager, id)?;
        let manifest = self.manifest(source)?;
        // Quem estava valendo: sem aprovação, ou com a pasta mexida à mão, o usuário aprova de novo.
        let approved = self.approved_one(manager, id, target)?.is_some();
        let same = stored.approved.as_ref().is_some_and(|a| changes(a, &manifest).is_empty());
        let before = self.manifest(target).map(|m| m.contributes.actions).unwrap_or_default();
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
        if stored.windows_trusted {
            stored.windows_trusted = false;
            stored.approved = None;
        } else if approved && same {
            stored.approved = Some(Approval { digest: digest_of(target), ..approval_of(&manifest) });
            // Quais ações valem é escolha do usuário; o nome, o ícone e o lugar de cada uma vêm do pacote. A que ele mudou à mão fica.
            for action in stored.extensions.actions.iter_mut().filter(|a| before.contains(a)) {
                if let Some(new) = manifest.contributes.actions.iter().find(|a| a.id == action.id && a.location == action.location) {
                    *action = new.clone();
                }
            }
        }
        stored.generation = uuid::Uuid::new_v4();
        manager.save_setting(&setting_key(id), &stored)?;
        Ok(self.info(id.to_owned(), target, &stored))
    }

    /// Todos os plugins, em ordem de `id`: os que já vêm com o app e os da pasta. Pasta ausente: lista vazia.
    /// A configuração do que era fixo no daemon passa para o plugin que o substituiu ([`super::adopt`]). Uma falha só vai para o log:
    /// a subida seguinte tenta de novo.
    pub fn adopt_old_settings(&self, manager: &Manager) {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        // Com uma aprovação, é de um plugin de fora que usava o id antes de ele ser reservado.
        let has = |id: &str| Ok(manager.load_setting::<Option<Stored>>(&setting_key(id))?.is_some_and(|s| s.approved.is_none()));
        let adopted = super::adopt::benchmarks(manager).and_then(|()| super::adopt::configs(manager, has)).and_then(|found| {
            for (id, old) in found {
                let Some(schema) = embedded::get(id).and_then(|e| e.manifest.settings_schema.as_ref()) else { continue };
                // Campo a campo: um valor que não serve mais não leva os outros junto.
                let valid = schema.effective(&old);
                let config = schema.to_store(&valid).map_err(ManagerError::Invalid)?;
                manager.save_setting(&setting_key(id), &Stored { enabled: true, config, ..Default::default() })?;
                tracing::info!(plugin = id, "a configuração antiga passou para o plugin");
            }
            Ok(())
        });
        if let Err(e) = adopted {
            tracing::warn!("plugins: não deu para trazer a configuração antiga: {e}");
        }
    }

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
        if let Some(e) = embedded::get(id) {
            // As ações vêm do manifesto: quem salva só os projetos não precisa repeti-las, e não as perde.
            let allowed = embedded_policy(e, policy.clone());
            if !policy.actions.is_empty() && policy.actions != allowed.actions {
                return Err(PluginError::Embedded(id.to_owned()));
            }
            policy.actions = allowed.actions.clone();
            if policy != allowed {
                return Err(PluginError::Embedded(id.to_owned()));
            }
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
        if request.tools_without_preset {
            if !manifest.contributes.tools {
                return Err(PluginError::ApprovalMismatch);
            }
            if request.digest.is_none() {
                return Err(PluginError::Invalid("informe o resumo da pasta exibido na aprovação para liberar ferramentas sem preset".into()));
            }
            let active = self.approved(manager)?.iter().filter(|p| p.manifest.id != id && p.extensions.tools_without_preset).count();
            if active >= av_core::model::MAX_PLUGIN_TOOLS {
                return Err(PluginError::Invalid(format!("no máximo {} plugins ativos sem preset", av_core::model::MAX_PLUGIN_TOOLS)));
            }
        }
        ensure_data_dir(&folder)?;
        let mut stored = load_stored(manager, id)?;
        stored.extensions = super::extensions::Extensions {
            actions,
            tools_without_preset: request.tools_without_preset,
            ..Default::default()
        };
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

    /// O segredo que o manifesto de agora declara. Só ele pode ser gravado: o nome vem do caminho da rota.
    pub fn declares_secret(&self, id: &str, name: &str) -> Result<(), PluginError> {
        let declared = embedded::get(id).is_none() && self.manifest(&self.folder(id)?)?.secrets.iter().any(|s| s.name == name);
        if declared { Ok(()) } else { Err(PluginError::Invalid(format!("o plugin não declara o segredo {}", clip(name, 64)))) }
    }

    /// Anota que o segredo ganhou (`true`) ou perdeu o valor.
    pub fn note_secret(&self, manager: &Manager, id: &str, name: &str, filled: bool) -> Result<(), PluginError> {
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let mut stored = load_stored(manager, id)?;
        if filled {
            stored.secrets.insert(name.to_owned(), Utc::now());
        } else if stored.secrets.remove(name).is_none() {
            return Ok(());
        }
        Ok(manager.save_setting(&setting_key(id), &stored)?)
    }

    /// Os segredos com valor que o plugin não declara mais. Com a pasta apagada, todos.
    pub fn leftover_secrets(&self, manager: &Manager, id: &str) -> Result<Vec<String>, PluginError> {
        let declared = match self.folder(id) {
            Ok(folder) => self.manifest(&folder)?.secrets,
            Err(_) => Vec::new(),
        };
        Ok(load_stored(manager, id)?.secrets.into_keys().filter(|name| !declared.iter().any(|s| s.name == *name)).collect())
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
        Ok(Some(ApprovedPlugin { windows_trusted: stored.windows_trusted, generation: stored.generation, extensions: stored.extensions, dir: folder.to_owned(), data_dir: folder.join("data"), manifest, config, digest, embedded: false, filled_secrets: stored.secrets.into_keys().collect() }))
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
            filled_secrets: stored.secrets.keys().cloned().collect(),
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
    /// O código do plugin instalado, para ler antes de ligar.
    pub fn source(&self, id: &str) -> Result<super::source::Source, PluginError> {
        super::source::read(&self.folder(id)?).map_err(PluginError::Io)
    }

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
    Ok(stored.unwrap_or_else(|| Stored {
        enabled: true,
        extensions: super::extensions::Extensions {
            // Quem tem tela é para o usuário e os agents usarem juntos: as tarefas sem preset já recebem as ferramentas.
            tools_without_preset: e.manifest.contributes.tools && !e.manifest.contributes.actions.is_empty(),
            ..Default::default()
        },
        ..Default::default()
    }))
}

/// O que o usuário escolhe num oficial: em que projetos ele vale, com que configuração em cada um, e se as tarefas sem preset o
/// recebem. As ações de interface são as do manifesto. O resto das permissões adicionais existe para abrir o sandbox, que ele não tem.
fn embedded_policy(e: &Embedded, policy: super::extensions::Extensions) -> super::extensions::Extensions {
    let projects = policy.projects.into_iter().map(|(id, p)| (id, super::extensions::ProjectPolicy { read_files: Vec::new(), credentials: Default::default(), ..p }));
    super::extensions::Extensions {
        projects: projects.collect(),
        only_listed_projects: policy.only_listed_projects,
        tools_without_preset: policy.tools_without_preset,
        actions: e.manifest.contributes.actions.clone(),
        ..Default::default()
    }
}

fn embedded_info(e: &Embedded, stored: &Stored) -> PluginInfo {
    PluginInfo {
        actions: if stored.enabled { e.manifest.contributes.actions.clone() } else { Vec::new() },
        id: e.manifest.id.clone(),
        status: if stored.enabled { PluginStatus::Enabled } else { PluginStatus::Disabled },
        error: None,
        dir: String::new(),
        manifest: Some(e.manifest.clone()),
        has_settings: e.manifest.settings_schema.is_some(),
        filled_secrets: Vec::new(),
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
                extensions: embedded_policy(e, stored.extensions),
                config: e.manifest.settings_schema.as_ref().map(|schema| schema.effective(&stored.config)).unwrap_or_default(),
                manifest: e.manifest.clone(),
                dir: PathBuf::new(),
                data_dir: PathBuf::new(),
                digest: None,
                embedded: true,
                filled_secrets: Vec::new(),
            });
        }
    }
    Ok(out)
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
    fn um_pacote_novo_entra_desligado_mesmo_com_uma_aprovacao_antiga() {
        let tmp = tempfile::tempdir().unwrap();
        let registry = Registry::new(Some(tmp.path().to_owned()));
        let manager = manager();
        let old = escrever(tmp.path(), "teste", MANIFESTO);
        registry.enable(&manager, "teste", pedido(&["tasks:read", "tasks:write"], Some(Autonomy::Full))).unwrap();
        // A pasta apagada à mão deixa a aprovação no banco.
        std::fs::remove_dir_all(&old).unwrap();
        let stage = super::super::dev::Staging::new(tmp.path(), "teste").unwrap();
        let source = escrever(&stage.root, "teste", MANIFESTO);
        let info = registry.place(&manager, "teste", &source, &old).unwrap();
        assert_eq!(info.status, PluginStatus::Disabled);
        assert!(info.approved.is_none());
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
            tools_without_preset: false,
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
            "approved": { "network": false, "scopes": ["tasks:read", "tasks:write"], "max_autonomy": "full",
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
        let all = ["azure-devops", "browser", "github", "webhook"].map(|id| (id.to_owned(), true));
        assert_eq!(ids(&m), all);
        assert!(registry.list(&m).unwrap().iter().any(|p| p.id == "github" && p.status == PluginStatus::Invalid), "a pasta aparece com o motivo");
        registry.set_config(&m, "github", Map::from_iter([("hosts".into(), "git.empresa.com".into())])).unwrap();
        assert_eq!(registry.disable(&m, "github").unwrap().status, PluginStatus::Disabled);
        assert_eq!(ids(&m), all.iter().filter(|(id, _)| id != "github").cloned().collect::<Vec<_>>());
        assert_eq!(registry.config(&m, "github").unwrap().values["hosts"], "git.empresa.com", "a configuração fica");
        registry.enable(&m, "github", pedido(&[], None)).unwrap();
        assert_eq!(ids(&m).len(), all.len());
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
        assert_eq!(registry.extensions(&m, "azure-devops", Some(policy.clone())).unwrap(), policy);
        let approved = registry.approved(&m).unwrap();
        let snapshot = crate::plugins::providers::snapshot(&approved, &[], |_| true);
        assert_eq!(snapshot.config_in("azure-devops", Some(&project))["project"], "escrito");
        assert_eq!(snapshot.config_in("azure-devops", None)["project"], "");
        // Salvar só os projetos não tira a tela do plugin.
        registry.extensions(&m, "browser", Some(Extensions { only_listed_projects: true, ..Default::default() })).unwrap();
        let browser = registry.approved(&m).unwrap().into_iter().find(|p| p.manifest.id == "browser").unwrap();
        assert_eq!(browser.extensions.actions, browser.manifest.contributes.actions);
        assert!(!browser.extensions.actions.is_empty() && !browser.extensions.tools_without_preset);
        let mut other = browser.extensions.clone();
        other.actions[0].label = "Outro".into();
        assert!(matches!(registry.extensions(&m, "browser", Some(other)), Err(PluginError::Embedded(_))));
        let sandbox = Extensions { interval_secs: Some(90), ..Default::default() };
        assert!(matches!(registry.extensions(&m, "azure-devops", Some(sandbox)), Err(PluginError::Embedded(_))));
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

    /// O pacote da loja não diz quais arquivos rodam: só o programa do `command` vira executável.
    #[test]
    fn o_programa_do_pacote_da_loja_vira_executavel() {
        let tmp = tempfile::tempdir().unwrap();
        let (registry, m) = (Registry::new(Some(tmp.path().to_owned())), manager());
        let toml = b"id = \"notas\"\nname = \"Notas\"\nversion = \"1.0.0\"\napi = 1\ncommand = [\"bin/notas\"]\n".to_vec();
        let files = [("plugin.toml", toml), ("bin/notas", b"linux".to_vec()), ("bin/notas.exe", b"windows".to_vec())].map(|(path, bytes)| (path.to_owned(), bytes));
        let asks = av_core::packages::plugin::PluginAsks { network: false, scopes: vec![], max_autonomy: None, command: vec!["bin/notas".into()] };
        let info = registry.install_from_store(&m, "notas", "1.0.0", &files.into(), &asks, None).unwrap();
        let dir = tmp.path().join("notas");
        assert_eq!(info.digest, digest_of(&dir), "a loja guarda o resumo da pasta já como ela fica");
        let program = registry.manifest(&dir).unwrap().program;
        assert_eq!(std::fs::read_to_string(&program).unwrap(), if cfg!(windows) { "windows" } else { "linux" });
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let runs = |path: &str| std::fs::metadata(dir.join(path)).unwrap().permissions().mode() & 0o111 != 0;
            assert!(runs("bin/notas") && !runs("bin/notas.exe") && !runs("plugin.toml"));
        }
    }

    #[test]
    fn a_versao_nova_da_loja_leva_os_dados_a_aprovacao_e_as_acoes_que_a_pessoa_escolheu() {
        let tmp = tempfile::tempdir().unwrap();
        let (registry, m) = (Registry::new(Some(tmp.path().to_owned())), manager());
        let package = |version: &str, agenda: &str| {
            let toml = format!(
                r#"id = "notas"
name = "Notas"
version = "{version}"
api = 1
command = ["/usr/bin/python3", "../main.py"]

[contributes]
actions = [
  {{ id = "agenda", label = "Agenda", location = "screen", window = true, {agenda} }},
  {{ id = "nova", label = "Nova nota", location = "palette" }},
  {{ id = "outra", label = "Outra", location = "palette" }},
]
"#
            );
            std::collections::BTreeMap::from([("plugin.toml".to_owned(), toml.into_bytes()), ("main.py".to_owned(), version.as_bytes().to_vec())])
        };
        let asks = av_core::packages::plugin::PluginAsks { network: false, scopes: vec![], max_autonomy: None, command: vec!["/usr/bin/python3".into(), "../main.py".into()] };
        let old = package("1.0.0", "icon = \"puzzle\", navigation = true");
        // Sem o Python na máquina, o manifesto não resolve.
        if registry.install_from_store(&m, "notas", "1.0.0", &old, &asks, None).is_err() && !Path::new("/usr/bin/python3").is_file() {
            return;
        }
        let dir = tmp.path().join("notas");
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data/estado"), "fica").unwrap();
        let (digest, manifest) = (digest_of(&dir).unwrap(), registry.manifest(&dir).unwrap());
        // O usuário liberou duas ações e mudou o nome de uma.
        let mut actions = manifest.contributes.actions[..2].to_vec();
        assert!(actions[0].navigation);
        actions[1].label = "O meu nome".into();
        let extensions = super::super::extensions::Extensions { actions, ..Default::default() };
        let stored = Stored { enabled: true, extensions, approved: Some(Approval { digest: Some(digest.clone()), ..approval_of(&manifest) }), ..Default::default() };
        m.save_setting(&setting_key("notas"), &stored).unwrap();

        let new = package("1.1.0", "icon = \"notebook\"");
        // Sem o resumo que a loja guardou, a pasta pode ser do usuário: não é trocada.
        assert!(matches!(registry.install_from_store(&m, "notas", "1.1.0", &new, &asks, None), Err(PluginError::NotFromStore(_))));
        assert_eq!(digest_of(&dir).unwrap(), digest);

        registry.install_from_store(&m, "notas", "1.1.0", &new, &asks, Some(&digest)).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("main.py")).unwrap(), "1.1.0");
        assert_eq!(std::fs::read_to_string(dir.join("data/estado")).unwrap(), "fica");
        let now = registry.get(&m, "notas").unwrap();
        assert_eq!(now.status, PluginStatus::Enabled, "o mesmo pedido continua aprovado");
        assert_eq!(now.actions.len(), 2, "a atualização não libera ação nova");
        assert_eq!(now.actions[0], now.manifest.unwrap().contributes.actions[0], "o ícone e o lugar são os do pacote novo");
        assert_eq!(now.actions[1].label, "O meu nome");
        assert!(std::fs::read_dir(tmp.path()).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".av-old")));
    }
}
