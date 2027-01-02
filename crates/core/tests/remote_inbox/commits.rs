//! Os commits que o central manda e busca (ADR 0130), com o repositório dele ao lado do da máquina.

use av_core::git::pack::{self, Expected, Pack, Partial};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::*;

const CODE: &[RemotePermission] = &[RemotePermission::Code];

/// Os dois lados: a máquina e, em `repo`, o projeto do central com um commit a mais (`tip`).
struct Sides {
    m: Machine,
    repo: PathBuf,
    tip: String,
}

impl Sides {
    fn new() -> Self {
        let m = Machine::new(CODE, true);
        m.mgr.set_code_transfers(m.dir.path().join("transito"), 200);
        let repo = m.dir.path().join("central");
        git2::Repository::clone(m.dir.path().join("projeto").to_str().unwrap(), &repo).unwrap();
        // Não comprime: o pacote tem vários pedaços.
        let noise: String = (0..2000).map(|_| Uuid::new_v4().to_string()).collect();
        let tip = commit(&repo, &noise);
        Self { m, repo, tip }
    }

    fn temporary(&self) -> usize {
        std::fs::read_dir(self.m.dir.path().join("transito")).map_or(0, |files| files.count())
    }

    /// O pacote do central com o que a máquina não tem.
    fn pack(&self) -> Pack {
        pack::build(&self.repo, &self.m.dir.path().join("do-central"), &self.tip, &self.m.commits, u64::MAX).unwrap()
    }

    fn piece(&self, pack: &Pack, transfer: Uuid, offset: u64, len: usize) -> CodePutParams {
        CodePutParams {
            project_id: self.m.project,
            transfer,
            tip: pack.tip.clone(),
            size: pack.size,
            sha256: pack.sha256.clone(),
            offset,
            data: STANDARD.encode(pack.slice(offset, len).unwrap()),
        }
    }

    fn put(&self, params: &CodePutParams) -> Result<(u64, bool), Refusal> {
        self.m.mgr.inbox_code_put(self.m.central, params).map(|put| (put.received, put.done))
    }

    fn arrived(&self) -> bool {
        git2::Repository::open(self.m.dir.path().join("projeto")).unwrap().find_commit(git2::Oid::from_str(&self.tip).unwrap()).is_ok()
    }

    fn ask(&self, task: Uuid, have: &[String]) -> Result<CodePack, Refusal> {
        self.m.mgr.inbox_code_pack(self.m.central, &CodePackParams { task_id: task, have: have.to_vec() })
    }

    fn get(&self, task: Uuid, transfer: Uuid, offset: u64) -> Result<Vec<u8>, Refusal> {
        let chunk = self.m.mgr.inbox_code_get(self.m.central, &CodeGetParams { task_id: task, transfer, offset })?;
        Ok(STANDARD.decode(chunk.data).unwrap())
    }
}

/// A mensagem chega ao central: sem pasta da máquina.
fn refused<T: std::fmt::Debug>(sides: &Sides, result: Result<T, Refusal>) -> &'static str {
    let refusal = result.unwrap_err();
    assert!(!refusal.message.contains(sides.m.dir.path().to_str().unwrap()), "{}", refusal.message);
    refusal.code
}

#[tokio::test(flavor = "multi_thread")]
async fn o_pacote_entra_aos_pedacos_e_repetir_um_nao_muda_nada() {
    let sides = Sides::new();
    let have = |commits: &[String]| sides.m.mgr.inbox_code_have(sides.m.central, &CodeHaveParams { project_id: sides.m.project, commits: commits.to_vec() });
    assert_eq!(have(&[sides.tip.clone(), sides.m.commits[1].clone()]).unwrap().known, [sides.m.commits[1].clone()]);
    assert_eq!(refused(&sides, have(&["abc".into()])), code::INVALID);
    assert_eq!(refused(&sides, have(&vec![sides.tip.clone(); MAX_HAVE + 1])), code::INVALID);

    let (pack, id) = (sides.pack(), Uuid::new_v4());
    assert!(pack.size > 30_000, "{}", pack.size);
    assert_eq!(sides.put(&sides.piece(&pack, id, 10_000, 10)).unwrap(), (0, false), "uma que não se conhece começa do começo");
    assert_eq!(sides.put(&sides.piece(&pack, id, 0, 0)).unwrap(), (0, false));
    let first = sides.piece(&pack, id, 0, 10_000);
    for _ in 0..2 {
        assert_eq!(sides.put(&first).unwrap(), (10_000, false), "repetido, só diz onde está");
    }
    assert_eq!(sides.put(&sides.piece(&pack, id, 20_000, 10_000)).unwrap(), (10_000, false), "fora da ordem, não grava");
    assert_eq!(sides.put(&sides.piece(&pack, id, 0, 0)).unwrap(), (10_000, false), "um vazio pergunta onde parou");
    // Outro pacote com a mesma referência não estraga este.
    let other = CodePutParams { tip: sides.m.commits[0].clone(), ..sides.piece(&pack, id, 10_000, 10) };
    assert_eq!(refused(&sides, sides.put(&other)), code::CONFLICT);

    assert!(!sides.arrived());
    let last = sides.piece(&pack, id, 10_000, usize::MAX >> 1);
    for _ in 0..2 {
        assert_eq!(sides.put(&last).unwrap(), (pack.size, true));
    }
    assert!(sides.arrived());
    assert_eq!(sides.temporary(), 0);
    // O passo parte dele.
    let spec = RemoteSpec { isolated: true, base_sha: Some(sides.tip.clone()), ..sides.m.spec("oi") };
    let task = sides.m.settled(sides.m.created(spec).await).await;
    assert_eq!(task.worktree.unwrap().base, sides.tip);

    // O que já está aqui só se confirma, e o que não está não vale.
    let empty = |tip: &str| CodePutParams { tip: tip.into(), size: 0, sha256: String::new(), ..sides.piece(&pack, Uuid::new_v4(), 0, 0) };
    assert_eq!(sides.put(&empty(&sides.tip)).unwrap(), (0, true));
    assert_eq!(refused(&sides, sides.put(&empty(&"a".repeat(40)))), code::INVALID);
}

