use super::*;
use std::fs;

use git2::ObjectType;
use sha1::Sha1;

const SUBMODULE: i32 = 0o160000;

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
    check(cwd, Some(&partial), Expected { tip: &pack.tip, size: pack.size, sha256: &pack.sha256, base, limit: ALL })?.store()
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

/// Nada da pasta está aberto nem mapeado: é o que o Windows exige para apagá-la.
#[cfg(target_os = "linux")]
pub(super) fn closed(folder: &Path) {
    if std::thread::panicking() {
        return;
    }
    let maps = fs::read_to_string("/proc/self/maps").unwrap();
    let open = fs::read_dir("/proc/self/fd").unwrap().flatten().filter_map(|fd| fs::read_link(fd.path()).ok()).any(|file| file.starts_with(folder));
    assert!(!open && !maps.contains(folder.to_str().unwrap()), "o pacote ainda está aberto quando a pasta é apagada");
}

#[test]
fn a_pasta_que_sobrou_sai_na_proxima_troca() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["tmp_objdir-av-velha/pack", "tmp_objdir-do-git", "pack"] {
        fs::create_dir_all(dir.path().join(name)).unwrap();
    }
    let idx = dir.path().join("tmp_objdir-av-velha/pack/pack-1.idx");
    fs::write(&idx, "x").unwrap();
    let mut locked = idx.metadata().unwrap().permissions();
    locked.set_readonly(true);
    fs::set_permissions(&idx, locked).unwrap();
    let left = || {
        let mut names: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        names.sort();
        names
    };
    sweep(dir.path(), STALE);
    assert_eq!(left().len(), 3, "a de agora pode estar em uso");
    sweep(dir.path(), Duration::ZERO);
    assert_eq!(left(), ["pack", "tmp_objdir-do-git"]);
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    out.write_all(data).unwrap();
    out.finish().unwrap()
}

/// Um objeto num pacote, com o tipo e o tamanho que se quiser. `base` vem antes do conteúdo, num delta.
fn entry(code: u8, size: u64, base: &[u8], data: &[u8]) -> Vec<u8> {
    let (mut header, mut left) = (vec![code << 4 | (size & 15) as u8], size >> 4);
    while left > 0 {
        *header.last_mut().unwrap() |= 0x80;
        header.push((left & 0x7f) as u8);
        left >>= 7;
    }
    [&header, base, &zlib(data)].concat()
}

fn blob(data: &[u8]) -> Vec<u8> {
    entry(3, data.len() as u64, b"", data)
}

fn sealed(mut data: Vec<u8>) -> Vec<u8> {
    let trailer = Sha1::digest(&data);
    data.extend_from_slice(&trailer);
    data
}

fn packed(count: u32, entries: &[Vec<u8>]) -> Vec<u8> {
    sealed([b"PACK".as_slice(), &2u32.to_be_bytes(), &count.to_be_bytes(), &entries.concat()].concat())
}

fn inspected(data: &[u8], limits: &Limits) -> Result<Arrived, GitError> {
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(data).unwrap();
    wire::inspect(file.reopen().unwrap(), data.len() as u64, limits)
}

fn refused(data: &[u8], limits: &Limits) -> String {
    why(inspected(data, limits).map(drop))
}

/// Os dois pacotes que derrubavam quem os recebia: a libgit2 resolvia os deltas antes de qualquer conferência.
#[test]
fn pacote_com_delta_e_recusado_sem_ser_resolvido() {
    let two = Two::new();
    let any = two.pack(&two.tip, &[&two.first]);
    let refuse = |data: &[u8]| why(receive(&two.b(), &two.temporary(), data, &announced(&any, data), None));
    // O resultado do delta é a própria base: um laço sem fim.
    let text = b"um texto qualquer";
    let base = Oid::hash_object(ObjectType::Blob, text).unwrap();
    let same = [text.len() as u8, text.len() as u8, 0x90, text.len() as u8];
    let looped = packed(2, &[blob(text), entry(7, 4, base.as_bytes(), &same)]);
    assert!(refuse(&looped).contains("delta"));
    // Dez mil cópias de 64 KB, em menos de 1 KB.
    let zeros = vec![0; 65536];
    let base = Oid::hash_object(ObjectType::Blob, &zeros).unwrap();
    let copies = [&[0x80, 0x80, 0x04, 0x80, 0x80, 0xc0, 0xb8, 0x02][..], &vec![0x80; 10_000]].concat();
    for (code, from) in [(7, base.as_bytes().to_vec()), (6, vec![blob(&zeros).len() as u8])] {
        let bomb = packed(2, &[blob(&zeros), entry(code, copies.len() as u64, &from, &copies)]);
        assert!(bomb.len() < 1024 && refuse(&bomb).contains("delta"));
    }
    two.clean(&two.tip);
}

