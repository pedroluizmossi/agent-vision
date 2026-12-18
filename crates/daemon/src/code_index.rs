//! Integração com o code-index, o índice de código e documentação que roda num servidor próprio
//! (outro projeto). A visão do projeto mostra o que o índice sabe do repositório: cartão, arquivos
//! centrais, documentação ligada, quem usa e vulnerabilidades.
//!
//! - **Login:** o mesmo do `code-index login`, com a regra da CLI dele. URL e token vêm de
//!   `CODE_INDEX_URL`/`CODE_INDEX_TOKEN` ou de `$XDG_CONFIG_HOME/code-index/credentials.toml`
//!   (`CODE_INDEX_CREDENTIALS` muda o caminho), e o token do arquivo só vale para a URL gravada com ele.
//!   O daemon não guarda token: a configuração (tabela `settings`, chave `code_index`) tem só o
//!   liga/desliga e uma URL opcional.
//! - **Rede:** só leitura (`search:read`). O token vai só no header `Authorization`, nunca em log,
//!   resposta ou URL.
//! - **Conteúdo não confiável:** resumos escritos por LLM e títulos da wiki são dado. O daemon repassa só
//!   campos conhecidos, com tamanho limitado e links só `http(s)`, e o app mostra tudo como texto.
//! - **Projeto → repo:** pelo remote do git (`integrations::detect`), comparado com a `source` (URL do
//!   git) de cada repo do índice; sem `source` reconhecível, pelo nome (`dono__repo` ou `repo`).
//! - Resposta com teto de [`MAX_RESPONSE_BYTES`] (generoso: a lista de repos de um índice grande cabe
//!   folgada) e o corpo de erro, de [`MAX_ERROR_BYTES`]; passou, o pedido falha em vez de juntar tudo.
//! - Cache de [`TTL`] por projeto (`?refresh=true` ignora). A distância entre o HEAD local e o commit
//!   indexado é calculada a cada pedido, sem rede.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use av_core::git::CommitDistance;
use av_core::integrations::Remote;
use axum::Json;
use axum::extract::{Path as RoutePath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::AppState;
use crate::mcp_client::{Auth, Endpoint, McpClient, McpError};
use crate::routes::{error, manager_error};
use crate::tool_sources::CatalogCache;

pub(crate) const KEY: &str = "code_index";
/// Quanto tempo a visão de um projeto fica guardada.
const TTL: Duration = Duration::from_secs(5 * 60);
const TIMEOUT: Duration = Duration::from_secs(15);
/// Teto da resposta de um pedido.
const MAX_RESPONSE_BYTES: usize = 16 << 20;
/// Teto do corpo de uma resposta de erro (só o `detail` é aproveitado).
const MAX_ERROR_BYTES: usize = 64 << 10;
const MAX_CENTRAL: usize = 8;
const MAX_DOCS: usize = 8;
const MAX_USED_BY: usize = 8;
const MAX_LIBS: usize = 10;
const MAX_OUTDATED: usize = 10;
const MAX_IDS: usize = 5;
const MAX_ENTRYPOINTS: usize = 5;
const MAX_SUMMARY: usize = 1200;
const MAX_TEXT: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeIndexSettings {
    pub enabled: bool,
    /// Servidor; vazio usa o do ambiente ou do `code-index login`.
    pub url: String,
}

impl Default for CodeIndexSettings {
    fn default() -> Self {
        Self { enabled: true, url: String::new() }
    }
}

impl CodeIndexSettings {
    fn validate(mut self) -> Result<Self, String> {
        self.url = self.url.trim().trim_end_matches('/').to_owned();
        if !self.url.is_empty() {
            normalize_url(&self.url)?;
        }
        Ok(self)
    }
}

/// A regra é a do core ([`av_core::normalize_http_url`]), a mesma dos servidores MCP dos presets.
fn normalize_url(raw: &str) -> Result<String, String> {
    av_core::normalize_http_url(raw, "do code-index")
}

fn is_loopback(url: &str) -> bool {
    av_core::is_loopback_url(url)
}

// ----------------------------------------------------------------- credenciais

#[derive(Debug, Default, PartialEq, Eq)]
struct FileCredentials {
    url: Option<String>,
    token: Option<String>,
}

/// Lê `url` e `token` do arquivo do `code-index login`. O code-index grava strings básicas do TOML
/// com escapes de JSON; strings literais (`'...'`) também valem.
fn parse_credentials(text: &str) -> FileCredentials {
    let mut out = FileCredentials::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        let parsed = if value.starts_with('"') {
            // Até o fim da string; o que vier depois (comentário) fica de fora.
            serde_json::Deserializer::from_str(value).into_iter::<String>().next().and_then(Result::ok)
        } else if let Some(inner) = value.strip_prefix('\'') {
            inner.split_once('\'').map(|(s, _)| s.to_owned())
        } else {
            None
        };
        let Some(parsed) = parsed.filter(|v| !v.trim().is_empty()) else { continue };
        match key.trim() {
            "url" => out.url = Some(parsed),
            "token" => out.token = Some(parsed),
            _ => {}
        }
    }
    out
}

fn credentials_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(path) = env("CODE_INDEX_CREDENTIALS") {
        return Some(PathBuf::from(path));
    }
    let base = env("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| av_core::paths::home().map(|h| h.join(".config")))?;
    Some(base.join("code-index").join("credentials.toml"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Settings,
    Env,
    File,
}

/// Como o daemon alcança o code-index, sem o token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Connection {
    pub url: Option<String>,
    pub url_origin: Option<Origin>,
    pub token_origin: Option<Origin>,
    pub credentials_file: Option<String>,
    /// `http://` fora desta máquina: o token trafega sem TLS.
    pub insecure: bool,
    /// Por que não dá para consultar; `None` quando há URL e token.
    pub problem: Option<String>,
}

#[derive(Clone)]
pub(crate) struct Target {
    url: String,
    token: String,
}

fn env_var(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.trim().is_empty())
}

fn resolve(settings: &CodeIndexSettings, env: &dyn Fn(&str) -> Option<String>) -> (Connection, Option<Target>) {
    let path = credentials_path(env);
    let file = path
        .as_deref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| parse_credentials(&text))
        .unwrap_or_default();
    let mut conn = Connection {
        url: None,
        url_origin: None,
        token_origin: None,
        credentials_file: path.map(|p| p.to_string_lossy().into_owned()),
        insecure: false,
        problem: None,
    };
    let raw = if !settings.url.trim().is_empty() {
        Some((settings.url.clone(), Origin::Settings))
    } else if let Some(url) = env("CODE_INDEX_URL") {
        Some((url, Origin::Env))
    } else {
        file.url.clone().map(|url| (url, Origin::File))
    };
    let Some((raw, origin)) = raw else {
        conn.problem = Some("sem servidor: rode `code-index login --url URL` ou informe a URL".into());
        return (conn, None);
    };
    conn.url_origin = Some(origin);
    let url = match normalize_url(&raw) {
        Ok(url) => url,
        Err(message) => {
            conn.problem = Some(message);
            return (conn, None);
        }
    };
    conn.insecure = url.starts_with("http://") && !is_loopback(&url);
    conn.url = Some(url.clone());
    let token = if let Some(token) = env("CODE_INDEX_TOKEN") {
        Some((token, Origin::Env))
    } else {
        let same_server = file.url.as_deref().and_then(|u| normalize_url(u).ok()).is_some_and(|u| u == url);
        file.token.filter(|_| same_server).map(|token| (token, Origin::File))
    };
    let Some((token, origin)) = token else {
        conn.problem = Some(format!("sem token para {url}: rode `code-index login --url {url}`"));
        return (conn, None);
    };
    conn.token_origin = Some(origin);
    (conn, Some(Target { url, token: token.trim().to_owned() }))
}

