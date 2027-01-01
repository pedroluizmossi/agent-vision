//! Os PRs e as issues ligados à conversa (ADR 0069), com o provedor e a CLI falsos.
mod provider;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use av_core::bots::PublishedState;
use av_core::integrations::IntegrationError;
use av_core::manager::PullRound;
use av_core::{AgentKind, Manager, Store, Task, TaskSpec};
use provider::Fake;
use serde_json::json;
use uuid::Uuid;

fn corrige(state: &str) -> serde_json::Value {
    let mut pull = provider::pull(2, "x", &"a".repeat(40));
    pull["title"] = json!("Corrige");
    pull["state"] = json!(state);
    pull["checks"] = json!({ "passed": 0, "pending": 1, "failed": 0, "failing": [] });
    pull["closes"] = json!([{ "owner": "acme", "repo": "web", "number": 1 }]);
    json!({ "pull": pull })
}

fn setup() -> (tempfile::TempDir, Fake, Manager, Task) {
    let dir = tempfile::tempdir().unwrap();
    let claude = av_fake_cli::sh(
        &dir.path().join("claude"),
        r#"cat > /dev/null
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"gh pr create --fill"}}]}}'
echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"https://github.com/acme/app/pull/2"}]}}'
echo '{"type":"result","subtype":"success","result":"Abri. Veja também https://github.com/acme/app/issues/99"}'"#,
    );
    let fake = Fake::new();
    fake.respond("pulls/view 2", corrige("open"));
    fake.respond("issues/view 1", json!({ "title": "Quebra", "state": "open" }));
    fake.respond("issues/view 7", json!({ "title": "Citada", "state": "closed" }));
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)])).unwrap();
    mgr.providers().set_host(Arc::new(fake.clone()));
    let spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent": "claude_code", "prompt": "resolva https://github.com/outro/lib/issues/7", "cwd": dir.path(), "autonomy": "full",
    }))
    .unwrap();
    let task = mgr.submit(spec).unwrap();
    (dir, fake, mgr, task)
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
    task.status.is_settled() && task.links.len() == 3 && task.links.iter().all(|l| l.state.is_some())
}

#[tokio::test]
async fn o_fim_do_turno_liga_o_criado_o_citado_e_a_issue_que_o_pr_fecha() {
    let (_dir, _fake, mgr, task) = setup();
    let task = until(&mgr, task.id, all_known).await;
    let shown: Vec<_> = task.links.iter()
        .map(|l| (l.full_repo(), l.number, serde_json::to_value(l.origin).unwrap(), l.title.clone().unwrap(), l.state.unwrap())).collect();
    assert_eq!(shown, [
        ("outro/lib".into(), 7, "cited".into(), "Citada".into(), PublishedState::Closed),
        ("acme/app".into(), 2, "created".into(), "Corrige".into(), PublishedState::Open),
        ("acme/web".into(), 1, "closes".into(), "Quebra".into(), PublishedState::Open),
    ]);
    assert_eq!(task.links[2].closed_by, Some(2));
    // Não vira o item de origem nem o PR da worktree.
    assert!(task.spec.source.is_none() && task.pull.is_none());
}

