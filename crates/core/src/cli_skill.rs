//! As skills embutidas no binário, que ficam na pasta de skills de cada CLI, no lugar do usuário: a `agent-vision`
//! ensina a usar o MCP e a `av`, e a `agent-vision-plugin`, a escrever um plugin. São duas porque a primeira manda
//! ignorá-la dentro de uma tarefa, e a segunda vale lá também.
//!
//! Regras:
//!
//! - **Só a pedido do usuário**, junto da ligação da CLI (`cli_link.rs`, a mesma exceção da decisão 0008).
//! - **Nunca mexe no que não é dela.** A última linha carimba o hash do texto: só uma cópia com o carimbo
//!   certo é atualizada ou apagada. Editada, de outra origem ou atrás de um link simbólico fica como está.
//! - **As duas andam juntas**, com um estado só ([`state`]): quem já tem a primeira vê "desatualizada" até receber a
//!   segunda, pelo mesmo botão ou pelo `av mcp install`.
//! - Orientação não é permissão: teto e alcance são do daemon (`manager/hub.rs`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Uma skill embutida: o nome, que é também o da pasta, e o texto.
#[derive(Debug, Clone, Copy)]
pub struct Bundled {
    pub name: &'static str,
    body: &'static str,
}

/// A principal, que dá o caminho mostrado na tela.
pub const MAIN: Bundled = Bundled { name: "agent-vision", body: include_str!("agent_vision_skill.md") };
pub const PLUGIN: Bundled = Bundled { name: "agent-vision-plugin", body: include_str!("agent_vision_plugin_skill.md") };
pub const ALL: [Bundled; 2] = [MAIN, PLUGIN];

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

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

impl Bundled {
    /// O arquivo como é instalado.
    pub fn text(&self) -> String {
        format!("{}{}", self.body, stamp(self.body))
    }

    pub fn file(&self, skills: &Path) -> PathBuf {
        skills.join(self.name).join("SKILL.md")
    }

    fn state(&self, skills: &Path) -> SkillState {
        let path = self.file(skills);
        let link = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_symlink());
        if link(&skills.join(self.name)) || link(&path) {
            return SkillState::Foreign;
        }
        if !exists(&path) {
            return SkillState::Missing;
        }
        let Ok(found) = std::fs::read_to_string(&path) else { return SkillState::Foreign };
        if found == self.text() {
            return SkillState::Current;
        }
        match found.rfind(STAMP) {
            Some(at) if found[at..] == stamp(&found[..at]) => SkillState::Outdated,
            _ => SkillState::Foreign,
        }
    }

    fn foreign(&self, skills: &Path) -> anyhow::Error {
        anyhow::anyhow!("a skill em {} foi editada ou não é do agent-vision; apague ou mova para instalar de novo", self.file(skills).display())
    }

    fn install(&self, skills: &Path) -> anyhow::Result<()> {
        match self.state(skills) {
            SkillState::Current => return Ok(()),
            SkillState::Foreign => return Err(self.foreign(skills)),
            SkillState::Missing | SkillState::Outdated => {}
        }
        let path = self.file(skills);
        let dir = skills.join(self.name);
        std::fs::create_dir_all(&dir)?;
        // Gravação atômica; o `persist` troca o nome, sem seguir link.
        let tmp = dir.join(format!(".SKILL.md.{}", uuid::Uuid::new_v4().simple()));
        std::fs::write(&tmp, self.text())?;
        std::fs::rename(&tmp, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        Ok(())
    }

    fn uninstall(&self, skills: &Path) -> anyhow::Result<()> {
        match self.state(skills) {
            SkillState::Missing => Ok(()),
            SkillState::Foreign => Err(self.foreign(skills)),
            SkillState::Current | SkillState::Outdated => {
                std::fs::remove_file(self.file(skills))?;
                let _ = std::fs::remove_dir(skills.join(self.name));
                Ok(())
            }
        }
    }
}

/// O nome é de uma skill que o agent-vision instala nas CLIs.
pub fn reserved(name: &str) -> bool {
    ALL.iter().any(|skill| skill.name == name)
}

/// O estado das duas, que é o da principal: com ela em dia, a outra faltando ou de outra versão conta como desatualizada. Uma
/// de plugins editada pelo usuário não pede nada: instalar não mexeria nela.
pub fn state(skills: &Path) -> SkillState {
    match (MAIN.state(skills), PLUGIN.state(skills)) {
        (SkillState::Current, SkillState::Missing | SkillState::Outdated) => SkillState::Outdated,
        (main, _) => main,
    }
}

