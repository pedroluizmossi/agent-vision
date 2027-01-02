use super::*;
use std::fs;

const ALL: u64 = u64::MAX;

fn repository(dir: &Path) -> Repository {
    fs::create_dir_all(dir).unwrap();
    let repo = Repository::init(dir).unwrap();
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    repo.set_head("refs/heads/main").unwrap();
    repo
}

/// Um commit no HEAD com `files` por cima do que havia.
fn commit(repo: &Repository, files: &[(&str, &[u8], i32)], message: &str) -> String {
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    let mut index = git2::Index::new().unwrap();
    repo.set_index(&mut index).unwrap();
    if let Some(parent) = &parent {
        index.read_tree(&parent.tree().unwrap()).unwrap();
    }
    for (path, data, mode) in files {
        let id = if *mode == SUBMODULE { Oid::from_str(std::str::from_utf8(data).unwrap()).unwrap() } else { repo.blob(data).unwrap() };
        let zero = git2::IndexTime::new(0, 0);
        index.add(&git2::IndexEntry {
            ctime: zero, mtime: zero, dev: 0, ino: 0, mode: *mode as u32, uid: 0, gid: 0, file_size: 0, id, flags: 0, flags_extended: 0,
            path: path.as_bytes().to_vec(),
        })
        .unwrap();
    }
    let tree = repo.find_tree(index.write_tree_to(repo).unwrap()).unwrap();
    let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &who, &who, message, &tree, &parent.iter().collect::<Vec<_>>()).unwrap().to_string()
}

fn text<'a>(path: &'a str, data: &'a str) -> (&'a str, &'a [u8], i32) {
    (path, data.as_bytes(), 0o100644)
}

/// Dois repositórios com o mesmo primeiro commit. `a` tem outros dois.
struct Two {
    dir: TempDir,
    a: Repository,
    b: Repository,
    first: String,
    tip: String,
}

impl Two {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let a = repository(&dir.path().join("a"));
        let first = commit(&a, &[text("LEIA.md", "um\n"), text("pasta/fixo.txt", "fixo\n")], "um");
        let b = repository(&dir.path().join("b"));
        let two = Self { tip: first.clone(), first: first.clone(), dir, a, b };
        two.carry(&first, &[], None).unwrap();
        two.b.reference("refs/heads/main", Oid::from_str(&first).unwrap(), true, "").unwrap();
        two.b.checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
        commit(&two.a, &[text("LEIA.md", "dois\n")], "dois");
        let tip = commit(
            &two.a,
            &[text("pasta/ação é.txt", "três\n"), ("bin/roda.sh", b"#!/bin/sh\n", 0o100755), ("grande.bin", &noise(200_000), 0o100644)],
            "três",
        );
        Self { tip, ..two }
    }

    fn a(&self) -> PathBuf {
        self.dir.path().join("a")
    }

    fn b(&self) -> PathBuf {
        self.dir.path().join("b")
    }

    fn temporary(&self) -> PathBuf {
        self.dir.path().join("temporarios")
    }

    fn pack(&self, tip: &str, theirs: &[&str]) -> Pack {
        build(&self.a(), &self.temporary(), tip, &theirs.iter().map(|sha| sha.to_string()).collect::<Vec<_>>(), ALL).unwrap()
    }

    /// De `a` para `b`.
    fn carry(&self, tip: &str, theirs: &[&str], base: Option<&str>) -> Result<(), GitError> {
        let pack = self.pack(tip, theirs);
        receive(&self.b(), &self.temporary(), &bytes(&pack), &pack, base)
    }

    /// O que não pode mudar em `b`: HEAD, branches, índice e pasta.
    fn untouched(&self) -> String {
        let mut seen = String::new();
        for reference in self.b.references().unwrap().flatten() {
            let name = reference.name().unwrap();
            if !name.starts_with(REFS) {
                seen += &format!("{name} {:?}\n", reference.target());
            }
        }
        let status: Vec<String> = self.b.statuses(None).unwrap().iter().map(|s| format!("{:?} {:?}", s.path().ok(), s.status())).collect();
        let index = Sha256::digest(fs::read(self.b().join(".git/index")).unwrap());
        format!("{seen}{:?}\n{status:?}\n{index:x?}", self.b.find_reference("HEAD").unwrap().symbolic_target().unwrap())
    }

    fn pins(&self) -> Vec<String> {
        self.b.references_glob(&format!("{REFS}*")).unwrap().flatten().map(|r| r.name().unwrap().to_owned()).collect()
    }

    /// Nada do que foi recusado fica em `b`.
    fn clean(&self, sha: &str) {
        assert!(Repository::open(self.b()).unwrap().find_commit(Oid::from_str(sha).unwrap()).is_err(), "o commit recusado não entra");
        let left = fs::read_dir(self.b().join(".git/objects")).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("tmp_")).count();
        assert_eq!(left, 0, "a pasta à parte some");
    }
}

