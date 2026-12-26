//! Os itens dos projetos pelos provedores: que fonte vale para cada projeto, as listas guardadas, o que é pedido ao plugin e
//! o que se aproveita da resposta.
mod provider;

use std::path::PathBuf;
use std::sync::Arc;

use av_core::integrations::{Filters, IntegrationError, Integrations, ProjectRef, ProviderId};
use av_core::providers::{ItemFeatures, Providers};
use provider::{Fake, jira};
use serde_json::{Value, json};
use uuid::Uuid;

fn repo_with_origin(url: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    git2::Repository::init(dir.path()).unwrap().remote("origin", url).unwrap();
    let path = dir.path().to_path_buf();
    (dir, path)
}

fn integrations(fake: &Fake) -> Integrations {
    let providers = Arc::new(Providers::default());
    providers.set_host(Arc::new(fake.clone()));
    Integrations::new(providers)
}

fn id(text: &str) -> ProviderId {
    text.parse().unwrap()
}

fn registered(path: PathBuf) -> ProjectRef {
    ProjectRef { id: Some(Uuid::new_v4()), path, name: "app".into() }
}

fn source(key: &str) -> Value {
    json!({ "source": { "key": key, "label": key, "url": "https://github.com/dono/app", "filters": ["mine"] } })
}

fn items(ids: &[&str]) -> Value {
    json!({ "items": ids.iter().map(|id| json!({ "id": id, "title": format!("Item {id}"), "body": "texto" })).collect::<Vec<_>>() })
}

const NOW: Filters = Filters { mine: None, sprint: None };

#[tokio::test]
async fn lista_pela_fonte_que_o_plugin_diz_e_guarda_por_recorte_filtro_e_busca() {
    let fake = Fake::new();
    let (_dir, path) = repo_with_origin("git@github.com:dono/app.git");
    let github = id("github");
    let integrations = integrations(&fake);
    fake.respond("work_items/source", source("dono/app"));
    fake.respond("work_items/list", items(&["2", "1", "2"]));
    // O falso responde o mesmo para os dois provedores oficiais.
    let sources = integrations.sources(path.clone()).await.unwrap();
    assert_eq!((sources[0].provider.as_str(), sources[0].label.as_str(), sources[0].mine, sources[0].sprint), ("github", "dono/app", true, false));
    assert_eq!(fake.last("work_items/source")["project"]["remote"], json!({ "provider": "github", "host": "github.com", "owner": "dono", "repo": "app" }));

    let list = integrations.list(path.clone(), github.clone(), NOW, None, false).await.unwrap();
    assert_eq!(list.iter().map(|i| (i.id.as_str(), i.body.is_some())).collect::<Vec<_>>(), [("2", false), ("1", false)], "sem repetir, e a lista vem sem corpo");
    let calls = |fake: &Fake| fake.calls().iter().filter(|c| *c == "work_items/list").count();
    integrations.list(path.clone(), github.clone(), NOW, Some(" "), false).await.unwrap();
    assert_eq!(calls(&fake), 1, "a lista fica guardada");
    integrations.list(path.clone(), github.clone(), NOW, Some("erro"), false).await.unwrap();
    integrations.list(path.clone(), github.clone(), Filters { mine: Some(true), sprint: None }, None, false).await.unwrap();
    integrations.list(path.clone(), github.clone(), NOW, None, true).await.unwrap();
    assert_eq!(calls(&fake), 4);
    integrations.forget();
    integrations.list(path, github, NOW, None, false).await.unwrap();
    assert_eq!(calls(&fake), 5, "a configuração mudou: relê");
}

#[tokio::test]
async fn fonte_com_as_issues_desligadas_sai_das_fontes() {
    let fake = Fake::new();
    let (_dir, path) = repo_with_origin("https://github.com/dono/app");
    let integrations = integrations(&fake);
    fake.respond("work_items/source", source("dono/app"));
    fake.fail("work_items/list", IntegrationError::IssuesDisabled("desligadas".into()));
    let off = integrations.list(path.clone(), id("github"), NOW, None, false).await;
    assert!(matches!(off, Err(IntegrationError::IssuesDisabled(_))));
    let left: Vec<String> = integrations.sources(path.clone()).await.unwrap().into_iter().map(|s| s.provider.to_string()).collect();
    assert_eq!(left, ["azure_devops"]);
    integrations.forget();
    assert_eq!(integrations.sources(path).await.unwrap().len(), 2, "mudar a configuração pergunta de novo");
}

