//! O lado da máquina (ADR 0126): o que ela libera, a criação e as ações sem repetição, o corte da revogação e a sincronização, com uma CLI
//! falsa e um banco em arquivo. Uma segunda conexão simula a queda no meio de uma gravação.
#[path = "remote_inbox/commits.rs"]
mod commits;
mod provider;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use av_core::machines::{Central, SecretPlace};
use av_core::manager::{Limits, Manager, Refusal};
use av_core::remote::*;
use av_core::{AgentKind, Autonomy, EventKind, Store, Task, TaskStatus, WorktreeState};
use serde_json::json;
use uuid::Uuid;

/// `espera` segura o turno até `go`, e `escreve` muda um arquivo da pasta. `prompts` guarda uma linha por turno aberto.
const CLI: &str = r#"case " $* " in
  *" --safe-mode "*)
    read -r line
    echo '{"type":"control_response","response":{"subtype":"success","request_id":"models","response":{"models":[{"value":"fake-a","displayName":"Fake A","supportedEffortLevels":["low","high"]},{"value":"fake-b","displayName":"Fake B"}]}}}'
    exit 0 ;;
esac
prompt=$(cat)
printf '%s\n' "$prompt" >> "$ctl/prompts"
echo '{"type":"system","subtype":"init","session_id":"sessao-secreta","model":"fake"}'
case "$prompt" in *espera*) while [ ! -f "$ctl/go" ]; do [ -d "$ctl" ] || exit 0; sleep 0.02; done ;; esac
case "$prompt" in *escreve*) echo linha >> NOTAS.md ;; esac
echo '{"type":"assistant","message":{"model":"fake","content":[{"type":"text","text":"feito"}]}}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"feito"}'"#;

struct Machine {
    dir: tempfile::TempDir,
    mgr: Manager,
    /// O dono das liberações e das tarefas (`Central::owner`).
    central: Uuid,
    project: Uuid,
    /// Os commits do projeto, do primeiro ao último.
    commits: Vec<String>,
}

fn central(id: Uuid) -> Central {
    Central { addr: "a:1".into(), fingerprint: "ab".into(), id, name: "casa".into(), joined_at: chrono::Utc::now(), token: SecretPlace::File, stopped: None }
}

fn commit(dir: &Path, text: &str) -> String {
    let repo = git2::Repository::open(dir).unwrap();
    std::fs::write(dir.join("LEIA.md"), text).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("LEIA.md")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    repo.commit(Some("HEAD"), &sig, &sig, text, &tree, &parent.iter().collect::<Vec<_>>()).unwrap().to_string()
}

impl Machine {
    /// Uma máquina num central, com um projeto git de dois commits liberado com `permissions`.
    fn new(permissions: &[RemotePermission], full: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("projeto");
        std::fs::create_dir(&repo).unwrap();
        let git = git2::Repository::init(&repo).unwrap();
        git.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        git.set_head("refs/heads/main").unwrap();
        git.remote("origin", "git@github.com:acme/app.git").unwrap();
        let commits = vec![commit(&repo, "um\n"), commit(&repo, "dois\n")];
        let ctl = av_fake_cli::sh_path(dir.path());
        let cli = av_fake_cli::sh(&dir.path().join("claude"), &format!("ctl=\"{ctl}\"\n{CLI}"));
        // As outras não existem, mesmo que o computador do teste as tenha.
        let mut bins: HashMap<AgentKind, PathBuf> = AgentKind::ALL.iter().map(|kind| (*kind, PathBuf::from("/nao/existe"))).collect();
        bins.insert(AgentKind::ClaudeCode, cli);
        let store = Store::open(&dir.path().join("av.db")).unwrap();
        let mgr = Manager::with_limits(store, bins, Limits::default()).unwrap();
        let central = central(Uuid::new_v4());
        mgr.set_machine_central(Some(&central)).unwrap();
        let project = mgr.add_project(repo.to_str().unwrap(), Some("app".into())).unwrap().id;
        let machine = Self { dir, mgr, central: central.owner(), project, commits };
        machine.share(permissions, full);
        machine
    }

    fn share(&self, permissions: &[RemotePermission], full: bool) {
        self.mgr.set_machine_grant(ProjectGrant { project_id: self.project, permissions: permissions.to_vec(), full }).unwrap().unwrap();
    }

    fn spec(&self, prompt: &str) -> RemoteSpec {
        serde_json::from_value(json!({ "project_id": self.project, "prompt": prompt, "autonomy": "read_only" })).unwrap()
    }

    async fn create(&self, client_ref: Uuid, spec: RemoteSpec) -> Result<TaskReply, Refusal> {
        self.mgr.inbox_create(self.central, CreateParams { client_ref, spec }).await
    }

    async fn created(&self, spec: RemoteSpec) -> Uuid {
        self.create(Uuid::new_v4(), spec).await.unwrap().task_id
    }

    async fn act(&self, task: Uuid, id: Uuid, action: RemoteAction) -> Result<TaskReply, Refusal> {
        self.mgr.inbox_act(self.central, ActParams { task_id: task, action_id: id, action }).await
    }

    fn sync(&self, cursor: Option<&str>) -> SyncReply {
        self.mgr.inbox_sync(self.central, &SyncParams { cursor: cursor.map(str::to_owned) }).unwrap()
    }

    fn go(&self) {
        std::fs::write(self.dir.path().join("go"), "").unwrap();
    }

    fn hold(&self) {
        std::fs::remove_file(self.dir.path().join("go")).unwrap();
    }

    fn turns(&self) -> usize {
        std::fs::read_to_string(self.dir.path().join("prompts")).unwrap_or_default().lines().count()
    }

    /// As liberações saem quando `when` acontece em `remote_inbox_actions`, no meio da ação.
    fn revoke_on(&self, when: &str) {
        self.sql(&format!("CREATE TRIGGER revoga AFTER {when} ON remote_inbox_actions BEGIN DELETE FROM machine_grants; END;"));
    }

    fn worktree(&self, task: &Task) -> PathBuf {
        PathBuf::from(&task.worktree.as_ref().unwrap().path)
    }

    /// Uma tarefa em revisão, com `NOTAS.md` só na worktree dela.
    async fn review(&self) -> Task {
        let id = self.created(RemoteSpec { isolated: true, autonomy: Autonomy::Full, ..self.spec("escreve") }).await;
        let task = self.settled(id).await;
        assert_eq!(task.status, TaskStatus::Review);
        task
    }

    /// Outra conexão no mesmo banco.
    fn sql(&self, sql: &str) {
        let db = rusqlite::Connection::open(self.dir.path().join("av.db")).unwrap();
        db.busy_timeout(Duration::from_secs(5)).unwrap();
        db.execute_batch(sql).unwrap();
    }

    async fn until(&self, id: Uuid, what: &str, ok: impl Fn(&Task) -> bool) -> Task {
        for _ in 0..1000 {
            let task = self.mgr.get_task(id).unwrap();
            if ok(&task) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("esperava {what}: {:?}", self.mgr.get_task(id).unwrap());
    }

    async fn settled(&self, id: Uuid) -> Task {
        self.until(id, "o fim", |t| t.status.is_settled()).await
    }

    fn messages(&self, id: Uuid, text: &str) -> usize {
        let said = |kind: &EventKind| matches!(kind, EventKind::UserMessage { text: said, .. } if said == text);
        self.mgr.events(id, None).unwrap().iter().filter(|e| said(&e.kind)).count()
    }
}

fn code_of<T: std::fmt::Debug>(result: Result<T, Refusal>) -> &'static str {
    result.unwrap_err().code
}

