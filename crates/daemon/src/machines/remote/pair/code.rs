//! Os commits indo e voltando entre dois daemons (ADR 0130), com um motor de mentira do lado do central.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use av_core::manager::{CodeJob, CodeKey, CodeOutcome};
use av_core::store::RemoteSource;
use av_core::{BusMessage, ManagerError};
use tokio::sync::broadcast;

use super::*;
use crate::machines::code::{Desk, DeskChoice};

/// Diz as trocas que o teste pôs e guarda como cada uma acabou.
struct Motor {
    jobs: Mutex<Vec<CodeJob>>,
    ends: Mutex<Vec<(CodeKey, CodeOutcome, Instant)>>,
    bus: broadcast::Sender<BusMessage>,
}

impl Desk for Motor {
    fn next(&self, _: RemoteSource, skip: &HashSet<CodeKey>) -> Result<Option<CodeJob>, ManagerError> {
        Ok(self.jobs.lock().unwrap().iter().find(|job| !skip.contains(job.key())).cloned())
    }

    fn done(&self, _: RemoteSource, key: &CodeKey, outcome: CodeOutcome) -> Result<(), ManagerError> {
        if !matches!(outcome, CodeOutcome::Later(_)) {
            self.jobs.lock().unwrap().retain(|job| job.key() != key);
        }
        self.ends.lock().unwrap().push((key.clone(), outcome, Instant::now()));
        // Como o motor de verdade: gravar também avisa.
        self.change();
        Ok(())
    }

    fn subscribe(&self) -> broadcast::Receiver<BusMessage> {
        self.bus.subscribe()
    }
}

impl Motor {
    fn change(&self) {
        let _ = self.bus.send(BusMessage::WorkflowRunChanged { run: Uuid::nil(), notice: None });
    }

    fn add(&self, job: CodeJob) -> CodeKey {
        let key = job.key().clone();
        self.jobs.lock().unwrap().push(job);
        self.change();
        key
    }

    /// Como a troca acabou até agora, do primeiro ao último.
    fn ends(&self, key: &CodeKey) -> Vec<CodeOutcome> {
        self.ends.lock().unwrap().iter().filter(|(of, ..)| of == key).map(|(_, end, _)| end.clone()).collect()
    }

