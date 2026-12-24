//! Integrações embutidas com serviços onde o trabalho é planejado (GitHub, Azure DevOps).
//!
//! Cada serviço implementa [`Integration`] usando a CLI oficial (`gh`, `az` com a extensão
//! `azure-devops`), que já tem o login do usuário: o daemon não guarda token nenhum. A
//! integração de um projeto é descoberta pelo remote do git (`github.com`, hosts do GitHub
//! Enterprise configurados no `gh` e `dev.azure.com`).
//!
//! Leem issues/work items abertos (`TaskSpec.source` guarda a origem), comentam neles
//! (`Integration::comment`) e mudam o estado deles (`Integration::states`/`set_state`: `gh issue
//! close`/`reopen`; `az boards work-item update --state`, com os estados do tipo do item lidos pela API
//! REST). A configuração (`IntegrationSettings`) fica na tabela `settings`; `sources` decide quais valem
//! para um projeto (GitHub pelo remote, Azure DevOps pelo board configurado ou pelo remote).
//!
//! **Fontes por registro:** o provedor de um item é um id de texto ([`ProviderId`]; `"github"` e
//! `"azure_devops"` como sempre foram gravados). As duas embutidas ficam em [`Provider`]/`Source`; outras
//! chegam de fora do core por [`ExternalSources`] (o daemon registra as dos plugins com
//! [`Integrations::set_external`]) e valem só para projetos cadastrados ([`ProjectRef::id`]). O formato do
//! id do item é de cada fonte ([`Integration::item_id`]: dígitos nas embutidas, [`text_item_id`] nas
//! externas), e o conteúdo de uma fonte externa passa por [`untrusted`] (só campos conhecidos, com tetos).
//! Uma fonte embutida nova é uma variante em `Provider`/`Source` e uma implementação de [`Integration`];
//! uma externa é só a implementação, entregue pelo [`ExternalSources`].
//!
//! Estado dos repositórios (`GET /api/github/status`): [`Integrations::github_status`] consulta os remotes
//! GitHub dos projetos cadastrados em lotes de até 50 repositórios por host com
//! `gh api graphql --hostname <host>`. `Manager::github_status` (`manager/projects.rs`) guarda o resultado
//! num cache próprio, separado do git local, com validade `Limits.github_status_secs`
//! (`AV_GITHUB_STATUS_SECS`, padrão 180); adicionar ou remover um projeto invalida esse cache.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::future::Future;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Output, Stdio};
use std::time::Duration;

use git2::Repository;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;
use uuid::Uuid;

use crate::cache::TtlCache;
use crate::html_markdown::{clip_markdown, html_to_markdown, html_to_markdown_within};

/// Id da fonte de um item (`github`, `azure_devops` ou o id de uma fonte externa, como um plugin):
/// texto no formato `[a-z][a-z0-9_-]{1,31}`.
///
/// É um texto, e não um enum, para que fontes de fora do core (plugins) caibam sem mexer aqui. O JSON é o
/// mesmo de quando era um enum (`"github"`, `"azure_devops"`): tarefas e filtros antigos continuam
/// valendo. O que é só das duas fontes embutidas (binário da CLI, `AV_GH_BIN`/`AV_AZ_BIN`, checagens)
/// fica em [`Provider`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "IntegrationProvider")]
pub struct ProviderId(String);

// À mão (e não `#[serde(try_from)]`, que o ts-rs não entende): texto no JSON, conferido na leitura.
impl Serialize for ProviderId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ProviderId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl ProviderId {
    pub const GITHUB: &str = "github";
    pub const AZURE_DEVOPS: &str = "azure_devops";

    /// Confere o formato. Erro com a mensagem para a API.
    pub fn new(id: impl Into<String>) -> std::result::Result<Self, String> {
        let id = id.into();
        if valid_provider_id(&id) { Ok(Self(id)) } else { Err(format!("provedor inválido: {}", clip_id(&id))) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// A fonte embutida com este id, se for uma.
    pub fn builtin(&self) -> Option<Provider> {
        self.0.parse().ok()
    }
}

/// `[a-z][a-z0-9_-]{1,31}`.
pub fn valid_provider_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (2..=32).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
}

fn clip_id(id: &str) -> String {
    id.chars().filter(|c| !c.is_control()).take(40).collect()
}

impl TryFrom<String> for ProviderId {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        Self::new(value)
    }
}

impl From<ProviderId> for String {
    fn from(value: ProviderId) -> Self {
        value.0
    }
}

impl From<Provider> for ProviderId {
    fn from(value: Provider) -> Self {
        Self(value.as_str().to_owned())
    }
}

impl std::str::FromStr for ProviderId {
    type Err = String;
    fn from_str(value: &str) -> std::result::Result<Self, String> {
        Self::new(value)
    }
}

impl std::fmt::Display for ProviderId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<Provider> for ProviderId {
    fn eq(&self, other: &Provider) -> bool {
        self.0 == other.as_str()
    }
}

impl PartialEq<&str> for ProviderId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// As duas fontes embutidas: o que só elas têm (CLI, variável do binário, checagens, configuração).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "BuiltinProvider")]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Github,
    AzureDevops,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Provider::Github => "GitHub",
            Provider::AzureDevops => "Azure DevOps",
        }
    }

    /// Como aparece no JSON (`github`, `azure_devops`).
    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Github => ProviderId::GITHUB,
            Provider::AzureDevops => ProviderId::AZURE_DEVOPS,
        }
    }

    pub fn id(self) -> ProviderId {
        self.into()
    }

    pub fn binary(self) -> &'static str {
        match self {
            Provider::Github => "gh",
            Provider::AzureDevops => "az",
        }
    }

    fn env_var(self) -> &'static str {
        match self {
            Provider::Github => "AV_GH_BIN",
            Provider::AzureDevops => "AV_AZ_BIN",
        }
    }
}

impl std::str::FromStr for Provider {
    type Err = String;

    fn from_str(value: &str) -> std::result::Result<Self, String> {
        match value {
            "github" => Ok(Provider::Github),
            "azure_devops" => Ok(Provider::AzureDevops),
            other => Err(format!("provedor inválido: {other}")),
        }
    }
}

/// Repositório remoto reconhecido a partir da URL do git.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Remote {
    Github {
        host: String,
        owner: String,
        repo: String,
    },
    AzureDevops {
        /// URL da organização (`https://dev.azure.com/org`).
        organization: String,
        /// Nome do projeto, sem codificação de URL.
        project: String,
        repo: String,
    },
}

impl Remote {
    pub fn provider(&self) -> Provider {
        match self {
            Remote::Github { .. } => Provider::Github,
            Remote::AzureDevops { .. } => Provider::AzureDevops,
        }
    }

    /// Nome curto para exibir (`dono/repo`, `org/projeto`).
    pub fn label(&self) -> String {
        match self {
            Remote::Github { owner, repo, .. } => format!("{owner}/{repo}"),
            Remote::AzureDevops { organization, project, .. } => {
                let org = organization.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
                let org = org.strip_suffix(".visualstudio.com").unwrap_or(org);
                let org = org.strip_prefix("https://").unwrap_or(org);
                format!("{org}/{project}")
            }
        }
    }

    /// Página do repositório (GitHub) ou do quadro (Azure DevOps).
    pub fn web_url(&self) -> String {
        match self {
            Remote::Github { host, owner, repo } => {
                format!("https://{host}/{}/{}", encode_segment(owner), encode_segment(repo))
            }
            Remote::AzureDevops { organization, project, .. } => {
                format!("{}/{}/_workitems", organization.trim_end_matches('/'), encode_segment(project))
            }
        }
    }

    /// Reconhece remotes do GitHub e do Azure DevOps (HTTPS ou SSH).
    /// Hosts Enterprise próprios precisam de `GH_HOST` ou de uma entrada no `hosts.yml` do gh.
    pub fn parse(url: &str) -> Option<Remote> {
        Self::parse_with_github_host(url, |host| configured_github_hosts().contains(host))
    }

    fn parse_with_github_host(url: &str, enterprise_host: impl FnOnce(&str) -> bool) -> Option<Remote> {
        let url = url.trim();
        let (host, path) = if let Some((_, rest)) = url.split_once("://") {
            let (authority, path) = rest.split_once('/')?;
            // Tira usuário (`org@dev.azure.com`) e porta.
            let host = authority.rsplit('@').next()?;
            (host.split(':').next()?, path)
        } else {
            // SSH no formato scp. No GHE.com o usuário pode ser o nome do tenant.
            let (authority, path) = url.split_once(':')?;
            // O usuário é opcional (`github.com:dono/repo.git` usa o da config do ssh).
            (authority.rsplit_once('@').map_or(authority, |(_, host)| host), path)
        };
        let host = host.to_ascii_lowercase();
        let parts: Vec<&str> = path.trim_matches('/').split('/').filter(|p| !p.is_empty()).collect();
        let strip_git = |s: &str| s.strip_suffix(".git").unwrap_or(s).to_owned();

        if host == "ssh.dev.azure.com" || host == "vs-ssh.visualstudio.com" {
            // `v3/org/projeto/repo`
            let [_v3, org, project, repo] = parts[..] else { return None };
            return Some(Remote::AzureDevops {
                organization: format!("https://dev.azure.com/{org}"),
                project: decode(project),
                repo: decode(&strip_git(repo)),
            });
        }
        if host == "dev.azure.com" {
            // `org/projeto/_git/repo`
            let [org, project, "_git", repo] = parts[..] else { return None };
            return Some(Remote::AzureDevops {
                organization: format!("https://dev.azure.com/{org}"),
                project: decode(project),
                repo: decode(&strip_git(repo)),
            });
        }
        if let Some(org) = host.strip_suffix(".visualstudio.com") {
            // `[DefaultCollection/]projeto/_git/repo`
            let parts = match parts.first() {
                Some(first) if first.eq_ignore_ascii_case("DefaultCollection") => &parts[1..],
                _ => &parts[..],
            };
            let [project, "_git", repo] = parts[..] else { return None };
            return Some(Remote::AzureDevops {
                organization: format!("https://{org}.visualstudio.com"),
                project: decode(project),
                repo: decode(&strip_git(repo)),
            });
        }
        if let [owner, repo] = parts[..]
            && valid_github_host(&host)
            && (known_github_host(&host) || enterprise_host(&host))
        {
            return Some(Remote::Github { host, owner: owner.to_owned(), repo: strip_git(repo) });
        }
        None
    }
}

fn valid_github_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            label.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                && label.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric)
                && label.len() <= 63
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn explicit_github_host(host: &str) -> bool {
    std::env::var("GH_HOST").is_ok_and(|configured| configured.eq_ignore_ascii_case(host))
}

fn known_github_host(host: &str) -> bool {
    host == "github.com"
        || host.strip_suffix(".ghe.com").is_some_and(|tenant| !tenant.is_empty() && !tenant.contains('.'))
        || explicit_github_host(host)
}

fn configured_github_hosts() -> HashSet<String> {
    let env_path = |var| std::env::var_os(var).filter(|value| !value.is_empty()).map(PathBuf::from);
    let dir = env_path("GH_CONFIG_DIR")
        .or_else(|| env_path("XDG_CONFIG_HOME").map(|path| path.join("gh")))
        // Como o `gh` decide: no Windows, `%APPDATA%\GitHub CLI`; nos outros, `~/.config/gh`.
        .or_else(|| if cfg!(windows) { env_path("APPDATA").map(|path| path.join("GitHub CLI")) } else { None })
        .or_else(|| crate::paths::home().map(|path| path.join(".config/gh")));
    // Um caminho relativo pode cair dentro do projeto. Só a configuração local do usuário dá confiança ao host.
    let Some(dir) = dir.filter(|path| path.is_absolute()) else { return HashSet::new() };
    let path = dir.join("hosts.yml");
    const MAX_HOST_CONFIG: u64 = 1024 * 1024;
    if !path.metadata().is_ok_and(|info| info.is_file() && info.len() <= MAX_HOST_CONFIG) {
        return HashSet::new();
    }
    let mut yaml = String::new();
    if std::fs::File::open(path)
        .and_then(|file| file.take(MAX_HOST_CONFIG + 1).read_to_string(&mut yaml))
        .is_ok_and(|len| len as u64 <= MAX_HOST_CONFIG)
    {
        parse_github_hosts(&yaml)
    } else {
        HashSet::new()
    }
}

fn parse_github_hosts(yaml: &str) -> HashSet<String> {
    // No formato gerado pelo gh cada host é uma chave simples na primeira coluna.
    // Só extraímos os nomes dessas chaves. Credenciais e usuários ficam dentro do mapa.
    yaml.lines()
        .filter_map(|line| line.trim_end().strip_suffix(':'))
        .filter(|host| valid_github_host(host))
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Remote do repositório que contém `path`: `origin`, depois `upstream`, depois o primeiro
/// reconhecido. `None` fora de um repositório ou sem remote do GitHub/Azure DevOps.
pub fn detect(path: &Path) -> anyhow::Result<Option<Remote>> {
    let repo = match Repository::discover(path) {
        Ok(repo) => repo,
        Err(e) if e.code() == git2::ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let names = repo.remotes()?;
    let mut names: Vec<&str> = names.iter().filter_map(|name| name.ok().flatten()).collect();
    names.sort_by_key(|name| match *name {
        "origin" => 0,
        "upstream" => 1,
        _ => 2,
    });
    let configured = OnceCell::new();
    Ok(names
        .into_iter()
        .filter_map(|name| repo.find_remote(name).ok())
        .find_map(|remote| remote.url().ok().and_then(|url| {
            Remote::parse_with_github_host(url, |host| configured.get_or_init(configured_github_hosts).contains(host))
        })))
}

/// Issue do GitHub ou work item do Azure DevOps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItem {
    pub provider: ProviderId,
    /// Número da issue ou id do work item.
    pub id: String,
    pub title: String,
    /// Tipo no Azure DevOps (`Bug`, `User Story`); `None` no GitHub.
    pub kind: Option<String>,
    pub state: Option<String>,
    /// Página do item no navegador.
    pub url: String,
    /// Labels do GitHub ou tags do Azure DevOps.
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub updated_at: Option<String>,
    /// Coluna do board (Azure Boards).
    #[serde(default)]
    pub column: Option<String>,
    /// Descrição em Markdown. Só vem ao buscar um item; a lista não traz.
    pub body: Option<String>,
    /// Item pai (Feature, Epic). Só no Azure DevOps.
    #[serde(default)]
    pub parent: Option<WorkItemRelative>,
    /// Itens filhos (as Tasks de uma User Story). Só no Azure DevOps e só ao buscar um item.
    #[serde(default)]
    pub children: Vec<WorkItemRelative>,
    /// Os últimos comentários, do mais antigo ao mais novo. Só ao buscar um item.
    #[serde(default)]
    pub comments: Vec<WorkItemComment>,
    /// Os arquivos anexados ao item. Só no Azure DevOps e só ao buscar um item.
    #[serde(default)]
    pub attachments: Vec<WorkItemAttachment>,
    /// 1 é a mais alta.
    #[serde(default)]
    pub priority: Option<u32>,
    /// Marcado como bloqueado no campo próprio da fonte (as tags são com quem mostra).
    #[serde(default)]
    pub blocked: bool,
    /// Por que está bloqueado. Só ao buscar um item.
    #[serde(default)]
    pub blocked_reason: Option<String>,
    /// Quando entrou no estado atual. `updated_at` muda com qualquer edição.
    #[serde(default)]
    pub state_changed_at: Option<String>,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub comment_count: Option<u32>,
    /// Iteração, sem o nome do projeto na frente.
    #[serde(default)]
    pub sprint: Option<String>,
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    /// Itens relacionados, sem hierarquia. Só ao buscar um item.
    #[serde(default)]
    pub related: Vec<WorkItemRelative>,
    /// Pull requests vinculados. Só ao buscar um item.
    #[serde(default)]
    pub pulls: Vec<WorkItemPull>,
}

impl WorkItem {
    /// O item como a lista mostra: sem descrição, filhos, relacionados, comentários nem anexos.
    fn summary(self) -> Self {
        WorkItem {
            body: None,
            children: Vec::new(),
            comments: Vec::new(),
            attachments: Vec::new(),
            blocked_reason: None,
            related: Vec::new(),
            pulls: Vec::new(),
            ..self
        }
    }
}

/// Pull request vinculado a um work item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemPull {
    pub number: u64,
    /// Vazio quando a fonte não diz de que repositório ele é: o Azure DevOps guarda, nos do GitHub, um id
    /// interno que a API dele não traduz.
    pub url: Option<String>,
}

/// Pai ou filho de um work item, com o que basta para mostrar e abrir.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemRelative {
    pub id: String,
    pub title: String,
    pub kind: Option<String>,
    pub state: Option<String>,
    pub url: String,
}

/// Comentário de uma issue ou work item, em Markdown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemComment {
    pub author: Option<String>,
    pub created_at: Option<String>,
    pub body: String,
}

/// Arquivo anexado a um work item, para abrir no navegador.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemAttachment {
    pub name: String,
    /// Em bytes, quando a fonte diz.
    pub size: Option<u64>,
    pub url: String,
}

/// Imagem do corpo ou dos comentários de um item. O tipo sai dos bytes, nunca do que a fonte diz.
#[derive(Debug, Clone)]
pub struct ItemImage {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

/// Um estado para o qual o item pode ir (`GET .../work-items/{item}/states`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemState {
    /// O que vai em `set_state` (`open`/`closed` no GitHub, o nome do estado no Azure DevOps).
    pub id: String,
    pub label: String,
    /// É o estado atual do item.
    pub current: bool,
}

/// O projeto cuja fonte se consulta. `id` é `None` numa pasta fora dos projetos cadastrados (o
/// comentário de uma tarefa avulsa): só as fontes embutidas valem ali.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRef {
    pub id: Option<Uuid>,
    pub path: PathBuf,
    pub name: String,
}

impl From<PathBuf> for ProjectRef {
    fn from(path: PathBuf) -> Self {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Self { id: None, path, name }
    }
}

/// Uma fonte que vem de fora do core (o daemon registra as dos plugins por [`ExternalSources`]).
pub struct ExternalSource {
    pub provider: ProviderId,
    /// Nome para a tela.
    pub name: String,
    /// O que a tela mostra ao lado do nome.
    pub label: String,
    pub url: String,
    pub integration: Box<dyn Integration>,
}

/// Ponto de extensão das fontes: quem está fora do core (o daemon, com os plugins) diz que outras
/// fontes valem para um projeto. O core não sabe de onde elas vêm; só chama [`Integration`].
pub trait ExternalSources: Send + Sync {
    /// As fontes extras do projeto. Ids iguais aos das embutidas são ignorados.
    fn sources<'a>(&'a self, project: &'a ProjectRef) -> Pin<Box<dyn Future<Output = Vec<ExternalSource>> + Send + 'a>>;
}

/// Quantos comentários o item traz (os mais recentes).
const COMMENT_LIMIT: usize = 10;
/// Tamanho máximo de cada comentário, em caracteres: o texto vem de outras pessoas e vai para o prompt.
const COMMENT_CHARS: usize = 4000;
/// Quantos filhos o item traz.
const CHILDREN_LIMIT: usize = 50;
const RELATED_LIMIT: usize = 30;
const PULLS_LIMIT: usize = 20;
const REASON_CHARS: usize = 200;

fn comment_of(author: Option<String>, created_at: Option<String>, body: &str) -> Option<WorkItemComment> {
    let body = body.trim();
    if body.is_empty() {
        return None;
    }
    let mut text: String = body.chars().take(COMMENT_CHARS).collect();
    if text.len() < body.len() {
        text.push('…');
    }
    Some(WorkItemComment { author, created_at, body: text })
}

/// Estado do CI no último commit da branch padrão.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum CiState {
    Success,
    Failure,
    Pending,
    #[default]
    None,
}

/// Resumo de um repositório GitHub associado a um projeto do av.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub struct RepoStatus {
    pub project_id: Uuid,
    pub repo: String,
    pub url: String,
    pub default_branch: Option<String>,
    pub ci: CiState,
    /// Link de um dos dez primeiros checks da branch padrão, com preferência por falhas.
    pub ci_url: Option<String>,
    pub open_prs: u64,
    pub my_prs: u64,
    pub my_prs_failing: u64,
    pub review_requested: u64,
    pub open_issues: u64,
    pub pushed_at: Option<String>,
    pub error: Option<String>,
}

