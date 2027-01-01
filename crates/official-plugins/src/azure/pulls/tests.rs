//! Um Azure Repos de mentira: guarda commits, árvores e branches, e recusa o que o de verdade recusa (acrescentar um arquivo que
//! existe, editar um que não existe, mover uma branch que já andou). O teste olha a árvore que ficou, e não só os pedidos.

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};

use serde_json::{Value, json};

use super::super::OFFICIAL;
use super::*;
use crate::testing::{ask, ask_daemon};

const PROJECT: &str = "6f1c1c1e-0000-4000-8000-0000000000ab";
const ME: &str = "6f1c1c1e-0000-4000-8000-0000000000aa";
const API_REPO: &str = "https://dev.azure.com/org/Meu%20Projeto/_apis/git/repositories/app";

/// Caminho, conteúdo e modo.
type Files = BTreeMap<String, (String, &'static str)>;

fn id(value: impl Hash) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    format!("{:0>40x}", hasher.finish())
}

fn files(list: &[(&str, &str)]) -> Files {
    list.iter().map(|(path, text)| ((*path).to_owned(), ((*text).to_owned(), "100644"))).collect()
}

#[derive(Default)]
struct Service {
    commits: HashMap<String, (Files, Option<String>)>,
    refs: BTreeMap<String, String>,
    trees: HashMap<String, Value>,
    blobs: HashMap<String, String>,
    calls: Vec<(String, String, Value)>,
    /// Falta permissão: abrir o PR e mover a `av/x` falham.
    closed: bool,
    pull: Value,
}

impl Service {
    fn commit(&mut self, files: Files, parent: Option<&str>) -> String {
        let id = id((&files, parent, "commit"));
        self.commits.insert(id.clone(), (files, parent.map(str::to_owned)));
        id
    }

    fn tree(&mut self, files: &Files) -> String {
        let mut entries = Vec::new();
        let mut folders: BTreeMap<String, Files> = BTreeMap::new();
        for (path, file) in files {
            match path.split_once('/') {
                Some((folder, rest)) => drop(folders.entry(folder.to_owned()).or_default().insert(rest.to_owned(), file.clone())),
                None => {
                    let blob = id((&file.0, "blob"));
                    self.blobs.insert(blob.clone(), file.0.clone());
                    entries.push(json!({ "objectId": blob, "relativePath": path, "mode": file.1, "gitObjectType": "blob" }));
                }
            }
        }
        for (name, inside) in folders {
            let tree = self.tree(&inside);
            entries.push(json!({ "objectId": tree, "relativePath": name, "mode": "40000", "gitObjectType": "tree" }));
        }
        let id = id((files, "tree"));
        self.trees.insert(id.clone(), json!({ "treeEntries": entries }));
        id
    }

    fn descends(&self, new: &str, old: &str) -> bool {
        new == old || self.commits.get(new).and_then(|(_, parent)| parent.as_deref()).is_some_and(|parent| self.descends(parent, old))
    }

