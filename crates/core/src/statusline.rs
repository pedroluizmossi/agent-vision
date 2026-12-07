//! Limites do plano que o statusline do Claude Code recebe.
//!
//! O Claude Code entrega ao comando do statusline (`statusLine` no `settings.json`) um JSON com
//! `rate_limits.five_hour` e `rate_limits.seven_day` (`used_percentage` de 0 a 100 e `resets_at` em
//! segundos), a cada atualização da linha e em qualquer conta. O script do usuário grava esse trecho
//! em `<pasta>/claude_code/<conta>.json` (a conta é o nome da pasta de configuração sem o ponto, como
//! em [`crate::sessions::claude_account`]), e o daemon lê aqui. Assim a conta usada só no terminal
//! também tem os limites, sem rede e sem token. O horário da leitura é o do arquivo.
//!
//! No Windows o script não é instalado ([`install`] recusa com a explicação): o Claude Code dali roda o
//! comando pelo Git Bash ou pelo PowerShell, e o script é de shell POSIX (PENDENTE).

use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::model::{AgentKind, LimitStatus, UsageLimit};
use crate::session_stats::{LimitKey, LimitReading};

/// Tamanho máximo de um arquivo de limites (o trecho tem poucas centenas de bytes).
const MAX_BYTES: u64 = 64 * 1024;

/// As leituras de `dir` (`<conta>.json` dentro de `claude_code/`), uma por conta. Arquivos ocultos,
/// grandes demais ou sem `rate_limits` ficam de fora.
pub fn read(dir: &Path) -> HashMap<LimitKey, LimitReading> {
    let mut out = HashMap::new();
    let Ok(entries) = std::fs::read_dir(dir.join(AgentKind::ClaudeCode.as_str())) else { return out };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        let Some(account) = path.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty() && !s.starts_with('.')) else { continue };
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() || meta.len() > MAX_BYTES {
            continue;
        }
        let Some(at) = meta.modified().ok().map(DateTime::<Utc>::from) else { continue };
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let Some(limits) = parse(&text) else { continue };
        out.insert((AgentKind::ClaudeCode, Some(account.to_owned())), LimitReading { at, limits, plan: None });
    }
    out
}

/// Janelas do `rate_limits` do statusline (aceita o JSON inteiro do statusline ou só o trecho).
fn parse(text: &str) -> Option<Vec<UsageLimit>> {
    let row: Value = serde_json::from_str(text).ok()?;
    let windows = row["rate_limits"].as_object()?;
    let limits: Vec<_> = windows
        .iter()
        .filter(|(_, v)| v.is_object())
        .map(|(name, v)| {
            let used = v["used_percentage"].as_f64().map(|u| u.clamp(0.0, 100.0));
            UsageLimit {
                window: crate::adapters::limit_window(name),
                used_percent: used,
                resets_at: v["resets_at"].as_i64().and_then(|s| DateTime::from_timestamp(s, 0)),
                status: if used.is_some_and(|u| u >= 100.0) { LimitStatus::Rejected } else { LimitStatus::Allowed },
            }
        })
        .collect();
    (!limits.is_empty()).then_some(limits)
}

/// Script que o app instala como statusline de uma conta: grava a entrada do Claude Code (com
/// `rate_limits`) para o daemon ler e passa a mesma entrada para o statusline que já existia.
const SCRIPT: &str = r#"#!/bin/sh
# agent-vision: repassa os limites do plano do Claude Code para o av e mostra o statusline de antes.
# Instalado pelo app (Configurações → Contas); tire por lá para voltar ao que era.
input=$(cat)
dir=__DIR__
conf=${CLAUDE_CONFIG_DIR:-$HOME/.claude}
conf=${conf%/}
account=${conf##*/}
while case $account in .*) true ;; *) false ;; esac; do account=${account#.}; done
case "$input" in
  *'"rate_limits"'*)
    if mkdir -p "$dir" 2>/dev/null && printf '%s' "$input" > "$dir/.$account.$$" 2>/dev/null; then
      mv -f "$dir/.$account.$$" "$dir/$account.json" 2>/dev/null || rm -f "$dir/.$account.$$"
    fi
    ;;
esac
if [ -n "$1" ]; then
  printf '%s' "$input" | sh -c "$1"
fi
"#;

/// Situação do statusline de uma conta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum StatuslineState {
    /// A conta não tem statusline.
    None,
    /// Tem um statusline que não repassa os limites ao av.
    Other,
    /// O statusline passa pelo script do av.
    Installed,
}

/// Aspas de shell: `'…'`, com as aspas simples de dentro escapadas.
fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn script_path(dir: &Path) -> std::path::PathBuf {
    dir.join("statusline.sh")
}