/// Uma fonte de itens disponível para um projeto, para a UI.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct IntegrationInfo {
    pub provider: ProviderId,
    /// Nome da fonte para a tela (`GitHub`, `Azure DevOps` ou o rótulo do plugin).
    pub name: String,
    /// `dono/repo` ou `org/projeto/time` (numa fonte de plugin, o rótulo dela).
    pub label: String,
    /// Repositório ou board no navegador (vazio numa fonte de plugin sem página).
    pub url: String,
    /// A CLI da fonte embutida (`gh`, `az`); vazio numa fonte externa.
    pub binary: String,
    /// A CLI foi encontrada no PATH do daemon (a fonte externa listada está sempre disponível).
    pub available: bool,
    /// O board tem time configurado: dá para filtrar pela sprint atual (só Azure DevOps).
    #[serde(default)]
    pub sprint: bool,
}

/// Nível do backlog do Azure Boards: qual categoria de work item listar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum BacklogLevel {
    /// Todos os tipos.
    #[default]
    All,
    /// User Story, Product Backlog Item, Requirement ou Issue, conforme o processo.
    Requirements,
    Features,
    Epics,
}

impl BacklogLevel {
    fn category(self) -> Option<&'static str> {
        match self {
            BacklogLevel::All => None,
            BacklogLevel::Requirements => Some("Microsoft.RequirementCategory"),
            BacklogLevel::Features => Some("Microsoft.FeatureCategory"),
            BacklogLevel::Epics => Some("Microsoft.EpicCategory"),
        }
    }
}

/// Configuração das integrações, guardada pelo daemon e editada na tela de configurações.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct IntegrationSettings {
    pub github: GithubSettings,
    pub azure_devops: AzureSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct GithubSettings {
    /// Lista as issues dos projetos cujo remote é do GitHub.
    pub enabled: bool,
    /// Só as issues atribuídas a quem está logado no `gh`.
    pub assigned_to_me: bool,
}

impl Default for GithubSettings {
    fn default() -> Self {
        Self { enabled: true, assigned_to_me: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct AzureSettings {
    pub enabled: bool,
    /// URL da organização (`https://dev.azure.com/org`). Vazio: usa o remote do git, se for do
    /// Azure DevOps.
    pub organization: String,
    pub project: String,
    /// Time cujo board vale (as áreas dele). Vazio: o projeto inteiro.
    pub team: String,
    pub backlog: BacklogLevel,
    /// Só os itens atribuídos a quem está logado no `az`.
    pub assigned_to_me: bool,
    /// Só a sprint atual do time.
    pub current_sprint: bool,
}

impl Default for AzureSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            organization: String::new(),
            project: String::new(),
            team: String::new(),
            backlog: BacklogLevel::All,
            assigned_to_me: false,
            current_sprint: false,
        }
    }
}

impl IntegrationSettings {
    /// Limpa espaços, aceita só o nome da organização e recusa o que não for do Azure DevOps.
    pub fn normalized(mut self) -> Result<Self> {
        let azure = &mut self.azure_devops;
        azure.organization = normalize_organization(&azure.organization)?;
        azure.project = azure.project.trim().to_owned();
        azure.team = azure.team.trim().to_owned();
        if !azure.organization.is_empty() && azure.project.is_empty() {
            return Err(IntegrationError::Invalid("informe o projeto do Azure DevOps".into()));
        }
        if azure.current_sprint && azure.team.is_empty() {
            return Err(IntegrationError::Invalid("a sprint atual depende do time".into()));
        }
        Ok(self)
    }
}

/// `org`, `https://dev.azure.com/org/...` ou `https://org.visualstudio.com` viram a URL da organização.
fn normalize_organization(value: &str) -> Result<String> {
    let value = value.trim().trim_end_matches('/');
    if value.is_empty() {
        return Ok(String::new());
    }
    let invalid = || IntegrationError::Invalid(format!("organização do Azure DevOps inválida: {value}"));
    let name_ok = |name: &str| {
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    };
    if let Some(rest) = value.strip_prefix("https://dev.azure.com/") {
        let org = rest.split('/').next().unwrap_or_default();
        return name_ok(org).then(|| format!("https://dev.azure.com/{org}")).ok_or_else(invalid);
    }
    if let Some(host) = value.strip_prefix("https://").map(|r| r.split('/').next().unwrap_or_default())
        && let Some(org) = host.strip_suffix(".visualstudio.com")
    {
        return name_ok(org).then(|| format!("https://{org}.visualstudio.com")).ok_or_else(invalid);
    }
    if name_ok(value) {
        return Ok(format!("https://dev.azure.com/{value}"));
    }
    Err(invalid())
}

/// Recorte do Azure Boards consultado.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AzureScope {
    pub organization: String,
    pub project: String,
    pub team: Option<String>,
    pub backlog: BacklogLevel,
    pub assigned_to_me: bool,
    pub current_sprint: bool,
}

impl AzureScope {
    fn label(&self) -> String {
        let org = self.organization.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        let org = org.strip_suffix(".visualstudio.com").unwrap_or(org);
        match &self.team {
            Some(team) => format!("{org}/{}/{team}", self.project),
            None => format!("{org}/{}", self.project),
        }
    }

    fn web_url(&self) -> String {
        let base = format!("{}/{}", self.organization.trim_end_matches('/'), encode_segment(&self.project));
        match &self.team {
            Some(team) => format!("{base}/_boards/board/t/{}", encode_segment(team)),
            None => format!("{base}/_workitems"),
        }
    }
}

/// De onde um projeto tira itens, pela configuração e pelo remote do git.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Source {
    Github { remote: Remote, assigned_to_me: bool },
    Azure(AzureScope),
}

impl Source {
    fn provider(&self) -> Provider {
        match self {
            Source::Github { .. } => Provider::Github,
            Source::Azure(_) => Provider::AzureDevops,
        }
    }
}

/// GitHub quando o remote é do GitHub; Azure DevOps pelo board configurado (vale para todos os
/// projetos) ou, sem configuração, pelo remote do Azure DevOps.
fn sources(remote: Option<&Remote>, settings: &IntegrationSettings) -> Vec<Source> {
    let mut out = Vec::new();
    if settings.github.enabled
        && let Some(remote @ Remote::Github { .. }) = remote
    {
        out.push(Source::Github { remote: remote.clone(), assigned_to_me: settings.github.assigned_to_me });
    }
    let azure = &settings.azure_devops;
    if azure.enabled {
        let configured = (!azure.organization.is_empty() && !azure.project.is_empty())
            .then(|| (azure.organization.clone(), azure.project.clone()));
        let from_remote = match remote {
            Some(Remote::AzureDevops { organization, project, .. }) => Some((organization.clone(), project.clone())),
            _ => None,
        };
        if let Some((organization, project)) = configured.or(from_remote) {
            let team = (!azure.team.is_empty()).then(|| azure.team.clone());
            out.push(Source::Azure(AzureScope {
                organization,
                project,
                current_sprint: azure.current_sprint && team.is_some(),
                team,
                backlog: azure.backlog,
                assigned_to_me: azure.assigned_to_me,
            }));
        }
    }
    out
}

/// Situação da CLI de um serviço.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CliStatus {
    pub provider: Provider,
    pub binary: String,
    /// Caminho encontrado, se houver.
    pub path: Option<String>,
}

/// Estado real de uma CLI de integração (`GET /api/system/tools`).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolCheck {
    pub provider: Provider,
    pub binary: String,
    /// O que o daemon procura: o valor de `env_var`, quando definida, ou o nome padrão (`binary`). O
    /// daemon sempre manda os três (opcionais no app só por daemons antigos).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::model::BinarySource>,
    /// A variável que troca o executável (`AV_GH_BIN`, `AV_AZ_BIN`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_var: Option<String>,
    /// Caminho encontrado; `None`: não está instalada (ou `requested` não existe).
    pub path: Option<String>,
    pub version: Option<String>,
    /// Conta logada. Sem ela e com `error`, o login falhou (ou a CLI não alcançou o serviço).
    pub account: Option<String>,
    /// Versão da extensão `azure-devops` do `az`; `None` quando não está instalada.
    pub extension: Option<String>,
    pub error: Option<String>,
}

/// Resultado de "Testar conexão".
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ConnectionTest {
    /// Conta logada na CLI, quando ela informa (GitHub).
    pub account: Option<String>,
    /// Itens que a configuração encontrou (Azure DevOps).
    pub items: Option<usize>,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum IntegrationError {
    #[error("nenhuma integração de {0} vale para este projeto; confira as configurações")]
    NotConfigured(String),
    #[error("`{0}` não foi encontrado no PATH do daemon (ou defina {1})")]
    Missing(&'static str, &'static str),
    #[error("item não encontrado: {0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    /// O repositório existe, mas as issues dele estão desligadas no GitHub: a fonte deixa de valer.
    #[error("as issues do repositório {0} estão desligadas no GitHub")]
    IssuesDisabled(String),
    /// A CLI falhou (sem login, sem acesso, rede); a mensagem é a dela.
    #[error("{0}")]
    Cli(String),
    #[error("{0}")]
    Other(String),
}

impl From<anyhow::Error> for IntegrationError {
    fn from(e: anyhow::Error) -> Self {
        IntegrationError::Other(format!("{e:#}"))
    }
}

type Result<T> = std::result::Result<T, IntegrationError>;
/// O futuro que as operações de uma [`Integration`] devolvem.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

/// Um serviço de itens de trabalho. As embutidas chamam a CLI do serviço; as externas, o que o daemon
/// registrou (um plugin).
pub trait Integration: Send + Sync {
    /// Identifica o recorte consultado, para guardar as listas.
    fn key(&self) -> String;
    /// O id do item no formato desta fonte, já limpo, ou `None` se não serve. O padrão é o das embutidas:
    /// só dígitos, com `#` opcional na frente ([`numeric_item_id`]).
    fn item_id(&self, raw: &str) -> Option<String> {
        numeric_item_id(raw)
    }
    /// Itens abertos, mais recentes primeiro. `query` filtra pelo título; um número busca o item.
    fn list<'a>(&'a self, query: Option<&'a str>) -> BoxFuture<'a, Vec<WorkItem>>;
    /// O item com a descrição.
    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, WorkItem>;
    /// Comenta no item (o resultado de uma tarefa, por exemplo).
    fn comment<'a>(&'a self, id: &'a str, body: &'a str) -> BoxFuture<'a, ()>;
    /// Os estados para os quais o item pode ir, com o atual marcado.
    fn states<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Vec<WorkItemState>>;
    /// Muda o estado do item para `state` (um `id` de [`Integration::states`]).
    fn set_state<'a>(&'a self, id: &'a str, state: &'a str) -> BoxFuture<'a, ()>;
    /// Baixa a imagem `url`, que precisa do login da fonte e aparece em `text` (o corpo e os comentários do
    /// item, em Markdown). Uma URL que não é da fonte ou não está no texto é recusada, nunca buscada.
    fn image<'a>(&'a self, _url: &'a str, _text: &'a str) -> BoxFuture<'a, ItemImage> {
        Box::pin(async { Err(IntegrationError::Invalid("esta fonte não fornece imagens".into())) })
    }
    /// O endereço é um anexo desta fonte, que só ela consegue baixar?
    fn owns_image(&self, _url: &str) -> bool {
        false
    }
    /// As colunas do board da fonte, na ordem dela; vazio quando a fonte não tem board.
    fn columns(&self) -> BoxFuture<'_, Vec<String>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Itens em que o usuário foi mencionado há pouco, mais recentes primeiro (a vigia, `work_watch`).
    /// Vazio quando a fonte não sabe dizer.
    fn mentions(&self) -> BoxFuture<'_, Vec<WorkItem>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// Id das fontes embutidas: só dígitos, com `#` opcional na frente.
pub fn numeric_item_id(raw: &str) -> Option<String> {
    let id = raw.trim().trim_start_matches('#');
    (!id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_owned())
}

/// Id de uma fonte externa: `[A-Za-z0-9._:#/-]{1,128}`.
pub fn text_item_id(raw: &str) -> Option<String> {
    let id = raw.trim();
    (!id.is_empty()
        && id.len() <= 128
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'#' | b'/' | b'-')))
    .then(|| id.to_owned())
}

/// Teto do nome de um estado pedido.
const STATE_CHARS: usize = 128;

/// Quantos itens a lista devolve.
pub const LIST_LIMIT: usize = 50;
const TIMEOUT: Duration = Duration::from_secs(30);

/// Por quanto tempo o texto de um item aberto serve para conferir as imagens dele.
const TEXTS_TTL: Duration = Duration::from_secs(300);
const TEXTS_LIMIT: usize = 32;
const IMAGE_DOWNLOADS: usize = 3;
const IMAGE_BYTES: u64 = 10 * 1024 * 1024;
/// Tamanho máximo do endereço de uma imagem pedida.
const IMAGE_URL_CHARS: usize = 4096;
const ATTACHMENTS_LIMIT: usize = 50;

/// Por quanto tempo um repositório com as issues desligadas fica fora das fontes sem perguntar de novo.
const ISSUES_OFF_TTL: Duration = Duration::from_secs(6 * 3600);

/// As colunas do board mudam pouco.
const COLUMNS_TTL: Duration = Duration::from_secs(300);
const COLUMNS_LIMIT: usize = 50;
const COLUMN_CHARS: usize = 128;
/// Teto da resposta da CLI ao ler as colunas.
const COLUMNS_BYTES: usize = 1024 * 1024;

fn for_source(source: Source, program: PathBuf) -> Box<dyn Integration> {
    match source {
        Source::Github { remote, assigned_to_me } => Box::new(GitHub { remote, assigned_to_me, program }),
        Source::Azure(scope) => Box::new(AzureDevOps { scope, program }),
    }
}

/// Integrações dos projetos, com as listas guardadas por um minuto.
pub struct Integrations {
    binaries: HashMap<Provider, PathBuf>,
    /// Chave: (fonte, recorte, busca).
    lists: TtlCache<(ProviderId, String, String), Vec<WorkItem>>,
    /// Corpo e comentários dos itens abertos há pouco, para conferir as imagens pedidas. Chave: (fonte, recorte, item).
    texts: TtlCache<(ProviderId, String, String), std::sync::Arc<str>>,
    /// Um item pode ter dezenas de imagens, e cada uma abre uma CLI.
    downloads: tokio::sync::Semaphore,
    /// Colunas do board. Chave: (fonte, recorte).
    columns: TtlCache<(ProviderId, String), Vec<String>>,
    /// Repositórios (pelo endereço) que responderam que as issues estão desligadas, e quando.
    issues_off: std::sync::Mutex<HashMap<String, std::time::Instant>>,
    /// Fontes de fora do core (os plugins), registradas pelo daemon.
    external: std::sync::RwLock<Option<std::sync::Arc<dyn ExternalSources>>>,
}

impl Default for Integrations {
    fn default() -> Self {
        Self::with_binaries(HashMap::new())
    }
}

fn integration_program(provider: Provider, override_path: Option<&Path>) -> Option<PathBuf> {
    which::which(integration_request(provider, override_path).0).ok()
}

/// O que o daemon procura para a CLI e de onde veio: o caminho dos testes, `AV_GH_BIN`/`AV_AZ_BIN` ou o
/// nome padrão no PATH (variável vazia vale como não definida).
fn integration_request(provider: Provider, override_path: Option<&Path>) -> (PathBuf, crate::model::BinarySource) {
    let configured = override_path
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os(provider.env_var()).filter(|v| !v.is_empty()).map(PathBuf::from));
    match configured {
        Some(path) => (path, crate::model::BinarySource::Env),
        None => (provider.binary().into(), crate::model::BinarySource::Path),
    }
}

impl Integrations {
    /// `binaries` troca o executável de um serviço (testes). Sem ele vale `AV_GH_BIN`/`AV_AZ_BIN` ou o PATH.
    pub fn with_binaries(binaries: HashMap<Provider, PathBuf>) -> Self {
        Self {
            binaries,
            lists: TtlCache::new(Duration::from_secs(60)),
            texts: TtlCache::new(TEXTS_TTL),
            downloads: tokio::sync::Semaphore::new(IMAGE_DOWNLOADS),
            columns: TtlCache::new(COLUMNS_TTL),
            issues_off: std::sync::Mutex::new(HashMap::new()),
            external: std::sync::RwLock::new(None),
        }
    }

    /// Registra quem fornece as fontes externas (o daemon, com os plugins). Substitui o anterior.
    pub fn set_external(&self, external: std::sync::Arc<dyn ExternalSources>) {
        *self.external.write().unwrap_or_else(|e| e.into_inner()) = Some(external);
    }

