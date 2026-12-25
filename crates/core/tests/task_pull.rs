//! O pull request de uma tarefa isolada (ADR 0038): publicar, atualizar, consultar o CI e levar as falhas ao
//! agent, com `gh` e CLI falsos.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::bots::PublishedState;
use av_core::{AgentKind, Manager, ManagerError, Store, Task, TaskSpec, TaskStatus};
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

/// `gh` falso: responde pelo arquivo `r/<chave dos argumentos>` (ou
/// `.err`, falhando) e grava as chamadas e o stdin.
struct FakeGh {
    dir: PathBuf,
    program: PathBuf,
}

fn gh_key(args: &str) -> String {
    args.bytes().map(|b| if b.is_ascii_alphanumeric() { b as char } else { '_' }).take(200).collect()
}

impl FakeGh {
    fn new() -> Self {
        let dir = folder();
        std::fs::create_dir_all(dir.join("r")).unwrap();
        let root = av_fake_cli::sh_path(&dir);
        let program = av_fake_cli::sh(&dir.join("gh"), &format!(
            r#"dir='{root}'
printf '%s\n' "$*" >> "$dir/calls.log"
case "$*" in *"--input -"*|*"--body-file -"*) cat >> "$dir/stdin.log"; printf '\n' >> "$dir/stdin.log";; esac
key=$(printf '%s' "$*" | tr -c 'A-Za-z0-9' '_' | cut -c1-200)
if [ -f "$dir/r/$key" ]; then cat "$dir/r/$key"; exit 0; fi
if [ -f "$dir/r/$key.err" ]; then cat "$dir/r/$key.err" >&2; exit 1; fi
echo "gh falso: sem resposta para $*" >&2
exit 1"#
        ));
        Self { dir, program }
    }

    fn respond(&self, args: &str, body: &str) {
        let key = gh_key(args);
        let _ = std::fs::remove_file(self.dir.join("r").join(format!("{key}.err")));
        std::fs::write(self.dir.join("r").join(key), body).unwrap();
    }

    fn fail(&self, args: &str, text: &str) {
        let key = gh_key(args);
        let _ = std::fs::remove_file(self.dir.join("r").join(&key));
        std::fs::write(self.dir.join("r").join(format!("{key}.err")), text).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("calls.log")).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    fn stdin(&self) -> String {
        std::fs::read_to_string(self.dir.join("stdin.log")).unwrap_or_default()
    }
}

/// A CLI falsa acrescenta uma linha a `NOTAS.md` na pasta em que roda (a worktree) e responde.
fn manager(gh: &FakeGh) -> Manager {
    let dir = folder();
    let claude = av_fake_cli::sh(
        &dir.join("claude"),
        r#"echo "linha" >> NOTAS.md
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
echo '{"type":"result","subtype":"success","result":"Feito, cc @maria."}'"#,
    );
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)])).unwrap();
    mgr.set_bot_gh(Some(gh.program.clone()));
    mgr
}

