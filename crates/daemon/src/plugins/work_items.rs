//! Fontes de work items dos plugins (`[contributes] work_items = { label = "..." }`).
//!
//! O daemon registra [`PluginSources`] no `Integrations` do core ([`av_core::integrations::ExternalSources`]):
//! para cada projeto cadastrado, cada plugin ligado, aprovado, com a contribuição e não bloqueado vira uma
//! fonte com o id do plugin e o rótulo do manifesto. O core não sabe de plugins; só chama a
//! [`Integration`] que este módulo entrega, que repassa ao plugin os pedidos `work_items/list`, `get`,
//! `comment`, `states` e `set_state` (sobe o plugin sob demanda, prazo [`TIMEOUT`] por pedido).
//!
//! O que o plugin devolve é **conteúdo não confiável**: passa por [`untrusted`] (só os campos conhecidos de
//! `WorkItem`, tetos de tamanho, até `LIST_LIMIT` itens, `url` só `https://`, datas conferidas, o provedor
//! sempre o id do plugin), e cada item descartado vira um aviso no log do plugin. Erro do plugin vira
//! `IntegrationError::Cli` (502 na API), com a mensagem já cortada pelo [`super::rpc`].
//!
//! A contribuição é só do daemon para o plugin: para ler ou mudar outras fontes, o plugin usa a ponte da
//! API com os escopos `work_items:*` aprovados, como qualquer rota.

use std::sync::{Arc, Weak};
use std::time::Duration;

use av_core::integrations::{
    BoxFuture, ExternalSource, ExternalSources, Integration, IntegrationError, ProjectRef, ProviderId, WorkItem,
    WorkItemState, text_item_id, untrusted,
};
use serde_json::{Value, json};

use super::host::Hosts;
use super::rpc::RpcError;

/// Prazo de cada pedido `work_items/*` (contando a subida do plugin sob demanda).
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// As fontes dos plugins, para o `Integrations` do core.
pub struct PluginSources {
    hosts: Weak<Hosts>,
}

impl PluginSources {
    pub fn new(hosts: &Arc<Hosts>) -> Self {
        Self { hosts: Arc::downgrade(hosts) }
    }
}

impl ExternalSources for PluginSources {
    fn sources<'a>(
        &'a self,
        project: &'a ProjectRef,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<ExternalSource>> + Send + 'a>> {
        Box::pin(async move {
            // Só projetos cadastrados: o plugin decide o que devolver para cada um.
            let (Some(project_id), Some(hosts)) = (project.id, self.hosts.upgrade()) else { return Vec::new() };
            let described = json!({ "id": project_id, "path": project.path, "name": project.name });
            hosts
                .work_item_sources(&project_id.to_string())
                .await
                .into_iter()
                .filter_map(|(id, label)| {
                    let provider = ProviderId::new(id.clone()).ok()?;
                    Some(ExternalSource {
                        provider: provider.clone(),
                        name: label.clone(),
                        label,
                        url: String::new(),
                        integration: Box::new(PluginSource {
                            hosts: self.hosts.clone(),
                            id,
                            provider,
                            project_id: project_id.to_string(),
                            project: described.clone(),
                        }),
                    })
                })
                .collect()
        })
    }
}

/// A fonte de um plugin para um projeto.
struct PluginSource {
    hosts: Weak<Hosts>,
    id: String,
    provider: ProviderId,
    project_id: String,
    /// `{id, path, name}`, como vai em cada pedido.
    project: Value,
}

impl PluginSource {
    async fn request(&self, method: &str, mut params: Value) -> Result<Value, IntegrationError> {
        let hosts = self.hosts.upgrade().ok_or_else(|| IntegrationError::Cli("os plugins não rodam neste daemon".into()))?;
        params["project"] = self.project.clone();
        hosts
            .work_items_request(&self.id, method, params, TIMEOUT)
            .await
            .map_err(|e: RpcError| IntegrationError::Cli(format!("plugin {}: {}", self.id, e.message)))
    }

    /// Resposta fora do formato: aviso no log do plugin e erro para quem pediu.
    fn malformed(&self, method: &str, why: &str) -> IntegrationError {
        if let Some(hosts) = self.hosts.upgrade() {
            hosts.warn(&self.id, &format!("resposta de {method} fora do formato: {why}"));
        }
        IntegrationError::Cli(format!("plugin {}: resposta de {method} fora do formato ({why})", self.id))
    }