/// O `settings.json` da conta, seguindo o link quando ele aponta para outro arquivo (contas que
/// dividem a configuração, dotfiles).
fn settings_path(home: &Path) -> std::path::PathBuf {
    let path = home.join("settings.json");
    std::fs::canonicalize(&path).unwrap_or(path)
}

fn read_settings(path: &Path) -> anyhow::Result<serde_json::Map<String, Value>> {
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(Default::default()),
        Ok(text) => match serde_json::from_str(&text)? {
            Value::Object(map) => Ok(map),
            _ => anyhow::bail!("{} não é um objeto JSON", path.display()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.into()),
    }
}

/// Grava no lugar (arquivo temporário ao lado e `rename`), com as permissões que o arquivo tinha.
fn write_settings(path: &Path, map: &serde_json::Map<String, Value>) -> anyhow::Result<()> {
    let mut text = serde_json::to_string_pretty(map)?;
    text.push('\n');
    let tmp = path.with_extension(format!("json.av-{}", std::process::id()));
    std::fs::write(&tmp, text)?;
    if let Ok(meta) = std::fs::metadata(path) {
        std::fs::set_permissions(&tmp, meta.permissions())?;
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

/// Cópia do `statusLine` de antes, por arquivo de configuração (várias contas podem dividir um). Com hash
/// estável (FNV do caminho): o `DefaultHasher` pode mudar entre versões do Rust, e um daemon recompilado entre
/// `install` e `remove` não acharia a cópia e apagaria o statusline do usuário em vez de devolvê-lo.
fn backup_path(dir: &Path, settings: &Path) -> std::path::PathBuf {
    dir.join("statusline-backup").join(format!("{:016x}.json", crate::comms::fnv(&settings.to_string_lossy())))
}

/// O nome que as versões anteriores usavam, para achar a cópia de uma instalação antiga.
fn legacy_backup_path(dir: &Path, settings: &Path) -> std::path::PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    settings.hash(&mut hasher);
    dir.join("statusline-backup").join(format!("{:016x}.json", hasher.finish()))
}

/// O comando aponta para o script do av?
fn is_ours(command: &str, dir: &Path) -> bool {
    command.starts_with(&sh_quote(&script_path(dir).display().to_string()))
}

/// Situação do statusline da conta em `home`.
pub fn state(home: &Path, dir: &Path) -> StatuslineState {
    let Ok(settings) = read_settings(&settings_path(home)) else { return StatuslineState::Other };
    match settings.get("statusLine").and_then(|s| s["command"].as_str()) {
        Some(command) if is_ours(command, dir) => StatuslineState::Installed,
        Some(_) => StatuslineState::Other,
        None if settings.contains_key("statusLine") => StatuslineState::Other,
        None => StatuslineState::None,
    }
}

/// Horário da última leitura de limites que o statusline gravou para a conta.
pub fn last_reading(dir: &Path, account: &str) -> Option<DateTime<Utc>> {
    let path = dir.join(AgentKind::ClaudeCode.as_str()).join(format!("{account}.json"));
    std::fs::metadata(path).ok()?.modified().ok().map(DateTime::<Utc>::from)
}

/// Põe o script do av no statusline da conta em `home`. Um statusline que já existia continua
/// aparecendo (o script repassa a entrada para ele) e volta como era em [`remove`]; o resto do
/// `settings.json` fica igual. Instalar de novo só atualiza o script.
pub fn install(home: &Path, dir: &Path) -> anyhow::Result<()> {
    // PENDENTE (Windows): o Claude Code do Windows roda o `statusLine.command` pelo Git Bash ou, sem ele, pelo
    // PowerShell (docs do statusline, "Windows configuration"). O script daqui é `sh` e o comando usa aspas
    // POSIX, que o PowerShell não roda; e o statusline antigo, repassado como argumento, foi escrito para um
    // shell que o av não sabe qual é. Até haver uma forma conferida nos dois shells, não instala.
    if cfg!(windows) {
        anyhow::bail!(
            "o statusline do agent-vision ainda não funciona no Claude Code do Windows (ele roda o comando pelo Git Bash \
             ou pelo PowerShell, e o script do av é de shell POSIX); os limites do plano continuam vindo das tarefas"
        );
    }
    std::fs::create_dir_all(dir)?;
    let script = script_path(dir);
    std::fs::write(&script, SCRIPT.replace("__DIR__", &sh_quote(&dir.join(AgentKind::ClaudeCode.as_str()).display().to_string())))?;
    // No Windows não há bit de execução; o script roda pelo shell que o Claude Code usa (fase do shell).
    #[cfg(unix)]
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;

    let path = settings_path(home);
    let mut settings = read_settings(&path)?;
    let previous = settings.get("statusLine").cloned();
    if previous.as_ref().and_then(|s| s["command"].as_str()).is_some_and(|c| is_ours(c, dir)) {
        return Ok(());
    }
    let backup = backup_path(dir, &path);
    std::fs::create_dir_all(backup.parent().unwrap_or(dir))?;
    std::fs::write(&backup, serde_json::to_string_pretty(&serde_json::json!({ "settings": path, "statusLine": previous }))?)?;
    // O que já existia vai como argumento; tipo e opções (intervalo, margem) ficam como estavam.
    let original = previous.as_ref().and_then(|s| s["command"].as_str()).filter(|c| !c.trim().is_empty());
    let mut command = sh_quote(&script.display().to_string());
    if let Some(original) = original {
        command.push(' ');
        command.push_str(&sh_quote(original));
    }
    let mut line = match previous {
        Some(Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    };
    line.insert("type".into(), "command".into());
    line.insert("command".into(), command.into());
    if !line.contains_key("refreshInterval") {
        // Sem intervalo, a linha (e o repasse) só atualiza quando a conversa muda.
        line.insert("refreshInterval".into(), 60.into());
    }
    settings.insert("statusLine".into(), Value::Object(line));
    write_settings(&path, &settings)
}

/// Volta o statusline da conta ao que era antes de [`install`] (sem a cópia, tira o do av).
pub fn remove(home: &Path, dir: &Path) -> anyhow::Result<()> {
    let path = settings_path(home);
    let mut settings = read_settings(&path)?;
    let ours = settings.get("statusLine").and_then(|s| s["command"].as_str()).is_some_and(|c| is_ours(c, dir));
    if !ours {
        return Ok(());
    }
    let backup = [backup_path(dir, &path), legacy_backup_path(dir, &path)]
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| backup_path(dir, &path));
    let previous = std::fs::read_to_string(&backup)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .map(|v| v["statusLine"].clone())
        .filter(|v| !v.is_null());
    match previous {
        Some(line) => settings.insert("statusLine".into(), line),
        None => settings.remove("statusLine"),
    };
    write_settings(&path, &settings)?;
    let _ = std::fs::remove_file(backup);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_os_limites_de_cada_conta_pelo_nome_do_arquivo() {
        let dir = std::env::temp_dir().join(format!("av-statusline-{}", uuid::Uuid::new_v4()));
        let claude = dir.join("claude_code");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(
            claude.join("claude-work.json"),
            r#"{"rate_limits":{"five_hour":{"used_percentage":42.4,"resets_at":1795511400},"seven_day":{"used_percentage":7,"resets_at":1795900000}}}"#,
        )
        .unwrap();
        // O JSON inteiro do statusline também serve.
        std::fs::write(claude.join("claude.json"), r#"{"model":{"id":"x"},"rate_limits":{"five_hour":{"used_percentage":100,"resets_at":1795511400}}}"#).unwrap();
        // Ficam de fora: o temporário do script, outro formato e um JSON sem limites.
        std::fs::write(claude.join(".claude.tmp"), "{}").unwrap();
        std::fs::write(claude.join("notas.txt"), "x").unwrap();
        std::fs::write(claude.join("vazio.json"), r#"{"rate_limits":null}"#).unwrap();

        let read = read(&dir);
        assert_eq!(read.len(), 2);
        let work = &read[&(AgentKind::ClaudeCode, Some("claude-work".to_owned()))];
        let mut windows: Vec<_> = work.limits.iter().map(|l| (l.window.as_str(), l.used_percent, l.status)).collect();
        windows.sort_by(|a, b| a.0.cmp(b.0));
        assert_eq!(windows, [("five_hour", Some(42.4), LimitStatus::Allowed), ("weekly", Some(7.0), LimitStatus::Allowed)]);
        assert!(work.limits.iter().all(|l| l.resets_at.is_some()));
        let main = &read[&(AgentKind::ClaudeCode, Some("claude".to_owned()))];
        assert_eq!(main.limits[0].status, LimitStatus::Rejected);
        assert!(super::read(&dir.join("nao-existe")).is_empty());
    }
}

// Só no Unix: no Windows o `install` recusa (ver o topo do módulo; o teste de lá fica em `instalacao_windows`).
#[cfg(all(test, unix))]
mod instalacao {
    use super::*;

    fn run(script: &str, args: &[&str], input: &str, config_dir: &Path) -> String {
        use std::io::Write;
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg(script)
            .arg("sh")
            .args(args)
            .env("CLAUDE_CONFIG_DIR", config_dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    }

    #[test]
    fn instala_repassa_mantem_o_statusline_de_antes_e_desfaz() {
        let root = std::env::temp_dir().join(format!("av-sl-{}", uuid::Uuid::new_v4()));
        let (home, dir) = (root.join(".claude-work"), root.join("av limits"));
        std::fs::create_dir_all(&home).unwrap();
        let original = r#"{
  "model": "opus",
  "statusLine": {
    "type": "command",
    "command": "printf 'linha: %s' \"$(cat | head -c 12)\"",
    "padding": 1
  },
  "zeta": true
}
"#;
        std::fs::write(home.join("settings.json"), original).unwrap();
        assert_eq!(state(&home, &dir), StatuslineState::Other);

        install(&home, &dir).unwrap();
        assert_eq!(state(&home, &dir), StatuslineState::Installed);
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(home.join("settings.json")).unwrap()).unwrap();
        // O resto fica igual e na mesma ordem; o statusline guarda as opções e ganha o intervalo.
        assert_eq!(settings.as_object().unwrap().keys().collect::<Vec<_>>(), ["model", "statusLine", "zeta"]);
        assert_eq!(settings["statusLine"]["padding"], 1);
        assert_eq!(settings["statusLine"]["refreshInterval"], 60);
        // Instalar de novo não embrulha o script nele mesmo.
        install(&home, &dir).unwrap();
        let command = settings["statusLine"]["command"].as_str().unwrap().to_owned();
        let again: Value = serde_json::from_str(&std::fs::read_to_string(home.join("settings.json")).unwrap()).unwrap();
        assert_eq!(again["statusLine"]["command"], command.as_str());

        // Roda o comando como o Claude Code: grava a leitura da conta e mostra a linha de antes.
        let input = r#"{"model":{"id":"x"},"rate_limits":{"five_hour":{"used_percentage":33,"resets_at":1795511400}}}"#;
        let out = run(&command, &[], input, &home);
        assert_eq!(out, r#"linha: {"model":{"i"#);
        let read = read(&dir);
        assert_eq!(read[&(AgentKind::ClaudeCode, Some("claude-work".to_owned()))].limits[0].used_percent, Some(33.0));
        assert!(last_reading(&dir, "claude-work").is_some());

        // Cópia de uma instalação antiga (o nome com o hash de antes) ainda é achada ao desfazer.
        let settings_file = settings_path(&home);
        std::fs::rename(backup_path(&dir, &settings_file), legacy_backup_path(&dir, &settings_file)).unwrap();
        remove(&home, &dir).unwrap();
        assert_eq!(std::fs::read_to_string(home.join("settings.json")).unwrap(), serde_json::to_string_pretty(&serde_json::from_str::<Value>(original).unwrap()).unwrap() + "\n");
        assert_eq!(state(&home, &dir), StatuslineState::Other);
    }

    #[test]
    fn sem_statusline_instala_so_o_do_av_e_desfazer_tira() {
        let root = std::env::temp_dir().join(format!("av-sl-{}", uuid::Uuid::new_v4()));
        let (home, dir) = (root.join(".claude"), root.join("limits"));
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(state(&home, &dir), StatuslineState::None);
        install(&home, &dir).unwrap();
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(home.join("settings.json")).unwrap()).unwrap();
        let command = settings["statusLine"]["command"].as_str().unwrap();
        assert_eq!(run(command, &[], r#"{"rate_limits":{}}"#, &home), "");
        remove(&home, &dir).unwrap();
        assert_eq!(state(&home, &dir), StatuslineState::None);
    }

    #[test]
    fn conta_que_divide_o_settings_por_link_grava_no_arquivo_de_destino() {
        let root = std::env::temp_dir().join(format!("av-sl-{}", uuid::Uuid::new_v4()));
        let (main, work, dir) = (root.join(".claude"), root.join(".claude-work"), root.join("limits"));
        std::fs::create_dir_all(&main).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(main.join("settings.json"), "{}").unwrap();
        if !av_fake_cli::symlink(&main.join("settings.json"), &work.join("settings.json")) {
            return;
        }
        install(&work, &dir).unwrap();
        assert!(std::fs::symlink_metadata(work.join("settings.json")).unwrap().file_type().is_symlink());
        // As duas contas veem o mesmo statusline, e o script descobre a conta na hora.
        assert_eq!(state(&main, &dir), StatuslineState::Installed);
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(main.join("settings.json")).unwrap()).unwrap();
        let command = settings["statusLine"]["command"].as_str().unwrap();
        run(command, &[], r#"{"rate_limits":{"five_hour":{"used_percentage":5}}}"#, &main);
        run(command, &[], r#"{"rate_limits":{"five_hour":{"used_percentage":9}}}"#, &work);
        let read = read(&dir);
        assert_eq!(read.len(), 2);
    }
}

#[cfg(all(test, windows))]
mod instalacao_windows {
    use super::*;

    #[test]
    fn no_windows_recusa_instalar_e_nao_grava_nada() {
        let dir = tempfile::tempdir().unwrap();
        let (home, limits) = (dir.path().join(".claude"), dir.path().join("limits"));
        let error = install(&home, &limits).unwrap_err().to_string();
        assert!(error.contains("Windows"), "{error}");
        assert!(!home.exists() && !limits.exists());
        assert_eq!(state(&home, &limits), StatuslineState::None);
    }
}
