use serde_json::json;

use super::*;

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
        "attachments": [{ "name": "log.txt", "size": 3, "url": "https://jira.example/a" }, { "name": "x", "url": "file:///etc/passwd" }],
        "pulls": [{ "number": 7, "url": "javascript:1" }, { "url": "https://x" }],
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
    assert_eq!(item.attachments.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["log.txt"]);
    assert_eq!(item.pulls, [WorkItemPull { number: 7, url: None }]);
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
