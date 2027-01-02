//! Os pedidos `pulls/*`, `issues/view` e `repos/status` do contrato: monta o pedido e confere a resposta.
//!
//! O número, o SHA e a branch que voltam entram em endereços, commits e no banco: fora do formato, a resposta inteira é
//! recusada. Título e nomes de check são texto de terceiros, com teto e sem controles.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Capability, Files, LinkKind, Providers, Remote};
use crate::bots::PublishedState;
use crate::bots::publish::ChangedFile;
use crate::integrations::{CiState, IntegrationError, ProviderId, RepoLinks, RepoStatus, untrusted};
use crate::model::{PullCheck, PullChecks, PullMerge, PullReview, PullSize, PullStanding};

type Result<T> = std::result::Result<T, IntegrationError>;

/// Pull requests por lista.
pub const MAX_PULLS: usize = 30;
/// Quantos checks com falha a tarefa guarda.
pub const MAX_FAILING: usize = 20;
const MAX_TITLE_CHARS: usize = 300;
/// O que se aceita ler para editar. Folgado: o teto de cada serviço é menor.
const MAX_TITLE_READ: usize = 1_000;
const MAX_BODY_READ: usize = 200_000;
const MAX_REF_CHARS: usize = 255;
/// Issues que um pull request fecha.
const MAX_CLOSES: usize = 50;

/// Um repositório num provedor.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RepoId {
    pub provider: ProviderId,
    pub host: String,
    pub owner: String,
    pub repo: String,
}

impl From<&Remote> for RepoId {
    fn from(r: &Remote) -> Self {
        Self { provider: r.provider.clone(), host: r.host.clone(), owner: r.owner.clone(), repo: r.repo.clone() }
    }
}

impl RepoId {
    pub fn full(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }

    /// O mesmo repositório: os serviços não diferenciam maiúsculas.
    pub fn same(&self, other: &Self) -> bool {
        self.provider == other.provider && self.host.eq_ignore_ascii_case(&other.host) && self.full().to_lowercase() == other.full().to_lowercase()
    }

    fn value(&self) -> Value {
        json!({ "host": self.host, "owner": self.owner, "repo": self.repo })
    }
}

/// O que o provedor diz de um pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullView {
    pub number: u32,
    pub title: Option<String>,
    pub state: PublishedState,
    /// A branch e o commit de onde ele sai.
    pub branch: String,
    pub commit: String,
    /// A branch está no mesmo repositório do destino (não é de um fork).
    pub same_repo: bool,
    pub created_at: Option<DateTime<Utc>>,
    /// Só em [`view`].
    pub checks: Option<PullChecks>,
    /// Por que os checks não vieram (o login não pode lê-los). O resto do pull request vale.
    pub checks_error: Option<String>,
    /// Só em [`view`], e só se o provedor diz.
    pub standing: Option<PullStanding>,
    /// Só em [`view`]. Incompleto, fica de fora.
    pub size: Option<PullSize>,
    pub closes: Vec<(RepoId, u32)>,
}

impl PullView {
    /// Como a API o mostra a quem lê os pull requests de um projeto.
    pub fn to_value(&self) -> Value {
        let closes: Vec<Value> = self.closes.iter().map(|(repo, number)| json!({ "repo": repo.full(), "number": number })).collect();
        json!({
            "number": self.number, "title": self.title, "state": self.state, "branch": self.branch, "commit": self.commit,
            "same_repo": self.same_repo, "created_at": self.created_at, "checks": self.checks, "checks_error": self.checks_error,
            "standing": self.standing, "size": self.size, "closes": closes,
        })
    }
}

/// Nome de branch ou tag que pode ir num caminho da API: sem espaço, `..`, `-` no começo nem caracteres de URL.
pub fn valid_ref_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_REF_CHARS
        && !name.starts_with(['-', '/'])
        && !name.ends_with('/')
        && !name.contains("..")
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'+'))
}

