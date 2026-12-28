//! O bloco com o resultado dos comandos executados pela conversa (ADR 0068), que o daemon junta no fim da mensagem do
//! usuário (`crates/daemon/src/terminal/report.rs`). Fica no log inteiro, como o agent o leu; quem mostra ou indexa a
//! mensagem usa só o que o usuário escreveu.

pub const OPEN: &str = "<command-results>";
pub const CLOSE: &str = "</command-results>";

/// O que o usuário escreveu, sem o bloco. Vazio quando a mensagem só levou comandos.
pub fn own_text(message: &str) -> &str {
    if !message.trim_end().ends_with(CLOSE) {
        return message;
    }
    match message.rfind(&format!("{OPEN}\n")) {
        Some(0) => "",
        Some(at) if message[..at].ends_with("\n\n") => &message[..at - 2],
        _ => message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_o_bloco_no_fim_sai_do_texto() {
        let block = format!("{OPEN}\nx\n[]\n{CLOSE}");
        assert_eq!(own_text(&block), "");
        assert_eq!(own_text(&format!("ação\n\n{block}")), "ação");
        for text in ["oi", &format!("{block}\n\nmais"), &format!("o que é {OPEN}\n{CLOSE}")] {
            assert_eq!(own_text(text), text);
        }
    }
}
