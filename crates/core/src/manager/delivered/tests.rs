//! Repositórios em pastas temporárias e um provedor falso: nada daqui toca a pasta de dados nem a rede.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use git2::{Repository, Signature};
use serde_json::{Value, json};

use super::*;
use crate::integrations::{IntegrationError, ProviderId};
use crate::model::EventKind;
use crate::providers::{ProviderHost, ProviderInfo, Reply};
use crate::store::Store;

fn pull(number: u32, head: Option<bool>) -> Merged {
    Merged { pull: MergedPull { number, url: String::new() }, head, tells: true }
}

#[test]
fn so_encerra_com_o_ultimo_commit_num_mesclado_e_nada_fora() {
    let whole = [pull(1, Some(false)), pull(2, Some(true))];
    assert_eq!(decide(true, 0, 0, &whole), Verdict::Close(whole[1].pull.clone()));
    assert_eq!(decide(false, 0, 0, &whole), Verdict::Keep, "sem commit, nada foi entregue");
    assert_eq!(decide(true, 0, 1, &whole), Verdict::Left { pull: whole[1].pull.clone(), commits: 0, files: 1 });
    assert_eq!(decide(true, 2, 0, &whole), Verdict::Left { pull: whole[1].pull.clone(), commits: 2, files: 0 });
    assert_eq!(decide(true, 2, 1, &[pull(1, Some(false)), pull(3, Some(false))]), Verdict::Left { pull: pull(3, None).pull, commits: 2, files: 1 });
    assert_eq!(decide(true, 2, 1, &[]), Verdict::Keep);
}

#[test]
fn o_que_nao_da_para_saber_nao_encerra_nem_vira_aviso() {
    assert_eq!(decide(true, 2, 0, &[pull(1, Some(false)), pull(2, None)]), Verdict::Keep);
    assert_eq!(decide(true, 0, 0, &[pull(2, None)]), Verdict::Keep);
    assert_eq!(decide(true, 2, 0, &[Merged { tells: false, ..pull(1, Some(false)) }]), Verdict::Keep);
}

#[derive(Default)]
struct Net {
    answers: HashMap<String, Value>,
    calls: Vec<String>,
    /// Roda no meio da próxima consulta.
    during: Option<Box<dyn FnOnce() + Send>>,
}

/// O provedor: `pulls/view 7` e `pulls/find av/x merged`. Uma busca sem resposta é vazia; um pull request sem resposta falha.
#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Net>>);

impl ProviderHost for Fake {
    fn providers(&self) -> Arc<Vec<ProviderInfo>> {
        let info = json!({ "id": "github", "plugin": "github", "label": "GitHub", "capabilities": ["pulls", "links"], "enabled": true });
        Arc::new(vec![serde_json::from_value(info).unwrap()])
    }
    fn serves(&self, _: &ProviderId, _: Option<Uuid>) -> bool {
        true
    }
    fn call<'a>(&'a self, _: &'a ProviderId, method: &'a str, params: Value) -> Reply<'a> {
        let key = match method {
            "pulls/find" => format!("{method} {} {}", params["branch"].as_str().unwrap(), params["state"].as_str().unwrap()),
            _ => format!("{method} {}", params["number"]),
        };
        let mut net = self.0.lock().unwrap();
        net.calls.push(key.clone());
        let empty = (method == "pulls/find").then(|| json!({ "pulls": [] }));
        let answer = net.answers.get(&key).cloned().or(empty);
        let during = net.during.take();
        drop(net);
        if let Some(change) = during {
            change();
        }
        Box::pin(async move { answer.ok_or_else(|| IntegrationError::Service("sem rede".into())) })
    }
    fn put_file(&self, _: &ProviderId, _: Vec<u8>) -> String {
        String::new()
    }
    fn take_file(&self, _: &ProviderId, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn warn(&self, _: &ProviderId, _: &str) {}
    fn git_helper(&self, _: &str) -> Option<String> {
        None
    }
}

