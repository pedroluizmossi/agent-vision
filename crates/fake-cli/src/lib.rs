//! Programas falsos para os testes (CLIs dos agents, `gh`, servidores MCP stdio, comandos de credencial):
//! o corpo é um script `sh` POSIX, o mesmo no Linux e no Windows.
//!
//! - No Unix, [`sh`] grava `<caminho>` com `#!/bin/sh` e permissão de execução.
//! - No Windows, grava `<caminho>.sh` e copia ao lado o lançador `<caminho>.exe` (compilado pelo `build.rs`),
//!   que roda o script com o `sh` do Git, com o `$0` igual ao do Unix (`<caminho>`, com `/`). Um `.cmd` não
//!   serve: o Rust recusa argumentos com aspas para `.cmd`, e o daemon abre as CLIs com JSON no argv. O
//!   Windows precisa do Git (o `sh` dele): o do `PATH` ou o ao lado do `git.exe` (ver `launcher.rs`).
//! - O caminho devolvido é o que se abre (`<caminho>` ou `<caminho>.exe`); procurado pelo nome no `PATH`, o
//!   `.exe` também é achado.
//! - Gravar de novo troca o script por renomeação: escrever por cima de um executável em uso daria
//!   `ETXTBSY` no Linux.
//! - Caminho do Windows dentro do script vai por [`sh_path`] (barras normais); o `pwd` do script dá o mesmo
//!   formato, para o teste comparar com `sh_path`.
//! - [`symlink`]: link simbólico nos dois sistemas, pulando o teste no Windows sem o privilégio.

use std::path::{Path, PathBuf};

/// Do lançador, a biblioteca só usa a busca do `sh`.
#[cfg(windows)]
#[allow(dead_code)]
mod launcher;

/// Grava o programa falso `path` com o corpo `body` (sh POSIX, sem a linha `#!`) e devolve o que abrir.
pub fn sh(path: &Path, body: &str) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        replace(path, &format!("#!/bin/sh\n{body}\n"), Some(std::fs::Permissions::from_mode(0o755)));
        path.to_path_buf()
    }
    #[cfg(windows)]
    {
        keep_shared_memory();
        replace(&with_suffix(path, ".sh"), &format!("#!/bin/sh\n{ARGS}{body}\n"), None);
        let exe = program(path);
        if !exe.exists() {
            let temp = with_suffix(path, &format!(".{}.{}.exe.tmp", std::process::id(), unique()));
            std::fs::copy(env!("FAKE_CLI_LAUNCHER"), &temp).expect("copiar o lançador da CLI falsa");
            std::fs::rename(&temp, &exe).expect("pôr o lançador da CLI falsa no lugar");
        }
        exe
    }
}