/// SHA de commit em hexadecimal, inteiro.
pub fn valid_sha(sha: &str) -> bool {
    (40..=64).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

fn malformed(what: &str) -> IntegrationError {
    IntegrationError::Service(format!("resposta do provedor fora do formato: {what}"))
}

fn number(value: &Value) -> Option<u32> {
    value.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
}

fn state(value: &Value) -> Result<PublishedState> {
    match value.as_str() {
        Some("open") => Ok(PublishedState::Open),
        Some("merged") => Ok(PublishedState::Merged),
        Some("closed") => Ok(PublishedState::Closed),
        _ => Err(malformed("estado desconhecido")),
    }
}

fn title(value: &Value) -> Option<String> {
    let text = value.as_str()?.replace(char::is_control, " ");
    let text: String = text.trim().chars().take(MAX_TITLE_CHARS).collect();
    (!text.is_empty()).then_some(text)
}

fn checks(value: &Value) -> PullChecks {
    let count = |key: &str| value[key].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or_default();
    let failing = value["failing"].as_array().into_iter().flatten().take(MAX_FAILING).map(|check| PullCheck {
        name: untrusted::label(&check["name"]).unwrap_or_else(|| "check".into()),
        url: Some(untrusted::url(&check["url"])).filter(|url| !url.is_empty()),
    });
    PullChecks { passed: count("passed"), pending: count("pending"), failed: count("failed"), failing: failing.collect() }
}

/// Valor desconhecido fica de fora. "Pronto" não convive com rascunho, check com falha nem mudança pedida, mesmo que o
/// repositório deixe mesclar assim.
fn standing(value: &Value, checks: Option<&PullChecks>) -> PullStanding {
    let draft = value["draft"].as_bool().unwrap_or(false);
    let review = PullReview::deserialize(&value["review"]).ok();
    let held = draft || review == Some(PullReview::ChangesRequested) || checks.is_some_and(|c| c.failed > 0);
    let merge = PullMerge::deserialize(&value["merge"]).ok().filter(|merge| *merge != PullMerge::Ready || !held);
    PullStanding { draft, merge, review }
}

fn pull(value: &Value, repo: &RepoId) -> Result<PullView> {
    let closes = value["closes"].as_array().into_iter().flatten().take(MAX_CLOSES).filter_map(|issue| {
        let text = |key: &str| issue[key].as_str().filter(|t| t.split('/').all(super::rules::valid_part)).map(str::to_owned);
        Some((RepoId { provider: repo.provider.clone(), host: repo.host.clone(), owner: text("owner")?, repo: text("repo")? }, number(&issue["number"])?))
    });
    let checks = value["checks"].is_object().then(|| checks(&value["checks"]));
    Ok(PullView {
        number: number(&value["number"]).ok_or_else(|| malformed("número do pull request"))?,
        title: title(&value["title"]),
        state: state(&value["state"])?,
        // Qualquer nome que o git aceita (`feat/#123-x`, `correção`): quem põe a branch num caminho usa `valid_ref_name`.
        branch: value["branch"].as_str().filter(|b| !b.is_empty() && b.chars().count() <= MAX_REF_CHARS && !b.chars().any(char::is_control)).ok_or_else(|| malformed("branch do pull request"))?.to_owned(),
        commit: value["commit"].as_str().filter(|c| valid_sha(c)).ok_or_else(|| malformed("commit do pull request"))?.to_ascii_lowercase(),
        same_repo: value["same_repo"].as_bool().unwrap_or(false),
        created_at: value["created_at"].as_str().and_then(|at| at.parse().ok()),
        standing: value["standing"].is_object().then(|| standing(&value["standing"], checks.as_ref())),
        size: PullSize::deserialize(&value["size"]).ok(),
        checks,
        checks_error: untrusted::label(&value["checks_error"]),
        closes: closes.collect(),
    })
}

/// O pull request com os checks do último commit e as issues que ele fecha.
pub async fn view(providers: &Providers, capability: Capability, repo: &RepoId, wanted: u32) -> Result<PullView> {
    let reply = providers.call(&repo.provider, capability, "pulls/view", json!({ "repo": repo.value(), "number": wanted })).await?;
    let found = pull(&reply["pull"], repo)?;
    if found.number == wanted { Ok(found) } else { Err(malformed("veio outro pull request")) }
}

/// Os pull requests abertos (ou os mesclados) que saem de `branch`, no mesmo repositório. Um plugin que não conhece `state`
/// devolve os abertos: vale o estado de cada um na resposta.
pub async fn find(providers: &Providers, repo: &RepoId, branch: &str, merged: bool) -> Result<Vec<PullView>> {
    let (state, wanted) = if merged { ("merged", PublishedState::Merged) } else { ("open", PublishedState::Open) };
    let params = json!({ "repo": repo.value(), "branch": branch, "state": state });
    let reply = providers.call(&repo.provider, Capability::Pulls, "pulls/find", params).await?;
    let list = reply["pulls"].as_array().ok_or_else(|| malformed("lista de pull requests"))?;
    let found = list.iter().map(|value| pull(value, repo)).collect::<Result<Vec<_>>>()?;
    Ok(found.into_iter().filter(|p| p.same_repo && p.branch == branch && p.state == wanted).collect())
}

/// Os abertos (ou os mesclados), os mexidos por último primeiro. O que veio fora do formato fica de fora.
pub async fn list(providers: &Providers, repo: &RepoId, merged: bool) -> Result<Vec<PullView>> {
    let wanted = if merged { "merged" } else { "open" };
    let params = json!({ "repo": repo.value(), "state": wanted, "limit": MAX_PULLS });
    let reply = providers.call(&repo.provider, Capability::Pulls, "pulls/list", params).await?;
    let list = reply["pulls"].as_array().ok_or_else(|| malformed("lista de pull requests"))?;
    Ok(list.iter().filter_map(|value| pull(value, repo).ok()).take(MAX_PULLS).collect())
}

/// Título e estado de uma issue.
pub async fn issue(providers: &Providers, repo: &RepoId, number: u32) -> Result<(Option<String>, PublishedState)> {
    let reply = providers.call(&repo.provider, Capability::Links, "issues/view", json!({ "repo": repo.value(), "number": number })).await?;
    Ok((title(&reply["title"]), state(&reply["state"])?))
}

/// O que publicar.
pub struct Publish<'a> {
    /// O pull request que já existe: a branch dele é atualizada e nenhum outro é aberto.
    pub number: Option<u32>,
    pub branch: &'a str,
    pub title: &'a str,
    pub message: &'a str,
    pub body: &'a str,
    pub files: Vec<ChangedFile>,
    /// O commit cuja árvore os arquivos alteram: o de onde a worktree parte. Precisa estar no provedor.
    pub start: &'a str,
    /// A branch que recebe o pull request novo. Sem ela, a padrão do repositório.
    pub base: Option<&'a str>,
    /// O pai do commit novo: o mesmo, na primeira publicação; depois, o commit publicado antes.
    pub parent: &'a str,
    /// Onde a branch precisa estar para poder andar. Em outro commit, a publicação é recusada.
    pub expected: Option<&'a str>,
    /// Refaz a branch mesmo sem descender do que está lá. Só com o pedido do usuário, que já viu o aviso.
    pub rebuild: bool,
}

