//! Atalhos do cmd-shim do npm. Só reconhece a chamada padrão, sem opções de
//! interpretador, para os interpretadores `node` e `bun`. O `bun` exige a forma
//! exata do cmd-shim, sem `@SET` nem comandos extras. Nunca avalia o script nem
//! passa os argumentos por um shell. Os demais lotes continuam sujeitos às
//! restrições de process e do PTY.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// Interpretadores de script que o atalho pode chamar. Lista fechada: nada é
/// extraído do script além destes dois.
enum Interpreter {
    Node,
    Bun,
}

/// As linhas que o cmd-shim do npm gera antes da última quando o interpretador é `bun`.
const BUN_HEAD: [&str; 16] = [
    "@ECHO off",
    "GOTO start",
    ":find_dp0",
    "SET dp0=%~dp0",
    "EXIT /b",
    ":start",
    "SETLOCAL",
    "CALL :find_dp0",
    "",
    "IF EXIST \"%dp0%\\bun.exe\" (",
    "  SET \"_prog=%dp0%\\bun.exe\"",
    ") ELSE (",
    "  SET \"_prog=bun\"",
    "  SET PATHEXT=%PATHEXT:;.JS;=;%",
    ")",
    "",
];

/// Confere que as linhas antes da última são exatamente o modelo do cmd-shim para o `bun`.
/// Qualquer variável, comando extra ou outro interpretador quebra a igualdade.
fn bun_shim(text: &str) -> bool {
    let mut lines = text.lines();
    BUN_HEAD
        .iter()
        .all(|expected| lines.next() == Some(*expected))
        && lines.next().is_some()
        && lines.next().is_none()
}

pub(super) fn command(path: &Path) -> Option<Command> {
    command_with_path(path, std::env::var_os("PATH").as_deref())
}

fn command_with_path(path: &Path, path_var: Option<&OsStr>) -> Option<Command> {
    use std::io::Read;
    let dir = path.parent()?;
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(8193)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() > 8192
        || !text.starts_with("@ECHO off")
        || !text.lines().any(|l| l == "SET dp0=%~dp0")
    {
        return None;
    }
    let line = text
        .lines()
        .last()?
        .strip_suffix("%*")?
        .trim_end()
        .strip_suffix('"')?;
    let node = r#"endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%""#;
    let (target, interpreter) = match line.strip_prefix(node) {
        Some(rest) if text.lines().any(|l| l.trim() == r#"SET "_prog=node""#) => {
            (rest.trim_start(), Some(Interpreter::Node))
        }
        Some(rest) if bun_shim(&text) => (rest.trim_start(), Some(Interpreter::Bun)),
        _ => (line, None),
    };
    let relative = target.strip_prefix(r#""%dp0%\"#)?;
    // Global em node_modules ou local ao lado de node_modules\.bin.
    let (root, tail) = if let Some(tail) = relative.strip_prefix("node_modules\\") {
        (dir.join("node_modules"), tail)
    } else {
        if dir.file_name()? != ".bin" || dir.parent()?.file_name()? != "node_modules" {
            return None;
        }
        (dir.parent()?.to_owned(), relative.strip_prefix("..\\")?)
    };
    if tail.contains(['%', '"', ':', '/', '\r', '\n'])
        || !Path::new(tail)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return None;
    }
    let entry = root.join(tail);
    if !entry.is_file() {
        return None;
    }
    match (interpreter, entry.extension()?.to_str()?) {
        (None, "exe") => Some(Command::new(entry)),
        (Some(kind), "js" | "cjs" | "mjs") => {
            let exe = match kind {
                Interpreter::Node => {
                    let local = dir.join("node.exe");
                    if local.is_file() {
                        local
                    } else {
                        which::which("node.exe").ok()?
                    }
                }
                Interpreter::Bun => find_bun(path_var, dir)?,
            };
            let mut cmd = Command::new(exe);
            cmd.arg(entry);
            Some(cmd)
        }
        _ => None,
    }
}