fn spec(cwd: &Path) -> TaskSpec {
    serde_json::from_value(serde_json::json!({
        "agent": "claude_code", "prompt": "Anote o que falta: revisão do @time", "cwd": cwd, "autonomy": "edit", "isolated": true,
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

fn list(branch: &str) -> String {
    format!("api repos/acme/app/pulls --method GET -f state=open -f head=acme:{branch}")
}

fn remote(number: u32, branch: &str, sha: &str) -> serde_json::Value {
    serde_json::json!({
        "state":"open", "number":number, "base":{"repo":{"full_name":"acme/app"}},
        "head":{"repo":{"full_name":"acme/app"}, "ref":branch, "sha":sha}
    })
}

const BRANCH: &str = "av/anote-o-que-falta-revisao-do-time";

/// As respostas de uma publicação que parte de `parent`, com o commit novo `commit`.
fn answer_publish(gh: &FakeGh, base: &str, branch: &str, commit: &str) {
    gh.respond("api repos/acme/app --jq .default_branch", "main");
    gh.respond(&format!("api repos/acme/app/git/commits/{base} --jq .tree.sha"), &"1".repeat(40));
    gh.respond("api repos/acme/app/git/blobs --method POST --input - --jq .sha", &"2".repeat(40));
    gh.respond("api repos/acme/app/git/trees --method POST --input - --jq .sha", &"3".repeat(40));
    gh.respond("api repos/acme/app/git/commits --method POST --input - --jq .sha", commit);
    gh.respond("api repos/acme/app/git/refs --method POST --input - --jq .ref", &format!("refs/heads/{branch}"));
    gh.respond(
        &format!("pr create --repo acme/app --head={branch} --base=main --title=Anote o que falta: revisão do @\u{200b}time --body-file -"),
        "https://github.com/acme/app/pull/7\n",
    );
}

#[tokio::test]
async fn tarefa_em_revisao_vira_pr_e_segue_aberta_para_as_correcoes_do_ci() {
    let gh = FakeGh::new();
    let mgr = manager(&gh);
    let (dir, base) = repo();
    mgr.add_project(dir.to_str().unwrap(), Some("app".into())).unwrap();
    let task = mgr.submit(spec(&dir)).unwrap();
    let task = wait_idle(&mgr, task.id).await;
    assert_eq!(task.status, TaskStatus::Review);
    let branch = format!("{BRANCH}-{}", &task.id.simple().to_string()[..8]);

    gh.respond(&list(&task.worktree.as_ref().unwrap().branch), "[]");
    gh.respond(&list(&branch), "[]");
    // Sem o commit de partida no GitHub, nada é publicado e o motivo é dito.
    gh.respond("api repos/acme/app --jq .default_branch", "main");
    gh.fail(&format!("api repos/acme/app/git/commits/{base} --jq .tree.sha"), "gh: Not Found (HTTP 404)");
    let refused = mgr.publish_task(task.id, false).await.unwrap_err();
    assert!(matches!(&refused, ManagerError::Conflict(message) if message.contains("não está em acme/app")), "{refused}");
    assert_eq!(mgr.get_task(task.id).unwrap().pull, None);

    // Publica: o commit parte do commit da worktree e o PR vai contra o branch padrão.
    let first = "a".repeat(40);
    answer_publish(&gh, &base, &branch, &first);
    let published = mgr.publish_task(task.id, false).await.unwrap();
    let pull = published.pull.clone().expect("o PR fica na tarefa");
    assert_eq!((pull.number, pull.url.as_str(), pull.branch.as_str()), (7, "https://github.com/acme/app/pull/7", branch.as_str()));
    assert_eq!((pull.owner.as_str(), pull.repo.as_str(), pull.commit.as_str(), pull.state), ("acme", "app", first.as_str(), PublishedState::Open));
    // A tarefa continua em revisão, com a worktree de pé.
    assert_eq!(published.status, TaskStatus::Review);
    assert!(published.has_open_worktree());
    let stdin = gh.stdin();
    assert!(stdin.contains(&format!("\"parents\":[\"{base}\"]")), "{stdin}");
    assert!(stdin.contains("\"path\":\"NOTAS.md\"") && stdin.contains("## Pedido") && stdin.contains("## Resultado"), "{stdin}");
    assert!(!stdin.contains("@time") && !stdin.contains("@maria"), "menções desarmadas no corpo: {stdin}");
    assert!(!gh.calls().iter().any(|call| call.contains("contents/")), "o PR da tarefa não confere arquivo por arquivo");

    // O CI: um check falhou.
    gh.respond(
        "pr view 7 --repo acme/app --json state,statusCheckRollup",
        r#"{"state":"OPEN","statusCheckRollup":[
            {"__typename":"CheckRun","name":"test","workflowName":"CI","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/acme/app/actions/runs/1/job/2"},
            {"__typename":"CheckRun","name":"clippy","workflowName":"CI","status":"COMPLETED","conclusion":"SUCCESS"}]}"#,
    );
    let checked = mgr.refresh_task_pull(task.id).await.unwrap();
    let checks = checked.pull.as_ref().unwrap().checks.clone().unwrap();
    assert_eq!((checks.passed, checks.failed, checks.pending), (1, 1, 0));
    assert_eq!(checks.failing[0].name, "CI / test");
    assert_eq!(mgr.tasks_with_open_pull().unwrap(), vec![task.id]);

    // As falhas vão ao agent como mais um turno da conversa; depois dele, a tarefa volta à revisão com o PR.
    let fixing = mgr.fix_task_pull(task.id).await.unwrap();
    assert!(fixing.turns == 2 && !fixing.status.is_settled(), "{:?}", fixing.status);
    let fixed = wait_idle(&mgr, task.id).await;
    assert_eq!(fixed.status, TaskStatus::Review);
    assert_eq!(fixed.pull.as_ref().map(|p| p.number), Some(7), "o turno não apaga o PR da tarefa");
    let asked = mgr.events(task.id, None).unwrap().iter().any(|e| serde_json::to_string(e).unwrap().contains("CI / test: https://github.com/acme/app/actions/runs/1/job/2"));
    assert!(asked, "a mensagem cita o check que falhou");

    // Atualizar: o commit novo é filho do publicado e o branch só avança.
    let second = "b".repeat(40);
    gh.respond("api repos/acme/app/git/commits --method POST --input - --jq .sha", &second);
    gh.fail("api repos/acme/app/git/refs --method POST --input - --jq .ref", "gh: Reference already exists (HTTP 422)");
    gh.respond(&format!("api repos/acme/app/git/ref/heads/{branch} --jq .object.sha"), &first);
    gh.respond(&format!("api repos/acme/app/git/refs/heads/{branch} --method PATCH --input - --jq .ref"), &format!("refs/heads/{branch}"));
    gh.fail(
        &format!("pr create --repo acme/app --head={branch} --base=main --title=Anote o que falta: revisão do @\u{200b}time --body-file -"),
        "a pull request for branch already exists:\nhttps://github.com/acme/app/pull/7",
    );
    gh.respond("api repos/acme/app/pulls/7", &remote(7, &branch, &first).to_string());
    let updated = mgr.publish_task(task.id, false).await.unwrap();
    let pull = updated.pull.clone().unwrap();
    assert_eq!((pull.number, pull.commit.as_str(), pull.checks), (7, second.as_str(), None));
    let stdin = gh.stdin();
    assert!(stdin.contains(&format!("\"parents\":[\"{first}\"]")) && stdin.contains("\"force\":false"), "{stdin}");

    assert_eq!(gh.calls().iter().filter(|c| c.starts_with("pr create")).count(), 1);
    // O branch mudou entre a consulta do PR e a atualização da referência.
    let theirs = "c".repeat(40);
    gh.respond("api repos/acme/app/pulls/7", &remote(7, &branch, &second).to_string());
    gh.respond(&format!("api repos/acme/app/git/ref/heads/{branch} --jq .object.sha"), &theirs);
    assert!(matches!(mgr.publish_task(task.id, false).await, Err(ManagerError::Conflict(_))));

    // Lendo o head, atualizar avisa antes de publicar qualquer coisa (o app pede a confirmação).
    gh.respond("api repos/acme/app/pulls/7", &remote(7, &branch, &theirs).to_string());
    let before = gh.calls().len();
    let warned = mgr.publish_task(task.id, false).await.unwrap_err();
    assert!(matches!(&warned, ManagerError::PublishWarn(message) if message.contains("ccccccc") && message.contains(&branch)), "{warned}");
    assert_eq!(gh.calls().len(), before + 1, "só a leitura do head foi ao gh");

    // Com o pedido de refazer, o branch volta a partir do commit de partida, forçado.
    let third = "d".repeat(40);
    gh.respond("api repos/acme/app/git/commits --method POST --input - --jq .sha", &third);
    let rebuilt = mgr.publish_task(task.id, true).await.unwrap();
    assert_eq!(rebuilt.pull.as_ref().map(|p| p.commit.as_str()), Some(third.as_str()));
    let stdin = gh.stdin();
    let last_parents = &stdin[stdin.rfind("\"parents\"").unwrap()..];
    assert!(last_parents.starts_with(&format!("\"parents\":[\"{base}\"]")) && last_parents.contains("\"force\":true"), "{last_parents}");

    // PR mesclado no GitHub: a tarefa mostra, deixa de ser vigiada e não aceita mais publicar; a worktree fica.
    gh.respond("pr view 7 --repo acme/app --json state,statusCheckRollup", r#"{"state":"MERGED","statusCheckRollup":[]}"#);
    let merged = mgr.refresh_task_pull(task.id).await.unwrap();
    assert_eq!(merged.pull.as_ref().unwrap().state, PublishedState::Merged);
    assert!(merged.has_open_worktree() && mgr.tasks_with_open_pull().unwrap().is_empty());
    assert!(matches!(mgr.publish_task(task.id, false).await, Err(ManagerError::Conflict(_))));
    assert!(matches!(mgr.fix_task_pull(task.id).await, Err(ManagerError::Conflict(_))));
    // A worktree não ficou presa por nenhuma das recusas.
    assert_eq!(mgr.discard_worktree(task.id).await.unwrap().status, TaskStatus::Completed);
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

/// O `git reset --hard <commit>` do agent na worktree, que mantém o arquivo novo sem commit.
fn reset_to(task: &Task, commit: &str) {
    let repo = git2::Repository::open(&task.worktree.as_ref().unwrap().path).unwrap();
    let target = repo.find_object(git2::Oid::from_str(commit).unwrap(), None).unwrap();
    repo.reset(&target, git2::ResetType::Hard, None).unwrap();
}

#[tokio::test]
async fn pr_parte_da_mesma_base_do_diff_quando_a_worktree_vai_para_outro_commit() {
    let gh = FakeGh::new();
    let mgr = manager(&gh);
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
    gh.respond(&list(&task.worktree.as_ref().unwrap().branch), "[]");
    gh.respond(&list(&branch), "[]");
    let published = "a".repeat(40);
    answer_publish(&gh, &main, &branch, &published);
    let pull = mgr.publish_task(task.id, false).await.unwrap().pull.unwrap();
    assert_eq!(pull.base.as_deref(), Some(main.as_str()));
    let stdin = gh.stdin();
    assert!(stdin.contains(&format!("\"parents\":[\"{main}\"]")) && stdin.contains("NOTAS.md"), "{stdin}");
    assert!(!stdin.contains("pessoal.txt") && !stdin.contains("novo-na-main.txt"), "{stdin}");

    // A base muda de novo depois da publicação: o branch só é refeito com a confirmação.
    let newer = commit_on(&dir, "main", "mais-novo.txt");
    reset_to(&task, &newer);
    gh.respond("api repos/acme/app/pulls/7", &remote(7, &branch, &published).to_string());
    let warned = mgr.publish_task(task.id, false).await.unwrap_err();
    assert!(matches!(&warned, ManagerError::PublishWarn(message) if message.contains(&newer[..7])), "{warned}");
    gh.respond(&format!("api repos/acme/app/git/commits/{newer} --jq .tree.sha"), &"1".repeat(40));
    gh.respond("api repos/acme/app/git/commits --method POST --input - --jq .sha", &"b".repeat(40));
    gh.fail("api repos/acme/app/git/refs --method POST --input - --jq .ref", "gh: Reference already exists (HTTP 422)");
    gh.respond(&format!("api repos/acme/app/git/ref/heads/{branch} --jq .object.sha"), &published);
    gh.respond(&format!("api repos/acme/app/git/refs/heads/{branch} --method PATCH --input - --jq .ref"), &format!("refs/heads/{branch}"));
    let rebuilt = mgr.publish_task(task.id, true).await.unwrap().pull.unwrap();
    assert_eq!((rebuilt.number, rebuilt.base.as_deref()), (7, Some(newer.as_str())));
    let stdin = gh.stdin();
    let last = &stdin[stdin.rfind("\"parents\"").unwrap()..];
    assert!(last.starts_with(&format!("\"parents\":[\"{newer}\"]")) && last.contains("\"force\":true"), "{last}");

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
        let gh = FakeGh::new();
        let mgr = manager(&gh);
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
        let mut published = api_commit(&base, "linha\n");
        gh.respond(&list(&task.worktree.as_ref().unwrap().branch), "[]");
        gh.respond(&list(&branch), "[]");
        gh.respond("api repos/acme/app/pulls/7", &remote(7, &branch, &published).to_string());
        if case == "vinculado" {
            mgr.link_task_pull(task.id, "7").await.unwrap();
        } else {
            answer_publish(&gh, &base, &branch, &published);
            mgr.publish_task(task.id, false).await.unwrap();
        }
        if case == "atualizado" {
            // O que está na branch do projeto parte do primeiro commit publicado, e não do último.
            gh.respond("api repos/acme/app/git/commits --method POST --input - --jq .sha", &api_commit(&published, "outra\n"));
            let updated = mgr.publish_task(task.id, false).await.unwrap();
            assert_ne!(updated.pull.unwrap().commit, published);
        } else {
            published = mgr.get_task(task.id).unwrap().pull.unwrap().commit;
        }

        // Alguém commita na branch do PR, o projeto vai para ela e a worktree também.
        {
            let repo = git2::Repository::open(&dir).unwrap();
            repo.branch("teste", &repo.find_commit(git2::Oid::from_str(&published).unwrap()).unwrap(), false).unwrap();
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
async fn publicar_recusa_sem_worktree_sem_mudanca_e_fora_do_github() {
    let gh = FakeGh::new();
    let mgr = manager(&gh);
    let (dir, _) = repo();
    // Sem worktree.
    let mut plain = spec(&dir);
    plain.isolated = false;
    let task = wait_idle(&mgr, mgr.submit(plain).unwrap().id).await;
    assert!(matches!(mgr.publish_task(task.id, false).await, Err(ManagerError::Invalid(_))));
    assert!(matches!(mgr.refresh_task_pull(task.id).await, Err(ManagerError::Invalid(_))));

    // Remote fora do GitHub.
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
    assert!(matches!(&refused, ManagerError::Invalid(message) if message.contains("github.com")), "{refused}");
    assert!(gh.calls().is_empty(), "nada foi ao gh");
    // A recusa soltou a worktree.
    assert!(mgr.discard_worktree(task.id).await.is_ok());
}

#[tokio::test]
async fn encontra_pr_da_worktree_bloqueia_duplicata_e_vincula_sem_publicar() {
    let gh = FakeGh::new();
    let mgr = manager(&gh);
    let (dir, _) = repo();
    let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
    let branch = &task.worktree.as_ref().unwrap().branch;
    let generated = av_core::task_pull::branch_name(&task);
    let pr = remote(162, branch, &"a".repeat(40));
    gh.respond(&list(branch), &format!("[{pr}]"));
    gh.respond(&list(&generated), "[]");
    assert_eq!(mgr.find_task_pulls(task.id).await.unwrap()[0].number, 162);
    assert!(matches!(mgr.publish_task(task.id, false).await, Err(ManagerError::Conflict(_))));
    assert!(mgr.link_task_pull(task.id, "outro/app#162").await.is_err());
    let mut fork = pr.clone();
    fork["head"]["repo"]["full_name"] = "fork/app".into();
    gh.respond("api repos/acme/app/pulls/162", &fork.to_string());
    assert!(mgr.link_task_pull(task.id, "#162").await.is_err());
    assert!(mgr.get_task(task.id).unwrap().pull.is_none());

    gh.respond("api repos/acme/app/pulls/163", &remote(163, &generated, &"b".repeat(40)).to_string());
    mgr.link_task_pull(task.id, "163").await.unwrap();
    gh.respond("pr view 163 --repo acme/app --json state,statusCheckRollup", r#"{"state":"CLOSED","statusCheckRollup":[]}"#);
    mgr.refresh_task_pull(task.id).await.unwrap();
    gh.respond("api repos/acme/app/pulls/162", &pr.to_string());
    let saved = mgr.link_task_pull(task.id, "https://github.com/acme/app/pull/162").await.unwrap();
    assert_eq!(saved.pull.unwrap().number, 162);
    assert!(matches!(mgr.publish_task(task.id, false).await, Err(ManagerError::Conflict(message)) if message.contains("integre")));
    assert_eq!(mgr.tasks_with_open_pull().unwrap(), vec![task.id]);
    assert!(!gh.calls().iter().any(|c| c.contains("POST") || c.contains("PATCH") || c.starts_with("pr create")));
}

#[tokio::test]
async fn atualiza_pr_vinculado_com_commit_local_sem_abrir_outro() {
    let gh = FakeGh::new();
    let mgr = manager(&gh);
    let (dir, base) = repo();
    let task = wait_idle(&mgr, mgr.submit(spec(&dir)).unwrap().id).await;
    let branch = &task.worktree.as_ref().unwrap().branch;
    let pr = remote(162, branch, &base);
    gh.respond("api repos/acme/app/pulls/162", &pr.to_string());
    let linked = mgr.link_task_pull(task.id, "#162").await.unwrap();
    assert!(linked.pull.unwrap().linked);
    answer_publish(&gh, &base, branch, &"c".repeat(40));
    gh.fail("api repos/acme/app/git/refs --method POST --input - --jq .ref", "Reference already exists");
    gh.respond(&format!("api repos/acme/app/git/ref/heads/{branch} --jq .object.sha"), &base);
    gh.respond(&format!("api repos/acme/app/git/refs/heads/{branch} --method PATCH --input - --jq .ref"), &format!("refs/heads/{branch}"));
    let updated = mgr.publish_task(task.id, false).await.unwrap().pull.unwrap();
    assert_eq!(updated.number, 162);
    assert!(!updated.linked);
    assert!(!gh.calls().iter().any(|call| call.starts_with("pr create")));
}
