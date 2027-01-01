use serde_json::{Value, json};

use super::*;
use crate::testing::ask;

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn repo() -> Value {
    json!({ "host": "github.com", "owner": "dono", "repo": "app" })
}

fn project() -> Value {
    json!({ "id": "p", "path": "/p", "name": "app", "remote": { "provider": "github", "host": "github.com", "owner": "dono", "repo": "app" } })
}

fn data(value: Value) -> (u16, Value) {
    (200, json!({ "data": value }))
}

fn call(method: &str, params: Value, reply: (u16, Value)) -> (Value, Vec<crate::testing::Sent>) {
    ask(&OFFICIAL, method, params, move |_, _, _| reply.clone())
}

#[test]
fn a_fonte_e_o_repositorio_e_some_quando_o_usuario_desliga_as_issues() {
    let source = |project: Value, config: Value| call("work_items/source", json!({ "project": project, "config": config }), (500, Value::Null)).0["source"].clone();
    assert_eq!(source(project(), json!({ "assigned_to_me": true }))["key"], "https://github.com/dono/app#mine", "outra lista, outro recorte na vigia");
    assert_eq!(source(project(), json!({})), json!({ "key": "https://github.com/dono/app", "label": "dono/app", "url": "https://github.com/dono/app" }));
    assert_eq!(source(project(), json!({ "work_items": false })), Value::Null);
    assert_eq!(source(json!({ "remote": { "provider": "azure_devops" } }), json!({})), Value::Null);
    assert_eq!(source(json!({ "remote": null }), json!({})), Value::Null);
}

#[test]
fn lista_so_issues_abertas_do_repositorio_com_o_filtro_e_a_busca() {
    let node = json!({ "number": 7, "title": "Erro", "state": "OPEN", "url": "https://github.com/dono/app/issues/7",
        "labels": { "nodes": [{ "name": "bug" }] }, "assignees": { "nodes": [{ "login": "ana" }] }, "createdAt": "2026-12-01T00:00:00Z" });
    let reply = data(json!({ "repository": { "hasIssuesEnabled": true }, "search": { "nodes": [node, {}] } }));
    let (out, sent) = call("work_items/list", json!({ "project": project(), "query": "tela", "filters": { "mine": true } }), reply.clone());
    assert_eq!(out["items"].as_array().unwrap().len(), 1, "{out}");
    assert_eq!((&out["items"][0]["id"], &out["items"][0]["state"], &out["items"][0]["labels"]), (&json!("7"), &json!("open"), &json!(["bug"])));
    assert_eq!((sent[0].0.as_str(), sent[0].1.as_str()), ("POST", "https://api.github.com/graphql"));
    assert_eq!(sent[0].2["variables"]["search"], "repo:dono/app is:issue state:open assignee:@me sort:updated-desc tela");
    let (_, sent) = call("work_items/list", json!({ "project": project(), "query": null, "config": {} }), reply);
    assert_eq!(sent[0].2["variables"]["search"], "repo:dono/app is:issue state:open sort:updated-desc");
}