#[tokio::test]
async fn sem_fonte_no_projeto_ou_com_o_plugin_desligado_o_motivo_e_dito() {
    let fake = Fake::new();
    let (_dir, path) = repo_with_origin("https://gitlab.com/dono/app");
    fake.respond("work_items/source", json!({ "source": null }));
    let on = integrations(&fake);
    assert!(on.sources(path.clone()).await.unwrap().is_empty());
    assert_eq!(fake.last("work_items/source")["project"]["remote"], Value::Null);
    assert!(matches!(on.list(path.clone(), id("github"), NOW, None, false).await, Err(IntegrationError::NotConfigured(name)) if name == "GitHub"));
    assert!(matches!(on.list(path.clone(), id("outro"), NOW, None, false).await, Err(IntegrationError::NotConfigured(name)) if name == "outro"));
    let off = integrations(&Fake::new().without_github());
    assert!(matches!(off.get(path, id("github"), "1").await, Err(IntegrationError::Off(_, plugin)) if plugin == "github"));
}

#[tokio::test]
async fn fonte_de_plugin_sem_source_vale_para_todo_projeto_cadastrado() {
    let fake = Fake::with(vec![jira(ItemFeatures::default())]);
    fake.respond("work_items/source", json!({ "source": null }));
    fake.respond("work_items/list", items(&["PROJ-1"]));
    fake.respond("work_items/get", json!({ "item": { "id": "PROJ-12", "title": "Tela" } }));
    fake.respond("work_items/comment", json!({}));
    fake.respond("work_items/set_state", json!({}));
    let (_dir, path) = repo_with_origin("https://gitlab.com/dono/app");
    let (project, integrations) = (registered(path.clone()), integrations(&fake));
    let sources = integrations.sources(project.clone()).await.unwrap();
    assert_eq!(sources.iter().map(|s| (s.name.as_str(), s.available, s.mine)).collect::<Vec<_>>(), [("Jira", true, false)]);
    assert!(integrations.sources(path).await.unwrap().is_empty(), "fora de um projeto cadastrado, não vale");
    assert_eq!(integrations.get(project.clone(), id("jira"), "PROJ-12").await.unwrap().provider, "jira");
    assert!(matches!(integrations.get(project.clone(), id("jira"), "PROJ 12; rm").await, Err(IntegrationError::NotFound(_))));
    integrations.comment(project.clone(), id("jira"), "PROJ-12", "feito").await.unwrap();
    assert!(matches!(integrations.comment(project.clone(), id("jira"), "PROJ-12", "  ").await, Err(IntegrationError::Invalid(_))));
    integrations.set_state(project.clone(), id("jira"), "PROJ-12", "Done").await.unwrap();
    // O que ela não declara, o core não pede.
    assert!(integrations.columns(project.clone(), id("jira")).await.unwrap().is_empty());
    assert!(integrations.mentions(project.clone(), id("jira")).await.unwrap().is_empty());
    assert!(integrations.image(project, id("jira"), "PROJ-12", "https://jira.com/a.png").await.unwrap().is_none());
    assert!(!fake.calls().iter().any(|c| c.ends_with("columns") || c.ends_with("mentions") || c.ends_with("image")));
}

#[tokio::test]
async fn id_numerico_so_digitos_e_mudar_o_estado_descarta_a_lista() {
    let fake = Fake::new();
    let (_dir, path) = repo_with_origin("https://github.com/dono/app");
    let integrations = integrations(&fake);
    fake.respond("work_items/source", source("dono/app"));
    fake.respond("work_items/list", items(&["1"]));
    fake.respond("work_items/get", json!({ "item": null }));
    fake.respond("work_items/states", json!({ "states": [{ "id": "open", "label": "Open", "current": true }] }));
    let github = id("github");
    assert!(matches!(integrations.get(path.clone(), github.clone(), "PROJ-1").await, Err(IntegrationError::NotFound(_))));
    assert!(matches!(integrations.get(path.clone(), github.clone(), "#12").await, Err(IntegrationError::NotFound(id)) if id == "12"));
    assert_eq!(fake.last("work_items/get")["id"], "12");
    assert!(integrations.states(path.clone(), github.clone(), "12").await.unwrap()[0].current);
    integrations.list(path.clone(), github.clone(), NOW, None, false).await.unwrap();
    // Mesmo com erro: a fonte pode ter mudado o item antes de falhar.
    fake.fail("work_items/set_state", IntegrationError::Service("caiu".into()));
    assert!(integrations.set_state(path.clone(), github.clone(), "12", "closed").await.is_err());
    assert!(integrations.set_state(path.clone(), github.clone(), "12", "a\nb").await.is_err());
    integrations.list(path, github, NOW, None, false).await.unwrap();
    assert_eq!(fake.calls().iter().filter(|c| *c == "work_items/list").count(), 2);
}