// ------------------------------------------------------------------ cliente

/// Codifica um pedaço de caminho ou valor de query (só os caracteres não reservados passam).
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(Debug)]
pub(crate) struct FetchError {
    status: Option<u16>,
    message: String,
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

async fn get_json(client: &reqwest::Client, target: &Target, path: &str) -> Result<Value, FetchError> {
    let mut resp = client
        .get(format!("{}{path}", target.url))
        .bearer_auth(&target.token)
        .timeout(TIMEOUT)
        .send()
        .await
        // Sem o texto do reqwest: ele inclui a URL, que pode ter caminho com nome de repo, mas nunca o token.
        .map_err(|e| FetchError {
            status: None,
            message: if e.is_timeout() {
                format!("o code-index ({}) não respondeu a tempo", target.url)
            } else {
                format!("não foi possível falar com o code-index ({})", target.url)
            },
        })?;
    let status = resp.status();
    if !status.is_success() {
        let detail = crate::mcp_client::read_body(&mut resp, MAX_ERROR_BYTES)
            .await
            .ok()
            .and_then(|body| serde_json::from_slice::<Value>(&body).ok())
            .and_then(|v| v["detail"].as_str().or(v["error"].as_str()).map(|s| text(s, MAX_TEXT)));
        let message = match status.as_u16() {
            401 => "o code-index recusou o token (HTTP 401): rode `code-index login` de novo".to_owned(),
            403 => "o token do code-index não tem permissão de leitura (search:read)".to_owned(),
            code => match detail {
                Some(d) => format!("o code-index respondeu HTTP {code}: {d}"),
                None => format!("o code-index respondeu HTTP {code}"),
            },
        };
        return Err(FetchError { status: Some(status.as_u16()), message });
    }
    let fail = |message: String| FetchError { status: Some(status.as_u16()), message };
    let body = crate::mcp_client::read_body(&mut resp, MAX_RESPONSE_BYTES).await.map_err(|e| match e {
        crate::mcp_client::BodyError::TooLarge => {
            fail(format!("a resposta do code-index passou de {} MB", MAX_RESPONSE_BYTES >> 20))
        }
        crate::mcp_client::BodyError::Transport(_) => fail(format!("não foi possível ler a resposta do code-index ({})", target.url)),
    })?;
    serde_json::from_slice(&body).map_err(|_| fail("o code-index devolveu uma resposta que não é JSON".into()))
}

// ------------------------------------------------------------------ resposta

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ProjectIndex {
    /// Desligado nas Configurações.
    Disabled,
    NotConfigured { problem: String },
    /// O projeto não tem remote do GitHub ou do Azure DevOps.
    NoRemote,
    NotIndexed { remote: String },
    Indexed(Box<Overview>),
}

#[derive(Debug, Clone, Serialize)]
pub struct Overview {
    pub server: String,
    pub repo: RepoInfo,
    /// HEAD local contra o commit indexado; `None` quando o clone não tem esse commit.
    pub local: Option<CommitDistance>,
    pub entrypoints: Vec<String>,
    pub central_files: Vec<CentralFile>,
    pub docs: Vec<DocLink>,
    pub docs_total: usize,
    /// Páginas geradas das especificações OpenAPI, contadas à parte.
    pub api_pages: usize,
    pub uses: usize,
    /// Repos que usam este (libs dele), ligados aos projetos locais quando houver.
    pub used_by: Vec<Dependent>,
    pub used_by_total: usize,
    /// Bibliotecas internas que este repo usa numa versão anterior à última.
    pub outdated: Vec<OutdatedLib>,
    pub vulnerabilities: Option<Vulnerabilities>,
    /// Seções que não vieram (erro do servidor); o resto vale.
    pub partial: Vec<String>,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepoInfo {
    pub name: String,
    pub display_name: String,
    pub status: Option<String>,
    pub language: Option<String>,
    pub layer: Option<String>,
    pub owners: Vec<String>,
    pub summary: Option<String>,
    pub tags: Vec<String>,
    pub card_stale: bool,
    pub commit: Option<String>,
    pub indexed_at: Option<String>,
    pub default_branch: Option<String>,
    pub files: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CentralFile {
    pub path: String,
    pub callers: u64,
    pub files: u64,
    pub symbol: Option<String>,
    pub line: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Dependent {
    pub name: String,
    pub display_name: String,
    /// Projeto cadastrado no agent-vision com o mesmo repositório (pelo remote do git).
    pub project_id: Option<Uuid>,
    pub project_name: Option<String>,
    pub libs: Vec<LibUse>,
}

/// Uma lib interna usada por um repo: a versão dele e a última publicada.
#[derive(Debug, Clone, Serialize)]
pub struct LibUse {
    pub lib: String,
    pub version: Option<String>,
    pub latest: Option<String>,
    pub behind: bool,
    /// Onde a versão é declarada (manifesto), no repo que usa.
    pub path: Option<String>,
    pub line: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OutdatedLib {
    /// Repo que publica a lib.
    pub repo: String,
    #[serde(flatten)]
    pub lib: LibUse,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocLink {
    pub title: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Vulnerabilities {
    pub critical: u64,
    pub high: u64,
    pub medium: u64,
    pub low: u64,
    /// A cópia local do Dependency-Track está velha.
    pub stale: bool,
    pub fetched_at: Option<String>,
    pub project_url: Option<String>,
    pub libs: Vec<VulnerableLib>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VulnerableLib {
    pub lib: String,
    pub version: Option<String>,
    pub worst: Option<String>,
    pub ids: Vec<String>,
}

fn text(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

fn opt_text(v: &Value, max: usize) -> Option<String> {
    v.as_str().map(|s| text(s, max)).filter(|s| !s.is_empty())
}

fn http_url(v: &Value) -> Option<String> {
    let url = v.as_str()?.trim();
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split('/').next().unwrap_or_default();
    (!authority.is_empty() && !authority.contains('@') && url.len() <= 2000).then(|| url.to_owned())
}

fn strings(v: &Value, max: usize) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().filter_map(|s| opt_text(s, MAX_TEXT)).take(max).collect())
        .unwrap_or_default()
}

/// `dono__repo` vira `repo` quando o dono é a org do repo.
fn display_name(name: &str, org: Option<&str>) -> String {
    org.and_then(|org| name.strip_prefix(&format!("{org}__"))).unwrap_or(name).to_owned()
}

/// Chave de comparação de remotes, sem diferenciar maiúsculas.
fn remote_key(remote: &Remote) -> String {
    match remote {
        Remote::Github { host, owner, repo } => format!("github:{host}/{owner}/{repo}"),
        Remote::AzureDevops { organization, project, repo } => {
            format!("azure:{}/{project}/{repo}", organization.trim_end_matches('/'))
        }
    }
    .to_lowercase()
}

fn remote_repo(remote: &Remote) -> (&str, Option<&str>) {
    match remote {
        Remote::Github { owner, repo, .. } => (repo, Some(owner)),
        Remote::AzureDevops { repo, .. } => (repo, None),
    }
}

/// O repo do índice que corresponde ao remote do projeto.
fn find_repo<'a>(rows: &'a [Value], remote: &Remote) -> Option<&'a Value> {
    let code = || rows.iter().filter(|r| r["kind"].as_str() != Some("docs"));
    let key = remote_key(remote);
    code()
        .find(|r| r["source"].as_str().and_then(Remote::parse).is_some_and(|s| remote_key(&s) == key))
        .or_else(|| {
            let (repo, owner) = remote_repo(remote);
            let prefixed = owner.map(|o| format!("{o}__{repo}"));
            code().find(|r| {
                r["name"].as_str().is_some_and(|name| {
                    name.eq_ignore_ascii_case(repo) || prefixed.as_deref().is_some_and(|p| name.eq_ignore_ascii_case(p))
                })
            })
        })
}

fn lib_uses(libs: &Value) -> Vec<LibUse> {
    libs.as_array()
        .map(|libs| {
            libs.iter()
                .filter_map(|l| {
                    Some(LibUse {
                        lib: opt_text(&l["lib"], MAX_TEXT)?,
                        version: opt_text(&l["version"], 100),
                        latest: opt_text(&l["latest"], 100),
                        behind: l["behind"].as_bool().unwrap_or(false),
                        path: opt_text(&l["path"], MAX_TEXT),
                        line: l["line"].as_u64(),
                    })
                })
                .take(MAX_LIBS)
                .collect()
        })
        .unwrap_or_default()
}

/// Nomes que um repo do índice pode ter para o remote de um projeto (`dono__repo` ou `repo`).
fn index_names(remote: &Remote) -> Vec<String> {
    let (repo, owner) = remote_repo(remote);
    let mut names = vec![repo.to_lowercase()];
    if let Some(owner) = owner {
        names.push(format!("{owner}__{repo}").to_lowercase());
    }
    names
}

/// Liga cada dependente ao projeto local com o mesmo repositório (menos o próprio projeto).
fn link_projects(used_by: &mut [Dependent], projects: &[(Uuid, String, Remote)], current: Uuid) {
    for d in used_by {
        let name = d.name.to_lowercase();
        if let Some((id, project, _)) = projects
            .iter()
            .find(|(id, _, remote)| *id != current && index_names(remote).contains(&name))
        {
            d.project_id = Some(*id);
            d.project_name = Some(project.clone());
        }
    }
}

struct Sections<'a> {
    card: Option<&'a Value>,
    central: Option<&'a Value>,
    docs: Option<&'a Value>,
    deps: Option<&'a Value>,
}

fn build_overview(server: &str, repo: &Value, s: Sections<'_>, partial: Vec<String>) -> Overview {
    let name = repo["name"].as_str().unwrap_or_default().to_owned();
    let card_body = s.card.map(|c| &c["card"]);
    let summary = opt_text(&repo["summary"], MAX_SUMMARY)
        .or_else(|| card_body.and_then(|c| opt_text(&c["summary"], MAX_SUMMARY)));
    let commit = s
        .card
        .and_then(|c| c["commit"].as_str())
        .or(repo["commit"].as_str())
        .map(str::to_owned);
    let info = RepoInfo {
        display_name: display_name(&name, repo["org"].as_str()),
        name,
        status: opt_text(&repo["status"], 40),
        language: opt_text(&repo["language"], 40),
        layer: opt_text(&repo["layer"], 40),
        owners: strings(&repo["owners"], 10),
        summary,
        tags: strings(&repo["tags"], 12),
        card_stale: repo["card_stale"].as_bool().unwrap_or(false) || s.card.is_some_and(|c| c["stale"] == true),
        commit,
        indexed_at: opt_text(&repo["indexed_at"], 40),
        default_branch: opt_text(&repo["default_branch"], 100),
        files: repo["files"].as_u64().unwrap_or(0),
    };

    let entrypoints = card_body.map(|c| strings(&c["entrypoints"], MAX_ENTRYPOINTS)).unwrap_or_default();

    let central_files = s
        .central
        .and_then(|c| c["files"].as_array())
        .map(|files| {
            files
                .iter()
                .filter_map(|f| {
                    Some(CentralFile {
                        path: opt_text(&f["path"], MAX_TEXT)?,
                        callers: f["callers"].as_u64().unwrap_or(0),
                        files: f["files"].as_u64().unwrap_or(0),
                        symbol: opt_text(&f["top"]["name"], MAX_TEXT),
                        line: f["top"]["line"].as_u64(),
                    })
                })
                .take(MAX_CENTRAL)
                .collect()
        })
        .unwrap_or_default();

    let all_docs = s.docs.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let is_api = |d: &&Value| d["doc_repo"].as_str().is_some_and(|r| r.starts_with("docs__openapi"));
    let api_pages = all_docs.iter().filter(is_api).count();
    let mut seen = std::collections::HashSet::new();
    let docs = all_docs
        .iter()
        .filter(|d| !is_api(d))
        .filter_map(|d| {
            let title = opt_text(&d["title"], MAX_TEXT).or_else(|| opt_text(&d["path"], MAX_TEXT))?;
            let url = http_url(&d["url"]);
            seen.insert(url.clone().unwrap_or_else(|| title.clone())).then_some(DocLink { title, url })
        })
        .take(MAX_DOCS)
        .collect();

    // Quem usa: do Dependency-Track (com as versões); sem ele, do cartão (só o nome).
    let dependent = |name: &str, libs: Vec<LibUse>| Dependent {
        name: name.to_owned(),
        display_name: display_name(name, name.split_once("__").map(|(org, _)| org)),
        project_id: None,
        project_name: None,
        libs,
    };
    let mut used_by: Vec<Dependent> = Vec::new();
    let from_deps = s.deps.and_then(|d| d["used_by"].as_array()).map(Vec::as_slice).unwrap_or_default();
    for r in from_deps {
        if let Some(name) = r["repo"].as_str().filter(|n| !used_by.iter().any(|d| d.name == *n)) {
            used_by.push(dependent(name, lib_uses(&r["libs"])));
        }
    }
    let related = s.card.and_then(|c| c["related"].as_array()).map(Vec::as_slice).unwrap_or_default();
    for r in related.iter().filter(|r| r["direction"] == "used_by") {
        if let Some(name) = r["repo"].as_str().filter(|n| !used_by.iter().any(|d| d.name == *n)) {
            used_by.push(dependent(name, Vec::new()));
        }
    }
    let totals = s.card.map(|c| &c["related_totals"]);
    let used_by_total = totals
        .and_then(|t| t["used_by"].as_u64())
        .map_or(used_by.len(), |n| (n as usize).max(used_by.len()));
    let uses = totals.and_then(|t| t["uses"].as_u64()).unwrap_or(0) as usize;
    // Os que estão atrás da última versão primeiro: são os que pedem ação.
    used_by.sort_by_key(|d| !d.libs.iter().any(|l| l.behind));
    used_by.truncate(MAX_USED_BY);

    let outdated: Vec<OutdatedLib> = s
        .deps
        .and_then(|d| d["uses"].as_array())
        .map(|uses| {
            uses.iter()
                .flat_map(|u| {
                    let repo = u["repo"].as_str().map(|n| display_name(n, n.split_once("__").map(|(org, _)| org)));
                    lib_uses(&u["libs"]).into_iter().filter(|l| l.behind).map(move |lib| OutdatedLib {
                        repo: repo.clone().unwrap_or_default(),
                        lib,
                    })
                })
                .take(MAX_OUTDATED)
                .collect()
        })
        .unwrap_or_default();

    let vulnerabilities = s.deps.filter(|d| d["configured"] != false).and_then(|d| {
        let metrics = &d["metrics"];
        let libs: Vec<VulnerableLib> = d["vulnerable"]
            .as_array()
            .map(|libs| {
                libs.iter()
                    .filter_map(|l| {
                        Some(VulnerableLib {
                            lib: opt_text(&l["lib"], MAX_TEXT)?,
                            version: opt_text(&l["version"], 100),
                            worst: opt_text(&l["worst"], 20),
                            ids: l["vulns"]
                                .as_array()
                                .map(|v| v.iter().filter_map(|v| opt_text(&v["id"], 60)).take(MAX_IDS).collect())
                                .unwrap_or_default(),
                        })
                    })
                    .take(MAX_LIBS)
                    .collect()
            })
            .unwrap_or_default();
        if metrics.is_null() && libs.is_empty() {
            return None;
        }
        Some(Vulnerabilities {
            critical: metrics["critical"].as_u64().unwrap_or(0),
            high: metrics["high"].as_u64().unwrap_or(0),
            medium: metrics["medium"].as_u64().unwrap_or(0),
            low: metrics["low"].as_u64().unwrap_or(0),
            stale: d["stale"].as_bool().unwrap_or(false),
            fetched_at: opt_text(&d["fetched_at"], 40),
            project_url: http_url(&d["project_url"]),
            libs,
        })
    });

    Overview {
        server: server.to_owned(),
        repo: info,
        local: None,
        entrypoints,
        central_files,
        docs,
        docs_total: all_docs.len() - api_pages,
        api_pages,
        uses,
        used_by,
        used_by_total,
        outdated,
        vulnerabilities,
        partial,
        fetched_at: Utc::now(),
    }
}

// ------------------------------------------------------------------ serviço

type CacheKey = (Uuid, String);

/// Cliente HTTP e cache da visão por projeto. Fica no `AppState`.
pub(crate) struct CodeIndex {
    client: reqwest::Client,
    cache: Mutex<HashMap<CacheKey, (Instant, ProjectIndex)>>,
    /// Cliente e cache (sessão + catálogo) do MCP do code-index.
    mcp: McpClient,
    tools: CatalogCache,
}

impl Default for CodeIndex {
    fn default() -> Self {
        Self {
            client: reqwest::Client::new(),
            cache: Mutex::new(HashMap::new()),
            mcp: McpClient::default(),
            tools: CatalogCache::default(),
        }
    }
}

impl CodeIndex {
    fn clear(&self) {
        self.cache.lock().unwrap().clear();
        self.tools.clear();
    }

    /// Busca no servidor tudo o que a visão do projeto mostra. Erro só quando nem o repo deu para achar;
    /// uma seção que falha entra em `partial`.
    async fn fetch(&self, target: &Target, remote: &Remote) -> Result<ProjectIndex, FetchError> {
        let (repo, owner) = remote_repo(remote);
        let mut query = format!("/api/v1/repos?name={}", encode(repo));
        if let Some(owner) = owner {
            query.push_str(&format!("&org={}", encode(owner)));
        }
        let rows = get_json(&self.client, target, &query).await?;
        let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
        let found = match find_repo(rows, remote) {
            Some(found) => found.clone(),
            // Repo avulso (sem org) ou org com outro nome: tenta só pelo nome.
            None if owner.is_some() => {
                let rows = get_json(&self.client, target, &format!("/api/v1/repos?name={}", encode(repo))).await?;
                match find_repo(rows.as_array().map(Vec::as_slice).unwrap_or_default(), remote) {
                    Some(found) => found.clone(),
                    None => return Ok(ProjectIndex::NotIndexed { remote: remote.label() }),
                }
            }
            None => return Ok(ProjectIndex::NotIndexed { remote: remote.label() }),
        };
        if found["status"].as_str() != Some("indexed") && found["commit"].is_null() {
            return Ok(ProjectIndex::NotIndexed { remote: remote.label() });
        }
        let base = format!("/api/v1/repos/{}", encode(found["name"].as_str().unwrap_or_default()));
        let paths = [
            format!("{base}/card"),
            format!("{base}/central-files?limit={MAX_CENTRAL}"),
            format!("{base}/docs"),
            format!("{base}/dependencies"),
        ];
        let (card, central, docs, deps) = tokio::join!(
            get_json(&self.client, target, &paths[0]),
            get_json(&self.client, target, &paths[1]),
            get_json(&self.client, target, &paths[2]),
            get_json(&self.client, target, &paths[3]),
        );
        let mut partial = Vec::new();
        let mut keep = |section: &str, r: Result<Value, FetchError>| match r {
            Ok(v) => Some(v),
            // 404: o índice não tem essa parte para o repo (sem cartão, sem grafo). Não é falha.
            Err(FetchError { status: Some(404), .. }) => None,
            Err(e) => {
                tracing::warn!(section, "code-index: {e}");
                partial.push(section.to_owned());
                None
            }
        };
        let card = keep("card", card);
        let central = keep("central_files", central);
        let docs = keep("docs", docs);
        let deps = keep("vulnerabilities", deps);
        let sections = Sections { card: card.as_ref(), central: central.as_ref(), docs: docs.as_ref(), deps: deps.as_ref() };
        Ok(ProjectIndex::Indexed(Box::new(build_overview(&target.url, &found, sections, partial))))
    }
}

// ------------------------------------------------------- MCP do code-index

/// Ferramentas e instruções do MCP do code-index.
#[derive(Clone)]
pub(crate) struct McpCatalog {
    pub tools: Vec<Value>,
    pub instructions: Option<String>,
}

/// O endpoint MCP do code-index (`/mcp`), pelo cliente genérico ([`crate::mcp_client`]); o token vai
/// só no cabeçalho.
fn mcp_endpoint(target: &Target) -> Endpoint {
    Endpoint {
        url: format!("{}/mcp", target.url),
        auth: Auth::Bearer(target.token.clone()),
        label: format!("o code-index ({})", target.url),
    }
}

/// Erro do cliente MCP com as dicas do code-index (login, permissão de leitura).
fn mcp_error(e: McpError) -> FetchError {
    let message = match e.status {
        Some(401) => "o code-index recusou o token (HTTP 401): rode `code-index login` de novo".to_owned(),
        Some(403) => "o token do code-index não tem permissão de leitura (search:read)".to_owned(),
        _ => e.message,
    };
    FetchError { status: e.status, message }
}

impl CodeIndex {
    /// Servidor e token para as ferramentas das tarefas: só com a integração ligada e o login feito.
    pub(crate) fn tools_target(&self, manager: &av_core::Manager) -> Option<Target> {
        let settings = manager.load_setting::<CodeIndexSettings>(KEY).unwrap_or_default();
        if !settings.enabled {
            return None;
        }
        resolve(&settings, &env_var).1
    }

    /// Ferramentas do code-index (cache por servidor, com a sessão MCP; ver
    /// [`crate::tool_sources::CATALOG_TTL`]). As que têm o nome de uma ferramenta de orquestração ficam
    /// de fora: o daemon não saberia para quem mandar a chamada.
    pub(crate) async fn catalog(&self, target: &Target) -> Result<McpCatalog, FetchError> {
        let (_, catalog) = self.tools.catalog(&self.mcp, &target.url, &mcp_endpoint(target)).await.map_err(mcp_error)?;
        let reserved = |name: &str| av_core::orchestration::TOOLS.iter().any(|t| t.name == name);
        let tools = catalog.tools.into_iter().filter(|t| t["name"].as_str().is_some_and(|n| !reserved(n))).collect();
        Ok(McpCatalog { tools, instructions: catalog.instructions })
    }

    /// Repassa `tools/call` ao code-index e devolve o `result` dele como veio. Só para ferramenta que
    /// está no catálogo: o resto é recusado sem chamar o servidor.
    pub(crate) async fn call_tool(&self, target: &Target, name: &str, arguments: &Value) -> Result<Value, FetchError> {
        if !self.catalog(target).await?.tools.iter().any(|t| t["name"].as_str() == Some(name)) {
            return Err(FetchError { status: None, message: format!("ferramenta desconhecida: {name}") });
        }
        self.tools.call(&self.mcp, &target.url, &mcp_endpoint(target), name, arguments).await.map_err(mcp_error)
    }
}

// ------------------------------------------------------------------- rotas

#[derive(Serialize)]
struct SettingsResponse {
    settings: CodeIndexSettings,
    connection: Connection,
}

fn settings_response(settings: CodeIndexSettings) -> SettingsResponse {
    let (connection, _) = resolve(&settings, &env_var);
    SettingsResponse { settings, connection }
}

/// A visão do projeto usa a API HTTP do índice. A mesma aprovação e as mesmas
/// restrições do plugin valem mesmo quando a resposta já está no cache.
async fn index_enabled(s: &AppState, project: Option<Uuid>) -> bool {
    if cfg!(windows) { return true; }
    let registry = s.plugins.clone();
    let manager = s.manager.clone();
    let sandbox = s.plugin_hosts.availability_fn();
    tokio::task::spawn_blocking(move || {
        let Ok(Some(p)) = registry.approved_plugin(&manager, "code-index") else { return false };
        if !crate::plugins::catalog::integration("code-index", p.digest.as_deref()) { return false; }
        if !matches!(sandbox(), crate::sandbox::Availability::Ready { .. }) { return false; }
        let mut config = p.config;
        if let Some(id) = project {
            match p.extensions.project(Some(&id.to_string())) {
                Err(_) => return false,
                Ok(Some(policy)) => config.extend(policy.config.clone()),
                Ok(None) => {}
            }
        }
        project.is_none() || config.get("transport").and_then(Value::as_str) != Some("cli")
    }).await.unwrap_or(false)
}

pub(crate) async fn get_settings(State(s): State<AppState>) -> Response {
    if !index_enabled(&s, None).await {
        return Json(SettingsResponse {
            settings: CodeIndexSettings { enabled: false, url: String::new() },
            connection: Connection { url: None, url_origin: None, token_origin: None, credentials_file: None,
                insecure: false, problem: Some("servidor do plugin code-index desativado".into()) },
        }).into_response();
    }
    match s.manager.load_setting::<CodeIndexSettings>(KEY) {
        Ok(settings) => Json(settings_response(settings)).into_response(),
        Err(e) => manager_error(e),
    }
}

pub(crate) async fn save_settings(State(s): State<AppState>, Json(settings): Json<CodeIndexSettings>) -> Response {
    let settings = match settings.validate() {
        Ok(settings) => settings,
        Err(message) => return error(StatusCode::BAD_REQUEST, &message),
    };
    if let Err(e) = s.manager.save_setting(KEY, &settings) {
        return manager_error(e);
    }
    s.code_index.clear();
    Json(settings_response(settings)).into_response()
}

/// Confere a conexão com a configuração da tela (ainda não salva): quem é o dono do token e os scopes.
pub(crate) async fn test(State(s): State<AppState>, Json(settings): Json<CodeIndexSettings>) -> Response {
    let settings = match settings.validate() {
        Ok(settings) => settings,
        Err(message) => return error(StatusCode::BAD_REQUEST, &message),
    };
    let (connection, target) = resolve(&settings, &env_var);
    let Some(target) = target else {
        return error(StatusCode::BAD_REQUEST, connection.problem.as_deref().unwrap_or("code-index sem configuração"));
    };
    match get_json(&s.code_index.client, &target, "/api/v1/me").await {
        Ok(me) => {
            let scopes = strings(&me["scopes"], 20);
            let can_read = scopes.iter().any(|s| s == "search:read" || s == "admin");
            Json(json!({
                "url": target.url,
                "subject": opt_text(&me["subject"], MAX_TEXT),
                "scopes": scopes,
                "can_read": can_read,
            }))
            .into_response()
        }
        Err(e) => error(StatusCode::BAD_GATEWAY, &e.message),
    }
}

/// O agent de ajuda (preset "Assistente code-index"): devolve o existente ou cria.
///
/// Junto vai `cwd`, a pasta do assistente quando a conversa não é sobre um projeto: vazia, ao lado do
/// banco, criada aqui. Sem arquivos locais, ele responde só pelo code-index.
pub(crate) async fn assistant(State(s): State<AppState>) -> Response {
    let manager = s.manager.clone();
    let dir = help_dir(&s.system.db_path);
    let enabled = index_enabled(&s, None).await;
    let code_index = s.code_index.clone();
    let done = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dir).map_err(|e| format!("não foi possível criar {}: {e}", dir.display()))?;
        if !manager.has_code_index_assistant().map_err(|e| e.to_string())? && (!enabled || code_index.tools_target(&manager).is_none()) {
            return Err("o code-index não está configurado".into());
        }
        let preset = manager.ensure_code_index_assistant().map_err(|e| e.to_string())?;
        Ok::<_, String>((preset, dir))
    })
    .await;
    match done {
        Ok(Ok((preset, dir))) => Json(json!({ "preset": preset, "cwd": dir })).into_response(),
        Ok(Err(message)) => error(StatusCode::BAD_REQUEST, &message),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &format!("consulta interrompida: {e}")),
    }
}

