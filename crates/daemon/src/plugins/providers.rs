//! Os plugins como provedores do core ([`av_core::providers`], ADR 0071): quem atende cada capacidade.
//!
//! - **A foto** ([`Snapshot`]) diz os provedores, as restrições de projeto e a configuração dos oficiais. O hospedeiro a
//!   refaz a cada reconciliação ([`Hosts::refresh_providers`]); quem pergunta não vai ao banco nem ao disco.
//! - **O id do provedor não é o do plugin** (`azure_devops` é do plugin `azure-devops`). Só um oficial tem um diferente.
//! - **O que o plugin devolve não é confiável**: quem confere é o core, em cada capacidade.

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use av_core::integrations::{IntegrationError, ProviderId};
use av_core::providers::rules::{self, Registered};
use av_core::providers::{ConnectionTest, ProviderCli, ProviderHost, ProviderInfo, Reply, ToolCheck};
use serde_json::{Map, Value, json};

use super::embedded;
use super::extensions::Extensions;
use super::host::Hosts;
use super::manifest::Manifest;
use super::registry::{ApprovedPlugin, Runtime};
use super::rpc::{self, RpcError};

/// Prazo de um pedido, contando a subida do plugin sob demanda.
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// Publicar leva um pedido HTTPS por arquivo.
const PUBLISH_TIMEOUT: Duration = Duration::from_secs(600);
/// Vários repositórios numa consulta só.
const STATUS_TIMEOUT: Duration = Duration::from_secs(60);
/// Transcrever um ditado longo de uma vez, com o envio do áudio.
const SPEECH_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(crate) struct Snapshot {
    pub list: Arc<Vec<ProviderInfo>>,
    /// Restrição de projetos, pelo id do provedor.
    policies: HashMap<ProviderId, Extensions>,
    /// A configuração efetiva dos oficiais ligados, pelo id do plugin.
    pub configs: HashMap<String, Map<String, Value>>,
}

impl Snapshot {
    fn plugin_of(&self, provider: &ProviderId) -> Option<&str> {
        self.list.iter().find(|p| p.id == *provider).map(|p| p.plugin.as_str())
    }

    /// A configuração de um oficial ligado, com a do projeto por cima.
    pub(crate) fn config_in(&self, plugin: &str, project: Option<&str>) -> Map<String, Value> {
        let mut config = self.configs.get(plugin).cloned().unwrap_or_default();
        let policy = self.list.iter().find(|p| p.plugin == plugin).and_then(|p| self.policies.get(&p.id));
        if let Some(local) = policy.and_then(|policy| policy.project(project).ok()?) {
            config.extend(local.config.clone());
        }
        config
    }
}

/// A foto a partir do que está ligado. `runs`: o plugin de fora pode rodar aqui (sandbox, confiança no Windows).
/// `off`: os de fora que o usuário já aprovou e estão desligados. As regras deles ainda abrem e tiram os vínculos salvos.
pub(crate) fn snapshot(approved: &[ApprovedPlugin], off: &[Manifest], runs: impl Fn(&ApprovedPlugin) -> bool) -> Snapshot {
    let mut out = Snapshot::default();
    let mut list = Vec::new();
    for e in embedded::all() {
        let Some(provides) = e.manifest.provides.as_ref() else { continue };
        let on = approved.iter().find(|p| p.manifest.id == e.manifest.id);
        // Desligado, a configuração guardada não importa: as regras de endereço padrão bastam.
        let config = on.map(|p| p.config.clone()).unwrap_or_default();
        let mut info = provides.info(&e.manifest.id, &config, on.is_some());
        info.official = true;
        info.auto_pulls = auto_pulls(e, &config);
        info.cli = e.official.cli.map(|cli| ProviderCli {
            binary: cli.binary.into(),
            env_var: cli.env_var.into(),
            login: cli.login.into(),
            found: embedded::program(e.official).is_some(),
        });
        if let Some(plugin) = on {
            out.configs.insert(e.manifest.id.clone(), config);
            out.policies.insert(info.id.clone(), plugin.extensions.clone());
        }
        list.push(info);
    }
    for plugin in approved.iter().filter(|p| embedded::get(&p.manifest.id).is_none()) {
        let Some(provides) = &plugin.manifest.provides else { continue };
        let info = provides.info(&plugin.manifest.id, &plugin.config, runs(plugin));
        out.policies.insert(info.id.clone(), plugin.extensions.clone());
        list.push(info);
    }
    for manifest in off.iter().filter(|m| !list.iter().any(|p| p.plugin == m.id)).collect::<Vec<_>>() {
        if let Some(provides) = &manifest.provides {
            list.push(provides.info(&manifest.id, &Map::new(), false));
        }
    }
    out.list = Arc::new(list);
    out
}