/// Instala ou atualiza as duas. Uma editada fica como está e não impede a outra; só a principal editada vira erro.
pub fn install(skills: &Path) -> anyhow::Result<()> {
    keep_edited(&PLUGIN, skills, PLUGIN.install(skills))?;
    MAIN.install(skills)
}

/// Tira as duas, e a pasta de cada uma se ficar vazia. As editadas ficam, como em [`install`].
pub fn uninstall(skills: &Path) -> anyhow::Result<()> {
    keep_edited(&PLUGIN, skills, PLUGIN.uninstall(skills))?;
    MAIN.uninstall(skills)
}

fn keep_edited(skill: &Bundled, skills: &Path, done: anyhow::Result<()>) -> anyhow::Result<()> {
    if skill.state(skills) == SkillState::Foreign { Ok(()) } else { done }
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
        std::fs::write(MAIN.file(&skills), format!("texto antigo\n{}", stamp("texto antigo\n"))).unwrap();
        assert_eq!(state(&skills), SkillState::Outdated);
        install(&skills).unwrap();
        assert_eq!(state(&skills), SkillState::Current);
        // Editada fica como está.
        let edited = format!("{}minha nota\n", MAIN.text());
        std::fs::write(MAIN.file(&skills), &edited).unwrap();
        assert_eq!(state(&skills), SkillState::Foreign);
        assert!(install(&skills).is_err() && uninstall(&skills).is_err());
        assert_eq!(std::fs::read_to_string(MAIN.file(&skills)).unwrap(), edited);
        // Um arquivo do usuário ao lado sobrevive à remoção.
        std::fs::write(MAIN.file(&skills), MAIN.text()).unwrap();
        std::fs::write(skills.join(MAIN.name).join("nota.md"), "x").unwrap();
        uninstall(&skills).unwrap();
        assert!(!MAIN.file(&skills).exists() && skills.join(MAIN.name).join("nota.md").exists());
        uninstall(&skills).unwrap();
    }

    #[test]
    fn a_de_plugins_acompanha_a_principal() {
        let dir = tempfile::tempdir().unwrap();
        let skills = dir.path().join("skills");
        // Quem ligou a CLI antes só tem a principal: aparece como desatualizada, e instalar traz a outra.
        MAIN.install(&skills).unwrap();
        assert_eq!(state(&skills), SkillState::Outdated);
        install(&skills).unwrap();
        assert_eq!((state(&skills), PLUGIN.state(&skills)), (SkillState::Current, SkillState::Current));
        // Editada, ela fica como está e não atrapalha a principal.
        std::fs::write(PLUGIN.file(&skills), "minha").unwrap();
        assert_eq!(state(&skills), SkillState::Current);
        std::fs::remove_file(MAIN.file(&skills)).unwrap();
        install(&skills).unwrap();
        uninstall(&skills).unwrap();
        assert!(!MAIN.file(&skills).exists());
        assert_eq!(std::fs::read_to_string(PLUGIN.file(&skills)).unwrap(), "minha");
        // Intacta, sai junto.
        std::fs::remove_file(PLUGIN.file(&skills)).unwrap();
        install(&skills).unwrap();
        uninstall(&skills).unwrap();
        assert!(!skills.join(PLUGIN.name).exists());
    }

    #[test]
    fn nao_grava_atras_de_link() {
        let dir = tempfile::tempdir().unwrap();
        let (skills, other) = (dir.path().join("skills"), dir.path().join("dotfiles"));
        std::fs::create_dir_all(&skills).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        if !av_fake_cli::symlink(&other, &skills.join(MAIN.name)) {
            return;
        }
        assert_eq!(state(&skills), SkillState::Foreign);
        assert!(install(&skills).is_err());
        assert!(std::fs::read_dir(&other).unwrap().next().is_none());
    }

    #[test]
    fn texto_tem_cabecalho_e_recusa_dentro_de_tarefa() {
        for skill in ALL {
            assert!(skill.text().starts_with(&format!("---\nname: {}\ndescription: ", skill.name)));
        }
        assert!(MAIN.body.contains(crate::adapters::TASK_ENV));
        for tool in crate::orchestration::TOOLS.iter().filter(|t| t.name != "cancel") {
            assert!(MAIN.body.contains(&format!("`{}`", tool.name)), "{}", tool.name);
        }
    }
}