pub struct Published {
    pub number: u32,
    pub url: String,
    pub commit: String,
}

/// Publica os arquivos numa branch e abre o pull request. O conteúdo vai por referência: o plugin não o recebe.
pub async fn publish(providers: &Providers, repo: &RepoId, request: Publish<'_>) -> Result<Published> {
    let host = providers.host().ok_or_else(|| IntegrationError::NotConfigured(repo.provider.to_string()))?;
    let mut stored = Files::new(host, repo.provider.clone());
    let files: Vec<Value> = request.files.into_iter()
        .map(|f| {
            // O SHA do blob no git: o provedor sabe se o arquivo já está lá sem ver o conteúdo.
            let blob = f.content.as_ref().and_then(|bytes| git2::Oid::hash_object(git2::ObjectType::Blob, bytes).ok()).map(|id| id.to_string());
            json!({ "path": f.path, "executable": f.executable, "blob": blob, "file": f.content.map(|bytes| stored.put(bytes)) })
        })
        .collect();
    let params = json!({
        "repo": repo.value(), "number": request.number, "branch": request.branch, "title": request.title, "message": request.message,
        "body": request.body, "files": files, "start": request.start, "base": request.base, "parent": request.parent, "expected": request.expected,
        "rebuild": request.rebuild,
    });
    let reply = providers.call(&repo.provider, Capability::Pulls, "pulls/publish", params).await?;
    let number = number(&reply["number"]).filter(|n| request.number.is_none_or(|asked| asked == *n)).ok_or_else(|| malformed("número do pull request"))?;
    Ok(Published {
        number,
        // O endereço sai da regra do provedor; o que ele mandou só vale se ele não declara uma.
        url: Some(super::rules::link_url(&repo.provider, LinkKind::Pull, &repo.host, &repo.owner, &repo.repo, number))
            .filter(|url| !url.is_empty()).unwrap_or_else(|| untrusted::url(&reply["url"])),
        commit: reply["commit"].as_str().filter(|c| valid_sha(c)).ok_or_else(|| malformed("commit publicado"))?.to_ascii_lowercase(),
    })
}

/// O título e a descrição de um pull request, como estão no serviço.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullWords {
    pub title: String,
    pub body: String,
}

/// O texto volta ao serviço em `expected`, para comparar: não é cortado nem limpo, só recusado se passar do teto.
fn words(value: &Value) -> Result<PullWords> {
    let text = |key: &str, max: usize| value[key].as_str().filter(|t| t.chars().count() <= max).map(str::to_owned);
    Ok(PullWords {
        title: text("title", MAX_TITLE_READ).ok_or_else(|| malformed("título do pull request"))?,
        body: text("body", MAX_BODY_READ).ok_or_else(|| malformed("descrição do pull request"))?,
    })
}

