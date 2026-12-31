//! Instala os hooks opcionais de sessão nas CLIs do usuário. Preserva os hooks de terceiros. Uma configuração que é
//! um link continua sendo: a mudança vai para o arquivo de destino.
//!
//! No Windows o Codex e o Antigravity chamam o av pelo PowerShell com argumentos codificados. Claude Code e Oh My Pi
//! usam argumentos separados, sem shell.
//!
//! O `hooks.json` do Antigravity tem outro formato (conferido com o 1.6.4): um grupo com nome por dono, e o nosso é
//! [`AGY_GROUP`]. Ele não avisa quando a sessão fecha, e o `PreInvocation` sai a cada chamada ao modelo.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{AgentKind, cli_link::Places};

const STAMP: &str = " # agent-vision-session-hook";
const OMP_STAMP: &str = "// agent-vision-session-hook\n";
const EVENTS: &[(&str, &str)] = &[
    ("SessionStart", "start"),
    ("UserPromptSubmit", "prompt"),
    ("Stop", "stop"),
    ("SessionEnd", "end"),
];

const AGY_GROUP: &str = "agent-vision";
const AGY_EVENTS: &[(&str, &str)] = &[("SessionStart", "start"), ("PreInvocation", "prompt"), ("Stop", "stop")];

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionHook {
    Start,
    Prompt,
    Stop,
    End,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SessionSignal {
    pub agent: AgentKind,
    pub event: SessionHook,
    pub session_id: String,
    pub cwd: String,
    /// Subagents ainda rodando em segundo plano quando o turno acabou (só no `stop`). Só a contagem: nada
    /// do que eles fazem sai da CLI. Ausente = 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_subagents: Option<u32>,
}

/// Teto da contagem de [`SessionSignal::background_subagents`], que vem de fora.
pub const BACKGROUND_LIMIT: u32 = 999;

/// Onde ficam os hooks da CLI.
fn path(places: &Places, agent: AgentKind) -> PathBuf {
    match agent {
        AgentKind::ClaudeCode => places.claude_skills.with_file_name("settings.json"),
        AgentKind::Codex => places.codex_config.with_file_name("hooks.json"),
        AgentKind::Omp => places.omp_mcp.with_file_name("extensions").join("agent-vision-session.ts"),
        AgentKind::Agy => places.agy_mcp.with_file_name("hooks.json"),
    }
}

/// Hook nosso: o comando com o carimbo no fim ou, na forma `args` (Claude Code no Windows), o `session-hook`
/// entre os argumentos.
fn owned(hook: &Value) -> bool {
    #[cfg(windows)]
    if hook["command"].as_str().is_some_and(|cmd| crate::shell::is_windows_hook(cmd, "session-hook")) {
        return true;
    }
    hook["command"].as_str().is_some_and(|command| command.ends_with(STAMP))
        || hook["args"].as_array().is_some_and(|args| args.iter().any(|arg| arg == "session-hook"))
}

/// No Windows o Claude Code roda o `command` pelo Git Bash ou, sem ele, pelo PowerShell, e as aspas POSIX
/// quebram no PowerShell. Com `args`, ele abre o `av.exe` direto, sem shell, como a extensão do Oh My Pi.
const CLAUDE_ARGS: bool = cfg!(windows);

pub fn installed(places: &Places, agent: AgentKind) -> bool {
    let Ok(file) = std::fs::read_to_string(path(places, agent)) else { return false };
    if agent == AgentKind::Omp {
        return file.starts_with(OMP_STAMP);
    }
    let Ok(doc) = serde_json::from_str::<Value>(&file) else { return false };
    if agent == AgentKind::Agy {
        let group = &doc[AGY_GROUP];
        return group["enabled"] != false
            && AGY_EVENTS.iter().all(|(event, _)| group[event].as_array().into_iter().flatten().any(owned));
    }
    EVENTS.iter().all(|(event, _)| {
        doc["hooks"][event].as_array().into_iter().flatten().any(|group| {
            group["hooks"].as_array().into_iter().flatten().any(owned)
        })
    })
}

/// Serializa um argumento para o shell da CLI, inclusive quando contém aspas ou espaços.
#[cfg(not(windows))]
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// O comando do hook como uma linha do shell da CLI, com o carimbo que [`owned`] reconhece.
fn command_line(agent: AgentKind, kind: &str, av: &str, addr: &str, db: &str) -> String {
    #[cfg(windows)]
    {
        use crate::shell::{ps_data, windows_hook};
        windows_hook("session-hook", &format!("& {} --addr {} session-hook {} {kind} {}",
            ps_data(av), ps_data(addr), agent.as_str(), ps_data(db)))
    }
    #[cfg(not(windows))]
    format!("{} --addr {} session-hook {} {kind} {}{STAMP}", quote(av), quote(addr), agent.as_str(), quote(db))
}

pub fn set(places: &Places, agent: AgentKind, target: Option<(&Path, &str, &Path)>) -> anyhow::Result<()> {
    let config = path(places, agent);
    // Configuração por link (dotfiles, contas que dividem o arquivo): grava no destino, como o statusline e o `av mcp`.
    // A extensão do Oh My Pi é um arquivo nosso, que não se segue.
    let path = if agent != AgentKind::Omp && config.is_symlink() {
        std::fs::canonicalize(&config).with_context(|| format!("{} aponta para um arquivo que não existe", config.display()))?
    } else {
        config.clone()
    };
    let old = match path.symlink_metadata() {
        Ok(meta) if meta.is_file() && !meta.is_symlink() => Some(std::fs::read_to_string(&path)?),
        Ok(_) => bail!("{} não é um arquivo regular", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if agent == AgentKind::Omp {
        anyhow::ensure!(old.as_deref().is_none_or(|file| file.starts_with(OMP_STAMP)),
            "{} já pertence a outra extensão", path.display());
        if let Some((av, addr, db)) = target {
            let settings = json!({ "av": av, "addr": addr, "db": db });
            let source = include_str!("session_hook_omp.ts");
            let source = format!("{OMP_STAMP}const settings = {settings};\n{source}");
            if old.as_deref() != Some(&source) {
                write_atomic(&path, source.as_bytes())?;
            }
        } else if old.is_some() {
            std::fs::remove_file(&path)?;
        }
        return Ok(());
    }

    if old.is_none() && target.is_none() {
        return Ok(());
    }
    let mut doc = old.as_deref().map(serde_json::from_str).transpose()?.unwrap_or_else(|| json!({}));
    let original = doc.clone();
    let root = doc.as_object_mut().context("a configuração da CLI precisa ser um objeto")?;
    if agent == AgentKind::Agy {
        root.remove(AGY_GROUP);
        if let Some((av, addr, db)) = target {
            let (av, db) = (av.to_str().context("caminho do av inválido")?, db.to_str().context("caminho do banco inválido")?);
            let group: serde_json::Map<String, Value> = AGY_EVENTS.iter().map(|(event, kind)| {
                let hook = json!({ "type": "command", "command": command_line(agent, kind, av, addr, db), "timeout": 2 });
                ((*event).to_owned(), json!([hook]))
            }).collect();
            root.insert(AGY_GROUP.to_owned(), Value::Object(group));
        }
        return save(&path, &config, old.as_deref(), &original, &doc);
    }
    if target.is_none() && !root.contains_key("hooks") {
        return Ok(());
    }
    let hooks = root.entry("hooks").or_insert_with(|| json!({})).as_object_mut()
        .context("a configuração de hooks precisa ser um objeto")?;
    let extra = [("StopFailure", "stop")].into_iter().filter(|_| agent == AgentKind::ClaudeCode);
    let events = EVENTS.iter().copied().chain(extra);
    for (event, kind) in events {
        if target.is_none() && !hooks.contains_key(event) {
            continue;
        }
        let groups = hooks.entry(event).or_insert_with(|| json!([])).as_array_mut()
            .with_context(|| format!("os hooks de {event} precisam ser uma lista"))?;
        groups.retain_mut(|group| {
            let Some(entries) = group.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
            let before = entries.len();
            entries.retain(|entry| !owned(entry));
            !entries.is_empty() || before == 0
        });
        if let Some((av, addr, db)) = target {
            let (av, db) = (av.to_str().context("caminho do av inválido")?, db.to_str().context("caminho do banco inválido")?);
            let hook = if CLAUDE_ARGS && agent == AgentKind::ClaudeCode {
                let args = ["--addr", addr, "session-hook", agent.as_str(), kind, db];
                json!({ "type": "command", "command": av, "args": args, "timeout": 1 })
            } else {
                json!({ "type": "command", "command": command_line(agent, kind, av, addr, db), "timeout": 1 })
            };
            groups.push(json!({ "hooks": [hook] }));
        }
        if groups.is_empty() {
            hooks.remove(event);
        }
    }
    if hooks.is_empty() {
        root.remove("hooks");
    }
    save(&path, &config, old.as_deref(), &original, &doc)
}

/// Grava o documento se ele mudou, com a versão anterior ao lado de `config` (o caminho que a CLI abre, mesmo sendo um link).
fn save(path: &Path, config: &Path, old: Option<&str>, original: &Value, doc: &Value) -> anyhow::Result<()> {
    if doc != original {
        if let Some(old) = old {
            write_atomic(&config.with_extension("json.av-hooks-backup"), old.as_bytes())?;
        }
        write_atomic(path, &serde_json::to_vec_pretty(doc)?)?;
    }
    Ok(())
}

fn write_atomic(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    let parent = path.parent().context("configuração sem diretório")?;
    std::fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".av-session-hooks-{}", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let result = (|| {
        options.open(&temp)?.write_all(contents)?;
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.with_context(|| format!("não deu para gravar {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn codex_repassa_stdin_e_caminhos_sem_interpretar_metacaracteres() {
        use std::process::{Command, Stdio};
        let dir = tempfile::tempdir().unwrap();
        let places = Places::new(dir.path(), None, &dir.path().join("codex"), &dir.path().join("omp"));
        let av = av_fake_cli::sh(&dir.path().join("av com espaço"), r#"
printf '%s\n' "$@"
cat
"#);
        let db = dir.path().join("d'água & $env.json");
        set(&places, AgentKind::Codex, Some((&av, "127.0.0.1:7317", &db))).unwrap();
        let file = path(&places, AgentKind::Codex);
        let doc: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let command = doc["hooks"]["Stop"][0]["hooks"][0]["command"].as_str().unwrap();
        let mut child = Command::new("powershell.exe").args(command.split_whitespace().skip(1))
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(br#"{"session_id":"ok"}"#).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let output = String::from_utf8_lossy(&out.stdout);
        assert!(output.contains("session-hook") && output.contains(r#"{"session_id":"ok"}"#), "{output}");
        assert!(output.contains("& $env.json"), "{output}");
    }

    #[test]
    fn settings_por_link_recebe_os_hooks_no_arquivo_de_destino() {
        let dir = tempfile::tempdir().unwrap();
        let places = Places::new(dir.path(), None, &dir.path().join("codex"), &dir.path().join("omp"));
        let target = Some((Path::new("/tmp/av"), "127.0.0.1:7317", Path::new("/tmp/av.db")));
        let link = path(&places, AgentKind::ClaudeCode);
        let real = dir.path().join("dotfiles/settings.json");
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::fs::write(&real, r#"{"existing":true}"#).unwrap();
        if !av_fake_cli::symlink(&real, &link) {
            return;
        }
        set(&places, AgentKind::ClaudeCode, target).unwrap();
        assert!(installed(&places, AgentKind::ClaudeCode));
        assert!(link.symlink_metadata().unwrap().is_symlink(), "o link continua sendo um link");
        assert!(std::fs::read_to_string(&real).unwrap().contains("session-hook"));
        assert!(link.with_extension("json.av-hooks-backup").is_file(), "a versão anterior fica ao lado do link");
        set(&places, AgentKind::ClaudeCode, None).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(&real).unwrap()).unwrap(), json!({"existing": true}));
        assert!(link.symlink_metadata().unwrap().is_symlink());
    }

    #[test]
    fn hooks_de_sessao_instalam_e_removem_nas_quatro_clis() {
        let dir = tempfile::tempdir().unwrap();
        let places = Places::new(dir.path(), None, &dir.path().join("codex"), &dir.path().join("omp"));
        let foreign = json!({
            "existing": true,
            "hooks": {
                "SessionStart": [{ "matcher": "startup", "hooks": [{ "type": "command", "command": "ai-memory hook" }] }]
            }
        });
        let target = Some((Path::new("/tmp/av com 'aspas'"), "127.0.0.1:7317", Path::new("/tmp/av.db")));
        for agent in AgentKind::ALL {
            let path = path(&places, agent);
            if agent != AgentKind::Omp {
                write_atomic(&path, &serde_json::to_vec(&foreign).unwrap()).unwrap();
            }
            assert!(!installed(&places, agent));
            set(&places, agent, target).unwrap();
            assert!(installed(&places, agent));
            let first = std::fs::read(&path).unwrap();
            set(&places, agent, target).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), first);
            if agent == AgentKind::Agy {
                // O formato dele: um grupo por dono, e desligá-lo à mão desliga os eventos.
                let mut doc: Value = serde_json::from_slice(&first).unwrap();
                assert_eq!(doc["hooks"], foreign["hooks"]);
                assert!(doc["agent-vision"]["PreInvocation"][0]["command"].is_string() && doc["agent-vision"]["SessionEnd"].is_null());
                doc["agent-vision"]["enabled"] = json!(false);
                write_atomic(&path, &serde_json::to_vec(&doc).unwrap()).unwrap();
                assert!(!installed(&places, agent));
                set(&places, agent, target).unwrap();
            }
            set(&places, agent, None).unwrap();
            assert!(!installed(&places, agent));
            if agent == AgentKind::Omp {
                assert!(!path.exists());
            } else {
                assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap(), foreign);
            }
        }
    }
}