/// `bun.exe` ao lado do atalho ou, na falta, o do `PATH` recebido. Nunca um
/// `node.exe` nem `bun.cmd`.
fn find_bun(path_var: Option<&OsStr>, dir: &Path) -> Option<PathBuf> {
    let local = dir.join("bun.exe");
    if local.is_file() {
        return Some(local);
    }
    which::which_in("bun.exe", path_var, dir).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atalhos_globais_e_locais_preservam_o_json_sem_shell() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Pasta com espaço");
        let modules = root.join("node_modules");
        let bin = modules.join(".bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(modules.join("@org/cli")).unwrap();
        let entry = modules.join("@org/cli/main.js");
        std::fs::write(&entry, "").unwrap();
        for (dir, prefix) in [(&root, "node_modules"), (&bin, "..")] {
            std::fs::write(dir.join("node.exe"), "").unwrap();
            let shim = dir.join("cli.cmd");
            let text = format!(
                r#"@ECHO off
SET dp0=%~dp0
  SET "_prog=node"
endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\{prefix}\@org\cli\main.js" %*
"#
            );
            std::fs::write(&shim, text.replace('\n', "\r\n")).unwrap();
            let mut cmd = super::super::agent_command(&shim);
            let json = r#"{"args":["a & b","%PATH%","a | b","ç"]}"#;
            cmd.arg(json);
            assert_eq!(cmd.get_program(), dir.join("node.exe"));
            let mut args = cmd.get_args();
            assert_eq!(Path::new(args.next().unwrap()), entry);
            assert_eq!(args.next().unwrap(), json);
            assert!(args.next().is_none());
        }
    }

    #[test]
    fn atalho_nativo_do_npm_nao_passa_pelo_cmd() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("cli.cmd");
        let exe = dir.path().join(r"node_modules\cli\cli.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        std::fs::write(
            &shim,
            "@ECHO off\r\nSET dp0=%~dp0\r\n\"%dp0%\\node_modules\\cli\\cli.exe\"   %*\r\n",
        )
        .unwrap();
        let cmd = command(&shim).unwrap();
        assert_eq!(cmd.get_program(), exe);
        assert_eq!(cmd.get_args().count(), 0);
    }

    #[test]
    fn lote_desconhecido_continua_recusando_json() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("cli.cmd");
        std::fs::write(&shim, "@echo off\r\nnode other.js %*").unwrap();
        assert!(command(&shim).is_none());
        assert!(super::super::check_pty_args(&shim, &[r#"{"key":"%PATH% &"}"#]).is_err());
    }

    /// Atalho `bun` completo em CRLF, com o destino relativo `target`.
    fn bun_shim_text(target: &str) -> String {
        let lines = [
            "@ECHO off",
            "GOTO start",
            ":find_dp0",
            "SET dp0=%~dp0",
            "EXIT /b",
            ":start",
            "SETLOCAL",
            "CALL :find_dp0",
            "",
            "IF EXIST \"%dp0%\\bun.exe\" (",
            "  SET \"_prog=%dp0%\\bun.exe\"",
            ") ELSE (",
            "  SET \"_prog=bun\"",
            "  SET PATHEXT=%PATHEXT:;.JS;=;%",
            ")",
            "",
        ];
        let mut text = lines.join("\r\n");
        text.push_str(&format!(
            "\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\{target}\" %*\r\n"
        ));
        text
    }

    /// Pasta pronta para os casos negativos: atalho, `bun.exe` ao lado e destino existente.
    fn prepara_atalho(temp: &tempfile::TempDir) -> PathBuf {
        let root = temp.path().join("app");
        let modules = root.join("node_modules");
        std::fs::create_dir_all(modules.join("@org/cli")).unwrap();
        std::fs::write(modules.join("@org/cli/main.js"), "").unwrap();
        std::fs::write(root.join("bun.exe"), "").unwrap();
        root.join("cli.cmd")
    }

    #[test]
    fn atalho_bun_global_e_local_abre_o_bun_exe_local_e_preserva_o_argumento() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Pasta com espaço e acento ç");
        let modules = root.join("node_modules");
        let bin = modules.join(".bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(modules.join("@org/cli")).unwrap();
        let entry = modules.join("@org/cli/main.js");
        std::fs::write(&entry, "").unwrap();
        let arg = "linha 1\nlinha 2 \"aspas\" %PATH% & | ç fim\\";
        for (dir, prefix) in [(&root, "node_modules"), (&bin, "..")] {
            let bun = dir.join("bun.exe");
            std::fs::write(&bun, "").unwrap();
            let shim = dir.join("cli.cmd");
            std::fs::write(&shim, bun_shim_text(&format!(r"{prefix}\@org\cli\main.js"))).unwrap();
            let mut cmd = super::super::agent_command(&shim);
            assert_eq!(cmd.get_program(), bun);
            cmd.arg(arg);
            let mut args = cmd.get_args();
            assert_eq!(Path::new(args.next().unwrap()), entry);
            assert_eq!(args.next().unwrap(), arg);
            assert!(args.next().is_none());
            assert!(super::super::check_pty_args(Path::new(cmd.get_program()), &[arg]).is_ok());
        }
    }

    #[test]
    fn bun_local_ganha_do_path_e_sem_ele_vale_o_do_path() {
        let temp = tempfile::tempdir().unwrap();
        let local = temp.path().join("local");
        let sem_local = temp.path().join("sem-local");
        let no_path = temp.path().join("path");
        for dir in [&local, &sem_local, &no_path] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let local_bun = local.join("bun.exe");
        let path_bun = no_path.join("bun.exe");
        std::fs::write(&local_bun, "").unwrap();
        std::fs::write(&path_bun, "").unwrap();
        let path_var = std::env::join_paths([&no_path]).unwrap();
        assert_eq!(
            find_bun(Some(path_var.as_os_str()), &local),
            Some(local_bun)
        );
        assert_eq!(
            find_bun(Some(path_var.as_os_str()), &sem_local),
            Some(path_bun)
        );
    }

    #[test]
    fn sem_bun_local_nem_no_path_devolve_none_apesar_do_node_exe() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("app");
        let modules = root.join("node_modules");
        std::fs::create_dir_all(modules.join("@org/cli")).unwrap();
        std::fs::write(modules.join("@org/cli/main.js"), "").unwrap();
        std::fs::write(root.join("node.exe"), "").unwrap();
        let shim = root.join("cli.cmd");
        std::fs::write(&shim, bun_shim_text(r"node_modules\@org\cli\main.js")).unwrap();
        assert!(command_with_path(&shim, Some(OsStr::new(""))).is_none());
    }

    #[test]
    fn atalho_bun_com_opcao_de_interpretador_e_recusado() {
        let temp = tempfile::tempdir().unwrap();
        let shim = prepara_atalho(&temp);
        let base = bun_shim_text(r"node_modules\@org\cli\main.js");
        let text = base.replace(r#""%_prog%"  "%dp0%"#, r#""%_prog%" --smol "%dp0%"#);
        assert_ne!(text, base);
        std::fs::write(&shim, text).unwrap();
        assert!(command(&shim).is_none());
    }

    #[test]
    fn atalho_bun_com_set_var_e_com_comando_extra_e_recusado() {
        let temp = tempfile::tempdir().unwrap();
        let shim = prepara_atalho(&temp);
        let base = bun_shim_text(r"node_modules\@org\cli\main.js");
        for (from, to) in [
            (":start\r\n", ":start\r\n@SET VAR=valor\r\n"),
            ("EXIT /b\r\n", "EXIT /b\r\necho extra\r\n"),
        ] {
            let text = base.replace(from, to);
            assert_ne!(text, base);
            std::fs::write(&shim, text).unwrap();
            assert!(command(&shim).is_none(), "{from}");
        }
    }

    #[test]
    fn atalho_com_outro_interpretador_e_recusado() {
        let temp = tempfile::tempdir().unwrap();
        let shim = prepara_atalho(&temp);
        std::fs::write(
            &shim,
            bun_shim_text(r"node_modules\@org\cli\main.js").replace("bun", "deno"),
        )
        .unwrap();
        assert!(command(&shim).is_none());
    }

    #[test]
    fn atalho_bun_com_destino_inexistente_ou_fora_de_node_modules_e_recusado() {
        let temp = tempfile::tempdir().unwrap();
        let shim = prepara_atalho(&temp);
        std::fs::write(&shim, bun_shim_text(r"node_modules\@org\cli\missing.js")).unwrap();
        assert!(command(&shim).is_none());
        let root = shim.parent().unwrap();
        let bin = root.join("node_modules").join(".bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("bun.exe"), "").unwrap();
        std::fs::create_dir_all(root.join("fora")).unwrap();
        std::fs::write(root.join("fora").join("main.js"), "").unwrap();
        let local = bin.join("cli.cmd");
        std::fs::write(&local, bun_shim_text(r"..\..\fora\main.js")).unwrap();
        assert!(command(&local).is_none());
    }
}
