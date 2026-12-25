//! Os PRs e as issues do GitHub ligados à conversa (ADR 0069), com `gh` e CLI falsos.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::bots::PublishedState;
use av_core::{AgentKind, Manager, Store, Task, TaskSpec};
use uuid::Uuid;

/// `gh` falso: `<pasta>/<pr|issue>-<número>` é a resposta de `gh <pr|issue> view <número>`; sem o arquivo, falha.
fn fake_gh(dir: &Path) -> PathBuf {
    let root = av_fake_cli::sh_path(dir);
    av_fake_cli::sh(&dir.join("gh"), &format!("echo \"$1 $3 $5\" >> '{root}/calls.log'\ncat '{root}/'\"$1-$3\""))
}

fn setup() -> (tempfile::TempDir, Manager, Task) {
    let dir = tempfile::tempdir().unwrap();
    let claude = av_fake_cli::sh(
        &dir.path().join("claude"),
        r#"cat > /dev/null
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"gh pr create --fill"}}]}}'
echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"https://github.com/acme/app/pull/2"}]}}'
echo '{"type":"result","subtype":"success","result":"Abri. Veja também https://github.com/acme/app/issues/99"}'"#,
    );
    std::fs::write(dir.path().join("pr-2"), r#"{"state":"OPEN","title":"Corrige","statusCheckRollup":[{"status":"IN_PROGRESS"}],
        "closingIssuesReferences":[{"url":"https://github.com/acme/web/issues/1"}]}"#).unwrap();
    std::fs::write(dir.path().join("issue-1"), r#"{"state":"OPEN","title":"Quebra"}"#).unwrap();
    std::fs::write(dir.path().join("issue-7"), r#"{"state":"CLOSED","title":"Citada"}"#).unwrap();
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)])).unwrap();
    mgr.set_bot_gh(Some(fake_gh(dir.path())));
    let spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent": "claude_code", "prompt": "resolva https://github.com/outro/lib/issues/7", "cwd": dir.path(), "autonomy": "full",
    }))
    .unwrap();
    let task = mgr.submit(spec).unwrap();
    (dir, mgr, task)
}

async fn until(mgr: &Manager, id: Uuid, ready: impl Fn(&Task) -> bool) -> Task {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let task = mgr.get_task(id).unwrap();
            if ready(&task) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("os vínculos não chegaram a tempo")
}

fn all_known(task: &Task) -> bool {
    task.status.is_settled() && task.github_links.len() == 3 && task.github_links.iter().all(|l| l.state.is_some())
}

#[tokio::test]
async fn o_fim_do_turno_liga_o_criado_o_citado_e_a_issue_que_o_pr_fecha() {
    let (_dir, mgr, task) = setup();
    let task = until(&mgr, task.id, all_known).await;
    let shown: Vec<_> = task.github_links.iter()
        .map(|l| (l.full_repo(), l.number, serde_json::to_value(l.origin).unwrap(), l.title.clone().unwrap(), l.state.unwrap())).collect();
    assert_eq!(shown, [
        ("outro/lib".into(), 7, "cited".into(), "Citada".into(), PublishedState::Closed),
        ("acme/app".into(), 2, "created".into(), "Corrige".into(), PublishedState::Open),
        ("acme/web".into(), 1, "closes".into(), "Quebra".into(), PublishedState::Open),
    ]);
    assert_eq!(task.github_links[2].closed_by, Some(2));
    // Não vira o item de origem nem o PR da worktree.
    assert!(task.spec.source.is_none() && task.pull.is_none());
}

#[tokio::test]
async fn o_tirado_nao_volta_e_da_para_ligar_de_novo() {
    let (_dir, mgr, task) = setup();
    let id = until(&mgr, task.id, all_known).await.id;
    let issue = "https://github.com/acme/web/issues/1";
    assert!(mgr.set_github_link(id, issue, false).unwrap().github_links[2].hidden);
    let task = mgr.refresh_github_links(id).await.unwrap();
    assert!(task.github_links.len() == 3 && task.github_links[2].hidden, "a consulta do PR não o traz de volta");
    // O turno seguinte também não, e o andamento gravado pelo `Runner` não apaga a lista.
    mgr.send_message(id, "https://github.com/acme/web/issues/1 de novo".into()).unwrap();
    let task = until(&mgr, id, |t| t.turns == 2 && t.status.is_settled()).await;
    assert!(task.github_links.len() == 3 && task.github_links[2].hidden);
    assert!(!mgr.set_github_link(id, issue, true).unwrap().github_links[2].hidden);
    for bad in ["", "acme/app", "https://gitlab.com/a/b/issues/1", "https://github.com/a/b/pull/1 https://github.com/a/b/pull/2"] {
        assert!(mgr.set_github_link(id, bad, true).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn a_vigia_so_consulta_os_abertos_e_a_falha_do_gh_nao_apaga() {
    let (dir, mgr, task) = setup();
    let id = until(&mgr, task.id, all_known).await.id;
    let log = dir.path().join("calls.log");
    std::fs::write(&log, "").unwrap();
    std::fs::write(dir.path().join("pr-2"), r#"{"state":"MERGED","title":"Corrige"}"#).unwrap();
    std::fs::remove_file(dir.path().join("issue-1")).unwrap();
    mgr.watch_github_links().await.unwrap();
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().collect::<Vec<_>>(), ["pr 2 acme/app", "issue 1 acme/web"]);
    let links = mgr.get_task(id).unwrap().github_links;
    assert_eq!((links[1].state, links[2].state), (Some(PublishedState::Merged), Some(PublishedState::Open)));
    // Sem nenhuma resposta, o pedido do usuário conta o motivo.
    for file in ["pr-2", "issue-7"] {
        std::fs::remove_file(dir.path().join(file)).unwrap();
    }
    assert!(mgr.refresh_github_links(id).await.is_err());
    assert_eq!(mgr.get_task(id).unwrap().github_links, links);
}