#[test]
fn o_formato_do_pacote_e_conferido_antes_da_libgit2() {
    let limits = Limits::of(1024 * 1024);
    let good = packed(3, &[blob(b""), blob(b"um"), entry(4, 2, b"", b"um")]);
    assert_eq!(inspected(&good, &limits).unwrap().objects.len(), 3, "o tipo faz parte do id");
    assert!(inspected(&packed(0, &[]), &limits).unwrap().objects.is_empty());

    for code in [0, 5] {
        assert!(refused(&packed(1, &[entry(code, 2, b"", b"um")]), &limits).contains("desconhecido"));
    }
    assert!(refused(&packed(2, &[blob(b"um"), blob(b"um")]), &limits).contains("repetido"));
    for size in [0, 1, 3, 900_000] {
        assert!(refused(&packed(1, &[entry(3, size, b"", b"um")]), &limits).contains("tamanho anunciado"), "{size}");
    }
    assert!(refused(&packed(1, &[entry(3, 1, b"", &vec![0; 50_000_000])]), &limits).contains("tamanho anunciado"));
    assert!(refused(&packed(1, &[[&[0xbf; 12][..], &zlib(b"um")].concat()]), &limits).contains("não serve"), "um tamanho que não acaba");

    assert!(refused(&packed(1, &[blob(b"um"), blob(b"dois")]), &limits).contains("sobram"));
    assert!(refused(&packed(3, &[blob(b"um"), blob(b"dois"), vec![]]), &limits).contains("antes da hora"));
    assert!(refused(&packed(u32::MAX, &[blob(b"um")]), &limits).contains("mais objetos do que cabem"));
    let mut trailer = good.clone();
    *trailer.last_mut().unwrap() ^= 1;
    assert!(refused(&trailer, &limits).contains("resumo"));
    let mut broken = blob(b"um texto");
    broken[3] ^= 0xff;
    assert!(refused(&packed(1, &[broken]), &limits).contains("corrompido"));
    let version = sealed([b"PACK".as_slice(), &3u32.to_be_bytes(), &0u32.to_be_bytes()].concat());
    for bad in [version, b"PACK".to_vec(), Vec::new(), vec![0; 40]] {
        assert!(refused(&bad, &limits).contains("corrompido"));
    }
    // Todo corte é recusado, sem pânico.
    for end in 0..good.len() {
        refused(&good[..end], &limits);
    }
}

#[test]
fn o_que_expande_demais_e_recusado() {
    const MB: usize = 1024 * 1024;
    let limits = Limits::of(MB as u64);
    let zeros = vec![0; 20 * MB];
    assert!(refused(&packed(1, &[blob(&zeros[..MB + 1])]), &limits).contains("AV_REMOTE_CODE_MB"));
    let blobs: Vec<_> = (0..5).map(|n| blob(&zeros[..MB - n])).collect();
    assert!(inspected(&packed(4, &blobs[..4]), &limits).is_ok());
    let over: Vec<_> = blobs.iter().cloned().chain([blob(&[0; 100])]).collect();
    assert!(refused(&packed(6, &over), &limits).contains("descomprimido"));
    // O que vai inteiro para a memória tem um teto só seu, também sem limite de pacote.
    for code in [1, 2, 4] {
        assert!(refused(&packed(1, &[entry(code, 17 * MB as u64, b"", &zeros[..17 * MB])]), &Limits::of(ALL)).contains("16 MB"));
    }
    let few = Limits { objects: 1, ..Limits::of(ALL) };
    assert!(refused(&packed(2, &[blob(b"um"), blob(b"dois")]), &few).contains("objetos demais"));
    let few = Limits { commits: 1, ..Limits::of(ALL) };
    assert!(refused(&packed(2, &[entry(1, 1, b"", b"a"), entry(1, 1, b"", b"b")]), &few).contains("commits demais"));
    let late = Limits { until: std::time::Instant::now() - Duration::from_secs(1), ..Limits::of(ALL) };
    assert!(refused(&packed(1, &[blob(b"um")]), &late).contains("demoraram"));
}

