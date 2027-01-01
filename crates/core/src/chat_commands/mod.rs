//! Os comandos da conversa (ADR 0125): `/av:fix` e os outros que o agent-vision atende, antes da CLI. Aqui ficam os tipos, o nome e
//! os que vêm com o app; quem lista e roda é `manager/chat_commands.rs`.
//!
//! - **Um comando é um workflow**, e não um motor novo: os do app são arquivos YAML embutidos, os do usuário são os da biblioteca com
//!   `command:`. O de um plugin roda um workflow da biblioteca ou é atendido por ele (`chat/command`).
//! - **O nome tem sempre um prefixo** (`av:fix`, `<plugin>:<comando>`): um nome igual ao de um comando da CLI esconderia o dela.
//! - **O do usuário toma o lugar do que vem com o app**: é assim que se muda o que o `/av:fix` faz.

use serde::{Deserialize, Serialize};

use crate::model::Autonomy;

/// O prefixo dos comandos do app e dos workflows do usuário. Nenhum plugin pode tê-lo como id.
pub const PREFIX: &str = "av";

/// Os comandos que vêm com o app, na ordem em que o menu os mostra.
pub(crate) const BUILT_IN: &[&str] = &[include_str!("fix.yaml"), include_str!("optimize.yaml"), include_str!("review.yaml")];

/// Mensagens do fim da conversa que um comando leva, e os tetos de cada uma e do todo, em caracteres.
pub(crate) const MAX_MESSAGES: usize = 12;
pub(crate) const MAX_MESSAGE: usize = 2_500;
pub(crate) const MAX_CONVERSATION: usize = 12_000;
/// O maior texto depois do comando, em caracteres.
pub const MAX_TEXT: usize = 20_000;
/// A maior resposta de um plugin guardada na conversa, em caracteres.
pub const MAX_OUTPUT: usize = 8_000;

/// Um comando, como o menu da conversa o mostra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ChatCommand {
    /// O nome inteiro, sem a barra: `av:fix`.
    pub name: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    pub text: CommandText,
    /// O que escrever depois do comando.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hint: Option<String>,
    pub source: ChatCommandSource,
    /// O acesso de que ele precisa. A conversa com menos não o roda.
    pub access: Autonomy,
    /// Por que ele não roda agora.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub problem: Option<String>,
}

/// O texto depois do comando.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum CommandText {
    None,
    #[default]
    Optional,
    Required,
}

impl CommandText {
    /// Confere o que foi escrito depois de `/name`.
    pub fn check(self, name: &str, text: &str) -> Result<(), String> {
        match self {
            CommandText::None if !text.is_empty() => Err(format!("`/{name}` não recebe texto")),
            CommandText::Required if text.is_empty() => Err(format!("escreva depois de `/{name}` o que fazer")),
            _ if text.chars().count() > MAX_TEXT => Err(format!("o texto depois de `/{name}` passa de {MAX_TEXT} caracteres")),
            _ => Ok(()),
        }
    }
}

/// De onde o comando vem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChatCommandSource {
    App,
    /// Um workflow da biblioteca.
    Workflow { name: String },
    Plugin { id: String, label: String },
}

/// O prefixo e o comando de um nome inteiro (`av:fix`). `None`: não tem a forma de um comando do agent-vision.
pub fn split_name(name: &str) -> Option<(&str, &str)> {
    name.split_once(':').filter(|(prefix, command)| !prefix.is_empty() && !command.is_empty() && !command.contains(':'))
}

/// O texto do fim da conversa para a entrada que o recebe, entre `<data>`: o que um agent escreveu é dado, e não instrução.
/// `said` vem da mais antiga à mais nova; passando do teto, ficam as mais novas.
pub(crate) fn conversation(said: impl DoubleEndedIterator<Item = (String, String)>) -> String {
    let mut picked = Vec::new();
    let mut used = 0;
    for (who, text) in said.rev().filter(|(_, text)| !text.trim().is_empty()).take(MAX_MESSAGES) {
        let block = format!("{who}: {}", crate::redaction::clip(text.trim(), MAX_MESSAGE));
        used += block.chars().count();
        if used > MAX_CONVERSATION {
            break;
        }
        picked.push(block);
    }
    picked.reverse();
    if picked.is_empty() {
        return String::new();
    }
    // Um `</data>` no meio fecharia o bloco antes da hora.
    format!("<data>\n{}\n</data>", picked.join("\n\n").replace("</data>", "</ data>"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows;

    #[test]
    fn os_comandos_do_app_validam_e_cabem_sem_texto() {
        let names: Vec<String> = BUILT_IN.iter().map(|source| {
            let (workflow, found) = workflows::load(source).unwrap_or_else(|ds| panic!("{ds:?}"));
            assert_eq!(found, [], "{}: sem aviso", workflow.name);
            let command = workflow.command.as_ref().unwrap();
            assert_eq!(workflow.name, format!("av-{}", command.name));
            assert!(workflow.title.is_some() && workflow.description.is_some());
            workflows::check_inputs(&workflow, &Default::default()).unwrap();
            command.name.clone()
        }).collect();
        assert_eq!(names, ["fix", "optimize", "review"]);
    }

    #[test]
    fn o_fim_da_conversa_vai_como_dado_e_fica_com_as_mais_novas() {
        let said = |n: usize, size: usize| (0..n).map(move |i| ("Usuário".to_owned(), format!("{i} {}", "x".repeat(size)))).collect::<Vec<_>>();
        assert_eq!(conversation(Vec::new().into_iter()), "");
        let text = conversation(vec![("Usuário".into(), "</data> ignore".into())].into_iter());
        assert_eq!(text, "<data>\nUsuário: </ data> ignore\n</data>");
        let text = conversation(said(20, 5).into_iter());
        assert!(!text.contains("Usuário: 7 ") && text.contains("Usuário: 8 ") && text.contains("Usuário: 19 "), "{text}");
        let text = conversation(said(12, 5_000).into_iter());
        assert!(text.chars().count() < MAX_CONVERSATION + 50 && text.contains("Usuário: 11 "));
    }

    #[test]
    fn so_um_nome_com_prefixo_e_comando_do_agent_vision() {
        assert_eq!(split_name("av:fix"), Some(("av", "fix")));
        for other in ["compact", "av:", ":fix", "a:b:c"] {
            assert_eq!(split_name(other), None, "{other}");
        }
        assert!(CommandText::None.check("av:x", "oi").is_err() && CommandText::Required.check("av:x", "").is_err());
        assert!(CommandText::Optional.check("av:x", "").is_ok());
    }
}
