//! A pasta em que o agent está, quando a CLI o leva para outra worktree: o stream real de `EnterWorktree` e `ExitWorktree`
//! (`fixtures/claude_worktree.jsonl`), um turno de cada vez, sobre um repositório de verdade.

mod scene;

use std::collections::HashMap;
use std::path::Path;

use av_core::agent_folder::AgentFolder;
use av_core::manager::{Limits, Manager};
use av_core::{AgentKind, EventKind, Store, Task, TaskStatus};
use scene::{Scene, controlled, until};

const STREAM: &str = include_str!("../src/adapters/fixtures/claude_worktree.jsonl");

fn path(dir: &Path) -> String {
    dir.to_str().unwrap().replace('\\', "/")
}

/// Os turnos do stream, com a pasta do projeto no lugar da gravada.
fn turns(project: &Path) -> Vec<String> {
    STREAM.split_inclusive('\n').fold(vec![String::new()], |mut turns, line| {
        turns.last_mut().unwrap().push_str(&line.replace("/projeto", &path(project)));
        if line.starts_with(r#"{"type":"result""#) {
            turns.push(String::new());
        }
        turns
    })
}

fn open(dir: &tempfile::TempDir) -> Manager {
    let body = r#"cat > /dev/null
n=$(cat "$ctl/n" 2>/dev/null || echo 0); echo $((n + 1)) > "$ctl/n"
cat "$ctl/turno-$n""#;
    let cli = av_fake_cli::sh(&dir.path().join("worktree-cli"), &controlled(dir.path(), body));
    Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), HashMap::from([(AgentKind::ClaudeCode, cli)]), Limits::default()).unwrap()
}

async fn ended(mgr: &Manager, task: &Task, turns: u32) -> Task {
    until(mgr, task.id, |t| t.turns == turns && t.status == TaskStatus::Completed).await
}

#[tokio::test]
async fn a_tarefa_mostra_a_worktree_em_que_o_agent_entrou_e_volta_quando_ele_sai() {
    let s = Scene::new();
    s.git();
    let project = av_core::paths::canonicalize(s.dir.path().join("cwd")).unwrap();
    let tree = project.join(".claude").join("worktrees").join("terceira");
    std::fs::create_dir_all(tree.parent().unwrap()).unwrap();
    let repo = git2::Repository::open(&project).unwrap();
    repo.worktree("terceira", &tree, None).unwrap();
    for (n, turn) in turns(&project).iter().enumerate() {
        std::fs::write(s.dir.path().join(format!("turno-{n}")), turn).unwrap();
    }
    let spec = s.spec("abra uma worktree");
    let Scene { dir, mgr } = s;
    mgr.shutdown().await;
    drop(mgr);

    let mgr = open(&dir);
    let task = mgr.submit(spec).unwrap();
    let entered = ended(&mgr, &task, 1).await;
    let at = |branch: &str| Some(AgentFolder { dir: tree.to_str().unwrap().to_owned(), branch: Some(branch.to_owned()) });
    assert_eq!(entered.agent_folder, at("terceira"));
    // Só o que a tela mostra muda: a tarefa segue na pasta dela, sem worktree para mesclar ou descartar.
    assert_eq!((entered.run_dir(), entered.worktree.is_none(), entered.status), (entered.spec.cwd.as_str(), true, TaskStatus::Completed));
    // É estado da tarefa, e não uma linha da conversa.
    assert!(!mgr.events(task.id, None).unwrap().iter().any(|e| matches!(e.kind, EventKind::AgentFolder { .. })));

    // Vale depois de reiniciar o daemon e de retomar, com a branch que o agent renomeou ali.
    mgr.shutdown().await;
    drop(mgr);
    repo.find_branch("terceira", git2::BranchType::Local).unwrap().rename("fix/refino-geral", false).unwrap();
    let mgr = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while Store::open(&dir.path().join("av.db")).is_err() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        open(&dir)
    }).await.unwrap();
    assert_eq!(mgr.get_task(task.id).unwrap().agent_folder, at("terceira"));
    mgr.send_message(task.id, "onde você está?".into()).unwrap();
    assert_eq!(ended(&mgr, &task, 2).await.agent_folder, at("fix/refino-geral"));

    mgr.send_message(task.id, "saia dela".into()).unwrap();
    assert_eq!(ended(&mgr, &task, 3).await.agent_folder, None);
    mgr.send_message(task.id, "onde você está?".into()).unwrap();
    assert_eq!(ended(&mgr, &task, 4).await.agent_folder, None);
}