fn commit(path: &Path, file: &str, text: &str) -> String {
    let repo = Repository::open(path).unwrap();
    std::fs::create_dir_all(path.join(file).parent().unwrap()).unwrap();
    std::fs::write(path.join(file), text).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(file)).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = Signature::now("Teste", "teste@example.com").unwrap();
    let parents: Vec<_> = repo.head().ok().map(|head| head.peel_to_commit().unwrap()).into_iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, file, &tree, &parents.iter().collect::<Vec<_>>()).unwrap().to_string()
}

fn view(number: u32, state: &str, branch: &str, commit: &str) -> Value {
    json!({ "number": number, "title": "PR", "state": state, "branch": branch, "commit": commit, "same_repo": true })
}

fn link(number: u32, origin: &str, state: Option<&str>) -> Value {
    json!({ "kind": "pull", "provider": "github", "host": "github.com", "owner": "acme", "repo": "app", "number": number, "origin": origin, "state": state })
}

struct World {
    dir: tempfile::TempDir,
    mgr: Manager,
    net: Fake,
    busy: Arc<std::sync::atomic::AtomicBool>,
    id: Uuid,
}

impl World {
    /// Uma tarefa em revisão com a worktree aberta, num projeto com `.env`, `*.log` e `build/` ignorados.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("app");
        std::fs::create_dir(&project).unwrap();
        let repo = Repository::init(&project).unwrap();
        repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        repo.remote("origin", "git@github.com:acme/app.git").unwrap();
        commit(&project, ".gitignore", ".env\n*.log\n*.tsbuildinfo\nbuild/\n");
        let worktrees = dir.path().join("worktrees");
        let mgr = Manager::build(Store::in_memory().unwrap(), HashMap::new(), worktrees.clone(), Default::default()).unwrap();
        let (net, busy) = (Fake::default(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
        mgr.providers().set_host(Arc::new(net.clone()));
        let seen = busy.clone();
        mgr.set_folder_watch(move |_| seen.load(std::sync::atomic::Ordering::SeqCst));
        let id = Uuid::new_v4();
        let wt = crate::git::create_worktree(&project, &worktrees.join("av-teste"), "teste").unwrap();
        let world = Self { dir, mgr, net, busy, id };
        world.save(id, |task| task.worktree = Some(wt));
        world
    }

    fn save(&self, id: Uuid, change: impl FnOnce(&mut Task)) {
        let at = chrono::Utc::now();
        let mut task: Task = serde_json::from_value(json!({
            "id": id, "agent": "claude_code", "prompt": "p", "cwd": self.dir.path().join("app"), "status": "review", "created_at": at, "started_at": at,
            "finished_at": at, "exit_code": 0, "session_id": null, "cost_usd": null, "summary": "pronto", "retry_of": null,
        })).unwrap();
        change(&mut task);
        self.mgr.inner.store.save_task(&task).unwrap();
    }

    fn change(&self, change: impl FnOnce(&mut Task)) {
        let mut task = self.task();
        change(&mut task);
        self.mgr.inner.store.save_task(&task).unwrap();
    }

    fn task(&self) -> Task {
        self.mgr.get_task(self.id).unwrap()
    }

    fn wt(&self) -> PathBuf {
        self.task().worktree.unwrap().path.into()
    }

    fn branch(&self) -> String {
        self.task().worktree.unwrap().branch
    }

    fn commit(&self, file: &str) -> String {
        commit(&self.wt(), file, file)
    }

    /// Os pull requests que a tarefa criou: o número, o estado de agora e o commit.
    fn created(&self, pulls: &[(u32, &str, &str)]) {
        for (number, state, commit) in pulls {
            self.answer(&format!("pulls/view {number}"), json!({ "pull": view(*number, state, "de-fora", commit) }));
        }
        self.change(|task| task.links = pulls.iter().map(|(number, ..)| serde_json::from_value(link(*number, "created", None)).unwrap()).collect());
    }

    fn answer(&self, key: &str, value: Value) {
        self.net.0.lock().unwrap().answers.insert(key.into(), value);
    }

    fn calls(&self) -> usize {
        self.net.0.lock().unwrap().calls.len()
    }

    /// Uma passada. Diz se encerrou.
    async fn once(&self) -> bool {
        self.mgr.close_delivered().await.unwrap() == 1
    }

    /// Passa, deixa vencer o prazo do que ficou entregue e passa de novo. Diz se encerrou.
    async fn pass(&self) -> bool {
        if self.once().await {
            return true;
        }
        self.age(25);
        self.once().await
    }

    /// Faz `hours` horas que a worktree foi achada entregue.
    fn age(&self, hours: i64) {
        self.change(|task| {
            if let Some(delivery) = task.worktree.as_mut().and_then(|wt| wt.delivery.as_mut()).filter(|d| d.is_delivered()) {
                delivery.at = Utc::now() - chrono::Duration::hours(hours);
            }
        });
    }

    fn delivery(&self) -> Option<WorktreeDelivery> {
        self.task().worktree.unwrap().delivery
    }

    fn left(&self) -> Option<(u32, usize, usize)> {
        self.delivery().map(|found| (found.pull.number, found.commits, found.files))
    }

    /// Uma tarefa entregue por um pull request, já gravada assim há `hours` horas.
    async fn delivered(hours: i64) -> (Self, String) {
        let w = Self::new();
        let head = w.commit("a");
        w.created(&[(1, "merged", &head)]);
        assert!(!w.once().await);
        assert_eq!(w.left(), Some((1, 0, 0)));
        w.age(hours);
        (w, head)
    }

    /// O prazo recomeçou agora.
    fn restarted(&self, why: &str) {
        let delivery = self.delivery().expect(why);
        assert!(delivery.is_delivered() && Utc::now() - delivery.at < chrono::Duration::hours(1), "{why}");
    }

    /// Não encerrou, e a pasta e a branch continuam.
    async fn stays(&self, why: &str) {
        assert!(!self.pass().await, "{why}");
        let task = self.task();
        assert!(task.has_open_worktree() && self.wt().is_dir(), "{why}");
        assert!(Repository::open(self.dir.path().join("app")).unwrap().find_branch(&self.branch(), git2::BranchType::Local).is_ok(), "{why}");
    }
}

#[tokio::test]
async fn tres_mesclados_e_nada_novo_encerram_e_a_conversa_diz_por_qual() {
    let w = World::new();
    let commits = [w.commit("a"), w.commit("b"), w.commit("c")];
    w.created(&[(1, "merged", &commits[0]), (2, "merged", &commits[1]), (3, "merged", &commits[2])]);
    let (path, branch) = (w.wt(), w.branch());
    assert!(w.pass().await);
    let task = w.task();
    let wt = task.worktree.unwrap();
    assert_eq!((task.status, wt.state, wt.commit.as_deref(), wt.start_unknown), (TaskStatus::Completed, WorktreeState::Merged, Some(commits[2].as_str()), false));
    assert!(!path.exists() && Repository::open(w.dir.path().join("app")).unwrap().find_branch(&branch, git2::BranchType::Local).is_err());
    let pull = MergedPull { number: 3, url: "https://github.com/acme/app/pull/3".into() };
    let last = w.mgr.events(w.id, None).unwrap().pop().unwrap().kind;
    assert_eq!(last, EventKind::WorktreeClosed { state: WorktreeState::Merged, commit: None, pull: Some(pull) });
    assert_eq!(w.mgr.task_review(w.id).await.unwrap().files.len(), 3, "o diff continua");
}

#[test]
fn o_evento_de_antes_do_pull_request_continua_lendo() {
    let old: EventKind = serde_json::from_value(json!({ "type": "worktree_closed", "state": "merged", "commit": "abc" })).unwrap();
    assert_eq!(old, EventKind::WorktreeClosed { state: WorktreeState::Merged, commit: Some("abc".into()), pull: None });
}

#[tokio::test]
async fn um_aberto_segura_mesmo_com_o_ultimo_commit_mesclado() {
    let w = World::new();
    let head = w.commit("a");
    w.created(&[(1, "merged", &head), (2, "merged", &head), (3, "open", &"b".repeat(40))]);
    w.stays("há um aberto").await;
    assert_eq!(w.left(), None);
}

#[tokio::test]
async fn mesclado_e_fechado_dependem_de_por_onde_o_ultimo_commit_entrou() {
    let w = World::new();
    let (first, last) = (w.commit("a"), w.commit("b"));
    w.created(&[(1, "merged", &last), (2, "closed", &first)]);
    assert!(w.pass().await);

    let w = World::new();
    let (first, last) = (w.commit("a"), w.commit("b"));
    w.created(&[(1, "merged", &first), (2, "closed", &last)]);
    w.stays("o último commit estava no fechado").await;
    assert_eq!(w.left(), Some((1, 1, 0)));
}

#[tokio::test]
async fn o_que_veio_depois_do_mesclado_fica_dito_ate_o_proximo_turno() {
    let w = World::new();
    let first = w.commit("a");
    w.created(&[(1, "merged", &first)]);
    w.commit("b");
    let head = w.commit("c");
    std::fs::write(w.wt().join("solto"), "x").unwrap();
    w.stays("há commit e arquivo novos").await;
    assert_eq!(w.left(), Some((1, 2, 1)));
    assert_eq!(w.delivery().unwrap().head, head);

    let mut task = w.task();
    task.status = TaskStatus::Running;
    task.turns += 1;
    w.mgr.inner.store.start_turn(&mut task, &Default::default()).unwrap();
    assert_eq!(w.left(), None);
    w.change(|task| task.status = TaskStatus::Review);
    w.stays("nada mudou").await;
    assert_eq!(w.left(), Some((1, 2, 1)), "a passada seguinte refaz");

    w.mgr.set_close_when_merged(false).unwrap();
    assert_eq!(w.left(), None, "desligada, ninguém o atualizaria");
}

#[tokio::test]
async fn com_squash_vale_o_commit_do_pull_request_e_o_head_pode_ser_ancestral() {
    let w = World::new();
    let head = w.commit("a");
    // O pull request ganhou um commit a mais, que existe aqui.
    let ahead = w.commit("b");
    let repo = Repository::open(w.wt()).unwrap();
    repo.reset(&repo.find_object(Oid::from_str(&head).unwrap(), None).unwrap(), git2::ResetType::Hard, None).unwrap();
    w.created(&[(1, "merged", &ahead)]);
    assert!(w.pass().await);
}

#[tokio::test]
async fn commit_do_pull_request_que_nao_esta_aqui_nao_encerra_nem_acusa_sobra() {
    let w = World::new();
    w.commit("a");
    w.created(&[(1, "merged", &"c".repeat(40))]);
    w.stays("não há como comparar").await;
    assert_eq!(w.left(), None);
}

#[tokio::test]
async fn o_so_citado_nao_conta_nem_para_encerrar_nem_para_segurar() {
    let w = World::new();
    let head = w.commit("a");
    for origin in ["cited", "added"] {
        w.change(|task| task.links = vec![serde_json::from_value(link(9, origin, Some("merged"))).unwrap()]);
        w.answer("pulls/view 9", json!({ "pull": view(9, "merged", "x", &head) }));
        w.stays(origin).await;
    }
    let mut hidden = link(9, "created", Some("open"));
    hidden["hidden"] = json!(true);
    w.change(|task| task.links = vec![serde_json::from_value(link(8, "cited", Some("open"))).unwrap(), serde_json::from_value(hidden).unwrap()]);
    w.answer(&format!("pulls/find {} merged", w.branch()), json!({ "pulls": [view(5, "merged", &w.branch(), &head)] }));
    // As conferências de antes não valem para o que mudou.
    w.mgr.inner.delivered.lock().unwrap().0.clear();
    assert!(w.pass().await);
    assert!(!w.net.0.lock().unwrap().calls.iter().any(|call| call.starts_with("pulls/view")), "nenhum deles é consultado");
}

#[tokio::test]
async fn o_pull_request_de_outra_tarefa_e_achado_pela_branch_e_pelo_upstream() {
    let w = World::new();
    let head = w.commit("a");
    let repo = Repository::open(w.wt()).unwrap();
    repo.branch("conserto", &repo.head().unwrap().peel_to_commit().unwrap(), false).unwrap();
    repo.set_head("refs/heads/conserto").unwrap();
    repo.config().unwrap().set_str("branch.conserto.merge", "refs/heads/conserto-publicado").unwrap();
    // Um plugin que não conhece `state` devolve os abertos.
    w.answer("pulls/find conserto merged", json!({ "pulls": [view(4, "open", "conserto", &head)] }));
    w.answer("pulls/find conserto-publicado merged", json!({ "pulls": [view(5, "merged", "conserto-publicado", &head)] }));
    assert!(w.pass().await);
    let calls = w.net.0.lock().unwrap().calls.clone();
    assert_eq!(calls[..3], ["pulls/find av/teste merged".to_owned(), "pulls/find conserto merged".into(), "pulls/find conserto-publicado merged".into()]);
}

#[tokio::test]
async fn um_antigo_com_o_mesmo_nome_de_branch_nao_vira_aviso() {
    let w = World::new();
    let old = Repository::open(w.wt()).unwrap().head().unwrap().target().unwrap().to_string();
    w.commit("a");
    w.answer(&format!("pulls/find {} merged", w.branch()), json!({ "pulls": [view(5, "merged", &w.branch(), &old)] }));
    w.stays("é de outro trabalho").await;
    assert_eq!(w.left(), None);
}

#[tokio::test]
async fn sem_nenhum_commit_a_worktree_nunca_foi_entregue() {
    let w = World::new();
    w.stays("nada a procurar").await;
    assert_eq!(w.calls(), 0);
    let start = Repository::open(w.wt()).unwrap().head().unwrap().target().unwrap().to_string();
    w.created(&[(1, "merged", &start)]);
    w.stays("o mesclado é o ponto de partida").await;
}

#[tokio::test]
async fn consulta_que_falha_deixa_tudo_e_e_repetida_na_passada_seguinte() {
    let w = World::new();
    let head = w.commit("a");
    w.created(&[(1, "merged", &head), (2, "merged", &head)]);
    w.net.0.lock().unwrap().answers.remove("pulls/view 2");
    w.stays("uma das consultas falhou").await;
    w.answer("pulls/view 2", json!({ "pull": view(2, "merged", "x", &head) }));
    assert!(w.pass().await);
}

#[tokio::test]
async fn o_que_muda_entre_a_consulta_e_a_trava_segura() {
    type Change = fn(&Path);
    let changes: [(&str, Change); 3] = [
        ("commit", |path| drop(commit(path, "novo", "x"))),
        ("arquivo", |path| std::fs::write(path.join("solto"), "x").unwrap()),
        ("ignorado", |path| std::fs::write(path.join(".env"), "x").unwrap()),
    ];
    for (why, change) in changes {
        let w = World::new();
        let head = w.commit("a");
        w.created(&[(1, "merged", &head)]);
        let path = w.wt();
        w.net.0.lock().unwrap().during = Some(Box::new(move || change(&path)));
        w.stays(why).await;
        // O mesmo na consulta que encerraria.
        let (w, _) = World::delivered(25).await;
        let path = w.wt();
        w.net.0.lock().unwrap().during = Some(Box::new(move || change(&path)));
        w.stays(why).await;
    }
    let w = World::new();
    let head = w.commit("a");
    w.created(&[(1, "merged", &head)]);
    let busy = w.busy.clone();
    w.net.0.lock().unwrap().during = Some(Box::new(move || busy.store(true, std::sync::atomic::Ordering::SeqCst)));
    w.stays("um serviço subiu no meio").await;
}

#[tokio::test]
async fn entregue_so_encerra_um_dia_depois_e_com_outra_consulta() {
    let (w, head) = World::delivered(0).await;
    let first = w.delivery().unwrap();
    assert_eq!((first.head.as_str(), first.turns), (head.as_str(), w.task().turns));
    w.mgr.inner.delivered.lock().unwrap().0.clear();
    assert!(!w.once().await);
    assert_eq!(w.delivery().unwrap(), first, "conferir de novo não muda o momento");
    w.age(23);
    assert!(!w.once().await && w.wt().is_dir(), "antes do prazo");
    w.age(25);
    let (marked, asked) = (w.delivery(), w.calls());
    let answer = w.net.0.lock().unwrap().answers.remove("pulls/view 1").unwrap();
    assert!(!w.once().await && w.wt().is_dir());
    assert_eq!(w.delivery(), marked, "a consulta que falha não zera nem encerra");
    w.answer("pulls/view 1", answer);
    assert!(w.once().await, "a consulta de há pouco não segura");
    assert!(w.calls() > asked + 1 && w.delivery().is_none());
}

#[tokio::test]
async fn o_que_muda_no_prazo_recomeca_a_contagem() {
    let (w, _) = World::delivered(25).await;
    let mut task = w.task();
    task.status = TaskStatus::Running;
    task.turns += 1;
    w.mgr.inner.store.start_turn(&mut task, &Default::default()).unwrap();
    assert!(w.delivery().is_none(), "um turno zera");
    w.change(|task| task.status = TaskStatus::Review);
    assert!(!w.once().await);
    w.restarted("turno novo");

    let (w, _) = World::delivered(25).await;
    w.change(|task| task.turns += 1);
    assert!(!w.once().await);
    w.restarted("turno que não passou por start_turn");

    let (w, _) = World::delivered(25).await;
    w.change(|task| task.session_id = Some("s".into()));
    w.mgr.begin_terminal_turn(w.id).unwrap().expect("o terminal abre um turno");
    assert!(w.delivery().is_none(), "o turno no terminal também zera");

    let (w, _) = World::delivered(25).await;
    let head = w.commit("b");
    w.answer("pulls/view 1", json!({ "pull": view(1, "merged", "x", &head) }));
    assert!(!w.once().await);
    w.restarted("outro commit");

    let (w, head) = World::delivered(25).await;
    w.answer("pulls/view 1", json!({ "pull": view(1, "open", "x", &head) }));
    assert!(!w.once().await && w.delivery().is_none(), "o veredito virou outro");

    let (w, _) = World::delivered(25).await;
    w.mgr.set_close_when_merged(false).unwrap();
    assert!(w.delivery().is_none());
    w.mgr.set_close_when_merged(true).unwrap();
    assert!(!w.once().await);
    w.restarted("desligada e ligada de novo");

    // Ocupada na hora de desligar, ela perde a marca na passada seguinte.
    let (w, _) = World::delivered(25).await;
    w.mgr.inner.merging.lock().unwrap().insert(w.id);
    w.mgr.set_close_when_merged(false).unwrap();
    w.mgr.inner.merging.lock().unwrap().remove(&w.id);
    assert!(!w.once().await && w.delivery().is_none());
}

#[tokio::test]
async fn arquivo_que_so_existe_na_worktree_segura() {
    let loose = |name: &'static str, project: Option<&'static str>, text: &'static str| async move {
        let w = World::new();
        let head = w.commit("a");
        w.created(&[(1, "merged", &head)]);
        for (root, text) in [(w.wt(), Some(text)), (w.dir.path().join("app"), project)] {
            if let Some(text) = text {
                std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
                std::fs::write(root.join(name), text).unwrap();
            }
        }
        let closed = w.pass().await;
        (closed, if closed { None } else { w.left() })
    };
    let held = (false, Some((1, 0, 1)));
    assert_eq!(loose("novo", None, "x").await, held, "não rastreado");
    assert_eq!(loose("a", None, "mudou").await, held, "modificado");
    assert_eq!(loose(".env", None, "A=1").await, held, "ignorado que só existe aqui");
    assert_eq!(loose(".env", Some("A=1"), "A=2").await, held, "ignorado e editado");
    assert_eq!(loose("local/.env", None, "A=1").await, held, "numa pasta que só tem ignorados");
    assert_eq!(loose(".env", Some("A=1"), "A=1").await, (true, None), "igual ao do projeto");
    for name in ["saida.log", "x.tsbuildinfo", "build/app"] {
        assert_eq!(loose(name, None, "x").await, (true, None), "{name}");
    }
}

