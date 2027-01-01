//! Liga as CLIs do usuário ao agent-vision (decisão 0013): registra o `av mcp` como servidor MCP
//! `agent-vision` no Claude Code, no Codex, no Oh My Pi e no Antigravity, para as sessões do terminal receberem as
//! conexões e skills.
//!
//! Regras:
//!
//! - **Só a pedido do usuário** (botão no app ou `av mcp install`). É a segunda exceção à regra de não
//!   escrever nas pastas das CLIs (decisão 0008), como o statusline.
//! - **Pela própria CLI quando ela tem o comando:** `claude mcp add --scope user`, `codex mcp add` e `agy mcp add`. O Oh
//!   My Pi não tem: o `mcp.json` dele ganha (ou perde) só a entrada `agent-vision`, com backup do arquivo
//!   anterior ao lado (`mcp.json.av-backup`) e gravação atômica.
//! - **Ler o estado é só leitura** (`~/.claude.json`, `config.toml`, `mcp.json`).
//! - **Uma entrada por conta do Claude Code** (`~/.claude`, `~/.claude-work`...): cada conta tem o próprio
//!   `.claude.json`, skills e hooks. O `claude mcp` roda com o `CLAUDE_CONFIG_DIR` da conta, ou sem a
//!   variável na pasta padrão (ver [`crate::sessions::claude_config_env`]).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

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
    /// A conta do Claude Code (`claude`, `claude-work`...), só quando há mais de uma: identifica a conta nos
    /// pedidos e no nome mostrado. Sem ela, a principal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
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
    /// O `.claude.json` da conta do Claude Code destes caminhos.
    pub claude_json: PathBuf,
    /// O nome da conta (`claude`, `claude-work`...).
    pub claude_account: String,
    /// O `CLAUDE_CONFIG_DIR` com que o `claude mcp` roda; `None` tira a variável (pasta padrão).
    pub claude_config_dir: Option<PathBuf>,
    pub codex_config: PathBuf,
    pub omp_mcp: PathBuf,
    pub claude_skills: PathBuf,
    pub codex_skills: PathBuf,
    pub omp_skills: PathBuf,
    /// O `mcp_config.json` global do Antigravity (`~/.gemini/config`), lido para o estado; quem grava é o `agy mcp`.
    pub agy_mcp: PathBuf,
    pub agy_skills: PathBuf,
}

impl Places {
    /// A partir do `HOME`, da pasta da conta do Claude Code (`None` é a padrão) e das outras pastas.
    pub fn new(home: &Path, claude_dir: Option<&Path>, codex_home: &Path, omp_home: &Path) -> Self {
        let default = home.join(".claude");
        let claude_dir = claude_dir.map_or_else(|| default.clone(), Path::to_path_buf);
        // Na pasta padrão (`~/.claude`), o arquivo fica no HOME; com `CLAUDE_CONFIG_DIR`, dentro da pasta.
        let claude_config_dir = (claude_dir != default).then(|| claude_dir.clone());
        let claude_json = match &claude_config_dir {
            Some(dir) => dir.join(".claude.json"),
            None => home.join(".claude.json"),
        };
        Self {
            claude_json,
            claude_account: crate::sessions::claude_account(&claude_dir),
            claude_config_dir,
            codex_config: codex_home.join("config.toml"),
            omp_mcp: omp_home.join("mcp.json"),
            claude_skills: claude_dir.join("skills"),
            codex_skills: codex_home.join("skills"),
            omp_skills: omp_home.join("skills"),
            agy_mcp: home.join(".gemini").join("config").join("mcp_config.json"),
            agy_skills: home.join(".gemini").join("config").join("skills"),
        }
    }

    /// A pasta de skills da CLI.
    pub fn skills(&self, agent: AgentKind) -> &Path {
        match agent {
            AgentKind::ClaudeCode => &self.claude_skills,
            AgentKind::Codex => &self.codex_skills,
            AgentKind::Omp => &self.omp_skills,
            AgentKind::Agy => &self.agy_skills,
        }
    }
}

fn describe(command: &Value, args: &Value) -> Option<String> {
    let command = command.as_str()?;
    let args: Vec<&str> = args.as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    Some(std::iter::once(command).chain(args).collect::<Vec<_>>().join(" "))
}

/// O arquivo do `av` neste sistema.
pub const AV_FILE: &str = if cfg!(windows) { "av.exe" } else { "av" };

