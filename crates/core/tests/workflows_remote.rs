//! Workflows com passos em outras máquinas (ADR 0130), com a máquina de mentira de `fake_machine/` e a CLI falsa nos passos daqui.
//!
//! A CLI falsa daqui responde os `.txt` da pasta em que roda. Com `GRAVE:<arquivo>=<texto>` no pedido, grava o arquivo. Quem revisa segue o
//! arquivo `vereditos`, uma linha por turno (`reprova`; sem linha, aprova), espera enquanto houver
//! `vereditos.espera` e, com `vereditos.suja`, deixa arquivos soltos na pasta uma vez.

mod fake_machine;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::manager::{CodeJob, CodeOutcome, ConfirmAnswer, WorkflowOrigin, WorkflowRequest, WorkflowRunDetail};
use av_core::remote::{RemoteAction, RemoteDelivery, RemotePermission};
use av_core::store::{RemoteOutcome, RemoteOutgoing};
use av_core::workflows::{ReviewPhase, StepRemotePhase, WorkflowRunStatus, WorkflowStepRun, WorkflowStepStatus};
use av_core::{AgentKind, Manager, Store, Task, TaskStatus};
use fake_machine::{FakeMachine, commit_on};
use uuid::Uuid;

struct Scene {
    dir: tempfile::TempDir,
    mgr: Manager,
    project: Uuid,
}

fn fake_cli(dir: &Path) -> PathBuf {
    let verdicts = av_fake_cli::sh_path(&dir.join("vereditos"));
    let body = format!(
        r#"input=$(cat | tr -d '"\\' | tr '\n' ' ')
echo '{{"type":"system","subtype":"init","session_id":"sessao-falsa","model":"fake"}}'
last() {{ printf '{{"type":"result","subtype":"success","is_error":false,"result":"%s\\n%s"}}\n' "$1" "$2"; exit 0; }}
case "$input" in *"Revise o trabalho"*|*"O trabalho que você revisou"*)
  while [ -f '{verdicts}.espera' ]; do sleep 0.02; done
  if [ -f '{verdicts}.suja' ]; then rm '{verdicts}.suja'; echo revisor > base.txt; mkdir -p sobra; echo lixo > sobra/novo.txt; fi
  verdict=$(head -n 1 '{verdicts}' 2>/dev/null); if [ -n "$verdict" ]; then tail -n +2 '{verdicts}' > '{verdicts}.novo'; mv '{verdicts}.novo' '{verdicts}'; fi
  case "$verdict" in reprova) last 'falta tratar a lista vazia' AV_CHANGES;; *) last 'tudo certo' AV_APPROVED;; esac;; esac
case "$input" in *GRAVE:*) rest=${{input#*GRAVE:}}; rest=${{rest%% *}}; printf '%s\n' "${{rest#*=}}" > "${{rest%%=*}}";; esac
printf '{{"type":"result","subtype":"success","is_error":false,"result":"arquivos: %s"}}\n' "$(ls | grep 'txt$' | tr '\n' ' ')""#
    );
    av_fake_cli::sh(&dir.join("bin").join("claude"), &body)
}

impl Scene {
    fn new() -> Scene {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("bin")).unwrap();
        let folder = dir.path().join("projeto");
        let repo = git2::Repository::init(&folder).unwrap();
        repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        std::fs::write(folder.join("base.txt"), "base\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("base.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
        repo.commit(Some("HEAD"), &who, &who, "base", &tree, &[]).unwrap();
        let mgr = Scene::open(dir.path());
        let project = mgr.add_project(folder.to_str().unwrap(), Some("projeto".into())).unwrap().id;
        Scene { dir, mgr, project }
    }

    fn open(dir: &Path) -> Manager {
        let bins = HashMap::from([(AgentKind::ClaudeCode, fake_cli(dir))]);
        let mgr = Manager::with_binaries(Store::open(&dir.join("av.db")).unwrap(), bins).unwrap();
        mgr.set_workflows_dir(dir.join("global"));
        // Só quem testa a varredura a quer batendo sozinha: nos outros, ela esconderia um gancho que falta.
        mgr.set_remote_sweep(Duration::from_secs(3600));
        mgr
    }