    fn answer(&mut self, verb: &str, url: &str, body: &Value) -> (u16, Value) {
        let refused = |why: &str| (400, json!({ "message": why }));
        let Some(path) = url.strip_prefix(API_REPO) else { return (404, json!({ "message": url })) };
        let (path, query) = path.split_once('?').unwrap();
        match (verb, path) {
            ("GET", "") => (200, json!({ "id": PROJECT, "defaultBranch": "refs/heads/main" })),
            ("GET", "/refs") => {
                let filter = query.split_once("filter=").unwrap().1.split('&').next().unwrap().replace("%2F", "/");
                let found: Vec<_> = self.refs.iter().filter(|(name, _)| name.starts_with(&format!("refs/{filter}")))
                    .map(|(name, at)| json!({ "name": name, "objectId": at })).collect();
                (200, json!({ "value": found }))
            }
            ("GET", path) if path.ends_with("/mergebases") => {
                let new = path.strip_prefix("/commits/").unwrap().strip_suffix("/mergebases").unwrap();
                let old = query.split_once("otherCommitId=").unwrap().1.split('&').next().unwrap();
                (200, json!({ "value": if self.descends(new, old) { json!([{ "commitId": old }]) } else { json!([]) } }))
            }
            ("GET", path) if path.starts_with("/commits/") => match self.commits.get(&path[9..]).cloned() {
                Some((files, _)) => (200, json!({ "treeId": self.tree(&files) })),
                None => (404, json!({ "message": "TF401175" })),
            },
            ("GET", path) if path.starts_with("/trees/") => (200, self.trees[&path[7..]].clone()),
            ("GET", path) if path.starts_with("/blobs/") => (200, json!(self.blobs[&path[7..]])),
            ("POST", "/pushes") => {
                let (name, parent) = (body["refUpdates"][0]["name"].as_str().unwrap(), body["refUpdates"][0]["oldObjectId"].as_str().unwrap());
                if self.refs.get(name).is_some_and(|at| at != parent) {
                    return (409, json!({ "message": "TF401028: The reference has already been updated by another client" }));
                }
                let mut files = self.commits[parent].0.clone();
                for change in body["commits"][0]["changes"].as_array().unwrap() {
                    let path = change["item"]["path"].as_str().unwrap().strip_prefix('/').unwrap().to_owned();
                    let known = files.get(&path).cloned();
                    match (change["changeType"].as_str().unwrap(), known) {
                        ("edit", Some((old, _))) if change["newContent"]["content"]["$file"] == old.as_str() => return refused(&format!("edit {path} não muda nada")),
                        ("add", None) | ("edit", Some(_)) => {
                            assert_eq!(change["newContent"]["contentType"], "base64encoded");
                            let text = change["newContent"]["content"]["$file"].as_str().unwrap().to_owned();
                            let mode = files.get(&path).map_or("100644", |f| f.1);
                            files.insert(path, (text, mode));
                        }
                        ("delete", Some(_)) => drop(files.remove(&path)),
                        (kind, _) => return refused(&format!("{kind} {path}")),
                    }
                }
                let commit = self.commit(files, Some(parent));
                self.refs.insert(name.to_owned(), commit.clone());
                (201, json!({ "commits": [{ "commitId": commit }] }))
            }
            ("POST", "/refs") if self.closed && body[0]["name"] == "refs/heads/av/x" && !body[0]["newObjectId"].as_str().unwrap().starts_with("00000000000000000000000000") => {
                (200, json!({ "value": [{ "success": false, "updateStatus": "forcePushRequired" }] }))
            }
            ("POST", "/refs") => {
                let update = &body[0];
                let (name, old, new) = (update["name"].as_str().unwrap(), update["oldObjectId"].as_str().unwrap(), update["newObjectId"].as_str().unwrap());
                if self.refs.get(name).map_or("0000000000000000000000000000000000000000", String::as_str) != old {
                    return (200, json!({ "value": [{ "success": false, "updateStatus": "staleOldObjectId" }] }));
                }
                if new.bytes().all(|b| b == b'0') { self.refs.remove(name); } else { self.refs.insert(name.to_owned(), new.to_owned()); }
                (200, json!({ "value": [{ "success": true, "updateStatus": "succeeded" }] }))
            }
            ("POST", "/pullrequests") if self.closed => (403, json!({ "message": "TF401027: sem permissão" })),
            ("POST", "/pullrequests") => {
                self.pull = body.clone();
                (201, json!({ "pullRequestId": 5 }))
            }
            ("POST", "/pullRequests/5/threads") => (200, json!({})),
            ("GET", "/pullrequests") => (200, json!({ "value": [] })),
            _ => (404, json!({ "message": format!("{verb} {url}") })),
        }
    }

    /// Publica `wanted` (caminho e conteúdo; `None` apaga). O conteúdo de um arquivo é o próprio id dele.
    fn publish(&mut self, wanted: &[(&str, Option<&str>)], extra: Value) -> Value {
        let list: Vec<Value> = wanted.iter().map(|(path, file)| json!({ "path": path, "executable": path.ends_with(".sh"), "file": file, "blob": file.map(|text| id((text.to_owned(), "blob"))) })).collect();
        let mut params = json!({ "repo": repo(), "branch": "av/x", "title": "Título\ncom quebra", "message": "m", "body": "corpo", "files": list, "rebuild": false });
        params.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        ask_daemon(&OFFICIAL, "pulls/publish", params, |method, p| {
            assert_eq!(method, "http/request");
            let (verb, url) = (p["method"].as_str().unwrap(), p["url"].as_str().unwrap());
            let (status, body) = self.answer(verb, url, &p["json"]);
            self.calls.push((verb.into(), url.into(), p["json"].clone()));
            if p["save"] == true && status == 200 {
                return Ok(json!({ "status": 200, "text": "", "file": body }));
            }
            Ok(json!({ "status": status, "text": body.to_string() }))
        })
    }

