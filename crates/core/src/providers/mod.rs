//! Os provedores: quem atende cada capacidade do agent-vision (issues, pull requests, CI, clone...), sempre um plugin
//! (ADR 0071). O core define o que cada capacidade pede e devolve; quem fala com o serviço é o plugin.
//!
//! # Regras
//!
//! - **Uma porta só** ([`ProviderHost`]), que o daemon atende com os plugins. O core não sabe o que é um plugin, não
//!   abre CLI de serviço e não tem rede.
//! - **As telas e as regras perguntam pela capacidade** ([`Providers::with`]), nunca pelo nome do provedor.
//! - **O que volta não é confiável**: cada capacidade confere a resposta antes de usar (`integrations::untrusted` nos
//!   itens, [`pulls`] nos pull requests).
//! - **O contrato** (métodos, campos e limites) está em `docs/referencia/provedores.md`; mudou aqui, mude lá.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::git_remote::{Login, Source};
use crate::integrations::{IntegrationError, ProjectRef, ProviderId};

pub mod code;
pub mod context;
pub mod pulls;
pub mod review;
pub mod rules;
pub mod speech;

pub use rules::{LinkKind, Remote, UrlRules};
pub use speech::{SpeechFeatures, SpeechModel};

/// O que um provedor sabe fazer. O reconhecimento de endereços não é uma capacidade: são as regras do manifesto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// `work_items/*`: a janela Work items, a Entrada, o Delegar, o planejamento e a vigia.
    WorkItems,
    /// `pulls/*`: o pull request da tarefa, com os checks, e os gatilhos de PR dos bots.
    Pulls,
    /// `repos/status`: o resumo do repositório nos projetos.
    RepoStatus,
    /// `pulls/view` e `issues/view`: os pull requests e issues ligados à conversa.
    Links,
    /// O login do git ao clonar e atualizar um projeto.
    GitAuth,
    /// `account/test`: testar a conexão.
    Account,
    /// `code/overview`: o que um índice de código sabe do repositório do projeto.
    CodeInsights,
    /// `models/list`: benchmarks e preços de modelos.
    Models,
    /// `speech/*`: a fala do ditado em texto.
    Speech,
    /// `review/check`: o que há de errado no diff de uma tarefa.
    ReviewChecks,
    /// `context/list` e `context/get`: itens para o `@` da conversa.
    ContextItems,
}

/// O ícone dos itens de uma fonte. Um conjunto fechado: o app desenha, o plugin só escolhe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ItemIcon {
    #[default]
    List,
    Issue,
    Board,
}

/// A cor de uma fonte. São nomes, e não valores, para o contraste valer em todos os temas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ItemColor {
    #[default]
    Neutral,
    Purple,
    Blue,
    Cyan,
    Orange,
    Red,
    Pink,
}

/// Como a fonte chama os itens dela num idioma. O que falta usa o texto genérico do app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default, deny_unknown_fields)]
pub struct ItemTexts {
    /// O item de origem (`Issue do GitHub`).
    pub item: Option<String>,
    /// A ação de comentar na origem (`Comentar na issue`).
    pub comment: Option<String>,
    /// O título do painel da sprint (`Issues do GitHub`).
    pub board: Option<String>,
}

/// Os textos nos idiomas do app. Sem o texto em português, vale o inglês.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default, deny_unknown_fields)]
pub struct ItemLabels {
    pub en: ItemTexts,
    pub pt: ItemTexts,
}

/// A aparência da fonte nas telas (`[provides.work_items.appearance]`). Sem ela, vale a genérica.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default, deny_unknown_fields)]
pub struct ItemAppearance {
    pub icon: ItemIcon,
    pub color: ItemColor,
    pub labels: ItemLabels,
}

/// O que a fonte de itens tem além do básico.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default, deny_unknown_fields)]
pub struct ItemFeatures {
    /// Atende `work_items/source`: o plugin diz, por projeto, se há fonte e com que nome. Sem isso, vale para todos.
    pub source: bool,
    /// O id é só dígitos, com `#` opcional na frente.
    pub numeric_ids: bool,
    /// Atende `work_items/columns`.
    pub columns: bool,
    /// Atende `work_items/mentions`.
    pub mentions: bool,
    /// Atende `work_items/image`.
    pub images: bool,
    /// Os filtros que `work_items/list` aceita: `mine` e `sprint`.
    pub filters: Vec<String>,
    /// O comentário publicado é mostrado como Markdown.
    pub markdown_comments: bool,
    /// Os ids de estado que fecham o item. Vazio: o app decide pelo nome.
    pub closed_states: Vec<String>,
    /// Ícone, cor e textos da fonte.
    pub appearance: ItemAppearance,
}

