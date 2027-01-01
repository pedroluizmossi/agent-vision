//! Repositórios em pastas temporárias, escritos pelo git2.

use std::path::PathBuf;

use super::*;
use crate::git::create_worktree;

fn commit(path: &Path, files: &[(&str, Option<&[u8]>)], message: &str) -> Oid {
    let repo = Repository::open(path).unwrap();
    let mut index = repo.index().unwrap();
    for (name, body) in files {
        match body {
            Some(body) => {
                std::fs::write(path.join(name), body).unwrap();
                index.add_path(Path::new(name)).unwrap();
            }
            None => {
                std::fs::remove_file(path.join(name)).unwrap();
                index.remove_path(Path::new(name)).unwrap();
            }
        }
    }
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
    repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parent.iter().collect::<Vec<_>>()).unwrap()
}

struct Scene {
    _dir: tempfile::TempDir,
    project: PathBuf,
    wt: TaskWorktree,
}

const LINES: &str = "primeira linha do arquivo\nsegunda linha do arquivo\nterceira linha do arquivo\n";

impl Scene {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("app");
        std::fs::create_dir(&project).unwrap();
        let repo = Repository::init(&project).unwrap();
        repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        commit(&project, &[(".gitignore", Some(b".env\nbuild/\n")), ("a.txt", Some(LINES.as_bytes())), ("velho.txt", Some(b"some daqui logo mais\n"))], "base");
        let wt = create_worktree(&project, &dir.path().join("worktrees/av-teste"), "teste").unwrap();
        Self { _dir: dir, project, wt }
    }

    fn path(&self) -> &Path {
        Path::new(&self.wt.path)
    }

    fn examine(&self) -> Found {
        examine(&self.wt, &mut History::default()).unwrap()
    }

    fn verdict(&self) -> (WorktreeFate, TriageReason) {
        let found = self.examine();
        (found.fate, found.reason)
    }

    /// Tudo o que existe na pasta .git do projeto, com o conteúdo.
    fn git_files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let (mut found, mut pending) = (Vec::new(), vec![self.project.join(".git")]);
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() { pending.push(path) } else { found.push((path.clone(), std::fs::read(path).unwrap())) }
            }
        }
        found.sort();
        found
    }
}

#[test]
fn sem_mudancas_e_o_arquivo_ignorado_que_so_existe_ali() {
    let s = Scene::new();
    assert_eq!(s.verdict(), (WorktreeFate::Unchanged, TriageReason::NoChanges));
    assert!(is_empty(&s.wt).unwrap());
    std::fs::write(s.path().join(".env"), "SENHA=1").unwrap();
    std::fs::create_dir(s.path().join("build")).unwrap();
    std::fs::write(s.path().join("build/x"), "x").unwrap();
    let found = s.examine();
    assert_eq!((found.fate, found.facts.ignored), (WorktreeFate::Unchanged, vec![".env".to_owned()]));
    assert!(!is_empty(&s.wt).unwrap());
}

#[test]
fn conta_o_que_ha_e_nao_grava_nada_no_repositorio() {
    let s = Scene::new();
    commit(s.path(), &[("novo.txt", Some(b"conteudo novo do arquivo\n")), ("velho.txt", None)], "muda");
    std::fs::write(s.path().join("a.txt"), format!("{LINES}quarta linha do arquivo\n")).unwrap();
    std::fs::write(s.path().join("solto.txt"), "arquivo sem commit nenhum\n").unwrap();
    let before = s.git_files();
    let found = s.examine();
    let f = &found.facts;
    assert_eq!((f.commits, f.uncommitted, f.files, f.new_files, f.removed_files), (1, 2, 4, 2, 1));
    assert_eq!((f.additions, f.deletions), (3, 1));
    assert!(f.folder && f.branch);
    backup(&s.wt, "t").unwrap();
    case(&s.wt, 1_000).unwrap();
    assert_eq!(before, s.git_files(), "a triagem e a cópia só leem");
    assert_eq!(found.stamp, stamp(&s.wt).unwrap());
    std::fs::write(s.path().join("solto.txt"), "mudou depois da triagem\n").unwrap();
    assert_ne!(found.stamp, stamp(&s.wt).unwrap());
}

#[test]
fn ja_entrou_quando_mesclar_nao_muda_a_branch() {
    let s = Scene::new();
    commit(s.path(), &[("novo.txt", Some(b"conteudo novo do arquivo\n"))], "novo");
    assert_eq!(s.verdict().0, WorktreeFate::Doubtful);
    // O mesmo conteúdo chegou por outro commit, com mais coisa junto.
    commit(&s.project, &[("novo.txt", Some(b"conteudo novo do arquivo\n")), ("outro.txt", Some(b"x\n"))], "squash");
    let found = s.examine();
    assert_eq!((found.fate, found.reason, found.facts.into.as_deref()), (WorktreeFate::Merged, TriageReason::MergeChangesNothing, Some("main")));
}