    /// O daemon cai e sobe de novo sobre o mesmo banco.
    async fn restart(self, machines: &[&FakeMachine]) -> Scene {
        let Scene { dir, mgr, project } = self;
        mgr.shutdown().await;
        drop(mgr);
        let db = dir.path().join("av.db");
        tokio::time::timeout(Duration::from_secs(20), async {
            while Store::open(&db).is_err() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("o banco não foi solto");
        let mgr = Scene::open(dir.path());
        mgr.reconcile_workflows();
        for machine in machines {
            machine.link(&mgr);
        }
        Scene { dir, mgr, project }
    }

    fn machine(&self, name: &str) -> FakeMachine {
        FakeMachine::join(&self.mgr, self.dir.path(), name, &self.folder())
    }

    fn folder(&self) -> PathBuf {
        self.dir.path().join("projeto")
    }

    fn global(&self, name: &str, body: &str) {
        let dir = self.dir.path().join("global");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.yaml")), format!("version: 3\nname: {name}\n{body}")).unwrap();
    }

    fn try_start(&self, name: &str, inputs: &[(&str, &str)]) -> Result<Uuid, String> {
        let inputs = inputs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        self.mgr.run_workflow(WorkflowRequest::new(self.project, name, inputs, WorkflowOrigin::User)).map(|run| run.id).map_err(|e| e.to_string())
    }

    /// Grava o workflow e o começa.
    fn start(&self, body: &str) -> Uuid {
        self.global("longe", body);
        self.try_start("longe", &[]).unwrap()
    }

    fn detail(&self, run: Uuid) -> WorkflowRunDetail {
        self.mgr.workflow_run(run).unwrap()
    }

    fn row(&self, run: Uuid, step: &str) -> WorkflowStepRun {
        self.detail(run).steps.into_iter().find(|r| r.step == step).unwrap_or_else(|| panic!("sem o passo {step}"))
    }

    fn phase(&self, run: Uuid, step: &str) -> StepRemotePhase {
        self.row(run, step).remote.unwrap_or_else(|| panic!("o passo {step} não está em outra máquina")).phase
    }

    /// A tarefa remota do passo, com o id daqui.
    fn there(&self, run: Uuid, step: &str) -> Uuid {
        self.row(run, step).remote.and_then(|r| r.task).unwrap_or_else(|| panic!("o passo {step} ainda não pediu a tarefa"))
    }

    /// A tarefa daqui que é dona da worktree do passo.
    fn owner(&self, run: Uuid, step: &str) -> Task {
        self.mgr.get_task(*self.row(run, step).worktrees.last().unwrap_or_else(|| panic!("o passo {step} não tem worktree"))).unwrap()
    }

    fn head(&self, run: Uuid, step: &str) -> String {
        let dir = self.owner(run, step).worktree.unwrap().path;
        git2::Repository::open(dir).unwrap().head().unwrap().peel_to_commit().unwrap().id().to_string()
    }

    fn holders(&self, run: Uuid) -> usize {
        let all = self.mgr.list_tasks(1000, None, &Default::default()).unwrap();
        all.iter().filter(|t| t.meta.get("workflow-run.id") == Some(&run.to_string()) && t.meta.contains_key("workflow-run.remote")).count()
    }

    async fn until(&self, what: &str, mut ok: impl FnMut() -> bool) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        while !ok() {
            assert!(tokio::time::Instant::now() < deadline, "não aconteceu: {what}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn ended(&self, run: Uuid, step: &str) -> WorkflowStepRun {
        self.until(&format!("o passo {step} acabar"), || self.row(run, step).status.is_finished()).await;
        self.row(run, step)
    }

    async fn finished(&self, run: Uuid) -> WorkflowRunDetail {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        while !self.detail(run).run.status.is_finished() {
            assert!(tokio::time::Instant::now() < deadline, "a execução não acabou: {:#?}", self.detail(run).steps);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.detail(run)
    }

    fn error(&self, run: Uuid) -> String {
        self.detail(run).run.error.unwrap_or_default()
    }
}

const ONE: &str = "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça}\n";

/// Uma execução de um passo só, já com a tarefa rodando na máquina.
fn one(s: &Scene, body: &str) -> (FakeMachine, Uuid, Uuid) {
    let mut m = s.machine("perto");
    let run = s.start(body);
    m.pump(&s.mgr);
    let id = s.there(run, "a");
    (m, run, id)
}

#[tokio::test(flavor = "multi_thread")]
async fn contrato_dois_em_paralelo_em_maquinas_diferentes_e_a_juncao_com_os_dois_commits() {
    let s = Scene::new();
    let (mut front, mut back) = (s.machine("front"), s.machine("back"));
    let run = s.start(
        "steps:
  - {id: contrato, agent: claude, permission: full, worktree: true, prompt: \"GRAVE:contrato.txt=v1 \"}
  - {id: tela, agent: claude, machine: front, permission: full, worktree: true, prompt: a tela, needs: [contrato]}
  - {id: api, agent: claude, machine: back, permission: full, worktree: true, prompt: a api, needs: [contrato]}
  - {id: junta, agent: claude, permission: full, worktree: true, prompt: confira, needs: [tela, api]}
",
    );
    s.ended(run, "contrato").await;
    s.until("os dois esperarem o código ir", || ["tela", "api"].iter().all(|id| s.row(run, id).remote.is_some())).await;
    assert_eq!((s.phase(run, "tela"), s.phase(run, "api")), (StepRemotePhase::Sending, StepRemotePhase::Sending));
    assert!(s.row(run, "tela").waits_for().is_none());
    assert!(s.mgr.remote_tasks().unwrap().is_empty(), "nada é pedido antes de o código chegar");
    front.pump(&s.mgr);
    back.pump(&s.mgr);
    assert_eq!((front.asked.len(), back.asked.len()), (1, 1), "cada uma só recebe o dela");
    let (tela, api) = (s.there(run, "tela"), s.there(run, "api"));
    let asked = &front.tasks[&tela].spec;
    assert!(asked.isolated && asked.autonomy == av_core::Autonomy::Full);
    assert_eq!(asked.title.as_deref(), Some("longe: tela"));
    assert!(asked.prompt.contains("`contrato`") && !asked.prompt.contains("`changes`"), "{}", asked.prompt);
    let repo = git2::Repository::open(&front.repo).unwrap();
    let base = repo.find_commit(git2::Oid::from_str(asked.base_sha.as_ref().unwrap()).unwrap()).unwrap();
    assert!(base.tree().unwrap().get_name("contrato.txt").is_some(), "parte do contrato");

    let one = front.finish(&s.mgr, tela, &[("tela.txt", "tela")], "fiz a tela");
    assert_eq!(s.phase(run, "tela"), StepRemotePhase::Receiving);
    assert_eq!(s.row(run, "tela").status, WorkflowStepStatus::Running, "só conclui com o trabalho aqui");
    front.pump(&s.mgr);
    assert_eq!((s.row(run, "tela").status, s.row(run, "junta").status), (WorkflowStepStatus::Succeeded, WorkflowStepStatus::Pending));
    let two = back.finish(&s.mgr, api, &[("api.txt", "api")], "fiz a api");
    back.pump(&s.mgr);
    let done = s.finished(run).await;
    assert_eq!(done.run.status, WorkflowRunStatus::Succeeded, "{done:#?}");
    assert_eq!(s.row(run, "tela").output.as_deref(), Some("fiz a tela"));
    assert!(s.row(run, "junta").output.unwrap().contains("api.txt base.txt contrato.txt tela.txt"));
    let joined = git2::Repository::open(s.owner(run, "junta").worktree.unwrap().repo).unwrap();
    let head = git2::Oid::from_str(&s.head(run, "junta")).unwrap();
    for sha in [&one, &two] {
        assert!(joined.graph_descendant_of(head, git2::Oid::from_str(sha).unwrap()).unwrap(), "o mesmo SHA de {sha} está na junção");
    }
    assert!(!s.folder().join("tela.txt").exists(), "nada vai para a pasta do projeto");
    let report = s.mgr.workflow_run_report(run).unwrap();
    let spent = report.usage.iter().find(|u| u.step == "tela").expect("o gasto de longe conta");
    assert_eq!((spent.cost_usd, spent.tokens.input), (Some(0.25), 100));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guardadora_nasce_parada_e_nao_conversa() {
    let s = Scene::new();
    let mut bus = s.mgr.subscribe();
    let (_m, run, id) = one(&s, ONE);
    let holder = s.owner(run, "a");
    assert_eq!((holder.status, holder.session_id.as_ref(), holder.started_at), (TaskStatus::Review, None, None));
    assert_eq!(Some(s.head(run, "a")), s.row(run, "a").remote.map(|r| r.base));
    while let Ok(message) = bus.try_recv() {
        if let av_core::BusMessage::TaskUpdated(task) = message {
            assert_eq!(task.status, TaskStatus::Review, "nunca passa por outro estado, e por isso não avisa que acabou");
        }
    }
    assert!(s.mgr.list_tasks(100, None, &Default::default()).unwrap().iter().all(|t| !matches!(t.status, TaskStatus::Queued | TaskStatus::Running)));
    for refused in [s.mgr.send_message(holder.id, "oi".into()).unwrap_err().to_string(), s.mgr.retry(holder.id).unwrap_err().to_string()] {
        assert!(refused.contains("perto") && refused.contains(&id.to_string()), "aponta a conversa: {refused}");
    }
    let forked = s.mgr.fork_task(holder.id, "siga".into()).await.unwrap_err().to_string();
    let opened = s.mgr.begin_terminal_turn(holder.id).err().expect("nem no terminal").to_string();
    assert!(forked.contains(&id.to_string()) && opened.contains(&id.to_string()), "{forked} / {opened}");
    let queued = s.mgr.queue_message(holder.id, "oi".into(), Default::default()).unwrap_err().to_string();
    assert!(queued.contains("outra máquina"), "{queued}");
    assert!(s.mgr.merge_worktree(holder.id).await.is_err(), "não se mescla com o passo aberto");
}

#[tokio::test(flavor = "multi_thread")]
async fn conflito_entre_os_dois_falha_a_juncao_e_guarda_os_trabalhos() {
    let s = Scene::new();
    let (mut x, mut y) = (s.machine("x"), s.machine("y"));
    let run = s.start(
        "steps:
  - {id: a, agent: claude, machine: x, permission: full, prompt: um, needs: []}
  - {id: b, agent: claude, machine: y, permission: full, prompt: dois, needs: []}
  - {id: junta, agent: claude, machine: x, permission: full, worktree: true, prompt: junte, needs: [a, b]}
",
    );
    x.pump(&s.mgr);
    y.pump(&s.mgr);
    x.finish(&s.mgr, s.there(run, "a"), &[("base.txt", "de x")], "ok");
    y.finish(&s.mgr, s.there(run, "b"), &[("base.txt", "de y")], "ok");
    x.pump(&s.mgr);
    y.pump(&s.mgr);
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Failed);
    assert!(s.error(run).contains("base.txt"), "diz o arquivo: {}", s.error(run));
    assert!(s.row(run, "junta").remote.is_none() && x.asked.len() == 1, "a junção nem foi pedida");
    for step in ["a", "b"] {
        assert!(Path::new(&s.owner(run, step).worktree.unwrap().path).is_dir(), "o trabalho de {step} fica");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_recusa_falha_o_passo_com_o_motivo_e_nao_deixa_worktree_vazia() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    // O código não vai.
    let run = s.start(ONE);
    let job = m_next(&s, &m);
    s.mgr.code_done(m.source, job.key(), CodeOutcome::Later("a ligação caiu".into())).unwrap();
    assert_eq!(s.row(run, "a").remote.unwrap().waiting.as_deref(), Some("a ligação caiu"), "espera, e diz por quê");
    assert_eq!(s.holders(run), 1);
    s.mgr.code_done(m.source, job.key(), CodeOutcome::Refused("nenhum commit em comum".into())).unwrap();
    assert!(s.error(run).contains("nenhum commit em comum"), "{}", s.error(run));
    assert_eq!((s.holders(run), s.row(run, "a").worktrees.len()), (0, 0), "a worktree que nada recebeu some");

    // A máquina recusa o pedido.
    let run = s.start(ONE);
    m.code(&s.mgr).unwrap();
    let Some(RemoteOutgoing::Create { id, .. }) = s.mgr.remote_outgoing(m.source, &Default::default()).unwrap() else { panic!("sem pedido") };
    s.mgr.remote_rejected(m.source, id, "o projeto fechou").unwrap();
    assert!(s.error(run).contains("o projeto fechou"), "{}", s.error(run));
    assert_eq!(s.holders(run), 0);

    // O trabalho não volta.
    let run = s.start(ONE);
    m.pump(&s.mgr);
    m.finish(&s.mgr, s.there(run, "a"), &[("a.txt", "a")], "ok");
    let job = m_next(&s, &m);
    s.mgr.code_done(m.source, job.key(), CodeOutcome::Refused("acima do limite".into())).unwrap();
    assert!(s.error(run).contains("acima do limite"), "{}", s.error(run));

    // O que volta não parte do que foi.
    let run = s.start(ONE);
    m.pump(&s.mgr);
    let id = s.there(run, "a");
    m.tasks.get_mut(&id).unwrap().tip = orphan(&m.repo);
    m.finish(&s.mgr, id, &[], "ok");
    m.code(&s.mgr).unwrap();
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Failed);
    assert!(s.error(run).contains("não parte do commit enviado"), "{}", s.error(run));
}

fn m_next(s: &Scene, m: &FakeMachine) -> CodeJob {
    s.mgr.code_next(m.source, &Default::default()).unwrap().expect("há uma troca de código a fazer")
}

/// Um commit sem nada em comum com o projeto.
fn orphan(repo: &Path) -> String {
    let repo = git2::Repository::open(repo).unwrap();
    let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(None, &who, &who, "outro começo", &tree, &[]).unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn uma_queda_em_cada_fase_continua_sem_repetir_nada() {
    let mut s = Scene::new();
    let mut m = s.machine("perto");
    let run = s.start(
        "steps:
  - id: a
    agent: claude
    machine: perto
    permission: full
    prompt: faça
    output: {format: json}
  - {id: depois, agent: claude, permission: full, prompt: confira}
",
    );
    let holder = s.owner(run, "a").id;
    // Indo.
    s = s.restart(&[&m]).await;
    assert_eq!((s.phase(run, "a"), s.holders(run)), (StepRemotePhase::Sending, 1));
    let job = m_next(&s, &m);
    assert_eq!(m.carry(&job), CodeOutcome::Sent);
    // O código chegou, e a queda foi antes de contar.
    s = s.restart(&[&m]).await;
    assert!(m.code(&s.mgr).is_some());
    let id = s.there(run, "a");
    // Pedido na fila, e depois enviado sem resposta.
    s = s.restart(&[&m]).await;
    let Some(RemoteOutgoing::Create { spec, .. }) = s.mgr.remote_outgoing(m.source, &Default::default()).unwrap() else { panic!("sem pedido") };
    m.create(id, *spec);
    s = s.restart(&[&m]).await;
    m.pump(&s.mgr);
    assert_eq!(m.asked, [id, id], "o mesmo pedido, com a mesma referência");
    assert_eq!((m.tasks.len(), s.mgr.remote_tasks().unwrap().len()), (1, 1), "uma tarefa só");
    // Rodando: a resposta fora do formato pede uma correção, e só uma.
    s = s.restart(&[&m]).await;
    m.finish(&s.mgr, id, &[("a.txt", "a")], "em prosa");
    s = s.restart(&[&m]).await;
    assert_eq!(s.phase(run, "a"), StepRemotePhase::Receiving);
    let job = m_next(&s, &m);
    m.carry(&job);
    s = s.restart(&[&m]).await;
    assert!(m.code(&s.mgr).is_some());
    s = s.restart(&[&m]).await;
    m.pump(&s.mgr);
    s = s.restart(&[&m]).await;
    m.pump(&s.mgr);
    assert_eq!(m.tasks[&id].messages.len(), 1, "{:?}", m.tasks[&id].messages);
    m.finish(&s.mgr, id, &[], "{\"ok\": true}");
    s = s.restart(&[&m]).await;
    m.pump(&s.mgr);
    let done = s.finished(run).await;
    assert_eq!(done.run.status, WorkflowRunStatus::Succeeded, "{done:#?}");
    assert_eq!((s.owner(run, "a").id, s.holders(run), m.tasks.len()), (holder, 1, 1));
    assert!(s.row(run, "depois").output.unwrap().contains("a.txt"), "o passo daqui continua na mesma worktree");
    assert_eq!(s.owner(run, "depois").id, holder);
}

#[tokio::test(flavor = "multi_thread")]
async fn o_fim_de_uma_troca_que_ja_passou_e_ignorado() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    let other = s.machine("outra");
    let run = s.start(ONE);
    let job = m_next(&s, &m);
    let mut old = job.key().clone();
    old.attempt += 1;
    s.mgr.code_done(m.source, &old, CodeOutcome::Refused("de outra tentativa".into())).unwrap();
    s.mgr.code_done(other.source, job.key(), CodeOutcome::Refused("de outra máquina".into())).unwrap();
    let stale = av_core::store::RemoteSource { entry: Uuid::new_v4(), ..m.source };
    s.mgr.code_done(stale, job.key(), CodeOutcome::Refused("de outra entrada".into())).unwrap();
    assert!(s.mgr.code_next(stale, &Default::default()).unwrap().is_none());
    assert!(s.mgr.code_next(other.source, &Default::default()).unwrap().is_none());
    assert!(s.mgr.code_next(m.source, &[job.key().clone()].into()).unwrap().is_none(), "a pulada não se repete");
    assert_eq!((s.row(run, "a").status, s.phase(run, "a")), (WorkflowStepStatus::Running, StepRemotePhase::Sending));
    m.pump(&s.mgr);
    // O código já foi: outro "chegou" não pede de novo.
    s.mgr.code_done(m.source, job.key(), CodeOutcome::Sent).unwrap();
    s.mgr.code_done(m.source, job.key(), CodeOutcome::Received { tip: s.head(run, "a") }).unwrap();
    assert_eq!((s.phase(run, "a"), m.asked.len()), (StepRemotePhase::Running, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revisao_roda_aqui_e_o_pedido_de_mudanca_volta_a_mesma_tarefa() {
    let s = Scene::new();
    std::fs::write(s.dir.path().join("vereditos"), "reprova\n").unwrap();
    let (mut m, run, id) = one(
        &s,
        "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça, review: {agent: claude}}\n  - {id: b, agent: claude, permission: full, prompt: veja}\n",
    );
    m.finish(&s.mgr, id, &[("a.txt", "a")], "primeira");
    m.pump(&s.mgr);
    s.until("a revisão pedir mudanças", || s.row(run, "a").review.is_some_and(|r| r.phase == ReviewPhase::Fixing)).await;
    let reviewer = s.mgr.get_task(s.row(run, "a").review.unwrap().task.unwrap()).unwrap();
    assert_eq!(reviewer.spec.cwd, s.owner(run, "a").worktree.unwrap().dir, "lê o que chegou, e não a worktree de lá");
    // A cópia ainda mostra a resposta de antes: ela não é a correção.
    m.sync(&s.mgr);
    s.mgr.sweep_remote_steps();
    assert_eq!((s.phase(run, "a"), s.row(run, "a").status), (StepRemotePhase::Running, WorkflowStepStatus::Running));
    assert!(m.serve(&s.mgr));
    assert!(m.tasks[&id].messages[0].contains("lista vazia"), "{:?}", m.tasks[&id].messages);
    m.sync(&s.mgr);
    assert_eq!(s.phase(run, "a"), StepRemotePhase::Running, "o turno novo ainda roda");
    let tip = m.finish(&s.mgr, id, &[("conserto.txt", "certo")], "consertei");
    m.pump(&s.mgr);
    let done = s.finished(run).await;
    assert_eq!(done.run.status, WorkflowRunStatus::Succeeded, "{done:#?}");
    let row = s.row(run, "a");
    assert_eq!((row.output.as_deref(), row.review.unwrap().rounds, m.tasks.len()), (Some("consertei"), 1, 1));
    assert_eq!(s.head(run, "a"), tip);
    assert!(s.row(run, "b").output.unwrap().contains("conserto.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_maquina_pode_reescrever_o_que_ja_entregou() {
    let s = Scene::new();
    std::fs::write(s.dir.path().join("vereditos"), "reprova\n").unwrap();
    let (mut m, run, id) = one(&s, "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça, review: {agent: claude}}\n");
    m.finish(&s.mgr, id, &[("a.txt", "a")], "primeira");
    m.pump(&s.mgr);
    s.until("a revisão pedir mudanças", || s.row(run, "a").review.is_some_and(|r| r.phase == ReviewPhase::Fixing)).await;
    m.pump(&s.mgr);
    let base = m.tasks[&id].spec.base_sha.clone().unwrap();
    m.tasks.get_mut(&id).unwrap().tip = commit_on(&m.repo, &base, &[("outro.txt", "outro")], "refeito");
    m.finish(&s.mgr, id, &[], "refiz");
    m.pump(&s.mgr);
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    let dir = PathBuf::from(s.owner(run, "a").worktree.unwrap().path);
    assert!(dir.join("outro.txt").exists() && !dir.join("a.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pessoa_manda_refazer_e_quem_depende_roda_de_novo() {
    let s = Scene::new();
    let (mut m, run, first) = one(
        &s,
        "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça}\n  - {id: ok, type: confirm, message: Pode?, reviews: a}\n  - {id: b, agent: claude, permission: full, prompt: veja}\n",
    );
    m.finish(&s.mgr, first, &[("a.txt", "a")], "primeira");
    m.pump(&s.mgr);
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::WaitingHuman);
    let holder = s.owner(run, "a").id;
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Redo("troque o nome".into())).unwrap();
    assert_eq!((s.row(run, "a").round, s.row(run, "ok").status), (1, WorkflowStepStatus::Pending));
    m.pump(&s.mgr);
    let second = s.there(run, "a");
    assert_ne!(first, second);
    let asked = &m.tasks[&second].spec;
    assert!(asked.prompt.contains("troque o nome") && asked.prompt.contains("versão anterior"), "{}", asked.prompt);
    assert_eq!(asked.base_sha.as_ref(), Some(&m.tasks[&first].tip), "parte do que a primeira entregou");
    m.finish(&s.mgr, second, &[("a.txt", "outro nome")], "segunda");
    m.pump(&s.mgr);
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None)).unwrap();
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    assert_eq!((s.owner(run, "a").id, s.holders(run)), (holder, 1), "na mesma worktree");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_com_a_maquina_fora_do_ar_pede_uma_vez_e_diz_o_que_falta_confirmar() {
    let s = Scene::new();
    let (mut m, run, id) = one(&s, ONE);
    let cancelled = s.mgr.cancel_workflow_run(run).unwrap();
    assert_eq!(cancelled.status, WorkflowRunStatus::Cancelled);
    assert!(cancelled.error.as_deref().unwrap().contains("confirmar o cancelamento de `a`"), "{:?}", cancelled.error);
    assert!(cancelled.cause.is_none(), "só o texto diz tudo");
    let row = s.row(run, "a");
    assert_eq!(row.status, WorkflowStepStatus::Cancelled);
    assert!(row.remote.unwrap().waiting.is_some());
    assert_eq!(s.holders(run), 0);
    for _ in 0..3 {
        s.mgr.sweep_remote_steps();
    }
    let s = s.restart(&[&m]).await;
    assert_eq!(s.mgr.remote_task(id).unwrap().unwrap().pending.len(), 1, "um cancelamento só");
    m.pump(&s.mgr);
    assert_eq!((m.cancels, m.tasks[&id].task.status), (1, TaskStatus::Cancelled));
    let run = s.detail(run).run;
    assert_eq!((run.error.as_deref(), run.cause.is_some()), (Some("cancelada pelo usuário"), true), "confirmado, o aviso sai");
    assert_eq!(s.mgr.sweep_remote_steps(), 0, "nada mais a esperar");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_antes_de_o_pedido_sair_nao_manda_nada() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    // Com o código ainda indo.
    let run = s.start(ONE);
    s.mgr.cancel_workflow_run(run).unwrap();
    assert!(m.code(&s.mgr).is_none() && !m.serve(&s.mgr));
    // Com o pedido na fila.
    let run = s.start(ONE);
    m.code(&s.mgr).unwrap();
    s.mgr.cancel_workflow_run(run).unwrap();
    assert!(!m.serve(&s.mgr));
    assert_eq!(s.error(run), "cancelada pelo usuário");
    assert_eq!(s.holders(run), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_execucao_que_falha_para_a_outra_maquina() {
    let s = Scene::new();
    let (mut x, mut y) = (s.machine("x"), s.machine("y"));
    let run = s.start(
        "steps:\n  - {id: a, agent: claude, machine: x, permission: full, prompt: um, needs: []}\n  - {id: b, agent: claude, machine: y, permission: full, prompt: dois, needs: []}\n",
    );
    x.pump(&s.mgr);
    y.pump(&s.mgr);
    x.change(&s.mgr, s.there(run, "a"), |task| (task.status, task.summary) = (TaskStatus::Failed, Some("quebrou".into())));
    assert!(s.row(run, "a").error.unwrap().contains("quebrou"));
    assert_eq!(s.row(run, "b").status, WorkflowStepStatus::Cancelled);
    y.pump(&s.mgr);
    assert_eq!(y.cancels, 1);
    assert!(!s.error(run).contains("confirmar"), "{}", s.error(run));
}

#[tokio::test(flavor = "multi_thread")]
async fn sem_resposta_o_passo_espera_a_pessoa_e_segue_o_envio_novo() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    let run = s.start(ONE);
    m.code(&s.mgr).unwrap();
    let lost = s.there(run, "a");
    s.mgr.remote_outgoing(m.source, &Default::default()).unwrap().unwrap();
    m.enroll(&s.mgr);
    assert_eq!(s.mgr.remote_task(lost).unwrap().unwrap().delivery, RemoteDelivery::Unsure);
    assert_eq!(s.row(run, "a").question, Some(lost), "a pessoa decide");
    assert!(s.detail(run).run.waiting_since.is_some(), "com o prazo parado");
    let new = s.mgr.remote_resolve(lost, true).unwrap().unwrap();
    for id in [lost, new] {
        let of = s.mgr.remote_task(id).unwrap().unwrap().workflow.expect("é de um passo");
        assert_eq!((of.run, of.step.as_str()), (run, "a"));
    }
    assert_eq!((s.there(run, "a"), s.row(run, "a").question), (new, None));
    assert!(s.detail(run).run.waiting_since.is_none());
    m.pump(&s.mgr);
    m.finish(&s.mgr, new, &[("a.txt", "a")], "ok");
    m.pump(&s.mgr);
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Succeeded);

    // Encerrada sem reenviar, a execução para, como quando a tarefa é cancelada.
    let run = s.start(ONE);
    m.code(&s.mgr).unwrap();
    s.mgr.remote_outgoing(m.source, &Default::default()).unwrap().unwrap();
    m.enroll(&s.mgr);
    s.mgr.remote_resolve(s.there(run, "a"), false).unwrap().unwrap();
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Cancelled);
}

#[tokio::test(flavor = "multi_thread")]
async fn um_pedido_dado_por_perdido_que_apareceu_rodando_e_cancelado() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    let run = s.start(ONE);
    m.code(&s.mgr).unwrap();
    let Some(RemoteOutgoing::Create { id, spec }) = s.mgr.remote_outgoing(m.source, &Default::default()).unwrap() else { panic!("sem pedido") };
    m.create(id, *spec);
    s.mgr.remote_rejected(m.source, id, "o projeto fechou").unwrap();
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Failed);
    m.sync(&s.mgr);
    m.pump(&s.mgr);
    assert_eq!(m.cancels, 1, "não fica uma tarefa órfã rodando");
}

#[tokio::test(flavor = "multi_thread")]
async fn projeto_fechado_espera_e_maquina_removida_falha() {
    let s = Scene::new();
    let (mut m, run, id) = one(&s, ONE);
    m.commit(id, &[("a.txt", "a")]);
    m.tasks.get_mut(&id).unwrap().task.status = TaskStatus::Review;
    m.sync_without(&s.mgr, &[id]);
    let remote = s.row(run, "a").remote.unwrap();
    assert!(remote.waiting.unwrap().contains("não está liberado"), "diz por que espera");
    assert!(s.mgr.code_next(m.source, &Default::default()).unwrap().is_none());
    m.sync(&s.mgr);
    assert_eq!(s.phase(run, "a"), StepRemotePhase::Receiving);
    m.sync_without(&s.mgr, &[id]);
    assert!(s.mgr.code_next(m.source, &Default::default()).unwrap().is_none(), "nem pede o que seria recusado");
    let mut bus = s.mgr.subscribe();
    m.sync(&s.mgr);
    assert!(s.row(run, "a").remote.unwrap().waiting.is_none() && s.mgr.code_next(m.source, &Default::default()).unwrap().is_some());
    let mut woke = false;
    while let Ok(message) = bus.try_recv() {
        woke |= matches!(message, av_core::BusMessage::WorkflowRunChanged { run: changed, .. } if changed == run);
    }
    assert!(woke, "liberado de novo, a ligação é acordada para buscar");
    m.sync_without(&s.mgr, &[id]);
    s.mgr.remove_machine(m.source.machine).unwrap();
    assert!(s.error(run).contains("foi removida"), "{}", s.error(run));

    // Também com o código ainda indo, sem tarefa nenhuma na máquina.
    let other = s.machine("perto");
    let run = s.start(ONE);
    s.mgr.remove_machine(other.source.machine).unwrap();
    assert!(s.error(run).contains("foi removida"), "{}", s.error(run));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tarefa_apagada_falha_o_passo() {
    let s = Scene::new();
    let (_m, run, id) = one(&s, ONE);
    s.mgr.remote_delete(id, true).unwrap().unwrap();
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Failed);
    assert!(s.error(run).contains("apagada"), "{}", s.error(run));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pergunta_de_longe_para_o_prazo_ate_a_resposta() {
    let s = Scene::new();
    let (mut m, run, id) = one(&s, "limits:\n  max_duration: 1h\nsteps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça}\n");
    m.change(&s.mgr, id, |task| task.waiting = Some(av_core::model::WaitReason::Permission));
    assert_eq!(s.row(run, "a").question, Some(id), "a confirmação da CLI");
    assert!(s.detail(run).run.waiting_since.is_some());
    m.change(&s.mgr, id, |task| task.waiting = None);
    assert!(s.row(run, "a").question.is_none() && s.detail(run).run.waiting_since.is_none());
    m.change(&s.mgr, id, |task| (task.status, task.asking, task.summary) = (TaskStatus::Review, true, Some("Azul ou verde?".into())));
    assert_eq!((s.row(run, "a").question, s.row(run, "a").status), (Some(id), WorkflowStepStatus::Running), "quem perguntou não acabou");
    assert!(s.detail(run).run.waiting_since.is_some());
    s.mgr.remote_act(id, Uuid::new_v4(), &RemoteAction::Message { text: "azul".into() }).unwrap().unwrap();
    m.pump(&s.mgr);
    assert!(s.row(run, "a").question.is_none() && s.detail(run).run.waiting_since.is_none(), "a resposta religa o prazo");
    m.finish(&s.mgr, id, &[("a.txt", "azul")], "azul");
    m.pump(&s.mgr);
    assert_eq!(s.row(run, "a").output.as_deref(), Some("azul"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resposta_fora_do_formato_e_pedida_de_novo_e_a_antiga_nao_conta() {
    let s = Scene::new();
    let (mut m, run, id) = one(&s, "steps:\n  - {id: a, agent: claude, machine: perto, prompt: responda, output: {format: json}}\n");
    assert!(s.row(run, "a").worktrees.is_empty() && s.holders(run) == 0, "só leitura não ganha worktree");
    m.finish(&s.mgr, id, &[], "em prosa");
    assert_eq!((s.phase(run, "a"), s.row(run, "a").corrections), (StepRemotePhase::Running, 1), "sem código a buscar, o passo segue");
    for _ in 0..3 {
        m.sync(&s.mgr);
        s.mgr.sweep_remote_steps();
    }
    assert_eq!(s.row(run, "a").corrections, 1, "a mesma resposta não é lida duas vezes");
    // Com o pedido ainda na fila, o turno que aparece é de outra mensagem, e não a resposta a ele.
    m.change(&s.mgr, id, |task| (task.turns, task.summary) = (2, Some("outra conversa".into())));
    assert_eq!(s.row(run, "a").corrections, 1);
    m.pump(&s.mgr);
    assert_eq!(m.tasks[&id].messages.len(), 1);
    m.finish(&s.mgr, id, &[], "{\"ok\": 1}");
    assert_eq!(s.row(run, "a").output_json, Some(serde_json::json!({ "ok": 1 })));

    // A máquina confirma a mensagem sem dizer o estado: a cópia ainda é a da resposta antiga.
    let run = s.start("steps:\n  - {id: a, agent: claude, machine: perto, prompt: responda, output: {format: json}}\n");
    m.pump(&s.mgr);
    let id = s.there(run, "a");
    m.finish(&s.mgr, id, &[], "em prosa");
    let Some(RemoteOutgoing::Act { action_id, task_id, .. }) = s.mgr.remote_outgoing(m.source, &Default::default()).unwrap() else { panic!("sem mensagem") };
    s.mgr.remote_settled(m.source, action_id, &RemoteOutcome::Done { task_id, task: None, rev: None }).unwrap();
    s.mgr.sweep_remote_steps();
    assert_eq!((s.row(run, "a").corrections, s.phase(run, "a")), (1, StepRemotePhase::Running));
    m.change(&s.mgr, id, |task| (task.turns, task.summary) = (2, Some("{\"ok\": 2}".into())));
    assert_eq!(s.row(run, "a").output_json, Some(serde_json::json!({ "ok": 2 })));

    // A mensagem que não chega falha o passo, sem esperar para sempre.
    let run = s.start("steps:\n  - {id: a, agent: claude, machine: perto, prompt: responda, output: {format: json}}\n");
    m.pump(&s.mgr);
    m.finish(&s.mgr, s.there(run, "a"), &[], "em prosa");
    let Some(RemoteOutgoing::Act { action_id, .. }) = s.mgr.remote_outgoing(m.source, &Default::default()).unwrap() else { panic!("sem mensagem") };
    s.mgr.remote_settled(m.source, action_id, &RemoteOutcome::Refused("sem permissão para conversar".into())).unwrap();
    assert!(s.error(run).contains("sem permissão para conversar"), "{}", s.error(run));
}

#[tokio::test(flavor = "multi_thread")]
async fn o_prazo_do_passo_e_contado_pelo_que_a_maquina_confirma_e_o_retry_abre_outra() {
    let s = Scene::new();
    let (mut m, run, first) = one(
        &s,
        "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça, timeout: 1s, retry: {max: 1, wait: 1s}}\n",
    );
    m.sync(&s.mgr);
    let since = s.row(run, "a").remote.unwrap().since.expect("o turno corre");
    s.until("passar do prazo", || chrono::Utc::now() > since + chrono::Duration::milliseconds(1100)).await;
    s.mgr.sweep_remote_steps();
    assert_eq!(s.row(run, "a").attempt, 0, "sem a máquina dizer que ainda roda, o turno pode ter acabado");
    m.quiet_sync(&s.mgr);
    // Uma confirmação sem novidade não chega pelo gancho: quem vê é a varredura.
    s.mgr.sweep_remote_steps();
    assert_eq!((s.row(run, "a").attempt, s.holders(run)), (1, 0));
    m.pump(&s.mgr);
    assert_eq!(m.cancels, 1, "a primeira para");
    s.until("a segunda tentativa começar", || s.row(run, "a").remote.is_some()).await;
    m.pump(&s.mgr);
    let second = s.there(run, "a");
    assert_ne!(first, second);
    m.finish(&s.mgr, second, &[("a.txt", "a")], "ok");
    m.pump(&s.mgr);
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Succeeded);
    let spent = s.mgr.workflow_run_report(run).unwrap().usage;
    assert_eq!(spent[0].cost_usd, Some(0.5), "a tentativa que não serviu também custou");
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_turno_novo_pode_ser_cancelado_de_novo() {
    let s = Scene::new();
    std::fs::write(s.dir.path().join("vereditos"), "reprova\n").unwrap();
    let (mut m, run, id) = one(
        &s,
        "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça, timeout: 1s, review: {agent: claude}}\n",
    );
    m.finish(&s.mgr, id, &[("a.txt", "a")], "primeira");
    m.pump(&s.mgr);
    s.until("a revisão pedir mudanças", || s.row(run, "a").review.is_some_and(|r| r.phase == ReviewPhase::Fixing)).await;
    m.pump(&s.mgr);
    m.sync(&s.mgr);
    let since = s.row(run, "a").remote.unwrap().since.expect("a correção corre");
    s.until("passar do prazo", || chrono::Utc::now() > since + chrono::Duration::milliseconds(1100)).await;
    m.quiet_sync(&s.mgr);
    s.mgr.sweep_remote_steps();
    assert!(s.row(run, "a").ask.is_some(), "a correção passou do prazo, e a pessoa decide");
    m.pump(&s.mgr);
    assert_eq!(m.cancels, 1);
    s.mgr.answer_workflow(run, "a", ConfirmAnswer::Redo("tente de novo".into())).unwrap();
    m.pump(&s.mgr);
    assert_eq!(m.tasks[&id].task.status, TaskStatus::Running, "o turno da pessoa roda");
    s.mgr.cancel_workflow_run(run).unwrap();
    m.pump(&s.mgr);
    assert_eq!((m.cancels, m.tasks[&id].task.status), (2, TaskStatus::Cancelled), "o primeiro cancelamento não vale por este");
    for _ in 0..3 {
        s.mgr.sweep_remote_steps();
    }
    m.pump(&s.mgr);
    assert_eq!((m.cancels, s.mgr.sweep_remote_steps()), (2, 0), "e não se repete");
}

/// A pessoa escreve na conversa da outra máquina, pelo central.
fn say(s: &Scene, id: Uuid, text: &str) {
    s.mgr.remote_act(id, Uuid::new_v4(), &RemoteAction::Message { text: text.into() }).unwrap().unwrap();
}

/// Um passo com o primeiro turno entregue e a revisão aberta, que só responde quando `vereditos.espera` sair.
async fn in_review(s: &Scene, verdicts: &str) -> (FakeMachine, Uuid, Uuid, PathBuf) {
    std::fs::write(s.dir.path().join("vereditos"), verdicts).unwrap();
    let hold = s.dir.path().join("vereditos.espera");
    std::fs::write(&hold, "").unwrap();
    let (mut m, run, id) = one(s, "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça, review: {agent: claude}}\n");
    m.finish(&s.mgr, id, &[("a.txt", "a")], "primeira");
    m.pump(&s.mgr);
    s.until("a revisão abrir", || s.row(run, "a").review.is_some_and(|r| r.task.is_some())).await;
    (m, run, id, hold)
}

#[tokio::test(flavor = "multi_thread")]
async fn o_que_a_pessoa_pede_durante_a_revisao_entra_antes_de_o_passo_acabar() {
    // O turno dela já acabou, ou ainda roda, quando a revisão responde, aprovando ou não.
    for (verdicts, ended) in [("", true), ("", false), ("reprova\n", true), ("reprova\n", false)] {
        let s = Scene::new();
        let (mut m, run, id, hold) = in_review(&s, verdicts).await;
        say(&s, id, "falta o b");
        m.pump(&s.mgr);
        let mut tip = None;
        if ended {
            tip = Some(m.finish(&s.mgr, id, &[("b.txt", "b")], "segunda"));
        }
        std::fs::remove_file(hold).unwrap();
        // Com o turno já acabado, a linha passa por `running` e pede a busca em seguida.
        let next = if ended { StepRemotePhase::Receiving } else { StepRemotePhase::Running };
        s.until("o passo voltar a esperar a máquina", || s.phase(run, "a") == next).await;
        let row = s.row(run, "a");
        assert_eq!((row.status, row.review.unwrap().rounds), (WorkflowStepStatus::Running, 0), "{verdicts:?} {ended}");
        let tip = tip.unwrap_or_else(|| m.finish(&s.mgr, id, &[("b.txt", "b")], "segunda"));
        m.pump(&s.mgr);
        assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
        let row = s.row(run, "a");
        assert_eq!((row.output.as_deref(), s.head(run, "a")), (Some("segunda"), tip));
        assert_eq!((row.review.unwrap().rounds, m.tasks[&id].messages.len()), (0, 1), "só a mensagem da pessoa chegou a quem fez");
        let reviews = s.mgr.list_tasks(100, None, &Default::default()).unwrap();
        let reviewer = reviews.iter().find(|t| t.meta.contains_key("workflow-run.review")).unwrap();
        assert_eq!(reviewer.turns, 2, "o trabalho novo também foi conferido");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mensagem_que_ainda_nao_saiu_tambem_segura_o_passo_e_dispensada_o_solta() {
    let s = Scene::new();
    let (mut m, run, id, hold) = in_review(&s, "").await;
    say(&s, id, "falta o b");
    std::fs::remove_file(hold).unwrap();
    s.until("o passo voltar a esperar a máquina", || s.row(run, "a").remote.unwrap().phase != StepRemotePhase::Done).await;
    let s = s.restart(&[&m]).await;
    assert_eq!(s.row(run, "a").status, WorkflowStepStatus::Running);
    let action = s.mgr.remote_task(id).unwrap().unwrap().pending[0].id;
    s.mgr.remote_dismiss(id, action).unwrap().unwrap();
    m.pump(&s.mgr);
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    assert_eq!(s.row(run, "a").output.as_deref(), Some("primeira"));
}

#[tokio::test(flavor = "multi_thread")]
async fn o_turno_pedido_durante_a_revisao_que_falha_falha_o_passo_como_aqui() {
    let s = Scene::new();
    let (mut m, run, id, hold) = in_review(&s, "").await;
    say(&s, id, "falta o b");
    m.pump(&s.mgr);
    std::fs::remove_file(hold).unwrap();
    s.until("o passo voltar a esperar a máquina", || s.row(run, "a").remote.unwrap().phase != StepRemotePhase::Done).await;
    m.change(&s.mgr, id, |task| (task.status, task.summary) = (TaskStatus::Failed, Some("quebrou".into())));
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Failed);
    assert!(s.row(run, "a").error.unwrap().contains("quebrou"));
    assert!(Path::new(&s.owner(run, "a").worktree.unwrap().path).is_dir(), "o trabalho de antes fica");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_aprovacao_da_pessoa_nao_conclui_com_o_agent_trabalhando_de_novo() {
    let s = Scene::new();
    let (mut m, run, id) = one(&s, "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça, review: {confirm: true}}\n");
    m.finish(&s.mgr, id, &[("a.txt", "a")], "primeira");
    m.pump(&s.mgr);
    assert!(s.row(run, "a").ask.is_some());
    say(&s, id, "falta o b");
    m.pump(&s.mgr);
    s.mgr.answer_workflow(run, "a", ConfirmAnswer::Approve(None)).unwrap();
    let row = s.row(run, "a");
    assert_eq!((row.status, row.ask.is_none(), row.remote.unwrap().phase), (WorkflowStepStatus::Running, true, StepRemotePhase::Running));
    assert_eq!(row.review.unwrap().phase, ReviewPhase::Fixing, "a tela diz que ele trabalha de novo");
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Running);
    let tip = m.finish(&s.mgr, id, &[("b.txt", "b")], "segunda");
    m.pump(&s.mgr);
    assert!(s.row(run, "a").ask.is_some(), "a pessoa vê o trabalho novo antes de aprovar");
    // Um turno que falha depois não prende a pessoa: ela decide com o que está aqui.
    say(&s, id, "e o c");
    m.pump(&s.mgr);
    s.mgr.answer_workflow(run, "a", ConfirmAnswer::Approve(None)).unwrap();
    m.change(&s.mgr, id, |task| (task.status, task.summary) = (TaskStatus::Failed, Some("quebrou".into())));
    assert!(s.row(run, "a").ask.is_some());
    s.mgr.answer_workflow(run, "a", ConfirmAnswer::Approve(None)).unwrap();
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Succeeded);
    assert_eq!((s.row(run, "a").output.as_deref(), s.head(run, "a")), (Some("segunda"), tip));
}

const PAIR: &str = "steps:
  - {id: a, agent: claude, machine: x, permission: full, prompt: um, needs: []}
  - {id: b, agent: claude, machine: y, permission: full, prompt: dois, needs: []}
  - {id: junta, agent: claude, permission: full, worktree: true, prompt: confira, needs: [a, b]}
";

/// Os dois passos de `PAIR` entregues, com `b` mudando `file`. `a` muda `base.txt`.
fn pair(s: &Scene, file: &str) -> (FakeMachine, FakeMachine, Uuid) {
    let (mut x, mut y) = (s.machine("x"), s.machine("y"));
    let run = s.start(PAIR);
    x.pump(&s.mgr);
    y.pump(&s.mgr);
    x.finish(&s.mgr, s.there(run, "a"), &[("base.txt", "de x")], "ok");
    y.finish(&s.mgr, s.there(run, "b"), &[(file, "de y")], "ok");
    x.pump(&s.mgr);
    y.pump(&s.mgr);
    (x, y, run)
}

fn later(s: &Scene, run: Uuid, step: &str) -> bool {
    s.row(run, step).remote.unwrap().later.is_some()
}

fn notice(s: &Scene, run: Uuid, step: &str) -> String {
    s.row(run, step).remote.unwrap().notice.unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn o_acerto_na_conversa_de_la_entra_na_execucao_retomada() {
    // A pessoa retoma com o agent ainda trabalhando, com o acerto a caminho, ou já aqui.
    for moment in ["trabalhando", "a caminho", "aqui"] {
        let s = Scene::new();
        let (_x, mut y, run) = pair(&s, "base.txt");
        assert!(s.error(run).contains("base.txt"), "{}", s.error(run));
        let (b, ended) = (s.there(run, "b"), s.detail(run).run);
        say(&s, b, "acerte o conflito");
        y.pump(&s.mgr);
        let fix = |y: &mut FakeMachine| y.finish(&s.mgr, b, &[("base.txt", "de x"), ("b.txt", "1")], "acertei");
        let mut tip = None;
        if moment != "trabalhando" {
            tip = Some(fix(&mut y));
            assert!(later(&s, run, "b"), "a busca fica gravada");
            let refused = s.mgr.merge_worktree(s.owner(run, "b").id).await.unwrap_err().to_string();
            assert!(refused.contains("`b`") && refused.contains("`y`"), "não mescla a versão antiga: {refused}");
        }
        if moment == "aqui" {
            y.pump(&s.mgr);
            assert_eq!(Some(s.head(run, "b")), tip);
        }
        let row = s.row(run, "b");
        assert_eq!((row.status, row.output.as_deref()), (WorkflowStepStatus::Succeeded, Some("ok")), "o passo continua como acabou");
        assert_eq!(s.detail(run).run, ended, "a execução não reabre");
        let again = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap().id;
        if moment != "aqui" {
            let why = s.row(again, "junta").waiting.unwrap_or_default();
            assert!(why.contains("`b`") && why.contains("`y`"), "{moment}: diz o que espera: {why:?}");
        }
        let tip = tip.unwrap_or_else(|| fix(&mut y));
        y.pump(&s.mgr);
        let done = s.finished(again).await;
        assert_eq!(done.run.status, WorkflowRunStatus::Succeeded, "{moment}: {done:#?}");
        assert!(s.row(again, "junta").output.unwrap().split(' ').any(|file| file == "b.txt"));
        assert_eq!(s.row(again, "b").remote.unwrap().tip, Some(tip));
        assert!(!later(&s, run, "b") && !later(&s, again, "b"));
        assert_eq!(s.mgr.sweep_remote_steps(), 0);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn o_que_se_pede_depois_do_fim_chega_a_worktree_mesmo_com_quedas_no_meio() {
    let s = Scene::new();
    let (mut m, run, id) = one(&s, ONE);
    m.finish(&s.mgr, id, &[("a.txt", "a")], "ok");
    m.pump(&s.mgr);
    let ended = s.detail(run).run;
    assert_eq!(ended.status, WorkflowRunStatus::Succeeded);
    say(&s, id, "e o b");
    m.pump(&s.mgr);
    let refused = s.mgr.merge_worktree(s.owner(run, "a").id).await.unwrap_err().to_string();
    assert!(refused.contains("voltou a trabalhar"), "{refused}");
    let tip = m.finish(&s.mgr, id, &[("b.txt", "b")], "fiz o b");
    let s = s.restart(&[&m]).await;
    assert!(later(&s, run, "a"));
    let job = m_next(&s, &m);
    m.carry(&job);
    // Os commits vieram, e o daemon caiu antes de entregá-los.
    let s = s.restart(&[&m]).await;
    m.pump(&s.mgr);
    assert_eq!((s.head(run, "a"), later(&s, run, "a")), (tip, false));
    assert_eq!((s.detail(run).run, s.row(run, "a").output.as_deref()), (ended, Some("ok")));
    assert!(m.code(&s.mgr).is_none() && notice(&s, run, "a").is_empty());
    let merged = s.mgr.merge_worktree(s.owner(run, "a").id).await.unwrap();
    assert_eq!(merged.status, TaskStatus::Completed);
    assert!(s.folder().join("b.txt").exists());
    // Daqui em diante não há mais onde receber.
    say(&s, id, "e o c");
    m.pump(&s.mgr);
    m.finish(&s.mgr, id, &[("c.txt", "c")], "fiz o c");
    assert!(m.code(&s.mgr).is_none() && !later(&s, run, "a"));
    assert!(notice(&s, run, "a").contains("já foi encerrada"), "{}", notice(&s, run, "a"));
}

#[tokio::test(flavor = "multi_thread")]
async fn o_que_foi_mexido_aqui_nunca_e_trocado_pelo_que_veio_depois() {
    // Antes de o turno acabar, e com os commits já a caminho.
    for before in [true, false] {
        let s = Scene::new();
        let (mut m, run, id) = one(&s, ONE);
        m.finish(&s.mgr, id, &[("a.txt", "a")], "ok");
        m.pump(&s.mgr);
        let (head, dir) = (s.head(run, "a"), PathBuf::from(s.owner(run, "a").worktree.unwrap().path));
        say(&s, id, "e o b");
        m.pump(&s.mgr);
        if before {
            std::fs::write(dir.join("a.txt"), "da pessoa").unwrap();
        }
        m.finish(&s.mgr, id, &[("b.txt", "b")], "fiz o b");
        if !before {
            assert!(later(&s, run, "a"));
            std::fs::write(dir.join("a.txt"), "da pessoa").unwrap();
        }
        assert_eq!(m.code(&s.mgr).is_some(), !before, "com a pasta mexida, nem busca");
        assert_eq!((s.head(run, "a"), std::fs::read_to_string(dir.join("a.txt")).unwrap()), (head, "da pessoa".into()));
        let notice = notice(&s, run, "a");
        assert!(notice.contains("não voltou") && notice.contains("feitos aqui"), "{notice}");
        assert!(!later(&s, run, "a") && !dir.join("b.txt").exists());
        for _ in 0..3 {
            s.mgr.sweep_remote_steps();
        }
        assert!(m.code(&s.mgr).is_none(), "não insiste");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_entrega_de_depois_espera_quem_trabalha_na_mesma_worktree() {
    let s = Scene::new();
    let (mut x, mut y) = (s.machine("x"), s.machine("y"));
    let run = s.start(
        "steps:
  - {id: a, agent: claude, machine: x, permission: full, prompt: faça}
  - {id: b, agent: claude, machine: y, prompt: leia}
  - {id: c, agent: claude, permission: full, prompt: siga}
",
    );
    x.pump(&s.mgr);
    let a = s.there(run, "a");
    let first = x.finish(&s.mgr, a, &[("a.txt", "a")], "ok");
    x.pump(&s.mgr);
    y.pump(&s.mgr);
    assert_eq!(s.phase(run, "b"), StepRemotePhase::Running);
    say(&s, a, "mais um");
    x.pump(&s.mgr);
    let second = x.finish(&s.mgr, a, &[("mais.txt", "1")], "fiz");
    x.pump(&s.mgr);
    assert_eq!((s.head(run, "a"), later(&s, run, "a")), (first, true), "b ainda lê o que estava lá");
    y.finish(&s.mgr, s.there(run, "b"), &[], "li");
    let done = s.finished(run).await;
    assert_eq!(done.run.status, WorkflowRunStatus::Succeeded, "{done:#?}");
    assert_eq!(s.head(run, "a"), second);
    assert!(s.row(run, "c").output.unwrap().contains("mais.txt"), "c parte do que veio depois");
}

/// A correção pedida pela revisão pronta para voltar, com a pasta daqui no estado em que a revisão a deixou.
async fn fixing(s: &Scene) -> (FakeMachine, Uuid, Uuid, PathBuf) {
    std::fs::write(s.dir.path().join("vereditos"), "reprova\n").unwrap();
    let (mut m, run, id) = one(s, "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça, review: {agent: claude}}\n");
    m.finish(&s.mgr, id, &[("a.txt", "a")], "primeira");
    m.pump(&s.mgr);
    s.until("a revisão pedir mudanças", || s.row(run, "a").review.is_some_and(|r| r.phase == ReviewPhase::Fixing)).await;
    m.pump(&s.mgr);
    let dir = PathBuf::from(s.owner(run, "a").worktree.unwrap().path);
    (m, run, id, dir)
}

#[tokio::test(flavor = "multi_thread")]
async fn o_que_a_revisao_deixou_solto_sai_da_frente_e_fica_guardado() {
    let s = Scene::new();
    std::fs::write(s.dir.path().join("vereditos.suja"), "").unwrap();
    let (mut m, run, id, dir) = fixing(&s).await;
    assert_eq!(std::fs::read_to_string(dir.join("base.txt")).unwrap(), "revisor\n");
    let tip = m.finish(&s.mgr, id, &[("base.txt", "corrigido")], "corrigi");
    m.pump(&s.mgr);
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    assert_eq!((s.head(run, "a"), std::fs::read_to_string(dir.join("base.txt")).unwrap()), (tip, "corrigido".into()));
    assert!(!dir.join("sobra").exists());
    let notice = notice(&s, run, "a");
    assert!(notice.contains("base.txt") && notice.contains("sobra/novo.txt"), "{notice}");
    let repo = git2::Repository::open(s.folder()).unwrap();
    let refs: Vec<git2::Reference> = repo.references_glob("refs/agent-vision/revisao/*").unwrap().flatten().collect();
    let kept = refs[0].peel_to_commit().unwrap();
    assert!(refs.len() == 1 && notice.contains(&kept.id().to_string()[..12]), "{notice}");
    for (file, text) in [("base.txt", "revisor\n"), ("sobra/novo.txt", "lixo\n")] {
        let blob = kept.tree().unwrap().get_path(Path::new(file)).unwrap().to_object(&repo).unwrap().peel_to_blob().unwrap();
        assert_eq!(blob.content(), text.as_bytes(), "nada se perde");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn o_que_a_pessoa_mudou_na_pasta_fica_e_a_pergunta_diz_onde() {
    // Com a pasta limpa pela revisão, e por cima do que a revisão deixou.
    for dirty in [false, true] {
        let s = Scene::new();
        if dirty {
            std::fs::write(s.dir.path().join("vereditos.suja"), "").unwrap();
        }
        let (mut m, run, id, dir) = fixing(&s).await;
        std::fs::write(dir.join("base.txt"), "da pessoa").unwrap();
        m.finish(&s.mgr, id, &[("base.txt", "corrigido")], "corrigi");
        m.pump(&s.mgr);
        let ask = s.row(run, "a").ask.expect("a pessoa decide").message;
        assert!(ask.contains("base.txt") && ask.contains(dir.to_str().unwrap()), "{ask}");
        assert_eq!(std::fs::read_to_string(dir.join("base.txt")).unwrap(), "da pessoa");
        // Resolvido na pasta, refazer funciona.
        std::fs::write(dir.join("base.txt"), "base\n").unwrap();
        s.mgr.answer_workflow(run, "a", ConfirmAnswer::Redo("de novo".into())).unwrap();
        m.pump(&s.mgr);
        let tip = m.finish(&s.mgr, id, &[("c.txt", "c")], "pronto");
        m.pump(&s.mgr);
        assert_eq!(s.head(run, "a"), tip, "sujeira da revisão: {dirty}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_varredura_bate_sozinha_e_uma_tentativa_sobrevive_a_queda() {
    let s = Scene::new();
    s.mgr.set_remote_sweep(Duration::from_millis(50));
    let (mut m, run, _) = one(
        &s,
        "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça, timeout: 1s, retry: {max: 1, wait: 600s}}\n",
    );
    m.sync(&s.mgr);
    let since = s.row(run, "a").remote.unwrap().since.unwrap();
    s.until("passar do prazo", || chrono::Utc::now() > since + chrono::Duration::milliseconds(1100)).await;
    m.quiet_sync(&s.mgr);
    s.until("a varredura ver o prazo", || s.row(run, "a").attempt == 1).await;
    // A espera do `retry` se perdeu com o daemon: a tentativa abre na subida.
    let s = s.restart(&[&m]).await;
    s.until("a segunda tentativa começar", || s.row(run, "a").remote.is_some()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn antes_de_comecar_diz_o_que_falta_na_maquina() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    let twin = s.machine("gemea");
    let also = s.machine("gemea");
    let step = |fields: &str| format!("steps:\n  - {{id: a, prompt: faça, {fields}}}\n");
    let refused = |body: String, expected: &str| {
        s.global("longe", &body);
        let error = s.try_start("longe", &[]).unwrap_err();
        assert!(error.contains(expected), "esperava `{expected}`: {error}");
        assert!(s.mgr.workflow_runs(&Default::default()).unwrap().is_empty(), "nada começa");
    };
    refused(step("agent: claude, machine: longe"), "nenhuma máquina deste central se chama `longe`");
    refused(step("agent: claude, machine: gemea"), "serve para 2 máquinas");
    refused(step("agent: claude, machine: perto, machine_project: outro"), "não libera o projeto `outro`");
    refused(step("agent: codex, machine: perto"), "não tem o Codex");
    refused(step("agent: claude, model: fraco, machine: perto"), "não tem o modelo `fraco`");
    refused(step("preset: daqui, machine: perto"), "não tem o preset `daqui`");
    m.project().full = false;
    m.publish(&s.mgr);
    refused(step("agent: claude, machine: perto, permission: full"), "só leitura");
    m.project().permissions = vec![RemotePermission::Review];
    m.publish(&s.mgr);
    refused(step("agent: claude, machine: perto"), "precisa liberar `talk` e `code`");
    (m.project().permissions, m.project().git) = (vec![RemotePermission::Talk, RemotePermission::Code], false);
    m.publish(&s.mgr);
    refused(step("agent: claude, machine: perto"), "não tem um repositório git");

    // Pelo id, pelo começo dele, e com o modelo e o preset de lá. Ninguém precisa estar ligado.
    (m.project().git, m.project().name) = (true, "de lá".into());
    m.publish(&s.mgr);
    let id = twin.source.machine.to_string();
    assert_ne!(twin.source.machine, also.source.machine);
    refused(step(&format!("level: strong, machine: {id}")), "não tem o modelo");
    let mut levels = s.mgr.model_levels().unwrap();
    (levels.strong.agent, levels.strong.model, levels.strong.effort) = (AgentKind::ClaudeCode, Some("forte".into()), None);
    s.mgr.save_model_levels(levels).unwrap();
    for body in [
        step(&format!("agent: claude, model: forte, machine: {id}")),
        step(&format!("level: strong, machine: \"{}\"", &id[..13])),
        step("preset: de lá, machine: PERTO, machine_project: de lá"),
    ] {
        s.global("longe", &body);
        let run = s.try_start("longe", &[]).unwrap();
        assert_eq!(s.phase(run, "a"), StepRemotePhase::Sending);
        s.mgr.cancel_workflow_run(run).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_maquina_vem_de_uma_entrada_e_vazia_roda_aqui() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    s.global(
        "escolhe",
        "inputs:\n  - {id: onde}\nsteps:\n  - {id: a, agent: claude, machine: \"{{ inputs.onde }}\", permission: full, prompt: \"GRAVE:a.txt=1 \"}\n",
    );
    let run = s.try_start("escolhe", &[]).unwrap();
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    let row = s.row(run, "a");
    assert!(row.remote.is_none() && row.worktrees.is_empty() && s.folder().join("a.txt").exists(), "como sem o campo, na pasta do projeto");
    let run = s.try_start("escolhe", &[("onde", "perto")]).unwrap();
    // A escolha é a do começo: um reinício não a perde.
    let s = s.restart(&[&m]).await;
    m.pump(&s.mgr);
    let id = s.there(run, "a");
    m.finish(&s.mgr, id, &[("b.txt", "b")], "ok");
    m.pump(&s.mgr);
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Succeeded);
    assert!(!s.folder().join("b.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn o_laco_roda_cada_item_la_e_uma_falha_para_os_outros() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    let body = "limits:\n  max_parallel: 4\nsteps:\n  - {id: lista, agent: claude, machine: perto, prompt: liste, output: {format: json}, outputs: {partes: {type: list}}}\n  - id: a\n    agent: claude\n    machine: perto\n    permission: full\n    prompt: \"faça {{ item }}\"\n    for_each: \"{{ steps.lista.outputs.partes }}\"\n    max_items: 5\n    parallel: 2\n";
    let run = s.start(body);
    m.pump(&s.mgr);
    m.finish(&s.mgr, s.there(run, "lista"), &[], "{\"partes\": [\"x\", \"y\", \"z\"]}");
    m.pump(&s.mgr);
    assert_eq!(s.row(run, "a[2]").status, WorkflowStepStatus::Pending, "dois de cada vez");
    for (key, file) in [("a[0]", "x.txt"), ("a[1]", "y.txt"), ("a[2]", "z.txt")] {
        m.finish(&s.mgr, s.there(run, key), &[(file, "1")], file);
        m.pump(&s.mgr);
    }
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Succeeded);
    assert_eq!(s.row(run, "a").worktrees.len(), 3);

    // A execução segue sem o laço, e mesmo assim os outros itens param.
    let run = s.start(&format!("{body}    on_error: continue\n"));
    m.pump(&s.mgr);
    m.finish(&s.mgr, s.there(run, "lista"), &[], "{\"partes\": [\"x\", \"y\"]}");
    m.pump(&s.mgr);
    m.change(&s.mgr, s.there(run, "a[0]"), |task| task.status = TaskStatus::Failed);
    assert_eq!((s.detail(run).run.status, s.row(run, "a[1]").status), (WorkflowRunStatus::Succeeded, WorkflowStepStatus::Cancelled));
    m.pump(&s.mgr);
    assert_eq!(m.cancels, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn o_passo_so_de_leitura_parte_do_projeto_e_avisa_o_que_ficou_de_fora() {
    let s = Scene::new();
    std::fs::write(s.folder().join("solto.txt"), "sem commit").unwrap();
    let (mut m, run, id) = one(&s, "steps:\n  - {id: a, agent: claude, machine: perto, prompt: leia}\n");
    let remote = s.row(run, "a").remote.unwrap();
    assert!(remote.notice.unwrap().contains("sem commit"));
    assert_eq!(s.holders(run), 0);
    m.finish(&s.mgr, id, &[], "li");
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Succeeded, "sem nada a receber");
}

#[tokio::test(flavor = "multi_thread")]
async fn depois_de_um_passo_daqui_continua_na_worktree_dele_com_o_que_estava_solto() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    let run = s.start(
        "steps:\n  - {id: antes, agent: claude, permission: full, worktree: true, prompt: \"GRAVE:antes.txt=1 \"}\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: siga}\n",
    );
    s.ended(run, "antes").await;
    s.until("o passo seguinte começar", || s.row(run, "a").remote.is_some()).await;
    assert_eq!((s.owner(run, "a").id, s.holders(run)), (s.owner(run, "antes").id, 0), "a mesma worktree, sem guardadora");
    m.pump(&s.mgr);
    let id = s.there(run, "a");
    let repo = git2::Repository::open(&m.repo).unwrap();
    let base = repo.find_commit(git2::Oid::from_str(m.tasks[&id].spec.base_sha.as_ref().unwrap()).unwrap()).unwrap();
    assert!(base.tree().unwrap().get_name("antes.txt").is_some(), "o que estava solto foi num commit");
    let tip = m.finish(&s.mgr, id, &[("a.txt", "a")], "ok");
    m.pump(&s.mgr);
    assert_eq!(s.head(run, "a"), tip);
}

const CONTRACT: &str = "  - {id: contrato, agent: claude, permission: full, worktree: true, needs: [], prompt: \"GRAVE:contrato.txt=v1 \"}\n";

#[tokio::test(flavor = "multi_thread")]
async fn sem_dizer_a_pasta_os_dois_trabalham_ao_mesmo_tempo_a_partir_do_contrato() {
    let s = Scene::new();
    let (mut x, mut y) = (s.machine("x"), s.machine("y"));
    let run = s.start(&format!(
        "steps:
{CONTRACT}  - {{id: api, agent: claude, machine: x, permission: full, prompt: um, needs: [contrato]}}
  - {{id: tela, agent: claude, machine: y, permission: full, prompt: dois, needs: [contrato]}}
  - {{id: junta, agent: claude, permission: full, worktree: true, prompt: confira, needs: [api, tela]}}
"
    ));
    s.until("os dois começarem", || ["api", "tela"].iter().all(|id| s.row(run, id).remote.is_some())).await;
    x.pump(&s.mgr);
    y.pump(&s.mgr);
    let contract = s.head(run, "contrato");
    for (machine, step) in [(&x, "api"), (&y, "tela")] {
        assert_eq!((s.phase(run, step), s.row(run, step).waiting), (StepRemotePhase::Running, None));
        assert_eq!(machine.tasks[&s.there(run, step)].spec.base_sha.as_ref(), Some(&contract), "{step} parte do contrato");
    }
    x.finish(&s.mgr, s.there(run, "api"), &[("api.txt", "1")], "ok");
    y.finish(&s.mgr, s.there(run, "tela"), &[("tela.txt", "1")], "ok");
    x.pump(&s.mgr);
    y.pump(&s.mgr);
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    assert!(s.row(run, "junta").output.unwrap().contains("api.txt base.txt contrato.txt tela.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn com_um_daqui_o_de_longe_parte_do_contrato_e_a_juncao_leva_os_dois() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    let run = s.start(&format!(
        "steps:
{CONTRACT}  - {{id: aqui, agent: claude, permission: full, prompt: \"GRAVE:aqui.txt=1 \", needs: [contrato]}}
  - {{id: longe, agent: claude, machine: perto, permission: full, prompt: um, needs: [contrato]}}
  - {{id: junta, agent: claude, permission: full, worktree: true, prompt: confira, needs: [aqui, longe]}}
"
    ));
    s.ended(run, "aqui").await;
    m.pump(&s.mgr);
    let id = s.there(run, "longe");
    let repo = git2::Repository::open(&m.repo).unwrap();
    let base = repo.find_commit(git2::Oid::from_str(m.tasks[&id].spec.base_sha.as_ref().unwrap()).unwrap()).unwrap().tree().unwrap();
    assert!(base.get_name("contrato.txt").is_some() && base.get_name("aqui.txt").is_none(), "só o trabalho de quem ele depende");
    assert_eq!(s.owner(run, "aqui").id, s.owner(run, "contrato").id, "o daqui continua na worktree do contrato");
    m.finish(&s.mgr, id, &[("longe.txt", "1")], "ok");
    m.pump(&s.mgr);
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    assert!(s.row(run, "junta").output.unwrap().contains("aqui.txt base.txt contrato.txt longe.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn os_itens_paralelos_de_longe_partem_todos_do_mesmo_commit() {
    let s = Scene::new();
    let mut m = s.machine("perto");
    let run = s.start(
        "inputs: [{id: l, default: '[\"x\", \"y\"]'}]
steps:
  - {id: antes, agent: claude, permission: full, worktree: true, prompt: \"GRAVE:antes.txt=1 \"}
  - {id: a, agent: claude, machine: perto, permission: full, prompt: \"faça {{ item }}\", for_each: \"{{ inputs.l }}\", max_items: 3, parallel: 2}
",
    );
    s.ended(run, "antes").await;
    let started = |key: &str| s.detail(run).steps.iter().any(|r| r.step == key && r.remote.is_some());
    s.until("os dois itens começarem", || started("a[0]") && started("a[1]")).await;
    m.pump(&s.mgr);
    let before = s.head(run, "antes");
    for key in ["a[0]", "a[1]"] {
        assert_eq!(m.tasks[&s.there(run, key)].spec.base_sha.as_ref(), Some(&before), "{key}");
    }
    assert_ne!(s.owner(run, "a[0]").id, s.owner(run, "a[1]").id);
}

#[tokio::test(flavor = "multi_thread")]
async fn quem_le_a_worktree_em_que_outra_maquina_escreve_espera_e_diz_por_que() {
    let s = Scene::new();
    let (mut x, mut y) = (s.machine("x"), s.machine("y"));
    let run = s.start(&format!(
        "steps:
{CONTRACT}  - {{id: a, agent: claude, machine: x, permission: full, prompt: um, needs: [contrato]}}
  - {{id: b, agent: claude, machine: y, prompt: dois, needs: [contrato]}}
"
    ));
    s.until("b dizer por que espera", || s.row(run, "b").waiting.is_some()).await;
    let held = s.row(run, "b");
    assert!(held.waiting.as_ref().unwrap().contains("`a`"), "{held:?}");
    assert_eq!((held.status, held.remote), (WorkflowStepStatus::Pending, None));
    x.pump(&s.mgr);
    let tip = x.finish(&s.mgr, s.there(run, "a"), &[("a.txt", "a")], "ok");
    x.pump(&s.mgr);
    s.until("o outro começar", || s.row(run, "b").remote.is_some()).await;
    assert_eq!(s.row(run, "b").waiting, None);
    y.pump(&s.mgr);
    let id = s.there(run, "b");
    assert_eq!(y.tasks[&id].spec.base_sha.as_ref(), Some(&tip), "lê o que o primeiro entregou");
    y.finish(&s.mgr, id, &[], "ok");
    y.pump(&s.mgr);
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retomada_so_reaproveita_o_trabalho_que_ainda_esta_aqui() {
    let s = Scene::new();
    let body = "steps:\n  - {id: a, agent: claude, machine: perto, permission: full, prompt: faça}\n  - {id: b, agent: claude, machine: perto, permission: full, prompt: siga}\n";
    let (mut m, run, id) = one(&s, body);
    m.finish(&s.mgr, id, &[("a.txt", "a")], "ok");
    m.pump(&s.mgr);
    m.change(&s.mgr, s.there(run, "b"), |task| task.status = TaskStatus::Failed);
    assert_eq!(s.detail(run).run.status, WorkflowRunStatus::Failed);
    let again = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap().id;
    assert_eq!(s.row(again, "a").resumed_from, Some(run));
    assert!(s.row(again, "b").remote.is_some());
    s.mgr.cancel_workflow_run(again).unwrap();

    // Alguém voltou a worktree ao começo: o commit que veio da máquina já não está nela.
    let wt = s.owner(run, "a").worktree.unwrap();
    let repo = git2::Repository::open(&wt.path).unwrap();
    let base = repo.find_object(git2::Oid::from_str(&wt.base).unwrap(), None).unwrap();
    repo.reset(&base, git2::ResetType::Hard, None).unwrap();
    let again = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap().id;
    assert_eq!((s.row(again, "a").resumed_from, s.row(again, "a").status), (None, WorkflowStepStatus::Running));
}

/// O exemplo da página do formato roda como ela diz, e os outros arquivos inteiros dela também valem.
#[tokio::test(flavor = "multi_thread")]
async fn os_exemplos_da_documentacao_valem() {
    let page = include_str!("../../../docs/referencia/workflows.md").replace("\r\n", "\n");
    let files: Vec<&str> = page.split("```yaml\n").skip(1).filter_map(|rest| rest.split("```").next()).filter(|yaml| yaml.starts_with("version:")).collect();
    assert!(files.len() >= 2, "a página tem exemplos inteiros");
    for yaml in &files {
        av_core::workflows::load(yaml).unwrap_or_else(|problems| panic!("{problems:#?}\n{yaml}"));
    }
    let example = files.iter().find(|yaml| yaml.contains("machine:")).expect("o exemplo com duas máquinas");
    let s = Scene::new();
    let (mut office, mut server) = (s.machine("escritorio"), s.machine("servidor"));
    server.project().name = "loja-api".into();
    server.publish(&s.mgr);
    std::fs::create_dir_all(s.dir.path().join("global")).unwrap();
    std::fs::write(s.dir.path().join("global/tela-e-api.yaml"), example).unwrap();
    let run = s.try_start("tela-e-api", &[("pedido", "uma lista")]).unwrap();
    s.ended(run, "contrato").await;
    s.until("os dois começarem", || ["tela", "api"].iter().all(|id| s.row(run, id).remote.is_some())).await;
    for (machine, step) in [(&mut office, "tela"), (&mut server, "api")] {
        machine.pump(&s.mgr);
        machine.finish(&s.mgr, s.there(run, step), &[(&format!("{step}.txt"), "1")], "ok");
        machine.pump(&s.mgr);
    }
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    assert!(s.row(run, "integrar").output.unwrap().contains("api.txt base.txt tela.txt"));
}
