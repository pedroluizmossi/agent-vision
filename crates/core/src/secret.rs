//! Segredos do daemon: geração de tokens e comparação em tempo constante.
//!
//! O token mestre (`crates/daemon/src/token.rs`) e os tokens por tarefa do MCP saem daqui. Sem
//! dependência nova: dois UUID v4 (122 bits aleatórios cada, do gerador do sistema) em hex.

/// Token novo: 64 caracteres hexadecimais.
pub fn random_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// Compara dois segredos sem parar na primeira diferença, para o tempo de resposta não dizer quantos
/// caracteres do começo acertaram. O tamanho não é segredo (todo token tem 64 caracteres).
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_tem_64_hex_e_muda_a_cada_chamada() {
        let a = random_token();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, random_token());
    }

    #[test]
    fn comparacao_em_tempo_constante() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "abcd"));
        assert!(!constant_time_eq("", "a"));
    }
}