    fn at(&self, branch: &str) -> Vec<(&str, &str)> {
        self.commits[&self.refs[&format!("refs/heads/{branch}")]].0.iter().map(|(path, file)| (path.as_str(), file.0.as_str())).collect()
    }

    fn branches(&self) -> Vec<&str> {
        self.refs.keys().map(|name| name.trim_start_matches("refs/heads/")).collect()
    }
}

fn repo() -> Value {
    json!({ "host": "dev.azure.com", "owner": "org/Meu Projeto", "repo": "app" })
}

/// Um repositório com três arquivos na `main`, e o commit dela.
fn service() -> (Service, String) {
    let mut service = Service::default();
    let start = service.commit(files(&[("a.txt", "a"), ("src/b.txt", "b"), ("src/c/d.txt", "d")]), None);
    service.refs.insert("refs/heads/main".into(), start.clone());
    (service, start)
}

#[test]
fn a_primeira_publicacao_cria_a_branch_e_abre_o_pull_request() {
    let (mut service, start) = service();
    let out = service.publish(&[("a.txt", Some("A")), ("src/b.txt", None), ("novo/é.txt", Some("n")), ("sumiu.txt", None)], json!({ "start": start, "parent": start }));
    assert_eq!((&out["number"], &out["url"]), (&json!(5), &json!("https://dev.azure.com/org/Meu%20Projeto/_git/app/pullrequest/5")), "{out}");
    assert_eq!(service.at("av/x"), [("a.txt", "A"), ("novo/é.txt", "n"), ("src/c/d.txt", "d")]);
    assert_eq!(service.pull, json!({ "sourceRefName": "refs/heads/av/x", "targetRefName": "refs/heads/main", "title": "Título com quebra", "description": "corpo" }));
    assert_eq!(out["commit"], json!(service.refs["refs/heads/av/x"]));
    assert_eq!(service.at("main").len(), 3, "a branch padrão não se mexe");
    assert!(!service.calls.iter().any(|(_, url, _)| url.contains("/threads")), "nada a avisar");
}

#[test]
fn a_segunda_publicacao_desfaz_o_que_saiu_da_mudanca() {
    let (mut service, start) = service();
    let first = service.publish(&[("a.txt", Some("A")), ("src/b.txt", None), ("x/novo.txt", Some("n")), ("src/c/d.txt", Some("D"))], json!({ "start": start, "parent": start }));
    // A tarefa voltou atrás em tudo, menos no `a.txt`, que mudou de novo.
    let published = first["commit"].clone();
    let next = |parent: &Value| json!({ "start": start, "parent": parent, "expected": parent, "number": 5 });
    let out = service.publish(&[("a.txt", Some("AA"))], next(&published));
    assert_eq!(out["number"], 5, "{out}");
    // De novo sem mudar nada: o arquivo que já está lá não vira uma mudança vazia, e o commit é o mesmo.
    let same = service.publish(&[("a.txt", Some("AA"))], next(&out["commit"]));
    assert_eq!(same["commit"], out["commit"], "{same}");
    assert_eq!(service.at("av/x"), [("a.txt", "AA"), ("src/b.txt", "b"), ("src/c/d.txt", "d")]);
    let now = &service.refs["refs/heads/av/x"];
    assert_eq!(service.commits[now].1.as_ref().map(|p| json!(p)), Some(published), "o commit continua o anterior");
    assert_eq!(service.branches(), ["av/x", "main"]);
    assert_eq!(service.calls.iter().filter(|(verb, url, _)| verb == "POST" && url.contains("/pullrequests?")).count(), 1, "o PR já existe");
}

#[test]
fn branch_com_commit_de_fora_nao_e_sobrescrita_sem_refazer() {
    let (mut service, start) = service();
    let first = service.publish(&[("a.txt", Some("A"))], json!({ "start": start, "parent": start }))["commit"].clone();
    let theirs = service.commit(files(&[("deles.txt", "x")]), first.as_str());
    service.refs.insert("refs/heads/av/x".into(), theirs.clone());
    let out = service.publish(&[("a.txt", Some("B"))], json!({ "start": start, "parent": first, "expected": first, "number": 5 }));
    assert_eq!(out["error"]["code"], codes::CONFLICT, "{out}");
    // O usuário viu o aviso e mandou refazer a partir de `start`.
    let again = json!({ "start": start, "parent": start, "expected": theirs, "number": 5, "rebuild": true });
    service.closed = true;
    let out = service.publish(&[("a.txt", Some("B"))], again.clone());
    assert!(out["error"]["message"].as_str().unwrap().contains("Force push"), "{out}");
    assert_eq!((service.branches(), &service.refs["refs/heads/av/x"]), (vec!["av/x", "main"], &theirs), "a temporária some também quando a troca falha");
    service.closed = false;
    let out = service.publish(&[("a.txt", Some("B"))], again);
    assert_eq!(out["number"], 5, "{out}");
    assert_eq!(service.at("av/x"), [("a.txt", "B"), ("src/b.txt", "b"), ("src/c/d.txt", "d")]);
    assert_eq!(service.branches(), ["av/x", "main"], "a branch temporária some");
}

