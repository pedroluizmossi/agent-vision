#![cfg(unix)]

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use av_core::integrations::{BacklogLevel, IntegrationError, IntegrationSettings, Integrations, Provider};
use uuid::Uuid;

fn temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// Repositório sem commits com o remote `origin` dado.
fn repo_with_origin(url: &str) -> PathBuf {
    let dir = temp_dir("av-int");
    let repo = git2::Repository::init(&dir).unwrap();
    repo.remote("origin", url).unwrap();
    dir
}

/// `gh` de mentira: registra os argumentos e responde como o de verdade.
fn fake_gh(log: &std::path::Path) -> PathBuf {
    let dir = temp_dir("av-gh");
    let path = dir.join("gh");
    let script = format!(
        r#"#!/bin/sh
echo "$@" >> {log}
case "$2" in
  list) echo '[{{"number":12,"title":"Login quebra","url":"https://github.com/dono/app/issues/12","state":"OPEN","labels":[{{"name":"bug"}}],"assignees":[],"updatedAt":"2026-11-20T10:00:00Z"}}]' ;;
  view)
    if [ "$3" = "99" ]; then echo "GraphQL: Could not resolve to an issue or pull request with the number of 99." >&2; exit 1; fi
    echo '{{"number":'$3',"title":"Login quebra","url":"https://github.com/dono/app/issues/'$3'","state":"OPEN","labels":[],"assignees":[{{"login":"ana"}}],"updatedAt":null,"body":"Ao entrar, a tela fica branca."}}' ;;
  comment) echo "https://github.com/dono/app/issues/$3#issuecomment-1" ;;
  *) echo "comando inesperado" >&2; exit 1 ;;
esac
"#,
        log = log.display()
    );
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[tokio::test]
async fn lista_e_busca_issues_pelo_gh_do_remote_do_projeto() {
    let project = repo_with_origin("git@github.com:dono/app.git");
    let log = temp_dir("av-log").join("gh.log");
    let integrations = Integrations::with_binaries(HashMap::from([(Provider::Github, fake_gh(&log))]));
    let settings = IntegrationSettings::default();
    let gh = Provider::Github;

    let sources = integrations.sources(project.clone(), &settings).await.unwrap();
    assert_eq!(sources.len(), 1, "só o GitHub: nenhum board configurado");
    let info = &sources[0];
    assert_eq!((info.provider, info.label.as_str(), info.available), (Provider::Github, "dono/app", true));
    assert_eq!(info.url, "https://github.com/dono/app");

    let items = integrations.list(project.clone(), gh, &settings, Some("login"), false).await.unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!((items[0].id.as_str(), items[0].title.as_str()), ("12", "Login quebra"));
    // A lista fica guardada: a mesma busca não chama a CLI de novo.
    integrations.list(project.clone(), gh, &settings, Some("login"), false).await.unwrap();

    // Um número busca o item direto.
    let by_number = integrations.list(project.clone(), gh, &settings, Some("#7"), false).await.unwrap();
    assert_eq!(by_number[0].id, "7");
    assert_eq!(by_number[0].body, None);
    assert!(integrations.list(project.clone(), gh, &settings, Some("99"), false).await.unwrap().is_empty());

    let item = integrations.get(project.clone(), gh, &settings, "12").await.unwrap();
    assert_eq!(item.body.as_deref(), Some("Ao entrar, a tela fica branca."));
    assert_eq!(item.assignees, ["ana"]);
    assert!(matches!(integrations.get(project.clone(), gh, &settings, "99").await, Err(IntegrationError::NotFound(_))));
    let bad = integrations.get(project.clone(), gh, &settings, "12; rm").await;
    assert!(matches!(bad, Err(IntegrationError::NotFound(_))));

    // Só as atribuídas a mim: outra consulta, com `--assignee @me`.
    let mine = IntegrationSettings { github: av_core::integrations::GithubSettings { enabled: true, assigned_to_me: true }, ..settings.clone() };
    integrations.list(project.clone(), gh, &mine, Some("login"), false).await.unwrap();
    // Desligado, o GitHub não vale para o projeto.
    let mut off = settings.clone();
    off.github.enabled = false;
    assert!(integrations.sources(project.clone(), &off).await.unwrap().is_empty());
    assert!(matches!(integrations.list(project.clone(), gh, &off, None, false).await, Err(IntegrationError::NotConfigured(_))));

    let calls = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = calls.lines().collect();
    assert_eq!(calls.iter().filter(|c| c.starts_with("issue list")).count(), 2, "{calls:?}");
    assert!(calls[0].contains("--repo dono/app --state open"), "{}", calls[0]);
    assert!(calls[0].ends_with("--search login"), "{}", calls[0]);
    assert!(calls.last().unwrap().contains("--assignee @me --search login"), "{calls:?}");

    std::fs::remove_dir_all(project).unwrap();
}

