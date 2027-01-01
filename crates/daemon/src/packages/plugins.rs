//! Os plugins da loja (ADR 0100). A loja entrega os arquivos; quem instala, aprova e roda continua sendo o registro e o hospedeiro dos
//! plugins (`crate::plugins`).
//!
//! # Regras
//!
//! - **Instalar nunca liga.** O plugin entra desligado e passa pela mesma aprovação dos outros, com o que o manifesto dele pede.
//! - **O manifesto é o que a tela mostrou**: permissões, comando e versão diferentes do índice recusam o pacote.
//! - **A loja só troca o que ela, ou o app, instalou.** O `package.json` guarda o resumo da pasta; mudou um byte, a pasta é do usuário, e
//!   a loja não atualiza. O que veio com o app antes da loja é reconhecido pelo resumo dos pacotes que ele trazia.
//! - **A troca é com o processo parado**, e leva a `data/` e a configuração. A aprovação passa adiante só se o plugin pede o mesmo.
//! - **Retirado do ar, ele desliga** na próxima consulta à loja e não liga de novo. Nada é apagado.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use av_core::Manager;
use av_core::packages::catalog::CatalogPackage;
use av_core::packages::{self, InstalledPackage, ItemKind, PackageItem, RevokedAction};
use chrono::{DateTime, Utc};

use super::{Files, Packages, Result, StoreError, blocking, discard, list, save_package};
use crate::plugins::host::Hosts;
use crate::plugins::{PluginError, Registry, distributed};

/// Quem cuida dos plugins do daemon.
#[derive(Clone)]
pub(crate) struct Plugins {
    pub registry: Arc<Registry>,
    pub manager: Manager,
    pub hosts: Arc<Hosts>,
}

impl From<PluginError> for StoreError {
    fn from(e: PluginError) -> Self {
        match e {
            PluginError::NotFound(id) => Self::NotFound(id),
            PluginError::Io(_) | PluginError::Manager(_) => Self::Disk(e.to_string()),
            PluginError::NotFromStore(_) => Self::Conflict(e.to_string()),
            // Quase sempre o interpretador que falta: o manifesto já passou pela conferência da loja.
            PluginError::ManifestInvalid(why) => Self::Conflict(format!("o plugin não roda neste computador: {why}")),
            _ => Self::Refused(e.to_string()),
        }
    }
}

/// Os arquivos da pasta do plugin, pelo caminho dentro dela. O resto do pacote (o `package.yaml`, a licença) fica de fora.
pub(super) fn files(item: &PackageItem, all: Files) -> std::result::Result<Files, String> {
    let ItemKind::Plugin { path, .. } = &item.kind else { return Err("o item não é um plugin".into()) };
    let own: BTreeMap<_, _> = all.into_iter().filter_map(|(name, bytes)| Some((name.strip_prefix(path)?.strip_prefix('/')?.to_owned(), bytes))).collect();
    if own.keys().any(|name| name.split('/').next() == Some("data")) {
        return Err("o pacote traz a pasta `data`, que é do plugin".into());
    }
    if own.contains_key(crate::plugins::manifest::MANIFEST_FILE) { Ok(own) } else { Err("falta o plugin.toml no pacote".into()) }
}

