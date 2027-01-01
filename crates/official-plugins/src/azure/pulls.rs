//! Os pull requests do Azure Repos: ler, listar, editar o texto e comentar. Publicar fica em [`super::publish`].
//!
//! - **O commit de um PR aberto sai da branch**, não de `lastMergeSourceCommit`: esse é o do último merge de teste, que o
//!   serviço refaz em segundo plano, e logo depois de um push ainda é o anterior.
//! - **Os checks vêm de três lugares:** as políticas de build e de status da branch de destino, os status postos no PR e os do
//!   commit. O mesmo check pode estar em mais de um, e conta uma vez. Se um dos três não vem, nenhum vale: uma parte dos
//!   checks pareceria todos.
//! - **`closes` não é preenchido:** concluir o PR só mexe num work item ligado se quem conclui pedir, e nem sempre o fecha.

use std::collections::{HashMap, HashSet};

use av_plugin_sdk::{Context, Error, HttpRequest, codes};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{API, CLOSED, PREVIEW, segment, send, values};
use crate::invalid;

/// Pull requests por lista, quando o pedido não diz.
pub(super) const LISTED: usize = 30;
/// O teto da descrição, em unidades UTF-16 ("up to 4000 characters").
pub(super) const DESCRIPTION: usize = 4000;
/// Quantos concluídos são lidos para achar os últimos: a ordem da lista não é a da conclusão.
const RECENT: usize = 100;
const RECENT_DAYS: i64 = 30;
const MAX_FAILING: usize = 20;
/// A política de build. As outras se reconhecem pelo que têm na configuração.
const BUILD_POLICY: &str = "0609b952-1397-4640-95ec-e00a01b2c241";
/// Mínimo de revisores e revisores obrigatórios.
const REVIEW_POLICIES: [&str; 2] = ["fa4e907d-c16b-4a4c-9dfa-4906e5d171dd", "fd2167ab-b0be-447a-8ec8-39368250530e"];

/// Um repositório pedido pelo daemon, conferido antes de entrar num endereço.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Repo {
    /// `https://dev.azure.com/org` ou `https://org.visualstudio.com`.
    pub org: String,
    pub project: String,
    pub name: String,
}

/// O nome de um projeto ou repositório aceita espaço e acento, mas nada que mude o endereço.
fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 256
        && !matches!(name, "." | "..")
        && !name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | '?' | '#' | '%' | '"' | '<' | '>' | '|' | '*' | ':'))
}

impl Repo {
    /// Em `dev.azure.com` o dono é `org/projeto`; em `org.visualstudio.com`, só o projeto.
    pub fn parse(value: &Value) -> Result<Self, Error> {
        let text = |key: &str| value[key].as_str().unwrap_or_default();
        let refused = || invalid("organização, projeto ou repositório do Azure DevOps inválido");
        let label = |org: &str| !org.is_empty() && org.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
        let (host, owner) = (text("host").to_ascii_lowercase(), text("owner"));
        let (org, project) = if host == "dev.azure.com" {
            let (org, project) = owner.split_once('/').ok_or_else(refused)?;
            (label(org).then(|| format!("https://{host}/{org}")), project)
        } else {
            (host.strip_suffix(".visualstudio.com").filter(|org| label(org)).map(|_| format!("https://{host}")), owner)
        };
        match org {
            Some(org) if valid_name(project) && valid_name(text("repo")) => {
                Ok(Self { org, project: project.to_owned(), name: text("repo").to_owned() })
            }
            _ => Err(refused()),
        }
    }

    pub fn full(&self) -> String {
        format!("{}/{}", self.project, self.name)
    }

    pub fn web(&self) -> String {
        format!("{}/{}/_git/{}", self.org, segment(&self.project), segment(&self.name))
    }

    /// Um pedido à API do repositório; `path` já traz a consulta, sem a versão. Vazio: o próprio repositório.
    pub fn call(&self, ctx: &Context, method: &str, path: &str, body: Option<Value>) -> Result<Value, Error> {
        let slash = if path.is_empty() || path.starts_with('?') { "" } else { "/" };
        let mark = if path.contains('?') { '&' } else { '?' };
        let mut request = HttpRequest::new(method, format!(
            "{}/{}/_apis/git/repositories/{}{slash}{path}{mark}{API}",
            self.org, segment(&self.project), segment(&self.name)
        ));
        request.json = body;
        Ok(send(ctx, &self.org, &request)?.json())
    }