/// Pasta das conversas do assistente sem projeto: `help` ao lado do banco.
fn help_dir(db_path: &Path) -> PathBuf {
    match db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(parent) => parent.join("help"),
        None => std::env::temp_dir().join("agent-vision-help"),
    }
}

#[derive(Deserialize)]
pub(crate) struct ProjectQuery {
    #[serde(default)]
    refresh: bool,
}

fn project_path(s: &AppState, id: Uuid) -> Result<PathBuf, Box<Response>> {
    s.manager.project(id).map(|p| PathBuf::from(p.path)).map_err(|e| Box::new(manager_error(e)))
}

fn distance(path: &Path, commit: &str) -> Option<CommitDistance> {
    av_core::git::distance_to(path, commit).unwrap_or_else(|e| {
        tracing::warn!("code-index: comparar o HEAD com o commit indexado falhou: {e:#}");
        None
    })
}

/// O que o code-index sabe do repositório do projeto.
pub(crate) async fn project(
    State(s): State<AppState>,
    RoutePath(id): RoutePath<Uuid>,
    Query(q): Query<ProjectQuery>,
) -> Response {
    if !index_enabled(&s, Some(id)).await {
        return Json(ProjectIndex::Disabled).into_response();
    }
    let settings = match s.manager.load_setting::<CodeIndexSettings>(KEY) {
        Ok(settings) => settings,
        Err(e) => return manager_error(e),
    };
    if !settings.enabled {
        return Json(ProjectIndex::Disabled).into_response();
    }
    let path = match project_path(&s, id) {
        Ok(path) => path,
        Err(response) => return *response,
    };
    // Arquivo de credenciais e git: leitura de disco, fora das threads do runtime.
    let looked_up = {
        let path = path.clone();
        tokio::task::spawn_blocking(move || {
            let (connection, target) = resolve(&settings, &env_var);
            let remote = av_core::integrations::detect(&path);
            (connection, target, remote)
        })
        .await
    };
    let (connection, target, remote) = match looked_up {
        Ok(v) => v,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, &format!("consulta interrompida: {e}")),
    };
    let Some(target) = target else {
        let problem = connection.problem.unwrap_or_else(|| "code-index sem configuração".into());
        return Json(ProjectIndex::NotConfigured { problem }).into_response();
    };
    let remote = match remote {
        Ok(Some(remote)) => remote,
        Ok(None) => return Json(ProjectIndex::NoRemote).into_response(),
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, &format!("não foi possível ler o git do projeto: {e:#}")),
    };

    let key: CacheKey = (id, format!("{}|{}", target.url, remote_key(&remote)));
    let cached = (!q.refresh)
        .then(|| {
            let cache = s.code_index.cache.lock().unwrap();
            cache.get(&key).filter(|(at, _)| at.elapsed() < TTL).map(|(_, v)| v.clone())
        })
        .flatten();
    let mut result = match cached {
        Some(v) => v,
        None => match s.code_index.fetch(&target, &remote).await {
            Ok(v) => {
                s.code_index.cache.lock().unwrap().insert(key, (Instant::now(), v.clone()));
                v
            }
            Err(e) => return error(StatusCode::BAD_GATEWAY, &e.message),
        },
    };
    if let ProjectIndex::Indexed(overview) = &mut result {
        // Projetos e git mudam sem o índice mudar: calculados a cada pedido, fora do cache.
        let manager = s.manager.clone();
        let commit = overview.repo.commit.clone();
        let (local, projects) = tokio::task::spawn_blocking(move || {
            let local = commit.and_then(|c| distance(&path, &c));
            let projects: Vec<(Uuid, String, Remote)> = manager
                .projects()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|p| {
                    let remote = av_core::integrations::detect(Path::new(&p.path)).ok().flatten()?;
                    Some((p.id, p.name, remote))
                })
                .collect();
            (local, projects)
        })
        .await
        .unwrap_or_default();
        overview.local = local;
        link_projects(&mut overview.used_by, &projects, id);
    }
    Json(result).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let pairs: Vec<(String, String)> = pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        move |key| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }

    #[test]
    fn le_o_arquivo_do_code_index_login() {
        let text = "# code-index: credenciais\nurl = \"http://localhost:8765\"\ntoken = \"cix_a\\\"b\" # fim\n";
        let c = parse_credentials(text);
        assert_eq!(c.url.as_deref(), Some("http://localhost:8765"));
        assert_eq!(c.token.as_deref(), Some("cix_a\"b"));
        assert_eq!(parse_credentials("url = 'https://x'\ntoken = ''").token, None);
        assert_eq!(parse_credentials("url = 'https://x'").url.as_deref(), Some("https://x"));
    }

    #[test]
    fn resolve_segue_a_regra_da_cli_do_code_index() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("credentials.toml");
        std::fs::write(&file, "url = \"https://indice.exemplo.com/\"\ntoken = \"cix_arquivo\"\n").unwrap();
        let path = file.to_str().unwrap();
        let pairs = [("CODE_INDEX_CREDENTIALS", path)];
        let (conn, target) = resolve(&CodeIndexSettings::default(), &env_of(&pairs));
        let target = target.unwrap();
        assert_eq!(target.url, "https://indice.exemplo.com");
        assert_eq!(target.token, "cix_arquivo");
        assert_eq!((conn.url_origin, conn.token_origin, conn.problem), (Some(Origin::File), Some(Origin::File), None));

        // Outra URL nas Configurações: o token do arquivo não vale para ela.
        let other = CodeIndexSettings { enabled: true, url: "https://outro.exemplo.com".into() };
        let (conn, target) = resolve(&other, &env_of(&pairs));
        assert!(target.is_none());
        assert_eq!(conn.url_origin, Some(Origin::Settings));
        assert!(conn.problem.unwrap().contains("code-index login --url https://outro.exemplo.com"));

        // O ambiente vence o arquivo, como na CLI.
        let pairs = [
            ("CODE_INDEX_CREDENTIALS", path),
            ("CODE_INDEX_URL", "http://10.0.0.5:8765"),
            ("CODE_INDEX_TOKEN", "cix_env"),
        ];
        let (conn, target) = resolve(&CodeIndexSettings::default(), &env_of(&pairs));
        assert_eq!(target.unwrap().token, "cix_env");
        assert!(conn.insecure, "http:// fora desta máquina");

        let (conn, target) = resolve(&CodeIndexSettings::default(), &env_of(&[("CODE_INDEX_CREDENTIALS", "/nao/existe")]));
        assert!(target.is_none());
        assert!(conn.problem.unwrap().starts_with("sem servidor"));
    }

    #[test]
    fn url_das_configuracoes_e_validada() {
        assert!(CodeIndexSettings { enabled: true, url: "ftp://x".into() }.validate().is_err());
        assert!(CodeIndexSettings { enabled: true, url: "https://cix_x@host".into() }.validate().is_err());
        assert!(CodeIndexSettings { enabled: true, url: "https://host/?token=x".into() }.validate().is_err());
        assert_eq!(CodeIndexSettings { enabled: true, url: " https://host/ ".into() }.validate().unwrap().url, "https://host");
        assert!(CodeIndexSettings { enabled: false, url: String::new() }.validate().is_ok());
        assert!(is_loopback("http://localhost:8765") && is_loopback("http://127.0.0.1") && is_loopback("http://[::1]:80"));
        assert!(!is_loopback("http://indice.exemplo.com"));
    }

    #[test]
    fn acha_o_repo_pela_url_do_git_ou_pelo_nome() {
        let rows = vec![
            json!({ "name": "docs__wiki", "kind": "docs", "source": "https://github.com/acme/app.git" }),
            json!({ "name": "acme__app-frontend", "kind": "code", "source": "https://github.com/acme/app-frontend.git" }),
            json!({ "name": "acme__app", "kind": "code", "source": "https://github.com/ACME/App.git" }),
        ];
        let remote = Remote::parse("git@github.com:acme/app.git").unwrap();
        assert_eq!(find_repo(&rows, &remote).unwrap()["name"], "acme__app");
        let by_name = vec![json!({ "name": "acme__app", "kind": "code", "source": null })];
        assert_eq!(find_repo(&by_name, &remote).unwrap()["name"], "acme__app");
        assert!(find_repo(&rows[..2], &remote).is_none());
    }

    #[test]
    fn liga_quem_usa_aos_projetos_locais() {
        let card = sample_card();
        let deps = sample_deps();
        let mut o = build_overview("https://i", &sample_repo(), Sections { card: Some(&card), central: None, docs: None, deps: Some(&deps) }, vec![]);
        let current = Uuid::new_v4();
        let backend = Uuid::new_v4();
        let projects = vec![
            (current, "pedidos".to_owned(), Remote::parse("https://github.com/acme/pedidos.git").unwrap()),
            (backend, "app backend".to_owned(), Remote::parse("git@github.com:ACME/app-backend.git").unwrap()),
        ];
        link_projects(&mut o.used_by, &projects, current);
        assert_eq!(o.used_by[0].project_id, Some(backend));
        assert_eq!(o.used_by[0].project_name.as_deref(), Some("app backend"));
        assert_eq!(o.used_by[1].project_id, None, "app-frontend não está cadastrado");
    }

    fn sample_repo() -> Value {
        json!({
            "name": "acme__pedidos", "org": "acme", "status": "indexed", "language": "Java", "kind": "code",
            "source": "https://github.com/acme/pedidos.git", "commit": "abc1234", "indexed_at": "2026-11-27T01:00:00+00:00",
            "files": 215, "summary": null, "tags": ["pedidos"], "card_stale": false, "owners": ["vendas/pedidos"],
            "layer": "backend", "default_branch": "main"
        })
    }

    fn sample_card() -> Value {
        json!({
            "commit": "abc1234def", "stale": true,
            "card": { "summary": "Serviço de pedidos.", "entrypoints": ["pedidos.sdl", "src/Main.java"] },
            "related": [
                { "repo": "acme__app-frontend", "direction": "used_by" },
                { "repo": "acme__app-frontend", "direction": "card" },
                { "repo": "acme__auditoria", "direction": "uses" }
            ],
            "related_totals": { "uses": 12, "used_by": 1 }
        })
    }

    fn sample_deps() -> Value {
        json!({
            "configured": true, "stale": true, "fetched_at": "2026-11-26T04:53:55+00:00",
            "project_url": "https://dt.exemplo.com/projects/1",
            "metrics": { "critical": 0, "high": 4, "medium": 3, "low": 0 },
            "vulnerable": [{ "lib": "commons-io:commons-io", "version": "2.5", "worst": "HIGH",
                "vulns": [{ "id": "CVE-2024-47554" }, { "id": "CVE-2021-29425" }] }],
            "uses": [
                { "repo": "acme__auditoria", "libs": [
                    { "lib": "br.acme:auditoria", "version": "1.3.0", "latest": "1.3.11", "behind": true, "path": "pom.xml", "line": 8 },
                    { "lib": "br.acme:auditoria-client", "version": "2.0.0", "latest": "2.0.0", "behind": false }
                ] }
            ],
            "used_by": [
                { "repo": "acme__app-backend", "libs": [{ "lib": "br.acme:pedidos-client", "version": "1.6.1", "latest": "1.6.2", "behind": true, "path": "pom.xml", "line": 12 }] }
            ]
        })
    }

    #[test]
    fn monta_a_visao_so_com_campos_conhecidos() {
        let central = json!({ "files": [{ "path": "src/Pedido.java", "callers": 11, "files": 8, "top": { "name": "Pedido.criar", "line": 14 } }] });
        let docs = json!([
            { "doc_repo": "docs__openapi-vendas", "title": "GET /pedidos", "url": "https://s3/x.yaml" },
            { "doc_repo": "docs__wiki", "title": "Arquitetura de pedidos", "url": "https://wiki.exemplo.com/pedidos" },
            { "doc_repo": "docs__wiki", "title": "Arquitetura de pedidos", "url": "https://wiki.exemplo.com/pedidos" },
            { "doc_repo": "docs__wiki", "title": "Link perigoso", "url": "javascript:alert(1)" }
        ]);
        let card = sample_card();
        let deps = sample_deps();
        let o = build_overview(
            "https://indice",
            &sample_repo(),
            Sections { card: Some(&card), central: Some(&central), docs: Some(&docs), deps: Some(&deps) },
            vec![],
        );
        assert_eq!(o.repo.display_name, "pedidos");
        assert_eq!(o.repo.summary.as_deref(), Some("Serviço de pedidos."));
        assert_eq!(o.repo.commit.as_deref(), Some("abc1234def"));
        assert!(o.repo.card_stale);
        assert_eq!(o.entrypoints, ["pedidos.sdl", "src/Main.java"]);
        assert_eq!(o.central_files[0].symbol.as_deref(), Some("Pedido.criar"));
        assert_eq!((o.api_pages, o.docs_total, o.docs.len()), (1, 3, 2));
        assert_eq!(o.docs[1].url, None, "só links http(s)");
        // Do Dependency-Track (com a versão, atrás da última vem primeiro) e do cartão (só o nome).
        let names: Vec<&str> = o.used_by.iter().map(|d| d.display_name.as_str()).collect();
        assert_eq!(names, ["app-backend", "app-frontend"]);
        assert_eq!(o.used_by[0].libs[0].latest.as_deref(), Some("1.6.2"));
        assert!(o.used_by[1].libs.is_empty());
        assert_eq!((o.uses, o.used_by_total), (12, 2));
        assert_eq!(o.outdated.len(), 1, "só as que estão atrás");
        assert_eq!(o.outdated[0].repo, "auditoria");
        assert_eq!((o.outdated[0].lib.version.as_deref(), o.outdated[0].lib.latest.as_deref()), (Some("1.3.0"), Some("1.3.11")));
        let v = o.vulnerabilities.unwrap();
        assert_eq!((v.high, v.medium, v.stale), (4, 3, true));
        assert_eq!(v.libs[0].ids, ["CVE-2024-47554", "CVE-2021-29425"]);

        let not_configured = json!({ "configured": false });
        let o = build_overview("https://indice", &sample_repo(), Sections { card: None, central: None, docs: None, deps: Some(&not_configured) }, vec!["docs".into()]);
        assert!(o.vulnerabilities.is_none());
        assert_eq!(o.partial, ["docs"]);
        assert_eq!(o.repo.commit.as_deref(), Some("abc1234"));
        assert!(o.repo.summary.is_none());
    }

    #[tokio::test]
    async fn repassa_as_ferramentas_do_mcp_do_code_index() {
        use axum::http::HeaderMap;
        use axum::routing::post;

        let app = axum::Router::new().route("/mcp", post(|h: HeaderMap, Json(m): Json<Value>| async move {
            assert_eq!(h.get("authorization").unwrap(), "Bearer cix_teste");
            assert!(h.get("accept").unwrap().to_str().unwrap().contains("application/json"));
            let result = match m["method"].as_str().unwrap() {
                "initialize" => json!({ "instructions": "Use search_code primeiro." }),
                // `delegate` tem o nome de uma ferramenta de orquestração: fica de fora.
                "tools/list" => json!({ "tools": [{ "name": "search_code" }, { "name": "delegate" }] }),
                "tools/call" if m["params"]["name"] == "search_code" => {
                    json!({ "content": [{ "type": "text", "text": format!("achei {}", m["params"]["arguments"]["query"]) }] })
                }
                _ => return Json(json!({ "jsonrpc": "2.0", "id": m["id"], "error": { "code": -32602, "message": "ferramenta desconhecida" } })),
            };
            Json(json!({ "jsonrpc": "2.0", "id": m["id"], "result": result }))
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let service = CodeIndex::default();
        let target = Target { url, token: "cix_teste".into() };
        let catalog = service.catalog(&target).await.unwrap();
        assert_eq!(catalog.instructions.as_deref(), Some("Use search_code primeiro."));
        let names: Vec<&str> = catalog.tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert_eq!(names, ["search_code"]);
        let result = service.call_tool(&target, "search_code", &json!({ "query": "login" })).await.unwrap();
        assert_eq!(result["content"][0]["text"], "achei \"login\"");
        // Fora do catálogo (inclusive `delegate`, que o servidor listou): recusada sem chamar o servidor.
        for name in ["outra", "delegate"] {
            let err = service.call_tool(&target, name, &json!({})).await.unwrap_err();
            assert_eq!(err.message, format!("ferramenta desconhecida: {name}"));
        }
    }

    #[tokio::test]
    async fn consulta_o_servidor_com_o_token_so_no_header() {
        use axum::extract::{Path as P, RawQuery};
        use axum::http::HeaderMap;
        use axum::routing::get;

        fn authorized(h: &HeaderMap) -> bool {
            h.get("authorization").and_then(|v| v.to_str().ok()) == Some("Bearer cix_teste")
        }
        let app = axum::Router::new()
            .route("/api/v1/repos", get(|h: HeaderMap, RawQuery(q): RawQuery| async move {
                if !authorized(&h) {
                    return (StatusCode::UNAUTHORIZED, Json(json!({}))).into_response();
                }
                match q.as_deref() {
                    Some("name=pedidos&org=acme") => Json(json!([sample_repo()])).into_response(),
                    _ => Json(json!([])).into_response(),
                }
            }))
            .route("/api/v1/repos/{name}/{section}", get(|h: HeaderMap, P((name, section)): P<(String, String)>| async move {
                if !authorized(&h) {
                    return (StatusCode::UNAUTHORIZED, Json(json!({}))).into_response();
                }
                assert_eq!(name, "acme__pedidos");
                match section.as_str() {
                    "card" => Json(sample_card()).into_response(),
                    "central-files" => Json(json!({ "files": [] })).into_response(),
                    "docs" => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "detail": "falhou" }))).into_response(),
                    _ => (StatusCode::NOT_FOUND, Json(json!({ "detail": "sem dados" }))).into_response(),
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let service = CodeIndex::default();
        let remote = Remote::parse("https://github.com/acme/pedidos.git").unwrap();
        let target = Target { url: url.clone(), token: "cix_teste".into() };
        let ProjectIndex::Indexed(o) = service.fetch(&target, &remote).await.unwrap() else { panic!("esperava indexado") };
        assert_eq!(o.repo.name, "acme__pedidos");
        assert_eq!(o.used_by.iter().map(|d| d.display_name.as_str()).collect::<Vec<_>>(), ["app-frontend"]);
        // 404 (sem dependências) não é falha; 500 (docs) entra em `partial`.
        assert_eq!(o.partial, ["docs"]);
        assert!(o.vulnerabilities.is_none());

        let wrong = Target { url: url.clone(), token: "cix_outro".into() };
        let err = get_json(&service.client, &wrong, "/api/v1/repos/acme__pedidos/card").await.unwrap_err();
        assert_eq!(err.status, Some(401));
        assert!(!err.message.contains("cix_outro"));

        let other = Remote::parse("https://github.com/acme/outro.git").unwrap();
        let ProjectIndex::NotIndexed { remote } = service.fetch(&target, &other).await.unwrap() else {
            panic!("esperava fora do índice")
        };
        assert_eq!(remote, "acme/outro");
    }
}
