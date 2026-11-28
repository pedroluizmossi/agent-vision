//! Plugins: programas de terceiros que conversam com o daemon (decisão 0011).
//!
//! Esta fase (D1) só **lê** os manifestos e guarda o estado: nenhum plugin é executado aqui, nem
//! existe código que abra o processo de um. O hospedeiro (fase D2) usa [`Registry::approved`] para saber
//! o que pode subir, e só depois do sandbox (fase E).
//!
//! - [`manifest`]: o `plugin.toml` e o esquema das configurações, lidos como conteúdo não confiável.
//! - [`registry`]: a pasta dos plugins (`<pasta do banco>/plugins` ou `AV_PLUGINS_DIR`), o estado de
//!   cada um (`invalid`, `disabled`, `needs_approval`, `enabled`) e a aprovação das permissões, guardados
//!   na tabela `settings` (chave `plugin:<id>`).

pub mod manifest;
pub mod registry;

pub use manifest::{Manifest, Permissions, SettingsSchema};
pub use registry::{Approval, LogLine, PluginError, PluginInfo, PluginStatus, Registry, Runtime};

/// Escopos da API que um plugin pode pedir.
// substituir por crate::scopes na integração
pub const KNOWN_SCOPES: &[&str] = &[
    "tasks:read",
    "tasks:write",
    "tasks:delete",
    "worktrees:write",
    "projects:read",
    "projects:write",
    "presets:read",
    "presets:write",
    "events:read",
    "work_items:read",
    "work_items:write",
    "stats:read",
];

/// O escopo existe na API.
// substituir por crate::scopes::is_known na integração
pub fn is_known_scope(scope: &str) -> bool {
    KNOWN_SCOPES.contains(&scope)
}