/// Bytes que não comprimem, sempre os mesmos.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

fn bytes(pack: &Pack) -> Vec<u8> {
    pack.slice(0, usize::MAX >> 1).unwrap()
}

fn receive(cwd: &Path, dir: &Path, data: &[u8], pack: &Pack, base: Option<&str>) -> Result<(), GitError> {
    let mut partial = Partial::new_in(dir).unwrap();
    for piece in data.chunks(7000) {
        partial.append(piece).unwrap();
    }
    check(cwd, Some(&partial), Expected { tip: &pack.tip, size: pack.size, sha256: &pack.sha256, base })?.store()
}

/// O mesmo anúncio para outros bytes: só o resumo muda.
fn announced(pack: &Pack, data: &[u8]) -> Pack {
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(data).unwrap();
    let mut hash = Sha256::new();
    hash.update(data);
    Pack { file, tip: pack.tip.clone(), size: data.len() as u64, sha256: hex(hash) }
}

fn why(result: Result<(), GitError>) -> String {
    match result {
        Err(GitError::Invalid(why)) => why,
        other => panic!("esperava uma recusa: {other:?}"),
    }
}

#[test]
fn os_commits_chegam_com_o_mesmo_sha_e_nada_mais_muda() {
    let two = Two::new();
    let before = two.untouched();
    let pack = two.pack(&two.tip, &[&two.first]);
    assert!(pack.size < two.pack(&two.tip, &[]).size, "vai só o que falta");
    two.carry(&two.tip, &[&two.first], Some(&two.first)).unwrap();
    assert_eq!(two.untouched(), before);
    assert!(two.pins().iter().any(|name| name.ends_with(&two.tip)), "{:?}", two.pins());

    let b = Repository::open(two.b()).unwrap();
    let (ours, theirs) = (two.a.head().unwrap().peel_to_tree().unwrap(), b.find_commit(Oid::from_str(&two.tip).unwrap()).unwrap().tree().unwrap());
    assert_eq!(ours.id(), theirs.id());
    let accent = theirs.get_path(Path::new("pasta/ação é.txt")).unwrap();
    assert_eq!(b.find_blob(accent.id()).unwrap().content(), "três\n".as_bytes());
    assert_eq!(theirs.get_path(Path::new("bin/roda.sh")).unwrap().filemode(), 0o100755);
    drop(pack);
    assert_eq!(fs::read_dir(two.temporary()).unwrap().count(), 0, "os temporários somem");

    // A volta, com um commit feito do outro lado.
    b.set_head_detached(Oid::from_str(&two.tip).unwrap()).unwrap();
    let back = commit(&b, &[text("volta.txt", "volta\n")], "volta");
    let pack = build(&two.b(), &two.temporary(), &back, std::slice::from_ref(&two.tip), ALL).unwrap();
    receive(&two.a(), &two.temporary(), &bytes(&pack), &pack, Some(&two.tip)).unwrap();
    assert!(Repository::open(two.a()).unwrap().find_commit(Oid::from_str(&back).unwrap()).is_ok());
    // De novo: já está lá.
    receive(&two.a(), &two.temporary(), &bytes(&pack), &pack, Some(&two.tip)).unwrap();
}

#[test]
fn pacote_corrompido_ou_cortado_e_recusado() {
    let two = Two::new();
    let pack = two.pack(&two.tip, &[&two.first]);
    let good = bytes(&pack);
    let mut flipped = good.clone();
    let middle = flipped.len() / 2;
    flipped[middle] ^= 1;
    assert!(why(receive(&two.b(), &two.temporary(), &flipped, &pack, None)).contains("anunciado"));
    assert!(why(receive(&two.b(), &two.temporary(), &good[..good.len() - 1], &pack, None)).contains("inteiro"));
    // Com o resumo certo, quem recusa é o indexador.
    for bad in [flipped, good[..good.len() - 30].to_vec(), b"nada disto e um pacote".to_vec()] {
        assert!(why(receive(&two.b(), &two.temporary(), &bad, &announced(&pack, &bad), None)).contains("corrompido"));
    }
    two.clean(&two.tip);
}