    pub fn get(&self, ctx: &Context, path: &str) -> Result<Value, Error> {
        self.call(ctx, "GET", path, None)
    }

    /// Uma leitura de fora da API do git, no projeto.
    pub fn project_get(&self, ctx: &Context, path: &str) -> Result<Value, Error> {
        let url = format!("{}/{}/_apis/{path}", self.org, segment(&self.project));
        Ok(send(ctx, &self.org, &HttpRequest::new("GET", url))?.json())
    }

    /// Para onde a branch aponta. `None`: ela não existe.
    pub fn branch(&self, ctx: &Context, branch: &str) -> Result<Option<String>, Error> {
        // O filtro é pelo começo do nome.
        let found = self.get(ctx, &format!("refs?filter={}", segment(&format!("heads/{branch}"))))?;
        let name = format!("refs/heads/{branch}");
        listed(&found)?.iter().find(|r| r["name"] == name).map(|r| sha(&r["objectId"], branch)).transpose()
    }
}

/// A lista de uma resposta. Sem ela, a resposta não serve: vazia, diria que não há nada.
pub(super) fn listed(found: &Value) -> Result<&[Value], Error> {
    found["value"].as_array().map(Vec::as_slice).ok_or_else(|| Error::new("resposta do Azure DevOps fora do formato"))
}

pub(super) fn sha(value: &Value, what: &str) -> Result<String, Error> {
    value.as_str().filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_ascii_lowercase)
        .ok_or_else(|| Error::new(format!("o Azure DevOps não devolveu o SHA de {what}")))
}

fn same_repo(value: &Value) -> bool {
    value["forkSource"].is_null()
}

fn source_branch(value: &Value) -> Option<&str> {
    value["sourceRefName"].as_str()?.strip_prefix("refs/heads/")
}

/// O pull request no formato do protocolo; `None` se falta o essencial.
fn pull(value: &Value) -> Option<Value> {
    let state = match value["status"].as_str()? {
        "active" => "open",
        "completed" => "merged",
        "abandoned" => "closed",
        _ => return None,
    };
    Some(json!({
        "number": value["pullRequestId"].as_u64()?,
        "title": value["title"],
        "state": state,
        "branch": source_branch(value)?,
        "commit": value["lastMergeSourceCommit"]["commitId"],
        "same_repo": same_repo(value),
        "created_at": value["creationDate"],
    }))
}

fn raw(ctx: &Context, repo: &Repo, number: u64) -> Result<Value, Error> {
    if number == 0 {
        return Err(Error::with_code(codes::NOT_FOUND, "número inválido"));
    }
    repo.get(ctx, &format!("pullrequests/{number}"))
}

/// Põe no PR aberto o commit em que a branch está agora. A de um fork fica no outro repositório.
fn with_head(ctx: &Context, repo: &Repo, value: &Value, out: &mut Value) -> Result<(), Error> {
    if value["status"] == "active" && same_repo(value)
        && let Some(branch) = source_branch(value)
        && let Some(head) = repo.branch(ctx, branch)?
    {
        out["commit"] = json!(head);
    }
    Ok(())
}

pub(super) fn view(ctx: &Context, repo: &Repo, number: u64) -> Result<Value, Error> {
    let found = raw(ctx, repo, number)?;
    let mut out = pull(&found).ok_or_else(|| Error::new("pull request fora do formato"))?;
    with_head(ctx, repo, &found, &mut out)?;
    let commit = sha(&out["commit"], "commit do pull request")?;
    // Cada consulta é independente, e a tela espera pelas três.
    let (policies, on_pull, on_commit) = std::thread::scope(|scope| {
        let policies = scope.spawn(|| policies(ctx, repo, &found, number));
        let statuses = |path: String| repo.get(ctx, &path).and_then(|found| listed(&found).map(<[Value]>::to_vec));
        let on_pull = scope.spawn(move || statuses(format!("pullRequests/{number}/statuses")));
        let on_commit = statuses(format!("commits/{commit}/statuses?latestOnly=true"));
        let stopped = || Error::new("a consulta parou");
        (policies.join().unwrap_or_else(|_| Err(stopped())), on_pull.join().unwrap_or_else(|_| Err(stopped())), on_commit)
    });
    out["standing"] = standing(&found, policies.as_deref().ok());
    match (policies, on_pull, on_commit) {
        (Ok(policies), Ok(on_pull), Ok(on_commit)) => {
            out["checks"] = Checks::of(repo, &policies, &on_pull, &on_commit).value();
        }
        (policies, on_pull, on_commit) => {
            let why = policies.err().or(on_pull.err()).or(on_commit.err()).map(|e| e.message).unwrap_or_default();
            out["checks_error"] = json!(why.chars().take(200).collect::<String>());
        }
    }
    Ok(out)
}

