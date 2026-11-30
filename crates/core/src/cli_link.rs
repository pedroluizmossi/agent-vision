//! Liga as CLIs do usuário ao agent-vision (decisão 0013): registra o `av mcp` como servidor MCP
//! `agent-vision` no Claude Code, no Codex e no Oh My Pi, para as sessões do terminal receberem as
//! conexões e skills.
//!
//! Regras:
//!
//! - **Só a pedido do usuário** (botão no app ou `av mcp install`). É a segunda exceção à regra de não
//!   escrever nas pastas das CLIs (decisão 0008), como o statusline.
//! - **Pela própria CLI quando ela tem o comando:** `claude mcp add --scope user` e `codex mcp add`. O Oh
//!   My Pi não tem: o `mcp.json` dele ganha (ou perde) só a entrada `agent-vision`, com backup do arquivo
//!   anterior ao lado (`mcp.json.av-backup`) e gravação atômica.
//! - **Ler o estado é só leitura** (`~/.claude.json`, `config.toml`, `mcp.json`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::AgentKind;

/// Nome do servidor nas CLIs.
pub const SERVER_NAME: &str = "agent-vision";

/// Uma CLI e se ela está ligada ao agent-vision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CliLink {
    pub agent: AgentKind,
    /// A CLI foi achada (no PATH do daemon, ou a pasta de configuração existe).
    pub available: bool,
    /// Já tem o servidor `agent-vision`.
    pub linked: bool,
    /// O comando registrado, quando ligado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Onde a configuração fica.
    pub config: String,
    /// O programa registrado existe (um `av` movido ou apagado deixa a CLI sem as ferramentas).
    pub command_found: bool,
    /// A skill que ensina a usar o agent-vision (`cli_skill.rs`) e onde ela fica.
    pub skill: crate::cli_skill::SkillState,
    pub skill_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_hooks: Option<bool>,
}

/// Onde ficam as configurações.
#[derive(Debug, Clone)]
pub struct Places {
    /// `~/.claude.json` da conta principal.
    pub claude_json: PathBuf,
    pub codex_config: PathBuf,
    pub omp_mcp: PathBuf,
    pub claude_skills: PathBuf,
    pub codex_skills: PathBuf,
    pub omp_skills: PathBuf,
}

impl Places {
    /// A partir do `HOME` e das pastas que o daemon usa.
    pub fn new(home: &Path, claude_primary: Option<&Path>, codex_home: &Path, omp_home: &Path) -> Self {
        // Na pasta padrão (`~/.claude`), o arquivo fica no HOME; com `CLAUDE_CONFIG_DIR`, dentro da pasta.
        let claude_json = match claude_primary {
            Some(dir) if dir != home.join(".claude") => dir.join(".claude.json"),
            _ => home.join(".claude.json"),
        };
        Self {
            claude_json,
            codex_config: codex_home.join("config.toml"),
            omp_mcp: omp_home.join("mcp.json"),
            claude_skills: claude_primary.map_or_else(|| home.join(".claude"), Path::to_path_buf).join("skills"),
            codex_skills: codex_home.join("skills"),
            omp_skills: omp_home.join("skills"),
        }
    }

    /// A pasta de skills da CLI.
    pub fn skills(&self, agent: AgentKind) -> &Path {
        match agent {
            AgentKind::ClaudeCode => &self.claude_skills,
            AgentKind::Codex => &self.codex_skills,
            AgentKind::Omp => &self.omp_skills,
        }
    }
}

fn describe(command: &Value, args: &Value) -> Option<String> {
    let command = command.as_str()?;
    let args: Vec<&str> = args.as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    Some(std::iter::once(command).chain(args).collect::<Vec<_>>().join(" "))
}