/// Um commit com uma árvore escrita à mão: `(modo, nome, objeto)`.
fn forged(repo: &Repository, entries: &[(&str, &[u8], Oid)], parents: &[Oid]) -> Oid {
    forged_commit(repo, forged_tree(repo, entries), parents)
}

fn forged_tree(repo: &Repository, entries: &[(&str, &[u8], Oid)]) -> Oid {
    let raw: Vec<u8> = entries.iter().flat_map(|(mode, name, id)| [mode.as_bytes(), b" ", name, b"\0", id.as_bytes()].concat()).collect();
    repo.odb().unwrap().write(ObjectType::Tree, &raw).unwrap()
}

fn forged_commit(repo: &Repository, tree: Oid, parents: &[Oid]) -> Oid {
    let parents: String = parents.iter().map(|id| format!("parent {id}\n")).collect();
    let raw = format!("tree {tree}\n{parents}author T <t@example.com> 1 +0000\ncommitter T <t@example.com> 1 +0000\n\nx\n");
    repo.odb().unwrap().write(ObjectType::Commit, raw.as_bytes()).unwrap()
}

#[test]
fn arvore_que_o_git_nao_escreve_e_recusada() {
    let two = Two::new();
    let first = Oid::from_str(&two.first).unwrap();
    let any = two.pack(&two.tip, &[&two.first]);
    let x = two.a.blob(b"x").unwrap();
    let folder = forged_tree(&two.a, &[("100644", b"x", x)]);
    let refuse = |entries: &[(&str, &[u8], Oid)]| {
        // À mão: a libgit2 nem monta um pacote com algumas destas.
        let bad = forged(&two.a, entries, &[first]);
        let odb = two.a.odb().unwrap();
        let tree = two.a.find_commit(bad).unwrap().tree_id();
        let objects: Vec<_> = [(1, bad), (2, tree), (2, folder), (3, x)]
            .map(|(code, id)| odb.read(id).map(|object| entry(code, object.len() as u64, b"", object.data())).unwrap())
            .to_vec();
        let data = packed(4, &objects);
        let told = Pack { tip: bad.to_string(), ..announced(&any, &data) };
        let why = why(receive(&two.b(), &two.temporary(), &data, &told, None));
        two.clean(&told.tip);
        why
    };
    for name in [".git", ".GIT", ".git.", ".git ", ".git . .", ".git::$INDEX_ALLOCATION", "GIT~1", "..", ".", "a/b"] {
        assert!(refuse(&[("100644", name.as_bytes(), x)]).contains("nome de arquivo"), "{name}");
    }
    for mode in ["104755", "101644", "020000", "0"] {
        assert!(refuse(&[(mode, b"x", x)]).contains("tipo que o git não aceita"), "{mode}");
    }
    // Um link e uma pasta de mesmo nome, também com outro arquivo no meio.
    assert!(refuse(&[("120000", b"a", x), ("40000", b"a", folder)]).contains("não serve"));
    assert!(refuse(&[("120000", b"a", x), ("100644", b"a.b", x), ("40000", b"a", folder)]).contains("não serve"));
    assert!(refuse(&[("100644", b"b", x), ("100644", b"a", x)]).contains("fora de ordem"));
    // O objeto existe, e não é o que a árvore diz.
    assert!(refuse(&[("40000", b"a", x)]).contains("corrompido"));
    assert!(refuse(&[("100644", b"a", folder)]).contains("não é um arquivo"));
    // Modos antigos, que o git só avisa.
    let fine = forged(&two.a, &[("100644", b".gitignore", x), ("100664", b"a", x), ("100644", b"a.b", x), ("40000", b"a0", folder), ("100600", b"b", x), ("100775", b"c", x)], &[first]);
    two.carry(&fine.to_string(), &[&two.first], Some(&two.first)).unwrap();
}

