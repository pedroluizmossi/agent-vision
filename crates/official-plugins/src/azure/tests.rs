use serde_json::{Value, json};

use super::*;
use crate::testing::ask;

const ORG: &str = "https://dev.azure.com/org";
const GUID: &str = "6f1c1c1e-0000-4000-8000-0000000000ab";

fn config(extra: Value) -> Map<String, Value> {
    let mut config = json!({ "organization": "org", "project": "Meu Projeto", "team": "Time A", "backlog": "requirements" });
    config.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    config.as_object().unwrap().clone()
}

fn board(extra: Value) -> Board {
    Board::of(&config(extra), &Value::Null, &json!({})).unwrap().unwrap()
}

fn work_item(id: u64, fields: Value) -> Value {
    let mut all = json!({ "System.Title": format!("Item {id}"), "System.State": "Active", "System.WorkItemType": "Bug", "System.TeamProject": "Meu Projeto" });
    all.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    json!({ "id": id, "fields": all })
}

#[test]
fn o_recorte_vem_da_configuracao_do_link_ou_do_remote() {
    let of = |config: Value, remote: Value| Board::of(config.as_object().unwrap(), &remote, &json!({})).map(|b| b.map(|b| (b.org, b.project, b.team)));
    let expected = |org: &str, project: &str, team: Option<&str>| Ok(Some((org.to_owned(), project.to_owned(), team.map(str::to_owned))));
    let link = "https://dev.azure.com/org/Meu%20Projeto/_boards/board/t/Time%20A/Stories";
    assert_eq!(of(json!({ "board": link }), Value::Null), expected(ORG, "Meu Projeto", Some("Time A")));
    let old = json!({ "board": link, "organization": "antiga", "project": "Antigo", "team": "Outro" });
    assert_eq!(of(old, Value::Null), expected(ORG, "Meu Projeto", Some("Time A")), "o link colado vale sobre os campos");
    let only_project = json!({ "board": "https://dev.azure.com/org/P/_workitems", "team": "Outro" });
    assert_eq!(of(only_project, Value::Null), expected(ORG, "P", Some("Outro")), "o que o link não diz sai do campo");
    assert_eq!(of(json!({ "organization": "org", "project": "P" }), Value::Null), expected(ORG, "P", None));
    for (typed, org) in [("org.visualstudio.com", "https://org.visualstudio.com"), ("dev.azure.com/org/", ORG)] {
        assert_eq!(of(json!({ "organization": typed, "project": "P" }), Value::Null), expected(org, "P", None), "sem o https://: {typed}");
    }
    let remote = |host: &str, owner: &str| json!({ "provider": "azure_devops", "host": host, "owner": owner, "repo": "r" });
    assert_eq!(of(json!({}), remote("dev.azure.com", "org/P")), expected(ORG, "P", None));
    assert_eq!(of(json!({}), remote("org.visualstudio.com", "P")), expected("https://org.visualstudio.com", "P", None));
    assert_eq!(of(json!({}), json!({ "provider": "github", "host": "github.com", "owner": "a", "repo": "b" })), Ok(None));
    assert_eq!(of(json!({}), Value::Null), Ok(None));
    for bad in [json!({ "organization": "https://evil.com/org", "project": "P" }), json!({ "board": "https://evil.com/org/P/_boards" }), json!({ "organization": "https://dev.azure.com/a/b", "project": "P" })] {
        assert!(of(bad.clone(), Value::Null).is_err(), "{bad}");
    }
}

#[test]
fn o_nivel_vem_do_link_ate_o_usuario_escolher_outro() {
    let category = |config: Value| Board::of(config.as_object().unwrap(), &Value::Null, &json!({})).unwrap().unwrap().category;
    let link = "https://org.visualstudio.com/DefaultCollection/P/_backlogs/backlog/Time/Features?showParents=true";
    assert_eq!(category(json!({ "board": link, "backlog": "auto" })), Some("Microsoft.FeatureCategory"));
    assert_eq!(category(json!({ "board": link, "backlog": "all" })), None);
    assert_eq!(category(json!({ "board": link, "backlog": "epics" })), Some("Microsoft.EpicCategory"));
    assert_eq!(category(json!({ "board": "https://dev.azure.com/org/P/_sprints/taskboard/Time/P/Sprint%201" })), None);
}