/// O título e a descrição de agora.
pub async fn text(providers: &Providers, repo: &RepoId, number: u32) -> Result<PullWords> {
    words(&providers.call(&repo.provider, Capability::Pulls, "pulls/text", json!({ "repo": repo.value(), "number": number })).await?)
}

/// Troca o título, a descrição ou os dois. O que não vem fica como está, e o provedor recusa se `seen` não é mais o que
/// está lá. Devolve como ficou.
pub async fn edit(providers: &Providers, repo: &RepoId, number: u32, title: Option<&str>, body: Option<&str>, seen: &PullWords) -> Result<PullWords> {
    let params = json!({ "repo": repo.value(), "number": number, "title": title, "body": body, "expected": seen });
    words(&providers.call(&repo.provider, Capability::Pulls, "pulls/edit", params).await?)
}

/// O resumo dos repositórios, na ordem do pedido. O que falhou vem com `error`.
pub async fn status(providers: &Providers, repos: &[(Uuid, Remote)]) -> Vec<RepoStatus> {
    let mut out: Vec<RepoStatus> = repos.iter()
        .map(|(project_id, r)| RepoStatus { project_id: *project_id, repo: format!("{}/{}", r.owner, r.repo), url: r.url.clone(), ..RepoStatus::default() })
        .collect();
    // Um pedido por servidor, ao mesmo tempo: um que não responde (a VPN caiu) não leva os outros junto.
    let mut calls = tokio::task::JoinSet::new();
    let Some(host) = providers.host() else { return out };
    for info in providers.with(Capability::RepoStatus) {
        let mut hosts: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (at, (_, remote)) in repos.iter().enumerate().filter(|(_, (_, remote))| remote.provider == info.id) {
            hosts.entry(&remote.host).or_default().push(at);
        }
        for asked in hosts.into_values() {
            let list: Vec<Value> = asked.iter().map(|at| {
                let mut value = RepoId::from(&repos[*at].1).value();
                value["id"] = json!(at);
                value
            }).collect();
            let (host, id) = (host.clone(), info.id.clone());
            calls.spawn(crate::origin::carry(async move {
                (asked, host.call(&id, "repos/status", json!({ "repos": list })).await)
            }));
        }
    }
    while let Some(done) = calls.join_next().await {
        let Ok((asked, reply)) = done else { continue };
        for at in asked {
            let status = &mut out[at];
            let found = match &reply {
                Ok(reply) => reply["repos"].as_array().and_then(|list| list.iter().find(|r| r["id"].as_u64() == Some(at as u64))),
                Err(e) => {
                    status.error = Some(e.to_string());
                    continue;
                }
            };
            match found {
                Some(found) => fill_status(status, found),
                None => status.error = Some("repositório ausente na resposta".into()),
            }
        }
    }
    out
}