#[test]
fn publicar_recusa_a_branch_padrao_a_que_ja_existe_e_o_commit_que_nao_esta_la() {
    let (mut service, start) = service();
    let refused = |service: &mut Service, extra: Value| {
        let out = service.publish(&[("a.txt", Some("A"))], extra);
        assert_eq!(out["error"]["code"], codes::CONFLICT, "{out}");
        assert!(service.calls.iter().all(|(verb, _, _)| verb == "GET"), "nada foi gravado");
        out["error"]["message"].as_str().unwrap().to_owned()
    };
    refused(&mut service, json!({ "start": start, "parent": start, "branch": "main" }));
    let missing = "c".repeat(40);
    assert!(refused(&mut service, json!({ "start": missing, "parent": missing })).contains("publique a branch do projeto"));
    service.refs.insert("refs/heads/av/x".into(), start.clone());
    assert!(refused(&mut service, json!({ "start": start, "parent": start })).contains("já existe"));
}

#[test]
fn sem_o_pull_request_a_branch_nova_nao_fica() {
    let (mut service, start) = service();
    service.closed = true;
    let out = service.publish(&[("a.txt", Some("A"))], json!({ "start": start, "parent": start }));
    assert!(out["error"]["message"].as_str().unwrap().contains("TF401027"), "{out}");
    assert_eq!(service.branches(), ["main"], "a próxima tentativa começa do zero");
    service.closed = false;
    assert_eq!(service.publish(&[("a.txt", Some("A"))], json!({ "start": start, "parent": start }))["number"], 5);
}

#[test]
fn o_bit_de_execucao_que_nao_vai_e_dito_num_comentario() {
    let (mut service, start) = service();
    let first = service.publish(&[("x.sh", Some("echo"))], json!({ "start": start, "parent": start }))["commit"].clone();
    let comments = |service: &Service| service.calls.iter().filter(|(_, url, _)| url.contains("/threads")).map(|c| c.2.clone()).collect::<Vec<_>>();
    let told = comments(&service);
    assert_eq!((told.len(), &told[0]["status"]), (1, &json!(4)), "não segura a conclusão do PR");
    assert!(told[0]["comments"][0]["content"].as_str().unwrap().contains("- `x.sh`"));
    assert_eq!(service.pull["description"], "corpo", "o texto do PR é o que foi pedido");
    service.publish(&[("x.sh", Some("echo 2"))], json!({ "start": start, "parent": first, "expected": first, "number": 5 }));
    assert_eq!(comments(&service).len(), 1, "o mesmo arquivo não é dito de novo");
}

#[test]
fn a_descricao_longa_e_cortada_no_teto_do_servico() {
    let (mut service, start) = service();
    service.publish(&[("a.txt", Some("A"))], json!({ "start": start, "parent": start, "body": "😀".repeat(2500) }));
    let sent = service.pull["description"].as_str().unwrap();
    assert!((3999..=4000).contains(&sent.encode_utf16().count()) && sent.ends_with("caracteres)"));
}

fn raw_pull(extra: Value) -> Value {
    let mut pull = json!({ "pullRequestId": 7, "title": "T", "description": "d", "status": "active", "sourceRefName": "refs/heads/av/x",
        "lastMergeSourceCommit": { "commitId": "a".repeat(40) }, "creationDate": "2026-12-01T00:00:00Z", "mergeStatus": "succeeded",
        "repository": { "project": { "id": PROJECT } }, "createdBy": { "id": ME }, "reviewers": [] });
    pull.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    pull
}

fn policy(kind: &str, status: &str, settings: Value) -> Value {
    json!({ "status": status, "configuration": { "isEnabled": true, "isBlocking": true, "type": { "id": kind }, "settings": settings } })
}