#[test]
fn a_busca_nao_sai_do_repositorio_do_projeto() {
    let reply = data(json!({ "repository": { "hasIssuesEnabled": true }, "search": { "nodes": [] } }));
    let search = |query: &str| {
        let sent = call("work_items/list", json!({ "project": project(), "query": query }), reply.clone()).1;
        sent[0].2["variables"]["search"].as_str().unwrap().strip_prefix("repo:dono/app is:issue state:open sort:updated-desc").unwrap().to_owned()
    };
    assert_eq!(search("tela repo:outro/privado ORG:x (user:ana erro)"), " tela erro)");
    assert_eq!(search("repo:outro/privado"), "");
    assert_eq!(search(r#"label:"repo: x  y" "org:x falhou" fim"#), r#" label:"repo: x  y" "org:x falhou" fim"#, "entre aspas é texto");
}

#[test]
fn issues_desligadas_e_login_recusado_tem_motivo_proprio() {
    let off = data(json!({ "repository": { "hasIssuesEnabled": false }, "search": { "nodes": [] } }));
    assert_eq!(call("work_items/list", json!({ "project": project() }), off).0["error"]["code"], codes::DISABLED);
    let denied = call("work_items/list", json!({ "project": project() }), (401, json!({ "message": "Bad credentials" }))).0;
    assert!(denied["error"]["message"].as_str().unwrap().contains("gh auth login"), "{denied}");
}

#[test]
fn item_que_nao_existe_vem_vazio_e_o_estado_de_um_pr_nao_muda() {
    let missing = (200, json!({ "data": { "repository": { "issueOrPullRequest": null } }, "errors": [{ "type": "NOT_FOUND", "message": "Could not resolve" }] }));
    assert_eq!(call("work_items/get", json!({ "project": project(), "id": "9" }), missing.clone()).0, json!({ "item": null }));
    assert_eq!(call("work_items/list", json!({ "project": project(), "query": "#9" }), missing).0, json!({ "items": [] }));
    let pull = data(json!({ "repository": { "issueOrPullRequest": { "__typename": "PullRequest", "state": "MERGED" } } }));
    let states = call("work_items/states", json!({ "project": project(), "id": "9" }), pull.clone()).0;
    assert_eq!(states["states"], json!([{ "id": "merged", "label": "Merged", "current": true }]));
    let (denied, sent) = call("work_items/set_state", json!({ "project": project(), "id": "9", "state": "closed" }), pull);
    assert!(denied["error"]["message"].as_str().unwrap().contains("pull request") && sent.len() == 1, "{denied}");
    assert!(call("work_items/set_state", json!({ "project": project(), "id": "9", "state": "x" }), (500, Value::Null)).1.is_empty());
}

#[test]
fn fecha_e_comenta_a_issue_pela_api() {
    let issue = |_: &str, url: &str, _: &Value| {
        if url.ends_with("/graphql") { data(json!({ "repository": { "issueOrPullRequest": { "__typename": "Issue", "state": "OPEN" } } })) } else { (200, json!({})) }
    };
    let (_, sent) = ask(&OFFICIAL, "work_items/set_state", json!({ "project": project(), "id": "7", "state": "closed" }), issue);
    assert_eq!(sent[1], ("PATCH".into(), "https://api.github.com/repos/dono/app/issues/7".into(), json!({ "state": "closed" })));
    let (_, sent) = ask(&OFFICIAL, "work_items/comment", json!({ "project": project(), "id": "7", "body": "oi" }), issue);
    assert_eq!(sent[0], ("POST".into(), "https://api.github.com/repos/dono/app/issues/7/comments".into(), json!({ "body": "oi" })));
}

#[test]
fn repositorio_fora_do_formato_nao_chega_a_busca_nem_ao_endereco() {
    for (owner, name) in [("dono is:open", "app"), ("dono", "a/../b"), ("", "app"), ("dono", ".."), ("dono", "a b")] {
        let (out, sent) = call("pulls/list", json!({ "repo": { "host": "github.com", "owner": owner, "repo": name } }), (500, Value::Null));
        assert!(out["error"].is_object() && sent.is_empty(), "{owner}/{name}: {out}");
    }
}

#[test]
fn pull_request_traz_checks_de_todas_as_paginas_e_as_issues_que_fecha() {
    let page = |after: &Value| {
        let first = after.is_null();
        let nodes = if first {
            json!([
                { "name": "test", "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": "https://ci/1", "checkSuite": { "workflowRun": { "workflow": { "name": "CI" } } } },
                { "name": "lint", "status": "COMPLETED", "conclusion": "SKIPPED" }, { "context": "deploy", "state": "PENDING" }
            ])
        } else {
            json!([{ "context": "cobertura", "state": "ERROR", "targetUrl": "https://ci/2" }, { "context": "ok", "state": "SUCCESS" }, { "status": "NOVO" }])
        };
        data(json!({ "repository": { "pullRequest": {
            "number": 12, "title": "PR", "state": "OPEN", "additions": 2119, "deletions": 606, "changedFiles": 30, "headRefName": "av/x", "headRefOid": SHA, "isCrossRepository": false,
            "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": { "pageInfo": { "hasNextPage": first, "endCursor": "c" }, "nodes": nodes } } } }] },
            "closingIssuesReferences": { "nodes": [{ "number": 3, "repository": { "name": "app", "owner": { "login": "dono" } } }] }
        } } }))
    };
    let (out, sent) = ask(&OFFICIAL, "pulls/view", json!({ "repo": repo(), "number": 12 }), |_, _, body| page(&body["variables"]["after"]));
    let pull = &out["pull"];
    assert_eq!(sent.len(), 2);
    let asked = |at: usize, what: &str| sent[at].2["query"].as_str().unwrap().contains(what);
    assert!(asked(0, "closingIssuesReferences") && asked(0, "mergeable") && !asked(1, "closingIssuesReferences") && !asked(1, "mergeable"), "a segunda página é só dos checks");
    assert_eq!((&pull["state"], &pull["branch"], &pull["same_repo"]), (&json!("open"), &json!("av/x"), &json!(true)));
    assert_eq!(pull["checks"], json!({ "passed": 2, "pending": 2, "failed": 2, "failing": [
        { "name": "CI / test", "url": "https://ci/1" }, { "name": "cobertura", "url": "https://ci/2" }] }));
    assert_eq!(pull["size"], json!({ "additions": 2119, "deletions": 606, "files": 30 }));
    assert_eq!(pull["closes"], json!([{ "host": "github.com", "owner": "dono", "repo": "app", "number": 3 }]));
}