/// A cópia do `av` que o daemon do app mantém (ADR 0119).
static KEPT_AV: OnceLock<PathBuf> = OnceLock::new();

/// Diz onde está a cópia do `av` que veio com o app. Vale a primeira chamada, na subida do daemon.
pub fn set_kept_av(path: PathBuf) {
    let _ = KEPT_AV.set(path);
}

/// Onde o app põe o `av` que o usuário pede para baixar: `~/.local/bin`.
pub fn user_av() -> Option<PathBuf> {
    Some(crate::paths::home()?.join(".local").join("bin").join(AV_FILE))
}

/// O `av` que as CLIs vão abrir: o próprio executável quando o daemon é o `av daemon`; senão a cópia do que veio com o app, que é
/// da versão deste daemon; senão o `av` do PATH ou de `~/.local/bin`.
pub fn av_binary() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    own_av(&exe, KEPT_AV.get().map(PathBuf::as_path)).or_else(|| {
        let binary = which::which("av").ok();
        #[cfg(windows)]
        let binary = binary.or_else(|| crate::process::installed_agent("av").filter(|p| p.extension().is_some_and(|e| e == "exe")));
        binary.or_else(|| user_av().filter(|av| av.is_file()))
    })
}

/// O `av` deste daemon: ele mesmo, ou a cópia do app, se ainda existir.
fn own_av(exe: &Path, kept: Option<&Path>) -> Option<PathBuf> {
    // `file_stem`: no Windows o executável é `av.exe`.
    if exe.file_stem().is_some_and(|n| n == "av") {
        return Some(exe.to_owned());
    }
    kept.filter(|av| av.is_file()).map(Path::to_path_buf)
}

/// O programa existe: pelo caminho, ou no PATH.
fn found(entry: Option<&Value>) -> bool {
    entry.and_then(|v| v["command"].as_str()).is_some_and(|c| which::which(c).is_ok())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// O estado do Claude Code na conta de `places`.
pub fn claude_status(places: &Places, programs: &dyn Fn(AgentKind) -> Option<PathBuf>) -> CliLink {
    let claude = read_json(&places.claude_json).map(|doc| doc["mcpServers"][SERVER_NAME].clone()).filter(|v| !v.is_null());
    let skills = places.skills(AgentKind::ClaudeCode);
    CliLink {
        agent: AgentKind::ClaudeCode,
        account: Some(places.claude_account.clone()),
        available: programs(AgentKind::ClaudeCode).is_some(),
        linked: claude.is_some(),
        command: claude.as_ref().and_then(|v| describe(&v["command"], &v["args"])),
        config: places.claude_json.display().to_string(),
        command_found: found(claude.as_ref()),
        skill: crate::cli_skill::state(skills),
        skill_path: crate::cli_skill::MAIN.file(skills).display().to_string(),
        session_hooks: Some(crate::cli_hooks::installed(places, AgentKind::ClaudeCode)),
    }
}

/// A entrada `agent-vision` no `mcp_config.json` global do Antigravity.
fn agy_entry(places: &Places) -> Option<Value> {
    read_json(&places.agy_mcp).map(|doc| doc["mcpServers"][SERVER_NAME].clone()).filter(|v| !v.is_null())
}

/// O estado das CLIs (o Claude Code na conta de `places`). `programs` diz qual binário foi achado
/// para cada uma.
pub fn status(places: &Places, programs: &dyn Fn(AgentKind) -> Option<PathBuf>) -> Vec<CliLink> {
    let codex = std::fs::read_to_string(&places.codex_config)
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|doc| doc.get("mcp_servers")?.get(SERVER_NAME).cloned());
    let omp = read_json(&places.omp_mcp).map(|doc| doc["mcpServers"][SERVER_NAME].clone()).filter(|v| !v.is_null());
    let codex_json = codex.as_ref().and_then(|v| serde_json::to_value(v).ok());
    let skill = |agent| crate::cli_skill::state(places.skills(agent));
    let skill_path = |agent| crate::cli_skill::MAIN.file(places.skills(agent)).display().to_string();
    vec![
        claude_status(places, programs),
        CliLink {
            agent: AgentKind::Codex,
            account: None,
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
            account: None,
            available: programs(AgentKind::Omp).is_some() || places.omp_mcp.parent().is_some_and(Path::is_dir),
            linked: omp.is_some(),
            command: omp.as_ref().and_then(|v| describe(&v["command"], &v["args"])),
            config: places.omp_mcp.display().to_string(),
            command_found: found(omp.as_ref()),
            skill: skill(AgentKind::Omp),
            skill_path: skill_path(AgentKind::Omp),
            session_hooks: Some(crate::cli_hooks::installed(places, AgentKind::Omp)),
        },
        {
            let agy = agy_entry(places);
            CliLink {
                agent: AgentKind::Agy,
                account: None,
                available: programs(AgentKind::Agy).is_some(),
                linked: agy.is_some(),
                command: agy.as_ref().and_then(|v| describe(&v["command"], &v["args"])),
                config: places.agy_mcp.display().to_string(),
                command_found: found(agy.as_ref()),
                skill: skill(AgentKind::Agy),
                skill_path: skill_path(AgentKind::Agy),
                session_hooks: Some(crate::cli_hooks::installed(places, AgentKind::Agy)),
            }
        },
    ]
}