#[test]
fn sprint_atual_so_com_time() {
    let ask = |config: Value| Board::of(config.as_object().unwrap(), &Value::Null, &json!({ "sprint": true }));
    assert!(ask(json!({ "organization": "org", "project": "P" })).is_err());
    let check = |config: Value| Board::of(config.as_object().unwrap(), &Value::Null, &Value::Null);
    assert!(check(json!({ "organization": "org" })).is_err_and(|e| e.message.contains("projeto")));
    assert!(check(json!({ "current_sprint": true })).is_err_and(|e| e.message.contains("time")));
    assert!(ask(json!({ "organization": "org", "project": "P", "team": "T" })).unwrap().unwrap().sprint);
}

#[test]
fn a_consulta_escapa_aspas_e_sem_time_olha_os_ultimos_meses() {
    let mut plain = board(json!({ "team": "", "backlog": "all", "project": "D'Ávila" }));
    plain.mine = true;
    let wiql = plain.wiql(Some("l'x"), None);
    assert!(wiql.contains("[System.TeamProject] = 'D''Ávila'") && wiql.contains("CONTAINS 'l''x'") && wiql.contains("@Today - 180") && wiql.contains("@Me"), "{wiql}");
    let areas = Areas { field: "System.AreaPath] OR 1=1".into(), values: vec![("P\\A".into(), true), ("P\\B".into(), false)] };
    let team = board(json!({ "current_sprint": true })).wiql(None, Some(&areas));
    assert!(team.contains("([System.AreaPathOR11] UNDER 'P\\A' OR [System.AreaPathOR11] = 'P\\B')"), "{team}");
    assert!(team.contains("IN GROUP 'Microsoft.RequirementCategory'") && team.contains("@CurrentIteration('[Meu Projeto]\\Time A')"), "{team}");
}

/// O serviço com um time, dois itens e o pai de um deles. `known`: a organização tem os campos extras.
fn service(known: bool) -> impl FnMut(&str, &str, &Value) -> (u16, Value) {
    move |_, url, body| {
        if url.contains("teamfieldvalues") {
            return (200, json!({ "field": { "referenceName": "System.AreaPath" }, "values": [{ "value": "Meu Projeto\\A", "includeChildren": true }] }));
        }
        if url.contains("/wiql") {
            return (200, json!({ "workItems": [{ "id": 2 }, { "id": 1 }] }));
        }
        if url.contains("workitemsbatch") {
            let extra = body["fields"].as_array().unwrap().iter().any(|f| f == "System.Parent");
            if extra && !known {
                return (400, json!({ "message": "TF51535: Cannot find field Microsoft.VSTS.CMMI.Blocked." }));
            }
            let all = [work_item(1, json!({ "System.Parent": 9 })), work_item(2, json!({})), work_item(9, json!({ "System.WorkItemType": "Feature" }))];
            let wanted = body["ids"].as_array().unwrap();
            return (200, json!({ "value": all.iter().filter(|i| wanted.contains(&i["id"])).collect::<Vec<_>>() }));
        }
        (404, json!({ "message": "TF401232: não existe" }))
    }
}

#[test]
fn a_lista_segue_a_ordem_da_consulta_e_traz_o_pai() {
    let (out, sent) = ask(&OFFICIAL, "work_items/list", json!({ "config": config(json!({})), "project": {} }), service(true));
    let items = out["items"].as_array().unwrap();
    assert_eq!(items.iter().map(|i| i["id"].as_str().unwrap()).collect::<Vec<_>>(), ["2", "1"], "{out}");
    assert_eq!(items[1]["parent"], json!({ "id": "9", "title": "Item 9", "kind": "Feature", "state": "Active", "url": format!("{ORG}/Meu%20Projeto/_workitems/edit/9") }));
    assert!(sent[0].1.starts_with(&format!("{ORG}/Meu%20Projeto/Time%20A/_apis/work/teamsettings/teamfieldvalues")), "{}", sent[0].1);
}