/// O que o provedor tem além do básico nos pull requests.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default, deny_unknown_fields)]
pub struct PullFeatures {
    /// Atende `pulls/text` e `pulls/edit`: ler e trocar o título e a descrição de um pull request aberto.
    pub edit_text: bool,
    /// Onde o serviço procura o modelo de descrição no repositório, na ordem. O nome do arquivo vale em qualquer caixa.
    pub templates: Vec<String>,
}

/// O serviço de onde vêm os benchmarks e os preços (`[provides.models]`): os links que o app mostra.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default, deny_unknown_fields)]
pub struct ModelFeatures {
    /// A página do serviço, para o crédito dos dados.
    pub site: Option<String>,
    /// Onde o usuário consegue uma chave.
    pub keys: Option<String>,
}

/// A CLI que guarda o login do serviço, quando o provedor usa uma.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProviderCli {
    pub binary: String,
    /// A variável que troca o executável.
    pub env_var: String,
    /// O comando que faz o login.
    pub login: String,
    /// Foi encontrada no PATH do daemon.
    pub found: bool,
}

/// O login de um serviço conferido de verdade (`GET /api/system/tools`): a CLI que o guarda, a versão e a conta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolCheck {
    pub provider: ProviderId,
    /// Nome do provedor para a tela.
    pub name: String,
    pub binary: String,
    /// O que o daemon procura: o valor de `env_var`, quando definida, ou o nome padrão (`binary`).
    pub requested: String,
    pub source: crate::model::BinarySource,
    pub env_var: String,
    /// O comando que faz o login.
    pub login: String,
    /// Caminho encontrado; `None`: não está instalada (ou `requested` não existe).
    pub path: Option<String>,
    pub version: Option<String>,
    /// Conta logada, quando o serviço diz.
    pub account: Option<String>,
    pub error: Option<String>,
    /// Faltar não é um problema: o serviço é do próprio usuário, e ele pode não usar.
    #[serde(default)]
    pub optional: bool,
}

/// Resultado de "Testar conexão".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ConnectionTest {
    /// Conta logada, quando o serviço diz.
    pub account: Option<String>,
    /// Itens que a configuração encontrou, quando o provedor conta.
    pub items: Option<usize>,
    /// Por onde ele fala e o que vale saber disso: o servidor em uso, um endereço sem criptografia.
    #[serde(default)]
    pub note: Option<String>,
}

/// Um provedor, como o app e o core o veem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "Provider")]
pub struct ProviderInfo {
    pub id: ProviderId,
    /// O plugin que o atende.
    pub plugin: String,
    /// Nome para a tela.
    pub label: String,
    pub capabilities: Vec<Capability>,
    /// O plugin está ligado e pode rodar. Desligado, o provedor só serve para reconhecer endereços.
    pub enabled: bool,
    /// Já vem com o app.
    #[serde(default)]
    pub official: bool,
    /// O assistente, no nível total, abre e atualiza sem o clique o pull request do que ele delegou. É a configuração
    /// `auto_pulls` do plugin, e só um oficial a tem: um de fora sempre pede o clique.
    #[serde(default)]
    pub auto_pulls: bool,
    #[serde(default)]
    pub cli: Option<ProviderCli>,
    #[serde(default)]
    pub work_items: ItemFeatures,
    #[serde(default)]
    pub pulls: PullFeatures,
    #[serde(default)]
    pub models: ModelFeatures,
    #[serde(default)]
    pub speech: SpeechFeatures,
    #[serde(default)]
    pub rules: UrlRules,
}

impl ProviderInfo {
    pub fn offers(&self, capability: Capability) -> bool {
        self.enabled && self.capabilities.contains(&capability)
    }
}

pub type Reply<'a> = Pin<Box<dyn Future<Output = Result<Value, IntegrationError>> + Send + 'a>>;