/// Os abertos, ou os concluídos, que saem da branch.
pub(super) fn find(ctx: &Context, repo: &Repo, branch: &str, merged: bool) -> Result<Vec<Value>, Error> {
    let name = segment(&format!("refs/heads/{branch}"));
    let status = if merged { "completed" } else { "active" };
    let found = repo.get(ctx, &format!("pullrequests?searchCriteria.status={status}&searchCriteria.sourceRefName={name}"))?;
    listed(&found)?.iter().filter(|value| same_repo(value)).filter_map(|value| Some((value, pull(value)?)))
        .map(|(value, mut out)| with_head(ctx, repo, value, &mut out).map(|()| out))
        .collect()
}

/// Os abertos, ou os concluídos do último mês, os mais recentes primeiro.
pub(super) fn list(ctx: &Context, repo: &Repo, merged: bool, limit: usize) -> Result<Vec<Value>, Error> {
    if !merged {
        let found = repo.get(ctx, &format!("pullrequests?searchCriteria.status=active&$top={limit}"))?;
        return Ok(listed(&found)?.iter().filter_map(pull).collect());
    }
    let since = (chrono::Utc::now() - chrono::Duration::days(RECENT_DAYS)).format("%Y-%m-%d");
    let found = repo.get(ctx, &format!(
        "pullrequests?searchCriteria.status=completed&searchCriteria.queryTimeRangeType=closed&searchCriteria.minTime={since}&$top={RECENT}"
    ))?;
    let mut all: Vec<&Value> = listed(&found)?.iter().collect();
    // As datas são ISO em UTC: a ordem do texto é a do tempo.
    all.sort_by_key(|value| std::cmp::Reverse(value["closedDate"].as_str().unwrap_or_default()));
    Ok(all.into_iter().filter_map(pull).take(limit).collect())
}

// ------------------------------------------------- políticas e checks

/// As avaliações das políticas ligadas que valem para o PR.
pub(super) fn policies(ctx: &Context, repo: &Repo, pull: &Value, number: u64) -> Result<Vec<Value>, Error> {
    let project = pull["repository"]["project"]["id"].as_str().and_then(|id| Uuid::try_parse(id).ok())
        .ok_or_else(|| Error::new("o Azure DevOps não devolveu o projeto do pull request"))?;
    let artifact = segment(&format!("vstfs:///CodeReview/CodeReviewId/{}/{number}", project.hyphenated()));
    let found = repo.project_get(ctx, &format!("policy/evaluations?artifactId={artifact}&{PREVIEW}"))?;
    let applies = |p: &&Value| {
        let configuration = &p["configuration"];
        p["status"] != "notApplicable" && configuration["isEnabled"] != false && configuration["isDeleted"] != true
    };
    Ok(listed(&found)?.iter().filter(applies).cloned().collect())
}

fn type_is(policy: &Value, id: &str) -> bool {
    policy["configuration"]["type"]["id"].as_str().is_some_and(|found| found.eq_ignore_ascii_case(id))
}

/// O que falta para concluir. Sem as políticas não dá para dizer que está pronto, nem que a revisão feita basta.
fn standing(pull: &Value, policies: Option<&[Value]>) -> Value {
    let blocking = |p: &&Value| p["configuration"]["isBlocking"] == true;
    let clear = policies.is_some_and(|all| all.iter().filter(blocking).all(|p| p["status"] == "approved"));
    let merge = match pull["mergeStatus"].as_str() {
        Some("conflicts") => Some("conflict"),
        Some("succeeded") if clear => Some("ready"),
        _ => None,
    };
    let votes: Vec<i64> = pull["reviewers"].as_array().into_iter().flatten().filter_map(|r| r["vote"].as_i64()).collect();
    // -5 espera o autor, e -10 rejeita: nos dois, quem revisou pediu mudança.
    let review = match policies {
        _ if votes.iter().any(|vote| *vote < 0) => Some("changes_requested"),
        None => None,
        Some(all) if all.iter().filter(blocking).any(|p| REVIEW_POLICIES.iter().any(|id| type_is(p, id)) && p["status"] != "approved") => Some("required"),
        Some(_) if votes.iter().any(|vote| *vote > 0) => Some("approved"),
        Some(_) => Some("not_reviewed"),
    };
    json!({ "draft": pull["isDraft"] == true, "merge": merge, "review": review })
}