#[test]
fn ja_entrou_quando_a_branch_tem_o_mesmo_patch_e_seguiu_adiante() {
    let s = Scene::new();
    let new = format!("{LINES}quarta linha do arquivo\n");
    std::fs::write(s.path().join("a.txt"), &new).unwrap();
    let squash = commit(&s.project, &[("a.txt", Some(new.as_bytes()))], "squash");
    commit(&s.project, &[("a.txt", Some(b"reescrito por inteiro depois\n"))], "depois");
    let found = s.examine();
    assert_eq!((found.fate, found.reason), (WorktreeFate::Merged, TriageReason::SamePatch));
    assert_eq!(found.facts.proof, Some(squash.to_string()));
}

#[test]
fn a_semelhanca_das_linhas_e_so_um_indicio() {
    let s = Scene::new();
    let lines = |n: usize| (0..n).map(|i| format!("linha de codigo numero {i}\n")).collect::<String>();
    commit(s.path(), &[("novo.txt", Some(lines(100).as_bytes()))], "novo");
    commit(&s.project, &[("novo.txt", Some(format!("{}outra coisa no lugar\n", lines(97)).as_bytes()))], "parecido");
    let found = s.examine();
    assert_eq!((found.fate, found.facts.similarity), (WorktreeFate::Likely, Some(97)));
    commit(&s.project, &[("novo.txt", Some(lines(40).as_bytes()))], "menos");
    let found = s.examine();
    assert_eq!((found.fate, found.reason, found.facts.similarity), (WorktreeFate::Doubtful, TriageReason::DifferentLines, Some(40)));
}

#[test]
fn linhas_iguais_nao_escondem_arquivo_apagado_nem_binario() {
    let s = Scene::new();
    let lines: String = (0..50).map(|i| format!("linha de codigo numero {i}\n")).collect();
    commit(s.path(), &[("novo.txt", Some(lines.as_bytes())), ("velho.txt", None)], "apaga");
    commit(&s.project, &[("novo.txt", Some(lines.as_bytes()))], "so o novo");
    let found = s.examine();
    assert_eq!((found.fate, found.reason), (WorktreeFate::Doubtful, TriageReason::PartlyCompared));
    // Só uma remoção: nenhuma linha para comparar.
    let s = Scene::new();
    commit(s.path(), &[("velho.txt", None)], "apaga");
    assert_eq!(s.verdict(), (WorktreeFate::Doubtful, TriageReason::NothingToCompare));
}

#[test]
fn commits_que_se_anulam_sao_duvida() {
    let s = Scene::new();
    commit(s.path(), &[("a.txt", Some(b"outra\n"))], "vai");
    commit(s.path(), &[("a.txt", Some(LINES.as_bytes()))], "volta");
    assert_eq!(s.verdict(), (WorktreeFate::Doubtful, TriageReason::NetsToNothing));
}

#[test]
fn a_branch_da_propria_tarefa_nao_prova_nada() {
    let mut s = Scene::new();
    commit(s.path(), &[("novo.txt", Some(b"conteudo novo do arquivo\n"))], "novo");
    s.wt.target = Some(s.wt.branch.clone());
    assert_eq!(s.verdict().0, WorktreeFate::Doubtful);
}

#[test]
fn a_branch_aberta_no_projeto_prova_mas_nao_e_a_principal() {
    let s = Scene::new();
    commit(s.path(), &[("novo.txt", Some(b"conteudo novo do arquivo\n"))], "novo");
    let repo = Repository::open(&s.project).unwrap();
    repo.branch("lado", &repo.head().unwrap().peel_to_commit().unwrap(), false).unwrap();
    repo.set_head("refs/heads/lado").unwrap();
    commit(&s.project, &[("novo.txt", Some(b"conteudo novo do arquivo\n"))], "so no lado");
    let found = s.examine();
    assert_eq!((found.fate, found.facts.into.as_deref(), found.facts.in_main), (WorktreeFate::Merged, Some("lado"), false));
}

#[test]
fn a_branch_que_ficou_onde_nasceu_nao_atrapalha() {
    // Nasceu num commit que só existia aqui, e a tarefa foi trabalhar sobre a principal nova, fora da branch dela.
    let s = Scene::new();
    let root = Repository::open(&s.project).unwrap().head().unwrap().target().unwrap();
    commit(&s.project, &[("local.txt", Some(b"so aqui\n"))], "local");
    let wt = create_worktree(&s.project, &s._dir.path().join("worktrees/av-outra"), "outra").unwrap();
    let git = |dir: &Path, args: &[&str]| {
        assert!(std::process::Command::new("git").args(args).current_dir(dir).output().unwrap().status.success(), "{args:?}");
    };
    git(&s.project, &["reset", "--hard", &root.to_string()]);
    commit(&s.project, &[("novo.txt", Some(b"a principal seguiu\n"))], "principal");
    git(Path::new(&wt.path), &["checkout", "--detach", "main"]);
    assert_eq!(examine(&wt, &mut History::default()).unwrap().fate, WorktreeFate::Unchanged);
}