#[test]
fn a_busca_pela_branch_traz_os_abertos_ou_os_mesclados() {
    let node = json!({ "number": 12, "title": "PR", "state": "MERGED", "headRefName": "av/x", "headRefOid": SHA, "isCrossRepository": false });
    let find = |state: Value| {
        let reply = data(json!({ "repository": { "pullRequests": { "nodes": [node] } } }));
        let (out, sent) = call("pulls/find", json!({ "repo": repo(), "branch": "av/x", "state": state }), reply);
        assert_eq!(sent[0].2["variables"]["branch"], "av/x");
        (out["pulls"][0]["state"].clone(), sent[0].2["query"].as_str().unwrap().contains("states: MERGED"))
    };
    assert_eq!(find(json!("merged")), (json!("merged"), true));
    assert!(!find(json!("open")).1 && !find(Value::Null).1, "sem dizer, os abertos");
}

#[test]
fn check_repetido_no_commit_conta_so_a_execucao_mais_nova() {
    let run = |id: Value, event: &str, conclusion: &str| json!({ "databaseId": id, "name": "test", "status": "COMPLETED", "conclusion": conclusion,
        "checkSuite": { "workflowRun": { "event": event, "workflow": { "name": "CI" } } } });
    let checks = |nodes: Value| {
        let pull = json!({ "number": 1, "title": "x", "state": "OPEN", "headRefName": "b", "headRefOid": SHA,
            "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": { "nodes": nodes } } } }] } });
        let out = call("pulls/view", json!({ "repo": repo(), "number": 1 }), data(json!({ "repository": { "pullRequest": pull } }))).0;
        (out["pull"]["checks"]["passed"].clone(), out["pull"]["checks"]["failed"].clone())
    };
    assert_eq!(checks(json!([run(json!(8), "pull_request", "SUCCESS"), run(json!(7), "pull_request", "CANCELLED")])), (json!(1), json!(0)));
    assert_eq!(checks(json!([run(json!(8), "pull_request", "SUCCESS"), run(json!(7), "push", "FAILURE")])), (json!(1), json!(1)), "outro evento é outro check");
    assert_eq!(checks(json!([run(Value::Null, "push", "SUCCESS"), run(Value::Null, "push", "FAILURE")])), (json!(1), json!(1)), "sem id, ninguém sai");
}

#[test]
fn sem_checks_o_pull_request_ainda_vem() {
    let reply = data(json!({ "repository": { "pullRequest": { "number": 1, "title": "x", "state": "MERGED", "headRefName": "b", "headRefOid": SHA,
        "isCrossRepository": true, "commits": { "nodes": [{ "commit": { "statusCheckRollup": null } }] }, "closingIssuesReferences": { "nodes": [] } } } }));
    let out = call("pulls/view", json!({ "repo": repo(), "number": 1 }), reply).0;
    assert_eq!((&out["pull"]["same_repo"], &out["pull"]["checks"]["failed"]), (&json!(false), &json!(0)), "{out}");
}