/// O número do build num endereço do Azure Pipelines (`...?buildId=42`).
fn build_in(url: &str) -> Option<u64> {
    let (_, rest) = url.split_once("buildId=")?;
    rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// `None`: ainda não acabou. Estado desconhecido conta como pendente, nunca como passou.
fn outcome(state: &Value) -> Option<bool> {
    match state.as_str() {
        Some("approved" | "succeeded" | "partiallySucceeded") => Some(true),
        Some("rejected" | "broken" | "failed" | "error") => Some(false),
        _ => None,
    }
}

type Key = (String, String);

#[derive(Default)]
pub(super) struct Checks {
    passed: u32,
    pending: u32,
    pub failed: u32,
    failing: Vec<Value>,
}

impl Checks {
    pub fn of(repo: &Repo, policies: &[Value], on_pull: &[Value], on_commit: &[Value]) -> Self {
        let mut out = Self::default();
        let context = |status: &Value| -> Key {
            let text = |key: &str| status["context"][key].as_str().unwrap_or_default().to_owned();
            (text("genre"), text("name"))
        };
        // Só o último de cada nome: o serviço guarda todos os que foram postos.
        let mut latest: HashMap<Key, &Value> = HashMap::new();
        for status in on_pull {
            let known = latest.entry(context(status)).or_insert(status);
            if status["id"].as_u64() > known["id"].as_u64() {
                *known = status;
            }
        }
        let named: HashSet<Key> = latest.keys().cloned().collect();
        let mut builds = Vec::new();
        for policy in policies {
            let (settings, about) = (&policy["configuration"]["settings"], &policy["context"]);
            if type_is(policy, BUILD_POLICY) {
                let build = about["buildId"].as_u64();
                builds.extend(build);
                let name = [&settings["displayName"], &about["buildDefinitionName"]].into_iter().filter_map(Value::as_str).find(|n| !n.trim().is_empty());
                let url = build.map(|id| format!("{}/{}/_build/results?buildId={id}", repo.org, segment(&repo.project)));
                // O build passou, mas a branch de destino andou e a política pede outro.
                let result = outcome(&policy["status"]).filter(|passed| !passed || about["isExpired"] != true);
                out.add(result, name.unwrap_or("build"), url.as_deref());
            } else if let Some(name) = settings["statusName"].as_str() {
                let key = (settings["statusGenre"].as_str().unwrap_or_default().to_owned(), name.to_owned());
                let posted = latest.remove(&key);
                let shown = settings["defaultDisplayName"].as_str().filter(|n| !n.trim().is_empty()).map_or_else(|| label(&key), str::to_owned);
                out.add(outcome(&policy["status"]), &shown, posted.and_then(|s| s["targetUrl"].as_str()));
            }
        }
        let on_commit = on_commit.iter().map(|status| (context(status), status)).filter(|(key, _)| !named.contains(key));
        let mut rest: Vec<(Key, &Value)> = latest.into_iter().chain(on_commit).collect();
        rest.sort_by(|a, b| a.0.cmp(&b.0));
        for (key, status) in rest {
            let url = status["targetUrl"].as_str().map(str::trim);
            let counted = url.and_then(build_in).is_some_and(|build| builds.contains(&build));
            if !counted && status["state"] != "notApplicable" {
                out.add(outcome(&status["state"]), &label(&key), url);
            }
        }
        out
    }

    fn add(&mut self, result: Option<bool>, name: &str, url: Option<&str>) {
        match result {
            Some(true) => self.passed += 1,
            None => self.pending += 1,
            Some(false) => {
                self.failed += 1;
                if self.failing.len() < MAX_FAILING {
                    self.failing.push(json!({ "name": name, "url": url }));
                }
            }
        }
    }

    fn value(self) -> Value {
        json!({ "passed": self.passed, "pending": self.pending, "failed": self.failed, "failing": self.failing })
    }
}

fn label((genre, name): &Key) -> String {
    if genre.is_empty() { name.clone() } else { format!("{genre}/{name}") }
}

// ------------------------------------------------- texto e comentários

fn words(value: &Value) -> Value {
    json!({ "title": value["title"], "body": value["description"].as_str().unwrap_or_default() })
}

/// O título e a descrição de agora. Só a leitura de um PR traz a descrição inteira; a lista a corta em 400 caracteres.
pub(super) fn text(ctx: &Context, repo: &Repo, number: u64) -> Result<Value, Error> {
    Ok(words(&raw(ctx, repo, number)?))
}

/// Troca o título e a descrição, desde que ainda sejam os que quem pediu viu.
pub(super) fn edit(ctx: &Context, repo: &Repo, params: &Value) -> Result<Value, Error> {
    if params["body"].as_str().is_some_and(|body| body.encode_utf16().count() > DESCRIPTION) {
        return Err(invalid(format!("a descrição de um pull request do Azure DevOps vai até {DESCRIPTION} caracteres")));
    }
    let number = params["number"].as_u64().unwrap_or_default();
    if text(ctx, repo, number)? != params["expected"] {
        return Err(Error::with_code(codes::CONFLICT, "o título ou a descrição do pull request mudou no Azure DevOps desde a leitura"));
    }
    let change: Map<String, Value> = [("title", "title"), ("body", "description")].into_iter()
        .filter(|(key, _)| params[key].is_string())
        .map(|(key, field)| (field.to_owned(), params[key].clone()))
        .collect();
    Ok(words(&repo.call(ctx, "PATCH", &format!("pullrequests/{number}"), Some(Value::Object(change)))?))
}

/// O estado de uma conversa nova. A ativa pode segurar a conclusão, se a branch exige as conversas resolvidas.
#[derive(Clone, Copy)]
pub(super) enum Thread {
    Active = 1,
    Closed = 4,
}

pub(super) fn comment(ctx: &Context, repo: &Repo, number: u64, body: &str, status: Thread) -> Result<(), Error> {
    let thread = json!({ "comments": [{ "parentCommentId": 0, "content": body, "commentType": 1 }], "status": status as u8 });
    repo.call(ctx, "POST", &format!("pullRequests/{number}/threads"), Some(thread)).map(|_| ())
}

/// Os números dos work items ligados ao PR.
pub(super) fn work_items(ctx: &Context, repo: &Repo, number: u64) -> Result<Vec<String>, Error> {
    let found = repo.get(ctx, &format!("pullRequests/{number}/workitems"))?;
    Ok(listed(&found)?.iter().filter_map(|item| item["id"].as_str().map(str::to_owned)).collect())
}

/// Título e estado de um work item. O estado é livre em cada processo: quem diz se acabou é a categoria dele.
pub(super) fn issue(ctx: &Context, repo: &Repo, number: u64) -> Result<Value, Error> {
    let get = |path: String| send(ctx, &repo.org, &HttpRequest::new("GET", format!("{}/{path}", repo.org))).map(|reply| reply.json());
    let found = get(format!("_apis/wit/workitems/{number}?fields=System.Title,System.State,System.WorkItemType,System.TeamProject&{API}"))?;
    let fields = &found["fields"];
    let text = |key: &str| fields[key].as_str().unwrap_or_default();
    let state = text("System.State");
    let project = Some(text("System.TeamProject")).filter(|p| !p.is_empty()).unwrap_or(&repo.project);
    let states = get(format!("{}/_apis/wit/workitemtypes/{}/states?{API}", segment(project), segment(text("System.WorkItemType"))));
    let category = states.ok().and_then(|all| values(&all).iter().find(|s| s["name"] == state).and_then(|s| s["category"].as_str().map(str::to_owned)));
    let done = match category.as_deref() {
        Some(category) => matches!(category, "Completed" | "Removed"),
        None => CLOSED.contains(&format!("'{state}'")),
    };
    Ok(json!({ "title": fields["System.Title"], "state": if done { "closed" } else { "open" } }))
}

#[cfg(test)]
mod tests;
