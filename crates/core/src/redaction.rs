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

/// Prefixos de tokens conhecidos (OpenAI, Anthropic, GitHub, GitLab, Slack, AWS, Google, Docker, Atlassian...).
const TOKEN_PREFIXES: &[&str] = &[
    "sk-", "sk_live_", "sk_test_", "rk_live_", "rk_test_", "whsec_", "gsk_", "ghp_", "gho_", "ghs_", "ghu_", "ghr_", "github_pat_", "glpat-",
    "glrt-", "dckr_pat_", "dop_v1_", "lin_api_", "shpat_", "tskey-", "ATATT3", "xapp-", "xoxb-", "xoxp-", "xoxa-", "xoxs-", "AKIA", "ASIA", "AIza", "ya29.", "hf_", "npm_", "pypi-", "eyJ",
];

/// Nomes de campos cujo valor é segredo (`password=...`, `"api_key": "..."`).
const SECRET_KEYS: &[&str] = &[
    "password", "passwd", "secret", "token", "api_key", "apikey", "api-key", "access_key", "private_key",
    "client_secret", "authorization", "accesskey", "secretkey", "privatekey", "accountkey", "sharedaccesskey", "passphrase",
    "senha", "pwd",
];

fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '+' | '=')
}

/// Troca por `[segredo removido]` o que parece credencial: tokens com prefixo conhecido, `Bearer ...`,
/// valores de campos como `password` e `apiKey`, a senha de um endereço e blocos de chave privada.
pub fn redact(text: &str) -> String {
    let text = redact_private_keys(text);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    // A senha do endereço que está sendo lido: o usuário antes dela ainda passa pelas outras regras (pode ser um token).
    let mut password = None;
    while i < chars.len() {
        password = url_password(&chars, i).or(password);
        if let Some((_, end)) = password.filter(|(start, _)| *start == i) {
            out.push_str(REDACTED);
            i = end;
            continue;
        }
        let prev = (i > 0).then(|| chars[i - 1]);
        let at_boundary = prev.is_none_or(|c| !c.is_ascii_alphanumeric());
        if at_boundary && let Some(end) = token_at(&chars, i) {
            out.push_str(REDACTED);
            i = end;
            continue;
        }
        // `accessToken`, `dbPassword`: a maiúscula depois de uma minúscula também começa um nome.
        let word = at_boundary || (chars[i].is_ascii_uppercase() && prev.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
        if word && let Some((keep, end)) = assignment_at(&chars, i) {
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

/// `chars` começa por `prefix` (ASCII).
fn starts_with(chars: &[char], prefix: &str, any_case: bool) -> bool {
    let same = |c: char, p: u8| c == p as char || (any_case && c.eq_ignore_ascii_case(&(p as char)));
    let prefix = prefix.as_bytes();
    // Quase nada passa da primeira letra.
    chars.len() >= prefix.len() && same(chars[0], prefix[0]) && chars.iter().zip(prefix).all(|(c, p)| same(*c, *p))
}

/// Fim de um token com prefixo conhecido (ou depois de `Bearer `) que começa em `i`.
fn token_at(chars: &[char], i: usize) -> Option<usize> {
    // Sem montar texto: isto roda em cada começo de palavra.
    let starts = |prefix: &str| starts_with(&chars[i..], prefix, false);
    let start = if starts_with(&chars[i..], "bearer ", true) {
        let mut j = i + 7;
        while j < chars.len() && chars[j] == ' ' {
            j += 1;
        }
        j
    } else if TOKEN_PREFIXES.iter().any(|prefix| starts(prefix)) {
        i
    } else {
        return None;
    };
    let mut end = start;
    while end < chars.len() && token_char(chars[end]) {
        end += 1;
    }
    let body = &chars[start..end];
    let real = if starts("npm_") || starts("hf_") || starts("gsk_") {
        // Os tokens do npm, do Hugging Face e do Groq não têm `_` no miolo; as variáveis e funções de mesmo começo
        // (`npm_config_registry`, `gsk_render_node_unref` do GTK) têm.
        body.iter().filter(|c| **c == '_').count() == 1 && body.iter().any(char::is_ascii_digit)
    } else if starts("xapp-") {
        // `xapp-1-A0…`; `xapp-symbolic-icons` é um pacote.
        body.get(5).is_some_and(char::is_ascii_digit)
    } else if starts("pypi-") {
        // Os tokens do PyPI são `pypi-AgE…`; `pypi-proxy/simple` é o caminho de um espelho.
        starts("pypi-AgE")
    } else if starts("eyJ") {
        // JWT: três partes. Só o começo é um JSON qualquer em base64.
        body.iter().filter(|c| **c == '.').count() >= 2
    } else {
        true
    };
    (real && end - start >= 16).then_some(end)
}

/// A senha de `esquema://usuário:senha@servidor`, para o `://` em `i`: onde ela começa e acaba.
fn url_password(chars: &[char], i: usize) -> Option<(usize, usize)> {
    if !chars[i..].starts_with(&[':', '/', '/']) {
        return None;
    }
    let (mut colon, mut at) = (None, None);
    for (j, c) in chars.iter().enumerate().skip(i + 3) {
        match c {
            ':' if colon.is_none() => colon = Some(j),
            '@' => at = Some(j),
            '/' | '?' | '#' | '"' | '\'' | '<' | '>' | '`' => break,
            c if c.is_whitespace() => break,
            _ => {}
        }
    }
    let (start, end) = (colon? + 1, at?);
    let value: String = chars.get(start..end)?.iter().collect();
    (!value.is_empty() && !value.starts_with('{') && !is_variable(&value)).then_some((start, end))
}

/// `$SENHA`, `$env:SENHA`, `${SENHA}` e `$(comando)`. Um hash (`$2b$12$...`) não é referência.
fn is_variable(value: &str) -> bool {
    value.strip_prefix('$').is_some_and(|rest| {
        rest.starts_with(['{', '('])
            || rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.' | '>' | '[' | ']' | ')'))
    })
}

/// Ler uma variável de ambiente no código (`process.env.TOKEN`, `os.environ["TOKEN"]`) não mostra o segredo.
const ENV_READS: &[&str] = &["process.env.", "process.env[", "import.meta.env.", "Deno.env.", "os.environ[", "os.environ.", "ENV["];

/// Entre aspas, um nome de tipo (`typeof token === "undefined"`) ou uma regra de campo do Laravel
/// (`'password' => 'required|min:8'`), que não são o segredo.
fn is_label(value: &str) -> bool {
    const WORDS: &[&str] = &["string", "boolean", "number", "unknown", "object", "undefined", "function", "hashed", "encrypted", "required"];
    WORDS.contains(&value.to_ascii_lowercase().as_str()) || ["required|", "nullable|", "sometimes|"].iter().any(|rule| value.starts_with(rule))
}

/// Código no lugar do valor, sempre sem aspas: um tipo (`token: String`) ou uma chamada (`token = getToken()`). `spaced`: há
/// espaço junto do separador; sem ele, `PASSWORD=Abc(x)y` é um valor.
fn is_code(value: &str, after: &[char], typed: bool, spaced: bool) -> bool {
    const TYPES: &[&str] = &["string", "boolean", "number", "unknown", "object", "undefined"];
    if typed && TYPES.contains(&value.trim_end_matches([')', ']', '>', '?', '|']).to_ascii_lowercase().as_str()) {
        return true;
    }
    let Some((name, _)) = value.split_once('(').filter(|_| spaced) else { return false };
    let open = name.chars().count() + 1;
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphabetic() || matches!(c, '_' | '.' | ':'))
        && after.get(open).is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, ')' | '"' | '\'' | '&'))
}