#[test]
fn o_que_falta_para_mesclar_sai_do_pull_request() {
    let standing = |fields: Value| {
        let mut pull = json!({ "number": 1, "title": "x", "state": "OPEN", "headRefName": "b", "headRefOid": SHA, "isCrossRepository": false });
        pull.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        let out = call("pulls/view", json!({ "repo": repo(), "number": 1 }), data(json!({ "repository": { "pullRequest": pull } }))).0;
        let s = &out["pull"]["standing"];
        (s["draft"] == true, s["merge"].as_str().map(str::to_owned), s["review"].as_str().map(str::to_owned))
    };
    let is = |draft: bool, merge: Option<&str>, review: Option<&str>| (draft, merge.map(str::to_owned), review.map(str::to_owned));
    let reviews = |states: &[&str]| json!({ "nodes": states.iter().map(|s| json!({ "state": s })).collect::<Vec<_>>() });
    assert_eq!(standing(json!({ "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "reviewDecision": "APPROVED" })), is(false, Some("ready"), Some("approved")));
    assert_eq!(standing(json!({ "mergeable": "CONFLICTING", "mergeStateStatus": "DIRTY", "reviewDecision": "REVIEW_REQUIRED" })), is(false, Some("conflict"), Some("required")));
    assert_eq!(standing(json!({ "isDraft": true, "mergeable": "UNKNOWN", "latestOpinionatedReviews": reviews(&[]) })), is(true, None, Some("not_reviewed")));
    // Sem exigência de revisão a decisão vem nula: valem as revisões, e um pedido de mudança pesa mais que uma aprovação.
    assert_eq!(standing(json!({ "mergeable": "MERGEABLE", "mergeStateStatus": "UNSTABLE", "latestOpinionatedReviews": reviews(&["APPROVED", "CHANGES_REQUESTED"]) })),
        is(false, None, Some("changes_requested")));
    assert_eq!(standing(json!({})), is(false, None, None), "o que não veio não é inventado");
}

/// A API de dados do Git com a branch `av/x` já em `at`, se vier.
fn git_api(at: Option<&'static str>) -> impl FnMut(&str, &str, &Value) -> (u16, Value) {
    move |verb, url, _| match (verb, url.trim_start_matches("https://api.github.com/repos/dono/app")) {
        ("GET", "") => (200, json!({ "default_branch": "main" })),
        ("GET", path) if path.starts_with("/git/commits/") => (200, json!({ "tree": { "sha": SHA } })),
        ("POST", "/git/refs") if at.is_some() => (422, json!({ "message": "Reference already exists" })),
        ("GET", "/git/ref/heads/av/x") => (200, json!({ "object": { "sha": at.unwrap() } })),
        ("POST", "/pulls") => (201, json!({ "number": 5 })),
        _ => (201, json!({ "sha": "b".repeat(40) })),
    }
}

fn publish(extra: Value) -> Value {
    let mut params = json!({ "repo": repo(), "branch": "av/x", "title": "Título\ncom quebra", "message": "m", "body": "corpo", "start": SHA, "parent": SHA,
        "files": [{ "path": "a.sh", "executable": true, "file": "f1" }, { "path": "b", "executable": false, "file": null }], "rebuild": false });
    params.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    params
}

#[test]
fn o_pull_request_vai_para_a_branch_de_onde_a_tarefa_partiu() {
    let mut api = git_api(None);
    let (_, sent) = ask(&OFFICIAL, "pulls/publish", publish(json!({ "base": "versao/2" })), move |verb, url, body| match url {
        url if url.ends_with("/git/ref/heads/versao/2") => (200, json!({ "object": { "sha": SHA } })),
        _ => api(verb, url, body),
    });
    assert_eq!(sent.iter().find(|(verb, url, _)| verb == "POST" && url.ends_with("/pulls")).unwrap().2["base"], "versao/2");

    // Fora do GitHub, nada é publicado: contra a padrão, o PR levaria os commits da outra branch.
    let mut api = git_api(None);
    let (out, sent) = ask(&OFFICIAL, "pulls/publish", publish(json!({ "base": "so-aqui" })), move |verb, url, body| match url {
        url if url.ends_with("/git/ref/heads/so-aqui") => (404, json!({ "message": "Not Found" })),
        _ => api(verb, url, body),
    });
    assert!(out.to_string().contains("so-aqui"), "{out}");
    assert!(!sent.iter().any(|(verb, _, _)| verb == "POST"));
}

#[test]
fn publica_por_referencia_e_abre_o_pull_request_contra_o_branch_padrao() {
    let (out, sent) = ask(&OFFICIAL, "pulls/publish", publish(json!({})), git_api(None));
    assert_eq!(out, json!({ "number": 5, "commit": "b".repeat(40), "url": "https://github.com/dono/app/pull/5" }));
    let body = |path: &str| sent.iter().find(|(verb, url, _)| verb == "POST" && url.ends_with(path)).unwrap().2.clone();
    assert_eq!(body("/git/blobs"), json!({ "content": { "$file": "f1" }, "encoding": "base64" }), "o conteúdo não passa pelo plugin");
    assert_eq!(body("/git/trees")["tree"], json!([
        { "path": "a.sh", "mode": "100755", "type": "blob", "sha": "b".repeat(40) }, { "path": "b", "mode": "100644", "type": "blob", "sha": null }]));
    assert_eq!(body("/pulls"), json!({ "title": "Título com quebra", "body": "corpo", "head": "av/x", "base": "main" }));
}

#[test]
fn os_arquivos_enviados_juntos_continuam_na_ordem_e_o_titulo_vai_ate_o_teto_do_github() {
    let files: Vec<Value> = (0..9).map(|at| json!({ "path": format!("p{at}"), "executable": false, "file": format!("f{at}") })).collect();
    let mut api = git_api(None);
    let (_, sent) = ask(&OFFICIAL, "pulls/publish", publish(json!({ "files": files, "title": "t".repeat(300) })), move |verb, url, body| match body["content"]["$file"].as_str() {
        Some(file) => (201, json!({ "sha": file[1..].repeat(40) })),
        None => api(verb, url, body),
    });
    let of = |path: &str| sent.iter().find(|(verb, url, _)| verb == "POST" && url.ends_with(path)).unwrap().2.clone();
    let tree: Vec<Value> = (0..9).map(|at| json!({ "path": format!("p{at}"), "mode": "100644", "type": "blob", "sha": at.to_string().repeat(40) })).collect();
    assert_eq!(of("/git/trees")["tree"], json!(tree));
    assert_eq!(of("/pulls")["title"].as_str().unwrap().chars().count(), MAX_TITLE);
}

#[test]
fn o_primeiro_envio_que_falha_para_os_outros() {
    let files: Vec<Value> = (0..60).map(|at| json!({ "path": format!("p{at}"), "executable": false, "file": format!("f{at}") })).collect();
    let mut api = git_api(None);
    let (out, sent) = ask(&OFFICIAL, "pulls/publish", publish(json!({ "files": files })), move |verb, url, body| {
        if url.ends_with("/git/blobs") { (403, json!({ "message": "secondary rate limit" })) } else { api(verb, url, body) }
    });
    assert!(out["error"]["message"].as_str().unwrap().contains("rate limit"), "{out}");
    let blobs = sent.iter().filter(|(_, url, _)| url.ends_with("/git/blobs")).count();
    assert!(blobs <= 2 * UPLOADS, "{blobs} envios depois do primeiro erro");
    assert!(!sent.iter().any(|(_, url, _)| url.ends_with("/git/trees")));
}

#[test]
fn branch_com_commit_de_fora_nao_e_sobrescrita() {
    let mine = "cccccccccccccccccccccccccccccccccccccccc";
    let (out, sent) = ask(&OFFICIAL, "pulls/publish", publish(json!({ "number": 5, "expected": mine })), git_api(Some("dddddddddddddddddddddddddddddddddddddddd")));
    assert_eq!(out["error"]["code"], codes::CONFLICT, "{out}");
    assert!(!sent.iter().any(|(verb, _, _)| verb == "PATCH"));
    let (out, sent) = ask(&OFFICIAL, "pulls/publish", publish(json!({ "number": 5, "expected": mine })), git_api(Some(mine)));
    assert_eq!(out["number"], 5);
    let update = sent.iter().find(|(verb, _, _)| verb == "PATCH").unwrap();
    assert_eq!((update.1.as_str(), &update.2["force"]), ("https://api.github.com/repos/dono/app/git/refs/heads/av/x", &json!(false)));
    assert!(!sent.iter().any(|(_, url, _)| url.ends_with("/pulls")), "o PR já existe");
}

#[test]
fn publicar_recusa_o_branch_padrao_e_o_commit_que_nao_esta_no_github() {
    let (out, _) = ask(&OFFICIAL, "pulls/publish", publish(json!({ "number": 5, "branch": "main" })), git_api(None));
    assert_eq!(out["error"]["code"], codes::CONFLICT);
    let missing = |_: &str, url: &str, _: &Value| if url.contains("/git/commits/") { (404, json!({ "message": "Not Found" })) } else { (200, json!({ "default_branch": "main" })) };
    let (out, sent) = ask(&OFFICIAL, "pulls/publish", publish(json!({})), missing);
    assert!(out["error"]["message"].as_str().unwrap().contains("publique a branch do projeto"), "{out}");
    assert!(sent.iter().all(|(verb, _, _)| verb == "GET"), "nada foi gravado");
}

#[test]
fn texto_do_pull_request_so_muda_se_ninguem_o_editou() {
    let net = |verb: &str, _: &str, _: &Value| (200, if verb == "PATCH" { json!({ "title": "Novo", "body": "corpo" }) } else { json!({ "title": "Atual", "body": null }) });
    let (out, _) = ask(&OFFICIAL, "pulls/text", json!({ "repo": repo(), "number": 5 }), net);
    assert_eq!(out, json!({ "title": "Atual", "body": "" }));
    let edit = |expected: Value| ask(&OFFICIAL, "pulls/edit", json!({ "repo": repo(), "number": 5, "title": "Novo", "body": null, "expected": expected }), net);
    let (out, sent) = edit(json!({ "title": "Atual", "body": "" }));
    assert_eq!(out, json!({ "title": "Novo", "body": "corpo" }));
    let (verb, url, body) = sent.last().unwrap();
    assert_eq!((verb.as_str(), url.as_str(), body), ("PATCH", "https://api.github.com/repos/dono/app/pulls/5", &json!({ "title": "Novo" })), "só o que mudou");
    let (out, sent) = edit(json!({ "title": "Outro", "body": "" }));
    assert_eq!(out["error"]["code"], codes::CONFLICT, "{out}");
    assert!(sent.iter().all(|(verb, _, _)| verb == "GET"));
}

fn status_repo(total: u64, nodes: Value) -> Value {
    json!({ "nameWithOwner": "dono/app", "url": "https://github.com/dono/app", "pushedAt": null,
        "defaultBranchRef": { "name": "main", "target": { "statusCheckRollup": { "state": "FAILURE", "contexts": { "nodes": [
            { "detailsUrl": "https://ci/ok", "conclusion": "SUCCESS" }, { "detailsUrl": "https://ci/erro", "conclusion": "FAILURE" }] } } } },
        "pullRequests": { "totalCount": total, "nodes": nodes }, "issues": { "totalCount": 4 } })
}

#[test]
fn estado_do_repositorio_conta_os_prs_e_prefere_o_check_que_falhou() {
    let pr = json!({ "author": { "login": "Ana" }, "reviewRequests": { "nodes": [] }, "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "state": "ERROR" } } }] } });
    let reply = data(json!({ "viewer": { "login": "ana" }, "r0": status_repo(1, json!([pr])), "r0_review": { "issueCount": 2 } }));
    let asked = json!({ "repos": [{ "id": 0, "host": "github.com", "owner": "dono", "repo": "app" }, { "id": 1, "host": "github.com", "owner": "x y", "repo": "z" }] });
    let (out, sent) = call("repos/status", asked, reply);
    let of = |id: u64| out["repos"].as_array().unwrap().iter().find(|r| r["id"] == id).unwrap().clone();
    let first = of(0);
    assert_eq!((&first["ci"], &first["ci_url"], &first["default_branch"]), (&json!("failure"), &json!("https://ci/erro"), &json!("main")));
    assert_eq!((&first["my_prs"], &first["my_prs_failing"], &first["review_requested"], &first["open_issues"]), (&json!(1), &json!(1), &json!(2), &json!(4)));
    assert_eq!(first["links"]["my_prs"], "https://github.com/dono/app/pulls?q=is%3Apr%20is%3Aopen%20author%3A%40me");
    assert_eq!(first["error"], Value::Null);
    assert!(of(1)["error"].is_string(), "o nome inválido não entra na consulta");
    assert_eq!(sent.len(), 1);
    assert!(!sent[0].2["query"].as_str().unwrap().contains("x y"));
}

#[test]
fn estado_parcial_diz_o_que_faltou_e_a_busca_atrasada_nao_reduz_a_contagem() {
    let mine = json!({ "author": { "login": "ana" }, "reviewRequests": { "nodes": [] }, "commits": { "nodes": [] } });
    let reply = json!({ "data": { "viewer": { "login": "ana" }, "r0": status_repo(30, json!([mine, mine])), "r0_mine": { "issueCount": 1 }, "r0_review": { "issueCount": 0 } },
        "errors": [{ "path": ["r0_failing"], "message": "x" }] });
    let out = call("repos/status", json!({ "repos": [{ "id": 0, "host": "github.com", "owner": "dono", "repo": "app" }] }), (200, reply)).0;
    assert_eq!(out["repos"][0]["my_prs"], 2);
    assert_eq!(out["repos"][0]["error"], "dados parciais do GitHub: PRs próprios com falha");
}

#[test]
fn um_host_por_consulta_e_o_erro_de_um_nao_derruba_o_outro() {
    let asked = json!({ "repos": [{ "id": 0, "host": "github.com", "owner": "a", "repo": "b" }, { "id": 1, "host": "git.empresa.com", "owner": "c", "repo": "d" }] });
    let (out, sent) = ask(&OFFICIAL, "repos/status", asked, |_, url, _| {
        if url.contains("empresa") { (401, Value::Null) } else { data(json!({ "viewer": { "login": "ana" }, "r0": status_repo(0, json!([])) })) }
    });
    assert_eq!(sent.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), ["https://api.github.com/graphql", "https://git.empresa.com/api/graphql"]);
    assert_eq!(out["repos"][0]["error"], Value::Null);
    assert!(out["repos"][1]["error"].as_str().unwrap().contains("gh auth login --hostname git.empresa.com"));
}

#[test]
fn a_credencial_so_vale_nos_dominios_do_github() {
    let config = json!({ "hosts": "git.empresa.com, Outro.empresa.com" }).as_object().unwrap().clone();
    let host_of = |api: &str| match auth(api, &config).first() {
        Some(Auth::Command { args, .. }) => args.last().cloned(),
        _ => None,
    };
    assert_eq!(host_of("api.github.com").as_deref(), Some("github.com"));
    assert_eq!(host_of("api.tenant.ghe.com").as_deref(), Some("tenant.ghe.com"));
    assert_eq!(host_of("outro.empresa.com").as_deref(), Some("outro.empresa.com"));
    // O git recebe o mesmo cuidado: os tokens do ambiente são do github.com.
    let helper = |host: &str| (OFFICIAL.git_helper)(host, &config).map(|h| h.without_env.len());
    assert_eq!((helper("github.com"), helper("acme.ghe.com"), helper("outro.empresa.com"), helper("evil.com")), (Some(0), Some(4), Some(4), None));
    for host in ["github.com", "evil.com", "api.evil.com", "raw.githubusercontent.com", "a.b.ghe.com", "xgithub.com", "terceiro.empresa.com"] {
        assert_eq!(host_of(host), None, "{host}");
    }
}

#[test]
fn a_conta_vale_se_um_dos_hosts_responder() {
    let test = |ok: &'static [&'static str]| {
        ask(&OFFICIAL, "account/test", json!({ "config": { "hosts": "git.empresa.com" } }), move |_, url, _| {
            if ok.iter().any(|host| url.contains(host)) { (200, json!({ "login": "ana" })) } else { (401, json!({})) }
        }).0
    };
    let (twice, sent) = ask(&OFFICIAL, "account/test", json!({ "config": { "hosts": "github.com, https://github.com/" } }), |_, _, _| (200, json!({ "login": "ana" })));
    assert_eq!((twice, sent.len()), (json!({ "account": "ana" }), 1), "o github.com escrito é o mesmo");
    assert_eq!(test(&["api.github.com", "git.empresa.com"]), json!({ "account": "ana, ana (git.empresa.com)" }));
    assert_eq!(test(&["git.empresa.com"]), json!({ "account": "ana (git.empresa.com)" }));
    let half = test(&["api.github.com"]);
    assert!(half["account"] == "ana" && half["note"].as_str().unwrap().contains("git.empresa.com"), "o host escrito que falha aparece: {half}");
    assert!(test(&[])["error"]["message"].as_str().unwrap().contains("gh auth login"), "{}", test(&[]));
}

#[test]
fn sem_permissao_para_os_checks_o_pr_ainda_vem() {
    let pull = json!({ "number": 7, "title": "T", "state": "OPEN", "headRefName": "b", "headRefOid": "a".repeat(40), "isCrossRepository": false,
        "commits": { "nodes": [{ "commit": { "statusCheckRollup": null } }] } });
    let reply = json!({ "data": { "repository": { "pullRequest": pull } },
        "errors": [{ "message": "Resource not accessible", "path": ["repository", "pullRequest", "commits", "nodes", 0, "commit", "statusCheckRollup"] }] });
    let (out, _) = ask(&OFFICIAL, "pulls/view", json!({ "repo": { "host": "github.com", "owner": "dono", "repo": "app" }, "number": 7 }), move |_, _, _| (200, reply.clone()));
    assert_eq!((&out["pull"]["number"], &out["pull"]["checks"], &out["pull"]["checks_error"]), (&json!(7), &Value::Null, &json!("Resource not accessible")), "{out}");
}

fn tool_call(name: &str, arguments: Value, project: Value, reply: (u16, Value)) -> (Value, Vec<crate::testing::Sent>) {
    call("tools/call", json!({ "name": name, "arguments": arguments, "context": { "project": project, "config": {} } }), reply)
}

#[test]
fn as_ferramentas_dizem_quais_gravam() {
    let (listed, _) = call("tools/list", json!({}), (500, Value::Null));
    let writes: Vec<_> = listed["tools"].as_array().unwrap().iter()
        .filter(|t| t["annotations"]["readOnlyHint"] == false).map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(writes, ["issue_create", "issue_set_state", "comment"]);
}

#[test]
fn a_ferramenta_comenta_no_repositorio_do_projeto() {
    let (reply, sent) = tool_call("comment", json!({ "number": "#7", "body": "pronto", "repo": "outro/repo" }), project(), (201, json!({})));
    assert_eq!((&reply["isError"], &reply["structuredContent"]["number"]), (&json!(false), &json!("7")), "{reply}");
    assert_eq!((sent[0].0.as_str(), sent[0].1.as_str()), ("POST", "https://api.github.com/repos/dono/app/issues/7/comments"), "só o do projeto");
    assert_eq!(sent[0].2, json!({ "body": "pronto" }));

    let (reply, sent) = tool_call("issue_create", json!({ "title": " Erro\n", "labels": ["bug"] }), project(), (201, json!({ "number": 9, "html_url": "https://x/9" })));
    assert_eq!(reply["structuredContent"], json!({ "number": 9, "url": "https://x/9" }));
    assert_eq!(sent[0].2, json!({ "title": "Erro", "body": "", "labels": ["bug"] }));
}

#[test]
fn a_recusa_da_ferramenta_e_erro_que_o_agent_le() {
    for (name, arguments, project) in [
        ("comment", json!({ "number": 7, "body": " " }), project()),
        ("comment", json!({ "number": "7/../8", "body": "x" }), project()),
        ("apagar", json!({}), project()),
        ("issue_list", json!({}), json!({ "remote": null })),
    ] {
        let (reply, sent) = tool_call(name, arguments, project, (200, json!({})));
        assert_eq!((reply["isError"] == true, sent.len()), (true, 0), "{name}: {reply}");
    }
}