#[tokio::test]
async fn sem_remote_reconhecido_ou_sem_cli() {
    let integrations = Integrations::default();
    let settings = IntegrationSettings::default();
    let plain = temp_dir("av-plain");
    assert!(integrations.sources(plain.clone(), &settings).await.unwrap().is_empty());
    let none = integrations.list(plain.clone(), Provider::Github, &settings, None, false).await;
    assert!(matches!(none, Err(IntegrationError::NotConfigured(_))));

    let gitlab = repo_with_origin("https://gitlab.com/dono/app.git");
    assert!(integrations.sources(gitlab.clone(), &settings).await.unwrap().is_empty());

    let ado = repo_with_origin("https://dev.azure.com/acme/Proj/_git/api");
    let missing = Integrations::with_binaries(HashMap::from([(Provider::AzureDevops, PathBuf::from("/nao/existe/az"))]));
    let info = missing.sources(ado.clone(), &settings).await.unwrap().remove(0);
    assert_eq!((info.provider, info.available), (Provider::AzureDevops, false));
    let az = missing.list(ado.clone(), Provider::AzureDevops, &settings, None, false).await;
    assert!(matches!(az, Err(IntegrationError::Missing("az", _))));

    for dir in [plain, gitlab, ado] {
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// `az` de mentira: áreas do time, consulta do board e um work item.
fn fake_az(log: &std::path::Path) -> PathBuf {
    let dir = temp_dir("av-az");
    let path = dir.join("az");
    let script = format!(
        r#"#!/bin/sh
printf '%s\n' "$*" >> {log}
case "$1 $2 $3" in
  # printf, não echo: o echo do dash (sh do Ubuntu) transforma \\ em \.
  "boards area team") printf '%s\n' '{{"field":{{"referenceName":"System.AreaPath"}},"values":[{{"value":"Pesquisa e Arquitetura\\PTFCTZ","includeChildren":true}}]}}' ;;
  "boards query --org") echo '[{{"id":345,"fields":{{"System.Title":"Story do board","System.WorkItemType":"User Story","System.State":"Active","System.BoardColumn":"Doing","System.TeamProject":"Pesquisa e Arquitetura"}}}}]' ;;
  "boards work-item show") echo '{{"id":345,"fields":{{"System.Title":"Story do board","System.Description":"<p>Fazer X</p>"}}}}' ;;
  *) echo "comando inesperado: $*" >&2; exit 1 ;;
esac
"#,
        log = log.display()
    );
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[tokio::test]
async fn board_do_time_no_azure_devops_vale_para_qualquer_projeto() {
    // O código está no GitHub; o trabalho, num board do Azure Boards.
    let project = repo_with_origin("git@github.com:senior-sistemas/snr-app.git");
    let log = temp_dir("av-log").join("az.log");
    let integrations = Integrations::with_binaries(HashMap::from([(Provider::AzureDevops, fake_az(&log))]));
    let mut settings = IntegrationSettings::default();
    settings.github.enabled = false;
    settings.azure_devops.organization = "https://dev.azure.com/senior-sistemas".into();
    settings.azure_devops.project = "Pesquisa e Arquitetura".into();
    settings.azure_devops.team = "PTFCTZ".into();
    settings.azure_devops.backlog = BacklogLevel::Requirements;

    let sources = integrations.sources(project.clone(), &settings).await.unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].label, "senior-sistemas/Pesquisa e Arquitetura/PTFCTZ");

    let az = Provider::AzureDevops;
    let items = integrations.list(project.clone(), az, &settings, None, false).await.unwrap();
    assert_eq!(items[0].id, "345");
    assert_eq!(items[0].column.as_deref(), Some("Doing"));
    assert_eq!(items[0].url, "https://dev.azure.com/senior-sistemas/Pesquisa%20e%20Arquitetura/_workitems/edit/345");
    let item = integrations.get(project.clone(), az, &settings, "345").await.unwrap();
    assert_eq!(item.body.as_deref(), Some("Fazer X"));

    let test = integrations.test(az, settings.clone()).await.unwrap();
    assert_eq!(test.items, Some(1));

    let calls = std::fs::read_to_string(&log).unwrap();
    let query = calls.lines().find(|c| c.starts_with("boards query")).unwrap();
    assert!(query.contains("--project Pesquisa e Arquitetura"), "{query}");
    assert!(query.contains("[System.AreaPath] UNDER 'Pesquisa e Arquitetura\\PTFCTZ'"), "{query}");
    assert!(query.contains("IN GROUP 'Microsoft.RequirementCategory'"), "{query}");
    assert!(calls.lines().any(|c| c.starts_with("boards area team list --team PTFCTZ")), "{calls}");

    std::fs::remove_dir_all(project).unwrap();
}

#[tokio::test]
async fn comenta_o_resultado_na_issue_pelo_gh() {
    let project = repo_with_origin("git@github.com:dono/app.git");
    let log = temp_dir("av-log").join("gh.log");
    let integrations = Integrations::with_binaries(HashMap::from([(Provider::Github, fake_gh(&log))]));
    let settings = IntegrationSettings::default();
    integrations
        .comment(project.clone(), Provider::Github, &settings, "#12", "Feito; veja a branch av/x.")
        .await
        .unwrap();
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(logged.contains("issue comment 12 --repo dono/app --body Feito; veja a branch av/x."), "{logged}");
    assert!(matches!(
        integrations.comment(project.clone(), Provider::Github, &settings, "12; rm", "x").await,
        Err(IntegrationError::NotFound(_))
    ));
    assert!(matches!(
        integrations.comment(project, Provider::Github, &settings, "12", "  ").await,
        Err(IntegrationError::Invalid(_))
    ));
}
