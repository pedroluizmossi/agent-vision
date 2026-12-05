//! `av_core::paths`: pasta do usuário e caminhos do sistema. Fica fora dos testes de unidade para rodar
//! também no CI do Windows, onde o resto dos testes do core ainda depende de shell POSIX.

use std::path::{Path, PathBuf};

use av_core::paths::{
    canonicalize, expand_home_in, is_absolute, is_within, native, path_within, same, strip_tilde, to_slash, trim_end,
};

#[test]
fn til_so_no_comeco_e_com_separador() {
    let home = Path::new("casa");
    assert_eq!(strip_tilde("~/x"), Some("x"));
    assert_eq!(strip_tilde("~"), None);
    assert_eq!(strip_tilde("a/~/x"), None);
    assert_eq!(expand_home_in("~/x/y", Some(home)), home.join("x/y"));
    assert_eq!(expand_home_in("~", Some(home)), home.join(""));
    assert_eq!(expand_home_in("~/x", None), PathBuf::from("~/x"));
    assert_eq!(expand_home_in("/abs", Some(home)), PathBuf::from("/abs"));
    #[cfg(windows)]
    {
        assert_eq!(strip_tilde(r"~\x"), Some("x"));
        assert_eq!(expand_home_in(r"~\x", Some(home)), home.join("x"));
    }
    #[cfg(not(windows))]
    assert_eq!(strip_tilde(r"~\x"), None);
}

#[test]
fn pasta_do_usuario_vem_do_ambiente() {
    // Não troca a variável (os testes rodam em paralelo): só confere que bate com a do sistema.
    let home = av_core::paths::home();
    #[cfg(windows)]
    assert_eq!(home, std::env::var_os("USERPROFILE").filter(|h| !h.is_empty()).map(PathBuf::from).or_else(std::env::home_dir));
    #[cfg(not(windows))]
    assert_eq!(home, std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from));
}

#[cfg(not(windows))]
#[test]
fn dentro_da_pasta_por_componente_no_unix() {
    assert!(is_within("/home/u/proj", "/home/u/proj"));
    assert!(is_within("/home/u/proj/sub/", "/home/u/proj/"));
    assert!(!is_within("/home/u/projeto", "/home/u/proj"));
    assert!(!is_within("/home/u", "/home/u/proj"));
    // A raiz `/` (vazia depois do corte) contém todo caminho absoluto, como sempre foi.
    assert!(is_within("/x", "/"));
    // Maiúsculas contam no Unix.
    assert!(!is_within("/Home/u", "/home/u"));
    assert!(same("/a/b/", "/a/b"));
    assert!(path_within(Path::new("/a/b/c"), Path::new("/a/b")));
    assert!(is_absolute("/a") && !is_absolute("a/b") && !is_absolute(r"C:\a"));
    assert_eq!(trim_end("/a/b//"), "/a/b");
    assert_eq!(trim_end("/"), "");
    assert_eq!(to_slash(Path::new("a/b")), "a/b");
    assert_eq!(native(Path::new("/a/b/")), PathBuf::from("/a/b/"));
}

#[cfg(windows)]
#[test]
fn dentro_da_pasta_no_windows_sem_diferenciar_maiusculas_nem_separador() {
    let root = r"C:\Users\eu\projetos\agent-vision";
    assert!(is_within(root, root));
    assert!(is_within(r"C:\Users\eu\projetos\agent-vision\app\", root));
    assert!(is_within(r"c:\users\EU\Projetos\Agent-Vision\app", root));
    assert!(is_within("C:/Users/eu/projetos/agent-vision/app", root));
    assert!(is_within(r"\\?\C:\Users\eu\projetos\agent-vision\app", root));
    assert!(is_within(r"C:\Users\eu\projetos\agent-vision\app", r"\\?\C:\Users\eu\projetos\agent-vision\"));
    assert!(!is_within(r"C:\Users\eu\projetos\agent-vision-2", root));
    assert!(!is_within(r"C:\Users\eu\projetos", root));
    assert!(!is_within(r"D:\Users\eu\projetos\agent-vision", root));
    // `..` não conta como dentro, e raiz vazia não contém nada.
    assert!(!is_within(r"C:\Users\eu\projetos\agent-vision\..\outro", root));
    assert!(!is_within(r"C:\x", ""));
    // Pastas de rede.
    assert!(is_within(r"\\Servidor\Pasta\x", r"\\servidor\pasta"));
    assert!(is_within(r"\\?\UNC\servidor\pasta\x", r"\\servidor\pasta"));
    assert!(same(r"C:\A\b\", "c:/a/B"));
    assert!(!same(r"C:\a", r"C:\a\b"));
    assert!(path_within(Path::new(r"C:\A\b\c"), Path::new(r"c:\a\B")));
}

#[cfg(windows)]
#[test]
fn caminhos_do_windows() {
    assert!(is_absolute(r"C:\a") && is_absolute("C:/a") && is_absolute(r"\\servidor\pasta\a"));
    assert!(!is_absolute("/a") && !is_absolute(r"\a") && !is_absolute("C:a") && !is_absolute("a"));
    assert_eq!(trim_end(r"C:\a\b\"), r"C:\a\b");
    assert_eq!(trim_end("C:/a/b//"), "C:/a/b");
    // A raiz da unidade fica com o separador: `C:` sozinho é a pasta atual da unidade.
    assert_eq!(trim_end(r"C:\"), r"C:\");
    assert_eq!(trim_end(r"C:\\"), r"C:\");
    assert_eq!(to_slash(Path::new(r"app\src\main.rs")), "app/src/main.rs");
    // O git devolve a pasta do repositório com `/` e a barra no fim.
    assert_eq!(native(Path::new("C:/Users/eu/x/")), PathBuf::from(r"C:\Users\eu\x"));
    assert_eq!(native(Path::new(r"\\?\C:\Users\eu\x")), PathBuf::from(r"C:\Users\eu\x"));
}

#[test]
fn caminho_canonico_sem_forma_estendida() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let canonical = canonicalize(dir.path().join("sub")).unwrap();
    assert!(canonical.is_absolute());
    assert!(!canonical.to_string_lossy().starts_with(r"\\?\"), "{}", canonical.display());
    assert_eq!(canonical.file_name().unwrap(), "sub");
    #[cfg(not(windows))]
    assert_eq!(canonical, std::fs::canonicalize(dir.path().join("sub")).unwrap());
    assert!(path_within(&canonical, &canonicalize(dir.path()).unwrap()));
}