    /// Esquece quais repositórios têm as issues desligadas: a próxima leitura pergunta de novo.
    pub fn forget_issues_off(&self) {
        self.issues_off.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    fn issues_off(&self, source: &Source) -> bool {
        let Source::Github { remote, .. } = source else { return false };
        let mut off = self.issues_off.lock().unwrap_or_else(|e| e.into_inner());
        off.retain(|_, at| at.elapsed() < ISSUES_OFF_TTL);
        off.contains_key(&remote.web_url())
    }

    /// As fontes externas do projeto, sem as que repetem o id de uma embutida.
    async fn external_sources(&self, project: &ProjectRef) -> Vec<ExternalSource> {
        let external = self.external.read().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(external) = external else { return Vec::new() };
        let mut out: Vec<ExternalSource> =
            external.sources(project).await.into_iter().filter(|s| s.provider.builtin().is_none()).collect();
        out.sort_by(|a, b| a.provider.cmp(&b.provider));
        out.dedup_by(|a, b| a.provider == b.provider);
        out
    }

    fn program(&self, provider: Provider) -> Option<PathBuf> {
        integration_program(provider, self.binaries.get(&provider).map(PathBuf::as_path))
    }

    /// A CLI do GitHub instalada, que o clone usa como fonte de login ([`crate::git_remote`]).
    pub(crate) fn github_cli(&self) -> Option<PathBuf> {
        self.program(Provider::Github)
    }

    fn require(&self, provider: Provider) -> Result<PathBuf> {
        self.program(provider)
            .ok_or(IntegrationError::Missing(provider.binary(), provider.env_var()))
    }

    /// Consulta só os remotes do GitHub fornecidos, na ordem de entrada.
    ///
    /// PRs próprios e CI usam os nós quando a página está completa. No overflow usam
    /// o índice do GitHub Search, que também conta pedidos para equipes. O índice pode
    /// demorar a refletir mudanças, então as buscas nunca reduzem as contagens dos nós.
    /// Usamos `issueCount`, sem paginar os resultados
    /// de Search (dos quais a API disponibiliza até 1.000).
    pub async fn github_status(&self, repos: &[(Uuid, Remote)]) -> Vec<RepoStatus> {
        self.github_status_with(repos, configured_github_hosts).await
    }

    async fn github_status_with(
        &self,
        repos: &[(Uuid, Remote)],
        configured_hosts: impl FnOnce() -> HashSet<String>,
    ) -> Vec<RepoStatus> {
        let mut by_host = HashMap::<String, Vec<_>>::new();
        let mut statuses = Vec::new();
        for (project_id, remote) in repos {
            let Remote::Github { host, owner, repo } = remote else { continue };
            let mut status = RepoStatus {
                project_id: *project_id,
                repo: remote.label(),
                ..RepoStatus::default()
            };
            if !valid_github_host(host) {
                status.error = Some("host do GitHub inválido".into());
            } else if !valid_github_repo(owner, repo) {
                status.error = Some("dono ou nome do repositório do GitHub inválido".into());
            } else {
                by_host
                    .entry(host.to_ascii_lowercase())
                    .or_default()
                    .push((statuses.len(), owner.as_str(), repo.as_str()));
                status.url = remote.web_url();
            }
            statuses.push(status);
        }
        if by_host.is_empty() {
            return statuses;
        }
        let program = match self.require(Provider::Github) {
            Ok(program) => program,
            Err(error) => {
                for status in statuses.iter_mut().filter(|status| status.error.is_none()) {
                    status.error = Some(error.to_string());
                }
                return statuses;
            }
        };
        let configured = by_host.keys().any(|host| !known_github_host(host)).then(configured_hosts);
        for (host, repos) in by_host {
            if !known_github_host(&host) && !configured.as_ref().is_some_and(|hosts| hosts.contains(&host)) {
                let error = format!("host do GitHub Enterprise ausente na configuração do gh: {host}");
                for (index, _, _) in repos {
                    statuses[index].error = Some(error.clone());
                }
                continue;
            }
            for batch in repos.chunks(GITHUB_STATUS_BATCH) {
                github_status_batch(&program, &host, batch, &mut statuses).await;
            }
        }
        statuses
    }

    /// Onde estão `gh` e `az`.
    pub fn status(&self) -> Vec<CliStatus> {
        [Provider::Github, Provider::AzureDevops]
            .into_iter()
            .map(|provider| CliStatus {
                provider,
                binary: provider.binary().to_owned(),
                path: self.program(provider).map(|p| p.display().to_string()),
            })
            .collect()
    }

    /// Confere `gh` e `az` de verdade: versão, conta logada e (no `az`) a extensão do Azure DevOps.
    pub async fn check(&self) -> Vec<ToolCheck> {
        let (gh, az) = tokio::join!(self.check_one(Provider::Github), self.check_one(Provider::AzureDevops));
        vec![gh, az]
    }

    async fn check_one(&self, provider: Provider) -> ToolCheck {
        let (requested, source) = integration_request(provider, self.binaries.get(&provider).map(PathBuf::as_path));
        let mut check = ToolCheck {
            provider,
            binary: provider.binary().to_owned(),
            requested: Some(requested.display().to_string()),
            source: Some(source),
            env_var: Some(provider.env_var().to_owned()),
            path: None,
            version: None,
            account: None,
            extension: None,
            error: None,
        };
        let Some(program) = self.program(provider) else { return check };
        check.path = Some(program.display().to_string());
        let text = |r: Result<Vec<u8>>| r.map(|b| String::from_utf8_lossy(&b).trim().to_owned());
        let account = match provider {
            Provider::Github => {
                let (version, account) =
                    tokio::join!(run(&program, &["--version"]), run(&program, &["api", "user", "--jq", ".login"]));
                // "gh version 2.63.0 (2024-11-27)"
                check.version = text(version).ok().and_then(|v| v.split_whitespace().nth(2).map(str::to_owned));
                text(account)
            }
            Provider::AzureDevops => {
                let (version, account, extension) = tokio::join!(
                    run(&program, &["version", "--query", "\"azure-cli\"", "-o", "tsv"]),
                    run(&program, &["account", "show", "--query", "user.name", "-o", "tsv"]),
                    run(&program, &["extension", "show", "--name", "azure-devops", "--query", "version", "-o", "tsv"]),
                );
                check.version = text(version).ok().filter(|v| !v.is_empty());
                // Sem a extensão o `az boards` não existe; o app mostra como faltando.
                check.extension = text(extension).ok().filter(|v| !v.is_empty());
                text(account)
            }
        };
        match account {
            Ok(account) if !account.is_empty() => check.account = Some(account),
            Ok(_) => {}
            Err(e) => check.error = Some(e.to_string()),
        }
        check
    }

    /// Fontes de itens do projeto, sem chamar as CLIs: as embutidas (pelo remote e pela configuração)
    /// e, depois delas, as externas ([`ExternalSources`]). O GitHub que já respondeu que as issues estão
    /// desligadas fica de fora, e o projeto usa a outra fonte dele.
    pub async fn sources(
        &self,
        project: impl Into<ProjectRef>,
        settings: &IntegrationSettings,
    ) -> Result<Vec<IntegrationInfo>> {
        let project = project.into();
        let remote = detect_blocking(project.path.clone()).await?;
        let mut out: Vec<IntegrationInfo> = sources(remote.as_ref(), settings)
            .into_iter()
            .filter(|source| !self.issues_off(source))
            .map(|source| {
                let provider = source.provider();
                let (label, url, sprint) = match &source {
                    Source::Github { remote, .. } => (remote.label(), remote.web_url(), false),
                    Source::Azure(scope) => (scope.label(), scope.web_url(), scope.team.is_some()),
                };
                IntegrationInfo {
                    provider: provider.id(),
                    name: provider.label().to_owned(),
                    label,
                    url,
                    binary: provider.binary().to_owned(),
                    available: self.program(provider).is_some(),
                    sprint,
                }
            })
            .collect();
        out.extend(self.external_sources(&project).await.into_iter().map(|source| IntegrationInfo {
            provider: source.provider,
            name: source.name,
            label: source.label,
            url: source.url,
            binary: String::new(),
            available: true,
            sprint: false,
        }));
        Ok(out)
    }

    async fn integration(
        &self,
        project: ProjectRef,
        provider: &ProviderId,
        settings: &IntegrationSettings,
    ) -> Result<Box<dyn Integration>> {
        if let Some(builtin) = provider.builtin() {
            let remote = detect_blocking(project.path).await?;
            let source = sources(remote.as_ref(), settings)
                .into_iter()
                .find(|s| s.provider() == builtin)
                .ok_or_else(|| IntegrationError::NotConfigured(builtin.label().to_owned()))?;
            return Ok(for_source(source, self.require(builtin)?));
        }
        self.external_sources(&project)
            .await
            .into_iter()
            .find(|s| &s.provider == provider)
            .map(|s| s.integration)
            .ok_or_else(|| IntegrationError::NotConfigured(provider.to_string()))
    }

    /// A integração e o id do item já no formato dela (`NotFound` se o id não serve à fonte).
    async fn integration_for_item(
        &self,
        project: ProjectRef,
        provider: &ProviderId,
        settings: &IntegrationSettings,
        id: &str,
    ) -> Result<(Box<dyn Integration>, String)> {
        let integration = self.integration(project, provider, settings).await?;
        let id = integration.item_id(id).ok_or_else(|| IntegrationError::NotFound(clip_id(id)))?;
        Ok((integration, id))
    }

    pub async fn list(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
        query: Option<&str>,
        refresh: bool,
    ) -> Result<Vec<WorkItem>> {
        let provider = provider.into();
        let project = project.into();
        let path = project.path.clone();
        let integration = self.integration(project, &provider, settings).await?;
        let query = query.map(str::trim).filter(|q| !q.is_empty());
        let key = (provider, integration.key(), query.unwrap_or_default().to_owned());
        let result = self.lists.get(key, refresh, || integration.list(query)).await;
        if let Err(IntegrationError::IssuesDisabled(_)) = &result
            && let Some(remote) = detect_blocking(path).await?
        {
            let mut off = self.issues_off.lock().unwrap_or_else(|e| e.into_inner());
            off.insert(remote.web_url(), std::time::Instant::now());
        }
        result
    }

    pub async fn get(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
        id: &str,
    ) -> Result<WorkItem> {
        let provider = provider.into();
        let (integration, id) = self.integration_for_item(project.into(), &provider, settings, id).await?;
        let item = integration.get(&id).await?;
        // O que a tela acabou de ler é o que vale para as imagens que ela vai pedir.
        let key = (provider, integration.key(), id);
        let text = async { Ok::<_, IntegrationError>(item_text(&item)) };
        self.forget_old_texts();
        let _ = self.texts.get(key, true, || text).await;
        Ok(item)
    }

    /// Uma imagem do corpo ou dos comentários do item que precisa do login da fonte (até 10 MB; png, jpeg, gif,
    /// webp ou avif; SVG não, que é conteúdo de terceiros). Só serve o que está no item; imagem de outro lugar o daemon não busca.
    pub async fn image(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
        id: &str,
        url: &str,
    ) -> Result<ItemImage> {
        let provider = provider.into();
        let (integration, id) = self.integration_for_item(project.into(), &provider, settings, id).await?;
        if url.len() > IMAGE_URL_CHARS {
            return Err(IntegrationError::Invalid("o endereço da imagem passa do limite".into()));
        }
        let key = (provider, integration.key(), id.clone());
        self.forget_old_texts();
        let text = self.texts.get(key, false, || async { integration.get(&id).await.map(|item| item_text(&item)) }).await?;
        let _permit = self.downloads.acquire().await.map_err(|e| IntegrationError::Other(e.to_string()))?;
        integration.image(url, &text).await
    }

    /// O texto do item (corpo e comentários), para o daemon conferir que uma imagem de fora está nele.
    pub async fn item_text(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
        id: &str,
    ) -> Result<std::sync::Arc<str>> {
        let provider = provider.into();
        let (integration, id) = self.integration_for_item(project.into(), &provider, settings, id).await?;
        let key = (provider, integration.key(), id.clone());
        self.forget_old_texts();
        self.texts.get(key, false, || async { integration.get(&id).await.map(|item| item_text(&item)) }).await
    }

    /// O endereço é um anexo da fonte, que precisa do login dela ([`Integrations::image`])?
    pub async fn owns_image(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
        id: &str,
        url: &str,
    ) -> Result<bool> {
        Ok(self.integration_for_item(project.into(), &provider.into(), settings, id).await?.0.owns_image(url))
    }

    fn forget_old_texts(&self) {
        let mut count = 0;
        self.texts.retain(|_| {
            count += 1;
            count < TEXTS_LIMIT
        });
    }

    /// Comenta `body` no item `id`, pela mesma fonte que o projeto usa para listar.
    pub async fn comment(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
        id: &str,
        body: &str,
    ) -> Result<()> {
        let (integration, id) = self.integration_for_item(project.into(), &provider.into(), settings, id).await?;
        if body.trim().is_empty() {
            return Err(IntegrationError::Invalid("o comentário está vazio".into()));
        }
        integration.comment(&id, body).await
    }

    /// Os estados para os quais o item pode ir, com o atual marcado.
    pub async fn states(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
        id: &str,
    ) -> Result<Vec<WorkItemState>> {
        let (integration, id) = self.integration_for_item(project.into(), &provider.into(), settings, id).await?;
        integration.states(&id).await
    }

    /// As colunas do board da fonte, guardadas por alguns minutos. Vazio: a fonte não tem board.
    pub async fn columns(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
    ) -> Result<Vec<String>> {
        let provider = provider.into();
        let integration = self.integration(project.into(), &provider, settings).await?;
        let key = (provider, integration.key());
        self.columns.get(key, false, || integration.columns()).await
    }

    /// Identifica o recorte que a lista padrão do projeto consulta. Projetos com a mesma chave veem o mesmo
    /// board, e a vigia (`work_watch`) consulta uma vez só por eles.
    pub async fn board_key(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
    ) -> Result<String> {
        Ok(self.integration(project.into(), &provider.into(), settings).await?.key())
    }

    /// Itens em que o usuário foi mencionado há pouco ([`Integration::mentions`]), sem guardar.
    pub async fn mentions(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
    ) -> Result<Vec<WorkItem>> {
        self.integration(project.into(), &provider.into(), settings).await?.mentions().await
    }

    /// Muda o estado do item e descarta as listas guardadas da fonte (o item muda de coluna ou sai dela).
    pub async fn set_state(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        settings: &IntegrationSettings,
        id: &str,
        state: &str,
    ) -> Result<()> {
        let provider = provider.into();
        let (integration, id) = self.integration_for_item(project.into(), &provider, settings, id).await?;
        let state = state.trim();
        if state.is_empty() || state.chars().count() > STATE_CHARS || state.chars().any(char::is_control) {
            return Err(IntegrationError::Invalid(format!(
                "estado inválido: informe de 1 a {STATE_CHARS} caracteres, sem caracteres de controle"
            )));
        }
        let result = integration.set_state(&id, state).await;
        // Mesmo com erro: a CLI pode ter mudado o item antes de falhar.
        self.lists.retain(|(source, _, _)| source != &provider);
        result
    }

    /// Confere a CLI e o login com a configuração dada (antes de salvar). No GitHub pergunta a
    /// conta logada; no Azure DevOps roda a consulta do board configurado.
    pub async fn test(&self, provider: Provider, settings: IntegrationSettings) -> Result<ConnectionTest> {
        let settings = settings.normalized()?;
        let program = self.require(provider)?;
        match provider {
            Provider::Github => {
                let login = run(&program, &["api", "user", "--jq", ".login"]).await?;
                let login = String::from_utf8_lossy(&login).trim().to_owned();
                Ok(ConnectionTest { account: (!login.is_empty()).then_some(login), items: None })
            }
            Provider::AzureDevops => {
                let Some(Source::Azure(scope)) = sources(None, &settings).into_iter().find(|s| s.provider() == provider)
                else {
                    return Err(IntegrationError::Invalid(
                        "informe a organização e o projeto do Azure DevOps".into(),
                    ));
                };
                let items = AzureDevOps { scope, program }.list(None).await?;
                Ok(ConnectionTest { account: None, items: Some(items.len()) })
            }
        }
    }
}

/// Tudo o que o item mostra em Markdown.
fn item_text(item: &WorkItem) -> std::sync::Arc<str> {
    let body = item.body.as_deref().unwrap_or_default();
    let parts: Vec<&str> = std::iter::once(body).chain(item.comments.iter().map(|c| c.body.as_str())).collect();
    parts.join("\n\n").into()
}

/// Pasta temporária só do usuário, apagada ao sair de escopo.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!("av-image-{}", Uuid::new_v4()));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Roda a CLI, que grava em `file`, e devolve os bytes. Passou de [`IMAGE_BYTES`] ou do prazo, o grupo do
/// processo é encerrado na hora.
async fn download(mut command: Command, file: PathBuf) -> Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;

    let failed = |e: std::io::Error| IntegrationError::Other(format!("falha ao baixar a imagem: {e}"));
    let too_big = || IntegrationError::Invalid(format!("a imagem passa de {} MB", IMAGE_BYTES / 1024 / 1024));
    command.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = crate::process::spawn(&mut command).map_err(failed)?;
    let stderr = child.stderr.take();
    let stderr = tokio::spawn(async move {
        let mut out = Vec::new();
        if let Some(stderr) = stderr {
            let _ = stderr.take(64 * 1024).read_to_end(&mut out).await;
        }
        out
    });
    let deadline = tokio::time::Instant::now() + TIMEOUT;
    let status = loop {
        if let Ok(status) = tokio::time::timeout(Duration::from_millis(100), child.wait()).await {
            break status.map_err(failed)?;
        }
        let big = tokio::fs::symlink_metadata(&file).await.is_ok_and(|m| m.len() > IMAGE_BYTES);
        if big || tokio::time::Instant::now() > deadline {
            child.terminate(Duration::from_secs(1)).await;
            return Err(if big {
                too_big()
            } else {
                IntegrationError::Cli(format!("o download da imagem não terminou em {}s", TIMEOUT.as_secs()))
            });
        }
    };
    if !status.success() {
        return Err(cli_error(&Output { status, stdout: Vec::new(), stderr: stderr.await.unwrap_or_default() }));
    }
    let meta = match tokio::fs::symlink_metadata(&file).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(IntegrationError::Cli("a imagem veio vazia".into())),
        meta => meta.map_err(failed)?,
    };
    if !meta.is_file() {
        return Err(IntegrationError::Other("o download da imagem não é um arquivo".into()));
    }
    if meta.len() > IMAGE_BYTES {
        return Err(too_big());
    }
    tokio::fs::read(&file).await.map_err(failed)
}

async fn detect_blocking(path: PathBuf) -> Result<Option<Remote>> {
    tokio::task::spawn_blocking(move || detect(&path))
        .await
        .map_err(|e| IntegrationError::Other(e.to_string()))?
        .map_err(IntegrationError::from)
}

/// Roda a CLI sem perguntas interativas nem cor e devolve o stdout.
async fn run(program: &Path, args: &[&str]) -> Result<Vec<u8>> {
    run_stdout(program, integration_command(program, args)).await
}

async fn run_stdout(program: &Path, command: Command) -> Result<Vec<u8>> {
    let output = run_output(program, command).await?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(cli_error(&output))
    }
}

fn integration_command(program: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    crate::process::no_window(&mut command);
    command
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .env("AZURE_CORE_ONLY_SHOW_ERRORS", "true")
        .env("AZURE_CORE_NO_COLOR", "true")
        .env("AZURE_CORE_COLLECT_TELEMETRY", "false");
    command
}

fn github_command(program: &Path, args: &[&str], host: &str) -> Command {
    let mut command = integration_command(program, args);
    // O gh aceita tokens de ambiente para vários hosts. Repasse os tokens ao Enterprise
    // indicado por GH_HOST e use a conta cadastrada no gh para os demais hosts Enterprise.
    if host != "github.com" && !explicit_github_host(host) {
        for key in ["GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"] {
            command.env_remove(key);
        }
    }
    command.env("GH_HOST", host);
    command
}

async fn run_output(program: &Path, mut command: Command) -> Result<Output> {
    tokio::time::timeout(TIMEOUT, command.output())
        .await
        .map_err(|_| IntegrationError::Cli(format!("{} não respondeu em {}s", program.display(), TIMEOUT.as_secs())))?
        .map_err(|e| IntegrationError::Other(format!("falha ao executar {}: {e}", program.display())))
}

fn cli_error(output: &Output) -> IntegrationError {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let message: String = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("WARNING"))
        .collect::<Vec<_>>()
        .join(" ");
    let message = if message.is_empty() { format!("terminou com {}", output.status) } else { message };
    IntegrationError::Cli(message.chars().take(500).collect())
}

fn json(bytes: &[u8]) -> Result<Value> {
    // Sem resultados, o `az boards query` não imprime nada.
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Null);
    }
    serde_json::from_slice(bytes).map_err(|e| IntegrationError::Other(format!("resposta inesperada da CLI: {e}")))
}

fn numeric(query: Option<&str>) -> Option<&str> {
    let q = query?.trim().trim_start_matches('#');
    (!q.is_empty() && q.bytes().all(|b| b.is_ascii_digit())).then_some(q)
}

// ------------------------------------------------------------------- GitHub

const GITHUB_STATUS_BATCH: usize = 50;
const GITHUB_STATUS_SEARCHES: [(&str, &str); 3] = [
    ("mine", "author:@me"),
    ("failing", "author:@me status:failure"),
    ("review", "review-requested:@me"),
];

fn valid_github_repo(owner: &str, repo: &str) -> bool {
    // O qualificador repo: precisa conter um único par dono/nome, sem sintaxe de busca.
    let name_char = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    !owner.is_empty()
        && owner.bytes().all(name_char)
        && !matches!(repo, "" | "." | "..")
        && repo.bytes().all(|byte| name_char(byte) || byte == b'.')
}

// Cada repositório pode carregar 20 PRs com 10 revisores e um commit por PR.
const GITHUB_STATUS_FRAGMENT: &str = r#"
fragment RepoStatusFields on Repository {
  nameWithOwner
  url
  pushedAt
  defaultBranchRef {
    name
    target {
      ... on Commit {
        statusCheckRollup {
          state
          contexts(first: 10) {
            nodes {
              ... on CheckRun { detailsUrl conclusion }
              ... on StatusContext { targetUrl state }
            }
          }
        }
      }
    }
  }
  pullRequests(states: OPEN, first: 20, orderBy: {field: CREATED_AT, direction: DESC}) {
    totalCount
    nodes {
      author { login }
      reviewRequests(first: 10) {
        nodes { requestedReviewer { ... on User { login } } }
      }
      commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
    }
  }
  issues(states: OPEN, first: 1) { totalCount }
}
"#;

fn github_status_query(batch: &[(usize, &str, &str)]) -> String {
    let mut query = String::from("query { viewer { login }\n");
    for (alias, (_, owner, repo)) in batch.iter().enumerate() {
        // Literais String do GraphQL aceitam o escape de strings JSON.
        let literal = |value: &str| serde_json::to_string(value).expect("serializar uma string em JSON");
        writeln!(
            query, "r{alias}: repository(owner: {}, name: {}) {{ ...RepoStatusFields }}", literal(owner), literal(repo),
        ).expect("escrever em uma String");
        for (suffix, qualifier) in GITHUB_STATUS_SEARCHES {
            let search = literal(&format!("repo:{owner}/{repo} is:pr is:open {qualifier}"));
            writeln!(query, "r{alias}_{suffix}: search(type: ISSUE, first: 1, query: {search}) {{ issueCount }}")
                .expect("escrever em uma String");
        }
    }
    query.push_str("}\n");
    query.push_str(GITHUB_STATUS_FRAGMENT);
    query
}