impl Plugins {
    /// Junta o registro da loja com o que está na pasta dos plugins. Sai o plugin que não está mais lá, e entra o oficial que o app
    /// instalou antes de a loja existir.
    pub(super) fn on_disk(&self, records: Vec<InstalledPackage>, listed: &[CatalogPackage]) -> Vec<InstalledPackage> {
        let mut out = Vec::new();
        for mut record in records {
            let Some(id) = packages::plugin_of(&record.items).map(|item| item.id.clone()) else {
                out.push(record);
                continue;
            };
            let Some((version, digest)) = self.registry.on_disk(&id) else { continue };
            if digest != record.digest {
                if digest.as_deref().is_some_and(|digest| distributed::came_with_app(&id, digest)) {
                    record.version = version;
                } else {
                    record.modified = true;
                }
            }
            out.push(record);
        }
        for package in listed {
            if out.iter().any(|have| have.id == package.id) {
                continue;
            }
            let Some(id) = packages::plugin_of(&package.items).map(|item| item.id.as_str()) else { continue };
            if let Some((version, Some(digest))) = self.registry.on_disk(id)
                && distributed::came_with_app(id, &digest)
            {
                out.push(InstalledPackage { version, sha256: String::new(), digest: Some(digest), ..InstalledPackage::new(package, self.installed_at(id)) });
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Quando a pasta chegou, para o que não tem registro.
    fn installed_at(&self, id: &str) -> DateTime<Utc> {
        let folder = self.registry.dir().map(|dir| dir.join(id).join(crate::plugins::manifest::MANIFEST_FILE));
        folder.and_then(|file| std::fs::metadata(file).ok()).and_then(|meta| meta.modified().ok()).map_or_else(Utc::now, DateTime::from)
    }
}

impl Packages {
    fn plugins(&self) -> Result<&Plugins> {
        self.plugins.as_ref().ok_or_else(|| StoreError::Disk("sem o registro de plugins".into()))
    }

    pub(super) async fn install_plugin(&self, dir: &Path, package: &CatalogPackage, item: &PackageItem, files: Files) -> Result<InstalledPackage> {
        let Plugins { registry, manager, hosts } = self.plugins()?.clone();
        let ItemKind::Plugin { asks, .. } = item.kind.clone() else { return Err(StoreError::Refused("o item não é um plugin".into())) };
        let known = {
            let (dir, id) = (dir.to_owned(), package.id.clone());
            blocking(move || Ok(list(&dir)?.into_iter().find(|have| have.id == id).and_then(|have| have.digest))).await?
        };
        let (id, version, database) = (item.id.clone(), package.latest().version.to_string(), manager.clone());
        let swapped = hosts.while_stopped(&item.id, move || registry.install_from_store(&database, &id, &version, &files, &asks, known.as_deref())).await;
        let info = swapped.map_err(|e| StoreError::Disk(format!("interrompido: {e}")))??;
        manager.notify_plugins_changed();
        let record = InstalledPackage { digest: info.digest, ..InstalledPackage::new(package, Utc::now()) };
        let (dir, saved) = (dir.to_owned(), record.clone());
        blocking(move || save_package(&dir, &saved, &Files::new())).await?;
        Ok(record)
    }

    pub(super) async fn remove_plugin(&self, dir: &Path, package: &str, id: &str) -> Result<()> {
        let Plugins { registry, manager, hosts } = self.plugins()?.clone();
        let (plugin, database) = (id.to_owned(), manager.clone());
        hosts.while_stopped(id, move || registry.remove(&database, &plugin)).await.map_err(|e| StoreError::Disk(format!("interrompido: {e}")))??;
        if let Err(e) = hosts.forget_leftover_secrets(id).await {
            tracing::warn!("plugins: os segredos de {id} ficaram no chaveiro: {e}");
        }
        manager.notify_plugins_changed();
        // O que veio com o app não tem registro na loja.
        let (dir, package) = (dir.to_owned(), package.to_owned());
        blocking(move || if dir.join(&package).is_dir() { discard(&dir, &package) } else { Ok(()) }).await
    }

    /// Desliga os plugins que a loja tirou do ar.
    pub(super) async fn turn_off_revoked(&self, installed: &[InstalledPackage]) {
        let Some(Plugins { registry, manager, hosts }) = self.plugins.clone() else { return };
        for package in installed.iter().filter(|package| package.revoked.as_ref().is_some_and(|found| found.action == RevokedAction::Disable)) {
            let Some(id) = packages::plugin_of(&package.items).map(|item| item.id.clone()) else { continue };
            let (registry, database) = (registry.clone(), manager.clone());
            let plugin = id.clone();
            let turned = tokio::task::spawn_blocking(move || if registry.get(&database, &plugin)?.enabled { registry.disable(&database, &plugin).map(|_| true) } else { Ok(false) }).await;
            match turned {
                Ok(Ok(true)) => {
                    tracing::warn!(plugin = id, "desligado: a loja tirou a versão instalada do ar");
                    hosts.sync().await;
                    manager.notify_plugins_changed();
                }
                Ok(Ok(false)) => {}
                Ok(Err(e)) => tracing::warn!(plugin = id, "não deu para desligar o plugin que a loja tirou do ar: {e}"),
                Err(e) => tracing::warn!(plugin = id, "desligamento interrompido: {e}"),
            }
        }
    }

    /// Por que a loja tirou do ar a versão instalada do plugin `id`, se tirou.
    pub(crate) async fn revoked_plugin(&self, id: &str) -> Option<String> {
        let installed = self.installed().await.ok()?;
        let package = installed.into_iter().find(|package| packages::plugin_of(&package.items).is_some_and(|item| item.id == id))?;
        package.revoked.filter(|found| found.action == RevokedAction::Disable).map(|found| found.reason.pt)
    }
}

#[cfg(test)]
mod tests;