/// O programa existe: pelo caminho, ou no PATH.
fn found(entry: Option<&Value>) -> bool {
    entry.and_then(|v| v["command"].as_str()).is_some_and(|c| which::which(c).is_ok())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// O estado das três CLIs. `programs` diz qual binário foi achado para cada uma.
pub fn status(places: &Places, programs: &dyn Fn(AgentKind) -> Option<PathBuf>) -> Vec<CliLink> {
    let claude = read_json(&places.claude_json).map(|doc| doc["mcpServers"][SERVER_NAME].clone()).filter(|v| !v.is_null());
    let codex = std::fs::read_to_string(&places.codex_config)
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|doc| doc.get("mcp_servers")?.get(SERVER_NAME).cloned());
    let omp = read_json(&places.omp_mcp).map(|doc| doc["mcpServers"][SERVER_NAME].clone()).filter(|v| !v.is_null());
    let codex_json = codex.as_ref().and_then(|v| serde_json::to_value(v).ok());
    let skill = |agent| crate::cli_skill::state(places.skills(agent));
    let skill_path = |agent| crate::cli_skill::file(places.skills(agent)).display().to_string();
    vec![
        CliLink {
            agent: AgentKind::ClaudeCode,
            available: programs(AgentKind::ClaudeCode).is_some(),
            linked: claude.is_some(),
            command: claude.as_ref().and_then(|v| describe(&v["command"], &v["args"])),
            config: places.claude_json.display().to_string(),
            command_found: found(claude.as_ref()),
            skill: skill(AgentKind::ClaudeCode),
            skill_path: skill_path(AgentKind::ClaudeCode),
            session_hooks: Some(crate::cli_hooks::installed(places, AgentKind::ClaudeCode)),
        },
        CliLink {
            agent: AgentKind::Codex,
            available: programs(AgentKind::Codex).is_some(),
            linked: codex.is_some(),
            command: codex.as_ref().and_then(|v| {
                let as_json = serde_json::to_value(v).ok()?;
                describe(&as_json["command"], &as_json["args"])
            }),
            config: places.codex_config.display().to_string(),
            command_found: found(codex_json.as_ref()),
            skill: skill(AgentKind::Codex),
            skill_path: skill_path(AgentKind::Codex),
            session_hooks: Some(crate::cli_hooks::installed(places, AgentKind::Codex)),
        },
        CliLink {
            agent: AgentKind::Omp,
            available: programs(AgentKind::Omp).is_some() || places.omp_mcp.parent().is_some_and(Path::is_dir),
            linked: omp.is_some(),
            command: omp.as_ref().and_then(|v| describe(&v["command"], &v["args"])),
            config: places.omp_mcp.display().to_string(),
            command_found: found(omp.as_ref()),
            skill: skill(AgentKind::Omp),
            skill_path: skill_path(AgentKind::Omp),
            session_hooks: Some(crate::cli_hooks::installed(places, AgentKind::Omp)),
        },
    ]
}

fn run(program: &Path, args: &[&str]) -> anyhow::Result<()> {
    let output = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| anyhow::anyhow!("não deu para rodar {}: {e}", program.display()))?;
    if output.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&output.stderr);
    let out = String::from_utf8_lossy(&output.stdout);
    let line = err.lines().chain(out.lines()).find(|l| !l.trim().is_empty()).unwrap_or_default();
    anyhow::bail!("{} {} falhou: {}", program.display(), args.join(" "), line.chars().take(300).collect::<String>())
}

/// Grava o `mcp.json` do Oh My Pi com `change` aplicado, guardando o anterior em `mcp.json.av-backup`.
fn edit_omp(path: &Path, change: impl FnOnce(&mut serde_json::Map<String, Value>)) -> anyhow::Result<()> {
    let mut doc = match std::fs::read(path) {
        Ok(bytes) => {
            std::fs::write(path.with_extension("json.av-backup"), &bytes)?;
            serde_json::from_slice::<Value>(&bytes).map_err(|e| anyhow::anyhow!("{} não é JSON válido: {e}", path.display()))?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e.into()),
    };
    let root = doc.as_object_mut().ok_or_else(|| anyhow::anyhow!("{} não é um objeto JSON", path.display()))?;
    let servers = root.entry("mcpServers").or_insert_with(|| json!({}));
    let servers = servers.as_object_mut().ok_or_else(|| anyhow::anyhow!("mcpServers não é um objeto em {}", path.display()))?;
    change(servers);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.av-tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&doc)?)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Registra `av mcp` na CLI `agent`. `program` é a CLI (para Claude Code e Codex); `av` é o binário do `av`.
pub fn link(agent: AgentKind, places: &Places, program: Option<&Path>, av: &Path) -> anyhow::Result<()> {
    let av = av.display().to_string();
    match agent {
        AgentKind::ClaudeCode | AgentKind::Codex => {
            let program = program.ok_or_else(|| anyhow::anyhow!("`{}` não foi encontrado no PATH do daemon", agent.binary()))?;
            // Troca a entrada que existir (o `add` recusa nome repetido).
            let _ = unlink(agent, places, Some(program));
            match agent {
                AgentKind::ClaudeCode => run(program, &["mcp", "add", "--scope", "user", SERVER_NAME, "--", &av, "mcp"]),
                _ => run(program, &["mcp", "add", SERVER_NAME, "--", &av, "mcp"]),
            }
        }
        AgentKind::Omp => edit_omp(&places.omp_mcp, |servers| {
            servers.insert(SERVER_NAME.into(), json!({ "type": "stdio", "command": av, "args": ["mcp"] }));
        }),
    }
}