async fn github_status_batch(program: &Path, host: &str, batch: &[(usize, &str, &str)], statuses: &mut [RepoStatus]) {
    let query = format!("query={}", github_status_query(batch));
    let command = github_command(program, &["api", "graphql", "--hostname", host, "-f", &query], host);
    // O gh sai com erro quando GraphQL devolve `errors`, mesmo com `data` para outros aliases.
    let output = match run_output(program, command).await {
        Ok(output) => output,
        Err(error) => {
            for (index, _, _) in batch {
                statuses[*index].error = Some(error.to_string());
            }
            return;
        }
    };
    if host != "github.com" && output.status.code() == Some(4) {
        let error = format!("Autenticação necessária no GitHub Enterprise. Execute gh auth login --hostname {host}");
        for (index, _, _) in batch {
            statuses[*index].error = Some(error.clone());
        }
        return;
    }
    let response = json(&output.stdout);
    let value = response.as_ref().unwrap_or(&Value::Null);
    let data = &value["data"];
    let viewer = data.pointer("/viewer/login").and_then(Value::as_str).filter(|login| !login.is_empty());
    let errors = value["errors"].as_array().map(Vec::as_slice).unwrap_or_default();
    let error_for = |scope: Option<&str>| {
        errors.iter().find_map(|error| {
            let path = error.pointer("/path/0").and_then(Value::as_str);
            if scope == path { error["message"].as_str() } else { None }
        })
    };
    let global_error = error_for(None).or_else(|| value["message"].as_str());
    let cli_error = (!output.status.success()).then(|| cli_error(&output).to_string());

    for (alias, (index, _, _)) in batch.iter().enumerate() {
        let alias = format!("r{alias}");
        let repo = &data[&alias];
        let status = &mut statuses[*index];
        let alias_error = error_for(Some(&alias));
        if repo.is_object() {
            let search_count = |suffix| {
                let alias = format!("{alias}_{suffix}");
                if error_for(Some(&alias)).is_some() { None } else { data[alias]["issueCount"].as_u64() }
            };
            let search = RepoSearch {
                mine: search_count("mine"),
                failing: search_count("failing"),
                review: search_count("review"),
            };
            *status = parse_repo_status(repo, viewer, search, status);
            let viewer_error = viewer.is_none().then(|| {
                error_for(Some("viewer")).or(global_error).unwrap_or("login do GitHub ausente na resposta")
            });
            let errors = [alias_error, viewer_error, status.error.as_deref()].into_iter().flatten().collect::<Vec<_>>();
            status.error = (!errors.is_empty()).then(|| errors.join(". "));
        } else {
            status.error = alias_error
                .or(global_error)
                .map(str::to_owned)
                .or_else(|| cli_error.clone())
                .or_else(|| response.as_ref().err().map(ToString::to_string))
                .or_else(|| Some("repositório ausente na resposta do GitHub".into()));
        }
    }
}

fn github_ci_state(state: &Value) -> CiState {
    match state.as_str() {
        Some("SUCCESS") => CiState::Success,
        Some("ERROR" | "FAILURE") => CiState::Failure,
        Some("EXPECTED" | "PENDING") => CiState::Pending,
        _ => CiState::None,
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct RepoSearch {
    mine: Option<u64>,
    failing: Option<u64>,
    review: Option<u64>,
}

fn parse_repo_status(value: &Value, viewer: Option<&str>, search: RepoSearch, fallback: &RepoStatus) -> RepoStatus {
    let canonical_repo = value["nameWithOwner"].as_str();
    // Os aliases Search desta resposta foram escopados ao nome pedido.
    let renamed = canonical_repo.is_some_and(|repo| !repo.eq_ignore_ascii_case(&fallback.repo));
    let search = if renamed { RepoSearch::default() } else { search };
    let branch = &value["defaultBranchRef"];
    let rollup = &branch["target"]["statusCheckRollup"];
    let ci = github_ci_state(&rollup["state"]);
    let mut check_urls = rollup
        .pointer("/contexts/nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|node| {
            let url = node["detailsUrl"].as_str().or_else(|| node["targetUrl"].as_str()).filter(|url| !url.is_empty())?;
            let failed = github_ci_state(&node["state"]) == CiState::Failure
                || matches!(
                    node["conclusion"].as_str(),
                    Some("FAILURE" | "TIMED_OUT" | "STARTUP_FAILURE" | "ACTION_REQUIRED" | "CANCELLED")
                );
            Some((failed, url))
        });
    let ci_url = if ci == CiState::Failure {
        check_urls.clone().find(|(failed, _)| *failed).or_else(|| check_urls.next())
    } else {
        check_urls.next()
    };
    let prs = &value["pullRequests"];
    let total = prs["totalCount"].as_u64();
    let nodes = prs["nodes"].as_array().map(Vec::as_slice).unwrap_or_default();
    let complete = total == Some(nodes.len() as u64) && nodes.iter().all(Value::is_object) && viewer.is_some();
    let mut status = RepoStatus {
        project_id: fallback.project_id,
        repo: canonical_repo.unwrap_or(&fallback.repo).to_owned(),
        url: value["url"].as_str().unwrap_or(&fallback.url).to_owned(),
        default_branch: branch["name"].as_str().map(str::to_owned),
        ci,
        ci_url: ci_url.map(|(_, url)| url.to_owned()),
        open_prs: total.unwrap_or_default(),
        open_issues: value["issues"]["totalCount"].as_u64().unwrap_or_default(),
        pushed_at: value["pushedAt"].as_str().map(str::to_owned),
        ..RepoStatus::default()
    };
    let is_viewer = |login: &Value| {
        login.as_str().zip(viewer).is_some_and(|(login, viewer)| login.eq_ignore_ascii_case(viewer))
    };
    for pr in nodes {
        if is_viewer(&pr["author"]["login"]) {
            status.my_prs += 1;
            let state = &pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"];
            if github_ci_state(state) == CiState::Failure {
                status.my_prs_failing += 1;
            }
        }
        if pr
            .pointer("/reviewRequests/nodes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|request| is_viewer(&request["requestedReviewer"]["login"]))
        {
            status.review_requested += 1;
        }
    }
    let mut partial = Vec::new();
    let mut apply_search = |search, count: &mut u64, label| match search {
        Some(search) => *count = (*count).max(search),
        None => partial.push(label),
    };
    if !complete && total != Some(0) {
        apply_search(search.mine, &mut status.my_prs, "PRs próprios");
        apply_search(search.failing, &mut status.my_prs_failing, "PRs próprios com falha");
    }
    if total != Some(0) {
        apply_search(search.review, &mut status.review_requested, "pedidos de revisão");
    }
    if total.is_none() {
        partial.push("total de PRs");
    }
    if value["issues"]["totalCount"].as_u64().is_none() {
        partial.push("total de issues");
    }
    status.error = (!partial.is_empty()).then(|| {
        let reason = if renamed && total != Some(0) { " após mudança no nome do repositório" } else { "" };
        format!("dados parciais do GitHub{reason}: {}", partial.join(", "))
    });
    status
}

struct GitHub {
    remote: Remote,
    assigned_to_me: bool,
    program: PathBuf,
}

const GH_FIELDS: &str = "number,title,url,state,labels,assignees,updatedAt,createdAt";

impl GitHub {
    fn repo(&self) -> String {
        match &self.remote {
            Remote::Github { host, owner, repo } if host == "github.com" => format!("{owner}/{repo}"),
            Remote::Github { host, owner, repo } => format!("{host}/{owner}/{repo}"),
            Remote::AzureDevops { .. } => unreachable!("GitHub com remote do Azure DevOps"),
        }
    }

    async fn run(&self, args: &[&str]) -> Result<Vec<u8>> {
        let Remote::Github { host, .. } = &self.remote else { unreachable!("GitHub com remote do Azure DevOps") };
        run_stdout(&self.program, github_command(&self.program, args, host)).await
    }
}

impl Integration for GitHub {
    fn key(&self) -> String {
        format!("github:{}:{}", self.repo(), self.assigned_to_me)
    }

    fn list<'a>(&'a self, query: Option<&'a str>) -> BoxFuture<'a, Vec<WorkItem>> {
        Box::pin(async move {
            if let Some(number) = numeric(query) {
                return match self.get(number).await {
                    Ok(item) => Ok(vec![item.summary()]),
                    Err(IntegrationError::NotFound(_)) => Ok(Vec::new()),
                    Err(e) => Err(e),
                };
            }
            let repo = self.repo();
            let limit = LIST_LIMIT.to_string();
            let mut args = vec![
                "issue", "list", "--repo", &repo, "--state", "open", "--limit", &limit, "--json", GH_FIELDS,
            ];
            if self.assigned_to_me {
                args.extend(["--assignee", "@me"]);
            }
            // Mais recentes primeiro, como no Azure DevOps: a vigia (`work_watch::diff`) conta com essa ordem
            // para saber o que saiu de verdade de uma lista cortada no teto.
            let search = match query {
                Some(q) if q.contains("sort:") => q.to_owned(),
                Some(q) => format!("{q} sort:updated-desc"),
                None => "sort:updated-desc".to_owned(),
            };
            args.extend(["--search", &search]);
            match self.run(&args).await {
                Err(IntegrationError::Cli(m)) if m.contains("has disabled issues") => Err(IntegrationError::IssuesDisabled(repo)),
                result => parse_gh_list(&json(&result?)?),
            }
        })
    }

    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, WorkItem> {
        Box::pin(async move {
            let repo = self.repo();
            let fields = format!("{GH_FIELDS},body,comments");
            let args = ["issue", "view", id, "--repo", &repo, "--json", &fields];
            match self.run(&args).await {
                Err(IntegrationError::Cli(m)) if m.contains("Could not resolve") || m.contains("not found") => {
                    Err(IntegrationError::NotFound(id.to_owned()))
                }
                result => parse_gh_issue(&json(&result?)?),
            }
        })
    }

    fn comment<'a>(&'a self, id: &'a str, body: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let repo = self.repo();
            self.run(&["issue", "comment", id, "--repo", &repo, "--body", body]).await?;
            Ok(())
        })
    }

    /// `open` e `closed`. Um pull request (o `gh issue view` também os acha) só devolve o estado atual:
    /// a fonte lista issues, e o estado de um PR não muda por aqui.
    fn states<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Vec<WorkItemState>> {
        Box::pin(async move {
            let (state, pull) = self.issue_state(id).await?;
            if pull || !matches!(state.as_str(), "open" | "closed") {
                return Ok(vec![WorkItemState { label: capitalize(&state), id: state, current: true }]);
            }
            Ok(GH_STATES
                .iter()
                .map(|(value, label)| WorkItemState { id: (*value).into(), label: (*label).into(), current: state == *value })
                .collect())
        })
    }

    fn set_state<'a>(&'a self, id: &'a str, state: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let action = match state {
                "open" => "reopen",
                "closed" => "close",
                other => {
                    return Err(IntegrationError::Invalid(format!(
                        "estado do GitHub inválido: {} (use open ou closed)",
                        clip_id(other)
                    )));
                }
            };
            let (_, pull) = self.issue_state(id).await?;
            if pull {
                return Err(IntegrationError::Invalid(format!(
                    "#{id} é um pull request: a fonte do GitHub só muda o estado de issues"
                )));
            }
            let repo = self.repo();
            self.run(&["issue", action, id, "--repo", &repo]).await?;
            Ok(())
        })
    }
}

/// Os estados de uma issue no `gh`.
const GH_STATES: [(&str, &str); 2] = [("open", "Open"), ("closed", "Closed")];

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

impl GitHub {
    /// O estado em minúsculas e se o número é de um pull request.
    async fn issue_state(&self, id: &str) -> Result<(String, bool)> {
        let repo = self.repo();
        let args = ["issue", "view", id, "--repo", &repo, "--json", "state,url"];
        let value = match self.run(&args).await {
            Err(IntegrationError::Cli(m)) if m.contains("Could not resolve") || m.contains("not found") => {
                return Err(IntegrationError::NotFound(id.to_owned()));
            }
            result => json(&result?)?,
        };
        let state = value["state"].as_str().unwrap_or_default().to_lowercase();
        let pull = value["url"].as_str().is_some_and(|url| url.contains("/pull/"));
        Ok((state, pull))
    }
}

fn parse_gh_list(value: &Value) -> Result<Vec<WorkItem>> {
    value
        .as_array()
        .ok_or_else(|| IntegrationError::Other("a lista do gh não é um array".into()))?
        .iter()
        .map(parse_gh_issue)
        .collect()
}

fn parse_gh_issue(issue: &Value) -> Result<WorkItem> {
    let names = |key: &str, field: &str| -> Vec<String> {
        issue[key]
            .as_array()
            .map(|items| items.iter().filter_map(|i| i[field].as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    };
    let text = |key: &str| issue[key].as_str().map(str::to_owned);
    Ok(WorkItem {
        provider: Provider::Github.id(),
        id: issue["number"]
            .as_u64()
            .ok_or_else(|| IntegrationError::Other("issue sem número".into()))?
            .to_string(),
        title: text("title").unwrap_or_default(),
        kind: None,
        state: text("state").map(|s| s.to_lowercase()),
        url: text("url").unwrap_or_default(),
        labels: names("labels", "name"),
        assignees: names("assignees", "login"),
        updated_at: text("updatedAt"),
        column: None,
        body: text("body"),
        parent: None,
        children: Vec::new(),
        comments: parse_gh_comments(issue),
        attachments: Vec::new(),
        priority: None,
        blocked: false,
        blocked_reason: None,
        state_changed_at: None,
        due_at: None,
        comment_count: None,
        sprint: None,
        created_by: None,
        // A vigia dos bots usa para separar o item criado agora do antigo que voltou à lista.
        created_at: text("createdAt"),
        related: Vec::new(),
        pulls: Vec::new(),
    })
}

/// Os últimos comentários da issue (`gh issue view --json comments`), do mais antigo ao mais novo.
fn parse_gh_comments(issue: &Value) -> Vec<WorkItemComment> {
    let all = issue["comments"].as_array().map(Vec::as_slice).unwrap_or_default();
    all[all.len().saturating_sub(COMMENT_LIMIT)..]
        .iter()
        .filter_map(|c| {
            comment_of(
                c["author"]["login"].as_str().map(str::to_owned),
                c["createdAt"].as_str().map(str::to_owned),
                c["body"].as_str()?,
            )
        })
        .collect()
}

// ------------------------------------------------------------- Azure DevOps

struct AzureDevOps {
    scope: AzureScope,
    program: PathBuf,
}

/// Estados que contam como encerrados nos processos padrão (Agile, Scrum, CMMI, Basic). `Resolved` fica de fora:
/// o item ainda espera verificação ou deploy, numa coluna própria do board.
const ADO_CLOSED: &str = "'Closed', 'Done', 'Removed', 'Completed', 'Cut'";

/// O que o cartão mostra além do básico. Nem toda organização tem todos os campos (`Blocked` é do CMMI), e a
/// consulta que pede um que não existe falha inteira: [`AzureDevOps::list`] a refaz sem eles.
const ADO_EXTRA: &str = ", [System.Parent], [System.CommentCount], [System.IterationPath], [System.CreatedBy], \
    [System.CreatedDate], [Microsoft.VSTS.Common.Priority], [Microsoft.VSTS.Common.StateChangeDate], \
    [Microsoft.VSTS.Scheduling.DueDate], [Microsoft.VSTS.CMMI.Blocked]";

/// Áreas de um time (`az boards area team list`): o campo do time e os valores dele.
#[derive(Debug, Clone, PartialEq)]
struct TeamAreas {
    field: String,
    values: Vec<(String, bool)>,
}

fn parse_team_areas(value: &Value) -> Result<TeamAreas> {
    let field = value["field"]["referenceName"].as_str().unwrap_or("System.AreaPath").to_owned();
    let values: Vec<(String, bool)> = value["values"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|v| Some((v["value"].as_str()?.to_owned(), v["includeChildren"].as_bool().unwrap_or(false))))
                .collect()
        })
        .unwrap_or_default();
    if values.is_empty() {
        return Err(IntegrationError::Invalid("o time não tem áreas configuradas no Azure DevOps".into()));
    }
    Ok(TeamAreas { field, values })
}

impl AzureDevOps {
    /// A consulta do board: projeto, áreas do time, nível do backlog e filtros.
    fn wiql(&self, query: Option<&str>, areas: Option<&TeamAreas>, extra: bool) -> String {
        let scope = &self.scope;
        let mut wiql = format!(
            "SELECT [System.Id], [System.Title], [System.State], [System.WorkItemType], [System.AssignedTo], \
             [System.ChangedDate], [System.Tags], [System.BoardColumn]{} FROM workitems \
             WHERE [System.TeamProject] = '{}' AND [System.State] NOT IN ({ADO_CLOSED})",
            if extra { ADO_EXTRA } else { "" },
            quote(&scope.project)
        );
        match areas {
            Some(areas) => {
                // O nome do campo vem da API; só letras, números e pontos entram na consulta.
                let field: String = areas.field.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
                let clauses: Vec<String> = areas
                    .values
                    .iter()
                    .map(|(value, children)| {
                        format!("[{field}] {} '{}'", if *children { "UNDER" } else { "=" }, quote(value))
                    })
                    .collect();
                wiql.push_str(&format!(" AND ({})", clauses.join(" OR ")));
            }
            // Sem time, o projeto inteiro: só o que mexeu nos últimos meses.
            None => wiql.push_str(" AND [System.ChangedDate] >= @Today - 180"),
        }
        if let Some(category) = scope.backlog.category() {
            wiql.push_str(&format!(" AND [System.WorkItemType] IN GROUP '{category}'"));
        }
        if scope.assigned_to_me {
            wiql.push_str(" AND [System.AssignedTo] = @Me");
        }
        if scope.current_sprint
            && let Some(team) = &scope.team
        {
            wiql.push_str(&format!(
                " AND [System.IterationPath] = @CurrentIteration('[{}]\\{}')",
                quote(&scope.project),
                quote(team)
            ));
        }
        if let Some(q) = query {
            wiql.push_str(&format!(" AND [System.Title] CONTAINS '{}'", quote(q)));
        }
        wiql.push_str(" ORDER BY [System.ChangedDate] DESC");
        wiql
    }

    async fn query(&self, wiql: &str) -> Result<Value> {
        let scope = &self.scope;
        let args =
            ["boards", "query", "--org", &scope.organization, "--project", &scope.project, "--wiql", wiql, "-o", "json"];
        json(&run(&self.program, &args).await?)
    }

    /// Título, tipo e estado dos itens `ids` numa consulta só.
    async fn relatives(&self, ids: impl Iterator<Item = u64>) -> Result<Vec<WorkItemRelative>> {
        let ids: Vec<String> = ids.map(|id| id.to_string()).collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let scope = &self.scope;
        let wiql = format!(
            "SELECT [System.Id], [System.Title], [System.State], [System.WorkItemType], [System.TeamProject] \
             FROM workitems WHERE [System.Id] IN ({})",
            ids.join(", ")
        );
        let items = parse_ado_list(&self.query(&wiql).await?, &scope.organization, &scope.project)?;
        Ok(items.into_iter().map(relative).collect())
    }

    /// Os últimos comentários do item. O `az boards` não tem comando para isso: vai pela API REST,
    /// com a versão sem o sufixo `.N` (o `az devops invoke` converte a versão em número).
    async fn comments(&self, project: &str, id: &str) -> Result<Vec<WorkItemComment>> {
        let route_project = format!("project={project}");
        let route_item = format!("workItemId={id}");
        let top = format!("$top={COMMENT_LIMIT}");
        let args = [
            "devops", "invoke", "--area", "wit", "--resource", "comments", "--route-parameters", &route_project,
            &route_item, "--query-parameters", &top, "order=desc", "$expand=renderedText", "--api-version", "7.1-preview", "--org",
            &self.scope.organization, "-o", "json",
        ];
        Ok(parse_ado_comments(&json(&run(&self.program, &args).await?)?))
    }

    /// `GET {projeto}/{time}/_apis/work/<recurso>`: o `az boards` não tem comando para isso.
    async fn work_api(&self, team: &str, resource: &str, board: Option<&str>) -> Result<Value> {
        let project = format!("project={}", self.scope.project);
        let team = format!("team={team}");
        let board = board.map(|board| format!("board={board}"));
        let mut args = vec!["devops", "invoke", "--area", "work", "--resource", resource, "--route-parameters", &project, &team];
        args.extend(board.as_deref());
        args.extend(["--api-version", "7.1-preview", "--org", &self.scope.organization, "-o", "json"]);
        let bytes = run(&self.program, &args).await?;
        if bytes.len() > COLUMNS_BYTES {
            return Err(IntegrationError::Cli("a resposta do az sobre o board passa do limite".into()));
        }
        json(&bytes)
    }

    async fn team_areas(&self, team: &str) -> Result<TeamAreas> {
        let scope = &self.scope;
        let args = [
            "boards", "area", "team", "list", "--team", team, "--org", &scope.organization, "--project",
            &scope.project, "-o", "json",
        ];
        parse_team_areas(&json(&run(&self.program, &args).await?)?)
    }
}

/// Aspas simples dobradas, como a WIQL espera.
fn quote(text: &str) -> String {
    text.replace('\'', "''")
}

impl Integration for AzureDevOps {
    fn key(&self) -> String {
        format!("azure:{:?}", self.scope)
    }

