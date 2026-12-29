//! O estado dos repositórios do Azure Repos: o CI da branch padrão, os pull requests abertos e os work items do projeto.
//!
//! Não há uma consulta que traga tudo, como o GraphQL do GitHub: são alguns pedidos por repositório, com poucos repositórios ao
//! mesmo tempo. O que falha fica de fora, com o motivo, e não derruba o resto.

use std::collections::HashMap;
use std::sync::Mutex;

use av_plugin_sdk::{Context, Error, HttpRequest};
use serde_json::{Value, json};
use uuid::Uuid;

use super::pulls::{self, Checks, Repo};
use super::{API, CLOSED, PREVIEW, quote, segment, send, values};

/// Repositórios consultados ao mesmo tempo. O daemon aceita oito pedidos por plugin.
const WORKERS: usize = 4;
const PAGE: usize = 100;
const MAX_PAGES: usize = 5;
/// PRs próprios com os checks conferidos: cada um é uma consulta.
const MAX_MINE: usize = 10;
/// Work items contados num projeto.
const MAX_ITEMS: usize = 2000;

/// O que vale para mais de um repositório e só é pedido uma vez.
#[derive(Default)]
struct Shared {
    /// O id de quem está logado, por organização.
    viewers: Mutex<HashMap<String, Option<String>>>,
    /// Os work items abertos, por projeto.
    items: Mutex<HashMap<(String, String), Result<u64, String>>>,
}

impl Shared {
    fn viewer(&self, ctx: &Context, repo: &Repo) -> Option<String> {
        let mut known = self.viewers.lock().unwrap_or_else(|e| e.into_inner());
        known.entry(repo.org.clone()).or_insert_with(|| {
            let found = send(ctx, &repo.org, &HttpRequest::new("GET", format!("{}/_apis/connectionData?{PREVIEW}", repo.org)));
            let id = found.ok()?.json()["authenticatedUser"]["id"].as_str().and_then(|id| Uuid::try_parse(id).ok())?;
            Some(id.hyphenated().to_string())
        }).clone()
    }

    fn items(&self, ctx: &Context, repo: &Repo) -> Result<u64, String> {
        let mut known = self.items.lock().unwrap_or_else(|e| e.into_inner());
        known.entry((repo.org.clone(), repo.project.clone())).or_insert_with(|| {
            let wiql = format!(
                "SELECT [System.Id] FROM workitems WHERE [System.TeamProject] = '{}' AND [System.State] NOT IN ({CLOSED})",
                quote(&repo.project)
            );
            let url = format!("{}/{}/_apis/wit/wiql?$top={MAX_ITEMS}&{API}", repo.org, segment(&repo.project));
            let found = send(ctx, &repo.org, &HttpRequest::new("POST", url).json(json!({ "query": wiql }))).map_err(|e| e.message)?.json();
            found["workItems"].as_array().map(|all| all.len() as u64).ok_or_else(|| "resposta fora do formato".to_owned())
        }).clone()
    }
}

fn is(person: &Value, viewer: &str) -> bool {
    person["id"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(viewer))
}

fn open_pulls(ctx: &Context, repo: &Repo) -> Result<Vec<Value>, Error> {
    let mut all = Vec::new();
    for page in 0..MAX_PAGES {
        let found = repo.get(ctx, &format!("pullrequests?searchCriteria.status=active&$top={PAGE}&$skip={}", page * PAGE))?;
        let page = pulls::listed(&found)?;
        all.extend_from_slice(page);
        if page.len() < PAGE {
            break;
        }
    }
    Ok(all)
}

/// O CI do último commit que teve build na branch padrão: um pipeline que não roda há meses não conta.
fn ci(builds: &[Value]) -> (&'static str, Value) {
    let Some(commit) = builds.first().map(|b| &b["sourceVersion"]) else { return ("none", Value::Null) };
    let of_commit: Vec<&Value> = builds.iter().filter(|b| b["sourceVersion"] == *commit).collect();
    let find = |test: &dyn Fn(&Value) -> bool| of_commit.iter().find(|b| test(b)).map(|b| b["_links"]["web"]["href"].clone());
    let failed = |b: &Value| b["status"] == "completed" && matches!(b["result"].as_str(), Some("failed" | "canceled"));
    if let Some(url) = find(&failed) {
        return ("failure", url);
    }
    if let Some(url) = find(&|b| b["status"] != "completed") {
        return ("pending", url);
    }
    match find(&|b| matches!(b["result"].as_str(), Some("succeeded" | "partiallySucceeded"))) {
        Some(url) => ("success", url),
        None => ("none", Value::Null),
    }
}

