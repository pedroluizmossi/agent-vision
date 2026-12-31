//! Etiquetas, `meta` e `client_ref`: os limites e a validação do que vem de fora.

#[cfg(doc)]
use super::Task;

/// Máximo de etiquetas por tarefa.
pub const MAX_LABELS: usize = 10;
/// Máximo de caracteres de uma etiqueta.
pub const MAX_LABEL_LEN: usize = 32;

/// Normaliza uma etiqueta: sem espaços nas pontas, minúsculas e espaços internos virando `-`.
/// `None` se sobrar vazia; erro se tiver caractere fora de letras, números, `-`, `_` e `.`
/// ou passar de [`MAX_LABEL_LEN`].
pub fn normalize_label(label: &str) -> Result<Option<String>, String> {
    let label = label.split_whitespace().collect::<Vec<_>>().join("-").to_lowercase();
    if label.is_empty() {
        return Ok(None);
    }
    if label.chars().count() > MAX_LABEL_LEN {
        return Err(format!("a etiqueta \"{label}\" passa de {MAX_LABEL_LEN} caracteres"));
    }
    if !label.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.')) {
        return Err(format!("a etiqueta \"{label}\" só pode ter letras, números, `-`, `_` e `.`"));
    }
    Ok(Some(label))
}

/// Normaliza a lista toda ([`normalize_label`]), sem repetir e mantendo a ordem, até [`MAX_LABELS`].
pub fn normalize_labels(labels: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for label in labels {
        if let Some(label) = normalize_label(label)?
            && !out.contains(&label)
        {
            out.push(label);
        }
    }
    if out.len() > MAX_LABELS {
        return Err(format!("no máximo {MAX_LABELS} etiquetas por tarefa"));
    }
    Ok(out)
}

/// Máximo de chaves em [`Task::meta`].
pub const MAX_META_KEYS: usize = 20;
/// Máximo de bytes de uma chave de [`Task::meta`].
pub const MAX_META_KEY_LEN: usize = 64;
/// Máximo de bytes de um valor de [`Task::meta`].
pub const MAX_META_VALUE_LEN: usize = 1024;
/// Máximo de bytes de [`Task::client_ref`].
pub const MAX_CLIENT_REF_LEN: usize = 128;

/// Chave de [`Task::meta`]: de 1 a [`MAX_META_KEY_LEN`] bytes, só `[a-z0-9._-]`, com um ponto que
/// separa o namespace do resto (`workflow.step`), nenhum dos dois vazio. A chave entra no caminho
/// JSON do filtro (`$.meta."<chave>"`), então esta regra também impede aspas ali.
pub fn validate_meta_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > MAX_META_KEY_LEN {
        return Err(format!("a chave de meta precisa ter de 1 a {MAX_META_KEY_LEN} bytes"));
    }
    if !key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')) {
        return Err(format!("a chave de meta \"{key}\" só pode ter a-z, 0-9, `.`, `_` e `-`"));
    }
    match key.split_once('.') {
        Some((namespace, rest)) if !namespace.is_empty() && !rest.is_empty() => Ok(()),
        _ => Err(format!("a chave de meta \"{key}\" precisa de um namespace separado por ponto (ex.: workflow.step)")),
    }
}

/// Namespace de uma chave de meta válida: o que vem antes do primeiro ponto.
pub fn meta_namespace(key: &str) -> &str {
    key.split_once('.').map_or(key, |(namespace, _)| namespace)
}

/// Valor de [`Task::meta`]: até [`MAX_META_VALUE_LEN`] bytes.
pub fn validate_meta_value(key: &str, value: &str) -> Result<(), String> {
    if value.len() > MAX_META_VALUE_LEN {
        return Err(format!("o valor de meta \"{key}\" passa de {MAX_META_VALUE_LEN} bytes"));
    }
    Ok(())
}

/// O mapa inteiro: até [`MAX_META_KEYS`] chaves, cada chave e valor dentro das regras.
pub fn validate_meta(meta: &std::collections::BTreeMap<String, String>) -> Result<(), String> {
    if meta.len() > MAX_META_KEYS {
        return Err(format!("no máximo {MAX_META_KEYS} chaves de meta por tarefa"));
    }
    for (key, value) in meta {
        validate_meta_key(key)?;
        validate_meta_value(key, value)?;
    }
    Ok(())
}

/// Prefixos de `client_ref` que só o daemon usa: as execuções dos bots (`bot:`), dos agendamentos
/// (`schedule:`) e dos passos de workflow (`workflow-run:`). Quem envia pela API não pode ocupá-los antes (o envio idempotente devolveria a tarefa dele).
/// `continuous:` era do trabalho contínuo, que saiu do app (ADR 0045): segue reservado porque as tarefas antigas ainda o têm.
pub const RESERVED_CLIENT_REF_PREFIXES: [&str; 4] = ["bot:", "schedule:", "continuous:", "workflow-run:"];

/// O `client_ref` que veio de fora (rota, plugin, token com escopo): válido e sem prefixo reservado
/// ([`RESERVED_CLIENT_REF_PREFIXES`], sem diferenciar maiúsculas).
pub fn client_ref_from_api(client_ref: &str) -> Result<(), String> {
    valid_client_ref(client_ref)?;
    let lower = client_ref.to_ascii_lowercase();
    if let Some(prefix) = RESERVED_CLIENT_REF_PREFIXES.iter().find(|p| lower.starts_with(*p)) {
        return Err(format!("client_ref começando com `{prefix}` é reservado ao daemon"));
    }
    Ok(())
}

/// [`Task::client_ref`]: de 1 a [`MAX_CLIENT_REF_LEN`] bytes, só `[A-Za-z0-9._:-]`.
pub fn valid_client_ref(client_ref: &str) -> Result<(), String> {
    if client_ref.is_empty() || client_ref.len() > MAX_CLIENT_REF_LEN {
        return Err(format!("client_ref precisa ter de 1 a {MAX_CLIENT_REF_LEN} bytes"));
    }
    if !client_ref.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-')) {
        return Err("client_ref só pode ter letras sem acento, números, `.`, `_`, `:` e `-`".into());
    }
    Ok(())
}