/// Tira o `agent-vision` da CLI `agent`.
pub fn unlink(agent: AgentKind, places: &Places, program: Option<&Path>) -> anyhow::Result<()> {
    match agent {
        AgentKind::ClaudeCode | AgentKind::Codex => {
            let program = program.ok_or_else(|| anyhow::anyhow!("`{}` não foi encontrado no PATH do daemon", agent.binary()))?;
            match agent {
                AgentKind::ClaudeCode => run(program, &["mcp", "remove", "--scope", "user", SERVER_NAME]),
                _ => run(program, &["mcp", "remove", SERVER_NAME]),
            }
        }
        AgentKind::Omp => {
            if !places.omp_mcp.exists() {
                return Ok(());
            }
            edit_omp(&places.omp_mcp, |servers| {
                servers.remove(SERVER_NAME);
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_cli(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let log = dir.join(format!("{name}.log"));
        std::fs::write(&path, format!("#!/bin/sh\necho \"$@\" >> {}\n", log.display())).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn liga_e_desliga_as_tres_clis() {
        let dir = tempfile::tempdir().unwrap();
        let places = Places {
            claude_json: dir.path().join(".claude.json"),
            codex_config: dir.path().join("codex/config.toml"),
            omp_mcp: dir.path().join("omp/mcp.json"),
            claude_skills: dir.path().join("skills/claude"),
            codex_skills: dir.path().join("skills/codex"),
            omp_skills: dir.path().join("skills/omp"),
        };
        let claude = fake_cli(dir.path(), "claude");
        let codex = fake_cli(dir.path(), "codex");
        let av = Path::new("/usr/local/bin/av");
        link(AgentKind::ClaudeCode, &places, Some(&claude), av).unwrap();
        link(AgentKind::Codex, &places, Some(&codex), av).unwrap();
        let claude_log = std::fs::read_to_string(dir.path().join("claude.log")).unwrap();
        assert!(claude_log.contains("mcp add --scope user agent-vision -- /usr/local/bin/av mcp"), "{claude_log}");
        assert!(claude_log.starts_with("mcp remove"), "troca a entrada que existir");
        assert!(std::fs::read_to_string(dir.path().join("codex.log")).unwrap().contains("mcp add agent-vision -- /usr/local/bin/av mcp"));

        std::fs::create_dir_all(dir.path().join("omp")).unwrap();
        std::fs::write(&places.omp_mcp, r#"{"mcpServers":{"outro":{"command":"x"}},"$schema":"s"}"#).unwrap();
        link(AgentKind::Omp, &places, None, av).unwrap();
        let doc = read_json(&places.omp_mcp).unwrap();
        assert_eq!(doc["mcpServers"]["agent-vision"]["args"], json!(["mcp"]));
        assert_eq!(doc["mcpServers"]["outro"]["command"], "x", "o resto do arquivo fica");
        assert!(places.omp_mcp.with_extension("json.av-backup").exists());

        std::fs::write(&places.claude_json, r#"{"mcpServers":{"agent-vision":{"command":"/usr/local/bin/av","args":["mcp"]}}}"#).unwrap();
        let found = status(&places, &|kind| (kind != AgentKind::Codex).then(|| PathBuf::from("/x")));
        assert!(found[0].linked && found[0].command.as_deref() == Some("/usr/local/bin/av mcp"));
        assert!(!found[1].available && !found[1].linked);
        assert!(found[2].linked);
        assert!(!found[0].command_found, "o av registrado não existe aqui");
        assert_eq!(found[0].skill, crate::cli_skill::SkillState::Missing);
        crate::cli_skill::install(places.skills(AgentKind::Codex)).unwrap();
        assert_eq!(status(&places, &|_| None)[1].skill, crate::cli_skill::SkillState::Current);

        unlink(AgentKind::Omp, &places, None).unwrap();
        assert!(read_json(&places.omp_mcp).unwrap()["mcpServers"].get("agent-vision").is_none());
        assert!(link(AgentKind::Codex, &places, None, av).is_err(), "sem a CLI no PATH");
    }

    #[test]
    fn arquivo_do_claude_conforme_a_pasta() {
        let home = Path::new("/home/u");
        assert_eq!(Places::new(home, Some(&home.join(".claude")), home, home).claude_json, home.join(".claude.json"));
        assert_eq!(
            Places::new(home, Some(&home.join(".claude-work")), home, home).claude_json,
            home.join(".claude-work/.claude.json")
        );
    }
}
