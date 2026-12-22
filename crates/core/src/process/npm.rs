//! Atalhos do cmd-shim do npm. Só reconhece a chamada padrão, sem opções de
//! interpretador. Nunca avalia o script nem passa os argumentos por um shell.
//! Os demais lotes continuam sujeitos às restrições de process e do PTY.

use std::path::{Component, Path};
use std::process::Command;

pub(super) fn command(path: &Path) -> Option<Command> {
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
    let (target, js) = match line.strip_prefix(node) {
        Some(rest) if text.lines().any(|l| l.trim() == r#"SET "_prog=node""#) => {
            (rest.trim_start(), true)
        }
        _ => (line, false),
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
    match (js, entry.extension()?.to_str()?) {
        (false, "exe") => Some(Command::new(entry)),
        (true, "js" | "cjs" | "mjs") => {
            let local = dir.join("node.exe");
            let node = if local.is_file() {
                local
            } else {
                which::which("node.exe").ok()?
            };
            let mut cmd = Command::new(node);
            cmd.arg(entry);
            Some(cmd)
        }
        _ => None,
    }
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
}