/// `output` que tenta de novo, com espera curta e crescente, quando o executável está aberto para escrita
/// (`ETXTBSY`, só no Unix): logo depois de gravar o arquivo (a CLI acabou de ser atualizada, ou a CLI falsa
/// dos testes), um processo criado nesse instante por outra thread segura o descritor de escrita até o
/// próprio `exec`. Outro erro sai na hora. O mesmo do `spawn_when_not_busy` do ai-memory, no daemon.
#[cfg(unix)]
fn output_when_not_busy(command: &mut std::process::Command) -> std::io::Result<std::process::Output> {
    let mut attempt = 0;
    loop {
        match command.output() {
            Err(e) if e.raw_os_error() == Some(libc::ETXTBSY) && attempt < 5 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(10 << attempt));
            }
            result => return result,
        }
    }
}

#[cfg(not(unix))]
fn output_when_not_busy(command: &mut std::process::Command) -> std::io::Result<std::process::Output> {
    command.output()
}

/// Roda a CLI. No Claude Code, com a pasta da conta de `places`.
fn run(agent: AgentKind, places: &Places, program: &Path, args: &[&str]) -> anyhow::Result<()> {
    let mut command = crate::process::agent_command(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    if agent == AgentKind::ClaudeCode {
        match &places.claude_config_dir {
            Some(dir) => command.env("CLAUDE_CONFIG_DIR", dir),
            None => command.env_remove("CLAUDE_CONFIG_DIR"),
        };
    }
    command.args(args).stdin(std::process::Stdio::null());
    let output = output_when_not_busy(&mut command).map_err(|e| anyhow::anyhow!("não deu para rodar {}: {e}", program.display()))?;
    if output.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&output.stderr);
    let out = String::from_utf8_lossy(&output.stdout);
    let line = err.lines().chain(out.lines()).find(|l| !l.trim().is_empty()).unwrap_or_default();
    anyhow::bail!("{} {} falhou: {}", program.display(), args.join(" "), line.chars().take(300).collect::<String>())
}

/// Grava o `mcp.json` do Oh My Pi com `change` aplicado, guardando o anterior em `mcp.json.av-backup`.
/// Um link (dotfiles) é seguido, e o arquivo e a cópia ficam com as permissões que ele tinha: os servidores
/// podem levar segredo no `env`.
fn edit_omp(path: &Path, change: impl FnOnce(&mut serde_json::Map<String, Value>)) -> anyhow::Result<()> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let permissions = std::fs::metadata(&target).ok().map(|meta| meta.permissions());
    let write = |file: &Path, bytes: &[u8]| -> std::io::Result<()> {
        std::fs::write(file, bytes)?;
        permissions.clone().map_or(Ok(()), |permissions| std::fs::set_permissions(file, permissions))
    };
    let mut doc = match std::fs::read(path) {
        Ok(bytes) => {
            write(&path.with_extension("json.av-backup"), &bytes)?;
            serde_json::from_slice::<Value>(&bytes).map_err(|e| anyhow::anyhow!("{} não é JSON válido: {e}", path.display()))?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e.into()),
    };
    let root = doc.as_object_mut().ok_or_else(|| anyhow::anyhow!("{} não é um objeto JSON", path.display()))?;
    let servers = root.entry("mcpServers").or_insert_with(|| json!({}));
    let servers = servers.as_object_mut().ok_or_else(|| anyhow::anyhow!("mcpServers não é um objeto em {}", path.display()))?;
    change(servers);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = target.with_extension("json.av-tmp");
    write(&tmp, &serde_json::to_vec_pretty(&doc)?)?;
    std::fs::rename(tmp, &target)?;
    Ok(())
}