fn one(ctx: &Context, repo: &Repo, shared: &Shared) -> Result<Value, Error> {
    let about = repo.get(ctx, "")?;
    let mut missing: Vec<String> = Vec::new();
    let mut take = |what: &str, found: Result<Value, String>| match found {
        Ok(found) => found,
        Err(why) => {
            missing.push(format!("{what} ({why})"));
            Value::Null
        }
    };
    let branch = about["defaultBranch"].as_str();
    let builds = match (branch, about["id"].as_str().and_then(|id| Uuid::try_parse(id).ok())) {
        (Some(branch), Some(id)) => take("CI", repo.project_get(ctx, &format!(
            "build/builds?repositoryId={}&repositoryType=TfsGit&branchName={}&maxBuildsPerDefinition=1&queryOrder=queueTimeDescending&$top=50&{API}",
            id.hyphenated(), segment(branch)
        )).map_err(|e| e.message)),
        _ => Value::Null,
    };
    let (ci, ci_url) = ci(values(&builds));
    let pushes = take("último push", repo.get(ctx, "pushes?$top=1").map_err(|e| e.message));
    let items = take("work items", shared.items(ctx, repo).map(|n| json!(n)));
    let open = take("pull requests", open_pulls(ctx, repo).map(Value::Array).map_err(|e| e.message));
    let open = open.as_array().map(Vec::as_slice).unwrap_or_default();
    let (mut mine, mut failing, mut review) = (0, 0, 0);
    match shared.viewer(ctx, repo) {
        None if !open.is_empty() => missing.push("PRs próprios e pedidos de revisão (o Azure DevOps não disse quem está logado)".into()),
        None => {}
        Some(viewer) => {
            for pull in open {
                let asked = pull["reviewers"].as_array().into_iter().flatten().any(|r| is(r, &viewer) && r["vote"] == 0);
                review += u64::from(asked);
                if !is(&pull["createdBy"], &viewer) {
                    continue;
                }
                mine += 1;
                if mine <= MAX_MINE as u64 {
                    let policies = pulls::policies(ctx, repo, pull, pull["pullRequestId"].as_u64().unwrap_or_default());
                    failing += u64::from(policies.is_ok_and(|policies| Checks::of(repo, &policies, &[], &[]).failed > 0));
                }
            }
        }
    }
    let web = repo.web();
    Ok(json!({
        "repo": repo.full(), "url": web, "default_branch": branch.and_then(|b| b.strip_prefix("refs/heads/")), "ci": ci, "ci_url": ci_url,
        "open_prs": open.len(), "my_prs": mine, "my_prs_failing": failing, "review_requested": review,
        "open_issues": items.as_u64().unwrap_or_default(), "pushed_at": values(&pushes).first().map(|p| &p["date"]),
        "links": {
            "open_prs": format!("{web}/pullrequests?_a=active"), "my_prs": format!("{web}/pullrequests?_a=mine"),
            "my_prs_failing": format!("{web}/pullrequests?_a=mine"), "review_requested": format!("{web}/pullrequests?_a=mine"),
            "open_issues": format!("{}/{}/_workitems", repo.org, segment(&repo.project)),
        },
        "error": (!missing.is_empty()).then(|| format!("dados parciais do Azure DevOps: {}", missing.join(", "))),
    }))
}

pub(super) fn status(ctx: &Context, params: &Value) -> Value {
    let asked = params["repos"].as_array().map(Vec::as_slice).unwrap_or_default();
    let shared = Shared::default();
    let answer = |asked: &Value| {
        let mut out = match Repo::parse(asked).and_then(|repo| one(ctx, &repo, &shared)) {
            Ok(status) => status,
            Err(e) => json!({ "error": e.message }),
        };
        out["id"] = asked["id"].clone();
        out
    };
    let mut repos = Vec::with_capacity(asked.len());
    for batch in asked.chunks(WORKERS) {
        let found: Vec<Value> = std::thread::scope(|scope| {
            let running: Vec<_> = batch.iter().map(|asked| (asked, scope.spawn(|| answer(asked)))).collect();
            running.into_iter().map(|(asked, run)| run.join().unwrap_or_else(|_| json!({ "id": asked["id"], "error": "a consulta parou" }))).collect()
        });
        repos.extend(found);
    }
    json!({ "repos": repos })
}