/// Um campo de segredo em `i` (`token = abc`, `"password": "abc"`): devolve onde o valor começa e acaba.
fn assignment_at(chars: &[char], i: usize) -> Option<(usize, usize)> {
    // O nome pode continuar depois de `_` ou `-` (`token_value`), mas não colado (`tokenizer`).
    let key = SECRET_KEYS.iter().find(|key| {
        starts_with(&chars[i..], key, true) && !chars.get(i + key.len()).is_some_and(char::is_ascii_alphanumeric)
    })?;
    // Sozinho, `pwd` é a pasta atual.
    if *key == "pwd" && !(i > 0 && matches!(chars[i - 1], '_' | '-')) {
        return None;
    }
    let mut j = i + key.len();
    while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_' || chars[j] == '-') {
        j += 1;
    }
    let skip = |j: &mut usize, set: &[char]| {
        while *j < chars.len() && set.contains(&chars[*j]) {
            *j += 1;
        }
    };
    // A `\` é a de um JSON dentro de outro: `\"password\":\"abc\"`.
    let name_end = j;
    skip(&mut j, &['"', '\'', ' ', '\\']);
    if j >= chars.len() || !matches!(chars[j], '=' | ':') {
        return None;
    }
    let typed = chars[j] == ':';
    let quoted_name = chars[name_end..j].iter().any(|c| matches!(c, '"' | '\''));
    let mut spaced = chars[j - 1] == ' ';
    j += 1;
    // `=>`, `:=` e `==` antes de um valor entre aspas (Ruby, PHP, Go). Sem aspas, o que vem depois é código.
    let mut after_operator = j;
    skip(&mut after_operator, &['=', '>']);
    let mut value_at = after_operator;
    skip(&mut value_at, &[' ', '\\']);
    if chars.get(value_at).is_some_and(|c| matches!(c, '"' | '\'')) {
        j = after_operator;
    }
    spaced |= chars.get(j) == Some(&' ');
    skip(&mut j, &[' ', '\\']);
    let quote = chars.get(j).copied().filter(|c| matches!(c, '"' | '\''));
    let escaped = quote.is_some() && chars[j - 1] == '\\';
    if let Some(quote) = quote {
        j += if chars[j..].starts_with(&[quote; 3]) { 3 } else { 1 };
    }
    // `senha: obrigatória` é texto; `senha=...` e `"senha": "..."` são campos.
    if *key == "senha" && typed && !quoted_name && quote.is_none() {
        return None;
    }
    // `Authorization: Bearer xyz`: o segredo é a palavra depois do esquema.
    let scheme: String = chars[j.min(chars.len())..chars.len().min(j + 9)].iter().collect::<String>().to_lowercase();
    let schemes: &[&str] = if *key == "authorization" {
        &["bearer ", "basic ", "token ", "apikey ", "api-key ", "key ", "bot ", "ssws ", "splunk ", "geniekey ", "oauth "]
    } else {
        &["bearer ", "basic "]
    };
    if let Some(name) = schemes.iter().find(|name| scheme.starts_with(**name)) {
        j += name.len();
        skip(&mut j, &[' ']);
    }
    let start = j.min(chars.len());
    let mut end = start;
    match quote.and_then(|quote| closing_quote(chars, start, quote, escaped)) {
        // Entre aspas, os espaços e as vírgulas são do valor.
        Some(close) => end = close,
        None => {
            while end < chars.len() && !chars[end].is_whitespace() && !matches!(chars[end], '"' | '\'' | ',' | '}' | ';' | '&') {
                end += 1;
            }
        }
    }
    // Valor curto demais (ou referência a variável) não é segredo: `token: null`, `password=$PASS`.
    let value: String = chars[start..end].iter().collect();
    // Um texto já filtrado passa de novo sem mudar.
    let filtered = chars[start..].iter().take(REDACTED.chars().count()).copied().eq(REDACTED.chars());
    let code = |value: &str| is_code(value, &chars[start..], typed, spaced) || ENV_READS.iter().any(|read| value.starts_with(read));
    let reference = filtered || is_variable(&value) || (quote.is_none() && code(&value)) || (quote.is_some() && is_label(&value)) || value.starts_with('<') || value == "null" || value == "true" || value == "false";
    (end - start >= 6 && !reference).then_some((start, end))
}