/// Registra `av mcp` na CLI `agent`. `program` é a CLI (para Claude Code e Codex); `av` é o binário do `av`.
pub fn link(agent: AgentKind, places: &Places, program: Option<&Path>, av: &Path) -> anyhow::Result<()> {
    let av = av.display().to_string();
    match agent {
        AgentKind::ClaudeCode | AgentKind::Codex | AgentKind::Agy => {
            let program = program.ok_or_else(|| anyhow::anyhow!("`{}` não foi encontrado no PATH do daemon", agent.binary()))?;
            // Troca a entrada que existir (o `add` recusa nome repetido). O `agy mcp add` já atualiza.
            if agent != AgentKind::Agy {
                let _ = unlink(agent, places, Some(program));
            }
            match agent {
                AgentKind::ClaudeCode => run(agent, places, program, &["mcp", "add", "--scope", "user", SERVER_NAME, "--", &av, "mcp"]),
                _ => run(agent, places, program, &["mcp", "add", SERVER_NAME, "--", &av, "mcp"]),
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
        // Sem a entrada, o `agy mcp remove` falharia: não há o que tirar.
        AgentKind::Agy if !agy_entry(places).is_some() => Ok(()),
        AgentKind::ClaudeCode | AgentKind::Codex | AgentKind::Agy => {
            let program = program.ok_or_else(|| anyhow::anyhow!("`{}` não foi encontrado no PATH do daemon", agent.binary()))?;
            match agent {
                AgentKind::ClaudeCode => run(agent, places, program, &["mcp", "remove", "--scope", "user", SERVER_NAME]),
                _ => run(agent, places, program, &["mcp", "remove", SERVER_NAME]),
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
        let log = av_fake_cli::sh_path(&dir.join(format!("{name}.log")));
        // No Claude Code, grava a pasta da conta antes dos argumentos: `-` quando a variável não chega. As outras CLIs herdam
        // a do ambiente de quem roda o teste, que não diz nada delas.
        let account = if name == "claude" { "${CLAUDE_CONFIG_DIR:--} " } else { "" };
        av_fake_cli::sh(&dir.join(name), &format!("echo \"{account}$@\" >> '{log}'"))
    }

    #[test]
    fn liga_e_desliga_as_tres_clis() {
        let dir = tempfile::tempdir().unwrap();
        let places = Places {
            claude_json: dir.path().join(".claude.json"),
            claude_account: "claude".into(),
            claude_config_dir: None,
            codex_config: dir.path().join("codex/config.toml"),
            omp_mcp: dir.path().join("omp/mcp.json"),
            claude_skills: dir.path().join("skills/claude"),
            codex_skills: dir.path().join("skills/codex"),
            omp_skills: dir.path().join("skills/omp"),
            agy_mcp: dir.path().join("gemini/config/mcp_config.json"),
            agy_skills: dir.path().join("skills/agy"),
        };
        let claude = fake_cli(dir.path(), "claude");
        let codex = fake_cli(dir.path(), "codex");
        let agy = fake_cli(dir.path(), "agy");
        let av = Path::new("/usr/local/bin/av");
        link(AgentKind::ClaudeCode, &places, Some(&claude), av).unwrap();
        link(AgentKind::Codex, &places, Some(&codex), av).unwrap();
        // O Antigravity pelo `agy mcp add`, que atualiza a entrada sem tirar antes; sem a entrada, desligar não roda a CLI.
        link(AgentKind::Agy, &places, Some(&agy), av).unwrap();
        unlink(AgentKind::Agy, &places, Some(&agy)).unwrap();
        assert_eq!(std::fs::read_to_string(dir.path().join("agy.log")).unwrap().trim(), "mcp add agent-vision -- /usr/local/bin/av mcp");
        std::fs::create_dir_all(dir.path().join("gemini/config")).unwrap();
        std::fs::write(&places.agy_mcp, r#"{"mcpServers":{"agent-vision":{"command":"/usr/local/bin/av","args":["mcp"]}}}"#).unwrap();
        let agy_link = status(&places, &|_| None).into_iter().find(|l| l.agent == AgentKind::Agy).unwrap();
        assert!(agy_link.linked && agy_link.command.as_deref() == Some("/usr/local/bin/av mcp"));
        unlink(AgentKind::Agy, &places, Some(&agy)).unwrap();
        assert!(std::fs::read_to_string(dir.path().join("agy.log")).unwrap().ends_with("\nmcp remove agent-vision\n"));
        let claude_log = std::fs::read_to_string(dir.path().join("claude.log")).unwrap();
        assert!(claude_log.contains("mcp add --scope user agent-vision -- /usr/local/bin/av mcp"), "{claude_log}");
        assert!(claude_log.starts_with("- mcp remove"), "troca a entrada que existir, na pasta padrão: {claude_log}");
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

    #[cfg(unix)]
    #[test]
    fn ligar_o_omp_mantem_o_link_e_as_permissoes_do_mcp_json() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let places = Places::new(dir.path(), None, &dir.path().join("codex"), &dir.path().join("omp"));
        std::fs::create_dir_all(dir.path().join("omp")).unwrap();
        std::fs::create_dir_all(dir.path().join("dotfiles")).unwrap();
        let real = dir.path().join("dotfiles/mcp.json");
        std::fs::write(&real, r#"{"mcpServers":{"x":{"command":"x","env":{"API_KEY":"segredo"}}}}"#).unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, &places.omp_mcp).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        link(AgentKind::Omp, &places, None, Path::new("/usr/local/bin/av")).unwrap();
        assert!(places.omp_mcp.symlink_metadata().unwrap().is_symlink(), "o link dos dotfiles continua");
        assert!(read_json(&real).unwrap()["mcpServers"]["agent-vision"].is_object(), "a mudança vai para o destino");
        assert_eq!(mode(&real), 0o600);
        assert_eq!(mode(&places.omp_mcp.with_extension("json.av-backup")), 0o600, "a cópia leva os mesmos segredos");
    }

    #[test]
    fn o_av_do_app_vale_enquanto_existir() {
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join(AV_FILE);
        let (app, av) = (Path::new("/app/agent-vision-app"), Path::new("/usr/bin").join(AV_FILE));
        assert_eq!(own_av(app, Some(&kept)), None, "apagado: procura no PATH");
        std::fs::write(&kept, "").unwrap();
        assert_eq!(own_av(app, Some(&kept)), Some(kept.clone()));
        assert_eq!(own_av(&av, Some(&kept)), Some(av), "o `av daemon` é o próprio executável");
        assert_eq!(own_av(app, None), None);
    }

    #[test]
    fn arquivo_do_claude_conforme_a_pasta() {
        let home = Path::new("/home/u");
        let main = Places::new(home, Some(&home.join(".claude")), home, home);
        assert_eq!(main.claude_json, home.join(".claude.json"));
        assert_eq!((main.claude_account.as_str(), main.claude_config_dir), ("claude", None));
        let work = Places::new(home, Some(&home.join(".claude-work")), home, home);
        assert_eq!(work.claude_json, home.join(".claude-work/.claude.json"));
        assert_eq!(work.claude_account, "claude-work");
        assert_eq!(work.claude_config_dir.as_deref(), Some(home.join(".claude-work").as_path()));
        assert_eq!(work.skills(AgentKind::ClaudeCode), home.join(".claude-work/skills"));
    }

    #[test]
    fn liga_cada_conta_do_claude_na_propria_pasta() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let claude = fake_cli(home, "claude");
        let av = Path::new("/usr/local/bin/av");
        let work = Places::new(home, Some(&home.join(".claude-work")), &home.join("codex"), &home.join("omp"));
        link(AgentKind::ClaudeCode, &work, Some(&claude), av).unwrap();
        let log = std::fs::read_to_string(home.join("claude.log")).unwrap();
        let expected = format!("{} mcp add --scope user agent-vision", home.join(".claude-work").display());
        assert!(log.lines().all(|l| l.starts_with(&home.join(".claude-work").display().to_string())), "{log}");
        assert!(log.contains(&expected), "{log}");

        std::fs::create_dir_all(home.join(".claude-work")).unwrap();
        std::fs::write(&work.claude_json, r#"{"mcpServers":{"agent-vision":{"command":"/usr/local/bin/av","args":["mcp"]}}}"#).unwrap();
        let found = claude_status(&work, &|_| Some(PathBuf::from("/x")));
        assert_eq!(found.account.as_deref(), Some("claude-work"));
        assert!(found.linked);
        let main = Places::new(home, None, &home.join("codex"), &home.join("omp"));
        assert!(!claude_status(&main, &|_| None).linked, "a outra conta não fica ligada junto");
    }
}