    async fn until(&self, key: &CodeKey, what: &str, ok: impl Fn(&CodeOutcome) -> bool) -> CodeOutcome {
        for _ in 0..2000 {
            if let Some(end) = self.ends(key).into_iter().find(&ok) {
                return end;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("esperava {what}: {:?}", self.ends(key));
    }

    /// O tempo entre as tentativas de uma troca.
    fn gaps(&self, key: &CodeKey) -> Vec<Duration> {
        let at: Vec<Instant> = self.ends.lock().unwrap().iter().filter(|(of, ..)| of == key).map(|(.., at)| *at).collect();
        at.windows(2).map(|w| w[1] - w[0]).collect()
    }

    async fn end(&self, key: &CodeKey) -> CodeOutcome {
        self.until(key, "o fim", |end| !matches!(end, CodeOutcome::Later(_))).await
    }

    async fn refused(&self, key: &CodeKey) -> String {
        match self.end(key).await {
            CodeOutcome::Refused(why) => why,
            other => panic!("esperava uma recusa: {other:?}"),
        }
    }
}

fn key() -> CodeKey {
    CodeKey { run: Uuid::new_v4(), step: "passo".into(), round: 1, attempt: 1 }
}

struct Cross {
    p: Pair,
    central: Node,
    machine: Node,
    motor: Arc<Motor>,
    /// O projeto do central.
    repo: PathBuf,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git").args(["-c", "user.name=x", "-c", "user.email=x@example.com"]).args(args).current_dir(dir).output().unwrap();
    assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// O que uma troca não pode mudar num projeto.
fn state(dir: &Path) -> [String; 4] {
    [
        git(dir, &["for-each-ref", "refs/heads", "refs/remotes", "refs/tags"]),
        git(dir, &["symbolic-ref", "HEAD"]),
        git(dir, &["status", "--porcelain"]),
        git(dir, &["ls-files", "--stage"]),
    ]
}

/// Bytes que não comprimem.
fn noise(len: usize) -> Vec<u8> {
    (0..len.div_ceil(16)).flat_map(|_| *Uuid::new_v4().as_bytes()).collect()
}

impl Cross {
    async fn new(change: impl FnOnce(Config) -> Config) -> Self {
        let motor = Arc::new(Motor { jobs: Mutex::default(), ends: Mutex::default(), bus: broadcast::channel(64).0 });
        let desk = motor.clone();
        let (p, central, machine) = pair_with(move |mut config| {
            config.machines_tuning.desk = DeskChoice(Some(desk));
            change(config)
        })
        .await;
        p.share(&machine, &["code"], true).await;
        let repo = p.dir.path().join("do-central");
        git(p.dir.path(), &["-c", "core.autocrlf=false", "clone", "--quiet", "projeto", "do-central"]);
        git(&repo, &["config", "core.autocrlf", "false"]);
        Self { p, central, machine, motor, repo }
    }

    fn theirs(&self) -> PathBuf {
        self.p.dir.path().join("projeto")
    }

    fn commit(&self, file: &str, data: &[u8]) -> String {
        let path = self.repo.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
        git(&self.repo, &["add", "."]);
        git(&self.repo, &["commit", "--quiet", "-m", file]);
        git(&self.repo, &["rev-parse", "HEAD"])
    }

    fn send(&self, tip: &str) -> CodeKey {
        self.motor.add(CodeJob::Send { key: key(), project: self.repo.clone(), remote_project: self.p.project, tip: tip.into() })
    }

    fn receive(&self, task: Uuid, base: &str) -> CodeKey {
        self.motor.add(CodeJob::Receive { key: key(), project: self.repo.clone(), task, base: base.into() })
    }

    /// Uma tarefa na máquina, numa worktree em `base`. O id é o de lá.
    async fn task(&self, prompt: &str, base: &str) -> (Uuid, Uuid) {
        let mut spec = self.p.spec(prompt);
        (spec["isolated"], spec["base_sha"], spec["autonomy"]) = (json!(true), json!(base), json!("full"));
        let id = self.p.submit(&self.central, spec).await;
        until(&self.central, id, "o aceite", |t| t["delivery"] == "accepted").await;
        let there = there(&self.machine).await;
        let task = there.iter().max_by_key(|t| t["created_at"].as_str().unwrap().to_owned()).unwrap();
        (id, serde_json::from_value(task["id"].clone()).unwrap())
    }

    /// Os temporários dos dois lados.
    fn temporary(&self) -> usize {
        let count = |side: &str| std::fs::read_dir(self.p.dir.path().join(side).join("machine-code")).map_or(0, |files| files.count());
        count("central") + count("machine")
    }

    async fn stop(self) {
        self.machine.stop().await;
        self.central.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn os_commits_vao_o_trabalho_volta_e_nada_mais_muda() {
    let c = Cross::new(|config| config).await;
    std::fs::create_dir(c.repo.join("bin")).unwrap();
    std::fs::write(c.repo.join("bin/roda.sh"), "#!/bin/sh\n").unwrap();
    git(&c.repo, &["add", "."]);
    git(&c.repo, &["update-index", "--chmod=+x", "bin/roda.sh"]);
    #[cfg(unix)]
    std::fs::set_permissions(c.repo.join("bin/roda.sh"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let tip = c.commit("pasta/ação é.txt", "olá\n".as_bytes());
    let (ours, theirs) = (state(&c.repo), state(&c.theirs()));

    let sent = c.send(&tip);
    assert_eq!(c.motor.end(&sent).await, CodeOutcome::Sent);
    assert_eq!(state(&c.theirs()), theirs);
    let tree = git(&c.theirs(), &["-c", "core.quotePath=false", "ls-tree", "-r", &tip]);
    assert!(tree.contains("pasta/ação é.txt") && tree.lines().any(|line| line.starts_with("100755") && line.ends_with("bin/roda.sh")), "{tree}");
    // Já está lá: só se confirma.
    let again = c.send(&tip);
    assert_eq!(c.motor.end(&again).await, CodeOutcome::Sent);

    let (id, task) = c.task("escreve", &tip).await;
    until(&c.central, id, "a revisão", is("review")).await;
    let back = c.receive(task, &tip);
    let CodeOutcome::Received { tip: work } = c.motor.end(&back).await else { panic!("{:?}", c.motor.ends(&back)) };
    assert_eq!(git(&c.repo, &["diff", "--name-only", &tip, &work]), "novo.txt");
    assert_eq!(git(&c.repo, &["rev-parse", &format!("{work}^")]), tip, "parte do commit enviado");
    assert_eq!(state(&c.repo), ours);
    let passed = c.p.wire.to_central.passed();
    let same = c.receive(task, &tip);
    assert_eq!(c.motor.end(&same).await, CodeOutcome::Received { tip: work });
    assert!(c.p.wire.to_central.passed() - passed < 200_000);
    assert_eq!(c.temporary(), 0, "os temporários somem dos dois lados");
    git(&c.repo, &["fsck", "--strict"]);
    git(&c.theirs(), &["fsck", "--strict"]);

    // O que uma queda deixou sai na subida.
    let Cross { p, central, machine, .. } = c;
    machine.stop().await;
    let left = p.dir.path().join("machine/machine-code/codigo-esquecido");
    std::fs::write(&left, "x").unwrap();
    p.machine().await.stop().await;
    assert!(!left.exists());
    central.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ligacao_cai_no_meio_e_a_troca_continua_de_onde_parou() {
    let c = Cross::new(|config| config).await;
    const SIZE: u64 = 3_000_000;
    let tip = c.commit("grande.bin", &noise(SIZE as usize));
    let (down, up) = (c.p.wire.to_machine.clone(), c.p.wire.to_central.clone());
    down.stall_after(SIZE);
    let sent = c.send(&tip);
    down.stalled().await;
    let before = down.passed();
    down.free();
    c.p.wire.heal();
    assert_eq!(c.motor.end(&sent).await, CodeOutcome::Sent);
    // Em base64 são 4 MB: do começo, passariam todos de novo.
    assert!(down.passed() - before < SIZE, "{}", down.passed() - before);

    let (id, task) = c.task("espera e escreve", &tip).await;
    until(&c.central, id, "o começo", |t| t["task"]["status"] == "running").await;
    // O passo ainda trabalha: a troca espera, e vai sozinha quando ele acabar.
    let back = c.receive(task, &tip);
    c.motor.until(&back, "a espera", |end| matches!(end, CodeOutcome::Later(why) if why.contains("trabalhando"))).await;
    while c.motor.gaps(&back).len() < 2 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // O fim de uma tentativa avisa o laço, e mesmo assim ela espera, cada vez mais.
    let gaps = c.motor.gaps(&back);
    assert!(gaps[0] >= Duration::from_millis(50) && gaps[1] >= Duration::from_millis(100), "{gaps:?}");
    let worktree = c.machine.call("GET", &format!("/api/tasks/{task}"), json!({})).await.1["worktree"]["path"].as_str().unwrap().to_owned();
    std::fs::write(Path::new(&worktree).join("resultado.bin"), noise(SIZE as usize)).unwrap();
    up.stall_after(SIZE);
    c.p.go();
    up.stalled().await;
    let before = up.passed();
    up.free();
    c.p.wire.heal();
    let CodeOutcome::Received { tip: work } = c.motor.end(&back).await else { panic!("{:?}", c.motor.ends(&back)) };
    assert!(up.passed() - before < SIZE, "{}", up.passed() - before);
    assert_eq!(git(&c.repo, &["diff", "--name-only", &tip, &work]), "novo.txt\nresultado.bin");
    c.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_maquina_atrasada_recebe_tudo_e_outro_repositorio_e_recusado() {
    let c = Cross::new(|config| config).await;
    {
        let repo = git2::Repository::open(&c.repo).unwrap();
        let who = git2::Signature::now("x", "x@example.com").unwrap();
        for _ in 0..av_core::remote::MAX_HAVE + 50 {
            let parent = repo.head().unwrap().peel_to_commit().unwrap();
            repo.commit(Some("HEAD"), &who, &who, "x", &parent.tree().unwrap(), &[&parent]).unwrap();
        }
    }
    let tip = git(&c.repo, &["rev-parse", "HEAD"]);
    let sent = c.send(&tip);
    assert_eq!(c.motor.end(&sent).await, CodeOutcome::Sent, "o commit em comum está além da primeira lista");

    git(&c.repo, &["checkout", "--quiet", "--orphan", "outra"]);
    let stranger = c.commit("x.txt", b"x\n");
    let sent = c.send(&stranger);
    assert!(c.motor.refused(&sent).await.contains("nenhum commit em comum"));
    c.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recusa_diz_o_motivo_e_nao_se_repete() {
    let c = Cross::new(|config| Config { remote_code_mb: 1, ..config }).await;
    let first = git(&c.repo, &["rev-parse", "HEAD"]);
    let small = c.commit("b.txt", b"b\n");
    c.p.share(&c.machine, &["talk", "review"], true).await;
    let denied = c.send(&small);
    assert!(c.motor.refused(&denied).await.contains("av machine share"));

    c.p.share(&c.machine, &["code"], true).await;
    let (id, task) = c.task("escreve", &first).await;
    until(&c.central, id, "a revisão", is("review")).await;
    let aside = c.receive(task, &small);
    assert!(c.motor.refused(&aside).await.contains("não parte do commit enviado"));
    let nobody = c.receive(Uuid::new_v4(), &first);
    assert!(c.motor.refused(&nobody).await.contains("não existe"));

    // O limite daqui, na ida e na volta. O da máquina é maior.
    let big = c.commit("grande.bin", &noise(1_500_000));
    let sent = c.send(&big);
    assert!(c.motor.refused(&sent).await.contains("AV_REMOTE_CODE_MB"));
    let worktree = c.machine.call("GET", &format!("/api/tasks/{task}"), json!({})).await.1["worktree"]["path"].as_str().unwrap().to_owned();
    std::fs::write(Path::new(&worktree).join("grande.bin"), noise(1_500_000)).unwrap();
    let back = c.receive(task, &first);
    assert!(c.motor.refused(&back).await.contains("deste computador"));
    for key in [&denied, &aside, &nobody, &sent, &back] {
        assert_eq!(c.motor.ends(key).len(), 1, "{:?}", c.motor.ends(key));
    }

    // Uma falha interna pode passar: repete, mas não para sempre.
    std::fs::write(c.repo.join(".git/config"), "[core").unwrap();
    let broken = c.send(&small);
    assert!(c.motor.refused(&broken).await.contains("log do daemon"));
    assert_eq!(c.motor.ends(&broken).len(), 5, "{:?}", c.motor.ends(&broken));
    c.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_permissao_tirada_no_meio_para_a_ida() {
    let c = Cross::new(|config| config).await;
    let tip = c.commit("grande.bin", &noise(3_000_000));
    let down = c.p.wire.to_machine.clone();
    down.stall_after(2_000_000);
    let sent = c.send(&tip);
    down.stalled().await;
    c.p.share(&c.machine, &["review"], true).await;
    down.free();
    c.p.wire.heal();
    assert!(c.motor.refused(&sent).await.contains("av machine share"));
    assert!(git2::Repository::open(c.theirs()).unwrap().find_commit(git2::Oid::from_str(&tip).unwrap()).is_err());
    assert_eq!(c.temporary(), 0);
    c.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn com_uma_troca_grande_no_fio_as_tarefas_continuam() {
    let c = Cross::new(|config| config).await;
    let tip = c.commit("grande.bin", &noise(12_000_000));
    let sent = c.send(&tip);
    // Enquanto o pacote vai, uma tarefa inteira passa pela mesma ligação.
    let id = c.p.submit(&c.central, c.p.spec("ao mesmo tempo")).await;
    until(&c.central, id, "o fim da tarefa", is("completed")).await;
    assert_eq!(c.motor.end(&sent).await, CodeOutcome::Sent);
    assert_eq!(c.motor.ends(&sent).len(), 1, "a ligação não caiu: {:?}", c.motor.ends(&sent));
    c.stop().await;
}