/// Uma árvore ruim que entrasse solta, junto de um commit bom, já estaria aqui quando o commit dela chegasse.
/// Com todas as datas iguais, ou fora de ordem, a lista do que falta é a mesma.
#[test]
fn a_data_dos_commits_nao_muda_o_que_falta() {
    let two = Two::new();
    let raw = |tree: Oid, parents: &[Oid], at: i64| {
        let parents: String = parents.iter().map(|id| format!("parent {id}\n")).collect();
        let raw = format!("tree {tree}\n{parents}author T <t@example.com> {at} +0000\ncommitter T <t@example.com> {at} +0000\n\nx\n");
        two.a.odb().unwrap().write(ObjectType::Commit, raw.as_bytes()).unwrap()
    };
    let tree = |n: u8| forged_tree(&two.a, &[("100644", b"x", two.a.blob(&[n]).unwrap())]);
    for times in [[5; 6], [5, 9, 5, 5, 5, 5], [1, 2, 3, 4, 5, 6]] {
        let root = raw(tree(0), &[], times[0]);
        let (left, right) = (raw(tree(1), &[root], times[1]), raw(tree(2), &[root], times[2]));
        let join = raw(tree(3), &[left, right], times[3]);
        let (next, aside) = (raw(tree(4), &[join], times[4]), raw(tree(5), &[left], times[5]));
        let fresh = |tip: Oid, theirs: &[Oid]| -> std::collections::BTreeSet<Oid> {
            let found = reach::gather(&two.a, tip, theirs, &Limits::of(ALL)).unwrap();
            found.into_iter().filter(|id| two.a.find_commit(*id).is_ok()).collect()
        };
        assert_eq!(fresh(next, &[join]), [next].into());
        assert_eq!(fresh(next, &[left]), [next, join, right].into());
        assert_eq!(fresh(next, &[aside]), [next, join, right].into());
        assert!(fresh(root, &[next]).is_empty() && fresh(left, &[next, aside]).is_empty() && fresh(next, &[next]).is_empty());
        assert_eq!(fresh(next, &[]).len(), 5);
    }
}

#[test]
fn objeto_solto_no_pacote_nao_entra() {
    let two = Two::new();
    let first = Oid::from_str(&two.first).unwrap();
    let any = two.pack(&two.tip, &[&two.first]);
    let x = two.a.blob(b"x").unwrap();
    let bad = forged_tree(&two.a, &[("100644", b"..", x)]);
    let good = forged_tree(&two.a, &[("100644", b"x", x)]);
    let (fine, after) = (forged_commit(&two.a, good, &[first]), forged_commit(&two.a, bad, &[first]));
    let send = |tip: Oid, objects: &[(u8, Oid)]| {
        let odb = two.a.odb().unwrap();
        let entries: Vec<_> = objects.iter().map(|(code, id)| odb.read(*id).map(|o| entry(*code, o.len() as u64, b"", o.data())).unwrap()).collect();
        let data = packed(objects.len() as u32, &entries);
        receive(&two.b(), &two.temporary(), &data, &Pack { tip: tip.to_string(), ..announced(&any, &data) }, None)
    };
    assert!(why(send(fine, &[(1, fine), (2, good), (3, x), (2, bad)])).contains("não é do commit anunciado"));
    assert!(!Repository::open(two.b()).unwrap().odb().unwrap().exists(bad));
    send(fine, &[(1, fine), (2, good), (3, x)]).unwrap();
    // De novo, em outra ordem: seria outro arquivo, com o mesmo conteúdo.
    let packs = || fs::read_dir(Repository::open(two.b()).unwrap().commondir().join("objects/pack")).unwrap().count();
    let before = packs();
    send(fine, &[(3, x), (2, good), (1, fine)]).unwrap();
    assert_eq!(packs(), before);
    assert!(why(send(after, &[(1, after)])).contains("falta"));
}

