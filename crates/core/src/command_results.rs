//! O bloco com o resultado dos comandos executados pela conversa (ADR 0068), que o daemon junta no fim da mensagem do
//! usuário (`crates/daemon/src/terminal/report.rs`). Fica no log inteiro, como o agent o leu; quem mostra ou indexa a
//! mensagem usa só o que o usuário escreveu.

pub const OPEN: &str = "<command-results>";
pub const CLOSE: &str = "</command-results>";

/// O que o usuário escreveu, sem o bloco. Vazio quando a mensagem só levou comandos. Um pedido reenviado depois de uma falha
/// leva o bloco dele e, no fim, o dos comandos executados desde então.
pub fn own_text(message: &str) -> &str {
    let mut text = message;
    while text.trim_end().ends_with(CLOSE) {
        text = match text.rfind(&format!("{OPEN}\n")) {
            Some(0) => "",
            Some(at) if text[..at].ends_with("\n\n") => &text[..at - 2],
            _ => break,
        };
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_o_bloco_no_fim_sai_do_texto() {
        let block = format!("{OPEN}\nx\n[]\n{CLOSE}");
        assert_eq!(own_text(&block), "");
        assert_eq!(own_text(&format!("ação\n\n{block}")), "ação");
        assert_eq!(own_text(&format!("ação\n\n{block}\n\n{block}")), "ação");
        assert_eq!(own_text(&format!("{block}\n\n{block}")), "");
        for text in ["oi", &format!("{block}\n\nmais"), &format!("o que é {OPEN}\n{CLOSE}")] {
            assert_eq!(own_text(text), text);
        }
    }
}