#[tokio::test]
async fn arquivo_no_indice_e_o_que_o_git_nao_confere_seguram() {
    let w = World::new();
    let head = w.commit("a");
    w.created(&[(1, "merged", &head)]);
    let repo = Repository::open(w.wt()).unwrap();
    std::fs::write(w.wt().join("novo"), "x").unwrap();
    repo.index().unwrap().add_path(Path::new("novo")).and_then(|()| repo.index()?.write()).unwrap();
    w.stays("no índice").await;
    std::fs::remove_file(w.wt().join("novo")).unwrap();
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    let _ = index.remove_path(Path::new("novo"));
    let mut entry = index.get_path(Path::new("a"), 0).unwrap();
    entry.flags |= 0x8000;
    index.add(&entry).unwrap();
    index.write().unwrap();
    std::fs::write(w.wt().join("a"), "editado").unwrap();
    w.mgr.inner.delivered.lock().unwrap().0.clear();
    w.stays("assume-unchanged editado").await;
    assert_eq!(w.left(), Some((1, 0, 1)));
}

#[tokio::test]
async fn a_branch_da_tarefa_deixada_para_tras_tambem_precisa_estar_entregue() {
    let w = World::new();
    let repo = Repository::open(w.wt()).unwrap();
    let start = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("outra", &start, false).unwrap();
    w.commit("so-na-da-tarefa");
    repo.set_head("refs/heads/outra").unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force().remove_untracked(true))).unwrap();
    let head = w.commit("b");
    w.created(&[(1, "merged", &head)]);
    w.stays("encerrar apagaria a branch da tarefa").await;
    assert_eq!(w.left(), Some((1, 1, 0)));
}

