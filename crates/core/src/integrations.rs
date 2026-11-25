//! Integrações embutidas com serviços onde o trabalho é planejado (GitHub, Azure DevOps).
//!
//! Cada serviço implementa [`Integration`] usando a CLI oficial (`gh`, `az` com a extensão
//! `azure-devops`), que já tem o login do usuário: o daemon não guarda token nenhum. A
//! integração de um projeto é descoberta pelo remote do git (`github.com`, `dev.azure.com`).
//!
//! Por ora elas só leem: listam issues/work items abertos e trazem um item com a descrição,
//! para delegar uma tarefa a partir dele.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::time::Duration;

use git2::Repository;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;

use crate::cache::TtlCache;

/// Serviço de onde vêm os itens de trabalho.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "IntegrationProvider")]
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
            Remote::Github { host, owner, repo } => format!("https://{host}/{owner}/{repo}"),
            Remote::AzureDevops { organization, project, .. } => {
                format!("{}/{}/_workitems", organization.trim_end_matches('/'), encode_segment(project))
            }
        }
    }

    /// Reconhece remotes do GitHub e do Azure DevOps (HTTPS ou SSH).
    pub fn parse(url: &str) -> Option<Remote> {
        let url = url.trim();
        // SSH no formato scp: `git@host:caminho`.
        let (host, path) = if let Some(rest) = url.strip_prefix("git@") {
            rest.split_once(':')?
        } else {
            let rest = url.split_once("://")?.1;
            let (authority, path) = rest.split_once('/')?;
            // Tira usuário (`org@dev.azure.com`) e porta.
            let host = authority.rsplit('@').next()?;
            (host.split(':').next()?, path)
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
        if host == "github.com" || host.starts_with("github.") {
            let [owner, repo] = parts[..] else { return None };
            return Some(Remote::Github { host, owner: owner.to_owned(), repo: strip_git(repo) });
        }
        None
    }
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
    let mut names: Vec<&str> = names.iter().flatten().collect();
    names.sort_by_key(|name| match *name {
        "origin" => 0,
        "upstream" => 1,
        _ => 2,
    });
    Ok(names
        .into_iter()
        .filter_map(|name| repo.find_remote(name).ok())
        .find_map(|remote| remote.url().and_then(Remote::parse)))
}

/// Issue do GitHub ou work item do Azure DevOps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItem {
    pub provider: Provider,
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
    /// Descrição em texto. Só vem ao buscar um item; a lista não traz.
    pub body: Option<String>,
}

/// Uma fonte de itens disponível para um projeto, para a UI.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct IntegrationInfo {
    pub provider: Provider,
    /// `dono/repo` ou `org/projeto/time`.
    pub label: String,
    /// Repositório ou board no navegador.
    pub url: String,
    pub binary: String,
    /// A CLI foi encontrada no PATH do daemon.
    pub available: bool,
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
    /// Caminho encontrado; `None`: não está instalada.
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
    NotConfigured(&'static str),
    #[error("`{0}` não foi encontrado no PATH do daemon (ou defina {1})")]
    Missing(&'static str, &'static str),
    #[error("item não encontrado: {0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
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
type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

/// Um serviço de itens de trabalho. As implementações chamam a CLI do serviço.
pub trait Integration: Send + Sync {
    /// Identifica o recorte consultado, para guardar as listas.
    fn key(&self) -> String;
    /// Itens abertos, mais recentes primeiro. `query` filtra pelo título; um número busca o item.
    fn list<'a>(&'a self, query: Option<&'a str>) -> BoxFuture<'a, Vec<WorkItem>>;
    /// O item com a descrição.
    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, WorkItem>;
    /// Comenta no item (o resultado de uma tarefa, por exemplo).
    fn comment<'a>(&'a self, id: &'a str, body: &'a str) -> BoxFuture<'a, ()>;
}

/// Quantos itens a lista devolve.
pub const LIST_LIMIT: usize = 50;
const TIMEOUT: Duration = Duration::from_secs(30);

