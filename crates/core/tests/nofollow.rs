//! `av_core::nofollow` no sistema de arquivos de verdade. Fica fora dos testes de unidade para rodar
//! também no CI do Windows, onde o resto dos testes do core ainda depende de shell POSIX.

use std::ffi::{OsStr, OsString};
use std::io;

use av_core::nofollow::{Dir, Kind, is_git};

#[test]
fn recusa_nome_que_e_caminho() {
    let dir = tempfile::tempdir().unwrap();
    let root = Dir::open(dir.path()).unwrap();
    for name in ["", ".", "..", "a/b"] {
        assert_eq!(root.kind(OsStr::new(name)).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{name:?}");
    }
    #[cfg(windows)]
    for name in ["a\\b", "arquivo:fluxo", "C:"] {
        assert_eq!(root.kind(OsStr::new(name)).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{name:?}");
    }
}

#[test]
fn le_lista_e_regrava_dentro_da_pasta() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    std::fs::write(dir.path().join("sub/a.txt"), "oi").unwrap();
    let sub = Dir::open(dir.path()).unwrap().open_dir(OsStr::new("sub")).unwrap();
    let entries: Vec<_> = sub.entries().unwrap().map(Result::unwrap).collect();
    assert_eq!(entries, [(OsString::from("a.txt"), Kind::File)]);
    let mut text = String::new();
    io::Read::read_to_string(&mut sub.open_regular(OsStr::new("a.txt")).unwrap().unwrap(), &mut text).unwrap();
    assert_eq!(text, "oi");
    assert!(sub.open_regular(OsStr::new("nada")).is_err());
    let mut temp = sub.create_new(OsStr::new("novo")).unwrap();
    io::Write::write_all(&mut temp, b"tchau").unwrap();
    drop(temp);
    sub.rename(OsStr::new("novo"), OsStr::new("a.txt")).unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("sub/a.txt")).unwrap(), "tchau");
}

#[cfg(unix)]
#[test]
fn link_nao_abre_como_pasta_nem_como_arquivo() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("segredo"), "x").unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("pasta")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("segredo"), dir.path().join("arquivo")).unwrap();
    let root = Dir::open(dir.path()).unwrap();
    assert!(root.open_dir(OsStr::new("pasta")).is_err());
    assert!(root.open_regular(OsStr::new("arquivo")).unwrap().is_none());
    assert_eq!(root.kind(OsStr::new("pasta")).unwrap(), Kind::Other);
}

#[cfg(windows)]
#[test]
fn pasta_presa_nao_pode_ser_renomeada() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let sub = Dir::open(dir.path()).unwrap().open_dir(OsStr::new("sub")).unwrap();
    assert!(std::fs::rename(dir.path().join("sub"), dir.path().join("outra")).is_err());
    drop(sub);
    std::fs::rename(dir.path().join("sub"), dir.path().join("outra")).unwrap();
}

#[cfg(windows)]
#[test]
fn juncao_nao_abre_como_pasta() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("segredo"), "x").unwrap();
    // Junção não pede privilégio (o link simbólico pede); `mklink` é comando interno do `cmd`.
    let status = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(dir.path().join("pasta"))
        .arg(outside.path())
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    let root = Dir::open(dir.path()).unwrap();
    assert_eq!(root.kind(OsStr::new("pasta")).unwrap(), Kind::Other);
    assert!(root.open_dir(OsStr::new("pasta")).is_err());
    assert!(Dir::open(&dir.path().join("pasta")).is_err());
    let names: Vec<_> = root.entries().unwrap().map(Result::unwrap).collect();
    assert_eq!(names, [(OsString::from("pasta"), Kind::Other)]);
}

#[test]
fn git_em_qualquer_grafia() {
    assert!(is_git(OsStr::new(".git")) && is_git(OsStr::new(".GIT")));
    assert!(!is_git(OsStr::new(".github")));
    assert_eq!(is_git(OsStr::new(".git.")), cfg!(windows));
}