    fn list<'a>(&'a self, query: Option<&'a str>) -> BoxFuture<'a, Vec<WorkItem>> {
        Box::pin(async move {
            if let Some(id) = numeric(query) {
                return match self.get(id).await {
                    Ok(item) => Ok(vec![item.summary()]),
                    Err(IntegrationError::NotFound(_)) => Ok(Vec::new()),
                    Err(e) => Err(e),
                };
            }
            let scope = &self.scope;
            let areas = match &scope.team {
                Some(team) => Some(self.team_areas(team).await?),
                None => None,
            };
            let found = match self.query(&self.wiql(query, areas.as_ref(), true)).await {
                // TF51005: a consulta cita um campo que a organização não tem.
                Err(IntegrationError::Cli(m)) if m.contains("TF51005") => {
                    self.query(&self.wiql(query, areas.as_ref(), false)).await
                }
                result => result,
            }?;
            let mut items = parse_ado_list(&found, &scope.organization, &scope.project)?;
            items.truncate(LIST_LIMIT);
            // A lista traz só o id do pai; sem o título, o item vem sem ele.
            let parents = parse_ado_parents(&found);
            let ids: HashSet<u64> = items.iter().filter_map(|item| parents.get(&item.id).copied()).collect();
            match self.relatives(ids.into_iter()).await {
                Ok(list) => {
                    for item in &mut items {
                        let parent = parents.get(&item.id).map(u64::to_string);
                        item.parent = list.iter().find(|r| Some(&r.id) == parent.as_ref()).cloned();
                    }
                }
                Err(e) => tracing::warn!("pais dos work items: {e}"),
            }
            Ok(items)
        })
    }

    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, WorkItem> {
        Box::pin(async move {
            let scope = &self.scope;
            let args = ["boards", "work-item", "show", "--id", id, "--org", &scope.organization, "-o", "json"];
            let value = json(&ado_not_found(run(&self.program, &args).await, id)?)?;
            let mut item = parse_ado_item(&value, &scope.organization, &scope.project)?;
            let project = value["fields"]["System.TeamProject"].as_str().unwrap_or(&scope.project).to_owned();
            let AdoRelations { parent, children, related, pulls } = parse_ado_relations(&value, &scope.organization);
            item.pulls = pulls;
            // Parentes e comentários completam o item; se falharem, o item vem sem eles.
            let (relatives, comments) =
                tokio::join!(self.relatives(parent.iter().chain(&children).chain(&related).copied()), self.comments(&project, id));
            let relatives = relatives.unwrap_or_else(|e| {
                tracing::warn!("parentes do work item {id}: {e}");
                Vec::new()
            });
            if let Some(parent) = parent {
                let index = relatives.iter().position(|r| r.id == parent.to_string());
                item.parent = index.map(|i| relatives[i].clone());
            }
            // Na ordem das relações.
            let pick = |ids: &[u64]| -> Vec<WorkItemRelative> {
                ids.iter().filter_map(|id| relatives.iter().find(|r| r.id == id.to_string()).cloned()).collect()
            };
            item.children = pick(&children);
            item.related = pick(&related);
            item.comments = comments.unwrap_or_else(|e| {
                tracing::warn!("comentários do work item {id}: {e}");
                Vec::new()
            });
            Ok(item)
        })
    }

    fn comment<'a>(&'a self, id: &'a str, body: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            // A discussão do Azure DevOps é HTML: quebras de linha viram <br>.
            let html = html_escape(body).replace('\n', "<br>");
            let scope = &self.scope;
            let args = ["boards", "work-item", "update", "--id", id, &format!("--discussion={html}"), "--org", &scope.organization, "-o", "none"];
            run(&self.program, &args).await?;
            Ok(())
        })
    }

    /// Os estados do tipo do item no processo do projeto (`workItemTypeStates` pela API REST, já que o
    /// `az boards` não lista). Se a lista falhar, só o estado atual: mudar continua possível e o erro, se
    /// houver, vem do `az` ao mudar.
    fn states<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Vec<WorkItemState>> {
        Box::pin(async move {
            let scope = &self.scope;
            let args = [
                "boards", "work-item", "show", "--id", id, "--expand", "none", "--fields",
                "System.State,System.WorkItemType,System.TeamProject", "--org", &scope.organization, "-o", "json",
            ];
            let value = json(&ado_not_found(run(&self.program, &args).await, id)?)?;
            let fields = &value["fields"];
            let current = fields["System.State"].as_str().unwrap_or_default().to_owned();
            let only_current = || {
                (!current.is_empty())
                    .then(|| WorkItemState { id: current.clone(), label: current.clone(), current: true })
                    .into_iter()
                    .collect::<Vec<_>>()
            };
            let (Some(kind), project) = (
                fields["System.WorkItemType"].as_str(),
                fields["System.TeamProject"].as_str().unwrap_or(&scope.project),
            ) else {
                return Ok(only_current());
            };
            let route_project = format!("project={project}");
            let route_type = format!("type={kind}");
            let args = [
                "devops", "invoke", "--area", "wit", "--resource", "workItemTypeStates", "--route-parameters",
                &route_project, &route_type, "--api-version", "7.1-preview", "--org", &scope.organization, "-o", "json",
            ];
            match run(&self.program, &args).await.and_then(|bytes| json(&bytes)) {
                Ok(value) => {
                    let states = parse_ado_states(&value, &current);
                    Ok(if states.is_empty() { only_current() } else { states })
                }
                Err(e) => {
                    tracing::warn!("estados do tipo {kind} (work item {id}): {e}");
                    Ok(only_current())
                }
            }
        })
    }

    fn set_state<'a>(&'a self, id: &'a str, state: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let scope = &self.scope;
            let args =
                ["boards", "work-item", "update", "--id", id, "--state", state, "--org", &scope.organization, "-o", "none"];
            match ado_not_found(run(&self.program, &args).await, id) {
                Err(IntegrationError::Cli(m)) => {
                    Err(IntegrationError::Cli(format!("o Azure DevOps recusou o estado {state}: {m}")))
                }
                result => result.map(|_| ()),
            }
        })
    }

    /// O anexo vem pelo `az`, com o login dele. O id e o projeto saem do texto do item, nunca da URL pedida.
    fn owns_image(&self, url: &str) -> bool {
        AzureAttachment::parse(&self.scope.organization, url).is_some()
    }

    fn image<'a>(&'a self, url: &'a str, text: &'a str) -> BoxFuture<'a, ItemImage> {
        Box::pin(async move {
            let scope = &self.scope;
            let asked = AzureAttachment::parse(&scope.organization, url).ok_or_else(|| {
                IntegrationError::Invalid("só imagens anexadas na organização configurada podem ser carregadas".into())
            })?;
            let found = attachments_in(&scope.organization, text)
                .find(|a| a.id == asked.id)
                .ok_or_else(|| IntegrationError::Invalid("a imagem não está neste item".into()))?;
            let dir = TempDir::new().map_err(|e| IntegrationError::Other(format!("pasta temporária: {e}")))?;
            let file = dir.0.join("imagem");
            let project = format!("project={}", found.project.as_deref().unwrap_or(&scope.project));
            let id = format!("id={}", found.id);
            let out = file.to_string_lossy().into_owned();
            let args = [
                "devops", "invoke", "--area", "wit", "--resource", "attachments", "--route-parameters", &project, &id,
                "--http-method", "GET", "--accept-media-type", "application/octet-stream", "--out-file", &out,
                "--api-version", "7.1", "--org", &scope.organization, "-o", "none",
            ];
            let command = integration_command(&self.program, &args);
            // Numa task própria: se o app desistir no meio, o `az` termina (ou é encerrado no teto) e a pasta some.
            let bytes = tokio::spawn(async move {
                let bytes = download(command, file).await;
                drop(dir);
                bytes
            })
            .await
            .map_err(|e| IntegrationError::Other(e.to_string()))??;
            // Anexo de work item é conteúdo de terceiros: SVG não passa.
            let mime = crate::images::mime(&bytes, crate::images::Svg::Refuse).ok_or_else(|| {
                IntegrationError::Invalid("o anexo não é uma imagem png, jpeg, gif, webp ou avif".into())
            })?;
            Ok(ItemImage { mime, bytes })
        })
    }

    /// O board tem o nome do nível do backlog, que muda com o processo (Stories, Backlog items...): o nível
    /// sai da categoria (`backlogs`) e as colunas, do board dele. "Todos" usa o de requisitos.
    /// `@RecentMentions`: os itens que citaram o usuário nos últimos 30 dias, em qualquer projeto da organização.
    fn mentions(&self) -> BoxFuture<'_, Vec<WorkItem>> {
        Box::pin(async move {
            let wiql = "SELECT [System.Id], [System.Title], [System.State], [System.WorkItemType], [System.ChangedDate], \
                [System.TeamProject] FROM workitems WHERE [System.Id] IN (@RecentMentions) ORDER BY [System.ChangedDate] DESC";
            let scope = &self.scope;
            let mut items = parse_ado_list(&self.query(wiql).await?, &scope.organization, &scope.project)?;
            items.truncate(LIST_LIMIT);
            Ok(items)
        })
    }

    fn columns(&self) -> BoxFuture<'_, Vec<String>> {
        Box::pin(async move {
            let Some(team) = &self.scope.team else { return Ok(Vec::new()) };
            let category = self.scope.backlog.category().unwrap_or("Microsoft.RequirementCategory");
            let backlogs = self.work_api(team, "backlogs", None).await?;
            let board = values(&backlogs).iter().find(|b| b["id"] == category).and_then(|b| column_name(&b["name"]));
            // Nível que o processo ou o time não usa: não há board.
            let Some(board) = board else { return Ok(Vec::new()) };
            Ok(parse_ado_columns(&self.work_api(team, "columns", Some(&board)).await?))
        })
    }
}

