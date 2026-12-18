//! Plugins: programas de terceiros que conversam com o daemon (decisão 0011).
//!
//! - [`manifest`]: o `plugin.toml` e o esquema das configurações, lidos como conteúdo não confiável.
//! - [`registry`]: a pasta dos plugins (`<pasta do banco>/plugins` ou `AV_PLUGINS_DIR`), o estado de
//!   cada um (`invalid`, `disabled`, `needs_approval`, `enabled`) e a aprovação das permissões, guardados
//!   na tabela `settings` (chave `plugin:<id>`).
//! - [`host`]: o hospedeiro, que abre o processo de cada plugin ligado e aprovado **só** pelo sandbox
//!   ([`crate::sandbox`]), cuida do ciclo de vida (subir, reiniciar, parar), entrega o feed de mudanças e
//!   as ferramentas, e guarda o log ([`logs`]).
//! - [`rpc`]: o JSON-RPC por linha na entrada e saída padrão do plugin.
//! - [`bridge`]: o método `api` do plugin, repassado ao roteador do daemon com a identidade dele.
//! - [`work_items`]: as fontes de work items dos plugins, registradas no `Integrations` do core.
//! - [`digest`]: o resumo SHA-256 do conteúdo da pasta (sem `data/`), gravado na aprovação.
//! - [`dev`]: o que a CLI usa para quem escreve plugins (`av plugin validate`...), público como
//!   `av_daemon::plugin_dev`.

pub mod extensions;
mod access;
pub(crate) mod catalog;
pub(crate) mod integration;
mod protocol;
pub(crate) mod panels;
pub mod bridge;
pub mod dev;
pub mod digest;
pub mod host;
pub mod limits;
pub mod logs;
pub mod manifest;
pub mod registry;
pub mod rpc;
pub mod work_items;

pub use manifest::Permissions;
pub use registry::{LogLine, PluginError, PluginInfo, Registry};

/// O escopo existe na API: a lista é a de [`crate::scopes`], a mesma dos tokens com escopo.
pub fn is_known_scope(scope: &str) -> bool {
    crate::scopes::is_known(scope)
}

/// Um texto vindo do plugin, curto e sem caracteres de controle, para mensagens de erro e log.
pub(crate) fn logs_safe(text: &str) -> String {
    let mut out: String = text.chars().take(100).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if text.chars().count() > 100 {
        out.push('…');
    }
    out
}
