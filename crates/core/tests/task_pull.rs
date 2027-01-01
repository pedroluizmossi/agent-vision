//! O pull request de uma tarefa isolada (ADR 0038): publicar, atualizar, consultar o CI e levar as falhas ao
//! agent, com o provedor e a CLI falsos.
mod provider;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use av_core::bots::PublishedState;
use av_core::integrations::IntegrationError;
use av_core::manager::PullRound;
use av_core::{AgentKind, Manager, ManagerError, Store, Task, TaskSpec, TaskStatus};
use av_core::task_pull::PullText;
use provider::{Fake, pull};
use serde_json::{Value, json};
use uuid::Uuid;

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-pull-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

/// Repositório com um commit na `main` e o remote `origin` no GitHub.
fn repo() -> (PathBuf, String) {
    let dir = folder();
    let repo = git2::Repository::init(&dir).unwrap();
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    repo.set_head("refs/heads/main").unwrap();
    std::fs::write(dir.join("README.md"), "Projeto.\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("README.md")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    let base = repo.commit(Some("HEAD"), &sig, &sig, "primeiro", &tree, &[]).unwrap();
    repo.remote("origin", "git@github.com:acme/app.git").unwrap();
    (dir, base.to_string())
}

/// A CLI falsa acrescenta uma linha a `NOTAS.md` na pasta em que roda (a worktree) e responde.
fn manager(fake: &Fake) -> Manager {
    let dir = folder();
    let claude = av_fake_cli::sh(
        &dir.join("claude"),
        r#"echo "linha" >> NOTAS.md
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"Feito, cc @maria."}'"#,
    );
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)])).unwrap();
    mgr.providers().set_host(Arc::new(fake.clone()));
    mgr
}

fn spec(cwd: &Path) -> TaskSpec {
    serde_json::from_value(serde_json::json!({
        "agent": "claude_code", "prompt": "Anote o que falta: revisão do @time", "cwd": cwd, "autonomy": "full", "isolated": true,
    }))
    .unwrap()
}

