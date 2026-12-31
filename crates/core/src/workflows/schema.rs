//! A saída JSON de um passo: achar o JSON na resposta do agent ([`extract_json`]) e conferir contra o `output.schema`
//! ([`check`]).
//!
//! O agent costuma cercar o JSON com um bloco de código ou uma frase; o JSON vale se a resposta inteira for JSON, senão
//! o último bloco ` ```json ` (ou ` ``` `) que for JSON, primeiro com a cerca em começo de linha, senão o trecho do primeiro `{` (ou `[`) ao último `}` (ou `]`).
//!
//! O schema é um **subconjunto** do JSON Schema, sem rede nem referência (`$ref` não é seguido): `type` (um ou uma
//! lista; `integer` aceita número sem parte decimal), `enum`, `const`, `properties`, `required`,
//! `additionalProperties` (falso ou um schema), `items`, `minItems`, `maxItems`, `minLength`, `maxLength`, `minimum`
//! e `maximum`. Palavra fora dessa lista não é conferida. O schema vem do arquivo (não confiável): a conferência tem
//! teto de profundidade ([`MAX_DEPTH`]) e para no primeiro problema, com o caminho dele.

use serde_json::Value;

/// Níveis de schema conferidos; abaixo disso o valor passa sem conferência.
pub const MAX_DEPTH: usize = 32;

/// O JSON da resposta, se houver (veja o `//!`).
pub fn extract_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        return Some(value);
    }
    // A cerca no meio da linha só vale como segunda tentativa: `- Resultado: ` antes dela é comum.
    if let Some(value) = fenced(trimmed, fence).or_else(|| fenced(trimmed, |text| text.find("```"))) {
        return Some(value);
    }
    let mut pairs = [('{', '}'), ('[', ']')];
    pairs.sort_by_key(|(open, _)| trimmed.find(*open).unwrap_or(usize::MAX));
    for (open, close) in pairs {
        if let (Some(start), Some(end)) = (trimmed.find(open), trimmed.rfind(close))
            && start < end
            && let Ok(value) = serde_json::from_str::<Value>(&trimmed[start..=end])
        {
            return Some(value);
        }
    }
    None
}

/// Onde começa a próxima cerca ``` que abre uma linha (com recuo ou não). No meio da frase ela é só texto.
fn fence(text: &str) -> Option<usize> {
    text.match_indices("```").map(|(at, _)| at).find(|at| {
        let line = text[..*at].rfind('\n').map_or(0, |n| n + 1);
        text[line..*at].trim().is_empty()
    })
}

/// O último bloco de código que é JSON.
fn fenced(text: &str, fence: impl Fn(&str) -> Option<usize>) -> Option<Value> {
    let mut found = None;
    let mut rest = text;
    while let Some(start) = fence(rest) {
        let after = &rest[start + 3..];
        let body_start = after.find('\n').map_or(after.len(), |n| n + 1);
        let body = &after[body_start..];
        let Some(end) = fence(body) else { break };
        if let Ok(value) = serde_json::from_str::<Value>(body[..end].trim()) {
            found = Some(value);
        }
        rest = &body[end + 3..];
    }
    found
}

/// Confere `value` contra `schema`. `Err` com o primeiro problema, como `$.itens[2].nome: precisa ser texto`.
pub fn check(schema: &Value, value: &Value) -> Result<(), String> {
    walk(schema, value, "$", 0)
}

fn walk(schema: &Value, value: &Value, at: &str, depth: usize) -> Result<(), String> {
    let Some(schema) = schema.as_object() else { return Ok(()) };
    if depth >= MAX_DEPTH {
        return Ok(());
    }
    let fail = |message: String| Err(format!("{at}: {message}"));
    if let Some(expected) = schema.get("type") {
        let types: Vec<&str> = match expected {
            Value::String(t) => vec![t.as_str()],
            Value::Array(list) => list.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if !types.is_empty() && !types.iter().any(|t| is_type(value, t)) {
            return fail(format!("precisa ser {}, e é {}", types.join(" ou "), kind(value)));
        }
    }
    if let Some(options) = schema.get("enum").and_then(Value::as_array)
        && !options.iter().any(|option| same(option, value))
    {
        return fail(format!("{} não é um dos valores aceitos", short(value)));
    }
    if let Some(expected) = schema.get("const")
        && !same(expected, value)
    {
        return fail(format!("precisa ser {}", short(expected)));
    }
    match value {
        Value::Object(map) => {
            for name in schema.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                if !map.contains_key(name) {
                    return fail(format!("falta o campo obrigatório `{name}`"));
                }
            }
            let properties = schema.get("properties").and_then(Value::as_object);
            for (key, item) in map {
                let path = format!("{at}.{key}");
                match (properties.and_then(|p| p.get(key)), schema.get("additionalProperties")) {
                    (Some(sub), _) => walk(sub, item, &path, depth + 1)?,
                    (None, Some(Value::Bool(false))) => return Err(format!("{path}: campo não previsto no schema")),
                    (None, Some(sub @ Value::Object(_))) => walk(sub, item, &path, depth + 1)?,
                    _ => {}
                }
            }
        }
        Value::Array(items) => {
            if let Some(min) = number(schema, "minItems")
                && (items.len() as f64) < min
            {
                return fail(format!("precisa ter ao menos {min} itens, e tem {}", items.len()));
            }
            if let Some(max) = number(schema, "maxItems")
                && (items.len() as f64) > max
            {
                return fail(format!("pode ter no máximo {max} itens, e tem {}", items.len()));
            }
            if let Some(sub) = schema.get("items") {
                for (i, item) in items.iter().enumerate() {
                    walk(sub, item, &format!("{at}[{i}]"), depth + 1)?;
                }
            }
        }
        Value::String(text) => {
            let len = text.chars().count() as f64;
            if let Some(min) = number(schema, "minLength")
                && len < min
            {
                return fail(format!("precisa ter ao menos {min} caracteres"));
            }
            if let Some(max) = number(schema, "maxLength")
                && len > max
            {
                return fail(format!("pode ter no máximo {max} caracteres"));
            }
        }
        Value::Number(n) => {
            let n = n.as_f64().unwrap_or_default();
            if let Some(min) = number(schema, "minimum")
                && n < min
            {
                return fail(format!("precisa ser no mínimo {min}"));
            }
            if let Some(max) = number(schema, "maximum")
                && n > max
            {
                return fail(format!("pode ser no máximo {max}"));
            }
        }
        _ => {}
    }
    Ok(())
}

