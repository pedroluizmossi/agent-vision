//! Filtro de segredos para textos enviados a agents e aos provedores.

/// Encurta `text` para até `max` caracteres, com reticências.
pub fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

const REDACTED: &str = "[segredo removido]";

/// Prefixos de tokens conhecidos (OpenAI, Anthropic, GitHub, GitLab, Slack, AWS, Google...).
const TOKEN_PREFIXES: &[&str] = &[
    "sk-", "sk_live_", "sk_test_", "rk_live_", "ghp_", "gho_", "ghs_", "ghu_", "ghr_", "github_pat_", "glpat-",
    "xoxb-", "xoxp-", "xoxa-", "xoxs-", "AKIA", "ASIA", "AIza", "ya29.", "hf_", "npm_", "pypi-",
];

/// Nomes de campos cujo valor é segredo (`password=...`, `"api_key": "..."`).
const SECRET_KEYS: &[&str] = &[
    "password", "passwd", "secret", "token", "api_key", "apikey", "api-key", "access_key", "private_key",
    "client_secret", "authorization",
];

fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '+' | '=')
}

/// Troca por `[segredo removido]` o que parece credencial: tokens com prefixo conhecido, `Bearer ...`,
/// valores de campos como `password` e `api_key`, e blocos de chave privada.
pub fn redact(text: &str) -> String {
    let text = redact_private_keys(text);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let prev = (i > 0).then(|| chars[i - 1]);
        let at_boundary = prev.is_none_or(|c| !c.is_ascii_alphanumeric());
        if at_boundary && let Some(end) = token_at(&chars, i) {
            out.push_str(REDACTED);
            i = end;
            continue;
        }
        if at_boundary && let Some((keep, end)) = assignment_at(&chars, i) {
            out.extend(&chars[i..keep]);
            out.push_str(REDACTED);
            i = end;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Fim de um token com prefixo conhecido (ou depois de `Bearer `) que começa em `i`.
fn token_at(chars: &[char], i: usize) -> Option<usize> {
    let rest: String = chars[i..chars.len().min(i + 16)].iter().collect();
    let start = if rest.to_ascii_lowercase().starts_with("bearer ") {
        let mut j = i + 7;
        while j < chars.len() && chars[j] == ' ' {
            j += 1;
        }
        j
    } else if TOKEN_PREFIXES.iter().any(|prefix| rest.starts_with(prefix)) {
        i
    } else {
        return None;
    };
    let mut end = start;
    while end < chars.len() && token_char(chars[end]) {
        end += 1;
    }
    (end - start >= 16).then_some(end)
}

/// Um campo de segredo em `i` (`token = abc`, `"password": "abc"`): devolve onde o valor começa e acaba.
fn assignment_at(chars: &[char], i: usize) -> Option<(usize, usize)> {
    let lower: String = chars[i..chars.len().min(i + 24)].iter().collect::<String>().to_lowercase();
    let key = SECRET_KEYS.iter().find(|key| lower.starts_with(*key))?;
    let mut j = i + key.chars().count();
    // O nome pode continuar depois de `_` ou `-` (`token_value`), mas não colado (`tokenizer`).
    if j < chars.len() && chars[j].is_ascii_alphanumeric() {
        return None;
    }
    while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_' || chars[j] == '-') {
        j += 1;
    }
    let skip = |j: &mut usize, set: &[char]| {
        while *j < chars.len() && set.contains(&chars[*j]) {
            *j += 1;
        }
    };
    skip(&mut j, &['"', '\'', ' ']);
    if j >= chars.len() || !matches!(chars[j], '=' | ':') {
        return None;
    }
    j += 1;
    skip(&mut j, &[' ', '"', '\'']);
    // `Authorization: Bearer xyz`: o segredo é a palavra depois do esquema.
    let scheme: String = chars[j..chars.len().min(j + 7)].iter().collect::<String>().to_lowercase();
    if scheme.starts_with("bearer ") || scheme.starts_with("basic ") {
        j += if scheme.starts_with("bearer ") { 7 } else { 6 };
        skip(&mut j, &[' ']);
    }
    let start = j;
    let mut end = start;
    while end < chars.len() && !chars[end].is_whitespace() && !matches!(chars[end], '"' | '\'' | ',' | '}' | ';' | '&') {
        end += 1;
    }
    // Valor curto demais (ou referência a variável) não é segredo: `token: null`, `password=$PASS`.
    let value: String = chars[start..end].iter().collect();
    // Um texto já filtrado passa de novo sem mudar.
    let filtered = chars[start..].iter().take(REDACTED.chars().count()).copied().eq(REDACTED.chars());
    let reference = filtered || value.starts_with('$') || value.starts_with('<') || value == "null" || value == "true" || value == "false";
    (end - start >= 6 && !reference).then_some((start, end))
}

fn redact_private_keys(text: &str) -> String {
    const BEGIN: &str = "-----BEGIN ";
    const END: &str = "-----END ";
    const DASHES: &str = "-----";
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(BEGIN) {
        // O cabeçalho vai até os cinco traços que o fecham: `-----BEGIN RSA PRIVATE KEY-----`,
        // `-----BEGIN PGP PRIVATE KEY BLOCK-----`.
        let label_start = start + BEGIN.len();
        let Some(label_len) = rest[label_start..].find(DASHES) else { break };
        let header_end = label_start + label_len + DASHES.len();
        if !rest[label_start..label_start + label_len].contains("PRIVATE KEY") {
            // Um certificado ou chave pública antes não pode esconder a chave privada que vem depois.
            out.push_str(&rest[..header_end]);
            rest = &rest[header_end..];
            continue;
        }
        out.push_str(&rest[..start]);
        out.push_str(REDACTED);
        match rest[header_end..].find(END) {
            Some(end) => {
                let tail = &rest[header_end + end + END.len()..];
                let close = tail.find(DASHES).map_or(tail.len(), |i| i + DASHES.len());
                rest = &tail[close..];
            }
            None => rest = "",
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtro_remove_tokens_campos_de_segredo_e_chaves_privadas() {
        let text = "export OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwx e Authorization: Bearer abcdefghijklmnopqrstu \
                    {\"password\": \"hunter2hunter\"} token=ghp_0123456789abcdefghijABCDEFGHIJ \
                    -----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY----- fim";
        let clean = redact(text);
        for secret in ["sk-abcdef", "abcdefghijklmnopqrstu", "hunter2hunter", "ghp_0123", "MIIE"] {
            assert!(!clean.contains(secret), "{secret} vazou: {clean}");
        }
        assert!(clean.contains("fim"));
        // Referências e valores curtos ficam.
        assert_eq!(redact("password=$SENHA e token: null"), "password=$SENHA e token: null");
        assert_eq!(redact("o desk-top skill"), "o desk-top skill");
    }

    #[test]
    fn filtro_remove_chave_pgp_e_chave_depois_de_certificado() {
        let pgp = "antes -----BEGIN PGP PRIVATE KEY BLOCK-----\nlQOYBGSegredo\n-----END PGP PRIVATE KEY BLOCK----- depois";
        let clean = redact(pgp);
        assert!(!clean.contains("lQOYBGSegredo"), "{clean}");
        assert!(clean.starts_with("antes ") && clean.ends_with(" depois"), "{clean}");

        let both = "-----BEGIN CERTIFICATE-----\nMIIBcert\n-----END CERTIFICATE-----\n\
                    -----BEGIN PRIVATE KEY-----\nMIIEsegredo\n-----END PRIVATE KEY-----";
        let clean = redact(both);
        assert!(!clean.contains("MIIEsegredo"), "{clean}");
        assert!(clean.contains("MIIBcert"), "o certificado não é segredo: {clean}");
    }
}
