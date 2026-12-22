use std::collections::HashMap;
use std::path::PathBuf;

use av_core::integrations::{
    BacklogLevel, BoxFuture, ExternalSource, ExternalSources, Integration, IntegrationError, IntegrationSettings,
    Integrations, ProjectRef, Provider, ProviderId, WorkItem, WorkItemState,
};
use uuid::Uuid;

fn temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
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
    let script = format!(
        r#"echo "$@" >> {log}
case "$2" in
  list) echo '[{{"number":12,"title":"Login quebra","url":"https://github.com/dono/app/issues/12","state":"OPEN","labels":[{{"name":"bug"}}],"assignees":[],"updatedAt":"2026-11-20T10:00:00Z"}}]' ;;
  view)
    if [ "$3" = "99" ]; then echo "GraphQL: Could not resolve to an issue or pull request with the number of 99." >&2; exit 1; fi
    if [ "$3" = "50" ]; then echo '{{"number":50,"title":"PR","url":"https://github.com/dono/app/pull/50","state":"MERGED"}}'; exit 0; fi
    echo '{{"number":'$3',"title":"Login quebra","url":"https://github.com/dono/app/issues/'$3'","state":"OPEN","labels":[],"assignees":[{{"login":"ana"}}],"updatedAt":null,"body":"Ao entrar, a tela fica branca."}}' ;;
  comment) echo "https://github.com/dono/app/issues/$3#issuecomment-1" ;;
  close|reopen) echo "✓ $2 issue dono/app#$3" ;;
  *) echo "comando inesperado" >&2; exit 1 ;;
esac"#,
        log = av_fake_cli::sh_path(log)
    );
    av_fake_cli::sh(&dir.join("gh"), &script)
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
    assert_eq!((&info.provider, info.label.as_str(), info.available), (&Provider::Github.id(), "dono/app", true));
    assert_eq!(info.name, "GitHub");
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
    // Mais recentes primeiro, para a vigia saber o que saiu de verdade de uma lista cortada.
    assert!(calls[0].ends_with("--search login sort:updated-desc"), "{}", calls[0]);
    assert!(calls.last().unwrap().contains("--assignee @me --search login sort:updated-desc"), "{calls:?}");

    std::fs::remove_dir_all(project).unwrap();
}

#[tokio::test]
async fn github_com_issues_desligadas_deixa_de_ser_fonte_e_sobra_o_azure() {
    let project = repo_with_origin("git@github.com:dono/app.git");
    let gh = av_fake_cli::sh(
        &temp_dir("av-gh").join("gh"),
        r#"echo "the 'dono/app' repository has disabled issues" >&2; exit 1"#,
    );
    let integrations = Integrations::with_binaries(HashMap::from([(Provider::Github, gh)]));
    let mut settings = IntegrationSettings::default();
    settings.azure_devops.organization = "https://dev.azure.com/acme".into();
    settings.azure_devops.project = "Proj".into();
    let ids = |sources: Vec<av_core::integrations::IntegrationInfo>| -> Vec<String> {
        sources.into_iter().map(|s| s.provider.to_string()).collect()
    };
    assert_eq!(ids(integrations.sources(project.clone(), &settings).await.unwrap()), ["github", "azure_devops"]);
    let off = integrations.list(project.clone(), Provider::Github, &settings, None, false).await;
    assert!(matches!(off, Err(IntegrationError::IssuesDisabled(_))), "{off:?}");
    assert_eq!(ids(integrations.sources(project.clone(), &settings).await.unwrap()), ["azure_devops"]);
    // Salvar a configuração pergunta de novo.
    integrations.forget_issues_off();
    assert_eq!(ids(integrations.sources(project.clone(), &settings).await.unwrap()).len(), 2);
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
    assert_eq!((info.provider.as_str(), info.available), ("azure_devops", false));
    let az = missing.list(ado.clone(), Provider::AzureDevops, &settings, None, false).await;
    assert!(matches!(az, Err(IntegrationError::Missing("az", _))));

    for dir in [plain, gitlab, ado] {
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// `az` de mentira: áreas do time, consulta do board e um work item.
fn fake_az(log: &std::path::Path) -> PathBuf {
    let dir = temp_dir("av-az");
    let script = format!(
        r#"printf '%s\n' "$*" >> {log}
case "$1 $2 $3" in
  # printf, não echo: o echo do dash (sh do Ubuntu) transforma \\ em \.
  "boards area team") printf '%s\n' '{{"field":{{"referenceName":"System.AreaPath"}},"values":[{{"value":"Projeto Exemplo\\EQUIPE","includeChildren":true}}]}}' ;;
  "boards query --org") echo '[{{"id":345,"fields":{{"System.Title":"Story do board","System.WorkItemType":"User Story","System.State":"Active","System.BoardColumn":"Doing","System.TeamProject":"Projeto Exemplo"}}}}]' ;;
  "boards work-item show") echo '{{"id":345,"fields":{{"System.Title":"Story do board","System.Description":"<p>Fazer X</p>","System.State":"Active","System.WorkItemType":"User Story","System.TeamProject":"Projeto Exemplo"}}}}' ;;
  "boards work-item update")
    case "$*" in
      *"--state Inexistente"*) echo "ERROR: TF401320: Rule Error for field State. Error code: Required, HasValues, LimitedToValues." >&2; exit 1 ;;
    esac ;;
  "devops invoke --area")
    case "$*" in
      *"--resource workItemTypeStates"*) echo '{{"count":3,"value":[{{"name":"New","category":"Proposed"}},{{"name":"Active","category":"InProgress"}},{{"name":"Closed","category":"Completed"}}]}}' ;;
      *"--resource backlogs"*)
        case "$*" in *"team=SEM-ACESSO"*) echo "ERROR: TF400813: sem acesso" >&2; exit 1 ;; esac
        echo '{{"value":[{{"id":"Microsoft.EpicCategory","name":"Epics"}},{{"id":"Microsoft.RequirementCategory","name":"Itens do backlog"}}]}}' ;;
      *"--resource columns"*) echo '{{"value":[{{"name":"New"}},{{"name":"Em teste"}},{{"name":"Closed"}}]}}' ;;
      *) echo '{{"comments":[]}}' ;;
    esac ;;
  *) echo "comando inesperado: $*" >&2; exit 1 ;;