#[test]
fn o_pai_que_esta_na_propria_lista_nao_e_pedido_de_novo() {
    let mut base = service(true);
    let (out, sent) = ask(&OFFICIAL, "work_items/list", json!({ "config": config(json!({})), "project": {} }), move |verb, url, body| {
        if url.contains("/wiql") { (200, json!({ "workItems": [{ "id": 9 }, { "id": 1 }] })) } else { base(verb, url, body) }
    });
    assert_eq!(out["items"][1]["parent"]["title"], "Item 9", "{out}");
    assert_eq!(sent.iter().filter(|s| s.1.contains("workitemsbatch")).count(), 1);
}

#[test]
fn a_lista_se_refaz_sem_os_campos_que_a_organizacao_nao_tem() {
    let (out, sent) = ask(&OFFICIAL, "work_items/list", json!({ "config": config(json!({})), "project": {} }), service(false));
    assert_eq!(out["items"].as_array().unwrap().len(), 2, "{out}");
    assert_eq!(sent.iter().filter(|s| s.1.contains("workitemsbatch")).count(), 3, "a recusada, a refeita e a dos pais");
}

#[test]
fn item_aberto_traz_texto_em_markdown_parentes_prs_anexos_e_comentarios() {
    let mut item = work_item(1, json!({
        "System.Description": "<p>Olá <b>mundo</b></p>", "Microsoft.VSTS.Common.AcceptanceCriteria": "- *feito*", "System.Tags": "a; b",
        "System.AssignedTo": { "displayName": "Ana" }, "System.CreatedBy": "Bia <bia@x.com>", "Microsoft.VSTS.Common.Priority": 2,
        "Microsoft.VSTS.CMMI.Blocked": "Yes", "Custom.MotivodoImpedimento": "<p>Falta acesso</p>", "System.IterationPath": "Meu Projeto\\R1\\S2" }));
    item["multilineFieldsFormat"] = json!({ "Microsoft.VSTS.Common.AcceptanceCriteria": "markdown" });
    item["relations"] = json!([
        { "rel": "System.LinkTypes.Hierarchy-Reverse", "url": format!("{ORG}/_apis/wit/workItems/9") },
        { "rel": "ArtifactLink", "url": format!("vstfs:///Git/PullRequestId/{GUID}%2F{GUID}%2F7") },
        { "rel": "ArtifactLink", "url": "vstfs:///GitHub/PullRequest/abc%2f8" },
        { "rel": "AttachedFile", "url": format!("{ORG}/_apis/wit/attachments/{GUID}"), "attributes": { "name": "log 1.txt", "resourceSize": 10 } },
        { "rel": "AttachedFile", "url": format!("https://evil.com/org/_apis/wit/attachments/{GUID}"), "attributes": { "name": "x" } },
    ]);
    let mut list = service(true);
    let (out, _) = ask(&OFFICIAL, "work_items/get", json!({ "config": config(json!({})), "project": {}, "id": "1" }), |verb, url, body| {
        if url.contains("/comments?") {
            return (200, json!({ "comments": [
                { "text": "<div>novo</div>", "createdBy": { "displayName": "Ana" } }, { "text": "x", "isDeleted": true },
                { "text": "@<id>", "format": "markdown", "renderedText": "<p>@Bia</p>" }] }));
        }
        if url.contains("/workitems/1?") { (200, item.clone()) } else { list(verb, url, body) }
    });
    let item = &out["item"];
    assert_eq!(item["body"], "Olá **mundo**\n\n## Critérios de aceite\n\n- *feito*", "{out}");
    assert_eq!((&item["priority"], &item["blocked"], &item["blocked_reason"], &item["sprint"]), (&json!(2), &json!(true), &json!("Falta acesso"), &json!("R1 / S2")));
    assert_eq!((&item["labels"], &item["assignees"], &item["created_by"], &item["parent"]["id"]), (&json!(["a", "b"]), &json!(["Ana"]), &json!("Bia"), &json!("9")));
    assert_eq!(item["pulls"], json!([{ "number": 7, "url": format!("{ORG}/{GUID}/_git/{GUID}/pullrequest/7") }, { "number": 8, "url": null }]));
    assert_eq!(item["attachments"], json!([{ "name": "log 1.txt", "size": 10, "url": format!("{ORG}/_apis/wit/attachments/{GUID}?fileName=log%201.txt") }]));
    let bodies: Vec<&str> = item["comments"].as_array().unwrap().iter().map(|c| c["body"].as_str().unwrap()).collect();
    assert_eq!(bodies, ["@Bia", "novo"], "do mais antigo ao mais novo");
}