fn number(schema: &serde_json::Map<String, Value>, key: &str) -> Option<f64> {
    schema.get(key).and_then(Value::as_f64)
}

/// Os dois valores são iguais para o JSON Schema: `1` e `1.0` são o mesmo número.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || (x.is_f64() || y.is_f64()) && x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, x)| y.get(k).is_some_and(|y| same(x, y))),
        _ => a == b,
    }
}

fn is_type(value: &Value, expected: &str) -> bool {
    match expected {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => true,
    }
}

/// Como a mensagem chama o tipo de um valor.
pub fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "nulo",
        Value::Bool(_) => "verdadeiro ou falso",
        Value::Number(_) => "número",
        Value::String(_) => "texto",
        Value::Array(_) => "lista",
        Value::Object(_) => "objeto",
    }
}

/// O valor para a mensagem, cortado.
fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 60 { format!("{}…", text.chars().take(60).collect::<String>()) } else { text }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn acha_o_json_na_resposta() {
        assert_eq!(extract_json(" {\"a\": 1} "), Some(json!({"a": 1})));
        let fenced = "Segue o resultado:\n```json\n{\"ok\": true}\n```\nPronto.";
        assert_eq!(extract_json(fenced), Some(json!({"ok": true})));
        assert_eq!(extract_json("Resposta: [1, 2] fim"), Some(json!([1, 2])));
        assert_eq!(extract_json("Resultado: [{\"id\": 1}] pronto."), Some(json!([{"id": 1}])));
        assert_eq!(extract_json("Resultado: {\"itens\": [1, 2]} pronto."), Some(json!({"itens": [1, 2]})));
        assert_eq!(extract_json("nada aqui"), None);
        // A cerca no meio da frase não abre bloco: antes ela trocava o dentro pelo fora, e nada era lido.
        let inline = "Troque ```a``` por b.\n```json\n{\"n\": 1}\n```\nA versão final:\n```json\n{\"n\": 2}\n```";
        assert_eq!(extract_json(inline), Some(json!({"n": 2})));
        for text in [
            "Antes: ```json\n{\"n\": 1}\n```\nDepois: ```json\n{\"n\": 2}\n```",
            "- Resultado: ```json\n{\"n\": 2}\n```\nTroque {chave} depois.",
            "```json\n{\"n\": 2}``` e {chave}",
        ] {
            assert_eq!(extract_json(text), Some(json!({"n": 2})), "{text}");
        }
        let text = "```json\n{\"dica\": \"use ```sh```\"}\n```\nfim }";
        assert_eq!(extract_json(text), Some(json!({"dica": "use ```sh```"})));
    }

    #[test]
    fn enum_e_const_comparam_numero_pelo_valor() {
        assert_eq!(check(&json!({"enum": [1, 2]}), &json!(1.0)), Ok(()));
        assert_eq!(check(&json!({"const": {"nota": 5.0}}), &json!({"nota": 5})), Ok(()));
        assert!(check(&json!({"enum": [1, 2]}), &json!(1.5)).is_err());
        assert!(check(&json!({"const": 1}), &json!("1")).is_err());
    }

    #[test]
    fn confere_o_subconjunto_do_schema() {
        let schema = json!({
            "type": "object",
            "required": ["resumo", "risco"],
            "additionalProperties": false,
            "properties": {
                "resumo": {"type": "string", "minLength": 1},
                "risco": {"enum": ["baixo", "alto"]},
                "itens": {"type": "array", "maxItems": 2, "items": {"type": "integer"}}
            }
        });
        assert_eq!(check(&schema, &json!({"resumo": "ok", "risco": "baixo", "itens": [1, 2]})), Ok(()));
        let err = |v: Value| check(&schema, &v).unwrap_err();
        assert_eq!(err(json!({"resumo": "ok"})), "$: falta o campo obrigatório `risco`");
        assert!(err(json!({"resumo": "ok", "risco": "médio"})).starts_with("$.risco:"));
        assert_eq!(err(json!({"resumo": "ok", "risco": "alto", "x": 1})), "$.x: campo não previsto no schema");
        assert_eq!(err(json!({"resumo": "ok", "risco": "alto", "itens": [1, 1.5]})), "$.itens[1]: precisa ser integer, e é número");
        assert!(err(json!([1])).contains("precisa ser object"));
    }
}