esac"#,
        log = av_fake_cli::sh_path(log)
    );
    av_fake_cli::sh(&dir.join("az"), &script)
}

#[tokio::test]
async fn board_do_time_no_azure_devops_vale_para_qualquer_projeto() {
    // O código está no GitHub; o trabalho, num board do Azure Boards.
    let project = repo_with_origin("git@github.com:contoso/app.git");
    let log = temp_dir("av-log").join("az.log");
    let integrations = Integrations::with_binaries(HashMap::from([(Provider::AzureDevops, fake_az(&log))]));
    let mut settings = IntegrationSettings::default();
    settings.github.enabled = false;
    settings.azure_devops.organization = "https://dev.azure.com/contoso".into();
    settings.azure_devops.project = "Projeto Exemplo".into();
    settings.azure_devops.team = "EQUIPE".into();
    settings.azure_devops.backlog = BacklogLevel::Requirements;

    let sources = integrations.sources(project.clone(), &settings).await.unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].label, "contoso/Projeto Exemplo/EQUIPE");

    let az = Provider::AzureDevops;
    let items = integrations.list(project.clone(), az, &settings, None, false).await.unwrap();
    assert_eq!(items[0].id, "345");
    assert_eq!(items[0].column.as_deref(), Some("Doing"));
    assert_eq!(items[0].url, "https://dev.azure.com/contoso/Projeto%20Exemplo/_workitems/edit/345");
    let item = integrations.get(project.clone(), az, &settings, "345").await.unwrap();
    assert_eq!(item.body.as_deref(), Some("Fazer X"));

    let test = integrations.test(az, settings.clone()).await.unwrap();
    assert_eq!(test.items, Some(1));

    // Estados do tipo do item, com o atual marcado; mudar vai pelo `az boards work-item update --state`.
    let states = integrations.states(project.clone(), az, &settings, "345").await.unwrap();
    let names: Vec<(&str, bool)> = states.iter().map(|s| (s.id.as_str(), s.current)).collect();
    assert_eq!(names, [("New", false), ("Active", true), ("Closed", false)]);
    integrations.set_state(project.clone(), az, &settings, "345", "Closed").await.unwrap();
    let refused = integrations.set_state(project.clone(), az, &settings, "345", "Inexistente").await;
    assert!(matches!(&refused, Err(IntegrationError::Cli(m)) if m.contains("Inexistente") && m.contains("TF401320")), "{refused:?}");
    assert!(matches!(
        integrations.states(project.clone(), az, &settings, "PROJ-1").await,
        Err(IntegrationError::NotFound(_))
    ));

    let calls = std::fs::read_to_string(&log).unwrap();
    assert!(calls.lines().any(|c| c.contains("work-item show --id 345 --expand none --fields System.State")), "{calls}");
    assert!(calls.lines().any(|c| c.contains("--resource workItemTypeStates --route-parameters project=Projeto Exemplo type=User Story")), "{calls}");
    assert!(calls.lines().any(|c| c.starts_with("boards work-item update --id 345 --state Closed --org")), "{calls}");
    let query = calls.lines().find(|c| c.starts_with("boards query")).unwrap();
    assert!(query.contains("--project Projeto Exemplo"), "{query}");
    assert!(query.contains("[System.AreaPath] UNDER 'Projeto Exemplo\\EQUIPE'"), "{query}");
    assert!(query.contains("IN GROUP 'Microsoft.RequirementCategory'"), "{query}");
    assert!(calls.lines().any(|c| c.starts_with("boards area team list --team EQUIPE")), "{calls}");

    std::fs::remove_dir_all(project).unwrap();
}

