//! O que parece credencial sai mascarado do detalhe de uma requisição: o agent vê que o cabeçalho foi, e não o valor.
//!
//! É uma cortesia contra vazar sem querer para a conversa, e não uma barreira: `browser__eval` lê o que a página lê.

use serde_json::{Map, Value, json};

pub(super) const HIDDEN: &str = "•••";
const SECRET: [&str; 18] = [
    "authorization", "cookie", "token", "secret", "password", "passwd", "senha", "apikey", "api-key", "api_key", "csrf", "xsrf", "session", "credential", "private",
    "signature", "otp", "jwt",
];

fn secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SECRET.iter().any(|word| name.contains(word)) || matches!(name.as_str(), "auth" | "sig" | "pwd" | "pin" | "cvv" | "code")
}

pub(super) fn headers(headers: &Value) -> Value {
    let list = headers.as_object().into_iter().flatten().take(60);
    list.map(|(name, value)| {
        let value: String = value.as_str().unwrap_or_default().chars().take(500).collect();
        // O login por redirecionamento leva o token no endereço.
        let address = ["location", "referer"].iter().any(|address| name.eq_ignore_ascii_case(address));
        let shown = if secret(name) { HIDDEN.into() } else if address { jwt(&url(&value)) } else { jwt(&value) };
        (name.clone(), json!(shown))
    }).collect::<Map<_, _>>().into()
}

fn walk(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                if secret(name) { hide(value) } else { walk(value) }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(walk),
        Value::String(text) => *text = jwt(text),
        _ => {}
    }
}

/// Tudo o que está sob um nome de credencial (`{"tokens":{"access":"x"}}`): somem os valores e ficam os nomes.
fn hide(value: &mut Value) {
    match value {
        Value::Object(fields) => fields.values_mut().for_each(hide),
        Value::Array(items) => items.iter_mut().for_each(hide),
        Value::String(_) | Value::Number(_) => *value = json!(HIDDEN),
        Value::Bool(_) | Value::Null => {}
    }
}

/// Um corpo: JSON, formulário ou texto.
pub(super) fn text(body: &str) -> String {
    if let Ok(mut value) = serde_json::from_str::<Value>(body)
        && (value.is_object() || value.is_array())
    {
        walk(&mut value);
        return value.to_string();
    }
    let form = !body.is_empty() && !body.contains(char::is_whitespace) && body.split('&').all(|pair| pair.split_once('=').is_some_and(|(name, _)| !name.is_empty() && name.len() < 80));
    if form { pairs(body) } else { jwt(body) }
}

fn pairs(query: &str) -> String {
    let shown = |pair: &str| match pair.split_once('=') {
        Some((name, value)) if secret(name) && !value.is_empty() => format!("{name}={HIDDEN}"),
        _ => jwt(pair),
    };
    query.split('&').map(shown).collect::<Vec<_>>().join("&")
}

pub(super) fn url(url: &str) -> String {
    // O `?` depois do `#` já é do fragmento.
    let (address, hash) = url.split_once('#').map_or((url, None), |(address, hash)| (address, Some(hash)));
    let mut out = address.split_once('?').map_or_else(|| address.to_owned(), |(path, query)| format!("{path}?{}", pairs(query)));
    if let Some(hash) = hash {
        out += &format!("#{}", pairs(hash));
    }
    out
}

/// Um token JWT solto no meio de um texto.
fn jwt(text: &str) -> String {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("eyJ") {
        let end = rest[at..].find(|c| !part(c)).map_or(rest.len(), |n| at + n);
        out += &rest[..at];
        out += if end - at >= 40 { HIDDEN } else { &rest[at..end] };
        rest = &rest[end..];
    }
    out + rest
}

#[test]
fn credenciais_somem_e_o_resto_fica() {
    let token = format!("eyJ{}", "a".repeat(60));
    let shown = headers(&json!({ "Authorization": "Bearer x", "Set-Cookie": "a=1", "X-Api-Key": "k", "Accept": "text/html", "X-Nota": format!("v {token} fim") }));
    assert_eq!(shown, json!({ "Authorization": HIDDEN, "Set-Cookie": HIDDEN, "X-Api-Key": HIDDEN, "Accept": "text/html", "X-Nota": format!("v {HIDDEN} fim") }));
    let body = text(r#"{"user":"ana","password":"123","lista":[{"access_token":"x","n":1}]}"#);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), json!({ "user": "ana", "password": HIDDEN, "lista": [{ "access_token": HIDDEN, "n": 1 }] }));
    let nested = text(r#"{"tokens":{"access":"x","outros":["y",{"z":7}],"valido":true},"n":1}"#);
    let expected = json!({ "tokens": { "access": HIDDEN, "outros": [HIDDEN, { "z": HIDDEN }], "valido": true }, "n": 1 });
    assert_eq!(serde_json::from_str::<Value>(&nested).unwrap(), expected);
    assert_eq!(text("user=ana&senha=123"), format!("user=ana&senha={HIDDEN}"));
    assert_eq!(text("<p>a=1 & b</p>"), "<p>a=1 & b</p>");
    assert_eq!(url("https://a.com/x?q=1&token=abc#access_token=z"), format!("https://a.com/x?q=1&token={HIDDEN}#access_token={HIDDEN}"));
    assert_eq!(url("https://a.com/x"), "https://a.com/x");
    assert_eq!(url("https://a.com/cb#access_token=z&n=1"), format!("https://a.com/cb#access_token={HIDDEN}&n=1"));
    let redirect = headers(&json!({ "Location": "https://a.com/cb?code=x&state=1", "referer": "https://a.com/#token=y" }));
    assert_eq!(redirect, json!({ "Location": format!("https://a.com/cb?code={HIDDEN}&state=1"), "referer": format!("https://a.com/#token={HIDDEN}") }));
}