/// A configuração dos oficiais que libera o assistente a publicar sem o clique. Sem o campo gravado, vale ligada.
fn auto_pulls(e: &embedded::Embedded, config: &Map<String, Value>) -> bool {
    let offered = e.manifest.settings_schema.as_ref().is_some_and(|schema| schema.fields.iter().any(|f| f.key == "auto_pulls"));
    offered && config.get("auto_pulls").and_then(Value::as_bool).unwrap_or(true)
}

/// Os oficiais como o app os conhece antes de o daemon responder: a configuração padrão, sem a CLI, que é da máquina.
#[cfg(test)]
fn defaults() -> String {
    let list: Vec<ProviderInfo> = embedded::all().iter()
        .filter_map(|e| Some((e, e.manifest.provides.as_ref()?)))
        .map(|(e, provides)| ProviderInfo { official: true, auto_pulls: auto_pulls(e, &Map::new()), ..provides.info(&e.manifest.id, &Map::new(), true) })
        .collect();
    serde_json::to_string_pretty(&list).unwrap() + "\n"
}

/// `UPDATE_PROVIDERS=1 cargo test -p av-daemon provedores_do_app_em_dia` grava.
#[test]
fn provedores_do_app_em_dia() {
    let root = std::env::var_os("CARGO_MANIFEST_DIR").expect("rode pelo cargo");
    let file = std::path::Path::new(&root).join("../../app/src/bindings/providers.json");
    if std::env::var_os("UPDATE_PROVIDERS").is_some() {
        std::fs::write(&file, defaults()).unwrap();
    }
    let current = std::fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
    assert!(current == defaults(), "app/src/bindings/providers.json está desatualizado: rode `UPDATE_PROVIDERS=1 cargo test -p av-daemon provedores_do_app_em_dia` e commite");
}

/// O erro do plugin como o core o entende. Os códigos são os do SDK (`codes`).
fn error(label: &str, e: RpcError) -> IntegrationError {
    match e.code {
        404 => IntegrationError::NotFound(e.message),
        409 => IntegrationError::Conflict(e.message),
        410 => IntegrationError::IssuesDisabled(e.message),
        400 => IntegrationError::Invalid(e.message),
        super::local::NOT_CONFIGURED => IntegrationError::NotReady(e.message),
        rpc::METHOD_NOT_FOUND => IntegrationError::Unsupported(label.to_owned()),
        _ => IntegrationError::Service(format!("{label}: {}", e.message)),
    }
}

/// A porta que o core usa.
pub struct PluginProviders {
    hosts: Weak<Hosts>,
}

impl PluginProviders {
    pub fn new(hosts: &Arc<Hosts>) -> Self {
        Self { hosts: Arc::downgrade(hosts) }
    }

    fn plugin(&self, provider: &ProviderId) -> Option<(Arc<Hosts>, String)> {
        let hosts = self.hosts.upgrade()?;
        let plugin = hosts.snapshot().plugin_of(provider)?.to_owned();
        Some((hosts, plugin))
    }
}

impl ProviderHost for PluginProviders {
    fn providers(&self) -> Arc<Vec<ProviderInfo>> {
        self.hosts.upgrade().map(|h| h.snapshot().list.clone()).unwrap_or_default()
    }

