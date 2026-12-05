//! A skill `agent-vision`, embutida no binário, que ensina as CLIs a usar o MCP e a `av`. Fica na pasta de
//! skills de cada CLI, no lugar do usuário.
//!
//! Regras:
//!
//! - **Só a pedido do usuário**, junto da ligação da CLI (`cli_link.rs`, a mesma exceção da decisão 0008).
//! - **Nunca mexe no que não é dela.** A última linha carimba o hash do texto: só uma cópia com o carimbo
//!   certo é atualizada ou apagada. Editada, de outra origem ou atrás de um link simbólico fica como está.
//! - Orientação não é permissão: teto e alcance são do daemon (`manager/hub.rs`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Nome da skill e da pasta dela.
pub const NAME: &str = "agent-vision";
const BODY: &str = include_str!("agent_vision_skill.md");
const STAMP: &str = "<!-- agent-vision:skill ";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum SkillState {
    Missing,
    Current,
    /// De outra versão do agent-vision, sem edição: dá para atualizar.
    Outdated,
    /// Editada, de outra origem ou um link: o agent-vision não mexe.
    Foreign,
}

fn stamp(body: &str) -> String {
    let hash: String = Sha256::digest(body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    format!("{STAMP}{hash} -->\n")
}

/// O arquivo como é instalado.
pub fn text() -> String {
    format!("{BODY}{}", stamp(BODY))
}

pub fn file(skills: &Path) -> PathBuf {
    skills.join(NAME).join("SKILL.md")
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

pub fn state(skills: &Path) -> SkillState {
    let path = file(skills);
    let link = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_symlink());
    if link(&skills.join(NAME)) || link(&path) {
        return SkillState::Foreign;
    }
    if !exists(&path) {
        return SkillState::Missing;
    }
    let Ok(found) = std::fs::read_to_string(&path) else { return SkillState::Foreign };
    if found == text() {
        return SkillState::Current;
    }
    match found.rfind(STAMP) {
        Some(at) if found[at..] == stamp(&found[..at]) => SkillState::Outdated,
        _ => SkillState::Foreign,
    }
}

fn foreign(skills: &Path) -> anyhow::Error {
    anyhow::anyhow!("a skill em {} foi editada ou não é do agent-vision; apague ou mova para instalar de novo", file(skills).display())
}

/// Instala ou atualiza.
pub fn install(skills: &Path) -> anyhow::Result<()> {
    match state(skills) {
        SkillState::Current => return Ok(()),
        SkillState::Foreign => return Err(foreign(skills)),
        SkillState::Missing | SkillState::Outdated => {}
    }
    let path = file(skills);
    let dir = skills.join(NAME);
    std::fs::create_dir_all(&dir)?;
    // Gravação atômica; o `persist` troca o nome, sem seguir link.
    let tmp = dir.join(format!(".SKILL.md.{}", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, text())?;
    std::fs::rename(&tmp, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

/// Tira a skill, e a pasta dela se ficar vazia.
pub fn uninstall(skills: &Path) -> anyhow::Result<()> {
    match state(skills) {
        SkillState::Missing => Ok(()),
        SkillState::Foreign => Err(foreign(skills)),
        SkillState::Current | SkillState::Outdated => {
            std::fs::remove_file(file(skills))?;
            let _ = std::fs::remove_dir(skills.join(NAME));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instala_atualiza_e_tira_so_o_que_e_dela() {
        let dir = tempfile::tempdir().unwrap();
        let skills = dir.path().join("skills");
        assert_eq!(state(&skills), SkillState::Missing);
        install(&skills).unwrap();
        assert_eq!(state(&skills), SkillState::Current);
        // Uma versão anterior, intacta, é trocada.
        std::fs::write(file(&skills), format!("texto antigo\n{}", stamp("texto antigo\n"))).unwrap();
        assert_eq!(state(&skills), SkillState::Outdated);
        install(&skills).unwrap();
        assert_eq!(state(&skills), SkillState::Current);
        // Editada fica como está.
        let edited = format!("{}minha nota\n", text());
        std::fs::write(file(&skills), &edited).unwrap();
        assert_eq!(state(&skills), SkillState::Foreign);
        assert!(install(&skills).is_err() && uninstall(&skills).is_err());
        assert_eq!(std::fs::read_to_string(file(&skills)).unwrap(), edited);
        // Um arquivo do usuário ao lado sobrevive à remoção.
        std::fs::write(file(&skills), text()).unwrap();
        std::fs::write(skills.join(NAME).join("nota.md"), "x").unwrap();
        uninstall(&skills).unwrap();
        assert!(!file(&skills).exists() && skills.join(NAME).join("nota.md").exists());
        uninstall(&skills).unwrap();
    }

    #[test]
    fn nao_grava_atras_de_link() {
        let dir = tempfile::tempdir().unwrap();
        let (skills, other) = (dir.path().join("skills"), dir.path().join("dotfiles"));
        std::fs::create_dir_all(&skills).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        if !av_fake_cli::symlink(&other, &skills.join(NAME)) {
            return;
        }
        assert_eq!(state(&skills), SkillState::Foreign);
        assert!(install(&skills).is_err());
        assert!(std::fs::read_dir(&other).unwrap().next().is_none());
    }

    #[test]
    fn texto_tem_cabecalho_e_recusa_dentro_de_tarefa() {
        assert!(text().starts_with(&format!("---\nname: {NAME}\ndescription: ")));
        assert!(BODY.contains(crate::adapters::TASK_ENV));
        for tool in crate::orchestration::TOOLS.iter().filter(|t| t.name != "cancel") {
            assert!(BODY.contains(&format!("`{}`", tool.name)), "{}", tool.name);
        }
    }
}