    fn warn(&self, line: &str) {
        if let Some(hosts) = self.hosts.upgrade() {
            hosts.warn(&self.id, line);
        }
    }
}

/// Junta uma página à lista, sem repetir id e até `LIST_LIMIT` itens; `true` quando a lista encheu.
fn merge_page(items: &mut Vec<WorkItem>, batch: Vec<WorkItem>) -> bool {
    for item in batch {
        if !items.iter().any(|seen| seen.id == item.id) {
            items.push(item);
        }
    }
    let full = items.len() >= av_core::integrations::LIST_LIMIT;
    items.truncate(av_core::integrations::LIST_LIMIT);
    full
}

#[test]
fn paginas_juntam_sem_repetir_e_param_no_teto() {
    let item = |n: usize| WorkItem { id: format!("A-{n}"), ..serde_json::from_value(serde_json::json!({"id":"x","title":"t","provider":"github","kind":null,"state":null,"url":"https://x","labels":[],"assignees":[],"updated_at":null,"body":null})).unwrap() };
    let mut items = Vec::new();
    assert!(!merge_page(&mut items, (0..30).map(item).collect()));
    // A segunda página repete 10 e passa do teto.
    assert!(merge_page(&mut items, (20..60).map(item).collect()));
    assert_eq!(items.len(), av_core::integrations::LIST_LIMIT);
    let ids: std::collections::HashSet<_> = items.iter().map(|i| i.id.clone()).collect();
    assert_eq!(ids.len(), items.len());
}

impl Integration for PluginSource {
    fn key(&self) -> String {
        format!("plugin:{}:{}", self.id, self.project_id)
    }

    fn item_id(&self, raw: &str) -> Option<String> {
        text_item_id(raw)
    }

    fn list<'a>(&'a self, query: Option<&'a str>) -> BoxFuture<'a, Vec<WorkItem>> {
        Box::pin(async move {
            let method = "work_items/list";
            let mut params = json!({ "query": query });
            let mut items = Vec::new();
            let mut cursors = std::collections::HashSet::new();
            let deadline = tokio::time::Instant::now() + TIMEOUT;
            for _ in 0..5 {
                let result = tokio::time::timeout_at(deadline, self.request(method, params.clone()))
                    .await.map_err(|_| IntegrationError::Cli("prazo da paginação esgotado".into()))??;
                let (batch, warnings) = untrusted::items(&self.provider, &result["items"]).map_err(|why| self.malformed(method, &why))?;
                for warning in warnings { self.warn(&format!("{method}: {warning}")); }
                if merge_page(&mut items, batch) {
                    break;
                }
                let Some(cursor) = result["next_cursor"].as_str().filter(|v| !v.is_empty()) else { break };
                if cursor.len() > 512 || !cursors.insert(cursor.to_owned()) {
                    return Err(self.malformed(method, "cursor inválido ou repetido"));
                }
                params["cursor"] = json!(cursor);
            }
            Ok(items)
        })
    }

    fn get<'a>(&'a self, id: &'a str) -> BoxFuture<'a, WorkItem> {
        Box::pin(async move {
            let method = "work_items/get";
            let result = self.request(method, json!({ "id": id })).await?;
            match &result["item"] {
                Value::Null => Err(IntegrationError::NotFound(id.to_owned())),
                item => untrusted::item(&self.provider, item).map_err(|why| self.malformed(method, &why)),
            }
        })
    }

    fn comment<'a>(&'a self, id: &'a str, body: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.request("work_items/comment", json!({ "id": id, "body": body })).await?;
            Ok(())
        })
    }

    fn states<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Vec<WorkItemState>> {
        Box::pin(async move {
            let method = "work_items/states";
            let result = self.request(method, json!({ "id": id })).await?;
            untrusted::states(&result["states"]).map_err(|why| self.malformed(method, &why))
        })
    }

    fn set_state<'a>(&'a self, id: &'a str, state: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.request("work_items/set_state", json!({ "id": id, "state": state })).await?;
            Ok(())
        })
    }
}