    fn serves(&self, provider: &ProviderId, project: Option<uuid::Uuid>) -> bool {
        let Some(hosts) = self.hosts.upgrade() else { return false };
        let id = project.map(|id| id.to_string());
        hosts.snapshot().policies.get(provider).is_none_or(|policy| !policy.restricted() || policy.project(id.as_deref()).is_ok())
    }

    fn call<'a>(&'a self, provider: &'a ProviderId, method: &'a str, mut params: Value) -> Reply<'a> {
        Box::pin(async move {
            let (hosts, plugin) = self.plugin(provider).ok_or_else(|| IntegrationError::NotConfigured(provider.to_string()))?;
            let label = hosts.snapshot().list.iter().find(|p| p.id == *provider).map(|p| p.label.clone()).unwrap_or_default();
            let policy = hosts.snapshot().policies.get(provider).filter(|p| p.restricted()).cloned();
            if let Some(policy) = policy {
                params = only_allowed(&hosts, provider, policy, params).await?;
            }
            let timeout = match method {
                "pulls/publish" => PUBLISH_TIMEOUT,
                "repos/status" | "models/list" => STATUS_TIMEOUT,
                "speech/finish" => SPEECH_TIMEOUT,
                _ => TIMEOUT,
            };
            hosts.provider_request(&plugin, method, params, timeout).await.map_err(|e| error(&label, e))
        })
    }

    fn put_file(&self, provider: &ProviderId, bytes: Vec<u8>) -> String {
        self.plugin(provider).map(|(hosts, plugin)| hosts.files.put(&plugin, bytes)).unwrap_or_default()
    }

    fn take_file(&self, provider: &ProviderId, id: &str) -> Option<Vec<u8>> {
        let (hosts, plugin) = self.plugin(provider)?;
        hosts.files.take(&plugin, id)
    }

    fn warn(&self, provider: &ProviderId, line: &str) {
        if let Some((hosts, plugin)) = self.plugin(provider) {
            hosts.warn(&plugin, line);
        }
    }

    fn git_helper(&self, host: &str) -> Option<String> {
        let snapshot = self.hosts.upgrade()?.snapshot();
        embedded::all().iter().find_map(|e| embedded::git_helper(e, host, snapshot.configs.get(&e.manifest.id)?))
    }
}

/// Um plugin preso a certos projetos só recebe os repositórios deles. O pedido com `project` é conferido pelo hospedeiro.
async fn only_allowed(hosts: &Arc<Hosts>, provider: &ProviderId, policy: Extensions, mut params: Value) -> Result<Value, IntegrationError> {
    if params["repo"].is_null() && params["repos"].is_null() {
        return Ok(params);
    }
    let (manager, wanted) = (hosts.manager().clone(), provider.clone());
    let allowed = tokio::task::spawn_blocking(move || {
        let projects = manager.projects().unwrap_or_default().into_iter().filter(|p| policy.project(Some(&p.id.to_string())).is_ok());
        let remotes = projects.filter_map(|p| av_core::providers::detect(std::path::Path::new(&p.path)).ok()?);
        remotes.filter(|r| r.provider == wanted).map(|r| [r.host, r.owner, r.repo].map(|t| t.to_lowercase())).collect::<Vec<_>>()
    }).await.map_err(|e| IntegrationError::Other(e.to_string()))?;
    let fits = |repo: &Value| allowed.contains(&["host", "owner", "repo"].map(|key| repo[key].as_str().unwrap_or_default().to_lowercase()));
    if !params["repo"].is_null() && !fits(&params["repo"]) {
        return Err(IntegrationError::Invalid("o plugin está limitado a certos projetos, e este repositório não é de um deles".into()));
    }
    if let Some(repos) = params["repos"].as_array_mut() {
        repos.retain(fits);
    }
    Ok(params)
}