#[test]
fn sem_pasta_diz_o_que_a_branch_tem() {
    let s = Scene::new();
    commit(s.path(), &[("novo.txt", Some(b"conteudo novo do arquivo\n"))], "novo");
    std::fs::remove_dir_all(s.path()).unwrap();
    let found = s.examine();
    assert_eq!((found.fate, found.facts.branch, found.facts.folder, found.facts.commits), (WorktreeFate::Lost, true, false, 1));
    let (patch, _) = backup(&s.wt, "t").unwrap();
    assert!(String::from_utf8(patch).unwrap().contains("+conteudo novo do arquivo"));
    assert!(is_empty(&s.wt).is_err(), "sem a pasta não dá para dizer que não há nada");

    let repo = Repository::open(&s.project).unwrap();
    repo.find_worktree(&s.wt.name).unwrap().prune(None).unwrap();
    repo.find_branch(&s.wt.branch, BranchType::Local).unwrap().delete().unwrap();
    assert_eq!(s.verdict(), (WorktreeFate::Gone, TriageReason::NothingLeft));
    assert!(backup(&s.wt, "t").is_err());
    // O disco das worktrees fora do ar não é "nada para recuperar".
    std::fs::remove_dir_all(s.path().parent().unwrap()).unwrap();
    assert!(examine(&s.wt, &mut History::default()).is_err());
}

#[test]
fn a_copia_volta_com_git_apply_com_binario_novo_apagado_e_sem_commit() {
    let s = Scene::new();
    let binary: Vec<u8> = (0..3_000u32).map(|n| (n * 7 % 256) as u8).collect();
    commit(s.path(), &[("foto.bin", Some(&binary)), ("velho.txt", None)], "binario");
    std::fs::write(s.path().join("a.txt"), "sem fim de linha no final").unwrap();
    std::fs::write(s.path().join("vazio.txt"), "").unwrap();
    std::fs::write(s.path().join("acento é.txt"), "nome com acento e espaço\n").unwrap();
    std::fs::write(s.path().join(".env"), "SENHA=1").unwrap();
    let (patch, stamp_of) = backup(&s.wt, "Tarefa 1: título\ndiff --git a/x b/x").unwrap();
    assert_eq!(stamp_of, stamp(&s.wt).unwrap());
    let text = String::from_utf8_lossy(&patch);
    assert!(text.contains("binario") && !text.contains("SENHA"), "leva os commits e nunca um arquivo ignorado");

    // O git de verdade a aplica num clone do projeto.
    let clone = s._dir.path().join("clone");
    // Sem isto, o `core.autocrlf=true` global do Git do Windows trocaria o fim de linha.
    let cloned = std::process::Command::new("git").args(["clone", "-q", "-c", "core.autocrlf=false"]).arg(&s.project).arg(&clone).output().unwrap();
    assert!(cloned.status.success(), "{}", String::from_utf8_lossy(&cloned.stderr));
    let file = s._dir.path().join("x.patch");
    std::fs::write(&file, &patch).unwrap();
    let out = std::process::Command::new("git").args(["apply", "--binary"]).arg(&file).current_dir(&clone).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(std::fs::read(clone.join("foto.bin")).unwrap(), binary);
    for name in ["a.txt", "vazio.txt", "acento é.txt"] {
        assert_eq!(std::fs::read(clone.join(name)).unwrap(), std::fs::read(s.path().join(name)).unwrap(), "{name}");
    }
    assert!(!clone.join("velho.txt").exists() && !clone.join(".env").exists());
}

#[test]
fn o_que_nao_da_para_copiar_inteiro_e_erro() {
    let s = Scene::new();
    Repository::init(s.path().join("dentro")).unwrap();
    std::fs::write(s.path().join("dentro/x"), "x").unwrap();
    assert!(examine(&s.wt, &mut History::default()).is_err() && backup(&s.wt, "t").is_err());

    // A pasta saiu da branch, e a branch ficou com um commit que só ela tem.
    let s = Scene::new();
    commit(s.path(), &[("novo.txt", Some(b"so na branch\n"))], "novo");
    let repo = Repository::open(s.path()).unwrap();
    repo.set_head_detached(Oid::from_str(&s.wt.base).unwrap()).unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
    assert!(examine(&s.wt, &mut History::default()).unwrap_err().to_string().contains("av/teste"));
    assert!(backup(&s.wt, "t").is_err());
}
