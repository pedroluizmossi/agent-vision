//! Lançador dos programas falsos no Windows: `<nome>.exe` roda `<nome>.sh` com o `sh` do Git, com os
//! mesmos argumentos, entrada e saída, e sai com o código do script. Compilado pelo `build.rs`.
//!
//! O `sh`: `FAKE_CLI_SH`, senão `sh.exe` no `PATH`, senão o `bin\sh.exe` ao lado do `git.exe` do `PATH`
//! (o do `bin` põe o `usr\bin` do Git no `PATH`, onde estão `cat`, `sleep`...), senão o do lugar padrão.

use std::path::{Path, PathBuf};
use std::process::{Command, exit};

fn in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|p| p.is_file())
}

pub fn sh() -> PathBuf {
    if let Some(sh) = std::env::var_os("FAKE_CLI_SH").filter(|v| !v.is_empty()) {
        return sh.into();
    }
    if let Some(sh) = in_path("sh.exe") {
        return sh;
    }
    let from_git = in_path("git.exe").and_then(|git| {
        let root = git.parent()?.parent()?.to_path_buf();
        [root.join("bin").join("sh.exe"), root.join("usr").join("bin").join("sh.exe")].into_iter().find(|p| p.is_file())
    });
    from_git.unwrap_or_else(|| Path::new(r"C:\Program Files\Git\bin\sh.exe").to_path_buf())
}

/// O caminho com `/` (`C:/...`), como o `sh_path` de `lib.rs`.
fn slash(path: &Path) -> String {
    path.display().to_string().trim_start_matches(r"\\?\").replace('\\', "/")
}

fn main() {
    let exe = std::env::current_exe().expect("caminho do lançador");
    let sh = sh();
    // O script é lido com `.` por um `sh -c` cujo `$0` é o caminho sem o `.exe`: o mesmo `$0` do Unix, onde o
    // script é o próprio programa (`"$0.log"` vale nos dois).
    let mut cmd = Command::new(&sh);
    cmd.args(["-c", ". \"$FAKE_CLI_SCRIPT\""]).arg(slash(&exe.with_extension(""))).env("FAKE_CLI_SCRIPT", slash(&exe.with_extension("sh")));
    // Os argumentos vão por variável de ambiente, não pela linha de comando: o runtime do MSYS não lê as
    // aspas escapadas (`\"`) que o Rust escreve nela e expande `*` e `?`. O começo do script (`ARGS`, em
    // `lib.rs`) remonta o `$@`.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    cmd.env("FAKE_CLI_ARGC", args.len().to_string());
    for (i, arg) in args.iter().enumerate() {
        cmd.env(format!("FAKE_CLI_ARG_{i}"), arg);
    }
    let status = cmd.status();
    match status {
        Ok(status) => exit(status.code().unwrap_or(1)),
        Err(e) => {
            eprintln!("av-fake-cli: não consegui abrir {} ({e})", sh.display());
            exit(127)
        }
    }
}
