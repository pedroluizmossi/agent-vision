//! Variáveis `{{nome}}` no prompt dos modelos de tarefa, preenchidas ao rodar.

use std::collections::HashMap;

/// Nomes das variáveis do texto, na ordem em que aparecem, sem repetir.
pub fn variables(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let name = after[..end].trim();
        if is_name(name) && !out.iter().any(|n| n == name) {
            out.push(name.to_owned());
        }
        rest = &after[end + 2..];
    }
    out
}

fn is_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

/// Troca cada `{{nome}}` pelo valor. `Err` com os nomes que ficaram sem valor.
pub fn fill(text: &str, values: &HashMap<String, String>) -> Result<String, Vec<String>> {
    let missing: Vec<String> = variables(text)
        .into_iter()
        .filter(|name| values.get(name).is_none_or(|v| v.trim().is_empty()))
        .collect();
    if !missing.is_empty() {
        return Err(missing);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let name = after[..end].trim();
        out.push_str(&rest[..start]);
        match values.get(name).filter(|_| is_name(name)) {
            Some(value) => out.push_str(value.trim()),
            None => out.push_str(&rest[start..start + 2 + end + 2]),
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acha_e_preenche_as_variaveis() {
        let text = "Revise {{ arquivo }} e a issue {{issue}}; de novo {{arquivo}}. {{não é nome!}} {{";
        assert_eq!(variables(text), vec!["arquivo", "issue"]);
        let values = HashMap::from([("arquivo".to_owned(), " src/a.rs ".to_owned()), ("issue".to_owned(), "#12".to_owned())]);
        assert_eq!(
            fill(text, &values).unwrap(),
            "Revise src/a.rs e a issue #12; de novo src/a.rs. {{não é nome!}} {{"
        );
        let partial = HashMap::from([("arquivo".to_owned(), "x".to_owned()), ("issue".to_owned(), " ".to_owned())]);
        assert_eq!(fill(text, &partial).unwrap_err(), vec!["issue"]);
        assert_eq!(fill("sem variáveis", &HashMap::new()).unwrap(), "sem variáveis");
    }
}
