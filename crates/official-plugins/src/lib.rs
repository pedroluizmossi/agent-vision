//! Os plugins oficiais que o daemon já traz: GitHub ([`github`]) e Azure DevOps ([`azure`]).
//!
//! Eles falam o mesmo protocolo de qualquer plugin (`docs/referencia/provedores.md`): o daemon manda pedidos JSON-RPC e
//! eles respondem. A diferença é onde rodam: numa thread do daemon, por um canal em memória, porque são código do
//! próprio app (ADR 0071). Por isso não precisam de sandbox, de Python nem de aprovação.
//!
//! - **Só o protocolo.** O crate não depende do `av-core` nem do `av-daemon`: o que falta aqui falta para todo plugin.
//! - **Nenhum segredo.** O plugin pede a requisição ([`av_plugin_sdk::Context::http`]) e o daemon põe a credencial, só
//!   nos endereços de [`Official::auth`]. O token nunca chega aqui.
//! - **Nenhum processo.** As CLIs `gh` e `az` são só a fonte do login, e quem as abre é o daemon ([`Auth::Command`]).

use std::io::{BufRead, Write};

use serde_json::{Map, Value};

pub mod azure;
pub mod github;
mod html_markdown;

/// Como o daemon consegue a credencial de um endereço. Vale a primeira que existir e que o serviço não recusar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Auth {
    /// Uma variável do ambiente do daemon.
    Env { var: &'static str, scheme: Scheme },
    /// A saída de um comando da CLI do serviço ([`Cli`]), sem shell.
    Command { args: Vec<String>, scheme: Scheme, without_env: &'static [&'static str] },
    /// Um comando por linha que `list` devolver, com a linha no lugar de `{line}`: uma conta com mais de um tenant.
    CommandPerLine { list: Vec<String>, args: Vec<String>, scheme: Scheme },
}

/// O `credential.helper` do git: os argumentos da CLI e as variáveis de ambiente que ela não pode ver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitHelper {
    pub args: &'static str,
    pub without_env: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Bearer,
    /// `Basic` com o usuário vazio, como os tokens pessoais do Azure DevOps.
    Basic,
}

/// A CLI que guarda o login do serviço.
#[derive(Debug, Clone, Copy)]
pub struct Cli {
    pub binary: &'static str,
    /// A variável que troca o executável.
    pub env_var: &'static str,
    pub version_args: &'static [&'static str],
    /// O comando que faz o login, para a mensagem de erro.
    pub login: &'static str,
}

/// Os dois lados da conversa com o daemon.
pub type Input = Box<dyn BufRead + Send>;
pub type Output = Box<dyn Write + Send>;

/// Um plugin oficial: o manifesto, o código e de onde vem o login.
#[derive(Clone, Copy)]
pub struct Official {
    pub manifest: &'static str,
    pub schema: &'static str,
    pub cli: Cli,
    /// As credenciais para um domínio, com a configuração do plugin. Vazio: o plugin não alcança o domínio.
    pub auth: fn(host: &str, config: &Map<String, Value>) -> Vec<Auth>,
    /// De quem é o login num endereço: o mesmo domínio pode atender contas diferentes (as organizações do Azure DevOps).
    pub account: fn(host: &str, path: &str) -> String,
    /// O status com que o serviço diz que o login não serve.
    pub refused: fn(status: u16) -> bool,
    /// Como o git faz login num host. `None`: o plugin não atende.
    pub git_helper: fn(host: &str, config: &Map<String, Value>) -> Option<GitHelper>,
    run: fn(Input, Output) -> std::io::Result<()>,
}

impl Official {
    /// Atende o protocolo até o `shutdown` ou até a entrada fechar. Bloqueia: chame numa thread própria.
    pub fn run(&self, input: Input, output: Output) -> std::io::Result<()> {
        (self.run)(input, output)
    }
}

/// Todos, na ordem da tela.
pub const ALL: &[Official] = &[github::OFFICIAL, azure::OFFICIAL];

/// O pedido não serve; a mensagem chega ao usuário.
pub(crate) fn invalid(message: impl Into<String>) -> av_plugin_sdk::Error {
    av_plugin_sdk::Error::with_code(av_plugin_sdk::codes::INVALID, message)
}

/// Uma lista separada por vírgulas de um campo de texto da configuração.
pub(crate) fn listed(config: &Map<String, Value>, key: &str) -> Vec<String> {
    let text = config.get(key).and_then(Value::as_str).unwrap_or_default();
    text.split(',').map(|part| part.trim().to_ascii_lowercase()).filter(|part| !part.is_empty()).collect()
}

/// Codifica um pedaço do caminho de uma URL.
pub(crate) fn segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Decodifica `%XX`; o que não é UTF-8 válido fica como veio.
pub(crate) fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes[at] == b'%').then(|| text.get(at + 1..at + 3)).flatten();
        match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

#[cfg(test)]
pub(crate) mod testing;