/// Quem hospeda os provedores: o daemon, com os plugins.
pub trait ProviderHost: Send + Sync {
    /// Todos os provedores, ligados ou não, os oficiais primeiro. Barato: é uma foto em memória.
    fn providers(&self) -> Arc<Vec<ProviderInfo>>;
    /// O provedor vale para este projeto? Sem projeto cadastrado, só se ele não tem restrição.
    fn serves(&self, provider: &ProviderId, project: Option<uuid::Uuid>) -> bool;
    /// Um pedido do contrato. `params.project.id`, quando vem, escolhe a configuração do projeto.
    fn call<'a>(&'a self, provider: &'a ProviderId, method: &'a str, params: Value) -> Reply<'a>;
    /// Deixa um conteúdo à disposição do provedor até o [`Files`] sair de escopo, e devolve o id dele.
    fn put_file(&self, provider: &ProviderId, bytes: Vec<u8>) -> String;
    /// Tira um conteúdo que o provedor guardou.
    fn take_file(&self, provider: &ProviderId, id: &str) -> Option<Vec<u8>>;
    /// Um aviso no log do provedor: o que o core descartou do que ele mandou.
    fn warn(&self, provider: &ProviderId, line: &str);
    /// O `credential.helper` do git para um host, já como o git espera, se algum provedor ligado o atende.
    fn git_helper(&self, host: &str) -> Option<String>;
}

/// Os provedores do `Manager`. Sem [`Providers::set_host`], não há nenhum.
#[derive(Default)]
pub struct Providers {
    host: RwLock<Option<Arc<dyn ProviderHost>>>,
}

impl Providers {
    pub fn set_host(&self, host: Arc<dyn ProviderHost>) {
        *self.host.write().unwrap_or_else(|e| e.into_inner()) = Some(host);
    }

    pub fn host(&self) -> Option<Arc<dyn ProviderHost>> {
        self.host.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn all(&self) -> Arc<Vec<ProviderInfo>> {
        self.host().map(|h| h.providers()).unwrap_or_default()
    }

    pub fn get(&self, id: &ProviderId) -> Option<ProviderInfo> {
        self.all().iter().find(|p| p.id == *id).cloned()
    }

    /// Os provedores ligados que oferecem a capacidade.
    pub fn with(&self, capability: Capability) -> Vec<ProviderInfo> {
        self.all().iter().filter(|p| p.offers(capability)).cloned().collect()
    }

    /// Pede ao provedor, se ele está ligado e oferece a capacidade.
    pub async fn call(&self, id: &ProviderId, capability: Capability, method: &str, params: Value) -> Result<Value, IntegrationError> {
        let host = self.host().ok_or_else(|| IntegrationError::NotConfigured(id.to_string()))?;
        let info = host.providers().iter().find(|p| p.id == *id).cloned();
        match info {
            None => Err(IntegrationError::NotConfigured(id.to_string())),
            Some(info) if !info.enabled => Err(IntegrationError::Off(info.label, info.plugin)),
            Some(info) if !info.capabilities.contains(&capability) => Err(IntegrationError::Unsupported(info.label)),
            Some(_) => host.call(id, method, params).await,
        }
    }

    /// O provedor atende o projeto (um plugin pode estar preso a alguns).
    pub fn serves(&self, id: &ProviderId, project: uuid::Uuid) -> bool {
        self.host().is_some_and(|host| host.serves(id, Some(project)))
    }

    /// O que se sabe do login de um repositório. A dica só vem do provedor dono do endereço, e só em `https`: por SSH,
    /// a chave é da máquina.
    pub(crate) fn git_login(&self, source: &Source) -> Login {
        let Some(host) = self.host() else { return Login::default() };
        let owner = source.url.starts_with("https://").then(|| rules::parse_remote(&source.url)).flatten();
        let hint = owner.and_then(|remote| {
            let info = self.get(&remote.provider).filter(|info| info.capabilities.contains(&Capability::GitAuth))?;
            Some(format!("{} por https: `{}`", info.label, info.cli?.login))
        });
        Login { helper: host.git_helper(&source.host), hint }
    }
}

/// Os arquivos de uma operação: somem quando ela acaba, tenha dado certo ou não.
pub struct Files {
    host: Arc<dyn ProviderHost>,
    provider: ProviderId,
    ids: Vec<String>,
}

impl Files {
    pub fn new(host: Arc<dyn ProviderHost>, provider: ProviderId) -> Self {
        Self { host, provider, ids: Vec::new() }
    }

    pub fn put(&mut self, bytes: Vec<u8>) -> String {
        let id = self.host.put_file(&self.provider, bytes);
        self.ids.push(id.clone());
        id
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        for id in &self.ids {
            self.host.take_file(&self.provider, id);
        }
    }
}

/// O que valia para tudo antes de o provedor ser gravado (ADR 0071): só para ler tarefas antigas.
pub(crate) mod legacy {
    use crate::integrations::ProviderId;