fn for_source(source: Source, program: PathBuf) -> Box<dyn Integration> {
    match source {
        Source::Github { remote, assigned_to_me } => Box::new(GitHub { remote, assigned_to_me, program }),
        Source::Azure(scope) => Box::new(AzureDevOps { scope, program }),
    }
}

/// Integrações dos projetos, com as listas guardadas por um minuto.
pub struct Integrations {
    binaries: HashMap<Provider, PathBuf>,
    lists: TtlCache<(String, String), Vec<WorkItem>>,
}

impl Default for Integrations {
    fn default() -> Self {
        Self::with_binaries(HashMap::new())
    }
}

impl Integrations {
    /// `binaries` troca o executável de um serviço (testes). Sem ele vale `AV_GH_BIN`/`AV_AZ_BIN` ou o PATH.
    pub fn with_binaries(binaries: HashMap<Provider, PathBuf>) -> Self {
        Self { binaries, lists: TtlCache::new(Duration::from_secs(60)) }
    }

    fn program(&self, provider: Provider) -> Option<PathBuf> {
        let configured = self
            .binaries
            .get(&provider)
            .cloned()
            .or_else(|| std::env::var_os(provider.env_var()).map(PathBuf::from));
        which::which(configured.unwrap_or_else(|| provider.binary().into())).ok()
    }

    fn require(&self, provider: Provider) -> Result<PathBuf> {
        self.program(provider)
            .ok_or(IntegrationError::Missing(provider.binary(), provider.env_var()))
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
        let mut check = ToolCheck {
            provider,
            binary: provider.binary().to_owned(),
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

    /// Fontes de itens do projeto em `path`, sem chamar as CLIs.
    pub async fn sources(&self, path: PathBuf, settings: &IntegrationSettings) -> Result<Vec<IntegrationInfo>> {
        let remote = detect_blocking(path).await?;
        Ok(sources(remote.as_ref(), settings)
            .into_iter()
            .map(|source| {
                let provider = source.provider();
                let (label, url) = match &source {
                    Source::Github { remote, .. } => (remote.label(), remote.web_url()),
                    Source::Azure(scope) => (scope.label(), scope.web_url()),
                };
                IntegrationInfo {
                    provider,
                    label,
                    url,
                    binary: provider.binary().to_owned(),
                    available: self.program(provider).is_some(),
                }
            })
            .collect())
    }

    async fn integration(
        &self,
        path: PathBuf,
        provider: Provider,
        settings: &IntegrationSettings,
    ) -> Result<Box<dyn Integration>> {
        let remote = detect_blocking(path).await?;
        let source = sources(remote.as_ref(), settings)
            .into_iter()
            .find(|s| s.provider() == provider)
            .ok_or(IntegrationError::NotConfigured(provider.label()))?;
        Ok(for_source(source, self.require(provider)?))
    }

    pub async fn list(
        &self,
        path: PathBuf,
        provider: Provider,
        settings: &IntegrationSettings,
        query: Option<&str>,
        refresh: bool,
    ) -> Result<Vec<WorkItem>> {
        let integration = self.integration(path, provider, settings).await?;
        let query = query.map(str::trim).filter(|q| !q.is_empty());
        let key = (integration.key(), query.unwrap_or_default().to_owned());
        self.lists.get(key, refresh, || integration.list(query)).await
    }

    pub async fn get(
        &self,
        path: PathBuf,
        provider: Provider,
        settings: &IntegrationSettings,
        id: &str,
    ) -> Result<WorkItem> {
        let id = id.trim().trim_start_matches('#');
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(IntegrationError::NotFound(id.to_owned()));
        }
        self.integration(path, provider, settings).await?.get(id).await
    }

    /// Comenta `body` no item `id`, pela mesma fonte que o projeto usa para listar.
    pub async fn comment(
        &self,
        path: PathBuf,
        provider: Provider,
        settings: &IntegrationSettings,
        id: &str,
        body: &str,
    ) -> Result<()> {
        let id = id.trim().trim_start_matches('#');
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(IntegrationError::NotFound(id.to_owned()));
        }
        if body.trim().is_empty() {
            return Err(IntegrationError::Invalid("o comentário está vazio".into()));
        }
        self.integration(path, provider, settings).await?.comment(id, body).await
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

async fn detect_blocking(path: PathBuf) -> Result<Option<Remote>> {
    tokio::task::spawn_blocking(move || detect(&path))
        .await
        .map_err(|e| IntegrationError::Other(e.to_string()))?
        .map_err(IntegrationError::from)
}

/// Roda a CLI sem perguntas interativas nem cor e devolve o stdout.
async fn run(program: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut command = Command::new(program);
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
    let output = tokio::time::timeout(TIMEOUT, command.output())
        .await
        .map_err(|_| IntegrationError::Cli(format!("{} não respondeu em {}s", program.display(), TIMEOUT.as_secs())))?
        .map_err(|e| IntegrationError::Other(format!("falha ao executar {}: {e}", program.display())))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let message: String = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("WARNING"))
        .collect::<Vec<_>>()
        .join(" ");
    let message = if message.is_empty() { format!("terminou com {}", output.status) } else { message };
    Err(IntegrationError::Cli(message.chars().take(500).collect()))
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

struct GitHub {
    remote: Remote,
    assigned_to_me: bool,
    program: PathBuf,
}

const GH_FIELDS: &str = "number,title,url,state,labels,assignees,updatedAt";

impl GitHub {
    fn repo(&self) -> String {
        match &self.remote {
            Remote::Github { host, owner, repo } if host == "github.com" => format!("{owner}/{repo}"),
            Remote::Github { host, owner, repo } => format!("{host}/{owner}/{repo}"),
            Remote::AzureDevops { .. } => unreachable!("GitHub com remote do Azure DevOps"),
        }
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
                    Ok(item) => Ok(vec![WorkItem { body: None, ..item }]),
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
            if let Some(q) = query {
                args.extend(["--search", q]);
            }
            parse_gh_list(&json(&run(&self.program, &args).await?)?)
        })
    }

    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, WorkItem> {
        Box::pin(async move {
            let repo = self.repo();
            let fields = format!("{GH_FIELDS},body");
            let args = ["issue", "view", id, "--repo", &repo, "--json", &fields];
            match run(&self.program, &args).await {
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
            run(&self.program, &["issue", "comment", id, "--repo", &repo, "--body", body]).await?;
            Ok(())
        })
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
        provider: Provider::Github,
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
    })
}