const STATUS_POLICY: &str = "cbdc66da-9728-4af8-aada-9a5a32e4a226";

fn see(pull: Value, policies: (u16, Value), on_pull: Value, on_commit: Value) -> (Value, Vec<crate::testing::Sent>) {
    let (out, sent) = ask(&OFFICIAL, "pulls/view", json!({ "repo": repo(), "number": 7 }), move |_, url, _| {
        if url.contains("/refs?") {
            (200, json!({ "value": [{ "name": "refs/heads/av/x2", "objectId": "c".repeat(40) }, { "name": "refs/heads/av/x", "objectId": "b".repeat(40) }] }))
        } else if url.contains("/policy/evaluations") {
            policies.clone()
        } else if url.contains("/pullRequests/7/statuses") {
            (200, json!({ "value": on_pull }))
        } else if url.contains("/statuses") {
            (200, json!({ "value": on_commit }))
        } else {
            (200, pull.clone())
        }
    });
    (out["pull"].clone(), sent)
}

#[test]
fn o_pull_request_aberto_mostra_o_commit_da_branch_e_junta_os_checks() {
    let mut build = policy(BUILD_POLICY, "rejected", json!({ "displayName": "CI" }));
    build["context"] = json!({ "buildId": 42 });
    let mut old = policy(BUILD_POLICY, "approved", json!({ "displayName": "Lento" }));
    old["context"] = json!({ "buildId": 43, "isExpired": true });
    let policies = json!({ "value": [build, old,
        policy(STATUS_POLICY, "approved", json!({ "statusGenre": "sonar", "statusName": "gate" })),
        policy(BUILD_POLICY, "notApplicable", json!({ "displayName": "Outro" })),
        policy(REVIEW_POLICIES[0], "queued", json!({ "minimumApproverCount": 1 }))] });
    let status = |id: u64, genre: &str, name: &str, state: &str, url: &str| json!({ "id": id, "state": state, "targetUrl": url, "context": { "genre": genre, "name": name } });
    let on_pull = json!([status(1, "sonar", "gate", "pending", "https://s/1"), status(1, "x", "lint", "failed", "https://x/1"), status(3, "x", "lint", "succeeded", "https://x/3")]);
    let on_commit = json!([status(9, "ci", "build", "failed", "https://dev.azure.com/org/p/_build/results?buildId=42&view=x"), status(9, "sonar", "gate", "failed", "https://s/9"),
        status(9, "", "deploy", "error", "https://d "), status(9, "", "nada", "notApplicable", "https://n")]);
    let (pull, sent) = see(raw_pull(json!({})), (200, policies), on_pull, on_commit);
    assert_eq!((&pull["commit"], &pull["state"], &pull["branch"], &pull["same_repo"]), (&json!("b".repeat(40)), &json!("open"), &json!("av/x"), &json!(true)), "{pull}");
    assert_eq!(pull["checks"], json!({ "passed": 2, "pending": 1, "failed": 2, "failing": [
        { "name": "CI", "url": "https://dev.azure.com/org/Meu%20Projeto/_build/results?buildId=42" }, { "name": "deploy", "url": "https://d" }] }));
    assert_eq!(pull["standing"], json!({ "draft": false, "merge": null, "review": "required" }));
    let asked = sent.iter().find(|s| s.1.contains("/policy/")).unwrap();
    assert_eq!(asked.1, format!("https://dev.azure.com/org/Meu%20Projeto/_apis/policy/evaluations?artifactId=vstfs%3A%2F%2F%2FCodeReview%2FCodeReviewId%2F{PROJECT}%2F7&api-version=7.1-preview"));
}

#[test]
fn o_que_falta_para_concluir_sai_dos_votos_e_das_politicas() {
    let standing = |extra: Value, policies: Value| see(raw_pull(extra), (200, json!({ "value": policies })), json!([]), json!([])).0["standing"].clone();
    let is = |draft: bool, merge: Value, review: Value| json!({ "draft": draft, "merge": merge, "review": review });
    let votes = |votes: &[i64]| json!(votes.iter().map(|v| json!({ "id": ME, "vote": v })).collect::<Vec<_>>());
    let approved = json!([policy(REVIEW_POLICIES[0], "approved", json!({}))]);
    assert_eq!(standing(json!({ "reviewers": votes(&[10, 0]) }), approved), is(false, json!("ready"), json!("approved")));
    assert_eq!(standing(json!({ "mergeStatus": "conflicts", "isDraft": true }), json!([])), is(true, json!("conflict"), json!("not_reviewed")));
    assert_eq!(standing(json!({ "mergeStatus": "queued", "reviewers": votes(&[10, -5]) }), json!([])), is(false, json!(null), json!("changes_requested")));
    let running = json!([policy("40e92b44-2fe1-4dd6-b3d8-74a9c21d0c6e", "running", json!({}))]);
    assert_eq!(standing(json!({}), running), is(false, json!(null), json!("not_reviewed")), "outra política obrigatória também segura");
}