#[test]
fn pacote_incompleto_e_recusado_pelo_que_falta() {
    let two = Two::new();
    // Um commit no meio, que `b` não tem.
    let middle = two.a.head().unwrap().peel_to_commit().unwrap().parent_id(0).unwrap().to_string();
    assert!(why(two.carry(&two.tip, &[&middle], None)).contains("incompleto"));
    two.clean(&two.tip);

    // Só os commits, eles com a árvore de cima, e com todas as árvores: falta um arquivo.
    let tip = two.a.find_commit(Oid::from_str(&two.tip).unwrap()).unwrap();
    let middle = tip.parent(0).unwrap();
    for depth in 0..3 {
        let mut builder = two.a.packbuilder().unwrap();
        for commit in [&tip, &middle] {
            builder.insert_object(commit.id(), None).unwrap();
            if depth > 0 {
                builder.insert_object(commit.tree_id(), None).unwrap();
            }
            for entry in commit.tree().unwrap().iter().filter(|entry| depth > 1 && entry.kind() == Some(ObjectType::Tree)) {
                builder.insert_object(entry.id(), None).unwrap();
            }
        }
        let mut data = Vec::new();
        builder.foreach(|piece| { data.extend_from_slice(piece); true }).unwrap();
        let pack = announced(&two.pack(&two.tip, &[]), &data);
        assert!(why(receive(&two.b(), &two.temporary(), &data, &pack, None)).contains("falta o objeto"), "{depth}");
        two.clean(&two.tip);
    }
}

#[test]
fn submodulo_nao_conta_como_falta_e_nome_perigoso_e_recusado() {
    let two = Two::new();
    let sub = commit(&two.a, &[("modulo", "1234567890123456789012345678901234567890".as_bytes(), SUBMODULE)], "módulo");
    two.carry(&sub, &[&two.first], Some(&two.first)).unwrap();

    // A libgit2 não escreve `.git` numa árvore: os bytes vão à mão.
    let blob = two.a.blob(b"x").unwrap();
    let raw = [b"100644 .GIT\0".as_slice(), blob.as_bytes()].concat();
    let tree = two.a.odb().unwrap().write(ObjectType::Tree, &raw).unwrap();
    let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
    let parent = two.a.find_commit(Oid::from_str(&two.first).unwrap()).unwrap();
    let bad = two.a.commit(None, &who, &who, "x", &two.a.find_tree(tree).unwrap(), &[&parent]).unwrap().to_string();
    assert!(why(two.carry(&bad, &[&two.first], None)).contains("nome de arquivo"));
    two.clean(&bad);
}

#[test]
fn o_trabalho_precisa_partir_do_commit_enviado() {
    let two = Two::new();
    two.carry(&two.tip, &[&two.first], None).unwrap();
    two.a.reference("refs/heads/outra", Oid::from_str(&two.first).unwrap(), true, "").unwrap();
    two.a.set_head("refs/heads/outra").unwrap();
    let aside = commit(&two.a, &[text("outro.txt", "x\n")], "outro");
    assert!(why(two.carry(&aside, &[&two.first], Some(&two.tip))).contains("não parte"));
    two.clean(&aside);
    two.carry(&aside, &[&two.first], Some(&two.first)).unwrap();
}

#[test]
fn o_limite_para_a_montagem() {
    let two = Two::new();
    let over = build(&two.a(), &two.temporary(), &two.tip, std::slice::from_ref(&two.first), 100_000).unwrap_err();
    assert!(over.to_string().contains("AV_REMOTE_CODE_MB"), "{over}");
    assert_eq!(fs::read_dir(two.temporary()).unwrap().count(), 0);
}

#[test]
fn sem_repositorio_inteiro_ou_sha_inteiro_nao_ha_troca() {
    let two = Two::new();
    let empty = two.dir.path().join("vazia");
    fs::create_dir(&empty).unwrap();
    assert!(why(recent(&empty, &two.tip).map(drop)).contains("repositório git"));
    assert!(why(recent(&two.a(), &two.tip[..10]).map(drop)).contains("inteiro"));
    assert!(why(known(&two.a(), &[two.tip[..10].to_owned()]).map(drop)).contains("inteiro"));
    assert!(why(known(&two.a(), &vec![two.tip.clone(); MAX_HAVE + 1]).map(drop)).contains("demais"));

    fs::write(two.a().join(".git/shallow"), format!("{}\n", two.first)).unwrap();
    assert!(why(recent(&two.a(), &two.tip).map(drop)).contains("shallow"));
    fs::remove_file(two.a().join(".git/shallow")).unwrap();
    two.a.config().unwrap().set_str("remote.origin.promisor", "true").unwrap();
    assert!(why(recent(&two.a(), &two.tip).map(drop)).contains("parcial"));
    two.a.config().unwrap().remove("remote.origin.promisor").unwrap();
    let config = two.a().join(".git/config");
    let text = fs::read_to_string(&config).unwrap().replace("repositoryformatversion = 0", "repositoryformatversion = 1");
    fs::write(&config, format!("{text}[extensions]\n\tpartialClone = origin\n")).unwrap();
    assert!(why(recent(&two.a(), &two.tip).map(drop)).contains("parcial"));
}