#[tokio::test]
async fn sem_a_pasta_vale_a_ponta_da_branch_e_sem_ela_nada_acontece() {
    let w = World::new();
    let head = w.commit("a");
    w.created(&[(1, "merged", &head)]);
    std::fs::remove_dir_all(w.wt()).unwrap();
    assert!(w.pass().await);
    assert_eq!(w.task().worktree.unwrap().commit.as_deref(), Some(head.as_str()));

    let w = World::new();
    let head = w.commit("a");
    w.created(&[(1, "merged", &head)]);
    std::fs::remove_dir_all(w.wt()).unwrap();
    let repo = Repository::open(w.dir.path().join("app")).unwrap();
    repo.find_reference(&format!("refs/heads/{}", w.branch())).unwrap().delete().unwrap();
    assert!(!w.pass().await && w.task().has_open_worktree());
}

#[tokio::test]
async fn quem_ainda_usa_ou_vai_voltar_a_worktree_segura() {
    use crate::questions::QuestionInput;
    let ready = || {
        let w = World::new();
        let head = w.commit("a");
        w.created(&[(1, "merged", &head)]);
        w
    };
    for status in [TaskStatus::Failed, TaskStatus::Cancelled, TaskStatus::Queued, TaskStatus::Running, TaskStatus::Waiting, TaskStatus::Blocked] {
        let w = ready();
        w.change(|task| task.status = status);
        w.stays(status.as_str()).await;
    }
    let w = ready();
    w.change(|task| task.queue = vec![serde_json::from_value(json!({ "id": Uuid::new_v4(), "text": "mais", "created_at": chrono::Utc::now() })).unwrap()]);
    w.stays("fila").await;
    let w = ready();
    w.change(|task| task.asking = true);
    w.stays("terminou perguntando").await;
    let w = ready();
    w.mgr.create_question(w.id, QuestionInput { text: "Mesclo?".into(), ..Default::default() }).unwrap();
    w.stays("pergunta aberta").await;
    let w = ready();
    w.save(Uuid::new_v4(), |task| (task.status, task.parent_id, task.root_id) = (TaskStatus::Running, Some(w.id), Some(w.id)));
    w.stays("subtarefa").await;
    let w = ready();
    w.save(Uuid::new_v4(), |task| (task.status, task.spec.review_of) = (TaskStatus::Queued, Some(w.id)));
    w.stays("revisor").await;
    let w = ready();
    w.save(Uuid::new_v4(), |task| (task.status, task.spec.cwd) = (TaskStatus::Running, w.wt().display().to_string()));
    w.stays("outra conversa na mesma pasta").await;
    let w = ready();
    w.mgr.inner.running.lock().unwrap().insert(w.id, tokio::sync::oneshot::channel().0);
    w.stays("turno aberto").await;
    let w = ready();
    w.busy.store(true, std::sync::atomic::Ordering::SeqCst);
    w.stays("serviço ou terminal").await;
    w.busy.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(w.pass().await, "solta quando ele para");
}

