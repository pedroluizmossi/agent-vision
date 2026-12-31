//! Os problemas do agent-vision (ADR 0110) com uma CLI falsa sem login: o que uma leitura barata sabe, o que a conferência
//! acha e o que o assistente vê e reenvia.
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::Duration;

use av_core::assistant::{ActionState, META_ROLE, ROLE_CONVERSATION};
use av_core::problems::{Host, HostFacts, HostReply, ProblemKind, ProblemReport, RemedyAction};
use av_core::{AgentKind, FailureKind, Limits, Manager, Store, SubmitOptions, Task, TaskSpec, TaskStatus};
use serde_json::{Value, json};
use uuid::Uuid;

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-problems-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

/// Um Codex que não tem login até existir o arquivo `logado`, e que conta quantas vezes foi conferido.
fn codex(dir: &std::path::Path) -> Manager {
    let place = av_fake_cli::sh_path(dir);
    let cli = av_fake_cli::sh(
        &dir.join("codex"),
        &format!(
            r#"case "$1" in
--version) echo 'codex-cli 0.99.0'; exit 0 ;;
login) echo x >> '{place}/conferencias'; if [ -f '{place}/logado' ]; then echo 'Logged in using ChatGPT'; exit 0; fi; echo 'Not logged in' >&2; exit 1 ;;
esac
if [ -f '{place}/logado' ]; then
echo '{{"type":"thread.started","thread_id":"t1"}}'
echo '{{"type":"item.completed","item":{{"id":"i","type":"agent_message","text":"Pronto."}}}}'
echo '{{"type":"turn.completed","usage":{{"input_tokens":1,"output_tokens":1}}}}'
exit 0
fi
echo 'Not logged in. Please run codex login' >&2
exit 1"#
        ),
    );
    let limits = Limits { live_sessions: 0, ..Limits::default() };
    // Só o Codex existe nesta máquina de teste: as outras CLIs apontam para o vazio.
    let missing = |kind: AgentKind| (kind, dir.join(format!("sem-{}", kind.as_str())));
    let binaries = HashMap::from([(AgentKind::Codex, cli), missing(AgentKind::ClaudeCode), missing(AgentKind::Omp), missing(AgentKind::Agy)]);
    Manager::with_limits(Store::in_memory().unwrap(), binaries, limits).unwrap()
}

fn spec(cwd: &std::path::Path, prompt: &str) -> TaskSpec {
    serde_json::from_value(json!({ "agent": "codex", "prompt": prompt, "cwd": cwd, "autonomy": "full" })).unwrap()
}

async fn settled(mgr: &Manager, id: Uuid) -> Task {
    let mut rx = mgr.subscribe();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let task = mgr.get_task(id).unwrap();
            if task.status.is_settled() {
                return task;
            }
            let _ = rx.recv().await;
        }
    })
    .await
    .expect("tarefa não terminou a tempo")
}

fn login(report: &ProblemReport) -> Option<String> {
    let found = report.problems.iter().find(|p| matches!(p.kind, ProblemKind::CliLogin { agent: AgentKind::Codex, .. }))?;
    found.remedies[0].command.clone()
}

#[tokio::test]
async fn a_leitura_barata_nao_abre_processo_e_aproveita_a_conferencia_de_qualquer_tela() {
    let dir = folder();
    let mgr = codex(&dir);
    let checks = || std::fs::read_to_string(dir.join("conferencias")).unwrap_or_default().lines().count();

    // Ninguém conferiu: a lista não fala de login, e diz isso.
    let cheap = mgr.problems(false).await.unwrap();
    assert_eq!((login(&cheap), cheap.checked_at, checks()), (None, None, 0));
    // As que uma variável pediu e não existem aparecem sem abrir nada.
    assert_eq!(cheap.problems.iter().filter(|p| matches!(p.kind, ProblemKind::CliConfigured { .. })).count(), 3);

    // Quem confere junto divide a conferência.
    let (one, two) = tokio::join!(mgr.problems(true), mgr.problems(true));
    assert_eq!((login(&one.unwrap()), login(&two.unwrap()), checks()), (Some("codex login".into()), Some("codex login".into()), 1));
    let after = mgr.problems(false).await.unwrap();
    assert!(login(&after).is_some() && after.checked_at.is_some(), "{after:?}");

    // O usuário entrou, e o assistente de configuração conferiu: a lista já sabe, sem conferir de novo.
    std::fs::write(dir.join("logado"), "").unwrap();
    mgr.agent_login(AgentKind::Codex).await.unwrap();
    assert_eq!((login(&mgr.problems(false).await.unwrap()), checks()), (None, 2));
}