impl Hosts {
    /// Refaz a foto e as regras de endereço. Mudou? O core esquece o que guardou dos provedores, e o app relê.
    pub(crate) fn refresh_providers(&self, approved: &[ApprovedPlugin], off: &[Manifest], runs: impl Fn(&ApprovedPlugin) -> bool) {
        let next = snapshot(approved, off, |plugin| runs(plugin) && !matches!(self.runtime(&plugin.manifest.id), Some(Runtime::Blocked(_))));
        let before = self.snapshot();
        if before.list == next.list && before.configs == next.configs && before.policies == next.policies {
            return;
        }
        rules::register(next.list.iter().map(|p| Registered { provider: p.id.clone(), rules: p.rules.clone() }).collect());
        self.set_snapshot(next);
        self.manager().providers_changed();
        // Também quando a mudança veio da CLI ou de outra janela.
        self.manager().notify_plugins_changed();
    }
}

/// Confere de verdade o login de cada oficial: a CLI, a versão e a conta.
pub(crate) async fn check_logins(hosts: &Arc<Hosts>) -> Vec<ToolCheck> {
    let checks = embedded::all().iter().filter_map(|e| Some((e, e.official.cli.as_ref()?, e.manifest.provides.as_ref()?))).map(|(e, cli, provides)| async move {
        let (requested, source) = embedded::requested(cli);
        let path = embedded::program(e.official).map(|p| p.display().to_string());
        let mut check = ToolCheck {
            provider: provides.provider.clone(),
            name: provides.label.clone(),
            binary: cli.binary.into(),
            requested,
            source,
            env_var: cli.env_var.into(),
            login: cli.login.into(),
            path,
            version: None,
            account: None,
            error: None,
            optional: e.official.server.is_some(),
        };
        // Desligado, nada é perguntado ao serviço: não é falta de login.
        let config = hosts.snapshot().configs.get(&e.manifest.id).cloned();
        // Sem a CLI, o servidor do usuário ainda pode atender.
        if check.path.is_some() || check.optional {
            let login = async {
                match config {
                    None => {}
                    Some(_) if provides.reports_account => match test(hosts, &e.manifest.id, None).await {
                        Ok(found) => check.account = found.account,
                        Err(e) => check.error = Some(e.to_string()),
                    },
                    Some(config) => {
                        hosts.logins.forget(&e.manifest.id);
                        check.error = hosts.login(e, (&provides.login_host(), ""), &config, &mut embedded::Tries::default()).await.and_then(Result::err);
                    }
                }
            };
            (check.version, _) = tokio::join!(embedded::version(e.official), login);
        }
        check
    });
    futures_util::future::join_all(checks).await
}

/// O plugin aceita esta configuração? O esquema só confere cada campo; quem sabe que um depende do outro é o plugin. A fonte de
/// itens responde por `work_items/source`; os outros, por `config/check`, que é opcional.
/// Só o erro da configuração conta: o resto não impede de salvar.
pub(crate) async fn check_config(hosts: &Arc<Hosts>, plugin: &str, config: &Map<String, Value>) -> Result<(), IntegrationError> {
    let Some(e) = embedded::get(plugin) else { return Ok(()) };
    let items = e.manifest.provides.as_ref().is_some_and(|p| p.capabilities.contains(&av_core::providers::Capability::WorkItems));
    let method = if items { "work_items/source" } else { "config/check" };
    let params = json!({ "project": { "id": null, "path": "", "name": "", "remote": null }, "filters": {}, "config": config });
    match hosts.provider_request(plugin, method, params, TIMEOUT).await.map_err(|e| error(plugin, e)) {
        Err(e @ IntegrationError::Invalid(_)) => Err(e),
        _ => Ok(()),
    }
}

/// Testa a conexão com a configuração dada (a da tela, ainda não salva) ou com a salva.
pub(crate) async fn test(hosts: &Arc<Hosts>, plugin: &str, config: Option<Map<String, Value>>) -> Result<ConnectionTest, IntegrationError> {
    let mut params = json!({});
    if let Some(config) = config {
        params["config"] = Value::Object(config);
    }
    let reply = hosts.provider_request(plugin, "account/test", params, TIMEOUT).await.map_err(|e| error(plugin, e))?;
    Ok(ConnectionTest {
        account: av_core::integrations::untrusted::label(&reply["account"]),
        items: reply["items"].as_u64().and_then(|n| usize::try_from(n).ok()),
        note: av_core::integrations::untrusted::label(&reply["note"]),
    })
}
