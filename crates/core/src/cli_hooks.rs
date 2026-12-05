//! Instala os hooks opcionais de sessão nas CLIs do usuário. Preserva os hooks de terceiros.
//!
//! No Windows o Oh My Pi (extensão que abre o `av` sem shell) e o Claude Code (forma `args`, também sem shell);
//! o comando dos hooks do Codex usa aspas POSIX, e [`set`] recusa instalar com a explicação (PENDENTE).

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

fn path(places: &Places, agent: AgentKind) -> PathBuf {
    match agent {
        AgentKind::ClaudeCode => places.claude_skills.with_file_name("settings.json"),
        AgentKind::Codex => places.codex_config.with_file_name("hooks.json"),
        AgentKind::Omp => places.omp_mcp.with_file_name("extensions").join("agent-vision-session.ts"),
    }
}

/// Hook nosso: o comando com o carimbo no fim ou, na forma `args` (Claude Code no Windows), o `session-hook`
/// entre os argumentos.
fn owned(hook: &Value) -> bool {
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
    EVENTS.iter().all(|(event, _)| {
        doc["hooks"][event].as_array().into_iter().flatten().any(|group| {
            group["hooks"].as_array().into_iter().flatten().any(owned)
        })
    })
}

/// Serializa um argumento para o shell da CLI, inclusive quando contém aspas ou espaços.
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn set(places: &Places, agent: AgentKind, target: Option<(&Path, &str, &Path)>) -> anyhow::Result<()> {
    // PENDENTE (Windows): o comando dos hooks do Codex usa aspas POSIX, e o Codex do Windows não tem o shell
    // documentado. O Claude Code vai na forma `args` ([`CLAUDE_ARGS`]) e o Oh My Pi abre o `av` direto pela
    // extensão. Remover continua valendo.
    if cfg!(windows) && target.is_some() && agent == AgentKind::Codex {
        bail!(
            "os hooks de sessão de {} ainda não funcionam no Windows (o comando do hook depende do shell que a CLI \
             usa ali); no Oh My Pi eles funcionam",
            agent.label()
        );
    }
    let path = path(places, agent);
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
                let command = format!("{} --addr {} session-hook {} {kind} {}{STAMP}", quote(av), quote(addr), agent.as_str(), quote(db));
                json!({ "type": "command", "command": command, "timeout": 1 })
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
    if doc != original {
        if let Some(old) = old {
            write_atomic(&path.with_extension("json.av-hooks-backup"), old.as_bytes())?;
        }
        write_atomic(&path, &serde_json::to_vec_pretty(&doc)?)?;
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

    #[test]
    fn hooks_de_sessao_instalam_e_removem_nas_tres_clis() {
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
            // No Windows o Codex recusa sem mexer no arquivo (ver o topo do módulo).
            if cfg!(windows) && agent == AgentKind::Codex {
                assert!(set(&places, agent, target).is_err());
                assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap(), foreign);
                continue;
            }
            set(&places, agent, target).unwrap();
            assert!(installed(&places, agent));
            let first = std::fs::read(&path).unwrap();
            set(&places, agent, target).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), first);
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