fn values(value: &Value) -> &[Value] {
    value["value"].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// Nome de board ou coluna. Um nome fora do teto é descartado: cortado, não casaria com o dos itens.
fn column_name(value: &Value) -> Option<String> {
    let name = value.as_str()?;
    (!name.trim().is_empty() && name.chars().count() <= COLUMN_CHARS && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

fn parse_ado_columns(value: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    values(value)
        .iter()
        .filter_map(|column| column_name(&column["name"]))
        .filter(|name| seen.insert(name.clone()))
        .take(COLUMNS_LIMIT)
        .collect()
}

/// Item `id` que o `az` diz não existir (`does not exist`, `TF401232`) vira [`IntegrationError::NotFound`].
fn ado_not_found<T>(result: Result<T>, id: &str) -> Result<T> {
    match result {
        Err(IntegrationError::Cli(m)) if m.contains("does not exist") || m.contains("TF401232") => {
            Err(IntegrationError::NotFound(id.to_owned()))
        }
        other => other,
    }
}

/// Estados de um tipo de work item (`{"value": [{"name", "category"}]}`), na ordem do processo.
fn parse_ado_states(value: &Value, current: &str) -> Vec<WorkItemState> {
    value["value"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|state| state["name"].as_str().filter(|n| !n.is_empty()))
        .take(50)
        .map(|name| WorkItemState { id: name.to_owned(), label: name.to_owned(), current: name == current })
        .collect()
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn parse_ado_list(value: &Value, org: &str, project: &str) -> Result<Vec<WorkItem>> {
    // Sem resultados o `az` imprime nada ou `[]`.
    if value.is_null() {
        return Ok(Vec::new());
    }
    value
        .as_array()
        .ok_or_else(|| IntegrationError::Other("a lista do az não é um array".into()))?
        .iter()
        .map(|item| parse_ado_item(item, org, project))
        .collect()
}

fn parse_ado_item(item: &Value, org: &str, project: &str) -> Result<WorkItem> {
    let fields = &item["fields"];
    let id = item["id"]
        .as_u64()
        .or_else(|| fields["System.Id"].as_u64())
        .ok_or_else(|| IntegrationError::Other("work item sem id".into()))?;
    let text = |key: &str| fields[key].as_str().map(str::to_owned).filter(|s| !s.trim().is_empty());
    // Uma pessoa é um objeto de identidade nas APIs novas e `Nome <email>` nas antigas.
    let person = |key: &str| match &fields[key] {
        Value::Object(o) => o.get("displayName").and_then(Value::as_str).map(str::to_owned),
        Value::String(s) => Some(s.split(" <").next().unwrap_or(s).to_owned()),
        _ => None,
    };
    let number = |key: &str| fields[key].as_f64().filter(|n| *n >= 0.0 && *n <= f64::from(u32::MAX)).map(|n| n as u32);
    let blocked = match &fields["Microsoft.VSTS.CMMI.Blocked"] {
        Value::Bool(b) => *b,
        Value::String(s) => s.eq_ignore_ascii_case("yes"),
        _ => false,
    };
    let sections: Vec<String> = [
        ("System.Description", None),
        ("Microsoft.VSTS.TCM.ReproSteps", Some("Passos para reproduzir")),
        ("Microsoft.VSTS.Common.AcceptanceCriteria", Some("Critérios de aceite")),
    ]
    .into_iter()
    .filter_map(|(key, heading)| {
        let raw = text(key)?;
        let markdown = item["multilineFieldsFormat"][key].as_str().is_some_and(|f| f.eq_ignore_ascii_case("markdown"));
        let body = if markdown { clip_markdown(&raw) } else { html_to_markdown(&raw) };
        (!body.is_empty()).then(|| match heading {
            Some(h) => format!("## {h}\n\n{body}"),
            None => body,
        })
    })
    .collect();
    let item_project = text("System.TeamProject").unwrap_or_else(|| project.to_owned());
    Ok(WorkItem {
        provider: Provider::AzureDevops.id(),
        id: id.to_string(),
        title: text("System.Title").unwrap_or_default(),
        kind: text("System.WorkItemType"),
        state: text("System.State"),
        url: format!("{}/{}/_workitems/edit/{id}", org.trim_end_matches('/'), encode_segment(&item_project)),
        labels: text("System.Tags")
            .map(|tags| tags.split(';').map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default(),
        assignees: person("System.AssignedTo").into_iter().collect(),
        updated_at: text("System.ChangedDate"),
        column: text("System.BoardColumn"),
        body: (!sections.is_empty()).then(|| sections.join("\n\n")),
        parent: None,
        children: Vec::new(),
        comments: Vec::new(),
        attachments: parse_ado_attachments(item, org),
        priority: number("Microsoft.VSTS.Common.Priority"),
        blocked,
        // O campo continua preenchido depois de desbloquear.
        blocked_reason: blocked.then(|| ado_blocked_reason(fields)).flatten(),
        state_changed_at: text("Microsoft.VSTS.Common.StateChangeDate"),
        due_at: text("Microsoft.VSTS.Scheduling.DueDate"),
        comment_count: number("System.CommentCount"),
        sprint: text("System.IterationPath").and_then(|path| path.split_once('\\').map(|(_, rest)| rest.replace('\\', " / "))),
        created_by: person("System.CreatedBy"),
        created_at: text("System.CreatedDate"),
        related: Vec::new(),
        pulls: Vec::new(),
    })
}

/// O motivo do bloqueio não é um campo padrão: cada processo cria o seu, reconhecido pelo nome ("motivo do
/// impedimento", "blocked reason").
fn ado_blocked_reason(fields: &Value) -> Option<String> {
    fields.as_object()?.iter().find_map(|(key, value)| {
        let name: String = key.strip_prefix("Custom.")?.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
        let reason = name.contains("motivo") || name.contains("reason");
        let about = ["imped", "bloque", "block"].iter().any(|word| name.contains(word));
        let raw = value.as_str().filter(|_| reason && about)?;
        let plain = if raw.contains('<') { html_to_markdown_within(raw, REASON_CHARS) } else { raw.to_owned() };
        let line: String = plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(REASON_CHARS).collect();
        (!line.is_empty()).then_some(line)
    })
}

/// Id do pai por id do item, numa resposta de consulta.
fn parse_ado_parents(list: &Value) -> HashMap<String, u64> {
    let items = list.as_array().map(Vec::as_slice).unwrap_or_default();
    items
        .iter()
        .filter_map(|item| {
            let id = item["id"].as_u64().or_else(|| item["fields"]["System.Id"].as_u64())?;
            Some((id.to_string(), item["fields"]["System.Parent"].as_u64()?))
        })
        .collect()
}

#[derive(Debug, Default, PartialEq)]
struct AdoRelations {
    parent: Option<u64>,
    children: Vec<u64>,
    related: Vec<u64>,
    pulls: Vec<WorkItemPull>,
}

/// `vstfs:///Git/PullRequestId/<projeto>%2F<repo>%2F<n>` (Azure Repos) ou `vstfs:///GitHub/PullRequest/<id>%2f<n>`.
fn parse_ado_pull(url: &str, org: &str) -> Option<WorkItemPull> {
    let rest = url.strip_prefix("vstfs:///")?;
    if let Some(rest) = rest.strip_prefix("GitHub/PullRequest/") {
        let rest = decode(rest);
        return Some(WorkItemPull { number: rest.rsplit_once('/')?.1.parse().ok()?, url: None });
    }
    let rest = decode(rest.strip_prefix("Git/PullRequestId/")?);
    let [project, repo, number] = rest.split('/').collect::<Vec<_>>()[..] else { return None };
    let number: u64 = number.parse().ok()?;
    // Só GUIDs entram no endereço: o vínculo é texto que veio da fonte.
    let guid = |text: &str| Uuid::try_parse(text).ok().map(|id| id.hyphenated().to_string());
    let url = format!("{}/{}/_git/{}/pullrequest/{number}", org.trim_end_matches('/'), guid(project)?, guid(repo)?);
    Some(WorkItemPull { number, url: Some(url) })
}

/// O que as relações do item dizem (`az boards work-item show`, que expande tudo).
fn parse_ado_relations(item: &Value, org: &str) -> AdoRelations {
    let mut out = AdoRelations::default();
    for relation in item["relations"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let Some(url) = relation["url"].as_str() else { continue };
        let rel = relation["rel"].as_str().unwrap_or_default();
        if rel == "ArtifactLink" {
            if let Some(pull) = parse_ado_pull(url, org)
                && out.pulls.len() < PULLS_LIMIT
                && !out.pulls.contains(&pull)
            {
                out.pulls.push(pull);
            }
            continue;
        }
        // `https://dev.azure.com/org/<guid>/_apis/wit/workItems/123`
        let Some(id) = url.rsplit_once("/workItems/").and_then(|(_, id)| id.parse::<u64>().ok()) else { continue };
        match rel {
            "System.LinkTypes.Hierarchy-Reverse" => out.parent = Some(id),
            "System.LinkTypes.Hierarchy-Forward" if out.children.len() < CHILDREN_LIMIT => out.children.push(id),
            // Relacionado, predecessor e sucessor.
            rel if (rel == "System.LinkTypes.Related" || rel.starts_with("System.LinkTypes.Dependency"))
                && out.related.len() < RELATED_LIMIT
                && !out.related.contains(&id) =>
            {
                out.related.push(id)
            }
            _ => {}
        }
    }
    out
}

/// Um anexo do Azure DevOps reconhecido pelo endereço (`{org}/[projeto/]_apis/wit/attachments/{guid}`).
#[derive(Debug, Clone, PartialEq)]
struct AzureAttachment {
    project: Option<String>,
    /// O GUID conferido, em minúsculas.
    id: String,
}

impl AzureAttachment {
    /// `None` se o endereço não é um anexo da organização (nas duas formas do host dela).
    fn parse(organization: &str, url: &str) -> Option<Self> {
        let org = organization.trim_end_matches('/').strip_prefix("https://")?;
        let org = org.strip_prefix("dev.azure.com/").or_else(|| org.strip_suffix(".visualstudio.com"))?;
        let rest = url.strip_prefix("https://")?;
        let (host, path) = rest.split_once('/')?;
        let path = path.split(['?', '#']).next()?;
        let mut parts: Vec<&str> = path.split('/').collect();
        if host.eq_ignore_ascii_case("dev.azure.com") {
            if !parts.first()?.eq_ignore_ascii_case(org) {
                return None;
            }
            parts.remove(0);
        } else if host.eq_ignore_ascii_case(&format!("{org}.visualstudio.com")) {
            if parts.first()?.eq_ignore_ascii_case("DefaultCollection") {
                parts.remove(0);
            }
        } else {
            return None;
        }
        let (project, id) = match parts[..] {
            ["_apis", "wit", "attachments", id] => (None, id),
            [project, "_apis", "wit", "attachments", id] => (Some(decode(project)), id),
            _ => return None,
        };
        // Só a forma com hífens: o `Uuid` também aceita outras, que não são o id de um anexo.
        let id = (id.len() == 36).then(|| Uuid::try_parse(id).ok()).flatten()?.hyphenated().to_string();
        let valid = |p: &String| {
            !p.is_empty() && p.len() <= 128 && p != "." && p != ".." && !p.chars().any(|c| c.is_control() || matches!(c, '/' | '\\'))
        };
        project.as_ref().is_none_or(valid).then_some(Self { project, id })
    }
}

/// Os anexos da organização citados num texto em Markdown.
fn attachments_in<'a>(organization: &'a str, text: &'a str) -> impl Iterator<Item = AzureAttachment> + 'a {
    text.match_indices("https://").filter_map(move |(at, _)| {
        let rest = &text[at..];
        // O endereço acaba onde o Markdown ou o HTML o fecha; acima do teto não é um anexo.
        let end = rest.bytes().take(IMAGE_URL_CHARS).position(|b| b.is_ascii_whitespace() || matches!(b, b')' | b'"' | b'\'' | b'<' | b'>'));
        let end = end.unwrap_or(rest.floor_char_boundary(IMAGE_URL_CHARS));
        AzureAttachment::parse(organization, &rest[..end])
    })
}

/// Os arquivos anexados (`AttachedFile`), só os da organização, com o nome na URL para o navegador.
fn parse_ado_attachments(item: &Value, org: &str) -> Vec<WorkItemAttachment> {
    item["relations"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|r| r["rel"].as_str() == Some("AttachedFile"))
        .filter_map(|relation| {
            let url = relation["url"].as_str()?;
            AzureAttachment::parse(org, url)?;
            let name: String =
                relation["attributes"]["name"].as_str()?.chars().filter(|c| !c.is_control()).take(200).collect();
            let name = name.trim().to_owned();
            let base = url.split(['?', '#']).next()?;
            (!name.is_empty()).then(|| WorkItemAttachment {
                url: format!("{base}?fileName={}", encode_segment(&name)),
                size: relation["attributes"]["resourceSize"].as_u64(),
                name,
            })
        })
        .take(ATTACHMENTS_LIMIT)
        .collect()
}

/// Comentários da API de comentários (`az devops invoke`), que vêm do mais novo ao mais antigo.
fn parse_ado_comments(value: &Value) -> Vec<WorkItemComment> {
    let mut comments: Vec<WorkItemComment> = value["comments"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|c| !c["isDeleted"].as_bool().unwrap_or(false))
        .filter_map(|c| {
            comment_of(
                c["createdBy"]["displayName"].as_str().map(str::to_owned),
                c["createdDate"].as_str().map(str::to_owned),
                &match (c["text"].as_str()?, c["format"].as_str(), c["renderedText"].as_str()) {
                    // O Markdown guarda a menção como `@<id da pessoa>`; o `renderedText` (pedido com
                    // `$expand=renderedText`) já traz o nome, e passa pelo mesmo conversor do HTML.
                    (_, Some(format), Some(html)) if format.eq_ignore_ascii_case("markdown") && !html.trim().is_empty() => {
                        html_to_markdown_within(html, COMMENT_CHARS)
                    }
                    (text, Some(format), _) if format.eq_ignore_ascii_case("markdown") => clip_markdown(text),
                    (text, _, _) => html_to_markdown_within(text, COMMENT_CHARS),
                },
            )
        })
        .take(COMMENT_LIMIT)
        .collect();
    comments.reverse();
    comments
}

fn relative(item: WorkItem) -> WorkItemRelative {
    WorkItemRelative { id: item.id, title: item.title, kind: item.kind, state: item.state, url: item.url }
}

// ------------------------------------------------- conteúdo de uma fonte externa

/// Tetos do que uma fonte externa (um plugin) devolve: o conteúdo não é confiável e vai para a tela e
/// para o prompt dos agents.
pub mod untrusted {
    use super::*;

    pub const TITLE_CHARS: usize = 300;
    pub const BODY_CHARS: usize = 20_000;
    /// `kind`, `state`, `column`, rótulos e pessoas.
    pub const SHORT_CHARS: usize = 100;
    pub const LABELS: usize = 20;
    pub const URL_CHARS: usize = 2048;
    pub const STATES: usize = 50;

    /// Uma linha: sem caracteres de controle, espaços nas pontas tirados, cortada em `max` caracteres.
    fn line(value: &Value, max: usize) -> Option<String> {
        let text: String = value.as_str()?.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let text = text.trim();
        (!text.is_empty()).then(|| text.chars().take(max).collect())
    }

    /// Texto de várias linhas: só `\n` e `\t` passam entre os caracteres de controle.
    fn text(value: &Value, max: usize) -> Option<String> {
        let text: String =
            value.as_str()?.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).take(max + 1).collect();
        let mut text = text.trim().to_owned();
        if text.chars().count() > max {
            text = text.chars().take(max).collect();
            text.push('…');
        }
        (!text.is_empty()).then_some(text)
    }

    /// Só `https://`, sem espaço nem controle; o resto vira vazio.
    pub fn url(value: &Value) -> String {
        match value.as_str() {
            Some(url)
                if url.len() <= URL_CHARS
                    && url.strip_prefix("https://").is_some_and(|rest| !rest.is_empty())
                    && !url.chars().any(|c| c.is_whitespace() || c.is_control()) =>
            {
                url.to_owned()
            }
            _ => String::new(),
        }
    }

    /// Data RFC 3339 válida, normalizada; o resto vira `None`.
    fn date(value: &Value) -> Option<String> {
        let parsed = chrono::DateTime::parse_from_rfc3339(value.as_str()?.trim()).ok()?;
        Some(parsed.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
    }

    fn list(value: &Value, max_items: usize) -> Vec<String> {
        value
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|v| line(v, SHORT_CHARS))
            .take(max_items)
            .collect()
    }

    fn relative(value: &Value) -> Option<WorkItemRelative> {
        Some(WorkItemRelative {
            id: value["id"].as_str().and_then(text_item_id)?,
            title: line(&value["title"], TITLE_CHARS)?,
            kind: line(&value["kind"], SHORT_CHARS),
            state: line(&value["state"], SHORT_CHARS),
            url: url(&value["url"]),
        })
    }

    fn relatives(value: &Value) -> Vec<WorkItemRelative> {
        let list = value.as_array().map(Vec::as_slice).unwrap_or_default();
        list.iter().filter_map(relative).take(CHILDREN_LIMIT).collect()
    }

    /// Um item no formato de [`WorkItem`], só com os campos conhecidos e dentro dos tetos. `provider` é o da
    /// fonte, nunca o que veio no JSON. Erro (com o motivo) quando falta `id` ou `title`, ou o `id` está
    /// fora do formato de [`text_item_id`].
    pub fn item(provider: &ProviderId, value: &Value) -> std::result::Result<WorkItem, String> {
        if !value.is_object() {
            return Err("o item não é um objeto".into());
        }
        let id = value["id"].as_str().ok_or("item sem `id` de texto")?;
        let id = text_item_id(id).ok_or("`id` fora do formato [A-Za-z0-9._:#/-]{1,128}")?;
        let title = line(&value["title"], TITLE_CHARS).ok_or("item sem `title`")?;
        let comments = value["comments"].as_array().map(Vec::as_slice).unwrap_or_default();
        let comments = comments[comments.len().saturating_sub(COMMENT_LIMIT)..]
            .iter()
            .filter_map(|c| {
                comment_of(line(&c["author"], SHORT_CHARS), date(&c["created_at"]), &text(&c["body"], COMMENT_CHARS)?)
            })
            .collect();
        Ok(WorkItem {
            provider: provider.clone(),
            id,
            title,
            kind: line(&value["kind"], SHORT_CHARS),
            state: line(&value["state"], SHORT_CHARS),
            url: url(&value["url"]),
            labels: list(&value["labels"], LABELS),
            assignees: list(&value["assignees"], LABELS),
            updated_at: date(&value["updated_at"]),
            column: line(&value["column"], SHORT_CHARS),
            body: text(&value["body"], BODY_CHARS),
            parent: relative(&value["parent"]),
            children: relatives(&value["children"]),
            comments,
            attachments: Vec::new(),
            priority: value["priority"].as_u64().and_then(|n| u32::try_from(n).ok()),
            blocked: value["blocked"].as_bool().unwrap_or(false),
            blocked_reason: line(&value["blocked_reason"], REASON_CHARS),
            state_changed_at: date(&value["state_changed_at"]),
            due_at: date(&value["due_at"]),
            comment_count: value["comment_count"].as_u64().and_then(|n| u32::try_from(n).ok()),
            sprint: line(&value["sprint"], SHORT_CHARS),
            created_by: line(&value["created_by"], SHORT_CHARS),
            created_at: date(&value["created_at"]),
            related: relatives(&value["related"]),
            pulls: Vec::new(),
        })
    }

    /// A lista: até [`LIST_LIMIT`] itens, como a lista mostra (sem descrição, filhos nem comentários).
    /// Devolve também os avisos (item descartado, lista cortada) para o log de quem mandou.
    pub fn items(provider: &ProviderId, value: &Value) -> std::result::Result<(Vec<WorkItem>, Vec<String>), String> {
        let list = value.as_array().ok_or("`items` não é uma lista")?;
        let mut warnings = Vec::new();
        let mut out = Vec::new();
        for (index, raw) in list.iter().enumerate() {
            if out.len() == LIST_LIMIT {
                warnings.push(format!("a lista passou de {LIST_LIMIT} itens: o resto foi descartado"));
                break;
            }
            match item(provider, raw) {
                Ok(item) => out.push(item.summary()),
                Err(why) => warnings.push(format!("item {index} descartado: {why}")),
            }
        }
        Ok((out, warnings))
    }

    /// Os estados (`[{id, label, current}]`), só os bem formados e até [`STATES`].
    pub fn states(value: &Value) -> std::result::Result<Vec<WorkItemState>, String> {
        let list = value.as_array().ok_or("`states` não é uma lista")?;
        Ok(list
            .iter()
            .filter_map(|s| {
                let id = line(&s["id"], STATE_CHARS)?;
                Some(WorkItemState {
                    label: line(&s["label"], SHORT_CHARS).unwrap_or_else(|| id.clone()),
                    id,
                    current: s["current"].as_bool().unwrap_or(false),
                })
            })
            .take(STATES)
            .collect())
    }
}

/// Onde moram os itens de uma fonte embutida, a partir de um endereço dela (o board, o repositório ou um item):
/// os começos de endereço, em minúsculas e com `/` no fim. No Azure DevOps é a organização, que numera os itens,
/// nas duas formas do host; no GitHub, o repositório. `None` para o que não dá para reconhecer (fonte de plugin).
pub fn item_home(provider: &ProviderId, url: &str) -> Option<Vec<String>> {
    let (host, path) = url.trim().to_lowercase().strip_prefix("https://")?.split_once('/').map(|(h, p)| (h.to_owned(), p.to_owned()))?;
    let path = path.split(['?', '#']).next().unwrap_or_default().to_owned();
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    if *provider == Provider::AzureDevops.id() {
        let org = match host.strip_suffix(".visualstudio.com") {
            Some(org) => org.to_owned(),
            None if host == "dev.azure.com" => parts.next()?.to_owned(),
            None => return None,
        };
        return Some(vec![format!("https://dev.azure.com/{org}/"), format!("https://{org}.visualstudio.com/")]);
    }
    if *provider == Provider::Github.id() {
        return Some(vec![format!("https://{host}/{}/{}/", parts.next()?, parts.next()?)]);
    }
    None
}

/// A referência guardada numa tarefa é este item: o mesmo provedor e id, e o mesmo lugar quando os dois endereços o
/// dizem (em outro repositório, o mesmo número é outro item).
pub fn same_remote(reference: &crate::model::WorkItemRef, item: &WorkItem) -> bool {
    reference.provider == item.provider && reference.id == item.id && same_place(&item.provider, &reference.url, &item.url)
}

/// Os dois endereços do mesmo provedor moram no mesmo lugar ([`item_home`]).
pub fn same_place(provider: &ProviderId, a: &str, b: &str) -> bool {
    match (item_home(provider, a), item_home(provider, b)) {
        (Some(a), Some(b)) => a == b,
        // Fonte de plugin: sem lugar conhecido, vale o endereço.
        _ => a == b,
    }
}

/// O lugar de um item numa chave curta, para distinguir o mesmo número em dois repositórios. `None` sem endereço.
pub fn place_key(provider: &ProviderId, url: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    let place = item_home(provider, url).and_then(|homes| homes.into_iter().next()).unwrap_or_else(|| url.to_owned());
    let digest = Sha256::digest(place.as_bytes());
    (!place.is_empty()).then(|| digest.iter().take(8).map(|b| format!("{b:02x}")).collect())
}

/// Decodifica `%XX` de um trecho de URL.
fn decode(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Codifica um trecho de caminho de URL (nome de projeto com espaços ou acentos).
fn encode_segment(segment: &str) -> String {
    segment
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reconhece_remotes_do_github_e_do_azure_devops() {
        let gh = |owner: &str, repo: &str| Remote::Github {
            host: "github.com".into(),
            owner: owner.into(),
            repo: repo.into(),
        };
        assert_eq!(Remote::parse("https://github.com/dono/app.git"), Some(gh("dono", "app")));
        assert_eq!(Remote::parse("git@github.com:dono/app.git"), Some(gh("dono", "app")));
        assert_eq!(Remote::parse("github.com:dono/app.git"), Some(gh("dono", "app")));
        assert_eq!(Remote::parse("ssh://git@github.com/dono/app"), Some(gh("dono", "app")));

        let remote = Remote::AzureDevops {
            organization: "https://dev.azure.com/acme".into(),
            project: "Meu Projeto".into(),
            repo: "api".into(),
        };
        let ado = Some(remote.clone());
        assert_eq!(Remote::parse("https://acme@dev.azure.com/acme/Meu%20Projeto/_git/api"), ado);
        assert_eq!(Remote::parse("git@ssh.dev.azure.com:v3/acme/Meu%20Projeto/api"), ado);
        assert_eq!(
            Remote::parse("https://acme.visualstudio.com/DefaultCollection/Meu%20Projeto/_git/api"),
            Some(Remote::AzureDevops {
                organization: "https://acme.visualstudio.com".into(),
                project: "Meu Projeto".into(),
                repo: "api".into(),
            })
        );
        assert_eq!(Remote::parse("https://gitlab.com/dono/app.git"), None);
        assert_eq!(Remote::parse("/caminho/local"), None);

        assert_eq!(remote.label(), "acme/Meu Projeto");
        assert_eq!(remote.web_url(), "https://dev.azure.com/acme/Meu%20Projeto/_workitems");
    }

    #[test]
    fn reconhece_enterprise_pelo_host_configurado() {
        let hosts = parse_github_hosts("Codigo.Empresa.Test:\n    user: ana\n    user.interno.test:\n");
        let parse = |url| Remote::parse_with_github_host(url, |host| hosts.contains(host));
        assert_eq!(
            parse("git@Codigo.Empresa.Test:dono/app.git"),
            Some(github_remote("codigo.empresa.test", "app")),
        );
        assert_eq!(
            parse("empresa@empresa.ghe.com:dono/app.git"),
            Some(github_remote("empresa.ghe.com", "app")),
        );
        assert_eq!(parse("https://empresa.ghe.com.intruso.test/dono/app.git"), None);
        assert_eq!(parse("https://pages.empresa.ghe.com/dono/app.git"), None);
        assert_eq!(parse("https://user.interno.test/dono/app.git"), None);
        assert_eq!(parse("git@github.intruso.test:dono/app.git"), None);
        assert_eq!(parse("https://gitlab.empresa.test/dono/app.git"), None);
        assert_eq!(parse("https://codigo.empresa.test/grupo/subgrupo/app.git"), None);
        assert!(!valid_github_host("github.com/"));
        assert!(!valid_github_host("-github.com"));
    }

    #[test]
    fn le_estado_do_repositorio_do_github() {
        // Rollup reduzido da resposta publicada em https://stackoverflow.com/questions/66303023.
        // Os metadados e PRs são exemplos para exercitar as contagens pessoais.
        let ci_url = "https://travis-ci.com/github/a-t-0/Code-LatexReportTemplate/builds/211162054";
        let repo = json!({
            "nameWithOwner": "a-t-0/Code-LatexReportTemplate",
            "url": "https://github.com/a-t-0/Code-LatexReportTemplate",
            "pushedAt": "2020-12-29T13:12:26Z",
            "defaultBranchRef": {
                "name": "main",
                "target": {"statusCheckRollup": {
                    "state": "SUCCESS",
                    "contexts": {"nodes": [
                        {"detailsUrl": ci_url}
                    ]}
                }}
            },
            "pullRequests": {
                "totalCount": 5,
                "nodes": [
                    {"author": {"login": "Ana"}, "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "ERROR"}}}]}},
                    {"author": {"login": "ana"}, "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "EXPECTED"}}}]}},
                    {"author": {"login": "bia"}, "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]},
                     "reviewRequests": {"nodes": [{ "requestedReviewer": {"login": "ana"}}, {"requestedReviewer": {}}]}},
                    {"author": null, "reviewRequests": {"nodes": [{"requestedReviewer": null}]}},
                    {"author": {"login": "ana"}, "commits": {"nodes": []}}
                ]
            },
            "issues": {"totalCount": 12}
        });
        let fallback = RepoStatus {
            project_id: Uuid::new_v4(),
            repo: "a-t-0/code-latexreporttemplate".into(),
            ..RepoStatus::default()
        };
        let search = RepoSearch { mine: Some(4), failing: Some(2), review: Some(2) };
        let status = parse_repo_status(&repo, Some("ana"), search, &fallback);
        assert_eq!(status.project_id, fallback.project_id);
        assert_eq!(status.repo, "a-t-0/Code-LatexReportTemplate");
        assert_eq!(status.url, repo["url"].as_str().unwrap());
        assert_eq!(status.default_branch.as_deref(), Some("main"));
        assert_eq!(status.pushed_at.as_deref(), Some("2020-12-29T13:12:26Z"));
        assert_eq!(status.ci, CiState::Success);
        assert_eq!(status.ci_url.as_deref(), Some(ci_url));
        assert_eq!((status.open_prs, status.open_issues), (5, 12));
        assert_eq!((status.my_prs, status.my_prs_failing, status.review_requested), (3, 1, 2));
        assert_eq!(status.error, None);
        let partial = parse_repo_status(&repo, Some("ana"), RepoSearch::default(), &fallback);
        assert_eq!((partial.my_prs, partial.my_prs_failing, partial.review_requested), (3, 1, 1));
        assert_eq!(partial.error.as_deref(), Some("dados parciais do GitHub: pedidos de revisão"));
        let serialized = serde_json::to_value(&status).unwrap();
        assert_eq!(serialized["ci"], "success");
        assert_eq!(serde_json::from_value::<RepoStatus>(serialized).unwrap(), status);

        let empty = json!({"defaultBranchRef": null, "pullRequests": {"totalCount": 0}, "issues": {"totalCount": 0}});
        let no_branch = parse_repo_status(&empty, None, RepoSearch::default(), &fallback);
        assert_eq!(no_branch, fallback);
        let legacy_check = json!({"defaultBranchRef": {"target": {"statusCheckRollup": {
            "state": "FAILURE", "contexts": {"nodes": [
                null,
                {"detailsUrl": "https://ci.test/pass", "conclusion": "SUCCESS"},
                {"targetUrl": "https://ci.test/fail", "state": "ERROR"},
                {"detailsUrl": "https://ci.test/timeout", "conclusion": "TIMED_OUT"}
            ]}
        }}}});
        let status = parse_repo_status(&legacy_check, None, RepoSearch::default(), &fallback);
        assert_eq!(status.ci, CiState::Failure);
        assert_eq!(status.ci_url.as_deref(), Some("https://ci.test/fail"));
    }

    #[test]
    fn escapa_os_argumentos_do_graphql() {
        let query = github_status_query(&[(0, "dono\") { viewer { login } } #", "repo\\nome\n")]);
        assert!(query.contains(r#"r0: repository(owner: "dono\") { viewer { login } } #", name: "repo\\nome\n")"#));
        assert_eq!(query.lines().filter(|line| line.contains(": repository(")).count(), 1);
        assert!(!valid_github_repo("owner is:public", "repo"));
        assert!(!valid_github_repo("owner", "repo\" OR repo:outside/private"));
        assert!(!valid_github_repo("owner", "repo%20is%3Apublic"));
        assert!(valid_github_repo("owner-ghe", ".github"));
    }

    #[test]
    fn indica_contagens_parciais_quando_a_pagina_e_a_busca_estao_incompletas() {
        let repo = json!({
            "pullRequests": {"totalCount": 100, "nodes": [{
                "author": {"login": "ana"},
                "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]}
            }]},
            "issues": {"totalCount": 6}
        });
        let search = RepoSearch { review: Some(22), ..RepoSearch::default() };
        let status = parse_repo_status(&repo, Some("ana"), search, &RepoStatus::default());
        assert_eq!((status.open_prs, status.my_prs, status.my_prs_failing, status.review_requested), (100, 1, 1, 22));
        assert_eq!(status.error.as_deref(), Some("dados parciais do GitHub: PRs próprios, PRs próprios com falha"));
    }

    #[test]
    fn busca_atrasada_preserva_contagens_observadas_nos_prs() {
        let repo = json!({
            "nameWithOwner": "Dono/Projeto",
            "pullRequests": {"totalCount": 21, "nodes": [
                {"author": {"login": "ana"},
                 "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]}},
                {"author": {"login": "bia"},
                 "reviewRequests": {"nodes": [{"requestedReviewer": {"login": "ana"}}]}}
            ]},
            "issues": {"totalCount": 6}
        });
        let fallback = RepoStatus { repo: "dono/projeto".into(), ..RepoStatus::default() };
        let search = RepoSearch { mine: Some(0), failing: Some(0), review: Some(0) };
        let status = parse_repo_status(&repo, Some("ana"), search, &fallback);
        assert_eq!((status.my_prs, status.my_prs_failing, status.review_requested), (1, 1, 1));
        assert_eq!(status.error, None);
    }

    #[test]
    fn remove_tokens_de_ambiente_ao_consultar_enterprise_sem_gh_host_explicito() {
        let host = format!("av-{}.ghe.com", Uuid::new_v4());
        let command = github_command(Path::new("gh"), &[], &host);
        let envs: HashMap<_, _> = command.as_std().get_envs().collect();
        assert_eq!(envs.get(std::ffi::OsStr::new("GH_HOST")).copied().flatten(), Some(host.as_ref()));
        for key in ["GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"] {
            assert_eq!(envs.get(std::ffi::OsStr::new(key)), Some(&None));
        }
    }

    fn github_remote(host: &str, repo: &str) -> Remote {
        Remote::Github { host: host.into(), owner: "dono".into(), repo: repo.into() }
    }

    fn github_for_test(script: &str) -> (PathBuf, Integrations) {
        let dir = std::env::temp_dir().join(format!("av-gh-status-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let gh = av_fake_cli::sh(&dir.join("gh"), script);
        (dir, Integrations::with_binaries(HashMap::from([(Provider::Github, gh)])))
    }

    #[tokio::test]
    async fn consulta_repos_por_host_e_lote_na_ordem_da_entrada() {
        let (dir, integrations) = github_for_test(r#"
[ "$1 $2 $3 $5" = "api graphql --hostname -f" ] || exit 2
printf '|%s\n%s\n' "$4" "$6" >> "${0}.log"
case "$4" in
    github.com) login=ana ;;
    codigo.empresa.test) login=bia ;;
    sem-login.ghe.com)
        echo "To get started with GitHub CLI, please run: gh auth login" >&2
        exit 4
        ;;
    *) echo "host inesperado" >&2; exit 1 ;;
esac
printf '{"data":{"viewer":{"login":"%s"},"r0":{"pullRequests":{"totalCount":1,"nodes":[{"author":{"login":"bia"}}]},"issues":{"totalCount":0}},"r0_review":{"issueCount":0}}}\n' "$login"
"#);
        let request = |host, repo: &str| (Uuid::new_v4(), github_remote(host, repo));
        let mut repos = vec![
            request("github.com", "primeiro"),
            request("codigo.empresa.test", "interno"),
            request("github.intruso.test", "intruso"),
            request("github.com/nao-e-host", "invalido"),
            request("sem-login.ghe.com", "diagnostico"),
            request("github.com", "fuga repo:outro/app"),
            (Uuid::new_v4(), Remote::parse("https://dev.azure.com/acme/projeto/_git/app").unwrap()),
        ];
        repos.extend((1..51).map(|n| request("github.com", &format!("repo-{n}"))));
        let statuses = integrations.github_status_with(&repos, || parse_github_hosts("codigo.empresa.test:\n")).await;
        assert_eq!(
            statuses.iter().map(|status| status.project_id).collect::<Vec<_>>(),
            repos.iter().filter(|(_, remote)| remote.provider() == Provider::Github).map(|(id, _)| *id).collect::<Vec<_>>(),
        );
        assert_eq!((statuses[0].open_prs, statuses[0].my_prs), (1, 0));
        assert_eq!((statuses[1].open_prs, statuses[1].my_prs), (1, 1));
        assert_eq!(
            statuses[2].error.as_deref(),
            Some("host do GitHub Enterprise ausente na configuração do gh: github.intruso.test"),
        );
        assert_eq!(statuses[3].error.as_deref(), Some("host do GitHub inválido"));
        assert_eq!(
            statuses[4].error.as_deref(),
            Some("Autenticação necessária no GitHub Enterprise. Execute gh auth login --hostname sem-login.ghe.com"),
        );
        assert_eq!(statuses[5].error.as_deref(), Some("dono ou nome do repositório do GitHub inválido"));
        assert_eq!(statuses.last().unwrap().open_prs, 1);

        let log = std::fs::read_to_string(dir.join("gh.log")).unwrap();
        let aliases = |host: &str| {
            log.split('|').filter_map(|part| {
                let (received_host, query) = part.split_once('\n')?;
                (received_host == host).then(|| query.lines().filter(|line| line.contains(": repository(")).count())
            }).collect::<Vec<_>>()
        };
        assert_eq!(aliases("github.com"), [50, 1]);
        assert_eq!(aliases("codigo.empresa.test"), [1]);
        assert_eq!(aliases("sem-login.ghe.com"), [1]);
        assert!(!log.contains("intruso"));
        assert!(!log.contains("invalido"));
        assert!(!log.contains("fuga"));
        assert!(log.contains(r#"r49: repository(owner: "dono", name: "repo-49")"#));
        assert!(log.contains(r#"r0: repository(owner: "dono", name: "repo-50")"#));
        assert_eq!(log.matches(": search(type: ISSUE, first: 1, query:").count(), 53 * 3);
        assert!(log.contains(r#"r49_mine: search(type: ISSUE, first: 1, query: "repo:dono/repo-49 is:pr is:open author:@me") { issueCount }"#));
        assert!(log.contains(r#"r49_failing: search(type: ISSUE, first: 1, query: "repo:dono/repo-49 is:pr is:open author:@me status:failure") { issueCount }"#));
        assert!(log.contains(r#"r49_review: search(type: ISSUE, first: 1, query: "repo:dono/repo-49 is:pr is:open review-requested:@me") { issueCount }"#));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn preserva_aliases_ok_quando_gh_sai_com_erro_graphql() {
        let (dir, integrations) = github_for_test(r#"
case "$6" in
    *sem-json*) echo "gh: falha de conexão" >&2; exit 1 ;;
esac
cat <<'EOF'
{"data":{
  "viewer":{"login":"ana"},
  "r0":{"nameWithOwner":"Dono/Primeiro","url":"https://github.com/Dono/Primeiro","issues":{"totalCount":4},"pullRequests":{"totalCount":0}},
  "r1":null,
  "r2":{"nameWithOwner":"Dono/Ultimo","pullRequests":{"totalCount":45,"nodes":[{"author":{"login":"ana"}}]},"issues":{"totalCount":0}},
  "r2_mine":{"issueCount":8},
  "r2_failing":{"issueCount":3},
  "r2_review":{"issueCount":12},
  "r3":{"nameWithOwner":"Dono/Parcial","pushedAt":"2020-01-02T00:00:00Z","issues":null,"pullRequests":{"totalCount":1,"nodes":[{"reviewRequests":{"nodes":[{"requestedReviewer":{"login":"ana"}}]}}]}},
  "r3_review":null,
  "r4":{"nameWithOwner":"Dono/Novo","url":"https://github.com/Dono/Novo","issues":{"totalCount":5},"pullRequests":{
    "totalCount":35,"nodes":[
      {"author":{"login":"ana"},"commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"FAILURE"}}}]}},
      {"author":{"login":"bia"},"reviewRequests":{"nodes":[{"requestedReviewer":{"login":"ana"}}]}}
    ]
  }},
  "r4_mine":{"issueCount":12},
  "r4_failing":{"issueCount":4},
  "r4_review":{"issueCount":19}
},"errors":[
  {"path":["r1"],"message":"Could not resolve to a Repository"},
  {"path":["r3","issues"],"message":"Issues unavailable"},
  {"path":["r3_review"],"message":"Search unavailable"}
]}
EOF
echo "gh: Could not resolve to a Repository, Issues unavailable" >&2
exit 1
"#);
        let repos = ["primeiro", "inacessivel", "ultimo", "parcial", "antigo"]
            .map(|repo| (Uuid::new_v4(), github_remote("github.com", repo)));
        let statuses = integrations.github_status(&repos).await;
        assert_eq!((statuses[0].repo.as_str(), statuses[0].open_issues), ("Dono/Primeiro", 4));
        assert_eq!(statuses[0].error, None);
        assert_eq!(statuses[1].repo, "dono/inacessivel");
        assert_eq!(statuses[1].url, "https://github.com/dono/inacessivel");
        assert_eq!(statuses[1].error.as_deref(), Some("Could not resolve to a Repository"));
        assert_eq!((statuses[2].repo.as_str(), statuses[2].open_prs), ("Dono/Ultimo", 45));
        assert_eq!((statuses[2].my_prs, statuses[2].my_prs_failing, statuses[2].review_requested), (8, 3, 12));
        assert_eq!(statuses[2].error, None);
        assert_eq!(statuses[3].pushed_at.as_deref(), Some("2020-01-02T00:00:00Z"));
        assert_eq!(statuses[3].review_requested, 1);
        assert_eq!(
            statuses[3].error.as_deref(),
            Some("Issues unavailable. dados parciais do GitHub: pedidos de revisão, total de issues"),
        );
        let renamed = &statuses[4];
        assert_eq!(renamed.project_id, repos[4].0);
        assert_eq!(renamed.repo, "Dono/Novo");
        assert_eq!(renamed.url, "https://github.com/Dono/Novo");
        assert_eq!((renamed.open_prs, renamed.open_issues), (35, 5));
        assert_eq!((renamed.my_prs, renamed.my_prs_failing, renamed.review_requested), (1, 1, 1));
        assert_eq!(
            renamed.error.as_deref(),
            Some("dados parciais do GitHub após mudança no nome do repositório: PRs próprios, PRs próprios com falha, pedidos de revisão"),
        );

        let repos = ["sem-json", "outro"].map(|repo| (Uuid::new_v4(), github_remote("github.com", repo)));
        let statuses = integrations.github_status(&repos).await;
        assert!(statuses.iter().all(|status| status.error.as_deref() == Some("gh: falha de conexão")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lugar_dos_itens_pelo_endereco() {
        let home = |provider: &str, url: &str| item_home(&provider.parse().unwrap(), url);
        let acme = Some(vec!["https://dev.azure.com/acme/".to_owned(), "https://acme.visualstudio.com/".to_owned()]);
        assert_eq!(home("azure_devops", "https://dev.azure.com/Acme/Meu%20Projeto/_boards/board/t/T"), acme);
        assert_eq!(home("azure_devops", "https://acme.visualstudio.com/P/_workitems/edit/1"), acme);
        assert_eq!(home("github", "https://github.com/Dono/App/issues/12?x=1").unwrap(), ["https://github.com/dono/app/"]);
        for (provider, url) in [
            ("azure_devops", "https://dev.azure.com/"), ("azure_devops", "https://outro.com/acme/x"), ("github", "https://github.com/dono"),
            ("github", "http://github.com/dono/app"), ("jira", "https://empresa.atlassian.net/browse/A-1"), ("github", ""),
        ] {
            assert_eq!(home(provider, url), None, "{url}");
        }
    }

    #[test]
    fn le_issues_do_gh() {
        let list = json!([{
            "number": 12, "title": "Login quebra", "url": "https://github.com/dono/app/issues/12",
            "state": "OPEN", "labels": [{"name": "bug"}], "assignees": [{"login": "ana"}],
            "updatedAt": "2026-11-20T10:00:00Z"
        }]);
        let items = parse_gh_list(&list).unwrap();
        assert_eq!(items[0].id, "12");
        assert_eq!(items[0].state.as_deref(), Some("open"));
        assert_eq!(items[0].labels, ["bug"]);
        assert_eq!(items[0].assignees, ["ana"]);
        assert_eq!(items[0].body, None);
    }

    #[test]
    fn le_work_items_do_az_com_descricao_em_html() {
        let item = json!({
            "id": 345,
            "fields": {
                "System.Title": "Erro no checkout",
                "System.WorkItemType": "Bug",
                "System.State": "Active",
                "System.TeamProject": "Meu Projeto",
                "System.Tags": "pagamento; urgente",
                "System.AssignedTo": {"displayName": "Ana Souza", "uniqueName": "ana@acme.com"},
                "System.Description": "<div>O total <b>dobra</b> &amp; some.</div><ul><li>um</li><li>dois</li></ul>",
                "Microsoft.VSTS.TCM.ReproSteps": "<p>Abrir o carrinho<br>Pagar</p>"
            }
        });
        let parsed = parse_ado_item(&item, "https://dev.azure.com/acme", "Outro").unwrap();
        assert_eq!(parsed.id, "345");
        assert_eq!(parsed.kind.as_deref(), Some("Bug"));
        assert_eq!(parsed.url, "https://dev.azure.com/acme/Meu%20Projeto/_workitems/edit/345");
        assert_eq!(parsed.labels, ["pagamento", "urgente"]);
        assert_eq!(parsed.assignees, ["Ana Souza"]);
        assert_eq!(
            parsed.body.as_deref(),
            Some("O total **dobra** & some.\n\n- um\n- dois\n\n## Passos para reproduzir\n\nAbrir o carrinho  \nPagar")
        );
        let legacy = json!({"id": 1, "fields": {"System.Title": "x", "System.AssignedTo": "Ana <ana@acme.com>"}});
        assert_eq!(parse_ado_item(&legacy, "https://dev.azure.com/acme", "P").unwrap().assignees, ["Ana"]);
        assert!(parse_ado_list(&Value::Null, "o", "p").unwrap().is_empty());
    }

    #[test]
    fn le_pai_filhos_e_comentarios_do_work_item() {
        let item = json!({
            "id": 345,
            "fields": {"System.Title": "x"},
            "relations": [
                {"rel": "System.LinkTypes.Hierarchy-Reverse", "url": "https://dev.azure.com/acme/abc/_apis/wit/workItems/10"},
                {"rel": "System.LinkTypes.Hierarchy-Forward", "url": "https://dev.azure.com/acme/abc/_apis/wit/workItems/401"},
                {"rel": "ArtifactLink", "url": "vstfs:///Git/Ref/abc"},
                {"rel": "System.LinkTypes.Related", "url": "https://dev.azure.com/acme/abc/_apis/wit/workItems/7"},
                {"rel": "System.LinkTypes.Hierarchy-Forward", "url": "https://dev.azure.com/acme/abc/_apis/wit/workItems/402"}
            ]
        });
        let relations = parse_ado_relations(&item, "https://dev.azure.com/acme");
        assert_eq!((relations.parent, &relations.children[..], &relations.related[..]), (Some(10), &[401, 402][..], &[7][..]));
        assert_eq!(parse_ado_relations(&json!({"id": 1}), ""), AdoRelations::default());

        // A API devolve do mais novo ao mais antigo; o item guarda na ordem de leitura.
        let comments = parse_ado_comments(&json!({
            "totalCount": 3,
            "comments": [
                {"text": "<p>Pronto para <b>QA</b></p>", "createdBy": {"displayName": "Bia"}, "createdDate": "2026-11-21T10:00:00Z"},
                {"text": "apagado", "isDeleted": true, "createdBy": {"displayName": "Ana"}},
                {"text": "<div>Faltou o &lt;total&gt;</div>", "createdBy": {"displayName": "Ana"}, "createdDate": "2026-11-20T10:00:00Z"}
            ]
        }));
        assert_eq!(
            comments.iter().map(|c| (c.author.as_deref(), c.body.as_str())).collect::<Vec<_>>(),
            vec![(Some("Ana"), "Faltou o \\<total\\>"), (Some("Bia"), "Pronto para **QA**")]
        );
        assert!(parse_ado_comments(&Value::Null).is_empty());
    }

    #[test]
    fn pull_request_do_azure_repos_abre_e_o_do_github_so_tem_numero() {
        let org = "https://dev.azure.com/acme/";
        let (project, repo) = ("11111111-2222-4333-8444-555555555555", "66666666-7777-4888-9999-aaaaaaaaaaaa");
        let link = |url: String| json!({"rel": "ArtifactLink", "url": url});
        let github = format!("vstfs:///GitHub/PullRequest/{repo}%2f14");
        let item = json!({"relations": [
            link(format!("vstfs:///Git/PullRequestId/{project}%2F{repo}%2F52")),
            link(github.clone()), link(github),
            link(format!("vstfs:///GitHub/Commit/{repo}%2f04f3c2a4")),
            link(format!("vstfs:///Git/PullRequestId/..%2F{repo}%2F52")),
            link("vstfs:///Git/PullRequestId/x".into()),
        ]});
        assert_eq!(parse_ado_relations(&item, org).pulls, [
            WorkItemPull { number: 52, url: Some(format!("https://dev.azure.com/acme/{project}/_git/{repo}/pullrequest/52")) },
            WorkItemPull { number: 14, url: None },
        ]);
    }

    #[test]
    fn le_prioridade_bloqueio_prazo_e_iteracao() {
        let parse = |fields: Value| parse_ado_item(&json!({"id": 1, "fields": fields}), "o", "p").unwrap();
        let item = parse(json!({
            "Microsoft.VSTS.Common.Priority": 1, "Microsoft.VSTS.CMMI.Blocked": "Yes",
            "Microsoft.VSTS.Common.StateChangeDate": "2026-09-18T12:05:49.97Z",
            "Microsoft.VSTS.Scheduling.DueDate": "2026-09-30T03:00:00Z", "System.CommentCount": 9,
            "System.IterationPath": "Projeto\\Time\\SP0", "System.CreatedBy": {"displayName": "Ana"},
            "System.CreatedDate": "2026-08-21T15:39:53.113Z", "Custom.MotivoImpedimento": "Aguardando  outra equipe"
        }));
        assert_eq!((item.priority, item.blocked, item.comment_count), (Some(1), true, Some(9)));
        assert_eq!(item.blocked_reason.as_deref(), Some("Aguardando outra equipe"));
        assert_eq!(item.sprint.as_deref(), Some("Time / SP0"));
        assert_eq!((item.created_by.as_deref(), item.due_at.as_deref()), (Some("Ana"), Some("2026-09-30T03:00:00Z")));
        assert!(item.state_changed_at.is_some() && item.created_at.is_some());
        // Desbloqueado, o motivo antigo não vale; na raiz do projeto não há iteração.
        let free = parse(json!({"Custom.MotivoImpedimento": "antigo", "System.IterationPath": "Projeto"}));
        assert_eq!((free.blocked, free.blocked_reason, free.sprint, free.priority), (false, None, None, None));
        // A lista mantém o que o cartão mostra.
        let summary = item.summary();
        assert_eq!((summary.priority, summary.blocked, summary.blocked_reason), (Some(1), true, None));
        // Um item gravado antes dos campos novos continua abrindo.
        let old = json!({"provider": "github", "id": "1", "title": "x", "kind": null, "state": null, "url": "", "labels": [],
            "assignees": [], "updated_at": null, "body": null});
        assert!(!serde_json::from_value::<WorkItem>(old).unwrap().blocked);
    }

    #[tokio::test]
    async fn a_lista_traz_o_pai_e_refaz_a_consulta_sem_os_campos_que_a_organizacao_nao_tem() {
        let dir = std::env::temp_dir().join(format!("av-ado-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = av_fake_cli::program(&dir.join("az"));
        let fake = |refuse: bool| {
            let first = if refuse {
                r#"echo 'TF51005: The query references a field that does not exist.' >&2; exit 1"#
            } else {
                r#"echo '[{"id":1,"fields":{"System.Title":"a","System.Parent":9}},{"id":2,"fields":{"System.Title":"b"}}]'"#
            };
            let script = format!(
                "case \"$*\" in\n*CMMI.Blocked*) {first} ;;\n*'IN (9)'*) echo '[{{\"id\":9,\"fields\":{{\"System.Title\":\"Pai\"}}}}]' ;;\n*) echo '[{{\"id\":3,\"fields\":{{\"System.Title\":\"basico\"}}}}]' ;;\nesac"
            );
            av_fake_cli::sh(&dir.join("az"), &script);
        };
        let ado = AzureDevOps { scope: scope(None), program: program.clone() };
        fake(false);
        let items = ado.list(None).await.unwrap();
        let parents: Vec<_> = items.iter().map(|i| i.parent.as_ref().map(|p| p.title.as_str())).collect();
        assert_eq!(parents, [Some("Pai"), None]);
        fake(true);
        let items = ado.list(None).await.unwrap();
        assert_eq!((items.len(), items[0].title.as_str()), (1, "basico"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn comentarios_da_issue_ficam_nos_ultimos_e_cortados() {
        let long = "a".repeat(COMMENT_CHARS + 10);
        let mut all: Vec<Value> = (0..12)
            .map(|n| json!({"author": {"login": format!("u{n}")}, "body": format!("c{n}"), "createdAt": "2026-11-20T10:00:00Z"}))
            .collect();
        all.push(json!({"author": {"login": "longo"}, "body": long}));
        all.push(json!({"author": {"login": "vazio"}, "body": "  "}));
        let comments = parse_gh_comments(&json!({"comments": all}));
        assert_eq!(comments.len(), COMMENT_LIMIT - 1);
        assert_eq!(comments[0].author.as_deref(), Some("u4"));
        let last = comments.last().unwrap();
        assert_eq!(last.body.chars().count(), COMMENT_CHARS + 1);
        assert!(last.body.ends_with('…'));
    }

    fn scope(team: Option<&str>) -> AzureScope {
        AzureScope {
            organization: "https://dev.azure.com/acme".into(),
            project: "P'1".into(),
            team: team.map(str::to_owned),
            backlog: BacklogLevel::All,
            assigned_to_me: false,
            current_sprint: false,
        }
    }

    #[test]
    fn wiql_escapa_aspas_e_sem_time_olha_os_ultimos_meses() {
        let ado = AzureDevOps { scope: scope(None), program: PathBuf::new() };
        let wiql = ado.wiql(Some("it's"), None, false);
        assert!(!wiql.contains("CMMI.Blocked") && ado.wiql(None, None, true).contains("[Microsoft.VSTS.CMMI.Blocked] FROM"));
        assert!(wiql.contains("[System.TeamProject] = 'P''1'"));
        assert!(wiql.contains("CONTAINS 'it''s'"));
        assert!(wiql.contains("@Today - 180"));
        assert!(!wiql.contains("IN GROUP"));
    }

    #[test]
    fn wiql_do_board_do_time() {
        let mut board = scope(Some("EQUIPE"));
        board.project = "Projeto Exemplo".into();
        board.backlog = BacklogLevel::Requirements;
        board.assigned_to_me = true;
        board.current_sprint = true;
        let ado = AzureDevOps { scope: board, program: PathBuf::new() };
        let areas = parse_team_areas(&json!({
            "field": {"referenceName": "System.AreaPath"},
            "values": [
                {"value": "Projeto Exemplo\\EQUIPE", "includeChildren": true},
                {"value": "Projeto Exemplo\\Outra", "includeChildren": false}
            ]
        }))
        .unwrap();
        let wiql = ado.wiql(None, Some(&areas), true);
        assert!(wiql.contains(
            "([System.AreaPath] UNDER 'Projeto Exemplo\\EQUIPE' OR [System.AreaPath] = 'Projeto Exemplo\\Outra')"
        ));
        assert!(wiql.contains("[System.WorkItemType] IN GROUP 'Microsoft.RequirementCategory'"));
        assert!(wiql.contains("[System.AssignedTo] = @Me"));
        assert!(wiql.contains("@CurrentIteration('[Projeto Exemplo]\\EQUIPE')"));
        assert!(wiql.contains("[System.BoardColumn]"));
        assert!(wiql.contains("'Closed'") && !wiql.contains("'Resolved'"), "Resolved ainda está no board");
        assert!(!wiql.contains("@Today"));
        assert!(parse_team_areas(&json!({"values": []})).is_err());
    }

    #[test]
    fn colunas_do_board_na_ordem_e_com_tetos() {
        let columns = parse_ado_columns(&json!({"value": [
            {"name": "New"}, {"name": "Em teste"}, {"name": "New"}, {"name": " "}, {"name": 3}, {"name": "a\nb"},
            {"name": "x".repeat(COLUMN_CHARS + 1)}, {"name": "Closed"}
        ]}));
        assert_eq!(columns, ["New", "Em teste", "Closed"]);
        let many: Vec<Value> = (0..COLUMNS_LIMIT + 5).map(|n| json!({"name": n.to_string()})).collect();
        assert_eq!(parse_ado_columns(&json!({"value": many})).len(), COLUMNS_LIMIT);
        assert!(parse_ado_columns(&Value::Null).is_empty());
    }

    #[test]
    fn normaliza_a_organizacao() {
        let org = |v: &str| normalize_organization(v);
        assert_eq!(org("contoso").unwrap(), "https://dev.azure.com/contoso");
        assert_eq!(
            org("https://dev.azure.com/contoso/Projeto%20Exemplo/_boards").unwrap(),
            "https://dev.azure.com/contoso"
        );
        assert_eq!(org("https://acme.visualstudio.com/").unwrap(), "https://acme.visualstudio.com");
        assert_eq!(org("  ").unwrap(), "");
        assert!(org("http://dev.azure.com/acme").is_err());
        assert!(org("acme --flag").is_err());

        let mut settings = IntegrationSettings::default();
        settings.azure_devops.organization = "acme".into();
        assert!(settings.clone().normalized().is_err(), "sem projeto");
        settings.azure_devops.project = " P ".into();
        settings.azure_devops.current_sprint = true;
        assert!(settings.clone().normalized().is_err(), "sprint sem time");
        settings.azure_devops.team = "T".into();
        assert_eq!(settings.normalized().unwrap().azure_devops.project, "P");
    }

    #[test]
    fn fontes_pela_configuracao_e_pelo_remote() {
        let github = Remote::parse("git@github.com:dono/app.git").unwrap();
        let ado = Remote::parse("https://dev.azure.com/acme/Proj/_git/api").unwrap();
        let mut settings = IntegrationSettings::default();
        let providers = |remote: Option<&Remote>, s: &IntegrationSettings| {
            sources(remote, s).iter().map(Source::provider).collect::<Vec<_>>()
        };
        assert_eq!(providers(Some(&github), &settings), [Provider::Github]);
        assert_eq!(providers(Some(&ado), &settings), [Provider::AzureDevops]);
        assert!(providers(None, &settings).is_empty());

        // Com um board configurado, o Azure DevOps vale para todo projeto, junto do GitHub.
        settings.azure_devops.organization = "https://dev.azure.com/contoso".into();
        settings.azure_devops.project = "Projeto Exemplo".into();
        settings.azure_devops.team = "EQUIPE".into();
        assert_eq!(providers(Some(&github), &settings), [Provider::Github, Provider::AzureDevops]);
        let Source::Azure(scope) = &sources(None, &settings)[0] else { panic!("esperava Azure") };
        assert_eq!(scope.label(), "contoso/Projeto Exemplo/EQUIPE");
        assert_eq!(
            scope.web_url(),
            "https://dev.azure.com/contoso/Projeto%20Exemplo/_boards/board/t/EQUIPE"
        );

        settings.github.enabled = false;
        settings.azure_devops.enabled = false;
        assert!(providers(Some(&github), &settings).is_empty());
    }

    #[test]
    fn item_de_fonte_externa_so_com_campos_conhecidos_e_tetos() {
        let jira: ProviderId = "jira".parse().unwrap();
        let raw = json!({
            "provider": "github",
            "id": "PROJ-12",
            "title": "  Tela\u{1b}[31m branca  ",
            "kind": "Bug",
            "state": "To Do",
            "url": "http://intranet/PROJ-12",
            "labels": ["ui", 3, "x".repeat(500)],
            "assignees": "ana",
            "updated_at": "ontem",
            "body": format!("linha\u{7}\n{}", "y".repeat(untrusted::BODY_CHARS + 10)),
            "parent": { "id": "PROJ-1", "title": "Épico", "url": "https://jira.example/PROJ-1" },
            "children": [{ "id": "a b", "title": "inválido" }, { "id": "PROJ-13", "title": "Filho" }],
            "comments": [{ "author": "ana", "created_at": "2026-11-28T10:00:00-03:00", "body": "ok" }, { "body": 1 }],
            "script": "<script>",
        });
        let item = untrusted::item(&jira, &raw).unwrap();
        assert_eq!(item.provider, jira, "o provedor é o da fonte, não o do JSON");
        assert_eq!(item.title, "Tela [31m branca");
        assert_eq!(item.url, "", "url que não é https sai");
        assert_eq!(item.labels.len(), 2);
        assert_eq!(item.labels[1].chars().count(), untrusted::SHORT_CHARS);
        assert!(item.assignees.is_empty());
        assert_eq!(item.updated_at, None);
        let body = item.body.unwrap();
        assert!(body.starts_with("linha\n") && body.ends_with('…'));
        assert_eq!(item.parent.unwrap().url, "https://jira.example/PROJ-1");
        assert_eq!(item.children.len(), 1);
        assert_eq!(item.comments.len(), 1);
        assert_eq!(item.comments[0].created_at.as_deref(), Some("2026-11-28T13:00:00Z"));

        for bad in [json!({ "title": "sem id" }), json!({ "id": "a b", "title": "t" }), json!({ "id": "x" }), json!("x")] {
            assert!(untrusted::item(&jira, &bad).is_err(), "{bad}");
        }
        let many: Vec<Value> = (0..LIST_LIMIT + 5).map(|i| json!({ "id": format!("K-{i}"), "title": "t", "body": "b" })).collect();
        let mut list = vec![json!({ "id": 1 })];
        list.extend(many);
        let (items, warnings) = untrusted::items(&jira, &Value::Array(list)).unwrap();
        assert_eq!(items.len(), LIST_LIMIT);
        assert!(items.iter().all(|i| i.body.is_none()), "a lista vem sem descrição");
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(untrusted::items(&jira, &json!({})).is_err());

        let states = untrusted::states(&json!([{ "id": "done", "label": "Feito", "current": true }, { "label": "sem id" }, { "id": "todo" }])).unwrap();
        assert_eq!(states.len(), 2);
        assert_eq!((states[1].id.as_str(), states[1].label.as_str(), states[1].current), ("todo", "todo", false));
    }

    #[test]
    fn ids_dos_itens_por_fonte() {
        assert_eq!(numeric_item_id(" #12 ").as_deref(), Some("12"));
        assert_eq!(numeric_item_id("PROJ-1"), None);
        assert_eq!(text_item_id(" PROJ-1 ").as_deref(), Some("PROJ-1"));
        assert_eq!(text_item_id("org/repo#3").as_deref(), Some("org/repo#3"));
        assert_eq!(text_item_id("a b"), None);
        assert_eq!(text_item_id(&"x".repeat(129)), None);
        assert!(valid_provider_id("azure_devops") && valid_provider_id("meu-plugin"));
        assert!(!valid_provider_id("x") && !valid_provider_id("Jira") && !valid_provider_id(&"a".repeat(33)));
    }

    #[test]
    fn campo_e_comentario_em_markdown_nao_sao_convertidos() {
        let item = json!({
            "id": 1,
            "multilineFieldsFormat": {"System.Description": "markdown", "Microsoft.VSTS.TCM.ReproSteps": "html"},
            "fields": {"System.Title": "x", "System.Description": "# Olá\n\n- a < b", "Microsoft.VSTS.TCM.ReproSteps": "<p># a</p>"}
        });
        assert_eq!(
            parse_ado_item(&item, "https://dev.azure.com/acme", "P").unwrap().body.as_deref(),
            Some("# Olá\n\n- a < b\n\n## Passos para reproduzir\n\n\\# a")
        );
        let comments = parse_ado_comments(&json!({"comments": [{"text": "**ok** <b>", "format": "markdown"}, {"text": "<b>ok</b>", "format": "html"}]}));
        assert_eq!(comments.iter().map(|c| c.body.as_str()).collect::<Vec<_>>(), ["**ok**", "**ok** <b>"]);
        // Comentário em Markdown com menção: o texto guarda o id da pessoa, o `renderedText` traz o nome.
        let comments = parse_ado_comments(&json!({"comments": [{
            "text": "@<5748BE7C-E868-66CA-A4C9-4995C33CB53D>, favor seguir.",
            "format": "markdown",
            "renderedText": "<p><a href=\"\" data-vss-mention=\"version:2.0,5748BE7C\" class=\"mention-link \">@Maria Souza</a>, favor seguir.</p>\n",
        }]}));
        assert_eq!(comments[0].body, "@Maria Souza, favor seguir.");
    }

    const GUID: &str = "1ab2c3d4-0000-4000-8000-00000000000f";

    #[test]
    fn anexo_so_da_organizacao_e_com_guid() {
        let org = "https://dev.azure.com/acme";
        let found = |project: Option<&str>| Some(AzureAttachment { project: project.map(str::to_owned), id: GUID.into() });
        for (url, expected) in [
            (format!("https://dev.azure.com/acme/_apis/wit/attachments/{GUID}?fileName=a.png"), found(None)),
            (format!("https://dev.azure.com/ACME/Meu%20Projeto/_apis/wit/attachments/{}", GUID.to_uppercase()), found(Some("Meu Projeto"))),
            (format!("https://acme.visualstudio.com/DefaultCollection/P/_apis/wit/attachments/{GUID}#x"), found(Some("P"))),
            (format!("https://dev.azure.com/outra/_apis/wit/attachments/{GUID}"), None),
            (format!("https://dev.azure.com.evil.example/acme/_apis/wit/attachments/{GUID}"), None),
            (format!("https://dev.azure.com@evil.example/acme/_apis/wit/attachments/{GUID}"), None),
            (format!("https://evil.example/dev.azure.com/acme/_apis/wit/attachments/{GUID}"), None),
            (format!("http://dev.azure.com/acme/_apis/wit/attachments/{GUID}"), None),
            (format!("https://dev.azure.com/acme/../outra/_apis/wit/attachments/{GUID}"), None),
            (format!("https://dev.azure.com/acme/%2e%2e/_apis/wit/attachments/{GUID}"), None),
            (format!("https://dev.azure.com/acme/a%2Fb/_apis/wit/attachments/{GUID}"), None),
            (format!("https://dev.azure.com/acme/_apis/wit/attachments/{GUID}/x"), None),
            ("https://dev.azure.com/acme/_apis/wit/attachments/1".into(), None),
            ("https://dev.azure.com/acme/_apis/wit/attachments/{1ab2c3d4000040008000-00000000f}".into(), None),
        ] {
            assert_eq!(AzureAttachment::parse(org, &url), expected, "{url}");
        }
        let text = format!("![a](https://dev.azure.com/acme/P/_apis/wit/attachments/{GUID}?fileName=é.png) https://x");
        assert_eq!(attachments_in(org, &text).collect::<Vec<_>>(), [found(Some("P")).unwrap()]);
    }

    #[test]
    fn le_os_arquivos_anexados() {
        let file = |url: &str, name: &str| json!({"rel": "AttachedFile", "url": url, "attributes": {"name": name, "resourceSize": 2048}});
        let ok = format!("https://dev.azure.com/acme/P/_apis/wit/attachments/{GUID}");
        let item = json!({"id": 1, "fields": {}, "relations": [
            file(&ok, "log de erro.txt"), file("https://evil.example/x", "x"), file(&ok, " "),
            {"rel": "Hyperlink", "url": "https://e.example"}
        ]});
        assert_eq!(
            parse_ado_item(&item, "https://dev.azure.com/acme", "P").unwrap().attachments,
            [WorkItemAttachment { name: "log de erro.txt".into(), size: Some(2048), url: format!("{ok}?fileName=log%20de%20erro.txt") }]
        );
    }

    /// `az` de mentira: um item com a imagem no corpo e o download do anexo feito por `download` (com `$out`).
    fn azure_for_test(download: &str) -> (PathBuf, Integrations, IntegrationSettings) {
        let dir = std::env::temp_dir().join(format!("av-az-image-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let body = format!(r#"<p><img src=\"https://dev.azure.com/acme/Loja%20Nova/_apis/wit/attachments/{GUID}?fileName=a.png\"></p>"#);
        let script = format!(
            r#"printf '%s\n' "$*" >> "$0.log"
case "$*" in
  *"--resource attachments"*)
    while [ "$1" != "--out-file" ]; do shift; done; out="$2"; {download} ;;
  *"--resource comments"*) echo '{{"comments":[]}}' ;;
  *) echo '{{"id":7,"fields":{{"System.Title":"x","System.Description":"{body}"}}}}' ;;
esac"#
        );
        let az = av_fake_cli::sh(&dir.join("az"), &script);
        let azure_devops = AzureSettings { organization: "https://dev.azure.com/acme".into(), project: "Loja".into(), ..AzureSettings::default() };
        let settings = IntegrationSettings { azure_devops, ..IntegrationSettings::default() };
        (dir, Integrations::with_binaries(HashMap::from([(Provider::AzureDevops, az)])), settings)
    }

    #[tokio::test]
    async fn imagem_do_item_pelo_az() {
        let (dir, integrations, settings) = azure_for_test(r#"printf '\211PNG\r\n\032\nresto' > "$out""#);
        let get = async |url: String| integrations.image(dir.clone(), Provider::AzureDevops, &settings, "7", &url).await;
        let url = format!("https://dev.azure.com/acme/Loja%20Nova/_apis/wit/attachments/{GUID}?fileName=a.png");
        let image = get(url.clone()).await.unwrap();
        assert_eq!((image.mime, image.bytes.as_slice()), ("image/png", &b"\x89PNG\r\n\x1a\nresto"[..]));
        get(url).await.unwrap();
        // Fora do item, de outra organização ou sem GUID: nem chama o az.
        let other = GUID.replace("1ab2", "9ab2");
        for url in [
            format!("https://dev.azure.com/acme/_apis/wit/attachments/{other}"),
            format!("https://dev.azure.com/outra/_apis/wit/attachments/{GUID}"),
            "https://e.example/a.png".into(),
            "a".repeat(IMAGE_URL_CHARS + 1),
        ] {
            assert!(matches!(get(url).await, Err(IntegrationError::Invalid(_))));
        }
        let log = std::fs::read_to_string(dir.join("az.log")).unwrap();
        let downloads: Vec<&str> = log.lines().filter(|l| l.contains("--resource attachments")).collect();
        assert_eq!(downloads.len(), 2, "{log}");
        assert!(downloads[0].contains(&format!("--route-parameters project=Loja Nova id={GUID} --http-method GET")), "{log}");
        // O texto do item foi lido uma vez só, e a pasta temporária sumiu.
        assert_eq!(log.lines().filter(|l| l.contains("work-item show")).count(), 1, "{log}");
        let out = downloads[0].split("--out-file ").nth(1).unwrap().split(' ').next().unwrap();
        assert!(!Path::new(out).parent().unwrap().exists(), "{out}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn imagem_recusada_pelo_tipo_tamanho_ou_falha_do_az() {
        for (script, message) in [
            (r#"echo '<svg onload="x">' > "$out""#, "não é uma imagem"),
            // Mesmo um SVG bem formado: o anexo é de terceiros.
            (r#"echo '<svg xmlns="http://www.w3.org/2000/svg"><script>x</script></svg>' > "$out""#, "não é uma imagem"),
            (r#"head -c 11000000 /dev/zero > "$out""#, "passa de 10 MB"),
            (r#"head -c 11000000 /dev/zero > "$out"; sleep 20"#, "passa de 10 MB"),
            (r#"echo 'ERROR: sem acesso' >&2; exit 1"#, "sem acesso"),
            (":", "veio vazia"),
            (r#"ln -s /etc/hostname "$out""#, "não é um arquivo"),
        ]
        .into_iter()
        // No Windows, o `ln -s` do `sh` do Git copia em vez de criar link (e lá não há `/etc/hostname`).
        .filter(|(script, _)| cfg!(unix) || !script.starts_with("ln -s"))
        {
            let (dir, integrations, settings) = azure_for_test(script);
            let url = format!("https://dev.azure.com/acme/_apis/wit/attachments/{GUID}");
            let start = std::time::Instant::now();
            let error = integrations.image(dir.clone(), Provider::AzureDevops, &settings, "7", &url).await.unwrap_err();
            assert!(error.to_string().contains(message), "{script}: {error}");
            assert!(start.elapsed() < Duration::from_secs(15));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