// ------------------------------------------------------------- Azure DevOps

struct AzureDevOps {
    scope: AzureScope,
    program: PathBuf,
}

/// Estados que contam como encerrados nos processos padrão (Agile, Scrum, CMMI, Basic).
const ADO_CLOSED: &str = "'Closed', 'Done', 'Removed', 'Resolved', 'Completed', 'Cut'";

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
    fn wiql(&self, query: Option<&str>, areas: Option<&TeamAreas>) -> String {
        let scope = &self.scope;
        let mut wiql = format!(
            "SELECT [System.Id], [System.Title], [System.State], [System.WorkItemType], [System.AssignedTo], \
             [System.ChangedDate], [System.Tags], [System.BoardColumn] FROM workitems \
             WHERE [System.TeamProject] = '{}' AND [System.State] NOT IN ({ADO_CLOSED})",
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
                    Ok(item) => Ok(vec![WorkItem { body: None, ..item }]),
                    Err(IntegrationError::NotFound(_)) => Ok(Vec::new()),
                    Err(e) => Err(e),
                };
            }
            let scope = &self.scope;
            let areas = match &scope.team {
                Some(team) => Some(self.team_areas(team).await?),
                None => None,
            };
            let wiql = self.wiql(query, areas.as_ref());
            let args = [
                "boards", "query", "--org", &scope.organization, "--project", &scope.project, "--wiql", &wiql, "-o",
                "json",
            ];
            let mut items =
                parse_ado_list(&json(&run(&self.program, &args).await?)?, &scope.organization, &scope.project)?;
            items.truncate(LIST_LIMIT);
            Ok(items)
        })
    }

    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, WorkItem> {
        Box::pin(async move {
            let scope = &self.scope;
            let args = ["boards", "work-item", "show", "--id", id, "--org", &scope.organization, "-o", "json"];
            match run(&self.program, &args).await {
                Err(IntegrationError::Cli(m)) if m.contains("does not exist") || m.contains("TF401232") => {
                    Err(IntegrationError::NotFound(id.to_owned()))
                }
                result => parse_ado_item(&json(&result?)?, &scope.organization, &scope.project),
            }
        })
    }

    fn comment<'a>(&'a self, id: &'a str, body: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            // A discussão do Azure DevOps é HTML: quebras de linha viram <br>.
            let html = html_escape(body).replace('\n', "<br>");
            let scope = &self.scope;
            let args = ["boards", "work-item", "update", "--id", id, "--discussion", &html, "--org", &scope.organization, "-o", "none"];
            run(&self.program, &args).await?;
            Ok(())
        })
    }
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
    // `AssignedTo` é um objeto de identidade nas APIs novas e `Nome <email>` nas antigas.
    let assigned = match &fields["System.AssignedTo"] {
        Value::Object(o) => o.get("displayName").and_then(Value::as_str).map(str::to_owned),
        Value::String(s) => Some(s.split(" <").next().unwrap_or(s).to_owned()),
        _ => None,
    };
    let sections: Vec<String> = [
        ("System.Description", None),
        ("Microsoft.VSTS.TCM.ReproSteps", Some("Passos para reproduzir")),
        ("Microsoft.VSTS.Common.AcceptanceCriteria", Some("Critérios de aceite")),
    ]
    .into_iter()
    .filter_map(|(key, heading)| {
        let body = html_to_text(&text(key)?);
        (!body.is_empty()).then(|| match heading {
            Some(h) => format!("## {h}\n\n{body}"),
            None => body,
        })
    })
    .collect();
    let item_project = text("System.TeamProject").unwrap_or_else(|| project.to_owned());
    Ok(WorkItem {
        provider: Provider::AzureDevops,
        id: id.to_string(),
        title: text("System.Title").unwrap_or_default(),
        kind: text("System.WorkItemType"),
        state: text("System.State"),
        url: format!("{}/{}/_workitems/edit/{id}", org.trim_end_matches('/'), encode_segment(&item_project)),
        labels: text("System.Tags")
            .map(|tags| tags.split(';').map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default(),
        assignees: assigned.into_iter().collect(),
        updated_at: text("System.ChangedDate"),
        column: text("System.BoardColumn"),
        body: (!sections.is_empty()).then(|| sections.join("\n\n")),
    })
}