/// Onde acaba o valor aberto por `quote`, na mesma linha. `escaped`: a aspa veio como `\"`, e a que fecha também.
fn closing_quote(chars: &[char], start: usize, quote: char, escaped: bool) -> Option<usize> {
    let mut bars = 0;
    for (k, c) in chars.iter().enumerate().skip(start) {
        match c {
            '\n' => return None,
            '\\' => bars += 1,
            c if *c == quote && if escaped { bars <= 1 } else { bars % 2 == 0 } => return Some(if escaped { k - bars } else { k }),
            _ => bars = 0,
        }
    }
    None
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
    fn filtro_pega_o_valor_inteiro_em_qualquer_grafia_do_campo() {
        for (text, clean) in [
            (r#"password="minha senha longa" fim"#, r#"password="[segredo removido]" fim"#),
            (r#"{"accessToken":"abc, def\"ghi","clientSecret":"s3cr3t-valor","n":1}"#, r#"{"accessToken":"[segredo removido]","clientSecret":"[segredo removido]","n":1}"#),
            (r#"{"body":"{\"password\":\"hunter2hunter\",\"n\":1}"}"#, r#"{"body":"{\"password\":\"[segredo removido]\",\"n\":1}"}"#),
            (r#"secretAccessKey: "wJalrXUtnFEMI""#, r#"secretAccessKey: "[segredo removido]""#),
            ("DATABASE_URL=postgres://app:Senha123@db:5432/loja", "DATABASE_URL=postgres://app:[segredo removido]@db:5432/loja"),
            ("https://ghp_0123456789abcdefghij:x-oauth-basic@github.com/a", "https://[segredo removido]:[segredo removido]@github.com/a"),
            ("Authorization: token 0123456789abcdef0123", "Authorization: token [segredo removido]"),
            ("password=$2b$12$abcdefghijkl", "password=[segredo removido]"),
            ("DB_PASSWORD=Abc(123)x", "DB_PASSWORD=[segredo removido]"),
            ("password: Abc(123)", "password: [segredo removido]"),
            (r#"password: "Abcdef(x)""#, r#"password: "[segredo removido]""#),
            ("MYSQL_PWD=Senha123", "MYSQL_PWD=[segredo removido]"),
            ("senha=Senha123", "senha=[segredo removido]"),
            (r#"{"senha": "Senha123"}"#, r#"{"senha": "[segredo removido]"}"#),
            ("AccountKey=abcdefgh1234==;EndpointSuffix=x", "AccountKey=[segredo removido];EndpointSuffix=x"),
            ("jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.abcdefghijk fim", "jwt [segredo removido] fim"),
        ] {
            assert_eq!(redact(text), clean);
            assert_eq!(redact(clean), clean, "filtrar de novo não muda");
        }
    }

    #[test]
    fn filtro_esconde_a_credencial_depois_de_qualquer_esquema_do_authorization() {
        for scheme in ["ApiKey", "Api-Key", "Key", "Bot", "SSWS", "Splunk", "GenieKey", "OAuth"] {
            let clean = redact(&format!("Authorization: {scheme} MTk4NjIyNDgzNDcxOTI1MjQ4 fim"));
            assert_eq!(clean, format!("Authorization: {scheme} [segredo removido] fim"));
            assert_eq!(redact(&clean), clean, "filtrar de novo não muda");
        }
    }

    #[test]
    fn filtro_pega_o_valor_depois_de_seta_ou_dois_pontos_e_igual() {
        for (text, clean) in [
            (r#"'password' => 'hunter2hunter',"#, r#"'password' => '[segredo removido]',"#),
            (r#"{"password"=>"hunter2hunter"}"#, r#"{"password"=>"[segredo removido]"}"#),
            (r#"password := "hunter2hunter""#, r#"password := "[segredo removido]""#),
            (r#"if password == "hunter2hunter" {"#, r#"if password == "[segredo removido]" {"#),
        ] {
            assert_eq!(redact(text), clean);
            assert_eq!(redact(clean), clean, "filtrar de novo não muda");
        }
        // Sem aspas, o que vem depois da seta é código.
        for text in ["password => password.length > 0", "token := os.Getenv(name)", "token == expected"] {
            assert_eq!(redact(text), text);
        }
    }

    #[test]
    fn filtro_deixa_nome_de_tipo_regra_e_endereco_que_parecem_segredo() {
        for text in [
            r#"if (typeof token === "undefined") {"#,
            r#"typeof password === "string""#,
            "'password' => 'hashed',",
            "'password' => 'required|min:8',",
            "https://nexus.corp/repository/pypi-proxy/simple",
        ] {
            assert_eq!(redact(text), text);
        }
        assert_eq!(redact("usa pypi-AgEIcHlwaS5vcmcCJGI0ZjE4 aqui"), "usa [segredo removido] aqui");
    }

    #[test]
    fn filtro_conhece_os_tokens_de_outros_servicos() {
        for prefix in ["rk_test_", "whsec_", "gsk_", "glrt-", "dckr_pat_", "dop_v1_", "lin_api_", "shpat_", "tskey-", "ATATT3", "xapp-"] {
            assert_eq!(redact(&format!("usa {prefix}0123456789abcdef aqui")), "usa [segredo removido] aqui", "{prefix}");
        }
    }

    #[test]
    fn filtro_deixa_codigo_referencias_e_texto() {
        for text in [
            "fn login(token: String, password: string)",
            "const token = getToken()",
            r#"token: env.get("X")"#,
            "npm_config_user_agent e hf_hub_enable_hf_transfer=1",
            "gsk_render_node_unref(node) e xapp-symbolic-icons",
            r#"token="" outro="abcdefghij""#,
            "senha: obrigatória",
            "PWD=/home/ana/projeto pwd=/home/ana/projeto",
            "$env:TOKEN; token=$env:GITHUB_TOKEN; password=${DB_PASSWORD}; postgres://${USER}:${SENHA}@db/x",
            "http://localhost:8080/a@b https://ana@exemplo.com/x",
            "maxTokens: 1000000, tokenizer: rapido-demais",
        ] {
            assert_eq!(redact(text), text);
        }
    }

    #[test]
    fn filtro_deixa_a_leitura_de_variavel_de_ambiente_no_codigo() {
        for text in [
            "const token = process.env.GITHUB_TOKEN;",
            r#"apiKey: process.env["API_KEY"],"#,
            "const password = import.meta.env.VITE_PASSWORD",
            r#"token = os.environ["GITHUB_TOKEN"]"#,
            r#"password = ENV["DB_PASSWORD"]"#,
        ] {
            assert_eq!(redact(text), text);
        }
        // Um literal de reserva ao lado continua sendo tratado como antes.
        assert_eq!(redact("token = segredo123456"), "token = [segredo removido]");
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