#[tokio::test]
async fn colunas_do_board_do_nivel_configurado_ficam_guardadas() {
    let project = repo_with_origin("git@github.com:contoso/app.git");
    let log = temp_dir("av-log").join("az.log");
    let integrations = Integrations::with_binaries(HashMap::from([
        (Provider::AzureDevops, fake_az(&log)), (Provider::Github, fake_gh(&log)),
    ]));
    let mut settings = IntegrationSettings::default();
    settings.azure_devops.organization = "https://dev.azure.com/contoso".into();
    settings.azure_devops.project = "Projeto Exemplo".into();
    let az = Provider::AzureDevops;
    // Sem time, ou no GitHub, não há board: nenhuma chamada.
    assert!(integrations.columns(project.clone(), az, &settings).await.unwrap().is_empty());
    assert!(integrations.columns(project.clone(), Provider::Github, &settings).await.unwrap().is_empty());
    assert!(!log.exists());

    settings.azure_devops.team = "EQUIPE".into();
    for _ in 0..2 {
        assert_eq!(integrations.columns(project.clone(), az, &settings).await.unwrap(), ["New", "Em teste", "Closed"]);
    }
    let calls = std::fs::read_to_string(&log).unwrap();
    assert_eq!(calls.lines().count(), 2, "{calls}");
    let board = "devops invoke --area work --resource columns --route-parameters project=Projeto Exemplo team=EQUIPE board=Itens do backlog ";
    assert!(calls.lines().nth(1).unwrap().starts_with(board), "{calls}");

    // Nível que o time não usa: sem board. Erro da CLI volta como erro e não fica guardado.
    settings.azure_devops.backlog = BacklogLevel::Features;
    assert!(integrations.columns(project.clone(), az, &settings).await.unwrap().is_empty());
    settings.azure_devops.team = "SEM-ACESSO".into();
    let failed = integrations.columns(project.clone(), az, &settings).await;
    assert!(matches!(&failed, Err(IntegrationError::Cli(m)) if m.contains("TF400813")), "{failed:?}");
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

fn script(name: &str, body: &str) -> PathBuf {
    let path = av_fake_cli::sh(&temp_dir("av-tool").join(name), body);
    wait_until_runnable(&path);
    path
}

/// Espera o script poder ser executado. Outro teste que cria um processo na mesma hora fica, do `fork`
/// até o `exec`, com uma cópia do descritor que ainda estava aberto para escrita, e nesse intervalo o
/// kernel recusa executar o arquivo (`ETXTBSY`, "Text file busy"). O código de produção trata isso como
/// "a CLI não respondeu", então o teste via a versão vazia de vez em quando. O argumento de sonda não
/// casa com nenhum `case` dos scripts, que saem sem fazer nada.
fn wait_until_runnable(path: &std::path::Path) {
    const ETXTBSY: i32 = 26;
    for _ in 0..400 {
        match std::process::Command::new(path).arg("__sonda__").output() {
            Err(e) if e.raw_os_error() == Some(ETXTBSY) => std::thread::sleep(std::time::Duration::from_millis(5)),
            _ => return,
        }
    }
    panic!("o script {} continuou ocupado", path.display());
}

#[tokio::test]
async fn checagem_mostra_versao_conta_e_extensao_das_clis() {
    let gh = script(
        "gh",
        r#"case "$1" in
  --version) echo "gh version 2.63.0 (2024-11-27)"; echo "https://github.com/cli/cli/releases/tag/v2.63.0" ;;
  api) echo "ana" ;;
esac"#,
    );
    let az = script(
        "az",
        r#"case "$1" in
  version) echo "2.67.0" ;;
  account) echo "ana@empresa.com" ;;
  extension) echo "ERROR: The extension azure-devops is not installed." >&2; exit 1 ;;