/// Texto legível de um campo HTML do Azure DevOps: quebras nos blocos, `- ` nos itens de lista,
/// sem tags e com as entidades comuns decodificadas.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let tag = rest[start + 1..start + end].trim().to_ascii_lowercase();
        let name = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        match name {
            "br" => out.push('\n'),
            "li" if !tag.starts_with('/') => out.push_str("\n- "),
            "p" | "div" | "ul" | "ol" | "tr" | "h1" | "h2" | "h3" | "h4" | "pre" | "blockquote" => out.push('\n'),
            _ => {}
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    let decoded = decode_entities(&out);
    // Uma linha em branco no máximo, sem espaços sobrando nas pontas.
    let mut text = String::new();
    let mut blank = 0;
    for line in decoded.lines().map(str::trim_end) {
        if line.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !text.is_empty() {
            text.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        text.push_str(line);
    }
    text.trim().to_owned()
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let entity = tail.find(';').filter(|&end| end <= 10).map(|end| &tail[1..end]);
        let decoded = entity.and_then(|e| match e {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => e
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| e.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        });
        match (entity, decoded) {
            (Some(e), Some(c)) => {
                out.push(c);
                rest = &tail[e.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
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
            Some("O total dobra & some.\n\n- um\n- dois\n\n## Passos para reproduzir\n\nAbrir o carrinho\nPagar")
        );
        let legacy = json!({"id": 1, "fields": {"System.Title": "x", "System.AssignedTo": "Ana <ana@acme.com>"}});
        assert_eq!(parse_ado_item(&legacy, "https://dev.azure.com/acme", "P").unwrap().assignees, ["Ana"]);
        assert!(parse_ado_list(&Value::Null, "o", "p").unwrap().is_empty());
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
        let wiql = ado.wiql(Some("it's"), None);
        assert!(wiql.contains("[System.TeamProject] = 'P''1'"));
        assert!(wiql.contains("CONTAINS 'it''s'"));
        assert!(wiql.contains("@Today - 180"));
        assert!(!wiql.contains("IN GROUP"));
    }

    #[test]
    fn wiql_do_board_do_time() {
        let mut board = scope(Some("PTFCTZ"));
        board.project = "Pesquisa e Arquitetura".into();
        board.backlog = BacklogLevel::Requirements;
        board.assigned_to_me = true;
        board.current_sprint = true;
        let ado = AzureDevOps { scope: board, program: PathBuf::new() };
        let areas = parse_team_areas(&json!({
            "field": {"referenceName": "System.AreaPath"},
            "values": [
                {"value": "Pesquisa e Arquitetura\\PTFCTZ", "includeChildren": true},
                {"value": "Pesquisa e Arquitetura\\Outra", "includeChildren": false}
            ]
        }))
        .unwrap();
        let wiql = ado.wiql(None, Some(&areas));
        assert!(wiql.contains(
            "([System.AreaPath] UNDER 'Pesquisa e Arquitetura\\PTFCTZ' OR [System.AreaPath] = 'Pesquisa e Arquitetura\\Outra')"
        ));
        assert!(wiql.contains("[System.WorkItemType] IN GROUP 'Microsoft.RequirementCategory'"));
        assert!(wiql.contains("[System.AssignedTo] = @Me"));
        assert!(wiql.contains("@CurrentIteration('[Pesquisa e Arquitetura]\\PTFCTZ')"));
        assert!(wiql.contains("[System.BoardColumn]"));
        assert!(!wiql.contains("@Today"));
        assert!(parse_team_areas(&json!({"values": []})).is_err());
    }

    #[test]
    fn normaliza_a_organizacao() {
        let org = |v: &str| normalize_organization(v);
        assert_eq!(org("senior-sistemas").unwrap(), "https://dev.azure.com/senior-sistemas");
        assert_eq!(
            org("https://dev.azure.com/senior-sistemas/Pesquisa%20e%20Arquitetura/_boards").unwrap(),
            "https://dev.azure.com/senior-sistemas"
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
        settings.azure_devops.organization = "https://dev.azure.com/senior-sistemas".into();
        settings.azure_devops.project = "Pesquisa e Arquitetura".into();
        settings.azure_devops.team = "PTFCTZ".into();
        assert_eq!(providers(Some(&github), &settings), [Provider::Github, Provider::AzureDevops]);
        let Source::Azure(scope) = &sources(None, &settings)[0] else { panic!("esperava Azure") };
        assert_eq!(scope.label(), "senior-sistemas/Pesquisa e Arquitetura/PTFCTZ");
        assert_eq!(
            scope.web_url(),
            "https://dev.azure.com/senior-sistemas/Pesquisa%20e%20Arquitetura/_boards/board/t/PTFCTZ"
        );

        settings.github.enabled = false;
        settings.azure_devops.enabled = false;
        assert!(providers(Some(&github), &settings).is_empty());
    }

    #[test]
    fn html_vira_texto() {
        assert_eq!(html_to_text("a&nbsp;b &lt;tag&gt; &#233; &#x41; &foo"), "a b <tag> é A &foo");
        assert_eq!(html_to_text("<p>um</p><p></p><p>dois</p>"), "um\n\ndois");
        assert_eq!(html_to_text("sem tags"), "sem tags");
    }
}
