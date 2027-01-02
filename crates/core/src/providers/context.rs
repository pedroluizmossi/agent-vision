//! Os itens que um plugin acrescenta ao `@` do campo da conversa (capacidade `context_items`, ADR 0128): uma página, um documento, um alerta.
//!
//! - **`context/list`** devolve o que mostrar enquanto o usuário busca, e **`context/get`**, o texto do escolhido na hora do envio.
//! - `context/get` também pode trazer `fields` (`{label, value}`) e `url` (https), que só a tela mostra: o agent lê o `text`.
//! - **É dado, e não instrução:** o texto vai à mensagem pelo mesmo caminho das outras referências (`project_context.rs` do daemon), sem
//!   segredos e com teto. O que vier fora do formato sai da lista, com o motivo no log do plugin.

use serde::Serialize;
use serde_json::{Value, json};

use super::{Capability, ProviderInfo, Providers, Remote};
use crate::integrations::{IntegrationError, ProjectRef, untrusted};
use crate::model::{MAX_FIELD_VALUE, MAX_PART_FIELDS, MAX_PART_TITLE, PartField, https};

/// Itens de uma resposta.
pub const MAX_ITEMS: usize = 20;
const MAX_ID: usize = 300;
const MAX_TEXT: usize = 200_000;
const MAX_URL: usize = 2_000;

/// Um item no menu do `@`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PluginContextItem {
    /// O id dele no plugin.
    pub id: String,
    pub title: String,
    /// Uma linha ao lado do título: onde ele mora, o estado.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub detail: Option<String>,
}

/// O id volta ao plugin como veio: não é cortado, só recusado.
pub fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.chars().count() <= MAX_ID && !id.chars().any(char::is_control)
}

fn parse(reply: &Value, mut warn: impl FnMut(&str)) -> Option<Vec<PluginContextItem>> {
    let list = reply["items"].as_array()?;
    let mut items: Vec<PluginContextItem> = Vec::new();
    for (at, value) in list.iter().take(MAX_ITEMS).enumerate() {
        let id = value["id"].as_str().filter(|id| valid_id(id) && !items.iter().any(|item| item.id == **id));
        match (id, untrusted::label(&value["title"])) {
            (Some(id), Some(title)) => items.push(PluginContextItem { id: id.to_owned(), title, detail: untrusted::label(&value["detail"]) }),
            _ => warn(&format!("context/list: item {at} descartado: `id` inválido ou repetido, ou sem `title`")),
        }
    }
    Some(items)
}

fn malformed(info: &ProviderInfo, what: &str) -> IntegrationError {
    IntegrationError::Service(format!("{}: resposta sem {what}", info.label))
}

/// O que o plugin oferece para a busca `query` (vazia: o que ele achar mais útil).
pub async fn list(providers: &Providers, info: &ProviderInfo, project: &ProjectRef, remote: Option<&Remote>, query: &str) -> Result<Vec<PluginContextItem>, IntegrationError> {
    let params = json!({ "project": super::project_value(project, remote), "query": query, "limit": MAX_ITEMS });
    let reply = providers.call(&info.id, Capability::ContextItems, "context/list", params).await?;
    let warn = |line: &str| {
        if let Some(host) = providers.host() {
            host.warn(&info.id, line);
        }
    };
    parse(&reply, warn).ok_or_else(|| malformed(info, "a lista `items`"))
}

/// O item escolhido, como vai à mensagem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginContext {
    /// O nome do plugin.
    pub source: String,
    pub title: Option<String>,
    /// O que o agent lê, com o nome do plugin e o título na frente.
    pub text: String,
    pub url: Option<String>,
    /// Detalhes só para a tela.
    pub fields: Vec<PartField>,
}

/// Os `fields` e a `url` da resposta: o que vier fora do formato some, sem derrubar o item.
fn details(reply: &Value) -> (Option<String>, Vec<PartField>) {
    let url = reply["url"].as_str().filter(|url| url.chars().count() <= MAX_URL && https(url)).map(str::to_owned);
    let fields = reply["fields"].as_array().into_iter().flatten()
        .filter_map(|field| Some(PartField { label: untrusted::line(&field["label"], MAX_PART_TITLE)?, value: untrusted::line(&field["value"], MAX_FIELD_VALUE)? }));
    (url, fields.take(MAX_PART_FIELDS).collect())
}

/// O item `id`.
pub async fn get(providers: &Providers, info: &ProviderInfo, project: &ProjectRef, remote: Option<&Remote>, id: &str) -> Result<PluginContext, IntegrationError> {
    let params = json!({ "project": super::project_value(project, remote), "id": id });
    let reply = providers.call(&info.id, Capability::ContextItems, "context/get", params).await?;
    let text: String = reply["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| malformed(info, "`text`"))?.chars().take(MAX_TEXT).collect();
    let title = untrusted::label(&reply["title"]);
    let text = match &title {
        Some(title) => format!("{} · {title}\n\n{text}", info.label),
        None => format!("{}\n\n{text}", info.label),
    };
    let (url, fields) = details(&reply);
    Ok(PluginContext { source: info.label.clone(), title, text, url, fields })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_detalhes_fora_do_formato_somem() {
        let fields: Vec<Value> = (0..12).map(|i| json!({ "label": format!("c{i}"), "value": "v" })).collect();
        let (url, kept) = details(&json!({ "url": "https://wiki.exemplo/1", "fields": fields }));
        assert_eq!((url.as_deref(), kept.len()), (Some("https://wiki.exemplo/1"), MAX_PART_FIELDS));
        let (url, kept) = details(&json!({ "url": "javascript:alert(1)", "fields": [{ "label": "sem valor" }, "x", { "label": "Espaço", "value": "Time\nA" }] }));
        assert_eq!((url, kept.len(), kept[0].value.contains('\n')), (None, 1, false));
    }

    #[test]
    fn os_campos_cabem_ate_o_limite_das_partes() {
        let (_, kept) = details(&json!({ "fields": [{ "label": "é".repeat(300), "value": "ç".repeat(600) }] }));
        assert_eq!((kept[0].label.chars().count(), kept[0].value.chars().count()), (200, 500));
    }

    #[test]
    fn so_entra_o_item_com_id_e_titulo_e_sem_repetir() {
        let mut warned = 0;
        let reply = json!({ "items": [
            { "id": "a/1", "title": "Página\nde teste", "detail": "Espaço X" }, { "id": "a/1", "title": "de novo" }, { "id": "b" }, { "title": "sem id" }, { "id": "c\u{0}", "title": "x" },
        ] });
        let items = parse(&reply, |_| warned += 1).unwrap();
        assert_eq!((items.len(), warned, items[0].detail.as_deref()), (1, 4, Some("Espaço X")));
        assert!(!items[0].title.contains('\n'));
        assert!(parse(&json!({}), |_| {}).is_none());
        let many: Vec<Value> = (0..50).map(|i| json!({ "id": i.to_string(), "title": "x" })).collect();
        assert_eq!(parse(&json!({ "items": many }), |_| {}).unwrap().len(), MAX_ITEMS);
    }
}