#[tokio::test]
async fn a_tarefa_que_falhou_entra_na_lista_com_o_conserto_e_sai_quando_e_reenviada() {
    let dir = folder();
    let mgr = codex(&dir);
    let failed = settled(&mgr, mgr.submit(spec(&dir, "Conferir a loja")).unwrap().id).await;
    assert_eq!((failed.status, failed.failure), (TaskStatus::Failed, Some(FailureKind::Auth)), "{failed:?}");
    let of = |report: &ProblemReport| report.problems.iter().find(|p| p.id == format!("task_failed:{}", failed.id)).cloned();

    let found = of(&mgr.problems(false).await.unwrap()).expect("a falha está na lista");
    let actions: Vec<RemedyAction> = found.remedies.iter().map(|r| r.action).collect();
    assert_eq!(actions[..2], [RemedyAction::Login, RemedyAction::Retry], "{found:?}");
    assert_eq!(found.remedies[0].command.as_deref(), Some("codex login"));

    std::fs::write(dir.join("logado"), "").unwrap();
    let retried = mgr.retry(failed.id).unwrap();
    assert_eq!(settled(&mgr, retried.id).await.status, TaskStatus::Completed);
    assert_eq!(of(&mgr.problems(false).await.unwrap()), None);
}

#[tokio::test]
async fn o_assistente_ve_a_causa_e_so_reenvia_com_o_clique_o_que_nao_e_dele() {
    let dir = folder();
    let mgr = codex(&dir);
    mgr.add_project(&dir.display().to_string(), Some("App".into())).unwrap();
    let meta = BTreeMap::from([(META_ROLE.to_owned(), ROLE_CONVERSATION.to_owned())]);
    let chat = TaskSpec { chat: true, ..spec(&dir, "oi") };
    let chat = mgr.submit_with(chat, SubmitOptions { meta, ..SubmitOptions::default() }).unwrap().0;
    settled(&mgr, chat.id).await;
    let theirs = settled(&mgr, mgr.submit(spec(&dir, "Do usuário")).unwrap().id).await;

    let seen: Value = serde_json::from_str(&mgr.assistant_call(chat.id, "problems", &json!({})).await.unwrap()).unwrap();
    let rows = seen["problems"].as_array().unwrap();
    let row = rows.iter().find(|row| row["task"] == json!(theirs.id)).unwrap_or_else(|| panic!("{seen}"));
    assert_eq!(row["fixes"][0], "rodar `codex login` num terminal");
    assert!(rows.iter().any(|row| row["problem"] == "Codex está sem login"), "{seen}");

    std::fs::write(dir.join("logado"), "").unwrap();
    let reply = mgr.assistant_call(chat.id, "task_retry", &json!({ "id": theirs.id })).await.unwrap();
    assert!(reply.starts_with("pendente") && reply.contains("não foi delegada por esta conversa"), "{reply}");
    let pending = mgr.assistant_actions(chat.id).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap();
    assert_eq!(pending.summary, "Reenviar a tarefa Do usuário");
    let done = mgr.assistant_decide(chat.id, pending.id, true).await.unwrap();
    assert_eq!(done.state, ActionState::Done, "{done:?}");
    let result: Value = serde_json::from_str(done.result.as_deref().unwrap()).unwrap();
    let retried = settled(&mgr, result["id"].as_str().unwrap().parse().unwrap()).await;
    assert_eq!((retried.retry_of, retried.status), (Some(theirs.id), TaskStatus::Completed));

    // Reenviada uma vez, não vai de novo; e a que terminou bem não é reenviada.
    let twice = mgr.assistant_call(chat.id, "task_retry", &json!({ "id": theirs.id })).await.unwrap_err();
    assert!(twice.to_string().contains("já foi reenviada"), "{twice}");
    let fine = mgr.assistant_call(chat.id, "task_retry", &json!({ "id": retried.id })).await.unwrap_err();
    assert!(fine.to_string().contains("falhou ou foi cancelada"), "{fine}");
}

#[tokio::test]
async fn os_fatos_do_daemon_entram_pela_porta() {
    struct Daemon;
    impl Host for Daemon {
        fn facts<'a>(&'a self, _manager: &'a Manager, check: bool) -> HostReply<'a> {
            Box::pin(async move { HostFacts { missing_editor: check.then(|| "code".into()), no_sandbox: true, ..HostFacts::default() } })
        }
    }
    let mgr = codex(&folder());
    mgr.set_problem_host(std::sync::Arc::new(Daemon));
    let kinds = |report: ProblemReport| report.problems.into_iter().map(|p| p.id).filter(|id| !id.starts_with("cli_")).collect::<Vec<_>>();
    assert_eq!(kinds(mgr.problems(false).await.unwrap()), ["sandbox"]);
    assert_eq!(kinds(mgr.problems(true).await.unwrap()), ["editor_missing", "sandbox"]);
}