#[tokio::test(flavor = "multi_thread")]
async fn cada_pedaco_confere_a_permissao_e_o_negado_some() {
    let sides = Sides::new();
    let (pack, id) = (sides.pack(), Uuid::new_v4());
    let have = CodeHaveParams { project_id: sides.m.project, commits: vec![sides.m.commits[0].clone()] };
    let stranger = Uuid::new_v4();
    assert_eq!(refused(&sides, sides.m.mgr.inbox_code_put(stranger, &sides.piece(&pack, id, 0, 10))), code::DENIED);
    assert_eq!(refused(&sides, sides.m.mgr.inbox_code_have(stranger, &have)), code::DENIED);

    sides.put(&sides.piece(&pack, id, 0, 10_000)).unwrap();
    assert_eq!(sides.temporary(), 1);
    sides.m.share(&[RemotePermission::Talk, RemotePermission::Review, RemotePermission::Worktree, RemotePermission::Publish], true);
    assert_eq!(refused(&sides, sides.m.mgr.inbox_code_have(sides.m.central, &have)), code::DENIED);
    assert_eq!(refused(&sides, sides.put(&sides.piece(&pack, id, 10_000, usize::MAX >> 1))), code::DENIED);
    assert_eq!((sides.arrived(), sides.temporary()), (false, 0));
    sides.m.share(CODE, true);
    assert_eq!(sides.put(&sides.piece(&pack, id, 10_000, 10)).unwrap(), (0, false), "liberado de novo, recomeça");
}

#[test]
fn o_pacote_grande_e_o_estragado_sao_recusados() {
    let sides = Sides::new();
    let pack = sides.pack();
    sides.m.mgr.set_code_transfers(sides.m.dir.path().join("transito"), 1);
    let huge = CodePutParams { size: 1024 * 1024 + 1, ..sides.piece(&pack, Uuid::new_v4(), 0, 10) };
    let refusal = sides.put(&huge).unwrap_err();
    assert!(refusal.code == code::INVALID && refusal.message.contains("AV_REMOTE_CODE_MB"), "{refusal}");
    assert!(!sides.m.dir.path().join("transito").exists(), "nada foi gravado");
    let over = CodePutParams { size: 5, ..sides.piece(&pack, Uuid::new_v4(), 0, 10) };
    assert_eq!(refused(&sides, sides.put(&over)), code::INVALID);
    sides.m.mgr.set_code_transfers(sides.m.dir.path().join("transito"), 0);
    let fat = CodePutParams { size: 10_000_000, data: STANDARD.encode(vec![0; CODE_CHUNK + 1]), ..sides.piece(&pack, Uuid::new_v4(), 0, 0) };
    assert_eq!(refused(&sides, sides.put(&fat)), code::INVALID);

    let id = Uuid::new_v4();
    let mut bad = sides.piece(&pack, id, 0, usize::MAX >> 1);
    bad.sha256 = "0".repeat(64);
    assert_eq!(refused(&sides, sides.put(&bad)), code::INVALID);
    assert_eq!((sides.arrived(), sides.temporary()), (false, 0));
}