#[tokio::test]
async fn passo_de_workflow_e_item_de_plano_ficam_com_o_fechamento_deles() {
    let w = World::new();
    let head = w.commit("a");
    w.created(&[(1, "merged", &head)]);
    w.change(|task| drop(task.meta.insert(crate::manager::workflows::META_RUN.into(), "x".into())));
    w.stays("passo").await;
    w.change(|task| task.meta.clear());
    w.mgr.inner.store.write_work(|conn| {
        conn.execute("INSERT INTO work_executions VALUES (?1, ?2)", [w.id.to_string(), Uuid::new_v4().to_string()]).map_err(anyhow::Error::from)?;
        Ok(())
    }).unwrap();
    w.stays("item de plano").await;
    assert_eq!(w.calls(), 0);
}

#[tokio::test]
async fn desligada_ou_sem_worktree_nada_e_consultado() {
    let w = World::new();
    let head = w.commit("a");
    w.created(&[(1, "merged", &head)]);
    assert!(w.mgr.close_when_merged().unwrap().enabled, "nasce ligada");
    w.mgr.set_close_when_merged(false).unwrap();
    w.stays("desligada").await;
    w.mgr.set_close_when_merged(true).unwrap();
    let conversation = Uuid::new_v4();
    w.save(conversation, |task| task.links = vec![serde_json::from_value(link(1, "created", Some("merged"))).unwrap()]);
    w.change(|task| task.worktree = None);
    assert!(!w.pass().await);
    assert_eq!(w.mgr.get_task(conversation).unwrap().status, TaskStatus::Review);
    assert_eq!(w.calls(), 0);
}