#[test]
fn arvores_que_se_repetem_nao_viram_uma_worktree_sem_fim() {
    let two = Two::new();
    let first = Oid::from_str(&two.first).unwrap();
    let names: Vec<String> = (0..100).map(|n| format!("{n:03}")).collect();
    let full = |mode: &str, id: Oid| forged_tree(&two.a, &names.iter().map(|name| (mode, name.as_bytes(), id)).collect::<Vec<_>>());
    let send = |tree: Oid, limit: u64| {
        let bad = forged_commit(&two.a, tree, &[first]).to_string();
        let pack = build(&two.a(), &two.temporary(), &bad, std::slice::from_ref(&two.first), limit).unwrap();
        assert!(pack.size < 100_000, "{}", pack.size);
        let mut partial = Partial::new_in(&two.temporary()).unwrap();
        partial.append(&bytes(&pack)).unwrap();
        let why = why(check(&two.b(), Some(&partial), Expected { tip: &pack.tip, size: pack.size, sha256: &pack.sha256, base: None, limit }).map(drop));
        two.clean(&bad);
        why
    };
    let mut tree = full("100644", two.a.blob(b"x").unwrap());
    for _ in 0..20 {
        tree = full("40000", tree);
    }
    assert!(send(tree, ALL).contains("arquivos demais"));
    // Cem mil vezes o mesmo arquivo de 1 MB.
    let big = two.a.blob(&vec![0; 1024 * 1024]).unwrap();
    for limit in [1024 * 1024, ALL] {
        assert!(send(full("40000", full("100644", big)), limit).contains("espaço demais"));
    }
    let mut tree = forged_tree(&two.a, &[("100644", b"x", two.a.blob(b"x").unwrap())]);
    for _ in 0..3000 {
        tree = forged_tree(&two.a, &[("40000", b"d", tree)]);
    }
    let why_deep = {
        let bad = forged_commit(&two.a, tree, &[first]).to_string();
        why(two.carry(&bad, &[&two.first], None))
    };
    assert!(why_deep.contains("longo demais"), "{why_deep}");
    let many = forged_commit(&two.a, forged_tree(&two.a, &[]), &vec![first; 1001]).to_string();
    assert!(why(two.carry(&many, &[&two.first], None)).contains("pais demais"));
}

/// A libgit2 procura nomes repetidos numa tabela de espalhamento fixo: `Aa` e `BB` caem no mesmo lugar.
#[test]
fn nomes_escolhidos_para_colidir_sao_recusados() {
    let limits = Limits::of(ALL);
    let tree = |names: Vec<String>| {
        let raw: Vec<u8> = names.iter().flat_map(|name| [b"100644 ", name.as_bytes(), &[0; 21]].concat()).collect();
        packed(1, &[entry(2, raw.len() as u64, b"", &raw)])
    };
    let colliding = (0..1024).map(|n| (0..10).map(|bit| if n >> bit & 1 == 0 { "Aa" } else { "BB" }).collect()).collect();
    assert!(refused(&tree(colliding), &limits).contains("travar"));
    for usual in [|n: u32| format!("arquivo-{n:06}.txt"), |n: u32| n.to_string(), |n: u32| format!("{:08x}", n.wrapping_mul(0x9e37_79b9))] {
        inspected(&tree((0..50_000).map(usual).collect()), &limits).unwrap();
    }
}

#[test]
fn o_que_expande_demais_nem_sai() {
    let two = Two::new();
    let zeros = vec![0; 1024 * 1024 + 1];
    let build = |tip: &str, limit: u64| build(&two.a(), &two.temporary(), tip, std::slice::from_ref(&two.tip), limit);
    let tip = commit(&two.a, &[("zeros.bin", &zeros, 0o100644)], "um arquivo grande");
    assert!(why(build(&tip, 1024 * 1024).map(drop)).contains("AV_REMOTE_CODE_MB"));
    let files: Vec<String> = (0..9).map(|n| format!("z{n}.bin")).collect();
    let many: Vec<_> = files.iter().enumerate().map(|(n, name)| (name.as_str(), &zeros[..500_000 - n], 0o100644)).collect();
    two.a.reset(two.a.find_commit(Oid::from_str(&two.tip).unwrap()).unwrap().as_object(), git2::ResetType::Soft, None).unwrap();
    let tip = commit(&two.a, &many, "muitos");
    assert!(why(build(&tip, 1024 * 1024).map(drop)).contains("descomprimido"));
    assert_eq!(fs::read_dir(two.temporary()).unwrap().count(), 0);
    assert!(build(&tip, 2 * 1024 * 1024).unwrap().size < 50_000);
}