#[test]
fn sem_poder_ler_as_politicas_o_pull_request_ainda_vem_sem_dizer_que_esta_pronto() {
    let (pull, _) = see(raw_pull(json!({ "reviewers": [{ "vote": 10 }] })), (403, json!({ "message": "sem acesso" })), json!([]), json!([]));
    assert!(pull["checks"].is_null() && pull["checks_error"].as_str().unwrap().contains("sem acesso"), "{pull}");
    assert_eq!(pull["standing"], json!({ "draft": false, "merge": null, "review": null }));
}

#[test]
fn as_listas_separam_abertos_concluidos_e_forks() {
    let old = raw_pull(json!({ "pullRequestId": 1, "status": "completed", "closedDate": "2026-12-20T10:00:00Z" }));
    let new = raw_pull(json!({ "pullRequestId": 2, "status": "completed", "closedDate": "2026-12-01T10:00:00Z" }));
    let (out, sent) = ask(&OFFICIAL, "pulls/list", json!({ "repo": repo(), "state": "merged", "limit": 30 }), move |_, _, _| (200, json!({ "value": [new, old] })));
    assert_eq!(out["pulls"].as_array().unwrap().iter().map(|p| (p["number"].as_u64().unwrap(), p["state"].as_str().unwrap())).collect::<Vec<_>>(), [(1, "merged"), (2, "merged")]);
    assert!(sent[0].1.contains("queryTimeRangeType=closed") && sent[0].1.contains("minTime=20"), "{}", sent[0].1);
    let fork = raw_pull(json!({ "pullRequestId": 3, "forkSource": { "repository": {} } }));
    let (out, sent) = ask(&OFFICIAL, "pulls/find", json!({ "repo": repo(), "branch": "av/x" }), move |_, url, _| {
        if url.contains("/refs?") { (200, json!({ "value": [] })) } else { (200, json!({ "value": [fork, raw_pull(json!({}))] })) }
    });
    assert_eq!(out["pulls"].as_array().unwrap().iter().map(|p| p["number"].as_u64().unwrap()).collect::<Vec<_>>(), [7], "a branch de um fork é de outro repositório");
    assert!(sent[0].1.contains("sourceRefName=refs%2Fheads%2Fav%2Fx&") && sent[0].1.contains("status=active"));
    let done = raw_pull(json!({ "status": "completed" }));
    let (out, sent) = ask(&OFFICIAL, "pulls/find", json!({ "repo": repo(), "branch": "av/x", "state": "merged" }), move |_, _, _| (200, json!({ "value": [done] })));
    assert_eq!((&out["pulls"][0]["state"], sent.len()), (&json!("merged"), 1), "o commit é o que foi mesclado, e não o da branch agora");
    assert!(sent[0].1.contains("status=completed"));
}

#[test]
fn texto_do_pull_request_so_muda_se_ninguem_o_editou() {
    let net = |verb: &str, _: &str, _: &Value| (200, raw_pull(if verb == "PATCH" { json!({ "title": "Novo" }) } else { json!({ "description": null }) }));
    let (out, _) = ask(&OFFICIAL, "pulls/text", json!({ "repo": repo(), "number": 7 }), net);
    assert_eq!(out, json!({ "title": "T", "body": "" }));
    let edit = |change: Value, expected: Value| {
        let mut params = json!({ "repo": repo(), "number": 7, "title": null, "body": null, "expected": expected });
        params.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        ask(&OFFICIAL, "pulls/edit", params, net)
    };
    let seen = json!({ "title": "T", "body": "" });
    let (out, sent) = edit(json!({ "title": "Novo" }), seen.clone());
    assert_eq!(out, json!({ "title": "Novo", "body": "d" }));
    assert_eq!((sent.last().unwrap().0.as_str(), &sent.last().unwrap().2), ("PATCH", &json!({ "title": "Novo" })), "só o que mudou");
    for (change, expected, code) in [(json!({ "title": "Novo" }), json!({ "title": "Outro", "body": "" }), codes::CONFLICT), (json!({ "body": "x".repeat(4001) }), seen, codes::INVALID)] {
        let (out, sent) = edit(change, expected);
        assert_eq!(out["error"]["code"], code, "{out}");
        assert!(sent.iter().all(|(verb, _, _)| verb == "GET"));
    }
}