esac"#,
    );
    let integrations = Integrations::with_binaries(HashMap::from([(Provider::Github, gh), (Provider::AzureDevops, az)]));
    let checks = integrations.check().await;
    let github = &checks[0];
    assert_eq!(github.provider, Provider::Github);
    assert_eq!(github.version.as_deref(), Some("2.63.0"));
    assert_eq!(github.account.as_deref(), Some("ana"));
    assert!(github.error.is_none());
    let azure = &checks[1];
    assert_eq!(azure.version.as_deref(), Some("2.67.0"));
    assert_eq!(azure.account.as_deref(), Some("ana@empresa.com"));
    assert_eq!(azure.extension, None);
}

#[tokio::test]
async fn checagem_aponta_cli_sem_login_e_cli_ausente() {
    let gh = script(
        "gh",
        r#"case "$1" in
  --version) echo "gh version 2.63.0 (2024-11-27)" ;;
  api) echo "To get started with GitHub CLI, please run:  gh auth login" >&2; exit 4 ;;
esac"#,
    );
    let missing = temp_dir("av-sem-az").join("az");
    let integrations = Integrations::with_binaries(HashMap::from([(Provider::Github, gh), (Provider::AzureDevops, missing)]));
    let checks = integrations.check().await;
    assert_eq!(checks[0].account, None);
    assert!(checks[0].error.as_deref().unwrap_or_default().contains("gh auth login"), "{:?}", checks[0].error);
    assert_eq!(checks[1].path, None);
    assert_eq!((checks[1].version.as_ref(), checks[1].error.as_ref()), (None, None));
}

#[tokio::test]
async fn estado_da_issue_pelo_gh() {
    let project = repo_with_origin("git@github.com:dono/app.git");
    let log = temp_dir("av-log").join("gh.log");
    let integrations = Integrations::with_binaries(HashMap::from([(Provider::Github, fake_gh(&log))]));
    let settings = IntegrationSettings::default();
    let gh = Provider::Github;

    let states = integrations.states(project.clone(), gh, &settings, "#12").await.unwrap();
    assert_eq!(
        states,
        [
            WorkItemState { id: "open".into(), label: "Open".into(), current: true },
            WorkItemState { id: "closed".into(), label: "Closed".into(), current: false },
        ]
    );
    // A lista guardada é descartada depois de mudar o estado.
    integrations.list(project.clone(), gh, &settings, None, false).await.unwrap();
    integrations.set_state(project.clone(), gh, &settings, "12", "closed").await.unwrap();
    integrations.list(project.clone(), gh, &settings, None, false).await.unwrap();
    integrations.set_state(project.clone(), gh, &settings, "12", "open").await.unwrap();

    // Estado desconhecido, id fora do formato e pull request são recusados sem mudar nada.
    assert!(matches!(integrations.set_state(project.clone(), gh, &settings, "12", "merged").await, Err(IntegrationError::Invalid(_))));
    assert!(matches!(integrations.set_state(project.clone(), gh, &settings, "12", " ").await, Err(IntegrationError::Invalid(_))));
    assert!(matches!(integrations.set_state(project.clone(), gh, &settings, "abc", "closed").await, Err(IntegrationError::NotFound(_))));
    assert!(matches!(integrations.set_state(project.clone(), gh, &settings, "50", "closed").await, Err(IntegrationError::Invalid(m)) if m.contains("pull request")));
    let pr = integrations.states(project.clone(), gh, &settings, "50").await.unwrap();
    assert_eq!(pr, [WorkItemState { id: "merged".into(), label: "Merged".into(), current: true }]);
    assert!(matches!(integrations.states(project.clone(), gh, &settings, "99").await, Err(IntegrationError::NotFound(_))));

    let calls = std::fs::read_to_string(&log).unwrap();
    let calls: Vec<&str> = calls.lines().collect();
    assert!(calls.contains(&"issue view 12 --repo dono/app --json state,url"), "{calls:?}");
    assert!(calls.contains(&"issue close 12 --repo dono/app"), "{calls:?}");
    assert!(calls.contains(&"issue reopen 12 --repo dono/app"), "{calls:?}");
    assert_eq!(calls.iter().filter(|c| c.starts_with("issue list")).count(), 2, "a segunda lista foi à CLI: {calls:?}");
    assert!(!calls.iter().any(|c| c.starts_with("issue close 50")), "{calls:?}");
    std::fs::remove_dir_all(project).unwrap();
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
    assert_eq!(source.provider, Provider::AzureDevops);
    assert_eq!(source.provider.builtin(), Some(Provider::AzureDevops));
    let back = serde_json::to_value(&spec).unwrap();
    assert_eq!(back["source"]["provider"], "azure_devops");
    let github: ProviderId = serde_json::from_str("\"github\"").unwrap();
    assert_eq!(github.builtin(), Some(Provider::Github));
    // Um id de plugin vale; fora do formato, não.
    assert_eq!(serde_json::from_str::<ProviderId>("\"jira\"").unwrap().builtin(), None);
    for bad in ["\"Jira\"", "\"j\"", "\"1abc\"", "\"a b\"", "3"] {
        assert!(serde_json::from_str::<ProviderId>(bad).is_err(), "{bad}");
    }
}