const ALL: [RemotePermission; 5] = [
    RemotePermission::Talk,
    RemotePermission::Review,
    RemotePermission::Worktree,
    RemotePermission::Publish,
    RemotePermission::Code,
];

fn message(text: &str) -> RemoteAction {
    RemoteAction::Message { text: text.into() }
}

// -------------------------------------------------------------------------------- criação

#[tokio::test(flavor = "multi_thread")]
async fn a_mesma_referencia_cria_uma_tarefa_so_mesmo_com_pedidos_juntos() {
    let m = Machine::new(&[], false);
    m.go();
    let (id, spec) = (Uuid::new_v4(), RemoteSpec { title: Some(" Nome ".into()), ..m.spec("oi") });
    let all = (0..8).map(|_| {
        let (mgr, central, spec) = (m.mgr.clone(), m.central, spec.clone());
        tokio::spawn(async move { mgr.inbox_create(central, CreateParams { client_ref: id, spec }).await.unwrap().task_id })
    });
    let mut ids = Vec::new();
    for one in all.collect::<Vec<_>>() {
        ids.push(one.await.unwrap());
    }
    ids.dedup();
    assert_eq!(ids.len(), 1, "{ids:?}");
    let task = m.settled(ids[0]).await;
    assert_eq!((m.turns(), m.mgr.list_tasks(10, None, &Default::default()).unwrap().len()), (1, 1));
    assert!(task.asked_by_user, "quem pede é o usuário");
    assert_eq!(task.title.as_deref(), Some("Nome"));

    assert_eq!(code_of(m.create(id, m.spec("outro")).await), code::CONFLICT);
    // A mesma referência vinda de outro central é outra coisa, e ele não tem nada liberado.
    let other = m.mgr.inbox_create(Uuid::new_v4(), CreateParams { client_ref: id, spec: spec.clone() }).await;
    assert_eq!(code_of(other), code::DENIED);

    m.mgr.delete_task(ids[0]).unwrap();
    assert_eq!(code_of(m.create(id, spec).await), code::GONE);
    assert_eq!(m.turns(), 1, "a apagada não volta");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_referencia_e_a_tarefa_nascem_juntas_ou_nenhuma() {
    let m = Machine::new(&[], false);
    m.go();
    let (id, spec) = (Uuid::new_v4(), RemoteSpec { isolated: true, ..m.spec("oi") });
    m.sql("CREATE TRIGGER falha BEFORE INSERT ON tasks BEGIN SELECT RAISE(ABORT, 'queda'); END;");
    assert_eq!(code_of(m.create(id, spec.clone()).await), code::INTERNAL);
    let branches = || git2::Repository::open(m.dir.path().join("projeto")).unwrap().branches(Some(git2::BranchType::Local)).unwrap().count();
    assert_eq!((m.mgr.list_tasks(10, None, &Default::default()).unwrap().len(), branches()), (0, 1), "nem tarefa nem worktree");
    m.sql("DROP TRIGGER falha;
           CREATE TRIGGER falha BEFORE INSERT ON remote_inbox BEGIN SELECT RAISE(ABORT, 'queda'); END;");
    assert_eq!(code_of(m.create(id, spec.clone()).await), code::INTERNAL);
    assert_eq!(m.mgr.list_tasks(10, None, &Default::default()).unwrap().len(), 0, "sem a referência, a tarefa também não fica");
    m.sql("DROP TRIGGER falha;");
    m.create(id, spec).await.expect("a mesma referência ainda vale");
}

#[tokio::test(flavor = "multi_thread")]
async fn o_pedido_que_a_maquina_nao_atende_diz_por_que() {
    let m = Machine::new(&[], false);
    m.go();
    let with = |change: &dyn Fn(&mut RemoteSpec)| {
        let mut spec = m.spec("oi");
        change(&mut spec);
        spec
    };
    let cases: Vec<(RemoteSpec, &str, &str)> = vec![
        (with(&|s| s.autonomy = Autonomy::Full), code::DENIED, "--full"),
        (with(&|s| s.project_id = Uuid::new_v4()), code::DENIED, "não libera"),
        (with(&|s| s.prompt = " ".into()), code::INVALID, "vazio"),
        (with(&|s| s.prompt = "\n".repeat(MAX_TEXT / 2)), code::INVALID, "KiB"),
        (with(&|s| s.title = Some("x".repeat(500))), code::INVALID, "nome"),
        (with(&|s| s.agent = Some(AgentKind::Codex)), code::INVALID, "instalado"),
        (with(&|s| s.account = Some("outra".into())), code::INVALID, "conta"),
        (with(&|s| s.model = Some("nenhum".into())), code::INVALID, "modelo nenhum"),
        (with(&|s| (s.model, s.effort) = (Some("fake-a".into()), Some("max".into()))), code::INVALID, "esforço max"),
        (with(&|s| s.preset_id = Some(Uuid::new_v4())), code::INVALID, "preset"),
        (with(&|s| s.base_sha = Some(m.commits[0].clone())), code::INVALID, "worktree"),
        (with(&|s| (s.isolated, s.base_sha) = (true, Some("main".into()))), code::INVALID, "SHA inteiro"),
        (with(&|s| (s.isolated, s.base_sha) = (true, Some("0".repeat(40)))), code::INVALID, "não existe"),
    ];
    for (spec, expected, words) in cases {
        let refusal = m.create(Uuid::new_v4(), spec).await.unwrap_err();
        assert_eq!(refusal.code, expected, "{refusal}");
        assert!(refusal.message.contains(words), "{refusal}");
        assert!(!refusal.message.contains(m.dir.path().to_str().unwrap()), "sem caminho: {refusal}");
    }
    assert_eq!(m.turns(), 0);
    let chosen = m.created(with(&|s| (s.model, s.effort) = (Some("fake-a".into()), Some("high".into())))).await;
    assert_eq!(m.settled(chosen).await.spec.effort.as_deref(), Some("high"));

    let plain = m.dir.path().join("sem-git");
    std::fs::create_dir(&plain).unwrap();
    let plain = m.mgr.add_project(plain.to_str().unwrap(), None).unwrap().id;
    m.mgr.set_machine_grant(ProjectGrant { project_id: plain, permissions: Vec::new(), full: false }).unwrap();
    let refusal = m.create(Uuid::new_v4(), with(&|s| (s.project_id, s.isolated) = (plain, true))).await.unwrap_err();
    assert!(refusal.code == code::INVALID && refusal.message.contains("git"), "{refusal}");
    m.created(with(&|s| s.project_id = plain)).await;

    let catalog = m.mgr.inbox_catalog(m.central).await.unwrap();
    let shared: Vec<(&str, bool)> = catalog.projects.iter().map(|p| (p.name.as_str(), p.git)).collect();
    assert!(shared.contains(&("app", true)) && shared.contains(&("sem-git", false)), "{shared:?}");
    assert_eq!(catalog.agents.iter().map(|a| (a.kind, a.models.len())).collect::<Vec<_>>(), [(AgentKind::ClaudeCode, 2)]);
    assert!(!serde_json::to_string(&catalog).unwrap().contains(m.dir.path().to_str().unwrap()));
    assert_eq!(m.mgr.inbox_catalog(Uuid::new_v4()).await.unwrap(), Catalog::default(), "outro central não vê nada");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_parte_do_commit_pedido_e_a_tarefa_diz_qual() {
    let m = Machine::new(&[RemotePermission::Worktree, RemotePermission::Review], true);
    m.go();
    let old = RemoteSpec { isolated: true, autonomy: Autonomy::Full, base_sha: Some(m.commits[0].clone()), ..m.spec("escreve") };
    let reply = m.create(Uuid::new_v4(), old).await.unwrap();
    assert_eq!(reply.task.unwrap().worktree.unwrap().base, m.commits[0]);
    let head = m.create(Uuid::new_v4(), RemoteSpec { isolated: true, ..m.spec("oi") }).await.unwrap();
    assert_eq!(head.task.unwrap().worktree.unwrap().base, m.commits[1], "sem commit no pedido, o HEAD");

    assert_eq!(m.settled(reply.task_id).await.status, TaskStatus::Review);
    let review = m.mgr.inbox_review(m.central, reply.task_id).await.unwrap();
    assert!(!review.truncated && review.review.files.len() == 1 && review.review.files[0].path == "NOTAS.md");

    // O trabalho volta para a branch aberta, e a mesma ação não mescla de novo.
    let id = Uuid::new_v4();
    let merged = m.act(reply.task_id, id, RemoteAction::Merge).await.unwrap().task.unwrap();
    assert_eq!(merged.worktree.unwrap().state, WorktreeState::Merged);
    assert!(m.dir.path().join("projeto/NOTAS.md").is_file() && m.dir.path().join("projeto/LEIA.md").is_file());
    m.act(reply.task_id, id, RemoteAction::Merge).await.expect("repetida");
    // Uma queda entre o merge e o registro: a repetição reconhece a worktree mesclada.
    m.sql("UPDATE remote_inbox_actions SET done = 0;");
    m.act(reply.task_id, id, RemoteAction::Merge).await.expect("reconhecida");
    assert_eq!(code_of(m.act(reply.task_id, Uuid::new_v4(), RemoteAction::Merge).await), code::INVALID);
}

// ------------------------------------------------------------------------------ liberação

#[tokio::test(flavor = "multi_thread")]
async fn so_o_que_este_central_pediu_e_o_projeto_libera() {
    let m = Machine::new(&[], false);
    m.go();
    let task = m.created(m.spec("oi")).await;
    m.settled(task).await;
    let local: av_core::TaskSpec = serde_json::from_value(json!({ "agent": "claude_code", "prompt": "local", "cwd": m.dir.path().join("projeto"), "autonomy": "full" })).unwrap();
    let local = m.mgr.submit(local).unwrap().id;
    m.settled(local).await;

    let events = |central, task_id| m.mgr.inbox_events(central, &EventsParams { task_id, after: 0 });
    assert!(!events(m.central, task).unwrap().events.is_empty());
    assert_eq!(code_of(events(m.central, local)), code::NOT_FOUND, "a tarefa da máquina");
    assert_eq!(code_of(events(Uuid::new_v4(), task)), code::NOT_FOUND, "a de outro central");
    assert_eq!(m.sync(None).tasks.iter().map(|t| t.task_id).collect::<Vec<_>>(), [task]);
    assert_eq!(code_of(m.act(local, Uuid::new_v4(), RemoteAction::Cancel).await), code::NOT_FOUND);

    for action in [message("x"), RemoteAction::Merge, RemoteAction::Discard, RemoteAction::Publish { rebuild: false, title: None, body: None }] {
        assert_eq!(code_of(m.act(task, Uuid::new_v4(), action.clone()).await), code::DENIED, "{action:?}");
    }
    assert_eq!(code_of(m.mgr.inbox_review(m.central, task).await), code::DENIED);
    m.act(task, Uuid::new_v4(), RemoteAction::Cancel).await.expect("cancelar vem com a liberação, e a que acabou não é erro");

    assert!(m.mgr.remove_machine_grant(m.project).unwrap());
    assert_eq!(code_of(events(m.central, task)), code::DENIED);
    assert_eq!(code_of(m.act(task, Uuid::new_v4(), RemoteAction::Delete).await), code::DENIED);
    assert_eq!(code_of(m.create(Uuid::new_v4(), m.spec("oi")).await), code::DENIED);
    assert!(m.mgr.inbox_shared(m.central, [task]).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn sem_a_liberacao_o_turno_em_andamento_termina_e_nenhum_novo_comeca() {
    let m = Machine::new(&ALL, true);
    let task = m.created(RemoteSpec { autonomy: Autonomy::Full, ..m.spec("espera") }).await;
    m.until(task, "a sessão", |t| t.session_id.is_some()).await;
    let queued = m.act(task, Uuid::new_v4(), message("da fila")).await.unwrap().task.unwrap();
    assert_eq!(queued.queue.len(), 1, "no meio do turno, espera a vez");

    // Ainda liberado, mas só em leitura: o turno que roda em full termina, e a fila não sai.
    m.share(&ALL, false);
    m.go();
    assert_eq!(m.settled(task).await.status, TaskStatus::Completed);
    let notice = |id| m.mgr.events(id, None).unwrap().iter().any(|e| matches!(&e.kind, EventKind::Notice { text } if text.contains("acesso total")));
    for _ in 0..500 {
        if notice(task) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(notice(task), "a conversa diz por que a mensagem ficou");
    assert_eq!((m.turns(), m.mgr.get_task(task).unwrap().queue.len()), (1, 1));
    // Nem pelo usuário da máquina: a tarefa é do central.
    assert!(m.mgr.send_message(task, "daqui".into()).unwrap_err().to_string().contains("acesso total"));
    assert!(m.act(task, Uuid::new_v4(), message("outra")).await.unwrap_err().message.contains("acesso total"));
    // Um reenvio feito aqui é da máquina.
    let local = m.mgr.retry(task).unwrap().id;
    m.settled(local).await;
    assert_eq!(m.turns(), 2);

    m.share(&ALL, true);
    m.act(task, Uuid::new_v4(), message("de novo")).await.unwrap();
    m.until(task, "os turnos", |t| t.status.is_settled() && t.queue.is_empty()).await;
    assert_eq!((m.turns(), m.messages(task, "de novo"), m.messages(task, "da fila")), (4, 1, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tarefa_que_esperava_a_vez_nao_comeca_depois_da_revogacao() {
    let m = Machine::new(&[], false);
    m.go();
    m.mgr.set_project_paused(m.project, true).unwrap();
    let task = m.created(m.spec("oi")).await;
    m.until(task, "a espera", |t| t.waiting.is_some()).await;
    m.mgr.remove_machine_grant(m.project).unwrap();
    m.mgr.set_project_paused(m.project, false).unwrap();
    let ended = m.settled(task).await;
    assert_eq!((ended.status, m.turns()), (TaskStatus::Failed, 0));
    assert!(ended.summary.unwrap().contains("não está mais liberado"));
}

#[tokio::test(flavor = "multi_thread")]
async fn o_que_a_tarefa_delega_segue_a_mesma_liberacao() {
    let m = Machine::new(&[], true);
    m.mgr.enable_orchestration("http://127.0.0.1:1/mcp");
    let root = m.created(RemoteSpec { autonomy: Autonomy::Full, ..m.spec("espera") }).await;
    m.until(root, "a sessão", |t| t.session_id.is_some()).await;
    let delegate = |autonomy| {
        let request = av_core::Delegation {
            preset: None, agent: Some(AgentKind::ClaudeCode), prompt: "filha".into(), role: None, model: None, effort: None,
            autonomy: Some(autonomy), isolated: Some(false), work_item: None, review: None,
        };
        m.mgr.delegate(root, request)
    };
    let child = delegate(Autonomy::Full).unwrap().id;
    assert_eq!(code_of(m.mgr.inbox_events(m.central, &EventsParams { task_id: child, after: 0 })), code::NOT_FOUND, "não aparece no central");
    m.settled(child).await;
    m.share(&[], false);
    assert!(delegate(Autonomy::Full).unwrap_err().to_string().contains("acesso total"));
    let child = delegate(Autonomy::ReadOnly).unwrap().id;
    m.settled(child).await;
    m.mgr.remove_machine_grant(m.project).unwrap();
    assert!(delegate(Autonomy::ReadOnly).unwrap_err().to_string().contains("não está mais liberado"));
    m.go();
}

#[tokio::test(flavor = "multi_thread")]
async fn sair_do_central_ou_entrar_em_outro_apaga_as_liberacoes() {
    let mut m = Machine::new(&[], false);
    let mgr = m.mgr.clone();
    let grants = || mgr.machine_grants().unwrap();
    assert_eq!(grants().1.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["app"]);
    let first = grants().0.unwrap();
    m.mgr.set_machine_central(Some(&Central { name: "outro nome".into(), ..first.clone() })).unwrap();
    assert_eq!(grants().1.len(), 1, "o mesmo central");
    m.mgr.set_machine_central(Some(&central(Uuid::new_v4()))).unwrap();
    assert!(grants().1.is_empty());

    m.mgr.set_machine_central(Some(&first)).unwrap();
    m.share(&[], false);
    let epoch = m.mgr.grants_epoch();
    m.mgr.remove_project(m.project).unwrap();
    assert!(m.mgr.inbox_catalog(m.central).await.unwrap().projects.is_empty() && m.mgr.grants_epoch() > epoch, "o projeto que saiu da lista");
    m.project = m.mgr.add_project(m.dir.path().join("projeto").to_str().unwrap(), None).unwrap().id;
    m.share(&[], false);
    m.mgr.set_machine_central(None).unwrap();
    assert!(grants().0.is_none() && grants().1.is_empty());
    let grant = ProjectGrant { project_id: m.project, permissions: Vec::new(), full: true };
    assert!(m.mgr.set_machine_grant(grant).unwrap().is_none(), "sem central não há para quem liberar");
}

#[tokio::test(flavor = "multi_thread")]
async fn o_mesmo_id_com_outro_certificado_e_outro_central() {
    let m = Machine::new(&ALL, false);
    m.go();
    let task = m.created(m.spec("oi")).await;
    m.settled(task).await;
    let before = m.mgr.machine_central().unwrap().unwrap();
    let other = Central { fingerprint: "cd".into(), ..before.clone() };
    assert_ne!(other.owner(), m.central);
    assert_eq!(Central { addr: "b:2".into(), fingerprint: "AB".into(), ..before.clone() }.owner(), m.central, "só o id e a impressão contam");
    for leave in [true, false] {
        if leave {
            m.mgr.set_machine_central(None).unwrap();
        }
        m.mgr.set_machine_central(Some(&other)).unwrap();
        assert!(m.mgr.machine_grants().unwrap().1.is_empty());
        m.share(&ALL, false);
        let page = m.mgr.inbox_sync(other.owner(), &SyncParams::default()).unwrap();
        assert!(page.tasks.is_empty() && page.withheld.is_empty(), "nem que ela existe");
        let delete = ActParams { task_id: task, action_id: Uuid::new_v4(), action: RemoteAction::Delete };
        assert_eq!(code_of(m.mgr.inbox_act(other.owner(), delete).await), code::NOT_FOUND);
        assert!(m.mgr.send_message(task, "x".into()).is_err(), "e ela não roda com a liberação dele");

        // De volta ao mesmo central: a tarefa continua dele, e a liberação não.
        m.mgr.set_machine_central(Some(&before)).unwrap();
        assert!(m.mgr.machine_grants().unwrap().1.is_empty());
        assert_eq!(m.sync(None).withheld, [task]);
        m.share(&ALL, false);
        assert_eq!(m.sync(None).tasks[0].task_id, task);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sem_a_conversa_a_mensagem_do_central_fica_na_fila_e_a_daqui_sai() {
    let m = Machine::new(&ALL, false);
    let task = m.created(m.spec("espera")).await;
    m.until(task, "a sessão", |t| t.session_id.is_some()).await;
    m.act(task, Uuid::new_v4(), message("do central")).await.unwrap();
    m.mgr.queue_message(task, "daqui".into(), Vec::new()).unwrap();
    m.share(&[RemotePermission::Review], false);
    let held = m.mgr.get_task(task).unwrap().queue[0].id;
    assert!(m.mgr.send_queued_now(task, held).unwrap_err().to_string().contains("mensagens do central"));
    m.go();
    let told = |t: &Task| {
        let why = |e: &av_core::TaskEvent| matches!(&e.kind, EventKind::Notice { text } if text.contains("mensagens do central"));
        // Um aviso no fim de cada turno: depois do segundo, mais nada mexe na fila.
        t.status.is_settled() && t.turns == 2 && m.mgr.events(task, None).unwrap().iter().filter(|e| why(e)).count() == 2
    };
    let now = m.until(task, "o turno da mensagem daqui e o motivo", told).await;
    assert_eq!((m.messages(task, "daqui"), m.messages(task, "do central"), m.turns()), (1, 0, 2));
    assert_eq!(now.queue.iter().map(|q| q.id).collect::<Vec<_>>(), [held], "retida, e não perdida");
    assert!(m.mgr.send_queued_now(task, held).is_err(), "nem parada");

    m.share(&ALL, false);
    m.until(task, "a retida", |t| t.status.is_settled() && t.queue.is_empty()).await;
    assert_eq!(m.messages(task, "do central"), 1);

    // A que já abriu o turno e só esperava a vez também não chega ao agent.
    m.mgr.set_project_paused(m.project, true).unwrap();
    m.act(task, Uuid::new_v4(), message("esperando")).await.unwrap();
    m.until(task, "a espera", |t| t.waiting.is_some()).await;
    m.share(&[], false);
    m.mgr.set_project_paused(m.project, false).unwrap();
    let ended = m.settled(task).await;
    assert_eq!((ended.status, m.turns()), (TaskStatus::Failed, 3));
    assert!(ended.summary.unwrap().contains("mensagens do central"));
    assert_eq!((ended.queue.len(), m.messages(task, "esperando")), (1, 0), "voltou para a fila");
    m.share(&ALL, false);
    let ended = m.until(task, "a que voltou", |t| t.status.is_settled() && t.queue.is_empty()).await;
    assert_eq!((ended.status, m.turns(), m.messages(task, "esperando")), (TaskStatus::Completed, 4, 1));
}

/// As mensagens do central na conversa, na ordem, sem o pedido.
fn said(m: &Machine, task: Uuid) -> Vec<String> {
    let text = |e: av_core::TaskEvent| match e.kind {
        EventKind::UserMessage { text, .. } => Some(text),
        _ => None,
    };
    m.mgr.events(task, None).unwrap().into_iter().filter_map(text).skip(1).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conversa_que_volta_solta_as_retidas_na_ordem_e_uma_vez() {
    let m = Machine::new(&ALL, false);
    let task = m.created(m.spec("espera")).await;
    m.until(task, "a sessão", |t| t.session_id.is_some()).await;
    for text in ["um", "dois", "tres"] {
        m.act(task, Uuid::new_v4(), message(text)).await.unwrap();
    }
    m.share(&[], false);
    m.go();
    assert_eq!(m.settled(task).await.queue.len(), 3);
    // Sem esperar: a troca também pega um turno que ainda ia abrir.
    for n in 0..20 {
        m.share(&ALL, false);
        if n % 2 == 0 {
            m.share(&[], false);
        } else {
            m.mgr.remove_machine_grant(m.project).unwrap();
        }
    }
    m.share(&ALL, false);
    m.until(task, "a fila", |t| t.status.is_settled() && t.queue.is_empty()).await;
    m.share(&ALL, false);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!((said(&m, task), m.turns()), (["um", "dois", "tres"].map(str::to_owned).to_vec(), 4));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mensagem_nova_do_central_nao_passa_na_frente_das_que_esperam() {
    let m = Machine::new(&ALL, false);
    let task = m.created(m.spec("espera")).await;
    m.until(task, "a sessão", |t| t.session_id.is_some()).await;
    m.act(task, Uuid::new_v4(), message("antiga")).await.unwrap();
    let question = av_core::questions::QuestionInput { text: "Qual?".into(), ..Default::default() };
    let number = m.mgr.create_question(task, question).unwrap().0.number;
    // Cancelado o turno, a fila fica à espera de alguém falar.
    m.act(task, Uuid::new_v4(), RemoteAction::Cancel).await.unwrap();
    assert_eq!(m.settled(task).await.queue.len(), 1);
    m.go();
    let id = Uuid::new_v4();
    m.act(task, id, message("nova")).await.unwrap();
    m.act(task, id, message("nova")).await.unwrap();
    m.until(task, "a fila", |t| t.status.is_settled() && t.queue.is_empty()).await;
    assert_eq!(said(&m, task), ["antiga", "nova"]);

    // A resposta a uma pergunta é uma mensagem como as outras.
    m.hold();
    m.act(task, Uuid::new_v4(), message("espera")).await.unwrap();
    m.until(task, "o turno", |_| m.turns() == 4).await;
    m.act(task, Uuid::new_v4(), message("outra antiga")).await.unwrap();
    m.act(task, Uuid::new_v4(), RemoteAction::Cancel).await.unwrap();
    m.settled(task).await;
    m.go();
    m.act(task, Uuid::new_v4(), RemoteAction::Answer { number, option: None, text: Some("esta".into()) }).await.unwrap();
    m.until(task, "a fila", |t| t.status.is_settled() && t.queue.is_empty()).await;
    assert_eq!(said(&m, task)[3..], ["outra antiga", "Resposta à pergunta #1 (\"Qual?\"): esta"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resposta_retida_que_sai_da_fila_reabre_a_pergunta() {
    let m = Machine::new(&ALL, false);
    let task = m.created(m.spec("espera")).await;
    m.until(task, "a sessão", |t| t.session_id.is_some()).await;
    // Inteira na pergunta, e cortada nela.
    for text in ["secreta".to_owned(), "secreta ".repeat(500)] {
        m.share(&ALL, false);
        let question = av_core::questions::QuestionInput { text: format!("Com {}?", text.len()), ..Default::default() };
        let number = m.mgr.create_question(task, question).unwrap().0.number;
        let answer = |text: &str| RemoteAction::Answer { number, option: None, text: Some(text.into()) };
        m.act(task, Uuid::new_v4(), answer(&text)).await.unwrap();
        m.share(&[], false);
        let item = m.mgr.get_task(task).unwrap().queue[0].id;
        // Uma gravação só: se a pergunta não reabre, a mensagem fica.
        m.sql("CREATE TRIGGER falha BEFORE UPDATE ON tasks WHEN json_extract(NEW.data, '$.questions[#-1].state') = 'open'
               BEGIN SELECT RAISE(ABORT, 'queda'); END;");
        assert!(m.mgr.unqueue_message(task, item).is_err());
        m.sql("DROP TRIGGER falha;");
        assert_eq!(m.mgr.get_task(task).unwrap().queue.len(), 1);
        m.mgr.unqueue_message(task, item).unwrap();
        for share in [false, true] {
            if share {
                m.share(&ALL, false);
            }
            let read = m.mgr.read_questions(task, Some(number)).unwrap();
            assert!(read[0].is_open() && read[0].answer.is_none() && read[0].message.is_none(), "{read:?}");
        }
        m.act(task, Uuid::new_v4(), answer("outra")).await.expect("aberta, ela aceita outra resposta");
        assert_eq!(m.mgr.read_questions(task, Some(number)).unwrap()[0].answer.as_deref(), Some("outra"));
    }
    m.go();
    m.settled(task).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revogacao_no_meio_da_publicacao_nao_publica() {
    let m = Machine::new(&ALL, true);
    m.go();
    let fake = provider::Fake::new();
    m.mgr.providers().set_host(Arc::new(fake.clone()));
    let task = m.review().await;
    for branch in [&task.worktree.as_ref().unwrap().branch, &av_core::task_pull::branch_name(&task)] {
        fake.respond(&format!("pulls/find {branch}"), json!({ "pulls": [] }));
    }
    fake.respond("pulls/publish", json!({ "number": 7, "commit": "a".repeat(40), "url": "https://github.com/acme/app/pull/7" }));
    fake.slow(Duration::from_millis(300));
    let publish = RemoteAction::Publish { rebuild: false, title: Some("Nome".into()), body: None };
    let (id, calls) = (Uuid::new_v4(), |what: &str| fake.calls().iter().filter(|call| call.starts_with(what)).count());
    let during = async |what: &str, revoke: &dyn Fn()| {
        let asked = m.act(task.id, id, publish.clone());
        let revoked = async {
            while calls(what) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            revoke();
        };
        tokio::join!(asked, revoked).0
    };

    // Durante a consulta: só a permissão de publicar, e depois o projeto inteiro.
    let keep = [RemotePermission::Talk, RemotePermission::Worktree];
    assert_eq!(code_of(during("pulls/find", &|| m.share(&keep, true)).await), code::DENIED);
    m.share(&ALL, true);
    fake.clear_calls();
    assert_eq!(code_of(during("pulls/find", &|| drop(m.mgr.remove_machine_grant(m.project))).await), code::DENIED);
    assert_eq!(calls("pulls/publish"), 0);
    assert!(m.mgr.get_task(task.id).unwrap().pull.is_none());

    // Com o pedido de publicar já no provedor: saiu, fica registrado, e a resposta não leva a tarefa.
    m.share(&ALL, true);
    let late = during("pulls/publish", &|| drop(m.mgr.remove_machine_grant(m.project))).await.unwrap_err();
    assert!(late.code == code::DENIED && late.message.contains("foi feita"), "{late}");
    assert_eq!(m.mgr.get_task(task.id).unwrap().pull.unwrap().number, 7);
    m.share(&ALL, true);
    assert_eq!(m.act(task.id, id, publish.clone()).await.unwrap().task.unwrap().pull.unwrap().number, 7);
    assert_eq!(calls("pulls/publish"), 1, "a mesma referência não publica de novo");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revogacao_entre_o_pedido_e_o_efeito_nao_mescla_nem_descarta_nem_apaga() {
    let m = Machine::new(&ALL, true);
    m.go();
    let task = m.review().await;
    let merged = m.dir.path().join("projeto/NOTAS.md");
    for action in [RemoteAction::Merge, RemoteAction::Discard, RemoteAction::Delete] {
        m.revoke_on("INSERT");
        assert_eq!(code_of(m.act(task.id, Uuid::new_v4(), action.clone()).await), code::DENIED, "{action:?}");
        m.sql("DROP TRIGGER revoga;");
        assert!(m.worktree(&task).join("NOTAS.md").is_file() && !merged.exists(), "{action:?}");
        assert_eq!(m.mgr.get_task(task.id).unwrap().worktree.unwrap().state, WorktreeState::Active);
        m.share(&ALL, true);
    }

    // Depois do efeito: ele fica, e a resposta não leva a tarefa.
    m.revoke_on("UPDATE");
    let id = Uuid::new_v4();
    let late = m.act(task.id, id, RemoteAction::Merge).await.unwrap_err();
    m.sql("DROP TRIGGER revoga;");
    assert!(late.code == code::DENIED && late.message.contains("foi feita") && merged.is_file(), "{late}");
    m.share(&ALL, true);
    let now = m.act(task.id, id, RemoteAction::Merge).await.unwrap().task.unwrap();
    assert_eq!(now.worktree.unwrap().state, WorktreeState::Merged);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_criacao_ja_aceita_com_o_projeto_fechado_diz_que_foi_aceita() {
    let m = Machine::new(&[], false);
    m.go();
    // A liberação sai na transação em que a tarefa nasce.
    m.sql("CREATE TRIGGER revoga AFTER INSERT ON task_changes BEGIN DELETE FROM machine_grants; END;");
    let id = Uuid::new_v4();
    let first = m.create(id, m.spec("oi")).await.unwrap_err();
    m.sql("DROP TRIGGER revoga;");
    let again = m.create(id, m.spec("oi")).await.unwrap_err();
    for refusal in [first, again] {
        assert!(refusal.code == code::DENIED && refusal.message.contains("já tinha aceitado"), "{refusal}");
    }
    let hidden = m.sync(None);
    assert!(hidden.tasks.is_empty() && hidden.withheld.len() == 1);
    m.share(&[], false);
    let back = m.sync(Some(&hidden.cursor));
    assert_eq!(back.tasks.iter().map(|t| (t.client_ref, t.task.is_some())).collect::<Vec<_>>(), [(id, true)], "liberado de novo, ela vem sozinha");
    m.create(id, m.spec("oi")).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn apagar_com_worktree_aberta_pede_a_permissao_dela() {
    let m = Machine::new(&[RemotePermission::Talk], true);
    m.go();
    m.mgr.enable_orchestration("http://127.0.0.1:1/mcp");
    let task = m.review().await;
    // Uma raiz sem worktree, com a de uma subtarefa.
    m.hold();
    let root = m.created(RemoteSpec { autonomy: Autonomy::Full, ..m.spec("espera") }).await;
    m.until(root, "a sessão", |t| t.session_id.is_some()).await;
    let request = av_core::Delegation {
        preset: None, agent: Some(AgentKind::ClaudeCode), prompt: "escreve".into(), role: None, model: None, effort: None,
        autonomy: Some(Autonomy::Full), isolated: Some(true), work_item: None, review: None,
    };
    let child = m.mgr.delegate(root, request).unwrap().id;
    let child = m.settled(child).await;
    m.go();
    m.until(root, "o fim", |t| t.status.is_settled()).await;
    for (asked, holder) in [(task.id, &task), (root, &child)] {
        let refusal = m.act(asked, Uuid::new_v4(), RemoteAction::Delete).await.unwrap_err();
        assert!(refusal.code == code::DENIED && refusal.message.contains("worktree aberta"), "{refusal}");
        assert!(m.worktree(holder).join("NOTAS.md").is_file() && m.mgr.get_task(asked).is_ok() && m.mgr.get_task(holder.id).is_ok());
    }
    m.share(&[RemotePermission::Worktree], true);
    for (asked, holder) in [(task.id, &task), (root, &child)] {
        m.act(asked, Uuid::new_v4(), RemoteAction::Delete).await.unwrap();
        assert!(!m.worktree(holder).exists() && m.mgr.get_task(asked).is_err());
    }
    // Sem worktree, apagar continua vindo com a liberação.
    m.share(&[], false);
    let plain = m.created(m.spec("oi")).await;
    m.settled(plain).await;
    m.act(plain, Uuid::new_v4(), RemoteAction::Delete).await.unwrap();
}

// ---------------------------------------------------------------------------------- ações

#[tokio::test(flavor = "multi_thread")]
async fn a_mensagem_repetida_entra_uma_vez_so() {
    let m = Machine::new(&ALL, false);
    m.go();
    let task = m.created(m.spec("oi")).await;
    m.settled(task).await;
    let id = Uuid::new_v4();
    let sends: Vec<_> = (0..6)
        .map(|_| {
            let (mgr, central) = (m.mgr.clone(), m.central);
            tokio::spawn(async move { mgr.inbox_act(central, ActParams { task_id: task, action_id: id, action: message("mais") }).await })
        })
        .collect();
    for send in sends {
        send.await.unwrap().unwrap();
    }
    m.settled(task).await;
    m.act(task, id, message("mais")).await.expect("depois de pronta, também");
    assert_eq!((m.messages(task, "mais"), m.turns(), m.mgr.get_task(task).unwrap().turns), (1, 2, 2));
    assert_eq!(code_of(m.act(task, id, message("outra")).await), code::CONFLICT);
    assert_eq!(code_of(m.act(task, id, RemoteAction::Cancel).await), code::CONFLICT);

    // A queda entre a mensagem e o registro: nenhum dos dois fica, com a tarefa parada ou com ela rodando.
    const FAIL: &str = "CREATE TRIGGER falha BEFORE INSERT ON remote_inbox_actions BEGIN SELECT RAISE(ABORT, 'queda'); END;";
    m.sql(FAIL);
    let (stopped, queued) = (Uuid::new_v4(), Uuid::new_v4());
    assert_eq!(code_of(m.act(task, stopped, message("espera")).await), code::INTERNAL);
    assert_eq!(m.mgr.get_task(task).unwrap().turns, 2, "a mensagem também não entrou");
    m.sql("DROP TRIGGER falha;");
    m.hold();
    m.act(task, stopped, message("espera")).await.unwrap();
    m.sql(FAIL);
    assert_eq!(code_of(m.act(task, queued, message("na fila")).await), code::INTERNAL);
    assert!(m.mgr.get_task(task).unwrap().queue.is_empty());
    m.sql("DROP TRIGGER falha;");
    m.act(task, queued, message("na fila")).await.unwrap();
    m.act(task, queued, message("na fila")).await.unwrap();
    assert_eq!(m.mgr.get_task(task).unwrap().queue.len(), 1);
    m.go();
    m.until(task, "a fila", |t| t.status.is_settled() && t.queue.is_empty()).await;
    assert_eq!((m.messages(task, "espera"), m.messages(task, "na fila")), (1, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resposta_a_uma_pergunta_vale_uma_vez() {
    let m = Machine::new(&ALL, false);
    m.go();
    let task = m.created(m.spec("oi")).await;
    m.settled(task).await;
    let question = av_core::questions::QuestionInput { text: "Qual?".into(), context: None, options: vec!["um".into(), "dois".into()], recommended: None, reason: None };
    let before = m.sync(None).cursor;
    let number = m.mgr.create_question(task, question).unwrap().0.number;
    assert!(m.sync(Some(&before)).tasks[0].task.as_ref().unwrap().questions[0].is_open(), "a pergunta aberta aparece");
    let (id, answer) = (Uuid::new_v4(), RemoteAction::Answer { number, option: Some("B".into()), text: None });
    m.act(task, id, answer.clone()).await.unwrap();
    m.act(task, id, answer.clone()).await.unwrap();
    let ended = m.settled(task).await;
    assert!(!ended.questions[0].is_open() && ended.turns == 2, "{ended:?}");
    assert_eq!(code_of(m.act(task, Uuid::new_v4(), answer).await), code::INVALID, "já respondida");
    let gone = RemoteAction::Permission { request_id: "x".into(), body: json!({ "decision": "allow" }) };
    assert_eq!(code_of(m.act(task, Uuid::new_v4(), gone).await), code::INVALID);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queda_ao_responder_nao_deixa_a_pergunta_aberta_com_a_resposta_entregue() {
    let m = Machine::new(&ALL, false);
    let ask = |task, text: &str| {
        let question = av_core::questions::QuestionInput { text: text.into(), ..Default::default() };
        m.mgr.create_question(task, question).unwrap().0.number
    };
    // A falha vem ao gravar a pergunta fechada.
    const FAIL: &str = "CREATE TRIGGER falha BEFORE UPDATE ON tasks WHEN json_extract(NEW.data, '$.questions[#-1].state') = 'answered'
                        BEGIN SELECT RAISE(ABORT, 'queda'); END;";
    let task = m.created(m.spec("espera")).await;
    m.until(task, "a sessão", |t| t.session_id.is_some()).await;
    for (turns, queued) in [(1, 1), (2, 0)] {
        let number = ask(task, &format!("Qual, com {turns}?"));
        let (id, answer) = (Uuid::new_v4(), RemoteAction::Answer { number, option: None, text: Some("esta".into()) });
        m.sql(FAIL);
        assert_eq!(code_of(m.act(task, id, answer.clone()).await), code::INTERNAL);
        let now = m.mgr.get_task(task).unwrap();
        assert!(now.questions.last().unwrap().is_open() && now.queue.is_empty() && now.turns == turns, "{now:?}");
        m.sql("DROP TRIGGER falha;");
        m.act(task, id, answer.clone()).await.unwrap();
        m.act(task, id, answer).await.unwrap();
        let now = m.mgr.get_task(task).unwrap();
        assert!(!now.questions.last().unwrap().is_open() && now.queue.len() == queued, "{now:?}");
        m.go();
        m.until(task, "a resposta", |t| t.status.is_settled() && t.queue.is_empty() && t.turns == turns + 1).await;
    }
    assert_eq!(m.turns(), 3, "cada resposta foi uma vez");

    // Sem a conversa liberada, a resposta na fila não chega ao agent pela ferramenta: para ele, a pergunta segue aberta.
    m.hold();
    m.mgr.send_message(task, "espera".into()).unwrap();
    m.until(task, "o turno", |_| m.turns() == 4).await;
    let number = ask(task, "E agora?");
    m.act(task, Uuid::new_v4(), RemoteAction::Answer { number, option: None, text: Some("secreta".into()) }).await.unwrap();
    m.share(&[], false);
    let read = m.mgr.read_questions(task, Some(number)).unwrap();
    assert!(read[0].is_open() && read[0].answer.is_none(), "{read:?}");
    assert_eq!(m.mgr.get_task(task).unwrap().queue.len(), 1);
    m.share(&ALL, false);
    assert_eq!(m.mgr.read_questions(task, Some(number)).unwrap()[0].answer.as_deref(), Some("secreta"));
    m.go();
    m.settled(task).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_referencia_de_uma_acao_vale_depois_de_a_tarefa_sair() {
    let m = Machine::new(&ALL, false);
    m.go();
    let (gone, kept) = (m.created(m.spec("oi")).await, m.created(m.spec("oi")).await);
    m.settled(gone).await;
    m.settled(kept).await;
    let id = Uuid::new_v4();
    m.act(gone, id, message("mais")).await.unwrap();
    m.settled(gone).await;
    m.act(gone, Uuid::new_v4(), RemoteAction::Delete).await.unwrap();
    assert_eq!(code_of(m.act(kept, id, message("mais")).await), code::CONFLICT);
    assert_eq!((m.messages(kept, "mais"), m.turns()), (0, 3));
    assert_eq!(code_of(m.act(gone, id, message("mais")).await), code::GONE);
    // O conflito vem antes de qualquer outra resposta: a tarefa que não existe, a apagada e o projeto fechado.
    assert_eq!(code_of(m.act(Uuid::new_v4(), id, message("mais")).await), code::CONFLICT);
    assert_eq!(code_of(m.act(gone, id, message("outra")).await), code::CONFLICT);
    m.mgr.remove_machine_grant(m.project).unwrap();
    assert_eq!(code_of(m.act(kept, id, message("mais")).await), code::CONFLICT);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_vale_para_o_turno_de_quando_foi_pedido() {
    let m = Machine::new(&ALL, false);
    let task = m.created(m.spec("espera")).await;
    m.until(task, "a sessão", |t| t.session_id.is_some()).await;
    let id = Uuid::new_v4();
    m.act(task, id, RemoteAction::Cancel).await.unwrap();
    m.act(task, Uuid::new_v4(), RemoteAction::Cancel).await.expect("duas telas cancelam juntas");
    assert_eq!(m.settled(task).await.status, TaskStatus::Cancelled);

    m.act(task, Uuid::new_v4(), message("espera de novo")).await.unwrap();
    m.until(task, "o outro turno", |t| t.status == TaskStatus::Running && m.turns() == 2).await;
    m.act(task, id, RemoteAction::Cancel).await.expect("já feita");
    // A queda entre o cancelamento e o registro dele.
    m.sql("UPDATE remote_inbox_actions SET done = 0;");
    m.act(task, id, RemoteAction::Cancel).await.expect("o turno dela já acabou");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(m.mgr.get_task(task).unwrap().status, TaskStatus::Running, "o turno novo não é dela");

    assert_eq!(code_of(m.act(task, Uuid::new_v4(), RemoteAction::Delete).await), code::BUSY);
    m.act(task, Uuid::new_v4(), RemoteAction::Cancel).await.unwrap();
    // Logo depois de cancelar, a CLI ainda está saindo.
    let gone = m.act(task, Uuid::new_v4(), RemoteAction::Delete).await.unwrap();
    assert!(gone.task.is_none() && gone.task_id == task);
    m.act(task, Uuid::new_v4(), RemoteAction::Delete).await.expect("apagar o que já saiu não é erro");
    assert_eq!(code_of(m.act(task, Uuid::new_v4(), message("x")).await), code::GONE);
}

#[tokio::test(flavor = "multi_thread")]
async fn publicar_repetido_espera_o_mesmo_resultado() {
    let m = Machine::new(&ALL, true);
    m.go();
    let fake = provider::Fake::new();
    m.mgr.providers().set_host(Arc::new(fake.clone()));
    let task = m.created(RemoteSpec { isolated: true, autonomy: Autonomy::Full, ..m.spec("escreve") }).await;
    let task = m.settled(task).await;
    for branch in [&task.worktree.as_ref().unwrap().branch, &av_core::task_pull::branch_name(&task)] {
        fake.respond(&format!("pulls/find {branch}"), json!({ "pulls": [] }));
    }
    fake.slow(Duration::from_millis(100));
    let publish = RemoteAction::Publish { rebuild: false, title: Some("Nome".into()), body: None };
    let calls = || fake.calls().iter().filter(|call| *call == "pulls/publish").count();
    let all = async |id: Uuid| {
        let asked: Vec<_> = (0..4)
            .map(|_| {
                let (mgr, params) = (m.mgr.clone(), ActParams { task_id: task.id, action_id: id, action: publish.clone() });
                let central = m.central;
                tokio::spawn(async move { mgr.inbox_act(central, params).await.map(|reply| reply.task.unwrap().pull.unwrap().number) })
            })
            .collect();
        let mut out = Vec::new();
        for one in asked {
            out.push(one.await.unwrap());
        }
        out
    };
    // A falha também é uma só, e não fica gravada: a mesma referência tenta de novo.
    let id = Uuid::new_v4();
    let failed = all(id).await;
    assert!(failed.iter().all(|one| one == &failed[0] && one.is_err()), "{failed:?}");
    assert_eq!(calls(), 1);
    fake.respond("pulls/publish", json!({ "number": 7, "commit": "a".repeat(40), "url": "https://github.com/acme/app/pull/7" }));
    assert_eq!(all(id).await, vec![Ok(7); 4]);
    assert_eq!(calls(), 2);
    assert_eq!(all(id).await, vec![Ok(7); 4]);
    assert_eq!(calls(), 2, "já publicado");
}

// -------------------------------------------------------------------------- sincronização

#[tokio::test(flavor = "multi_thread")]
async fn o_cursor_conta_toda_mudanca_e_a_tarefa_sai_sem_o_que_e_da_maquina() {
    let m = Machine::new(&ALL, false);
    let empty = m.sync(None);
    assert!(empty.tasks.is_empty() && !empty.more && !empty.reset);
    let reference = Uuid::new_v4();
    let task = m.create(reference, m.spec("espera")).await.unwrap().task_id;
    m.until(task, "a sessão", |t| t.session_id.is_some()).await;
    let changed = |cursor: &str| {
        let reply = m.sync(Some(cursor));
        assert!(!reply.reset && !reply.more);
        (reply.tasks.len(), reply.cursor)
    };
    let mut cursor = empty.cursor;
    let mut step = |what: &str| {
        let (found, next) = changed(&cursor);
        assert_eq!(found, 1, "{what}");
        assert_eq!(changed(&next).0, 0, "{what}: e só uma vez");
        cursor = next;
    };
    step("nasceu e abriu");
    m.act(task, Uuid::new_v4(), message("fila")).await.unwrap();
    step("fila");
    m.mgr.rename_task(task, Some("nome".into())).unwrap();
    step("nome");
    m.mgr.set_machine_grant(ProjectGrant { project_id: m.project, permissions: ALL.to_vec(), full: true }).unwrap();
    step("liberação");
    m.go();
    m.until(task, "o fim da fila", |t| t.status.is_settled() && t.queue.is_empty()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let last = m.sync(Some(&cursor));
    let entry = &last.tasks[0];
    assert_eq!((entry.client_ref, entry.last_seq), (reference, m.mgr.events(task, None).unwrap().last().unwrap().seq));

    // Um evento sozinho, sem a tarefa mudar, também conta.
    assert!(m.mgr.notice_idle(task, "aviso".into()).unwrap());
    let noticed = m.sync(Some(&last.cursor));
    assert_eq!(noticed.tasks.iter().map(|t| t.last_seq).collect::<Vec<_>>(), [entry.last_seq + 1]);

    m.mgr.set_meta(task, [("segredo.a".to_owned(), Some("valor-secreto".to_owned()))].into(), None).unwrap();
    m.mgr.annotate(task, None, Some("nota-secreta".into()), None).unwrap();
    let sent = m.sync(Some(&last.cursor)).tasks.remove(0).task.unwrap();
    let text = serde_json::to_string(&sent).unwrap();
    for hidden in ["sessao-secreta", "valor-secreto", "nota-secreta"] {
        assert!(!text.contains(hidden), "{hidden}: {text}");
    }
    assert!(sent.spec.instructions.is_none() && sent.session_id.is_none() && sent.client_ref.is_none());
    assert_eq!(sent.summary.as_deref(), Some("feito"));
    let conversation = m.mgr.inbox_events(m.central, &EventsParams { task_id: task, after: 0 }).unwrap();
    assert!(!conversation.more && !serde_json::to_string(&conversation).unwrap().contains("sessao-secreta"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revogada_nao_parece_apagada_e_a_apagada_sai_como_tal() {
    let m = Machine::new(&[], false);
    m.go();
    let (kept, gone) = (m.created(m.spec("oi")).await, m.created(m.spec("oi")).await);
    m.settled(kept).await;
    m.settled(gone).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let before = m.sync(None).cursor;
    m.mgr.delete_task(gone).unwrap();
    let reply = m.sync(Some(&before));
    assert_eq!(reply.tasks.iter().map(|t| (t.task_id, t.task.is_some())).collect::<Vec<_>>(), [(gone, false)]);

    m.mgr.remove_machine_grant(m.project).unwrap();
    for cursor in [Some(reply.cursor.as_str()), None] {
        let hidden = m.sync(cursor);
        assert!(hidden.tasks.is_empty(), "nada sai");
        assert_eq!(hidden.withheld.len(), 2, "mas o central sabe que não sumiram");
    }
    let cursor = m.sync(None).cursor;
    m.share(&[], false);
    assert_eq!(m.sync(Some(&cursor)).tasks.len(), 2, "liberado de novo, voltam");
}

#[tokio::test(flavor = "multi_thread")]
async fn o_cursor_de_outro_banco_recomeca_a_fotografia() {
    let m = Machine::new(&[], false);
    m.go();
    let task = m.created(m.spec("oi")).await;
    m.settled(task).await;
    let host = av_core::machines::Host::Known("este".into());
    let db = m.dir.path().join("av.db");
    let old = m.sync(None).cursor;
    m.mgr.machine_identity(&db, &host).unwrap();
    for bad in [old.as_str(), "", "lixo", "a.b", "99999999999"] {
        let reply = m.sync(Some(bad));
        assert!(reply.reset && reply.tasks.len() == 1, "{bad}");
    }
    let good = m.sync(None).cursor;
    assert!(!m.sync(Some(&good)).reset);
    // À frente do que este banco já contou: ele voltou no tempo.
    let (epoch, _) = good.split_once('.').unwrap();
    assert!(m.sync(Some(&format!("{epoch}.999999"))).reset);
}

#[tokio::test(flavor = "multi_thread")]
async fn as_paginas_cabem_na_ligacao_e_nao_perdem_nada() {
    const LINK: usize = 1024 * 1024;
    let size = |value: &dyn Fn() -> String| value().len();
    let m = Machine::new(&ALL, false);
    m.go();
    // Aspas: o JSON tem quase o dobro do texto.
    let big = "\"a".repeat(MAX_TEXT / 3 - 10);
    assert!(text_fits(&big));
    let mut made = Vec::new();
    for _ in 0..4 {
        made.push(m.created(m.spec(&big)).await);
    }
    for id in &made {
        m.settled(*id).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (mut cursor, mut seen, mut pages) = (None, Vec::new(), 0);
    loop {
        let page = m.sync(cursor.as_deref());
        assert!(size(&|| serde_json::to_string(&page).unwrap()) < LINK);
        seen.extend(page.tasks.iter().map(|t| t.task_id));
        pages += 1;
        cursor = Some(page.cursor);
        if !page.more {
            break;
        }
    }
    assert!(pages > 1 && seen.len() == 4 && made.iter().all(|id| seen.contains(id)), "{pages} {seen:?}");

    // Eventos maiores que a ligação, um atrás do outro.
    let first = m.mgr.events(made[0], None).unwrap().last().unwrap().seq;
    let db = rusqlite::Connection::open(m.dir.path().join("av.db")).unwrap();
    for n in 1..=5u64 {
        let text = if n == 3 { "é\n".repeat(600_000) } else { "b".repeat(300_000) };
        let event = av_core::TaskEvent { task_id: made[0], seq: first + n, ts: chrono::Utc::now(), kind: EventKind::Message { text } };
        db.execute("INSERT INTO events (task_id, seq, data) VALUES (?1, ?2, ?3)", (made[0].to_string(), event.seq as i64, serde_json::to_string(&event).unwrap())).unwrap();
    }
    let (mut after, mut seqs) = (0, Vec::new());
    loop {
        let page = m.mgr.inbox_events(m.central, &EventsParams { task_id: made[0], after }).unwrap();
        assert!(size(&|| serde_json::to_string(&page).unwrap()) < LINK);
        seqs.extend(page.events.iter().map(|e| e.seq));
        after = *seqs.last().unwrap();
        if !page.more {
            break;
        }
    }
    let expected: Vec<u64> = m.mgr.events(made[0], None).unwrap().iter().map(|e| e.seq).collect();
    assert_eq!(seqs, expected, "em ordem, sem faltar nem repetir");
}