#[test]
fn a_issue_e_o_work_item_e_quem_fecha_e_a_categoria_do_estado() {
    let state = |state: &'static str, category: Option<&'static str>| ask(&OFFICIAL, "issues/view", json!({ "repo": repo(), "number": 9 }), move |_, url, _| {
        match (url.contains("/states?"), category) {
            (true, Some(category)) => (200, json!({ "value": [{ "name": state, "category": category }] })),
            (true, None) => (403, json!({})),
            _ => (200, json!({ "id": 9, "fields": { "System.Title": "Item", "System.State": state, "System.WorkItemType": "Bug", "System.TeamProject": "Outro" } })),
        }
    }).0;
    assert_eq!(state("Entregue", Some("Completed")), json!({ "title": "Item", "state": "closed" }));
    assert_eq!(state("Resolved", Some("Resolved"))["state"], "open");
    assert_eq!((&state("Done", None)["state"], &state("Active", None)["state"]), (&json!("closed"), &json!("open")), "sem a categoria, o nome padrão");
}

#[test]
fn o_repositorio_e_conferido_antes_de_entrar_num_endereco() {
    let parse = |host: &str, owner: &str, name: &str| Repo::parse(&json!({ "host": host, "owner": owner, "repo": name })).ok().map(|r| (r.org.clone(), r.web()));
    assert_eq!(parse("dev.azure.com", "org/Ação 1", "meu app"), Some(("https://dev.azure.com/org".into(), "https://dev.azure.com/org/A%C3%A7%C3%A3o%201/_git/meu%20app".into())));
    assert_eq!(parse("Org.visualstudio.com", "P", "app"), Some(("https://org.visualstudio.com".into(), "https://org.visualstudio.com/P/_git/app".into())));
    for (host, owner, name) in [
        ("evil.com", "org/P", "app"), ("dev.azure.com.evil.com", "org/P", "app"), ("a.b.visualstudio.com", "P", "app"), ("dev.azure.com", "P", "app"),
        ("dev.azure.com", "org/..", "app"), ("dev.azure.com", "o?g/P", "app"), ("dev.azure.com", "org/P/x", "app"), ("dev.azure.com", "org/P", "a/b"), ("dev.azure.com", "org/P", ""),
    ] {
        assert_eq!(parse(host, owner, name), None, "{host} {owner} {name}");
    }
}

/// Dois repositórios do mesmo projeto. `builds`: o que o Azure Pipelines responde.
fn overview(builds: (u16, Value)) -> (Value, Vec<crate::testing::Sent>) {
    overview_with(builds, (200, json!({ "value": [policy(BUILD_POLICY, "rejected", json!({}))] })))
}

fn overview_with(builds: (u16, Value), policies: (u16, Value)) -> (Value, Vec<crate::testing::Sent>) {
    let asked = json!({ "repos": [{ "id": 0, "host": "dev.azure.com", "owner": "org/P", "repo": "app" }, { "id": 1, "host": "dev.azure.com", "owner": "org/P", "repo": "web" }, { "id": 2, "host": "dev.azure.com", "owner": "org", "repo": "x" }] });
    ask(&OFFICIAL, "repos/status", asked, move |_, url, _| {
        let mine = raw_pull(json!({ "pullRequestId": 1 }));
        let theirs = raw_pull(json!({ "pullRequestId": 2, "createdBy": { "id": PROJECT }, "reviewers": [{ "id": ME.to_uppercase(), "vote": 0 }] }));
        match url {
            url if url.contains("connectionData") => (200, json!({ "authenticatedUser": { "id": ME } })),
            url if url.contains("/build/builds") => builds.clone(),
            url if url.contains("/wiql") => (200, json!({ "workItems": [{ "id": 1 }, { "id": 2 }, { "id": 3 }] })),
            url if url.contains("/policy/") => policies.clone(),
            url if url.contains("/pushes") => (200, json!({ "value": [{ "date": "2026-12-28T10:00:00Z" }] })),
            url if url.contains("/pullrequests") => (200, json!({ "value": [mine, theirs] })),
            url if url.contains("/repositories/web") => (404, json!({ "message": "TF401019" })),
            _ => (200, json!({ "id": PROJECT, "defaultBranch": "refs/heads/main" })),
        }
    })
}