fn fill_status(status: &mut RepoStatus, found: &Value) {
    let count = |key: &str| found[key].as_u64().unwrap_or_default();
    let https = |value: &Value| Some(untrusted::url(value)).filter(|url| !url.is_empty());
    let link = |key: &str| https(&found[key]);
    let page = |key: &str| https(&found["links"][key]);
    status.repo = untrusted::label(&found["repo"]).unwrap_or_else(|| status.repo.clone());
    status.url = link("url").unwrap_or_else(|| status.url.clone());
    status.default_branch = found["default_branch"].as_str().filter(|b| valid_ref_name(b)).map(str::to_owned);
    status.ci = serde_json::from_value(found["ci"].clone()).unwrap_or(CiState::None);
    status.ci_url = link("ci_url");
    status.open_prs = count("open_prs");
    status.my_prs = count("my_prs");
    status.my_prs_failing = count("my_prs_failing");
    status.review_requested = count("review_requested");
    status.open_issues = count("open_issues");
    status.pushed_at = found["pushed_at"].as_str().filter(|at| at.parse::<DateTime<Utc>>().is_ok()).map(str::to_owned);
    status.links = RepoLinks {
        open_prs: page("open_prs"),
        my_prs: page("my_prs"),
        my_prs_failing: page("my_prs_failing"),
        review_requested: page("review_requested"),
        open_issues: page("open_issues"),
    };
    status.error = found["error"].as_str().map(|e| e.chars().take(600).collect());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> RepoId {
        RepoId { provider: ProviderId::new("github").unwrap(), host: "github.com".into(), owner: "acme".into(), repo: "app".into() }
    }

    fn value() -> Value {
        json!({ "number": 7, "title": " Token\nde 1 h ", "state": "open", "branch": "av/x", "commit": "A".repeat(40), "same_repo": true,
            "created_at": "2026-12-01T00:00:00Z", "checks": { "passed": 1, "failed": 2, "failing": [{ "name": "CI", "url": "https://ci/1" }, { "url": "javascript:1" }] },
            "closes": [{ "owner": "acme", "repo": "web", "number": 1 }, { "owner": "..", "repo": "x", "number": 2 }, { "owner": "a", "repo": "b", "number": 0 }] })
    }

    #[test]
    fn pronto_para_mesclar_nao_convive_com_o_que_trava() {
        let read = |standing: Value, failed: u32| {
            let mut value = value();
            value["standing"] = standing;
            value["checks"] = json!({ "passed": 1, "failed": failed });
            pull(&value, &repo()).unwrap().standing
        };
        let merge = |standing: Value, failed: u32| read(standing, failed).unwrap().merge;
        assert_eq!(merge(json!({ "merge": "ready", "review": "approved" }), 0), Some(PullMerge::Ready));
        assert_eq!(merge(json!({ "merge": "ready" }), 1), None);
        assert_eq!(merge(json!({ "merge": "ready", "draft": true }), 0), None);
        assert_eq!(merge(json!({ "merge": "ready", "review": "changes_requested" }), 0), None);
        assert_eq!(merge(json!({ "merge": "conflict", "draft": true }), 1), Some(PullMerge::Conflict));
        assert_eq!(read(json!({ "merge": "talvez", "review": 3 }), 0), Some(PullStanding::default()), "o desconhecido fica de fora");
        assert_eq!(read(Value::Null, 0), None, "o provedor que não diz nada");
    }

    #[test]
    fn le_o_pull_request_so_no_formato_do_contrato() {
        let found = pull(&value(), &repo()).unwrap();
        assert_eq!((found.title.as_deref(), found.commit.as_str(), found.same_repo), (Some("Token de 1 h"), "a".repeat(40).as_str(), true));
        assert_eq!(found.closes.iter().map(|(repo, n)| (repo.full(), *n)).collect::<Vec<_>>(), [("acme/web".to_owned(), 1)]);
        assert_eq!(found.size, None, "o provedor que não diz o tamanho");
        for (size, expected) in [(json!({ "additions": 5, "deletions": 0, "files": 2 }), Some(PullSize { additions: 5, deletions: 0, files: 2 })), (json!({ "additions": 5, "deletions": null, "files": -1 }), None)] {
            let mut value = value();
            value["size"] = size;
            assert_eq!(pull(&value, &repo()).unwrap().size, expected);
        }
        let checks = found.checks.unwrap();
        assert_eq!((checks.passed, checks.pending, checks.failed), (1, 0, 2));
        assert_eq!(checks.failing.iter().map(|c| (c.name.as_str(), c.url.as_deref())).collect::<Vec<_>>(), [("CI", Some("https://ci/1")), ("check", None)]);
        for (key, bad) in [("number", json!(0)), ("number", json!("7")), ("state", json!("draft")), ("branch", json!("")), ("branch", json!("a\nb")), ("commit", json!("abc")), ("commit", Value::Null)] {
            let mut value = value();
            value[key] = bad.clone();
            assert!(pull(&value, &repo()).is_err(), "{key}: {bad}");
        }
        // Nomes que o git aceita: o PR deles também tem gatilho e estado.
        for branch in ["feat/#123-login", "correção", "fix/a@b", "(x)"] {
            let mut value = value();
            value["branch"] = json!(branch);
            assert_eq!(pull(&value, &repo()).unwrap().branch, branch);
        }
    }

    #[test]
    fn estado_do_repositorio_descarta_o_que_nao_e_endereco_nem_data() {
        let mut status = RepoStatus { repo: "acme/app".into(), url: "https://github.com/acme/app".into(), ..RepoStatus::default() };
        fill_status(&mut status, &json!({ "url": "http://x", "ci": "novo", "ci_url": "javascript:1", "open_prs": 3, "pushed_at": "ontem", "default_branch": "a b", "error": null }));
        assert_eq!((status.repo.as_str(), status.url.as_str(), status.ci, status.open_prs), ("acme/app", "https://github.com/acme/app", CiState::None, 3));
        assert_eq!((status.ci_url, status.pushed_at, status.default_branch, status.error), (None, None, None, None));
    }
}