#[tokio::test]
async fn o_tirado_nao_volta_e_da_para_ligar_de_novo() {
    let (_dir, _fake, mgr, task) = setup();
    let id = until(&mgr, task.id, all_known).await.id;
    let issue = "https://github.com/acme/web/issues/1";
    assert!(mgr.set_link(id, issue, false).unwrap().links[2].hidden);
    let task = mgr.refresh_links(id).await.unwrap();
    assert!(task.links.len() == 3 && task.links[2].hidden, "a consulta do PR não o traz de volta");
    // O turno seguinte também não, e o andamento gravado pelo `Runner` não apaga a lista.
    mgr.send_message(id, "https://github.com/acme/web/issues/1 de novo".into()).unwrap();
    let task = until(&mgr, id, |t| t.turns == 2 && t.status.is_settled()).await;
    assert!(task.links.len() == 3 && task.links[2].hidden);
    assert!(!mgr.set_link(id, issue, true).unwrap().links[2].hidden);
    for bad in ["", "acme/app", "https://gitlab.com/a/b/issues/1", "https://github.com/a/b/pull/1 https://github.com/a/b/pull/2"] {
        assert!(mgr.set_link(id, bad, true).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn a_vigia_so_consulta_os_abertos_e_a_falha_do_provedor_nao_apaga() {
    let (_dir, fake, mgr, task) = setup();
    let id = until(&mgr, task.id, all_known).await.id;
    let down = || IntegrationError::Service("fora do ar".into());
    fake.clear_calls();
    fake.respond("pulls/view 2", corrige("merged"));
    fake.fail("issues/view 1", down());
    mgr.watch_links(PullRound::ALL).await.unwrap();
    assert_eq!(fake.calls(), ["pulls/view 2", "issues/view 1"]);
    assert_eq!(fake.last("issues/view")["repo"], json!({ "host": "github.com", "owner": "acme", "repo": "web" }));
    let links = mgr.get_task(id).unwrap().links;
    assert_eq!((links[1].state, links[2].state), (Some(PublishedState::Merged), Some(PublishedState::Open)));
    // Sem nenhuma resposta, o pedido do usuário conta o motivo.
    for key in ["pulls/view 2", "issues/view 7"] {
        fake.fail(key, down());
    }
    assert!(mgr.refresh_links(id).await.is_err());
    assert_eq!(mgr.get_task(id).unwrap().links, links);
}

#[tokio::test]
async fn a_volta_curta_so_consulta_o_que_tem_check_rodando() {
    let (_dir, fake, mgr, task) = setup();
    until(&mgr, task.id, all_known).await;
    let asked = |round: PullRound| {
        let (mgr, fake) = (mgr.clone(), fake.clone());
        async move {
            fake.clear_calls();
            mgr.watch_links(round).await.unwrap();
            fake.calls()
        }
    };
    let short = PullRound { settled: false, issues: false };
    // O check do PR 2 ainda roda: ele vai em toda volta, e a issue só na dela.
    assert_eq!(asked(short).await, ["pulls/view 2"]);
    assert_eq!(asked(PullRound { issues: true, ..short }).await, ["pulls/view 2", "issues/view 1"]);
    // Com o CI parado, o PR aberto espera a volta dos parados.
    let mut settled = corrige("open");
    settled["pull"]["checks"] = json!({ "passed": 1, "pending": 0, "failed": 0, "failing": [] });
    fake.respond("pulls/view 2", settled);
    assert_eq!(asked(short).await, ["pulls/view 2"]);
    assert!(asked(short).await.is_empty());
    // Um commit novo: os checks dele ainda não apareceram, e a conversa acabou de trabalhar. O CI vai começar.
    let mut fresh = corrige("open");
    fresh["pull"]["checks"] = json!({ "passed": 0, "pending": 0, "failed": 0, "failing": [] });
    fake.respond("pulls/view 2", fresh);
    assert_eq!(asked(PullRound { settled: true, ..short }).await, ["pulls/view 2"]);
    assert_eq!(asked(short).await, ["pulls/view 2"]);
}

#[tokio::test]
async fn o_mesclado_com_o_ci_rodando_e_consultado_ate_o_ci_terminar() {
    let (_dir, fake, mgr, task) = setup();
    let id = until(&mgr, task.id, all_known).await.id;
    let merged = |pending: u32, failed: u32| {
        let mut view = corrige("merged");
        view["pull"]["checks"] = json!({ "passed": 1, "pending": pending, "failed": failed, "failing": [] });
        view
    };
    let pulls = |fake: &Fake| fake.calls().iter().filter(|c| c.starts_with("pulls/view")).count();
    fake.respond("pulls/view 2", merged(2, 0));
    mgr.watch_links(PullRound::ALL).await.unwrap();
    // O CI acabou depois do merge: a volta seguinte vê, e a outra não pergunta mais.
    fake.respond("pulls/view 2", merged(0, 1));
    mgr.watch_links(PullRound::ALL).await.unwrap();
    let link = mgr.get_task(id).unwrap().links[1].clone();
    assert_eq!((link.state, link.checks.map(|c| (c.pending, c.failed))), (Some(PublishedState::Merged), Some((0, 1))));
    fake.clear_calls();
    mgr.watch_links(PullRound::ALL).await.unwrap();
    assert_eq!(pulls(&fake), 0);
}

#[tokio::test]
async fn vinculos_de_antes_do_provedor_continuam_lendo() {
    let mut task = serde_json::to_value(setup_task()).unwrap();
    task["links"] = json!([{ "kind": "pull", "owner": "acme", "repo": "app", "number": 2, "origin": "added" }]);
    task["pull"] = json!({ "url": "https://github.com/acme/app/pull/2", "number": 2, "owner": "acme", "repo": "app", "branch": "b",
        "commit": "c", "published_at": "2026-12-01T00:00:00Z" });
    let task: Task = serde_json::from_value(task).unwrap();
    let pull = task.pull.as_ref().unwrap();
    assert_eq!((task.links[0].provider.as_str(), task.links[0].host.as_str()), ("github", "github.com"));
    assert_eq!((pull.provider.as_str(), pull.host.as_str()), ("github", "github.com"));
    let saved = serde_json::to_value(&task).unwrap();
    assert!(saved["links"][0]["provider"] == "github", "{saved}");
}

/// Uma tarefa agendada, que nunca roda: o executável só precisa existir (o CI não tem as CLIs).
fn setup_task() -> Task {
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, std::env::current_exe().unwrap())])).unwrap();
    let spec = serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": std::env::temp_dir(), "run_at": "2099-01-01T00:00:00Z" })).unwrap();
    mgr.submit(spec).unwrap()
}

/// Um banco de antes dos provedores: a primeira gravação de um turno não pode apagar os vínculos nem o que foi tirado.
#[tokio::test]
async fn vinculos_antigos_do_banco_sobrevivem_ao_turno() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("av.db");
    let mut task = {
        let store = Store::open(&db).unwrap();
        let task = setup_task();
        store.save_task(&task).unwrap();
        task
    };
    let old = json!([
        { "kind": "pull", "owner": "acme", "repo": "app", "number": 2, "origin": "added" },
        { "kind": "issue", "owner": "acme", "repo": "app", "number": 3, "origin": "cited", "hidden": true },
    ]);
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute("UPDATE tasks SET data = json_set(json_remove(data, '$.links'), '$.github_links', json(?1))", [old.to_string()]).unwrap();
    drop(conn);
    let store = Store::open(&db).unwrap();
    task.started_at = Some(chrono::Utc::now());
    store.save_task_state(&mut task).unwrap();
    let saved = store.get_task(task.id).unwrap().unwrap();
    let links: Vec<(u32, bool)> = saved.links.iter().map(|l| (l.number, l.hidden)).collect();
    assert_eq!(links, [(2, false), (3, true)]);
}
