//! O pedido `code/overview` do contrato: o que um índice de código sabe do repositório de um projeto.
//!
//! Os resumos são escritos por modelos e os títulos vêm da wiki: é tudo dado. Só entram os campos conhecidos, com teto de
//! tamanho e de quantidade, e os links só `http(s)`, sem usuário no endereço.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Capability, Providers, Remote};
use crate::git::CommitDistance;
use crate::integrations::{IntegrationError, ProjectRef, ProviderId};

const MAX_ITEMS: usize = 8;
const MAX_LIBS: usize = 10;
const MAX_ENTRYPOINTS: usize = 5;
const MAX_IDS: usize = 5;
const MAX_OWNERS: usize = 10;
const MAX_TAGS: usize = 12;
const MAX_SUMMARY: usize = 1200;
const MAX_TEXT: usize = 300;
const MAX_VERSION: usize = 100;
const MAX_WORD: usize = 40;
const MAX_URL: usize = 2000;
/// As seções que podem faltar.
const SECTIONS: [&str; 4] = ["card", "central_files", "docs", "vulnerabilities"];

/// `GET /api/projects/{id}/code`.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ProjectCode {
    /// Nenhum plugin ligado conhece o código deste projeto.
    Disabled,
    /// `provider`: o nome do índice, para a tela.
    NotConfigured { provider: String, problem: String },
    /// O projeto não tem o remote de um provedor conhecido.
    NoRemote,
    NotIndexed { provider: String, remote: String },
    Indexed(Box<CodeOverview>),
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CodeOverview {
    /// O nome do índice, para a tela.
    pub provider: String,
    pub server: Option<String>,
    pub repo: CodeRepo,
    /// HEAD local contra o commit indexado; `None` quando o clone não tem esse commit.
    pub local: Option<CommitDistance>,
    pub entrypoints: Vec<String>,
    pub central_files: Vec<CodeFile>,
    pub docs: Vec<CodeDoc>,
    pub docs_total: u64,
    /// Páginas geradas das especificações OpenAPI, contadas à parte.
    pub api_pages: u64,
    pub uses: u64,
    /// Repos que usam este, ligados aos projetos locais quando houver.
    pub used_by: Vec<CodeDependent>,
    pub used_by_total: u64,
    /// Bibliotecas internas que este repo usa numa versão anterior à última.
    pub outdated: Vec<OutdatedLib>,
    pub vulnerabilities: Option<Vulnerabilities>,
    /// Seções que não vieram (erro do serviço); o resto vale.
    pub partial: Vec<String>,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CodeRepo {
    pub name: String,
    pub display_name: String,
    pub status: Option<String>,
    pub language: Option<String>,
    pub layer: Option<String>,
    pub owners: Vec<String>,
    pub summary: Option<String>,
    pub tags: Vec<String>,
    /// O resumo é de um commit anterior ao indexado.
    pub card_stale: bool,
    pub commit: Option<String>,
    pub indexed_at: Option<String>,
    pub default_branch: Option<String>,
    pub files: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CodeFile {
    pub path: String,
    pub callers: u64,
    pub files: u64,
    pub symbol: Option<String>,
    pub line: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CodeDoc {
    pub title: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CodeDependent {
    pub name: String,
    pub display_name: String,
    /// Projeto cadastrado no agent-vision com o mesmo repositório (pelo remote do git).
    pub project_id: Option<Uuid>,
    pub project_name: Option<String>,
    pub libs: Vec<LibUse>,
    #[serde(skip)]
    owner: Option<String>,
    #[serde(skip)]
    repo: String,
}

/// Uma lib interna usada por um repo: a versão dele e a última publicada.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct LibUse {
    pub lib: String,
    pub version: Option<String>,
    pub latest: Option<String>,
    pub behind: bool,
    /// Onde a versão é declarada (manifesto), no repo que usa.
    pub path: Option<String>,
    pub line: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct OutdatedLib {
    /// Repo que publica a lib.
    pub repo: String,
    #[serde(flatten)]
    pub lib: LibUse,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Vulnerabilities {
    pub critical: u64,
    pub high: u64,
    pub medium: u64,
    pub low: u64,
    /// A cópia que o índice tem está velha.
    pub stale: bool,
    pub fetched_at: Option<String>,
    pub project_url: Option<String>,
    pub libs: Vec<VulnerableLib>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct VulnerableLib {
    pub lib: String,
    pub version: Option<String>,
    pub worst: Option<String>,
    pub ids: Vec<String>,
}

fn text(value: &Value, max: usize) -> Option<String> {
    let clean: String = value.as_str()?.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).take(max + 1).collect();
    let clean = clean.trim();
    let cut = clean.chars().count() > max;
    let mut out: String = clean.chars().take(max).collect();
    if cut {
        out.push('…');
    }
    (!out.is_empty()).then_some(out)
}

fn link(value: &Value) -> Option<String> {
    let url = value.as_str()?.trim();
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let plain = !authority.is_empty() && !authority.contains('@') && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    (plain && url.len() <= MAX_URL).then(|| url.to_owned())
}

/// Os itens que `read` aceita, até o teto.
fn list<T>(value: &Value, max: usize, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    value.as_array().into_iter().flatten().filter_map(read).take(max).collect()
}

fn lib(value: &Value) -> Option<LibUse> {
    Some(LibUse {
        lib: text(&value["lib"], MAX_TEXT)?,
        version: text(&value["version"], MAX_VERSION),
        latest: text(&value["latest"], MAX_VERSION),
        behind: value["behind"] == true,
        path: text(&value["path"], MAX_TEXT),
        line: value["line"].as_u64(),
    })
}

fn dependent(value: &Value) -> Option<CodeDependent> {
    let name = text(&value["name"], MAX_TEXT)?;
    let repo = text(&value["repo"], MAX_TEXT).unwrap_or_else(|| name.clone());
    Some(CodeDependent {
        display_name: text(&value["display_name"], MAX_TEXT).unwrap_or_else(|| repo.clone()),
        name,
        project_id: None,
        project_name: None,
        libs: list(&value["libs"], MAX_LIBS, lib),
        owner: text(&value["owner"], MAX_TEXT),
        repo,
    })
}

fn vulnerabilities(value: &Value) -> Option<Vulnerabilities> {
    value.as_object()?;
    let count = |key: &str| value[key].as_u64().unwrap_or_default();
    Some(Vulnerabilities {
        critical: count("critical"),
        high: count("high"),
        medium: count("medium"),
        low: count("low"),
        stale: value["stale"] == true,
        fetched_at: text(&value["fetched_at"], MAX_WORD),
        project_url: link(&value["project_url"]),
        libs: list(&value["libs"], MAX_LIBS, |lib| {
            Some(VulnerableLib {
                lib: text(&lib["lib"], MAX_TEXT)?,
                version: text(&lib["version"], MAX_VERSION),
                worst: text(&lib["worst"], MAX_WORD),
                ids: list(&lib["ids"], MAX_IDS, |id| text(id, 60)),
            })
        }),
    })
}

/// A resposta conferida. `None`: sem o nome do repositório, não há o que mostrar.
fn parse(provider: &str, value: &Value) -> Option<CodeOverview> {
    let count = |value: &Value| value.as_u64().unwrap_or_default();
    let repo = &value["repo"];
    let name = text(&repo["name"], MAX_TEXT)?;
    let words = |value: &Value, max: usize| list(value, max, |word| text(word, MAX_TEXT));
    let used_by = list(&value["used_by"], MAX_ITEMS, dependent);
    let docs = list(&value["docs"], MAX_ITEMS, |doc| Some(CodeDoc { title: text(&doc["title"], MAX_TEXT)?, url: link(&doc["url"]) }));
    Some(CodeOverview {
        provider: provider.to_owned(),
        server: link(&value["server"]),
        repo: CodeRepo {
            display_name: text(&repo["display_name"], MAX_TEXT).unwrap_or_else(|| name.clone()),
            name,
            status: text(&repo["status"], MAX_WORD),
            language: text(&repo["language"], MAX_WORD),
            layer: text(&repo["layer"], MAX_WORD),
            owners: words(&repo["owners"], MAX_OWNERS),
            summary: text(&repo["summary"], MAX_SUMMARY),
            tags: words(&repo["tags"], MAX_TAGS),
            card_stale: repo["card_stale"] == true,
            commit: text(&repo["commit"], MAX_WORD),
            indexed_at: text(&repo["indexed_at"], MAX_WORD),
            default_branch: text(&repo["default_branch"], MAX_VERSION),
            files: count(&repo["files"]),
        },
        local: None,
        entrypoints: words(&value["entrypoints"], MAX_ENTRYPOINTS),
        central_files: list(&value["central_files"], MAX_ITEMS, |file| {
            Some(CodeFile {
                path: text(&file["path"], MAX_TEXT)?,
                callers: count(&file["callers"]),
                files: count(&file["files"]),
                symbol: text(&file["symbol"], MAX_TEXT),
                line: file["line"].as_u64(),
            })
        }),
        docs_total: count(&value["docs_total"]).max(docs.len() as u64),
        docs,
        api_pages: count(&value["api_pages"]),
        uses: count(&value["uses"]),
        used_by_total: count(&value["used_by_total"]).max(used_by.len() as u64),
        used_by,
        outdated: list(&value["outdated"], MAX_ITEMS, |row| Some(OutdatedLib { repo: text(&row["repo"], MAX_TEXT).unwrap_or_default(), lib: lib(row)? })),
        vulnerabilities: vulnerabilities(&value["vulnerabilities"]),
        partial: SECTIONS.iter().filter(|section| list(&value["partial"], 16, |v| v.as_str().map(str::to_owned)).iter().any(|p| p == *section)).map(|s| (*s).to_owned()).collect(),
        fetched_at: Utc::now(),
    })
}

/// Pergunta ao provedor. `Ok(None)`: o repositório não está no índice.
pub async fn overview(providers: &Providers, provider: &ProviderId, project: &ProjectRef, remote: &Remote) -> Result<Option<CodeOverview>, IntegrationError> {
    let label = providers.get(provider).map(|p| p.label).unwrap_or_default();
    let params = json!({ "project": super::project_value(project, Some(remote)) });
    let reply = providers.call(provider, Capability::CodeInsights, "code/overview", params).await?;
    if reply["overview"].is_null() {
        return Ok(None);
    }
    let found = parse(&label, &reply["overview"]);
    found.map(Some).ok_or_else(|| IntegrationError::Service(format!("{label}: resposta fora do formato, sem o nome do repositório")))
}

/// Liga cada dependente ao projeto local com o mesmo repositório (menos o próprio projeto).
pub fn link_projects(used_by: &mut [CodeDependent], projects: &[(Uuid, String, Remote)], current: Uuid) {
    for dependent in used_by {
        let same = |remote: &Remote| {
            remote.repo.eq_ignore_ascii_case(&dependent.repo)
                && dependent.owner.as_ref().is_none_or(|owner| remote.owner.eq_ignore_ascii_case(owner))
        };
        if let Some((id, name, _)) = projects.iter().find(|(id, _, remote)| *id != current && same(remote)) {
            dependent.project_id = Some(*id);
            dependent.project_name = Some(name.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_passam_os_campos_conhecidos_dentro_dos_tetos() {
        let doc = |title: &str, url: Value| json!({ "title": title, "url": url });
        let raw = json!({
            "server": "https://indice", "extra": "<script>",
            "repo": { "name": "acme__app", "summary": "a".repeat(5_000), "owners": ["time", 3, " "], "files": -1 },
            "central_files": [{ "callers": 2 }, { "path": "a.rs", "callers": 2 }],
            "docs": [doc("ok", json!("http://wiki/x")), doc("script", json!("javascript:alert(1)")), doc("login", json!("https://u:p@wiki")), doc("", json!(null))],
            "used_by": (0..50).map(|n| json!({ "name": format!("r{n}") })).collect::<Vec<_>>(),
            "partial": ["docs", "outra"],
        });
        let found = parse("Índice", &raw).unwrap();
        assert_eq!(found.repo.summary.unwrap().chars().count(), MAX_SUMMARY + 1);
        assert_eq!((found.repo.display_name.as_str(), found.repo.owners, found.repo.files), ("acme__app", vec!["time".to_owned()], 0));
        assert_eq!(found.central_files.len(), 1);
        let urls: Vec<_> = found.docs.iter().map(|d| d.url.as_deref()).collect();
        assert_eq!(urls, [Some("http://wiki/x"), None, None], "só http(s), sem usuário");
        assert_eq!((found.used_by.len(), found.used_by_total), (MAX_ITEMS, MAX_ITEMS as u64));
        assert_eq!(found.partial, ["docs"]);
        assert!(parse("Índice", &json!({ "repo": {} })).is_none());
    }

    #[test]
    fn liga_quem_usa_aos_projetos_locais() {
        let remote = |owner: &str, repo: &str| Remote {
            provider: ProviderId::new("github").unwrap(), host: "github.com".into(), owner: owner.into(), repo: repo.into(),
            label: String::new(), url: String::new(),
        };
        let row = |owner: Value, repo: &str| dependent(&json!({ "name": format!("x__{repo}"), "owner": owner, "repo": repo })).unwrap();
        let mut used_by = vec![row(json!("acme"), "app-backend"), row(json!("outra"), "app-backend"), row(Value::Null, "Pedidos"), row(Value::Null, "app-backend")];
        let (current, backend) = (Uuid::new_v4(), Uuid::new_v4());
        let projects = [(current, "pedidos".to_owned(), remote("acme", "pedidos")), (backend, "backend".to_owned(), remote("ACME", "App-Backend"))];
        link_projects(&mut used_by, &projects, current);
        let ids: Vec<_> = used_by.iter().map(|d| d.project_id).collect();
        assert_eq!(ids, [Some(backend), None, None, Some(backend)], "outro dono é outro repo, e o próprio projeto não conta");
        assert_eq!(used_by[0].project_name.as_deref(), Some("backend"));
    }
}
