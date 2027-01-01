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
//! - [`providers`]: os plugins como provedores do core (issues, pull requests, CI...), com o que o manifesto declara em
//!   `[provides]`.
//! - [`embedded`]: os oficiais compilados com o daemon (GitHub, Azure DevOps, ai-memory, Code Index, webhook, Artificial Analysis e
//!   Navegador), que rodam sem processo próprio.
//! - [`adopt`]: a configuração do que era fixo no daemon e virou um deles.
//! - [`local`]: o servidor do próprio usuário e a CLI ([`cli`]) de um oficial, que o daemon alcança por ele, e
//!   [`programs`], o programa que um oficial deixa aberto.
//! - [`http`]: o pedido HTTPS com a credencial que o plugin não vê, e [`files`], os conteúdos por referência.
//! - [`telemetry`]: a contagem do que passa pelo daemon: quantos pedidos, de quem, quanto levaram e por que falharam.
//! - [`digest`]: o resumo SHA-256 do conteúdo da pasta (sem `data/`), gravado na aprovação.
//! - [`dev`]: o que a CLI usa para quem escreve plugins (`av plugin validate`...), público como
//!   `av_daemon::plugin_dev`.

pub mod extensions;
mod access;
mod adopt;
pub(crate) mod embedded;
pub(crate) mod files;
pub mod http;
pub(crate) mod providers;
pub(crate) mod distributed;
pub(crate) mod cli;
pub(crate) mod local;
pub(crate) mod programs;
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
pub mod source;
pub mod rpc;
pub(crate) mod telemetry;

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