    pub(crate) fn provider() -> ProviderId {
        ProviderId::new("github").expect("id válido")
    }

    pub(crate) fn host() -> String {
        "github.com".into()
    }
}

/// O projeto como um provedor o recebe (`project` do contrato).
pub fn project_value(project: &ProjectRef, remote: Option<&Remote>) -> Value {
    json!({ "id": project.id, "path": project.path, "name": project.name, "remote": remote.map(remote_value) })
}

/// Um repositório como um provedor o recebe.
pub fn remote_value(remote: &Remote) -> Value {
    json!({ "provider": remote.provider, "host": remote.host, "owner": remote.owner, "repo": remote.repo })
}

/// O repositório que contém `path`, pelo remote: `origin`, depois `upstream`, depois o primeiro reconhecido. `None` fora
/// de um repositório ou sem remote de um provedor conhecido.
pub fn detect(path: &Path) -> anyhow::Result<Option<Remote>> {
    let repo = match git2::Repository::discover(path) {
        Ok(repo) => repo,
        Err(e) if e.code() == git2::ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let names = repo.remotes()?;
    let mut names: Vec<&str> = names.iter().filter_map(|name| name.ok()).collect();
    names.sort_by_key(|name| match *name {
        "origin" => 0,
        "upstream" => 1,
        _ => 2,
    });
    let mut remotes = names.into_iter().filter_map(|name| repo.find_remote(name).ok());
    Ok(remotes.find_map(|remote| remote.url().ok().and_then(rules::parse_remote)))
}

/// As regras e os provedores oficiais nos testes do core, lidos dos manifestos de verdade.
#[cfg(test)]
pub(crate) mod testing {
    use super::rules::{Registered, UrlRules};
    use super::*;

    pub(crate) fn official() -> Vec<Registered> {
        [include_str!("../../../official-plugins/github/plugin.toml"), include_str!("../../../official-plugins/azure-devops/plugin.toml")]
            .into_iter()
            .map(|text| {
                let manifest: toml::Value = toml::from_str(text).unwrap();
                let provides = manifest["provides"].clone();
                Registered {
                    provider: ProviderId::new(provides["provider"].as_str().unwrap()).unwrap(),
                    rules: provides.try_into::<UrlRules>().unwrap(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Arc<Vec<ProviderInfo>>);

    impl ProviderHost for Fake {
        fn providers(&self) -> Arc<Vec<ProviderInfo>> {
            self.0.clone()
        }
        fn serves(&self, _: &ProviderId, _: Option<uuid::Uuid>) -> bool {
            true
        }
        fn call<'a>(&'a self, provider: &'a ProviderId, _: &'a str, _: Value) -> Reply<'a> {
            Box::pin(async { Err(IntegrationError::NotConfigured(provider.to_string())) })
        }
        fn put_file(&self, _: &ProviderId, _: Vec<u8>) -> String {
            String::new()
        }
        fn take_file(&self, _: &ProviderId, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn warn(&self, _: &ProviderId, _: &str) {}
        fn git_helper(&self, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn a_dica_de_login_do_clone_e_do_provedor_do_endereco() {
        let info = |id: &str, label: &str, capability: Capability, login: &str| ProviderInfo {
            id: ProviderId::new(id).unwrap(),
            plugin: id.into(),
            label: label.into(),
            capabilities: vec![capability],
            enabled: true,
            official: true,
            auto_pulls: false,
            cli: Some(ProviderCli { binary: "x".into(), env_var: "X".into(), login: login.into(), found: true }),
            work_items: ItemFeatures::default(),
            rules: UrlRules::default(),
            pulls: PullFeatures::default(),
            models: ModelFeatures::default(),
            speech: SpeechFeatures::default(),
        };
        let providers = Providers::default();
        let hint = |providers: &Providers, url: &str| providers.git_login(&Source::parse(url).unwrap()).hint;
        assert_eq!(hint(&providers, "https://github.com/dono/app"), None, "sem provedores");
        providers.set_host(Arc::new(Fake(Arc::new(vec![
            info("github", "GitHub", Capability::GitAuth, "gh auth login"),
            info("azure_devops", "Azure DevOps", Capability::WorkItems, "az login"),
        ]))));
        assert_eq!(hint(&providers, "https://github.com/dono/app").as_deref(), Some("GitHub por https: `gh auth login`"));
        for url in ["https://gitlab.com/dono/app", "git@github.com:dono/app.git", "https://dev.azure.com/org/P/_git/app"] {
            assert_eq!(hint(&providers, url), None, "{url}");
        }
    }
}
