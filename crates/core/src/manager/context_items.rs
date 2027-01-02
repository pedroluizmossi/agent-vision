//! Os itens de plugins no `@` da conversa (capacidade `context_items`, [`crate::providers::context`]). Só dos que atendem o projeto.

use std::path::Path;

use uuid::Uuid;

use super::{Manager, ManagerError, Result, blocking_op};
use crate::integrations::{ProjectRef, ProviderId};
use crate::providers::context::{self, PluginContext, PluginContextItem};
use crate::providers::{Capability, ProviderInfo, Remote, detect};

const MAX_QUERY: usize = 200;

impl Manager {
    pub async fn context_items(&self, project: Uuid, provider: &ProviderId, query: &str) -> Result<Vec<PluginContextItem>> {
        let (info, project, remote) = self.context_source(project, provider).await?;
        let query: String = query.trim().chars().take(MAX_QUERY).collect();
        context::list(&self.inner.providers, &info, &project, remote.as_ref(), &query).await.map_err(|e| ManagerError::Invalid(e.to_string()))
    }

    /// Um item, para a mensagem.
    pub async fn context_item(&self, project: Uuid, provider: &ProviderId, id: &str) -> Result<PluginContext> {
        if !context::valid_id(id) {
            return Err(ManagerError::Invalid("id de item inválido".into()));
        }
        let (info, project, remote) = self.context_source(project, provider).await?;
        context::get(&self.inner.providers, &info, &project, remote.as_ref(), id).await.map_err(|e| ManagerError::Invalid(e.to_string()))
    }

    async fn context_source(&self, project: Uuid, provider: &ProviderId) -> Result<(ProviderInfo, ProjectRef, Option<Remote>)> {
        let mgr = self.clone();
        let (found, remote) = blocking_op(move || {
            let found = mgr.project(project)?;
            let remote = detect(Path::new(&found.path)).ok().flatten();
            Ok((ProjectRef::from(found), remote))
        })
        .await?;
        let offered = self.inner.providers.with(Capability::ContextItems).into_iter().find(|info| info.id == *provider);
        let info = offered.filter(|info| self.inner.providers.serves(&info.id, project));
        let info = info.ok_or_else(|| ManagerError::Invalid(format!("nenhum plugin ligado oferece itens de `{provider}` neste projeto")))?;
        Ok((info, found, remote))
    }
}