/// Mantém um `sh` do Git aberto até o processo dos testes sair.
///
/// Os programas do MSYS dividem uma memória, criada pelo primeiro que abre e desfeita quando o último sai. Se o que a
/// inicializa morre no meio (um teste que acaba logo encerra a CLI dele), os que abrem em seguida esperam 15 s pela
/// trava (`SPINLOCK_WAIT`, no `spinlock.h` do Cygwin), mais do que o prazo dos testes. Com um já aberto, ela fica pronta.
#[cfg(windows)]
fn keep_shared_memory() {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    static KEEPER: std::sync::OnceLock<Option<Child>> = std::sync::OnceLock::new();
    KEEPER.get_or_init(|| {
        // O `cat` sai no fim da entrada, que fecha quando este processo acaba. Sem o `sh`, o erro sai em quem o abrir.
        let mut keeper = Command::new(launcher::sh())
            .args(["-c", "echo pronto; exec cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        BufReader::new(keeper.stdout.as_mut()?).read_line(&mut String::new()).ok()?;
        Some(keeper)
    });
}

/// O que se abre para o programa gravado em `path` por [`sh`]: `path` no Unix, `path.exe` no Windows. Para
/// tirar a CLI do lugar (renomear o que este caminho dá) e ela passar a faltar.
pub fn program(path: &Path) -> PathBuf {
    if cfg!(windows) { with_suffix(path, ".exe") } else { path.to_path_buf() }
}

/// O caminho como o script o escreve: no Windows, com `/` em vez de `\` (`C:/Users/...`, que o `sh` do Git
/// aceita); no Unix, como está.
pub fn sh_path(path: &Path) -> String {
    let text = path.display().to_string();
    // Sem o prefixo do caminho estendido (`\\?\`), que o `canonicalize` do Windows põe.
    if cfg!(windows) { text.trim_start_matches(r"\\?\").replace('\\', "/") } else { text }
}

/// Começo do script no Windows: remonta o `$@` das variáveis que o lançador grava (ver `launcher.rs`) e faz o
/// `pwd` dar o caminho do Windows com `/` (`C:/Users/...`, como [`sh_path`]) em vez do `/c/Users/...` do MSYS.
#[cfg(windows)]
const ARGS: &str = r#"set --
__av_i=0
while [ "$__av_i" -lt "${FAKE_CLI_ARGC:-0}" ]; do
  eval "set -- \"\$@\" \"\$FAKE_CLI_ARG_$__av_i\""
  unset "FAKE_CLI_ARG_$__av_i"
  __av_i=$((__av_i + 1))
done
unset __av_i FAKE_CLI_ARGC FAKE_CLI_SCRIPT
pwd() { command pwd -W; }
"#;

/// Cria o link simbólico `link` apontando para `target` (no Windows, de pasta se `target` é pasta). Devolve
/// `false`, e o teste pula o resto, se o Windows não deixa criar o link: sem o Modo de Desenvolvedor nem
/// administrador falta o privilégio (o CI tem). Qualquer outro erro falha o teste.
pub fn symlink(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    let result = std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    let result = if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    };
    match result {
        Ok(()) => true,
        // ERROR_PRIVILEGE_NOT_HELD
        Err(e) if cfg!(windows) && e.raw_os_error() == Some(1314) => {
            eprintln!("sem privilégio para criar link simbólico no Windows; o resto do teste foi pulado");
            false
        }
        Err(e) => panic!("link {} -> {}: {e}", link.display(), target.display()),
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn replace(path: &Path, text: &str, mode: Option<std::fs::Permissions>) {
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".{}.{}.tmp", std::process::id(), unique()));
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, text).expect("gravar o script da CLI falsa");
    if let Some(mode) = mode {
        std::fs::set_permissions(&temp, mode).expect("permissão do script da CLI falsa");
    }
    std::fs::rename(&temp, path).expect("pôr o script da CLI falsa no lugar");
}

fn unique() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roda_o_script_com_argumentos_entrada_e_codigo_de_saida() {
        #[cfg(windows)]
        baseline();
        let dir = std::env::temp_dir().join(format!("av-fake-cli-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("saida");
        let out = sh_path(&out);
        let bin = sh(&dir.join("cli"), &format!(
            "printf '%s|' \"$@\" > '{out}'\ncat >> '{out}'\nprintf '|%s|%s' \"$0\" \"$(pwd)\" >> '{out}'\nexit 7"
        ));
        let mut child = std::process::Command::new(&bin)
            .args(["-p", "{\"a\": \"b c\"}", "*", "", "linha\nnova"])
            .current_dir(&dir)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), "olá".as_bytes()).unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(7));
        let expected = format!("-p|{{\"a\": \"b c\"}}|*||linha\nnova|olá|{}|{}", sh_path(&dir.join("cli")), sh_path(&dir));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), expected);
        // Gravar de novo troca o corpo.
        let bin = sh(&dir.join("cli"), "exit 0");
        assert_eq!(std::process::Command::new(&bin).status().unwrap().code(), Some(0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// O `sh` de verdade: o `bin\sh.exe` do Git é só um atalho que o abre, e matar o atalho não o mata.
    #[cfg(windows)]
    fn real_sh() -> PathBuf {
        let sh = launcher::sh();
        let real = sh.parent().and_then(Path::parent).map(|root| root.join("usr").join("bin").join("sh.exe"));
        real.filter(|path| path.is_file()).unwrap_or(sh)
    }

    /// Abre três `sh` juntos, mata o primeiro em vários pontos da abertura e devolve a rodada em que um dos outros demorou
    /// mais de 5 s, com o tempo. Juntos, porque a memória dividida só sobrevive ao morto se outro já a abriu.
    #[cfg(windows)]
    fn kill_while_opening(rounds: u64) -> Option<(u64, std::time::Duration)> {
        use std::time::{Duration, Instant};
        let program = real_sh();
        let sh = || std::process::Command::new(&program).args(["-c", "exit 0"]).spawn().unwrap();
        (0..rounds).find_map(|round| {
            let started = Instant::now();
            let mut killed = sh();
            let others = [sh(), sh()];
            std::thread::sleep(Duration::from_micros(200 * (round % 100)));
            let _ = killed.kill();
            let _ = killed.wait();
            for mut other in others {
                assert!(other.wait().unwrap().success());
            }
            Some((round, started.elapsed())).filter(|(_, took)| *took > Duration::from_secs(5))
        })
    }

    /// Medida provisória: sem o `sh` aberto, a trava aparece? Escreve direto no stderr, que o teste não captura.
    #[cfg(windows)]
    fn baseline() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let started = std::time::Instant::now();
            let found = kill_while_opening(400);
            let text = format!("MEDIDA sem proteção ({}): {found:?} em {:?}\n", real_sh().display(), started.elapsed());
            let _ = std::io::Write::write_all(&mut std::io::stderr(), text.as_bytes());
        });
    }

    /// O `sh` do Git que morre enquanto abre não pode segurar os que abrem depois (ver [`keep_shared_memory`]).
    #[cfg(windows)]
    #[test]
    fn matar_o_sh_na_abertura_nao_trava_os_seguintes() {
        baseline();
        keep_shared_memory();
        assert_eq!(kill_while_opening(400), None);
    }
}