#[test]
fn item_ausente_vem_vazio_e_a_pagina_de_login_vira_um_erro_claro() {
    let get = |status: u16| ask(&OFFICIAL, "work_items/get", json!({ "config": config(json!({})), "project": {}, "id": "99" }), move |_, _, _| (status, json!({ "message": "TF401232" }))).0;
    assert_eq!(get(404), json!({ "item": null }));
    for status in [203, 302, 401] {
        assert!(get(status)["error"]["message"].as_str().unwrap().contains("az login"), "{status}");
    }
}

#[test]
fn comentario_e_estado_vao_como_json_patch() {
    let send = |method: &str, extra: Value| {
        let mut params = json!({ "config": config(json!({})), "project": {}, "id": "5" });
        params.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        ask(&OFFICIAL, method, params, |_, _, _| (200, json!({}))).1.remove(0)
    };
    let (verb, url, body) = send("work_items/comment", json!({ "body": "a < b\nc" }));
    assert_eq!((verb.as_str(), url.as_str()), ("PATCH", "https://dev.azure.com/org/_apis/wit/workitems/5?api-version=7.1"));
    assert_eq!(body, json!([{ "op": "add", "path": "/fields/System.History", "value": "a &lt; b<br>c" }]));
    assert_eq!(send("work_items/set_state", json!({ "state": "Closed" })).2, json!([{ "op": "add", "path": "/fields/System.State", "value": "Closed" }]));
}

#[test]
fn estados_do_tipo_ou_so_o_atual_quando_a_lista_falha() {
    let states = |status: u16| ask(&OFFICIAL, "work_items/states", json!({ "config": config(json!({})), "project": {}, "id": "5" }), move |_, url, _| {
        if url.contains("/states?") { (status, json!({ "value": [{ "name": "New" }, { "name": "Active" }] })) } else { (200, work_item(5, json!({}))) }
    }).0["states"].clone();
    assert_eq!(states(200), json!([{ "id": "New", "label": "New", "current": false }, { "id": "Active", "label": "Active", "current": true }]));
    assert_eq!(states(500), json!([{ "id": "Active", "label": "Active", "current": true }]));
}

#[test]
fn colunas_do_board_do_nivel_configurado() {
    let (out, sent) = ask(&OFFICIAL, "work_items/columns", json!({ "config": config(json!({})), "project": {} }), |_, url, _| {
        if url.contains("/backlogs?") {
            (200, json!({ "value": [{ "id": "Microsoft.EpicCategory", "name": "Epics" }, { "id": "Microsoft.RequirementCategory", "name": "Backlog items" }] }))
        } else {
            (200, json!({ "value": [{ "name": "Novo" }, { "name": "Feito" }, { "name": "Novo" }, { "name": " " }, { "name": "x".repeat(200) }] }))
        }
    });
    assert_eq!(out["columns"], json!(["Novo", "Feito"]));
    assert!(sent[1].1.contains("/boards/Backlog%20items/columns"), "{}", sent[1].1);
}