#[test]
fn estado_do_repositorio_conta_os_prs_os_itens_e_o_ci_do_ultimo_commit() {
    let build = |commit: &str, status: &str, result: Value, url: &str| json!({ "sourceVersion": commit, "status": status, "result": result, "_links": { "web": { "href": url } } });
    let builds = json!({ "value": [build("b", "completed", json!("succeeded"), "https://ci/1"), build("b", "completed", json!("failed"), "https://ci/2"), build("a", "inProgress", Value::Null, "https://ci/3")] });
    let (out, sent) = overview((200, builds));
    let repo = &out["repos"][0];
    assert_eq!((&repo["repo"], &repo["ci"], &repo["ci_url"], &repo["default_branch"], &repo["error"]), (&json!("P/app"), &json!("failure"), &json!("https://ci/2"), &json!("main"), &Value::Null), "{out}");
    assert_eq!((&repo["open_prs"], &repo["my_prs"], &repo["my_prs_failing"], &repo["review_requested"], &repo["open_issues"]), (&json!(2), &json!(1), &json!(1), &json!(1), &json!(3)));
    assert_eq!((&repo["pushed_at"], &repo["links"]["open_issues"]), (&json!("2026-12-28T10:00:00Z"), &json!("https://dev.azure.com/org/P/_workitems")));
    assert!(out["repos"][1]["error"].as_str().unwrap().contains("TF401019"), "um que falha não derruba os outros");
    assert!(out["repos"][2]["error"].is_string());
    assert_eq!(sent.iter().filter(|s| s.1.contains("connectionData")).count(), 1);
}

#[test]
fn sem_ler_os_builds_o_resto_do_repositorio_ainda_vem() {
    let repo = overview((403, json!({ "message": "sem acesso" }))).0["repos"][0].clone();
    assert_eq!((&repo["ci"], &repo["open_prs"]), (&json!("none"), &json!(2)));
    let error = repo["error"].as_str().unwrap();
    assert!(error.contains("CI (") && error.contains("sem acesso"), "{error}");
}

#[test]
fn sem_ler_as_politicas_o_estado_nao_diz_que_nenhum_pr_falhou() {
    let repo = overview_with((200, json!({ "value": [] })), (403, json!({ "message": "sem acesso" }))).0["repos"][0].clone();
    assert_eq!((&repo["my_prs"], &repo["open_prs"]), (&json!(1), &json!(2)));
    assert!(repo["error"].as_str().is_some_and(|e| e.contains("PRs próprios com falha (") && e.contains("sem acesso")), "{repo}");
}

#[test]
fn as_ferramentas_de_pull_request_usam_o_repositorio_do_projeto() {
    let call = |name: &str, arguments: Value, remote: Value| {
        let context = json!({ "project": { "remote": remote }, "config": {} });
        ask(&OFFICIAL, "tools/call", json!({ "name": name, "arguments": arguments, "context": context }), |_, url, _| {
            if url.contains("/workitems") { (200, json!({ "value": [{ "id": "31" }] })) } else if url.contains("statuses") || url.contains("/refs?") || url.contains("/policy/") { (200, json!({ "value": [] })) } else { (200, raw_pull(json!({}))) }
        })
    };
    let remote = json!({ "provider": "azure_devops", "host": "dev.azure.com", "owner": "org/P", "repo": "app" });
    let (reply, sent) = call("pull_comment", json!({ "number": "7", "body": "pronto" }), remote.clone());
    assert_eq!(reply["isError"], false, "{reply}");
    assert_eq!((sent[0].0.as_str(), sent[0].1.as_str()), ("POST", "https://dev.azure.com/org/P/_apis/git/repositories/app/pullRequests/7/threads?api-version=7.1"));
    assert_eq!(sent[0].2, json!({ "comments": [{ "parentCommentId": 0, "content": "pronto", "commentType": 1 }], "status": 1 }));
    let (reply, _) = call("pull_get", json!({ "number": 7 }), remote);
    assert_eq!((&reply["structuredContent"]["number"], &reply["structuredContent"]["work_items"]), (&json!(7), &json!(["31"])), "{reply}");
    let (reply, sent) = call("pull_list", json!({}), json!({ "provider": "github", "host": "github.com", "owner": "a", "repo": "b" }));
    assert_eq!((reply["isError"] == true, sent.len()), (true, 0));
}