#[test]
fn todo_tipo_de_conteudo_chega_igual_e_so_o_que_falta_vai() {
    let two = Two::new();
    let all: Vec<u8> = (0..=255).cycle().take(70_000).collect();
    let big = noise(3 * 1024 * 1024);
    let side = {
        two.a.set_head_detached(Oid::from_str(&two.first).unwrap()).unwrap();
        commit(&two.a, &[("vazio", b"", 0o100644), ("bytes.bin", &all, 0o100644), ("link", b"LEIA.md", 0o120000)], "do lado")
    };
    two.a.set_head_detached(Oid::from_str(&two.tip).unwrap()).unwrap();
    // A pasta muda de nome: o que há nela não vai de novo.
    let moved = commit(&two.a, &[("outra/grande.bin", &noise(200_000), 0o100644), ("maior.bin", &big, 0o100755)], "mudou");
    let find = |sha: &str| two.a.find_commit(Oid::from_str(sha).unwrap()).unwrap();
    let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
    let (ours, theirs) = (find(&moved), find(&side));
    let mut index = two.a.merge_trees(&find(&two.first).tree().unwrap(), &ours.tree().unwrap(), &theirs.tree().unwrap(), None).unwrap();
    let tree = two.a.find_tree(index.write_tree_to(&two.a).unwrap()).unwrap();
    let merge = two.a.commit(None, &who, &who, "junção", &tree, &[&ours, &theirs]).unwrap();
    two.a.tag("v1", two.a.find_commit(merge).unwrap().as_object(), &who, "versão", false).unwrap();

    let tip = merge.to_string();
    two.carry(&two.tip, &[&two.first], Some(&two.first)).unwrap();
    let pack = two.pack(&tip, &[&two.tip]);
    assert!((big.len() as u64..big.len() as u64 + 50_000).contains(&pack.size), "{}", pack.size);
    receive(&two.b(), &two.temporary(), &bytes(&pack), &pack, Some(&two.tip)).unwrap();
    let b = Repository::open(two.b()).unwrap();
    let got = b.find_commit(merge).unwrap();
    assert_eq!(got.parent_ids().collect::<Vec<_>>(), [ours.id(), theirs.id()]);
    let read = |path: &str| {
        let entry = got.tree().unwrap().get_path(Path::new(path)).unwrap();
        (b.find_blob(entry.id()).unwrap().content().to_vec(), entry.filemode())
    };
    assert!(read("maior.bin") == (big, 0o100755) && read("bytes.bin") == (all, 0o100644));
    assert_eq!((read("vazio"), read("link")), ((Vec::new(), 0o100644), (b"LEIA.md".to_vec(), 0o120000)));

    // O que o commit anunciado não alcança não entra, nem uma tag dele.
    let tag = two.a.find_reference("refs/tags/v1").unwrap().target().unwrap();
    let mut partial = Partial::new_in(&two.temporary()).unwrap();
    let raw = two.a.odb().unwrap().read(tag).unwrap().data().to_vec();
    let data = packed(1, &[entry(4, raw.len() as u64, b"", &raw)]);
    partial.append(&data).unwrap();
    let told = announced(&pack, &data);
    let extra = check(&two.b(), Some(&partial), Expected { tip: &tip, size: told.size, sha256: &told.sha256, base: Some(&two.tip), limit: ALL }).map(drop);
    assert!(why(extra).contains("não é do commit anunciado"));
    assert!(Repository::open(two.b()).unwrap().find_tag(tag).is_err());

    // Quem já tem tudo recebe um pacote sem nada, e o confirma.
    let none = two.pack(&two.tip, &[&tip]);
    assert_eq!(none.size, 32);
    receive(&two.b(), &two.temporary(), &bytes(&none), &none, Some(&two.first)).unwrap();
}

/// O git de verdade também lê o que se escreve aqui.
#[test]
fn o_pacote_e_um_pacote_do_git() {
    let two = Two::new();
    let pack = two.pack(&two.tip, &[]);
    let (dir, data) = (tempfile::tempdir().unwrap(), bytes(&pack));
    let mut indexer = Indexer::new(None, dir.path(), 0o644, true).unwrap();
    indexer.write_all(&data).unwrap();
    indexer.commit().unwrap();
    let arrived = inspected(&data, &Limits::of(ALL)).unwrap();
    assert_eq!((arrived.commits.len(), arrived.objects.len()), (3, 15));
}