#[test]
fn na_subida_so_os_temporarios_daqui_somem() {
    let sides = Sides::new();
    sides.put(&sides.piece(&sides.pack(), Uuid::new_v4(), 0, 10)).unwrap();
    let dir = sides.m.dir.path().join("transito");
    std::fs::write(dir.join("outro.txt"), "").unwrap();
    assert_eq!(sides.temporary(), 2);
    sides.m.mgr.clear_code();
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.file_name()).collect();
    assert_eq!(left, ["outro.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn o_trabalho_de_uma_tarefa_parada_sai_num_commit() {
    let sides = Sides::new();
    let m = &sides.m;
    let task = m.review().await;
    assert_eq!(refused(&sides, m.mgr.inbox_code_pack(Uuid::new_v4(), &CodePackParams { task_id: task.id, have: Vec::new() })), code::NOT_FOUND);

    let pack = sides.ask(task.id, &m.commits).unwrap();
    assert!(pack.size > 0 && !m.commits.contains(&pack.tip));
    let mut partial = Partial::new_in(&m.dir.path().join("do-central")).unwrap();
    while partial.received() < pack.size {
        partial.append(&sides.get(task.id, pack.transfer, partial.received()).unwrap()).unwrap();
    }
    assert_eq!(refused(&sides, sides.get(task.id, pack.transfer, pack.size + 1)), code::INVALID);
    let expected = Expected { tip: &pack.tip, size: pack.size, sha256: &pack.sha256, base: Some(&m.commits[1]), limit: u64::MAX };
    pack::check(&sides.repo, Some(&partial), expected).unwrap().store().unwrap();
    let repo = git2::Repository::open(&sides.repo).unwrap();
    let tree = repo.find_commit(git2::Oid::from_str(&pack.tip).unwrap()).unwrap().tree().unwrap();
    assert!(tree.get_name("NOTAS.md").is_some(), "o que estava solto foi no commit");

    // O aviso de que chegou apaga o pacote; nada novo, nada a buscar.
    assert_eq!(sides.temporary(), 1);
    assert!(sides.get(task.id, pack.transfer, pack.size).unwrap().is_empty());
    assert_eq!(sides.temporary(), 0);
    assert_eq!(refused(&sides, sides.get(task.id, pack.transfer, 0)), code::BUSY);
    let again = sides.ask(task.id, std::slice::from_ref(&pack.tip)).unwrap();
    assert_eq!((again.size, &again.tip), (0, &pack.tip));

    // Mesclada na máquina, vale o que foi mesclado.
    m.mgr.merge_worktree(task.id).await.unwrap();
    assert_eq!(sides.ask(task.id, std::slice::from_ref(&pack.tip)).unwrap().tip, pack.tip);
    m.mgr.delete_task(task.id).unwrap();
    assert_eq!(refused(&sides, sides.ask(task.id, &m.commits)), code::GONE);
}

#[tokio::test(flavor = "multi_thread")]
async fn so_a_tarefa_parada_com_worktree_e_liberada_entrega() {
    let sides = Sides::new();
    let m = &sides.m;
    let running = m.created(RemoteSpec { isolated: true, ..m.spec("espera") }).await;
    m.until(running, "o começo", |t| t.status == TaskStatus::Running).await;
    assert_eq!(refused(&sides, sides.ask(running, &m.commits)), code::BUSY);
    m.go();
    m.settled(running).await;
    let plain = m.created(m.spec("sem worktree")).await;
    m.settled(plain).await;
    assert_eq!(refused(&sides, sides.ask(plain, &m.commits)), code::INVALID);

    let (one, two) = (m.review().await.id, m.review().await.id);
    // Parada à espera de uma subtarefa: ainda vai mudar.
    m.sql(&format!("UPDATE tasks SET status = 'waiting', data = json_set(data, '$.status', 'waiting') WHERE id = '{two}'"));
    assert_eq!(refused(&sides, sides.ask(two, &m.commits)), code::BUSY);
    m.sql(&format!("UPDATE tasks SET status = 'review', data = json_set(data, '$.status', 'review') WHERE id = '{two}'"));
    let pack = sides.ask(one, &m.commits).unwrap();
    assert_eq!(refused(&sides, sides.get(two, pack.transfer, 0)), code::BUSY, "o pacote é de outra tarefa");
    let other = m.mgr.inbox_code_get(Uuid::new_v4(), &CodeGetParams { task_id: one, transfer: pack.transfer, offset: 0 });
    assert_eq!(refused(&sides, other), code::NOT_FOUND);
    sides.get(one, pack.transfer, 0).unwrap();
    m.share(&[RemotePermission::Review], true);
    assert_eq!(refused(&sides, sides.get(one, pack.transfer, 0)), code::DENIED);
    assert_eq!(sides.temporary(), 0, "o pacote some com a permissão");
    m.share(CODE, true);
    sides.ask(one, &m.commits).unwrap();
    assert_eq!(sides.temporary(), 1);
    m.share(&[], true);
    assert_eq!(refused(&sides, sides.ask(one, &m.commits)), code::DENIED);
    assert_eq!(sides.temporary(), 0, "também quando se pede outro");

    m.share(CODE, true);
    m.mgr.set_code_transfers(m.dir.path().join("transito"), 1);
    let noise: Vec<u8> = (0..130_000).flat_map(|_| *Uuid::new_v4().as_bytes()).collect();
    std::fs::write(m.worktree(&m.mgr.get_task(two).unwrap()).join("grande.bin"), noise).unwrap();
    let refusal = sides.ask(two, &m.commits).unwrap_err();
    assert!(refusal.code == code::INVALID && refusal.message.contains("AV_REMOTE_CODE_MB"), "{refusal}");
    assert_eq!(sides.temporary(), 0);
}
