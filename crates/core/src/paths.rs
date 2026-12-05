//! Pasta do usuário e caminhos do sistema numa regra só, para Unix e Windows.
//!
//! # Regras
//!
//! - **Pasta do usuário só por [`home`].** Ninguém lê `HOME` (nem `USERPROFILE`) por conta própria.
//!   - Unix: `$HOME`; vazio conta como ausente. Sem fallback para o `/etc/passwd`, como sempre foi: os
//!     testes do Linux trocam a pasta do usuário só pela variável.
//!   - Windows: `USERPROFILE` (vazio conta como ausente) e, sem ela, a pasta do perfil que o sistema
//!     informa (`std::env::home_dir`). **Não cai para `HOME`**: no Windows ele costuma vir do Git Bash ou
//!     do MSYS (às vezes como `/c/Users/...`) ou apontar para outro lugar, e as CLIs (Node `os.homedir()`,
//!     Rust) também não o leem. É por `USERPROFILE` que o Claude Code, o Codex e o Oh My Pi acham as
//!     pastas deles (`%USERPROFILE%\.claude`, `.codex`, `.omp`).
//! - `~` só é expandido no começo e sozinho ou seguido do separador (`~/x`; no Windows também `~\x`):
//!   [`expand_home`] e [`strip_tilde`].
//! - **Caminho canônico por [`canonicalize`]**, nunca `fs::canonicalize` direto quando o resultado é
//!   guardado, mostrado ou comparado com um caminho guardado: no Windows o `fs::canonicalize` devolve a
//!   forma estendida (`\\?\C:\...`), que não bate com `C:\...` em lugar nenhum. No Unix é o mesmo
//!   `fs::canonicalize`.
//! - **"Está dentro da pasta" por [`is_within`] e [`same`]**, por componente (`/a/bc` não fica dentro de
//!   `/a/b`; separador no fim não conta). No Unix é a comparação de texto de sempre, com `/`. No Windows
//!   aceita `\` e `/`, ignora a forma estendida e **não diferencia maiúsculas** (`C:\Users` e `c:\users`
//!   são a mesma pasta): o sistema de arquivos padrão (NTFS) não diferencia, e as CLIs gravam o `cwd`
//!   com a grafia de quem as abriu. Pastas com diferenciação ligada (`fsutil ... setCaseSensitiveInfo`)
//!   ficam de fora dessa regra; duas pastas assim que só diferem na caixa contariam como a mesma.
//! - Caminhos relativos que o app manda com `/` de propósito (arquivos do projeto) e URLs **não** passam
//!   por aqui.

use std::io;
use std::path::{Path, PathBuf};

/// O separador de pastas do sistema (`/` no Unix, `\` no Windows).
pub const SEPARATOR: char = std::path::MAIN_SEPARATOR;

/// A pasta do usuário; `None` se o ambiente não disser (regras no topo do módulo).
#[cfg(not(windows))]
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// A pasta do usuário; `None` se o ambiente não disser (regras no topo do módulo).
#[cfg(windows)]
pub fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(std::env::home_dir)
        .filter(|h| !h.as_os_str().is_empty())
}

/// O resto de `raw` depois de `~/` (no Windows também `~\`); `None` se não começar assim.
pub fn strip_tilde(raw: &str) -> Option<&str> {
    raw.strip_prefix("~/").or_else(|| if cfg!(windows) { raw.strip_prefix("~\\") } else { None })
}

/// Expande `~` no começo de `raw` com a pasta do usuário ([`home`]); sem ela, devolve `raw` como veio.
/// O que vem depois do `~` perde os separadores do começo (`~/x` e `~x` viram `<home>/x`).
pub fn expand_home(raw: &str) -> PathBuf {
    expand_home_in(raw, home().as_deref())
}

/// Como [`expand_home`], com a pasta do usuário dada.
pub fn expand_home_in(raw: &str, home: Option<&Path>) -> PathBuf {
    match (raw.strip_prefix('~'), home) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches(is_separator)),
        _ => PathBuf::from(raw),
    }
}

fn is_separator(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

/// O caminho absoluto, com os links resolvidos e, no Windows, sem a forma estendida (`\\?\`) quando a
/// forma comum descreve o mesmo caminho.
pub fn canonicalize(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    dunce::canonicalize(path)
}

/// `path` com o separador do sistema e sem a forma estendida do Windows (`C:/a/b/` → `C:\a\b`), como o
/// git devolve a pasta do repositório no Windows. No Unix volta igual.
pub fn native(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        dunce::simplified(path).components().collect()
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

/// Um caminho relativo com `/` entre as pastas, como o git e o app escrevem (`app\src` → `app/src` no
/// Windows). No Unix é o texto do caminho.
pub fn to_slash(relative: &Path) -> String {
    if cfg!(windows) {
        relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
    } else {
        relative.to_string_lossy().into_owned()
    }
}

/// `path` sem os separadores do fim. A raiz de uma unidade do Windows fica com o dela (`C:\`): sem ele,
/// `C:` quer dizer a pasta atual da unidade.
pub fn trim_end(path: &str) -> &str {
    let trimmed = path.trim_end_matches(is_separator);
    if cfg!(windows) && trimmed.len() == 2 && trimmed.ends_with(':') && path.len() > 2 {
        &path[..3]
    } else {
        trimmed
    }
}

/// `path` é absoluto neste sistema: começa com `/` no Unix; no Windows tem unidade e raiz (`C:\`), ou é
/// de rede (`\\servidor\pasta`).
pub fn is_absolute(path: &str) -> bool {
    if cfg!(windows) { Path::new(path).is_absolute() } else { path.starts_with('/') }
}

/// `path` é `root` ou fica dentro dele, por componente (regras no topo do módulo). No Unix, `root`
/// vazio (a raiz `/` sem a barra) contém todo caminho absoluto; no Windows, `root` vazio não contém nada.
pub fn is_within(path: &str, root: &str) -> bool {
    #[cfg(windows)]
    {
        // Com `..` o texto não diz onde o caminho cai: não conta como dentro.
        let (path, root) = (key(path), key(root));
        !root.is_empty() && !path.iter().any(|c| c == "..") && path.starts_with(&root)
    }
    #[cfg(not(windows))]
    {
        let (path, root) = (trim_end(path), trim_end(root));
        path == root || path.strip_prefix(root).is_some_and(|rest| rest.starts_with('/'))
    }
}

/// Como [`is_within`], para `Path`; no Unix é o `Path::starts_with` (por componente).
pub fn path_within(path: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        is_within(&path.to_string_lossy(), &root.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

/// `a` e `b` são a mesma pasta pelo texto (separador no fim não conta; no Windows, nem maiúsculas,
/// `/` no lugar de `\` e a forma estendida).
pub fn same(a: &str, b: &str) -> bool {
    #[cfg(windows)]
    {
        key(a) == key(b)
    }
    #[cfg(not(windows))]
    {
        trim_end(a) == trim_end(b)
    }
}

/// Os componentes de `path` para comparar no Windows: unidade e servidor na forma comum, tudo em
/// minúsculas.
#[cfg(windows)]
fn key(path: &str) -> Vec<String> {
    use std::path::{Component, Prefix};
    let lower = |s: &std::ffi::OsStr| s.to_string_lossy().to_lowercase();
    Path::new(path)
        .components()
        .map(|component| match component {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => format!("{}:", (d as char).to_ascii_lowercase()),
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    format!(r"\\{}\{}", lower(server), lower(share))
                }
                _ => lower(prefix.as_os_str()),
            },
            Component::RootDir => "\\".to_owned(),
            other => lower(other.as_os_str()),
        })
        .collect()
}
