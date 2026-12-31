//! As preferências do usuário: o que todo agent deve saber do jeito dele de trabalhar (ADR 0108).
//!
//! - **Vão em toda tarefa nova**, de qualquer agent e origem, nas instruções dela. Por isso a lista é curta. O que vale para um
//!   projeto só fica nas instruções dele, que já existem.
//! - **Copiadas no envio**, como as do projeto: mudar a lista não mexe no que já existe, e o reenvio leva a de agora
//!   ([`without_block`] tira a anterior).
//! - **Só o usuário a muda.** O assistente propõe e espera o clique em qualquer nível: uma linha aqui alcança todo agent, e ele lê
//!   textos que outros escreveram.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Itens da lista e caracteres de cada um: ela vai no começo de toda conversa.
pub const MAX_ITEMS: usize = 20;
pub const MAX_CHARS: usize = 300;

const BLOCK_START: &str = "<!-- av:preferences -->";
const BLOCK_END: &str = "<!-- /av:preferences -->";

/// Quem escreveu a preferência. A do assistente entrou com o clique do usuário.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PreferenceSource {
    #[default]
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Preference {
    pub id: Uuid,
    pub text: String,
    #[serde(default)]
    pub source: PreferenceSource,
    pub created_at: DateTime<Utc>,
}

/// O texto como fica guardado: uma linha, sem segredo.
pub fn clean(text: &str) -> Result<String, String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.strip_prefix("- ").unwrap_or(&line);
    if line.is_empty() {
        return Err("escreva a preferência".into());
    }
    if line.chars().count() > MAX_CHARS {
        return Err(format!("uma preferência tem no máximo {MAX_CHARS} caracteres"));
    }
    if line.contains("<!--") || line.contains("-->") {
        return Err("a preferência não pode ter `<!--` nem `-->`".into());
    }
    if crate::redaction::redact(line) != line {
        return Err("o texto parece ter uma senha ou um token, e iria para todo agent: guarde o segredo no cofre".into());
    }
    Ok(line.to_owned())
}

/// Se os dois textos dizem o mesmo, sem contar maiúsculas nem o ponto final.
pub fn same(a: &str, b: &str) -> bool {
    let plain = |text: &str| text.trim().trim_end_matches('.').to_lowercase();
    plain(a) == plain(b)
}

/// O que entra nas instruções da tarefa. `None` sem nenhuma.
pub fn block(list: &[Preference]) -> Option<String> {
    if list.is_empty() {
        return None;
    }
    let lines: String = list.iter().map(|p| format!("- {}\n", p.text)).collect();
    Some(format!(
        "{BLOCK_START}\nPreferências do usuário, para qualquer trabalho. O pedido dele e as regras do projeto vêm antes, se disserem outra coisa:\n{lines}{BLOCK_END}"
    ))
}

/// As instruções sem o bloco que um envio anterior deixou.
pub fn without_block(instructions: &str) -> String {
    let parts = instructions.split_once(BLOCK_START).and_then(|(before, rest)| Some((before, rest.split_once(BLOCK_END)?.1)));
    match parts {
        Some((before, after)) => [before.trim_end(), after.trim_start()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n"),
        None => instructions.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preference(text: &str) -> Preference {
        Preference { id: Uuid::nil(), text: text.into(), source: PreferenceSource::User, created_at: Utc::now() }
    }

    #[test]
    fn o_texto_vira_uma_linha_e_segredo_nao_entra() {
        assert_eq!(clean("  - PR sempre\n  com   imagens ").unwrap(), "PR sempre com imagens");
        assert_eq!(clean("Senha: peça ao usuário, nunca escreva").unwrap(), "Senha: peça ao usuário, nunca escreva");
        for (text, says) in [
            (" \n ".to_owned(), "escreva"),
            ("x".repeat(MAX_CHARS + 1), "no máximo"),
            (format!("oi {BLOCK_END}"), "<!--"),
            ("Use o token ghp_abcdefghijklmnopqrstuvwxyz0123456789".to_owned(), "cofre"),
        ] {
            let error = clean(&text).unwrap_err();
            assert!(error.contains(says), "{text}: {error}");
        }
        assert!(same("PR com imagens.", " pr com imagens") && !same("PR com imagens", "PR sem imagens"));
    }

    #[test]
    fn o_bloco_sai_de_qualquer_lugar_e_o_resto_fica_igual() {
        assert_eq!(block(&[]), None);
        let made = block(&[preference("Responda em português"), preference("PR com imagens")]).unwrap();
        assert!(made.contains("- Responda em português\n- PR com imagens\n"), "{made}");
        assert_eq!(without_block(&format!("Antes\n\n{made}\n\nDepois")), "Antes\n\nDepois");
        assert_eq!(without_block(&made), "");
        for same in ["Sem bloco nenhum\n", "Cortado <!-- av:preferences --> sem fim"] {
            assert_eq!(without_block(same), same);
        }
    }
}