/// Uma fonte externa de mentira, como a de um plugin.
struct Fake;

impl Integration for Fake {
    fn key(&self) -> String {
        "fake".into()
    }
    fn item_id(&self, raw: &str) -> Option<String> {
        av_core::integrations::text_item_id(raw)
    }
    fn list<'a>(&'a self, _query: Option<&'a str>) -> BoxFuture<'a, Vec<WorkItem>> {
        Box::pin(async { Ok(vec![item("PROJ-1")]) })
    }
    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, WorkItem> {
        Box::pin(async move { Ok(item(id)) })
    }
    fn comment<'a>(&'a self, _id: &'a str, _body: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn states<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Vec<WorkItemState>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn set_state<'a>(&'a self, _id: &'a str, _state: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

fn item(id: &str) -> WorkItem {
    serde_json::from_value(serde_json::json!({
        "provider": "jira", "id": id, "title": "Tela branca", "kind": null, "state": "To Do", "url": "",
        "labels": [], "assignees": [], "updated_at": null, "body": null,
    }))
    .unwrap()
}

struct Extra;

impl ExternalSources for Extra {
    fn sources<'a>(
        &'a self,
        project: &'a ProjectRef,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<ExternalSource>> + Send + 'a>> {
        Box::pin(async move {
            if project.id.is_none() {
                return Vec::new();
            }
            let source = |provider: &str| ExternalSource {
                provider: provider.parse().unwrap(),
                name: "Jira".into(),
                label: "Jira".into(),
                url: String::new(),
                integration: Box::new(Fake),
            };
            // Uma fonte com o id de uma embutida é ignorada.
            vec![source("jira"), source("github")]
        })
    }
}

#[tokio::test]
async fn fonte_externa_registrada_aparece_e_atende() {
    let project = repo_with_origin("git@github.com:dono/app.git");
    let log = temp_dir("av-log").join("gh.log");
    let integrations = Integrations::with_binaries(HashMap::from([(Provider::Github, fake_gh(&log))]));
    let settings = IntegrationSettings::default();
    let registered = ProjectRef { id: Some(Uuid::new_v4()), path: project.clone(), name: "app".into() };
    let jira: ProviderId = "jira".parse().unwrap();

    // Antes de registrar: só o GitHub, e a fonte desconhecida não vale.
    assert_eq!(integrations.sources(registered.clone(), &settings).await.unwrap().len(), 1);
    assert!(matches!(
        integrations.list(registered.clone(), jira.clone(), &settings, None, false).await,
        Err(IntegrationError::NotConfigured(m)) if m == "jira"
    ));

    integrations.set_external(std::sync::Arc::new(Extra));
    let sources = integrations.sources(registered.clone(), &settings).await.unwrap();
    let ids: Vec<&str> = sources.iter().map(|s| s.provider.as_str()).collect();
    assert_eq!(ids, ["github", "jira"]);
    assert_eq!((sources[1].name.as_str(), sources[1].available, sources[1].binary.as_str()), ("Jira", true, ""));
    // Fora de um projeto cadastrado, a fonte externa não vale.
    assert_eq!(integrations.sources(project.clone(), &settings).await.unwrap().len(), 1);

    let items = integrations.list(registered.clone(), jira.clone(), &settings, None, false).await.unwrap();
    assert_eq!(items[0].id, "PROJ-1");
    // Id de texto: aceito na fonte externa, recusado nas embutidas.
    let item = integrations.get(registered.clone(), jira.clone(), &settings, "PROJ-12").await.unwrap();
    assert_eq!(item.id, "PROJ-12");
    assert!(matches!(
        integrations.get(registered.clone(), jira.clone(), &settings, "PROJ 12; rm").await,
        Err(IntegrationError::NotFound(_))
    ));
    assert!(matches!(
        integrations.get(registered.clone(), Provider::Github, &settings, "PROJ-12").await,
        Err(IntegrationError::NotFound(_))
    ));
    integrations.comment(registered.clone(), jira.clone(), &settings, "PROJ-12", "feito").await.unwrap();
    integrations.set_state(registered.clone(), jira, &settings, "PROJ-12", "Done").await.unwrap();
    std::fs::remove_dir_all(project).unwrap();
}