#[tokio::test]
async fn a_mesma_resposta_nao_e_pedida_de_novo_e_uma_mudanca_pede() {
    let w = World::new();
    let head = w.commit("a");
    w.created(&[(1, "open", &head)]);
    w.stays("aberto").await;
    let asked = w.calls();
    w.stays("aberto").await;
    assert_eq!(w.calls(), asked);
    // A vigia dos pull requests gravou que ele foi mesclado.
    w.answer("pulls/view 1", json!({ "pull": view(1, "merged", "x", &head) }));
    w.change(|task| task.links[0].state = Some(PublishedState::Merged));
    assert!(w.pass().await);
}

#[tokio::test]
async fn o_publicado_pela_api_nao_encerra_nem_acusa_os_proprios_arquivos() {
    let w = World::new();
    std::fs::write(w.wt().join("feito"), "x").unwrap();
    // O commit da API, trazido por um fetch.
    let start = Repository::open(w.wt()).unwrap().head().unwrap().target().unwrap();
    let published = {
        let repo = Repository::open(w.wt()).unwrap();
        let sig = Signature::now("Teste", "teste@example.com").unwrap();
        let base = repo.find_commit(start).unwrap();
        repo.commit(None, &sig, &sig, "publicado", &base.tree().unwrap(), &[&base]).unwrap().to_string()
    };
    w.answer("pulls/view 7", json!({ "pull": view(7, "merged", "av/x", &published) }));
    w.change(|task| task.pull = serde_json::from_value(json!({
        "url": "u", "number": 7, "provider": "github", "host": "github.com", "owner": "acme", "repo": "app", "branch": "av/x", "commit": published,
        "state": "merged", "published_at": chrono::Utc::now(),
    })).unwrap());
    w.stays("os arquivos dele seguem soltos aqui").await;
    assert_eq!(w.left(), None);
}