#[test]
fn a_lista_vai_do_mais_novo_ao_mais_velho_e_a_amostra_chega_ao_primeiro() {
    let dir = tempfile::tempdir().unwrap();
    let repo = repository(dir.path());
    let mut made = vec![commit(&repo, &[text("a.txt", "0")], "0")];
    let tree = repo.head().unwrap().peel_to_tree().unwrap();
    for n in 1..=MAX_HAVE as i64 + 100 {
        let who = git2::Signature::new("Teste", "teste@example.com", &git2::Time::new(4_000_000_000 + n, 0)).unwrap();
        let parent = repo.head().unwrap().peel_to_commit().unwrap();
        made.push(repo.commit(Some("HEAD"), &who, &who, "x", &tree, &[&parent]).unwrap().to_string());
    }
    made.reverse();
    let tip = &made[0];
    assert_eq!(recent(dir.path(), tip).unwrap(), made[..MAX_HAVE]);
    let sample = spread(dir.path(), tip).unwrap();
    assert!(sample.len() <= MAX_HAVE && sample.first() == Some(tip) && sample.last() == made.last(), "{}", sample.len());
    assert!(sample.windows(2).all(|w| made.iter().position(|m| *m == w[0]) < made.iter().position(|m| *m == w[1])));
}

#[test]
fn quem_ja_recebeu_uma_entrega_diz_que_a_tem() {
    let two = Two::new();
    assert_eq!(held(&two.b(), &two.first).unwrap(), [two.first.as_str()]);
    two.carry(&two.tip, &[&two.first], Some(&two.first)).unwrap();
    assert_eq!(held(&two.b(), &two.first).unwrap(), [two.tip.as_str(), two.first.as_str()]);
    let commits = [two.tip.clone(), "0".repeat(40), two.first.clone()];
    assert_eq!(known(&two.b(), &commits).unwrap(), [two.tip.as_str(), two.first.as_str()]);
}

#[test]
fn a_referencia_se_renova_e_a_velha_sai() {
    let two = Two::new();
    two.carry(&two.tip, &[&two.first], None).unwrap();
    for name in two.pins() {
        two.b.find_reference(&name).unwrap().delete().unwrap();
    }
    let (first, tip) = (Oid::from_str(&two.first).unwrap(), Oid::from_str(&two.tip).unwrap());
    pin(&two.b, first, 100).unwrap();
    pin(&two.b, tip, 101).unwrap();
    pin(&two.b, tip, 100 + KEEP_DAYS).unwrap();
    let day = |n: i64, sha: &str| format!("{REFS}{n}/{sha}");
    let mut pins = two.pins();
    pins.sort();
    assert_eq!(pins, [day(100, &two.first), day(130, &two.tip)], "a da mesma entrega se renova, e a outra ainda vale");
    pin(&two.b, tip, 101 + KEEP_DAYS).unwrap();
    assert_eq!(two.pins(), [day(131, &two.tip)]);
}

#[test]
fn na_worktree_a_troca_vale_para_o_repositorio_inteiro() {
    let two = Two::new();
    let wt = crate::git::create_worktree(&two.b(), &two.dir.path().join("wt"), "1").unwrap();
    let pack = two.pack(&two.tip, &[&two.first]);
    receive(Path::new(&wt.path), &two.temporary(), &bytes(&pack), &pack, Some(&wt.base)).unwrap();
    assert!(Repository::open(two.b()).unwrap().find_commit(Oid::from_str(&two.tip).unwrap()).is_ok());
    assert_eq!(two.pins().len(), 2);
}

#[test]
fn a_entrega_leva_o_que_esta_solto_e_recusa_a_branch_deixada_para_tras() {
    let two = Two::new();
    let wt = crate::git::create_worktree(&two.b(), &two.dir.path().join("wt"), "1").unwrap();
    assert_eq!(deliver(&wt, "trabalho").unwrap(), wt.base, "sem mudança, o commit de partida");
    fs::write(Path::new(&wt.path).join("novo.txt"), "novo\n").unwrap();
    let tip = deliver(&wt, "trabalho").unwrap();
    assert_ne!(tip, wt.base);
    assert_eq!(deliver(&wt, "trabalho").unwrap(), tip, "nada novo");

    let inside = Repository::open(&wt.path).unwrap();
    inside.set_head_detached(Oid::from_str(&wt.base).unwrap()).unwrap();
    inside.checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
    assert!(matches!(deliver(&wt, "trabalho"), Err(GitError::Conflict(why)) if why.contains("saiu da branch")));
}