#[test]
fn anexo_so_da_organizacao_e_com_guid() {
    let ok = |url: String| Attachment::parse(ORG, &url).map(|a| a.project);
    assert_eq!(ok(format!("{ORG}/_apis/wit/attachments/{GUID}?fileName=a.png")), Some(None));
    assert_eq!(ok(format!("{ORG}/Meu%20Projeto/_apis/wit/attachments/{GUID}")), Some(Some("Meu Projeto".into())));
    assert_eq!(ok(format!("https://org.visualstudio.com/DefaultCollection/_apis/wit/attachments/{GUID}")), Some(None));
    for url in [
        format!("https://dev.azure.com/outra/_apis/wit/attachments/{GUID}"), format!("https://evil.com/org/_apis/wit/attachments/{GUID}"),
        format!("{ORG}/_apis/wit/attachments/{}", GUID.replace('-', "")), format!("{ORG}/%2e%2e/_apis/wit/attachments/{GUID}"),
        format!("{ORG}/a%2Fb/_apis/wit/attachments/{GUID}"), format!("http://dev.azure.com/org/_apis/wit/attachments/{GUID}"),
    ] {
        assert_eq!(ok(url.clone()), None, "{url}");
    }
    let image = |url: String| ask(&OFFICIAL, "work_items/image", json!({ "config": config(json!({})), "project": {}, "url": url }), |_, _, _| (200, Value::Null));
    let (out, sent) = image(format!("{ORG}/_apis/wit/attachments/{GUID}?fileName=a.png"));
    assert_eq!((out, sent[0].1.as_str()), (json!({ "file": "arquivo" }), format!("{ORG}/Meu%20Projeto/_apis/wit/attachments/{GUID}?api-version=7.1").as_str()));
    let (out, sent) = image("https://imgur.com/a.png".into());
    assert!(out["file"].is_null() && sent.is_empty(), "imagem de fora não sai com o login");
}

#[test]
fn a_credencial_so_vale_nos_dominios_do_azure_devops() {
    for host in ["dev.azure.com", "org.visualstudio.com"] {
        assert_eq!(auth(host, &Map::new()).len(), 3, "{host}");
    }
    for host in ["evil.com", "dev.azure.com.evil.com", "a.b.visualstudio.com", "visualstudio.com", "management.azure.com"] {
        assert!(auth(host, &Map::new()).is_empty(), "{host}");
    }
}

#[test]
fn as_ferramentas_usam_o_board_do_projeto_e_so_as_que_gravam_o_dizem() {
    let (listed, _) = ask(&OFFICIAL, "tools/list", json!({}), |_, _, _| (500, Value::Null));
    let writes: Vec<_> = listed["tools"].as_array().unwrap().iter()
        .filter(|t| t["annotations"]["readOnlyHint"] == false).map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(writes, ["item_set_state", "comment", "pull_comment"]);

    let context = json!({ "project": { "remote": null }, "config": config(json!({})) });
    let call = |name: &str, arguments: Value| {
        ask(&OFFICIAL, "tools/call", json!({ "name": name, "arguments": arguments, "context": context }), |_, _, _| (200, json!({})))
    };
    let (reply, sent) = call("item_set_state", json!({ "number": 7, "state": "Closed" }));
    assert_eq!(reply["structuredContent"], json!({ "number": "7", "state": "Closed" }), "{reply}");
    assert_eq!((sent[0].0.as_str(), sent[0].1.split('?').next().unwrap()), ("PATCH", "https://dev.azure.com/org/_apis/wit/workitems/7"));
    assert_eq!(item_id(&json!({ "number": "!12" })), Ok("12".into()), "o pull request como o Azure DevOps o cita");
    let (refused, sent) = call("comment", json!({ "number": 7 }));
    assert_eq!((refused["isError"] == true, sent.len()), (true, 0), "sem texto não há comentário");
}