#[tokio::test]
async fn paginas_juntam_sem_repetir_param_no_teto_e_recusam_cursor_repetido() {
    let fake = Fake::with(vec![jira(ItemFeatures::default())]);
    let (_dir, path) = repo_with_origin("https://gitlab.com/dono/app");
    let (project, integrations) = (registered(path), integrations(&fake));
    let mut page = items(&["A-1"]);
    page["next_cursor"] = json!("x");
    fake.respond("work_items/list", page);
    assert!(matches!(integrations.list(project.clone(), id("jira"), NOW, None, true).await, Err(IntegrationError::Service(_))));
    let many: Vec<String> = (0..80).map(|n| format!("A-{n}")).collect();
    let mut page = items(&many.iter().map(String::as_str).collect::<Vec<_>>());
    page["next_cursor"] = json!("y");
    fake.respond("work_items/list", page);
    fake.clear_calls();
    assert_eq!(integrations.list(project, id("jira"), NOW, None, true).await.unwrap().len(), 50);
    assert_eq!(fake.calls().len(), 1, "cheia, não pede outra página");
}

#[tokio::test]
async fn colunas_e_imagens_da_fonte_que_as_tem() {
    let features = ItemFeatures { columns: true, images: true, ..ItemFeatures::default() };
    let fake = Fake::with(vec![jira(features)]);
    let (_dir, path) = repo_with_origin("https://gitlab.com/dono/app");
    let (project, integrations) = (registered(path), integrations(&fake));
    fake.respond("work_items/columns", json!({ "columns": ["Novo", "Feito", "Novo", " ", "x".repeat(200), 3] }));
    assert_eq!(integrations.columns(project.clone(), id("jira")).await.unwrap(), ["Novo", "Feito"]);
    let host: &dyn av_core::providers::ProviderHost = &fake;
    let image = async |bytes: &[u8]| {
        let file = host.put_file(&id("jira"), bytes.to_vec());
        fake.respond("work_items/image", json!({ "file": file }));
        integrations.image(project.clone(), id("jira"), "A-1", "https://jira.com/a.png").await
    };
    let png = b"\x89PNG\r\n\x1a\n0000";
    assert_eq!(image(png).await.unwrap().unwrap().mime, "image/png");
    assert!(matches!(image(b"<svg xmlns='http://www.w3.org/2000/svg'/>").await, Err(IntegrationError::Invalid(_))), "SVG de terceiros não passa");
    assert_eq!(fake.stored_files(), 0, "o arquivo é lido uma vez");
    fake.respond("work_items/image", json!({ "file": null }));
    assert!(integrations.image(project, id("jira"), "A-1", "https://imgur.com/a.png").await.unwrap().is_none());
}

#[test]
fn tarefa_antiga_com_a_origem_gravada_como_enum_continua_lendo() {
    // O JSON de `spec.source` de antes do id de texto: o mesmo formato.
    let spec: av_core::TaskSpec = serde_json::from_value(serde_json::json!({
        "agent": "claude_code",
        "prompt": "corrigir",
        "cwd": "/tmp/projeto",
        "source": { "provider": "azure_devops", "id": "345", "title": "Story", "url": "https://dev.azure.com/a/b/_workitems/edit/345" },
    }))
    .unwrap();
    let source = spec.source.clone().unwrap();
    assert_eq!(source.provider, "azure_devops");
    let back = serde_json::to_value(&spec).unwrap();
    assert_eq!(back["source"]["provider"], "azure_devops");
    // Um id de plugin vale; fora do formato, não.
    assert_eq!(serde_json::from_str::<ProviderId>("\"jira\"").unwrap(), "jira");
    for bad in ["\"Jira\"", "\"j\"", "\"1abc\"", "\"a b\"", "3"] {
        assert!(serde_json::from_str::<ProviderId>(bad).is_err(), "{bad}");
    }
}

/// Um servidor por pedido: o que não responde não leva o outro junto.
#[tokio::test]
async fn estado_dos_repositorios_sai_um_pedido_por_servidor() {
    let fake = Fake::new();
    let providers = av_core::providers::Providers::default();
    providers.set_host(Arc::new(fake.clone()));
    let remote = |host: &str| av_core::providers::Remote {
        provider: "github".parse().unwrap(), host: host.into(), owner: "acme".into(), repo: "app".into(), label: "acme/app".into(), url: String::new(),
    };
    fake.respond("repos/status", json!({ "repos": [{ "id": 0, "open_prs": 1 }, { "id": 1, "open_prs": 2 }, { "id": 2, "open_prs": 3 }] }));
    let repos = [(Uuid::new_v4(), remote("github.com")), (Uuid::new_v4(), remote("git.empresa.com")), (Uuid::new_v4(), remote("github.com"))];
    let found = av_core::providers::pulls::status(&providers, &repos).await;
    assert_eq!(found.iter().map(|r| r.open_prs).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(fake.calls(), ["repos/status", "repos/status"]);
}