async fn wait_idle(mgr: &Manager, id: Uuid) -> Task {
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

const BRANCH: &str = "av/anote-o-que-falta-revisao-do-time";

/// A publicação dá certo, com o commit novo `commit`.
fn published(commit: &str, number: u32) -> Value {
    json!({ "number": number, "commit": commit, "url": "https://outro.lugar/" })
}

fn none(fake: &Fake, task: &Task) {
    for branch in [&task.worktree.as_ref().unwrap().branch, &av_core::task_pull::branch_name(task)] {
        fake.respond(&format!("pulls/find {branch}"), json!({ "pulls": [] }));
    }
}

fn open(fake: &Fake, number: u32, branch: &str, commit: &str) {
    fake.respond(&format!("pulls/view {number}"), json!({ "pull": pull(number, branch, commit) }));
}

#[tokio::test]
async fn o_pr_de_uma_tarefa_que_partiu_de_outra_branch_vai_para_ela() {
    let fake = Fake::new();
    let mgr = manager(&fake);
    let (dir, base) = repo();
    mgr.add_project(dir.to_str().unwrap(), Some("app".into())).unwrap();
    {
        let git = git2::Repository::open(&dir).unwrap();
        git.branch("versao", &git.head().unwrap().peel_to_commit().unwrap(), false).unwrap();
    }
    let missing = mgr.submit(TaskSpec { base_branch: Some("sumiu".into()), ..spec(&dir) }).unwrap_err();
    assert!(missing.to_string().contains("sumiu"), "{missing}");

    let task = mgr.submit(TaskSpec { base_branch: Some(" versao ".into()), ..spec(&dir) }).unwrap();
    let task = wait_idle(&mgr, task.id).await;
    assert_eq!(task.worktree.as_ref().unwrap().target.as_deref(), Some("versao"));
    none(&fake, &task);
    fake.respond("pulls/publish", published(&"a".repeat(40), 7));
    mgr.publish_task(task.id, false).await.unwrap();
    let sent = fake.last("pulls/publish");
    assert_eq!((&sent["base"], &sent["start"]), (&json!("versao"), &json!(base)));
}

#[tokio::test]
async fn tarefa_em_revisao_vira_pr_e_segue_aberta_para_as_correcoes_do_ci() {
    let fake = Fake::new();
    let mgr = manager(&fake);
    let (dir, base) = repo();
    mgr.add_project(dir.to_str().unwrap(), Some("app".into())).unwrap();
    let task = mgr.submit(spec(&dir)).unwrap();
    let task = wait_idle(&mgr, task.id).await;
    assert_eq!(task.status, TaskStatus::Review);
    let branch = format!("{BRANCH}-{}", &task.id.simple().to_string()[..8]);
    none(&fake, &task);

    // O que o provedor recusa por conflito chega com o motivo, e nada fica na tarefa.
    fake.fail("pulls/publish", IntegrationError::Conflict("o commit de partida não está em acme/app".into()));
    let refused = mgr.publish_task(task.id, false).await.unwrap_err();
    assert!(matches!(&refused, ManagerError::Conflict(message) if message.contains("não está em acme/app")), "{refused}");
    assert_eq!(mgr.get_task(task.id).unwrap().pull, None);
    assert_eq!(fake.stored_files(), 0, "os arquivos somem também quando falha");

    // Publica: o commit parte do commit da worktree.
    let first = "a".repeat(40);
    fake.respond("pulls/publish", published(&first, 7));
    let done = mgr.publish_task(task.id, false).await.unwrap();
    let pull = done.pull.clone().expect("o PR fica na tarefa");
    assert_eq!((pull.number, pull.url.as_str(), pull.branch.as_str()), (7, "https://github.com/acme/app/pull/7", branch.as_str()), "o endereço sai da regra");
    assert_eq!((pull.provider.as_str(), pull.host.as_str(), pull.owner.as_str(), pull.repo.as_str()), ("github", "github.com", "acme", "app"));
    assert_eq!((pull.commit.as_str(), pull.state), (first.as_str(), PublishedState::Open));
    // A tarefa continua em revisão, com a worktree de pé.
    assert_eq!(done.status, TaskStatus::Review);
    assert!(done.has_open_worktree());
    let sent = fake.last("pulls/publish");
    assert_eq!((&sent["start"], &sent["parent"], &sent["number"], &sent["expected"]), (&json!(base), &json!(base), &Value::Null, &Value::Null));
    assert_eq!((&sent["files"][0]["path"], &sent["files"][0]["text"]), (&json!("NOTAS.md"), &json!("linha\n")), "{sent}");
    let body = sent["body"].as_str().unwrap();
    assert!(body.starts_with("## Resultado") && !body.contains("Anote o que falta"), "o pedido não sai: {body}");
    assert!(!body.contains("@time") && !body.contains("@maria") && !sent["title"].as_str().unwrap().contains("@time"), "menções desarmadas: {sent}");
    assert_eq!(fake.stored_files(), 0);

    // O CI: um check falhou.
    let mut failing = provider::pull(7, &branch, &first);
    failing["checks"] = json!({ "passed": 1, "pending": 0, "failed": 1, "failing": [{ "name": "CI / test", "url": "https://ci/2" }] });
    failing["title"] = json!("Anota a revisão");
    failing["standing"] = json!({ "draft": false, "merge": "conflict", "review": "required" });
    failing["size"] = json!({ "additions": 5, "deletions": 1, "files": 2 });
    fake.respond("pulls/view 7", json!({ "pull": failing.clone() }));
    let checked = mgr.refresh_task_pull(task.id).await.unwrap();
    let checks = checked.pull.as_ref().unwrap().checks.clone().unwrap();
    assert_eq!((checks.passed, checks.failed, checks.pending), (1, 1, 0));
    let seen = checked.pull.unwrap();
    assert_eq!((seen.title.as_deref(), seen.size.map(|s| s.files)), (Some("Anota a revisão"), Some(2)));
    assert_eq!(seen.standing.and_then(|s| s.merge), Some(av_core::model::PullMerge::Conflict));
    // O login deixou de poder ler os checks: o motivo é dito, e os últimos ficam em vez de virar "nenhum".
    let mut hidden = provider::pull(7, &branch, &first);
    hidden["checks_error"] = json!("sem permissão");
    fake.respond("pulls/view 7", json!({ "pull": hidden }));
    assert!(mgr.refresh_task_pull(task.id).await.unwrap_err().to_string().contains("sem permissão"));
    assert_eq!(mgr.get_task(task.id).unwrap().pull.unwrap().checks, Some(checks));
    fake.respond("pulls/view 7", json!({ "pull": failing }));
    assert_eq!(mgr.tasks_with_moving_pull(PullRound::ALL).unwrap(), vec![task.id]);
    // A volta curta só leva o que ainda anda: os checks deste acabaram.
    let short = PullRound { settled: false, issues: false };
    assert!(mgr.tasks_with_moving_pull(short).unwrap().is_empty());

    // As falhas vão ao agent como mais um turno da conversa; depois dele, a tarefa volta à revisão com o PR.
    let fixing = mgr.fix_task_pull(task.id).await.unwrap();
    assert!(fixing.turns == 2 && !fixing.status.is_settled(), "{:?}", fixing.status);
    let fixed = wait_idle(&mgr, task.id).await;
    assert_eq!(fixed.status, TaskStatus::Review);
    assert_eq!(fixed.pull.as_ref().map(|p| p.number), Some(7), "o turno não apaga o PR da tarefa");
    let asked = mgr.events(task.id, None).unwrap().iter().any(|e| serde_json::to_string(e).unwrap().contains("CI / test: https://ci/2"));
    assert!(asked, "a mensagem cita o check que falhou");

    // Atualizar: o commit novo é filho do publicado e o branch só avança.
    let second = "b".repeat(40);
    open(&fake, 7, &branch, &first);
    fake.respond("pulls/publish", published(&second, 7));
    let pull = mgr.publish_task(task.id, false).await.unwrap().pull.unwrap();
    assert_eq!((pull.number, pull.commit.as_str(), pull.checks), (7, second.as_str(), None));
    // Recém-publicado, sem nenhum check registrado ainda: o CI vai começar, e ele segue em toda volta.
    let mut quiet = provider::pull(7, &branch, &second);
    quiet["checks"] = json!({ "passed": 0, "pending": 0, "failed": 0, "failing": [] });
    fake.respond("pulls/view 7", json!({ "pull": quiet }));
    assert_eq!(mgr.refresh_task_pull(task.id).await.unwrap().pull.unwrap().checks.map(|c| c.pending), Some(0));
    assert_eq!(mgr.tasks_with_moving_pull(short).unwrap(), vec![task.id]);
    open(&fake, 7, &branch, &first);
    let sent = fake.last("pulls/publish");
    assert_eq!((&sent["parent"], &sent["expected"], &sent["number"], &sent["rebuild"]), (&json!(first), &json!(first), &json!(7), &json!(false)));

    // Outra pessoa pôs um commit no branch: atualizar avisa antes de publicar qualquer coisa (o app pede a confirmação).
    let theirs = "c".repeat(40);
    open(&fake, 7, &branch, &theirs);
    let before = fake.calls().len();
    let warned = mgr.publish_task(task.id, false).await.unwrap_err();
    assert!(matches!(&warned, ManagerError::PublishWarn(message) if message.contains("ccccccc") && message.contains(&branch)), "{warned}");
    assert_eq!(fake.calls().len(), before + 1, "só a leitura do PR foi ao provedor");

    // Com o pedido de refazer, o branch volta a partir do commit de partida, forçado, e só se ainda estiver no lido.
    let third = "d".repeat(40);
    fake.respond("pulls/publish", published(&third, 7));
    let rebuilt = mgr.publish_task(task.id, true).await.unwrap();
    assert_eq!(rebuilt.pull.as_ref().map(|p| p.commit.as_str()), Some(third.as_str()));
    let sent = fake.last("pulls/publish");
    assert_eq!((&sent["parent"], &sent["expected"], &sent["rebuild"]), (&json!(base), &json!(theirs), &json!(true)));

    // Resposta fora do formato não vira um PR.
    open(&fake, 7, &branch, &third);
    for bad in [json!({ "number": 8, "commit": third }), json!({ "number": 7, "commit": "x" }), json!({})] {
        fake.respond("pulls/publish", bad.clone());
        assert!(mgr.publish_task(task.id, false).await.is_err(), "{bad}");
    }

    // PR mesclado: a tarefa mostra e não aceita mais publicar; a worktree fica. Com o CI rodando, ela segue vigiada.
    let mut merged = provider::pull(7, &branch, &third);
    merged["state"] = json!("merged");
    merged["checks"] = json!({ "passed": 1, "pending": 1, "failed": 0, "failing": [] });
    fake.respond("pulls/view 7", json!({ "pull": merged.clone() }));
    mgr.refresh_task_pull(task.id).await.unwrap();
    assert_eq!(mgr.tasks_with_moving_pull(PullRound::ALL).unwrap(), vec![task.id]);
    merged["checks"] = json!({ "passed": 2, "pending": 0, "failed": 0, "failing": [] });
    fake.respond("pulls/view 7", json!({ "pull": merged.clone() }));
    let done = merged.clone();
    let merged = mgr.refresh_task_pull(task.id).await.unwrap();
    assert_eq!(merged.pull.as_ref().unwrap().state, PublishedState::Merged);
    assert!(merged.has_open_worktree() && mgr.tasks_with_moving_pull(PullRound::ALL).unwrap().is_empty());
    assert!(matches!(mgr.publish_task(task.id, false).await, Err(ManagerError::Conflict(_))));
    assert!(matches!(mgr.fix_task_pull(task.id).await, Err(ManagerError::Conflict(_))));
    // A worktree não ficou presa por nenhuma das recusas. Encerrada com o CI ainda rodando, a tarefa vê o fim dele.
    let mut running = done.clone();
    running["checks"]["pending"] = json!(1);
    fake.respond("pulls/view 7", json!({ "pull": running }));
    mgr.refresh_task_pull(task.id).await.unwrap();
    assert_eq!(mgr.discard_worktree(task.id).await.unwrap().status, TaskStatus::Completed);
    assert_eq!(mgr.tasks_with_moving_pull(PullRound::ALL).unwrap(), vec![task.id]);
    fake.respond("pulls/view 7", json!({ "pull": done }));
    assert_eq!(mgr.refresh_task_pull(task.id).await.unwrap().pull.unwrap().checks.unwrap().pending, 0);
    assert!(mgr.tasks_with_moving_pull(PullRound::ALL).unwrap().is_empty());
}

/// Um commit de `file` por cima da branch `branch`, sem mexer na pasta do projeto.
fn commit_on(dir: &Path, branch: &str, file: &str) -> String {
    let repo = git2::Repository::open(dir).unwrap();
    let parent = repo.find_branch(branch, git2::BranchType::Local).unwrap().get().peel_to_commit().unwrap();
    let mut tree = repo.treebuilder(Some(&parent.tree().unwrap())).unwrap();
    tree.insert(file, repo.blob(b"de outra branch\n").unwrap(), 0o100644).unwrap();
    let tree = repo.find_tree(tree.write().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some(&format!("refs/heads/{branch}")), &sig, &sig, file, &tree, &[&parent]).unwrap().to_string()
}

/// O `git commit -am <message>` do agent na worktree.
fn commit_work(task: &Task, message: &str) {
    let repo = git2::Repository::open(&task.worktree.as_ref().unwrap().path).unwrap();
    let mut index = repo.index().unwrap();
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Agent", "agent@example.com").unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[&parent]).unwrap();
}

#[tokio::test]
async fn titulo_do_pr_e_do_commit_descreve_a_mudanca() {
    let fake = Fake::new();
    let mgr = manager(&fake);
    let (dir, _) = repo();
    let sent = |fake: &Fake| {
        let sent = fake.last("pulls/publish");
        let text = |key: &str| sent[key].as_str().unwrap().to_owned();
        (text("title"), text("message").lines().next().unwrap().to_owned())
    };
    for (commits, given, expected) in [
        // Um commit só: o assunto dele, sem o corpo.
        (vec!["feat(app): anota as pendências\n\nCorpo do commit."], None, "feat(app): anota as pendências"),
        // O título informado vence, no PR e no commit.
        (vec!["feat(app): anota as pendências"], Some("docs: anota o que falta"), "docs: anota o que falta"),
        // Nenhum ou mais de um: o da tarefa.
        (vec!["feat: um", "fix: dois"], None, "Anote o que falta: revisão do @\u{200b}time"),
        (vec![], None, "Anote o que falta: revisão do @\u{200b}time"),
    ] {
        let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
        for message in &commits {
            commit_work(&task, message);
        }
        none(&fake, &task);
        fake.respond("pulls/publish", published(&"a".repeat(40), 7));
        mgr.publish_task_with(task.id, false, PullText { title: given.map(str::to_owned), body: None }).await.unwrap();
        assert_eq!(sent(&fake), (expected.to_owned(), expected.to_owned()), "{commits:?}");
    }
}

/// O `git reset --hard <commit>` do agent na worktree, que mantém o arquivo novo sem commit.
fn reset_to(task: &Task, commit: &str) {
    let repo = git2::Repository::open(&task.worktree.as_ref().unwrap().path).unwrap();
    let target = repo.find_object(git2::Oid::from_str(commit).unwrap(), None).unwrap();
    repo.reset(&target, git2::ResetType::Hard, None).unwrap();
}

#[tokio::test]
async fn pr_parte_da_mesma_base_do_diff_quando_a_worktree_vai_para_outro_commit() {
    let fake = Fake::new();
    let mgr = manager(&fake);
    let (dir, first) = repo();
    {
        let repo = git2::Repository::open(&dir).unwrap();
        repo.branch("pessoal", &repo.find_commit(git2::Oid::from_str(&first).unwrap()).unwrap(), false).unwrap();
        repo.set_head("refs/heads/pessoal").unwrap();
    }
    let foreign = commit_on(&dir, "pessoal", "pessoal.txt");
    let main = commit_on(&dir, "main", "novo-na-main.txt");
    git2::Repository::open(&dir).unwrap().checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
    mgr.add_project(dir.to_str().unwrap(), Some("app".into())).unwrap();
    let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
    let wt = task.worktree.as_ref().unwrap();
    assert_eq!(wt.base, foreign);
    // O fim do turno guarda a base conferida.
    assert_eq!(wt.trail.iter().map(|mark| (mark.head.as_str(), mark.start.as_str())).collect::<Vec<_>>(), [(foreign.as_str(), foreign.as_str())]);
    reset_to(&task, &main);
    let files = |review: av_core::git::TaskReview| review.files.into_iter().map(|f| f.path).collect::<Vec<_>>();
    assert_eq!(files(mgr.task_review(task.id).await.unwrap()), ["NOTAS.md"]);
    assert!(mgr.task_file_base(task.id, "novo-na-main.txt".into()).await.unwrap().is_some());

    // O PR nasce sobre a `main`: nem o commit da outra branch, nem os arquivos dela.
    let branch = format!("{BRANCH}-{}", &task.id.simple().to_string()[..8]);
    none(&fake, &task);
    let first_commit = "a".repeat(40);
    fake.respond("pulls/publish", published(&first_commit, 7));
    let pull = mgr.publish_task(task.id, false).await.unwrap().pull.unwrap();
    assert_eq!(pull.base.as_deref(), Some(main.as_str()));
    let sent = fake.last("pulls/publish");
    assert_eq!((&sent["start"], &sent["parent"]), (&json!(main), &json!(main)));
    let paths: Vec<&str> = sent["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["NOTAS.md"]);

    // A base muda de novo depois da publicação: o branch só é refeito com a confirmação.
    let newer = commit_on(&dir, "main", "mais-novo.txt");
    reset_to(&task, &newer);
    open(&fake, 7, &branch, &first_commit);
    let warned = mgr.publish_task(task.id, false).await.unwrap_err();
    assert!(matches!(&warned, ManagerError::PublishWarn(message) if message.contains(&newer[..7])), "{warned}");
    fake.respond("pulls/publish", published(&"b".repeat(40), 7));
    let rebuilt = mgr.publish_task(task.id, true).await.unwrap().pull.unwrap();
    assert_eq!((rebuilt.number, rebuilt.base.as_deref()), (7, Some(newer.as_str())));
    let sent = fake.last("pulls/publish");
    assert_eq!((&sent["start"], &sent["parent"], &sent["rebuild"]), (&json!(newer), &json!(newer), &json!(true)));

    // Mesclada, a worktree e o reflog saem, e o diff continua o mesmo.
    mgr.merge_worktree(task.id).await.unwrap();
    assert_eq!(files(mgr.task_review(task.id).await.unwrap()), ["NOTAS.md"]);
}

#[tokio::test]
async fn projeto_na_branch_do_pr_publicado_nao_esconde_o_trabalho_da_tarefa() {
    let files = |review: av_core::git::TaskReview| review.files.into_iter().map(|f| f.path).collect::<Vec<_>>();
    let go_to = |dir: &Path, branch: &str| {
        let repo = git2::Repository::open(dir).unwrap();
        repo.set_head(&format!("refs/heads/{branch}")).unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
    };
    // Publicado agora, publicado e atualizado, e só vinculado.
    for case in ["publicado", "atualizado", "vinculado"] {
        let fake = Fake::new();
        let mgr = manager(&fake);
        let (dir, base) = repo();
        mgr.add_project(dir.to_str().unwrap(), Some("app".into())).unwrap();
        let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
        let branch = format!("{BRANCH}-{}", &task.id.simple().to_string()[..8]);
        // O commit que a API monta: a árvore da worktree, direto sobre o ponto de partida.
        let api_commit = |parent: &str, body: &str| {
            let repo = git2::Repository::open(&dir).unwrap();
            let parent = repo.find_commit(git2::Oid::from_str(parent).unwrap()).unwrap();
            let mut tree = repo.treebuilder(Some(&parent.tree().unwrap())).unwrap();
            tree.insert("NOTAS.md", repo.blob(body.as_bytes()).unwrap(), 0o100644).unwrap();
            let tree = repo.find_tree(tree.write().unwrap()).unwrap();
            let sig = git2::Signature::now("GitHub", "api@example.com").unwrap();
            repo.commit(None, &sig, &sig, "publicado", &tree, &[&parent]).unwrap().to_string()
        };
        let mut commit = api_commit(&base, "linha\n");
        none(&fake, &task);
        open(&fake, 7, &branch, &commit);
        if case == "vinculado" {
            mgr.link_task_pull(task.id, "7").await.unwrap();
        } else {
            fake.respond("pulls/publish", published(&commit, 7));
            mgr.publish_task(task.id, false).await.unwrap();
        }
        if case == "atualizado" {
            // O que está na branch do projeto parte do primeiro commit publicado, e não do último.
            fake.respond("pulls/publish", published(&api_commit(&commit, "outra\n"), 7));
            let updated = mgr.publish_task(task.id, false).await.unwrap();
            assert_ne!(updated.pull.unwrap().commit, commit);
        } else {
            commit = mgr.get_task(task.id).unwrap().pull.unwrap().commit;
        }

        // Alguém commita na branch do PR, o projeto vai para ela e a worktree também.
        {
            let repo = git2::Repository::open(&dir).unwrap();
            repo.branch("teste", &repo.find_commit(git2::Oid::from_str(&commit).unwrap()).unwrap(), false).unwrap();
        }
        let suggested = commit_on(&dir, "teste", "sug.txt");
        go_to(&dir, "teste");
        reset_to(&task, &suggested);
        assert_eq!(files(mgr.task_review(task.id).await.unwrap()), ["NOTAS.md", "sug.txt"], "{case}");
        // Mais turnos do que os pontos guardados, e o projeto de volta à `main`.
        for _ in 0..if case == "publicado" { 22 } else { 1 } {
            mgr.send_message(task.id, "siga".into()).unwrap();
            wait_idle(&mgr, task.id).await;
            reset_to(&task, &base);
            reset_to(&task, &suggested);
        }
        assert_eq!(files(mgr.task_review(task.id).await.unwrap()), ["NOTAS.md", "sug.txt"], "{case}");
        go_to(&dir, "main");
        assert_eq!(files(mgr.task_review(task.id).await.unwrap()), ["NOTAS.md", "sug.txt"], "{case}");
        mgr.merge_worktree(task.id).await.unwrap();
        assert!(dir.join("sug.txt").exists() && dir.join("NOTAS.md").exists(), "{case}");
    }
}

#[tokio::test]
async fn publicar_recusa_sem_worktree_sem_mudanca_e_sem_provedor() {
    let fake = Fake::new();
    let mgr = manager(&fake);
    let (dir, _) = repo();
    // Sem worktree.
    let mut plain = spec(&dir);
    plain.isolated = false;
    let task = wait_idle(&mgr, mgr.submit(plain).unwrap().id).await;
    assert!(matches!(mgr.publish_task(task.id, false).await, Err(ManagerError::Invalid(_))));
    assert!(matches!(mgr.refresh_task_pull(task.id).await, Err(ManagerError::Invalid(_))));

    // Remote que nenhum provedor atende.
    let other = folder();
    let repo = git2::Repository::init(&other).unwrap();
    std::fs::write(other.join("a.txt"), "a\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("a.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "primeiro", &tree, &[]).unwrap();
    repo.remote("origin", "https://gitlab.com/acme/app.git").unwrap();
    let task = wait_idle(&mgr, mgr.submit(spec(&other)).unwrap().id).await;
    let refused = mgr.publish_task(task.id, false).await.unwrap_err();
    assert!(matches!(&refused, ManagerError::Invalid(message) if message.contains("provedor conhecido")), "{refused}");
    assert!(fake.calls().is_empty(), "nada foi ao provedor");
    // A recusa soltou a worktree.
    assert!(mgr.discard_worktree(task.id).await.is_ok());
}

#[tokio::test]
async fn encontra_pr_da_worktree_bloqueia_duplicata_e_vincula_sem_publicar() {
    let fake = Fake::new();
    let mgr = manager(&fake);
    let (dir, _) = repo();
    let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
    none(&fake, &task);
    let branch = &task.worktree.as_ref().unwrap().branch;
    let generated = av_core::task_pull::branch_name(&task);
    let pr = pull(162, branch, &"a".repeat(40));
    let mut fork = pr.clone();
    fork["same_repo"] = json!(false);
    // O de um fork com branch de mesmo nome não conta.
    fake.respond(&format!("pulls/find {branch}"), json!({ "pulls": [fork, pr] }));
    let found = mgr.find_task_pulls(task.id).await.unwrap();
    assert_eq!(found.iter().map(|p| p.number).collect::<Vec<_>>(), [162]);
    assert!(matches!(mgr.publish_task(task.id, false).await, Err(ManagerError::Conflict(_))));
    for other in ["outro/app#162", "https://github.com/outro/app/pull/162", "https://github.com/acme/app/issues/162", "x", "#0"] {
        assert!(mgr.link_task_pull(task.id, other).await.is_err(), "{other}");
    }
    fake.respond("pulls/view 162", json!({ "pull": fork }));
    assert!(mgr.link_task_pull(task.id, "#162").await.is_err());
    assert!(mgr.get_task(task.id).unwrap().pull.is_none());

    open(&fake, 163, &generated, &"b".repeat(40));
    mgr.link_task_pull(task.id, "ACME/app#163").await.unwrap();
    let mut closed = pull(163, &generated, &"b".repeat(40));
    closed["state"] = json!("closed");
    fake.respond("pulls/view 163", json!({ "pull": closed }));
    mgr.refresh_task_pull(task.id).await.unwrap();
    fake.respond("pulls/view 162", json!({ "pull": pr }));
    let saved = mgr.link_task_pull(task.id, "https://github.com/acme/app/pull/162").await.unwrap();
    assert_eq!(saved.pull.unwrap().number, 162);
    assert!(matches!(mgr.publish_task(task.id, false).await, Err(ManagerError::Conflict(message)) if message.contains("integre")));
    assert_eq!(mgr.tasks_with_moving_pull(PullRound::ALL).unwrap(), vec![task.id]);
    assert!(!fake.calls().iter().any(|c| c.starts_with("pulls/publish")));
}

#[tokio::test]
async fn com_o_plugin_desligado_o_pr_diz_o_motivo_e_nada_sai() {
    let fake = Fake::new().without_github();
    let mgr = manager(&fake);
    let (dir, _) = repo();
    let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
    let refused = mgr.publish_task(task.id, false).await.unwrap_err();
    assert!(refused.to_string().contains("ligue o plugin github"), "{refused}");
    assert!(fake.calls().is_empty());
    assert!(mgr.discard_worktree(task.id).await.is_ok(), "a recusa soltou a worktree");
}

#[tokio::test]
async fn atualiza_pr_vinculado_com_commit_local_sem_abrir_outro() {
    let fake = Fake::new();
    let mgr = manager(&fake);
    let (dir, base) = repo();
    let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
    let branch = &task.worktree.as_ref().unwrap().branch;
    open(&fake, 162, branch, &base);
    let linked = mgr.link_task_pull(task.id, "#162").await.unwrap();
    assert!(linked.pull.unwrap().linked);
    fake.respond("pulls/publish", published(&"c".repeat(40), 162));
    let updated = mgr.publish_task(task.id, false).await.unwrap().pull.unwrap();
    assert_eq!((updated.number, updated.linked), (162, false));
    let sent = fake.last("pulls/publish");
    assert_eq!((&sent["number"], &sent["branch"], &sent["expected"]), (&json!(162), &json!(branch), &json!(base)));
}

/// O que está no serviço, para ler e editar.
fn words(fake: &Fake, title: &str, body: &str) {
    fake.respond("pulls/text", json!({ "title": title, "body": body }));
}

fn given(title: Option<&str>, body: Option<&str>) -> PullText {
    PullText { title: title.map(str::to_owned), body: body.map(str::to_owned) }
}

fn edits(fake: &Fake) -> usize {
    fake.calls().iter().filter(|call| *call == "pulls/edit").count()
}

#[tokio::test]
async fn rascunho_para_revisar_sai_igual_ao_que_a_pessoa_viu() {
    let fake = Fake::new();
    let mgr = manager(&fake);
    let (dir, _) = repo();
    let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
    let draft = mgr.task_pull_draft(task.id).await.unwrap();
    assert!(draft.number.is_none() && !draft.template && draft.body.starts_with("## Resultado\n\nFeito, cc @\u{200b}maria."), "{draft:?}");
    // O modelo é o que está na worktree.
    let github = Path::new(&task.worktree.as_ref().unwrap().path).join(".github");
    std::fs::create_dir_all(&github).unwrap();
    std::fs::write(github.join("PULL_REQUEST_TEMPLATE.md"), "## Resumo\n\n## Validação\n").unwrap();
    commit_work(&task, "docs: anota o que falta");
    let draft = mgr.task_pull_draft(task.id).await.unwrap();
    assert_eq!(draft.title, "docs: anota o que falta");
    assert!(draft.template && draft.body.starts_with("## Resumo\n\nFeito, cc @\u{200b}maria.\n\n## Validação\n\n---\n"), "{}", draft.body);
    assert!(fake.calls().is_empty(), "nada foi ao provedor");

    none(&fake, &task);
    fake.respond("pulls/publish", published(&"a".repeat(40), 7));
    for refused in [given(Some("  "), None), given(None, Some(&"x".repeat(60_001)))] {
        assert!(matches!(mgr.publish_task_with(task.id, false, refused).await, Err(ManagerError::Invalid(_))));
    }
    mgr.publish_task_with(task.id, false, given(Some("docs: outro"), Some(&draft.body))).await.unwrap();
    let sent = fake.last("pulls/publish");
    assert_eq!((sent["title"].as_str(), sent["body"].as_str()), (Some("docs: outro"), Some(draft.body.trim())));
}

#[tokio::test]
async fn texto_do_pr_aberto_so_muda_a_pedido_e_nunca_por_cima_de_outra_edicao() {
    let fake = Fake::new();
    let mgr = manager(&fake);
    let (dir, _) = repo();
    let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
    let branch = format!("{BRANCH}-{}", &task.id.simple().to_string()[..8]);
    none(&fake, &task);
    let commit = "a".repeat(40);
    fake.respond("pulls/publish", published(&commit, 7));
    open(&fake, 7, &branch, &commit);
    mgr.publish_task_with(task.id, false, given(Some("feat: um"), Some("corpo"))).await.unwrap();

    // Atualizar sem texto não lê nem troca o que está no serviço.
    mgr.publish_task(task.id, false).await.unwrap();
    assert!(!fake.calls().iter().any(|call| call == "pulls/text" || call == "pulls/edit"), "{:?}", fake.calls());

    // Com texto, e o do serviço ainda o que saiu daqui: troca só o que mudou.
    words(&fake, "feat: um", "corpo\r\n");
    fake.respond("pulls/edit", json!({ "title": "feat: dois", "body": "corpo" }));
    mgr.publish_task_with(task.id, false, given(Some("feat: dois"), None)).await.unwrap();
    let sent = fake.last("pulls/edit");
    assert_eq!((&sent["title"], &sent["body"], &sent["expected"]), (&json!("feat: dois"), &Value::Null, &json!({ "title": "feat: um", "body": "corpo\r\n" })));
    assert_eq!(fake.last("pulls/publish")["message"].as_str().unwrap().lines().next(), Some("feat: dois"));

    // Alguém editou lá: quem não viu o texto não o troca, e nenhum commit sai.
    words(&fake, "feat: dois", "corpo revisado por @ana");
    fake.clear_calls();
    let refused = mgr.publish_task_with(task.id, false, given(None, Some("outro"))).await.unwrap_err();
    assert!(matches!(&refused, ManagerError::Conflict(message) if message.contains("editado no serviço")), "{refused}");
    assert!(!fake.calls().iter().any(|call| call.starts_with("pulls/publish") || call == "pulls/edit"));

    // Quem revisa parte do texto de lá.
    let draft = mgr.task_pull_draft(task.id).await.unwrap();
    assert_eq!((draft.number, draft.title.as_str(), draft.body.as_str()), (Some(7), "feat: dois", "corpo revisado por @ana"));
    assert!(draft.suggested.unwrap().starts_with("## Resultado"));
    let seen = av_core::providers::pulls::PullWords { title: draft.title, body: draft.body.clone() };
    mgr.edit_task_pull(task.id, given(Some("feat: dois"), Some(&draft.body)), seen.clone()).await.unwrap();
    assert_eq!(edits(&fake), 0, "repetir o que está lá não é uma mudança");
    fake.respond("pulls/edit", json!({ "title": "feat: dois", "body": "final" }));
    mgr.edit_task_pull(task.id, given(None, Some("final")), seen.clone()).await.unwrap();
    assert_eq!(fake.last("pulls/edit")["expected"]["body"], "corpo revisado por @ana");
    assert!(!fake.calls().iter().any(|call| call == "pulls/publish"), "nenhum commit sai");
    // O texto revisado volta a ser o daqui.
    words(&fake, "feat: dois", "final");
    fake.respond("pulls/edit", json!({ "title": "feat: dois", "body": "de novo" }));
    mgr.publish_task_with(task.id, false, given(None, Some("de novo"))).await.unwrap();

    // O serviço recusa a troca na hora: na edição, só o motivo; ao publicar, os commits já saíram e ficam na tarefa.
    fake.fail("pulls/edit", IntegrationError::Conflict("mudou".into()));
    assert!(matches!(mgr.edit_task_pull(task.id, given(None, Some("x")), seen).await, Err(ManagerError::Conflict(_))));
    words(&fake, "feat: dois", "de novo");
    let newer = "b".repeat(40);
    fake.respond("pulls/publish", published(&newer, 7));
    let half = mgr.publish_task_with(task.id, false, given(None, Some("x"))).await.unwrap_err();
    assert!(half.to_string().contains("as mudanças foram publicadas"), "{half}");
    assert_eq!(mgr.get_task(task.id).unwrap().pull.unwrap().commit, newer);
    assert!(mgr.discard_worktree(task.id).await.is_ok(), "a worktree foi solta");
}

#[tokio::test]
async fn pr_vinculado_e_provedor_sem_edicao_recusam_a_troca_sem_publicar() {
    for (fake, why) in [(Fake::new(), "editado no serviço"), (Fake::new().without_text(), "não deixa trocar")] {
        let mgr = manager(&fake);
        let (dir, base) = repo();
        let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
        open(&fake, 162, &task.worktree.as_ref().unwrap().branch, &base);
        words(&fake, "De outra pessoa", "");
        mgr.link_task_pull(task.id, "#162").await.unwrap();
        let refused = mgr.publish_task_with(task.id, false, given(Some("Meu"), None)).await.unwrap_err();
        assert!(refused.to_string().contains(why), "{refused}");
        assert!(!fake.calls().iter().any(|call| call == "pulls/publish"));
        if why.starts_with("não") {
            assert!(mgr.task_pull_draft(task.id).await.is_err());
            assert!(mgr.edit_task_pull(task.id, given(Some("x"), None), Default::default()).await.is_err());
        }
        // Sem texto, publica do mesmo jeito.
        fake.respond("pulls/publish", published(&"c".repeat(40), 162));
        mgr.publish_task(task.id, false).await.unwrap();
        assert_eq!(edits(&fake), 0);
    }
}
